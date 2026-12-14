//! Native application model. Only typed Rust values cross the UI/worker boundary.
//! The monitor and scanner use separate TWS connections and commit independently.
mod journal;
use anyhow::{Context, Result, bail, ensure};
use chrono::{NaiveDate, Utc};
use dispersion::{
    ib::{self, Feed, InterestCheck, Term},
    market::{Pair, Snapshot, default_expiry, parse_universe, today, universe},
    rebalance::{MAX_DEVIATION, MAX_DISTANCE, MAX_STRESS, MAX_WEIGHT, Method, quote_blocker},
    report::{Holding, Report, analyze, mark_frozen},
    selection::Settings,
    shock::{Response as ShockResult, Shock},
};
pub use journal::{Journal, Origin};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, time::timeout};

pub fn now() -> i64 {
    Utc::now().timestamp()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Empty,
    Cache,
    Frozen,
    Live,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Empty => "Ohne Daten",
            Self::Cache => "Archiv",
            Self::Frozen => "Frozen",
            Self::Live => "Live",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub label: String,
    pub done: usize,
    pub total: usize,
    pub scan: bool,
}
impl Progress {
    fn new(label: &str, scan: bool) -> Self {
        Self {
            label: label.into(),
            done: 0,
            total: 0,
            scan,
        }
    }
}
pub struct Repriced {
    pub result: ShockResult,
    pub crossing: f64,
    pub mode: Mode,
    pub oldest: i64,
    pub latest: i64,
}
pub struct Calendar {
    pub port: u16,
    pub dates: Vec<Term>,
    pub names: Vec<String>,
}
pub struct Coverage {
    pub port: u16,
    pub rows: Vec<InterestCheck>,
}
#[derive(Clone, Copy)]
pub struct FixedCheck {
    pub at: i64,
    pub elapsed_ms: u64,
    pub legs: usize,
    pub mode: Mode,
}
struct Checked {
    snap: Arc<Snapshot>,
    report: Arc<Report>,
    result: FixedCheck,
}

/// One observation per complete IB packet. Never seed this with a cached,
/// frozen or simulated value, and never connect periods with missing packets.
#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub time: i64,
    pub pct: f64,
    pub usd: f64,
    pub gap: bool,
}

#[derive(Clone)]
pub struct State {
    pub snap: Option<Arc<Snapshot>>,
    pub plan: Settings,
    pub report: Option<Arc<Report>>,
    // Frozen reference from the last explicit sizing. Marking never changes it.
    pub basis: Option<Arc<Report>>,
    pub last_check: Option<FixedCheck>,
    pub fixed: i64,
    pub port: u16,
    pub offline: bool,
    pub progress: Option<Progress>,
    pub issue: Option<String>,
    pub live_error: Option<String>,
    pub calendar: Option<Arc<Calendar>>,
    pub coverage: BTreeMap<NaiveDate, Arc<Coverage>>,
    pub reprice: Option<Arc<Repriced>>,
    pub liquidity: Option<Arc<dispersion::liquidity::Study>>,
    pub walk: Option<Arc<dispersion::walk::Test>>,
    pub preview: Option<Arc<Model>>,
    pub generation: u64,
    pub universe: usize,
    pub readings: VecDeque<Observation>,
    pub journal: Arc<Journal>,
    live: bool,
    // Only keep the marks from the most recent explicit model sizing on disk.
    // The automatic monitor never overwrites those marks or changes quantities.
    marks: Option<Arc<Vec<Pair>>>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    plan: Settings,
    scan: i64,
    fixed: i64,
    holdings: Vec<Holding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    marks: Option<Vec<Pair>>,
}

#[derive(Deserialize)]
struct Restored {
    #[serde(flatten)]
    snap: Snapshot,
    #[serde(default, deserialize_with = "present_model")]
    model: Option<Saved>,
}
// A scanner-only capture may omit the field. An explicit null in an app
// checkpoint is corrupted input, not a request for fresh position sizing.
fn present_model<'de, D: serde::Deserializer<'de>>(raw: D) -> Result<Option<Saved>, D::Error> {
    Saved::deserialize(raw).map(Some)
}
#[derive(Serialize)]
struct Checkpoint<'a> {
    #[serde(flatten)]
    snap: &'a Snapshot,
    model: Saved,
}
#[derive(Clone)]
pub struct Model {
    pub snap: Arc<Snapshot>,
    plan: Settings,
    pub report: Option<Arc<Report>>,
    marks: Option<Arc<Vec<Pair>>>,
    fixed: i64,
    issue: Option<String>,
    live: bool,
}
impl Model {
    fn scan_result(self, prior: bool) -> Change {
        if prior {
            Change::Preview(Arc::new(self))
        } else {
            Change::Model(Box::new(self))
        }
    }
    pub fn preview_window(&self, at: i64, day: NaiveDate) -> Result<()> {
        let snap = &self.snap;
        ensure!(
            self.report.is_some() && self.issue.is_none(),
            "Unvollständige Vorschau."
        );
        ensure!(
            snap.expiry > day
                && (0..=86400).contains(&at.saturating_sub(snap.captured))
                && snap.sessions.iter().any(|q| q.close > at),
            "Vorschau oder Kalender abgelaufen. Bitte erneut scannen."
        );
        if self.live {
            ensure!(
                !snap.frozen
                    && snap.is_open(at)
                    && snap
                        .sessions
                        .iter()
                        .any(|q| q.contains(snap.captured) && q.contains(at)),
                "Handelssitzung beendet. Bitte neu scannen."
            );
        } else {
            ensure!(
                snap.frozen
                    && !snap.is_open(at)
                    && !snap
                        .sessions
                        .iter()
                        .any(|q| q.open > snap.captured && q.open <= at),
                "Seit dem Scan hat eine Sitzung begonnen. Bitte neu scannen."
            );
        }
        Ok(())
    }
    fn persist(&self, dir: &Path) -> Result<()> {
        self.snap.validate()?;
        let model = Saved {
            plan: self.plan.clone(),
            scan: self.snap.captured,
            fixed: self.fixed,
            holdings: self
                .report
                .as_ref()
                .map(|r| r.book.holdings())
                .unwrap_or_default(),
            marks: self.marks.as_deref().cloned(),
        };
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("snapshot-{}.tmp", std::process::id()));
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(&Checkpoint {
            snap: &self.snap,
            model,
        })?)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, dir.join("latest.json"))?;
        Ok(())
    }
}

fn fresh(now: i64, oldest: i64, latest: i64) -> bool {
    oldest <= latest
        && latest <= now
        && (0..25).contains(&now.saturating_sub(oldest))
        && latest.saturating_sub(oldest) <= 12
}

impl State {
    pub fn load(port: Option<u16>, offline: bool) -> Result<Self> {
        Self::from_dir(Path::new("local"), port, offline)
    }
    fn from_dir(dir: &Path, port: Option<u16>, offline: bool) -> Result<Self> {
        let path = dir.join("latest.json");
        let mut issue = None;
        let mut plan = Settings::default();
        let mut fixed = 0;
        let mut report = None;
        let mut marks = None;
        let mut snap = None;
        if path.exists() {
            let restored = fs::read(&path).map_err(anyhow::Error::from).and_then(|b| {
                let v: Restored = serde_json::from_slice(&b)?;
                v.snap.validate()?;
                ib::check_port(v.snap.port)?;
                Ok(v)
            });
            match restored {
                Err(e) => issue = Some(format!("Aufnahme nicht lesbar. {e:#}")),
                Ok(v) => {
                    let s = v.snap;
                    fixed = s.captured;
                    let restore = || -> Result<_> {
                        // Legacy captures may predate the embedded model. Only
                        // an absent plan permits sizing from a bare snapshot.
                        let saved = match v.model {
                            Some(m) => Some(m),
                            None => match fs::read(dir.join("plan.json")) {
                                Ok(bytes) => Some(
                                    serde_json::from_slice::<Saved>(&bytes)
                                        .context("Gespeicherte Stückzahlen sind nicht lesbar")?,
                                ),
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                                Err(e) => return Err(e.into()),
                            },
                        };
                        let pinned = if let Some(m) = &saved {
                            ensure!(
                                m.scan == s.captured,
                                "Gespeicherte Stückzahlen gehören zu einem anderen Scan. Bitte Strategie neu berechnen."
                            );
                            m.plan.validate()?;
                            ensure!(
                                m.fixed >= s.captured
                                    && (m.fixed == s.captured || m.marks.is_some()),
                                "Zeitstempel der Mengen ungültig"
                            );
                            plan = m.plan.clone();
                            fixed = m.fixed;
                            marks = m.marks.clone().map(Arc::new);
                            if m.holdings.is_empty() {
                                let candidate = analyze(&s, &plan, None, None)?;
                                admit(&candidate, &plan)?;
                                bail!(
                                    "Keine festgelegten Stückzahlen. Bitte Strategie neu berechnen."
                                );
                            }
                            Some(m.holdings.as_slice())
                        } else {
                            None
                        };
                        let r = analyze(&s, &plan, marks.as_ref().map(|x| x.as_slice()), pinned)?;
                        if pinned.is_none() {
                            admit(&r, &plan)?;
                        }
                        if marks.is_some() {
                            ensure!(
                                r.latest == fixed,
                                "Zeitstempel der Neubewertung inkonsistent"
                            );
                        }
                        Ok(Arc::new(r))
                    };
                    match restore() {
                        Ok(r) => report = Some(r),
                        Err(e) => issue = Some(format!("Korb nicht verfügbar. {e:#}")),
                    }
                    snap = Some(Arc::new(s));
                }
            }
        }
        let port = port
            .or_else(|| snap.as_ref().map(|s| s.port))
            .unwrap_or(7496);
        ib::check_port(port)?;
        let universe = match universe() {
            Ok(x) => x.len() - 1,
            Err(e) => {
                issue = Some(format!("Aktienliste ungültig. {e:#}"));
                0
            }
        };
        Ok(Self {
            snap,
            plan,
            basis: report.clone(),
            last_check: None,
            report,
            fixed,
            port,
            offline,
            progress: None,
            issue,
            live_error: None,
            calendar: None,
            coverage: BTreeMap::new(),
            reprice: None,
            liquidity: None,
            walk: None,
            preview: None,
            generation: 0,
            universe,
            readings: VecDeque::new(),
            journal: Arc::default(),
            live: false,
            marks,
        })
    }
    pub fn proposed_expiry(&self) -> NaiveDate {
        let day = today();
        self.snap
            .as_ref()
            .map(|s| s.expiry)
            .filter(|e| (14..=100).contains(&(*e - day).num_days()))
            .unwrap_or_else(|| default_expiry(day))
    }
    pub fn mode(&self, at: i64) -> Mode {
        self.mode_at(at, today(), ib::in_window())
    }
    pub fn has_mark(&self) -> bool {
        matches!((&self.basis, &self.report), (Some(b), Some(r)) if !Arc::ptr_eq(b, r))
    }
    pub fn reference_frozen(&self) -> bool {
        self.marks.is_none() && self.snap.as_ref().is_some_and(|s| s.frozen)
    }
    pub fn performance(&self) -> Result<dispersion::pnl::Change> {
        let basis = self.basis.as_ref().context("Referenzkurse fehlen")?;
        let r = self.report.as_ref().context("Aktueller Korb fehlt")?;
        let intraday = self.has_mark()
            && !self.reference_frozen()
            && self.readings.back().is_some_and(|v| v.time == r.latest);
        dispersion::pnl::attribute(&basis.book, &r.book, intraday)
    }
    pub fn quote_time(&self) -> i64 {
        if !self.has_mark() {
            return self.fixed;
        }
        let latest = self.report.as_ref().map_or(self.fixed, |r| r.latest);
        self.last_check
            .filter(|c| !self.live && c.mode == Mode::Frozen && c.at >= latest)
            .map_or(latest, |c| c.at)
    }
    fn mode_at(&self, at: i64, day: NaiveDate, regular: bool) -> Mode {
        let Some(s) = &self.snap else {
            return Mode::Empty;
        };
        if self.offline
            || self.port != s.port
            || s.expiry <= day
            || self.live_error.is_some()
            || at < s.captured
        {
            return Mode::Cache;
        }
        if self.live
            && regular
            && s.is_open(at)
            && self
                .report
                .as_ref()
                .is_some_and(|r| fresh(at, r.oldest, r.latest))
        {
            return Mode::Live;
        }
        let stamp = self.quote_time();
        let frozen = self
            .last_check
            .map_or(self.reference_frozen() && self.fixed <= s.captured, |c| {
                c.mode == Mode::Frozen
            });
        if frozen
            && !self.live
            && stamp <= at
            && self.report.as_ref().is_none_or(|r| r.latest <= stamp)
            && !s.is_open(at)
            && !s
                .sessions
                .iter()
                .any(|session| session.open > stamp && session.open <= at)
            && s.sessions.iter().any(|session| session.close > at)
            && at.saturating_sub(stamp) <= 86400
        {
            return Mode::Frozen;
        }
        Mode::Cache
    }
    fn active(&self, at: i64, day: NaiveDate, regular: bool) -> bool {
        // A parallel scan may take minutes. Neither a pending job nor a failed
        // alternative expiry can disable monitoring of the existing positions.
        !self.offline
            && regular
            && self.report.is_some()
            && self.snap.as_ref().is_some_and(|s| {
                self.port == s.port && s.expiry > day && at >= s.captured && s.is_open(at)
            })
    }
    fn alert_at(&self, at: i64, day: NaiveDate, regular: bool) -> Option<&'static str> {
        if !self.active(at, day, regular) {
            return None;
        }
        if self.live_error.is_some() {
            return Some("IB-Überwachung unterbrochen");
        }
        if self.live && self.mode_at(at, day, regular) != Mode::Live {
            return Some("IB-Kurse veraltet");
        }
        (self.live && self.report.as_ref()?.book.pct.abs() > self.plan.tolerance)
            .then_some("Vega außerhalb des Zielbands")
    }
    fn publish(&mut self, model: Model) {
        self.generation += 1;
        // A runtime IB_PORT override must never trigger a cold scan of an
        // existing folder. Only a new scan changes the source connection.
        if self
            .snap
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &model.snap))
        {
            self.port = model.snap.port;
        }
        self.snap = Some(model.snap);
        self.plan = model.plan;
        self.fixed = model.fixed;
        self.report = model.report;
        self.basis = self.report.clone();
        self.last_check = None;
        self.live = model.live;
        self.marks = model.marks;
        self.live_error = None;
        self.issue = model.issue;
        self.readings.clear();
        self.journal = Arc::default();
        if self.live {
            self.record(false, Origin::Model);
        }
        self.reprice = None;
        self.liquidity = None;
        self.walk = None;
        self.preview = None;
        self.calendar = None;
        self.coverage.clear();
    }
    fn record(&mut self, interrupted: bool, origin: Origin) {
        let Some(r) = &self.report else { return };
        let time = r.latest;
        if let Some(last) = self.readings.back()
            && last.time >= time
        {
            // A corrected local clock must not fold the chart back on itself.
            self.readings.clear();
        }
        let gap = interrupted
            || self
                .readings
                .back()
                .is_some_and(|last| time.saturating_sub(last.time) >= 25);
        Arc::make_mut(&mut self.journal).record(origin, r, self.plan.tolerance, gap);
        self.readings.push_back(Observation {
            time,
            pct: r.book.pct,
            usd: r.book.residual,
            gap,
        });
        if self.readings.len() > 60 {
            self.readings.pop_front();
        }
    }
    fn tick(&mut self, generation: u64, update: Result<Report>) {
        self.tick_at(generation, update, now());
    }

    fn tick_at(&mut self, generation: u64, update: Result<Report>, at: i64) {
        if self.generation != generation {
            return;
        }
        match update {
            Ok(r) => {
                if r.latest < self.fixed
                    || self
                        .report
                        .as_ref()
                        .is_some_and(|p| p.latest > r.latest || (self.live && p.latest == r.latest))
                {
                    return;
                }
                self.report = Some(Arc::new(r));
                self.record(self.live_error.is_some(), Origin::Monitor);
                self.live = true;
                self.live_error = None;
            }
            Err(e) => {
                let message = format!("{e:#}");
                Arc::make_mut(&mut self.journal).failure(Origin::Monitor, at, &message);
                self.live_error = Some(message);
                self.live = false;
            }
        }
    }
    fn refresh_completed(&mut self, v: Checked) {
        if v.report.latest < self.fixed
            || self
                .report
                .as_ref()
                .is_some_and(|r| r.latest > v.report.latest)
        {
            return;
        }
        self.snap = Some(v.snap);
        self.last_check = Some(v.result);
        self.live = v.result.mode == Mode::Live;
        let gap = self.live_error.take().is_some();
        if self.live
            && self
                .readings
                .back()
                .is_some_and(|o| o.time == v.report.latest)
        {
            return;
        }
        self.report = Some(v.report);
        if self.live {
            self.record(gap, Origin::Manual);
        }
        self.reprice = None;
    }
}

struct Inner {
    state: State,
    cancel: Option<oneshot::Sender<()>>,
    last_scan: Option<Instant>,
}
#[derive(Clone)]
pub struct Engine(Arc<Mutex<Inner>>);

enum Change {
    Model(Box<Model>),
    Preview(Arc<Model>),
    Liquidity(dispersion::liquidity::Study),
    Walk(dispersion::walk::Test),
    Refresh(Checked),
    Calendar(Calendar),
    Coverage(NaiveDate, Coverage),
    Reprice(Arc<Repriced>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Scan,
    Liquidity,
    Walk,
    Plan,
    Refresh,
    Reprice,
    Calendar,
    Coverage(NaiveDate),
}
impl Engine {
    pub fn start(state: State) -> Self {
        let auto = !state.offline && state.snap.is_none() && state.issue.is_none();
        let (port, expiry) = (state.port, state.proposed_expiry());
        let online = !state.offline;
        let engine = Self(Arc::new(Mutex::new(Inner {
            state,
            cancel: None,
            last_scan: None,
        })));
        if auto && let Err(e) = engine.scan(port, expiry) {
            engine.0.lock().unwrap().state.issue = Some(format!("{e:#}"));
        }
        if online {
            tokio::spawn(engine.clone().monitor());
        }
        engine
    }
    pub fn view(&self) -> State {
        self.0.lock().unwrap().state.clone()
    }

    pub fn alert(&self) -> Option<&'static str> {
        self.0
            .lock()
            .unwrap()
            .state
            .alert_at(now(), today(), ib::in_window())
    }

    // Test build only. Replay an index vega shock and a feed interruption in
    // a separate offline process. Never persist, or grant a live data status.
    #[cfg(feature = "qa")]
    pub fn replay(&self) {
        let mut inner = self.0.lock().unwrap();
        let state = &mut inner.state;
        assert!(state.offline);
        let snap = state.snap.as_ref().unwrap().clone();
        let report = state.report.as_ref().unwrap().clone();
        let fixed = report.book.holdings();
        for i in 1..=60 {
            if i == 33 {
                state.tick_at(
                    state.generation,
                    Err(anyhow::anyhow!("Testunterbrechung")),
                    snap.captured + 10 * i,
                );
                continue;
            }
            let mut input = selected(&snap, &report);
            for p in &mut input {
                let t = snap.captured + 10 * i;
                p.call.received = t;
                p.put.received = t;
                p.oi_time = t;
                p.frozen = false;
                if p.symbol == "SPX" {
                    let factor =
                        1. + 0.011 * (i as f64 / 4.).sin() + 0.004 * (i - 47).max(0) as f64;
                    p.call.vega *= factor;
                    p.put.vega *= factor;
                }
            }
            state.tick(
                state.generation,
                analyze(&snap, &state.plan, Some(&input), Some(&fixed)),
            );
        }
        assert_eq!(state.mode(now()), Mode::Cache);
        assert_eq!(state.readings.len(), 59);
        assert!(state.readings[32].gap);
        let after = state.report.as_ref().unwrap();
        assert!(after.book.pct.abs() > state.plan.tolerance);
        assert!(
            after
                .rebalance
                .target
                .as_ref()
                .is_some_and(|p| !p.changes.is_empty())
        );
        for (case, option) in [
            ("Kosten", &after.rebalance.cost),
            ("Halbes Band", &after.rebalance.buffer),
            ("Zielgewichte", &after.rebalance.target),
        ] {
            if let Some(v) = option {
                println!(
                    "{case} · {} Kontrakte · {:.2} USD · {:.4} % Rest · {:.3} % Stress · {:.2} % Abstand · Suchlimit {}",
                    v.contracts,
                    v.crossing,
                    v.pct,
                    v.stress_pct,
                    v.distance * 100.,
                    v.limited
                );
            }
        }
        assert!(fixed.iter().all(|h| {
            after
                .book
                .rows
                .iter()
                .any(|r| r.qty == h.qty && r.call.id == h.call && r.put.id == h.put)
        }));
        state.issue = Some("OFFLINE-TEST · simulierter Vega-Schock auf feste Modellmengen".into());
    }
    pub fn dismiss(&self) {
        self.0.lock().unwrap().state.issue = None;
    }
    #[cfg(feature = "qa")]
    pub fn exercise_preview(&self) {
        let state = self.view();
        assert!(state.offline && state.preview.is_none());
        let dropped = state.report.as_ref().unwrap().book.rows[5].symbol.clone();
        let mut snap = (*state.snap.unwrap()).clone();
        assert!(snap.frozen);
        snap.pairs.retain(|p| p.symbol != dropped);
        snap.issues.push(dispersion::market::Issue {
            symbol: dropped,
            reason: "QA · ausgelassene Aktie".into(),
        });
        let plan = state.plan;
        self.task("OFFLINE-TEST · Folgescan", Job::Plan, 10, async move {
            let report = analyze(&snap, &plan, None, None)?;
            admit(&report, &plan)?;
            Ok(Model {
                fixed: snap.captured,
                snap: Arc::new(snap),
                plan,
                report: Some(Arc::new(report)),
                marks: None,
                live: false,
                issue: None,
            }
            .scan_result(true))
        })
        .unwrap();
    }

    #[cfg(feature = "qa")]
    pub fn exercise_pnl(&self) {
        let mut inner = self.0.lock().unwrap();
        let state = &mut inner.state;
        assert!(state.offline && !state.has_mark());
        let snap = state.snap.as_ref().unwrap();
        let initial = state.basis.as_ref().unwrap();
        let at = state.fixed + 300;
        let mut inputs = selected(snap, initial);
        for (i, pair) in inputs.iter_mut().enumerate() {
            let ds = pair.spot()
                * if i == 0 {
                    -0.004
                } else {
                    0.008 * (i as f64).sin()
                };
            let vol = if i == 0 {
                0.25
            } else {
                0.36 * (i as f64).cos()
            };
            pair.oi_time = at - 3;
            pair.frozen = true;
            for leg in [&mut pair.call, &mut pair.put] {
                leg.received = at;
                let effect = leg.delta * ds + 0.5 * leg.gamma * ds * ds + leg.vega * vol;
                let price_move = effect.max(-leg.bid * 0.25);
                leg.bid += price_move;
                leg.ask += price_move + 0.01;
                leg.model += effect.max(-leg.model * 0.25) + 0.01;
                leg.spot += ds;
                leg.iv += vol / 100.;
            }
        }
        let report = mark_frozen(snap, &state.plan, &inputs, &initial.book.holdings(), at).unwrap();
        state.refresh_completed(Checked {
            snap: snap.clone(),
            report: Arc::new(report),
            result: FixedCheck {
                at,
                elapsed_ms: 0,
                legs: inputs.len() * 2,
                mode: Mode::Frozen,
            },
        });
        state.issue = Some("OFFLINE-TEST  ·  Simulierte Bewegung von Kursen und IV".into());
    }
    pub fn configure(&self, source: &str) -> Result<()> {
        let names = parse_universe(source)?;
        let mut inner = self.0.lock().unwrap();
        ensure!(
            inner.state.progress.is_none(),
            "Bitte die laufende Abfrage abwarten."
        );
        ensure!(
            names.len() > inner.state.plan.count,
            "Zu wenige Werte für die gewählte Korbgröße."
        );
        let tmp = format!("local/universe-{}.tmp", std::process::id());
        fs::write(&tmp, source)?;
        fs::rename(tmp, "local/universe.txt")?;
        inner.state.universe = names.len() - 1;
        // A pending scan was generated for the former list. It must not be
        // offered as the result of the newly configured universe.
        inner.state.preview = None;
        inner.state.calendar = None;
        inner.state.coverage.clear();
        inner.state.issue = None;
        Ok(())
    }
    pub fn cancel_scan(&self) {
        let mut inner = self.0.lock().unwrap();
        if inner.state.progress.as_ref().is_some_and(|x| x.scan)
            && let Some(stop) = inner.cancel.take()
        {
            let _ = stop.send(());
        }
    }

    fn task<F>(&self, label: &str, job: Job, seconds: u64, work: F) -> Result<()>
    where
        F: Future<Output = Result<Change>> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let generation = {
            let mut inner = self.0.lock().unwrap();
            ensure!(
                inner.state.progress.is_none(),
                "Eine Berechnung läuft bereits."
            );
            let scan = job == Job::Scan;
            if scan {
                ensure!(
                    inner.last_scan.is_none_or(|t| t.elapsed().as_secs() >= 20),
                    "Zwischen zwei Scans bitte 20 Sekunden warten."
                );
                inner.last_scan = Some(Instant::now());
            }
            match job {
                Job::Reprice => inner.state.reprice = None,
                Job::Calendar => {
                    inner.state.calendar = None;
                    inner.state.coverage.clear();
                }
                Job::Coverage(d) => {
                    inner.state.coverage.remove(&d);
                }
                Job::Scan => inner.state.preview = None,
                Job::Plan | Job::Refresh | Job::Liquidity | Job::Walk => {}
            }
            inner.state.issue = None;
            inner.state.progress = Some(Progress::new(label, scan));
            inner.cancel = Some(tx);
            inner.state.generation
        };
        let engine = self.clone();
        tokio::spawn(async move {
            let completion = tokio::select! {
                _=rx=>Err(anyhow::anyhow!("Scan abgebrochen. Bisherige Daten bleiben erhalten.")),
                x=timeout(Duration::from_secs(seconds),work)=>x.context("Zeitlimit der Anfrage erreicht").and_then(|v|v)
            };
            // Storage runs outside the desk lock and is atomic together with the
            // model quantities. Cancellation no longer applies after acquisition.
            let completion = completion.and_then(|out| {
                if let Change::Model(m) = &out {
                    m.persist(Path::new("local"))
                        .context("Speichern fehlgeschlagen")?;
                }
                Ok(out)
            });
            let mut inner = engine.0.lock().unwrap();
            inner.cancel = None;
            let state = &mut inner.state;
            state.progress = None;
            if state.generation != generation {
                return;
            }
            match completion {
                Ok(Change::Model(m)) => state.publish(*m),
                Ok(Change::Preview(m)) => state.preview = Some(m),
                Ok(Change::Liquidity(v)) => state.liquidity = Some(Arc::new(v)),
                Ok(Change::Walk(v)) => state.walk = Some(Arc::new(v)),
                Ok(Change::Refresh(v)) => state.refresh_completed(v),
                Ok(Change::Calendar(v)) => {
                    state.calendar = Some(Arc::new(v));
                    state.coverage.clear();
                }
                Ok(Change::Coverage(d, v)) => {
                    state.coverage.insert(d, Arc::new(v));
                }
                Ok(Change::Reprice(v)) => {
                    if state.mode(now()) == v.mode {
                        state.reprice = Some(v);
                    } else {
                        state.issue = Some("Datenmodus geändert. Neubewertung verworfen.".into())
                    }
                }
                Err(e) => {
                    if job == Job::Refresh {
                        let at = now();
                        let message = format!("{e:#}");
                        if state.active(at, today(), ib::in_window()) {
                            Arc::make_mut(&mut state.journal).failure(Origin::Manual, at, &message);
                        }
                        state.live_error = Some(message);
                        state.live = false;
                    } else {
                        state.issue = Some(format!("{e:#}"));
                    }
                }
            }
        });
        Ok(())
    }
    /// Fetch only the exact fixed options and common trading hours. The model
    /// baseline, its timestamps, daily inputs and all quantities stay immutable.
    pub fn refresh(&self) -> Result<()> {
        let s = self.view();
        ensure!(!s.offline, "Offline-Modus");
        let mut snap = s.snap.context("Scan fehlt")?;
        ensure!(
            snap.port == s.port,
            "Port gewechselt. Für diesen Anschluss bitte einen vollständigen IB-Scan starten."
        );
        let previous = s.report.context("Zuerst einen Korb laden.")?;
        ensure!(
            snap.expiry > today() && now() >= s.fixed,
            "Verfall erreicht oder Uhrzeit ungültig. Bitte neu scannen."
        );
        let total = 2 * previous.book.rows.len();
        self.task(
            &format!("{total} Serien bei IB prüfen"),
            Job::Refresh,
            60,
            async move {
                let started = Instant::now();
                let feed = Feed::connect(s.port, 19620).await?;
                let result = feed.check_fixed(selected(&snap, &previous)).await;
                feed.close().await;
                let data = result?;
                ensure!(
                    data.captured >= s.fixed,
                    "Uhrzeit hat sich geändert. Bitte nochmals abrufen."
                );
                Arc::make_mut(&mut snap).sessions = data.sessions;
                let holdings = previous.book.holdings();
                let (r, mode) = if data.frozen {
                    let r = mark_frozen(&snap, &s.plan, &data.pairs, &holdings, data.captured)?;
                    ensure!(
                        !snap.is_open(now()),
                        "Sitzung hat begonnen. Bitte neu abrufen."
                    );
                    (r, Mode::Frozen)
                } else {
                    let r = analyze(&snap, &s.plan, Some(&data.pairs), Some(&holdings))?;
                    current(&snap, &r)?;
                    (r, Mode::Live)
                };
                Ok(Change::Refresh(Checked {
                    snap,
                    report: Arc::new(r),
                    result: FixedCheck {
                        at: data.captured,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        legs: total,
                        mode,
                    },
                }))
            },
        )
    }
    pub fn scan(&self, port: u16, expiry: NaiveDate) -> Result<()> {
        ib::check_port(port)?;
        let state = self.view();
        ensure!(!state.offline, "Offline-Modus");
        ensure!(
            (7..=100).contains(&(expiry - today()).num_days()),
            "Verfall muss 7 bis 100 Tage entfernt liegen."
        );
        let engine = self.clone();
        self.task(
            "TWS verbinden",
            Job::Scan,
            1800.max(state.universe as u64 * 12),
            async move {
                let feed = Feed::connect(port, 19613).await?;
                let result = async {
                    let progress = |label: &str, done: usize, total: usize| {
                        engine.0.lock().unwrap().state.progress = Some(Progress {
                            label: label.into(),
                            done,
                            total,
                            scan: true,
                        });
                    };
                    let snap = feed.scan_with(expiry, &state.plan, &progress).await?;
                    ensure!(
                        snap.pairs.len() > 10,
                        "Nur {} Aktien mit vollständigen Daten. Abos und Verfall prüfen.",
                        snap.pairs.len().saturating_sub(1)
                    );
                    if !snap.frozen {
                        progress("Korb gemeinsam aktualisieren", 0, state.plan.count + 1);
                    }
                    finish_scan(&feed, snap, state.plan, state.report.is_some()).await
                }
                .await;
                feed.close().await;
                result.map(|m| m.scan_result(state.report.is_some()))
            },
        )
    }
    pub fn reject_preview(&self, shown: &Arc<Model>) {
        let mut inner = self.0.lock().unwrap();
        if inner.state.progress.is_none()
            && inner
                .state
                .preview
                .as_ref()
                .is_some_and(|m| Arc::ptr_eq(m, shown))
        {
            inner.state.preview = None;
        }
    }

    pub fn accept_preview(&self, shown: &Arc<Model>) -> Result<()> {
        let state = self.view();
        let pending = state.preview.context("Vorschau fehlt")?;
        ensure!(
            Arc::ptr_eq(shown, &pending) && pending.plan == state.plan,
            "Die Vorschau hat sich geändert."
        );
        pending.preview_window(now(), today())?;
        ensure!(!pending.live || !state.offline, "Offline-Modus");
        self.task("Neuen Korb prüfen", Job::Plan, 35, async move {
            let mut model = (*pending).clone();
            let r = model.report.as_ref().context("Vorschau unvollständig")?;
            if model.live {
                let feed = Feed::connect(model.snap.port, 19616).await?;
                let result = feed.monitor(selected(&model.snap, r)).await;
                feed.close().await;
                let pairs = result?;
                let checked = analyze(
                    &model.snap,
                    &model.plan,
                    Some(&pairs),
                    Some(&r.book.holdings()),
                )?;
                current(&model.snap, &checked)?;
                model.fixed = checked.latest;
                model.report = Some(Arc::new(checked));
                model.marks = Some(Arc::new(pairs));
            }
            model.preview_window(now(), today())?;
            let result = model.report.as_ref().context("Neuer Korb fehlt")?;
            admit(result, &model.plan)?;
            Ok(Change::Model(Box::new(model)))
        })
    }

    pub fn rolling_test(&self) -> Result<()> {
        let state = self.view();
        if state.walk.is_some() {
            return Ok(());
        }
        let snap = state.snap.context("Scan fehlt")?;
        let index = state
            .basis
            .as_ref()
            .context("Ausgangskorb fehlt")?
            .book
            .index;
        self.task("Zeitfenster berechnen", Job::Walk, 60, async move {
            let result = tokio::task::spawn_blocking(move || {
                dispersion::walk::compare(&snap, &state.plan, index)
            })
            .await??;
            Ok(Change::Walk(result))
        })
    }

    pub fn compare_liquidity(&self) -> Result<()> {
        let state = self.view();
        if state.liquidity.is_some() {
            return Ok(());
        }
        let snap = state.snap.context("Scan fehlt")?;
        self.task(
            "Mindest-OI und Spreads vergleichen",
            Job::Liquidity,
            120,
            async move {
                let v = tokio::task::spawn_blocking(move || {
                    dispersion::liquidity::compare(&snap, &state.plan)
                })
                .await??;
                Ok(Change::Liquidity(v))
            },
        )
    }

    pub fn apply(&self, plan: Settings) -> Result<()> {
        self.size_with_plan(plan, false)
    }

    pub fn apply_liquidity(
        &self,
        shown: &Arc<dispersion::liquidity::Study>,
        index: usize,
    ) -> Result<()> {
        let current = self.view().liquidity.context("Vergleich fehlt")?;
        ensure!(
            Arc::ptr_eq(&current, shown),
            "Korb hat sich geändert. Bitte erneut vergleichen."
        );
        let choice = current
            .variants
            .get(index)
            .context("Filtervariante fehlt")?;
        ensure!(
            index > 0 && choice.blocker.is_none() && choice.checks.is_empty(),
            "Filtervariante enthält Risikohinweise."
        );
        self.size_with_plan(choice.plan.clone(), true)
    }

    fn size_with_plan(&self, plan: Settings, strict: bool) -> Result<()> {
        plan.validate()?;
        let state = self.view();
        let snap = state.snap.context("Erst IB-Daten laden.")?;
        ensure!(
            snap.port == state.port,
            "Der Korb stammt von einem anderen Anschluss. Bitte zuerst einen IB-Scan starten."
        );
        let live = !state.offline && snap.is_open(now()) && ib::in_window();
        self.task("Korb berechnen", Job::Plan, 35, async move {
            let preview = analyze(&snap, &plan, None, None)?;
            let (r, marks, fixed) = if live {
                let feed = Feed::connect(state.port, 19616).await?;
                let result = feed.monitor(selected(&snap, &preview)).await;
                feed.close().await;
                let pairs = result?;
                let r = analyze(&snap, &plan, Some(&pairs), None)?;
                current(&snap, &r)?;
                let fixed = r.latest;
                (r, Some(Arc::new(pairs)), fixed)
            } else {
                ensure!(
                    state.offline || !ib::in_window() || !snap.is_open(now()),
                    "Sitzung hat begonnen. Bitte neu berechnen."
                );
                (preview, None, snap.captured)
            };
            admit_plan(&r, &plan, strict)?;
            Ok(Change::Model(Box::new(Model {
                snap,
                plan,
                report: Some(Arc::new(r)),
                marks,
                fixed,
                issue: None,
                live,
            })))
        })
    }
    pub fn rebalance(&self, shown: &State, method: Method) -> Result<()> {
        let latest = self.view();
        let r = shown.report.clone().context("Kein aktiver Korb")?;
        ensure!(
            latest.generation == shown.generation
                && latest.report.as_ref().is_some_and(|v| Arc::ptr_eq(v, &r)),
            "Neues IB-Paket eingetroffen. Bitte Vorschlag erneut prüfen."
        );
        ensure!(
            latest.mode(now()) == Mode::Live,
            "Anpassungen benötigen aktuelle Live-Kurse."
        );
        let next = r
            .rebalance
            .get(method)
            .filter(|p| p.available())
            .context("Keine zulässige Änderung")?
            .holdings
            .clone();
        let snap = latest.snap.context("Scan fehlt")?;
        let plan = latest.plan;
        self.task("Mengen bei IB prüfen", Job::Plan, 35, async move {
            let feed = Feed::connect(latest.port, 19616).await?;
            let result = feed.monitor(selected(&snap, &r)).await;
            feed.close().await;
            let pairs = result?;
            let verified = verify_rebalance(&snap, &plan, &r, &pairs, &next, method)?;
            current(&snap, &verified)?;
            Ok(Change::Model(Box::new(Model {
                snap,
                plan,
                fixed: verified.latest,
                report: Some(Arc::new(verified)),
                marks: Some(Arc::new(pairs)),
                live: true,
                issue: None,
            })))
        })
    }

    pub fn reprice(&self, shock: Shock) -> Result<()> {
        shock.validate()?;
        let state = self.view();
        let mode = state.mode(now());
        ensure!(
            matches!(mode, Mode::Live | Mode::Frozen),
            "Für die Neubewertung zuerst aktuelle IB-Daten laden."
        );
        let s = state.snap.context("Keine Daten")?;
        let r = state.report.context("Kein Korb")?;
        let plan = state.plan;
        self.task("IB berechnet Optionspreise", Job::Reprice, 45, async move {
            let feed = Feed::connect(state.port, 19615).await?;
            let result = ShockResult::calculate(&feed, &r.book, s.expiry, shock, &plan).await;
            feed.close().await;
            Ok(Change::Reprice(Arc::new(Repriced {
                result: result?,
                mode,
                crossing: r.book.crossing,
                oldest: r.oldest,
                latest: r.latest,
            })))
        })
    }
    pub fn terms(&self, port: u16, expiry: Option<NaiveDate>) -> Result<()> {
        ib::check_port(port)?;
        let state = self.view();
        ensure!(!state.offline, "Offline-Modus");
        let min = if expiry.is_some() {
            state.plan.min_oi
        } else {
            state.plan.required_oi("SPX")
        };
        if let Some(d) = expiry {
            ensure!(
                (14..=50).contains(&(d - today()).num_days()),
                "OI-Vorprüfung nur für 14–50 Tage."
            );
            let r = state.report.context("Erst einen Korb laden.")?;
            ensure!(
                (0..=86400).contains(&(now() - r.oldest)),
                "Referenzkurse älter als 24 Stunden. Neu scannen."
            );
            let stocks = r.book.rows[1..]
                .iter()
                .map(|r| (r.symbol.clone(), r.spot))
                .collect();
            self.task(
                "Open Interest der Aktien prüfen",
                Job::Coverage(d),
                100,
                async move {
                    let feed = Feed::connect(port, 19617).await?;
                    let result = feed.check_stocks(stocks, d, min).await;
                    feed.close().await;
                    Ok(Change::Coverage(
                        d,
                        Coverage {
                            port,
                            rows: result?,
                        },
                    ))
                },
            )
        } else {
            let names = if let Some(r) = state.report {
                r.book.rows[1..]
                    .iter()
                    .map(|r| r.symbol.clone())
                    .collect::<Vec<_>>()
            } else {
                universe()?
                    .into_iter()
                    .skip(1)
                    .take(state.plan.count)
                    .map(|p| p.0)
                    .collect()
            };
            self.task(
                "Gemeinsame Verfälle prüfen",
                Job::Calendar,
                120,
                async move {
                    let feed = Feed::connect(port, 19617).await?;
                    let result = feed.terms(names.clone(), min).await;
                    feed.close().await;
                    Ok(Change::Calendar(Calendar {
                        port,
                        names,
                        dates: result?,
                    }))
                },
            )
        }
    }

    async fn monitor(self) {
        let mut connection: Option<(u16, Feed)> = None;
        let mut delay = 1;
        loop {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            let state = self.view();
            if !state.active(now(), today(), ib::in_window()) {
                if let Some((_, feed)) = connection.take() {
                    feed.close().await;
                }
                delay = 5;
                continue;
            }
            let snap = state.snap.unwrap();
            let report = state.report.unwrap();
            let work = async {
                if connection.as_ref().is_some_and(|(p, _)| *p != state.port)
                    && let Some((_, old)) = connection.take()
                {
                    old.close().await;
                }
                if connection.is_none() {
                    connection = Some((state.port, Feed::connect(state.port, 19614).await?));
                }
                let feed = &connection.as_ref().unwrap().1;
                let pairs = feed.monitor(selected(&snap, &report)).await?;
                let r = analyze(
                    &snap,
                    &state.plan,
                    Some(&pairs),
                    Some(&report.book.holdings()),
                )?;
                current(&snap, &r)?;
                Ok(r)
            };
            let result = timeout(Duration::from_secs(22), work)
                .await
                .context("Live-Timeout")
                .and_then(|v| v);
            let failed = result.is_err();
            self.0.lock().unwrap().state.tick(state.generation, result);
            if failed && let Some((_, feed)) = connection.take() {
                feed.close().await;
            }
            delay = if failed { 25 } else { 8 };
        }
    }
}

fn current(s: &Snapshot, r: &Report) -> Result<()> {
    let at = now();
    ensure!(
        at >= s.captured && ib::in_window() && s.is_open(at) && s.expiry > today(),
        "IB-Sitzung beendet oder Kalender veraltet."
    );
    ensure!(
        fresh(at, r.oldest, r.latest),
        "Zeitversatz im IB-Paket zu groß."
    );
    Ok(())
}
/// Recheck exactly the quantities the user saw. Never silently substitute a
/// different hedge if quotes move between display and the second IB packet.
fn verify_rebalance(
    s: &Snapshot,
    plan: &Settings,
    before: &Report,
    quotes: &[Pair],
    next: &[Holding],
    method: Method,
) -> Result<Report> {
    let preview = before
        .rebalance
        .get(method)
        .filter(|p| p.available())
        .context("Anpassung nicht verfügbar")?;
    ensure!(
        preview.holdings == next,
        "Anpassung weicht von der Anzeige ab."
    );
    let current = analyze(s, plan, Some(quotes), Some(&before.book.holdings()))?;
    if method != Method::Target {
        ensure!(
            current.book.pct.abs() > plan.tolerance
                || current.book.rows.iter().any(|r| r.qty.abs() > r.cap),
            "Das Modell ist wieder im Zielband. Bisherige Mengen beibehalten."
        );
    }
    let after = analyze(s, plan, Some(quotes), Some(next))?;
    admit(&after, plan)?;
    ensure!(
        method != Method::Buffer || after.book.pct.abs() <= plan.tolerance * 0.5,
        "Die angezeigten Mengen würden das halbe Zielband inzwischen verfehlen."
    );
    ensure!(
        after.book.distance <= MAX_DISTANCE
            && after.book.stress.abs() / after.book.index.abs() <= MAX_STRESS
            && after.book.rows[1..]
                .iter()
                .all(|r| r.weight <= MAX_WEIGHT && (r.weight - r.target).abs() <= MAX_DEVIATION),
        "Stress-Vega oder Konzentration überschreitet inzwischen die Grenzen."
    );
    let actual = dispersion::turnover::between(&current.book, &after.book)?;
    ensure!(
        actual.spread <= preview.crossing + 0.005 && actual.contracts == preview.contracts,
        "Die Spreadkosten oder der Umfang haben sich geändert. Bitte erneut prüfen."
    );
    Ok(after)
}
fn admit_plan(r: &Report, plan: &Settings, strict: bool) -> Result<()> {
    admit(r, plan)?;
    if strict && let Some(warning) = r.checks.first() {
        bail!("Filter nicht übernommen. Die Neubewertung meldet ein Risiko. {warning}");
    }
    Ok(())
}
// Entry constraints apply to a new model only. Marking a previously pinned
// model is mandatory even when its liquidity deteriorates or its vega drifts.
fn admit(r: &Report, plan: &Settings) -> Result<()> {
    ensure!(
        r.book.pct.is_finite() && r.book.pct.abs() <= plan.tolerance,
        "Zielband ±{:.2} % verfehlt. Faktorrest {:+.3} %. Bitte Strategie anpassen.",
        plan.tolerance,
        r.book.pct
    );
    if let Some(reason) = quote_blocker(&r.book, plan) {
        bail!("{reason}");
    }
    for row in &r.book.rows {
        ensure!(
            row.qty.abs() <= row.cap,
            "{} überschreitet das Limit von {} Straddles. Bitte Modellgröße reduzieren.",
            row.class,
            row.cap
        );
    }
    Ok(())
}
fn selected(s: &Snapshot, r: &Report) -> Vec<Pair> {
    s.pairs
        .iter()
        .filter(|p| {
            r.book
                .rows
                .iter()
                .any(|r| r.call.id == p.call.id && r.put.id == p.put.id)
        })
        .cloned()
        .collect()
}

// The initial universe scan is intentionally sequential. It is not a coherent
// set of live quotes. Refresh every selected conId in a single batch, then
// repeat selection with the refreshed spreads and OI. If any name changes,
// require a new complete batch before accepting the model.
fn integrate(
    s: &mut Snapshot,
    plan: &Settings,
    quotes: Vec<Pair>,
    at: i64,
) -> Result<Option<Report>> {
    ensure!(
        !s.frozen,
        "Frozen-Aufnahme darf nicht mit Live-Serien vermischt werden."
    );
    let preliminary = analyze(s, plan, None, None)?;
    let priced = analyze(s, plan, Some(&quotes), Some(&preliminary.book.holdings()))?;
    ensure!(
        at >= s.captured && fresh(at, priced.oldest, priced.latest),
        "Live-Paket ist nicht aktuell."
    );
    for p in &quotes {
        let target = s
            .pairs
            .iter_mut()
            .find(|x| x.call.id == p.call.id && x.put.id == p.put.id)
            .context("Kontraktwechsel im Live-Paket")?;
        *target = p.clone();
    }
    s.captured = at;
    let r = analyze(s, plan, None, None)?;
    let complete = r.book.rows.iter().all(|row| {
        quotes
            .iter()
            .any(|p| p.call.id == row.call.id && p.put.id == row.put.id)
    });
    Ok(complete.then_some(r))
}

async fn finish_scan(feed: &Feed, mut s: Snapshot, plan: Settings, prior: bool) -> Result<Model> {
    let live = !s.frozen;
    let initial = analyze(&s, &plan, None, None);
    let mut issue = None;
    let mut report = match initial {
        Ok(r) => Some(r),
        Err(e) if prior => bail!("Scan nicht übernommen. {e:#}"),
        Err(e) => {
            issue = Some(format!("{e:#}"));
            None
        }
    };
    if live && report.is_some() {
        let mut stable = false;
        for _ in 0..3 {
            let quotes = feed.monitor(selected(&s, report.as_ref().unwrap())).await?;
            if let Some(repriced) = integrate(&mut s, &plan, quotes, now())? {
                current(&s, &repriced)?;
                report = Some(repriced);
                stable = true;
                break;
            }
            report = Some(analyze(&s, &plan, None, None)?);
        }
        ensure!(
            stable,
            "Korb bei aktuellen Spreads nicht stabil. Bisheriger Korb bleibt erhalten."
        );
    }
    ensure!(
        live || !s.is_open(now()) || !ib::in_window(),
        "Sitzung hat begonnen. Erneut scannen."
    );
    if let Some(r) = &report
        && let Err(e) = admit(r, &plan)
    {
        ensure!(!prior, "Scan nicht übernommen. {e:#}");
        issue = Some(format!("{e:#}"));
        report = None;
    }
    let fixed = s.captured;
    Ok(Model {
        snap: Arc::new(s),
        plan,
        report: report.map(Arc::new),
        marks: None,
        fixed,
        live,
        issue,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_skewed_or_future_ticks_cannot_be_live() {
        assert!(fresh(100, 76, 88));
        assert!(!fresh(100, 75, 87));
        assert!(fresh(100, 100, 100));
        assert!(!fresh(100, 74, 85));
        assert!(!fresh(100, 85, 98));
        assert!(!fresh(100, 95, 101));
        assert!(!fresh(100, 99, 97));
    }
}

#[cfg(test)]
mod entry_tests;
#[cfg(test)]
mod lifecycle;
