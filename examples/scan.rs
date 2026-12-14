//! Full read-only scan without the app. Writes `local/scan.json`.
//! cargo run --release --example scan -- [YYYY-MM-DD]
use anyhow::Context;
use dispersion::{
    ib::{Feed, ScanInput},
    inputs::{DATA_DIR, Earnings, Weights},
    market::{default_expiry, today},
    selection::Settings,
};
use std::path::Path;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if let Some(home) = std::env::var_os("DISPERSION_HOME") {
        std::env::set_current_dir(home)?;
    }
    let port = std::env::var("IB_PORT")
        .unwrap_or("7496".to_owned())
        .parse()?;
    let date = std::env::args()
        .nth(1)
        .map(|d| d.parse())
        .transpose()?
        .unwrap_or_else(|| default_expiry(today()));
    let dir = Path::new(DATA_DIR);
    let weights = Weights::load(dir)?.context("Keine Indexgewichte in local/")?;
    let earnings = Earnings::load(dir)?;
    let settings = Settings::default();
    let input = ScanInput::new(date, &weights, earnings.as_ref(), today(), settings.count);
    let started = std::time::Instant::now();
    let feed = Feed::connect(port, 19613).await?;
    let snap = feed
        .capture(&input, &settings, &|state, i, n| {
            if i % 10 == 0 || i == n {
                println!("{:>5.0} s  {state} {i}/{n}", started.elapsed().as_secs_f64())
            }
        })
        .await;
    feed.close().await;
    let snap = snap?;
    println!(
        "{} Paare, {} Ausschlüsse, Verfall {}, {} s, {}",
        snap.pairs.len(),
        snap.issues.len(),
        snap.expiry,
        started.elapsed().as_secs(),
        if snap.frozen { "Frozen" } else { "Echtzeit" }
    );
    for err in &snap.issues {
        println!("{}: {}", err.symbol, err.reason)
    }
    snap.save_to(Path::new(dispersion::market::SCAN_FILE))?;
    println!("Gespeichert in {}", dispersion::market::SCAN_FILE);
    Ok(())
}
