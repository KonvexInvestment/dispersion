//! Scenario revaluation per option leg.
//!
//! Every leg is valued with Black-76 on its forward. The base volatility of a
//! leg is IB's model IV for that contract, the same input the IB comparison
//! uses. The smile from the scan supplies the shape: in sticky moneyness the
//! leg's IV moves along the smile as its log-moneyness ln(K/F) changes. The
//! delta hedge enters rounded to whole units, as shown in the book.
//!
//! Modes:
//! - sticky strike: the IV of every strike stays put;
//! - sticky moneyness: the IV follows the smile at the new ln(K/F);
//! - skew steepening: sticky moneyness, and the index IV additionally rises by
//!   2 vol points per −10 % log move of the index (falls on rallies).
use crate::capture::{Capture, Surface};
use crate::correlation::Correlation;
use crate::hedge::{Book, Hedge};
use crate::market::MULT;
use crate::vol::{self, Curve, Smile};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Mode {
    Strike,
    Moneyness,
    Skew,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Strike, Mode::Moneyness, Mode::Skew];
    pub fn label(self) -> &'static str {
        match self {
            Mode::Strike => "Sticky Strike",
            Mode::Moneyness => "Sticky Moneyness",
            Mode::Skew => "Skew-Versteilung",
        }
    }
}

/// Index IV change in the skew mode per unit of ln(F'/F): +2 points per −10 %.
pub const SKEW_PER_LOG_MOVE: f64 = -0.2;
/// Moneyness bucket bounds K/S in %.
pub const BUCKETS: [f64; 4] = [90., 97.5, 102.5, 110.];
pub const BUCKET_SPOTS: [f64; 5] = [-10., -5., 0., 5., 10.];

/// One option leg.
#[derive(Clone, Debug)]
pub struct Leg {
    pub symbol: String,
    pub index: bool,
    pub strike: f64,
    pub call: bool,
    /// Signed contracts × multiplier.
    pub units: f64,
    pub curve: Curve,
    /// Base volatility (IB model IV of the contract).
    pub sigma: f64,
    /// Smile shape from the scan; None means flat.
    pub smile: Option<Smile>,
}

impl Leg {
    fn shape(&self, k: f64) -> f64 {
        self.smile
            .as_ref()
            .and_then(|s| s.at_log_moneyness(k))
            .map_or(0., |v| v.sigma)
    }
    fn base(&self) -> f64 {
        vol::price(&self.curve, self.strike, self.sigma, self.call)
    }
}

/// Hedge position per underlying in units of the underlying (shares or
/// index units), rounded as in the book.
#[derive(Clone, Debug, Serialize)]
pub struct HedgeLeg {
    pub symbol: String,
    pub index: bool,
    pub units: f64,
    pub spot: f64,
}

/// A shock for one underlying.
#[derive(Clone, Copy, Debug, Default)]
pub struct Move {
    /// Spot change as a fraction.
    pub spot: f64,
    /// Additive IV change in vol points.
    pub vol: f64,
    /// Proportional IV change as a fraction.
    pub prop: f64,
    /// Elapsed calendar days.
    pub days: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Parts {
    pub index: f64,
    pub stocks: f64,
    pub index_hedge: f64,
    pub stocks_hedge: f64,
}

impl Parts {
    pub fn options(&self) -> f64 {
        self.index + self.stocks
    }
    pub fn hedged(&self) -> f64 {
        self.options() + self.index_hedge + self.stocks_hedge
    }
}

#[derive(Clone, Debug)]
pub struct Model {
    pub legs: Vec<Leg>,
    pub hedges: Vec<HedgeLeg>,
    /// Legs whose smile shape is missing (flat).
    pub flat: Vec<String>,
}

impl Model {
    /// Legs from the book; forward carry and smile from the scan when it
    /// holds a usable surface for the underlying.
    pub fn build(book: &Book, capture: Option<&Capture>, hedge: &Hedge, years: f64) -> Self {
        let mut legs = vec![];
        let mut flat = vec![];
        for r in &book.rows {
            let surface = capture
                .and_then(|c| c.chain(&r.symbol))
                .and_then(|ch| Surface::build(ch, crate::ib::RATE, years).ok().map(|s| (ch.spot, s)));
            let carry = surface
                .as_ref()
                .map_or(0., |(spot, s)| (s.forward.value / spot).ln() / years.max(1e-9));
            let curve = Curve {
                spot: r.spot,
                forward: r.spot * (carry * years).exp(),
                rate: crate::ib::RATE,
                years,
            };
            let smile = surface.map(|(_, s)| s.smile);
            if smile.is_none() {
                flat.push(r.symbol.clone());
            }
            for (leg, call) in [(&r.call, true), (&r.put, false)] {
                legs.push(Leg {
                    symbol: r.symbol.clone(),
                    index: r.symbol == "SPX",
                    strike: r.strike,
                    call,
                    units: r.qty as f64 * MULT,
                    curve,
                    sigma: leg.iv,
                    smile: smile.clone(),
                });
            }
        }
        let hedges = hedge
            .lines
            .iter()
            .map(|h| HedgeLeg {
                symbol: h.symbol.clone(),
                index: h.symbol == "SPX",
                units: h.residual / (h.spot * 0.01) - h.delta,
                spot: h.spot,
            })
            .collect();
        Self { legs, hedges, flat }
    }

    /// Volatility of a leg after the move in the given mode.
    pub fn sigma(&self, leg: &Leg, curve: &Curve, mode: Mode, m: Move) -> f64 {
        let k0 = (leg.strike / leg.curve.forward).ln();
        let k = (leg.strike / curve.forward).ln();
        let mut s = leg.sigma;
        if mode != Mode::Strike {
            s += leg.shape(k) - leg.shape(k0);
        }
        if mode == Mode::Skew && leg.index {
            s += SKEW_PER_LOG_MOVE * (curve.forward / leg.curve.forward).ln();
        }
        (s * (1. + m.prop) + m.vol / 100.).max(0.005)
    }

    pub fn value(&self, mode: Mode, shock: impl Fn(&str, bool) -> Move) -> Parts {
        let mut p = Parts::default();
        for leg in &self.legs {
            let m = shock(&leg.symbol, leg.index);
            let curve = leg.curve.shifted(leg.curve.spot * (1. + m.spot), m.days);
            let sigma = self.sigma(leg, &curve, mode, m);
            let pnl = leg.units * (vol::price(&curve, leg.strike, sigma, leg.call) - leg.base());
            if leg.index {
                p.index += pnl;
            } else {
                p.stocks += pnl;
            }
        }
        for h in &self.hedges {
            let m = shock(&h.symbol, h.index);
            let pnl = h.units * h.spot * m.spot;
            if h.index {
                p.index_hedge += pnl;
            } else {
                p.stocks_hedge += pnl;
            }
        }
        p
    }

    /// Value change of one leg (USD, signed by the position) for the inputs
    /// IB receives in its revaluation: spot and IV at the base, then spot ×
    /// (1 + move) and IV + vol points (sticky strike, carry fixed).
    pub fn leg_change(
        &self,
        symbol: &str,
        call: bool,
        spot: f64,
        sigma: f64,
        spot_move: f64,
        vol: f64,
    ) -> Option<f64> {
        let leg = self.legs.iter().find(|l| l.symbol == symbol && l.call == call)?;
        let c0 = leg.curve.shifted(spot, 0.);
        let c1 = leg.curve.shifted(spot * (1. + spot_move), 0.);
        let s1 = (sigma + vol / 100.).max(0.005);
        Some(
            leg.units
                * (vol::price(&c1, leg.strike, s1, call) - vol::price(&c0, leg.strike, sigma, call)),
        )
    }

    /// P&L of the rounded hedge for a parallel spot move.
    pub fn hedge_change(&self, spot_move: f64) -> f64 {
        self.hedges.iter().map(|h| h.units * h.spot * spot_move).sum()
    }

    /// Vega in USD per vol point after a parallel spot move (sticky strike),
    /// by moneyness bucket K/S: (index, stocks) per bucket.
    pub fn buckets(&self, spot: f64) -> Vec<(f64, f64)> {
        let mut out = vec![(0., 0.); BUCKETS.len() + 1];
        for leg in &self.legs {
            let curve = leg.curve.shifted(leg.curve.spot * (1. + spot), 0.);
            let g = vol::greeks(&curve, leg.strike, leg.sigma, leg.call);
            let x = 100. * leg.strike / curve.spot;
            let i = BUCKETS.partition_point(|b| *b <= x);
            let v = g.vega * leg.units;
            if leg.index {
                out[i].0 += v;
            } else {
                out[i].1 += v;
            }
        }
        out
    }

    /// Vega, vanna and volga per underlying in USD (vega per vol point,
    /// vanna as vega change per 1 % spot, volga per vol point).
    pub fn second_order(&self) -> Vec<Second> {
        let mut out: Vec<Second> = vec![];
        for leg in &self.legs {
            let g = vol::greeks(&leg.curve, leg.strike, leg.sigma, leg.call).scaled(leg.units);
            match out.iter_mut().find(|s| s.symbol == leg.symbol) {
                Some(s) => {
                    s.vega += g.vega;
                    s.vanna += g.vanna;
                    s.volga += g.volga;
                }
                None => out.push(Second {
                    symbol: leg.symbol.clone(),
                    vega: g.vega,
                    vanna: g.vanna,
                    volga: g.volga,
                }),
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Second {
    pub symbol: String,
    pub vega: f64,
    pub vanna: f64,
    pub volga: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Scenario {
    pub name: String,
    pub parts: Parts,
    /// Options P&L after entry and exit at half the spread each.
    pub after_cost: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub label: String,
    pub options: Vec<f64>,
    pub hedged: Vec<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Grid {
    pub mode: Mode,
    /// Additive IV rows first, then the proportional rows.
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Risk {
    pub spots: Vec<f64>,
    pub grids: Vec<Grid>,
    pub scenarios: Vec<Scenario>,
    /// Vega per bucket (index, stocks) for each spot in BUCKET_SPOTS.
    pub buckets: Vec<Vec<(f64, f64)>>,
    pub second: Vec<Second>,
    pub total: Second,
    pub flat: Vec<String>,
    pub days: f64,
}

pub const SPOTS: [f64; 9] = [-10., -5., -2., -1., 0., 1., 2., 5., 10.];
pub const VOLS: [f64; 7] = [15., 10., 5., 1., 0., -1., -5.];
pub const PROPS: [f64; 2] = [10., -10.];

/// Index IV after raising the implied correlation by `step` at fixed single
/// IVs (capped at 1).
pub fn correlation_shift(c: &Correlation, step: f64) -> Option<f64> {
    let rho = c.implied?;
    let a: f64 = c.members.iter().map(|m| (m.weight * m.sigma).powi(2)).sum();
    let s: f64 = c.members.iter().map(|m| m.weight * m.sigma).sum();
    let b = s * s - a;
    let before = (a + rho * b).max(0.).sqrt();
    let after = (a + (rho + step).min(1.) * b).max(0.).sqrt();
    Some(after - before)
}

pub fn analyze(
    book: &Book,
    capture: Option<&Capture>,
    hedge: &Hedge,
    correlation: Option<&Correlation>,
    days: f64,
) -> Risk {
    let model = Model::build(book, capture, hedge, days / 365.);
    let grids = Mode::ALL
        .iter()
        .map(|&mode| {
            let row = |label: String, mv: &dyn Fn(f64) -> Move| {
                let parts: Vec<Parts> = SPOTS
                    .iter()
                    .map(|&s| model.value(mode, |_, _| mv(s / 100.)))
                    .collect();
                Row {
                    label,
                    options: parts.iter().map(Parts::options).collect(),
                    hedged: parts.iter().map(Parts::hedged).collect(),
                }
            };
            let mut rows: Vec<Row> = VOLS
                .iter()
                .map(|&v| {
                    row(format!("{v:+} Pkt."), &|s| Move {
                        spot: s,
                        vol: v,
                        ..Move::default()
                    })
                })
                .collect();
            rows.extend(PROPS.iter().map(|&p| {
                row(format!("{p:+} % prop."), &|s| Move {
                    spot: s,
                    prop: p / 100.,
                    ..Move::default()
                })
            }));
            Grid { mode, rows }
        })
        .collect();

    // Round trip: entry and exit at half the spread each.
    let cost = 2. * book.crossing;
    let run = |name: String, mode: Mode, shock: &dyn Fn(&str, bool) -> Move| {
        let parts = model.value(mode, shock);
        Scenario {
            name,
            after_cost: parts.options() - cost,
            parts,
        }
    };
    let flat = Mode::Strike;
    let mut scenarios = vec![
        run("Alle IV +1 Pkt.".into(), flat, &|_, _| Move { vol: 1., ..Move::default() }),
        run("Alle IV +10 % proportional".into(), flat, &|_, _| Move { prop: 0.1, ..Move::default() }),
        run("Nur Index-IV +1 Pkt.".into(), flat, &|_, i| Move {
            vol: if i { 1. } else { 0. },
            ..Move::default()
        }),
        run("Nur Aktien-IV +1 Pkt.".into(), flat, &|_, i| Move {
            vol: if i { 0. } else { 1. },
            ..Move::default()
        }),
    ];
    if let Some(c) = correlation {
        for step in [0.10, 0.25] {
            if let Some(d) = correlation_shift(c, step) {
                scenarios.push(run(
                    format!("Korrelation +{:.0} Pkt. · Einzel-IVs fest", step * 100.),
                    flat,
                    &|_, i| Move {
                        vol: if i { 100. * d } else { 0. },
                        ..Move::default()
                    },
                ));
            }
        }
    }
    for mode in Mode::ALL {
        scenarios.push(run(
            format!("Alle Kurse −5 % · {}", mode.label()),
            mode,
            &|_, _| Move { spot: -0.05, ..Move::default() },
        ));
    }
    scenarios.push(run(
        "Gap −8 % · Index-IV +15, Aktien-IV +8 Pkt.".into(),
        Mode::Moneyness,
        &|_, i| Move {
            spot: -0.08,
            vol: if i { 15. } else { 8. },
            days: 1.,
            ..Move::default()
        },
    ));
    scenarios.push(run(
        "Rally +5 % · alle IV −4 Pkt.".into(),
        Mode::Moneyness,
        &|_, _| Move { spot: 0.05, vol: -4., days: 1., ..Move::default() },
    ));
    scenarios.push(run(
        "SPX +10 % · Aktien unverändert".into(),
        flat,
        &|_, i| Move { spot: if i { 0.10 } else { 0. }, ..Move::default() },
    ));
    if let Some(big) = book.rows[1..]
        .iter()
        .max_by(|a, b| a.raw.abs().total_cmp(&b.raw.abs()))
    {
        for jump in [-0.10, 0.10] {
            let name = big.symbol.clone();
            scenarios.push(run(
                format!("{name} {} % allein · IV fest", format!("{:+.0}", jump * 100.).replace('-', "−")),
                flat,
                &move |s, _| Move {
                    spot: if s == name { jump } else { 0. },
                    ..Move::default()
                },
            ));
        }
    }
    for d in [1., 7.] {
        scenarios.push(run(
            format!("Zeit +{d:.0} {}", if d == 1. { "Tag" } else { "Tage" }),
            flat,
            &|_, _| Move { days: d, ..Move::default() },
        ));
    }
    let buckets = BUCKET_SPOTS.iter().map(|s| model.buckets(s / 100.)).collect();
    let second = model.second_order();
    let total = second.iter().fold(
        Second {
            symbol: "Summe".into(),
            ..Second::default()
        },
        |mut t, s| {
            t.vega += s.vega;
            t.vanna += s.vanna;
            t.volga += s.volga;
            t
        },
    );
    Risk {
        spots: SPOTS.to_vec(),
        grids,
        scenarios,
        buckets,
        second,
        total,
        flat: model.flat.clone(),
        days,
    }
}
