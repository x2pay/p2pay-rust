use std::fmt;

use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::enums::BankCode;

/// Unknown JSON fields the server sent, kept so nothing is lost.
pub type Extra = Map<String, Value>;

/// A bank account, as used for a deposit's destination.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankAccount {
    /// Canonical bank code.
    pub bank_code: BankCode,
    /// Account number.
    pub account_no: String,
    /// Account holder name.
    #[serde(default)]
    pub account_name: Option<String>,
}

/// The payer you declared when creating a deposit (`payer` on every `deposit.*` webhook).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payer {
    /// Canonical bank code.
    pub bank_code: BankCode,
    /// Account number.
    pub account_no: String,
    /// Account holder name, when you sent one.
    #[serde(default)]
    pub name: Option<String>,
}

/// A date/time query parameter (`from`, `to`, `createdFrom`, `createdTo`, `updatedSince`).
///
/// The server accepts several spellings; this type just carries the string.
///
/// | Constructor | Sends | Interpreted as |
/// |---|---|---|
/// | `TimeParam::from(dt)` (any `DateTime`) | `2026-07-28T11:02:04+07:00` | exactly that instant |
/// | `"2026-07-28T11:02:04".into()` | as given | **Bangkok** time |
/// | `TimeParam::date(2026, 7, 28)` | `2026-07-28` | the whole Bangkok day |
/// | `TimeParam::unix_seconds(…)` | `1785211324` | Unix seconds |
/// | `TimeParam::unix_millis(…)` | `1785211324000` | Unix milliseconds |
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TimeParam(String);

impl TimeParam {
    /// A raw value, sent verbatim.
    pub fn raw(value: impl Into<String>) -> Self {
        TimeParam(value.into())
    }

    /// A Bangkok calendar day (`YYYY-MM-DD`). As an upper bound it covers the
    /// whole day, to 23:59:59.999.
    pub fn date(year: i32, month: u32, day: u32) -> Self {
        TimeParam(format!("{year:04}-{month:02}-{day:02}"))
    }

    /// Unix timestamp in seconds.
    pub fn unix_seconds(secs: i64) -> Self {
        TimeParam(secs.to_string())
    }

    /// Unix timestamp in milliseconds.
    pub fn unix_millis(millis: i64) -> Self {
        TimeParam(millis.to_string())
    }

    /// The value as sent on the wire.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TimeParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for TimeParam {
    fn from(s: &str) -> Self {
        TimeParam(s.to_string())
    }
}

impl From<String> for TimeParam {
    fn from(s: String) -> Self {
        TimeParam(s)
    }
}

impl<Tz: TimeZone> From<DateTime<Tz>> for TimeParam
where
    Tz::Offset: fmt::Display,
{
    fn from(dt: DateTime<Tz>) -> Self {
        TimeParam(dt.to_rfc3339())
    }
}

impl From<chrono::NaiveDate> for TimeParam {
    fn from(d: chrono::NaiveDate) -> Self {
        TimeParam(d.format("%Y-%m-%d").to_string())
    }
}

/// Filters for the reconciliation feeds `GET /v1/deposits` and `GET /v1/withdrawals`.
///
/// All fields are optional; with none set you get orders created in the last
/// 24 hours, oldest first, 50 per page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListOrdersQuery {
    /// Start of the creation window. Defaults (server-side) to 24 hours ago.
    pub created_from: Option<TimeParam>,
    /// End of the creation window. A bare date covers the whole day.
    pub created_to: Option<TimeParam>,
    /// Only orders touched at or after this instant, inside the creation window.
    pub updated_since: Option<TimeParam>,
    /// Exact status match (`completed`, `expired`, `open`, …).
    pub status: Option<String>,
    /// Your own reference — a lookup, since it is unique per merchant.
    pub merchant_ref: Option<String>,
    /// The previous page's `nextCursor`.
    pub cursor: Option<String>,
    /// 1–200, default 50.
    pub limit: Option<u32>,
}

impl ListOrdersQuery {
    /// An empty query (last 24 hours).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set `createdFrom`.
    pub fn created_from(mut self, v: impl Into<TimeParam>) -> Self {
        self.created_from = Some(v.into());
        self
    }

    /// Set `createdTo`.
    pub fn created_to(mut self, v: impl Into<TimeParam>) -> Self {
        self.created_to = Some(v.into());
        self
    }

    /// Set `updatedSince`.
    pub fn updated_since(mut self, v: impl Into<TimeParam>) -> Self {
        self.updated_since = Some(v.into());
        self
    }

    /// Set `status` (any `DepositStatus` / `WithdrawalStatus`, or a raw string).
    pub fn status(mut self, v: impl fmt::Display) -> Self {
        self.status = Some(v.to_string());
        self
    }

    /// Set `merchantRef`.
    pub fn merchant_ref(mut self, v: impl Into<String>) -> Self {
        self.merchant_ref = Some(v.into());
        self
    }

    /// Set `cursor`.
    pub fn cursor(mut self, v: impl Into<String>) -> Self {
        self.cursor = Some(v.into());
        self
    }

    /// Set `limit` (1–200).
    pub fn limit(mut self, v: u32) -> Self {
        self.limit = Some(v);
        self
    }

    pub(crate) fn to_pairs(&self) -> Vec<(&'static str, String)> {
        let mut q = Vec::new();
        if let Some(v) = &self.created_from {
            q.push(("createdFrom", v.0.clone()));
        }
        if let Some(v) = &self.created_to {
            q.push(("createdTo", v.0.clone()));
        }
        if let Some(v) = &self.updated_since {
            q.push(("updatedSince", v.0.clone()));
        }
        if let Some(v) = &self.status {
            q.push(("status", v.clone()));
        }
        if let Some(v) = &self.merchant_ref {
            q.push(("merchantRef", v.clone()));
        }
        if let Some(v) = &self.cursor {
            q.push(("cursor", v.clone()));
        }
        if let Some(v) = self.limit {
            q.push(("limit", v.to_string()));
        }
        q
    }
}

/// The creation window a list call actually used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    /// Start of the creation window.
    pub created_from: Option<DateTime<Utc>>,
    /// End of the creation window.
    pub created_to: Option<DateTime<Utc>>,
}

/// One page of a reconciliation feed. Orders are **oldest first**.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    /// The orders on this page.
    pub orders: Vec<T>,
    /// Pass back as `cursor` for the next page; `None` on the last page.
    #[serde(default)]
    pub next_cursor: Option<String>,
    /// Whether another page exists.
    #[serde(default)]
    pub has_more: bool,
    /// Page size actually applied after the cap.
    #[serde(default)]
    pub limit: Option<u32>,
    /// The creation window used.
    #[serde(default)]
    pub window: Option<Window>,
}

/// `GET /healthz`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// `true` when the server is alive.
    pub ok: bool,
    /// Server version, when reported.
    #[serde(default)]
    pub version: Option<String>,
}

/// `GET /version`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionInfo {
    /// Service name (`p2pay`).
    #[serde(default)]
    pub name: Option<String>,
    /// Server version, e.g. `1.4.66`.
    pub version: String,
}
