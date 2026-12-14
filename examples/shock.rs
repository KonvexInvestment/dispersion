use dispersion::{
    ib::Feed,
    market::Snapshot,
    report::analyze,
    selection::Settings,
    shock::{Response, Shock},
};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let snap = Snapshot::load()?;
    let report = analyze(&snap, &Settings::default(), None, None)?;
    let model = dispersion::scenario::Model::build(
        &report.book,
        snap.capture.as_deref(),
        &report.hedge,
        report.risk.days / 365.,
    );
    let feed = Feed::connect(snap.port, 19615).await?;
    for (spot, vol) in [(0., 1.), (0., -1.), (-5., 8.)] {
        let q = Shock { spot, vol };
        let result =
            Response::calculate(&feed, &report.book, snap.expiry, q, &model).await;
        println!("{result:?}");
        result?;
    }
    feed.close().await;
    Ok(())
}
