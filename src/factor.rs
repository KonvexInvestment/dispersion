//! Factor diagnostic: IV betas of each basket name against SPX IV, estimated
//! on days cleaned by [`crate::quality`], and a block-bootstrap band for the
//! beta-weighted vega residual. It is a diagnostic only: quantities come from
//! raw vegas, and a missing beta blocks nothing.
use crate::quality::{Basis, Quality};
use chrono::NaiveDate;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Daily IV changes are bounded to ±6 vol points before the fit.
pub const CLIP: f64 = 6.;
/// Shrinkage toward 1: level = 0.9·β + 0.1.
pub const SHRINK: f64 = 0.9;
pub const MIN_DAYS: usize = 20;
pub const BLOCK: usize = 5;
pub const DRAWS: usize = 1000;
pub const SEED: u64 = 0x5EED_2026_1215;

#[derive(Clone, Debug, Serialize)]
pub struct Estimate {
    /// Unshrunk OLS slope of stock IV changes on SPX IV changes.
    pub beta: f64,
    pub se: f64,
    /// Shrunk level 0.9·β + 0.1 and its standard error 0.9·SE.
    pub level: f64,
    pub level_se: f64,
    pub n: usize,
    pub fit: f64,
}

fn mean(a: &[f64]) -> f64 {
    a.iter().sum::<f64>() / a.len() as f64
}

fn cov(a: &[f64], b: &[f64]) -> f64 {
    let (x, y) = (mean(a), mean(b));
    a.iter().zip(b).map(|(l, r)| (l - x) * (r - y)).sum::<f64>() / (a.len() - 1) as f64
}

/// OLS with clipped changes (vol points), its standard error and the shrunk
/// level.
pub fn ols(x: &[f64], y: &[f64]) -> Option<Estimate> {
    let clip = |v: &[f64]| v.iter().map(|z| z.clamp(-CLIP, CLIP)).collect::<Vec<_>>();
    let (a, b) = (clip(x), clip(y));
    let n = a.len();
    if n < MIN_DAYS || n != b.len() {
        return None;
    }
    let (vx, vy) = (cov(&a, &a), cov(&b, &b));
    if vx < 0.005 {
        return None;
    }
    let beta = cov(&a, &b) / vx;
    let se = ((vy / vx - beta * beta).max(0.) / (n - 2) as f64).sqrt();
    Some(Estimate {
        beta,
        se,
        level: SHRINK * beta + (1. - SHRINK),
        level_se: SHRINK * se,
        n,
        fit: if vy > 1e-14 { (cov(&a, &b) / (vx * vy).sqrt()).clamp(-1., 1.) } else { 0. },
    })
}

/// IV changes in vol points over consecutive grid dates: (grid position of
/// the later day, SPX change, stock change). A change exists only when both
/// series have both days and neither day is dropped; gaps are not bridged.
pub fn changes(
    grid: &[NaiveDate],
    index: &BTreeMap<NaiveDate, f64>,
    stock: &BTreeMap<NaiveDate, f64>,
    drop: &BTreeSet<NaiveDate>,
) -> Vec<(usize, f64, f64)> {
    (1..grid.len())
        .filter_map(|i| {
            let (a, b) = (grid[i - 1], grid[i]);
            if drop.contains(&a) || drop.contains(&b) {
                return None;
            }
            let x = index.get(&b)? - index.get(&a)?;
            let y = stock.get(&b)? - stock.get(&a)?;
            Some((i, 100. * x, 100. * y))
        })
        .collect()
}

/// A basket name for the diagnostic: symbol, raw vega and IB daily IVs.
pub type Name<'a> = (String, f64, &'a [(NaiveDate, f64)]);

#[derive(Clone, Debug, Serialize)]
pub struct Line {
    pub symbol: String,
    /// Raw vega of the position, USD per vol point.
    pub raw: f64,
    pub basis: Basis,
    /// Days dropped from this name or SPX inside the window.
    pub dropped: usize,
    pub clean: Option<Estimate>,
    /// Same estimator on all days, for the sensitivity to the cleaning.
    pub all: Option<Estimate>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Diagnostic {
    pub lines: Vec<Line>,
    /// Σ raw·level over the basket plus the index vega (β = 1), USD per SPX
    /// vol point; names without a beta count with level 1.
    pub residual: f64,
    pub residual_all: f64,
    pub index_vega: f64,
    /// 5 % and 95 % quantiles of the bootstrap residual.
    pub band: Option<(f64, f64)>,
    pub draws: usize,
    pub first: Option<NaiveDate>,
    pub last: Option<NaiveDate>,
}

impl Diagnostic {
    pub fn pct(&self, v: f64) -> f64 {
        100. * v / self.index_vega.abs()
    }
}

/// SplitMix64: small, fixed-seed generator for reproducible draws.
struct Mix(u64);
impl Mix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let h = q * (v.len() - 1) as f64;
    let (lo, hi) = (h.floor() as usize, h.ceil() as usize);
    v[lo] + (h - lo as f64) * (v[hi] - v[lo])
}

/// Betas for the basket on the grid, cleaned by `quality`, and a joint
/// block bootstrap: blocks of five consecutive grid positions are drawn once
/// per replication and shared by all names.
pub fn diagnose(
    grid: &[NaiveDate],
    index_ivs: &[(NaiveDate, f64)],
    index_vega: f64,
    basket: &[Name<'_>],
    quality: &Quality,
) -> Diagnostic {
    let index: BTreeMap<_, _> = index_ivs.iter().copied().collect();
    let (index_drop, _) = quality.excluded("SPX");
    let none = BTreeSet::new();
    let mut lines = vec![];
    let mut series = vec![];
    for (symbol, raw, ivs) in basket {
        let stock: BTreeMap<_, _> = ivs.iter().copied().collect();
        let (own, basis) = quality.excluded(symbol);
        let drop: BTreeSet<_> = own.union(&index_drop).copied().collect();
        let dropped = grid.iter().filter(|d| drop.contains(d)).count();
        let clean = changes(grid, &index, &stock, &drop);
        let all = changes(grid, &index, &stock, &none);
        let fit = |c: &[(usize, f64, f64)]| {
            let (x, y): (Vec<f64>, Vec<f64>) = c.iter().map(|z| (z.1, z.2)).unzip();
            ols(&x, &y)
        };
        lines.push(Line {
            symbol: symbol.clone(),
            raw: *raw,
            basis,
            dropped,
            clean: fit(&clean),
            all: fit(&all),
        });
        series.push(clean);
    }
    let level = |e: &Option<Estimate>| e.as_ref().map_or(1., |e| e.level);
    let residual = index_vega + lines.iter().map(|l| l.raw * level(&l.clean)).sum::<f64>();
    let residual_all = index_vega + lines.iter().map(|l| l.raw * level(&l.all)).sum::<f64>();

    // Bootstrap over grid positions 1..len (positions of change end days).
    let positions = grid.len().saturating_sub(1);
    let mut band = None;
    let mut draws = 0;
    if positions >= BLOCK * 4 {
        let mut rng = Mix(SEED);
        let starts = positions - BLOCK + 1;
        let blocks = positions.div_ceil(BLOCK);
        let mut values = Vec::with_capacity(DRAWS);
        let at: Vec<BTreeMap<usize, (f64, f64)>> = series
            .iter()
            .map(|s| s.iter().map(|&(i, x, y)| (i, (x, y))).collect())
            .collect();
        for _ in 0..DRAWS {
            let picks: Vec<usize> = (0..blocks)
                .flat_map(|_| {
                    let s = 1 + rng.below(starts);
                    s..s + BLOCK
                })
                .collect();
            let mut total = index_vega;
            for (line, obs) in lines.iter().zip(&at) {
                let (x, y): (Vec<f64>, Vec<f64>) =
                    picks.iter().filter_map(|p| obs.get(p).copied()).unzip();
                total += line.raw * ols(&x, &y).map_or(1., |e| e.level);
            }
            values.push(total);
        }
        draws = values.len();
        band = Some((quantile(&mut values, 0.05), quantile(&mut values, 0.95)));
    }
    Diagnostic {
        lines,
        residual,
        residual_all,
        index_vega,
        band,
        draws,
        first: grid.first().copied(),
        last: grid.last().copied(),
    }
}
