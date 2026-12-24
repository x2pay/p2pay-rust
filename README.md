# p2pay-rust

[![crates.io](https://img.shields.io/crates/v/p2pay.svg)](https://crates.io/crates/p2pay)
[![docs.rs](https://img.shields.io/docsrs/p2pay)](https://docs.rs/p2pay)

Async Rust client for the **P2Pay merchant API v1** — HMAC-signed requests, webhook verification and typed models with exact money (satang).

Built against the API reference at `/docs/api.md` (server version **1.5.5**) and covers every endpoint, every webhook event and every documented error code.

> **Server-side only.** Every request is signed with your API secret. Never ship it to a browser or mobile app — put P2Pay behind your own backend.

## Install

```toml
[dependencies]
p2pay = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

## Quick start

```rust
use p2pay::{BankCode, Client, CreateDeposit, SlipOutcome, SubmitSlip};

#[tokio::main]
async fn main() -> Result<(), p2pay::Error> {
    // Subdomain mode: https://merchant.example.com · port-split mode: https://pay.example.com:7788
    let client = Client::new("https://pay.example.com:7788", "API_KEY", "API_SECRET")?;

    // 1. Create a deposit. Idempotent on merchantRef: on a timeout, just retry.
    let dep = client
        .create_deposit(
            &CreateDeposit::new("dep-2002", 500, BankCode::Scb, "9876543210").payer_name("Suda K."),
        )
        .await?;

    // 2. Show the destination. Usually it's already in the response; if `status` is
    //    still `pending`, that's normal and it arrives in the `deposit.matched` webhook.
    if let Some(acct) = dep.destination_account() {
        println!("transfer ฿{} to {} {} before {:?}", dep.amount, acct.bank_code, acct.account_no, dep.pay_before);
    }

    // 3. Submit the slip. The verdict usually comes back in the same response.
    match client.submit_slip(&dep.id, &SubmitSlip::payload("0042…")).await? {
        SlipOutcome::Verified { .. } => println!("paid"),
        SlipOutcome::Partial { remaining_amount, .. } => println!("counted, NOT paid; owes {remaining_amount:?}"),
        SlipOutcome::Rejected { message, .. } => println!("rejected, still payable: {message:?}"),
        other => println!("verdict pending, wait for the webhook: {other:?}"),
    }
    Ok(())
}
```

## Endpoint coverage

| Endpoint | Method |
|---|---|
| `GET /healthz` | `health()` |
| `GET /version` | `version()` |
| `POST /v1/deposits` | `create_deposit()` → `Created<Deposit>` (`.replayed` = 200 on replay) |
| `POST /v1/deposits/url` | `create_deposit_url()` → deposit + `pay_url` |
| `GET /v1/deposits/:id` | `get_deposit()` |
| `GET /v1/deposits` | `list_deposits()`, `deposits_paginator()`, `list_all_deposits()` |
| `POST /v1/deposits/:id/slip` | `submit_slip()` → `SlipOutcome` |
| `POST /v1/deposits/:id/sender-appeal` | `sender_appeal()` |
| `GET /v1/deposits/:id/sender-appeal` | `sender_appeal_eligibility()` |
| `POST /v1/deposits/:id/cancel` | `cancel_deposit()` |
| `GET /v1/liquidity` | `liquidity()` |
| `POST /v1/withdrawals` | `create_withdrawal()` (incl. `fillMode: full_only` + `sizeCap`) |
| `GET /v1/withdrawals/:id` | `get_withdrawal()` (incl. `deposits` in the bucket) |
| `GET /v1/withdrawals` | `list_withdrawals()`, `withdrawals_paginator()`, `list_all_withdrawals()` |
| `POST /v1/withdrawals/:id/cancel` | `cancel_withdrawal()` |
| `GET /v1/balances` | `balances()` |
| `GET /v1/statement` | `statement()` |
| anything newer | `request_json()` (signed escape hatch) |

## Webhooks

```rust
use p2pay::webhook::{EventData, WebhookVerifier};

let verifier = WebhookVerifier::new("API_SECRET"); // or client.webhook_verifier()

// In your HTTP handler — pass the RAW body bytes, not re-serialized JSON:
let event = verifier.verify_headers(&headers, &body)?; // checks x-p2pay-signature + ±300 s timestamp
// Dedupe on event.id — events can repeat and arrive out of order.
match event.data()? {
    EventData::DepositCompleted(d) => { /* the ONLY "paid" signal: credit d.deposit_id */ }
    EventData::DepositMatched(d) => { /* show d.destination until d.pay_before */ }
    EventData::DepositSlipPartial(d) => { /* NOT paid — dedupe on d.slip_id */ }
    EventData::WithdrawalClosed(w) => { /* w.filled_amount paid, w.refunded_amount returned */ }
    _ => {}
}
// Answer 2xx to stop retries.
```

All 14 events are typed: `deposit.matched`, `deposit.merchant_routed`, `deposit.completed`, `deposit.slip_rejected`, `deposit.slip_undecided`, `deposit.slip_partial`, `deposit.expired`, `deposit.cancelled`, `withdrawal.filled`, `withdrawal.held`, `withdrawal.closed`, `withdrawal.reopened`, `topup.credited`, `topup.rejected`. Unknown events come through as `EventData::Unknown(Value)`.

## Design notes

- **Money is exact.** `Baht` stores integer satang and serializes as the JSON number the API expects (`500`, `1234.56`). `Baht::try_from_f64(0.1 + 0.2)` is an error, not ฿0.30000000000000004.
- **Signing over exact bytes.** The body is serialized once; the same bytes are signed and sent. The signed path includes the query string exactly as sent. Header names and canonical string follow the docs: `{ts}.{nonce}.{METHOD}.{path}.{body}`. `p2pay::signing` exposes the helpers for debugging.
- **Retries are safe.** `429 RATE_LIMITED` and `503 MAINTENANCE`/`BUSY` are retried (default 2 times, honouring `Retry-After`), each with a fresh timestamp and nonce. Timeouts are retried only for reads and creates (idempotent on `merchantRef`) — never for slips, appeals or cancels. Configure with `ClientBuilder::max_retries`.
- **Rejected slips are outcomes, not errors.** `409 SLIP_REJECTED` becomes `SlipOutcome::Rejected` — the deposit stays payable. A slip that was already counted is the same outcome, with `code: Some("SLIP_ALREADY_COUNTED")`.
- **Error extras are typed.** `ApiError` exposes `code` (`ErrorCode` enum), `message`, `issues` (VALIDATION), `fields` (INVALID_APPEAL), `deposit` + `pay_url` (PAYER_HAS_OPEN_DEPOSIT), `slip_id`, `retry_after`, and the raw body.
- **Forward-compatible.** Every enum has an `Other(String)` variant; every response struct keeps unknown fields in `extra`.
- **Bank codes** parse the documented aliases to the canonical code, as the server does (`"004"` → `KBANK`, `"TMB"`/`"074"` → `TTB`). Thai and English bank names via `name_th()` / `name_en()`.
- **Hosted pay page.** `pay_page::PayPageOptions` adds `lang` / `theme` / `redirect` to a `payUrl`; `pay_page::iframe_html` emits the embed snippet from the docs.

## Examples

```bash
P2PAY_BASE_URL=https://pay.example.com:7788 P2PAY_API_KEY=… P2PAY_API_SECRET=… cargo run --example deposit_flow
```

```bash
cargo run --example reconcile
```

```bash
cargo run --example webhook_handler
```

```bash
cargo run --example smoke -- https://api-cluster01.p2pay.cash
```

## Tests

```bash
cargo test
```

Integration tests run the client against a mock server that re-derives every HMAC signature from the raw request (path, query and body bytes) the way the gateway does, and parse every webhook example body from the API reference.

## License

MIT
