use super::portfolio::{cell, columns};
use super::*;
use dispersion::pnl::{Change, Values};

fn ink(x: f64) -> Ink {
    if x.abs() < 0.005 { BODY } else { tonality(x) }
}

fn metrics(ui: &mut Ui, s: &State, change: &Change) {
    let v = change.total;
    let a = region(ui, 108.);
    let p = ui.painter();
    let w = (a.width() - 3. * GAP) / 4.;
    let b = &s.basis.as_ref().unwrap().book;
    let c = b.rows[0].premium;
    let items = if s.has_mark() {
        [
            ("P&L zum Mittelkurs", v.mid, "Call und Put", ink(v.mid)),
            (
                "Nach Spreads",
                v.bid_ask(),
                "Ein- und Ausstieg",
                ink(v.bid_ask()),
            ),
            ("IB-Modellpreis", v.model, "Preisänderung", ink(v.model)),
            (
                "Ohne Anfangsdelta",
                v.static_delta(),
                "Mittelkurs · statisch",
                ink(v.static_delta()),
            ),
        ]
    } else {
        [
            ("SPXW", c, "Wert am Mittelkurs", BLUE),
            ("Einzelwerte", b.premium - c, "Wert am Mittelkurs", LILAC),
            (
                "Netto-Optionswert",
                b.premium,
                "Zum Referenzzeitpunkt",
                TEXT,
            ),
            (
                "Spread hin und zurück",
                v.entry + v.exit,
                "Bei gleichen Kursen",
                AMBER,
            ),
        ]
    };
    for (i, (k, value, detail, color)) in items.into_iter().enumerate() {
        let q = rect(a.left() + (w + GAP) * i as f32, a.top(), w, a.height());
        panel(p, q);
        let x = q.left() + 16.;
        left(p, x, q.top() + 23., k, med(13.5), MUTED);
        let t = if !s.has_mark() && i == 3 {
            amount(value)
        } else {
            cash(value, 2)
        };
        fit_left(
            p,
            rect(x, q.top() + 33., w - 32., 40.),
            &t,
            bold(if w > 267. { 26. } else { 22. }),
            color,
        );
        left(p, x, q.top() + 85., detail, font(13.), MUTED);
    }
    ui.add_space(GAP);
}

fn start(ui: &mut Ui, s: &State, ch: &Change) {
    let (a, b) = panels(region(ui, 286.), 0.46);
    let p = ui.painter();
    panel(p, a);
    panel(p, b);
    heading(
        ui,
        a,
        "Referenzkurse",
        "Eine neue Modellberechnung legt die Referenzkurse und die Stückzahlen neu fest.",
    );
    let book = &s.basis.as_ref().unwrap().book;
    pairs(
        p,
        a,
        51.,
        33.,
        &[
            ("Mengen festgelegt", when(s.fixed), BODY),
            (
                "Kursquelle",
                if s.reference_frozen() {
                    "IB · Frozen"
                } else {
                    "IB · Sitzungsdaten"
                }
                .into(),
                BODY,
            ),
            (
                "Kontrakte",
                book.rows
                    .iter()
                    .map(|r| 2 * i64::from(r.qty.abs()))
                    .sum::<i64>()
                    .to_string(),
                BODY,
            ),
            ("Spread beim Einstieg", amount(ch.total.entry), AMBER),
        ],
    );
    let text = if s.offline {
        "Die Aufnahme enthält einen Bewertungsstand. Für P&L ist ein zweites Kurspaket derselben Positionen erforderlich."
    } else {
        "Für die P&L fehlt ein zweiter Kursstand. „Kurse laden“ bewertet dieselben Kontrakte mit unveränderten Stückzahlen."
    };
    wrap(
        p,
        pos2(a.left() + PAD, a.top() + 204.),
        a.width() - 2. * PAD,
        text,
        font(14.),
        BODY,
    );
    heading(
        ui,
        b,
        "Größte Spreadkosten",
        "Kosten für die Eröffnung zum Geld- oder Briefkurs gegenüber dem Mittelkurs. Beide Optionsseiten sind berücksichtigt.",
    );
    right(
        p,
        b.right() - PAD,
        b.top() + 28.,
        "Einstieg",
        med(13.),
        MUTED,
    );
    let mut sorted: Vec<_> = ch
        .lines
        .iter()
        .map(|l| (l.symbol.as_str(), l.values.entry))
        .collect();
    sorted.sort_by(|x, y| y.1.total_cmp(&x.1));
    let max = sorted[0].1.max(0.01);
    let more = sorted.split_off(5);
    sorted.push(("Übrige", more.iter().map(|(_, x)| *x).sum::<f64>()));
    let peak = max.max(sorted.last().unwrap().1);
    for (i, (name, v)) in sorted.into_iter().enumerate() {
        let y = b.top() + 70. + i as f32 * 36.;
        left(p, b.left() + PAD, y, name, med(13.5), BODY);
        let t = rect(b.left() + 95., y - 4., b.width() - 225., 8.);
        p.rect_filled(t, 4, LINE);
        let fill = if i == 5 {
            DIM
        } else if name == "SPXW" {
            BLUE
        } else {
            LILAC
        };
        p.rect_filled(
            t.with_max_x(t.left() + t.width() * (v / peak) as f32),
            4,
            fill,
        );
        right(p, b.right() - PAD, y, amount(v), med(13.5), TEXT);
    }
}

fn bridge(ui: &mut Ui, s: &State, ch: &Change) {
    let (a, b) = panels(region(ui, 317.), 0.45);
    let p = ui.painter();
    panel(p, a);
    panel(p, b);
    let v = ch.total;
    heading(
        ui,
        a,
        "Vom Mittelkurs zum Ausstieg",
        "Hypothetische Eröffnung am Ask bei Long und Bid bei Short. Für die Schließung gilt die jeweils andere Seite.",
    );
    let spx = ch.lines[0].values.mid;
    pairs(
        p,
        a,
        51.,
        34.,
        &[
            ("SPXW", cash(spx, 2), ink(spx)),
            ("Einzelwerte", cash(ch.stocks.mid, 2), ink(ch.stocks.mid)),
            ("Einstieg zum Bid/Ask", cash(-v.entry, 2), AMBER),
            ("Ausstieg zum Bid/Ask", cash(-v.exit, 2), AMBER),
            ("Nach Spreads", cash(v.bid_ask(), 2), ink(v.bid_ask())),
        ],
    );
    for (i, (k, time)) in [("Referenz", s.fixed), ("Bewertung", s.quote_time())]
        .into_iter()
        .enumerate()
    {
        let y = a.top() + 250. + i as f32 * 28.;
        left(p, a.left() + PAD, y, k, font(13.), MUTED);
        right(p, a.right() - PAD, y, when(time), med(13.), BODY);
    }
    heading(
        ui,
        b,
        "Beiträge zum Mittelkurs",
        "Aufteilung anhand der IB-Greeks bei Festlegung. Der verbleibende Modellrest gleicht Nichtlinearitäten und weitere Preiseinflüsse aus.",
    );
    right(
        p,
        b.right() - PAD,
        b.top() + 28.,
        format!("SPX-IV  {} Pkt.", signed(ch.index_iv_points, 2)),
        med(13.),
        MUTED,
    );
    let data = [
        ("Delta", Some(v.delta)),
        ("Gamma", Some(v.gamma)),
        ("IV · SPX-Faktor", Some(v.common)),
        ("IV · relativ", Some(v.relative())),
        ("Theta", v.theta),
        ("Modellrest", Some(v.unexplained())),
        ("Mitte vs. IB-Modell", Some(v.difference())),
    ];
    let max = data
        .iter()
        .filter_map(|x| x.1)
        .map(f64::abs)
        .fold(0.01, f64::max);
    let span = (b.width() - 300.) * 0.5;
    let axis = b.left() + 162. + span;
    for (i, (label, value)) in data.into_iter().enumerate() {
        let y = b.top() + 68. + i as f32 * 35.;
        left(p, b.left() + PAD, y, label, font(13.5), BODY);
        let track = center(axis, y, 2. * span, 6.);
        p.rect_filled(track, 3, INSET);
        if let Some(value) = value {
            let w = (value / max) as f32 * span;
            if value.abs() >= 0.005 {
                p.rect_filled(
                    rect(axis + w.min(0.), y - 3., w.abs().max(1.), 6.),
                    3,
                    ink(value),
                );
            }
            right(p, b.right() - PAD, y, cash(value, 2), med(13.5), ink(value));
        } else {
            right(p, b.right() - PAD, y, "offen", med(13.), MUTED);
        }
        p.vline(axis, (y - 6.)..=(y + 6.), Stroke::new(1., DIM));
    }
}

fn details(v: Values) -> [Option<f64>; 8] {
    [
        Some(v.delta),
        Some(v.gamma),
        Some(v.common),
        Some(v.relative()),
        v.theta,
        Some(v.unexplained()),
        Some(v.difference()),
        Some(v.mid),
    ]
}

impl Dashboard {
    pub(super) fn performance(&mut self, ui: &mut Ui, s: &State) {
        let change = match s.performance() {
            Ok(v) => v,
            Err(e) => {
                banner(ui, &format!("P&L nicht verfügbar. {e:#}"), AMBER, "");
                return;
            }
        };
        metrics(ui, s, &change);
        if s.has_mark() {
            bridge(ui, s, &change)
        } else {
            start(ui, s, &change)
        }
        ui.add_space(GAP);
        let a = region(ui, 101. + change.lines.len() as f32 * 36.);
        let p = ui.painter();
        panel(p, a);
        heading(
            ui,
            a,
            "Positionen",
            "Die beiden Kursspalten zeigen Call und Put zusammen je Straddle vor dem Multiplikator. Alle Beiträge verstehen sich in USD mit Vorzeichen und Stückzahl.",
        );
        if s.has_mark() {
            self.attribution = segments(
                ui,
                rect(a.right() - PAD - 351., a.top() + 11., 235., 34.),
                "Beiträge",
                &["Preise", "IB-Greeks"],
                self.attribution,
            );
        }
        if button(
            ui,
            rect(a.right() - PAD - 102., a.top() + 11., 102., 34.),
            "P&L-CSV",
            Icon::Download,
            Quiet,
        ) {
            self.export(s);
        }
        let greeks = s.has_mark() && self.attribution == 1;
        let names = if greeks {
            [
                "Delta",
                "Gamma",
                "IV · Faktor",
                "IV · relativ",
                "Theta",
                "Modellrest",
                "Abstand",
                "Mitte",
            ]
        } else if s.has_mark() {
            [
                "Basis",
                "Aktuell",
                "Mitte",
                "IB-Modell",
                "Deltafrei",
                "Einstieg",
                "Ausstieg",
                "N. Spreads",
            ]
        } else {
            [
                "Basis",
                "Wert",
                "IB-Modell",
                "Delta +1 %",
                "Gamma +1 %",
                "Vega",
                "Einstieg",
                "Hin + zurück",
            ]
        };
        let widths = [87., 57., 92., 98., 110., 110., 111., 100., 99., 114.];
        let h = row(a, 57., 36.);
        p.rect_filled(h.shrink2(vec2(1., 0.)), 0, INSET);
        let cols = columns(h, &widths);
        left(p, cols[0].left(), h.center().y, "Serie", med(12.5), MUTED);
        cell(p, cols[1], "Menge", MUTED, true);
        for (c, n) in cols[2..].iter().zip(names) {
            cell(p, *c, n, MUTED, true);
        }
        let book = &s.basis.as_ref().unwrap().book;
        for (i, l) in change.lines.iter().enumerate() {
            let q = row(a, 93. + i as f32 * 36., 36.);
            if !ui.is_rect_visible(q) {
                continue;
            }
            let ctl = hit(ui, q, &format!("P&L {}", l.symbol));
            if ctl.hovered() {
                p.rect_filled(q.shrink2(vec2(1., 0.)), 0, INSET);
            }
            if i > 0 {
                line(p, q, q.top());
            }
            let cells = columns(q, &widths);
            let original = &book.rows[i];
            let y = q.center().y;
            let col = if i == 0 { BLUE } else { LILAC };
            dot(p, cells[0].left() + 4., y, col);
            left(p, cells[0].left() + 16., y, &l.symbol, bold(13.5), TEXT);
            cell(p, cells[1], signed(l.qty.into(), 0), BODY, false);
            let v = l.values;
            let values = if greeks {
                details(v)
            } else if s.has_mark() {
                [
                    l.base,
                    l.mark,
                    v.mid,
                    v.model,
                    v.static_delta(),
                    -v.entry,
                    -v.exit,
                    v.bid_ask(),
                ]
                .map(Some)
            } else {
                let model = l.qty as f64
                    * dispersion::market::MULT
                    * (original.call.model + original.put.model);
                [
                    l.base,
                    original.premium,
                    model,
                    original.delta1,
                    original.gamma1,
                    original.raw,
                    -v.entry,
                    -v.entry - v.exit,
                ]
                .map(Some)
            };
            for (j, (c, value)) in cells[2..].iter().zip(values).enumerate() {
                if let Some(x) = value {
                    let unit_price = !greeks && (j == 0 || s.has_mark() && j == 1);
                    let color = if unit_price || !s.has_mark() {
                        BODY
                    } else {
                        ink(x)
                    };
                    let t = if unit_price { num(x, 3) } else { cash(x, 2) };
                    cell(p, *c, t, color, false);
                } else {
                    cell(p, *c, "–", DIM, false);
                }
            }
            if ctl
                .on_hover_text(format!(
                    "{}  ·  Call {}  ·  Put {}\nKontraktdetails öffnen",
                    l.symbol, l.call, l.put
                ))
                .clicked()
            {
                self.inspected = original.symbol.clone();
                self.open(Dialog::Detail, s);
            }
        }
        ui.add_space(GAP);
        let note = region(
            ui,
            if ui.available_width() < 1100. {
                152.
            } else {
                130.
            },
        );
        let p = ui.painter();
        panel(p, note);
        heading(ui, note, "Rechenannahmen", "");
        let theta = if change.total.theta.is_some() {
            "Theta ist eine lineare Näherung über die Abrufzeiten der einzelnen Legs."
        } else {
            "Bei Frozen oder fehlendem Vergleich bleibt Theta im Modellrest."
        };
        wrap(
            p,
            pos2(note.left() + PAD, note.top() + 51.),
            note.width() - 2. * PAD,
            format!(
                "Die Rechnung verwendet feste Modellmengen. Der statische Delta-Ausgleich zieht den Beitrag des Anfangsdeltas ab. Spreads gelten für volle Ausführung am Bid oder Ask. Provisionen, Markttiefe, Finanzierung und Hedge-Kosten sind offen. {theta} Eine neue Korbberechnung setzt die Referenz zurück."
            ),
            font(13.5),
            MUTED,
        );
    }
}
