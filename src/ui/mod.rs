mod charts;
mod data;
mod dialogs;
mod export;
mod fmt;
mod performance;
mod portfolio;
#[cfg(feature = "qa")]
mod qa;
mod risk;
mod style;
use crate::desk::{Engine, Mode, State, now};
use chrono::NaiveDate;
use dispersion::{
    market::today, rebalance::Method, report::Report, selection::Settings, shock::Shock,
};
use eframe::egui::*;
use fmt::*;
use std::time::{Duration, Instant};
use style::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Home,
    Selection,
    Risk,
    Data,
    Pnl,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dialog {
    Strategy,
    Scan,
    Review,
    Watchlist,
    Journal,
    Walk,
    Shock,
    Detail,
    Delta,
    Compare,
    Liquidity,
    Model,
    Checks,
    Adjust,
    Universe,
}
type Comparison = Vec<(usize, Result<Report, String>)>;

pub struct Dashboard {
    engine: Engine,
    page: Page,
    dialog: Option<Dialog>,
    draft: Settings,
    method: Method,
    date_entry: String,
    universe: String,
    port: u16,
    shock: Shock,
    inspected: String,
    comparison: Comparison,
    range: usize,
    chart_index: Option<usize>,
    greek: usize,
    attribution: usize,
    alternative: usize,
    sort: Option<(usize, bool)>,
    filter: usize,
    search: String,
    hedged: bool,
    local_error: Option<String>,
    toast: Option<(String, Instant)>,
    generation: u64,
    last_check: Option<i64>,
    preview_at: Option<i64>,
    alert: Option<&'static str>,
    scroll: Option<f32>,
    #[cfg(feature = "qa")]
    qa: qa::Driver,
}
impl Dashboard {
    pub fn new(cc: &eframe::CreationContext<'_>, engine: Engine) -> Self {
        setup(&cc.egui_ctx);
        let s = engine.view();
        Self {
            engine,
            page: Page::Home,
            dialog: None,
            date_entry: s.proposed_expiry().format("%d.%m.%Y").to_string(),
            port: s.port,
            universe: String::new(),
            shock: Shock {
                spot: -5.,
                vol: 8.,
                stress: true,
            },
            inspected: String::new(),
            comparison: vec![],
            draft: s.plan,
            method: Method::Cost,
            range: 1,
            chart_index: None,
            greek: 0,
            attribution: 0,
            alternative: 0,
            sort: None,
            filter: 0,
            search: String::new(),
            hedged: false,
            local_error: None,
            toast: None,
            generation: s.generation,
            last_check: None,
            preview_at: None,
            alert: None,
            scroll: None,
            #[cfg(feature = "qa")]
            qa: qa::Driver::new(),
        }
    }
    fn goto(&mut self, page: Page) {
        self.page = page;
        self.chart_index = None;
        self.dialog = None;
        self.local_error = None;
        self.scroll = Some(0.);
    }
    fn open(&mut self, dlg: Dialog, s: &State) {
        self.local_error = None;
        match dlg {
            Dialog::Adjust => {
                self.method = if s.report.as_ref().is_some_and(|r| {
                    r.rebalance.cost.is_none()
                        && r.rebalance.target.as_ref().is_some_and(|p| p.available())
                }) {
                    Method::Target
                } else {
                    Method::Cost
                }
            }
            Dialog::Universe => match dispersion::market::universe_text() {
                Ok(text) => self.universe = text,
                Err(e) => {
                    self.local_error = Some(format!("{e:#}"));
                    self.universe.clear();
                }
            },
            Dialog::Strategy => self.draft = s.plan.clone(),
            Dialog::Walk => self.perform(self.engine.rolling_test(), false),
            Dialog::Liquidity => {
                self.alternative = 0;
                self.perform(self.engine.compare_liquidity(), false);
            }
            Dialog::Scan => {
                self.port = s.port;
                self.date_entry = s.proposed_expiry().format("%d.%m.%Y").to_string();
            }
            Dialog::Compare => {
                self.comparison.clear();
                if let Some(snap) = s.snap.as_ref() {
                    for count in [10, 15] {
                        let plan = Settings {
                            count,
                            ..s.plan.clone()
                        };
                        let cmp = dispersion::report::analyze(snap, &plan, None, None)
                            .map_err(|e| format!("{e:#}"));
                        self.comparison.push((count, cmp));
                    }
                }
            }
            _ => {}
        }
        self.dialog = Some(dlg);
    }
    fn perform(&mut self, res: anyhow::Result<()>, close: bool) {
        match res {
            Ok(()) => {
                self.local_error = None;
                if close {
                    self.dialog = None;
                }
            }
            Err(e) => self.local_error = Some(format!("{e:#}")),
        }
    }
    fn tabs(&mut self, ui: &mut Ui, s: &State, at: i64) {
        let r = region(ui, 61.);
        let p = ui.painter();
        p.rect_filled(r, 0, BAR);
        line(p, r, r.bottom() - 0.5);
        let wide = r.width() > 1160.;
        let left_pad = if wide { 31. } else { 20. };
        let mut x = r.left() + left_pad;
        let y = r.center().y;
        logo(p, pos2(x, y - 16.), 32.);
        left(p, x + 42., y, "Dispersion", bold(21.), TEXT);
        x += if wide { 209. } else { 178. };
        for (page, name, kind) in [
            (Page::Home, "Übersicht", Icon::Home),
            (Page::Selection, "Korbwahl", Icon::Layers),
            (Page::Risk, "Risiko", Icon::Pulse),
            (Page::Data, "IB-Daten", Icon::Data),
            (Page::Pnl, "P&L", Icon::Pnl),
        ] {
            let w = width(p, name, med(14.5)) + 26.;
            let selected = self.page == page;
            let response = hit(
                ui,
                rect(x - 9., r.top() + 1., w + 18., r.height() - 2.),
                name,
            );
            let col = if selected {
                MINT
            } else if response.hovered() {
                TEXT
            } else {
                MUTED
            };
            icon(p, pos2(x + 8., y), 16., kind, col);
            left(p, x + 25., y, name, med(14.5), col);
            if selected {
                p.rect_filled(rect(x, r.bottom() - 2., w, 2.), 0, MINT);
            }
            if response.clicked() {
                self.goto(page);
            }
            x += w + if wide { 38. } else { 26. };
        }
        let mode = s.mode(at);
        let (label, tone) = if s.offline {
            ("Offline", DIM)
        } else if s.progress.as_ref().is_some_and(|j| j.scan) && s.snap.is_none() {
            ("Scan läuft", BLUE)
        } else {
            (
                mode.label(),
                match mode {
                    Mode::Live => MINT,
                    Mode::Frozen => AMBER,
                    Mode::Cache => AMBER,
                    Mode::Empty => DIM,
                },
            )
        };
        let feed_title = format!("IBKR  ·  {label}");
        let feed_width = (width(p, &feed_title, med(13.)) + 59.).max(151.);
        let feed = rect(r.right() - left_pad - feed_width, y - 16., feed_width, 32.);
        let resp = hit(ui, feed, "IB-Verbindungsstatus");
        block(
            p,
            feed,
            16,
            if resp.hovered() { LINE } else { INSET },
            DETAIL,
        );
        dot(p, feed.left() + 16., y, tone);
        left(p, feed.left() + 29., y, feed_title, med(13.), BODY);
        icon(p, pos2(feed.right() - 15., y), 12., Icon::Next, DIM);
        if resp.clicked() {
            self.goto(Page::Data);
        }
        let mut edge = feed.left() - 15.;
        if wide && let Some(snap) = &s.snap {
            let time = s.report.as_ref().map_or(snap.captured, |r| r.oldest);
            let t = if mode == Mode::Live {
                format!("Abruf vor {} s", at - time)
            } else {
                format!("{}  Uhr", clock(s.quote_time()))
            };
            edge = right(p, edge, y, t, font(12.5), MUTED).left() - 18.;
        }
        if let Some(report) = &s.report {
            let drift = report.book.pct.abs() > s.plan.tolerance;
            let title = format!("Faktor-Vega   {} %", signed(report.book.pct, 2));
            let w = width(p, &title, med(13.)) + 26.;
            if edge - w > x - 10. {
                let area = rect(edge - w, y - 15., w, 30.);
                let info = hit(ui, area, "Status Faktor-Vega");
                let col = if drift {
                    RED
                } else if mode == Mode::Live {
                    MINT
                } else {
                    BODY
                };
                if drift || info.hovered() {
                    p.rect_filled(area, 6, mix(BAR, col, 0.10));
                }
                middle(p, area, title, med(13.), col);
                let tip = format!(
                    "{} je SPX-IV-Punkt  ·  Zielband ±{}\n{}  ·  Die App ändert die Mengen nur auf Anforderung.",
                    cash(report.book.residual, 2),
                    percent(s.plan.tolerance, 2),
                    mode.label()
                );
                if info.on_hover_text(tip).clicked() {
                    self.open(Dialog::Adjust, s);
                }
            }
        }
    }
    fn header(&mut self, ui: &mut Ui, s: &State) {
        let r = region(ui, 81.);
        let p = ui.painter();
        let title = match self.page {
            Page::Home => {
                if s.plan.reverse {
                    "Short Dispersion"
                } else {
                    "Long Dispersion"
                }
            }
            Page::Selection => "Korbwahl",
            Page::Risk => "Risikoanalyse",
            Page::Data => "IB-Daten",
            Page::Pnl => "Modell-P&L",
        };
        let label = left(p, r.left(), r.top() + 20., title, bold(29.), TEXT);
        let badge = rect(label.right() + 14., label.center().y - 11., 73., 22.);
        block(p, badge, 6, BG, LINE);
        icon(
            p,
            pos2(badge.left() + 13., badge.center().y),
            12.,
            Icon::Lock,
            MUTED,
        );
        left(
            p,
            badge.left() + 25.,
            badge.center().y,
            "Modell",
            med(12.),
            MUTED,
        );
        if hit(ui, badge, "Modell erklären")
            .on_hover_text("Modellpositionen und Bewertungsregeln")
            .clicked()
        {
            self.open(Dialog::Model, s);
        }
        let y = r.top() + 53.;
        let a = left(p, r.left(), y, "SPX", bold(13.5), BODY);
        let mut x = left(
            p,
            a.right() + 7.,
            y,
            format!("vs. {} Einzelwerte", s.plan.count),
            font(13.5),
            MUTED,
        )
        .right();
        if let Some(snap) = s.snap.as_ref() {
            x += 26.;
            icon(p, pos2(x, y), 14., Icon::Calendar, MUTED);
            x = left(p, x + 15., y, date(snap.expiry), font(13.5), BODY).right();
            x = pill(
                p,
                x + 9.,
                y,
                format!("{} DTE", (snap.expiry - today()).num_days()),
                MUTED,
            )
            .right();
        }
        if r.width() > 1070. {
            left(
                p,
                x + 17.,
                y,
                "·   SPXW (PM) und Aktienstraddles",
                font(13.),
                MUTED,
            );
        }
        let risk = self.page == Page::Risk && s.report.is_some();
        let disabled = s.progress.is_some();
        let a = rect(r.right() - 124., r.top() + 13., 124., 39.);
        if self.page == Page::Selection
            && s.report.is_some()
            && button(
                ui,
                rect(a.left() - 285., a.top(), 151., a.height()),
                "Kosten & OI",
                Icon::Pnl,
                if disabled { Off } else { Quiet },
            )
        {
            self.open(Dialog::Liquidity, s);
        }
        if matches!(self.page, Page::Home | Page::Pnl)
            && s.report.is_some()
            && button(
                ui,
                rect(a.left() - 285., a.top(), 151., a.height()),
                "Kurse laden",
                Icon::Pulse,
                if disabled || s.offline { Off } else { Quiet },
            )
        {
            self.perform(self.engine.refresh(), false);
        }
        if button(
            ui,
            a,
            "Strategie",
            Icon::Tune,
            if disabled || s.snap.is_none() {
                Off
            } else if risk {
                Quiet
            } else {
                Primary
            },
        ) {
            self.open(Dialog::Strategy, s);
        }
        if risk {
            if button(
                ui,
                a.translate(vec2(-192., 0.)).with_max_x(a.left() - 10.),
                "IB-Neubewertung",
                Icon::Pulse,
                if disabled { Off } else { Primary },
            ) {
                self.open(Dialog::Shock, s);
            }
        } else if button(
            ui,
            rect(a.left() - 124., a.top(), 114., a.height()),
            "IB-Scan",
            Icon::Scan,
            if disabled { Off } else { Quiet },
        ) {
            self.open(Dialog::Scan, s);
        }
    }
    fn messages(&mut self, ui: &mut Ui, s: &State, at: i64) {
        if let Some(m) = &s.preview
            && banner(
                ui,
                &format!(
                    "Neuer Scan vom {}  ·  Verfall {}  ·  Bisheriger Korb bleibt aktiv",
                    when(m.snap.captured),
                    date(m.snap.expiry)
                ),
                BLUE,
                "Vergleichen",
            )
        {
            self.open(Dialog::Review, s);
        }
        if let Some(job) = s.progress.as_ref()
            && s.snap.is_some()
        {
            let r = region(ui, 40.);
            let p = ui.painter();
            block(p, r, 8, INSET, DETAIL);
            let title = left(p, r.left() + 14., r.center().y, &job.label, med(13.5), TEXT);
            let x = title.right() + 19.;
            progress(
                ui,
                rect(x, r.center().y - 2., 155., 4.),
                job.done,
                job.total,
            );
            if job.total > 0 {
                left(
                    p,
                    x + 173.,
                    r.center().y,
                    format!("{} / {}", job.done, job.total),
                    font(13.),
                    BODY,
                );
            }
            if job.scan {
                right(
                    p,
                    r.right() - 130.,
                    r.center().y,
                    "Bisheriger Korb bleibt aktiv",
                    font(13.),
                    MUTED,
                );
                if button(
                    ui,
                    rect(r.right() - 116., r.top() + 4., 110., 32.),
                    "Abbrechen",
                    Icon::Close,
                    Ghost,
                ) {
                    self.engine.cancel_scan();
                }
            }
            ui.add_space(12.);
        }
        if let Some(t) = s.issue.as_ref() {
            if banner(ui, t, RED, "Schließen") {
                self.engine.dismiss();
            }
        } else if self.dialog.is_none()
            && let Some(t) = self.local_error.as_ref()
            && banner(ui, t, RED, "Schließen")
        {
            self.local_error = None;
        }
        if let Some(msg) = s.live_error.as_ref() {
            if banner(
                ui,
                &format!("IB-Abruf unterbrochen. {msg}"),
                RED,
                "IB-Daten",
            ) {
                self.goto(Page::Data);
            }
        } else if let Some(q) = s.snap.as_ref()
            && s.mode(at) == Mode::Cache
            && !s.offline
        {
            let reason = if q.port != s.port {
                "Anderer IB-Port · Bisheriger Korb nur zum Vergleich"
            } else if q.expiry <= today() {
                "Verfall erreicht"
            } else if !q.sessions.iter().any(|t| t.close > at) {
                "IB-Kalender abgelaufen"
            } else {
                "Gespeicherte Aufnahme"
            };
            if banner(
                ui,
                &format!(
                    "{reason}  ·  {} Uhr  ·  Keine aktuellen Kurse",
                    when(s.report.as_ref().map_or(q.captured, |r| r.oldest))
                ),
                AMBER,
                "Neu scannen",
            ) {
                self.open(Dialog::Scan, s);
            }
        }
        if let Some(r) = &s.report {
            if !r.checks.is_empty()
                && banner(
                    ui,
                    &format!("{}   ·   {}", r.checks.len(), r.checks[0]),
                    RED,
                    "Prüfen",
                )
            {
                self.open(Dialog::Checks, s);
            }
            if let Some(change) =
                r.rebalance
                    .cost
                    .as_ref()
                    .filter(|v| v.available())
                    .or_else(|| {
                        r.rebalance
                            .target
                            .as_ref()
                            .filter(|v| v.available() && r.book.pct.abs() > s.plan.tolerance)
                    })
                && self.page == Page::Home
                && banner(
                    ui,
                    &format!(
                        "Korrektur bei {} Aktien   ·   Neuer Rest {}   ·   Spreads {}",
                        change.changes.len(),
                        percent(change.pct, 3),
                        amount(change.crossing)
                    ),
                    BLUE,
                    "Anpassung",
                )
            {
                self.open(Dialog::Adjust, s);
            }
            let index = &r.book.rows[0];
            if self.page == Page::Home
                && (index.call.delta + index.put.delta).abs() > 0.25
                && banner(
                    ui,
                    &format!(
                        "Richtungsrisiko im Index    ·    Strike {}    ·    Delta-Effekt {} bei +1 % SPX",
                        strike(index.strike),
                        cash(index.delta1, 0)
                    ),
                    AMBER,
                    "Delta prüfen",
                )
            {
                self.open(Dialog::Delta, s);
            }
        }
    }
    fn empty(&mut self, ui: &mut Ui, s: &State) {
        let area = region(ui, 363.);
        let r = Rect::from_center_size(area.center(), vec2(area.width().min(660.), 297.));
        let p = ui.painter();
        panel(p, r);
        let x = r.left() + 34.;
        let y = r.top() + 37.;
        logo(p, pos2(x, y - 17.), 34.);
        left(p, x + 45., y, "Interactive Brokers", bold(19.), TEXT);
        if let Some(j) = &s.progress {
            left(p, x, y + 58., &j.label, bold(23.), TEXT);
            if j.total > 0 {
                right(
                    p,
                    r.right() - 34.,
                    y + 58.,
                    format!("{} von {}", j.done, j.total),
                    med(15.),
                    MINT,
                );
            }
            progress(ui, rect(x, y + 94., r.width() - 68., 6.), j.done, j.total);
            wrap(
                p,
                pos2(x, y + 125.),
                r.width() - 70.,
                format!(
                    "Für SPX und {} Aktien werden Ketten, Kurse, Open Interest und Greeks bei IB abgerufen. Der erste Scan dauert einige Minuten.",
                    s.universe
                ),
                font(15.),
                MUTED,
            );
            if j.scan
                && button(
                    ui,
                    rect(x, y + 191., 170., 36.),
                    "Scan abbrechen",
                    Icon::Close,
                    Quiet,
                )
            {
                self.engine.cancel_scan();
            }
        } else {
            left(
                p,
                x,
                y + 57.,
                if s.snap.is_some() {
                    "Kein gültiger Modellkorb"
                } else {
                    "Daten verbinden"
                },
                bold(23.),
                TEXT,
            );
            let body = if s.offline {
                "Die App wurde im Offline-Modus gestartet. Für einen neuen Scan ist ein Start mit IB-Verbindung erforderlich."
            } else if s.snap.is_some() {
                "Überprüfe die Filter der Strategie oder wähle einen neuen Verfall über den IB-Scan."
            } else {
                "TWS oder IB Gateway lokal anmelden und die Socket-API aktivieren. Für Kurse und Greeks werden Abos für die Basiswerte und die Optionen benötigt."
            };
            wrap(p, pos2(x, y + 90.), r.width() - 68., body, font(15.), MUTED);
            if button(
                ui,
                rect(x, y + 185., 168., 39.),
                "Scan einrichten",
                Icon::Scan,
                if s.offline { Off } else { Primary },
            ) {
                self.open(Dialog::Scan, s);
            }
            left(
                p,
                x + 190.,
                y + 204.,
                format!("127.0.0.1  ·  Port {}  ·  Nur Lesezugriff", s.port),
                font(13.),
                MUTED,
            );
        }
    }
    fn body(&mut self, ui: &mut Ui, s: &State, at: i64) {
        self.messages(ui, s, at);
        self.header(ui, s);
        if self.page == Page::Data {
            self.data(ui, s, at);
        } else if let Some(report) = &s.report {
            match self.page {
                Page::Home => self.home(ui, s, report),
                Page::Selection => self.selection(ui, s, report),
                Page::Risk => self.risk(ui, s, report),
                Page::Pnl => self.performance(ui, s),
                Page::Data => unreachable!(),
            }
        } else {
            self.empty(ui, s);
        }
        let foot = region(ui, 57.);
        left(
            ui.painter(),
            foot.left(),
            foot.center().y,
            "IBKR TWS API   ·   Nur Lesezugriff   ·   USD",
            font(12.5),
            DIM,
        );
        if let Some(q) = &s.snap {
            right(
                ui.painter(),
                foot.right(),
                foot.center().y,
                format!("Scan   {} Uhr   ·   Berlin", when(q.captured)),
                font(12.5),
                DIM,
            );
        }
    }
    fn shortcuts(&mut self, ctx: &Context, s: &State) {
        let press = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if self.dialog.is_some() {
            if (self.dialog == Some(Dialog::Watchlist)
                || (self.dialog == Some(Dialog::Journal) && !s.journal.events.is_empty()))
                && press(Key::E)
            {
                self.export(s);
            }
            return;
        }
        for (key, page) in [
            (Key::Num1, Page::Home),
            (Key::Num2, Page::Selection),
            (Key::Num3, Page::Risk),
            (Key::Num4, Page::Data),
            (Key::Num5, Page::Pnl),
        ] {
            if press(key) {
                self.goto(page);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::R)) {
            self.perform(self.engine.refresh(), false);
        } else if press(Key::R) {
            self.open(Dialog::Scan, s);
        }
        if press(Key::Comma) && s.snap.is_some() {
            self.open(Dialog::Strategy, s);
        }
        if press(Key::E) && s.report.is_some() {
            self.export(s);
        }
        if press(Key::F) && s.report.is_some() {
            self.goto(Page::Selection);
            ctx.memory_mut(|m| m.request_focus(Id::unique("Suchfeld")));
        }
    }
}
impl eframe::App for Dashboard {
    // macOS may stop painting a covered or minimized window. Logic still
    // runs on timer wakeups, so update the title and Dock alert here.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        #[cfg(feature = "qa")]
        self.qa.keep_rendering(ctx);
        let alert = self.engine.alert();
        if self.alert != alert {
            self.alert = alert;
            let title = alert.map_or("Dispersion  ·  SPX".to_owned(), |t| {
                format!("Dispersion  ·  SPX   —   {t}")
            });
            ctx.send_viewport_cmd(ViewportCommand::Title(title));
            if alert.is_some() && !ctx.input(|i| i.raw.focused) {
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                    UserAttentionType::Informational,
                ));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(950));
    }
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let at = now();
        let s = self.engine.view();
        let preview = s.preview.as_ref().map(|m| m.snap.captured);
        if preview != self.preview_at {
            self.preview_at = preview;
            if preview.is_some() {
                self.scroll = Some(0.);
            }
        }
        let last = s.last_check.map(|q| q.at);
        if last != self.last_check {
            self.last_check = last;
            if let Some(q) = s.last_check
                && !s.offline
            {
                self.toast = Some((
                    format!(
                        "{} Serien von IB  ·  {}  ·  {} s",
                        q.legs,
                        q.mode.label(),
                        num(q.elapsed_ms as f64 / 1000., 1)
                    ),
                    Instant::now(),
                ));
            }
        }
        if self.generation != s.generation {
            self.generation = s.generation;
            self.dialog = None;
            self.chart_index = None;
            self.toast = Some(("Modellkorb aktualisiert".into(), Instant::now()));
        }
        self.shortcuts(&ctx, &s);
        ui.painter().rect_filled(ui.max_rect(), 0, BG);
        self.tabs(ui, &s, at);
        let gap = if ui.available_width() > 1160. { 30 } else { 19 };
        let mut scroll = ScrollArea::vertical()
            .id_salt(format!("body-{:?}", self.page))
            .auto_shrink([false, false]);
        if let Some(y) = self.scroll.take() {
            scroll = scroll.vertical_scroll_offset(y);
        }
        scroll.show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin {
                    left: gap,
                    right: gap,
                    top: 18,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.body(ui, &s, at);
                });
        });
        if let Some(dlg) = self.dialog {
            self.modal(&ctx, &s, dlg);
        }
        if let Some((t, start)) = &self.toast
            && start.elapsed().as_secs() < 4
        {
            let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("note")));
            let w = width(&p, t, med(14.)) + 58.;
            let a = ctx.content_rect();
            let b = center(a.center().x, a.bottom() - 45., w, 40.);
            block(&p, b, 9, rgb(0x16312f), rgb(0x29675c));
            icon(
                &p,
                pos2(b.left() + 21., b.center().y),
                15.,
                Icon::Check,
                MINT,
            );
            left(&p, b.left() + 36., b.center().y, t, med(14.), TEXT);
        }
        if s.progress.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        #[cfg(feature = "qa")]
        self.advance(&ctx, &s);
    }
    #[cfg(feature = "qa")]
    fn raw_input_hook(&mut self, _: &Context, input: &mut RawInput) {
        self.qa.input(input);
    }
}
fn banner(ui: &mut Ui, msg: &str, tone: Ink, action: &str) -> bool {
    let w = ui.available_width() - 200.;
    let g = ui.painter().layout(msg.into(), med(13.5), tone, w);
    let r = region(ui, (g.size().y + 15.).max(37.));
    let p = ui.painter();
    block(p, r, 8, mix(BG, tone, 0.10), mix(BG, tone, 0.28));
    icon(p, pos2(r.left() + 21., r.center().y), 15., Icon::Info, tone);
    p.galley(
        pos2(r.left() + 38., r.center().y - g.size().y / 2.),
        g,
        tone,
    );
    let mut go = false;
    if !action.is_empty() {
        let a = rect(r.right() - 151., r.center().y - 15., 143., 30.);
        let resp = hit(ui, a, &format!("Hinweis {action}"));
        let c = if resp.hovered() { TEXT } else { MINT };
        right(p, r.right() - 37., r.center().y, action, med(13.5), c);
        icon(p, pos2(r.right() - 20., r.center().y), 14., Icon::Right, c);
        go = resp.clicked();
    }
    ui.add_space(12.);
    go
}
