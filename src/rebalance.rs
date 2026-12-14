//! Fixed-contract rebalancing. The index quantity and option rights never change.
//! All risk coefficients and half-spreads are per whole equity straddle.
use crate::{
    hedge::{Book, Row},
    report::Holding,
    selection::Settings,
};
use serde::Serialize;

// Same limits as the concentration and stress warnings in the risk report.
pub const MAX_DISTANCE: f64 = 0.15;
pub const MAX_WEIGHT: f64 = 0.27;
pub const MAX_DEVIATION: f64 = 0.06;
pub const MAX_STRESS: f64 = 0.05;
const NODE_LIMIT: u32 = 80_000;
const EPS: f64 = 1e-8;

#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub symbol: String,
    pub qty: i32,
    pub target: i32,
    pub crossing: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Proposal {
    pub changes: Vec<Change>,
    pub holdings: Vec<Holding>,
    pub pct: f64,
    pub stress_pct: f64,
    pub distance: f64,
    pub crossing: f64,
    pub contracts: i64,
    pub blocked: Option<String>,
    /// Only meaningful for the bounded cost search.
    pub limited: bool,
}
impl Proposal {
    pub fn available(&self) -> bool {
        self.blocked.is_none() && !self.changes.is_empty()
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Alternatives {
    pub cost: Option<Proposal>,
    pub buffer: Option<Proposal>,
    pub target: Option<Proposal>,
    pub message: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Cost,
    Buffer,
    Target,
}
impl Alternatives {
    pub fn get(&self, method: Method) -> Option<&Proposal> {
        match method {
            Method::Cost => self.cost.as_ref(),
            Method::Buffer => self.buffer.as_ref(),
            Method::Target => self.target.as_ref(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Asset {
    slot: usize,
    old: i32,
    cap: i32,
    raw: f64,
    unit: f64,
    stress: f64,
    target: f64,
    cost: f64,
}
impl Asset {
    fn new(slot: usize, r: &Row) -> Self {
        let q = r.qty.abs();
        let n = f64::from(q);
        Self {
            slot,
            old: q,
            cap: r.cap,
            raw: r.raw.abs() / n,
            unit: r.factor.abs() / n,
            stress: r.stress / f64::from(r.qty),
            target: r.target,
            cost: r.crossing / n,
        }
    }
    fn baseline(self) -> i32 {
        self.old.min(self.cap)
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    lots: Vec<i32>,
    cost: f64,
    traded: i64,
    factor: f64,
    stress: f64,
    distance: f64,
    worst_weight: f64,
    worst_diff: f64,
}

impl Candidate {
    fn compute(assets: &[Asset], lots: &[i32], goal: f64) -> Self {
        let total: f64 = assets.iter().map(|a| f64::from(lots[a.slot]) * a.raw).sum();
        let mut out = Self {
            lots: lots.to_vec(),
            cost: 0.,
            traded: 0,
            factor: -goal,
            stress: -goal,
            distance: 0.,
            worst_weight: 0.,
            worst_diff: 0.,
        };
        for a in assets {
            let q = lots[a.slot];
            let qty = f64::from(q);
            let d = (q - a.old).abs();
            let weight = qty * a.raw / total;
            let deviation = (weight - a.target).abs();
            out.cost += f64::from(d) * a.cost;
            out.traded += i64::from(d) * 2;
            out.factor += qty * a.unit;
            out.stress += qty * a.stress;
            out.distance += deviation * 0.5;
            out.worst_weight = out.worst_weight.max(weight);
            out.worst_diff = out.worst_diff.max(deviation);
        }
        out
    }
    fn inside(&self, goal: f64, tolerance: f64) -> bool {
        self.factor.abs() / goal * 100. <= tolerance
    }
    fn risk_ok(&self, goal: f64) -> bool {
        self.stress.abs() / goal <= MAX_STRESS
            && self.distance <= MAX_DISTANCE
            && self.worst_weight <= MAX_WEIGHT
            && self.worst_diff <= MAX_DEVIATION
    }
    fn better(&self, b: &Self) -> bool {
        if (self.cost - b.cost).abs() > EPS {
            return self.cost < b.cost;
        }
        self.traded
            .cmp(&b.traded)
            .then(self.factor.abs().total_cmp(&b.factor.abs()))
            .then(self.distance.total_cmp(&b.distance))
            .then(self.lots.cmp(&b.lots))
            .is_lt()
    }
    fn proposal(&self, book: &Book, blocked: Option<String>, limited: bool) -> Proposal {
        let mut holdings = book.holdings();
        let mut changes = vec![];
        for (i, row) in book.rows[1..].iter().enumerate() {
            let target = self.lots[i] * row.qty.signum();
            let qty = target - row.qty;
            holdings[i + 1].qty = target;
            if qty != 0 {
                changes.push(Change {
                    symbol: row.symbol.clone(),
                    qty,
                    target,
                    crossing: row.crossing * f64::from(qty.abs()) / f64::from(row.qty.abs()),
                });
            }
        }
        let sign = -book.index.signum();
        let pct = sign * 100. / book.index.abs();
        Proposal {
            changes,
            holdings,
            pct: self.factor * pct,
            stress_pct: self.stress * pct,
            distance: self.distance,
            crossing: self.cost,
            contracts: self.traded,
            blocked,
            limited,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Suffix {
    low: f64,
    high: f64,
    baseline: f64,
    forced: f64,
    stress_min: f64,
    stress_max: f64,
}
struct Search<'a> {
    assets: &'a [Asset],
    remaining: Vec<Suffix>,
    goal: f64,
    tol: f64,
    low: f64,
    high: f64,
    lots: Vec<i32>,
    best: Option<Candidate>,
    left: u32,
}

impl<'a> Search<'a> {
    // Dearest risk units first. Keeping their quantities unchanged initially
    // leaves the cheapest instruments available for the residual.
    fn new(assets: &'a [Asset], goal: f64, tol: f64, seed: Option<Candidate>) -> Self {
        let mut remaining = vec![Suffix::default(); assets.len() + 1];
        for i in (0..assets.len()).rev() {
            let a = assets[i];
            let q = f64::from(a.baseline());
            let cap = f64::from(a.cap);
            let next = remaining[i + 1];
            remaining[i] = Suffix {
                low: next.low + a.unit,
                high: next.high + a.unit * cap,
                baseline: next.baseline + a.unit * q,
                forced: next.forced + (f64::from(a.old) - q) * a.cost,
                stress_min: next.stress_min + a.stress.min(a.stress * cap),
                stress_max: next.stress_max + a.stress.max(a.stress * cap),
            };
        }
        Self {
            assets,
            remaining,
            goal,
            tol,
            low: goal * (1. - tol / 100.),
            high: goal * (1. + tol / 100.),
            lots: vec![0; assets.len()],
            best: seed,
            left: NODE_LIMIT,
        }
    }
    // Relax integer quantities and all constraints except the factor band and
    // capacities. The resulting fractional cost is a valid lower bound.
    fn cost_floor(&self, i: usize, risk: f64) -> f64 {
        let rem = self.remaining[i];
        let base = risk + rem.baseline;
        let mut need = (self.low - base).max(base - self.high);
        let mut cost = rem.forced;
        for a in self.assets[i..].iter().rev() {
            if need <= EPS {
                break;
            }
            let diff = if base < self.low {
                a.cap - a.baseline()
            } else {
                a.baseline() - 1
            };
            let take = (f64::from(diff) * a.unit).min(need);
            cost += take * a.cost / a.unit;
            need -= take;
        }
        cost
    }
    fn visit(&mut self, i: usize, risk: f64, stress: f64, cost: f64) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        let rem = self.remaining[i];
        if risk + rem.high < self.low - EPS
            || risk + rem.low > self.high + EPS
            || stress + rem.stress_max < self.goal * (1. - MAX_STRESS) - EPS
            || stress + rem.stress_min > self.goal * (1. + MAX_STRESS) + EPS
        {
            return;
        }
        if let Some(b) = &self.best
            && cost + self.cost_floor(i, risk) > b.cost + EPS
        {
            return;
        }
        if i == self.assets.len() {
            let c = Candidate::compute(self.assets, &self.lots, self.goal);
            if c.inside(self.goal, self.tol)
                && c.risk_ok(self.goal)
                && self.best.as_ref().is_none_or(|b| c.better(b))
            {
                self.best = Some(c);
            }
            return;
        }
        let a = self.assets[i];
        let next = self.remaining[i + 1];
        let lo = (((self.low - risk - next.high - EPS) / a.unit).ceil() as i32).max(1);
        let hi = (((self.high - risk - next.low + EPS) / a.unit).floor() as i32).min(a.cap);
        if lo > hi {
            return;
        }
        let anchor = a.old.clamp(lo, hi);
        for d in 0..=(anchor - lo).max(hi - anchor) {
            if self.left == 0 {
                break;
            }
            let change = f64::from((anchor - a.old).abs() + d) * a.cost;
            if self
                .best
                .as_ref()
                .is_some_and(|b| cost + change + next.forced > b.cost + EPS)
            {
                break;
            }
            for (side, q) in [anchor - d, anchor + d].into_iter().enumerate() {
                if q < lo || q > hi || (side == 1 && d == 0) {
                    continue;
                }
                self.lots[a.slot] = q;
                self.visit(
                    i + 1,
                    risk + f64::from(q) * a.unit,
                    stress + f64::from(q) * a.stress,
                    cost + change,
                );
            }
        }
    }
}

/// Entry checks apply to both new books and correction previews.
pub fn quote_blocker(book: &Book, settings: &Settings) -> Option<String> {
    for (i, r) in book.rows.iter().enumerate() {
        let name = &r.class;
        let min_oi = settings.required_oi(&r.symbol);
        if r.oi < min_oi {
            return Some(format!(
                "{name} · OI {} unter dem Minimum von {} je Leg.",
                r.oi, min_oi
            ));
        }
        if r.spread * 100. > settings.max_spread {
            return Some(format!(
                "{name} überschreitet das Spreadlimit von {:.1} %.",
                settings.max_spread
            ));
        }
        if (r.strike / r.spot - 1.).abs() > 0.05 {
            return Some(format!(
                "{name} liegt mehr als 5 % vom Strike entfernt. Bitte neu scannen."
            ));
        }
        if r.cap <= 0 || (i == 0 && r.qty.abs() > r.cap) {
            return Some(format!(
                "{name} · Kapazität von {} Straddles reicht nicht aus.",
                r.cap
            ));
        }
    }
    None
}

/// Use the option vegas returned for the requested shock. This private
/// projection exists only for selecting quantities. It cannot be used to
/// replace live marks. Spreads, OI and beta estimates remain fixed.
pub(crate) fn projected(
    book: &Book,
    settings: &Settings,
    exposures: &[(String, f64)],
    spot_pct: f64,
) -> Option<Alternatives> {
    if book.rows.len() != exposures.len() || !(-30.0..=30.).contains(&spot_pct) {
        return None;
    }
    let mut rows = book.rows.clone();
    for (row, (symbol, factor)) in rows.iter_mut().zip(exposures) {
        let raw = factor / row.beta.level;
        let unit = raw / f64::from(row.qty);
        if *symbol != row.symbol || !unit.is_finite() || unit <= 1e-6 {
            return None;
        }
        row.spot *= 1. + spot_pct / 100.;
        row.factor = *factor;
        row.raw = raw;
        row.stress = raw * row.beta.stress;
    }
    if rows.first()?.factor.abs() <= 0.01 {
        return None;
    }
    let adjusted = Book::total(rows);
    Some(alternatives(&adjusted, settings, None))
}

pub(crate) fn alternatives(book: &Book, settings: &Settings, full: Option<&Book>) -> Alternatives {
    let goal = book.index.abs();
    let mut assets: Vec<_> = book.rows[1..]
        .iter()
        .enumerate()
        .map(|(i, r)| Asset::new(i, r))
        .collect();
    let block = quote_blocker(book, settings);
    let reference = full.map(|b| {
        let lots = book.rows[1..]
            .iter()
            .map(|r| {
                b.rows
                    .iter()
                    .find(|t| t.call.id == r.call.id && t.put.id == r.put.id)
                    .unwrap()
                    .qty
                    .abs()
            })
            .collect::<Vec<_>>();
        Candidate::compute(&assets, &lots, goal)
    });
    let target = reference.as_ref().map(|c| {
        let issue = block
            .clone()
            .or_else(|| {
                (!c.inside(goal, settings.tolerance))
                    .then(|| "Neugewichtung verfehlt das Faktorband.".to_owned())
            })
            .or_else(|| {
                (!c.risk_ok(goal)).then(|| {
                    "Neugewichtung überschreitet Stress- oder Konzentrationsgrenzen.".to_owned()
                })
            });
        c.proposal(book, issue, false)
    });
    if let Some(msg) = block {
        return Alternatives {
            cost: None,
            buffer: None,
            target,
            message: Some(msg),
        };
    }
    let old = assets.iter().map(|a| a.old).collect::<Vec<_>>();
    let current = Candidate::compute(&assets, &old, goal);
    if book.pct.abs() <= settings.tolerance && assets.iter().all(|a| a.old <= a.cap) {
        return Alternatives {
            cost: Some(current.proposal(book, None, false)),
            buffer: None,
            target,
            message: None,
        };
    }
    assets.sort_by(|a, b| {
        (b.cost / b.unit)
            .total_cmp(&(a.cost / a.unit))
            .then(a.slot.cmp(&b.slot))
    });
    let solve = |tolerance: f64, other: Option<Candidate>| {
        let mut seed = reference
            .as_ref()
            .filter(|c| c.inside(goal, tolerance) && c.risk_ok(goal))
            .cloned();
        if let Some(inner) = other
            && seed.as_ref().is_none_or(|s| inner.better(s))
        {
            seed = Some(inner);
        }
        let mut search = Search::new(&assets, goal, tolerance, seed);
        search.visit(0, 0., 0., 0.);
        (search.best, search.left == 0)
    };
    // A second search leaves half of the user-defined band as a buffer
    // against immediate re-entry. Both alternatives use the same outer trigger.
    let (inner, hit_limit) = solve(settings.tolerance * 0.5, None);
    let buffer = inner.as_ref().map(|c| c.proposal(book, None, hit_limit));
    let (outer, limited) = solve(settings.tolerance, inner);
    let cost = outer.map(|c| c.proposal(book, None, limited));
    let message = cost.is_none().then(|| {
        if limited {
            "Suchlimit erreicht. Keine zulässige Korrektur gefunden.".to_owned()
        } else {
            "Keine Korrektur innerhalb von Faktorband, Stress-, Gewichts- und OI-Grenzen."
                .to_owned()
        }
    });
    Alternatives {
        cost,
        buffer,
        target,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn brute_force(assets: &[Asset], goal: f64, tol: f64) -> Option<(f64, i64)> {
        // Enumerate the Cartesian product independently, without using any
        // bound, branch order or feasibility check from the production solver.
        let mut lots = vec![1; assets.len()];
        let mut best: Option<(f64, i64)> = None;
        loop {
            let mut factor = 0.;
            let mut stress = 0.;
            let mut raw = 0.;
            let mut cost = 0.;
            let mut traded = 0;
            for a in assets {
                let n = lots[a.slot];
                let size = f64::from(n);
                factor += size * a.unit;
                stress += size * a.stress;
                raw += size * a.raw;
                cost += f64::from((n - a.old).abs()) * a.cost;
                traded += i64::from((n - a.old).abs()) * 2;
            }
            let mut distance = 0.;
            let mut valid =
                (factor - goal).abs() * 100. <= tol * goal && (stress - goal).abs() <= 0.05 * goal;
            for a in assets {
                let w = f64::from(lots[a.slot]) * a.raw / raw;
                distance += (w - a.target).abs() / 2.;
                valid &= w <= 0.27 && (w - a.target).abs() <= 0.06;
            }
            if valid
                && distance <= 0.15
                && best.is_none_or(|(c, k)| cost < c || (cost == c && traded < k))
            {
                best = Some((cost, traded));
            }
            let mut i = 0;
            while i < assets.len() && lots[assets[i].slot] == assets[i].cap {
                lots[assets[i].slot] = 1;
                i += 1;
            }
            if i == assets.len() {
                break;
            }
            lots[assets[i].slot] += 1;
        }
        best
    }
    #[test]
    fn bounded_search_matches_exhaustive_enumeration() {
        let mut seed = 721_u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) % n
        };
        let mut feasible = 0;
        for _ in 0..180 {
            let mut assets = Vec::new();
            for slot in 0..5 {
                let raw = 10. + next(4) as f64;
                let unit = raw * (0.8 + next(40) as f64 * 0.01);
                assets.push(Asset {
                    slot,
                    old: 1 + next(7) as i32,
                    cap: 3 + next(4) as i32,
                    raw,
                    unit,
                    stress: unit * (0.91 + next(19) as f64 * 0.01),
                    target: 0.2,
                    cost: 1. + next(12) as f64,
                });
            }
            let goal = 90.37 + next(210) as f64;
            let expectation = brute_force(&assets, goal, 1.3);
            assets.sort_by(|a, b| (b.cost / b.unit).total_cmp(&(a.cost / a.unit)));
            let mut search = Search::new(&assets, goal, 1.3, None);
            search.visit(0, 0., 0., 0.);
            let result = search.best.map(|c| (c.cost, c.traded));
            if result.is_some() {
                feasible += 1;
            }
            assert_eq!(expectation, result, "{assets:?}");
            assert!(search.left > 0);
        }
        assert!((25..170).contains(&feasible), "{feasible}");
    }
}
