//! Entry checks for a new model or an accepted preview.
//!
//! Marking a model that is already fixed never runs through here: its
//! contracts stay valued even when liquidity or delta deteriorate.
use crate::{hedge::Book, selection::Settings};
use anyhow::{Result, bail, ensure};

/// Largest admissible |Δ_call + Δ_put| per straddle, from IB deltas, without exceptions.
pub const MAX_STRADDLE_DELTA: f64 = 0.10;

/// First reason why the quotes of a book do not allow a new entry.
pub fn quote_blocker(book: &Book, settings: &Settings) -> Option<String> {
    for (i, r) in book.rows.iter().enumerate() {
        let name = &r.class;
        let min_oi = settings.required_oi(&r.symbol);
        if r.oi < min_oi {
            return Some(format!(
                "{name} · OI {} unter dem Minimum von {} je Leg.",
                r.oi, min_oi
            ));
        }
        if r.spread * 100. > settings.max_spread {
            return Some(format!(
                "{name} überschreitet das Spreadlimit von {:.1} %.",
                settings.max_spread
            ));
        }
        let delta = r.call.delta + r.put.delta;
        if !delta.is_finite() || delta.abs() > MAX_STRADDLE_DELTA {
            return Some(format!(
                "{name} · Straddle-Delta {delta:+.3} außerhalb von ±{MAX_STRADDLE_DELTA:.2}. Bitte neu scannen."
            ));
        }
        if r.cap <= 0 || (i == 0 && r.qty.abs() > r.cap) {
            return Some(format!(
                "{name} · Kapazität von {} Straddles reicht nicht aus.",
                r.cap
            ));
        }
    }
    None
}

/// Every final acceptance runs this check, including a preview after its live repricing.
pub fn admit(book: &Book, settings: &Settings) -> Result<()> {
    ensure!(
        book.pct.is_finite() && book.pct.abs() <= settings.tolerance,
        "Vega-Rest {:+.2} % außerhalb von ±{:.2} %. Bitte Strategie anpassen.",
        book.pct,
        settings.tolerance
    );
    if let Some(reason) = quote_blocker(book, settings) {
        bail!("{reason}");
    }
    for row in &book.rows {
        ensure!(
            row.qty.abs() <= row.cap,
            "{} überschreitet das Limit von {} Straddles. Bitte Modellgröße reduzieren.",
            row.class,
            row.cap
        );
    }
    Ok(())
}
