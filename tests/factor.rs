//! IV-beta estimator against known betas, shrinkage, cleaning without
//! bridging and the bootstrap band.
use chrono::NaiveDate;
use dispersion::factor::{self, SHRINK};
use dispersion::quality::Quality;
use std::collections::{BTreeMap, BTreeSet};

/// SplitMix64 with Box-Muller normals, so the test needs no extra crate.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        let (u, v) = (self.next().max(1e-300), self.next());
        (-2. * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

const BETAS: [f64; 7] = [0.4, 0.6, 0.8, 1.0, 1.2, 1.4, 1.6];

/// Changes well inside the ±6-point clip (about 5.8 standard deviations for
/// β = 1.6): x ~ N(0, 0.6²), noise N(0, 0.4²).
fn sample(rng: &mut Rng, beta: f64, n: usize) -> (Vec<f64>, Vec<f64>) {
    (0..n)
        .map(|_| {
            let x = 0.6 * rng.normal();
            (x, beta * x + 0.4 * rng.normal())
        })
        .unzip()
}

#[test]
fn ols_covers_known_betas_and_is_unbiased() {
    let mut rng = Rng(7);
    let runs = 200;
    let mut inside = 0;
    let mut sum = [0.; BETAS.len()];
    for _ in 0..runs {
        for (k, &beta) in BETAS.iter().enumerate() {
            let (x, y) = sample(&mut rng, beta, 120);
            assert!(x.iter().chain(&y).all(|v| v.abs() < factor::CLIP));
            let e = factor::ols(&x, &y).unwrap();
            inside += usize::from((e.beta - beta).abs() <= 2. * e.se);
            sum[k] += e.beta;
        }
    }
    let trials = (runs * BETAS.len()) as f64;
    let rate = inside as f64 / trials;
    // Binomial 99.9 % range around the normal 2-SE coverage of 95.45 %.
    let p: f64 = 0.9545;
    let half = 3.29 * (p * (1. - p) / trials).sqrt();
    assert!(
        (p - half..=p + half).contains(&rate),
        "Abdeckung {rate:.4} außerhalb [{:.4}, {:.4}]",
        p - half,
        p + half
    );
    for (k, &beta) in BETAS.iter().enumerate() {
        let bias = sum[k] / runs as f64 - beta;
        assert!(bias.abs() <= 0.02, "β {beta}: Verzerrung {bias:+.4}");
    }
}

#[test]
fn shrinkage_is_exact() {
    let mut rng = Rng(11);
    let (x, y) = sample(&mut rng, 1.3, 120);
    let e = factor::ols(&x, &y).unwrap();
    assert_eq!(e.level, SHRINK * e.beta + (1. - SHRINK));
    assert_eq!(e.level_se, SHRINK * e.se);
}

#[test]
fn clipping_bounds_event_days() {
    let mut rng = Rng(13);
    let (x, mut y) = sample(&mut rng, 1.0, 120);
    let clean = factor::ols(&x, &y).unwrap().beta;
    y[5] = 40.;
    let mut capped = y.clone();
    capped[5] = factor::CLIP;
    assert_eq!(
        factor::ols(&x, &y).unwrap().beta,
        factor::ols(&x, &capped).unwrap().beta
    );
    assert!((factor::ols(&x, &y).unwrap().beta - clean).abs() < 0.2);
}

fn day(i: usize) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + chrono::Days::new(i as u64)
}

#[test]
fn a_dropped_day_removes_both_adjacent_changes_without_bridging() {
    let grid: Vec<_> = (0..6).map(day).collect();
    let index: BTreeMap<_, _> = grid.iter().map(|d| (*d, 0.20)).collect();
    let mut stock: BTreeMap<_, _> = grid.iter().map(|d| (*d, 0.30)).collect();
    stock.remove(&day(4));
    let drop = BTreeSet::from([day(2)]);
    let c = factor::changes(&grid, &index, &stock, &drop);
    // Changes end at positions 1..=5: 2 and 3 touch the dropped day 2,
    // 4 and 5 touch the missing day 4. Only 1 remains.
    assert_eq!(c.iter().map(|z| z.0).collect::<Vec<_>>(), vec![1]);
}

#[test]
fn bootstrap_band_holds_the_true_residual_and_is_reproducible() {
    let mut rng = Rng(17);
    let n = 121;
    let grid: Vec<_> = (0..n).map(day).collect();
    let mut level = 0.20;
    let mut index = vec![];
    let mut moves = vec![];
    for d in &grid {
        let x = rng.normal();
        moves.push(x);
        level += x / 100.;
        index.push((*d, level));
    }
    let names: Vec<(String, f64, f64)> = vec![
        ("A".into(), 1200., 0.5),
        ("B".into(), 900., 0.9),
        ("C".into(), 600., 1.4),
    ];
    let series: Vec<Vec<(NaiveDate, f64)>> = names
        .iter()
        .map(|(_, _, beta)| {
            let mut v = 0.30;
            grid.iter()
                .zip(&moves)
                .map(|(d, x)| {
                    v += (beta * x + 0.5 * rng.normal()) / 100.;
                    (*d, v)
                })
                .collect()
        })
        .collect();
    let basket: Vec<factor::Name<'_>> = names
        .iter()
        .zip(&series)
        .map(|((s, raw, _), v)| (s.clone(), *raw, v.as_slice()))
        .collect();
    let index_vega = -2700.;
    let truth = index_vega
        + names
            .iter()
            .map(|(_, raw, b)| raw * (SHRINK * b + 1. - SHRINK))
            .sum::<f64>();
    let q = Quality::default();
    let a = factor::diagnose(&grid, &index, index_vega, &basket, &q);
    let b = factor::diagnose(&grid, &index, index_vega, &basket, &q);
    let (lo, hi) = a.band.unwrap();
    assert_eq!(a.band, b.band);
    assert_eq!(a.draws, factor::DRAWS);
    assert!(lo < a.residual && a.residual < hi);
    assert!(lo < truth && truth < hi, "{lo:.0} < {truth:.0} < {hi:.0}");
}
