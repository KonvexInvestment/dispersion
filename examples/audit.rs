//! Independent arithmetic check on a saved IB capture. No TWS requests.
//! Uses the stored holdings (when present) and raw fields rather than the
//! helper functions that build a dashboard row, fit a regression or sum a book.
use anyhow::{Context, Result, ensure};
use dispersion::{
    market::{Pair, Snapshot},
    report::{Holding, Report, analyze},
    selection::Settings,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct File {
    #[serde(flatten)]
    snapshot: Snapshot,
    model: Option<Plan>,
}
#[derive(Deserialize)]
struct Plan {
    plan: Settings,
    scan: i64,
    fixed: i64,
    holdings: Vec<Holding>,
    marks: Option<Vec<Pair>>,
}

fn check(name: &str, a: f64, b: f64) -> Result<()> {
    ensure!(
        a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-8 * a.abs().max(1.),
        "{name}: Kontrollrechnung {a:.12} · App {b:.12}"
    );
    Ok(())
}

// Online update of centered sums (Welford), independent of the two-pass fit.
fn covariance(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    let (mut x, mut y, mut cross) = (0., 0., 0.);
    for (i, (&u, &v)) in a.iter().zip(b).enumerate() {
        let n = (i + 1) as f64;
        let dx = u - x;
        x += dx / n;
        y += (v - y) / n;
        cross += dx * (v - y);
    }
    cross / (a.len() - 1) as f64
}

struct Series {
    iv: f64,
    moves: Vec<f64>,
    returns: Vec<f64>,
}
impl Series {
    fn new(index: &Pair, asset: &Pair) -> Result<Self> {
        let start = index
            .history
            .len()
            .checked_sub(121)
            .context("121 Kurstage fehlen")?;
        let bars = index.history[start..]
            .iter()
            .map(|d| {
                asset
                    .history
                    .iter()
                    .find(|t| t.date == d.date)
                    .context("Fehlender Kurstag")
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            iv: bars[120].iv,
            moves: bars
                .windows(2)
                .map(|p| p[1].iv * 100. - p[0].iv * 100.)
                .collect(),
            returns: bars
                .windows(2)
                .map(|p| p[1].close.ln() - p[0].close.ln())
                .collect(),
        })
    }
    fn beta(&self, x: &Self) -> (f64, f64) {
        let limit = |v: &Self| v.moves.iter().map(|z| z.clamp(-6., 6.)).collect::<Vec<_>>();
        let clipped_x = limit(x);
        let b = covariance(&clipped_x, &limit(self)) / covariance(&clipped_x, &clipped_x);
        let mut xy = 0.;
        let mut xx = 0.;
        for (&u, &v) in x.moves.iter().zip(&self.moves) {
            if u > 0. {
                xy += u * v;
                xx += u * u;
            }
        }
        (b + (1. - b) / 10., xy / xx)
    }
}

struct Member {
    series: Series,
    dollars: f64,
    strike_iv: f64,
    weight: f64,
}

fn audit(snap: &Snapshot, saved: Option<&Plan>, settings: &Settings) -> Result<()> {
    let report = analyze(
        snap,
        settings,
        saved.and_then(|m| m.marks.as_deref()),
        saved.map(|m| m.holdings.as_slice()),
    )?;
    let actual = report.book.holdings();
    let holdings = saved.map_or(actual.as_slice(), |m| m.holdings.as_slice());
    let input = saved
        .and_then(|m| m.marks.as_deref())
        .unwrap_or(&snap.pairs);
    if let Some(m) = saved {
        ensure!(
            m.scan == snap.captured
                && m.fixed
                    == if m.marks.is_some() {
                        report.latest
                    } else {
                        m.scan
                    },
            "Modell und Aufnahme sind nicht zeitgleich"
        );
    }
    let index = &snap.pairs[0];
    let x = Series::new(index, index)?;
    let mut stocks = vec![];
    let mut ids = std::collections::BTreeSet::new();
    let mut idx = None;
    let (mut raw, mut factor, mut stress, mut theta, mut gamma, mut delta) =
        (0., 0., 0., 0., 0., 0.);
    let (mut entry, mut unwind) = (0., 0.);
    for h in holdings {
        ensure!(ids.insert(h.call) && ids.insert(h.put), "Doppelte ConID");
        let p = input
            .iter()
            .find(|p| p.call.id == h.call && p.put.id == h.put)
            .context("Paar fehlt")?;
        let row = report
            .book
            .rows
            .iter()
            .find(|r| r.call.id == h.call && r.put.id == h.put)
            .context("Zuordnung falsch")?;
        let is_index = p.symbol == "SPX";
        let sign = if is_index ^ settings.reverse { -1 } else { 1 };
        ensure!(
            row.qty == h.qty
                && row.symbol == p.symbol
                && h.qty.signum() == sign
                && (!is_index || h.qty.abs() == settings.lots),
            "Fehlerhafte Position {}",
            p.symbol
        );
        let n = 100. * h.qty as f64;
        let movement = (p.call.spot + p.put.spot) / 200.;
        let mut vega = 0.;
        for leg in [&p.call, &p.put] {
            vega += leg.vega * n;
            delta += n * leg.delta * movement;
            gamma += n * leg.gamma * movement * movement / 2.;
            theta += n * leg.theta;
            entry += n * if n > 0. { leg.ask } else { leg.bid };
            unwind += n * if n > 0. { leg.bid } else { leg.ask };
        }
        let history = snap
            .pairs
            .iter()
            .find(|q| q.symbol == p.symbol)
            .context("Historie fehlt")?;
        let series = Series::new(index, history)?;
        let (base, up) = series.beta(&x);
        check("IV-Beta", base, row.beta.level)?;
        check("Stress-Beta", up, row.beta.stress)?;
        check("Vega je Position", vega, row.raw)?;
        raw += vega;
        factor += vega * base;
        stress += vega * up;
        let iv = (p.call.iv + p.put.iv) * 0.5;
        if is_index {
            idx = Some((vega, iv));
        } else {
            stocks.push(Member {
                series,
                dollars: vega.abs(),
                strike_iv: iv,
                weight: row.weight,
            });
        }
    }
    let (index_raw, index_iv) = idx.context("Index fehlt")?;
    let b = &report.book;
    check("Index-Vega", index_raw, b.index)?;
    check("Roh-Vega", raw, b.raw)?;
    check("Faktor-Vega", factor, b.residual)?;
    check("Faktor-Vega in %", 100. * factor / index_raw.abs(), b.pct)?;
    check("Stress-Vega", stress, b.stress)?;
    check("Theta", theta, b.theta)?;
    check("Gamma bei +1 %", gamma, b.gamma1)?;
    check("Delta bei +1 %", delta, b.delta1)?;
    check("Netto-Mid", (entry + unwind) / 2., b.premium)?;
    check(
        "Spreads für Hin- und Rückweg",
        entry - unwind,
        2. * b.crossing,
    )?;
    verify_series(&mut stocks, &x, index_iv, &report)?;
    println!(
        "{} Serien · {:+.5} USD Faktor-Vega · {:+.3} % · {:.3} % Tracking Error · {:.0} USD Einstieg · {:.0} USD Spreads · OK",
        ids.len(),
        factor,
        b.pct,
        100. * report.diag.error,
        entry,
        entry - unwind
    );
    Ok(())
}

fn verify_series(stocks: &mut [Member], x: &Series, index_iv: f64, r: &Report) -> Result<()> {
    let total = stocks.iter().map(|s| s.dollars).sum::<f64>();
    let mut basket = [0.; 20];
    for s in stocks.iter_mut() {
        let w = s.dollars / total;
        check("Gewicht", w, s.weight)?;
        s.weight = w;
        for (sum, ret) in basket.iter_mut().zip(&s.series.returns[100..]) {
            *sum += w * ret;
        }
    }
    let spx = &x.returns[100..];
    let d: Vec<_> = spx.iter().zip(basket).map(|(i, b)| b - i).collect();
    let corr =
        covariance(spx, &basket) / (covariance(spx, spx) * covariance(&basket, &basket)).sqrt();
    check("Indexabbildung", corr, r.diag.tracking)?;
    check(
        "Tracking Error",
        (252. * covariance(&d, &d)).sqrt(),
        r.diag.error,
    )?;
    // Directly sum all distinct pairs of stock returns and IV products.
    let mut implied = [index_iv.powi(2), x.iv.powi(2)];
    let mut sum = [0.; 2];
    let (mut realized, mut denom) = (0., 0.);
    for (i, a) in stocks.iter().enumerate() {
        let vols = [a.strike_iv, a.series.iv];
        for k in 0..2 {
            implied[k] -= (a.weight * vols[k]).powi(2);
        }
        for b in &stocks[..i] {
            let pair_weight = 2. * a.weight * b.weight;
            sum[0] += pair_weight * a.strike_iv * b.strike_iv;
            sum[1] += pair_weight * a.series.iv * b.series.iv;
            let u = &a.series.returns[99..];
            let v = &b.series.returns[99..];
            realized += pair_weight * covariance(u, v);
            denom += pair_weight * (covariance(u, u) * covariance(v, v)).sqrt();
        }
    }
    let last = r.diag.history.last().context("Kein Korrelationsverlauf")?;
    check(
        "Korrelation zum Verfall",
        implied[0] / sum[0],
        r.diag.implied,
    )?;
    check("30-Tage-Korrelation", implied[1] / sum[1], last.implied)?;
    check("Realisierte Korrelation", realized / denom, last.realized)
}

fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "local/latest.json".into());
    let saved: File = serde_json::from_slice(&std::fs::read(path)?)?;
    let s = &saved.snapshot;
    s.validate()?;
    if let Some(m) = &saved.model {
        print!("Gespeicherte Positionen · ");
        audit(s, Some(m), &m.plan)?;
    }
    for count in [10, 15] {
        let setting = Settings {
            count,
            ..Settings::default()
        };
        if count == 15 && dispersion::selection::select(s, &setting).is_err() {
            println!("15 Aktien · keine Vergleichsrechnung möglich");
            continue;
        }
        for reverse in [false, true] {
            print!(
                "{count} Aktien {} · ",
                if reverse { "short" } else { "long" }
            );
            audit(
                s,
                None,
                &Settings {
                    reverse,
                    ..setting.clone()
                },
            )?;
        }
    }
    Ok(())
}
