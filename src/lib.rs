//! # p2pay
//!
//! Async Rust client for the **P2Pay merchant API v1** — HMAC-signed requests,
//! webhook verification, and typed models with exact money.
//!
//! ```no_run
//! use p2pay::{BankCode, Client, CreateDeposit, SubmitSlip, SlipOutcome};
//!
//! # async fn run() -> Result<(), p2pay::Error> {
//! let client = Client::new("https://pay.example.com:7788", "API_KEY", "API_SECRET")?;
//!
//! // 1. Create a deposit (idempotent on merchantRef — safe to retry).
//! let dep = client
//!     .create_deposit(&CreateDeposit::new("dep-2002", 500, BankCode::Scb, "9876543210").payer_name("Suda K."))
//!     .await?;
//!
//! // 2. Show the destination — usually already in the response; otherwise it
//! //    arrives in the `deposit.matched` webhook.
//! if let Some(acct) = dep.destination_account() {
//!     println!("transfer ฿{} to {} {} before {:?}", dep.amount, acct.bank_code, acct.account_no, dep.pay_before);
//! }
//!
//! // 3. Submit the slip; the verdict usually comes back in the same response.
//! match client.submit_slip(&dep.id, &SubmitSlip::payload("0042…")).await? {
//!     SlipOutcome::Verified { .. } => println!("paid"),
//!     SlipOutcome::Rejected { message, .. } => println!("rejected, still payable: {message:?}"),
//!     other => println!("waiting for webhook: {other:?}"),
//! }
//! # Ok(()) }
//! ```
//!
//! ## Coverage
//!
//! | Endpoint | Method |
//! |---|---|
//! | `GET /healthz` | [`Client::health`] |
//! | `GET /version` | [`Client::version`] |
//! | `POST /v1/deposits` | [`Client::create_deposit`] |
//! | `POST /v1/deposits/url` | [`Client::create_deposit_url`] |
//! | `GET /v1/deposits/:id` | [`Client::get_deposit`] |
//! | `GET /v1/deposits` | [`Client::list_deposits`], [`Client::deposits_paginator`], [`Client::list_all_deposits`] |
//! | `POST /v1/deposits/:id/slip` | [`Client::submit_slip`] |
//! | `POST /v1/deposits/:id/sender-appeal` | [`Client::sender_appeal`] |
//! | `GET /v1/deposits/:id/sender-appeal` | [`Client::sender_appeal_eligibility`] |
//! | `POST /v1/deposits/:id/cancel` | [`Client::cancel_deposit`] |
//! | `GET /v1/liquidity` | [`Client::liquidity`] |
//! | `POST /v1/withdrawals` | [`Client::create_withdrawal`] |
//! | `GET /v1/withdrawals/:id` | [`Client::get_withdrawal`] |
//! | `GET /v1/withdrawals` | [`Client::list_withdrawals`], [`Client::withdrawals_paginator`], [`Client::list_all_withdrawals`] |
//! | `POST /v1/withdrawals/:id/cancel` | [`Client::cancel_withdrawal`] |
//! | `GET /v1/balances` | [`Client::balances`] |
//! | `GET /v1/statement` | [`Client::statement`] |
//! | Webhooks (all 14 events) | [`webhook::WebhookVerifier`], [`webhook::EventData`] |
//! | Hosted pay page | [`pay_page`] |
//!
//! ## Money
//!
//! Every amount is baht. [`Baht`] stores integer satang, so `1234.56` is exact;
//! it serializes as the JSON number the API expects.

#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod client;
mod enums;
mod error;
mod models;
mod money;
pub mod pay_page;
pub mod signing;
pub mod webhook;

pub use client::{Client, ClientBuilder, Created, Paginator};
pub use enums::*;
pub use error::{ApiError, Error, Result};
pub use models::*;
pub use money::{Baht, InvalidAmount};

/// Re-exported so you can call [`Client::request_json`] without depending on reqwest.
pub use reqwest::Method;
