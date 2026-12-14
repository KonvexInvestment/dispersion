//! Sensitivity of the current selection to tighter liquidity filters.
//! Always use the same scan, strike set, count, SPXW size and exclusions.
use crate::{
    market::Snapshot,
    rebalance::quote_blocker,
    report::{Holding, Report, analyze},
    selection::Settings,
};
use anyhow::Result;

#[derive(Clone, Debug)]
pub struct Variant {
    pub plan: Settings,
    pub names: Vec<String>,
    pub min_oi: u32,
    pub tracking: f64,
    pub training: f64,
    pub error: f64,
    pub stress_pct: f64,
    pub residual: f64,
    pub round_trip: f64,
    pub checks: Vec<String>,
    pub blocker: Option<String>,
    holdings: Vec<Holding>,
}
impl Variant {
    fn new(plan: Settings, r: Report) -> Self {
        let b = &r.book;
        let mut holdings = b.holdings();
        holdings.sort_by_key(|h| h.call);
        let blocker = quote_blocker(b, &plan)
            .or_else(|| (b.pct.abs() > plan.tolerance).then(|| "Vega-Zielband verfehlt".to_owned()))
            .or_else(|| {
                b.rows
                    .iter()
                    .any(|r| r.qty.abs() > r.cap)
                    .then(|| "OI-Limit überschritten".to_owned())
            });
        Self {
            plan,
            names: b.rows[1..].iter().map(|r| r.symbol.clone()).collect(),
            min_oi: b.rows[1..].iter().map(|r| r.oi).min().unwrap(),
            tracking: r.diag.tracking,
            training: r.diag.training,
            error: r.diag.error,
            stress_pct: 100. * b.stress / b.index.abs(),
            residual: b.pct,
            round_trip: 2. * b.crossing,
            checks: r.checks,
            blocker,
            holdings,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Study {
    pub variants: Vec<Variant>,
    pub tried: usize,
    pub rejected: usize,
    pub duplicates: usize,
}

pub fn compare(s: &Snapshot, base: &Settings) -> Result<Study> {
    let baseline = Variant::new(base.clone(), analyze(s, base, None, None)?);
    let mut study = Study {
        variants: vec![baseline],
        tried: 1,
        rejected: 0,
        duplicates: 0,
    };
    let floors = std::iter::once(base.min_oi).chain(
        [500, 1_000, 2_000, 3_000, 5_000, 10_000]
            .into_iter()
            .filter(|v| *v > base.min_oi),
    );
    for oi in floors {
        let caps = std::iter::once(base.max_spread).chain(
            [12., 10., 8., 6., 4., 2.]
                .into_iter()
                .filter(|v| *v < base.max_spread),
        );
        for spread in caps {
            if oi == base.min_oi && spread == base.max_spread {
                continue;
            }
            study.tried += 1;
            if s.pairs[0].spread() * 100. > spread
                || s.pairs[1..]
                    .iter()
                    .filter(|p| p.oi() >= oi && p.spread() * 100. <= spread)
                    .count()
                    < base.count
            {
                study.rejected += 1;
                continue;
            }
            let plan = Settings {
                index_oi: Some(base.required_oi("SPX")),
                min_oi: oi,
                max_spread: spread,
                ..base.clone()
            };
            let Ok(r) = analyze(s, &plan, None, None) else {
                study.rejected += 1;
                continue;
            };
            let v = Variant::new(plan, r);
            if v.blocker.is_some() {
                study.rejected += 1;
            } else if study.variants.iter().any(|b| b.holdings == v.holdings) {
                study.duplicates += 1;
            } else {
                study.variants.push(v);
            }
        }
    }
    // The control window is displayed only. It never ranks the variants.
    study.variants[1..].sort_by(|a, b| {
        a.round_trip
            .total_cmp(&b.round_trip)
            .then(b.min_oi.cmp(&a.min_oi))
            .then(b.training.total_cmp(&a.training))
    });
    Ok(study)
}
