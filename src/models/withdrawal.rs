use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::common::Extra;
use crate::enums::{
    BankCode, CloseReason, CreatedVia, DepositStatus, FillMode, MatchStatus, SlipStatus,
    WithdrawalStatus,
};
use crate::money::Baht;

/// Body of `POST /v1/withdrawals`.
///
/// ```
/// use p2pay::{CreateWithdrawal, BankCode};
///
/// let req = CreateWithdrawal::new("wd-1002", 5000, BankCode::Kbank, "1234567890", "Somchai J.")
///     .full_only(Some(2));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWithdrawal {
    /// Your unique reference. Replaying it returns the existing bucket.
    pub merchant_ref: String,
    /// Amount in baht — a whole multiple of ฿100.
    pub amount: Baht,
    /// Payee bank.
    pub bank_code: BankCode,
    /// Payee account number.
    pub account_no: String,
    /// Payee account name.
    pub account_name: String,
    /// Send this bucket's events to a URL of its own. Public `https://` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_url: Option<String>,
    /// `full_only` waits for the whole amount; omit for the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill_mode: Option<FillMode>,
    /// `full_only` only: the most credits the payee's account may receive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_cap: Option<u32>,
}

impl CreateWithdrawal {
    /// The required fields.
    pub fn new(
        merchant_ref: impl Into<String>,
        amount: impl Into<Baht>,
        bank_code: impl Into<BankCode>,
        account_no: impl Into<String>,
        account_name: impl Into<String>,
    ) -> Self {
        CreateWithdrawal {
            merchant_ref: merchant_ref.into(),
            amount: amount.into(),
            bank_code: bank_code.into(),
            account_no: account_no.into(),
            account_name: account_name.into(),
            callback_url: None,
            fill_mode: None,
            size_cap: None,
        }
    }

    /// Set `callbackUrl`.
    pub fn callback_url(mut self, v: impl Into<String>) -> Self {
        self.callback_url = Some(v.into());
        self
    }

    /// Set `fillMode`.
    pub fn fill_mode(mut self, v: impl Into<FillMode>) -> Self {
        self.fill_mode = Some(v.into());
        self
    }

    /// Set `sizeCap` (only valid with `fillMode: "full_only"`).
    pub fn size_cap(mut self, v: u32) -> Self {
        self.size_cap = Some(v);
        self
    }

    /// Shorthand for `fillMode: "full_only"` with an optional `sizeCap`.
    pub fn full_only(mut self, size_cap: Option<u32>) -> Self {
        self.fill_mode = Some(FillMode::FullOnly);
        self.size_cap = size_cap;
        self
    }
}

/// One deposit placed in a bucket (only on `GET /v1/withdrawals/:id`).
///
/// Only payment facts: a bucket may be filled by other merchants' deposits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WithdrawalDeposit {
    /// Deposit id.
    pub id: String,
    /// Baht placed in **this** bucket by that deposit.
    pub amount: Baht,
    /// The deposit's own status.
    #[serde(default)]
    pub status: Option<DepositStatus>,
    /// `reserved` · `verified` · `released` · `late_verified`.
    #[serde(default)]
    pub match_status: Option<MatchStatus>,
    /// The decisive slip; `None` until one is submitted.
    #[serde(default)]
    pub slip_id: Option<String>,
    /// Status of that slip.
    #[serde(default)]
    pub slip_status: Option<SlipStatus>,
    /// The slip's QR text — the proof of transfer.
    #[serde(default)]
    pub slip_payload: Option<String>,
    /// When matched into this bucket.
    #[serde(default)]
    pub matched_at: Option<DateTime<Utc>>,
    /// When the slip verified.
    #[serde(default)]
    pub completed_at: Option<DateTime<Utc>>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A withdrawal bucket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Withdrawal {
    /// Withdrawal id (UUID).
    pub id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// Requested amount in baht.
    pub amount: Baht,
    /// Payee bank.
    #[serde(default)]
    pub bank_code: Option<BankCode>,
    /// Payee account number.
    #[serde(default)]
    pub account_no: Option<String>,
    /// Payee account name.
    #[serde(default)]
    pub account_name: Option<String>,
    /// Amount currently reserved by deposits in transfer.
    #[serde(default)]
    pub reserved_amount: Option<Baht>,
    /// Amount verified so far.
    #[serde(default)]
    pub filled_amount: Option<Baht>,
    /// Deposits placed in the bucket.
    #[serde(default)]
    pub deposit_count: Option<u32>,
    /// `full_only` size cap.
    #[serde(default)]
    pub size_cap: Option<u32>,
    /// Refund churn amount.
    #[serde(default)]
    pub refund_amt: Option<Baht>,
    /// Refund churn count.
    #[serde(default)]
    pub refund_cnt: Option<u32>,
    /// `standard` or `full_only`.
    #[serde(default)]
    pub fill_mode: Option<FillMode>,
    /// How many times the bucket reopened.
    #[serde(default)]
    pub reopen_count: Option<u32>,
    /// Smallest deposit the bucket currently accepts.
    #[serde(default)]
    pub min_slip_amount: Option<Baht>,
    /// Where the bucket stands.
    pub status: WithdrawalStatus,
    /// Why it closed.
    #[serde(default)]
    pub close_reason: Option<CloseReason>,
    /// End of the WAITING window.
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// Which interface created the order.
    #[serde(default, alias = "createdVia")]
    pub created_via: Option<CreatedVia>,
    /// Whether this order sends webhooks.
    #[serde(default, alias = "notifyCallbacks")]
    pub notify_callbacks: Option<bool>,
    /// Creation time.
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    /// Last update time.
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    /// Every deposit placed in the bucket (only on `GET /v1/withdrawals/:id`).
    #[serde(default)]
    pub deposits: Vec<WithdrawalDeposit>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Response of `POST /v1/withdrawals/:id/cancel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelWithdrawalResponse {
    /// Current status (`closing`, `hold`, or a final status).
    pub status: WithdrawalStatus,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}
