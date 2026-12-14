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
            rect(r.right() - PAD - 257., r.top() + 12., 257., 32.),
            id,
            &["Ohne Hedge", "Start-Delta neutral"],
            usize::from(self.hedged),
        ) == 1;
    }
    fn matrix(&mut self, ui: &mut Ui, s: &State, r: &Report) {
        let risk = &r.risk;
        let h = 38.;
        let q = region(ui, 92. + risk.vols.len() as f32 * h + 45.);
        let p = ui.painter();
        panel(p, q);
        heading(
            ui,
            q,
            "Spot- und Volatilitätsschocks",
            "Lokale europäische Näherung aus IB-Daten. Alle Kurse bewegen sich gleich. Volatilitäten folgen dem regulären IV-Beta. Klicke ein Feld für die separate IB-Neubewertung.",
        );
        if button(
            ui,
            rect(q.right() - PAD - 392., q.top() + 12., 125., 32.),
            "Delta prüfen",
            Icon::Info,
            Quiet,
        ) {
            self.open(Dialog::Delta, s);
        }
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
        let grid = if self.hedged {
            &risk.hedged
        } else {
            &risk.grid
        };
        let peak = grid.iter().flatten().map(|n| n.abs()).fold(1., f64::max);
        for (i, (v, line)) in risk.vols.iter().zip(grid).enumerate() {
            let y = head.bottom() + i as f32 * h;
            p.rect_filled(rect(head.left(), y, 116., h - 1.), 0, INSET);
            left(
                p,
                head.left() + PAD,
                y + h * 0.5,
                format!("{} Pkt.", signed(*v, 0)),
                med(13.),
                MUTED,
            );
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
                let hover = format!(
                    "Spot {} %  ·  SPX-IV {} Pkt.\n{} vor Spreads\nIB-Neubewertung öffnen",
                    signed(risk.spots[j], 0),
                    signed(*v, 0),
                    cash(z, 2)
                );
                if resp.on_hover_text(hover).clicked() {
                    self.shock = Shock {
                        spot: risk.spots[j],
                        vol: *v,
                    };
                    self.open(Dialog::Shock, s);
                }
            }
        }
        let info = if self.hedged {
            "Start-Delta je Basiswert ausgeglichen"
        } else {
            "Ohne Delta-Hedge"
        };
        fit_left(
            p,
            rect(q.left() + PAD, q.bottom() - 44., q.width() - PAD * 2., 44.),
            &format!(
                "Modell-P&L in USD   ·   {info}   ·   Vor Kosten   ·   Ein Feld öffnet die IB-Neubewertung."
            ),
            font(12.5),
            MUTED,
        );
    }
    fn methods(&mut self, ui: &mut Ui, r: &Report) {
        let Some(m) = &r.diag.comparison else {
            banner(
                ui,
                "Nicht ausreichend Daten für eine getrennte Gegenprobe.",
                AMBER,
                "",
            );
            return;
        };
        let q = region(ui, 251.);
        let p = ui.painter();
        panel(p, q);
        heading(
            ui,
            q,
            "Vega-Hedges im Vergleich",
            "Schätzung anhand der ersten 100 Tagesänderungen, danach 20 Tage Kontrollfenster. Vergleich der idealisierten kontinuierlichen Regeln mit heutiger Titelauswahl und gleichen Zielgewichten.",
        );
        right(
            p,
            q.right() - PAD - 205.,
            q.top() + 28.,
            format!("{} – {}", short(m.from), date(m.to)),
            med(13.),
            BODY,
        );
        let xs = [0.54, 0.77, 1.];
        header(
            p,
            row(q, 56., 35.),
            &[
                "Kontrollfenster · 20T",
                "Rest je SPX-IV-Punkt",
                "RMS / Tag",
                "Schwächster Tag",
            ],
            &xs,
        );
        for (i, (label, a)) in [
            ("Faktor-Vega", &m.factor),
            ("IV-gewichtetes Vega", &m.relative),
            ("Roh-Vega", &m.raw),
        ]
        .into_iter()
        .enumerate()
        {
            let d = row(q, 91. + 38. * i as f32, 38.);
            line(p, q, d.top());
            left(
                p,
                q.left() + PAD,
                d.center().y,
                label,
                med(13.5),
                if i == 0 { MINT } else { BODY },
            );
            for (j, v) in [a.loading, a.rms, a.worst].into_iter().enumerate() {
                right(
                    p,
                    q.left() + PAD + xs[j] * (q.width() - 2. * PAD),
                    d.center().y,
                    if j == 1 { usd(v) } else { cash(v, 0) },
                    font(13.5),
                    if j == 2 { tonality(v) } else { BODY },
                );
            }
        }
        line(p, q, q.bottom() - 46.);
        fit_left(
            p,
            rect(q.left() + PAD, q.bottom() - 46., q.width() - PAD * 2., 46.),
            "100 Tage für die Beta-Schätzung   ·   Heutige Titelauswahl   ·   Lineare IV-Effekte ohne Stückelung oder Kosten. Kein Handels-Backtest.",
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
            "Näherungen für unveränderte Kontrakte, europäische Preisänderungen und keine dynamischen Anpassungen. Der Spreads-Abzug verwendet beide Handelsrichtungen.",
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
                (v.index_hedge, v.basket_hedge)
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
                v.index + a,
                v.basket + b,
                v.pnl + a + b,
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
            "Europäische Näherung ohne Kosten des Delta-Hedges. Die Short-Optionen können bei einem Kursanstieg unbegrenzt verlieren. Sprünge, Skew und vorzeitige Ausübung können zu größeren Verlusten führen.",
            font(12.5),
            MUTED,
        );
    }
}
