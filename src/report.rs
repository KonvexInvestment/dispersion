use crate::{
    correlation::{self, CostLine, Correlation, Costs, Position, Signal},
    hedge::{Book, Hedge, Row, hedge, size},
    market::{Pair, Snapshot},
    risk::{Diagnostics, diagnostics},
    scenario::Risk,
    selection::{Candidate, Fit, Settings, select, select_fixed},
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub book: Book,
    pub diag: Diagnostics,
    pub risk: Risk,
    pub checks: Vec<String>,
    pub notes: Vec<String>,
    pub oldest: i64,
    pub latest: i64,
    pub history_end: chrono::NaiveDate,
    pub candidates: Vec<Candidate>,
    /// Implied and realized correlation of the top 50 (schema-2 scans only).
    pub correlation: Option<Correlation>,
    pub signal: Option<Signal>,
    /// Why there is no signal at all (scan without raw data).
    pub signal_missing: Option<String>,
    pub costs: Costs,
    pub hedge: Hedge,
    /// IB IV against Cboe volatility indices (schema-2 scans only).
    pub quality: Option<crate::quality::Quality>,
    /// IV betas on cleaned days with a bootstrap band (diagnostic).
    pub factor: Option<crate::factor::Diagnostic>,
}

pub fn time_left(expiry: chrono::NaiveDate, now: i64) -> Result<f64> {
    let end = New_York
        .from_local_datetime(&expiry.and_hms_opt(16, 0, 0).unwrap())
        .single()
        .context("Verfallsdatum ungültig")?;
    let days = (end.timestamp() - now) as f64 / 86400.;
    ensure!(days > 0., "Verfall erreicht. Bitte neu scannen.");
    Ok(days)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Holding {
    pub call: i32,
    pub put: i32,
    pub qty: i32,
    /// Start hedge of the underlying, fixed with the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hedge: Option<crate::hedge::StartHedge>,
}
impl Book {
    pub fn holdings(&self) -> Vec<Holding> {
        self.rows
            .iter()
            .map(|r| Holding {
                call: r.call.id,
                put: r.put.id,
                qty: r.qty,
                hedge: None,
            })
            .collect()
    }
}
impl Report {
    /// Holdings with this report's hedge quantities: what the model pins and
    /// saves, so the start hedge survives marks and restarts.
    pub fn holdings(&self) -> Vec<Holding> {
        self.book
            .rows
            .iter()
            .map(|r| Holding {
                call: r.call.id,
                put: r.put.id,
                qty: r.qty,
                hedge: self
                    .hedge
                    .lines
                    .iter()
                    .find(|l| l.symbol == r.symbol)
                    .map(|l| crate::hedge::StartHedge {
                        instrument: l.instrument.clone(),
                        units: l.units,
                    }),
            })
            .collect()
    }
}
/// Start hedge per symbol for the pinned holdings that carry one and whose
/// quantity is unchanged; a changed quantity gets a fresh hedge.
fn start_hedge(book: &Book, pinned: &[Holding]) -> Vec<(String, crate::hedge::StartHedge)> {
    book.rows
        .iter()
        .filter_map(|r| {
            pinned
                .iter()
                .find(|h| h.call == r.call.id && h.put == r.put.id && h.qty == r.qty)
                .and_then(|h| h.hedge.clone())
                .map(|x| (r.symbol.clone(), x))
        })
        .collect()
}
fn revalue(fit: &Fit<'_>, base: &[Holding], settings: &Settings) -> Result<Book> {
    ensure!(base.len() == fit.basket.len(), "Stückzahlen unvollständig");
    let mut rows = vec![];
    for (i, s) in fit.basket.iter().enumerate() {
        let p = s.pair;
        let r = base
            .iter()
            .find(|r| r.call == p.call.id && r.put == p.put.id)
            .context("Falscher Kontrakt im Update")?;
        let sign = if i == 0 { -1 } else { 1 };
        ensure!(
            r.qty.signum() == sign
                && r.qty.unsigned_abs() <= 20_000_000
                && (i != 0 || r.qty.abs() == settings.lots),
            "Ungültige Modellstückzahl"
        );
        let target = if i == 0 { 0. } else { fit.weights[i - 1] };
        rows.push(Row::from_pair(
            p,
            s.beta.clone(),
            r.qty,
            target,
            0.,
            s.capacity(),
        ));
    }
    Ok(Book::total(rows))
}

pub fn analyze(
    snap: &Snapshot,
    s: &Settings,
    updates: Option<&[Pair]>,
    pinned: Option<&[Holding]>,
) -> Result<Report> {
    evaluate(snap, s, updates, pinned, None)
}

/// Revalue the exact saved holdings with a new, explicitly frozen batch.
/// This path cannot select quantities or make a book eligible for live status.
pub fn mark_frozen(
    snap: &Snapshot,
    s: &Settings,
    updates: &[Pair],
    base: &[Holding],
    at: i64,
) -> Result<Report> {
    ensure!(
        at >= snap.captured && !snap.is_open(at) && snap.sessions.iter().any(|s| s.open > at),
        "Ungültige Zeit für die Frozen-Bewertung"
    );
    ensure!(
        updates.iter().all(|p| {
            p.oi_time >= snap.captured
                && p.oi_time <= p.oldest()
                && p.call.received <= at
                && p.put.received <= at
                && (0..=60).contains(&at.saturating_sub(p.oi_time))
        }),
        "Kurspaket unvollständig oder zu alt"
    );
    evaluate(snap, s, Some(updates), Some(base), Some(at))
}

fn evaluate(
    snap: &Snapshot,
    s: &Settings,
    updates: Option<&[Pair]>,
    pinned: Option<&[Holding]>,
    frozen_at: Option<i64>,
) -> Result<Report> {
    let mut fit = match pinned {
        Some(h) => select_fixed(
            snap,
            s,
            &h.iter().map(|x| (x.call, x.put)).collect::<Vec<_>>(),
        )?,
        None => select(snap, s)?,
    };
    if let Some(new) = updates {
        ensure!(new.len() == fit.basket.len(), "Update unvollständig");
        for stock in &mut fit.basket {
            let original = stock.pair;
            let p = new
                .iter()
                .find(|p| p.call.id == original.call.id && p.put.id == original.put.id)
                .context("Fehlendes Kontraktpaar")?;
            if pinned.is_some() {
                p.validate_mark()?;
            } else {
                p.validate()?;
            }
            ensure!(
                p.frozen == frozen_at.is_some()
                    && p.expiry == snap.expiry
                    && p.symbol == original.symbol
                    && p.class == original.class
                    && p.call.local == original.call.local
                    && p.put.local == original.put.local
                    && p.history == original.history
                    && p.sector == original.sector
                    && p.strike == original.strike,
                "Abweichende Serie, Historie oder Datenart im Kurspaket"
            );
            stock.pair = p;
        }
    }
    // A liquidity collapse may prevent opening a new position. It must not
    // prevent marking the risk of a position that is already being followed.
    let (book, adjustment_error) = match (pinned, size(&fit, s)) {
        (None, Ok(proposal)) => (proposal, None),
        (None, Err(e)) => return Err(e),
        (Some(prev), Ok(_)) => (revalue(&fit, prev, s)?, None),
        (Some(prev), Err(e)) => (
            revalue(&fit, prev, s)?,
            Some(format!("Keine neue Stückelung möglich. {e:#}")),
        ),
    };
    let d = diagnostics(&fit, &book)?;
    let oldest = fit.basket.iter().map(|x| x.pair.oldest()).min().unwrap();
    let latest = fit
        .basket
        .iter()
        .map(|x| x.pair.put.received.max(x.pair.call.received))
        .max()
        .unwrap();
    if updates.is_some() && frozen_at.is_none() {
        ensure!(latest - oldest <= 12, "Zeitversatz der Legs > 12 s");
        ensure!(
            fit.basket
                .iter()
                .all(|q| q.pair.oi_time >= oldest && q.pair.oi_time <= latest),
            "Open Interest liegt außerhalb des Kurspakets"
        );
    }
    let asof = if let Some(at) = frozen_at {
        at
    } else if updates.is_some() {
        latest
    } else {
        snap.captured
    };
    let date = DateTime::<Utc>::from_timestamp(asof, 0)
        .context("Zeitstempel ungültig")?
        .with_timezone(&New_York)
        .date_naive();
    let days = time_left(snap.expiry, asof)?;
    let mut checks = vec![];
    let mut notes = vec![];
    if let Some(e) = adjustment_error {
        checks.push(e);
    }
    let hist = fit.basket[0].pair.history.last().unwrap().date;
    if (date - hist).num_days() > 5 || hist > date {
        checks.push("Tagesdaten nicht aktuell".into())
    }
    if asof - snap.captured > 86400 {
        checks.push("Auswahl älter als 24 h. Vollständigen IB-Scan erneuern".into());
    }
    if book.pct.abs() > s.tolerance {
        checks.push("Vega-Rest außerhalb des Bands".into())
    }
    if d.tracking < 0.80 || d.error > 0.15 {
        notes.push("Schwache Kursabbildung des Korbs im 20-Tage-Fenster (Diagnose)".into())
    }
    if !(14.0..=50.).contains(&days) {
        checks.push("Verfall zu weit vom 30-Tage-IV-Modell entfernt".into())
    }
    for r in &book.rows {
        if r.qty.abs() > r.cap {
            checks.push(format!(
                "{} · {} Straddles überschreiten das OI-Limit von {}",
                r.class,
                r.qty.abs(),
                r.cap
            ));
        }
    }
    if book.rows.iter().any(|r| r.spread * 100. > s.max_spread) {
        checks.push("Spreadlimit überschritten".into())
    }
    for r in &book.rows {
        let min_oi = s.required_oi(&r.symbol);
        if r.oi < min_oi {
            checks.push(format!(
                "{} · OI {} unter dem Minimum von {} je Leg",
                r.class, r.oi, min_oi
            ));
        }
        let delta = r.call.delta + r.put.delta;
        if delta.abs() > crate::admission::MAX_STRADDLE_DELTA {
            checks.push(format!("{} · Straddle-Delta {delta:+.3} über ±0,10", r.class));
        }
    }
    if book.rows[1..]
        .iter()
        .map(|r| r.cap as f64 * (r.call.vega + r.put.vega) * 100.)
        .sum::<f64>()
        < book.index.abs() * (1. - s.tolerance / 100.)
    {
        checks.push("OI-Kapazität reicht für das Vega-Band nicht aus".into());
    }
    let capture = snap.capture.as_deref();
    let quality = capture.map(crate::quality::Quality::from_capture);
    let factor = capture.zip(quality.as_ref()).and_then(|(c, q)| {
        let index = c.index()?;
        let h = &snap.pairs[0].history;
        let grid: Vec<_> = h[h.len().saturating_sub(crate::selection::WINDOW + 1)..]
            .iter()
            .map(|d| d.date)
            .collect();
        let basket: Vec<crate::factor::Name<'_>> = book.rows[1..]
            .iter()
            .filter_map(|r| Some((r.symbol.clone(), r.raw, c.chain(&r.symbol)?.ivs.as_slice())))
            .collect();
        Some(crate::factor::diagnose(&grid, &index.ivs, book.rows[0].raw, &basket, q))
    });
    if let Some((lo, hi)) = factor.as_ref().and_then(|f| f.band)
        && (hi - lo) / book.index.abs() > 0.1
    {
        notes.push(format!(
            "Faktor-Vega-Rest unsicher: 90-%-Band {} bis {} % des Index-Vegas (Diagnose)",
            format!("{:+.1}", 100. * lo / book.index.abs()).replace('.', ",").replace('-', "−"),
            format!("{:+.1}", 100. * hi / book.index.abs()).replace('.', ",").replace('-', "−")
        ))
    }
    let costs = correlation::costs(
        &book
            .rows
            .iter()
            .map(|r| CostLine {
                symbol: r.symbol.clone(),
                qty: r.qty as f64,
                spread: (r.call.ask - r.call.bid) + (r.put.ask - r.put.bid),
                gamma: r.call.gamma + r.put.gamma,
                spot: r.spot,
                sigma: r.iv,
            })
            .collect::<Vec<_>>(),
        correlation::trading_days(date, snap.expiry),
    );
    let mut hedge = hedge(&book, capture, s.index_hedge);
    if let Some(start) = pinned.map(|h| start_hedge(&book, h)).filter(|x| !x.is_empty()) {
        hedge = crate::hedge::hold(hedge, &start);
    }
    let corr = capture.and_then(|c| Correlation::compute(c, snap.expiry));
    let risk = crate::scenario::analyze(&book, capture, &hedge, corr.as_ref(), days);
    let mut signal_missing = None;
    let signal = match (capture, &corr) {
        (Some(c), Some(k)) => {
            let mut blockers = vec![];
            match c.weights_as_of {
                None => blockers.push("Indexgewichte fehlen in der Aufnahme".to_string()),
                Some(w) if (date - w).num_days() > crate::inputs::MAX_WEIGHT_AGE_DAYS => {
                    blockers.push(format!(
                        "Indexgewichte vom {} älter als {} Tage",
                        w.format("%d.%m.%Y"),
                        crate::inputs::MAX_WEIGHT_AGE_DAYS
                    ))
                }
                _ => {}
            }
            if c.earnings_checksum.is_none() {
                blockers.push("Keine Quartalsdatei beim Scan".into());
            }
            if snap.frozen {
                blockers.push("Markt geschlossen: Kurse vom Handelsschluss (Frozen)".into());
            }
            if let Some(last) = k.last_close
                && correlation::trading_days(last, date) > 1
            {
                blockers.push(format!(
                    "Letzter Schlusskurs {} nicht aktuell",
                    last.format("%d.%m.%Y")
                ));
            }
            let basket: Vec<Position> = book.rows[1..]
                .iter()
                .map(|r| Position {
                    symbol: r.symbol.clone(),
                    vega: r.raw,
                    sigma: k.member(&r.symbol).map_or(r.iv, |m| m.sigma),
                })
                .collect();
            Some(correlation::signal(
                k,
                book.rows[0].raw,
                &basket,
                costs.total(),
                blockers,
            ))
        }
        _ => {
            signal_missing = Some(
                "Aufnahme ohne Rohdaten (Version 0.3 oder unvollständig). Bitte neu scannen.".into(),
            );
            None
        }
    };
    Ok(Report {
        book,
        diag: d,
        risk,
        checks,
        notes,
        oldest,
        latest,
        history_end: hist,
        candidates: fit.candidates,
        correlation: corr,
        signal,
        signal_missing,
        costs,
        hedge,
        quality,
        factor,
    })
}
