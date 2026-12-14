use dispersion::{market::Snapshot, report::analyze, selection::Settings};
fn main() -> anyhow::Result<()> {
    let snap = Snapshot::load()?;
    println!(
        "{} Paare, {} Ausschlüsse",
        snap.pairs.len(),
        snap.issues.len()
    );
    println!(
        "Index {}, {} OI, {:.2}% Spread",
        snap.pairs[0].strike,
        snap.pairs[0].oi(),
        snap.pairs[0].spread() * 100.
    );
    for n in [10, 15] {
        let start = std::time::Instant::now();
        let s = Settings {
            count: n,
            ..Default::default()
        };
        match analyze(&snap, &s, None, None) {
            Ok(m) => {
                println!(
                    "{n} Werte in {:?}. Vega {:.2} ({:.3}%), raw {:.2}, Stress {:.2}, ρ {:.3} / {:.3}, tracking {:.3} / {:.3} TE {:.3}, theta {:.2}, Prämie {:.2}, Kosten {:.2}, {:?}",
                    start.elapsed(),
                    m.book.residual,
                    m.book.pct,
                    m.book.raw,
                    m.book.stress,
                    m.diag.implied,
                    m.diag.history.last().unwrap().realized,
                    m.diag.training,
                    m.diag.tracking,
                    m.diag.error,
                    m.book.theta,
                    m.book.premium,
                    m.book.crossing,
                    m.checks
                );
                println!("{:?}", m.diag.comparison);
                for r in &m.book.rows {
                    println!(
                        "{:5} K{:>7} {:>3}/{:>4} OI{:>6} w{:>5.1}% t{:>5.1}% β{:.2} β+{:.2} IV{:>4.1}% Spr{:>4.1}% F{:>6.1}",
                        r.symbol,
                        r.strike,
                        r.qty,
                        r.cap,
                        r.oi,
                        r.weight * 100.,
                        r.target * 100.,
                        r.beta.level,
                        r.beta.stress,
                        r.iv * 100.,
                        r.spread * 100.,
                        r.factor
                    );
                }
            }
            Err(e) => println!("Fehler: {e:#}"),
        }
    }
    Ok(())
}
