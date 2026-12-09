//! Create a deposit, show the destination, submit a slip.
//!
//! ```sh
//! P2PAY_BASE_URL=https://pay.example.com:7788 P2PAY_API_KEY=… P2PAY_API_SECRET=… \
//!   cargo run --example deposit_flow -- <slip-qr-payload>
//! ```

use p2pay::{ApiError, BankCode, Client, CreateDeposit, ErrorCode, SlipOutcome, SubmitSlip};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::new(
        std::env::var("P2PAY_BASE_URL")?,
        std::env::var("P2PAY_API_KEY")?,
        std::env::var("P2PAY_API_SECRET")?,
    )?;

    // Optional pre-flight: what will match right now?
    let pool = client.liquidity().await?;
    println!(
        "pool: {} open buckets, max matchable ฿{}",
        pool.open_withdrawals, pool.max_matchable
    );

    let req = CreateDeposit::new(
        format!("demo-{}", uuid_like()),
        500,
        BankCode::Scb,
        "9876543210",
    )
    .payer_name("Suda K.");

    let deposit = match client.create_deposit(&req).await {
        Ok(d) => d.into_inner(),
        Err(e) => match e.api() {
            // The payer already has one of OUR deposits open: send them back to it.
            Some(ApiError {
                code: ErrorCode::PayerHasOpenDeposit,
                deposit: Some(open),
                ..
            }) => (**open).clone(),
            Some(ApiError {
                code: ErrorCode::PayerBanned,
                message,
                ..
            }) => {
                return Err(format!("payer banned: {message:?}").into());
            }
            _ => return Err(e.into()),
        },
    };

    match deposit.destination_account() {
        Some(acct) => println!(
            "transfer ฿{} to {} {} ({}) before {:?}",
            deposit.amount,
            acct.bank_code,
            acct.account_no,
            acct.account_name.unwrap_or_default(),
            deposit.pay_before
        ),
        // Normal when liquidity is thin: the account arrives by `deposit.matched` webhook.
        None => println!(
            "deposit {} is {} — waiting for deposit.matched",
            deposit.id, deposit.status
        ),
    }

    if let Some(payload) = std::env::args().nth(1) {
        match client
            .submit_slip(&deposit.id, &SubmitSlip::payload(payload))
            .await?
        {
            SlipOutcome::Verified { .. } => println!("paid ✔"),
            SlipOutcome::Partial {
                remaining_amount, ..
            } => println!("counted, still owes {remaining_amount:?}"),
            SlipOutcome::Rejected { message, .. } => {
                println!("rejected (still payable): {message:?}")
            }
            other => println!("verdict pending, wait for the webhook: {other:?}"),
        }
    }
    Ok(())
}

fn uuid_like() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}
