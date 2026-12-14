//! Signal, correlation, book and hedge of a saved scan, without the app.
//! cargo run --release --example signal -- [path to scan.json]
use dispersion::{
    correlation::{WINDOWS, cor1m_study},
    market::{SCAN_FILE, Snapshot},
    report::analyze,
    selection::Settings,
};
use std::path::PathBuf;

fn pct(v: Option<f64>) -> String {
    v.map_or("–".into(), |x| format!("{:.2} %", 100. * x))
}

fn main() -> anyhow::Result<()> {
    if let Some(home) = std::env::var_os("DISPERSION_HOME") {
        std::env::set_current_dir(home)?;
    }
    let path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(SCAN_FILE));
    let snap = Snapshot::load_from(&path)?;
    let capture = snap.capture.as_deref();
    let settings = Settings::default();
    let r = analyze(&snap, &settings, None, None)?;
    println!(
        "Scan {} · Verfall {} · {} · {} Paare",
        chrono::DateTime::from_timestamp(snap.captured, 0).unwrap(),
        snap.expiry,
        if snap.frozen { "Frozen" } else { "Echtzeit" },
        snap.pairs.len()
    );
    if let Some(c) = &r.correlation {
        println!(
            "Rechenmenge {} Titel, Abdeckung {:.1} %, σ_I(0,5Δ) {:.2} %, F {:.2}, T {:.4}",
            c.members.len(),
            100. * c.coverage,
            100. * c.index_sigma,
            c.index_forward,
            c.years
        );
        println!("ρ implizit {}", pct(c.implied));
        for (i, n) in WINDOWS.iter().enumerate() {
            println!(
                "ρ realisiert {n}T {} · paarweise {} · SPX-Vola {:.2} %",
                pct(c.realized[i]),
                pct(c.pairwise[i]),
                100. * c.index_realized.get(i).copied().unwrap_or(f64::NAN)
            );
        }
        for (s, why) in &c.missing {
            println!("  ohne {s}: {why}");
        }
        if let Some(e) = &c.conflict {
            println!("Konflikt: {e}");
        }
        if let Some(cap) = capture {
            for sym in ["COR1M", "COR3M", "VIX"] {
                if let Some(x) = cap.reference(sym) {
                    println!(
                        "{sym} {:?} ({}), letzter Tageswert {:?}",
                        x.last,
                        if x.realtime { "Echtzeit" } else { "nicht Echtzeit" },
                        x.history.last()
                    );
                }
            }
            let st = cor1m_study(cap, c);
            println!(
                "Studie COR1M: {} Blöcke, COR1M > realisiert in {}, mittlerer Abstand {:+.1} Pkt., {} fehlend",
                st.blocks,
                st.above,
                100. * st.mean_gap,
                st.missing
            );
        }
    }
    if let Some(s) = &r.signal {
        println!(
            "Signal: {} · ρ_f {} · ρ_BE {} (0,9σ {}, 1,1σ {}) · Kosten {:.0} $",
            s.state.label(),
            pct(s.forecast),
            pct(s.base.rho),
            pct(s.low.rho),
            pct(s.high.rho),
            s.costs
        );
        println!(
            "E[P&L] bei ρ_f: Basis {:+.0} $, 0,9σ {:+.0} $",
            s.base.pnl_at_forecast.unwrap_or(f64::NAN),
            s.low.pnl_at_forecast.unwrap_or(f64::NAN)
        );
        for why in &s.reasons {
            println!("  · {why}");
        }
    }
    if let Some(m) = &r.signal_missing {
        println!("Kein Signal: {m}");
    }
    println!(
        "Buch: Vega-Rest {:+.0} $ ({:+.2} %), Theta {:+.0} $/Tag",
        r.book.residual, r.book.pct, r.book.theta
    );
    println!(
        "Delta bei 1 % Gleichlauf aller Werte: ohne Hedge {:+.0} $, mit Einzelhedge {:+.0} $",
        r.hedge.before, r.hedge.after
    );
    if let Some(n) = &r.hedge.note {
        println!("  · {n}");
    }
    println!(
        "Kosten: Spreads {:.0} $, Hedge {:.0} $ über {} Handelstage",
        r.costs.spreads, r.costs.hedge, r.costs.days
    );
    for (row, h) in r.book.rows.iter().zip(&r.hedge.lines) {
        println!(
            "{:<6} K {:>8.2}  q {:>4}  IV {:>5.1} %  Δ-Straddle {:+.3}  Vega {:>8.0}  Hedge {:>6} {}",
            row.symbol,
            row.strike,
            row.qty,
            100. * row.iv,
            row.call.delta + row.put.delta,
            row.raw,
            h.units,
            h.instrument
        );
    }
    for c in r.candidates.iter().filter(|c| c.reason.is_some()).take(40) {
        println!("  {:<6} {:>5.2} %  {}", c.symbol, c.weight, c.reason.as_ref().unwrap());
    }
    for x in &r.checks {
        println!("Prüfung: {x}");
    }
    Ok(())
}
