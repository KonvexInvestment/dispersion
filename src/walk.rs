//! Rolling, disjoint control periods. Quote eligibility is conditioned on
//! the one available option scan. Daily observations are strictly separated.
use crate::{
    market::{Pair, Snapshot},
    selection::{HOLD, Settings, TRAIN, corr, cov, mean, select_dates},
};
use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;

#[derive(Clone, Debug)]
pub struct Outcome {
    pub loading: f64,
    pub rms: f64,
    pub worst: f64,
    pub tail: f64,
}
#[derive(Clone, Debug)]
pub struct Window {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub names: Vec<String>,
    pub beta: f64,
    pub correlation: f64,
    pub tracking_error: f64,
    pub scores: [Outcome; 3],
}
#[derive(Clone, Debug)]
pub struct Test {
    pub windows: Vec<Window>,
    pub gaps: Vec<String>,
    pub scores: [Outcome; 3],
    pub index: f64,
    pub days: usize,
    pub tail_count: usize,
}
#[derive(Clone, Copy)]
struct Observation {
    spx: f64,
    pnl: [f64; 3],
}
fn scores(points: &[Observation]) -> Result<[Outcome; 3]> {
    let x = points.iter().map(|p| p.spx).collect::<Vec<_>>();
    let variance = cov(&x, &x);
    ensure!(variance > 1e-8, "Zu wenig Variation der SPX-IV");
    Ok(std::array::from_fn(|i| {
        let mut y = points.iter().map(|p| p.pnl[i]).collect::<Vec<_>>();
        let loading = cov(&x, &y) / variance;
        let rms = (y.iter().map(|v| v * v).sum::<f64>() / y.len() as f64).sqrt();
        y.sort_by(f64::total_cmp);
        let tail = mean(&y[..y.len().div_ceil(20)]);
        Outcome {
            loading,
            rms,
            worst: y[0],
            tail,
        }
    }))
}
fn at(p: &Pair, date: NaiveDate) -> Result<&crate::market::Day> {
    p.history
        .binary_search_by_key(&date, |d| d.date)
        .ok()
        .map(|i| &p.history[i])
        .with_context(|| format!("{} · Tageswert {} fehlt", p.symbol, date))
}
fn run(
    s: &Snapshot,
    settings: &Settings,
    index: f64,
    cut: usize,
) -> Result<(Window, Vec<Observation>)> {
    let bars = &s.pairs[0].history;
    let fit = select_dates(s, settings, &bars[cut - TRAIN..=cut])?;
    let stocks = &fit.basket[1..];
    let mut beta = 0.;
    let mut relative = 0.;
    for (stock, w) in stocks.iter().zip(&fit.weights) {
        beta += w * stock.beta.level;
        relative += w * at(stock.pair, bars[cut].date)?.iv / bars[cut].iv;
    }
    ensure!(
        beta >= 0.15 && relative > 0.,
        "IV-Mitbewegung nicht messbar"
    );
    let mut points = Vec::with_capacity(HOLD);
    let mut idx = Vec::with_capacity(HOLD);
    let mut basket = Vec::with_capacity(HOLD);
    let mut errors = Vec::with_capacity(HOLD);
    for two in bars[cut..=cut + HOLD].windows(2) {
        let x = 100. * (two[1].iv - two[0].iv);
        let rx = (two[1].close / two[0].close).ln();
        let mut y = 0.;
        let mut ry = 0.;
        for (stock, w) in stocks.iter().zip(&fit.weights) {
            let t = at(stock.pair, two[0].date)?;
            let t1 = at(stock.pair, two[1].date)?;
            y += w * 100. * (t1.iv - t.iv);
            ry += w * (t1.close / t.close).ln();
        }
        let pnl = [beta, relative, 1.].map(|loading| index * (x - y / loading));
        points.push(Observation { spx: x, pnl });
        idx.push(rx);
        basket.push(ry);
        errors.push(rx - ry);
    }
    let period = Window {
        from: bars[cut + 1].date,
        to: bars[cut + HOLD].date,
        names: stocks.iter().map(|n| n.pair.symbol.clone()).collect(),
        beta,
        correlation: corr(&idx, &basket).context("Zu wenig Kursvariation im Kontrollfenster")?,
        tracking_error: (252. * cov(&errors, &errors)).sqrt(),
        scores: scores(&points)?,
    };
    Ok((period, points))
}

/// Compare three continuous hedge ratios. The signed index exposure only
/// converts the linear IV moves into USD at one fixed scale for all windows.
pub fn compare(s: &Snapshot, settings: &Settings, index: f64) -> Result<Test> {
    settings.validate()?;
    s.validate()?;
    ensure!(
        index.is_finite() && index.abs() > 0.01 && (index > 0.) == settings.reverse,
        "Kein gültiges Index-Vega"
    );
    let days = &s.pairs[0].history;
    let folds = (days.len().saturating_sub(TRAIN + 1) / HOLD).min(12);
    ensure!(folds > 0, "Mindestens 121 Tageswerte erforderlich");
    let mut windows = vec![];
    let mut gaps = vec![];
    let mut all = vec![];
    for block in (1..=folds).rev() {
        let cut = days.len() - 1 - block * HOLD;
        match run(s, settings, index, cut) {
            Ok((period, points)) => {
                windows.push(period);
                all.extend(points);
            }
            Err(e) => gaps.push(format!(
                "{} – {} · {e:#}",
                days[cut + 1].date,
                days[cut + HOLD].date
            )),
        }
    }
    ensure!(
        !all.is_empty(),
        "Kein auswertbares Zeitfenster. {}",
        gaps.join(" / ")
    );
    Ok(Test {
        windows,
        gaps,
        scores: scores(&all)?,
        index,
        days: all.len(),
        tail_count: all.len().div_ceil(20),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::fixture;
    #[test]
    fn changing_the_future_cannot_change_training_or_previous_scores() {
        let mut s = fixture();
        let p = Settings::default();
        let a = compare(&s, &p, -3000.).unwrap();
        let last = s.pairs[0].history.len() - 1;
        for (j, pair) in s.pairs[1..].iter_mut().enumerate() {
            pair.history[last].close *= if j % 2 == 0 { 3. } else { 0.25 };
            pair.history[last].iv += 0.19;
        }
        let b = compare(&s, &p, -3000.).unwrap();
        assert_eq!(a.days, 80);
        assert!(b.gaps.is_empty());
        assert_eq!(b.days, a.days);
        for (i, (x, y)) in a.windows.iter().zip(&b.windows).enumerate() {
            assert_eq!(x.names, y.names);
            assert_eq!(x.beta, y.beta);
            if i + 1 < a.windows.len() {
                assert_eq!(x.scores[0].rms, y.scores[0].rms);
            }
        }
        assert!(b.scores[0].rms > a.scores[0].rms);
        assert!(
            b.windows.last().unwrap().tracking_error > a.windows.last().unwrap().tracking_error
        );
    }
    #[test]
    fn a_missing_forward_bar_skips_the_block_without_substituting_a_stock() {
        let mut s = fixture();
        let p = Settings::default();
        let a = compare(&s, &p, -3000.).unwrap();
        let name = &a.windows.last().unwrap().names[0];
        let index = s.pairs.iter().position(|v| v.symbol == *name).unwrap();
        s.pairs[index].history.pop();
        let b = compare(&s, &p, -3000.).unwrap();
        assert_eq!(b.gaps.len(), 1);
        assert!(b.gaps[0].contains(name));
        assert_eq!(b.days + 20, a.days);
    }
    #[test]
    fn nonoverlapping_blocks_use_consistent_dollar_sign_and_expected_shortfall() {
        let s = fixture();
        let a = compare(&s, &Settings::default(), -3000.).unwrap();
        let b = compare(
            &s,
            &Settings {
                reverse: true,
                ..Settings::default()
            },
            3000.,
        )
        .unwrap();
        assert!(a.windows.windows(2).all(|p| p[0].to < p[1].from));
        assert_eq!(a.days, a.windows.len() * 20);
        for (x, y) in a.scores.iter().zip(&b.scores) {
            assert_eq!(x.loading, -y.loading);
            assert_eq!(x.rms, y.rms);
            assert!(x.tail >= x.worst);
        }
        let v = (1..=40)
            .map(|i| Observation {
                spx: i as f64,
                pnl: [-(i as f64); 3],
            })
            .collect::<Vec<_>>();
        let q = &scores(&v).unwrap()[0];
        assert_eq!(q.loading, -1.);
        assert_eq!(q.tail, -39.5);
        assert_eq!(q.worst, -40.);
    }
}
