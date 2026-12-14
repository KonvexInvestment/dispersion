//! Inputs the user imports from files: index weights and earnings dates.
//!
//! The app has no internet access of its own. Index weights come from the SPY
//! holdings file of State Street (xlsx) or a CSV `as_of,ticker,weight_pct`.
//! Earnings dates come from a CSV the user maintains with two sources of
//! separate provenance per symbol. Neither file is part of the repository.
use crate::market::valid_symbol;
use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

/// File names inside the data folder `local/`.
pub const WEIGHTS_FILE: &str = "weights.json";
pub const EARNINGS_FILE: &str = "earnings.csv";
pub const DATA_DIR: &str = "local";
/// Members of the correlation set, as in the Cboe implied correlation indices.
pub const TOP: usize = 50;
/// Weights older than this block the signal.
pub const MAX_WEIGHT_AGE_DAYS: i64 = 10;
/// An earnings row older than this counts as unchecked.
pub const MAX_CHECK_AGE_DAYS: i64 = 7;

/// IB form of a ticker from an index file: `BRK.B` → `BRK B`.
pub fn ib_symbol(ticker: &str) -> Option<String> {
    let t = ticker.trim().to_ascii_uppercase();
    let t = match t.as_str() {
        "BRK.B" | "BRK-B" | "BRK/B" | "BRKB" | "BRK B" => "BRK B".to_string(),
        "BF.B" | "BF-B" | "BF/B" | "BFB" | "BF B" => "BF B".to_string(),
        other => other.to_string(),
    };
    valid_symbol(&t).then_some(t)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Weight {
    pub symbol: String,
    /// Percent of the fund, as published.
    pub pct: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Weights {
    pub as_of: NaiveDate,
    pub source: String,
    /// Sorted by weight, largest first.
    pub rows: Vec<Weight>,
}

impl Weights {
    fn new(as_of: NaiveDate, source: String, raw: Vec<(String, f64)>) -> Result<Self> {
        let mut seen = BTreeMap::new();
        for (ticker, pct) in raw {
            let Some(symbol) = ib_symbol(&ticker) else {
                continue;
            };
            ensure!(
                pct.is_finite() && pct > 0. && pct < 100.,
                "Gewicht für {symbol} ungültig"
            );
            ensure!(
                seen.insert(symbol.clone(), pct).is_none(),
                "{symbol} kommt nach der Normalisierung doppelt vor"
            );
        }
        let mut rows: Vec<Weight> = seen
            .into_iter()
            .map(|(symbol, pct)| Weight { symbol, pct })
            .collect();
        rows.sort_by(|a, b| b.pct.total_cmp(&a.pct).then(a.symbol.cmp(&b.symbol)));
        let w = Self {
            as_of,
            source,
            rows,
        };
        w.validate()?;
        Ok(w)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.rows.len() >= 400,
            "Nur {} Aktien in der Gewichtsdatei, mindestens 400 erwartet",
            self.rows.len()
        );
        let sum: f64 = self.rows.iter().map(|r| r.pct).sum();
        ensure!(
            (95.0..=101.0).contains(&sum),
            "Gewichte summieren sich auf {sum:.2} %, erwartet 95–101 %"
        );
        ensure!(
            self.rows.windows(2).all(|w| w[0].pct >= w[1].pct),
            "Gewichte nicht absteigend sortiert"
        );
        Ok(())
    }

    /// The SPY holdings workbook of State Street.
    pub fn from_xlsx(path: &Path) -> Result<Self> {
        use calamine::{Data, Reader, Xlsx, open_workbook};
        let mut book: Xlsx<_> = open_workbook(path).context("Excel-Datei nicht lesbar")?;
        let sheet = book
            .sheet_names()
            .first()
            .cloned()
            .context("Excel-Datei ohne Tabellenblatt")?;
        let range = book.worksheet_range(&sheet)?;
        let text = |c: &Data| match c {
            Data::String(s) => s.trim().to_string(),
            Data::Float(f) => f.to_string(),
            Data::Int(i) => i.to_string(),
            _ => String::new(),
        };
        let mut as_of = None;
        let mut columns = None;
        let mut raw = vec![];
        for row in range.rows() {
            let cells: Vec<String> = row.iter().map(text).collect();
            if let Some(first) = cells.first()
                && first.starts_with("Holdings:")
            {
                let value = cells.get(1).cloned().unwrap_or_default();
                let date = value.trim_start_matches("As of").trim();
                as_of = Some(
                    NaiveDate::parse_from_str(date, "%d-%b-%Y")
                        .with_context(|| format!("Stichtag „{value}“ nicht lesbar"))?,
                );
                continue;
            }
            if columns.is_none() {
                let ticker = cells.iter().position(|c| c == "Ticker");
                let weight = cells.iter().position(|c| c == "Weight");
                if let (Some(t), Some(w)) = (ticker, weight) {
                    columns = Some((t, w));
                }
                continue;
            }
            let (t, w) = columns.unwrap();
            let (Some(ticker), Some(weight)) = (cells.get(t), cells.get(w)) else {
                continue;
            };
            if let Ok(pct) = weight.parse::<f64>()
                && !ticker.is_empty()
            {
                raw.push((ticker.clone(), pct));
            }
        }
        ensure!(columns.is_some(), "Spalten „Ticker“ und „Weight“ fehlen");
        let as_of = as_of.context("Stichtag „Holdings: As of …“ fehlt")?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::new(as_of, format!("SPY-Bestand {name}"), raw)
    }

    /// CSV with header `as_of,ticker,weight_pct` and one date for all rows.
    pub fn from_csv(text: &str, source: &str) -> Result<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let header = lines.next().context("Leere Datei")?;
        ensure!(
            split(header).iter().map(|s| s.as_str()).eq(["as_of", "ticker", "weight_pct"]),
            "Kopfzeile as_of,ticker,weight_pct erwartet"
        );
        let mut as_of = None;
        let mut raw = vec![];
        for (i, line) in lines.enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let f = split(line);
            ensure!(f.len() == 3, "Zeile {}: drei Felder erwartet", i + 2);
            let date = NaiveDate::parse_from_str(&f[0], "%Y-%m-%d")
                .with_context(|| format!("Zeile {}: Datum", i + 2))?;
            ensure!(
                *as_of.get_or_insert(date) == date,
                "Zeile {}: abweichender Stichtag",
                i + 2
            );
            let pct: f64 = f[2]
                .parse()
                .with_context(|| format!("Zeile {}: Gewicht", i + 2))?;
            raw.push((f[1].clone(), pct));
        }
        Self::new(as_of.context("Keine Zeilen")?, source.into(), raw)
    }

    pub fn age_days(&self, today: NaiveDate) -> i64 {
        (today - self.as_of).num_days()
    }

    /// The correlation set: the `TOP` largest members, GOOG and GOOGL separately.
    pub fn top(&self) -> &[Weight] {
        &self.rows[..TOP.min(self.rows.len())]
    }

    pub fn load(dir: &Path) -> Result<Option<Self>> {
        match std::fs::read(dir.join(WEIGHTS_FILE)) {
            Ok(bytes) => {
                let w: Self = serde_json::from_slice(&bytes).context("Gewichtsdatei beschädigt")?;
                w.validate()?;
                Ok(Some(w))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        self.validate()?;
        write_atomic(&dir.join(WEIGHTS_FILE), &serde_json::to_vec(self)?)
    }

    /// Import from a file chosen by the user: xlsx or csv.
    pub fn import(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "xlsx" => Self::from_xlsx(path),
            "csv" => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Self::from_csv(&std::fs::read_to_string(path)?, &format!("CSV {name}"))
            }
            _ => bail!("Erwartet wird die SPY-Bestandsdatei (.xlsx) oder eine CSV-Datei"),
        }
    }
}

/// Names for a scan: SPX first, then the correlation set in weight order.
/// Sectors come from IB contract details.
pub fn scan_names() -> Result<Vec<(String, String)>> {
    let w = Weights::load(Path::new(DATA_DIR))?.context(
        "Indexgewichte fehlen. Bitte unter „IB-Daten · Eingangsdaten“ die SPY-Bestandsdatei importieren.",
    )?;
    Ok(std::iter::once(("SPX".to_string(), "Index".to_string()))
        .chain(w.top().iter().map(|r| (r.symbol.clone(), String::new())))
        .collect())
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".import-{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Comma-separated fields with optional double quotes.
fn split(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Confirmed,
    Estimated,
    NoneBefore,
    Released,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Timing {
    Bmo,
    Amc,
    Unk,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Earning {
    pub symbol: String,
    pub coverage_until: Option<NaiveDate>,
    pub status: Status,
    pub date: Option<NaiveDate>,
    pub timing: Timing,
    pub source_1: String,
    pub source_2: String,
    pub checked_at: NaiveDate,
    pub notes: String,
}

/// Outcome of the earnings check for one symbol, one expiry and one day.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Check {
    /// No report until expiry, backed by two sources.
    Clear,
    /// A report falls inside the holding period.
    Event { date: NaiveDate, timing: Timing },
    /// Not established: the name may not enter a basket.
    Unchecked(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Earnings {
    pub rows: Vec<Earning>,
    /// FNV-1a of the imported file, stored with a model as its effective input.
    pub checksum: String,
}

fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

impl Earnings {
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim_start_matches('\u{feff}');
        let mut lines = text.lines();
        let header = split(lines.next().context("Leere Quartalsdatei")?);
        let expected = [
            "symbol",
            "coverage_until",
            "status",
            "date",
            "timing",
            "source_1",
            "source_2",
            "checked_at",
        ];
        ensure!(
            header.len() >= expected.len()
                && header.iter().zip(expected).all(|(a, b)| a == b)
                && header.get(8).is_none_or(|n| n == "notes"),
            "Kopfzeile {} erwartet",
            expected.join(",")
        );
        let date = |s: &str, what: &str, n: usize| -> Result<Option<NaiveDate>> {
            if s.is_empty() {
                return Ok(None);
            }
            Ok(Some(
                NaiveDate::parse_from_str(s, "%Y-%m-%d")
                    .with_context(|| format!("Zeile {n}: {what} nicht im Format JJJJ-MM-TT"))?,
            ))
        };
        let mut rows = vec![];
        for (i, line) in lines.enumerate() {
            let n = i + 2;
            if line.trim().is_empty() {
                continue;
            }
            let f = split(line);
            ensure!(
                f.len() == 8 || f.len() == 9,
                "Zeile {n}: 8 oder 9 Felder erwartet"
            );
            let symbol = ib_symbol(&f[0]).with_context(|| format!("Zeile {n}: Kürzel"))?;
            let status = match f[2].as_str() {
                "confirmed" => Status::Confirmed,
                "estimated" => Status::Estimated,
                "none_before" => Status::NoneBefore,
                "released" => Status::Released,
                "unknown" => Status::Unknown,
                other => bail!("Zeile {n}: Status „{other}“ unbekannt"),
            };
            let timing = match f[4].as_str() {
                "BMO" => Timing::Bmo,
                "AMC" => Timing::Amc,
                "UNK" | "" => Timing::Unk,
                other => bail!("Zeile {n}: Zeitpunkt „{other}“ unbekannt"),
            };
            rows.push(Earning {
                symbol,
                coverage_until: date(&f[1], "coverage_until", n)?,
                status,
                date: date(&f[3], "date", n)?,
                timing,
                source_1: f[5].clone(),
                source_2: f[6].clone(),
                checked_at: date(&f[7], "checked_at", n)?
                    .with_context(|| format!("Zeile {n}: checked_at fehlt"))?,
                notes: f.get(8).cloned().unwrap_or_default(),
            });
        }
        Ok(Self {
            rows,
            checksum: fnv(text.as_bytes()),
        })
    }

    pub fn load(dir: &Path) -> Result<Option<Self>> {
        match std::fs::read_to_string(dir.join(EARNINGS_FILE)) {
            Ok(text) => Ok(Some(Self::parse(&text)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Validates, then stores the file unchanged.
    pub fn import(path: &Path, dir: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).context("Quartalsdatei nicht lesbar")?;
        let parsed = Self::parse(&text)?;
        write_atomic(&dir.join(EARNINGS_FILE), text.as_bytes())?;
        Ok(parsed)
    }

    /// Earnings status of `symbol` for options held from `today` to `expiry`.
    pub fn check(&self, symbol: &str, today: NaiveDate, expiry: NaiveDate) -> Check {
        let rows: Vec<&Earning> = self.rows.iter().filter(|r| r.symbol == symbol).collect();
        let Some(r) = rows.first() else {
            return Check::Unchecked("kein Eintrag in der Quartalsdatei".into());
        };
        if rows.iter().any(|x| *x != *r) {
            return Check::Unchecked("widersprüchliche Einträge".into());
        }
        if r.checked_at > today {
            return Check::Unchecked("Prüfdatum liegt in der Zukunft".into());
        }
        if (today - r.checked_at).num_days() > MAX_CHECK_AGE_DAYS {
            return Check::Unchecked(format!(
                "Prüfung vom {} älter als {MAX_CHECK_AGE_DAYS} Tage",
                r.checked_at
            ));
        }
        if r.source_1.trim().is_empty()
            || r.source_2.trim().is_empty()
            || r.source_1.trim() == r.source_2.trim()
        {
            return Check::Unchecked("keine zwei getrennten Quellen".into());
        }
        let covered = r.coverage_until.is_some_and(|c| c >= expiry);
        // A report on expiry day matters unless it comes after the close.
        let inside = |d: NaiveDate| {
            d >= today && (d < expiry || (d == expiry && r.timing != Timing::Amc))
        };
        match r.status {
            Status::Unknown => Check::Unchecked("Termin unbekannt".into()),
            Status::NoneBefore => {
                if covered {
                    Check::Clear
                } else {
                    Check::Unchecked("Abdeckung endet vor dem Verfall".into())
                }
            }
            Status::Released => match r.date {
                Some(d) if d <= today && covered => Check::Clear,
                Some(d) if d <= today => Check::Unchecked(
                    "veröffentlicht, aber Abdeckung bis Verfall fehlt".into(),
                ),
                _ => Check::Unchecked("Veröffentlichung ohne gültiges Datum".into()),
            },
            Status::Confirmed | Status::Estimated => match r.date {
                None => Check::Unchecked("Termin ohne Datum".into()),
                Some(d) if d < today => Check::Unchecked(
                    "Termin verstrichen, Veröffentlichung nicht belegt (Status released)".into(),
                ),
                Some(d) if inside(d) => Check::Event {
                    date: d,
                    timing: r.timing,
                },
                Some(_) if covered => Check::Clear,
                Some(_) => Check::Unchecked("Abdeckung endet vor dem Verfall".into()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    const HEAD: &str = "symbol,coverage_until,status,date,timing,source_1,source_2,checked_at,notes\n";

    fn one(line: &str) -> Check {
        Earnings::parse(&format!("{HEAD}{line}\n"))
            .unwrap()
            .check("MU", d("2026-12-14"), d("2027-01-15"))
    }

    #[test]
    fn earnings_rules() {
        let src = "https://ir.example/a,https://calendar.example/b";
        assert_eq!(
            one(&format!("MU,2026-12-17,confirmed,2026-12-17,AMC,{src},2026-12-14,")),
            Check::Event {
                date: d("2026-12-17"),
                timing: Timing::Amc
            }
        );
        assert_eq!(
            one(&format!("MU,2027-03-18,none_before,2027-03-19,UNK,{src},2026-12-14,")),
            Check::Clear
        );
        // Coverage ends before expiry.
        assert!(matches!(
            one(&format!("MU,2027-01-10,none_before,,UNK,{src},2026-12-14,")),
            Check::Unchecked(_)
        ));
        // Expiry day: before the open counts, after the close does not, unknown counts.
        for (timing, event) in [("BMO", true), ("UNK", true), ("AMC", false)] {
            let c = one(&format!(
                "MU,2027-01-15,confirmed,2027-01-15,{timing},{src},2026-12-14,"
            ));
            assert_eq!(matches!(c, Check::Event { .. }), event, "{timing}");
            if !event {
                assert_eq!(c, Check::Clear);
            }
        }
        // Single source, identical sources, stale row, future row, unknown.
        assert!(matches!(
            one("MU,2027-03-18,none_before,,UNK,https://ir.example/a,,2026-12-14,"),
            Check::Unchecked(_)
        ));
        assert!(matches!(
            one("MU,2027-03-18,none_before,,UNK,https://a,https://a,2026-12-14,"),
            Check::Unchecked(_)
        ));
        assert!(matches!(
            one(&format!("MU,2027-03-18,none_before,,UNK,{src},2026-12-06,")),
            Check::Unchecked(_)
        ));
        assert!(matches!(
            one(&format!("MU,2027-03-18,none_before,,UNK,{src},2026-12-15,")),
            Check::Unchecked(_)
        ));
        assert!(matches!(
            one(&format!("MU,,unknown,,UNK,{src},2026-12-14,")),
            Check::Unchecked(_)
        ));
        // An estimated date that passed is not evidence of a release.
        assert!(matches!(
            one(&format!("MU,2026-12-10,estimated,2026-12-10,AMC,{src},2026-12-14,")),
            Check::Unchecked(_)
        ));
        assert_eq!(
            one(&format!("MU,2027-03-18,released,2026-12-10,AMC,{src},2026-12-14,")),
            Check::Clear
        );
        // Missing and conflicting rows.
        let e = Earnings::parse(HEAD).unwrap();
        assert!(matches!(
            e.check("MU", d("2026-12-14"), d("2027-01-15")),
            Check::Unchecked(_)
        ));
        let e = Earnings::parse(&format!(
            "{HEAD}MU,2027-03-18,none_before,,UNK,{src},2026-12-14,\nMU,2026-12-17,confirmed,2026-12-17,AMC,{src},2026-12-14,\n"
        ))
        .unwrap();
        assert!(matches!(
            e.check("MU", d("2026-12-14"), d("2027-01-15")),
            Check::Unchecked(_)
        ));
    }

    #[test]
    fn a_change_of_expiry_rechecks_coverage() {
        let src = "https://ir.example/a,https://calendar.example/b";
        let e = Earnings::parse(&format!(
            "{HEAD}JPM,2027-01-12,estimated,2027-01-13,BMO,{src},2026-12-14,\n"
        ))
        .unwrap();
        // The report after an earlier expiry does not matter; for the later expiry it does.
        assert_eq!(e.check("JPM", d("2026-12-14"), d("2027-01-08")), Check::Clear);
        assert!(matches!(
            e.check("JPM", d("2026-12-14"), d("2027-01-15")),
            Check::Event { .. }
        ));
        let e = Earnings::parse(&format!(
            "{HEAD}JPM,2027-01-12,none_before,,UNK,{src},2026-12-14,\n"
        ))
        .unwrap();
        assert_eq!(e.check("JPM", d("2026-12-14"), d("2027-01-08")), Check::Clear);
        assert_eq!(
            e.check("JPM", d("2026-12-14"), d("2027-01-15")),
            Check::Unchecked("Abdeckung endet vor dem Verfall".into())
        );
    }

    #[test]
    fn weights_csv_normalises_and_validates() {
        let mut text = String::from("as_of,ticker,weight_pct\n");
        for i in 0..450 {
            let t: String = format!("{}", (b'A' + (i / 26 % 26) as u8) as char)
                + &format!("{}", (b'A' + (i % 26) as u8) as char)
                + "X";
            text += &format!("2026-12-11,{t},{}\n", 0.19 + 0.0001 * (450 - i) as f64);
        }
        text += "2026-12-11,BRK.B,1.5\n2026-12-11,CASH_USD,0.1\n";
        let w = Weights::from_csv(&text, "test").unwrap();
        assert_eq!(w.rows.len(), 451);
        assert!(w.rows.iter().any(|r| r.symbol == "BRK B"));
        assert_eq!(w.rows[0].symbol, "BRK B");
        assert_eq!(w.top().len(), TOP);
        // Duplicates after normalisation are rejected.
        let dup = text.clone() + "2026-12-11,BRK-B,0.1\n";
        assert!(Weights::from_csv(&dup, "test").is_err());
        // Sum outside 95–101 %.
        let short: String = text.lines().take(300).collect::<Vec<_>>().join("\n");
        assert!(Weights::from_csv(&short, "test").is_err());
    }
}

#[cfg(test)]
mod spy_file {
    /// The State Street file may not be redistributed. Run locally with
    /// `DISPERSION_SPY_XLSX=/path/to/holdings-daily-us-en-spy.xlsx cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn reads_the_state_street_workbook() {
        let path = std::env::var("DISPERSION_SPY_XLSX").expect("DISPERSION_SPY_XLSX");
        let w = super::Weights::from_xlsx(std::path::Path::new(&path)).unwrap();
        let top: Vec<&str> = w.top().iter().map(|r| r.symbol.as_str()).collect();
        println!("{} {} {:?}", w.as_of, w.rows.len(), &top[..10]);
        assert!(top.contains(&"GOOG") && top.contains(&"GOOGL") && top.contains(&"BRK B"));
    }
}
