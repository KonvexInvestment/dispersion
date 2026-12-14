//! Import index weights and the earnings file without the app, then print the
//! earnings check of the correlation set for one expiry.
//!
//! cargo run --release --example inputs -- [--weights FILE] [--earnings FILE] [--expiry YYYY-MM-DD]
//! The data folder is `./local`, or `$DISPERSION_HOME/local` when set.
use anyhow::{Context, Result};
use chrono::NaiveDate;
use dispersion::{
    inputs::{Check, Earnings, Weights},
    market::{default_expiry, today},
};
use std::path::PathBuf;

fn main() -> Result<()> {
    if let Some(home) = std::env::var_os("DISPERSION_HOME") {
        std::env::set_current_dir(home)?;
    }
    let dir = PathBuf::from("local");
    std::fs::create_dir_all(&dir)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    if let Some(path) = value("--weights") {
        let w = Weights::import(std::path::Path::new(&path))?;
        w.save(&dir)?;
        println!("Gewichte importiert: {} Titel, Stichtag {}", w.rows.len(), w.as_of);
    }
    if let Some(path) = value("--earnings") {
        let e = Earnings::import(std::path::Path::new(&path), &dir)?;
        println!("Quartalsdatei importiert: {} Zeilen, Prüfsumme {}", e.rows.len(), e.checksum);
    }
    let w = Weights::load(&dir)?.context("Keine Indexgewichte im Datenordner")?;
    let e = Earnings::load(&dir)?.unwrap_or_default();
    let expiry = match value("--expiry") {
        Some(d) => NaiveDate::parse_from_str(&d, "%Y-%m-%d")?,
        None => default_expiry(today()),
    };
    println!(
        "Stichtag {} ({} Tage alt) · Verfall {expiry}",
        w.as_of,
        w.age_days(today())
    );
    let top_sum: f64 = w.top().iter().map(|r| r.pct).sum();
    for r in w.top() {
        let c = match e.check(&r.symbol, today(), expiry) {
            Check::Clear => "frei".to_string(),
            Check::Event { date, timing } => format!("Termin {date} {timing:?}"),
            Check::Unchecked(why) => format!("ungeprüft: {why}"),
        };
        println!("{:<6} {:>6.3} %  {:>6.2} %  {c}", r.symbol, r.pct, 100. * r.pct / top_sum);
    }
    Ok(())
}
