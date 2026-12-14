//! A scan is atomic. Only qualified, complete pairs enter the analytical universe.
use anyhow::{Result, ensure};
use chrono::{Datelike, Days, NaiveDate, Utc, Weekday};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MULT: f64 = 100.;
pub fn today() -> NaiveDate {
    Utc::now().with_timezone(&New_York).date_naive()
}
pub fn default_expiry(day: NaiveDate) -> NaiveDate {
    // Third Friday is a search target. IB must actually list both series.
    (21..=60)
        .map(|d| day + Days::new(d))
        .find(|x| x.weekday() == Weekday::Fri && (15..=21).contains(&x.day()))
        .unwrap()
}
pub fn valid_symbol(s: &str) -> bool {
    matches!(s, "BRK B" | "BF B")
        || (1..=6).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_uppercase())
}
pub fn option_class(s: &str) -> &str {
    match s {
        "SPX" => "SPXW",
        "BRK B" => "BRKB",
        "BF B" => "BFB",
        _ => s,
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Day {
    pub date: NaiveDate,
    pub close: f64,
    pub iv: f64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Leg {
    pub id: i32,
    pub local: String,
    pub oi: u32,
    pub bid: f64,
    pub ask: f64,
    pub iv: f64,
    pub delta: f64,
    pub gamma: f64,
    pub theta: f64,
    pub vega: f64,
    pub spot: f64,
    pub model: f64,
    pub received: i64,
}
impl Leg {
    pub fn valid(&self, call: bool) -> bool {
        self.id > 0
            && self.received > 0
            && self.vega >= 1e-8
            && self.spot >= 0.01
            && [
                self.bid, self.ask, self.model, self.spot, self.vega, self.gamma, self.iv,
            ]
            .iter()
            .all(|&x| x > 0. && x < 1e6)
            && self.ask > self.bid
            && self.iv < 5.
            && self.theta.abs() < 10000.
            && self.delta.abs() <= 1.
            && if call {
                self.delta > 0.
            } else {
                self.delta < 0.
            }
    }
    pub fn mid(&self) -> f64 {
        (self.bid + self.ask) / 2.
    }
    pub fn spread(&self) -> f64 {
        (self.ask - self.bid) / self.mid()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Pair {
    pub symbol: String,
    pub sector: String,
    pub class: String,
    pub expiry: NaiveDate,
    pub strike: f64,
    pub call: Leg,
    pub put: Leg,
    pub frozen: bool,
    pub history: Vec<Day>,
    pub oi_time: i64,
    pub strikes_checked: usize,
}
impl Pair {
    pub fn spot(&self) -> f64 {
        (self.call.spot + self.put.spot) * 0.5
    }
    pub fn iv(&self) -> f64 {
        (self.call.iv + self.put.iv) * 0.5
    }
    pub fn oi(&self) -> u32 {
        self.call.oi.min(self.put.oi)
    }
    pub fn spread(&self) -> f64 {
        self.call.spread().max(self.put.spread())
    }
    pub fn vega(&self) -> f64 {
        MULT * (self.call.vega + self.put.vega)
    }
    pub fn delta(&self) -> f64 {
        MULT * (self.call.delta + self.put.delta)
    }
    pub fn gamma(&self) -> f64 {
        MULT * (self.call.gamma + self.put.gamma)
    }
    pub fn theta(&self) -> f64 {
        MULT * (self.call.theta + self.put.theta)
    }
    pub fn oldest(&self) -> i64 {
        self.call.received.min(self.put.received)
    }
    pub fn validate(&self) -> Result<()> {
        self.validate_mark()?;
        ensure!(self.oi() > 0, "Kein beidseitiges Open Interest");
        Ok(())
    }
    // For pinned positions a zero on the correct right is a measured liquidity
    // failure. A missing OI tick never produces a mark in the first place.
    pub(crate) fn validate_mark(&self) -> Result<()> {
        ensure!(valid_symbol(&self.symbol), "Kürzel ungültig");
        ensure!(
            self.class == option_class(&self.symbol),
            "Falsche Optionsklasse"
        );
        ensure!(
            self.call.valid(true) && self.put.valid(false) && self.call.id != self.put.id,
            "Ungültige Optionsdaten"
        );
        ensure!(self.oi_time > 0, "Open Interest fehlt");
        ensure!(
            (self.call.spot / self.put.spot - 1.).abs() < 0.005,
            "Abweichende Basiswerte im Paar"
        );
        ensure!(self.strike > 0. && self.strike < 1e6, "Ungültiger Strike");
        ensure!(
            self.history.len() >= 101
                && self.history.windows(2).all(|v| v[0].date < v[1].date)
                && self
                    .history
                    .iter()
                    .all(|d| d.iv > 0. && d.iv < 5. && d.close > 0. && d.close < 1e6),
            "Unzureichende Historie"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Issue {
    pub symbol: String,
    pub reason: String,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Session {
    pub open: i64,
    pub close: i64,
}
impl Session {
    pub fn contains(self, now: i64) -> bool {
        (self.open..self.close).contains(&now)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Snapshot {
    pub version: i32,
    pub port: u16,
    pub expiry: NaiveDate,
    pub captured: i64,
    pub total: usize,
    pub frozen: bool,
    pub pairs: Vec<Pair>,
    pub issues: Vec<Issue>,
    #[serde(default)]
    pub sessions: Vec<Session>,
    /// 0 for scans of version 0.3 (no field), 2 since 0.4.
    #[serde(default)]
    pub schema: u32,
    /// Raw chains, series, hedge quotes and references of a schema-2 scan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture: Option<Box<crate::capture::Capture>>,
    /// Synthetic demo state from examples/demo.rs: opens offline only and
    /// carries the mark in the window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub demo: bool,
}
impl Snapshot {
    pub fn is_open(&self, now: i64) -> bool {
        self.sessions.iter().any(|s| s.contains(now))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=506).contains(&self.total) && self.pairs.len() <= self.total && self.captured > 0,
            "Ungültige Aufnahmegröße oder Zeit"
        );
        ensure!(
            self.sessions
                .iter()
                .all(|s| s.close > s.open && s.close.saturating_sub(s.open) <= 86400)
                && self.sessions.windows(2).all(|s| s[0].close <= s[1].open),
            "Ungültige IB-Handelszeit"
        );
        ensure!(
            self.pairs.first().is_some_and(|p| p.symbol == "SPX"),
            "SPXW fehlt"
        );
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        for p in &self.pairs {
            p.validate()?;
            ensure!(
                p.oi_time <= self.captured
                    && p.call.received <= self.captured
                    && p.put.received <= self.captured,
                "Zeitstempel liegt nach dem Scan"
            );
            ensure!(
                p.expiry == self.expiry && p.frozen == self.frozen,
                "Verfall oder Datenmodus inkonsistent"
            );
            ensure!(
                names.insert(&p.symbol) && ids.insert(p.call.id) && ids.insert(p.put.id),
                "Doppelter Kontrakt"
            );
        }
        Ok(())
    }
}

/// Raw scanner output of the command-line examples. The app checkpoint
/// `local/latest.json` is written by the app alone, after an explicit acceptance.
pub const SCAN_FILE: &str = "local/scan.json";

impl Snapshot {
    /// Atomic write next to `path`.
    pub fn save_to(&self, path: &std::path::Path) -> Result<()> {
        self.validate()?;
        let dir = path.parent().unwrap_or(std::path::Path::new("."));
        std::fs::create_dir_all(dir)?;
        let temp = dir.join(format!("scan-{}.tmp", std::process::id()));
        std::fs::write(&temp, serde_json::to_vec(self)?)?;
        std::fs::rename(temp, path)?;
        Ok(())
    }
    pub fn load_from(path: &std::path::Path) -> Result<Self> {
        let v: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        v.validate()?;
        Ok(v)
    }
    /// Read-only access to the app checkpoint.
    pub fn load() -> Result<Self> {
        Self::load_from(std::path::Path::new("local/latest.json"))
    }
}
