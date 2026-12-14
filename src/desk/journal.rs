//! Observed live packets and failed requests for the active model.
//! Never interpolate a missing packet or infer exposure between observations.
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::America::New_York;
use dispersion::report::Report;
use std::{collections::VecDeque, sync::Arc};

// At the normal eight-second cadence even a full 6.5-hour session has
// fewer than 3,000 polls. Keep a bound for repeated manual refreshes.
const LIMIT: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Model,
    Monitor,
    Manual,
}

impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "Modellstart",
            Self::Monitor => "Monitor",
            Self::Manual => "Kurse laden",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub oldest: i64,
    pub latest: i64,
    pub pct: f64,
    pub usd: f64,
    pub index: f64,
    pub stress: f64,
    pub band: f64,
    pub inside: bool,
    pub gap: bool,
}

impl Sample {
    pub fn skew(self) -> i64 {
        self.latest.saturating_sub(self.oldest)
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub at: i64,
    pub origin: Origin,
    pub data: Result<Sample, Arc<str>>,
}

#[derive(Default, Debug)]
pub struct Totals {
    pub valid: usize,
    pub inside: usize,
    pub failed: usize,
    pub gaps: usize,
    pub recovered: usize,
    pub max_skew: i64,
    pub max_abs: f64,
}

#[derive(Default, Clone, Debug)]
pub struct Journal {
    pub date: Option<NaiveDate>,
    pub events: VecDeque<Event>,
    pub dropped: usize,
}

impl Journal {
    fn append(&mut self, e: Event) {
        let Some(t) = DateTime::<Utc>::from_timestamp(e.at, 0) else {
            return;
        };
        let day = t.with_timezone(&New_York).date_naive();
        if self.date != Some(day) {
            self.events.clear();
            self.dropped = 0;
            self.date = Some(day);
        }
        if self.events.len() == LIMIT {
            self.events.pop_front();
            self.dropped += 1;
        }
        self.events.push_back(e);
    }

    pub(super) fn record(&mut self, origin: Origin, r: &Report, tolerance: f64, gap: bool) {
        let b = &r.book;
        self.append(Event {
            at: r.latest,
            origin,
            data: Ok(Sample {
                oldest: r.oldest,
                latest: r.latest,
                pct: b.pct,
                usd: b.residual,
                index: b.index,
                stress: b.stress,
                band: b.index.abs() * tolerance / 100.,
                inside: b.pct.abs() <= tolerance,
                gap,
            }),
        });
    }

    pub(super) fn failure(&mut self, origin: Origin, at: i64, reason: &str) {
        self.append(Event {
            at,
            origin,
            data: Err(Arc::from(reason)),
        });
    }

    pub fn totals(&self) -> Totals {
        let mut v = Totals::default();
        let mut prior_error = false;
        for e in &self.events {
            match &e.data {
                Ok(q) => {
                    v.gaps += usize::from(v.valid > 0 && q.gap);
                    v.valid += 1;
                    v.inside += usize::from(q.inside);
                    v.recovered += usize::from(prior_error);
                    v.max_skew = v.max_skew.max(q.skew());
                    v.max_abs = v.max_abs.max(q.pct.abs());
                    prior_error = false;
                }
                Err(_) => {
                    v.failed += 1;
                    prior_error = true;
                }
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn overnight_boundary_is_in_new_york_not_utc_and_memory_is_bounded() {
        let before = Utc
            .with_ymd_and_hms(2026, 12, 14, 23, 58, 0)
            .unwrap()
            .timestamp();
        let mut v = Journal::default();
        for _ in 0..=LIMIT {
            v.failure(Origin::Monitor, before, "Ausfall");
        }
        v.failure(Origin::Manual, before + 300, "Später Abruf");
        assert_eq!(v.events.len(), LIMIT);
        assert_eq!(v.dropped, 2);
        assert_eq!(v.totals().failed, LIMIT);
        v.failure(Origin::Monitor, before + 86_400, "Neue Sitzung");
        assert_eq!(v.dropped, 0);
        assert_eq!(v.events.len(), 1);
    }
}
