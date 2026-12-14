//! Single-expiry integer straddles. Exposure is USD per vol point.
//!
//! Sizing is vega-neutral on raw IB vegas: Σ stock vega = |index vega|.
//! IV betas only feed the factor diagnostic; they never change quantities.
use crate::{
    market::{Leg, MULT, Pair},
    selection::{Beta, Fit, Settings},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub symbol: String,
    pub sector: String,
    pub class: String,
    pub strike: f64,
    pub call: Leg,
    pub put: Leg,
    pub beta: Beta,
    pub weight: f64,
    pub target: f64,
    pub qty: i32,
    pub cap: i32,
    pub spot: f64,
    pub iv: f64,
    pub oi: u32,
    pub spread: f64,
    pub raw: f64,
    pub factor: f64,
    pub stress: f64,
    pub theta: f64,
    pub gamma1: f64,
    pub delta1: f64,
    pub premium: f64,
    pub crossing: f64,
    pub oi_time: i64,
}
impl Row {
    pub fn from_pair(p: &Pair, beta: Beta, qty: i32, target: f64, weight: f64, cap: i32) -> Self {
        let n = qty as f64;
        let raw = n * p.vega();
        let delta1 = n * p.delta() * p.spot() * 0.01;
        let gamma1 = 0.5 * n * p.gamma() * (p.spot() * 0.01).powi(2);
        let premium = n * MULT * (p.call.mid() + p.put.mid());
        let crossing = 0.5 * n.abs() * MULT * ((p.call.ask - p.call.bid) + (p.put.ask - p.put.bid));
        Self {
            symbol: p.symbol.clone(),
            sector: p.sector.clone(),
            class: p.class.clone(),
            strike: p.strike,
            call: p.call.clone(),
            put: p.put.clone(),
            qty,
            target,
            weight,
            cap,
            spot: p.spot(),
            iv: p.iv(),
            oi: p.oi(),
            spread: p.spread(),
            raw,
            factor: raw * beta.level,
            stress: raw * beta.stress,
            beta,
            theta: n * p.theta(),
            gamma1,
            delta1,
            premium,
            crossing,
            oi_time: p.oi_time,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Book {
    pub rows: Vec<Row>,
    /// Raw vega of the stock legs, USD per vol point.
    pub single: f64,
    /// Raw vega of the index leg (negative for long dispersion).
    pub index: f64,
    /// Raw vega residual single + index.
    pub residual: f64,
    /// Raw vega residual in % of |index vega|.
    pub pct: f64,
    pub raw: f64,
    pub stress: f64,
    pub theta: f64,
    pub gamma1: f64,
    pub delta1: f64,
    pub premium: f64,
    pub crossing: f64,
    /// Factor diagnostic: residual of beta-weighted vegas, USD per SPX vol point.
    pub factor_residual: f64,
    pub factor_pct: f64,
    /// One standard error of the factor residual from the beta estimates.
    pub uncertainty: f64,
    pub distance: f64,
}
impl Book {
    pub fn total(mut rows: Vec<Row>) -> Self {
        let v = rows[1..].iter().map(|r| r.raw.abs()).sum::<f64>();
        for r in &mut rows[1..] {
            r.weight = r.raw.abs() / v;
        }
        rows[1..].sort_by(|a, b| b.weight.total_cmp(&a.weight));
        let sum = |f: fn(&Row) -> f64| rows.iter().map(f).sum::<f64>();
        let index = rows[0].raw;
        let single = rows[1..].iter().map(|x| x.raw).sum::<f64>();
        let residual = single + index;
        let factor_residual = sum(|r| r.factor);
        Self {
            single,
            index,
            residual,
            pct: residual / index.abs() * 100.,
            raw: sum(|r| r.raw),
            stress: sum(|r| r.stress),
            theta: sum(|r| r.theta),
            gamma1: sum(|r| r.gamma1),
            delta1: sum(|r| r.delta1),
            premium: sum(|r| r.premium),
            crossing: sum(|r| r.crossing),
            factor_residual,
            factor_pct: factor_residual / rows[0].factor.abs() * 100.,
            uncertainty: sum(|r| r.raw.abs() * r.beta.se * 0.9),
            distance: 0.5 * sum(|r| (r.target - r.weight).abs()),
            rows,
        }
    }
}

// Coordinate search on the integer lattice. Every trial preserves sign and
// capacity. Two simultaneous changes permit crossing a single-lot barrier.
fn allocate(ideal: &[f64], units: &[f64], caps: &[i32], goal: f64, tol: f64) -> Vec<i32> {
    let mut q: Vec<_> = ideal
        .iter()
        .zip(caps)
        .map(|(z, c)| (*z).round().clamp(1., *c as f64) as i32)
        .collect();
    let n = q.len();
    let exposure = |q: &[i32]| q.iter().zip(units).map(|(&a, b)| a as f64 * b).sum::<f64>();
    let deviation = |i: usize, z: i32| ((z as f64 - ideal[i]) * units[i] / goal).powi(2);
    let loss = |x: f64| {
        let e = (x / goal - 1.).abs();
        8. * e * e + 20000. * (e - tol * 0.25).max(0.).powi(2)
    };
    // First replace risk missing because of caps, in proportion to targets.
    for _ in 0..n + 1 {
        let remaining = goal - exposure(&q);
        if remaining <= goal * tol * 0.25 {
            break;
        }
        let free = (0..n)
            .filter(|&i| q[i] < caps[i])
            .map(|i| ideal[i] * units[i])
            .sum::<f64>();
        if free <= 0. {
            break;
        }
        let before = q.clone();
        for i in 0..n {
            q[i] = q[i]
                .saturating_add((remaining * ideal[i] / free).round() as i32)
                .min(caps[i]);
        }
        if q == before {
            break;
        }
    }
    for _ in 0..300 {
        let risk = exposure(&q);
        let mut best = loss(risk);
        let mut action = None;
        for i in 0..n {
            for dx in [-1, 1] {
                if !(1..=caps[i]).contains(&(q[i] + dx)) {
                    continue;
                }
                let first = risk + dx as f64 * units[i];
                let dev = deviation(i, q[i] + dx) - deviation(i, q[i]);
                if loss(first) + dev < best - 1e-14 {
                    best = loss(first) + dev;
                    action = Some((i, dx, i, 0));
                }
                for j in i + 1..n {
                    for dy in [-1, 1] {
                        if !(1..=caps[j]).contains(&(q[j] + dy)) {
                            continue;
                        }
                        let val =
                            loss(first + dy as f64 * units[j]) + dev + deviation(j, q[j] + dy)
                                - deviation(j, q[j]);
                        if val < best - 1e-14 {
                            best = val;
                            action = Some((i, dx, j, dy));
                        }
                    }
                }
            }
        }
        let Some((i, dx, j, dy)) = action else { break };
        q[i] += dx;
        q[j] += dy;
    }
    q
}
/// Result of the exact search when the local search misses the band.
#[derive(Debug, PartialEq)]
pub enum Exact {
    Found(Vec<i32>),
    /// Every combination was examined: no quantities reach the band.
    Infeasible,
    /// The node limit was reached before the search finished.
    Exhausted,
}

/// Depth-first branch and bound over 1..=cap per name: among quantities
/// whose exposure lies within goal·(1 ± tol), minimize the squared
/// distance to the ideal vega shares. Exposure bounds of the remaining names
/// prune infeasible branches; the partial distance prunes worse ones.
pub fn exact(ideal: &[f64], units: &[f64], caps: &[i32], goal: f64, tol: f64, limit: u64) -> Exact {
    let n = ideal.len();
    let (lo, hi) = (goal * (1. - tol), goal * (1. + tol));
    // Remaining exposure range from name i on.
    let mut min_rest = vec![0.; n + 1];
    let mut max_rest = vec![0.; n + 1];
    for i in (0..n).rev() {
        min_rest[i] = min_rest[i + 1] + units[i];
        max_rest[i] = max_rest[i + 1] + caps[i] as f64 * units[i];
    }
    struct Search<'a> {
        ideal: &'a [f64],
        units: &'a [f64],
        caps: &'a [i32],
        goal: f64,
        lo: f64,
        hi: f64,
        min_rest: Vec<f64>,
        max_rest: Vec<f64>,
        q: Vec<i32>,
        best: Option<(f64, Vec<i32>)>,
        nodes: u64,
        limit: u64,
    }
    impl Search<'_> {
        fn walk(&mut self, i: usize, exposure: f64, dist: f64) -> bool {
            self.nodes += 1;
            if self.nodes > self.limit {
                return false;
            }
            if self.best.as_ref().is_some_and(|(d, _)| dist >= *d) {
                return true;
            }
            if i == self.q.len() {
                if (self.lo..=self.hi).contains(&exposure) {
                    self.best = Some((dist, self.q.clone()));
                }
                return true;
            }
            if exposure + self.min_rest[i] > self.hi + 1e-9
                || exposure + self.max_rest[i] < self.lo - 1e-9
            {
                return true;
            }
            // Values nearest to the ideal first.
            let mut values: Vec<i32> = (1..=self.caps[i]).collect();
            let ideal = self.ideal[i];
            values.sort_by(|a, b| (*a as f64 - ideal).abs().total_cmp(&(*b as f64 - ideal).abs()));
            for v in values {
                let d = ((v as f64 - ideal) * self.units[i] / self.goal).powi(2);
                self.q[i] = v;
                if !self.walk(i + 1, exposure + v as f64 * self.units[i], dist + d) {
                    return false;
                }
            }
            true
        }
    }
    let mut s = Search {
        ideal,
        units,
        caps,
        goal,
        lo,
        hi,
        min_rest,
        max_rest,
        q: vec![1; n],
        best: None,
        nodes: 0,
        limit,
    };
    let complete = s.walk(0, 0., 0.);
    match (s.best, complete) {
        (Some((_, q)), _) => Exact::Found(q),
        (None, true) => Exact::Infeasible,
        (None, false) => Exact::Exhausted,
    }
}

/// Node limit of the exact search.
pub const NODES: u64 = 2_000_000;

struct Input {
    weight: f64,
    vega: f64,
    cap: i32,
}
fn quantities(input: &[Input], goal: f64, tolerance: f64) -> Result<Vec<i32>> {
    ensure!(goal > 0.01 && goal.is_finite(), "Index-Vega zu klein");
    ensure!(
        input.iter().all(|x| x.vega > 1e-6 && x.vega.is_finite()),
        "Einzel-Vega zu klein"
    );
    let scale = goal / input.iter().map(|x| x.weight).sum::<f64>();
    let ideal: Vec<_> = input.iter().map(|x| x.weight * scale / x.vega).collect();
    let units: Vec<_> = input.iter().map(|x| x.vega).collect();
    let caps: Vec<_> = input.iter().map(|x| x.cap).collect();
    ensure!(caps.iter().all(|c| *c > 0), "OI-Kapazität erschöpft");
    let tol = tolerance * 0.01;
    let q = allocate(&ideal, &units, &caps, goal, tol);
    let exposure: f64 = q.iter().zip(&units).map(|(a, b)| *a as f64 * b).sum();
    if ((exposure / goal) - 1.).abs() <= tol {
        return Ok(q);
    }
    match exact(&ideal, &units, &caps, goal, tol, NODES) {
        Exact::Found(q) => Ok(q),
        Exact::Infeasible => anyhow::bail!(
            "Vega-Band ±{tolerance} % mit ganzen Kontrakten nicht erreichbar (vollständig geprüft)"
        ),
        Exact::Exhausted => anyhow::bail!(
            "Vega-Band ±{tolerance} %: Suche nach {NODES} Knoten ohne Lösung abgebrochen"
        ),
    }
}

/// Long dispersion: short `lots` index straddles, long stock straddles with
/// Σ raw vega = |index raw vega| within the tolerance band.
pub fn size(fit: &Fit<'_>, s: &Settings) -> Result<Book> {
    let index = &fit.basket[0];
    let stocks = &fit.basket[1..];
    let goal = index.pair.vega() * s.lots as f64;
    let input: Vec<_> = stocks
        .iter()
        .zip(&fit.weights)
        .map(|(x, w)| Input {
            weight: *w,
            vega: x.pair.vega(),
            cap: x.capacity(),
        })
        .collect();
    let q = quantities(&input, goal, s.tolerance)?;
    let mut rows = vec![Row::from_pair(
        index.pair,
        index.beta.clone(),
        -s.lots,
        0.,
        0.,
        index.capacity(),
    )];
    for (i, x) in stocks.iter().enumerate() {
        rows.push(Row::from_pair(
            x.pair,
            x.beta.clone(),
            q[i],
            fit.weights[i],
            0.,
            input[i].cap,
        ));
    }
    Ok(Book::total(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integer_size_keeps_tracking_even_when_distortion_can_zero_vega() {
        let k = 1700. / 1.08;
        let q = allocate(
            &[k * 0.4 / 50., k * 0.6 / 85.],
            &[30., 119.],
            &[20, 20],
            1700.,
            0.01,
        );
        assert_eq!(q, [13, 11]);
        assert_eq!(30 * q[0] + 119 * q[1] - 1700, -1);
        // 17 and 10 would give exact zero but imply a 50/50 raw-vega mix.
    }
    #[test]
    fn review_counterexample_reaches_the_band() {
        // Goal 1.500 $, weights 19 %, 3 × 13 %, 6 × 7 %, units 8 × 100 $ and
        // 2 × 80 $, cap 10 per name.
        let mut w = vec![0.19, 0.13, 0.13, 0.13];
        w.extend([0.07; 6]);
        let mut units = vec![100.; 8];
        units.extend([80.; 2]);
        let input: Vec<_> = w
            .iter()
            .zip(&units)
            .map(|(w, v)| Input {
                weight: *w,
                vega: *v,
                cap: 10,
            })
            .collect();
        let q = quantities(&input, 1500., 2.).unwrap();
        let exposure: f64 = q.iter().zip(&units).map(|(a, b)| *a as f64 * b).sum();
        assert!((exposure / 1500. - 1.).abs() <= 0.02, "{q:?} {exposure}");
        assert!(q.iter().all(|x| (1..=10).contains(x)));
    }
    #[test]
    fn exact_search_matches_enumeration_on_small_cases() {
        // Every combination of three names with caps 4: the search finds a
        // solution exactly when enumeration does, and proves infeasibility.
        let units = [37., 53., 71.];
        let caps = [4, 4, 4];
        for goal in (100..=700).step_by(7).map(f64::from) {
            let ideal = [goal / 3. / 37., goal / 3. / 53., goal / 3. / 71.];
            let mut any = false;
            for a in 1..=4 {
                for b in 1..=4 {
                    for c in 1..=4 {
                        let e = a as f64 * 37. + b as f64 * 53. + c as f64 * 71.;
                        any |= (e / goal - 1.).abs() <= 0.01;
                    }
                }
            }
            match exact(&ideal, &units, &caps, goal, 0.01, NODES) {
                Exact::Found(q) => {
                    assert!(any);
                    let e: f64 = q.iter().zip(&units).map(|(a, b)| *a as f64 * b).sum();
                    assert!((e / goal - 1.).abs() <= 0.01 + 1e-12);
                }
                Exact::Infeasible => assert!(!any, "{goal}"),
                Exact::Exhausted => panic!("limit"),
            }
        }
        assert_eq!(exact(&[1.], &[100.], &[3], 1000., 0.02, NODES), Exact::Infeasible);
        assert_eq!(exact(&[5.; 12], &[10.; 12], &[9; 12], 600.5, 0.0, 50), Exact::Exhausted);
    }
    #[test]
    fn capacity_and_positive_lots_are_hard_constraints() {
        for n in [10, 15] {
            for target in [0.1, 100., 1000., 1000000.] {
                let caps: Vec<_> = (1..=n).map(|k| k as i32 * 3).collect();
                let q = allocate(&vec![target / 100.; n], &vec![10.; n], &caps, target, 0.01);
                assert!(q.iter().zip(&caps).all(|(&x, &cap)| x >= 1 && x <= cap));
            }
        }
    }
}

/// Index hedge instrument.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum IndexHedge {
    /// Micro E-mini S&P 500, 5 index units per contract.
    #[default]
    Mes,
    /// SPDR S&P 500 ETF, scaled by the SPX/SPY price ratio.
    Spy,
}

#[derive(Clone, Debug, Serialize)]
pub struct HedgeLine {
    pub symbol: String,
    /// Instrument traded for the hedge (stock symbol, MES local symbol or SPY).
    pub instrument: String,
    /// Option delta of the position in units of the underlying (shares or
    /// index units).
    pub delta: f64,
    /// Hedge quantity in shares or contracts, signed.
    pub units: i64,
    /// Remaining delta after the hedge, USD per 1 % move of the underlying.
    pub residual: f64,
    pub spot: f64,
    /// Shares or index units per hedge unit at the current price.
    pub per_unit: f64,
    /// Quantity a fresh hedge would hold at the current deltas.
    pub fresh: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hedge {
    pub lines: Vec<HedgeLine>,
    /// Option delta before the hedge, USD per 1 % parallel move.
    pub before: f64,
    /// Sum of the residuals, USD per 1 % parallel move.
    pub after: f64,
    pub note: Option<String>,
    /// True when every quantity is the start hedge stored with the model.
    pub held: bool,
    /// Sum of the residuals a fresh hedge would leave now.
    pub fresh_after: f64,
}

/// Hedge quantity fixed at model start, stored with the holding.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StartHedge {
    pub instrument: String,
    pub units: i64,
}

/// Delta hedge per underlying: stocks in shares, the index in MES contracts
/// or SPY shares. Prices of MES and SPY come from the scan.
pub fn hedge(book: &Book, capture: Option<&crate::capture::Capture>, index: IndexHedge) -> Hedge {
    let mut lines = vec![];
    let mut note = None;
    for r in &book.rows {
        let delta = r.qty as f64 * MULT * (r.call.delta + r.put.delta);
        let spot = r.spot;
        let (instrument, units, per_unit) = if r.symbol != "SPX" {
            let n = -delta.round() as i64;
            (r.symbol.clone(), n, 1.)
        } else {
            match (index, capture) {
                (IndexHedge::Mes, Some(c)) if c.mes.is_some() => {
                    let m = c.mes.as_ref().unwrap();
                    let n = -(delta / m.multiplier).round() as i64;
                    let rest = (delta + n as f64 * m.multiplier) * spot * 0.01;
                    note = Some(format!(
                        "1 MES entspricht {:.0} $ je 1 % SPX; der Index-Rest von {:+.0} $ ist mit ganzen MES nicht kleiner zu machen",
                        m.multiplier * spot * 0.01,
                        rest
                    ));
                    (format!("MES {}", m.local), n, m.multiplier)
                }
                (IndexHedge::Spy, Some(c)) if c.spy.is_some() => {
                    let q = c.spy.as_ref().unwrap();
                    let ratio = spot / q.mid();
                    let n = -(delta * ratio).round() as i64;
                    note = Some(format!(
                        "SPY-Hedge mit Kursverhältnis {ratio:.3}; Basis zwischen SPY und SPX bleibt offen"
                    ));
                    ("SPY".into(), n, 1. / ratio)
                }
                _ => {
                    note = Some("Kein Kurs für das Index-Hedgeinstrument im Scan".into());
                    ("—".into(), 0, 0.)
                }
            }
        };
        lines.push(HedgeLine {
            symbol: r.symbol.clone(),
            instrument,
            delta,
            units,
            residual: (delta + units as f64 * per_unit) * spot * 0.01,
            spot,
            per_unit,
            fresh: units,
        });
    }
    let after = lines.iter().map(|l| l.residual).sum();
    Hedge {
        before: lines.iter().map(|l| l.delta * l.spot * 0.01).sum(),
        after,
        lines,
        note,
        held: false,
        fresh_after: after,
    }
}

/// Keeps the start hedge: quantities of the model start, residuals from the
/// current deltas. A line whose instrument changed keeps the fresh quantity
/// and the hedge does not count as held.
pub fn hold(mut h: Hedge, start: &[(String, StartHedge)]) -> Hedge {
    let mut all = !h.lines.is_empty();
    for l in &mut h.lines {
        match start.iter().find(|(s, x)| *s == l.symbol && x.instrument == l.instrument) {
            Some((_, x)) => {
                l.units = x.units;
                l.residual = (l.delta + x.units as f64 * l.per_unit) * l.spot * 0.01;
            }
            None => all = false,
        }
    }
    h.after = h.lines.iter().map(|l| l.residual).sum();
    h.held = all;
    h
}
