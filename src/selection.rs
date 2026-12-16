//! Constrained tracking fit. Price tracking and IV-factor risk have distinct units.
use crate::market::{Day, Pair, Snapshot};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const TRAIN: usize = 100;
pub const HOLD: usize = 20;
pub const WINDOW: usize = TRAIN + HOLD;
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
    /// Instrument for the index delta hedge.
    pub index_hedge: crate::hedge::IndexHedge,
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
            index_oi: Some(100),
            max_spread: 12.,
            tolerance: 2.,
            excluded: vec![],
            index_hedge: crate::hedge::IndexHedge::Mes,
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
    /// IV beta on daily IV changes in vol points (x: SPX, y: stock) from
    /// [`crate::factor::ols`]; the upside-slope stress keeps unclipped
    /// changes. Price beta from the returns rx, ry.
    pub(crate) fn estimate(x: &[f64], y: &[f64], rx: &[f64], ry: &[f64]) -> Option<Self> {
        let e = crate::factor::ols(x, y)?;
        let vs = cov(rx, rx);
        if vs < 1e-9 {
            return None;
        }
        let up: Vec<_> = x.iter().zip(y).filter(|(z, _)| **z > 0.).collect();
        let sum_xx = up.iter().map(|&(&z, _)| z * z).sum::<f64>();
        let stress = if sum_xx < 0.01 || up.len() < 15 {
            e.level
        } else {
            up.iter().map(|&(&z, &v)| z * v).sum::<f64>() / sum_xx
        };
        Some(Self {
            level: e.level,
            stress,
            spot: cov(rx, ry) / vs,
            fit: e.fit,
            se: e.se,
        })
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub symbol: String,
    pub sector: String,
    /// Weight in % of the fund (0 without imported weights).
    pub weight: f64,
    pub oi: u32,
    pub spread: f64,
    pub strike: f64,
    /// Straddle delta per share (call + put), IB model.
    pub delta: f64,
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
    if p.oi() < s.required_oi(&p.symbol) {
        return Some(format!("OI {} unter {}", p.oi(), s.required_oi(&p.symbol)));
    }
    if p.spread() * 100. > s.max_spread {
        return Some(format!("Spread {:.1} % zu breit", p.spread() * 100.).replace('.', ","));
    }
    let delta = p.call.delta + p.put.delta;
    if delta.abs() > crate::admission::MAX_STRADDLE_DELTA {
        return Some(format!("Straddle-Delta {delta:+.3}").replace('.', ",") + " außerhalb ±0,10");
    }
    None
}

/// Why a name cannot enter the basket before liquidity is looked at:
/// earnings up to the expiry or no place in the correlation set.
fn eligibility(snap: &Snapshot, symbol: &str, set: Option<&BTreeSet<String>>) -> Option<String> {
    let capture = snap.capture.as_ref()?;
    if let Some(why) = capture.blocked.get(symbol) {
        return Some(why.clone());
    }
    if let Some(set) = set
        && !set.contains(symbol)
    {
        return Some("Nicht in der Korrelationsmenge (0,5-Delta-IV oder Kurse fehlen)".into());
    }
    None
}

pub fn select<'a>(snap: &'a Snapshot, s: &Settings) -> Result<Fit<'a>> {
    s.validate()?;
    snap.validate()?;
    let idx = &snap.pairs[0];
    ensure!(idx.history.len() > WINDOW, "SPX-Historie < 121 Tage");
    let dates = &idx.history[idx.history.len() - WINDOW - 1..];
    select_dates(snap, s, dates, None)
}

/// The basket of a fixed model: exactly the saved contract pairs (call and
/// put conId, index first), valued regardless of today's filters. The
/// candidate list still shows today's reasons.
pub fn select_fixed<'a>(snap: &'a Snapshot, s: &Settings, ids: &[(i32, i32)]) -> Result<Fit<'a>> {
    s.validate()?;
    snap.validate()?;
    let idx = &snap.pairs[0];
    ensure!(idx.history.len() > WINDOW, "SPX-Historie < 121 Tage");
    let dates = &idx.history[idx.history.len() - WINDOW - 1..];
    select_dates(snap, s, dates, Some(ids))
}

/// Refit using exactly the supplied training dates. No subsequent return
/// or IV observation enters eligibility, the exchange search or the weights.
pub(crate) fn select_dates<'a>(
    snap: &'a Snapshot,
    s: &Settings,
    dates: &[Day],
    fixed: Option<&[(i32, i32)]>,
) -> Result<Fit<'a>> {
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
    let calc = snap
        .capture
        .as_ref()
        .and_then(|c| crate::correlation::Correlation::compute(c, snap.expiry));
    let set: Option<BTreeSet<String>> = calc
        .as_ref()
        .map(|r| r.members.iter().map(|m| m.symbol.clone()).collect());
    // Without a calculation set every name is refused; say why.
    let empty_set = calc
        .as_ref()
        .filter(|r| r.members.is_empty())
        .and_then(|r| r.conflict.clone());
    let weight = |symbol: &str| {
        snap.capture
            .as_ref()
            .and_then(|c| c.chain(symbol))
            .map_or(0., |c| c.weight)
    };
    // IV changes on days cleaned against Cboe references (or the calendar
    // rule); gaps are not bridged.
    let quality = snap
        .capture
        .as_deref()
        .map(crate::quality::Quality::from_capture)
        .unwrap_or_default();
    let grid: Vec<_> = dates.iter().map(|d| d.date).collect();
    let index_iv: std::collections::BTreeMap<_, _> = dates.iter().map(|d| (d.date, d.iv)).collect();
    let (index_drop, _) = quality.excluded("SPX");
    let mut chosen = vec![];
    for p in &snap.pairs[1..] {
        let mut c = Candidate {
            symbol: p.symbol.clone(),
            sector: p.sector.clone(),
            weight: weight(&p.symbol),
            oi: p.oi(),
            spread: p.spread(),
            strike: p.strike,
            delta: p.call.delta + p.put.delta,
            beta: None,
            tracking: None,
            reason: eligibility(snap, &p.symbol, set.as_ref()).or_else(|| liquid(p, s)),
            strikes: p.strikes_checked,
        };
        // IV betas feed the factor diagnostic only; a missing beta blocks nothing.
        let (beta, r, y) = match align(p, dates) {
            Some(bars) => {
                let (r, y) = changes(&bars);
                c.tracking = corr(&rx[..TRAIN], &r[..TRAIN]);
                let stock: std::collections::BTreeMap<_, _> =
                    bars.iter().map(|d| (d.date, d.iv)).collect();
                let drop: BTreeSet<_> = quality
                    .excluded(&p.symbol)
                    .0
                    .union(&index_drop)
                    .copied()
                    .collect();
                let (cx, cy): (Vec<f64>, Vec<f64>) =
                    crate::factor::changes(&grid, &index_iv, &stock, &drop)
                        .into_iter()
                        .map(|(_, a, b)| (a, b))
                        .unzip();
                c.beta = Beta::estimate(&cx, &cy, &rx, &r);
                (c.beta.clone(), r, y)
            }
            None => (None, vec![], vec![]),
        };
        let take = match fixed {
            Some(ids) => ids.contains(&(p.call.id, p.put.id)),
            None => c.reason.is_none() && chosen.len() < s.count,
        };
        if take {
            chosen.push(c.weight);
            stocks.push(Stock {
                pair: p,
                beta: beta.unwrap_or(Beta {
                    level: 1.,
                    stress: 1.,
                    spot: 1.,
                    fit: 0.,
                    se: 0.,
                }),
                ret: r,
                iv_diff: y,
            });
        }
        candidates.push(c);
    }
    if let Some(ids) = fixed {
        ensure!(
            ids.len() == stocks.len()
                && ids.contains(&(snap.pairs[0].call.id, snap.pairs[0].put.id)),
            "Festgelegte Kontrakte fehlen in der Aufnahme"
        );
        // Keep the saved order of the holdings.
        let order = |st: &Stock<'_>| {
            ids.iter()
                .position(|(a, b)| *a == st.pair.call.id && *b == st.pair.put.id)
        };
        let mut paired: Vec<(Stock<'a>, f64)> =
            stocks.drain(1..).zip(chosen.iter().copied()).collect();
        paired.sort_by_key(|(st, _)| order(st));
        chosen = paired.iter().map(|(_, w)| *w).collect();
        stocks.extend(paired.into_iter().map(|(st, _)| st));
    } else {
        ensure!(
            chosen.len() == s.count,
            "Nur {} von {} benötigten Titeln erfüllen die Filter{}",
            chosen.len(),
            s.count,
            empty_set.map_or(String::new(), |c| format!(". Korrelationsmenge leer: {c}"))
        );
    }
    // Target vega shares: index weights renormalized on the basket; equal
    // shares for snapshots without imported weights.
    let total: f64 = chosen.iter().sum();
    let weights = if total > 0. {
        chosen.iter().map(|w| w / total).collect()
    } else {
        vec![1. / chosen.len() as f64; chosen.len()]
    };
    Ok(Fit {
        basket: stocks,
        weights,
        candidates,
    })
}

