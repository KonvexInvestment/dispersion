use dispersion::{market::Snapshot, report::analyze, selection::Settings, walk::compare};
fn main() -> anyhow::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "local/latest.json".into());
    let saved: Snapshot = serde_json::from_slice(&std::fs::read(path)?)?;
    for count in [10, 15] {
        let cfg = Settings {
            count,
            ..Default::default()
        };
        let base = analyze(&saved, &cfg, None, None)?;
        let w = compare(&saved, &cfg, base.book.index)?;
        println!(
            "{count} Aktien · {} Tage, {} Lücken, {} schwächste Tage",
            w.days,
            w.gaps.len(),
            w.tail_count
        );
        for (n, test) in ["Faktor", "Relativ", "Roh"].iter().zip(&w.scores) {
            println!(
                "{n}: Rest {:+.2} RMS {:.2} schwächster Tag {:.2} untere 5 % {:.2}",
                test.loading, test.rms, test.worst, test.tail
            );
        }
        for f in &w.windows {
            println!(
                "{} bis {} ρ {:.3} TE {:.2}% β {:.3} Rest {:+.2} · {}",
                f.from,
                f.to,
                f.correlation,
                100. * f.tracking_error,
                f.beta,
                f.scores[0].loading,
                f.names.join(",")
            );
        }
    }
    Ok(())
}
