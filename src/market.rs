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
pub const DEFAULT_UNIVERSE: &str = include_str!("../universe.txt");
pub fn universe_text() -> Result<String> {
    match std::fs::read_to_string("local/universe.txt") {
        Ok(v) => Ok(v),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DEFAULT_UNIVERSE.to_owned()),
        Err(e) => Err(e.into()),
    }
}
pub fn universe() -> Result<Vec<(String, String)>> {
    parse_universe(&universe_text()?)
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
// Recognize the IBKR ticker file forms with explicit US stock symbols.
// Reject options, bare contract IDs and currencies we cannot represent.
fn stock_record(line: &str, number: usize) -> Result<&str> {
    if !line.contains(',') {
        return Ok(line);
    }
    let fields = line
        .split(',')
        .map(|s| {
            let s = s.trim();
            s.strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(s)
                .trim()
        })
        .collect::<Vec<_>>();
    let (symbol, venue) = match fields.as_slice() {
        ["SYM", symbol, exchange] => (*symbol, *exchange),
        ["DES", symbol, "STK", exchange, more @ ..]
            if more.len() <= 4 && more.iter().all(|v| v.is_empty()) =>
        {
            (*symbol, *exchange)
        }
        ["CON", ..] => anyhow::bail!(
            "Zeile {number}. Für den Aktienscan sind Symbole erforderlich. Eine ConID-Liste wird in TWS geöffnet."
        ),
        _ => {
            anyhow::bail!("Zeile {number}. TWS-Zeile mit SYM oder DES für eine US-Aktie erwartet.")
        }
    };
    ensure!(
        matches!(
            venue,
            "SMART" | "NYSE" | "NASDAQ" | "ARCA" | "ISLAND" | "BATS" | "AMEX" | "NYSEARCA"
        ),
        "Zeile {number}. US-Börse oder SMART erwartet."
    );
    ensure!(
        valid_symbol(symbol) || matches!(symbol, "BRK.B" | "BF.B" | "BRK-B" | "BF-B"),
        "Zeile {number}. Ungültiges TWS-Aktienkürzel."
    );
    Ok(symbol)
}

/// A symbol on its own requests the sector from IB ContractDetails.industry.
/// Grouped input preserves the user's own sector taxonomy. Do not mix the two.
pub fn parse_universe(source: &str) -> Result<Vec<(String, String)>> {
    ensure!(source.len() <= 65_536, "Aktienliste größer als 64 KiB");
    let mut seen = BTreeSet::new();
    let mut out = vec![("SPX".into(), "Index".into())];
    let mut automatic = None;
    for (i, line) in source.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let line = stock_record(line, i + 1)?;
        let mut parts = line.split_whitespace();
        let first = parts.next().unwrap();
        let single = parts.clone().next().is_none() || matches!(line, "BRK B" | "BF B");
        if single
            && seen.is_empty()
            && (line.eq_ignore_ascii_case("symbol") || line.eq_ignore_ascii_case("ticker"))
        {
            continue;
        }
        ensure!(
            automatic.get_or_insert(single) == &single,
            "Zeile {}. Entweder ein Kürzel je Zeile oder durchgehend Sektorgruppen verwenden.",
            i + 1
        );
        let sector = if single { "" } else { first };
        ensure!(
            sector.chars().count() <= 40
                && sector
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '&' | '/')),
            "Ungültiger Sektor in Zeile {}",
            i + 1
        );
        let names = if single { vec![line] } else { parts.collect() };
        for raw in names {
            let ticker = raw.to_ascii_uppercase();
            let sym = match ticker.as_str() {
                "BRK.B" | "BRK-B" | "BRKB" => "BRK B",
                "BF.B" | "BF-B" | "BFB" => "BF B",
                other => other,
            };
            ensure!(
                valid_symbol(sym) && sym != "SPX" && seen.insert(sym.to_string()),
                "Zeile {}. Kürzel ungültig oder doppelt: {sym}",
                i + 1
            );
            out.push((sym.to_string(), sector.to_string()));
        }
    }
    ensure!(
        (10..=505).contains(&seen.len()),
        "10–505 Aktien erforderlich"
    );
    Ok(out)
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
