use crate::{
    hedge::{Book, Row, size},
    market::{Pair, Snapshot},
    rebalance::{self, Alternatives, MAX_DEVIATION, MAX_DISTANCE, MAX_STRESS, MAX_WEIGHT},
    risk::{Diagnostics, Risk, diagnostics, scenarios},
    selection::{Candidate, Fit, Settings, select},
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
    pub rebalance: Alternatives,
    pub oldest: i64,
    pub latest: i64,
    pub history_end: chrono::NaiveDate,
    pub candidates: Vec<Candidate>,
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
}
impl Book {
    pub fn holdings(&self) -> Vec<Holding> {
        self.rows
            .iter()
            .map(|r| Holding {
                call: r.call.id,
                put: r.put.id,
                qty: r.qty,
            })
            .collect()
    }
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
        let sign = if (i == 0) == settings.reverse { 1 } else { -1 };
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
    let mut fit = select(snap, s)?;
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
    let (book, proposal, adjustment_error) = match (pinned, size(&fit, s)) {
        (None, Ok(proposal)) => (proposal.clone(), Some(proposal), None),
        (None, Err(e)) => return Err(e),
        (Some(prev), Ok(proposal)) => (revalue(&fit, prev, s)?, Some(proposal), None),
        (Some(prev), Err(e)) => (
            revalue(&fit, prev, s)?,
            None,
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
    let risk = scenarios(&book, days, d.implied);
    let mut checks = vec![];
    if let Some(e) = adjustment_error {
        checks.push(e);
    }
    let mut notes = vec![];
    let hist = fit.basket[0].pair.history.last().unwrap().date;
    if (date - hist).num_days() > 5 || hist > date {
        checks.push("Tagesdaten nicht aktuell".into())
    }
    if asof - snap.captured > 86400 {
        checks.push("Auswahl älter als 24 h. Vollständigen IB-Scan erneuern".into());
    }
    if book.pct.abs() > s.tolerance {
        checks.push("Faktor-Vega außerhalb des Zielbands".into())
    }
    if book.distance > MAX_DISTANCE {
        checks.push("Gewichtsabweichung über 15 %".into())
    }
    if !d.current_valid {
        checks.push("Korrelationsproxy außerhalb der Gleichkorrelationsgrenzen".into())
    }
    if d.tracking < 0.80 || d.error > 0.15 {
        checks.push("Schwache Indexabbildung im 20-Tage-Fenster".into())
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
        if (r.strike / r.spot - 1.).abs() > 0.05 {
            checks.push(format!("{} mehr als 5 % vom Strike entfernt", r.symbol));
        }
    }
    if book
        .rows
        .iter()
        .any(|r| (r.weight - r.target).abs() > MAX_DEVIATION)
    {
        checks.push("Mindestens ein Korbgewicht weicht um über 6 Pp. ab".into());
    }
    if book.rows.iter().any(|r| r.weight > MAX_WEIGHT) {
        checks.push("Einzeltitel über 27 % des Aktien-Vegas".into())
    }
    if book.rows[1..]
        .iter()
        .map(|r| r.cap as f64 * (r.call.vega + r.put.vega) * 100. * r.beta.level)
        .sum::<f64>()
        < book.index.abs() * (1. - s.tolerance / 100.)
    {
        checks.push("OI-Kapazität reicht für das Zielband nicht aus".into());
    }
    if book.stress.abs() / book.index.abs() > MAX_STRESS {
        checks.push("Stress-Vega über 5 % des Index-Vegas".into())
    }
    if book.uncertainty / book.index.abs() > 0.1 {
        notes.push("Gleichgerichteter β-Fehler über 10 % des Index-Vegas".into())
    }
    if book.rows.iter().any(|r| r.beta.se > 0.5 * r.beta.level) {
        notes.push("Mindestens ein IV-Beta ist schwach bestimmt".into())
    }
    let rebalance = rebalance::alternatives(&book, s, proposal.as_ref());
    Ok(Report {
        book,
        diag: d,
        risk,
        checks,
        notes,
        rebalance,
        oldest,
        latest,
        history_end: hist,
        candidates: fit.candidates,
    })
}
