use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::common::{BankAccount, Extra};
use crate::enums::{
    AppealBlocked, AppealResult, BankCode, CreatedVia, DepositStatus, FieldIssue, NameCheck,
    PayTheme, SlipStatus,
};
use crate::money::Baht;

/// Body of `POST /v1/deposits`.
///
/// ```
/// use p2pay::{CreateDeposit, BankCode, PayTheme};
///
/// let req = CreateDeposit::new("dep-2002", 100, BankCode::Scb, "9876543210")
///     .payer_name("Suda K.")
///     .pay_theme(PayTheme::Halo);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDeposit {
    /// Your unique reference. Replaying it returns the existing deposit.
    pub merchant_ref: String,
    /// Amount in baht — a whole multiple of ฿100, minimum ฿20.
    pub amount: Baht,
    /// Bank the user will transfer **from**.
    pub payer_bank_code: BankCode,
    /// Account the user will transfer from. Slip verification checks it.
    pub payer_account_no: String,
    /// Payer account holder name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payer_name: Option<String>,
    /// Send this deposit's events to a URL of its own. Public `https://` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_url: Option<String>,
    /// Hosted-page palette for this order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_theme: Option<PayTheme>,
}

impl CreateDeposit {
    /// The required fields. `amount` takes anything convertible to [`Baht`]
    /// (`100`, `Baht::from_baht(100)`, …).
    pub fn new(
        merchant_ref: impl Into<String>,
        amount: impl Into<Baht>,
        payer_bank_code: impl Into<BankCode>,
        payer_account_no: impl Into<String>,
    ) -> Self {
        CreateDeposit {
            merchant_ref: merchant_ref.into(),
            amount: amount.into(),
            payer_bank_code: payer_bank_code.into(),
            payer_account_no: payer_account_no.into(),
            payer_name: None,
            callback_url: None,
            pay_theme: None,
        }
    }

    /// Set `payerName`.
    pub fn payer_name(mut self, v: impl Into<String>) -> Self {
        self.payer_name = Some(v.into());
        self
    }

    /// Set `callbackUrl`.
    pub fn callback_url(mut self, v: impl Into<String>) -> Self {
        self.callback_url = Some(v.into());
        self
    }

    /// Set `payTheme`.
    pub fn pay_theme(mut self, v: impl Into<PayTheme>) -> Self {
        self.pay_theme = Some(v.into());
        self
    }

    /// Turn this into a `POST /v1/deposits/url` body.
    pub fn with_redirect_url(self, redirect_url: impl Into<String>) -> CreateDepositUrl {
        CreateDepositUrl {
            deposit: self,
            redirect_url: Some(redirect_url.into()),
        }
    }
}

/// Body of `POST /v1/deposits/url`: a [`CreateDeposit`] plus `redirectUrl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDepositUrl {
    /// The deposit itself.
    #[serde(flatten)]
    pub deposit: CreateDeposit,
    /// Where the hosted page sends the payer once the deposit completes.
    /// `http(s)` only; never fetched by the server.
    #[serde(skip_serializing_if = "Option::is_none", alias = "returnUrl")]
    pub redirect_url: Option<String>,
}

impl From<CreateDeposit> for CreateDepositUrl {
    fn from(deposit: CreateDeposit) -> Self {
        CreateDepositUrl {
            deposit,
            redirect_url: None,
        }
    }
}

/// A deposit, as returned by create, `GET /v1/deposits/:id` and the list feed.
///
/// Most fields are optional because the server omits some of them in some
/// places (e.g. the open deposit attached to a `PAYER_HAS_OPEN_DEPOSIT` error).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Deposit {
    /// Deposit id (UUID).
    pub id: String,
    /// Your reference (`PORTAL-…` for portal orders your staff created).
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// Amount in baht.
    pub amount: Baht,
    /// Where the deposit stands.
    pub status: DepositStatus,
    /// The bucket, once matched.
    #[serde(default)]
    pub withdrawal_id: Option<String>,
    /// Destination bank — show it to your user.
    #[serde(default)]
    pub dest_bank_code: Option<BankCode>,
    /// Destination account number.
    #[serde(default)]
    pub dest_account_no: Option<String>,
    /// Destination account name.
    #[serde(default)]
    pub dest_account_name: Option<String>,
    /// Destination, for deposits given a receiving account other than a matched bucket.
    #[serde(default)]
    pub destination: Option<BankAccount>,
    /// Deadline for the transfer itself; `None` until a destination is assigned.
    #[serde(default, rename = "payBefore")]
    pub pay_before: Option<DateTime<Utc>>,
    /// When the deposit gives up waiting for a bucket (not the transfer deadline).
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// Payer bank, as declared.
    #[serde(default)]
    pub payer_bank_code: Option<BankCode>,
    /// Payer account number, as declared.
    #[serde(default)]
    pub payer_account_no: Option<String>,
    /// Payer name, as declared.
    #[serde(default)]
    pub payer_name: Option<String>,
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
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Deposit {
    /// The account the payer must transfer to, when one is assigned.
    ///
    /// Reads the flat `dest_*` fields, falling back to `destination`.
    pub fn destination_account(&self) -> Option<BankAccount> {
        match (&self.dest_bank_code, &self.dest_account_no) {
            (Some(bank), Some(no)) => Some(BankAccount {
                bank_code: bank.clone(),
                account_no: no.clone(),
                account_name: self.dest_account_name.clone(),
            }),
            _ => self.destination.clone(),
        }
    }
}

/// Response of `POST /v1/deposits/url`: the deposit plus its hosted page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DepositWithPayUrl {
    /// The deposit.
    #[serde(flatten)]
    pub deposit: Deposit,
    /// The hosted payment page — a bearer for this one order.
    #[serde(rename = "payUrl")]
    pub pay_url: String,
}

/// Response of `POST /v1/deposits/:id/cancel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelDepositResponse {
    /// The deposit's status after the cancel.
    pub status: DepositStatus,
    /// When the payer's no-show ban ends; absent when the cancel earned none.
    #[serde(default)]
    pub payer_banned_until: Option<DateTime<Utc>>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Body of `POST /v1/deposits/:id/slip` — send **exactly one** of the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubmitSlip {
    /// Base64 PNG/JPEG of the slip (max 3 MB). A `data:image/…;base64,`
    /// prefix is accepted.
    #[serde(rename = "image")]
    Image(String),
    /// The QR text you decoded yourself.
    #[serde(rename = "payload")]
    Payload(String),
}

impl SubmitSlip {
    /// Slip image from raw PNG/JPEG bytes (base64-encoded for you).
    pub fn image_bytes(bytes: impl AsRef<[u8]>) -> Self {
        use base64::Engine as _;
        SubmitSlip::Image(base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    /// Slip image already base64-encoded (optionally with a data-URL prefix).
    pub fn image_base64(b64: impl Into<String>) -> Self {
        SubmitSlip::Image(b64.into())
    }

    /// QR payload text read from the slip.
    pub fn payload(qr: impl Into<String>) -> Self {
        SubmitSlip::Payload(qr.into())
    }
}

/// Raw body of a slip-submit response (`200`, `202`, or `409 SLIP_REJECTED`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlipResponse {
    /// The slip id. Deduplicate `deposit.slip_partial` webhooks on it.
    #[serde(default)]
    pub slip_id: Option<String>,
    /// Slip status (`verified`, `partial`, `verifying`, `review`).
    #[serde(default)]
    pub status: Option<SlipStatus>,
    /// The deposit's status after this slip.
    #[serde(default)]
    pub deposit_status: Option<DepositStatus>,
    /// Whether the slip arrived late.
    #[serde(default)]
    pub late: Option<bool>,
    /// Partial: the order amount.
    #[serde(default)]
    pub amount: Option<Baht>,
    /// Partial: everything counted so far.
    #[serde(default)]
    pub received_amount: Option<Baht>,
    /// Partial: still owed.
    #[serde(default)]
    pub remaining_amount: Option<Baht>,
    /// Review: the operator case.
    #[serde(default)]
    pub review_case_id: Option<String>,
    /// Review: why the provider's answer could not be read as a verdict.
    #[serde(default)]
    pub reason: Option<String>,
    /// Rejected: error code (`SLIP_REJECTED`).
    #[serde(default)]
    pub error: Option<String>,
    /// Rejected: why.
    #[serde(default)]
    pub message: Option<String>,
    /// Rejected: finer reason code, e.g. `SLIP_ALREADY_COUNTED`.
    #[serde(default)]
    pub code: Option<String>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Outcome of submitting a slip.
///
/// A rejected slip (`409 SLIP_REJECTED`) is returned here as
/// [`SlipOutcome::Rejected`] rather than as an error: the deposit stays
/// payable and the payer may submit another slip.
///
/// **Only [`SlipOutcome::Verified`] (or the `deposit.completed` webhook)
/// means paid.**
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SlipOutcome {
    /// `200 verified` — settled.
    Verified {
        /// Slip id.
        slip_id: String,
        /// Deposit status (normally `completed`).
        deposit_status: Option<DepositStatus>,
        /// Whether the slip was late.
        late: bool,
    },
    /// `200 partial` — counted, not complete. Do **not** release goods.
    Partial {
        /// Slip id (dedupe key against `deposit.slip_partial`).
        slip_id: String,
        /// Deposit status (still `waiting_transfer` / `merchant_routed`).
        deposit_status: Option<DepositStatus>,
        /// The order amount.
        amount: Option<Baht>,
        /// Everything counted so far.
        received_amount: Option<Baht>,
        /// Still owed.
        remaining_amount: Option<Baht>,
    },
    /// `409 SLIP_REJECTED` — not accepted; the deposit is still payable.
    Rejected {
        /// Slip id, when one was recorded.
        slip_id: Option<String>,
        /// Deposit status (still payable).
        deposit_status: Option<DepositStatus>,
        /// Human-readable reason.
        message: Option<String>,
        /// Finer code, e.g. `SLIP_ALREADY_COUNTED`.
        code: Option<String>,
    },
    /// `202 verifying` — the outcome arrives by webhook.
    Verifying {
        /// Slip id.
        slip_id: String,
    },
    /// `202 review` — held for an operator. Not a rejection.
    Review {
        /// Slip id.
        slip_id: String,
        /// Operator case id, when one was opened.
        review_case_id: Option<String>,
        /// Provider answer that could not be read as a verdict.
        reason: Option<String>,
    },
    /// A shape this crate does not recognise.
    Unknown {
        /// HTTP status.
        http_status: u16,
        /// Parsed body.
        response: SlipResponse,
    },
}

impl SlipOutcome {
    pub(crate) fn from_response(http_status: u16, r: SlipResponse) -> Self {
        let slip_id = r.slip_id.clone();
        if http_status == 409 {
            // `SLIP_ALREADY_COUNTED` may come as the error itself; report it as
            // the finer code either way.
            let code = r.code.or(r.error.filter(|e| e != "SLIP_REJECTED"));
            return SlipOutcome::Rejected {
                slip_id,
                deposit_status: r.deposit_status,
                message: r.message,
                code,
            };
        }
        match (&r.status, slip_id) {
            (Some(SlipStatus::Verified), Some(slip_id)) => SlipOutcome::Verified {
                slip_id,
                deposit_status: r.deposit_status,
                late: r.late.unwrap_or(false),
            },
            (Some(SlipStatus::Partial), Some(slip_id)) => SlipOutcome::Partial {
                slip_id,
                deposit_status: r.deposit_status,
                amount: r.amount,
                received_amount: r.received_amount,
                remaining_amount: r.remaining_amount,
            },
            (Some(SlipStatus::Verifying), Some(slip_id)) => SlipOutcome::Verifying { slip_id },
            (Some(SlipStatus::Review), Some(slip_id)) => SlipOutcome::Review {
                slip_id,
                review_case_id: r.review_case_id,
                reason: r.reason,
            },
            (Some(SlipStatus::Rejected), slip_id) => SlipOutcome::Rejected {
                slip_id,
                deposit_status: r.deposit_status,
                message: r.message.or(r.reason),
                code: r.code,
            },
            _ => SlipOutcome::Unknown {
                http_status,
                response: r,
            },
        }
    }

    /// The slip id, when the server returned one.
    pub fn slip_id(&self) -> Option<&str> {
        match self {
            SlipOutcome::Verified { slip_id, .. }
            | SlipOutcome::Partial { slip_id, .. }
            | SlipOutcome::Verifying { slip_id }
            | SlipOutcome::Review { slip_id, .. } => Some(slip_id),
            SlipOutcome::Rejected { slip_id, .. } => slip_id.as_deref(),
            SlipOutcome::Unknown { response, .. } => response.slip_id.as_deref(),
        }
    }

    /// `true` only for a verified slip — the deposit is paid.
    pub fn is_paid(&self) -> bool {
        matches!(self, SlipOutcome::Verified { .. })
    }

    /// `true` when the verdict will arrive later by webhook (`202`).
    pub fn is_pending(&self) -> bool {
        matches!(
            self,
            SlipOutcome::Verifying { .. } | SlipOutcome::Review { .. }
        )
    }
}

/// Body of `POST /v1/deposits/:id/sender-appeal`: the account your user really paid from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderAppeal {
    /// Bank, as BOT number or mnemonic.
    pub bank_code: BankCode,
    /// The **full** account number: 10–20 digits; spaces, dots and dashes are dropped.
    pub account_no: String,
    /// Account holder name, up to 200 characters.
    pub account_name: String,
}

impl SenderAppeal {
    /// All three fields are required.
    pub fn new(
        bank_code: impl Into<BankCode>,
        account_no: impl Into<String>,
        account_name: impl Into<String>,
    ) -> Self {
        SenderAppeal {
            bank_code: bank_code.into(),
            account_no: account_no.into(),
            account_name: account_name.into(),
        }
    }
}

/// Per-field verdicts of a sender appeal. A field that is `None` was fine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppealFields {
    /// Bank verdict.
    #[serde(default)]
    pub bank_code: Option<FieldIssue>,
    /// Account-number verdict.
    #[serde(default)]
    pub account_no: Option<FieldIssue>,
    /// Account-name verdict (only in `INVALID_APPEAL` errors).
    #[serde(default)]
    pub account_name: Option<FieldIssue>,
}

/// Verdict of `POST /v1/deposits/:id/sender-appeal`. Every verdict is a `200`.
///
/// `result: settled` is **not** confirmation that the money is in — release
/// goods on `deposit.completed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderAppealResult {
    /// This appeal; quote it when you contact support.
    #[serde(default)]
    pub appeal_id: Option<String>,
    /// Whether the stated account agrees with the slip.
    pub passed: bool,
    /// What happens to the deposit next.
    pub result: AppealResult,
    /// Name comparison — information, not a verdict.
    #[serde(default)]
    pub name_check: Option<NameCheck>,
    /// Why the appeal could not be filed, when it could not.
    #[serde(default)]
    pub blocked: Option<AppealBlocked>,
    /// Which fields disagree with the slip, when `passed` is `false`.
    #[serde(default)]
    pub fields: Option<AppealFields>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The slip a sender appeal would be checked against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppealSlip {
    /// Slip id.
    pub id: String,
    /// When the slip was submitted.
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
    /// Whether an image is held for it.
    #[serde(default)]
    pub has_image: Option<bool>,
}

/// Response of `GET /v1/deposits/:id/sender-appeal`: can an appeal be filed now?
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderAppealEligibility {
    /// Deposit id.
    pub deposit_id: String,
    /// Your reference.
    #[serde(default)]
    pub merchant_ref: Option<String>,
    /// Deposit amount in baht.
    #[serde(default)]
    pub amount: Option<Baht>,
    /// Whether an appeal can be filed now.
    pub eligible: bool,
    /// Why not; `None` when eligible.
    #[serde(default)]
    pub blocked: Option<AppealBlocked>,
    /// The newest slip refused for its sender.
    #[serde(default)]
    pub slip: Option<AppealSlip>,
    /// Review cases still open on this deposit.
    #[serde(default)]
    pub open_cases: Option<u32>,
    /// Slips refused for their sender.
    #[serde(default)]
    pub refused_slips: Option<u32>,
    /// When the transfer window closes.
    #[serde(default)]
    pub deadline: Option<DateTime<Utc>>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}
