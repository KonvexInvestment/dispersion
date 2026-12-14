//! Acceptance in live trading, read-only toward IB. Writes nothing outside
//! `local/acceptance/` of the data folder (`DISPERSION_HOME`).
//!
//!   acceptance check [scan.json]   static checks on a scan; pins the model
//!   acceptance reprice             IB calculateOptionPrice against the own model
//!   acceptance monitor [minutes]   live marks of the pinned model, default 60
//!
//! Pass limits are those of the plan's acceptance table.
use anyhow::{Context, Result, ensure};
use chrono::Utc;
use dispersion::{
    capture::Surface,
    ib::{Feed, RATE},
    market::{Pair, SCAN_FILE, Snapshot},
    report::{Holding, Report, analyze},
    scenario::Model,
    selection::Settings,
    shock::{Response, Shock},
    vol::{self, Curve},
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DIR: &str = "local/acceptance";
const MODEL: &str = "local/acceptance/model.json";
/// Expected implied minus COR1M in vol points, from the data probe of
/// 14.12.2026 (runs 2 and 3, ±2 points), see docs/Pruefung.md.
const COR1M_BAND: (f64, f64) = (-2.43, 1.79);
const IV_MEDIAN: f64 = 0.3;
const IV_P95: f64 = 1.0;
const STRADDLE_DELTA: f64 = 0.10;
const VEGA_BAND: f64 = 2.0;
const MONITOR_COVERAGE: f64 = 0.90;
const MONITOR_GAP: i64 = 60;
const MONITOR_SKEW: i64 = 12;

fn mark(ok: bool) -> &'static str {
    if ok { "bestanden" } else { "NICHT bestanden" }
}

fn stamp() -> String {
    Utc::now().format("%Y%m%d-%H%M%S").to_string()
}

fn write(name: &str, value: &serde_json::Value) -> Result<PathBuf> {
    std::fs::create_dir_all(DIR)?;
    let p = Path::new(DIR).join(format!("{name}-{}.json", stamp()));
    std::fs::write(&p, serde_json::to_vec_pretty(value)?)?;
    Ok(p)
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let h = q * (v.len() - 1) as f64;
    let (lo, hi) = (h.floor() as usize, h.ceil() as usize);
    v[lo] + (h - lo as f64) * (v[hi] - v[lo])
}

fn load(path: Option<String>) -> Result<Snapshot> {
    Snapshot::load_from(&path.map_or_else(|| PathBuf::from(SCAN_FILE), PathBuf::from))
}

fn pinned() -> Result<Vec<Holding>> {
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(MODEL).context("Kein festes Modell: zuerst `acceptance check`")?,
    )?;
    Ok(serde_json::from_value(v["holdings"].clone())?)
}

fn selected(snap: &Snapshot, holdings: &[Holding]) -> Vec<Pair> {
    snap.pairs
        .iter()
        .filter(|p| holdings.iter().any(|h| h.call == p.call.id && h.put == p.put.id))
        .cloned()
        .collect()
}

/// Own IV from the mid against IB's model IV at the two strikes nearest the
/// forward of every chain, both rights, in vol points.
fn atm_iv(snap: &Snapshot, years: f64) -> Vec<(String, f64, bool, f64, f64)> {
    let mut out = vec![];
    let Some(cap) = snap.capture.as_deref() else {
        return out;
    };
    for ch in &cap.chains {
        let Ok(s) = Surface::build(ch, RATE, years) else {
            continue;
        };
        let curve = Curve {
            spot: ch.spot,
            forward: s.forward.value,
            rate: RATE,
            years,
        };
        let mut rows: Vec<_> = ch.rows.iter().filter(|r| r.call.is_some() && r.put.is_some()).collect();
        rows.sort_by(|a, b| (a.strike - curve.forward).abs().total_cmp(&(b.strike - curve.forward).abs()));
        for r in rows.into_iter().take(2) {
            for (leg, call) in [(r.call.as_ref().unwrap(), true), (r.put.as_ref().unwrap(), false)] {
                if leg.bid <= 0. || leg.ask <= leg.bid {
                    continue;
                }
                if let Ok(own) = vol::implied(&curve, r.strike, 0.5 * (leg.bid + leg.ask), call) {
                    out.push((ch.symbol.clone(), r.strike, call, 100. * own, 100. * leg.iv));
                }
            }
        }
    }
    out
}

fn check(path: Option<String>, renew: bool) -> Result<bool> {
    let snap = load(path)?;
    let settings = Settings::default();
    let r = analyze(&snap, &settings, None, None)?;
    let years = r.correlation.as_ref().map_or(r.risk.days / 365., |c| c.years);
    println!(
        "Scan {} · Verfall {} · {}",
        chrono::DateTime::from_timestamp(snap.captured, 0).unwrap(),
        snap.expiry,
        if snap.frozen { "Frozen" } else { "Echtzeit" }
    );
    let mut all = true;

    // ATM IV against IB.
    let ivs = atm_iv(&snap, years);
    let mut d: Vec<f64> = ivs.iter().map(|x| (x.3 - x.4).abs()).collect();
    let (med, p95) = if d.is_empty() {
        (f64::NAN, f64::NAN)
    } else {
        (quantile(&mut d.clone(), 0.5), quantile(&mut d, 0.95))
    };
    let iv_ok = med <= IV_MEDIAN && p95 <= IV_P95;
    all &= iv_ok;
    println!(
        "ATM-IV gegen IB-Modell-IV: {} Legs, Median |Δ| {:.2} Pkt. (≤ {IV_MEDIAN}), 95 % {:.2} Pkt. (≤ {IV_P95}) · {}",
        ivs.len(),
        med,
        p95,
        mark(iv_ok)
    );
    let mut worst: Vec<_> = ivs.iter().collect();
    worst.sort_by(|a, b| (b.3 - b.4).abs().total_cmp(&(a.3 - a.4).abs()));
    for x in worst.iter().take(5) {
        println!(
            "  {:<6} K {:>8.2} {}  eigene {:.2}  IB {:.2}  Δ {:+.2}",
            x.0,
            x.1,
            if x.2 { "C" } else { "P" },
            x.3,
            x.4,
            x.3 - x.4
        );
    }

    // COR1M.
    let cap = snap.capture.as_deref();
    let cor1m = cap.and_then(|c| c.reference("COR1M")).and_then(|x| x.last);
    let implied = r.correlation.as_ref().and_then(|c| c.implied);
    let gap = implied.zip(cor1m).map(|(i, c)| 100. * i - c);
    let cor_ok = gap.is_some_and(|g| (COR1M_BAND.0..=COR1M_BAND.1).contains(&g));
    all &= cor_ok;
    println!(
        "Implizit {:.2} % gegen COR1M {:.2}: Abstand {:+.2} Pkt. in [{:+.2}; {:+.2}] · {}",
        implied.map_or(f64::NAN, |v| 100. * v),
        cor1m.unwrap_or(f64::NAN),
        gap.unwrap_or(f64::NAN),
        COR1M_BAND.0,
        COR1M_BAND.1,
        mark(cor_ok)
    );

    // Straddle deltas, hedge residuals, vega band.
    let deltas: Vec<(String, f64)> = r
        .book
        .rows
        .iter()
        .map(|x| (x.symbol.clone(), x.call.delta + x.put.delta))
        .collect();
    let delta_ok = deltas.iter().all(|(_, d)| d.abs() <= STRADDLE_DELTA);
    all &= delta_ok;
    println!(
        "Straddle-Delta je Paar ≤ {STRADDLE_DELTA}: größtes |Δ| {:.3} · {}",
        deltas.iter().map(|x| x.1.abs()).fold(0., f64::max),
        mark(delta_ok)
    );
    let rest: Vec<(String, f64, f64)> = r
        .hedge
        .lines
        .iter()
        .map(|h| {
            let units = h.residual / (h.spot * 0.01);
            let limit = if h.symbol == "SPX" { 2.5 } else { 1.0 };
            (h.symbol.clone(), units, limit)
        })
        .collect();
    let hedge_ok = rest.iter().all(|(_, u, l)| u.abs() <= *l + 1e-9);
    all &= hedge_ok;
    for (s, u, l) in &rest {
        if u.abs() > 0.5 * l {
            println!("  Rest {s}: {u:+.2} Einheiten (Grenze {l})");
        }
    }
    println!(
        "Delta nach Hedge: je Aktie ≤ 1 Stück, Index ≤ ½ MES · {} · Gleichlauf 1 %: ohne {:+.0} $, mit {:+.0} $",
        mark(hedge_ok),
        r.hedge.before,
        r.hedge.after
    );
    let vega_ok = r.book.pct.abs() <= VEGA_BAND;
    all &= vega_ok;
    println!(
        "Vega-Rest {:+.2} $ ({:+.2} % ≤ {VEGA_BAND} %) · {}",
        r.book.residual,
        r.book.pct,
        mark(vega_ok)
    );
    signal_line(&r);
    let blocked: Vec<_> = cap.map_or(vec![], |c| c.blocked.iter().map(|(k, v)| format!("{k}: {v}")).collect());
    println!(
        "Quartalsdatei {} · {} Titel gesperrt",
        if cap.and_then(|c| c.earnings_checksum.as_ref()).is_some() { "vorhanden" } else { "FEHLT" },
        blocked.len()
    );
    for b in &blocked {
        println!("  {b}");
    }

    if renew || !Path::new(MODEL).exists() {
        std::fs::create_dir_all(DIR)?;
        std::fs::write(
            MODEL,
            serde_json::to_vec_pretty(&json!({
                "fixed": Utc::now().timestamp(),
                "scan": snap.captured,
                "expiry": snap.expiry,
                "holdings": r.holdings(),
            }))?,
        )?;
        println!("Modell festgelegt: {MODEL}");
    }
    let log = write(
        "check",
        &json!({
            "scan": snap.captured, "frozen": snap.frozen, "passed": all,
            "atm_iv": {"legs": ivs.len(), "median": med, "p95": p95, "passed": iv_ok,
                       "rows": ivs.iter().map(|x| json!({"symbol": x.0, "strike": x.1, "call": x.2, "own": x.3, "ib": x.4})).collect::<Vec<_>>()},
            "cor1m": {"implied": implied, "cor1m": cor1m, "gap": gap, "band": [COR1M_BAND.0, COR1M_BAND.1], "passed": cor_ok},
            "straddle_delta": {"rows": deltas, "passed": delta_ok},
            "hedge": {"rows": rest, "before": r.hedge.before, "after": r.hedge.after, "passed": hedge_ok},
            "vega": {"residual": r.book.residual, "pct": r.book.pct, "passed": vega_ok},
            "signal": r.signal,
            "blocked": blocked,
        }),
    )?;
    println!("Gesamt: {} · Protokoll {}", mark(all), log.display());
    Ok(all)
}

fn signal_line(r: &Report) {
    if let Some(s) = &r.signal {
        println!(
            "Signal: {} · ρ_f {} · ρ_BE {} · Kosten {:.0} $ · {}",
            s.state.label(),
            s.forecast.map_or("–".into(), |v| format!("{:.2} %", 100. * v)),
            s.base.rho.map_or("–".into(), |v| format!("{:.2} %", 100. * v)),
            s.costs,
            s.reasons.join(" · ")
        );
    } else if let Some(m) = &r.signal_missing {
        println!("Kein Signal: {m}");
    }
}

async fn reprice(path: Option<String>) -> Result<bool> {
    let snap = load(path)?;
    let holdings = pinned()?;
    let settings = Settings::default();
    let feed = Feed::connect(snap.port, 19621).await?;
    let result = async {
        let pairs = feed.monitor(selected(&snap, &holdings)).await?;
        let r = analyze(&snap, &settings, Some(&pairs), Some(&holdings))?;
        let model = Model::build(&r.book, snap.capture.as_deref(), &r.hedge, r.risk.days / 365.);
        let mut rows = vec![];
        let mut all = true;
        for (spot, vol) in [(1., 0.), (-1., 0.), (5., 0.), (-5., 0.), (0., 1.), (0., -1.), (-5., 8.)] {
            let q = Shock { spot, vol };
            let x = Response::calculate(&feed, &r.book, snap.expiry, q, &model).await?;
            let ok = x.passed();
            all &= ok;
            let w = x.worst_leg();
            println!(
                "Spot {spot:+} % · IV {vol:+} Pkt.: IB {:+.0} $ (SPXW {:+.0}, Aktien {:+.0}) · eigen {:+.0} $ · Legs {}/{} · Seiten {} · netto {} · {}{}",
                x.pnl,
                x.index,
                x.stocks,
                x.ours_index + x.ours_stocks,
                x.legs_within(),
                x.checks.len(),
                if x.sides_within() { "ok" } else { "ABWEICHUNG" },
                if x.net_within() { "ok" } else { "ABWEICHUNG" },
                mark(ok),
                w.map_or(String::new(), |w| format!(
                    " · größte Leg-Abweichung {} {} {:+.2} $",
                    w.symbol,
                    if w.call { "C" } else { "P" },
                    w.ours - w.ib
                ))
            );
            rows.push(json!({"shock": [spot, vol], "response": x, "passed": ok}));
        }
        Ok::<_, anyhow::Error>((all, rows))
    }
    .await;
    feed.close().await;
    let (all, rows) = result?;
    let log = write("reprice", &json!({"passed": all, "rows": rows}))?;
    println!("Gesamt: {} · Protokoll {}", mark(all), log.display());
    Ok(all)
}

async fn monitor(path: Option<String>, minutes: u64) -> Result<bool> {
    let snap = load(path)?;
    let holdings = pinned()?;
    let settings = Settings::default();
    let pairs = selected(&snap, &holdings);
    ensure!(pairs.len() == holdings.len(), "Festes Modell fehlt in der Aufnahme");
    let start = Utc::now().timestamp();
    let end = start + 60 * minutes as i64;
    let mut feed: Option<Feed> = None;
    let mut obs = vec![];
    let begun = Instant::now();
    let mut next_report = 300;
    while Utc::now().timestamp() < end {
        let t0 = Instant::now();
        if feed.is_none() {
            feed = Feed::connect(snap.port, 19622).await.ok();
        }
        let at = Utc::now().timestamp();
        let result = match &feed {
            Some(f) => tokio::time::timeout(Duration::from_secs(22), async {
                let live = f.monitor(pairs.clone()).await?;
                analyze(&snap, &settings, Some(&live), Some(&holdings))
            })
            .await
            .context("Live-Timeout")
            .and_then(|v| v),
            None => Err(anyhow::anyhow!("Keine Verbindung")),
        };
        match result {
            Ok(r) => obs.push(json!({
                "at": at, "ok": true, "oldest": r.oldest, "latest": r.latest,
                "skew": r.latest - r.oldest, "vega_pct": r.book.pct,
                "delta_after": r.hedge.after, "delta_fresh": r.hedge.fresh_after,
                "held": r.hedge.held, "theta": r.book.theta,
            })),
            Err(e) => {
                obs.push(json!({"at": at, "ok": false, "error": format!("{e:#}")}));
                if let Some(f) = feed.take() {
                    f.close().await;
                }
            }
        }
        if begun.elapsed().as_secs() >= next_report {
            next_report += 300;
            let ok = obs.iter().filter(|o| o["ok"] == true).count();
            println!("{} min: {ok}/{} Pakete", begun.elapsed().as_secs() / 60, obs.len());
        }
        let wait = Duration::from_secs(8).saturating_sub(t0.elapsed());
        tokio::time::sleep(wait).await;
    }
    if let Some(f) = feed.take() {
        f.close().await;
    }
    let good: Vec<i64> = obs
        .iter()
        .filter(|o| o["ok"] == true)
        .map(|o| o["latest"].as_i64().unwrap())
        .collect();
    let slots = ((end - start) / 10).max(1);
    let covered = (0..slots)
        .filter(|i| {
            let (a, b) = (start + 10 * i, start + 10 * (i + 1));
            good.iter().any(|t| (a..b).contains(t))
        })
        .count();
    let coverage = covered as f64 / slots as f64;
    let mut marks = vec![start];
    marks.extend(good.iter().copied());
    marks.push(end);
    marks.sort();
    let gap = marks.windows(2).map(|w| w[1] - w[0]).max().unwrap_or(end - start);
    let skew = obs
        .iter()
        .filter_map(|o| o["skew"].as_i64())
        .max()
        .unwrap_or(0);
    let all = coverage >= MONITOR_COVERAGE && gap <= MONITOR_GAP && skew <= MONITOR_SKEW;
    let log = write(
        "monitor",
        &json!({"start": start, "end": end, "coverage": coverage, "max_gap": gap,
                "max_skew": skew, "passed": all, "observations": obs}),
    )?;
    println!(
        "Monitor {minutes} min: Abdeckung {:.1} % (≥ 90 %), größte Lücke {gap} s (≤ 60), Versatz {skew} s (≤ 12) · {} · Protokoll {}",
        100. * coverage,
        mark(all),
        log.display()
    );
    Ok(all)
}

#[tokio::main]
async fn main() -> Result<()> {
    if let Some(home) = std::env::var_os("DISPERSION_HOME") {
        std::env::set_current_dir(home)?;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = |i: usize| args.get(i).filter(|a| !a.starts_with("--")).cloned();
    let ok = match args.first().map(String::as_str) {
        Some("check") => check(rest(1), args.iter().any(|a| a == "--neu"))?,
        Some("reprice") => reprice(None).await?,
        Some("monitor") => {
            let minutes = rest(1).map(|m| m.parse()).transpose()?.unwrap_or(60);
            monitor(None, minutes).await?
        }
        _ => {
            eprintln!("acceptance check [scan.json] [--neu] | reprice | monitor [Minuten]");
            std::process::exit(2);
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}
