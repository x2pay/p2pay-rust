//! Live smoke test: `cargo run --example smoke -- <base-url>`.
//! Calls the unauthenticated endpoints, then one signed call with whatever
//! credentials are in P2PAY_API_KEY / P2PAY_API_SECRET (dummy ones by default).

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "https://api-cluster01.p2pay.cash".into());
    let key = std::env::var("P2PAY_API_KEY").unwrap_or_else(|_| "dummy-key".into());
    let secret = std::env::var("P2PAY_API_SECRET").unwrap_or_else(|_| "dummy-secret".into());
    let client = p2pay::Client::builder()
        .base_url(base)
        .api_key(key)
        .api_secret(secret)
        .max_retries(0)
        .build()?;
    println!("health:  {:?}", client.health().await?);
    println!("version: {:?}", client.version().await?);
    match client.balances().await {
        Ok(b) => println!("balances: {b:?}"),
        Err(e) => println!("balances error: {e}\n  code = {:?}", e.code()),
    }
    Ok(())
}
