use dispersion::{ib::Feed, market::Snapshot};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| dispersion::market::SCAN_FILE.into());
    let path = std::path::Path::new(&path);
    let snap = Snapshot::load_from(path)?;
    let feed = Feed::connect(snap.port, 19613).await?;
    let patched = feed.repair(&snap, &|s, i, n| println!("{s} {i}/{n}")).await;
    feed.close().await;
    let updated = patched?;
    println!(
        "{} Paare, {} Ausschlüsse, SPXW {} OI: {}",
        updated.pairs.len(),
        updated.issues.len(),
        updated.pairs[0].strike,
        updated.pairs[0].oi()
    );
    updated.save_to(path)
}
