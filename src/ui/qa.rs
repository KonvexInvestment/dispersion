//! Native Metal regression runner. Only present in explicitly instrumented builds.
//! Drives the real egui pointer input and captures the actual GPU output.
use super::*;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    env, fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

thread_local! {static RECTS: RefCell<HashMap<String,Rect>> = RefCell::new(HashMap::new());}
pub(super) fn register(ui: &Ui, r: Rect, name: &str) {
    if ui.clip_rect().contains(r.center()) {
        RECTS.with_borrow_mut(|m| {
            m.insert(name.into(), r);
        });
    }
}
enum Action {
    Click(&'static str),
    Shot(&'static str),
    Wait,
    Scroll(f32),
    End,
    Close,
    Verify(usize),
    Inspect,
    Enter(&'static str),
    Replace(String),
    Reset,
    Detail,
    CheckResult,
    CheckFixed,
    CheckDisconnect,
    SimulatePnl,
    StageScan,
    AssertStage(bool, bool),
    CheckPnl,
    CheckLiquidity,
    CheckWalk,
    CheckJournal,
    CheckTerms,
    CheckList,
    CheckFailure,
    Replay,
}
pub(super) struct Driver {
    steps: VecDeque<Action>,
    hold: usize,
    pointer: Option<(Pos2, bool)>,
    text: Option<String>,
    replace: bool,
    save: Arc<AtomicBool>,
    dir: PathBuf,
    started: Instant,
    last: String,
    idle: bool,
}
impl Driver {
    pub fn new() -> Self {
        use Action::*;
        let profile = env::var("DISPERSION_QA").unwrap_or_default();
        let mut steps=match profile.as_str(){
            "journal"=>vec![Click("Kennzahl Faktor-Vega / Pkt."),Click("Protokoll"),Shot("journal-empty"),Close,Replay,Click("Kennzahl Faktor-Vega / Pkt."),Click("Protokoll"),CheckJournal,Shot("journal"),Close,Click("IB-Daten"),Scroll(655.),Shot("journal-link"),Click("Sitzungsprotokoll"),CheckJournal,Shot("journal-data"),Close],
            "walk"=>vec![Click("Risiko"),Scroll(640.),Click("Weitere Zeitfenster"),Wait,CheckWalk,Shot("walk"),Close],
            "watchlist"=>vec![Verify(10),Scroll(610.),Click("TWS-Liste"),Shot("watchlist"),Close,Click("IB-Daten"),Click("Aktienliste"),Click("Listentext"),Replace("SYm, BAD, SMART".into()),Shot("list-error"),Click("Listentext"),Replace(["AAPL","AMZN","NVDA","META","MS","UNH","LRCX","KO","CSCO","SBUX"].iter().map(|sym|format!("DES, {sym}, STK, SMART,,,,")).collect::<Vec<_>>().join("\n")),Shot("list-tws"),Click("Liste speichern"),Shot("tws-import")],
            "review"=>vec![Verify(10),StageScan,Wait,AssertStage(true,false),Shot("notice"),Click("Hinweis Vergleichen"),Shot("preview"),Click("Scan verwerfen"),AssertStage(false,false),StageScan,Wait,Click("Hinweis Vergleichen"),Click("Scan übernehmen"),Wait,Verify(10),AssertStage(false,true),Shot("adopted")],
            "liquidity"=>vec![Verify(10),Click("Korbwahl"),Click("Kosten & OI"),Wait,Shot("liquidity"),Click("Filtervariante 1"),Shot("limited"),Click("Filtervariante 2"),Shot("oi2000"),Click("Filter anwenden"),Wait,Verify(10),CheckLiquidity,Shot("liquid-basket")],
            "reload-liquidity"=>vec![Verify(10),CheckLiquidity,Click("Strategie"),Shot("split-oi")],
            "pnl"|"pnl15"=>vec![Click("P&L"),CheckPnl,Shot("reference"),SimulatePnl,CheckPnl,Shot("pnl"),Scroll(520.),Click("Beiträge-IB-Greeks"),Shot("pnl-greeks"),Click("P&L SPXW"),Shot("pnl-detail"),Close],
            "prepare15"=>vec![Verify(10),Click("Strategie"),Click("Korbgröße-15 Aktien"),Click("Korb berechnen"),Wait,Verify(15),Shot("prepared")],
            "disconnect"=>vec![Verify(10),Click("Kurse laden"),Wait,CheckDisconnect,Shot("disconnected"),Click("IB-Daten"),Shot("unavailable")],
            "fixed"=>vec![Verify(10),Click("Kurse laden"),Shot("collect"),Wait,CheckFixed,Shot("checked"),Click("IB-Daten"),Scroll(630.),Shot("verified")],
            "fixed15"=>vec![Verify(15),Click("Kurse laden"),Wait,CheckFixed,Shot("fifteen")],
            "monitor"=>vec![Verify(10),Click("Kennzahl Faktor-Vega / Pkt."),Shot("monitor"),Click("Grenzwerte"),Shot("monitor-limits"),Close,Click("Status Faktor-Vega"),Click("Vega-Modell"),Shot("explanation"),Close],
            "replay"=>vec![Verify(10),Replay,Click("Status Faktor-Vega"),Shot("replay"),Click("Vega-Anpassung-Halbes Band"),Shot("buffer"),Click("Vega-Anpassung-Zielgewichte"),Shot("retarget"),Close,Shot("drift")],
            "list"=>vec![Click("IB-Daten"),Click("Aktienliste"),Shot("universe"),
                Click("Listentext"),Replace("KO\nAAPL\nAMZN\nNVDA\nMS\nCSCO\nLRCX\nMETA\nUNH\nSBUX\nVZ\nDIS\nNKE\nWMT\nUBER\nPLTR\nBRK.B\nBF.B".to_string()),
                Shot("universe-import"),Click("Liste speichern"),CheckList,Shot("universe-saved")],
            "list-scan"=>vec![CheckList,Click("IB-Scan"),Click("Scan starten"),Shot("list-scanning"),Wait,Click("Hinweis Vergleichen"),Shot("list-review"),Click("Scan übernehmen"),Wait,Verify(10),Shot("list-complete"),Click("Korbwahl"),Shot("list-selection")],
            "cancel"=>vec![Verify(10),Click("IB-Scan"),Click("Scan starten"),Click("Abbrechen"),Wait,CheckFailure,Shot("cancelled")],
            "failure"=>vec![Verify(10),Click("IB-Scan"),Click("Verfallsdatum"),Replace((today()+chrono::Days::new(14)).format("%d.%m.%Y").to_string()),
                Shot("invalid-expiry"),Click("Scan starten"),Wait,CheckFailure,Shot("recovered")],
            "cold"=>vec![Shot("start"),Wait,Verify(10),Shot("complete"),Click("IB-Daten"),Shot("sources")],
            "error"=>vec![Wait,Shot("error")],
            "abort"=>vec![Click("Scan abbrechen"),Wait,Shot("cancelled")],
            "broker"=>vec![Verify(10),Click("Risiko"),Click("IB-Neubewertung"),Shot("shock-before"),Click("Bei IB berechnen"),Wait,CheckResult,Shot("shock"),Close,
                Click("Übersicht"),Click("IB-Scan"),Shot("scan"),Click("Verfälle und SPXW-OI prüfen"),Wait,CheckTerms,Shot("terms"),Inspect,Wait,Shot("interest"),Close,Shot("return")],
            "edits"=>vec![Verify(10),Click("Strategie"),Shot("strategy"),Click("Korbgröße-15 Aktien"),Click("Korb berechnen"),Wait,Verify(15),Shot("fifteen"),
                Click("Strategie"),Click("Dispersion-Short"),Click("Korb berechnen"),Wait,Verify(15),Shot("short"),
                Click("Strategie"),Click("Standard"),Click("Korb berechnen"),Wait,Verify(10),
                Click("Korbwahl"),Click("Suche"),Enter("AAPL"),Shot("search"),Click("Auswahl AAPL"),Wait,Shot("excluded"),Click("Auswahl AAPL"),Wait,Verify(10),Shot("included")],
            "all"=>vec![Verify(10),Shot("overview"),Click("Zeitraum-6M"),Shot("history"),Click("Zeitraum-1M"),Click("Hinweis Delta prüfen"),Shot("delta"),
                Click("Szenarien mit Ausgleich"),Shot("risk-covered"),Click("Raster-Ohne Hedge"),Shot("risk"),Scroll(520.),Shot("methods"),Scroll(1600.),Shot("scenarios"),
                Click("Korbwahl"),Shot("selection"),Click("10 vs. 15"),Shot("comparison"),Close,Click("Auswahl-Gefiltert"),Shot("filtered"),
                Click("IB-Daten"),Shot("data"),Click("Übersicht"),Scroll(650.),Shot("positions"),Click("Positionen-Greeks"),Shot("greeks"),
                Click("Positionen-Ziel / Ist"),Shot("targets"),Detail,Shot("detail"),Close,Reset,Click("Strategie"),Shot("strategy"),Close,Click("IB-Scan"),Shot("scan"),Close],
            "quick"=>vec![Shot("overview"),Click("Risiko"),Shot("risk"),Click("Korbwahl"),Shot("selection"),Click("IB-Daten"),Shot("data"),Click("P&L"),Shot("pnl")],
            "one"=>vec![Shot("overview")],
            _=>vec![],
        };
        let idle = steps.is_empty();
        if !idle {
            steps.push(End);
        }
        let dir = env::var_os("QA_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("test-results"));
        if !idle {
            fs::create_dir_all(&dir).unwrap();
        }
        Self {
            steps: steps.into(),
            hold: 20,
            pointer: None,
            text: None,
            replace: false,
            save: Arc::new(AtomicBool::new(false)),
            dir,
            started: Instant::now(),
            last: String::new(),
            idle,
        }
    }
    pub fn keep_rendering(&self, ctx: &Context) {
        if !self.idle && ctx.input(|i| i.viewport().visible() == Some(false)) {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(32));
        }
    }
    pub fn input(&mut self, raw: &mut RawInput) {
        if self.idle {
            return;
        }
        RECTS.with_borrow_mut(|m| m.clear());
        // Keep physical pointer moves on the desktop from dragging the
        // driver's synthetic clicks while a test is in progress.
        raw.events.retain(|e| {
            !matches!(
                e,
                Event::PointerMoved(_)
                    | Event::MouseMoved(_)
                    | Event::PointerGone
                    | Event::PointerButton { .. }
                    | Event::MouseWheel { .. }
            )
        });
        if let Some((pos, pressed)) = self.pointer.take() {
            if env::var_os("QA_POINTER").is_some() {
                eprintln!(
                    "input {:?} focused {} at {pos:?} {pressed} n={}",
                    raw.time,
                    raw.focused,
                    raw.events.len()
                );
            }
            raw.events.push(Event::PointerMoved(pos));
            raw.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            if pressed {
                self.pointer = Some((pos, false));
            }
        } else if let Some(t) = self.text.take() {
            if self.replace {
                raw.events.push(Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                });
                raw.events.push(Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                });
                self.replace = false;
            }
            raw.events.push(Event::Text(t));
        } else if self.hold == 2 {
            raw.events.push(Event::PointerGone);
        }
    }
    fn click(&mut self, name: &str) {
        let coord = RECTS.with_borrow(|r| r.get(name).copied());
        let Some(r) = coord else {
            RECTS.with_borrow(|m| eprintln!("Verfügbar: {:?}", m.keys().collect::<Vec<_>>()));
            panic!("Fehlende native Schaltfläche {name}");
        };
        println!("Klick {name}  {:?}", r.center());
        self.pointer = Some((r.center(), true));
        self.hold = 7;
    }
}
impl Dashboard {
    pub(super) fn advance(&mut self, ctx: &Context, s: &State) {
        use Action::*;
        let qa = &mut self.qa;
        if qa.idle {
            return;
        }
        if env::var_os("QA_POINTER").is_some() {
            ctx.input(|i| {
                if i.pointer.any_pressed() || i.pointer.any_released() {
                    eprintln!(
                        "read {:?} press {} release {} click {} focus {}",
                        i.pointer.interact_pos(),
                        i.pointer.any_pressed(),
                        i.pointer.any_released(),
                        i.pointer.any_click(),
                        i.focused
                    );
                }
            });
        }
        assert!(
            qa.started.elapsed().as_secs() < 2000,
            "Testzeit überschritten"
        );
        if let Some(job) = &s.progress {
            let progress = format!("{} {}/{}", job.label, job.done, job.total);
            if qa.last != progress && (job.done % 10 == 0 || job.done == job.total) {
                println!("{progress}");
                qa.last = progress;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(32));
        if qa.save.load(Ordering::Acquire) {
            return;
        }
        if qa.hold > 0 {
            qa.hold -= 1;
            return;
        }
        let Some(step) = qa.steps.pop_front() else {
            return;
        };
        qa.hold = 4;
        match step {
            CheckJournal => {
                assert_eq!(self.dialog, Some(Dialog::Journal));
                let totals = s.journal.totals();
                assert_eq!(
                    (
                        totals.valid,
                        totals.inside,
                        totals.failed,
                        totals.gaps,
                        totals.recovered
                    ),
                    (59, 35, 1, 1, 1)
                );
                let csv = super::export::journal_csv(s).unwrap();
                assert_eq!(csv.lines().count(), 61);
                assert!(csv.lines().all(|l| l.split(';').count() == 18));
                let failure = csv.lines().nth(33).unwrap().split(';').collect::<Vec<_>>();
                assert_eq!(failure[8], "Fehler");
                assert!(failure[9..17].iter().all(|v| v.is_empty()));
                assert_eq!(failure[17], "\"Testunterbrechung\"");
                assert_eq!(csv.lines().nth(34).unwrap().split(';').nth(16), Some("1"));
                assert!(csv.lines().skip(1).all(|l| l.starts_with("Offline-Test;")));
                std::fs::write(qa.dir.join("offline-journal.csv"), csv).unwrap();
                println!("QA-Protokoll {totals:?}");
            }
            CheckWalk => {
                let test = s.walk.as_ref().unwrap();
                assert_eq!(test.days, 140);
                assert!(test.gaps.is_empty());
                assert_eq!(test.windows.len(), 7);
                assert!(test.windows.iter().all(|w| w.names.len() == s.plan.count));
                println!("QA-Gegenprobe · {} Titel, {} Tage", s.plan.count, test.days);
            }
            StageScan => self.engine.exercise_preview(),
            AssertStage(staged, accepted) => {
                assert_eq!(s.preview.is_some(), staged);
                assert_eq!(s.generation, if accepted { 1 } else { 0 });
                assert!(!s.has_mark());
                let saved = dispersion::market::Snapshot::load().unwrap();
                let n = if accepted { 80 } else { 81 };
                assert_eq!(saved.pairs.len(), n);
                assert_eq!(s.snap.as_ref().unwrap().pairs.len(), n);
                println!(
                    "QA-Scan · Vorschau {staged} · übernommen {accepted} · {n} Paare auf der Platte"
                );
            }
            CheckLiquidity => {
                assert_eq!(s.plan.min_oi, 2_000);
                assert_eq!(s.plan.required_oi("SPX"), 500);
                let r = s.report.as_ref().unwrap();
                assert!(r.book.rows[1..].iter().all(|r| r.oi >= 2_000));
                assert!(r.checks.is_empty());
                assert!(!s.has_mark());
                assert!(s.liquidity.is_none());
            }
            SimulatePnl => self.engine.exercise_pnl(),
            CheckPnl => {
                assert_eq!(self.page, Page::Pnl);
                let csv = super::export::pnl_csv(s).unwrap();
                assert_eq!(csv.lines().count(), s.plan.count + 2);
                assert!(csv.lines().all(|l| l.split(';').count() == 27));
                let v = s.performance().unwrap().total;
                assert!((v.model + v.difference() - v.mid).abs() < 0.001);
                assert!(v.theta.is_none());
                if s.has_mark() {
                    assert!(v.mid.abs() > 0.01);
                    assert!(csv.contains("Vergleich"));
                    assert!(
                        csv.lines()
                            .skip(1)
                            .all(|l| l.split(';').nth(23) == Some(""))
                    );
                } else {
                    assert!(csv.contains("Nur Referenz"));
                    assert!(
                        csv.lines()
                            .skip(1)
                            .all(|l| l.split(';').skip(14).all(str::is_empty))
                    );
                }
                println!(
                    "QA-Stand · Bewegung {} · Mitte {:.2}, nach Spreads {:.2}, relativ {:.2}",
                    s.has_mark(),
                    v.mid,
                    v.bid_ask(),
                    v.relative()
                );
            }
            CheckDisconnect => {
                assert!(s.live_error.is_some());
                assert_eq!(s.mode(now()), Mode::Cache);
                assert!(!s.has_mark() && s.last_check.is_none());
                assert_eq!(s.quote_time(), s.fixed);
                assert_eq!(s.generation, 0);
                assert!(s.report.is_some() && s.progress.is_none());
                println!("Abruf fehlgeschlagen, Basis erhalten · {:?}", s.live_error);
            }
            CheckFixed => {
                assert!(
                    s.issue.is_none() && s.live_error.is_none(),
                    "{:?} · {:?}",
                    s.issue,
                    s.live_error
                );
                let check = s.last_check.expect("Korbprüfung fehlt");
                assert_eq!(check.legs, 2 * (s.plan.count + 1));
                assert!(matches!(s.mode(now()), Mode::Live | Mode::Frozen));
                assert_eq!(s.generation, 0);
                let old = s.basis.as_ref().unwrap().book.holdings();
                let r = s.report.as_ref().unwrap();
                assert!(r.book.holdings().iter().all(|h| old.contains(h)));
                println!(
                    "Fester Korb · {} Serien · {} ms · {:?} · {:+.5} % · Basis unverändert",
                    check.legs, check.elapsed_ms, check.mode, r.book.pct
                );
            }
            Replay => self.engine.replay(),
            Click(id) => qa.click(id),
            Enter(t) => qa.text = Some(t.to_string()),
            Replace(t) => {
                qa.text = Some(t);
                qa.replace = true;
            }
            CheckList => {
                assert_eq!(s.universe, 18);
                assert_eq!(dispersion::market::universe().unwrap().len(), 19);
                assert!(s.report.is_some());
            }
            CheckFailure => {
                assert!(s.issue.is_some());
                assert_eq!(s.generation, 0);
                assert!(s.report.is_some() && s.progress.is_none());
            }
            Inspect => {
                let d = s.snap.as_ref().unwrap().expiry;
                qa.click(&format!("OI {d}"));
            }
            Detail => {
                let first = &s.report.as_ref().unwrap().book.rows[1].symbol;
                qa.click(&format!("Details {first}"));
            }
            CheckResult => {
                assert!(s.issue.is_none(), "{:?}", s.issue);
                let r = &s.reprice.as_ref().expect("IB-Neubewertung fehlt").result;
                assert_eq!(r.legs, 22);
                assert!((r.spot_only + r.iv_only + r.interaction - r.pnl).abs() < 0.01);
                println!(
                    "IB {} Legs. P&L {:.2} Faktor-Vega {:.2} % -> {:?} %",
                    r.legs, r.pnl, r.before_pct, r.after_pct
                );
            }
            CheckTerms => {
                assert!(s.issue.is_none(), "{:?}", s.issue);
                println!(
                    "IB-Termine {}",
                    s.calendar.as_ref().expect("Verfälle fehlen").dates.len()
                );
            }
            Verify(n) => {
                assert!(s.issue.is_none(), "{:?}", s.issue);
                let r = s.report.as_ref().expect("Korb fehlt");
                assert_eq!(r.book.rows.len(), n + 1);
                assert!(r.book.pct.abs() <= s.plan.tolerance);
                let csv = super::export::csv(s).unwrap();
                let watchlist = super::export::tws_list(r).unwrap();
                assert_eq!(watchlist.lines().count(), 2 * (n + 1));
                assert_eq!(csv.lines().count(), 2 * (n + 1) + 1);
                assert!(csv.lines().all(|l| l.split(';').count() == 30));
                println!(
                    "{} Aktien, umgekehrt {}, Faktorrest {:.5} %, {} CSV-Legs",
                    n,
                    s.plan.reverse,
                    r.book.pct,
                    csv.lines().count() - 1
                );
            }
            Scroll(v) => self.scroll = Some(v),
            Reset => self.scroll = Some(0.),
            Close => qa.click("Fenster schließen"),
            Wait => {
                if s.progress.is_some() {
                    qa.steps.push_front(Wait);
                    qa.hold = 7;
                }
            }
            Shot(name) => {
                let out = qa.dir.join(format!("native-{name}.png"));
                let pending = qa.save.clone();
                pending.store(true, Ordering::Release);
                println!(
                    "Bild {name} · {:?} · {:?} · {:?}",
                    self.page, self.dialog, s.issue
                );
                ctx.request_screenshot(move |image| {
                    let mut e = png::Encoder::new(
                        std::io::BufWriter::new(fs::File::create(out).unwrap()),
                        image.width() as u32,
                        image.height() as u32,
                    );
                    e.set_color(png::ColorType::Rgba);
                    e.set_depth(png::BitDepth::Eight);
                    e.set_compression(png::Compression::Fast);
                    let mut enc = e.write_header().unwrap();
                    let buf: Vec<_> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
                    enc.write_image_data(&buf).unwrap();
                    enc.finish().unwrap();
                    pending.store(false, Ordering::Release);
                });
            }
            End => {
                for (d, v) in &s.coverage {
                    let n = v
                        .rows
                        .iter()
                        .filter(|v| v.oi.is_some_and(|x| x >= s.plan.min_oi))
                        .count();
                    println!("Aktien-OI {d}  {n}/{}", v.rows.len());
                }
                println!("Native QA abgeschlossen.");
                qa.idle = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}
