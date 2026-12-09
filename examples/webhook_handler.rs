//! Verifying and dispatching a webhook. Plug `handle` into any HTTP framework:
//! pass the raw body bytes and the request headers, answer 2xx on `Ok`.
//!
//! ```sh
//! cargo run --example webhook_handler
//! ```

use p2pay::webhook::{
    EventData, HEADER_SIGNATURE, HEADER_TIMESTAMP, WebhookError, WebhookVerifier,
};
use reqwest::header::{HeaderMap, HeaderValue};

fn handle(
    verifier: &WebhookVerifier,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), WebhookError> {
    let event = verifier.verify_headers(headers, body)?;
    // Events can repeat and arrive out of order: dedupe on event.id and treat
    // the GET endpoints as the source of truth.
    match event.data()? {
        EventData::DepositMatched(d) | EventData::DepositMerchantRouted(d) => {
            println!(
                "show {:?} to payer of {} until {:?}",
                d.destination, d.deposit_id, d.pay_before
            )
        }
        EventData::DepositCompleted(d) => println!("PAID: credit {} ฿{:?}", d.deposit_id, d.amount),
        EventData::DepositSlipPartial(d) => println!(
            "partial (NOT paid): {} still owes {:?}",
            d.deposit_id, d.remaining_amount
        ),
        EventData::DepositSlipRejected(d) => {
            println!("slip rejected, still payable: {:?}", d.reason)
        }
        EventData::DepositSlipUndecided(d) => {
            println!("slip under review (not a failure): {}", d.deposit_id)
        }
        EventData::DepositExpired(d) => println!(
            "expired {} ban until {:?}",
            d.deposit_id, d.payer_banned_until
        ),
        EventData::DepositCancelled(d) => println!("cancelled {}", d.deposit_id),
        EventData::WithdrawalFilled(w) => println!(
            "fill ฿{} → {}/{}",
            w.fill_amount, w.filled_amount, w.total_amount
        ),
        EventData::WithdrawalHeld(w) => println!("held ฿{} awaiting operator", w.hold_amount),
        EventData::WithdrawalClosed(w) => println!(
            "closed {} paid ฿{} refunded ฿{}",
            w.status, w.filled_amount, w.refunded_amount
        ),
        EventData::WithdrawalReopened(w) => println!(
            "reopened attempt {} remaining ฿{}",
            w.attempt, w.remaining_amount
        ),
        EventData::TopupCredited(t) => println!("top-up credited ฿{}", t.thb_credit),
        EventData::TopupRejected(t) => println!("top-up rejected: {:?}", t.reason),
        other => println!("unhandled: {other:?}"),
    }
    Ok(())
}

fn main() {
    let verifier = WebhookVerifier::new("sk_test_secret");

    // Simulate a delivery.
    let body = br#"{"id":"cb_1","event":"deposit.completed","type":"deposit","status":"completed","createdAt":"2026-07-28T11:06:31.000Z","data":{"depositId":"3a7e","merchantRef":"dep-2002","status":"completed","amount":100,"transRef":"015123456789012345","merchantRouted":false}}"#;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .to_string();
    let mut headers = HeaderMap::new();
    headers.insert(HEADER_TIMESTAMP, HeaderValue::from_str(&ts).unwrap());
    headers.insert(
        HEADER_SIGNATURE,
        HeaderValue::from_str(&verifier.sign(&ts, body)).unwrap(),
    );

    match handle(&verifier, &headers, body) {
        Ok(()) => println!("→ answer 200"),
        Err(e) => println!("→ answer 400: {e}"),
    }
}
