use super::*;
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
                    if s.offline {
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
        for (t,v) in [
            ("TWS oder IB Gateway",match &s.weights { Some(w) => format!("Der Scan umfasst SPX und die {} größten Werte der SPY-Bestandsdatei vom {}. Kurse, Historien, Optionsdaten und Handelszeiten stammen von IB.", s.universe, w.as_of.format("%d.%m.%Y")), None => "Keine Indexgewichte importiert. Ohne sie startet kein Scan.".to_string() }),
            ("Optionsauswahl","SPXW (PM) und US-Aktienoptionen mit gleichem Verfall und 100er-Multiplikator. Die Suche prüft Strikes im Umkreis von 5 %. Für die Liquidität zählen das kleinere Open Interest und der breitere Spread beider Seiten.".into()),
            ("Modell-Greeks und Open Interest","Tick 13 liefert die Modell-Greeks und den Basiswert. Generic Tick 101 liefert das Open Interest getrennt für Calls und Puts. Fehlende Werte werden nicht geschätzt.".into()),
            ("Überwachung","Bei geöffneter App werden alle ausgewählten Legs während der gemeinsamen IB-Sitzung erneut abgerufen. Bei fehlenden, veralteten oder stark versetzten Kursen erlischt der Live-Status.".into()),
        ]{
            left(p,b.left()+PAD,y,t,bold(14.5),BODY);
            y+=16.;
            y+=wrap(p,pos2(b.left()+PAD,y),b.width()-2.*PAD,v,font(13.5),MUTED)+28.;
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
            "Vega-Modell",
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
