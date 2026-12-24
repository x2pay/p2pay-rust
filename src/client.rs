//! The API client.

use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER, USER_AGENT};
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{ApiError, Error, Result};
use crate::models::*;
use crate::signing::{
    HEADER_API_KEY, HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, sign_request,
};
use crate::webhook::WebhookVerifier;

const SLIP_ALREADY_COUNTED: &str = "SLIP_ALREADY_COUNTED";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_MAX_RETRIES: u32 = 2;
const DEFAULT_RETRY_DELAY: Duration = Duration::from_millis(500);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

/// The result of a create call: the order, and whether it already existed.
///
/// Creates are idempotent on `merchantRef`: a fresh create answers `201`, a
/// replay answers `200` with the existing order. Derefs to the order.
#[derive(Debug, Clone, PartialEq)]
pub struct Created<T> {
    /// The order.
    pub data: T,
    /// `true` when the server answered `200` — an order with this
    /// `merchantRef` already existed and was returned unchanged.
    pub replayed: bool,
}

impl<T> Created<T> {
    /// The order.
    pub fn into_inner(self) -> T {
        self.data
    }
}

impl<T> Deref for Created<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.data
    }
}

impl<T> DerefMut for Created<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.data
    }
}

/// Configures a [`Client`].
///
/// ```no_run
/// # fn main() -> Result<(), p2pay::Error> {
/// let client = p2pay::Client::builder()
///     .base_url("https://pay.example.com:7788")
///     .api_key("pk_live_…")
///     .api_secret("sk_live_…")
///     .timeout(std::time::Duration::from_secs(20))
///     .max_retries(3)
///     .build()?;
/// # Ok(()) }
/// ```
#[derive(Default)]
pub struct ClientBuilder {
    base_url: Option<String>,
    api_key: Option<String>,
    api_secret: Option<String>,
    timeout: Option<Duration>,
    max_retries: Option<u32>,
    retry_delay: Option<Duration>,
    user_agent: Option<String>,
    http: Option<reqwest::Client>,
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key)
            .field(
                "api_secret",
                &self.api_secret.as_ref().map(|_| "<redacted>"),
            )
            .field("timeout", &self.timeout)
            .field("max_retries", &self.max_retries)
            .finish()
    }
}

impl ClientBuilder {
    /// The gateway's base URL, e.g. `https://merchant.example.com` or, in
    /// port-split mode, `https://pay.example.com:7788`. Required.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    /// Your API key (`x-api-key`). Required.
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    /// Your API secret, used to sign requests and verify webhooks. Required.
    pub fn api_secret(mut self, secret: impl Into<String>) -> Self {
        self.api_secret = Some(secret.into());
        self
    }

    /// Per-request timeout (default 30 s). Ignored when you pass your own
    /// [`http_client`](Self::http_client).
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// How many times to retry a request that failed in a retryable way
    /// (default 2; `0` disables). Retried: `429 RATE_LIMITED`,
    /// `503 MAINTENANCE` / `BUSY`, and connection failures; timeouts too, but
    /// only for reads and creates (which are idempotent on `merchantRef`).
    /// Every retry is re-signed with a fresh timestamp and nonce, and honours
    /// `Retry-After`.
    pub fn max_retries(mut self, n: u32) -> Self {
        self.max_retries = Some(n);
        self
    }

    /// Base back-off between retries when the server sends no `Retry-After`
    /// (default 500 ms, doubled each attempt, capped at 30 s).
    pub fn retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = Some(delay);
        self
    }

    /// Override the `User-Agent` header.
    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = Some(ua.into());
        self
    }

    /// Use your own `reqwest::Client` (proxies, custom TLS, connection pool).
    pub fn http_client(mut self, client: reqwest::Client) -> Self {
        self.http = Some(client);
        self
    }

    /// Build the client.
    pub fn build(self) -> Result<Client> {
        let base = self
            .base_url
            .ok_or_else(|| Error::InvalidInput("base_url is required".into()))?;
        let parsed =
            url::Url::parse(&base).map_err(|e| Error::InvalidInput(format!("base_url: {e}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(Error::InvalidInput("base_url must be http(s)".into()));
        }
        if parsed.query().is_some() || parsed.fragment().is_some() {
            return Err(Error::InvalidInput(
                "base_url must not carry a query or fragment".into(),
            ));
        }
        let api_key = self
            .api_key
            .filter(|k| !k.is_empty())
            .ok_or_else(|| Error::InvalidInput("api_key is required".into()))?;
        let api_secret = self
            .api_secret
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::InvalidInput("api_secret is required".into()))?;
        let http = match self.http {
            Some(c) => c,
            None => reqwest::Client::builder()
                .timeout(self.timeout.unwrap_or(DEFAULT_TIMEOUT))
                .build()?,
        };
        Ok(Client {
            inner: Arc::new(Inner {
                http,
                base: base.trim_end_matches('/').to_string(),
                api_key,
                api_secret,
                max_retries: self.max_retries.unwrap_or(DEFAULT_MAX_RETRIES),
                retry_delay: self.retry_delay.unwrap_or(DEFAULT_RETRY_DELAY),
                user_agent: self.user_agent.unwrap_or_else(|| {
                    concat!("p2pay-rust/", env!("CARGO_PKG_VERSION")).to_string()
                }),
            }),
        })
    }
}

struct Inner {
    http: reqwest::Client,
    base: String,
    api_key: String,
    api_secret: String,
    max_retries: u32,
    retry_delay: Duration,
    user_agent: String,
}

/// Async client for the P2Pay merchant API (`/v1`).
///
/// Cheap to clone (an `Arc` inside); share one per process. Every `/v1` call
/// is signed with HMAC-SHA256 over the exact bytes sent.
///
/// **Server-side only** — never ship the API secret to a browser or app.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.inner.base)
            .field("api_key", &self.inner.api_key)
            .field("api_secret", &"<redacted>")
            .field("max_retries", &self.inner.max_retries)
            .finish()
    }
}

/// A raw response.
struct RawResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Client {
    /// Start configuring a client.
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    /// A client with default settings.
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        api_secret: impl Into<String>,
    ) -> Result<Self> {
        Client::builder()
            .base_url(base_url)
            .api_key(api_key)
            .api_secret(api_secret)
            .build()
    }

    /// The configured base URL (without a trailing slash).
    pub fn base_url(&self) -> &str {
        &self.inner.base
    }

    /// A [`WebhookVerifier`] using this client's API secret.
    pub fn webhook_verifier(&self) -> WebhookVerifier {
        WebhookVerifier::new(&self.inner.api_secret)
    }

    // ── Unauthenticated ─────────────────────────────────────────────────

    /// `GET /healthz` — liveness probe (unauthenticated).
    pub async fn health(&self) -> Result<Health> {
        self.call(Method::GET, "/healthz", &[], None, false, true)
            .await
    }

    /// `GET /version` — the server's version (unauthenticated).
    pub async fn version(&self) -> Result<VersionInfo> {
        self.call(Method::GET, "/version", &[], None, false, true)
            .await
    }

    // ── Deposits ────────────────────────────────────────────────────────

    /// `POST /v1/deposits` — create a deposit.
    ///
    /// The server tries to match for up to ~2 s first, so the result is
    /// usually `waiting_transfer` with the destination filled in; a `pending`
    /// result with no destination is **normal** — it arrives later in the
    /// `deposit.matched` webhook.
    ///
    /// Notable errors: `403 PAYER_BANNED`, `409 PAYER_HAS_OPEN_DEPOSIT` (with
    /// your open deposit in [`ApiError::deposit`]), `409 INVALID_STATE` (amount
    /// not a ฿100 multiple / below minimum), `422 DEPOSIT_BANK_DISABLED`,
    /// `503 BUSY`.
    pub async fn create_deposit(&self, req: &CreateDeposit) -> Result<Created<Deposit>> {
        self.create("/v1/deposits", req).await
    }

    /// `POST /v1/deposits/url` — create a deposit **and** get its hosted payment page (`payUrl`).
    ///
    /// Idempotent on `merchantRef`: a replay returns the same deposit and the
    /// same link — also how you recover a lost link.
    pub async fn create_deposit_url(
        &self,
        req: &CreateDepositUrl,
    ) -> Result<Created<DepositWithPayUrl>> {
        self.create("/v1/deposits/url", req).await
    }

    /// `GET /v1/deposits/:id`.
    pub async fn get_deposit(&self, id: &str) -> Result<Deposit> {
        let path = format!("/v1/deposits/{}", path_id(id)?);
        self.call(Method::GET, &path, &[], None, true, true).await
    }

    /// `GET /v1/deposits` — one page of the reconciliation feed (oldest first).
    pub async fn list_deposits(&self, query: &ListOrdersQuery) -> Result<Page<Deposit>> {
        self.call(
            Method::GET,
            "/v1/deposits",
            &query.to_pairs(),
            None,
            true,
            true,
        )
        .await
    }

    /// Walk `GET /v1/deposits` page by page.
    pub fn deposits_paginator(&self, query: ListOrdersQuery) -> Paginator<Deposit> {
        Paginator::new(self.clone(), "/v1/deposits", query)
    }

    /// Fetch every page of `GET /v1/deposits` into one `Vec`.
    pub async fn list_all_deposits(&self, query: ListOrdersQuery) -> Result<Vec<Deposit>> {
        self.deposits_paginator(query).collect_all().await
    }

    /// `POST /v1/deposits/:id/slip` — submit a slip (image or QR payload).
    ///
    /// A `409 SLIP_REJECTED` is returned as [`SlipOutcome::Rejected`], not as
    /// an error: the deposit stays payable. So is a slip that was already
    /// counted (`code: "SLIP_ALREADY_COUNTED"`). Only [`SlipOutcome::Verified`]
    /// means paid. Image errors (`QR_NOT_FOUND`, `UNSUPPORTED_IMAGE`,
    /// `INVALID_IMAGE`, `IMAGE_TOO_LARGE`) are returned as errors.
    pub async fn submit_slip(&self, deposit_id: &str, slip: &SubmitSlip) -> Result<SlipOutcome> {
        let path = format!("/v1/deposits/{}/slip", path_id(deposit_id)?);
        let body = serde_json::to_vec(slip).map_err(|e| Error::InvalidInput(e.to_string()))?;
        let raw = self
            .execute(Method::POST, &path, &[], Some(body), true, false)
            .await?;
        let status = raw.status.as_u16();
        let is_slip_rejected = status == 409
            && serde_json::from_slice::<Value>(&raw.body).is_ok_and(|v| is_slip_rejection(&v));
        if raw.status.is_success() || is_slip_rejected {
            let resp: SlipResponse = decode(status, &raw.body)?;
            Ok(SlipOutcome::from_response(status, resp))
        } else {
            Err(api_error(&raw))
        }
    }

    /// `POST /v1/deposits/:id/sender-appeal` — appeal a slip refused only for
    /// its sender, stating the account your user really paid from.
    ///
    /// Every verdict is a `200` (`passed`, `result`, `blocked`, `fields`);
    /// only `400 INVALID_APPEAL` and `404 NOT_FOUND` are errors.
    pub async fn sender_appeal(
        &self,
        deposit_id: &str,
        appeal: &SenderAppeal,
    ) -> Result<SenderAppealResult> {
        let path = format!("/v1/deposits/{}/sender-appeal", path_id(deposit_id)?);
        let body = serde_json::to_vec(appeal).map_err(|e| Error::InvalidInput(e.to_string()))?;
        self.call(Method::POST, &path, &[], Some(body), true, false)
            .await
    }

    /// `GET /v1/deposits/:id/sender-appeal` — whether an appeal can be filed now.
    pub async fn sender_appeal_eligibility(
        &self,
        deposit_id: &str,
    ) -> Result<SenderAppealEligibility> {
        let path = format!("/v1/deposits/{}/sender-appeal", path_id(deposit_id)?);
        self.call(Method::GET, &path, &[], None, true, true).await
    }

    /// `POST /v1/deposits/:id/cancel`.
    ///
    /// Allowed while `pending`, `merchant_routed`, or `waiting_transfer` with
    /// the bucket still WAITING. Bans the payer for `DEPOSIT_BAN_MINUTES` if a
    /// destination had already been assigned (`payer_banned_until`).
    pub async fn cancel_deposit(&self, deposit_id: &str) -> Result<CancelDepositResponse> {
        let path = format!("/v1/deposits/{}/cancel", path_id(deposit_id)?);
        self.call(Method::POST, &path, &[], None, true, false).await
    }

    /// `GET /v1/liquidity` — pool shape, to size deposits so they match instantly.
    pub async fn liquidity(&self) -> Result<Liquidity> {
        self.call(Method::GET, "/v1/liquidity", &[], None, true, true)
            .await
    }

    // ── Withdrawals ─────────────────────────────────────────────────────

    /// `POST /v1/withdrawals` — open a withdrawal bucket.
    ///
    /// Notable errors: `409 INVALID_STATE` (amount step, bad `sizeCap`),
    /// `403 DESTINATION_BLOCKED`, `422 INSUFFICIENT_BALANCE` /
    /// `INSUFFICIENT_FEE_BALANCE`, `422 WITHDRAWAL_BANK_DISABLED`.
    pub async fn create_withdrawal(&self, req: &CreateWithdrawal) -> Result<Created<Withdrawal>> {
        self.create("/v1/withdrawals", req).await
    }

    /// `GET /v1/withdrawals/:id` — includes every deposit placed in the bucket.
    pub async fn get_withdrawal(&self, id: &str) -> Result<Withdrawal> {
        let path = format!("/v1/withdrawals/{}", path_id(id)?);
        self.call(Method::GET, &path, &[], None, true, true).await
    }

    /// `GET /v1/withdrawals` — one page of the reconciliation feed (oldest first).
    pub async fn list_withdrawals(&self, query: &ListOrdersQuery) -> Result<Page<Withdrawal>> {
        self.call(
            Method::GET,
            "/v1/withdrawals",
            &query.to_pairs(),
            None,
            true,
            true,
        )
        .await
    }

    /// Walk `GET /v1/withdrawals` page by page.
    pub fn withdrawals_paginator(&self, query: ListOrdersQuery) -> Paginator<Withdrawal> {
        Paginator::new(self.clone(), "/v1/withdrawals", query)
    }

    /// Fetch every page of `GET /v1/withdrawals` into one `Vec`.
    pub async fn list_all_withdrawals(&self, query: ListOrdersQuery) -> Result<Vec<Withdrawal>> {
        self.withdrawals_paginator(query).collect_all().await
    }

    /// `POST /v1/withdrawals/:id/cancel` — stop new fills; the unpaid remainder is refunded.
    ///
    /// `409 INVALID_STATE` once the bucket has ended.
    pub async fn cancel_withdrawal(&self, id: &str) -> Result<CancelWithdrawalResponse> {
        let path = format!("/v1/withdrawals/{}/cancel", path_id(id)?);
        self.call(Method::POST, &path, &[], None, true, false).await
    }

    // ── Balances & statement ───────────────────────────────────────────

    /// `GET /v1/balances`.
    pub async fn balances(&self) -> Result<Balances> {
        self.call(Method::GET, "/v1/balances", &[], None, true, true)
            .await
    }

    /// `GET /v1/statement` — ledger rows (newest first) and window totals.
    pub async fn statement(&self, query: &StatementQuery) -> Result<Statement> {
        self.call(
            Method::GET,
            "/v1/statement",
            &query.to_pairs(),
            None,
            true,
            true,
        )
        .await
    }

    // ── Escape hatch ───────────────────────────────────────────────────

    /// Send any signed request and get the JSON back — for endpoints newer
    /// than this crate. `path` starts with `/` (e.g. `/v1/balances`); `query`
    /// pairs are URL-encoded for you. Non-2xx answers are returned as
    /// [`Error::Api`].
    pub async fn request_json<B: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&B>,
    ) -> Result<Value> {
        if !path.starts_with('/') {
            return Err(Error::InvalidInput("path must start with '/'".into()));
        }
        let body = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|e| Error::InvalidInput(e.to_string()))?;
        let pairs: Vec<(&str, String)> = query.iter().map(|(k, v)| (*k, v.to_string())).collect();
        let idempotent = method == Method::GET;
        self.call(method, path, &pairs, body, true, idempotent)
            .await
    }

    // ── Plumbing ───────────────────────────────────────────────────────

    async fn create<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        req: &B,
    ) -> Result<Created<T>> {
        let body = serde_json::to_vec(req).map_err(|e| Error::InvalidInput(e.to_string()))?;
        // Creates are idempotent on merchantRef, so a timeout may be retried.
        let raw = self
            .execute(Method::POST, path, &[], Some(body), true, true)
            .await?;
        if !raw.status.is_success() {
            return Err(api_error(&raw));
        }
        Ok(Created {
            data: decode(raw.status.as_u16(), &raw.body)?,
            replayed: raw.status == StatusCode::OK,
        })
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        signed: bool,
        idempotent: bool,
    ) -> Result<T> {
        let raw = self
            .execute(method, path, query, body, signed, idempotent)
            .await?;
        if !raw.status.is_success() {
            return Err(api_error(&raw));
        }
        decode(raw.status.as_u16(), &raw.body)
    }

    /// Send with retries; returns any HTTP response that is not retryable
    /// (including error statuses) for the caller to interpret.
    async fn execute(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        signed: bool,
        idempotent: bool,
    ) -> Result<RawResponse> {
        let path_and_query = build_path(path, query);
        let url = format!("{}{}", self.inner.base, path_and_query);
        let mut attempt = 0u32;
        loop {
            let result = self
                .send_once(&method, &url, &path_and_query, body.as_deref(), signed)
                .await;
            let retry_in = match &result {
                Ok(raw) if is_retryable_status(raw) => Some(retry_after(&raw.headers)),
                Ok(_) => None,
                Err(Error::Http(e)) if e.is_connect() || (idempotent && e.is_timeout()) => {
                    Some(None)
                }
                Err(_) => None,
            };
            match retry_in {
                Some(hint) if attempt < self.inner.max_retries => {
                    let backoff = self.inner.retry_delay.saturating_mul(1 << attempt.min(16));
                    tokio::time::sleep(hint.unwrap_or(backoff).min(MAX_RETRY_DELAY)).await;
                    attempt += 1;
                }
                _ => return result,
            }
        }
    }

    async fn send_once(
        &self,
        method: &Method,
        url: &str,
        path_and_query: &str,
        body: Option<&[u8]>,
        signed: bool,
    ) -> Result<RawResponse> {
        let mut req = self
            .inner
            .http
            .request(method.clone(), url)
            .header(USER_AGENT, &self.inner.user_agent)
            .header(reqwest::header::ACCEPT, "application/json");
        if signed {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                .to_string();
            let nonce = uuid::Uuid::new_v4().to_string();
            let sig = sign_request(
                &self.inner.api_secret,
                &ts,
                &nonce,
                method.as_str(),
                path_and_query,
                body.unwrap_or_default(),
            );
            req = req
                .header(HEADER_API_KEY, &self.inner.api_key)
                .header(HEADER_TIMESTAMP, ts)
                .header(HEADER_NONCE, nonce)
                .header(HEADER_SIGNATURE, sig);
        }
        if let Some(b) = body.filter(|b| !b.is_empty()) {
            req = req
                .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .body(b.to_vec());
        }
        let resp = req.send().await?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = resp.bytes().await?.to_vec();
        Ok(RawResponse {
            status,
            headers,
            body,
        })
    }
}

/// Pages through a reconciliation feed (`GET /v1/deposits` / `GET /v1/withdrawals`).
///
/// ```no_run
/// # async fn run(client: p2pay::Client) -> Result<(), p2pay::Error> {
/// use p2pay::ListOrdersQuery;
///
/// let mut pages = client.deposits_paginator(ListOrdersQuery::new().limit(200));
/// while let Some(page) = pages.next_page().await? {
///     for d in page.orders {
///         println!("{} {}", d.id, d.status);
///     }
/// }
/// # Ok(()) }
/// ```
pub struct Paginator<T> {
    client: Client,
    path: &'static str,
    query: ListOrdersQuery,
    done: bool,
    _marker: PhantomData<fn() -> T>,
}

impl<T> fmt::Debug for Paginator<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Paginator")
            .field("path", &self.path)
            .field("query", &self.query)
            .field("done", &self.done)
            .finish()
    }
}

impl<T: DeserializeOwned> Paginator<T> {
    fn new(client: Client, path: &'static str, query: ListOrdersQuery) -> Self {
        Paginator {
            client,
            path,
            query,
            done: false,
            _marker: PhantomData,
        }
    }

    /// The next page, or `None` once `hasMore` was false.
    pub async fn next_page(&mut self) -> Result<Option<Page<T>>> {
        if self.done {
            return Ok(None);
        }
        let page: Page<T> = self
            .client
            .call(
                Method::GET,
                self.path,
                &self.query.to_pairs(),
                None,
                true,
                true,
            )
            .await?;
        match (&page.next_cursor, page.has_more) {
            (Some(c), true) => self.query.cursor = Some(c.clone()),
            _ => self.done = true,
        }
        Ok(Some(page))
    }

    /// The cursor the next page will be fetched from — persist it to resume later.
    pub fn cursor(&self) -> Option<&str> {
        self.query.cursor.as_deref()
    }

    /// Fetch all remaining pages.
    pub async fn collect_all(mut self) -> Result<Vec<T>> {
        let mut out = Vec::new();
        while let Some(page) = self.next_page().await? {
            out.extend(page.orders);
        }
        Ok(out)
    }
}

fn build_path(path: &str, query: &[(&str, String)]) -> String {
    if query.is_empty() {
        return path.to_string();
    }
    let qs = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())))
        .finish();
    format!("{path}?{qs}")
}

/// Order ids are UUIDs; refuse anything that could escape the path segment.
fn path_id(id: &str) -> Result<&str> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Ok(id)
    } else {
        Err(Error::InvalidInput(format!("invalid order id: {id:?}")))
    }
}

/// Whether a `409` body refuses the slip itself, rather than the request (`INVALID_STATE`, …).
///
/// The docs name `SLIP_ALREADY_COUNTED` as the `code` in one place and as the
/// error of the `409` in another, so it is recognised in either field.
fn is_slip_rejection(body: &Value) -> bool {
    let field = |k: &str| body.get(k).and_then(Value::as_str);
    field("error") == Some("SLIP_REJECTED")
        || field("error") == Some(SLIP_ALREADY_COUNTED)
        || field("code") == Some(SLIP_ALREADY_COUNTED)
}

fn is_retryable_status(raw: &RawResponse) -> bool {
    raw.status == StatusCode::TOO_MANY_REQUESTS || raw.status == StatusCode::SERVICE_UNAVAILABLE
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let v = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    v.parse::<f64>()
        .ok()
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(Duration::from_secs_f64)
}

fn api_error(raw: &RawResponse) -> Error {
    ApiError::from_response(raw.status.as_u16(), retry_after(&raw.headers), &raw.body).into()
}

fn decode<T: DeserializeOwned>(status: u16, body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|source| Error::Decode {
        status,
        source,
        body: String::from_utf8_lossy(&body[..body.len().min(2048)]).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_building() {
        assert_eq!(build_path("/v1/balances", &[]), "/v1/balances");
        assert_eq!(
            build_path(
                "/v1/deposits",
                &[
                    ("createdFrom", "2026-07-28T11:02:04+07:00".into()),
                    ("limit", "50".into())
                ]
            ),
            "/v1/deposits?createdFrom=2026-07-28T11%3A02%3A04%2B07%3A00&limit=50"
        );
    }

    #[test]
    fn ids_are_checked() {
        assert!(path_id("3a7e0000-ebc7-45b7-a16c-0b3d3e107a7d").is_ok());
        assert!(path_id("").is_err());
        assert!(path_id("../balances").is_err());
        assert!(path_id("a?b").is_err());
    }

    #[test]
    fn builder_validates() {
        assert!(
            Client::builder()
                .api_key("k")
                .api_secret("s")
                .build()
                .is_err()
        );
        assert!(Client::new("ftp://x", "k", "s").is_err());
        assert!(Client::new("https://x", "", "s").is_err());
        let c = Client::new("https://pay.example.com:7788/", "k", "s").unwrap();
        assert_eq!(c.base_url(), "https://pay.example.com:7788");
        assert!(!format!("{c:?}").contains("\"s\""));
    }
}
