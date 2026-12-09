//! Error types.

use std::fmt;
use std::time::Duration;

use serde_json::Value;

use crate::enums::ErrorCode;
use crate::models::{AppealFields, Deposit};

/// Everything a client call can fail with.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The server answered with an error body (`{ "error": "<CODE>", … }`).
    #[error(transparent)]
    Api(#[from] Box<ApiError>),
    /// Transport failure: DNS, TLS, connection, timeout.
    #[error("http transport error: {0}")]
    Http(#[from] reqwest::Error),
    /// The server answered 2xx but the body did not parse.
    #[error("could not decode {status} response: {source}; body: {body}")]
    Decode {
        /// HTTP status.
        status: u16,
        /// The parse error.
        #[source]
        source: serde_json::Error,
        /// The raw body (truncated to 2 KB).
        body: String,
    },
    /// Invalid configuration or argument (bad base URL, empty id, …).
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

impl Error {
    /// The API error, when this is one.
    pub fn api(&self) -> Option<&ApiError> {
        match self {
            Error::Api(e) => Some(e),
            _ => None,
        }
    }

    /// The API error code, when this is an API error.
    pub fn code(&self) -> Option<&ErrorCode> {
        self.api().map(|e| &e.code)
    }

    /// `true` when retrying the same request later may succeed: rate limits,
    /// maintenance, `BUSY`, and transport timeouts / connection failures.
    /// Creates are idempotent on `merchantRef`, so they are safe to retry.
    pub fn is_retryable(&self) -> bool {
        match self {
            Error::Api(e) => e.is_retryable(),
            Error::Http(e) => e.is_timeout() || e.is_connect(),
            _ => false,
        }
    }
}

/// An error answer from the API.
///
/// Besides `error` / `message`, some codes carry extra data, exposed here:
/// - `VALIDATION`: [`issues`](Self::issues)
/// - `PAYER_HAS_OPEN_DEPOSIT`: your open [`deposit`](Self::deposit) (and
///   [`pay_url`](Self::pay_url) on the hosted route) — absent when the open
///   deposit belongs to another merchant
/// - `INVALID_APPEAL`: [`fields`](Self::fields)
/// - `SLIP_REJECTED`: [`slip_id`](Self::slip_id)
/// - `BUSY` / `RATE_LIMITED`: [`retry_after`](Self::retry_after)
#[derive(Debug, Clone)]
pub struct ApiError {
    /// HTTP status.
    pub status: u16,
    /// Machine-readable code (`error`).
    pub code: ErrorCode,
    /// Human-readable message.
    pub message: Option<String>,
    /// `VALIDATION`: the failing fields, as sent by the server.
    pub issues: Option<Value>,
    /// `INVALID_APPEAL`: which fields are `REQUIRED` / `INVALID`.
    pub fields: Option<AppealFields>,
    /// `PAYER_HAS_OPEN_DEPOSIT`: the open deposit, when it is yours.
    pub deposit: Option<Box<Deposit>>,
    /// `PAYER_HAS_OPEN_DEPOSIT` on `POST /v1/deposits/url`: that order's page.
    pub pay_url: Option<String>,
    /// `SLIP_REJECTED`: the slip id.
    pub slip_id: Option<String>,
    /// The `Retry-After` header, when sent.
    pub retry_after: Option<Duration>,
    /// The whole error body.
    pub body: Value,
}

impl ApiError {
    pub(crate) fn from_response(status: u16, retry_after: Option<Duration>, raw: &[u8]) -> Self {
        let body: Value = serde_json::from_slice(raw).unwrap_or_else(|_| {
            Value::String(String::from_utf8_lossy(&raw[..raw.len().min(2048)]).into_owned())
        });
        let get_str = |k: &str| body.get(k).and_then(Value::as_str).map(str::to_string);
        let code = get_str("error")
            .map(ErrorCode::from)
            .unwrap_or_else(|| ErrorCode::Other(format!("HTTP_{status}")));
        let message = get_str("message").or_else(|| body.as_str().map(str::to_string));
        ApiError {
            status,
            code,
            message,
            issues: body.get("issues").cloned(),
            fields: body
                .get("fields")
                .and_then(|v| serde_json::from_value(v.clone()).ok()),
            deposit: body
                .get("deposit")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .map(Box::new),
            pay_url: get_str("payUrl"),
            slip_id: get_str("slipId"),
            retry_after,
            body,
        }
    }

    /// `true` when the same request may succeed later.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.code,
            ErrorCode::RateLimited | ErrorCode::Maintenance | ErrorCode::Busy
        ) || self.status == 429
            || self.status == 503
    }

    /// `true` for the 401 authentication failures.
    pub fn is_auth_error(&self) -> bool {
        self.status == 401
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P2Pay API error {} {}", self.status, self.code)?;
        if let Some(m) = &self.message {
            write!(f, ": {m}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ApiError {}

impl From<ApiError> for Error {
    fn from(e: ApiError) -> Self {
        Error::Api(Box::new(e))
    }
}

/// Result alias for this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;
