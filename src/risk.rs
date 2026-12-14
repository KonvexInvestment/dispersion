use crate::{
    hedge::Book,
    selection::{Beta, Fit, TRAIN, corr, cov, mean},
};
use anyhow::{Result, ensure};
use chrono::NaiveDate;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Point {
    pub date: NaiveDate,
    pub implied: f64,
    pub realized: f64,
    pub index_iv: f64,
    pub basket_iv: f64,
    pub index_ret: f64,
    pub basket_ret: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct Diagnostics {
    pub history: Vec<Point>,
    pub tracking: f64,
    pub training: f64,
    pub error: f64,
    pub spot_beta: f64,
    pub factor_rmse: f64,
    pub implied: f64,
    pub lower: f64,
    pub current_valid: bool,
    pub common: usize,
    pub comparison: Option<HedgeComparison>,
}
#[derive(Clone, Debug, Serialize)]
pub struct HedgeTest {
    pub rms: f64,
    pub loading: f64,
    pub worst: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct HedgeComparison {
    pub raw: HedgeTest,
    pub relative: HedgeTest,
    pub factor: HedgeTest,
    pub trained_beta: f64,
    pub relative_beta: f64,
    pub from: NaiveDate,
    pub to: NaiveDate,
}
// Conditional on today's constituents, compare three continuous rules.
// No test-period IV value enters slope estimation or relative sizing. All
// rules get the same target weights and index notional, without lot/cap effects.
fn comparison(fit: &Fit<'_>, index_vega: f64) -> Option<HedgeComparison> {
    let idx = &fit.basket[0];
    let x = &idx.iv_diff[TRAIN..];
    let daily = &idx.pair.history;
    let cut = &daily[daily.len() - x.len() - 1];
    let mut trained_beta = 0.;
    let mut relative_beta = 0.;
    let mut y = vec![0.; x.len()];
    for (stock, w) in fit.basket[1..].iter().zip(&fit.weights) {
        let b = Beta::estimate(
            &idx.iv_diff[..TRAIN],
            &stock.iv_diff[..TRAIN],
            &idx.ret[..TRAIN],
            &stock.ret[..TRAIN],
        )?;
        trained_beta += b.level * w;
        // A common proportional IV shock has dIV_i / dIV_SPX = IV_i / IV_SPX.
        // Freeze both levels at the close preceding the first test return.
        let bars = &stock.pair.history;
        let t = bars.binary_search_by_key(&cut.date, |d| d.date).ok()?;
        relative_beta += w * bars[t].iv / cut.iv;
        for (total, dy) in y.iter_mut().zip(&stock.iv_diff[TRAIN..]) {
            *total += w * dy;
        }
    }
    if trained_beta < 0.15 || cov(x, x) < 1e-8 {
        return None;
    }
    let evaluate = |scale: f64| {
        let p: Vec<_> = x
            .iter()
            .zip(&y)
            .map(|(i, s)| index_vega * (i - s * scale))
            .collect();
        HedgeTest {
            rms: (p.iter().map(|v| v * v).sum::<f64>() / p.len() as f64).sqrt(),
            loading: cov(x, &p) / cov(x, x),
            worst: p.into_iter().fold(f64::INFINITY, f64::min),
        }
    };
    Some(HedgeComparison {
        raw: evaluate(1.),
        relative: evaluate(1. / relative_beta),
        factor: evaluate(1. / trained_beta),
        trained_beta,
        relative_beta,
        from: daily[daily.len() - x.len()].date,
        to: daily.last()?.date,
    })
}

fn implied(index: f64, exposures: &[f64]) -> Option<f64> {
    let own = exposures.iter().map(|x| x * x).sum::<f64>();
    let offdiag = exposures.iter().sum::<f64>().powi(2) - own;
    (offdiag > 1e-14).then(|| (index * index - own) / offdiag)
}
pub fn diagnostics(fit: &Fit<'_>, book: &Book) -> Result<Diagnostics> {
    let idx = &fit.basket[0];
    let stocks = &fit.basket[1..];
    let w: Vec<_> = stocks
        .iter()
        .map(|s| {
            book.rows
                .iter()
                .find(|r| r.symbol == s.pair.symbol)
                .unwrap()
                .weight
        })
        .collect();
    let mut track = vec![0.; idx.ret.len()];
    let mut factor = vec![0.; idx.ret.len()];
    for (j, a) in fit.basket.iter().enumerate() {
        let row = book
            .rows
            .iter()
            .find(|r| r.symbol == a.pair.symbol)
            .unwrap();
        for t in 0..track.len() {
            if j > 0 {
                track[t] += w[j - 1] * a.ret[t];
            }
            factor[t] += row.raw * a.iv_diff[t];
        }
    }
    let test = &idx.ret[TRAIN..];
    let proxy = &track[TRAIN..];
    let diff: Vec<_> = test.iter().zip(proxy).map(|(i, j)| i - j).collect();
    let tracking =
        corr(test, proxy).ok_or_else(|| anyhow::anyhow!("Keine Varianz im Kontrollfenster"))?;
    let training = corr(&idx.ret[..TRAIN], &track[..TRAIN])
        .ok_or_else(|| anyhow::anyhow!("Keine Varianz im Trainingsfenster"))?;
    let error = (cov(&diff, &diff) * 252.).sqrt();
    let spot_beta = cov(test, proxy) / cov(test, test);
    let factor_rmse = mean(&factor.iter().map(|x| x * x).collect::<Vec<_>>()).sqrt();
    let vols: Vec<_> = book.rows[1..].iter().map(|r| r.weight * r.iv).collect();
    let current = implied(book.rows[0].iv, &vols)
        .ok_or_else(|| anyhow::anyhow!("Kein Korrelationsnenner"))?;
    let lower = -1. / (stocks.len() - 1) as f64;
    let mut common = vec![];
    for bar in &idx.pair.history {
        let members: Option<Vec<_>> = stocks
            .iter()
            .map(|s| {
                let h = &s.pair.history;
                h.binary_search_by_key(&bar.date, |d| d.date)
                    .ok()
                    .map(|j| &h[j])
            })
            .collect();
        if let Some(members) = members {
            common.push((bar, members));
        }
    }
    let mut history = vec![];
    let mut returns = vec![vec![]; stocks.len()];
    let mut port = vec![];
    let mut series = 0.;
    let start = common.len().saturating_sub(127).max(21);
    for t in 1..common.len() {
        let (index, day) = &common[t];
        let mut r = 0.;
        let mut vols = vec![];
        for j in 0..stocks.len() {
            let change = (day[j].close / common[t - 1].1[j].close).ln();
            r += w[j] * change;
            returns[j].push(change);
            vols.push(w[j] * day[j].iv);
        }
        port.push(r);
        if t < start {
            continue;
        }
        series += r;
        let window = &port[t - 21..t];
        let rv: Vec<_> = returns
            .iter()
            .zip(&w)
            .map(|(x, a)| {
                let part = &x[t - 21..t];
                a * cov(part, part).sqrt()
            })
            .collect();
        // SPX IV against a partial basket is a diagnostic proxy. The trailing
        // realised correlation uses the basket's own covariance identity.
        if let (Some(i), Some(realized)) = (
            implied(index.iv, &vols),
            implied(cov(window, window).sqrt(), &rv),
        ) {
            history.push(Point {
                date: index.date,
                implied: i,
                realized,
                index_iv: index.iv,
                basket_iv: vols.iter().sum(),
                index_ret: index.close / common[start - 1].0.close - 1.,
                basket_ret: series.exp() - 1.,
            });
        }
    }
    ensure!(!history.is_empty(), "Keine vergleichbare Historie");
    Ok(Diagnostics {
        history,
        tracking,
        training,
        error,
        spot_beta,
        factor_rmse,
        implied: current,
        lower,
        current_valid: (lower..=1.).contains(&current),
        common: common.len(),
        comparison: comparison(fit, book.index),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_equicorrelation_and_inconsistent_proxy() {
        // Identical 20% vol stocks with 50% weights and rho 0.5.
        let z = implied(0.03f64.sqrt(), &[0.10, 0.10]).unwrap();
        assert!((z - 0.5).abs() < 1e-12);
        assert!(implied(0.50, &[0.10, 0.10]).unwrap() > 1.);
        assert!(implied(0.2, &[0.2, 0.]).is_none());
    }
}
