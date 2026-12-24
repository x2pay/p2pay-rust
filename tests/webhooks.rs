//! Every example webhook body from the API reference parses into its typed payload.

use p2pay::webhook::*;
use p2pay::*;
use reqwest::header::{HeaderMap, HeaderValue};

fn parse(body: &str) -> (WebhookEvent, EventData) {
    let ev = WebhookEvent::from_slice(body.as_bytes()).expect("envelope");
    let data = ev.data().expect("typed data");
    (ev, data)
}

#[test]
fn deposit_matched() {
    let (ev, data) = parse(
        r#"{ "id": "cb_01J8A…", "event": "deposit.matched", "type": "deposit", "status": "waiting_transfer",
  "createdAt": "2026-07-28T11:02:04.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "waiting_transfer", "amount": 100,
            "destination": { "bankCode": "KBANK", "accountNo": "1234567890",
                             "accountName": "Somchai J." },
            "payBefore": "2026-07-28T11:17:04.000Z",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    assert_eq!(ev.event, EventType::DepositMatched);
    assert_eq!(ev.kind.as_deref(), Some("deposit"));
    let EventData::DepositMatched(d) = data else {
        panic!()
    };
    assert_eq!(d.destination.unwrap().bank_code, BankCode::Kbank);
    assert_eq!(d.payer.unwrap().name.as_deref(), Some("Suda K."));
    assert_eq!(d.amount, Some(Baht::from_baht(100)));
}

#[test]
fn deposit_merchant_routed() {
    let (_, data) = parse(
        r#"{ "id": "cb_01J8B…", "event": "deposit.merchant_routed", "type": "deposit",
  "status": "merchant_routed", "createdAt": "2026-07-28T11:03:04.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "pending", "amount": 100,
            "destination": { "bankCode": "KBANK", "accountNo": "5550001111",
                             "accountName": "Your Shop Co." },
            "payBefore": "2026-07-28T11:18:04.000Z",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    let EventData::DepositMerchantRouted(d) = data else {
        panic!()
    };
    assert_eq!(d.status, DepositStatus::Pending);
    assert!(d.pay_before.is_some());
}

#[test]
fn deposit_completed() {
    let (_, data) = parse(
        r#"{ "id": "cb_01J8D…", "event": "deposit.completed", "type": "deposit", "status": "completed",
  "createdAt": "2026-07-28T11:06:31.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "completed", "amount": 100,
            "transRef": "015123456789012345", "merchantRouted": false,
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    let EventData::DepositCompleted(d) = data else {
        panic!()
    };
    assert_eq!(d.status, DepositStatus::Completed);
    assert!(d.status.is_terminal());
    assert_eq!(d.trans_ref.as_deref(), Some("015123456789012345"));
    assert_eq!(d.merchant_routed, Some(false));
}

#[test]
fn withdrawal_filled_held_closed_reopened() {
    let (_, data) = parse(
        r#"{ "id": "cb_01J8F…", "event": "withdrawal.filled", "type": "withdrawal", "status": "filled",
  "createdAt": "2026-07-28T11:06:31.000Z",
  "data": { "withdrawalId": "9f1c…", "merchantRef": "wd-1001", "status": "open",
            "fillAmount": 100, "filledAmount": 300, "totalAmount": 500 } }"#,
    );
    let EventData::WithdrawalFilled(d) = data else {
        panic!()
    };
    assert_eq!(d.status, WithdrawalStatus::Open);
    assert_eq!(d.total_amount - d.filled_amount, Baht::from_baht(200));

    let (_, data) = parse(
        r#"{ "id": "cb_01J8K…", "event": "withdrawal.held", "type": "withdrawal", "status": "held",
  "createdAt": "2026-07-28T12:01:00.000Z",
  "data": { "withdrawalId": "9f1c…", "merchantRef": "wd-1001", "status": "hold",
            "holdAmount": 200, "filledAmount": 300, "totalAmount": 500,
            "reason": "a slip on this bucket is awaiting an operator decision" } }"#,
    );
    let EventData::WithdrawalHeld(d) = data else {
        panic!()
    };
    assert_eq!(d.status, WithdrawalStatus::Hold);
    assert_eq!(d.hold_amount, Baht::from_baht(200));

    let (_, data) = parse(
        r#"{ "id": "cb_01J8G…", "event": "withdrawal.closed", "type": "withdrawal", "status": "closed",
  "createdAt": "2026-07-28T12:02:00.000Z",
  "data": { "withdrawalId": "9f1c…", "merchantRef": "wd-1001", "status": "completed_partial", "closeReason": "timeout",
            "filledAmount": 300, "refundedAmount": 200, "holdAmount": 0,
            "refundChurn": { "amount": 0, "count": 0 } } }"#,
    );
    let EventData::WithdrawalClosed(d) = data else {
        panic!()
    };
    assert!(d.status.is_terminal());
    assert_eq!(d.close_reason, Some(CloseReason::Timeout));
    assert_eq!(d.refunded_amount, Baht::from_baht(200));
    assert_eq!(d.refund_churn.unwrap().count, 0);

    let (_, data) = parse(
        r#"{ "id": "cb_01J8N…", "event": "withdrawal.reopened", "type": "withdrawal", "status": "reopened",
  "createdAt": "2026-07-28T12:01:30.000Z",
  "data": { "withdrawalId": "9f1c…", "merchantRef": "wd-1001", "status": "open", "attempt": 1,
            "remainingAmount": 200, "expiresAt": "2026-07-28T12:05:30.000Z" } }"#,
    );
    let EventData::WithdrawalReopened(d) = data else {
        panic!()
    };
    assert_eq!(d.attempt, 1);
}

#[test]
fn slip_events() {
    let (ev, data) = parse(
        r#"{ "id": "cb_01J8C…", "event": "deposit.slip_rejected", "type": "deposit",
  "status": "slip_rejected", "createdAt": "2026-07-28T11:07:12.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "waiting_transfer",
            "reason": "receiver account does not match the assigned destination",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    assert_eq!(ev.status.as_deref(), Some("slip_rejected"));
    let EventData::DepositSlipRejected(d) = data else {
        panic!()
    };
    assert_eq!(d.status, DepositStatus::WaitingTransfer);

    let (_, data) = parse(
        r#"{ "id": "cb_01J8D…", "event": "deposit.slip_undecided", "type": "deposit",
  "status": "slip_undecided", "createdAt": "2026-08-07T00:14:02.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "waiting_transfer",
            "reason": "Slip not found.",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    assert!(matches!(data, EventData::DepositSlipUndecided(_)));

    let (_, data) = parse(
        r#"{ "id": "cb_01J8P…", "event": "deposit.slip_partial", "type": "deposit",
  "status": "slip_partial", "createdAt": "2026-11-21T10:02:11.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "waiting_transfer",
            "amount": 1000, "receivedAmount": 800, "remainingAmount": 200,
            "slipId": "b41c…", "transRef": "015123456789012345",
            "payBefore": "2026-11-21T10:15:00.000Z",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    let EventData::DepositSlipPartial(d) = data else {
        panic!()
    };
    assert_eq!(d.slip_id.as_deref(), Some("b41c…"));
    assert_eq!(d.remaining_amount, Some(Baht::from_baht(200)));
}

#[test]
fn deposit_expired_and_cancelled() {
    let (_, data) = parse(
        r#"{ "id": "cb_01J8E…", "event": "deposit.expired", "type": "deposit", "status": "expired",
  "createdAt": "2026-07-28T11:17:05.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "expired", "merchantRouted": false,
            "payerBannedUntil": "2026-07-28T11:47:05.000Z", "reason": "closed by an operator",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    let EventData::DepositExpired(d) = data else {
        panic!()
    };
    assert!(d.payer_banned_until.is_some());
    assert_eq!(d.reason.as_deref(), Some("closed by an operator"));

    let (_, data) = parse(
        r#"{ "id": "cb_01J8H…", "event": "deposit.cancelled", "type": "deposit", "status": "cancelled",
  "createdAt": "2026-07-28T11:04:00.000Z",
  "data": { "depositId": "3a7e…", "merchantRef": "dep-2002", "status": "cancelled",
            "payerBannedUntil": "2026-07-28T11:34:00.000Z",
            "payer": { "bankCode": "SCB", "accountNo": "9876543210", "name": "Suda K." } } }"#,
    );
    let EventData::DepositCancelled(d) = data else {
        panic!()
    };
    assert_eq!(d.status, DepositStatus::Cancelled);
}

#[test]
fn topups() {
    let (_, data) = parse(
        r#"{ "id": "cb_01J8I…", "event": "topup.credited", "type": "topup", "status": "credited",
  "createdAt": "2026-07-28T09:00:00.000Z",
  "data": { "topupId": "71d0…", "status": "credited", "target": "fee",
            "thbCredit": 3323.30, "topupFee": 0, "profitBps": 50,
            "rateMicros": 33332500, "marketRateMicros": 33500000 } }"#,
    );
    let EventData::TopupCredited(d) = data else {
        panic!()
    };
    assert_eq!(d.thb_credit, Baht::from_satang(332_330));
    assert_eq!(d.rate_micros, Some(33_332_500));

    let (_, data) = parse(
        r#"{ "id": "cb_01J8J…", "event": "topup.rejected", "type": "topup", "status": "rejected",
  "createdAt": "2026-07-28T09:05:00.000Z",
  "data": { "topupId": "71d0…", "status": "rejected", "reason": "tx hash not found on chain" } }"#,
    );
    let EventData::TopupRejected(d) = data else {
        panic!()
    };
    assert_eq!(d.reason.as_deref(), Some("tx hash not found on chain"));
}

#[test]
fn terminal_deposit_events_parse_without_status() {
    // The abbreviated `deposit.completed` sample on the /docs Webhooks page.
    let (_, data) = parse(
        r#"{ "id": "cb_01J8…", "event": "deposit.completed", "createdAt": "2026-07-28T11:06:31.000Z",
  "data": { "depositId": "3a7e…", "withdrawalId": "9f1c…", "amount": 100 } }"#,
    );
    let EventData::DepositCompleted(d) = data else {
        panic!()
    };
    assert_eq!(d.status, DepositStatus::Completed);
    assert_eq!(d.amount, Some(Baht::from_baht(100)));
    assert_eq!(d.extra["withdrawalId"], "9f1c…");

    let (_, data) =
        parse(r#"{ "id": "x", "event": "deposit.expired", "data": { "depositId": "d1" } }"#);
    assert!(matches!(data, EventData::DepositExpired(d) if d.status == DepositStatus::Expired));
    let (_, data) =
        parse(r#"{ "id": "x", "event": "deposit.cancelled", "data": { "depositId": "d1" } }"#);
    assert!(matches!(data, EventData::DepositCancelled(d) if d.status == DepositStatus::Cancelled));

    // A status the server does send always wins, and open events still require one.
    let (_, data) = parse(
        r#"{ "id": "x", "event": "deposit.completed", "data": { "depositId": "d1", "status": "verifying" } }"#,
    );
    assert!(matches!(data, EventData::DepositCompleted(d) if d.status == DepositStatus::Verifying));
    let ev = WebhookEvent::from_slice(
        br#"{ "id": "x", "event": "deposit.matched", "data": { "depositId": "d1" } }"#,
    )
    .unwrap();
    assert!(ev.data().is_err());
}

#[test]
fn unknown_event_is_kept() {
    let (ev, data) = parse(r#"{ "id": "x", "event": "payout.teleported", "data": { "a": 1 } }"#);
    assert_eq!(ev.event, EventType::Other("payout.teleported".into()));
    assert!(matches!(data, EventData::Unknown(v) if v["a"] == 1));
}

#[test]
fn verify_with_header_map() {
    let secret = "sk_test_456";
    let body = br#"{"id":"cb_1","event":"deposit.cancelled","type":"deposit","status":"cancelled","data":{"depositId":"d1","status":"cancelled"}}"#;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .to_string();
    let verifier = WebhookVerifier::new(secret);
    let sig = verifier.sign(&ts, body);

    let mut headers = HeaderMap::new();
    headers.insert(HEADER_TIMESTAMP, HeaderValue::from_str(&ts).unwrap());
    headers.insert(HEADER_SIGNATURE, HeaderValue::from_str(&sig).unwrap());
    headers.insert(HEADER_ATTEMPT, HeaderValue::from_static("3"));

    let ev = verifier.verify_headers(&headers, body).unwrap();
    assert_eq!(ev.id, "cb_1");
    assert_eq!(attempt(&headers), Some(3));

    // The client hands out a verifier with the same secret.
    let client = Client::new("https://pay.example.com", "k", secret).unwrap();
    client
        .webhook_verifier()
        .verify_headers(&headers, body)
        .unwrap();

    let wrong = WebhookVerifier::new("other");
    assert!(matches!(
        wrong.verify_headers(&headers, body),
        Err(WebhookError::InvalidSignature)
    ));
    headers.remove(HEADER_SIGNATURE);
    assert!(matches!(
        verifier.verify_headers(&headers, body),
        Err(WebhookError::MissingHeader("x-p2pay-signature"))
    ));
}
