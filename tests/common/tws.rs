//! Opt-in, read-only smoke test of the contract subscriptions used by the desk.
//! Requires a local TWS or Gateway and an existing capture on the same port.
//! Nothing is written back. Outside the shared session the two feeds are tested
//! separately, so a weekend pass is never interpreted as an intraday pass.
use super::*;
use crate::{report::analyze, selection::select};
use futures::TryStreamExt;

async fn oi_probe(feed: &Feed, contract: Contract) -> Result<(Contract, u32, bool)> {
    let right = contract.right.context("Fehlendes Optionsrecht")?;
    feed.pace().await;
    let mut ticks = feed
        .client
        .market_data(&contract)
        .generic_ticks([GenericTick::OPTION_OPEN_INTEREST])
        .subscribe()
        .await?;
    let mut q = Quote::default();
    let mut early = false;
    timeout(Duration::from_secs(8), async {
        while let Some(t) = ticks.next().await {
            match t? {
                SubscriptionItem::Data(tick) => {
                    if let TickTypes::Size(v) = &tick
                        && oi_matches(right, v.tick_type)
                        && q.mode.is_none()
                    {
                        early = true;
                    }
                    q.live_tick(&contract, tick, Utc::now().timestamp())?;
                    if q.mode == Some(MarketDataType::Realtime)
                        && let Some(n) = q.interest
                    {
                        return Ok((contract.clone(), n, early));
                    }
                }
                SubscriptionItem::Gap(_) => bail!("Lücke im OI-Stream"),
                _ => {}
            }
        }
        bail!("OI-Stream beendet")
    })
    .await
    .with_context(|| {
        format!(
            "{} · Modus {:?}, OI {:?}, OI vor Modus {early}",
            contract.local_symbol, q.mode, q.interest
        )
    })?
}

async fn check(feed: &Feed, s: &Snapshot, count: usize) -> Result<()> {
    let plan = Settings {
        count,
        ..Settings::default()
    };
    let selected = select(s, &plan)?
        .basket
        .into_iter()
        .map(|p| p.pair.clone())
        .collect::<Vec<_>>();
    let n = 2 * selected.len();
    let start = Instant::now();
    if in_window() && s.is_open(Utc::now().timestamp()) {
        let pinned = analyze(s, &plan, None, None)?.book.holdings();
        let packet = feed.monitor(selected).await?;
        let report = analyze(s, &plan, Some(&packet), Some(&pinned))?;
        let age = Utc::now().timestamp() - report.oldest;
        ensure!((0..25).contains(&age), "Live-Paket ist zu alt");
        println!(
            "{n} Serien · Live · {:?} · Alter {age} s · Versatz {} s · Faktorrest {:+.4} %",
            start.elapsed(),
            report.latest - report.oldest,
            report.book.pct
        );
        return Ok(());
    }
    feed.client
        .switch_market_data_type(MarketDataType::Realtime)
        .await?;
    let mut options = vec![];
    for pair in &selected {
        for (r, leg) in [
            (OptionRight::Call, &pair.call),
            (OptionRight::Put, &pair.put),
        ] {
            options.push(exact_option(
                &pair.symbol,
                &pair.class,
                pair.expiry,
                pair.strike,
                r,
                leg,
            )?);
        }
    }
    let raw: Vec<_> = stream::iter(options)
        .map(|c| oi_probe(feed, c))
        .buffered(24)
        .try_collect()
        .await?;
    let oi_time = start.elapsed();
    let early = raw.iter().filter(|v| v.2).count();
    feed.healthy()?;
    feed.client
        .switch_market_data_type(MarketDataType::Frozen)
        .await?;
    let incoming: Vec<_> = stream::iter(raw)
        .map(|(c, oi, _)| async move {
            feed.quote(&c, oi, true)
                .await
                .with_context(|| c.local_symbol)
        })
        .buffered(24)
        .try_collect()
        .await?;
    feed.healthy()?;
    let ids = incoming
        .iter()
        .map(|x| x.id)
        .collect::<std::collections::BTreeSet<_>>();
    ensure!(ids.len() == n, "Serien doppelt oder unvollständig");
    let mut matches = 0;
    for pair in &selected {
        for leg in [&pair.call, &pair.put] {
            let new = incoming
                .iter()
                .find(|t| t.id == leg.id)
                .context("Falsche ConID")?;
            ensure!(new.local == leg.local && new.oi > 0, "Serie oder OI fehlen");
            if new.oi == leg.oi
                && new.bid == leg.bid
                && new.ask == leg.ask
                && new.iv == leg.iv
                && new.vega == leg.vega
                && new.delta == leg.delta
                && new.theta == leg.theta
                && new.gamma == leg.gamma
            {
                matches += 1;
            }
        }
    }
    println!(
        "{n} Serien · OI Typ 1 {oi_time:?} · OI vor Modus {early} · Frozen Typ 2 {:?} · zusammen {:?} · {matches}/{n} OI, Bid/Ask, IV und Greeks identisch",
        start.elapsed() - oi_time,
        start.elapsed()
    );
    Ok(())
}

#[tokio::test]
#[ignore = "Benötigt eine lokale TWS mit Marktdatenabos"]
async fn tws_readonly() -> Result<()> {
    let path = std::env::var_os("DISPERSION_CAPTURE").unwrap_or_else(|| "local/latest.json".into());
    let saved: Snapshot = serde_json::from_slice(&std::fs::read(path)?)?;
    saved.validate()?;
    let feed = Feed::connect(saved.port, 19619).await?;
    let result = async {
        check(&feed, &saved, 10).await?;
        check(&feed, &saved, 15).await
    }
    .await;
    feed.close().await;
    result
}
