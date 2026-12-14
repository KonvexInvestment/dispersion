//! Data quality of IB's daily implied volatility (`OPTION_IMPLIED_VOLATILITY`).
//!
//! Since October 2026 IB's daily IV sits several vol points too low on days
//! with SPX −1.5 % or worse, and IB does not correct old days. Where Cboe
//! publishes a volatility index for the same underlying, the spread between
//! IB's IV and that index exposes such days: a day is flagged when the spread
//! leaves its rolling median of the previous 63 days by more than three
//! scaled median absolute deviations. Names without a reference fall back to
//! a calendar rule that drops every day with SPX −1.5 % or worse since
//! 1 October 2026. The calendar rule is a cautious exclusion, externally
//! backed for three names only.
use crate::capture::Capture;
use chrono::NaiveDate;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// IB symbol and the Cboe volatility index of the same underlying.
pub const PAIRS: [(&str, &str); 6] = [
    ("SPX", "VIX"),
    ("AAPL", "VXAPL"),
    ("AMZN", "VXAZN"),
    ("GOOGL", "VXGOG"),
    ("GS", "VXGS"),
    ("IBM", "VXIBM"),
];
/// Previous trading days in the rolling median and MAD.
pub const WINDOW: usize = 63;
pub const THRESHOLD: f64 = 3.;
/// Consistency constant of the MAD for normal data.
pub const MAD_SCALE: f64 = 1.4826;
/// Lower bound of the MAD in vol points.
pub const MAD_FLOOR: f64 = 0.25;
/// SPX close-to-close return at or below which the calendar rule drops a day.
pub const CALENDAR_DROP: f64 = -0.015;

/// First day of the known IB data fault.
pub fn fault_start() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()
}

#[derive(Clone, Debug, Serialize)]
pub struct Flag {
    pub date: NaiveDate,
    /// IB IV minus reference, vol points.
    pub spread: f64,
    /// Deviation from the rolling median, vol points.
    pub deviation: f64,
    pub limit: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub symbol: String,
    pub reference: String,
    /// Days with both series.
    pub days: usize,
    pub flags: Vec<Flag>,
    /// Tested days before the fault start and flags among them (false alarms
    /// if the fault began in October).
    pub tested_before: usize,
    pub flagged_before: usize,
}

impl Check {
    pub fn false_alarm_rate(&self) -> Option<f64> {
        (self.tested_before > 0).then(|| self.flagged_before as f64 / self.tested_before as f64)
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.
    }
}

/// Flags days whose spread between IB IV (decimal) and the reference index
/// (vol points) leaves the rolling band. Days before a full window are not
/// tested.
pub fn check(
    symbol: &str,
    reference: &str,
    ivs: &[(NaiveDate, f64)],
    refs: &[(NaiveDate, f64)],
) -> Check {
    let r: BTreeMap<_, _> = refs.iter().copied().collect();
    let spread: Vec<(NaiveDate, f64)> = ivs
        .iter()
        .filter_map(|(d, v)| r.get(d).map(|x| (*d, 100. * v - x)))
        .collect();
    let start = fault_start();
    let mut flags = vec![];
    let (mut tested_before, mut flagged_before) = (0, 0);
    for i in WINDOW..spread.len() {
        let mut w: Vec<f64> = spread[i - WINDOW..i].iter().map(|x| x.1).collect();
        let m = median(&mut w);
        let mut dev: Vec<f64> = w.iter().map(|v| (v - m).abs()).collect();
        let mad = median(&mut dev);
        let limit = THRESHOLD * MAD_SCALE * mad.max(MAD_FLOOR);
        let (date, s) = spread[i];
        let hit = (s - m).abs() > limit;
        if date < start {
            tested_before += 1;
            flagged_before += usize::from(hit);
        }
        if hit {
            flags.push(Flag {
                date,
                spread: s,
                deviation: s - m,
                limit,
            });
        }
    }
    Check {
        symbol: symbol.into(),
        reference: reference.into(),
        days: spread.len(),
        flags,
        tested_before,
        flagged_before,
    }
}

/// Days since the fault start with an SPX close-to-close return at or below
/// −1.5 %.
pub fn calendar_days(spx: &[(NaiveDate, f64)]) -> BTreeSet<NaiveDate> {
    let start = fault_start();
    spx.windows(2)
        .filter(|w| w[1].0 >= start && w[1].1 / w[0].1 - 1. <= CALENDAR_DROP)
        .map(|w| w[1].0)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Basis {
    /// Flags against a Cboe index.
    Reference,
    /// Calendar rule, no reference available.
    Calendar,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Quality {
    pub checks: Vec<Check>,
    pub calendar: BTreeSet<NaiveDate>,
}

impl Quality {
    pub fn from_capture(c: &Capture) -> Self {
        let checks = PAIRS
            .iter()
            .filter_map(|(sym, idx)| {
                let chain = c.chain(sym)?;
                let r = c.reference(idx)?;
                (!r.history.is_empty() && !chain.ivs.is_empty())
                    .then(|| check(sym, idx, &chain.ivs, &r.history))
            })
            .collect();
        let calendar = c.index().map_or_else(BTreeSet::new, |x| calendar_days(&x.closes));
        Self { checks, calendar }
    }

    pub fn check(&self, symbol: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.symbol == symbol)
    }

    /// Days to drop from a symbol's IV series and how they were found.
    pub fn excluded(&self, symbol: &str) -> (BTreeSet<NaiveDate>, Basis) {
        match self.check(symbol) {
            Some(c) => (c.flags.iter().map(|f| f.date).collect(), Basis::Reference),
            None => (self.calendar.clone(), Basis::Calendar),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(i: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() + chrono::Days::new(i as u64)
    }

    #[test]
    fn a_planted_five_point_bias_is_flagged_and_a_quiet_spread_is_not() {
        // Spread wobbles ±0.4 pts deterministically; day 100 is 5 pts low.
        let refs: Vec<_> = (0..120).map(|i| (day(i), 25.)).collect();
        let ivs: Vec<_> = (0..120)
            .map(|i| {
                let wobble = 0.4 * ((i * 7 % 11) as f64 / 5. - 1.);
                let bias = if i == 100 { -5. } else { 0. };
                (day(i), (25. + wobble + bias) / 100.)
            })
            .collect();
        let c = check("AMZN", "VXAZN", &ivs, &refs);
        assert_eq!(c.days, 120);
        assert_eq!(c.flags.len(), 1);
        assert_eq!(c.flags[0].date, day(100));
        assert!((c.flags[0].deviation + 5.).abs() < 0.5);
    }

    #[test]
    fn calendar_rule_only_counts_drops_since_october() {
        let d = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let spx = [
            (d(9, 29), 100.),
            (d(9, 30), 97.),
            (d(10, 1), 95.5),
            (d(10, 2), 95.),
            (d(10, 5), 93.5),
        ];
        let days = calendar_days(&spx);
        assert_eq!(
            days.into_iter().collect::<Vec<_>>(),
            vec![d(10, 1), d(10, 5)]
        );
    }
}
