use dispersion::{liquidity::compare, market::Snapshot, selection::Settings};
fn main() -> anyhow::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "local/latest.json".into());
    let snap: Snapshot = serde_json::from_slice(&std::fs::read(path)?)?;
    for count in [10, 15] {
        let start = std::time::Instant::now();
        let data = compare(
            &snap,
            &Settings {
                count,
                ..Default::default()
            },
        )?;
        println!(
            "{count} Aktien · geprüft {} · verworfen {} · identisch {} · {:?}",
            data.tried,
            data.rejected,
            data.duplicates,
            start.elapsed()
        );
        for v in data.variants {
            println!(
                "OI ≥ {:5}, Spread ≤ {:2.0}% · min OI {:6} · ρ100 {:.4}, ρ20 {:.4}, TE {:.2}% · V {:+.4}% · Stress {:+.2}% · $ {:.2} · {} Hinweise · {}",
                v.plan.min_oi,
                v.plan.max_spread,
                v.min_oi,
                v.training,
                v.tracking,
                v.error * 100.,
                v.residual,
                v.stress_pct,
                v.round_trip,
                v.checks.len(),
                v.names.join(",")
            );
        }
    }
    Ok(())
}
