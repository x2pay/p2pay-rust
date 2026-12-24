//! Webhook verification and typed event payloads.
//!
//! Each event is one `POST` to your callback URL with headers
//! `x-p2pay-timestamp` (Unix seconds), `x-p2pay-signature` and
//! `x-p2pay-attempt` (1-based), signed as:
//!
//! ```text
//! signature = HMAC_SHA256(apiSecret, `${timestamp}.${body}`)
//! ```
//!
//! ```
//! use p2pay::webhook::{WebhookVerifier, EventData};
//!
//! # fn handle(timestamp: &str, signature: &str, body: &[u8]) -> Result<(), p2pay::webhook::WebhookError> {
//! let verifier = WebhookVerifier::new("your-api-secret");
//! let event = verifier.verify_and_parse(timestamp, signature, body)?;
//! // Events may arrive more than once and out of order — dedupe on `event.id`.
//! match event.data()? {
//!     EventData::DepositCompleted(d) => { /* credit d.deposit_id, d.amount */ }
//!     EventData::DepositMatched(d) => { /* show d.destination until d.pay_before */ }
//!     EventData::WithdrawalClosed(w) => { /* w.status, w.filled_amount, w.refunded_amount */ }
//!     _ => {}
//! }
//! # Ok(()) }
//! ```
//!
//! Answer any `2xx` to stop retries; anything else is retried
//! 1 m → 5 m → 15 m → 1 h → 4 h → 12 h (7 attempts).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::enums::{CloseReason, DepositStatus, EventType, WithdrawalStatus};
use crate::models::{BankAccount, Extra, Payer};
use crate::money::Baht;
use crate::signing::{hmac_hex, verify_hmac_hex};

/// Header carrying the webhook timestamp (Unix seconds).
pub const HEADER_TIMESTAMP: &str = "x-p2pay-timestamp";
/// Header carrying the webhook signature.
pub const HEADER_SIGNATURE: &str = "x-p2pay-signature";
/// Header carrying the 1-based delivery attempt.
pub const HEADER_ATTEMPT: &str = "x-p2pay-attempt";

/// Default allowed clock difference for webhook timestamps.
pub const DEFAULT_TOLERANCE: Duration = Duration::from_secs(300);

/// Why a webhook was refused.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WebhookError {
    /// A required header is absent.
    #[error("missing header {0}")]
    MissingHeader(&'static str),
    /// The timestamp is not an integer.
    #[error("invalid timestamp header")]
    InvalidTimestamp,
    /// The timestamp is outside the tolerance.
    #[error("timestamp outside tolerance ({skew_secs}s skew)")]
    StaleTimestamp {
        /// Absolute difference from local time.
        skew_secs: u64,
    },
    /// The signature does not match.
    #[error("invalid signature")]
    InvalidSignature,
    /// The body is not a valid event.
    #[error("invalid webhook body: {0}")]
    InvalidBody(#[from] serde_json::Error),
}

/// Verifies and parses webhooks signed with your API secret.
#[derive(Clone)]
pub struct WebhookVerifier {
    secret: Vec<u8>,
    tolerance: Option<Duration>,
}

impl std::fmt::Debug for WebhookVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookVerifier")
            .field("secret", &"<redacted>")
            .field("tolerance", &self.tolerance)
            .finish()
    }
}

impl WebhookVerifier {
    /// A verifier with the default ±300 s timestamp tolerance.
    pub fn new(api_secret: impl AsRef<[u8]>) -> Self {
        WebhookVerifier {
            secret: api_secret.as_ref().to_vec(),
            tolerance: Some(DEFAULT_TOLERANCE),
        }
    }

    /// Change the timestamp tolerance; `None` disables the staleness check
    /// (useful for replaying stored events in tests — not in production).
    pub fn with_tolerance(mut self, tolerance: Option<Duration>) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// Check the signature and timestamp against the raw body bytes.
    ///
    /// Pass the body **exactly as received** — do not re-serialize parsed JSON.
    pub fn verify(
        &self,
        timestamp: &str,
        signature: &str,
        body: &[u8],
    ) -> Result<(), WebhookError> {
        self.verify_at(timestamp, signature, body, SystemTime::now())
    }

    /// [`verify`](Self::verify) against a given "now" (for tests).
    pub fn verify_at(
        &self,
        timestamp: &str,
        signature: &str,
        body: &[u8],
        now: SystemTime,
    ) -> Result<(), WebhookError> {
        let ts: i64 = timestamp
            .trim()
            .parse()
            .map_err(|_| WebhookError::InvalidTimestamp)?;
        let mut msg = Vec::with_capacity(timestamp.len() + 1 + body.len());
        msg.extend_from_slice(timestamp.trim().as_bytes());
        msg.push(b'.');
        msg.extend_from_slice(body);
        if !verify_hmac_hex(&self.secret, &msg, signature) {
            return Err(WebhookError::InvalidSignature);
        }
        if let Some(tol) = self.tolerance {
            let now = now
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let skew = now.abs_diff(ts);
            if skew > tol.as_secs() {
                return Err(WebhookError::StaleTimestamp { skew_secs: skew });
            }
        }
        Ok(())
    }

    /// Verify, then parse the body into a [`WebhookEvent`].
    pub fn verify_and_parse(
        &self,
        timestamp: &str,
        signature: &str,
        body: &[u8],
    ) -> Result<WebhookEvent, WebhookError> {
        self.verify(timestamp, signature, body)?;
        Ok(serde_json::from_slice(body)?)
    }

    /// Verify using a header map (`x-p2pay-timestamp`, `x-p2pay-signature`), then parse.
    ///
    /// Works with `http::HeaderMap` as used by axum, hyper, reqwest, …
    pub fn verify_headers(
        &self,
        headers: &reqwest::header::HeaderMap,
        body: &[u8],
    ) -> Result<WebhookEvent, WebhookError> {
        let get = |name: &'static str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .ok_or(WebhookError::MissingHeader(name))
        };
        self.verify_and_parse(get(HEADER_TIMESTAMP)?, get(HEADER_SIGNATURE)?, body)
    }

    /// Sign a body the way P2Pay does — for building test fixtures.
    pub fn sign(&self, timestamp: &str, body: &[u8]) -> String {
        let mut msg = Vec::with_capacity(timestamp.len() + 1 + body.len());
        msg.extend_from_slice(timestamp.as_bytes());
        msg.push(b'.');
        msg.extend_from_slice(body);
        hmac_hex(&self.secret, &msg)
    }
}

/// Read the 1-based delivery attempt from `x-p2pay-attempt`.
pub fn attempt(headers: &reqwest::header::HeaderMap) -> Option<u32> {
    headers
        .get(HEADER_ATTEMPT)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// A webhook envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookEvent {
    /// Event id — dedupe on it.
    pub id: String,
    /// Full name, e.g. `deposit.matched`.
    pub event: EventType,
    /// The part before the dot: `deposit`, `withdrawal`, `topup`.
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    /// The part after the dot — what just happened.
    #[serde(default)]
    pub status: Option<String>,
    /// When the event was recorded.
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    /// Event payload; see [`data`](Self::data) for a typed view.
    #[serde(default)]
    pub data: Value,
}

impl WebhookEvent {
    /// Parse a body without verifying it (verify first in production).
    pub fn from_slice(body: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(body)
    }

    /// Typed view of `data`, chosen by `event`.
    pub fn data(&self) -> Result<EventData, serde_json::Error> {
        let d = || self.data.clone();
        Ok(match &self.event {
            EventType::DepositMatched => EventData::DepositMatched(serde_json::from_value(d())?),
            EventType::DepositMerchantRouted => {
                EventData::DepositMerchantRouted(serde_json::from_value(d())?)
            }
            EventType::DepositCompleted => {
                EventData::DepositCompleted(serde_json::from_value(d())?)
            }
            EventType::DepositSlipRejected => {
                EventData::DepositSlipRejected(serde_json::from_value(d())?)
            }
            EventType::DepositSlipUndecided => {
                EventData::DepositSlipUndecided(serde_json::from_value(d())?)
            }
            EventType::DepositSlipPartial => {
                EventData::DepositSlipPartial(serde_json::from_value(d())?)
            }
            EventType::DepositExpired => EventData::DepositExpired(serde_json::from_value(d())?),
            EventType::DepositCancelled => {
                EventData::DepositCancelled(serde_json::from_value(d())?)
            }
            EventType::WithdrawalFilled => {
                EventData::WithdrawalFilled(serde_json::from_value(d())?)
            }
            EventType::WithdrawalHeld => EventData::WithdrawalHeld(serde_json::from_value(d())?),
            EventType::WithdrawalClosed => {
                EventData::WithdrawalClosed(serde_json::from_value(d())?)
            }
            EventType::WithdrawalReopened => {
                EventData::WithdrawalReopened(serde_json::from_value(d())?)
            }
            EventType::TopupCredited => EventData::TopupCredited(serde_json::from_value(d())?),
            EventType::TopupRejected => EventData::TopupRejected(serde_json::from_value(d())?),
            EventType::Other(_) => EventData::Unknown(d()),
        })
    }
}

// Terminal events imply their status, so a payload without `status` still
// parses. Events that leave the deposit open (`matched`, `slip_*`, …) do not
// get a default: their status cannot be inferred from the event name.
fn completed() -> DepositStatus {
    DepositStatus::Completed
}
fn expired() -> DepositStatus {
    DepositStatus::Expired
}
fn cancelled() -> DepositStatus {
    DepositStatus::Cancelled
}

/// Typed event payloads.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum EventData {
    /// `deposit.matched` — carries the destination to show your user.
    DepositMatched(DepositDestinationData),
    /// `deposit.merchant_routed` — another receiving account; `status` may still be `pending`.
    DepositMerchantRouted(DepositDestinationData),
    /// `deposit.completed` — settled.
    DepositCompleted(DepositCompletedData),
    /// `deposit.slip_rejected` — not terminal; the deposit stays payable.
    DepositSlipRejected(DepositSlipData),
    /// `deposit.slip_undecided` — under review, not a failure.
    DepositSlipUndecided(DepositSlipData),
    /// `deposit.slip_partial` — counted but short. Not a payment confirmation.
    DepositSlipPartial(DepositSlipPartialData),
    /// `deposit.expired`.
    DepositExpired(DepositExpiredData),
    /// `deposit.cancelled`.
    DepositCancelled(DepositCancelledData),
    /// `withdrawal.filled` — every verified fill.
    WithdrawalFilled(WithdrawalFilledData),
    /// `withdrawal.held` — frozen awaiting an operator. Not terminal.
    WithdrawalHeld(WithdrawalHeldData),
    /// `withdrawal.closed` — terminal.
    WithdrawalClosed(WithdrawalClosedData),
    /// `withdrawal.reopened` — back to WAITING. Not terminal.
    WithdrawalReopened(WithdrawalReopenedData),
    /// `topup.credited`.
    TopupCredited(TopupCreditedData),
    /// `topup.rejected`.
    TopupRejected(TopupRejectedData),
    /// An event this crate does not know.
    Unknown(Value),
}

/// `deposit.matched` / `deposit.merchant_routed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositDestinationData {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// Where the deposit now stands.
    pub status: DepositStatus,
    /// Amount in baht.
    #[serde(default)]
    pub amount: Option<Baht>,
    /// The account the payer must transfer to.
    #[serde(default)]
    pub destination: Option<BankAccount>,
    /// Transfer deadline.
    #[serde(default)]
    pub pay_before: Option<DateTime<Utc>>,
    /// The payer you declared.
    #[serde(default)]
    pub payer: Option<Payer>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `deposit.completed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositCompletedData {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// `completed` (assumed when the server omits it: the event itself says so).
    #[serde(default = "completed")]
    pub status: DepositStatus,
    /// Amount credited, in baht.
    #[serde(default)]
    pub amount: Option<Baht>,
    /// The bank's transaction reference.
    #[serde(default)]
    pub trans_ref: Option<String>,
    /// `true` when the money landed in your own account.
    #[serde(default)]
    pub merchant_routed: Option<bool>,
    /// The payer you declared.
    #[serde(default)]
    pub payer: Option<Payer>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `deposit.slip_rejected` / `deposit.slip_undecided`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositSlipData {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// Where the deposit stands (still payable).
    pub status: DepositStatus,
    /// Human-readable reason (rejected) or the provider's verbatim answer (undecided).
    #[serde(default)]
    pub reason: Option<String>,
    /// The payer you declared.
    #[serde(default)]
    pub payer: Option<Payer>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `deposit.slip_partial`. Deduplicate on `slip_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositSlipPartialData {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// Still `waiting_transfer` / `merchant_routed`.
    pub status: DepositStatus,
    /// The order amount.
    #[serde(default)]
    pub amount: Option<Baht>,
    /// Everything counted so far, this slip included.
    #[serde(default)]
    pub received_amount: Option<Baht>,
    /// Still owed.
    #[serde(default)]
    pub remaining_amount: Option<Baht>,
    /// The counted slip — the idempotency key.
    #[serde(default)]
    pub slip_id: Option<String>,
    /// The bank's reference for this transfer.
    #[serde(default)]
    pub trans_ref: Option<String>,
    /// Transfer deadline for the rest.
    #[serde(default)]
    pub pay_before: Option<DateTime<Utc>>,
    /// The payer you declared.
    #[serde(default)]
    pub payer: Option<Payer>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `deposit.expired`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositExpiredData {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// `expired` (assumed when the server omits it: the event itself says so).
    #[serde(default = "expired")]
    pub status: DepositStatus,
    /// `true` when it was paying your own account.
    #[serde(default)]
    pub merchant_routed: Option<bool>,
    /// When the no-show ban ends, if one was earned.
    #[serde(default)]
    pub payer_banned_until: Option<DateTime<Utc>>,
    /// Present only when an operator ended the order by hand.
    #[serde(default)]
    pub reason: Option<String>,
    /// The payer you declared.
    #[serde(default)]
    pub payer: Option<Payer>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `deposit.cancelled`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositCancelledData {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// `cancelled` (assumed when the server omits it: the event itself says so).
    #[serde(default = "cancelled")]
    pub status: DepositStatus,
    /// When the ban ends, if the cancel earned one.
    #[serde(default)]
    pub payer_banned_until: Option<DateTime<Utc>>,
    /// The payer you declared.
    #[serde(default)]
    pub payer: Option<Payer>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `withdrawal.filled`. `status` is the **bucket's** state (a partial fill still reads `open`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalFilledData {
    /// Withdrawal id.
    pub withdrawal_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// The bucket's state.
    pub status: WithdrawalStatus,
    /// This fill.
    pub fill_amount: Baht,
    /// Filled so far.
    pub filled_amount: Baht,
    /// The bucket's total.
    pub total_amount: Baht,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `withdrawal.held`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalHeldData {
    /// Withdrawal id.
    pub withdrawal_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// `hold`.
    pub status: WithdrawalStatus,
    /// Amount waiting on the operator's decision.
    pub hold_amount: Baht,
    /// Filled so far.
    #[serde(default)]
    pub filled_amount: Option<Baht>,
    /// The bucket's total.
    #[serde(default)]
    pub total_amount: Option<Baht>,
    /// Why it is held.
    #[serde(default)]
    pub reason: Option<String>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Refund churn on a closed bucket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefundChurn {
    /// Amount.
    pub amount: Baht,
    /// Count.
    pub count: u32,
}

/// `withdrawal.closed` — terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalClosedData {
    /// Withdrawal id.
    pub withdrawal_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// `completed` · `completed_partial` · `cancelled`.
    pub status: WithdrawalStatus,
    /// Why it closed.
    #[serde(default)]
    pub close_reason: Option<CloseReason>,
    /// Paid to the payee.
    pub filled_amount: Baht,
    /// Refunded to your available balance.
    pub refunded_amount: Baht,
    /// Always 0 here.
    #[serde(default)]
    pub hold_amount: Option<Baht>,
    /// Refund churn.
    #[serde(default)]
    pub refund_churn: Option<RefundChurn>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `withdrawal.reopened`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalReopenedData {
    /// Withdrawal id.
    pub withdrawal_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// `open`.
    pub status: WithdrawalStatus,
    /// Reopen attempt, from 1.
    pub attempt: u32,
    /// Still to raise.
    pub remaining_amount: Baht,
    /// End of the new WAITING window.
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `topup.credited` — USDT converted at the locked rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopupCreditedData {
    /// Top-up id.
    pub topup_id: String,
    /// `credited`.
    pub status: String,
    /// Which balance was credited (`fee`, …).
    #[serde(default)]
    pub target: Option<String>,
    /// THB credited.
    pub thb_credit: Baht,
    /// Top-up fee.
    #[serde(default)]
    pub topup_fee: Option<Baht>,
    /// Platform spread, basis points.
    #[serde(default)]
    pub profit_bps: Option<i64>,
    /// Applied rate × 1,000,000 (THB per USDT).
    #[serde(default)]
    pub rate_micros: Option<i64>,
    /// Market rate × 1,000,000.
    #[serde(default)]
    pub market_rate_micros: Option<i64>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `topup.rejected`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopupRejectedData {
    /// Top-up id.
    pub topup_id: String,
    /// `rejected`.
    pub status: String,
    /// Why.
    #[serde(default)]
    pub reason: Option<String>,
    /// Any other fields.
    #[serde(flatten)]
    pub extra: Extra,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        // printf '%s' '1785211324.{"id":"cb_1","event":"deposit.completed"}' | openssl dgst -sha256 -hmac sk_test
        let v = WebhookVerifier::new("sk_test");
        let body = br#"{"id":"cb_1","event":"deposit.completed"}"#;
        assert_eq!(
            v.sign("1785211324", body),
            "d7608bb1d5c3ff51a0e6a24e492893c1c74ec564e7e8d0baa18bf0769eee9363"
        );
    }

    #[test]
    fn verify_checks_signature_and_age() {
        let v = WebhookVerifier::new("sk_test");
        let body = br#"{"id":"cb_1","event":"deposit.completed"}"#;
        let ts = 1_785_211_324u64;
        let now = UNIX_EPOCH + Duration::from_secs(ts + 10);
        let sig = v.sign(&ts.to_string(), body);
        v.verify_at(&ts.to_string(), &sig, body, now).unwrap();
        assert!(matches!(
            v.verify_at(&ts.to_string(), &sig, b"tampered", now),
            Err(WebhookError::InvalidSignature)
        ));
        let late = UNIX_EPOCH + Duration::from_secs(ts + 301);
        assert!(matches!(
            v.verify_at(&ts.to_string(), &sig, body, late),
            Err(WebhookError::StaleTimestamp { skew_secs: 301 })
        ));
        let lenient = v.clone().with_tolerance(None);
        lenient
            .verify_at(&ts.to_string(), &sig, body, late)
            .unwrap();
        assert!(matches!(
            v.verify_at("abc", &sig, body, now),
            Err(WebhookError::InvalidTimestamp)
        ));
    }
}
