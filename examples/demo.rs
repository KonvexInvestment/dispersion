//! Synthetic demo state for screenshots and trials without IB.
//!
//! Fictional names, prices from the own option model (Black-76 on the
//! forward with a smile), daily closes and IVs from a factor model, Cboe-like
//! references set from the result. Every figure in the app then comes from the
//! real pipeline on these inputs. The state carries the demo mark: the app
//! opens it offline only and shows "Demo".
//!
//!   DISPERSION_HOME=/pfad cargo run --release --example demo
//!
//! Writes `local/latest.json`, `local/weights.json` and `local/earnings.csv`
//! below DISPERSION_HOME (or the working directory) and refuses to overwrite a
//! `latest.json` that is not a demo.
use anyhow::{Result, ensure};
use chrono::{Datelike, Days, NaiveDate, Utc, Weekday};
use chrono_tz::America::New_York;
use dispersion::{
    capture::{Capture, Chain, HedgeQuote, Reference, StrikeRow, WINGS},
    correlation::Correlation,
    ib::{RATE, ScanInput, joined, trading_strike},
    inputs::{Earnings, Weight, Weights},
    market::{Issue, Leg, Pair, Session, Snapshot, default_expiry},
    selection::Settings,
    vol::{self, Curve},
};
use std::path::Path;

/// Fixed seed: the same demo on every run, apart from dates.
const SEED: u64 = 0xD15_9E25;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn uniform(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.uniform()
    }
    fn normal(&mut self) -> f64 {
        let (u, v) = (self.uniform().max(1e-12), self.uniform());
        (-2. * u.ln()).sqrt() * (2. * std::f64::consts::PI * v).cos()
    }
}

/// Fictional names with sector, price level and implied vol.
const NAMES: [(&str, &str); 50] = [
    ("ALDER", "Technology"), ("BIRCH", "Technology"), ("CEDRO", "Communication"),
    ("DUNEX", "Consumer"), ("EMBRA", "Technology"), ("FJORD", "Health Care"),
    ("GLADE", "Financials"), ("HAVNO", "Technology"), ("IVORA", "Consumer"),
    ("JUNKO", "Communication"), ("KELPA", "Health Care"), ("LUMEN", "Financials"),
    ("MOSSA", "Industrials"), ("NORDA", "Energy"), ("OKAPI", "Health Care"),
    ("PINEO", "Consumer"), ("QUILL", "Financials"), ("RIDGE", "Industrials"),
    ("SORRL", "Technology"), ("TUNDR", "Energy"), ("UMBRA", "Utilities"),
    ("VALEO", "Health Care"), ("WILLO", "Consumer"), ("XYLEM", "Industrials"),
    ("YARRO", "Materials"), ("ZEPHR", "Technology"), ("ASPEN", "Financials"),
    ("BRAMB", "Consumer"), ("CORAL", "Health Care"), ("DELTO", "Industrials"),
    ("ESKER", "Energy"), ("FERNO", "Materials"), ("GROVE", "Real Estate"),
    ("HEATH", "Financials"), ("ISLET", "Technology"), ("JASPR", "Communication"),
    ("KNOLL", "Industrials"), ("LARCH", "Consumer"), ("MAPLO", "Health Care"),
    ("NETTL", "Technology"), ("OASIS", "Utilities"), ("POPLR", "Financials"),
    ("QUART", "Materials"), ("ROWAN", "Industrials"), ("SPRUC", "Consumer"),
    ("THYME", "Health Care"), ("UPLND", "Energy"), ("VERDA", "Real Estate"),
    ("WALDO", "Financials"), ("YUCCA", "Technology"),
];

fn step(spot: f64, index: bool) -> f64 {
    match () {
        _ if index => 5.,
        _ if spot < 50. => 1.,
        _ if spot < 150. => 2.5,
        _ if spot < 500. => 5.,
        _ => 10.,
    }
}

fn tick(price: f64, index: bool) -> f64 {
    if index {
        if price < 3. { 0.05 } else { 0.10 }
    } else if price < 3. {
        0.01
    } else {
        0.05
    }
}

fn round_to(x: f64, t: f64) -> f64 {
    (x / t).round() * t
}

struct Name {
    symbol: String,
    sector: String,
    weight: f64,
    spot: f64,
    carry: f64,
    atm: f64,
    skew: f64,
    beta: f64,
    idio: f64,
    iv_beta: f64,
    spread: f64,
    oi: f64,
}

fn main() -> Result<()> {
    if let Some(home) = std::env::var_os("DISPERSION_HOME") {
        std::env::set_current_dir(home)?;
    }
    let dir = Path::new("local");
    std::fs::create_dir_all(dir)?;
    if let Ok(bytes) = std::fs::read(dir.join("latest.json")) {
        let old: serde_json::Value = serde_json::from_slice(&bytes)?;
        ensure!(
            old["demo"] == true,
            "local/latest.json ist kein Demostand und bleibt unverändert. Bitte einen eigenen DISPERSION_HOME verwenden."
        );
    }
    let mut rng = Rng(SEED);
    let captured = Utc::now().timestamp() - 90;
    let day = chrono::DateTime::from_timestamp(captured, 0)
        .unwrap()
        .with_timezone(&New_York)
        .date_naive();
    let expiry = default_expiry(day);
    let years = vol::years_to_expiry(chrono::DateTime::from_timestamp(captured, 0).unwrap(), expiry);

    // Index weights: 50 names of the demo plus 420 small ones for a complete file.
    let mut raw: Vec<f64> = (0..470).map(|i| 6.5 * (-(i as f64) / 9.).exp() + 0.12).collect();
    let total: f64 = raw.iter().sum();
    for w in &mut raw {
        *w *= 99.6 / total;
    }
    let mut rows: Vec<Weight> = raw
        .iter()
        .enumerate()
        .map(|(i, &pct)| Weight {
            symbol: if i < 50 { NAMES[i].0.to_string() } else { format!("DM{:03}", i) },
            pct,
        })
        .collect();
    rows.sort_by(|a, b| b.pct.total_cmp(&a.pct));
    let weights = Weights {
        as_of: day - Days::new(3),
        source: "Demo: synthetische Gewichte".into(),
        rows,
    };
    weights.validate()?;

    // Earnings: clear for most names, two reports and one unknown date before expiry.
    let mut csv = String::from("symbol,coverage_until,status,date,timing,source_1,source_2,checked_at,notes\n");
    for (i, (s, _)) in NAMES.iter().enumerate() {
        let line = match i {
            4 => format!("{s},{},confirmed,{},BMO", expiry, day + Days::new(9)),
            13 => format!("{s},{},confirmed,{},AMC", expiry, day + Days::new(16)),
            21 => format!("{s},,unknown,,UNK"),
            _ => {
                let next = expiry + Days::new(12 + (i as u64 * 7) % 30);
                format!("{s},{},none_before,{},UNK", next - Days::new(1), next)
            }
        };
        csv.push_str(&format!(
            "{line},https://example.com/demo/ir/{s},https://example.org/demo/kalender/{s},{day},Demo\n"
        ));
    }
    let earnings = Earnings::parse(&csv)?;
    let input = ScanInput::new(expiry, &weights, Some(&earnings), day, Settings::default().count);

    // Names: price level, carry, implied vol, smile, factor loadings, liquidity.
    let mut names = vec![Name {
        symbol: "SPX".into(),
        sector: "Index".into(),
        weight: 0.,
        spot: 6874.35,
        carry: RATE - 0.013,
        atm: 0.,
        skew: -0.32,
        beta: 1.,
        idio: 0.,
        iv_beta: 1.,
        spread: 0.004,
        oi: 900.,
    }];
    for (i, (s, sector)) in NAMES.iter().enumerate() {
        let tech = *sector == "Technology" || *sector == "Communication";
        names.push(Name {
            symbol: s.to_string(),
            sector: sector.to_string(),
            weight: weights.rows[i].pct,
            spot: round_to(rng.range(35., 780.), 0.01),
            carry: RATE - rng.range(0., 0.028),
            atm: if tech { rng.range(0.30, 0.52) } else { rng.range(0.19, 0.34) },
            skew: -rng.range(0.08, 0.16),
            beta: rng.range(0.7, 1.35),
            idio: if tech { rng.range(0.30, 0.42) } else { rng.range(0.21, 0.31) },
            iv_beta: rng.range(0.45, 1.25),
            spread: rng.range(0.012, 0.045),
            oi: if i % 11 == 7 { 380. } else { rng.range(1500., 24000.) },
        });
    }

    // Implied correlation of the demo: index vol from the names' vols.
    let target = 0.285;
    let w: f64 = names[1..].iter().map(|n| n.weight).sum();
    let (a, b): (f64, f64) = names[1..].iter().fold((0., 0.), |(a, b), n| {
        let x = n.weight / w * n.atm;
        (a + x, b + x * x)
    });
    names[0].atm = (target * a * a + (1. - target) * b).sqrt();

    // Trading days, oldest first, ending the day before the capture.
    let mut dates = vec![];
    let mut d = day;
    while dates.len() < 260 {
        d = d - Days::new(1);
        if !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            dates.push(d);
        }
    }
    dates.reverse();
    let fault = NaiveDate::from_ymd_opt(day.year(), 10, 1).unwrap();

    // Market factor: calmer first half, livelier recent months, three sharp
    // down days after the fault start.
    let n = dates.len();
    let mut market = vec![0.; n];
    let mut market_iv = vec![0.; n];
    let mut level: f64 = 0.15;
    for t in 0..n {
        let vol = if t < n - 70 { 0.12 } else { 0.15 };
        market[t] = vol / 252f64.sqrt() * rng.normal();
        if dates[t] >= fault && [n - 38, n - 22, n - 9].contains(&t) {
            market[t] = -0.019 - 0.004 * rng.uniform();
        }
        level += 0.08 * (vol + 0.02 - level) - 2.2 * market[t] * 0.1 + 0.004 * rng.normal();
        level = level.clamp(0.10, 0.40);
        market_iv[t] = level;
    }
    let scale = names[0].atm / market_iv[n - 1];
    let mut chains = vec![];
    let mut references = vec![];
    let mut id = 610_000_000;
    let received = |rng: &mut Rng| captured - 240 + (rng.uniform() * 220.) as i64;
    for (k, nm) in names.iter().enumerate() {
        let index = k == 0;
        // Closes back from today's spot; IVs follow the market IV.
        let mut closes = vec![0.; n];
        let mut ivs = vec![0.; n];
        let mut price = nm.spot;
        for t in (0..n).rev() {
            closes[t] = price;
            let r = if index {
                market[t]
            } else {
                nm.beta * market[t] + nm.idio / 252f64.sqrt() * rng.normal()
            };
            price /= r.exp();
        }
        for t in 0..n {
            ivs[t] = if index {
                market_iv[t] * scale
            } else {
                (nm.atm + nm.iv_beta * (market_iv[t] - market_iv[n - 1]) * scale + 0.006 * rng.normal()).max(0.08)
            };
        }
        if index {
            // VIX tracks the 30-day IV; IB's daily IV of the index sits too low
            // on the sharp down days after the fault start.
            references.push(Reference {
                symbol: "VIX".into(),
                last: Some(round_to(100. * ivs[n - 1] + 0.9, 0.01)),
                received: captured - 30,
                realtime: true,
                history: dates
                    .iter()
                    .zip(&ivs)
                    .map(|(d, v)| (*d, round_to(100. * v + 0.9 + 0.12 * rng.normal(), 0.01)))
                    .collect(),
            });
            for t in 0..n {
                if dates[t] >= fault && market[t] <= -0.015 {
                    ivs[t] -= 0.035;
                }
            }
        }
        let forward = nm.spot * (nm.carry * years).exp();
        let curve = Curve {
            spot: nm.spot,
            forward,
            rate: RATE,
            years,
        };
        let sigma = |strike: f64| {
            let x = (strike / forward).ln();
            (nm.atm + nm.skew * x + 0.6 * x * x).max(0.05)
        };
        let st = step(nm.spot, index);
        let listed: Vec<f64> = {
            let lo = (0.7 * forward / st).ceil() as i64;
            let hi = (1.3 * forward / st).floor() as i64;
            (lo..=hi).map(|j| j as f64 * st).collect()
        };
        let mut quoted = dispersion::capture::nearest(&listed, forward, if index { 24 } else { 14 });
        if index || (!input.blocked.contains_key(&nm.symbol) && k <= input.wings) {
            for m in WINGS {
                let target = m * forward;
                if let Some(x) = listed.iter().min_by(|a, b| (*a - target).abs().total_cmp(&(*b - target).abs()))
                    && !quoted.contains(x)
                {
                    quoted.push(*x);
                }
            }
        }
        quoted.sort_by(|a, b| a.total_cmp(b));
        let expiry_code = expiry.format("%y%m%d").to_string();
        let mut leg = |strike: f64, call: bool, rng: &mut Rng| {
            let s = sigma(strike);
            let g = vol::greeks(&curve, strike, s, call);
            let half = (g.price * nm.spread).max(if index { 0.10 } else { 0.03 }) / 2.;
            let t = tick(g.price, index);
            let bid = round_to((g.price - half).max(t), t);
            let ask = round_to(g.price + half, t).max(bid + t);
            let distance = (strike / forward).ln().abs();
            let oi = (nm.oi * (-distance * 18.).exp() * rng.range(0.6, 1.4)).max(1.) as u32;
            id += 1;
            Leg {
                id,
                local: format!(
                    "{:<6}{expiry_code}{}{:08}",
                    if index { "SPXW" } else { &nm.symbol },
                    if call { "C" } else { "P" },
                    (strike * 1000.).round() as i64
                ),
                oi,
                bid,
                ask,
                iv: s + 0.0008 * rng.normal(),
                delta: g.delta,
                gamma: g.gamma,
                theta: g.theta,
                vega: g.vega,
                spot: nm.spot,
                model: g.price,
                received: received(rng),
            }
        };
        let rows: Vec<StrikeRow> = quoted
            .iter()
            .map(|&strike| StrikeRow {
                strike,
                call: Some(leg(strike, true, &mut rng)),
                put: Some(leg(strike, false, &mut rng)),
            })
            .collect();
        chains.push(Chain {
            symbol: nm.symbol.clone(),
            class: if index { "SPXW".into() } else { nm.symbol.clone() },
            weight: nm.weight,
            spot: nm.spot,
            listed,
            rows,
            closes: dates.iter().copied().zip(closes.iter().map(|c| round_to(*c, 0.01))).collect(),
            ivs: dates.iter().copied().zip(ivs.iter().copied()).collect(),
            issue: None,
        });
    }

    // Trading pairs like the scan: smallest |straddle delta| within the limits.
    let settings = Settings::default();
    let mut pairs = vec![];
    let mut issues = vec![];
    for (c, nm) in chains.iter().zip(&names) {
        let Some(k) = trading_strike(c, settings.required_oi(&c.symbol), settings.max_spread) else {
            issues.push(Issue {
                symbol: c.symbol.clone(),
                reason: "Kein Strike mit Kursen und Open Interest".into(),
            });
            continue;
        };
        let row = c.row(k).unwrap();
        let (call, put) = (row.call.clone().unwrap(), row.put.clone().unwrap());
        let pair = Pair {
            symbol: c.symbol.clone(),
            sector: nm.sector.clone(),
            class: c.class.clone(),
            expiry,
            strike: k,
            oi_time: call.received.min(put.received),
            call,
            put,
            frozen: false,
            history: joined(&c.closes, &c.ivs),
            strikes_checked: c.rows.len(),
        };
        match pair.validate() {
            Ok(()) => pairs.push(pair),
            Err(e) => issues.push(Issue {
                symbol: c.symbol.clone(),
                reason: format!("{e:#}"),
            }),
        }
    }
    let mes_forward = names[0].spot * (names[0].carry * (years + 0.18)).exp();
    let mut capture = Capture {
        started: captured - 540,
        finished: captured,
        frozen: false,
        weights_as_of: Some(weights.as_of),
        chains,
        spy: Some(HedgeQuote {
            symbol: "SPY".into(),
            local: "SPY".into(),
            id: 756_733,
            multiplier: 1.,
            last_trade: None,
            bid: round_to(names[0].spot / 10.01 - 0.01, 0.01),
            ask: round_to(names[0].spot / 10.01 + 0.01, 0.01),
            received: captured - 20,
            realtime: true,
        }),
        mes: Some(HedgeQuote {
            symbol: "MES".into(),
            local: "MESH7".into(),
            id: 730_283_097,
            multiplier: 5.,
            last_trade: Some(expiry + Days::new(63)),
            bid: round_to(mes_forward, 0.25) - 0.25,
            ask: round_to(mes_forward, 0.25),
            received: captured - 20,
            realtime: true,
        }),
        references,
        issues: vec![],
        blocked: input.blocked.clone(),
        earnings_checksum: input.earnings_checksum.clone(),
    };
    // Cboe-like correlation indices around the demo's own implied correlation.
    let implied = Correlation::compute(&capture, expiry)
        .and_then(|c| c.implied)
        .unwrap_or(target);
    let series = |last: f64, spread: f64, rng: &mut Rng| -> Vec<(NaiveDate, f64)> {
        dates
            .iter()
            .enumerate()
            .map(|(t, d)| {
                let base = last - 6. * (1. - t as f64 / n as f64) + 3. * (t as f64 * 0.11).sin();
                (*d, round_to(base + spread + 0.8 * rng.normal(), 0.01))
            })
            .collect()
    };
    let cor1m = round_to(100. * implied + 0.31, 0.01);
    let cor3m = round_to(cor1m - 2.6, 0.01);
    for (sym, last) in [("COR1M", cor1m), ("COR3M", cor3m)] {
        capture.references.push(Reference {
            symbol: sym.into(),
            last: Some(last),
            received: captured - 30,
            realtime: true,
            history: series(last, 0., &mut rng),
        });
    }
    let snap = Snapshot {
        version: 228,
        port: 7496,
        expiry,
        captured,
        total: names.len(),
        frozen: false,
        pairs,
        issues,
        sessions: vec![Session {
            open: captured - 4 * 3600,
            close: captured + 2 * 3600,
        }],
        schema: 2,
        capture: Some(Box::new(capture)),
        demo: true,
    };
    snap.validate()?;
    std::fs::write(dir.join("weights.json"), serde_json::to_vec_pretty(&weights)?)?;
    std::fs::write(dir.join("earnings.csv"), &csv)?;
    let _ = std::fs::remove_file(dir.join("plan.json"));
    std::fs::write(dir.join("latest.json"), serde_json::to_vec(&snap)?)?;
    let r = dispersion::report::analyze(&snap, &settings, None, None)?;
    println!(
        "Demo {} · Verfall {} · {} Paare · implizit {:.2} % · COR1M {cor1m:.2}",
        day,
        expiry,
        snap.pairs.len(),
        100. * implied
    );
    if let Some(s) = &r.signal {
        println!(
            "Signal {} · ρ_f {} · ρ_BE {} · {}",
            s.state.label(),
            s.forecast.map_or("–".into(), |v| format!("{:.2} %", 100. * v)),
            s.base.rho.map_or("–".into(), |v| format!("{:.2} %", 100. * v)),
            s.reasons.join(" · ")
        );
    }
    println!(
        "Buch: Vega-Rest {:+.0} $ ({:+.2} %), Delta ohne/mit Hedge {:+.0}/{:+.0} $, Theta {:+.0} $/Tag",
        r.book.residual, r.book.pct, r.hedge.before, r.hedge.after, r.book.theta
    );
    Ok(())
}
