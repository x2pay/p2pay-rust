//! String enums used across the API.
//!
//! Every enum here has an `Other(String)` variant, so a value the server adds
//! after this crate was released deserializes instead of failing — your code
//! keeps working and can still see the raw string.

/// Declares a string-backed enum with `as_str`, `Display`, `FromStr`,
/// serde support and an `Other(String)` catch-all.
macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $value:literal $(| $alias:literal)* ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
            /// A value this version of the crate does not know about.
            Other(String),
        }

        impl $name {
            /// Every documented value, in documentation order.
            pub const ALL: &'static [$name] = &[ $( $name::$variant ),+ ];

            /// The wire value.
            pub fn as_str(&self) -> &str {
                match self {
                    $( $name::$variant => $value, )+
                    $name::Other(s) => s.as_str(),
                }
            }

            /// `true` for a value this crate does not recognise.
            pub fn is_other(&self) -> bool {
                matches!(self, $name::Other(_))
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = ::std::convert::Infallible;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ok(match s {
                    $( $value $(| $alias)* => $name::$variant, )+
                    other => $name::Other(other.to_string()),
                })
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                s.parse().unwrap_or_else(|e: ::std::convert::Infallible| match e {})
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                $name::from(s.as_str())
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = <::std::borrow::Cow<'de, str> as ::serde::Deserialize>::deserialize(d)?;
                Ok($name::from(s.as_ref()))
            }
        }
    };
}

string_enum! {
    /// Where a deposit stands.
    ///
    /// `pending` → `waiting_transfer` (destination assigned) → `verifying`
    /// (slip submitted) → `completed`; or `merchant_routed` (routed to a
    /// fallback account — *not* terminal), `expired`, `cancelled`, `failed`.
    pub enum DepositStatus {
        /// Waiting for a bucket; no destination yet.
        Pending = "pending",
        /// A destination account is assigned; the payer must transfer before `payBefore`.
        WaitingTransfer = "waiting_transfer",
        /// A slip is being checked.
        Verifying = "verifying",
        /// `waiting_transfer` with a fallback / your own account as destination.
        MerchantRouted = "merchant_routed",
        /// Settled.
        Completed = "completed",
        /// Died unsettled (payer no-show).
        Expired = "expired",
        /// Cancelled.
        Cancelled = "cancelled",
        /// Failed.
        Failed = "failed",
    }
}

impl DepositStatus {
    /// `true` once the deposit can no longer change.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            DepositStatus::Completed
                | DepositStatus::Expired
                | DepositStatus::Cancelled
                | DepositStatus::Failed
        )
    }
}

string_enum! {
    /// Where a withdrawal bucket stands.
    pub enum WithdrawalStatus {
        /// WAITING — accepting deposits.
        Open = "open",
        /// PROCESSING — no new deposits; in-flight transfers finish.
        Closing = "closing",
        /// Frozen awaiting an operator decision. Not terminal.
        Hold = "hold",
        /// 100% filled.
        Completed = "completed",
        /// Some fills; remainder refunded to available.
        CompletedPartial = "completed_partial",
        /// Zero fills; full amount refunded.
        Cancelled = "cancelled",
    }
}

impl WithdrawalStatus {
    /// `true` once the bucket has ended (`completed`, `completed_partial`, `cancelled`).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            WithdrawalStatus::Completed
                | WithdrawalStatus::CompletedPartial
                | WithdrawalStatus::Cancelled
        )
    }
}

string_enum! {
    /// Why a bucket closed.
    pub enum CloseReason {
        /// The WAITING window lapsed.
        Timeout = "timeout",
        /// Cancelled by you.
        Cancelled = "cancelled",
        /// 100% filled.
        Filled = "filled",
        /// The fill-count cap was reached.
        Capped = "capped",
    }
}

string_enum! {
    /// How a withdrawal accepts deposits.
    pub enum FillMode {
        /// Default: accept any deposit up to what is still needed.
        Standard = "standard",
        /// Only deposits large enough that the order can still finish; never
        /// settles for less than the whole amount.
        FullOnly = "full_only",
    }
}

string_enum! {
    /// State of one deposit's placement inside a bucket.
    pub enum MatchStatus {
        /// In transfer.
        Reserved = "reserved",
        /// Counted.
        Verified = "verified",
        /// Expired out.
        Released = "released",
        /// Verified after the window.
        LateVerified = "late_verified",
    }
}

string_enum! {
    /// Status of a submitted slip.
    pub enum SlipStatus {
        /// Verified and counted; the deposit is complete.
        Verified = "verified",
        /// Counted toward the deposit but the deposit is still short.
        Partial = "partial",
        /// Still being checked; the outcome arrives by webhook.
        Verifying = "verifying",
        /// Held for an operator.
        Review = "review",
        /// Rejected.
        Rejected = "rejected",
    }
}

string_enum! {
    /// Which interface created an order.
    pub enum CreatedVia {
        /// Your server, through this API.
        Api = "api",
        /// One of your people, from the merchant portal.
        Portal = "portal",
    }
}

string_enum! {
    /// Hosted pay-page palette (`payTheme`).
    pub enum PayTheme {
        /// "Midnight"
        Blue = "blue",
        /// "Pure"
        Pristine = "pristine",
        /// "Sky"
        Halo = "halo",
        /// "Carbon" — the platform default.
        Vault = "vault",
        /// "Rose"
        Sunset = "sunset",
        /// "Onyx"
        Obsidian = "obsidian",
        /// "Emerald"
        Stack = "stack",
        /// "Amber"
        Sienna = "sienna",
        /// "Mint"
        Mint = "mint",
        /// "Violet"
        Pulse = "pulse",
        /// "Cyan"
        Cyan = "cyan",
        /// "Ember"
        Ember = "ember",
        /// "Orchid"
        Orchid = "orchid",
        /// "Slate"
        Slate = "slate",
        /// "Hazard"
        Hazard = "hazard",
        /// "Lagoon"
        Lagoon = "lagoon",
        /// "Plum"
        Plum = "plum",
        /// "Citrus"
        Citrus = "citrus",
        /// "Graphite"
        Graphite = "graphite",
        /// Brand colours · light (means `pristine` without brand colours).
        BrandLight = "brand-light",
        /// Brand colours · dark (means `vault` without brand colours).
        BrandDark = "brand-dark",
    }
}

string_enum! {
    /// Bank of an account (`bankCode` / `payerBankCode`).
    ///
    /// Parsing accepts the documented aliases and stores the canonical code,
    /// exactly as the server does: `"TMB"`, `"074"` and `"011"` all become
    /// [`BankCode::Ttb`]; `"004"` becomes [`BankCode::Kbank`]. Anything else
    /// parses as [`BankCode::Other`] and is sent verbatim — the server accepts
    /// other Bank of Thailand numeric codes too, and refuses unknown ones
    /// with `400 VALIDATION`.
    pub enum BankCode {
        /// Kasikorn Bank — ธนาคารกสิกรไทย
        Kbank = "KBANK" | "004",
        /// Siam Commercial Bank — ธนาคารไทยพาณิชย์
        Scb = "SCB" | "014",
        /// Bangkok Bank — ธนาคารกรุงเทพ
        Bbl = "BBL" | "002",
        /// Krungthai Bank — ธนาคารกรุงไทย
        Ktb = "KTB" | "006",
        /// Bank of Ayudhya (Krungsri) — ธนาคารกรุงศรีอยุธยา
        Bay = "BAY" | "025",
        /// TMBThanachart Bank — ธนาคารทหารไทยธนชาต
        Ttb = "TTB" | "TMB" | "TBANK" | "011" | "074",
        /// Government Savings Bank — ธนาคารออมสิน
        Gsb = "GSB" | "030",
        /// Kiatnakin Phatra Bank — ธนาคารเกียรตินาคินภัทร
        Kkp = "KKP" | "KK",
        /// CIMB Thai Bank — ธนาคารซีไอเอ็มบี ไทย
        Cimbt = "CIMBT" | "CIMB",
        /// United Overseas Bank (Thai) — ธนาคารยูโอบี
        Uobt = "UOBT" | "UOB",
        /// Tisco Bank — ธนาคารทิสโก้
        Tisco = "TISCO",
        /// Land and Houses Bank — ธนาคารแลนด์ แอนด์ เฮ้าส์
        Lhb = "LHB" | "LH",
        /// Bank for Agriculture and Agricultural Cooperatives — ธ.ก.ส.
        Baac = "BAAC",
        /// Government Housing Bank — ธนาคารอาคารสงเคราะห์
        Ghb = "GHB",
        /// Islamic Bank of Thailand — ธนาคารอิสลามแห่งประเทศไทย
        Ibank = "IBANK",
        /// Thai Credit Bank — ธนาคารไทยเครดิต
        Tcrb = "TCRB",
        /// ICBC (Thai) — ธนาคารไอซีบีซี (ไทย)
        Icbct = "ICBCT" | "ICBC",
        /// HSBC Thailand — ธนาคารเอชเอสบีซี ประเทศไทย
        Hsbc = "HSBC",
        /// Citibank — ธนาคารซิตี้แบงก์
        Citi = "CITI",
        /// Standard Chartered (Thai) — ธนาคารสแตนดาร์ดชาร์เตอร์ด (ไทย)
        Scbt = "SCBT" | "SC",
        /// Clicx Bank — ธนาคารคลิกซ์
        Clicx = "CLICX",
    }
}

impl BankCode {
    /// English bank name, or `None` for [`BankCode::Other`].
    pub fn name_en(&self) -> Option<&'static str> {
        Some(match self {
            BankCode::Kbank => "Kasikorn Bank",
            BankCode::Scb => "Siam Commercial Bank",
            BankCode::Bbl => "Bangkok Bank",
            BankCode::Ktb => "Krungthai Bank",
            BankCode::Bay => "Bank of Ayudhya (Krungsri)",
            BankCode::Ttb => "TMBThanachart Bank",
            BankCode::Gsb => "Government Savings Bank",
            BankCode::Kkp => "Kiatnakin Phatra Bank",
            BankCode::Cimbt => "CIMB Thai Bank",
            BankCode::Uobt => "United Overseas Bank (Thai)",
            BankCode::Tisco => "Tisco Bank",
            BankCode::Lhb => "Land and Houses Bank",
            BankCode::Baac => "Bank for Agriculture and Agricultural Cooperatives",
            BankCode::Ghb => "Government Housing Bank",
            BankCode::Ibank => "Islamic Bank of Thailand",
            BankCode::Tcrb => "Thai Credit Bank",
            BankCode::Icbct => "Industrial and Commercial Bank of China (Thai)",
            BankCode::Hsbc => "Hongkong and Shanghai Banking Corporation",
            BankCode::Citi => "Citibank",
            BankCode::Scbt => "Standard Chartered (Thai)",
            BankCode::Clicx => "Clicx Bank",
            BankCode::Other(_) => return None,
        })
    }

    /// Thai bank name, or `None` for [`BankCode::Other`].
    pub fn name_th(&self) -> Option<&'static str> {
        Some(match self {
            BankCode::Kbank => "ธนาคารกสิกรไทย",
            BankCode::Scb => "ธนาคารไทยพาณิชย์",
            BankCode::Bbl => "ธนาคารกรุงเทพ",
            BankCode::Ktb => "ธนาคารกรุงไทย",
            BankCode::Bay => "ธนาคารกรุงศรีอยุธยา",
            BankCode::Ttb => "ธนาคารทหารไทยธนชาต",
            BankCode::Gsb => "ธนาคารออมสิน",
            BankCode::Kkp => "ธนาคารเกียรตินาคินภัทร",
            BankCode::Cimbt => "ธนาคารซีไอเอ็มบี ไทย",
            BankCode::Uobt => "ธนาคารยูโอบี",
            BankCode::Tisco => "ธนาคารทิสโก้",
            BankCode::Lhb => "ธนาคารแลนด์ แอนด์ เฮ้าส์",
            BankCode::Baac => "ธนาคารเพื่อการเกษตรและสหกรณ์การเกษตร",
            BankCode::Ghb => "ธนาคารอาคารสงเคราะห์",
            BankCode::Ibank => "ธนาคารอิสลามแห่งประเทศไทย",
            BankCode::Tcrb => "ธนาคารไทยเครดิต",
            BankCode::Icbct => "ธนาคารไอซีบีซี (ไทย)",
            BankCode::Hsbc => "ธนาคารเอชเอสบีซี ประเทศไทย",
            BankCode::Citi => "ธนาคารซิตี้แบงก์",
            BankCode::Scbt => "ธนาคารสแตนดาร์ดชาร์เตอร์ด (ไทย)",
            BankCode::Clicx => "ธนาคารคลิกซ์",
            BankCode::Other(_) => return None,
        })
    }
}

string_enum! {
    /// Result of a sender appeal: what happens to the deposit next.
    pub enum AppealResult {
        /// The appeal held and the deposit is complete.
        Settled = "settled",
        /// The appeal held and the slip was counted, but the order is still short.
        Counted = "counted",
        /// The appeal held, but a person has to close the order.
        Review = "review",
        /// The appeal held, but closing did not finish in this request.
        Pending = "pending",
        /// The sender held, but the slip fell to another rule.
        Refused = "refused",
        /// Not filed because `passed` is `false`.
        NotFiled = "not_filed",
    }
}

string_enum! {
    /// Name comparison in a sender appeal. Informational — never decides `passed`.
    pub enum NameCheck {
        /// Names match.
        Match = "match",
        /// Names differ, in the same script.
        Different = "different",
        /// Different scripts; not compared.
        NotComparable = "not_comparable",
    }
}

string_enum! {
    /// Why a sender appeal cannot be filed.
    pub enum AppealBlocked {
        /// No slip of this deposit was refused for its sender.
        NoSenderSlip = "NO_SENDER_SLIP",
        /// The deposit has ended.
        DepositClosed = "DEPOSIT_CLOSED",
        /// The transfer window has run out.
        WindowClosed = "WINDOW_CLOSED",
        /// Another slip is being checked right now — retry once its verdict is in.
        Verifying = "VERIFYING",
        /// The reading of that slip cannot be used.
        SlipUnreadable = "SLIP_UNREADABLE",
        /// The transfer already completed a deposit.
        SlipUsed = "SLIP_USED",
        /// Three appeals already contradicted the slip.
        TooManyAttempts = "TOO_MANY_ATTEMPTS",
        /// The slip pays less than the order.
        AmountShort = "AMOUNT_SHORT",
        /// The slip went to the wrong destination.
        ReceiverMismatch = "RECEIVER_MISMATCH",
        /// The transfer is outside the order's window.
        OutsideWindow = "OUTSIDE_WINDOW",
        /// The slip carries no timestamp.
        NoTimestamp = "NO_TIMESTAMP",
        /// The slip carries no transaction reference.
        NoTransRef = "NO_TRANS_REF",
    }
}

string_enum! {
    /// Per-field verdict in a sender appeal (`fields`) or an `INVALID_APPEAL` error.
    pub enum FieldIssue {
        /// Differs from the slip.
        Mismatch = "MISMATCH",
        /// Too short to be an account number.
        Incomplete = "INCOMPLETE",
        /// Missing.
        Required = "REQUIRED",
        /// Not a bank / an account number at all.
        Invalid = "INVALID",
    }
}

string_enum! {
    /// Kind of a statement row.
    pub enum StatementRowType {
        /// A deposit, at confirmation.
        Deposit = "deposit",
        /// A withdrawal, at completion.
        Withdrawal = "withdrawal",
        /// A top-up, at credit.
        Topup = "topup",
        /// A transfer between balances.
        Transfer = "transfer",
        /// A settlement.
        Settlement = "settlement",
        /// A manual adjustment.
        Manual = "manual",
        /// A balance move.
        BalanceMove = "balance_move",
        /// Money taken back after a payee was overpaid.
        Clawback = "clawback",
    }
}

string_enum! {
    /// Machine-readable error code (`error` in an error body).
    pub enum ErrorCode {
        /// Body/query failed schema validation (`issues` lists fields).
        Validation = "VALIDATION",
        /// Authentication headers missing.
        MissingAuthHeaders = "MISSING_AUTH_HEADERS",
        /// `x-timestamp` outside ±300 s of server time.
        TimestampSkew = "TIMESTAMP_SKEW",
        /// Unknown API key.
        InvalidApiKey = "INVALID_API_KEY",
        /// Signature mismatch.
        InvalidSignature = "INVALID_SIGNATURE",
        /// Nonce already used within 10 minutes.
        NonceReplayed = "NONCE_REPLAYED",
        /// No QR readable in the slip image.
        QrNotFound = "QR_NOT_FOUND",
        /// Slip image is not PNG or JPEG.
        UnsupportedImage = "UNSUPPORTED_IMAGE",
        /// Slip image is not valid base64.
        InvalidImage = "INVALID_IMAGE",
        /// Slip image exceeds 3 MB.
        ImageTooLarge = "IMAGE_TOO_LARGE",
        /// Caller IP not in the merchant's allow-list.
        IpNotAllowed = "IP_NOT_ALLOWED",
        /// Payer is locked out; `message` says why and until when.
        PayerBanned = "PAYER_BANNED",
        /// Deposits from the payer's bank are temporarily closed.
        DepositBankDisabled = "DEPOSIT_BANK_DISABLED",
        /// Withdrawals to that bank are temporarily closed.
        WithdrawalBankDisabled = "WITHDRAWAL_BANK_DISABLED",
        /// Withdrawals to that payee account are blocked.
        DestinationBlocked = "DESTINATION_BLOCKED",
        /// No such order for this merchant.
        NotFound = "NOT_FOUND",
        /// Not allowed in the current status, or a bad amount step / minimum.
        InvalidState = "INVALID_STATE",
        /// The slip did not verify; the deposit stays payable.
        SlipRejected = "SLIP_REJECTED",
        /// Sender-appeal body unusable; see `fields`.
        InvalidAppeal = "INVALID_APPEAL",
        /// The payer account already has an open deposit.
        PayerHasOpenDeposit = "PAYER_HAS_OPEN_DEPOSIT",
        /// Not enough available balance.
        InsufficientBalance = "INSUFFICIENT_BALANCE",
        /// Not enough fee balance.
        InsufficientFeeBalance = "INSUFFICIENT_FEE_BALANCE",
        /// Merchant account is suspended.
        MerchantSuspended = "MERCHANT_SUSPENDED",
        /// Over the per-merchant rate limit.
        RateLimited = "RATE_LIMITED",
        /// API gated for maintenance — retry later, unchanged.
        Maintenance = "MAINTENANCE",
        /// Too many deposit creates in flight — nothing was created; retry.
        Busy = "BUSY",
        /// Hosted page: the bucket is already PROCESSING.
        CannotCancelProcessing = "CANNOT_CANCEL_PROCESSING",
        /// Hosted page: a payment provider collects this order.
        CannotCancelProvider = "CANNOT_CANCEL_PROVIDER",
    }
}

string_enum! {
    /// Event name of a webhook (`event`).
    pub enum EventType {
        /// Matched into a bucket; carries the destination.
        DepositMatched = "deposit.matched",
        /// Routed to another receiving account; carries the destination.
        DepositMerchantRouted = "deposit.merchant_routed",
        /// Slip verified, settled.
        DepositCompleted = "deposit.completed",
        /// Slip failed verification (202 path / operator review). Not terminal.
        DepositSlipRejected = "deposit.slip_rejected",
        /// Provider verdict unreadable; under review. Not a rejection.
        DepositSlipUndecided = "deposit.slip_undecided",
        /// A slip counted but the deposit is still short. Off by default.
        DepositSlipPartial = "deposit.slip_partial",
        /// Died unsettled.
        DepositExpired = "deposit.expired",
        /// Cancelled.
        DepositCancelled = "deposit.cancelled",
        /// Every verified fill of a bucket.
        WithdrawalFilled = "withdrawal.filled",
        /// Bucket frozen awaiting an operator. Not terminal.
        WithdrawalHeld = "withdrawal.held",
        /// Bucket reached a terminal status.
        WithdrawalClosed = "withdrawal.closed",
        /// Bucket went back to WAITING. Not terminal.
        WithdrawalReopened = "withdrawal.reopened",
        /// Top-up credited.
        TopupCredited = "topup.credited",
        /// Top-up rejected.
        TopupRejected = "topup.rejected",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_aliases_canonicalise() {
        assert_eq!(BankCode::from("004"), BankCode::Kbank);
        assert_eq!(BankCode::from("074"), BankCode::Ttb);
        assert_eq!(BankCode::from("TMB"), BankCode::Ttb);
        assert_eq!(BankCode::from("011"), BankCode::Ttb);
        assert_eq!(BankCode::from("SC"), BankCode::Scbt);
        assert_eq!(BankCode::Ttb.as_str(), "TTB");
        assert_eq!(BankCode::from("999"), BankCode::Other("999".into()));
        assert_eq!(BankCode::ALL.len(), 21);
        assert_eq!(BankCode::Kbank.name_th(), Some("ธนาคารกสิกรไทย"));
    }

    #[test]
    fn unknown_values_survive_serde() {
        let s: DepositStatus = serde_json::from_str("\"brand_new\"").unwrap();
        assert_eq!(s, DepositStatus::Other("brand_new".into()));
        assert_eq!(serde_json::to_string(&s).unwrap(), "\"brand_new\"");
        let s: DepositStatus = serde_json::from_str("\"waiting_transfer\"").unwrap();
        assert_eq!(s, DepositStatus::WaitingTransfer);
    }

    #[test]
    fn theme_count() {
        assert_eq!(PayTheme::ALL.len(), 21); // 19 palettes + 2 brand tiles
        assert_eq!(PayTheme::BrandDark.as_str(), "brand-dark");
    }
}
