use super::*;

impl Dashboard {
    pub(super) fn scan_form(&mut self, ui: &mut Ui, s: &State) {
        let can = !s.offline && s.progress.is_none();
        let top = region(ui, 74.);
        let ports = [7496, 7497, 4001, 4002];
        let index = ports
            .iter()
            .position(|v| *v == self.port)
            .unwrap_or_default();
        self.port = ports[group(
            ui,
            top,
            "Lokale API-Verbindung",
            &[
                "TWS  ·  7496",
                "TWS Paper  ·  7497",
                "Gateway  ·  4001",
                "Gateway Paper  ·  4002",
            ],
            index,
        )];
        let r = region(ui, 83.);
        left(
            ui.painter(),
            r.left(),
            r.top() + 11.,
            "Gemeinsamer Verfall",
            med(13.5),
            BODY,
        );
        let field = rect(r.left(), r.top() + 27., 218., 36.);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(field)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let f = Frame::new()
            .fill(BG)
            .stroke(Stroke::new(1., DETAIL))
            .inner_margin(Margin::symmetric(11, 8))
            .corner_radius(6);
        child.add(
            TextEdit::singleline(&mut self.date_entry)
                .font(med(14.))
                .desired_width(190.)
                .frame(f)
                .hint_text("TT.MM.JJJJ")
                .char_limit(10),
        );
        #[cfg(feature = "qa")]
        crate::ui::qa::register(&child, field, "Verfallsdatum");
        let d = date_value(&self.date_entry);
        if let Ok(d) = d {
            pill(
                ui.painter(),
                field.right() + 14.,
                field.center().y,
                format!("{} DTE", (d - today()).num_days()),
                MUTED,
            );
        }
        if button(
            ui,
            rect(r.right() - 259., field.top(), 259., 36.),
            "Verfälle und SPXW-OI prüfen",
            Icon::Calendar,
            if can { Quiet } else { Off },
        ) {
            self.perform(self.engine.terms(self.port, None), false);
        }
        if let Some(cal) = &s.calendar
            && cal.port == self.port
        {
            para(
                ui,
                format!(
                    "Gemeinsame IB-Ketten für SPXW und {}. Mindest-OI je Leg bei {} für SPXW und {} für Aktien.",
                    cal.names.join(", "),
                    num(s.plan.required_oi("SPX") as f64, 0),
                    num(s.plan.min_oi as f64, 0)
                ),
                MUTED,
            );
            let head = region(ui, 33.);
            let p = ui.painter();
            p.rect_filled(head, 5, INSET);
            for (dx, label) in [
                (12., "Verfall"),
                (151., "SPXW"),
                (250., "Call-OI"),
                (341., "Put-OI"),
                (436., "Aktien-OI"),
                (593., "Auswahl"),
            ] {
                left(
                    p,
                    head.left() + dx,
                    head.center().y,
                    label,
                    med(12.5),
                    MUTED,
                );
            }
            for t in &cal.dates {
                let b = region(ui, 39.);
                let p = ui.painter();
                let x = b.left();
                let y = b.center().y;
                let active = d.as_ref().is_ok_and(|d| *d == t.date);
                if active {
                    p.rect_filled(b, 3, mix(BAR, MINT, 0.06));
                }
                line(p, b, b.bottom());
                let dt = left(
                    p,
                    x + 12.,
                    y,
                    date(t.date),
                    med(13.25),
                    if active { MINT } else { TEXT },
                );
                ui.interact(
                    dt,
                    ui.make_persistent_id(("Test", t.date.to_string())),
                    Sense::hover(),
                )
                .on_hover_text(format!("{} SPXW-Strikes geprüft", t.tested));
                left(
                    p,
                    x + 151.,
                    y,
                    t.strike.map_or("–".into(), strike),
                    font(13.),
                    BODY,
                );
                for (value, dx) in [(t.call, 250.), (t.put, 341.)] {
                    left(
                        p,
                        x + dx,
                        y,
                        value.map_or("–".into(), |v| num(v as f64, 0)),
                        font(13.),
                        if value.is_some_and(|v| v >= s.plan.required_oi("SPX")) {
                            MINT
                        } else {
                            AMBER
                        },
                    );
                }
                let coverage = s.coverage.get(&t.date).filter(|v| v.port == self.port);
                let name = coverage.map_or_else(
                    || "Prüfen".to_owned(),
                    |v| {
                        let n = v
                            .rows
                            .iter()
                            .filter(|a| a.oi.is_some_and(|v| v >= s.plan.min_oi))
                            .count();
                        format!("{n} / {}", v.rows.len())
                    },
                );
                let a = rect(x + 415., y - 14., 104., 28.);
                if button_id(
                    ui,
                    a,
                    &format!("OI {}", t.date),
                    &name,
                    Icon::Search,
                    if can && s.report.is_some() {
                        Quiet
                    } else {
                        Off
                    },
                ) {
                    self.date_entry = t.date.format("%d.%m.%Y").to_string();
                    self.perform(self.engine.terms(self.port, Some(t.date)), false);
                }
                if button_id(
                    ui,
                    rect(x + 556., y - 15., 161., 30.),
                    &format!("Verfall {}", t.date),
                    if active { "Gewählt" } else { "Übernehmen" },
                    if active { Icon::Check } else { Icon::Right },
                    Ghost,
                ) {
                    self.date_entry = t.date.format("%d.%m.%Y").to_string();
                }
            }
            ui.add_space(10.);
            if let Ok(day) = d
                && let Some(v) = s.coverage.get(&day).filter(|v| v.port == self.port)
            {
                subtitle(ui, &format!("Aktien-OI am {}", date(day)));
                for chunk in v.rows.chunks(3) {
                    let a = region(ui, 25.);
                    let p = ui.painter();
                    for (i, line) in chunk.iter().enumerate() {
                        let x = a.left() + a.width() / 3. * i as f32;
                        let y = a.center().y;
                        let value = line.oi.map_or("fehlt".into(), |n| num(n as f64, 0));
                        let strike = line.strike.map_or("–".into(), strike);
                        let q = left(
                            p,
                            x,
                            y,
                            format!("{}  ·  {}  ·  {}", line.symbol, strike, value),
                            font(13.),
                            if line.oi.is_some_and(|n| n >= s.plan.min_oi) {
                                MINT
                            } else {
                                AMBER
                            },
                        );
                        if let Some(e) = &line.error {
                            ui.interact(
                                q,
                                ui.make_persistent_id(("Fehler", &line.symbol)),
                                Sense::hover(),
                            )
                            .on_hover_text(e);
                        }
                    }
                }
                ui.add_space(10.);
            }
            para(
                ui,
                "Die Vorprüfung verwendet den bestehenden Korb und seine Referenzkurse. Verbindliche Spreads, Greeks und neue Korbmitglieder liefert der vollständige Scan.",
                MUTED,
            );
        } else {
            para(
                ui,
                "Ein gemeinsamer Verfall ist für alle Straddles erforderlich. Die Vorprüfung vergleicht die Optionsketten und das SPXW-Open-Interest für Termine mit 14 bis 50 Tagen Restlaufzeit.",
                MUTED,
            );
        }
        separator(ui);
        para(
            ui,
            format!(
                "Der Scan prüft SPX und {} Aktien und dauert einige Minuten. Ein bestehender Korb bleibt bis zur Übernahme der neuen Auswahl aktiv. Die Vorschau wird beim Beenden verworfen.",
                s.universe
            ),
            BODY,
        );
        if s.offline {
            para(
                ui,
                "Offline-Modus aktiv. Für IB-Abfragen die App regulär starten.",
                AMBER,
            );
        }
        let (cancel, ok) = footer(ui, "Scan starten", Icon::Scan, can);
        if cancel {
            self.dialog = None;
        }
        if ok {
            self.perform(
                d.and_then(|expiry| self.engine.scan(self.port, expiry)),
                true,
            );
        }
    }

    pub(super) fn inputs_form(&mut self, ui: &mut Ui, s: &State) {
        let today = dispersion::market::today();
        subtitle(ui, "Indexgewichte");
        match &s.weights {
            Some(w) => {
                let age = w.age_days(today);
                let top: f64 = w.top().iter().map(|r| r.pct).sum();
                details(
                    ui,
                    &[
                        ("Stichtag", w.as_of.format("%d.%m.%Y").to_string(), TEXT),
                        ("Quelle", w.source.clone(), BODY),
                        ("Titel", w.rows.len().to_string(), BODY),
                        (
                            "Top 50 · Anteil am Fonds",
                            format!("{} %", signed(top, 2).trim_start_matches('+')),
                            BODY,
                        ),
                        (
                            "Alter",
                            format!("{age} Tage"),
                            if age > dispersion::inputs::MAX_WEIGHT_AGE_DAYS {
                                RED
                            } else {
                                MINT
                            },
                        ),
                    ],
                );
                if age > dispersion::inputs::MAX_WEIGHT_AGE_DAYS {
                    para(
                        ui,
                        "Älter als 10 Tage. Das Signal bleibt gesperrt, bis eine aktuelle Datei importiert ist.",
                        RED,
                    );
                }
            }
            None => para(
                ui,
                "Keine Gewichte. Ohne sie gibt es weder Scan noch Signal.",
                AMBER,
            ),
        }
        para(
            ui,
            "Quelle: Bestandsdatei des SPDR S&P 500 ETF (SPY) von State Street als Excel-Datei oder eine CSV mit den Spalten as_of,ticker,weight_pct. Die Datei bleibt lokal; die App lädt nichts aus dem Internet.",
            MUTED,
        );
        let a = region(ui, 44.);
        if button(
            ui,
            rect(a.left(), a.top(), 236., 36.),
            "SPY-Datei importieren",
            Icon::Layers,
            if s.progress.is_some() { Off } else { Quiet },
        ) && let Some(file) = rfd::FileDialog::new()
            .set_title("SPY-Bestandsdatei öffnen")
            .add_filter("Bestandsdatei", &["xlsx", "csv"])
            .pick_file()
        {
            let result = self.engine.import_weights(&file);
            if result.is_ok() {
                self.toast = Some(("Indexgewichte importiert".into(), Instant::now()));
            }
            self.perform(result, false);
        }
        separator(ui);
        subtitle(ui, "Quartalszahlen bis zum Verfall");
        let expiry = s.snap.as_ref().map_or(s.proposed_expiry(), |q| q.expiry);
        match (&s.earnings, &s.weights) {
            (Some(e), Some(w)) => {
                use dispersion::inputs::Check;
                let (mut clear, mut events, mut open) = (0, vec![], vec![]);
                for r in w.top() {
                    match e.check(&r.symbol, today, expiry) {
                        Check::Clear => clear += 1,
                        Check::Event { date, .. } => {
                            events.push(format!("{} {}", r.symbol, date.format("%d.%m.")))
                        }
                        Check::Unchecked(why) => open.push(format!("{} ({why})", r.symbol)),
                    }
                }
                details(
                    ui,
                    &[
                        ("Verfall", expiry.format("%d.%m.%Y").to_string(), TEXT),
                        ("Ohne Termin bis Verfall", clear.to_string(), MINT),
                        ("Mit Termin", events.len().to_string(), AMBER),
                        (
                            "Ungeprüft",
                            open.len().to_string(),
                            if open.is_empty() { MINT } else { RED },
                        ),
                        ("Prüfsumme", e.checksum.clone(), MUTED),
                    ],
                );
                if !events.is_empty() {
                    para(ui, format!("Termin vor Verfall   ·   {}", events.join(", ")), AMBER);
                }
                if !open.is_empty() {
                    para(
                        ui,
                        format!("Ungeprüft, nicht im Korb   ·   {}", open.join(", ")),
                        RED,
                    );
                }
            }
            (None, _) => para(
                ui,
                "Keine Quartalsdatei. Alle Titel gelten als ungeprüft; es gibt kein Signal.",
                AMBER,
            ),
            (Some(_), None) => para(ui, "Erst die Indexgewichte importieren.", AMBER),
        }
        para(
            ui,
            "CSV mit den Spalten symbol, coverage_until, status (confirmed, estimated, none_before, released, unknown), date, timing (BMO, AMC, UNK), source_1, source_2, checked_at und optional notes. Je Titel zwei Quellen getrennter Herkunft, Prüfung höchstens 7 Tage alt.",
            MUTED,
        );
        let a = region(ui, 44.);
        if button(
            ui,
            rect(a.left(), a.top(), 260., 36.),
            "Quartalsdatei importieren",
            Icon::Layers,
            if s.progress.is_some() { Off } else { Quiet },
        ) && let Some(file) = rfd::FileDialog::new()
            .set_title("Quartalsdatei öffnen")
            .add_filter("CSV", &["csv"])
            .pick_file()
        {
            let result = self.engine.import_earnings(&file);
            if result.is_ok() {
                self.toast = Some(("Quartalsdatei importiert".into(), Instant::now()));
            }
            self.perform(result, false);
        }
    }

    pub(super) fn review(&mut self, ui: &mut Ui, s: &State) {
        let (Some(q), Some(old), Some(pending)) = (&s.snap, &s.report, &s.preview) else {
            return;
        };
        let Some(next) = &pending.report else { return };
        let roll = match dispersion::turnover::between(&old.book, &next.book) {
            Ok(roll) => roll,
            Err(e) => {
                para(ui, format!("Vergleich nicht möglich. {e:#}"), RED);
                return;
            }
        };
        let open = pending.preview_window(now(), today());
        let busy = s.progress.is_some();
        let data = |a: &Report| {
            vec![
                percent(a.book.pct, 3),
                percent(a.book.stress / a.book.index.abs() * 100., 2),
                format!("{}  /  {}", num(a.diag.tracking, 3), pct(a.diag.error)),
                amount(a.book.crossing * 2.),
            ]
        };
        let before = data(old);
        let after = data(next);
        let mut rows = vec![
            vec!["Verfall".into(), date(q.expiry), date(pending.snap.expiry)],
            vec![
                "Abruf · Berlin".into(),
                when(s.quote_time()),
                when(pending.snap.captured),
            ],
        ];
        for (i, key) in [
            "Faktorrest",
            "Stress-Vega",
            "SPX / Fehler · 20T",
            "Spreads hin und zurück",
        ]
        .into_iter()
        .enumerate()
        {
            rows.push(vec![key.into(), before[i].clone(), after[i].clone()]);
        }
        let mode = if pending.snap.frozen {
            "Neu · Frozen"
        } else {
            "Neu · Sitzungsdaten"
        };
        table(ui, &["Vergleich", "Aktiv", mode], &rows);
        subtitle(
            ui,
            &format!(
                "Wechsel  ·  {} Kontrakte  ·  geschätzte Spreadkosten {}",
                roll.contracts,
                amount(roll.spread)
            ),
        );
        let desc = |v: Option<(i32, f64)>| {
            v.map_or("–".to_owned(), |(qty, k)| {
                format!("{} × {}", signed(qty as f64, 0), strike(k))
            })
        };
        if roll.contracts == 0 {
            para(
                ui,
                "Die Kontrakte und Mengen bleiben gleich. Die neue Aufnahme ersetzt die P&L-Referenz.",
                BODY,
            );
        } else {
            let items = roll
                .rows
                .iter()
                .filter(|v| v.contracts > 0)
                .map(|v| {
                    let action = match (v.before, v.after, v.same_pair) {
                        (None, _, _) => "Neu",
                        (_, None, _) => "Entfällt",
                        (_, _, false) => "Rollen",
                        _ => "Menge",
                    };
                    vec![
                        format!("{}  ·  {action}", v.symbol),
                        desc(v.before),
                        desc(v.after),
                        amount(v.spread),
                    ]
                })
                .collect::<Vec<_>>();
            ScrollArea::vertical()
                .id_salt("Wechsel")
                .max_height(186.)
                .scroll_bar_visibility(if items.len() > 5 {
                    scroll_area::ScrollBarVisibility::AlwaysVisible
                } else {
                    scroll_area::ScrollBarVisibility::VisibleWhenNeeded
                })
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    table(
                        ui,
                        &["Geänderte Serie", "Alt × Strike", "Neu × Strike", "Kosten"],
                        &items,
                    );
                });
            ui.add_space(12.);
        }
        if !next.checks.is_empty() {
            para(ui, next.checks.join("  ·  "), AMBER);
        }
        para(
            ui,
            format!(
                "{} vollständige Aktienpaare im neuen Scan  ·  Port {}. Für wegfallende Serien gelten die letzten verfügbaren Kurse, für neue oder geänderte Mengen die Kurse der Vorschau. Die Spreads sind Schätzungen ohne Gebühren.",
                pending.snap.pairs.len() - 1,
                pending.snap.port
            ),
            MUTED,
        );
        para(
            ui,
            if pending.snap.frozen {
                "Die Übernahme ersetzt die Modellpositionen und setzt die P&L-Referenz zurück. Die App sendet keine Orders."
            } else {
                "Beim Übernehmen prüft die App dieselben Mengen erneut mit frischen IB-Kursen. Die Modellpositionen und die P&L-Referenz werden ersetzt. Die App sendet keine Orders."
            },
            BODY,
        );
        if let Err(e) = &open {
            para(ui, e, RED);
        }
        let a = region(ui, 41.);
        if button(
            ui,
            rect(a.left(), a.top(), 188., 38.),
            "Scan verwerfen",
            Icon::Close,
            if busy { Off } else { Quiet },
        ) {
            self.engine.reject_preview(pending);
            self.dialog = None;
        }
        if button(
            ui,
            rect(a.right() - 201., a.top(), 201., 38.),
            "Scan übernehmen",
            Icon::Check,
            if busy || open.is_err() { Off } else { Primary },
        ) {
            self.perform(self.engine.accept_preview(pending), false);
        }
    }

    pub(super) fn watchlist(&mut self, ui: &mut Ui, s: &State) {
        let (Some(q), Some(r)) = (&s.snap, &s.report) else {
            return;
        };
        para(
            ui,
            format!(
                "{} Optionsserien mit Verfall am {}. Die CSV enthält eine Zeile pro Call und Put mit der eindeutigen IB-Kennung und dem Handelsplatz SMART.",
                r.book.rows.len() * 2,
                date(q.expiry)
            ),
            BODY,
        );
        let rows = r
            .book
            .rows
            .iter()
            .map(|row| {
                vec![
                    row.class.clone(),
                    strike(row.strike),
                    row.call.id.to_string(),
                    row.put.id.to_string(),
                ]
            })
            .collect::<Vec<_>>();
        let h = (ui.ctx().content_rect().height() - 406.).clamp(170., 414.);
        ScrollArea::vertical()
            .id_salt("Optionsliste")
            .max_height(h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                table(ui, &["Serie", "Strike", "Call-ID", "Put-ID"], &rows);
            });
        ui.add_space(12.);
        para(
            ui,
            "In TWS kannst du die Datei in einer Watchlist über „Import/Export“ und „Import Financial Instruments“ öffnen. Die Liste enthält weder Stückzahlen noch Handelsaufträge.",
            MUTED,
        );
        let ready = q.expiry > today();
        if !ready {
            para(
                ui,
                "Der Verfall ist erreicht. Bitte zuerst neu scannen.",
                AMBER,
            );
        }
        let (cancel, ok) = footer(ui, "Liste exportieren", Icon::Download, ready);
        if cancel {
            self.dialog = None;
        }
        if ok {
            self.export(s);
        }
    }
}
