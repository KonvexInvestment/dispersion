//! Indicative one-way turnover when replacing one model with another.
//! Match by the two actual option identifiers. A different expiry or strike
//! closes the old straddle and opens the new one even if the ticker is equal.
use crate::hedge::{Book, Row};
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

#[derive(Debug)]
pub struct Move {
    pub symbol: String,
    pub before: Option<(i32, f64)>,
    pub after: Option<(i32, f64)>,
    pub same_pair: bool,
    pub contracts: i64,
    pub spread: f64,
}
#[derive(Debug)]
pub struct Roll {
    pub rows: Vec<Move>,
    pub contracts: i64,
    pub spread: f64,
}

fn inputs(book: &Book) -> Result<()> {
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for row in &book.rows {
        ensure!(
            names.insert(&row.symbol)
                && ids.insert(row.call.id)
                && ids.insert(row.put.id)
                && row.qty != 0
                && row.crossing.is_finite()
                && row.crossing >= 0.,
            "Ungültige Modellposition"
        );
    }
    Ok(())
}
pub fn between(old: &Book, new: &Book) -> Result<Roll> {
    inputs(old)?;
    inputs(new)?;
    let mut rows = vec![];
    let mut seen = BTreeSet::new();
    let describe = |r: &Row| (r.qty, r.strike);
    for row in old.rows.iter().chain(&new.rows) {
        if !seen.insert(&row.symbol) {
            continue;
        }
        let a = old.rows.iter().find(|r| r.symbol == row.symbol);
        let b = new.rows.iter().find(|r| r.symbol == row.symbol);
        let same = a
            .zip(b)
            .is_some_and(|(x, y)| x.call.id == y.call.id && x.put.id == y.put.id);
        let (lots, cost) = if let Some((x, y)) = a.zip(b).filter(|_| same) {
            ensure!(
                x.strike == y.strike
                    && x.class == y.class
                    && x.call.local == y.call.local
                    && x.put.local == y.put.local,
                "Konflikt zwischen Optionsserie und IB-ID"
            );
            let change = (i64::from(y.qty) - i64::from(x.qty)).abs();
            (
                change,
                change as f64 * y.crossing / f64::from(y.qty.unsigned_abs()),
            )
        } else {
            let qty = |r: &Row| i64::from(r.qty).abs();
            (
                a.map_or(0, qty) + b.map_or(0, qty),
                a.map_or(0., |r| r.crossing) + b.map_or(0., |r| r.crossing),
            )
        };
        rows.push(Move {
            symbol: row.class.clone(),
            before: a.map(describe),
            after: b.map(describe),
            same_pair: same,
            contracts: 2 * lots,
            spread: cost,
        });
    }
    Ok(Roll {
        contracts: rows.iter().map(|r| r.contracts).sum(),
        spread: rows.iter().map(|r| r.spread).sum(),
        rows,
    })
}
