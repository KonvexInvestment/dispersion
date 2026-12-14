use super::*;
use crate::common::fixture;
use dispersion::market::Session;
struct Folder(std::path::PathBuf);
impl Folder {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let tag = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("dispersion-test-{}-{tag}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn trading_scan() -> Snapshot {
    let mut s = fixture();
    let t = s.captured;
    s.sessions = vec![Session {
        open: t - 5,
        close: t + 3600,
    }];
    s.frozen = false;
    for (i, p) in s.pairs.iter_mut().enumerate() {
        let stamp = t - 4 * i as i64;
        p.frozen = false;
        p.call.received = stamp;
        p.put.received = stamp;
        p.oi_time = stamp;
    }
    s
}
fn packet(s: &Snapshot, r: &Report, at: i64) -> Vec<Pair> {
    let mut v = selected(s, r);
    for p in &mut v {
        p.frozen = false;
        p.call.received = at - 2;
        p.put.received = at;
        p.oi_time = at - 2;
    }
    v
}
fn load(s: Snapshot) -> State {
    let dir = Folder::new();
    fs::write(dir.0.join("latest.json"), serde_json::to_vec(&s).unwrap()).unwrap();
    State::from_dir(&dir.0, None, false).unwrap()
}
#[test]
fn frozen_refresh_revalues_exact_positions_but_leaves_the_reference_untouched() {
    let mut s = fixture();
    let t = s.captured;
    let day = s.pairs[0].history.last().unwrap().date;
    s.sessions = vec![
        Session {
            open: t + 300,
            close: t + 600,
        },
        Session {
            open: t + 900,
            close: t + 1200,
        },
    ];
    let mut state = load(s.clone());
    let base = state.basis.clone().unwrap();
    let qty = base.book.holdings();
    let at = t + 90;
    let mut quotes = packet(&s, &base, at);
    for p in &mut quotes {
        p.oi_time = at - 9;
        p.frozen = true;
    }
    quotes[0].call.vega *= 1.15;
    quotes[1].put.oi = 0;
    quotes.reverse();
    let r = mark_frozen(&s, &state.plan, &quotes, &qty, at).unwrap();
    assert!(r.book.pct.abs() > state.plan.tolerance);
    assert!(r.book.rows.iter().any(|r| r.oi == 0 && r.cap == 0));
    assert!(r.book.holdings().iter().all(|h| qty.contains(h)));
    state.refresh_completed(Checked {
        snap: Arc::new(s.clone()),
        report: Arc::new(r),
        result: FixedCheck {
            at,
            elapsed_ms: 8300,
            legs: 22,
            mode: Mode::Frozen,
        },
    });
    assert!(state.has_mark() && state.readings.is_empty());
    assert!(Arc::ptr_eq(&base, state.basis.as_ref().unwrap()));
    assert_eq!(state.fixed, t);
    assert_eq!(state.quote_time(), at);
    assert_eq!(state.mode_at(at, day, false), Mode::Frozen);
    for delta in [-1, 210, 530] {
        assert_eq!(state.mode_at(at + delta, day, false), Mode::Cache);
    }
    state.tick(0, Err(anyhow::anyhow!("Verbindung geschlossen")));
    assert_eq!(state.mode_at(at + 10, day, false), Mode::Cache);
    assert_eq!(state.quote_time(), at);
    let mut latest = packet(&s, &base, t + 310);
    latest[0].call.bid += 0.01;
    let live = analyze(&s, &state.plan, Some(&latest), Some(&qty)).unwrap();
    state.tick(0, Ok(live.clone()));
    state.refresh_completed(Checked {
        snap: Arc::new(s),
        report: base,
        result: FixedCheck {
            at: t,
            elapsed_ms: 8000,
            legs: 22,
            mode: Mode::Frozen,
        },
    });
    assert_eq!(state.quote_time(), live.latest);
    assert_eq!(state.mode_at(t + 310, day, true), Mode::Live);
    assert_eq!(state.readings.len(), 1);
    state.tick(0, Err(anyhow::anyhow!("Timeout")));
    assert_eq!(state.quote_time(), live.latest);
    assert_eq!(state.mode_at(t + 311, day, true), Mode::Cache);
}

#[test]
fn fixed_quotes_reject_shuffled_inputs_only_if_identity_mode_or_clock_differs() {
    let mut s = fixture();
    let plan = Settings::default();
    let base = analyze(&s, &plan, None, None).unwrap();
    let qty = base.book.holdings();
    let at = s.captured + 120;
    let mut v = packet(&s, &base, at);
    for p in &mut v {
        p.frozen = true;
    }
    assert!(mark_frozen(&s, &plan, &v, &qty, at).is_err());
    s.sessions = vec![
        Session {
            open: at + 1,
            close: at + 700,
        },
        Session {
            open: at + 950,
            close: at + 980,
        },
    ];
    assert!(mark_frozen(&s, &plan, &v, &qty, at + 1).is_err());
    v.rotate_right(2);
    assert!(mark_frozen(&s, &plan, &v, &qty, at).is_ok());
    let changes: [fn(&mut Vec<Pair>); 12] = [
        |v| {
            v.pop();
        },
        |v| v[2].put.id += 19,
        |v| v[3].call.local.push('X'),
        |v| v[2].put.local.clear(),
        |v| v[0].frozen = false,
        |v| v[1].sector.push('A'),
        |v| v[2].strike += 0.5,
        |v| v[5].oi_time = 0,
        |v| v[6].history[1].iv += 0.001,
        |v| v[7].oi_time -= 59,
        |v| v[1].oi_time += 1,
        |v| v[3].put.received += 1,
    ];
    for change in changes {
        let mut reject = v.clone();
        change(&mut reject);
        assert!(mark_frozen(&s, &plan, &reject, &qty, at).is_err());
    }
}
#[test]
fn correction_is_exactly_the_displayed_trade_or_it_is_rejected() {
    let s = trading_scan();
    for reverse in [true, false] {
        let plan = Settings {
            reverse,
            ..Default::default()
        };
        let start = analyze(&s, &plan, None, None).unwrap();
        let pinned = start.book.holdings();
        let mut quotes = packet(&s, &start, s.captured + 6);
        let in_band = quotes.clone();
        quotes[0].call.vega *= 1.078;
        quotes[0].put.vega *= 1.078;
        let drift = analyze(&s, &plan, Some(&quotes), Some(&pinned)).unwrap();
        for method in [Method::Cost, Method::Buffer, Method::Target] {
            let expected = drift.rebalance.get(method).unwrap();
            let approved =
                verify_rebalance(&s, &plan, &drift, &quotes, &expected.holdings, method).unwrap();
            assert!(expected.available());
            assert!((approved.book.pct - expected.pct).abs() < 1e-8);
            assert!(
                (100. * approved.book.stress / approved.book.index.abs() - expected.stress_pct)
                    .abs()
                    < 1e-8
            );
            assert!((approved.book.distance - expected.distance).abs() < 1e-8);
            assert_eq!(expected.holdings[0], pinned[0]);
            assert!(
                approved
                    .book
                    .holdings()
                    .iter()
                    .all(|h| expected.holdings.contains(h))
            );
            assert!(verify_rebalance(&s, &plan, &drift, &quotes, &pinned, method).is_err());
            if method != Method::Target {
                assert!(
                    verify_rebalance(&s, &plan, &drift, &in_band, &expected.holdings, method)
                        .is_err()
                );
            }
            let mut wider = quotes.clone();
            wider.iter_mut().skip(1).for_each(|p| p.call.ask += 0.01);
            assert!(
                format!(
                    "{:#}",
                    verify_rebalance(&s, &plan, &drift, &wider, &expected.holdings, method)
                        .unwrap_err()
                )
                .contains("Spreadkosten")
            );
        }
        assert!(
            drift.rebalance.cost.as_ref().unwrap().crossing
                <= drift.rebalance.buffer.as_ref().unwrap().crossing
        );
        assert!(drift.rebalance.buffer.as_ref().unwrap().pct.abs() <= plan.tolerance * 0.5);
        assert!(start.rebalance.cost.unwrap().changes.is_empty());
    }
}

#[test]
fn overriding_the_port_keeps_the_position_and_does_not_trigger_a_cold_scan() {
    let s = fixture();
    let dir = Folder::new();
    let path = dir.0.join("latest.json");
    let bytes = serde_json::to_vec(&s).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut state = State::from_dir(&dir.0, Some(4002), false).unwrap();
    assert_eq!(state.port, 4002);
    assert!(state.report.is_some() && state.snap.is_some());
    assert_eq!(
        state.mode_at(s.captured, s.pairs[0].history.last().unwrap().date, false),
        Mode::Cache
    );
    assert_eq!(state.snap.as_ref().unwrap().port, s.port);
    state.publish(Model {
        snap: state.snap.as_ref().unwrap().clone(),
        plan: state.plan.clone(),
        fixed: state.fixed,
        report: state.report.clone(),
        marks: None,
        live: false,
        issue: None,
    });
    assert_eq!(state.port, 4002);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn a_scan_must_refresh_every_selected_contract_before_it_can_go_live() {
    let mut snap = trading_scan();
    let plan = Settings::default();
    let preliminary = analyze(&snap, &plan, None, None).unwrap();
    let t = snap.captured + 6;
    assert!(!fresh(t, preliminary.oldest, preliminary.latest));
    let mut quotes = packet(&snap, &preliminary, t);
    quotes[0].call.vega *= 1.025;
    quotes[0].put.vega *= 1.025;
    let final_model = integrate(&mut snap, &plan, quotes, t).unwrap().unwrap();
    assert!(fresh(t, final_model.oldest, final_model.latest));
    assert!((final_model.book.index + 3075.).abs() < 1e-8);
    assert!(final_model.book.pct.abs() < plan.tolerance);
    assert!(snap.pairs.iter().any(|q| q.oldest() < t - 20));
}
#[test]
fn a_substituted_stock_needs_its_own_synchronized_pack() {
    let mut s = trading_scan();
    let p = Settings::default();
    let r = analyze(&s, &p, None, None).unwrap();
    let at = s.captured + 2;
    let mut batch = packet(&s, &r, at);
    let offender = batch[1].symbol.clone();
    batch[1].call.oi = 200;
    assert!(integrate(&mut s, &p, batch, at).unwrap().is_none());
    let next = analyze(&s, &p, None, None).unwrap();
    assert!(next.book.rows.iter().all(|v| v.symbol != offender));
    let new_batch = packet(&s, &next, at + 4);
    assert!(integrate(&mut s, &p, new_batch, at + 4).unwrap().is_some());
}
#[test]
fn no_partial_future_frozen_or_wrong_contract_batch() {
    let s = trading_scan();
    let p = Settings::default();
    let r = analyze(&s, &p, None, None).unwrap();
    let t = s.captured + 2;
    let mutations: [fn(&mut Vec<Pair>); 7] = [
        |v| {
            v.pop();
        },
        |v| v[0].call.id += 350,
        |v| v[0].put.received += 55,
        |v| v[0].oi_time -= 50,
        |v| v[0].call.received -= 35,
        |v| v[0].frozen = true,
        |v| v[3].symbol = "OTHER".to_owned(),
    ];
    for mutate in mutations {
        let mut input = packet(&s, &r, t);
        mutate(&mut input);
        assert!(integrate(&mut s.clone(), &p, input, t).is_err());
    }
}
#[test]
fn scan_in_progress_keeps_the_old_monitor_and_late_results_are_discarded() {
    let snap = trading_scan();
    let at = snap.captured + 5;
    let day = snap.pairs[0].history.last().unwrap().date;
    let mut v = load(snap.clone());
    v.progress = Some(Progress::new("Neuer Scan", true));
    let old = v.report.as_ref().unwrap();
    let new = packet(&snap, old, at);
    let update = analyze(&snap, &v.plan, Some(&new), Some(&old.book.holdings())).unwrap();
    assert!(v.active(at, day, true));
    assert!(!v.active(at, day, false));
    assert_eq!(v.mode_at(at, day, true), Mode::Cache);
    v.tick(0, Ok(update.clone()));
    assert_eq!(v.mode_at(at, day, true), Mode::Live);
    assert_eq!(v.mode_at(at + 23, day, true), Mode::Cache);
    assert_eq!(v.mode_at(at - 1, day, true), Mode::Cache);
    v.progress = None;
    v.issue = Some("Neuer Verfall fehlt".into());
    assert!(v.active(at, day, true));
    assert_eq!(v.mode_at(at, day, true), Mode::Live);
    v.tick(0, Err(anyhow::anyhow!("Verbindung unterbrochen")));
    assert_eq!(v.mode_at(at, day, true), Mode::Cache);
    assert!(v.active(at, day, true));
    v.generation += 1;
    v.tick(0, Ok(update.clone()));
    assert!(v.live_error.is_some());
    v.tick(1, Ok(update));
    assert_eq!(v.mode_at(at, day, true), Mode::Live);
    assert!(!v.active(at + 3600, day, true));
    assert!(!v.active(at, snap.expiry, true));
    v.offline = true;
    assert!(!v.active(at, day, true));
    assert_eq!(v.mode_at(at, day, true), Mode::Cache);
}
#[test]
fn a_reopened_model_preserves_quantities_conids_and_marks_without_live_status() {
    let dir = Folder::new();
    let s = fixture();
    let plan = Settings {
        count: 15,
        reverse: true,
        ..Settings::default()
    };
    let r = analyze(&s, &plan, None, None).unwrap();
    let fixed = s.captured + 32;
    let mut live = packet(&s, &r, fixed);
    live[0].call.vega *= 1.22;
    let next = analyze(&s, &plan, Some(&live), None).unwrap();
    let model = Model {
        snap: Arc::new(s),
        report: Some(Arc::new(next.clone())),
        plan: plan.clone(),
        fixed,
        marks: Some(Arc::new(live)),
        live: true,
        issue: None,
    };
    model.persist(&dir.0).unwrap();
    let r = State::from_dir(&dir.0, None, false).unwrap();
    assert!(r.issue.is_none(), "{:?}", r.issue);
    assert_eq!(r.generation, 0);
    assert!(!r.live);
    assert_eq!(r.fixed, fixed);
    assert_eq!(r.plan, plan);
    let actual = r.report.unwrap();
    assert_eq!(actual.book.residual, next.book.residual);
    assert_eq!(actual.latest, fixed);
    for (a, b) in actual.book.rows.iter().zip(next.book.rows.iter()) {
        assert_eq!((a.call.id, a.put.id, a.qty), (b.call.id, b.put.id, b.qty));
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    // A port override exposes the saved book for comparison only. It
    // must never start subscriptions for these contracts on a new port.
    let other = State::from_dir(&dir.0, Some(4002), false).unwrap();
    let day = model.snap.pairs[0].history.last().unwrap().date;
    assert_eq!(other.mode_at(fixed, day, true), Mode::Cache);
    assert!(!other.active(fixed, day, true));
    assert_eq!(
        other.report.as_ref().unwrap().book.holdings(),
        actual.book.holdings()
    );
    let engine = Engine(Arc::new(Mutex::new(Inner {
        state: other,
        cancel: None,
        last_scan: None,
    })));
    assert!(engine.refresh().unwrap_err().to_string().contains("Port"));
    assert!(
        engine
            .apply(plan)
            .unwrap_err()
            .to_string()
            .contains("Anschluss")
    );
}
#[test]
fn broken_storage_cannot_silently_create_new_positions() {
    let dir = Folder::new();
    fs::write(dir.0.join("latest.json"), b"{").unwrap();
    let v = State::from_dir(&dir.0, None, false).unwrap();
    assert!(v.issue.is_some() && v.report.is_none());
    let s = fixture();
    let mut bad = serde_json::to_value(&s).unwrap();
    bad["model"] = serde_json::Value::Null;
    fs::write(dir.0.join("latest.json"), serde_json::to_vec(&bad).unwrap()).unwrap();
    let v = State::from_dir(&dir.0, None, false).unwrap();
    assert!(v.issue.is_some() && v.report.is_none());
    let fixed = s.captured;
    let m = Model {
        snap: Arc::new(s),
        plan: Settings::default(),
        report: None,
        marks: None,
        fixed,
        issue: None,
        live: false,
    };
    m.persist(&dir.0).unwrap();
    let reopened = State::from_dir(&dir.0, None, false).unwrap();
    assert!(reopened.snap.is_some());
    assert!(reopened.issue.is_some() && reopened.report.is_none());
}
#[test]
fn a_mismatch_between_scan_and_quantities_never_sizes_an_unrequested_model() {
    let dir = Folder::new();
    let s = fixture();
    let m = Saved {
        plan: Settings::default(),
        fixed: s.captured,
        scan: s.captured - 1,
        holdings: analyze(&s, &Settings::default(), None, None)
            .unwrap()
            .book
            .holdings(),
        marks: None,
    };
    let plan_path = dir.0.join("plan.json");
    let path = dir.0.join("latest.json");
    fs::write(&path, serde_json::to_vec(&s).unwrap()).unwrap();
    for bytes in [serde_json::to_vec(&m).unwrap(), b"{".to_vec()] {
        fs::write(&plan_path, bytes).unwrap();
        let v = State::from_dir(&dir.0, None, false).unwrap();
        assert!(v.report.is_none() && v.issue.is_some());
    }
    fs::write(
        &path,
        serde_json::to_vec(&Checkpoint { snap: &s, model: m }).unwrap(),
    )
    .unwrap();
    let v = State::from_dir(&dir.0, None, false).unwrap();
    assert!(v.issue.unwrap().contains("anderen Scan"));
    assert!(v.snap.is_some() && v.report.is_none());
}
#[test]
fn readings_do_not_bridge_interrupted_sessions_or_survive_model_changes() {
    let s = trading_scan();
    let mut v = load(s.clone());
    assert!(v.readings.is_empty());
    let first = v.report.clone().unwrap();
    let mut next = (*first).clone();
    for i in 1..=62 {
        next.latest = s.captured + i * 10;
        v.tick(0, Ok(next.clone()));
    }
    assert_eq!(v.readings.len(), 60);
    assert_eq!(v.readings[0].time, s.captured + 30);
    assert!(!v.readings[59].gap);
    v.tick(0, Err(anyhow::anyhow!("Verbindung unterbrochen")));
    assert_eq!(v.readings.len(), 60);
    next.latest += 10;
    v.tick(0, Ok(next.clone()));
    assert!(v.readings[59].gap);
    next.latest += 25;
    v.tick(0, Ok(next.clone()));
    assert!(v.readings[59].gap);
    v.publish(Model {
        live: false,
        plan: v.plan.clone(),
        fixed: v.fixed,
        snap: v.snap.clone().unwrap(),
        report: Some(first),
        marks: None,
        issue: None,
    });
    assert!(v.readings.is_empty());
    v.tick(0, Ok(next));
    assert!(v.readings.is_empty());
}
#[test]
fn existing_books_stage_scans_and_must_not_accept_outdated_previews() {
    let mut s = fixture();
    let t = s.captured;
    let day = s.pairs[0].history.last().unwrap().date;
    s.sessions = vec![
        Session {
            open: t + 100,
            close: t + 300,
        },
        Session {
            open: t + 500,
            close: t + 800,
        },
    ];
    let plan = Settings::default();
    let report = Some(Arc::new(analyze(&s, &plan, None, None).unwrap()));
    let mut candidate = Model {
        snap: Arc::new(s),
        report,
        plan,
        marks: None,
        fixed: t,
        issue: None,
        live: false,
    };
    assert!(matches!(
        candidate.clone().scan_result(true),
        Change::Preview(_)
    ));
    assert!(matches!(
        candidate.clone().scan_result(false),
        Change::Model(_)
    ));
    assert!(candidate.preview_window(t, day).is_ok());
    assert!(candidate.preview_window(t + 99, day).is_ok());
    for at in [t - 1, t + 100, t + 301, t + 501, t + 805, t + 87000] {
        assert!(candidate.preview_window(at, day).is_err());
    }
    assert!(
        candidate
            .preview_window(t + 2, candidate.snap.expiry)
            .is_err()
    );
    candidate.live = true;
    candidate.snap = Arc::new(trading_scan());
    assert!(candidate.preview_window(t + 1, day).is_ok());
    assert!(candidate.preview_window(t + 3650, day).is_err());
    Arc::make_mut(&mut candidate.snap).sessions.push(Session {
        open: t + 3900,
        close: t + 4200,
    });
    assert!(candidate.preview_window(t + 3901, day).is_err());
}
#[test]
fn a_frozen_scan_is_never_an_intraday_quote() {
    let mut s = fixture();
    let t = s.captured;
    let date = s.pairs[0].history.last().unwrap().date;
    s.sessions = vec![
        Session {
            open: t + 300,
            close: t + 520,
        },
        Session {
            open: t + 172800,
            close: t + 190000,
        },
    ];
    let state = load(s);
    assert_eq!(state.mode_at(t, date, false), Mode::Frozen);
    assert_eq!(state.mode_at(t + 300, date, true), Mode::Cache);
    assert_eq!(state.mode_at(t + 521, date, false), Mode::Cache);
    assert_eq!(state.mode_at(t + 86401, date, false), Mode::Cache);
    assert_eq!(state.mode_at(t - 3, date, false), Mode::Cache);
}

#[test]
fn dock_alert_is_independent_of_ui_paint_and_prioritizes_data_quality() {
    let snap = trading_scan();
    let at = snap.captured + 5;
    let day = snap.pairs[0].history.last().unwrap().date;
    let mut s = load(snap.clone());
    let original = s.report.clone().unwrap();
    let mut p = packet(&snap, &original, at);
    p[0].call.vega *= 1.35;
    let drifted = analyze(&snap, &s.plan, Some(&p), Some(&original.book.holdings())).unwrap();
    assert_eq!(s.alert_at(at, day, true), None);
    s.tick(0, Ok(drifted));
    assert_eq!(
        s.alert_at(at, day, true),
        Some("Vega außerhalb des Zielbands")
    );
    assert_eq!(s.alert_at(at + 23, day, true), Some("IB-Kurse veraltet"));
    assert_eq!(s.alert_at(at + 3600, day, true), None);
    s.tick(0, Err(anyhow::anyhow!("Verbindung unterbrochen")));
    assert_eq!(
        s.alert_at(at + 24, day, true),
        Some("IB-Überwachung unterbrochen")
    );
    assert_eq!(s.alert_at(at + 24, day, false), None);
    s.offline = true;
    assert_eq!(s.alert_at(at + 24, day, true), None);
    s.offline = false;
    let recovered = packet(&snap, &original, at + 42);
    s.tick(
        0,
        analyze(
            &snap,
            &s.plan,
            Some(&recovered),
            Some(&original.book.holdings()),
        ),
    );
    assert_eq!(s.alert_at(at + 42, day, true), None);
}

#[test]
fn journal_distinguishes_valid_observations_failures_and_new_models() {
    let source = trading_scan();
    let mut s = load(source.clone());
    let initial = s.report.clone().unwrap();
    let at = source.captured + 10;
    let valid = packet(&source, &initial, at);
    let qty = initial.book.holdings();
    let normal = analyze(&source, &s.plan, Some(&valid), Some(&qty)).unwrap();
    let mut shifted = packet(&source, &initial, at + 20);
    shifted[0].put.vega *= 1.16;
    let high = analyze(&source, &s.plan, Some(&shifted), Some(&qty)).unwrap();
    assert!(s.journal.events.is_empty());
    s.tick_at(1, Ok(normal.clone()), at);
    assert!(s.journal.events.is_empty());
    s.tick_at(0, Ok(normal.clone()), at);
    s.tick_at(0, Ok(normal.clone()), at);
    let captured = s.journal.clone();
    s.tick_at(0, Err(anyhow::anyhow!("Verbindung")), at + 6);
    s.tick_at(0, Err(anyhow::anyhow!("Erneuter Ausfall")), at + 9);
    s.tick_at(0, Ok(high), at + 20);
    assert_eq!(captured.events.len(), 1);
    let totals = s.journal.totals();
    assert_eq!(
        (
            totals.valid,
            totals.inside,
            totals.failed,
            totals.gaps,
            totals.recovered
        ),
        (2, 1, 2, 1, 1)
    );
    assert_eq!(totals.max_skew, 2);
    assert!(totals.max_abs > s.plan.tolerance);
    let later = packet(&source, &initial, at + 48);
    let changed = analyze(&source, &s.plan, Some(&later), Some(&qty)).unwrap();
    s.refresh_completed(Checked {
        snap: Arc::new(source.clone()),
        report: Arc::new(changed.clone()),
        result: FixedCheck {
            at: at + 48,
            elapsed_ms: 3321,
            legs: 22,
            mode: Mode::Live,
        },
    });
    let manual = s.journal.events.back().unwrap();
    assert_eq!(manual.origin, Origin::Manual);
    let row = manual.data.as_ref().unwrap();
    assert_eq!(row.latest, at + 48);
    assert_eq!(row.oldest, at + 46);
    assert!(row.gap && row.inside);
    assert_eq!(s.journal.totals().gaps, 2);
    assert_eq!(s.journal.totals().recovered, 1);
    s.publish(Model {
        snap: Arc::new(source),
        plan: s.plan.clone(),
        fixed: at + 48,
        report: Some(Arc::new(changed)),
        marks: Some(Arc::new(later)),
        live: true,
        issue: None,
    });
    assert_eq!(s.journal.events.len(), 1);
    assert_eq!(s.journal.events[0].origin, Origin::Model);
    assert_eq!(s.journal.totals().failed, 0);
    s.tick_at(0, Err(anyhow::anyhow!("Alter Abruf")), at + 49);
    assert_eq!(s.journal.events.len(), 1);
}

#[test]
fn journal_can_retain_a_whole_session_independently_of_the_sixty_point_chart() {
    // Generate 09:30–16:00 EST, one scheduled update every eight seconds.
    let mut snap = trading_scan();
    let start = snap.captured - 6 * 3600 - 30 * 60;
    snap.captured = start;
    snap.sessions = vec![Session {
        open: start,
        close: start + 23_400,
    }];
    for p in &mut snap.pairs {
        p.call.received = start;
        p.put.received = start;
        p.oi_time = start;
    }
    let mut s = load(snap);
    let qty = s.basis.as_ref().unwrap().book.holdings();
    let mut r = s.report.as_deref().unwrap().clone();
    for i in 0..2925 {
        let t = start + i * 8;
        if i == 22 || i == 23 {
            s.tick_at(0, Err(anyhow::anyhow!("Verbindung fehlt")), t);
            continue;
        }
        r.latest = t + 2;
        r.oldest = t;
        r.book.pct = if i % 3 == 0 { 1.01 } else { -1.0 };
        r.book.residual = r.book.pct * r.book.index.abs() / 100.;
        s.tick_at(0, Ok(r.clone()), t + 3);
    }
    let totals = s.journal.totals();
    assert_eq!(
        (
            totals.valid,
            totals.inside,
            totals.failed,
            totals.recovered,
            totals.gaps
        ),
        (2923, 1948, 2, 1, 1)
    );
    assert_eq!(s.journal.events.len(), 2925);
    assert_eq!(s.journal.dropped, 0);
    assert_eq!(s.readings.len(), 60);
    assert_eq!(s.basis.as_ref().unwrap().book.holdings(), qty);
    assert_eq!(s.report.as_ref().unwrap().book.holdings(), qty);
}
