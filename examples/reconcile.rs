//! Reconciliation loop: everything changed since the last poll, oldest first.
//!
//! ```sh
//! P2PAY_BASE_URL=… P2PAY_API_KEY=… P2PAY_API_SECRET=… cargo run --example reconcile
//! ```

use chrono::{Duration, Utc};
use p2pay::{Client, ListOrdersQuery, StatementQuery};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::new(
        std::env::var("P2PAY_BASE_URL")?,
        std::env::var("P2PAY_API_KEY")?,
        std::env::var("P2PAY_API_SECRET")?,
    )?;

    let last_poll = Utc::now() - Duration::minutes(5);
    let query = ListOrdersQuery::new()
        .created_from(Utc::now() - Duration::hours(24))
        .updated_since(last_poll)
        .limit(200);

    let mut pages = client.deposits_paginator(query.clone());
    while let Some(page) = pages.next_page().await? {
        for d in page.orders {
            println!(
                "deposit {} {:<16} ฿{} ref={:?}",
                d.id,
                d.status.as_str(),
                d.amount,
                d.merchant_ref
            );
        }
    }

    for w in client.list_all_withdrawals(query).await? {
        println!(
            "withdrawal {} {:<18} filled ฿{:?} of ฿{}",
            w.id,
            w.status.as_str(),
            w.filled_amount,
            w.amount
        );
    }

    let b = client.balances().await?;
    println!(
        "available ฿{}  hold ฿{}  fee ฿{}",
        b.available, b.hold, b.fee_balance
    );

    let st = client
        .statement(
            &StatementQuery::new()
                .from(Utc::now() - Duration::days(1))
                .limit(20),
        )
        .await?;
    for row in st.rows {
        println!(
            "{:?} {:<10} {:?} → {:?}",
            row.at,
            row.row_type.as_str(),
            row.balance_before,
            row.balance_after
        );
    }
    Ok(())
}
