//! Attribution between two IB packets, for one immutable set of contracts.
//! No fill assumptions except the explicitly labelled bid/ask round trip.
use crate::{
    hedge::{Book, Row},
    market::MULT,
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default, Debug)]
pub struct Values {
    /// Signed change in the sum of option mid prices.
    pub mid: f64,
    pub model: f64,
    /// Positive half-spreads in USD, both directions.
    pub entry: f64,
    pub exit: f64,
    pub delta: f64,
    pub gamma: f64,
    pub vega: f64,
    pub common: f64,
    /// Only estimated if both packets are intraday marks.
    pub theta: Option<f64>,
}
impl Values {
    pub fn bid_ask(self) -> f64 {
        self.mid - self.entry - self.exit
    }
    pub fn static_delta(self) -> f64 {
        self.mid - self.delta
    }
    pub fn relative(self) -> f64 {
        self.vega - self.common
    }
    pub fn unexplained(self) -> f64 {
        self.model - self.delta - self.gamma - self.vega - self.theta.unwrap_or_default()
    }
    pub fn difference(self) -> f64 {
        self.mid - self.model
    }
    fn add(&mut self, row: Self) {
        self.mid += row.mid;
        self.model += row.model;
        self.entry += row.entry;
        self.exit += row.exit;
        self.delta += row.delta;
        self.gamma += row.gamma;
        self.vega += row.vega;
        self.common += row.common;
        self.theta = self.theta.zip(row.theta).map(|(a, b)| a + b);
    }
}

#[derive(Debug)]
pub struct Line {
    pub symbol: String,
    pub call: i32,
    pub put: i32,
    pub qty: i32,
    pub base: f64,
    pub mark: f64,
    pub values: Values,
}

#[derive(Debug)]
pub struct Change {
    pub lines: Vec<Line>,
    pub index_iv_points: f64,
    pub total: Values,
    pub stocks: Values,
}

fn price(initial: &Row, latest: &Row, common: f64, intraday: bool) -> Result<Line> {
    ensure!(
        initial.qty == latest.qty
            && initial.qty != 0
            && initial.symbol == latest.symbol
            && initial.class == latest.class
            && initial.strike == latest.strike,
        "Menge, Basiswert oder Serie verändert"
    );
    let n = f64::from(initial.qty) * MULT;
    let mut v = Values {
        theta: intraday.then_some(0.0),
        common: initial.factor * common,
        ..Values::default()
    };
    let mut base = 0.;
    let mut mark = 0.;
    for (a, b, call) in [
        (&initial.call, &latest.call, true),
        (&initial.put, &latest.put, false),
    ] {
        ensure!(
            a.id == b.id
                && a.local == b.local
                && a.valid(call)
                && b.valid(call)
                && a.received <= b.received,
            "{} · Preis, Kontrakt oder Abrufzeit inkonsistent",
            initial.symbol
        );
        base += a.mid();
        mark += b.mid();
        v.mid += n * (b.mid() - a.mid());
        v.model += n * (b.model - a.model);
        v.entry += n.abs() * 0.5 * (a.ask - a.bid);
        v.exit += n.abs() * 0.5 * (b.ask - b.bid);
        let ds = b.spot - a.spot;
        v.delta += n * a.delta * ds;
        v.gamma += n * 0.5 * a.gamma * ds.powi(2);
        v.vega += n * a.vega * 100. * (b.iv - a.iv);
        if let Some(t) = &mut v.theta {
            *t += n * a.theta * (b.received - a.received) as f64 / 86_400.;
        }
    }
    Ok(Line {
        symbol: initial.class.clone(),
        call: initial.call.id,
        put: initial.put.id,
        qty: initial.qty,
        base,
        mark,
        values: v,
    })
}

pub fn attribute(reference: &Book, mark: &Book, intraday: bool) -> Result<Change> {
    ensure!(
        reference.rows.len() == mark.rows.len() && !reference.rows.is_empty(),
        "Die Positionen sind nicht vollständig"
    );
    let a = &reference.rows[0];
    ensure!(a.symbol == "SPX" && a.class == "SPXW", "SPXW fehlt");
    let find = |row: &Row| {
        mark.rows
            .iter()
            .find(|r| r.call.id == row.call.id && r.put.id == row.put.id)
            .context("Serie fehlt im neuen Kurspaket")
    };
    // Price-point IV shock of the index straddle. Weighted across its two
    // rights so the index itself has exactly zero relative IV attribution.
    let b = find(a)?;
    let index_iv_points = 100.
        * (a.call.vega * (b.call.iv - a.call.iv) + a.put.vega * (b.put.iv - a.put.iv))
        / (a.call.vega + a.put.vega);
    ensure!(index_iv_points.is_finite(), "Index-IV ist nicht messbar");
    let mut ids = BTreeSet::new();
    let mut lines = Vec::with_capacity(reference.rows.len());
    let mut total = Values {
        theta: intraday.then_some(0.0),
        ..Values::default()
    };
    let mut stocks = total;
    for (i, row) in reference.rows.iter().enumerate() {
        ensure!(
            ids.insert(row.call.id) && ids.insert(row.put.id),
            "Doppelter Kontrakt"
        );
        let line = price(row, find(row)?, index_iv_points, intraday)?;
        total.add(line.values);
        if i > 0 {
            stocks.add(line.values);
        }
        lines.push(line);
    }
    Ok(Change {
        lines,
        index_iv_points,
        total,
        stocks,
    })
}
