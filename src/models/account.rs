use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::common::{Extra, TimeParam};
use crate::enums::StatementRowType;
use crate::money::Baht;

/// `GET /v1/balances`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Balances {
    /// Available balance.
    pub available: Baht,
    /// Held for open withdrawals.
    pub hold: Baht,
    /// Fee (MDR) balance.
    pub fee_balance: Baht,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `GET /v1/liquidity` — pool shape, all in baht. A snapshot, not a guarantee.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Liquidity {
    /// Buckets currently accepting deposits.
    pub open_withdrawals: u32,
    /// The largest single deposit that can match right now.
    pub max_matchable: Baht,
    /// Remaining capacity across all open buckets (not a sendable size).
    pub total_capacity: Baht,
    /// The middle bucket's remaining capacity.
    pub median_remaining: Baht,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Filters for `GET /v1/statement`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatementQuery {
    /// Start of the window.
    pub from: Option<TimeParam>,
    /// End of the window (a bare date covers the whole day).
    pub to: Option<TimeParam>,
    /// 1–500.
    pub limit: Option<u32>,
}

impl StatementQuery {
    /// An empty query (server defaults).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set `from`.
    pub fn from(mut self, v: impl Into<TimeParam>) -> Self {
        self.from = Some(v.into());
        self
    }

    /// Set `to`.
    pub fn to(mut self, v: impl Into<TimeParam>) -> Self {
        self.to = Some(v.into());
        self
    }

    /// Set `limit` (1–500).
    pub fn limit(mut self, v: u32) -> Self {
        self.limit = Some(v);
        self
    }

    pub(crate) fn to_pairs(&self) -> Vec<(&'static str, String)> {
        let mut q = Vec::new();
        if let Some(v) = &self.from {
            q.push(("from", v.as_str().to_string()));
        }
        if let Some(v) = &self.to {
            q.push(("to", v.as_str().to_string()));
        }
        if let Some(v) = self.limit {
            q.push(("limit", v.to_string()));
        }
        q
    }
}

/// One statement row, newest first. Which fields are present depends on `row_type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementRow {
    /// `deposit` · `withdrawal` · `topup` · `transfer` · `settlement` · `manual` · `balance_move` · `clawback`.
    #[serde(rename = "type")]
    pub row_type: StatementRowType,
    /// When the entry was booked.
    #[serde(default)]
    pub at: Option<DateTime<Utc>>,
    /// Deposit rows: the deposit.
    #[serde(default)]
    pub deposit_id: Option<String>,
    /// Deposit rows: the match.
    #[serde(default)]
    pub match_id: Option<String>,
    /// Deposit rows: `p2p`, …
    #[serde(default)]
    pub channel: Option<String>,
    /// Withdrawal / clawback rows: the bucket.
    #[serde(default)]
    pub withdrawal_id: Option<String>,
    /// Clawback rows: the bucket's reference.
    #[serde(default)]
    pub withdrawal_ref: Option<String>,
    /// Amount.
    #[serde(default)]
    pub amount: Option<Baht>,
    /// Fee charged.
    #[serde(default)]
    pub fee: Option<Baht>,
    /// Partner share of the fee.
    #[serde(default)]
    pub partner_share: Option<Baht>,
    /// Withdrawal rows: requested.
    #[serde(default)]
    pub requested: Option<Baht>,
    /// Withdrawal rows: received by the payee.
    #[serde(default)]
    pub received: Option<Baht>,
    /// Withdrawal rows: refunded to available.
    #[serde(default)]
    pub refunded: Option<Baht>,
    /// Order status.
    #[serde(default)]
    pub status: Option<String>,
    /// Withdrawal rows: why the bucket closed.
    #[serde(default)]
    pub close_reason: Option<String>,
    /// Clawback / manual rows: why.
    #[serde(default)]
    pub reason: Option<String>,
    /// Available balance before this row.
    #[serde(default)]
    pub balance_before: Option<Baht>,
    /// Available balance after this row.
    #[serde(default)]
    pub balance_after: Option<Baht>,
    /// Fee balance before this row.
    #[serde(default)]
    pub fee_balance_before: Option<Baht>,
    /// Fee balance after this row.
    #[serde(default)]
    pub fee_balance_after: Option<Baht>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Opening and closing of one balance over the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpeningClosing {
    /// Balance at the start of the window.
    pub opening: Baht,
    /// Balance at the end of the window.
    pub closing: Baht,
}

/// Balance movement over the statement window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryBalances {
    /// Available balance.
    #[serde(default)]
    pub available: Option<OpeningClosing>,
    /// Fee balance.
    #[serde(default)]
    pub fee_balance: Option<OpeningClosing>,
}

/// Deposit totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositTotals {
    /// Number of deposits.
    pub count: u64,
    /// Total amount.
    pub amount: Baht,
    /// Total fee.
    #[serde(default)]
    pub fee: Option<Baht>,
    /// Total partner share.
    #[serde(default)]
    pub partner_share: Option<Baht>,
}

/// Withdrawal totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WithdrawalTotals {
    /// Number of withdrawals.
    pub count: u64,
    /// Total requested.
    #[serde(default)]
    pub requested: Option<Baht>,
    /// Total received by payees.
    #[serde(default)]
    pub received: Option<Baht>,
    /// Total refunded.
    #[serde(default)]
    pub refunded: Option<Baht>,
    /// Total fee.
    #[serde(default)]
    pub fee: Option<Baht>,
}

/// Top-up totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopupTotals {
    /// Number of top-ups.
    pub count: u64,
    /// THB credited.
    #[serde(default)]
    pub thb_credited: Option<Baht>,
}

/// Transfer totals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferTotals {
    /// Number of transfers.
    pub count: u64,
    /// Total amount.
    #[serde(default)]
    pub amount: Option<Baht>,
}

/// Totals over the whole window, independent of row paging.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatementSummary {
    /// Window start.
    #[serde(default)]
    pub from: Option<DateTime<Utc>>,
    /// Window end.
    #[serde(default)]
    pub to: Option<DateTime<Utc>>,
    /// Opening / closing balances.
    #[serde(default)]
    pub balances: Option<SummaryBalances>,
    /// Deposit totals.
    #[serde(default)]
    pub deposits: Option<DepositTotals>,
    /// Withdrawal totals.
    #[serde(default)]
    pub withdrawals: Option<WithdrawalTotals>,
    /// Top-up totals.
    #[serde(default)]
    pub topups: Option<TopupTotals>,
    /// Transfer totals.
    #[serde(default)]
    pub transfers: Option<TransferTotals>,
    /// Any other fields the server sent.
    #[serde(flatten)]
    pub extra: Extra,
}

/// `GET /v1/statement`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Statement {
    /// Ledger rows, newest first.
    pub rows: Vec<StatementRow>,
    /// Window totals.
    #[serde(default)]
    pub summary: Option<StatementSummary>,
}
