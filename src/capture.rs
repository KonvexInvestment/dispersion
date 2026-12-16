//! Raw market data of one scan (schema 2), kept apart from the trading pairs.
//!
//! The analysis set is SPX plus the 50 largest index members. For each name the
//! capture keeps bid, ask and IB's model values per strike and right, daily
//! closes and IB's daily implied volatility as separate dated series, and the
//! reason when a name could not be captured. Nothing here is derived: the
//! correlation, the strikes and the book are computed from it, and the audit
//! export writes it out unchanged.
use crate::{
    market::{Issue, Leg},
    vol::{self, Curve, Smile, StrikeQuote},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA: u32 = 2;
/// Moneyness K/F of the wing strikes captured for the final basket and SPXW.
pub const WINGS: [f64; 6] = [0.85, 0.90, 0.95, 1.05, 1.10, 1.15];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct StrikeRow {
    pub strike: f64,
    pub call: Option<Leg>,
    pub put: Option<Leg>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Chain {
    pub symbol: String,
    pub class: String,
    /// Weight in % of the fund, as imported.
    pub weight: f64,
    /// Spot from IB's model tick (median over the captured legs).
    pub spot: f64,
    /// Strikes listed for the expiry, sorted.
    pub listed: Vec<f64>,
    pub rows: Vec<StrikeRow>,
    /// Completed daily closes (TRADES), oldest first.
    pub closes: Vec<(NaiveDate, f64)>,
    /// IB's daily 30-day implied volatility, oldest first; may have gaps.
    pub ivs: Vec<(NaiveDate, f64)>,
    pub issue: Option<String>,
}

impl Chain {
    pub fn quotes(&self) -> Vec<StrikeQuote> {
        self.rows
            .iter()
            .filter_map(|r| {
                let (c, p) = (r.call.as_ref()?, r.put.as_ref()?);
                Some(StrikeQuote {
                    strike: r.strike,
                    call_bid: c.bid,
                    call_ask: c.ask,
                    put_bid: p.bid,
                    put_ask: p.ask,
                })
            })
            .collect()
    }
    /// Oldest receive time of the captured legs.
    pub fn oldest(&self) -> Option<i64> {
        self.legs().map(|l| l.received).min()
    }
    pub fn newest(&self) -> Option<i64> {
        self.legs().map(|l| l.received).max()
    }
    pub fn legs(&self) -> impl Iterator<Item = &Leg> {
        self.rows
            .iter()
            .flat_map(|r| r.call.iter().chain(r.put.iter()))
    }
    pub fn row(&self, strike: f64) -> Option<&StrikeRow> {
        self.rows.iter().find(|r| r.strike == strike)
    }
}

/// Forward, smile and 0.5-delta volatility of one chain.
#[derive(Clone, Debug)]
pub struct Surface {
    pub forward: vol::Forward,
    pub smile: Smile,
    pub half_delta: vol::SmileVol,
}

impl Surface {
    pub fn build(chain: &Chain, rate: f64, years: f64) -> Result<Self, String> {
        let quotes = chain.quotes();
        let discount = (-rate * years).exp();
        let forward = vol::parity_forward(&quotes, discount).map_err(|e| format!("{e:#}"))?;
        let curve = Curve {
            spot: chain.spot,
            forward: forward.value,
            rate,
            years,
        };
        let smile = Smile::from_quotes(curve, &quotes);
        if smile.points.len() < 2 {
            return Err("weniger als zwei Strikes mit gültiger IV".into());
        }
        let half_delta = smile
            .at_half_delta()
            .ok_or("0,5-Delta-IV nicht bestimmbar")?;
        if half_delta.extrapolated {
            return Err("0,5-Delta-Strike außerhalb der erfassten Strikes".into());
        }
        Ok(Self {
            forward,
            smile,
            half_delta,
        })
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct HedgeQuote {
    pub symbol: String,
    pub local: String,
    pub id: i32,
    /// Index points or shares per contract: 5 for MES, 1 for SPY.
    pub multiplier: f64,
    pub last_trade: Option<NaiveDate>,
    pub bid: f64,
    pub ask: f64,
    pub received: i64,
    pub realtime: bool,
}

impl HedgeQuote {
    pub fn mid(&self) -> f64 {
        (self.bid + self.ask) / 2.
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Reference {
    pub symbol: String,
    pub last: Option<f64>,
    pub received: i64,
    pub realtime: bool,
    pub history: Vec<(NaiveDate, f64)>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Capture {
    pub started: i64,
    pub finished: i64,
    pub frozen: bool,
    pub weights_as_of: Option<NaiveDate>,
    /// SPX first, then the correlation set in weight order (failed names included).
    pub chains: Vec<Chain>,
    pub spy: Option<HedgeQuote>,
    pub mes: Option<HedgeQuote>,
    pub references: Vec<Reference>,
    pub issues: Vec<Issue>,
    /// Names barred from the basket by the earnings check, with the reason.
    #[serde(default)]
    pub blocked: BTreeMap<String, String>,
    /// Checksum of the earnings file in force at the scan.
    #[serde(default)]
    pub earnings_checksum: Option<String>,
}

impl Capture {
    pub fn index(&self) -> Option<&Chain> {
        self.chains.first().filter(|c| c.symbol == "SPX")
    }
    pub fn chain(&self, symbol: &str) -> Option<&Chain> {
        self.chains.iter().find(|c| c.symbol == symbol)
    }
    pub fn reference(&self, symbol: &str) -> Option<&Reference> {
        self.references.iter().find(|r| r.symbol == symbol)
    }
}

/// Strikes to quote first: the `n` listed strikes nearest to `forward`.
pub fn nearest(listed: &[f64], forward: f64, n: usize) -> Vec<f64> {
    let mut v = listed.to_vec();
    v.sort_by(|a, b| (a - forward).abs().total_cmp(&(b - forward).abs()));
    v.truncate(n);
    v.sort_by(|a, b| a.total_cmp(b));
    v
}

/// Strikes around `center`, the estimated 0.5-delta strike, when the quoted
/// range does not reach it: the `n` listed strikes nearest to it within
/// ±`band`, without those already quoted. On 16.12.2026 SPX stood 1.2 %
/// above the previous close the first strikes were centred on; one strike
/// per side and round did not reach the 0.5-delta strike within the budget.
pub fn recenter(listed: &[f64], quoted: &[f64], center: f64, n: usize, band: f64) -> Vec<f64> {
    let near: Vec<f64> = listed
        .iter()
        .copied()
        .filter(|k| (k / center - 1.).abs() <= band)
        .collect();
    nearest(&near, center, n)
        .into_iter()
        .filter(|k| !quoted.contains(k))
        .collect()
}

/// The next strikes to add when the quoted range does not bracket the
/// 0.5-delta strike: one more strike on each side, within ±`band` of the forward.
pub fn widen(listed: &[f64], quoted: &[f64], forward: f64, band: f64) -> Vec<f64> {
    let lo = quoted.iter().copied().fold(f64::MAX, f64::min);
    let hi = quoted.iter().copied().fold(f64::MIN, f64::max);
    let below = listed
        .iter()
        .copied()
        .filter(|k| *k < lo && *k >= forward * (1. - band))
        .fold(None, |m: Option<f64>, k| Some(m.map_or(k, |m| m.max(k))));
    let above = listed
        .iter()
        .copied()
        .filter(|k| *k > hi && *k <= forward * (1. + band))
        .fold(None, |m: Option<f64>, k| Some(m.map_or(k, |m| m.min(k))));
    below.into_iter().chain(above).collect()
}

/// Listed strike nearest to each wing moneyness, excluding strikes already quoted.
pub fn wing_strikes(listed: &[f64], forward: f64, quoted: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = WINGS
        .iter()
        .filter_map(|m| {
            let target = forward * m;
            listed
                .iter()
                .copied()
                .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
        })
        .filter(|k| !quoted.contains(k))
        .collect();
    out.sort_by(|a, b| a.total_cmp(b));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strike_search_helpers() {
        let listed: Vec<f64> = (60..=140).map(|k| k as f64 * 5.).collect();
        let n = nearest(&listed, 502., 7);
        assert_eq!(n, vec![485., 490., 495., 500., 505., 510., 515.]);
        let w = widen(&listed, &n, 502., 0.08);
        assert_eq!(w, vec![480., 520.]);
        // Nothing beyond the ±8 % band.
        let wide: Vec<f64> = (93..=108).map(|k| k as f64 * 5.).collect();
        assert!(widen(&listed, &wide, 502., 0.08).is_empty());
        let wings = wing_strikes(&listed, 500., &n);
        assert_eq!(wings, vec![425., 450., 475., 525., 550., 575.]);
    }

    #[test]
    fn the_search_reaches_the_half_delta_strike_after_a_large_move() {
        // SPXW on 16.12.2026, 21:30: 5-point strikes, first strikes around the
        // previous close 6893.46, forward near 6995, IV 20 %, 30 days left.
        let listed: Vec<f64> = (0..=200).map(|i| 6500. + 5. * i as f64).collect();
        let round: Vec<f64> = listed.iter().copied().filter(|k| k % 25. == 0.).collect();
        let mut quoted = nearest(&listed, 6893.46, 9);
        quoted.extend(nearest(&round, 6893.46, 6));
        quoted.sort_by(f64::total_cmp);
        quoted.dedup();
        let center = 6995. * (0.5 * 0.2_f64.powi(2) * 30. / 365.).exp();
        let reached = |q: &[f64]| q.iter().any(|k| *k <= center) && q.iter().any(|k| *k >= center);
        // Before: one strike per side and round, at most 24 strikes. The
        // search stopped at 6975, as in scan 6.
        let mut old = quoted.clone();
        while !reached(&old) {
            let extra = widen(&listed, &old, 6995., 0.08);
            if extra.is_empty() || old.len() + extra.len() > 24 {
                break;
            }
            old.extend(extra);
        }
        assert!(!reached(&old));
        assert_eq!(old.iter().copied().fold(f64::MIN, f64::max), 6975.);
        // Now: one jump to the strikes nearest the estimated 0.5-delta strike.
        let extra = recenter(&listed, &quoted, center, 9, 0.08);
        assert_eq!(extra.len(), 9);
        assert!(quoted.len() + extra.len() <= 24);
        quoted.extend(extra);
        assert!(reached(&quoted));
        // Already quoted strikes and strikes beyond the band are left out.
        assert!(recenter(&listed, &quoted, center, 9, 0.08).is_empty());
        assert!(recenter(&listed, &[], 9000., 9, 0.08).is_empty());
    }
}
