use super::*;
fn header(p: &Painter, r: Rect, names: &[&str], xs: &[f32]) {
    p.rect_filled(r.shrink2(vec2(1., 0.)), 0, INSET);
    line(p, r, r.top());
    let left_x = r.left() + PAD;
    left(p, left_x, r.center().y, names[0], med(13.), MUTED);
    for (name, t) in names[1..].iter().zip(xs) {
        right(
            p,
            left_x + (r.width() - 2. * PAD) * t,
            r.center().y,
            name,
            med(12.5),
            MUTED,
        );
    }
}
impl Dashboard {
    pub(super) fn risk(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        let b = &r.book;
        let (a, c) = panels(region(ui, 310.), 0.5);
        let p = ui.painter();
        panel(p, a);
        panel(p, c);
        heading(
            ui,
            a,
            "Vega-Balance",
            "Mengen gleichen das Roh-Vega aus IB aus: Summe der Aktien-Straddles gegen den SPXW-Short. Der Faktor-Rest gewichtet jedes Aktien-Vega mit seinem IV-Beta zum SPX, geschätzt auf Tagen ohne bekannte IB-Datenfehler; das Band stammt aus einem Block-Bootstrap (5 Tage, 1.000 Ziehungen). Er ist Diagnose und ändert keine Mengen.",
        );
        let pass = b.pct.abs() <= s.plan.tolerance;
        let text = if pass { "Im Zielband" } else { "Ziel verfehlt" };
        let badge = width(p, text, bold(11.5)) + 16.;
        pill(
            p,
            a.right() - PAD - badge,
            a.top() + 28.,
            text,
            if pass { MINT } else { RED },
        );
        let y = a.top() + 62.;
        left(
            p,
            a.left() + PAD,
            y,
            format!("Aktien   {}", cash(b.single, 2)),
            bold(13.5),
            tonality(b.single),
        );
        right(
            p,
            a.right() - PAD,
            y,
            format!("SPXW   {}", cash(b.index, 2)),
            bold(13.5),
            tonality(b.index),
        );
        let bar = rect(a.left() + PAD, y + 17., a.width() - PAD * 2., 8.);
        let mid =
            bar.left() + bar.width() * (b.single.abs() / (b.index.abs() + b.single.abs())) as f32;
        p.rect_filled(bar.with_max_x(mid - 1.5), 4, tonality(b.single));
        p.rect_filled(bar.with_min_x(mid + 1.5), 4, tonality(b.index));
        pairs(
            p,
            a,
            102.,
            38.5,
            &[
                (
                    "Rest je SPX-IV-Punkt",
                    cash(b.residual, 2),
                    if pass { TEXT } else { RED },
                ),
                ("Roh-Vega · alle IV +1 Punkt", cash(b.raw, 2), TEXT),
                (
                    "Faktor-Rest · IV-Betas, bereinigt",
                    r.factor.as_ref().map_or("–".into(), |f| {
                        format!("{}  ·  {} %", cash(f.residual, 0), signed(f.pct(f.residual), 1))
                    }),
                    TEXT,
                ),
                (
                    "90-%-Band · Block-Bootstrap",
                    r.factor.as_ref().and_then(|f| f.band).map_or("–".into(), |(lo, hi)| {
                        format!("{} bis {}", cash(lo, 0), cash(hi, 0))
                    }),
                    TEXT,
                ),
                (
                    "Faktor-Rest · ohne Bereinigung",
                    r.factor.as_ref().map_or("–".into(), |f| {
                        format!("{}  ·  {} %", cash(f.residual_all, 0), signed(f.pct(f.residual_all), 1))
                    }),
                    MUTED,
                ),
            ],
        );
        heading(
            ui,
            c,
            "Kapital und Kosten",
            "Prämie zum Mittelkurs und hypothetischer Einstieg zu Geld/Brief. Positive Werte sind hier ein Kapitalbedarf, negative Werte eine Einnahme. Spreads ohne Provisionen und Slippage.",
        );
        pairs(
            p,
            c,
            49.,
            35.,
            &[
                ("Nettoprämie · Mid", usd(b.premium), TEXT),
                (
                    "Einstieg zum Geld-/Briefkurs",
                    usd(b.premium + b.crossing),
                    TEXT,
                ),
                ("Spreads · Hin- und Rückweg", usd(2. * b.crossing), TEXT),
                ("Delta · alle Kurse +1 %", cash(b.delta1, 0), TEXT),
                ("Gamma · Bewegung 1 %", cash(b.gamma1, 0), TEXT),
                ("Theta / Tag", cash(b.theta, 0), TEXT),
                (
                    "Implizite Korrelation · Top 50, 0,5-Delta",
                    r.correlation
                        .as_ref()
                        .and_then(|c| c.implied)
                        .map_or("–".into(), pct),
                    TEXT,
                ),
            ],
        );
        ui.add_space(GAP);
        if !r.notes.is_empty() && banner(ui, &r.notes.join("   ·   "), AMBER, "Details") {
            self.open(Dialog::Checks, s);
        }
        self.matrix(ui, s, r);
        ui.add_space(GAP);
        self.methods(ui, r);
        ui.add_space(GAP);
        self.stress(ui, r);
    }
    fn delta_switch(&mut self, ui: &Ui, r: Rect, id: &str) {
        self.hedged = segments(
            ui,
            rect(r.right() - PAD - 230., r.top() + 12., 230., 32.),
            id,
            &["Ohne Hedge", "Mit Hedge"],
            usize::from(self.hedged),
        ) == 1;
    }
    fn matrix(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        let risk = &r.risk;
        let Some(grid) = risk.grids.get(self.mode.min(risk.grids.len().saturating_sub(1))) else {
            return;
        };
        let h = 38.;
        let q = region(ui, 92. + grid.rows.len() as f32 * h + 45.);
        let p = ui.painter();
        panel(p, q);
        heading(
            ui,
            q,
            "Spot- und Volatilitätsschocks",
            "Neubewertung je Leg mit Black-76 auf dem Forward. Ausgangs-IV ist die IB-Modell-IV jedes Kontrakts; der Smile aus dem Scan liefert die Form. Alle Kurse bewegen sich gleich. Zeilen: additive IV-Punkte für alle Legs, darunter proportionale Verschiebung. Mit Hedge: gerundete Hedge-Mengen aus dem Buch, statisch. Ein Feld der Punktzeilen öffnet im Modus Sticky Strike die IB-Neubewertung.",
        );
        let modes: Vec<&str> = risk.grids.iter().map(|g| g.mode.label()).collect();
        self.mode = segments(
            ui,
            rect(q.right() - PAD - 230. - 12. - 420., q.top() + 12., 420., 32.),
            "Smile-Modus",
            &modes,
            self.mode.min(modes.len() - 1),
        );
        self.delta_switch(ui, q, "Raster");
        let head = row(q, 56., 36.).shrink2(vec2(1., 0.));
        p.rect_filled(head, 0, INSET);
        let w = (head.width() - 119.) / risk.spots.len() as f32;
        let x = head.left() + 119.;
        left(
            p,
            head.left() + PAD,
            head.center().y,
            "ΔIV / Spot",
            med(13.),
            MUTED,
        );
        for (i, &spot) in risk.spots.iter().enumerate() {
            middle(
                p,
                rect(x + i as f32 * w, head.top(), w, head.height()),
                format!("{} %", signed(spot, 0)),
                med(13.),
                MUTED,
            );
        }
        let lines: Vec<&Vec<f64>> = grid
            .rows
            .iter()
            .map(|r| if self.hedged { &r.hedged } else { &r.options })
            .collect();
        let peak = lines.iter().copied().flatten().map(|n| n.abs()).fold(1., f64::max);
        let strike_mode = grid.mode == dispersion::scenario::Mode::Strike;
        let label = |i: usize| {
            use dispersion::scenario::{PROPS, VOLS};
            if i < VOLS.len() {
                format!("{} Pkt.", signed(VOLS[i], 0))
            } else {
                format!("{} % prop.", signed(PROPS[i - VOLS.len()], 0))
            }
        };
        for (i, line) in lines.iter().enumerate() {
            let y = head.bottom() + i as f32 * h;
            p.rect_filled(rect(head.left(), y, 116., h - 1.), 0, INSET);
            left(
                p,
                head.left() + PAD,
                y + h * 0.5,
                label(i),
                med(13.),
                MUTED,
            );
            let additive = i < dispersion::scenario::VOLS.len();
            for (j, &z) in line.iter().enumerate() {
                let cell = rect(x + w * j as f32, y, w, h).shrink(1.6);
                let bg = mix(
                    PANEL,
                    if z > 0. { rgb(0x1d7a69) } else { rgb(0x914657) },
                    (z.abs() / peak).sqrt() as f32 * 0.88,
                );
                let resp = hit(ui, cell, &format!("Schock {i}-{j}"));
                block(p, cell, 4, bg, if resp.hovered() { BODY } else { bg });
                middle(p, cell, num(z, 0), med(13.5), TEXT);
                let mut hover = format!(
                    "Spot {} %  ·  {}\n{}  ·  {}",
                    signed(risk.spots[j], 0),
                    label(i),
                    grid.mode.label(),
                    cash(z, 2)
                );
                if additive && strike_mode {
                    hover.push_str("\nIB-Neubewertung öffnen");
                }
                if resp.on_hover_text(hover).clicked() && additive && strike_mode {
                    self.shock = Shock {
                        spot: risk.spots[j],
                        vol: dispersion::scenario::VOLS[i],
                    };
                    self.open(Dialog::Shock, s);
                }
            }
        }
        let info = if self.hedged {
            "mit gerundetem Hedge aus dem Buch"
        } else {
            "ohne Hedge"
        };
        let flat = if risk.flat.is_empty() {
            String::new()
        } else {
            format!("   ·   Ohne Smile (flach): {}", risk.flat.join(", "))
        };
        fit_left(
            p,
            rect(q.left() + PAD, q.bottom() - 44., q.width() - PAD * 2., 44.),
            &format!("Modell-P&L in USD   ·   {info}   ·   Vor Kosten{flat}"),
            font(12.5),
            MUTED,
        );
    }
    fn methods(&mut self, ui: &mut Ui, r: &Report) {
        let risk = &r.risk;
        let (a, b) = panels(region(ui, 91. + 6. * 38. + 46.), 0.56);
        let p = ui.painter();
        panel(p, a);
        heading(
            ui,
            a,
            "Vega nach Strike-Bereichen",
            "Vega in USD je Vola-Punkt nach Moneyness K/S, vor und nach einer gleichen Bewegung aller Kurse (Sticky Strike). Ein Verfall im Buch. Index und Aktien getrennt; die Summe je Spalte ist das Netto-Vega.",
        );
        let labels = ["< 90 %", "90–97,5 %", "97,5–102,5 %", "102,5–110 %", "> 110 %"];
        let xs: Vec<f32> = (0..dispersion::scenario::BUCKET_SPOTS.len())
            .map(|i| 0.28 + 0.72 * (i + 1) as f32 / dispersion::scenario::BUCKET_SPOTS.len() as f32)
            .collect();
        let heads: Vec<String> = std::iter::once("K/S · Index | Aktien".to_string())
            .chain(dispersion::scenario::BUCKET_SPOTS.iter().map(|v| format!("Spot {} %", signed(*v, 0))))
            .collect();
        header(p, row(a, 56., 35.), &heads.iter().map(String::as_str).collect::<Vec<_>>(), &xs);
        for (i, label) in labels.iter().enumerate() {
            let d = row(a, 91. + 38. * i as f32, 38.);
            line(p, a, d.top());
            left(p, a.left() + PAD, d.center().y, *label, med(13.), BODY);
            for (j, col) in risk.buckets.iter().enumerate() {
                let (ix, st) = col[i];
                let text = if ix.abs() < 0.5 && st.abs() < 0.5 {
                    "–".to_string()
                } else {
                    format!("{} | {}", num(ix, 0), num(st, 0))
                };
                right(
                    p,
                    a.left() + PAD + xs[j] * (a.width() - 2. * PAD),
                    d.center().y,
                    text,
                    font(12.5),
                    BODY,
                );
            }
        }
        let d = row(a, 91. + 38. * 5., 38.);
        line(p, a, d.top());
        left(p, a.left() + PAD, d.center().y, "Netto", med(13.), TEXT);
        for (j, col) in risk.buckets.iter().enumerate() {
            let net: f64 = col.iter().map(|(x, y)| x + y).sum();
            right(
                p,
                a.left() + PAD + xs[j] * (a.width() - 2. * PAD),
                d.center().y,
                cash(net, 0),
                med(13.),
                tonality(net),
            );
        }

        panel(p, b);
        heading(
            ui,
            b,
            "Vanna und Volga",
            "Aus Black-76 mit der IB-Modell-IV je Leg. Vega in USD je Vola-Punkt; Vanna: Vega-Änderung je 1 % Kursanstieg; Volga: Vega-Änderung je Vola-Punkt. Bei Straddles am Geld sind beide klein, weil Vega dort sein Maximum hat; größere Kursbewegungen zeigen die Strike-Bereiche und das Raster.",
        );
        let xs = [0.48, 0.74, 1.];
        header(p, row(b, 56., 35.), &["Basiswert", "Vega", "Vanna", "Volga"], &xs);
        let mut items: Vec<&dispersion::scenario::Second> = risk.second.iter().collect();
        items.sort_by(|x, y| y.vega.abs().total_cmp(&x.vega.abs()));
        let shown: Vec<&dispersion::scenario::Second> = items
            .into_iter()
            .take(4)
            .chain(std::iter::once(&risk.total))
            .collect();
        for (i, v) in shown.iter().enumerate() {
            let d = row(b, 91. + 38. * i as f32, 38.);
            line(p, b, d.top());
            let total = i == shown.len() - 1;
            left(
                p,
                b.left() + PAD,
                d.center().y,
                &v.symbol,
                if total { med(13.) } else { font(13.) },
                if total { TEXT } else { BODY },
            );
            for (j, z) in [v.vega, v.vanna, v.volga].into_iter().enumerate() {
                right(
                    p,
                    b.left() + PAD + xs[j] * (b.width() - 2. * PAD),
                    d.center().y,
                    cash(z, if j == 0 { 0 } else { 1 }),
                    if total { med(13.) } else { font(13.) },
                    if total { tonality(z) } else { BODY },
                );
            }
        }
        let rest = risk.second.len().saturating_sub(4);
        fit_left(
            p,
            rect(b.left() + PAD, b.bottom() - 46., b.width() - 2. * PAD, 46.),
            &format!("Die vier größten Positionen nach |Vega|, weitere {rest} in der Summe."),
            font(12.5),
            MUTED,
        );
    }
    fn stress(&mut self, ui: &mut Ui, r: &Report) {
        let q = region(ui, 91. + r.risk.scenarios.len() as f32 * 38. + 59.);
        let p = ui.painter();
        panel(p, q);
        heading(
            ui,
            q,
            "Stresstests",
            "Neubewertung je Leg (Black-76 auf dem Forward) für unveränderte Kontrakte ohne dynamische Anpassung. Mit Hedge: gerundete Hedge-Mengen aus dem Buch. „Nach Spreads“ zieht Ein- und Ausstieg zum halben Spread ab.",
        );
        self.delta_switch(ui, q, "Stresstest");
        let xs = [0.47, 0.64, 0.81, 1.];
        header(
            p,
            row(q, 56., 35.),
            &["Szenario", "SPXW", "Aktien", "Gesamt", "Nach Spreads"],
            &xs,
        );
        for (i, v) in r.risk.scenarios.iter().enumerate() {
            let d = row(q, 91. + 38. * i as f32, 38.);
            if !ui.is_rect_visible(d) {
                continue;
            }
            line(p, q, d.top());
            let (a, b) = if self.hedged {
                (v.parts.index_hedge, v.parts.stocks_hedge)
            } else {
                (0., 0.)
            };
            fit_left(
                p,
                rect(q.left() + PAD, d.top(), d.width() * 0.32, d.height()),
                &v.name,
                font(13.5),
                BODY,
            );
            for (x, z) in xs.into_iter().zip([
                v.parts.index + a,
                v.parts.stocks + b,
                v.parts.options() + a + b,
                v.after_cost + a + b,
            ]) {
                right(
                    p,
                    q.left() + PAD + (q.width() - 2. * PAD) * x,
                    d.center().y,
                    cash(z, 2),
                    font(13.5),
                    tonality(z),
                );
            }
        }
        line(p, q, q.bottom() - 59.);
        wrap(
            p,
            pos2(q.left() + PAD, q.bottom() - 44.),
            q.width() - PAD * 2.,
            "Europäische Bewertung, Aktienoptionen auf dem Parity-Forward genähert; ohne Kosten des Hedges. Der Short-Call auf den SPX verliert bei Kursanstieg unbegrenzt. Sprünge, Liquiditätsengpässe und vorzeitige Ausübung können zu größeren Verlusten führen.",
            font(12.5),
            MUTED,
        );
    }
}
