//! Independent broker revaluation at a frozen set of positions. Both reference
//! and shocked prices come from calculateOptionPrice for the same contract.
use crate::{
    hedge::{Book, Resize, Row},
    ib::{Feed, exact_option},
    market::MULT,
    rebalance::{self, Alternatives},
    selection::Settings,
};
use anyhow::{Context, Result, ensure};
use chrono::{NaiveDate, Utc};
use futures::{StreamExt, stream};
use ibapi::contracts::{OptionComputation, OptionRight};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shock {
    pub spot: f64,
    pub vol: f64,
    pub stress: bool,
}
impl Shock {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (-30.0..=30.).contains(&self.spot) && (-10.0..=40.).contains(&self.vol),
            "Schock außerhalb des zulässigen Bereichs"
        );
        Ok(())
    }
}
#[derive(Debug, Serialize)]
pub struct Response {
    pub shock: Shock,
    pub legs: usize,
    pub index: f64,
    pub stocks: f64,
    pub pnl: f64,
    pub delta_hedge: f64,
    pub spot_only: f64,
    pub iv_only: f64,
    pub interaction: f64,
    pub linear: f64,
    pub nonlinear: f64,
    pub before: f64,
    pub after: f64,
    pub before_pct: f64,
    pub after_pct: Option<f64>,
    pub resize: Option<Resize>,
    pub corrections: Option<Alternatives>,
    pub finished: i64,
}
#[derive(Debug)]
struct Contribution {
    pnl: f64,
    before: f64,
    after: f64,
    spot_only: f64,
    iv_only: f64,
    linear: f64,
}
fn get_values(comp: OptionComputation) -> Result<(f64, f64)> {
    let v = comp.vega.context("Kein IB-Vega")?;
    let p = comp.option_price.context("Kein IB-Preis")?;
    ensure!(
        (0.0..1e6).contains(&p) && (0.0..1e5).contains(&v),
        "Preis oder Vega ungültig"
    );
    Ok((p, v))
}
async fn one(
    feed: &Feed,
    r: &Row,
    day: NaiveDate,
    right: OptionRight,
    s: Shock,
) -> Result<Contribution> {
    let l = if right == OptionRight::Call {
        &r.call
    } else {
        &r.put
    };
    let c = exact_option(&r.symbol, &r.class, day, r.strike, right, l)?;
    let dv = s.vol
        * if s.stress {
            r.beta.stress
        } else {
            r.beta.level
        };
    let iv = l.iv + dv / 100.;
    ensure!(
        (0.001..5.).contains(&iv),
        "IV nach Schock außerhalb 0,1–500 %"
    );
    let spot = l.spot * (1. + s.spot / 100.);
    let (a, b) = tokio::try_join!(
        feed.calculate(&c, l.iv, l.spot),
        feed.calculate(&c, iv, spot)
    )?;
    let delta = a.delta.filter(|v| v.abs() <= 1.).context("Kein IB-Delta")?;
    let (v0, g0) = get_values(a)?;
    let (v1, g1) = get_values(b)?;
    let (spot_price, iv_price) = if s.spot == 0. {
        (v0, v1)
    } else if dv == 0. {
        (v1, v0)
    } else {
        let (spot_move, vol_move) = tokio::try_join!(
            feed.calculate(&c, l.iv, spot),
            feed.calculate(&c, iv, l.spot),
        )?;
        (get_values(spot_move)?.0, get_values(vol_move)?.0)
    };
    let factor = MULT * r.qty as f64;
    Ok(Contribution {
        pnl: factor * (v1 - v0),
        before: factor * g0 * r.beta.level,
        after: factor * g1 * r.beta.level,
        spot_only: factor * (spot_price - v0),
        iv_only: factor * (iv_price - v0),
        linear: factor * (delta * (spot - l.spot) + g0 * dv),
    })
}
impl Response {
    pub async fn calculate(
        feed: &Feed,
        book: &Book,
        day: NaiveDate,
        shock: Shock,
        settings: &Settings,
    ) -> Result<Self> {
        shock.validate()?;
        let mut jobs = stream::iter(book.rows.clone())
            .map(|r| async move {
                let (c, p) = tokio::try_join!(
                    one(feed, &r, day, OptionRight::Call, shock),
                    one(feed, &r, day, OptionRight::Put, shock)
                )
                .with_context(|| r.symbol.clone())?;
                Ok::<_, anyhow::Error>((r.symbol, [c, p]))
            })
            .buffered(4);
        let (mut index, mut stocks, mut before, mut after, mut a, mut b) = (0., 0., 0., 0., 0., 0.);
        let (mut spot_only, mut iv_only, mut linear) = (0., 0., 0.);
        let mut exposures = Vec::with_capacity(book.rows.len());
        while let Some(row) = jobs.next().await {
            let (sym, [c, p]) = row?;
            let pnl = c.pnl + p.pnl;
            let v0 = c.before + p.before;
            let v1 = c.after + p.after;
            spot_only += c.spot_only + p.spot_only;
            iv_only += c.iv_only + p.iv_only;
            linear += c.linear + p.linear;
            if sym == "SPX" {
                index = pnl;
                a = v0.abs();
                b = v1.abs();
            } else {
                stocks += pnl;
            }
            before += v0;
            after += v1;
            exposures.push((sym, v1));
        }
        ensure!(a > 0.01, "Kein SPXW-Vega am Ausgangspunkt");
        Ok(Self {
            shock,
            index,
            stocks,
            pnl: index + stocks,
            delta_hedge: -shock.spot * book.delta1,
            spot_only,
            iv_only,
            interaction: index + stocks - spot_only - iv_only,
            linear,
            nonlinear: index + stocks - linear,
            before,
            after,
            before_pct: before / a * 100.,
            after_pct: (b > 0.01).then(|| after / b * 100.),
            resize: book.resize(&exposures, shock.spot, settings.tolerance),
            corrections: rebalance::projected(book, settings, &exposures, shock.spot),
            legs: book.rows.len() * 2,
            finished: Utc::now().timestamp(),
        })
    }
}
