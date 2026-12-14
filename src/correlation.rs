//! Implied and realized correlation of the index, the break-even correlation
//! of a book, and the entry signal.
//!
//! Conventions follow the Cboe Implied Correlation methodology (COR1M/COR3M):
//! the 50 largest index members, weights renormalized on the members used,
//! 0.5-delta implied volatilities, and
//! ρ = (σ_I² − Σwᵢ²σᵢ²) / ((Σwᵢσᵢ)² − Σwᵢ²σᵢ²).
//! The realized counterpart uses the same weights, the members' realized
//! volatilities and the realized variance of SPX over the same closes.
//! Weights come from the SPY holdings file, not from S&P's float data.
use crate::capture::{Capture, Chain, Surface};
use crate::vol;
use chrono::{DateTime, Datelike, NaiveDate, Weekday};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Realized windows in trading days.
pub const WINDOWS: [usize; 2] = [21, 63];
/// Share of the top-50 weights the calculation set must cover.
pub const MIN_COVERAGE: f64 = 0.95;
/// Required margin of the break-even over the realized correlation.
pub const MARGIN: f64 = 0.05;
/// Realized-to-implied volatility ratio of the stress case and sensitivities.
pub const STRESS: f64 = 0.9;
/// Tolerance for comparisons at exactly the margin (rounding of inputs).
const EPS: f64 = 1e-9;
/// Minutes after which a signal expires.
pub const SIGNAL_MINUTES: i64 = 30;

#[derive(Clone, Debug, Serialize)]
pub struct Member {
    pub symbol: String,
    /// Imported weight in % of the fund.
    pub raw_weight: f64,
    /// Weight renormalized on the calculation set.
    pub weight: f64,
    /// 0.5-delta implied volatility.
    pub sigma: f64,
    pub forward: f64,
    /// Realized volatility (annualized) per window, in the order of `WINDOWS`.
    pub realized: Vec<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Correlation {
    pub members: Vec<Member>,
    /// (symbol, reason) of top-50 names outside the calculation set.
    pub missing: Vec<(String, String)>,
    /// Share of the top-50 weights in the calculation set.
    pub coverage: f64,
    pub index_sigma: f64,
    pub index_forward: f64,
    /// Realized SPX volatility per window.
    pub index_realized: Vec<f64>,
    pub implied: Option<f64>,
    /// Realized counterpart per window (SPX variance, same weights).
    pub realized: Vec<Option<f64>>,
    /// Weighted mean pairwise correlation of the members per window.
    pub pairwise: Vec<Option<f64>>,
    /// Lower bound −1/(n−1) for n members.
    pub lower: f64,
    /// Last closes used (end of the realized windows).
    pub last_close: Option<NaiveDate>,
    /// Oldest and newest receive time of the option quotes used.
    pub oldest: i64,
    pub newest: i64,
    pub years: f64,
    pub conflict: Option<String>,
}

/// ρ for a set of (weight, sigma) and an index sigma; None if the
/// denominator is not positive.
pub fn implied_correlation(index_sigma: f64, members: &[(f64, f64)]) -> Option<f64> {
    let a: f64 = members.iter().map(|(w, s)| (w * s).powi(2)).sum();
    let s: f64 = members.iter().map(|(w, s)| w * s).sum();
    let b = s * s - a;
    (b > 0.).then(|| (index_sigma.powi(2) - a) / b)
}

fn log_returns(closes: &[f64]) -> Vec<f64> {
    closes.windows(2).map(|w| (w[1] / w[0]).ln()).collect()
}

/// Sample variance × 252.
pub fn annual_variance(returns: &[f64]) -> f64 {
    let n = returns.len() as f64;
    let m = returns.iter().sum::<f64>() / n;
    returns.iter().map(|r| (r - m).powi(2)).sum::<f64>() / (n - 1.) * 252.
}

fn sample_correlation(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let cov: f64 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let va: f64 = a.iter().map(|x| (x - ma).powi(2)).sum();
    let vb: f64 = b.iter().map(|y| (y - mb).powi(2)).sum();
    cov / (va * vb).sqrt()
}

/// Closes of `chain` on `dates`, or the first missing date.
fn on_dates(chain: &Chain, dates: &[NaiveDate]) -> Result<Vec<f64>, NaiveDate> {
    let map: BTreeMap<_, _> = chain.closes.iter().copied().collect();
    dates
        .iter()
        .map(|d| map.get(d).copied().ok_or(*d))
        .collect()
}

pub fn years_at(capture: &Capture, expiry: NaiveDate) -> f64 {
    vol::years_to_expiry(
        DateTime::from_timestamp(capture.finished, 0).unwrap_or_default(),
        expiry,
    )
}

impl Correlation {
    /// The calculation set: top-50 names with a valid 0.5-delta IV and closes
    /// on the same last `max(WINDOWS)+1` completed SPX trading days.
    pub fn compute(capture: &Capture, expiry: NaiveDate) -> Option<Self> {
        let years = years_at(capture, expiry);
        let index = capture.index()?;
        let mut conflict = None;
        let index_surface = match Surface::build(index, crate::ib::RATE, years) {
            Ok(s) => s,
            Err(e) => {
                conflict = Some(format!("SPX ohne 0,5-Delta-IV: {e}"));
                return Some(Self::empty(capture, conflict, years));
            }
        };
        let need = WINDOWS.iter().max().unwrap() + 1;
        if index.closes.len() < need {
            return Some(Self::empty(
                capture,
                Some("Zu wenige SPX-Schlusskurse".into()),
                years,
            ));
        }
        let dates: Vec<NaiveDate> = index.closes[index.closes.len() - need..]
            .iter()
            .map(|(d, _)| *d)
            .collect();
        let index_closes: Vec<f64> = index.closes[index.closes.len() - need..]
            .iter()
            .map(|(_, c)| *c)
            .collect();
        let top_total: f64 = capture.chains.iter().skip(1).map(|c| c.weight).sum();
        let mut members = vec![];
        let mut series = vec![];
        let mut missing = vec![];
        let mut legs = vec![];
        for c in capture.chains.iter().skip(1) {
            let surface = match Surface::build(c, crate::ib::RATE, years) {
                Ok(s) => s,
                Err(e) => {
                    missing.push((c.symbol.clone(), if c.rows.is_empty() { c.issue.clone().unwrap_or(e) } else { e }));
                    continue;
                }
            };
            let closes = match on_dates(c, &dates) {
                Ok(v) => v,
                Err(d) => {
                    missing.push((c.symbol.clone(), format!("Schlusskurs fehlt am {d}")));
                    continue;
                }
            };
            legs.extend(c.legs().map(|l| l.received));
            let r = log_returns(&closes);
            members.push(Member {
                symbol: c.symbol.clone(),
                raw_weight: c.weight,
                weight: c.weight,
                sigma: surface.half_delta.sigma,
                forward: surface.forward.value,
                realized: WINDOWS
                    .iter()
                    .map(|n| annual_variance(&r[r.len() - n..]).sqrt())
                    .collect(),
            });
            series.push(r);
        }
        legs.extend(index.legs().map(|l| l.received));
        let used: f64 = members.iter().map(|m| m.raw_weight).sum();
        for m in &mut members {
            m.weight = m.raw_weight / used;
        }
        let n = members.len();
        let lower = if n > 1 { -1. / (n as f64 - 1.) } else { -1. };
        let index_returns = log_returns(&index_closes);
        let index_realized: Vec<f64> = WINDOWS
            .iter()
            .map(|n| annual_variance(&index_returns[index_returns.len() - n..]).sqrt())
            .collect();
        let pairs: Vec<(f64, f64)> = members.iter().map(|m| (m.weight, m.sigma)).collect();
        let implied = implied_correlation(index_surface.half_delta.sigma, &pairs);
        match implied {
            None => conflict = Some("Nenner der impliziten Korrelation ≤ 0".into()),
            Some(r) if !(lower..=1.).contains(&r) => {
                conflict = Some(format!(
                    "Implizite Korrelation {} % außerhalb [{} %, 100 %]",
                    de(100. * r, 1),
                    de(100. * lower, 1)
                ))
            }
            _ => {}
        }
        let realized = WINDOWS
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let v: Vec<(f64, f64)> = members
                    .iter()
                    .map(|m| (m.weight, m.realized[i]))
                    .collect();
                implied_correlation(index_realized[i], &v)
            })
            .collect();
        let pairwise = WINDOWS
            .iter()
            .enumerate()
            .map(|(k, n)| {
                let (mut num, mut den) = (0., 0.);
                for i in 0..members.len() {
                    for j in (i + 1)..members.len() {
                        let w = members[i].weight
                            * members[j].weight
                            * members[i].realized[k]
                            * members[j].realized[k];
                        let a = &series[i][series[i].len() - n..];
                        let b = &series[j][series[j].len() - n..];
                        num += w * sample_correlation(a, b);
                        den += w;
                    }
                }
                (den > 0.).then(|| num / den)
            })
            .collect();
        Some(Self {
            members,
            missing,
            coverage: if top_total > 0. { used / top_total } else { 0. },
            index_sigma: index_surface.half_delta.sigma,
            index_forward: index_surface.forward.value,
            index_realized,
            implied,
            realized,
            pairwise,
            lower,
            last_close: dates.last().copied(),
            oldest: legs.iter().copied().min().unwrap_or(0),
            newest: legs.iter().copied().max().unwrap_or(0),
            years,
            conflict,
        })
    }

    fn empty(capture: &Capture, conflict: Option<String>, years: f64) -> Self {
        Self {
            members: vec![],
            missing: capture
                .chains
                .iter()
                .skip(1)
                .map(|c| (c.symbol.clone(), "nicht berechnet".into()))
                .collect(),
            coverage: 0.,
            index_sigma: 0.,
            index_forward: 0.,
            index_realized: vec![],
            implied: None,
            realized: vec![None; WINDOWS.len()],
            pairwise: vec![None; WINDOWS.len()],
            lower: -1.,
            last_close: None,
            oldest: 0,
            newest: 0,
            years,
            conflict,
        }
    }

    pub fn member(&self, symbol: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.symbol == symbol)
    }

    /// ρ_f = max(ρ_real,21, ρ_real,63).
    pub fn forecast(&self) -> Option<f64> {
        self.realized
            .iter()
            .copied()
            .collect::<Option<Vec<f64>>>()
            .map(|v| v.into_iter().fold(f64::MIN, f64::max))
    }
}

/// Number with a German decimal comma.
fn de(x: f64, places: usize) -> String {
    format!("{x:.places$}").replace('.', ",")
}

/// Signed whole dollars with German thousands separators and a true minus.
fn dollars(x: f64) -> String {
    let n = x.round() as i64;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    format!("{}{out} $", if n < 0 { "−" } else { "+" })
}

/// One basket position for the break-even: signed vega in $ per vol point,
/// and the 0.5-delta IV of the name.
#[derive(Clone, Debug, Serialize)]
pub struct Position {
    pub symbol: String,
    pub vega: f64,
    pub sigma: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BreakEven {
    /// Ratio of realized to implied volatility assumed for every name.
    pub ratio: f64,
    pub rho: Option<f64>,
    /// Expected P&L to expiry at ρ_f, costs included.
    pub pnl_at_forecast: Option<f64>,
    pub a: f64,
    pub b: f64,
    pub alpha: f64,
    pub l: f64,
}

/// ρ_BE = (σ_I² − A + (C − L)/a) / B with
/// A = Σ(wᵢσ_r,ᵢ)², B = (Σwᵢσ_r,ᵢ)² − A, a = 100·V_I/(2σ_I),
/// L = Σ_basket 100·Vᵢ·(σ_r,ᵢ² − σᵢ²)/(2σᵢ), C = costs, σ_r,ᵢ = ratio·σᵢ.
/// The book P&L at realized correlation ρ is L + a·(A + ρB − σ_I²) − C.
pub fn break_even(
    c: &Correlation,
    index_vega: f64,
    basket: &[Position],
    costs: f64,
    ratio: f64,
) -> BreakEven {
    let rs: Vec<(f64, f64)> = c
        .members
        .iter()
        .map(|m| (m.weight, ratio * m.sigma))
        .collect();
    let a_sum: f64 = rs.iter().map(|(w, s)| (w * s).powi(2)).sum();
    let s: f64 = rs.iter().map(|(w, s)| w * s).sum();
    let b = s * s - a_sum;
    let alpha = 100. * index_vega / (2. * c.index_sigma);
    let l: f64 = basket
        .iter()
        .map(|p| 100. * p.vega * ((ratio * p.sigma).powi(2) - p.sigma.powi(2)) / (2. * p.sigma))
        .sum();
    let si2 = c.index_sigma.powi(2);
    let rho = (b > 0. && alpha < 0.).then(|| (si2 - a_sum + (costs - l) / alpha) / b);
    let pnl_at_forecast = c
        .forecast()
        .map(|f| l + alpha * (a_sum + f * b - si2) - costs);
    BreakEven {
        ratio,
        rho,
        pnl_at_forecast,
        a: a_sum,
        b,
        alpha,
        l,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum State {
    Entry,
    Borderline,
    NoEntry,
    NoSignal,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Entry => "Einstieg prüfen",
            State::Borderline => "Grenzfall",
            State::NoEntry => "Kein Einstieg",
            State::NoSignal => "Kein Signal (Daten)",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Signal {
    pub state: State,
    pub reasons: Vec<String>,
    /// Oldest market input; the signal expires `SIGNAL_MINUTES` later.
    pub stamp: i64,
    pub forecast: Option<f64>,
    /// Break-even at σ_r = σ (base), 0.9σ and 1.1σ.
    pub base: BreakEven,
    pub low: BreakEven,
    pub high: BreakEven,
    pub costs: f64,
}

/// Data checks done by the caller (weights, earnings, quality), each a reason.
pub fn signal(
    c: &Correlation,
    index_vega: f64,
    basket: &[Position],
    costs: f64,
    mut blockers: Vec<String>,
) -> Signal {
    let base = break_even(c, index_vega, basket, costs, 1.);
    let low = break_even(c, index_vega, basket, costs, STRESS);
    let high = break_even(c, index_vega, basket, costs, 2. - STRESS);
    if c.coverage < MIN_COVERAGE {
        blockers.push(format!(
            "Abdeckung {} % der Top-50-Gewichte unter {} %",
            de(100. * c.coverage, 1),
            de(100. * MIN_COVERAGE, 0)
        ));
    }
    for p in basket {
        if c.member(&p.symbol).is_none() {
            blockers.push(format!("{} fehlt in der Rechenmenge", p.symbol));
        }
    }
    if let Some(e) = &c.conflict {
        blockers.push(format!("Modellkonflikt: {e}"));
    }
    match base.rho {
        None => blockers.push("Modellkonflikt: B ≤ 0 oder Index-Vega nicht negativ".into()),
        Some(r) if r > 1. => blockers.push(format!(
            "Modellkonflikt: Break-even {} % über 100 %",
            de(100. * r, 1)
        )),
        _ => {}
    }
    let forecast = c.forecast();
    if forecast.is_none() {
        blockers.push("Realisierte Korrelation nicht berechenbar".into());
    }
    let stamp = c.oldest;
    let mut reasons = vec![];
    let state = if !blockers.is_empty() {
        reasons = blockers;
        State::NoSignal
    } else {
        let (rho, f) = (base.rho.unwrap(), forecast.unwrap());
        let gap = rho - f;
        let pnl = low.pnl_at_forecast.unwrap_or(f64::MIN);
        if rho < c.lower {
            reasons.push(format!(
                "Break-even {} % unter der Untergrenze {} %: selbst minimale Korrelation reicht nicht",
                de(100. * rho, 1),
                de(100. * c.lower, 1)
            ));
            State::NoEntry
        } else if gap >= MARGIN - EPS && pnl >= 0. {
            reasons.push(format!(
                "Break-even {} % liegt {} Pkt. über ρ_f {} %",
                de(100. * rho, 1),
                de(100. * gap, 1),
                de(100. * f, 1)
            ));
            reasons.push(format!(
                "Erwarteter Ertrag bei ρ_f und realisierter Vola 0,9·σ: {}",
                dollars(pnl)
            ));
            State::Entry
        } else if gap >= -EPS {
            if gap < MARGIN - EPS {
                reasons.push(format!(
                    "Abstand {} Pkt. unter {} Pkt.",
                    de(100. * gap, 1),
                    de(100. * MARGIN, 0)
                ));
            }
            if pnl < 0. {
                reasons.push(format!(
                    "Erwarteter Ertrag bei ρ_f und 0,9·σ negativ: {}",
                    dollars(pnl)
                ));
            }
            State::Borderline
        } else {
            reasons.push(format!(
                "Break-even {} % unter ρ_f {} %",
                de(100. * rho, 1),
                de(100. * f, 1)
            ));
            State::NoEntry
        }
    };
    Signal {
        state,
        reasons,
        stamp,
        forecast,
        base,
        low,
        high,
        costs,
    }
}

/// NYSE full-day closures up to the end of 2027 (weekends excluded separately).
pub const HOLIDAYS: [(i32, u32, u32); 12] = [
    (2026, 11, 26),
    (2026, 12, 25),
    (2027, 1, 1),
    (2027, 1, 18),
    (2027, 2, 15),
    (2027, 3, 26),
    (2027, 5, 31),
    (2027, 6, 18),
    (2027, 7, 5),
    (2027, 9, 6),
    (2027, 11, 25),
    (2027, 12, 24),
];

/// Trading days after `from` up to and including `to`.
pub fn trading_days(from: NaiveDate, to: NaiveDate) -> u32 {
    let closed: BTreeSet<NaiveDate> = HOLIDAYS
        .iter()
        .filter_map(|(y, m, d)| NaiveDate::from_ymd_opt(*y, *m, *d))
        .collect();
    from.iter_days()
        .skip(1)
        .take_while(|d| *d <= to)
        .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && !closed.contains(d))
        .count() as u32
}

/// One position for the cost estimate.
#[derive(Clone, Debug, Serialize)]
pub struct CostLine {
    pub symbol: String,
    /// Contracts (straddles), signed.
    pub qty: f64,
    /// Full bid/ask spread of call plus put, in $ per straddle and share.
    pub spread: f64,
    /// Gamma of one straddle per share (call + put).
    pub gamma: f64,
    pub spot: f64,
    pub sigma: f64,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct Costs {
    /// Half spread at entry and at exit: one full spread per straddle.
    pub spreads: f64,
    pub hedge: f64,
    pub days: u32,
}

impl Costs {
    pub fn total(&self) -> f64 {
        self.spreads + self.hedge
    }
}

/// Spreads round trip and delta-hedging costs to expiry. Position gamma
/// G = Γ·100·q shares per $1; expected daily move E|ΔS| = S·σ·√(1/252)·√(2/π);
/// shares per day |G|·E|ΔS|; stocks pay 2 bp of the traded value, the index
/// trades MES (5 index units) at $1.25 commission plus half a tick ($0.625).
pub fn costs(lines: &[CostLine], days: u32) -> Costs {
    let move_factor = (1f64 / 252.).sqrt() * (2. / std::f64::consts::PI).sqrt();
    let mut c = Costs {
        days,
        ..Costs::default()
    };
    for l in lines {
        c.spreads += l.qty.abs() * 100. * l.spread;
        let shares = (l.gamma * 100. * l.qty).abs() * l.spot * l.sigma * move_factor;
        c.hedge += days as f64
            * if l.symbol == "SPX" {
                shares / 5. * (1.25 + 0.625)
            } else {
                shares * l.spot * 0.0002
            };
    }
    c
}

/// COR1M at the start of non-overlapping 21-day blocks against the realized
/// correlation of the block with today's weights.
#[derive(Clone, Debug, Serialize, Default)]
pub struct Study {
    pub blocks: usize,
    pub missing: usize,
    pub above: usize,
    pub mean_gap: f64,
    pub rows: Vec<(NaiveDate, f64, f64)>,
}

pub fn cor1m_study(capture: &Capture, c: &Correlation) -> Study {
    let Some(index) = capture.index() else {
        return Study::default();
    };
    let Some(cor) = capture.reference("COR1M") else {
        return Study::default();
    };
    let cor: BTreeMap<_, _> = cor.history.iter().copied().collect();
    let closes: Vec<_> = capture
        .chains
        .iter()
        .filter(|ch| c.member(&ch.symbol).is_some())
        .map(|ch| (c.member(&ch.symbol).unwrap().weight, ch.closes.iter().copied().collect::<BTreeMap<_, _>>()))
        .collect();
    let dates: Vec<NaiveDate> = index.closes.iter().map(|(d, _)| *d).collect();
    let index_map: BTreeMap<_, _> = index.closes.iter().copied().collect();
    let mut s = Study::default();
    let mut start = 0;
    while start + 21 < dates.len() {
        let block = &dates[start..=start + 21];
        start += 21;
        let Some(level) = cor.get(&block[0]) else {
            s.missing += 1;
            continue;
        };
        let idx: Vec<f64> = block.iter().map(|d| index_map[d]).collect();
        let mut members = vec![];
        let mut ok = true;
        for (w, m) in &closes {
            let v: Option<Vec<f64>> = block.iter().map(|d| m.get(d).copied()).collect();
            match v {
                Some(v) => members.push((*w, annual_variance(&log_returns(&v)).sqrt())),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            s.missing += 1;
            continue;
        }
        let si = annual_variance(&log_returns(&idx)).sqrt();
        let Some(r) = implied_correlation(si, &members) else {
            s.missing += 1;
            continue;
        };
        s.rows.push((block[0], level / 100., r));
    }
    s.blocks = s.rows.len();
    s.above = s.rows.iter().filter(|(_, i, r)| i > r).count();
    if s.blocks > 0 {
        s.mean_gap = s.rows.iter().map(|(_, i, r)| i - r).sum::<f64>() / s.blocks as f64;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dollars_use_german_separators_and_a_true_minus() {
        assert_eq!(dollars(-3819.4), "−3.819 $");
        assert_eq!(dollars(1_234_567.0), "+1.234.567 $");
        assert_eq!(dollars(-762.0), "−762 $");
        assert_eq!(dollars(0.2), "+0 $");
    }

    #[test]
    fn implied_correlation_recovers_a_known_value() {
        // Equal weights and vols: σ_I² = w²σ²(n + n(n−1)ρ).
        let n = 4;
        let (w, s, rho) = (0.25, 0.3, 0.4);
        let var = w * w * s * s * (n as f64 + (n * (n - 1)) as f64 * rho);
        let m = vec![(w, s); n];
        assert!((implied_correlation(var.sqrt(), &m).unwrap() - rho).abs() < 1e-12);
    }

    #[test]
    fn trading_days_skip_weekends_and_holidays() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        // 15.12.2026 to 15.01.2027: 24 weekdays minus 25.12. and 01.01.
        assert_eq!(trading_days(d(2026, 12, 14), d(2027, 1, 15)), 22);
    }
}
