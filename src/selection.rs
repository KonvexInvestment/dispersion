//! Constrained tracking fit. Price tracking and IV-factor risk have distinct units.
use crate::market::{Day, Pair, Snapshot};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const TRAIN: usize = 100;
pub const HOLD: usize = 20;
const WINDOW: usize = TRAIN + HOLD;
pub const SHARE: f64 = 0.02;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub count: usize,
    pub lots: i32,
    pub min_oi: u32,
    /// Old checkpoints used one common floor for SPXW and every stock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_oi: Option<u32>,
    pub max_spread: f64,
    /// Start band for the raw vega residual, % of |index vega|.
    pub tolerance: f64,
    pub excluded: Vec<String>,
    /// Read from settings of version 0.3 only. `true` meant short dispersion,
    /// which this tool no longer models; such settings are refused.
    #[serde(rename = "reverse", skip_serializing)]
    pub legacy_short: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            count: 10,
            lots: 2,
            min_oi: 500,
            index_oi: None,
            max_spread: 12.,
            tolerance: 2.,
            excluded: vec![],
            legacy_short: false,
        }
    }
}
impl Settings {
    pub fn required_oi(&self, symbol: &str) -> u32 {
        if symbol == "SPX" {
            self.index_oi.unwrap_or(self.min_oi)
        } else {
            self.min_oi
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.legacy_short,
            "Gespeicherte Einstellung „Short Dispersion“ aus Version 0.3. Das Werkzeug rechnet nur noch Long Dispersion; Modell ungültig, bitte neu berechnen."
        );
        ensure!(
            matches!(self.count, 10 | 15),
            "Korbgröße muss 10 oder 15 sein"
        );
        ensure!((1..=50).contains(&self.lots), "1 bis 50 SPX-Straddles");
        ensure!(
            (100..=100_000).contains(&self.min_oi)
                && (100..=100_000).contains(&self.required_oi("SPX")),
            "OI-Untergrenze 100–100.000"
        );
        ensure!((1.0..=25.).contains(&self.max_spread), "Spreadlimit 1–25 %");
        ensure!((0.05..=3.).contains(&self.tolerance), "Vega-Band 0,05–3 %");
        ensure!(
            self.excluded.len() <= 505
                && self
                    .excluded
                    .iter()
                    .all(|s| s != "SPX" && crate::market::valid_symbol(s)),
            "Ungültige Ausschlussliste"
        );
        Ok(())
    }
}
pub fn mean(a: &[f64]) -> f64 {
    a.iter().sum::<f64>() / a.len() as f64
}
pub fn cov(a: &[f64], b: &[f64]) -> f64 {
    let (x, y) = (mean(a), mean(b));
    a.iter()
        .zip(b)
        .map(|(&l, &r)| (l - x) * (r - y))
        .sum::<f64>()
        / (a.len() - 1) as f64
}
pub fn corr(a: &[f64], b: &[f64]) -> Option<f64> {
    let v = (cov(a, a) * cov(b, b)).sqrt();
    (v > 1e-14).then(|| (cov(a, b) / v).clamp(-1., 1.))
}
#[derive(Clone, Debug, Serialize)]
pub struct Beta {
    pub level: f64,
    pub stress: f64,
    pub spot: f64,
    pub fit: f64,
    pub se: f64,
}
impl Beta {
    pub(crate) fn estimate(x: &[f64], y: &[f64], rx: &[f64], ry: &[f64]) -> Option<Self> {
        // Daily IV differences in vol points. Bound individual event shocks in
        // the base fit only. The upside-slope stress deliberately retains them.
        let clip = |v: &[f64]| v.iter().map(|z| z.clamp(-6., 6.)).collect::<Vec<_>>();
        let (a, b) = (clip(x), clip(y));
        let vx = cov(&a, &a);
        let vs = cov(rx, rx);
        if vx < 0.005 || vs < 1e-9 {
            return None;
        }
        let slope = cov(&a, &b) / vx;
        let fit = corr(&a, &b)?;
        let se = ((cov(&b, &b) / vx - slope * slope).max(0.) / (a.len() - 2) as f64).sqrt();
        let up: Vec<_> = x.iter().zip(y).filter(|(z, _)| **z > 0.).collect();
        let sum_xx = up.iter().map(|&(&z, _)| z * z).sum::<f64>();
        if sum_xx < 0.01 || up.len() < 15 {
            return None;
        }
        let stress = up.iter().map(|&(&z, &v)| z * v).sum::<f64>() / sum_xx;
        Some(Self {
            level: 0.9 * slope + 0.1,
            stress,
            spot: cov(rx, ry) / vs,
            fit,
            se,
        })
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub symbol: String,
    pub sector: String,
    pub oi: u32,
    pub spread: f64,
    pub strike: f64,
    pub beta: Option<Beta>,
    pub tracking: Option<f64>,
    pub reason: Option<String>,
    pub strikes: usize,
}
#[derive(Clone)]
pub struct Stock<'a> {
    pub pair: &'a Pair,
    pub beta: Beta,
    pub ret: Vec<f64>,
    pub iv_diff: Vec<f64>,
}
impl Stock<'_> {
    pub fn capacity(&self) -> i32 {
        (self.pair.oi() as f64 * SHARE).floor() as i32
    }
    /// Raw vega of one straddle, USD per vol point.
    pub fn unit(&self) -> f64 {
        self.pair.vega()
    }
}
pub struct Fit<'a> {
    pub basket: Vec<Stock<'a>>,
    pub weights: Vec<f64>,
    pub candidates: Vec<Candidate>,
}
fn changes(bars: &[&Day]) -> (Vec<f64>, Vec<f64>) {
    let r = bars
        .windows(2)
        .map(|x| (x[1].close / x[0].close).ln())
        .collect();
    let v = bars
        .windows(2)
        .map(|x| 100. * (x[1].iv - x[0].iv))
        .collect();
    (r, v)
}
fn align<'a>(p: &'a Pair, spx: &[Day]) -> Option<Vec<&'a Day>> {
    spx.iter()
        .map(|x| {
            p.history
                .binary_search_by_key(&x.date, |d| d.date)
                .ok()
                .map(|i| &p.history[i])
        })
        .collect()
}
fn liquid(p: &Pair, s: &Settings) -> Option<String> {
    if s.excluded.iter().any(|e| e == &p.symbol) {
        return Some("Manuell ausgeschlossen".into());
    }
    if p.oi() < s.min_oi {
        return Some("OI unter Grenze".into());
    }
    if p.spread() * 100. > s.max_spread {
        return Some("Spread zu breit".into());
    }
    None
}

pub fn select<'a>(snap: &'a Snapshot, s: &Settings) -> Result<Fit<'a>> {
    s.validate()?;
    snap.validate()?;
    let idx = &snap.pairs[0];
    ensure!(idx.history.len() > WINDOW, "SPX-Historie < 121 Tage");
    let dates = &idx.history[idx.history.len() - WINDOW - 1..];
    select_dates(snap, s, dates)
}

/// Refit using exactly the supplied training dates. No subsequent return
/// or IV observation enters eligibility, the exchange search or the weights.
pub(crate) fn select_dates<'a>(snap: &'a Snapshot, s: &Settings, dates: &[Day]) -> Result<Fit<'a>> {
    ensure!(dates.len() > TRAIN, "Zu wenige Trainingstage");
    let idx = &snap.pairs[0];
    let (rx, x) = changes(&dates.iter().collect::<Vec<_>>());
    let mut stocks = vec![Stock {
        pair: idx,
        beta: Beta {
            level: 1.,
            stress: 1.,
            spot: 1.,
            fit: 1.,
            se: 0.,
        },
        ret: rx.clone(),
        iv_diff: x.clone(),
    }];
    let mut candidates = vec![];
    for p in &snap.pairs[1..] {
        let mut c = Candidate {
            symbol: p.symbol.clone(),
            sector: p.sector.clone(),
            oi: p.oi(),
            spread: p.spread(),
            strike: p.strike,
            beta: None,
            tracking: None,
            reason: liquid(p, s),
            strikes: p.strikes_checked,
        };
        if let Some(bars) = align(p, dates) {
            let (r, y) = changes(&bars);
            c.tracking = corr(&rx[..TRAIN], &r[..TRAIN]);
            c.beta = Beta::estimate(&x, &y, &rx, &r);
            if let Some(beta) = &c.beta
                && (0.15..=3.0).contains(&beta.level)
                && beta.fit >= 0.15
                && c.tracking.is_some()
                && r.iter().all(|v| v.abs() < 0.5)
            {
                if c.reason.is_none() {
                    stocks.push(Stock {
                        pair: p,
                        beta: beta.clone(),
                        ret: r,
                        iv_diff: y,
                    });
                }
            } else if c.reason.is_none() {
                c.reason = Some("IV-Beta oder Kursreihe instabil".into());
            }
        } else {
            c.reason = Some("Nicht datumsgleich".into());
        }
        candidates.push(c);
    }
    ensure!(
        stocks.len() > s.count,
        "Nur {} von {} benötigten Titeln erfüllen die Filter",
        stocks.len() - 1,
        s.count
    );
    let matrix = objective(&stocks);
    let (selected, weights) = choose(&stocks, &matrix, s.count)?;
    let mut basket = vec![stocks[0].clone()];
    basket.extend(selected.iter().map(|&i| stocks[i].clone()));
    Ok(Fit {
        basket,
        weights,
        candidates,
    })
}

// Daily mean squared tracking error, regularised to avoid concentration.
// Entries are in squared basis points. A small linear penalty breaks ties in
// favour of deeper OI and tighter markets without substituting them for fit.
fn objective(stocks: &[Stock<'_>]) -> Vec<Vec<f64>> {
    let idx = &stocks[0].ret;
    let penalty = |i: usize| {
        let p = stocks[i].pair;
        100. * p.spread() + 50. * (1000. / p.oi() as f64).sqrt()
    };
    (0..stocks.len())
        .map(|i| {
            (0..stocks.len())
                .map(|j| {
                    let v = (0..TRAIN)
                        .map(|t| (stocks[i].ret[t] - idx[t]) * (stocks[j].ret[t] - idx[t]))
                        .sum::<f64>()
                        * 1e8
                        / TRAIN as f64;
                    v + if i == j { 160. } else { 0. } + (penalty(i) + penalty(j)) * 0.5
                })
                .collect()
        })
        .collect()
}
fn solve(ids: &[usize], m: &[Vec<f64>]) -> (f64, Vec<f64>) {
    let n = ids.len();
    let min = 0.4 / n.max(10) as f64;
    let max = 0.22f64.max(1. / n as f64);
    let mut w = vec![1. / n as f64; n];
    let mut g: Vec<f64> = ids
        .iter()
        .map(|&i| ids.iter().map(|&j| m[i][j]).sum::<f64>() / n as f64)
        .collect();
    for _ in 0..120 {
        let add = (0..n)
            .filter(|&j| w[j] < max - 1e-9)
            .min_by(|&j, &k| g[j].total_cmp(&g[k]));
        let sub = (0..n)
            .filter(|&j| w[j] > min + 1e-9)
            .max_by(|&j, &k| g[j].total_cmp(&g[k]));
        let (Some(a), Some(b)) = (add, sub) else {
            break;
        };
        if g[b] - g[a] < 0.001 {
            break;
        }
        let (i, j) = (ids[a], ids[b]);
        let dx = ((g[b] - g[a]) / (m[i][i] + m[j][j] - 2. * m[i][j]))
            .min(max - w[a])
            .min(w[b] - min);
        w[a] += dx;
        w[b] -= dx;
        for (t, &k) in ids.iter().enumerate() {
            g[t] += dx * (m[i][k] - m[j][k]);
        }
    }
    (g.iter().zip(&w).map(|(x, y)| x * y).sum(), w)
}
fn choose(stocks: &[Stock<'_>], m: &[Vec<f64>], count: usize) -> Result<(Vec<usize>, Vec<f64>)> {
    let mut ids = Vec::new();
    let sectors = |v: &[usize], i: usize| {
        v.iter()
            .filter(|&&j| stocks[j].pair.sector == stocks[i].pair.sector)
            .count()
    };
    let cap = count * 2 / 5;
    for _ in 0..count {
        let pick = (1..stocks.len())
            .filter(|i| !ids.contains(i) && sectors(&ids, *i) < cap)
            .map(|i| {
                let mut v = ids.clone();
                v.push(i);
                (i, solve(&v, m).0)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        ids.push(
            pick.ok_or_else(|| anyhow::anyhow!("Zu wenige Sektoren für das 40-%-Titellimit"))?
                .0,
        );
    }
    // Improve the greedy result through cardinality-preserving exchanges.
    for _ in 0..8 {
        let mut best = solve(&ids, m).0;
        let mut next = None;
        let set: BTreeSet<_> = ids.iter().copied().collect();
        for p in 0..count {
            let prev = ids[p];
            for i in 1..stocks.len() {
                if set.contains(&i) {
                    continue;
                }
                ids[p] = i;
                if sectors(&ids, i) > cap {
                    continue;
                }
                let cost = solve(&ids, m).0;
                if cost + 0.001 < best {
                    best = cost;
                    next = Some((p, i));
                }
            }
            ids[p] = prev;
        }
        let Some((pos, i)) = next else { break };
        ids[pos] = i;
    }
    let (_, w) = solve(&ids, m);
    Ok((ids, w))
}
