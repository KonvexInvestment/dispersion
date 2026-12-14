use super::*;
use super::portfolio::{cell, columns};
impl Dashboard {
    pub(super) fn data(&mut self, ui: &mut Ui, s: &State, at: i64) {
        let q = s.snap.as_deref();
        let r = s.report.as_deref();
        let session = q.and_then(|q| q.sessions.iter().find(|t| t.close > at));
        let height = if ui.available_width() < 1080. {
            583.
        } else {
            536.
        };
        let (a, b) = panels(region(ui, height), 0.50);
        let p = ui.painter();
        panel(p, a);
        panel(p, b);
        heading(ui, a, "Interactive Brokers", "");
        pill(
            p,
            a.right() - PAD - 102.,
            a.top() + 28.,
            "Nur Lesezugriff",
            MINT,
        );
        let mode = s.mode(at);
        let time = session.map_or_else(
            || "Kalender erneuern".into(),
            |t| {
                format!(
                    "{} – {}",
                    timestamp(t.open, "%d.%m.%Y  ·  %H:%M"),
                    timestamp(t.close, "%H:%M")
                )
            },
        );
        let opt = |v: Option<String>| v.unwrap_or("–".into());
        pairs(
            p,
            a,
            53.,
            34.,
            &[
                (
                    "Datenmodus",
                    if q.is_some_and(|q| q.demo) {
                        "Demo · synthetische Daten".to_owned()
                    } else if s.offline {
                        "Offline".to_owned()
                    } else {
                        mode.label().to_owned()
                    },
                    if mode == Mode::Live { MINT } else { AMBER },
                ),
                ("Mengen festgelegt", when(s.fixed), TEXT),
                (
                    "Lokaler Anschluss",
                    match q {
                        Some(source) if source.port != s.port => {
                            format!("{}  ·  Scan auf {}", s.port, source.port)
                        }
                        _ => format!("127.0.0.1  ·  {}", s.port),
                    },
                    TEXT,
                ),
                (
                    "API-Serverversion",
                    opt(q.map(|q| q.version.to_string())),
                    TEXT,
                ),
                ("Scan abgeschlossen", opt(q.map(|q| when(q.captured))), TEXT),
                (
                    "Letzter gemeinsamer Tageswert",
                    opt(r.map(|r| date(r.history_end))),
                    TEXT,
                ),
                (
                    "Ältester Modellwert · Abruf",
                    opt(r.map(|r| when(r.oldest))),
                    TEXT,
                ),
                (
                    "Vollständige Aktienpaare",
                    opt(q.map(|q| format!("{} / {}", q.pairs.len() - 1, q.total.saturating_sub(1)))),
                    TEXT,
                ),
                (
                    "Optionsserien im Modell",
                    opt(r.map(|r| (r.book.rows.len() * 2).to_string())),
                    TEXT,
                ),
                (
                    if session.is_some_and(|t| t.contains(at)) {
                        "Aktuelle IB-Sitzung"
                    } else {
                        "Nächste IB-Sitzung"
                    },
                    time,
                    TEXT,
                ),
            ],
        );
        wrap(
            p,
            pos2(a.left() + PAD, a.top() + 409.),
            a.width() - 2. * PAD,
            "Alle Zeiten in Berlin. Abrufzeiten beschreiben den Empfang. Bei Frozen liefert IB zuletzt verfügbare Kurse. Sie können zeitlich auseinanderliegen.",
            font(13.5),
            MUTED,
        );
        if button(
            ui,
            rect(a.left() + PAD, a.bottom() - 57., 164., 37.),
            "Scan einrichten",
            Icon::Scan,
            if s.progress.is_some() || s.offline {
                Off
            } else {
                Quiet
            },
        ) {
            self.open(Dialog::Scan, s);
        }
        if button(
            ui,
            rect(a.left() + PAD + 174., a.bottom() - 57., 152., 37.),
            "Kurse laden",
            Icon::Pulse,
            if s.progress.is_some() || s.offline || r.is_none() {
                Off
            } else {
                Quiet
            },
        ) {
            self.perform(self.engine.refresh(), false);
        }
        heading(ui, b, "Datenquellen und Grenzen", "");
        if button(
            ui,
            rect(b.right() - PAD - 165., b.top() + 12., 165., 32.),
            "Eingangsdaten",
            Icon::Layers,
            if s.progress.is_some() { Off } else { Quiet },
        ) {
            self.open(Dialog::Universe, s);
        }
        let mut y = b.top() + 71.;
        let day = today();
        let expiry = q.map(|q| q.expiry);
        let weights = match &s.weights {
            Some(w) => {
                let age = (day - w.as_of).num_days();
                let sum: f64 = w.rows.iter().map(|x| x.pct).sum();
                (
                    format!(
                        "SPY-Bestandsdatei vom {} · {} Titel · Summe {} % · {} Tage alt. Scan und Signal nutzen SPX und die {} größten Werte.",
                        date(w.as_of),
                        w.rows.len(),
                        num(sum, 1),
                        age,
                        s.universe
                    ),
                    if age > dispersion::inputs::MAX_WEIGHT_AGE_DAYS { AMBER } else { MUTED },
                )
            }
            None => ("Keine Indexgewichte importiert. Ohne sie startet kein Scan.".into(), RED),
        };
        let earnings = match (&s.earnings, &s.weights, expiry) {
            (Some(e), Some(w), Some(x)) => {
                use dispersion::inputs::Check;
                let (mut clear, mut event, mut open) = (0, 0, 0);
                for n in w.top() {
                    match e.check(&n.symbol, day, x) {
                        Check::Clear => clear += 1,
                        Check::Event { .. } => event += 1,
                        Check::Unchecked(_) => open += 1,
                    }
                }
                (
                    format!(
                        "{} Zeilen, Prüfsumme {}. Top {} bis Verfall {}: {clear} ohne Termin, {event} mit Termin, {open} ungeprüft. Ein „ohne Termin“ beruht oft auf einer Kalenderschätzung des nächsten Termins.",
                        e.rows.len(),
                        &e.checksum[..8.min(e.checksum.len())],
                        w.top().len(),
                        date(x)
                    ),
                    if open > 0 { AMBER } else { MUTED },
                )
            }
            (Some(e), _, _) => (format!("{} Zeilen, Prüfsumme {}.", e.rows.len(), &e.checksum[..8.min(e.checksum.len())]), MUTED),
            (None, _, _) => ("Keine Quartalsdatei importiert. Ohne sie gibt es kein Signal.".into(), RED),
        };
        for (t, v, ink) in [
            ("Indexgewichte", weights.0, weights.1),
            ("Quartalstermine", earnings.0, earnings.1),
            ("Optionsauswahl", "SPXW (PM) und US-Aktienoptionen mit gleichem Verfall. Strikes um den Parity-Forward; gehandelt wird der Strike mit dem kleinsten Straddle-Delta unter den OI- und Spreadgrenzen. Fehlende Werte werden nicht geschätzt.".into(), MUTED),
            ("Überwachung", "Bei geöffneter App werden alle Legs des Modells während der IB-Sitzung erneut abgerufen. Bei fehlenden, veralteten oder stark versetzten Kursen erlischt der Live-Status.".into(), MUTED),
        ] {
            left(p, b.left() + PAD, y, t, bold(14.5), BODY);
            y += 16.;
            y += wrap(p, pos2(b.left() + PAD, y), b.width() - 2. * PAD, v, font(13.5), ink) + 22.;
        }
        if let Some(quality) = r.and_then(|r| r.quality.as_ref()) {
            ui.add_space(GAP);
            let rows = quality.checks.len();
            let t = region(ui, 140. + 30. * rows as f32);
            let p = ui.painter();
            panel(p, t);
            heading(ui, t, "Datenqualität der IB-IV", "");
            right(
                p,
                t.right() - PAD,
                t.top() + 28.,
                format!(
                    "Kalenderregel seit {}: {} Tage",
                    date(dispersion::quality::fault_start()),
                    quality.calendar.len()
                ),
                med(13.),
                MUTED,
            );
            let c = columns(row(t, 62., 30.), &[1.0, 1.0, 0.9, 1.1, 1.3, 3.2]);
            for (i, h) in ["Titel", "Referenz", "Tage", "Fehlalarme vorher", "Markiert ab Okt.", "Größte Markierungen"].iter().enumerate() {
                if i < 2 {
                    left(p, c[i].left(), c[i].center().y, *h, med(12.5), MUTED);
                } else {
                    cell(p, c[i], *h, MUTED, true);
                }
            }
            for (k, ch) in quality.checks.iter().enumerate() {
                let b = row(t, 92. + 30. * k as f32, 30.);
                line(p, t, b.top());
                let c = columns(b, &[1.0, 1.0, 0.9, 1.1, 1.3, 3.2]);
                let y = b.center().y;
                left(p, c[0].left(), y, &ch.symbol, bold(13.5), TEXT);
                left(p, c[1].left(), y, &ch.reference, font(13.5), BODY);
                cell(p, c[2], ch.days, BODY, false);
                let rate = ch.false_alarm_rate();
                cell(
                    p,
                    c[3],
                    rate.map_or("–".into(), |v| format!("{} %", num(100. * v, 1))),
                    if rate.is_some_and(|v| v > 0.02) { AMBER } else { BODY },
                    false,
                );
                let after: Vec<_> = ch.flags.iter().filter(|f| f.date >= dispersion::quality::fault_start()).collect();
                cell(p, c[4], after.len(), if after.is_empty() { BODY } else { AMBER }, false);
                let mut big = after.clone();
                big.sort_by(|a, b| a.deviation.abs().total_cmp(&b.deviation.abs()).reverse());
                let text = big
                    .iter()
                    .take(3)
                    .map(|f| format!("{} {}", f.date.format("%d.%m."), signed(f.deviation, 1)))
                    .collect::<Vec<_>>()
                    .join("   ");
                cell(p, c[5], if text.is_empty() { "–".into() } else { text }, BODY, false);
            }
            wrap(
                p,
                pos2(t.left() + PAD, t.bottom() - 32.),
                t.width() - 2. * PAD,
                "Spanne IB-IV minus Cboe-Index; markiert bei mehr als 3 · 1,4826 · MAD vom Median der 63 Vortage. Markierte Tage fallen aus der Beta-Schätzung. Ziel vor Oktober: höchstens 2 % Fehlalarme.",
                font(12.5),
                MUTED,
            );
        }
        ui.add_space(GAP);
        let quick = region(ui, 125.);
        let p = ui.painter();
        panel(p, quick);
        heading(ui, quick, "Bestehende Kontrakte prüfen", "");
        if let Some(v) = s.last_check {
            right(
                p,
                quick.right() - PAD,
                quick.top() + 28.,
                format!(
                    "{}  ·  {} Serien  ·  {} s  ·  {}",
                    when(v.at),
                    v.legs,
                    num(v.elapsed_ms as f64 / 1000., 2),
                    v.mode.label()
                ),
                med(13.5),
                BODY,
            );
        }
        wrap(
            p,
            pos2(quick.left() + PAD, quick.top() + 54.),
            quick.width() - 2. * PAD,
            "„Kurse laden“ prüft den gemeinsamen IB-Kalender, Bid/Ask, Open Interest und die Modell-Greeks für die festgelegten Serien. Titelauswahl, Mengen, IV-Betas und die gespeicherte Aufnahme bleiben unverändert. Ein vollständiger IB-Scan erneuert auch die Historien.",
            font(14.),
            MUTED,
        );
        ui.add_space(GAP);
        let m = region(ui, 165.);
        let p = ui.painter();
        panel(p, m);
        heading(ui, m, "Modell und Nutzung", "");
        wrap(
            p,
            pos2(m.left() + PAD, m.top() + 54.),
            m.width() - 2. * PAD,
            "Die App berechnet Modellpositionen ohne Depotabgleich oder Orderversand. Bei einem bestehenden Korb erscheint ein neuer Scan als Vorschau. Erst die Übernahme setzt die P&L-Referenz zurück. Nach 24 Stunden solltest du die Auswahl erneuern.",
            font(14.),
            MUTED,
        );
        if button(
            ui,
            rect(m.left() + PAD, m.bottom() - 55., 145., 36.),
            "Verfahren",
            Icon::Info,
            Quiet,
        ) {
            self.open(Dialog::Model, s);
        }
        if button(
            ui,
            rect(m.left() + PAD + 158., m.bottom() - 55., 160., 36.),
            "Grenzwerte",
            Icon::Check,
            if r.is_some() { Quiet } else { Off },
        ) {
            self.open(Dialog::Checks, s);
        }
        if button(
            ui,
            rect(m.left() + PAD + 331., m.bottom() - 55., 171., 36.),
            "Datenpfad kopieren",
            Icon::None,
            Quiet,
        ) && let Ok(path) = std::env::current_dir()
        {
            ui.ctx().copy_text(path.join("local").display().to_string());
            self.toast = Some(("Datenpfad kopiert".into(), Instant::now()));
        }
        if button(
            ui,
            rect(m.left() + PAD + 515., m.bottom() - 55., 190., 36.),
            "Sitzungsprotokoll",
            Icon::Data,
            if r.is_some() { Quiet } else { Off },
        ) {
            self.open(Dialog::Journal, s);
        }
        if let Some(q) = q
            && !q.issues.is_empty()
        {
            ui.add_space(GAP);
            let block = region(ui, 60. + q.issues.len() as f32 * 42. + 8.);
            let p = ui.painter();
            panel(p, block);
            heading(ui, block, "Fehlende Marktdaten", "");
            for (i, e) in q.issues.iter().enumerate() {
                let a = row(block, 60. + i as f32 * 42., 42.);
                line(p, a, a.top());
                left(p, a.left() + PAD, a.center().y, &e.symbol, med(14.), AMBER);
                fit_left(
                    p,
                    a.with_min_x(a.left() + 154.).with_max_x(a.right() - PAD),
                    &e.reason,
                    font(13.5),
                    BODY,
                );
                ui.interact(a, ui.make_persistent_id(("issue", i)), Sense::hover())
                    .on_hover_text(&e.reason);
            }
        }
    }
}
