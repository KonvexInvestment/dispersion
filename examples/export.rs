//! Audit export: every raw input of a scan and every result of the model,
//! for an independent recomputation with `scripts/audit.py`.
//!
//! cargo run --release --example export -- [scan.json] [out.json]
//! Reads `local/scan.json`, `local/weights.json` and `local/earnings.csv`
//! (relative to `$DISPERSION_HOME` when set). Writes nothing else.
use anyhow::Context;
use dispersion::{
    inputs::{DATA_DIR, Earnings, Weights},
    market::{SCAN_FILE, Snapshot},
    report::analyze,
    selection::Settings,
};
use serde_json::json;
use std::path::{Path, PathBuf};

fn main() -> anyhow::Result<()> {
    if let Some(home) = std::env::var_os("DISPERSION_HOME") {
        std::env::set_current_dir(home)?;
    }
    let mut args = std::env::args().skip(1);
    let input = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(SCAN_FILE));
    let output = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("local/audit.json"));
    let snap = Snapshot::load_from(&input)?;
    snap.capture
        .as_ref()
        .context("Aufnahme ohne Rohdaten (Schema 0): kein Audit möglich")?;
    let settings = Settings::default();
    let report = analyze(&snap, &settings, None, None)?;
    let dir = Path::new(DATA_DIR);
    let weights = Weights::load(dir)?;
    let earnings = Earnings::load(dir)?;
    let doc = json!({
        "export": 1,
        "settings": settings,
        "rate": dispersion::ib::RATE,
        "snapshot": snap,
        "weights": weights,
        "earnings": earnings.map(|e| e.rows),
        "report": report,
    });
    std::fs::write(&output, serde_json::to_vec_pretty(&doc)?)?;
    println!("Audit-Export: {}", output.display());
    Ok(())
}
