use dispersion::{
    ib::Feed,
    market::{default_expiry, today},
};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port = std::env::var("IB_PORT")
        .unwrap_or("7496".to_owned())
        .parse()?;
    let date = std::env::args()
        .nth(1)
        .map(|d| d.parse())
        .transpose()?
        .unwrap_or_else(|| default_expiry(today()));
    let feed = Feed::connect(port, 19613).await?;
    let snap = feed
        .scan(date, &|state, i, n| {
            if i % 10 == 0 || i == n {
                println!("{state} {i}/{n}")
            }
        })
        .await;
    feed.close().await;
    let snap = snap?;
    println!(
        "{} Paare, {} Ausschlüsse, {}",
        snap.pairs.len(),
        snap.issues.len(),
        snap.expiry
    );
    for err in &snap.issues {
        println!("{}: {}", err.symbol, err.reason)
    }
    snap.save_to(std::path::Path::new(dispersion::market::SCAN_FILE))?;
    println!("Gespeichert in {}", dispersion::market::SCAN_FILE);
    Ok(())
}
