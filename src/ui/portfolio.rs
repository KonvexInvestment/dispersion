use super::*;
use dispersion::hedge::Row;

pub(super) fn columns(r: Rect, weights: &[f32]) -> Vec<Rect> {
    let scale = (r.width() - 2. * PAD) / weights.iter().sum::<f32>();
    let mut x = r.left() + PAD;
    weights
        .iter()
        .map(|&w| {
            let cell = rect(x, r.top(), w * scale, r.height());
            x += w * scale;
            cell
        })
        .collect()
}
pub(super) fn cell(p: &Painter, r: Rect, s: impl ToString, ink: Ink, head: bool) {
    let t = s.to_string();
    let mut f = if head { med(12.5) } else { font(13.5) };
    let w = width(p, &t, f.clone());
    if w + 4. > r.width() {
        f.size = (f.size * (r.width() - 4.) / w).max(10.);
    }
    right(
        &p.with_clip_rect(r),
        r.right() - 3.,
        r.center().y,
        t,
        f,
        ink,
    );
}
fn value(r: &Row, group: usize, index: usize) -> f64 {
    match index {
        1 => r.qty.signum() as f64,
        2 => r.qty.abs() as f64,
        3 => r.spot,
        4 => r.strike,
        5 => r.iv,
        6..=10 => {
            (match group {
                0 => [
                    r.oi as f64,
                    r.call.delta + r.put.delta,
                    r.raw,
                    -r.delta1,
                    r.weight,
                ],
                1 => [r.delta1, r.gamma1, r.theta, r.factor, r.premium],
                _ => [
                    r.spread,
                    r.cap as f64,
                    r.target,
                    r.weight,
                    r.weight - r.target,
                ],
            })[index - 6]
        }
        _ => 0.,
    }
}
impl Dashboard {
    pub(super) fn home(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        self.metrics(ui, s, r);
        let width = ui.available_width();
        let height = if ui.ctx().content_rect().height() < 770. {
            270.
        } else {
            312.
        };
        let (chart, pie) = panels(
            region(ui, height),
            if width < 1110. { 0.615 } else { 0.655 },
        );
        self.signal(ui, chart, s, r);
        self.allocation(ui, pie, &r.book, &r.diag, s);
        ui.add_space(GAP);
        self.holdings_table(ui, s, r);
    }

    fn holdings_table(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        let report = r;
        let rows = &r.book.rows;
        let h = 40.;
        let q = region(ui, 92. + rows.len() as f32 * h + 45.);
        let p = ui.painter();
        panel(p, q);
        let before = heading(
            ui,
            q,
            "Modellpositionen",
            "Je Zeile ein Straddle aus Call und Put, Stückzahl × 100. Hedge: Aktien je Titel in Stück, der Index in MES oder SPY, gerundet auf ganze Einheiten. Mit einem Klick öffnest du die IB-Werte und Kontraktkennungen beider Seiten.",
        );
        let lots = rows.iter().map(|x| i64::from(x.qty.abs())).sum::<i64>();
        pill(
            p,
            before + 10.,
            q.top() + 28.,
            format!("{lots} Straddles"),
            BODY,
        );
        let group = segments(
            ui,
            rect(q.right() - PAD - 445., q.top() + 12., 211., 32.),
            "Positionen",
            &["Hedge", "Greeks", "Ziel / Ist"],
            self.greek,
        );
        if group != self.greek {
            self.greek = group;
            self.sort = None;
        }
        if button(
            ui,
            rect(q.right() - PAD - 222., q.top() + 12., 132., 32.),
            "TWS-Liste",
            Icon::Layers,
            if s.snap.as_deref().is_some_and(|q| q.demo) { Off } else { Quiet },
        ) {
            self.open(Dialog::Watchlist, s);
        }
        if button(
            ui,
            rect(q.right() - PAD - 78., q.top() + 12., 78., 32.),
            "CSV",
            Icon::Download,
            Quiet,
        ) {
            self.export(s);
        }
        let mut cols = vec!["Basiswert", "Seite", "Anzahl", "Kurs", "Strike", "IV"];
        cols.extend(match group {
            0 => ["Min. OI", "Straddle-Δ", "Vega", "Hedge", "Gewicht"],
            1 => ["Δ 1 %", "Γ 1 %", "Theta / T", "Faktor-Vega", "Prämie"],
            _ => ["Spread", "Limit", "Ziel", "Ist", "Abweichung"],
        });
        let sizes = [
            116., 76., 78., 99., 82., 82., 84., 73., 102., 113., 125., 24.,
        ];
        let head = row(q, 56., 36.).shrink2(vec2(1., 0.));
        p.rect_filled(head, 0, INSET);
        line(p, q, head.top());
        let header = columns(head, &sizes);
        for (i, key) in cols.iter().enumerate() {
            let c = header[i];
            let resp = hit(ui, c, &format!("Nach {key} sortieren"));
            if resp.clicked() {
                self.sort = match self.sort {
                    Some((col, true)) if col == i => Some((i, false)),
                    Some((col, false)) if col == i => None,
                    _ => Some((i, true)),
                };
            }
            let suf = match self.sort {
                Some((col, asc)) if col == i => {
                    if asc {
                        " ↑"
                    } else {
                        " ↓"
                    }
                }
                _ => "",
            };
            let t = format!("{key}{suf}");
            let color = if resp.hovered() || !suf.is_empty() {
                MINT
            } else {
                MUTED
            };
            if i < 2 {
                left(p, c.left(), c.center().y, t, med(12.5), color);
            } else {
                cell(p, c, t, color, true);
            }
        }
        let mut order: Vec<usize> = (1..rows.len()).collect();
        if let Some((col, asc)) = self.sort {
            order.sort_by(|&a, &b| {
                let (l, r) = (&rows[a], &rows[b]);
                let ord = if col == 0 {
                    l.symbol.cmp(&r.symbol)
                } else {
                    value(l, group, col).total_cmp(&value(r, group, col))
                };
                if asc { ord } else { ord.reverse() }
            });
        }
        for (i, k) in std::iter::once(0).chain(order).enumerate() {
            let r = &rows[k];
            let b = row(q, 92. + i as f32 * h, h).shrink2(vec2(1., 0.));
            if !ui.is_rect_visible(b) {
                continue;
            }
            let resp = hit(ui, b, &format!("Details {}", r.symbol));
            let color = if k == 0 { MUTED } else { STOCK[k - 1] };
            if resp.hovered() || k == 0 {
                p.rect_filled(
                    b,
                    0,
                    if resp.hovered() {
                        rgb(0x1c2a38)
                    } else {
                        rgb(0x15202c)
                    },
                );
            }
            line(p, q, b.top());
            let c = columns(b, &sizes);
            let y = b.center().y;
            dot(p, c[0].left() + 4., y, color);
            let lab = left(p, c[0].left() + 17., y, &r.symbol, bold(13.75), TEXT);
            if k == 0 && c[0].width() > 108. {
                pill(p, lab.right() + 8., y, &r.class, MUTED);
            }
            // Earnings status under the current file: a held name that is no
            // longer clear until expiry gets a mark and the reason on hover.
            if let (true, Some(e), Some(q)) = (k > 0, &s.earnings, s.snap.as_deref()) {
                use dispersion::inputs::Check;
                let mark = match e.check(&r.symbol, today(), q.expiry) {
                    Check::Clear => None,
                    Check::Event { date: d, .. } => Some((
                        format!("Q {}", d.format("%d.%m.")),
                        format!("Quartalszahlen am {} vor Verfall", date(d)),
                        RED,
                    )),
                    Check::Unchecked(why) => {
                        Some(("Q ?".to_string(), format!("Quartalstermin ungeprüft: {why}"), AMBER))
                    }
                };
                if let Some((t, why, ink)) = mark {
                    let m = pill(p, lab.right() + 8., y, &t, ink);
                    hit(ui, m, &format!("Quartal {}", r.symbol)).on_hover_text(why);
                }
            }
            if r.qty > 0 {
                pill(p, c[1].left(), y, "↗ Long", MINT);
            } else {
                pill(p, c[1].left(), y, "↘ Short", RED);
            }
            cell(
                p,
                c[2],
                r.qty.abs(),
                if r.qty.abs() >= r.cap { AMBER } else { BODY },
                false,
            );
            if r.qty.abs() >= r.cap && c[2].width() > 65. {
                left(p, c[2].left() + 5., y, "Limit", med(11.), AMBER);
            }
            cell(p, c[3], num(r.spot, 2), BODY, false);
            cell(p, c[4], strike(r.strike), BODY, false);
            cell(p, c[5], pct(r.iv), BODY, false);
            match group {
                0 => {
                    cell(
                        p,
                        c[6],
                        num(r.oi as f64, 0),
                        if r.oi < s.plan.required_oi(&r.symbol) {
                            AMBER
                        } else {
                            BODY
                        },
                        false,
                    );
                    let sd = r.call.delta + r.put.delta;
                    cell(
                        p,
                        c[7],
                        signed(sd, 3),
                        if sd.abs() > dispersion::admission::MAX_STRADDLE_DELTA {
                            RED
                        } else {
                            BODY
                        },
                        false,
                    );
                    cell(p, c[8], cash(r.raw, 0), BODY, false);
                    match report.hedge.lines.get(k) {
                        // Start hedge that a fresh hedge would change: show both.
                        Some(h) if h.units != h.fresh => cell(
                            p,
                            c[9],
                            format!("{} → {}", signed(h.units as f64, 0), signed(h.fresh as f64, 0)),
                            AMBER,
                            false,
                        ),
                        Some(h) if k > 0 => {
                            cell(p, c[9], format!("{} Stk.", signed(h.units as f64, 0)), BODY, false)
                        }
                        Some(h) => cell(
                            p,
                            c[9],
                            format!("{} {}", signed(h.units as f64, 0), h.instrument),
                            BODY,
                            false,
                        ),
                        None => cell(p, c[9], "–", DIM, false),
                    }
                    if k > 0 {
                        if c[10].width() > 97. {
                            let a = rect(c[10].left() + 14., y - 2., c[10].width() - 78., 4.);
                            p.rect_filled(a, 2, LINE);
                            p.rect_filled(
                                a.with_max_x(
                                    a.left() + a.width() * (r.weight as f32 / 0.25).min(1.),
                                ),
                                2,
                                color,
                            );
                        }
                        cell(p, c[10], pct(r.weight), BODY, false);
                    } else {
                        cell(p, c[10], "–", MUTED, false);
                    }
                }
                1 => {
                    for (j, cell_rect) in c.iter().enumerate().take(11).skip(6) {
                        let v = value(r, group, j);
                        cell(p, *cell_rect, cash(v, 0), tonality(v), false);
                    }
                }
                _ => {
                    cell(
                        p,
                        c[6],
                        pct(r.spread),
                        if 100. * r.spread > s.plan.max_spread {
                            RED
                        } else {
                            BODY
                        },
                        false,
                    );
                    cell(
                        p,
                        c[7],
                        r.cap,
                        if r.qty.abs() >= r.cap { AMBER } else { BODY },
                        false,
                    );
                    if k > 0 {
                        cell(p, c[8], pct(r.target), BODY, false);
                        cell(p, c[9], pct(r.weight), BODY, false);
                        cell(
                            p,
                            c[10],
                            diff(r.weight - r.target),
                            if (r.weight - r.target).abs() > 0.06 {
                                AMBER
                            } else {
                                BODY
                            },
                            false,
                        );
                    } else {
                        for a in &c[8..=10] {
                            cell(p, *a, "–", DIM, false);
                        }
                    }
                }
            }
            icon(p, pos2(c[11].right() - 4., y), 11., Icon::Next, DIM);
            if resp.clicked() {
                self.inspected = r.symbol.clone();
                self.open(Dialog::Detail, s);
            }
        }
        line(p, q, q.bottom() - 45.);
        left(
            p,
            q.left() + PAD,
            q.bottom() - 22.,
            if report.hedge.held {
                format!(
                    "Stückzahlen vom {} Uhr   ·   Delta bei 1 % Gleichlauf: ohne Hedge {}, mit Start-Hedge {}, neu gehedgt {}",
                    when(s.fixed),
                    cash(report.hedge.before, 0),
                    cash(report.hedge.after, 0),
                    cash(report.hedge.fresh_after, 0)
                )
            } else {
                format!(
                    "Stückzahlen vom {} Uhr   ·   Delta bei 1 % Gleichlauf: ohne Hedge {}, mit Hedge {}",
                    when(s.fixed),
                    cash(report.hedge.before, 0),
                    cash(report.hedge.after, 0)
                )
            },
            font(12.5),
            MUTED,
        );
        if let Some(n) = &report.hedge.note {
            let i = hit(ui, rect(q.left() + PAD, q.bottom() - 34., 700., 24.), "Hinweis Hedge");
            i.on_hover_text(n.as_str());
        }
        if button(
            ui,
            rect(q.right() - 179., q.bottom() - 38., 172., 31.),
            "Modell erklären",
            Icon::Info,
            Ghost,
        ) {
            self.open(Dialog::Model, s);
        }
    }

    pub(super) fn selection(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        let (a, b) = panels(region(ui, 324.), 0.60);
        self.chart(ui, a, &r.diag, true);
        let p = ui.painter();
        panel(p, b);
        heading(
            ui,
            b,
            "Indexabbildung",
            "100 Tagesrenditen für die Anpassung, 20 zur Kontrolle bei heutiger Aktienauswahl. Tracking Error ist die annualisierte Schwankung der Renditedifferenzen.",
        );
        if button(
            ui,
            rect(b.right() - PAD - 114., b.top() + 12., 114., 32.),
            "10 vs. 15",
            Icon::Layers,
            Quiet,
        ) {
            self.open(Dialog::Compare, s);
        }
        let count = s.snap.as_ref().map_or(0, |v| v.total.saturating_sub(1));
        let eligible = r.candidates.iter().filter(|c| c.reason.is_none()).count();
        let d = &r.diag;
        pairs(
            p,
            b,
            56.,
            36.5,
            &[
                ("Aktien im Scan", count.to_string(), TEXT),
                (
                    "Liquiditäts- und Modellfilter erfüllt",
                    eligible.to_string(),
                    MINT,
                ),
                ("SPX-Korrelation · 100T Anpassung", num(d.training, 3), TEXT),
                ("SPX-Korrelation · 20T Kontrolle", num(d.tracking, 3), TEXT),
                ("Tracking Error · 20T annualisiert", pct(d.error), TEXT),
                ("Kurs-Beta des Korbs", num(d.spot_beta, 3), TEXT),
                ("Abstand zum Zielgewicht", pct(r.book.distance), TEXT),
            ],
        );
        ui.add_space(GAP);
        let search = self.search.to_lowercase();
        let mut names: Vec<_> = r
            .candidates
            .iter()
            .filter_map(|x| {
                let inside = r.book.rows.iter().position(|u| u.symbol == x.symbol);
                let show = match self.filter {
                    0 => true,
                    1 => inside.is_some(),
                    2 => x.reason.is_none() && inside.is_none(),
                    _ => x.reason.is_some(),
                };
                let matches = search.is_empty()
                    || x.symbol.to_lowercase().contains(&search)
                    || x.sector.to_lowercase().contains(&search);
                (show && matches).then_some((x, inside))
            })
            .collect();
        let key = |i: Option<usize>, reason: &Option<String>| {
            if i.is_some() {
                0
            } else if reason.is_none() {
                1
            } else {
                2
            }
        };
        // Index-weight order within: basket, alternatives, filtered.
        names.sort_by(|(x, a), (y, b)| {
            key(*a, &x.reason)
                .cmp(&key(*b, &y.reason))
                .then_with(|| y.weight.total_cmp(&x.weight))
        });
        let h = 38.;
        let q = region(ui, 92. + names.len().max(1) as f32 * h + 43.);
        let p = ui.painter();
        panel(p, q);
        let end = heading(
            ui,
            q,
            "Kandidaten · Scan",
            "OI und Spreads stammen aus dem letzten vollständigen Scan. Jede manuelle Änderung berechnet den gesamten Korb neu und setzt die P&L-Referenz zurück.",
        );
        pill(
            p,
            end + 9.,
            q.top() + 28.,
            format!("{} / {}", names.len(), r.candidates.len()),
            BODY,
        );
        let filters = rect(q.right() - PAD - 366., q.top() + 12., 366., 32.);
        self.filter = segments(
            ui,
            filters,
            "Auswahl",
            &["Alle", "Im Korb", "Alternativen", "Gefiltert"],
            self.filter,
        );
        let search_box = rect(filters.left() - 240., filters.top(), 229., 32.);
        block(p, search_box, 7, BG, LINE);
        icon(
            p,
            pos2(search_box.left() + 17., search_box.center().y),
            15.,
            Icon::Search,
            DIM,
        );
        let sr = search_box
            .shrink2(vec2(6., 0.))
            .with_min_x(search_box.left() + 30.)
            .with_max_x(search_box.right() - 25.);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(sr)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let search_edit = child.add(
            TextEdit::singleline(&mut self.search)
                .font(font(13.5))
                .desired_width(sr.width())
                .frame(Frame::NONE)
                .id(Id::unique("Suchfeld"))
                .hint_text("Symbol oder Sektor"),
        );
        #[cfg(feature = "qa")]
        super::qa::register(&child, search_edit.rect, "Suche");
        if !self.search.is_empty() {
            let clear = center(search_box.right() - 15., search_box.center().y, 20., 23.);
            icon(ui.painter(), clear.center(), 13., Icon::Close, MUTED);
            if hit(ui, clear, "Suche löschen").clicked()
                || search_edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape))
            {
                self.search.clear();
            }
        }
        let p = ui.painter();
        let head = row(q, 56., 36.).shrink2(vec2(1., 0.));
        p.rect_filled(head, 0, INSET);
        let weights = [96., 153., 85., 89., 90., 80., 75., 224., 132.];
        let header = columns(head, &weights);
        for (i, t) in [
            "Aktie",
            "Sektor",
            "Strike",
            "Min. OI",
            "Spread",
            "Gewicht",
            "Straddle-Δ",
            "Auswahl",
            "Anpassung",
        ]
        .iter()
        .enumerate()
        {
            if i < 2 || i == 7 || i == 8 {
                left(
                    p,
                    header[i].left() + if i >= 7 { 17. } else { 0. },
                    head.center().y,
                    t,
                    med(12.5),
                    MUTED,
                );
            } else {
                cell(p, header[i], t, MUTED, true);
            }
        }
        if names.is_empty() {
            middle(
                p,
                row(q, 92., h),
                "Keine Treffer für diesen Filter",
                font(14.),
                MUTED,
            );
        }
        for (i, (x, inside)) in names.into_iter().enumerate() {
            let b = row(q, 92. + i as f32 * h, h).shrink2(vec2(1., 0.));
            if !ui.is_rect_visible(b) {
                continue;
            }
            let y = b.center().y;
            let c = columns(b, &weights);
            line(p, b, b.top());
            let name = &x.symbol;
            if let Some(stock) = inside {
                dot(p, c[0].left() + 4., y, STOCK[stock - 1]);
                if hit(ui, c[0], &format!("Kandidat {name}")).clicked() {
                    self.inspected = name.clone();
                    self.open(Dialog::Detail, s);
                }
            }
            left(p, c[0].left() + 16., y, name, bold(13.), TEXT);
            fit_left(p, c[1], &x.sector, font(13.), BODY);
            cell(p, c[2], strike(x.strike), BODY, false);
            cell(
                p,
                c[3],
                num(x.oi as f64, 0),
                if x.oi < s.plan.required_oi(&x.symbol) {
                    AMBER
                } else {
                    BODY
                },
                false,
            );
            cell(
                p,
                c[4],
                pct(x.spread),
                if 100. * x.spread > s.plan.max_spread {
                    AMBER
                } else {
                    BODY
                },
                false,
            );
            cell(p, c[5], percent(x.weight, 2), BODY, false);
            cell(
                p,
                c[6],
                signed(x.delta, 3),
                if x.delta.abs() > dispersion::admission::MAX_STRADDLE_DELTA {
                    AMBER
                } else {
                    BODY
                },
                false,
            );
            if inside.is_some() {
                pill(p, c[7].left() + 17., y, "Im Korb", MINT);
            } else {
                fit_left(
                    p,
                    c[7].with_min_x(c[7].left() + 17.),
                    x.reason.as_deref().unwrap_or("Alternative"),
                    font(13.),
                    MUTED,
                );
            }
            let off = s.plan.excluded.contains(name);
            if button_id(
                ui,
                c[8].shrink2(vec2(0., 2.)),
                &format!("Auswahl {name}"),
                if off { "Zulassen" } else { "Ausschließen" },
                Icon::None,
                if s.progress.is_some() { Off } else { Ghost },
            ) {
                let mut plan = s.plan.clone();
                if off {
                    plan.excluded.retain(|v| v != name);
                } else {
                    plan.excluded.push(name.to_string());
                }
                self.perform(self.engine.apply(plan), false);
            }
        }
        line(p, q, q.bottom() - 43.);
        left(
            p,
            q.left() + PAD,
            q.bottom() - 21.,
            "Werte beim Scan   ·   Gewicht im SPY   ·   Der Korb nimmt die größten Werte, die alle Filter bestehen   ·   Änderungen berechnen den Korb neu.",
            font(12.5),
            MUTED,
        );
    }
}
