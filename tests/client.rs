//! Client tests against a mock server that re-verifies every signature the
//! way the gateway does: over `{ts}.{nonce}.{METHOD}.{path?query}.{raw body}`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use p2pay::*;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path, query_param};
use wiremock::{Match, Mock, MockServer, Request, ResponseTemplate};

const KEY: &str = "pk_test_123";
const SECRET: &str = "sk_test_456";

/// Matches only correctly signed requests, and records nonces.
#[derive(Clone, Default)]
struct Signed {
    nonces: Arc<Mutex<Vec<String>>>,
}

impl Match for Signed {
    fn matches(&self, req: &Request) -> bool {
        let h = |n: &str| {
            req.headers
                .get(n)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let (Some(key), Some(ts), Some(nonce), Some(sig)) = (
            h("x-api-key"),
            h("x-timestamp"),
            h("x-nonce"),
            h("x-signature"),
        ) else {
            return false;
        };
        if key != KEY {
            return false;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        if (now - ts.parse::<i64>().unwrap()).abs() > 300 {
            return false;
        }
        let mut path = req.url.path().to_string();
        if let Some(q) = req.url.query() {
            path.push('?');
            path.push_str(q);
        }
        let expected = p2pay::signing::sign_request(
            SECRET,
            &ts,
            &nonce,
            req.method.as_str(),
            &path,
            &req.body,
        );
        if expected != sig {
            return false;
        }
        if !req.body.is_empty() && h("content-type").as_deref() != Some("application/json") {
            return false;
        }
        self.nonces.lock().unwrap().push(nonce);
        true
    }
}

async fn setup() -> (MockServer, Client) {
    let server = MockServer::start().await;
    let client = Client::builder()
        .base_url(server.uri())
        .api_key(KEY)
        .api_secret(SECRET)
        .retry_delay(Duration::from_millis(1))
        .build()
        .unwrap();
    (server, client)
}

fn deposit_json() -> Value {
    json!({ "id": "3a7e0000-0000-4000-8000-000000000001", "merchant_ref": "dep-2002", "amount": 100,
        "status": "waiting_transfer", "withdrawal_id": "9f1c0000-0000-4000-8000-000000000002",
        "dest_bank_code": "KBANK", "dest_account_no": "1234567890", "dest_account_name": "Somchai J.",
        "payBefore": "2026-07-29T11:17:04.000Z", "expires_at": "2026-07-28T12:00:00.000Z",
        "created_at": "2026-07-28T11:00:00.000Z", "updated_at": "2026-07-28T11:00:00.000Z",
        "createdVia": "api", "created_ip": "203.0.113.9" })
}

#[tokio::test]
async fn unauthenticated_endpoints() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/healthz"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"ok": true, "version": "1.5.5"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"name": "p2pay", "version": "1.5.5"})),
        )
        .mount(&server)
        .await;
    let h = client.health().await.unwrap();
    assert!(h.ok);
    assert_eq!(client.version().await.unwrap().version, "1.5.5");
    let reqs = server.received_requests().await.unwrap();
    assert!(reqs.iter().all(|r| r.headers.get("x-signature").is_none()));
}

#[tokio::test]
async fn create_deposit_signed_body_and_replay_flag() {
    let (server, client) = setup().await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits"))
        .and(Signed::default())
        .and(body_json(
            json!({ "merchantRef": "dep-2002", "amount": 100, "payerBankCode": "SCB",
            "payerAccountNo": "9876543210", "payerName": "Suda K.", "payTheme": "halo",
            "callbackUrl": "https://shop.example.com/hooks/this-order" }),
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(deposit_json()))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(deposit_json()))
        .mount(&server)
        .await;

    // "004"-style aliases are canonicalised client-side; "SCB" is already canonical.
    let req = CreateDeposit::new("dep-2002", 100, "014", "9876543210")
        .payer_name("Suda K.")
        .pay_theme(PayTheme::Halo)
        .callback_url("https://shop.example.com/hooks/this-order");
    let first = client.create_deposit(&req).await.unwrap();
    assert!(!first.replayed);
    assert_eq!(first.status, DepositStatus::WaitingTransfer);
    assert_eq!(first.amount, Baht::from_baht(100));
    assert_eq!(first.created_via, Some(CreatedVia::Api));
    assert_eq!(
        first.extra.get("created_ip").and_then(Value::as_str),
        Some("203.0.113.9")
    );
    let acct = first.destination_account().unwrap();
    assert_eq!(acct.bank_code, BankCode::Kbank);
    assert_eq!(acct.account_no, "1234567890");

    let again = client.create_deposit(&req).await.unwrap();
    assert!(again.replayed);
}

#[tokio::test]
async fn pending_deposit_has_no_destination() {
    let (server, client) = setup().await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(201).set_body_json(
            json!({ "id": "3a7e", "merchant_ref": "d",
            "amount": 100, "status": "pending", "withdrawal_id": null, "dest_bank_code": null,
            "dest_account_no": null, "payBefore": null }),
        ))
        .mount(&server)
        .await;
    let d = client
        .create_deposit(&CreateDeposit::new("d", 100, BankCode::Scb, "1"))
        .await
        .unwrap();
    assert_eq!(d.status, DepositStatus::Pending);
    assert!(d.destination_account().is_none());
    assert!(d.pay_before.is_none());
}

#[tokio::test]
async fn create_deposit_url_returns_pay_url() {
    let (server, client) = setup().await;
    let mut body = deposit_json();
    body["payUrl"] = json!("https://api.p2pay.cash/pay/9f2c");
    Mock::given(method("POST"))
        .and(path("/v1/deposits/url"))
        .and(Signed::default())
        .and(body_json(json!({ "merchantRef": "dep-2002", "amount": 100, "payerBankCode": "SCB",
            "payerAccountNo": "9876543210", "redirectUrl": "https://shop.example.com/thanks?order=2002" })))
        .respond_with(ResponseTemplate::new(201).set_body_json(body))
        .mount(&server)
        .await;
    let req = CreateDeposit::new("dep-2002", 100, BankCode::Scb, "9876543210")
        .with_redirect_url("https://shop.example.com/thanks?order=2002");
    let res = client.create_deposit_url(&req).await.unwrap();
    assert_eq!(res.pay_url, "https://api.p2pay.cash/pay/9f2c");
    assert_eq!(res.deposit.id, "3a7e0000-0000-4000-8000-000000000001");
    assert!(!res.deposit.extra.contains_key("payUrl"));
}

#[tokio::test]
async fn payer_has_open_deposit_carries_order() {
    let (server, client) = setup().await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits/url"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "error": "PAYER_HAS_OPEN_DEPOSIT",
            "message": "this payer account already has deposit cea6560a-… open (waiting_transfer)",
            "deposit": { "id": "cea6560a-ebc7-45b7-a16c-0b3d3e107a7d", "merchant_ref": "dep-2001",
                "amount": 100, "status": "waiting_transfer", "dest_bank_code": "SCB",
                "dest_account_no": "1234567890", "dest_account_name": "Somchai J.",
                "payBefore": "2026-07-29T11:17:04.000Z" },
            "payUrl": "https://pay.example.com/pay/9f3c" })))
        .mount(&server)
        .await;
    let err = client
        .create_deposit_url(&CreateDeposit::new("x", 100, BankCode::Scb, "1").into())
        .await
        .unwrap_err();
    let api = err.api().unwrap();
    assert_eq!(api.status, 409);
    assert_eq!(api.code, ErrorCode::PayerHasOpenDeposit);
    assert_eq!(
        api.deposit.as_ref().unwrap().merchant_ref.as_deref(),
        Some("dep-2001")
    );
    assert_eq!(
        api.pay_url.as_deref(),
        Some("https://pay.example.com/pay/9f3c")
    );
    assert!(!err.is_retryable());
}

#[tokio::test]
async fn validation_and_unknown_errors() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/balances"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "error": "VALIDATION",
            "issues": [{ "path": ["limit"], "message": "too big" }] })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/liquidity"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>bad gateway</html>"))
        .mount(&server)
        .await;
    let e = client.balances().await.unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Validation));
    assert!(e.api().unwrap().issues.is_some());
    let e = client.liquidity().await.unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Other("HTTP_502".into())));
    assert_eq!(
        e.api().unwrap().message.as_deref(),
        Some("<html>bad gateway</html>")
    );
}

#[tokio::test]
async fn retries_busy_with_fresh_nonce() {
    let (server, client) = setup().await;
    let signed = Signed::default();
    Mock::given(method("POST"))
        .and(path("/v1/deposits"))
        .and(signed.clone())
        .respond_with(
            ResponseTemplate::new(503)
                .insert_header("retry-after", "0")
                .set_body_json(json!({ "error": "BUSY" })),
        )
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits"))
        .and(signed.clone())
        .respond_with(ResponseTemplate::new(201).set_body_json(deposit_json()))
        .mount(&server)
        .await;
    let d = client
        .create_deposit(&CreateDeposit::new("dep-2002", 100, BankCode::Scb, "1"))
        .await
        .unwrap();
    assert!(!d.replayed);
    let nonces = signed.nonces.lock().unwrap().clone();
    assert_eq!(nonces.len(), 3);
    assert_ne!(nonces[0], nonces[1]);
    assert_ne!(nonces[1], nonces[2]);
}

#[tokio::test]
async fn gives_up_after_max_retries() {
    let server = MockServer::start().await;
    let client = Client::builder()
        .base_url(server.uri())
        .api_key(KEY)
        .api_secret(SECRET)
        .max_retries(1)
        .retry_delay(Duration::from_millis(1))
        .build()
        .unwrap();
    Mock::given(method("GET"))
        .and(path("/v1/balances"))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({ "error": "MAINTENANCE" })))
        .expect(2)
        .mount(&server)
        .await;
    let e = client.balances().await.unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Maintenance));
    assert!(e.is_retryable());
}

#[tokio::test]
async fn get_and_cancel_deposit() {
    let (server, client) = setup().await;
    let id = "3a7e0000-0000-4000-8000-000000000001";
    Mock::given(method("GET"))
        .and(path(format!("/v1/deposits/{id}")))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(deposit_json()))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/v1/deposits/{id}/cancel")))
        .and(Signed::default())
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "status": "cancelled",
            "payerBannedUntil": "2026-07-28T11:35:00.000Z" })),
        )
        .mount(&server)
        .await;
    assert_eq!(client.get_deposit(id).await.unwrap().id, id);
    let c = client.cancel_deposit(id).await.unwrap();
    assert_eq!(c.status, DepositStatus::Cancelled);
    assert!(c.payer_banned_until.is_some());
    // The cancel had no body, so no content-type either.
    let reqs = server.received_requests().await.unwrap();
    let cancel = reqs
        .iter()
        .find(|r| r.url.path().ends_with("/cancel"))
        .unwrap();
    assert!(cancel.body.is_empty());
    assert!(cancel.headers.get("content-type").is_none());
    assert!(client.get_deposit("../balances").await.is_err());
}

#[tokio::test]
async fn slip_outcomes() {
    let (server, client) = setup().await;
    let cases: Vec<(&str, u16, Value)> = vec![
        (
            "d1",
            200,
            json!({ "slipId": "s1", "status": "verified", "depositStatus": "completed", "late": false }),
        ),
        (
            "d2",
            200,
            json!({ "slipId": "s2", "status": "partial", "depositStatus": "waiting_transfer",
            "amount": 1000, "receivedAmount": 800, "remainingAmount": 200 }),
        ),
        (
            "d3",
            409,
            json!({ "error": "SLIP_REJECTED", "message": "receiver account does not match the assigned destination",
            "slipId": "s3", "depositStatus": "waiting_transfer" }),
        ),
        ("d4", 202, json!({ "slipId": "s4", "status": "verifying" })),
        (
            "d5",
            202,
            json!({ "slipId": "s5", "status": "review", "reviewCaseId": "rc1" }),
        ),
        (
            "d6",
            202,
            json!({ "slipId": "s6", "status": "review", "reason": "Slip not found." }),
        ),
        (
            "d7",
            409,
            json!({ "error": "SLIP_REJECTED", "code": "SLIP_ALREADY_COUNTED", "slipId": "s7" }),
        ),
        (
            "d10",
            409,
            json!({ "error": "SLIP_ALREADY_COUNTED", "message": "already counted", "slipId": "s10",
            "depositStatus": "waiting_transfer" }),
        ),
        (
            "d11",
            409,
            json!({ "error": "INVALID_STATE", "code": "SLIP_ALREADY_COUNTED" }),
        ),
    ];
    for (id, status, body) in &cases {
        Mock::given(method("POST"))
            .and(path(format!("/v1/deposits/{id}/slip")))
            .and(Signed::default())
            .respond_with(ResponseTemplate::new(*status).set_body_json(body.clone()))
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/v1/deposits/d8/slip"))
        .and(body_json(json!({ "image": "iVBORw0KGgo=" })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": "QR_NOT_FOUND" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits/d9/slip"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({ "error": "INVALID_STATE" })))
        .mount(&server)
        .await;

    let slip = SubmitSlip::payload("00420101021229370016A000000677010111");
    let o = client.submit_slip("d1", &slip).await.unwrap();
    assert!(o.is_paid());
    assert_eq!(o.slip_id(), Some("s1"));

    match client.submit_slip("d2", &slip).await.unwrap() {
        SlipOutcome::Partial {
            received_amount,
            remaining_amount,
            ..
        } => {
            assert_eq!(received_amount, Some(Baht::from_baht(800)));
            assert_eq!(remaining_amount, Some(Baht::from_baht(200)));
        }
        o => panic!("{o:?}"),
    }
    match client.submit_slip("d3", &slip).await.unwrap() {
        SlipOutcome::Rejected {
            deposit_status,
            message,
            slip_id,
            ..
        } => {
            assert_eq!(deposit_status, Some(DepositStatus::WaitingTransfer));
            assert!(message.unwrap().contains("receiver"));
            assert_eq!(slip_id.as_deref(), Some("s3"));
        }
        o => panic!("{o:?}"),
    }
    let o = client.submit_slip("d4", &slip).await.unwrap();
    assert!(matches!(o, SlipOutcome::Verifying { .. }) && o.is_pending());
    assert!(matches!(
        client.submit_slip("d5", &slip).await.unwrap(),
        SlipOutcome::Review {
            review_case_id: Some(_),
            ..
        }
    ));
    assert!(matches!(
        client.submit_slip("d6", &slip).await.unwrap(),
        SlipOutcome::Review {
            reason: Some(_),
            ..
        }
    ));
    // An already-counted slip is an outcome wherever the server puts the code.
    for id in ["d7", "d10", "d11"] {
        let o = client.submit_slip(id, &slip).await.unwrap();
        assert!(
            matches!(&o, SlipOutcome::Rejected { code: Some(c), .. } if c == "SLIP_ALREADY_COUNTED"),
            "{id}: {o:?}"
        );
    }
    // A plain rejection has no finer code.
    assert!(matches!(
        client.submit_slip("d3", &slip).await.unwrap(),
        SlipOutcome::Rejected { code: None, .. }
    ));
    let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let e = client
        .submit_slip("d8", &SubmitSlip::image_bytes(png))
        .await
        .unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::QrNotFound));
    let e = client.submit_slip("d9", &slip).await.unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::InvalidState));
}

#[tokio::test]
async fn sender_appeal_flow() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/deposits/a3f1/sender-appeal"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "depositId": "a3f1", "merchantRef": "ORDER-10231", "amount": 1000, "eligible": true,
            "blocked": null, "slip": { "id": "b7d2", "createdAt": "2026-11-21T14:32:08.441Z", "hasImage": true },
            "openCases": 1, "refusedSlips": 1, "deadline": "2026-11-21T15:02:00.000Z" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits/a3f1/sender-appeal"))
        .and(Signed::default())
        .and(body_json(json!({ "bankCode": "KBANK", "accountNo": "1234567890", "accountName": "นายสมชาย ใจดี" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "appealId": "c9e4", "passed": false,
            "result": "not_filed", "fields": { "accountNo": "MISMATCH" }, "nameCheck": "match" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/deposits/bad/sender-appeal"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "error": "INVALID_APPEAL",
            "fields": { "bankCode": "INVALID", "accountName": "REQUIRED" } })),
        )
        .mount(&server)
        .await;

    let el = client.sender_appeal_eligibility("a3f1").await.unwrap();
    assert!(el.eligible);
    assert_eq!(el.slip.unwrap().has_image, Some(true));
    assert_eq!(el.amount, Some(Baht::from_baht(1000)));

    let r = client
        .sender_appeal(
            "a3f1",
            &SenderAppeal::new("004", "1234567890", "นายสมชาย ใจดี"),
        )
        .await
        .unwrap();
    assert!(!r.passed);
    assert_eq!(r.result, AppealResult::NotFiled);
    assert_eq!(r.fields.unwrap().account_no, Some(FieldIssue::Mismatch));
    assert_eq!(r.name_check, Some(NameCheck::Match));

    let e = client
        .sender_appeal("bad", &SenderAppeal::new("??", "1", ""))
        .await
        .unwrap_err();
    let f = e.api().unwrap().fields.clone().unwrap();
    assert_eq!(f.bank_code, Some(FieldIssue::Invalid));
    assert_eq!(f.account_name, Some(FieldIssue::Required));
}

#[tokio::test]
async fn withdrawals() {
    let (server, client) = setup().await;
    Mock::given(method("POST"))
        .and(path("/v1/withdrawals"))
        .and(Signed::default())
        .and(body_json(json!({ "merchantRef": "wd-1002", "amount": 5000, "bankCode": "KBANK",
            "accountNo": "1234567890", "accountName": "Somchai J.", "fillMode": "full_only", "sizeCap": 2 })))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "id": "w1", "merchant_ref": "wd-1002",
            "amount": 5000, "bank_code": "KBANK", "account_no": "1234567890", "account_name": "Somchai J.",
            "reserved_amount": 0, "filled_amount": 0, "deposit_count": 0, "size_cap": 2, "refund_amt": 0,
            "refund_cnt": 0, "fill_mode": "full_only", "reopen_count": 0, "min_slip_amount": 2500,
            "status": "open", "close_reason": null, "expires_at": "2026-07-28T12:00:00.000Z",
            "created_at": "2026-07-28T11:55:00.000Z", "updated_at": "2026-07-28T11:55:00.000Z" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/withdrawals/w1"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": "w1", "merchant_ref": "wd-1001",
            "amount": 500, "filled_amount": 200, "status": "open", "deposits": [
              { "id": "3a7e", "amount": 200, "status": "completed", "match_status": "verified",
                "slip_id": "8c11", "slip_status": "verified", "slip_payload": "0042",
                "matched_at": "2026-07-28T11:02:04.000Z", "completed_at": "2026-07-28T11:06:31.000Z" },
              { "id": "9b02", "amount": 300, "status": "waiting_transfer", "match_status": "reserved",
                "slip_id": null, "slip_status": null, "slip_payload": null,
                "matched_at": "2026-07-28T11:04:10.000Z", "completed_at": null } ] })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/withdrawals/w1/cancel"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "status": "closing" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/withdrawals"))
        .and(body_json(
            json!({ "merchantRef": "wd-blocked", "amount": 500, "bankCode": "KBANK",
            "accountNo": "1", "accountName": "x" }),
        ))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({ "error": "DESTINATION_BLOCKED",
            "message": "blocked by the platform — ref R-123" })),
        )
        .mount(&server)
        .await;

    let w = client
        .create_withdrawal(
            &CreateWithdrawal::new("wd-1002", 5000, BankCode::Kbank, "1234567890", "Somchai J.")
                .full_only(Some(2)),
        )
        .await
        .unwrap();
    assert_eq!(w.fill_mode, Some(FillMode::FullOnly));
    assert_eq!(w.min_slip_amount, Some(Baht::from_baht(2500)));

    let w = client.get_withdrawal("w1").await.unwrap();
    assert_eq!(w.deposits.len(), 2);
    assert_eq!(w.deposits[0].match_status, Some(MatchStatus::Verified));
    assert_eq!(w.deposits[1].slip_id, None);
    assert_eq!(
        w.deposits.iter().map(|d| d.amount).sum::<Baht>(),
        Baht::from_baht(500)
    );

    let c = client.cancel_withdrawal("w1").await.unwrap();
    assert_eq!(c.status, WithdrawalStatus::Closing);
    assert!(!c.status.is_terminal());

    let e = client
        .create_withdrawal(&CreateWithdrawal::new(
            "wd-blocked",
            500,
            BankCode::Kbank,
            "1",
            "x",
        ))
        .await
        .unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::DestinationBlocked));
}

#[tokio::test]
async fn pagination_walks_cursor() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/deposits"))
        .and(query_param("cursor", "c1"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "orders": [{ "id": "o2", "merchant_ref": "r2", "amount": 200, "status": "expired" }],
            "nextCursor": null, "hasMore": false, "limit": 1 })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/deposits"))
        .and(query_param("createdFrom", "2026-09-23T18:30:00+07:00"))
        .and(query_param("status", "completed"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "orders": [{ "id": "o1", "merchant_ref": "r1", "amount": 500, "status": "completed",
                "payer_bank_code": "SCB", "payer_account_no": "5500001111", "payer_name": "Nattapong S.",
                "created_via": "portal", "notify_callbacks": true }],
            "nextCursor": "c1", "hasMore": true, "limit": 1,
            "window": { "createdFrom": "2026-09-22T11:00:00.000Z", "createdTo": "2026-09-23T11:00:00.000Z" } })))
        .mount(&server)
        .await;

    let q = ListOrdersQuery::new()
        .created_from("2026-09-23T18:30:00+07:00")
        .status(DepositStatus::Completed)
        .limit(1);
    let all = client.list_all_deposits(q).await.unwrap();
    assert_eq!(
        all.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        ["o1", "o2"]
    );
    assert_eq!(all[0].created_via, Some(CreatedVia::Portal));
    assert_eq!(all[0].payer_bank_code, Some(BankCode::Scb));
}

#[tokio::test]
async fn withdrawals_list() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/withdrawals"))
        .and(query_param("merchantRef", "wd 3001&x"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "orders": [{ "id": "9f1c",
            "merchant_ref": "wd-3001", "amount": 500, "bank_code": "KBANK", "account_no": "1234567890",
            "account_name": "Somchai J.", "reserved_amount": 300, "filled_amount": 300, "deposit_count": 3,
            "refund_amt": 200, "refund_cnt": 1, "status": "completed_partial", "close_reason": "timeout",
            "created_at": "2026-09-23T10:31:00.000Z", "updated_at": "2026-09-23T11:02:00.000Z",
            "created_via": "api", "notify_callbacks": true }],
            "nextCursor": null, "hasMore": false, "limit": 50,
            "window": { "createdFrom": "2026-09-22T11:00:00.000Z", "createdTo": "2026-09-23T11:00:00.000Z" } })))
        .mount(&server)
        .await;
    let page = client
        .list_withdrawals(&ListOrdersQuery::new().merchant_ref("wd 3001&x"))
        .await
        .unwrap();
    assert!(!page.has_more);
    assert_eq!(page.orders[0].close_reason, Some(CloseReason::Timeout));
    assert_eq!(page.orders[0].status, WithdrawalStatus::CompletedPartial);
    assert!(page.window.unwrap().created_from.is_some());
}

#[tokio::test]
async fn balances_liquidity_statement() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/balances"))
        .and(Signed::default())
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "available": 12500, "hold": 500, "feeBalance": 980 })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/liquidity"))
        .and(Signed::default())
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "open_withdrawals": 12,
            "max_matchable": 2500, "total_capacity": 12400, "median_remaining": 400 })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/statement"))
        .and(query_param("from", "2026-07-01"))
        .and(query_param("to", "1785211324"))
        .and(query_param("limit", "50"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "rows": [
              { "type": "deposit", "at": "2026-07-28T11:04:12.000Z", "depositId": "3a7e", "matchId": "8b2f",
                "channel": "p2p", "amount": 100, "fee": 2.5, "partnerShare": 1, "status": "completed",
                "balanceBefore": 12497.50, "balanceAfter": 12597.50,
                "feeBalanceBefore": 982.50, "feeBalanceAfter": 980 },
              { "type": "withdrawal", "at": "2026-07-28T10:31:00.000Z", "withdrawalId": "9f1c",
                "requested": 500, "received": 300, "refunded": 200, "fee": 6,
                "status": "completed_partial", "closeReason": "timeout" },
              { "type": "clawback", "withdrawalId": "9f1c", "withdrawalRef": "wd-1", "amount": 50, "reason": "overfill" }
            ],
            "summary": { "from": "2026-07-01T00:00:00.000Z", "to": "2026-07-31T16:59:59.999Z",
              "balances": { "available": { "opening": 10000, "closing": 12597.50 },
                            "feeBalance": { "opening": 1000, "closing": 980 } },
              "deposits": { "count": 12, "amount": 1200, "fee": 30, "partnerShare": 12 },
              "withdrawals": { "count": 3, "requested": 1500, "received": 900, "refunded": 600, "fee": 18 },
              "topups": { "count": 1, "thbCredited": 3323.30 },
              "transfers": { "count": 1, "amount": 250 } } })))
        .mount(&server)
        .await;

    let b = client.balances().await.unwrap();
    assert_eq!(b.fee_balance, Baht::from_baht(980));
    let l = client.liquidity().await.unwrap();
    assert_eq!(l.open_withdrawals, 12);
    assert_eq!(l.max_matchable, Baht::from_baht(2500));

    let s = client
        .statement(
            &StatementQuery::new()
                .from(TimeParam::date(2026, 7, 1))
                .to(TimeParam::unix_seconds(1785211324))
                .limit(50),
        )
        .await
        .unwrap();
    assert_eq!(s.rows.len(), 3);
    assert_eq!(s.rows[0].fee, Some(Baht::from_satang(250)));
    assert_eq!(s.rows[0].balance_after, Some(Baht::from_satang(1_259_750)));
    assert_eq!(s.rows[1].row_type, StatementRowType::Withdrawal);
    assert_eq!(s.rows[2].row_type, StatementRowType::Clawback);
    let sum = s.summary.unwrap();
    assert_eq!(
        sum.topups.unwrap().thb_credited,
        Some(Baht::from_satang(332_330))
    );
    assert_eq!(
        sum.balances.unwrap().available.unwrap().closing,
        Baht::from_satang(1_259_750)
    );
}

#[tokio::test]
async fn request_json_escape_hatch() {
    let (server, client) = setup().await;
    Mock::given(method("GET"))
        .and(path("/v1/something-new"))
        .and(query_param("a", "1 2"))
        .and(Signed::default())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": 1 })))
        .mount(&server)
        .await;
    let v = client
        .request_json::<Value>(Method::GET, "/v1/something-new", &[("a", "1 2")], None)
        .await
        .unwrap();
    assert_eq!(v["ok"], 1);
}

#[tokio::test]
async fn wrong_secret_is_not_accepted_by_matcher() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/balances"))
        .and(Signed::default())
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "available": 1, "hold": 0, "feeBalance": 0 })),
        )
        .mount(&server)
        .await;
    let bad = Client::new(server.uri(), KEY, "not-the-secret").unwrap();
    let e = bad.balances().await.unwrap_err();
    assert_eq!(e.api().unwrap().status, 404); // matcher refused it
    let good = Client::new(server.uri(), KEY, SECRET).unwrap();
    assert_eq!(good.balances().await.unwrap().available, Baht::from_baht(1));
}
