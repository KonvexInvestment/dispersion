use dispersion::{ib::Feed, market::Snapshot, report::analyze, selection::Settings};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let snap = Snapshot::load()?;
    let report = analyze(&snap, &Settings::default(), None, None)?;
    let feed = Feed::connect(snap.port, 19617).await?;
    let result = feed
        .terms(
            report.book.rows[1..]
                .iter()
                .map(|r| r.symbol.clone())
                .collect(),
            Settings::default().min_oi,
        )
        .await;
    feed.close().await;
    for t in result? {
        println!("{t:?}");
    }
    Ok(())
}
