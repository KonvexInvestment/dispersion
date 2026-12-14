use super::*;

impl Dashboard {
    pub(super) fn strategy(&mut self, ui: &mut Ui, s: &State) {
        let p = &mut self.draft;
        let (a, b) = panels(region(ui, 80.), 0.5);
        p.reverse = group(
            ui,
            a,
            "Dispersion",
            &["Long", "Short"],
            usize::from(p.reverse),
        ) == 1;
        p.count = if group(
            ui,
            b,
            "Korbgröße",
            &["10 Aktien", "15 Aktien"],
            usize::from(p.count == 15),
        ) == 0
        {
            10
        } else {
            15
        };
        let (a, b) = panels(region(ui, 80.), 0.5);
        input(ui, a, "SPXW-Straddles", &mut p.lots, 1..=50, 0.12, 0);
        input(
            ui,
            b,
            "Vega-Toleranz (%)",
            &mut p.tolerance,
            0.05..=3.,
            0.015,
            2,
        );
        let (index, rest) = panels(region(ui, 82.), 0.325);
        let (a, b) = panels(rest, 0.5);
        input(
            ui,
            index,
            "Min. OI · SPXW",
            p.index_oi.get_or_insert(p.min_oi),
            100..=100_000,
            5.,
            0,
        );
        input(
            ui,
            a,
            "Min. OI · Aktien",
            &mut p.min_oi,
            100..=100_000,
            5.,
            0,
        );
        input(
            ui,
            b,
            "Max. Spread (%)",
            &mut p.max_spread,
            1.0..=25.,
            0.1,
            1,
        );
        if !p.excluded.is_empty() {
            para(
                ui,
                format!("Ausgeschlossen  ·  {}", p.excluded.join(", ")),
                AMBER,
            );
            let a = region(ui, 38.);
            if button(
                ui,
                a.with_max_x(a.left() + 207.),
                "Ausschlüsse aufheben",
                Icon::Scan,
                Quiet,
            ) {
                p.excluded.clear();
            }
            ui.add_space(12.);
        }
        let side = if p.reverse {
            "Long SPXW  ·  Short Einzelwerte"
        } else {
            "Short SPXW  ·  Long Einzelwerte"
        };
        para(
            ui,
            format!(
                "{side}  ·  Ein Straddle umfasst einen Call und einen Put. Das Zielband bezieht sich auf das absolute SPXW-Vega. Je Aktie gilt eine Obergrenze von 2 % des kleineren Open Interest."
            ),
            BODY,
        );
        para(
            ui,
            format!(
                "Die Neuberechnung setzt die P&L-Referenz zurück. In der gemeinsamen Sitzung ruft die App aktuelle Kurse ab. Sonst gelten die Strikes und Kurse des Scans vom {}.",
                when(s.snap.as_ref().map_or(0, |q| q.captured))
            ),
            MUTED,
        );
        separator(ui);
        let a = region(ui, 42.);
        if button(
            ui,
            rect(a.left(), a.top(), 115., 39.),
            "Standard",
            Icon::Scan,
            Ghost,
        ) {
            self.draft = Settings::default();
        }
        if button(
            ui,
            rect(a.right() - 189., a.top(), 189., 39.),
            "Korb berechnen",
            Icon::Right,
            if s.progress.is_some() || s.snap.is_none() {
                Off
            } else {
                Primary
            },
        ) {
            self.perform(self.engine.apply(self.draft.clone()), false);
        }
    }

    pub(super) fn compare(&mut self, ui: &mut Ui, s: &State) {
        let Some(q) = &s.snap else { return };
        para(
            ui,
            format!(
                "Getrennte Modellrechnungen mit denselben Filtern und Vertragsdaten des Scans vom {} Uhr. Beide Körbe werden neu gewichtet.",
                when(q.captured)
            ),
            MUTED,
        );
        let mut rows = Vec::new();
        for (i, t) in [
            "SPX-Korrelation · 20T",
            "Tracking Error p. a.",
            "Faktor-Vega",
            "Faktorrest",
            "Roh-Vega",
            "Stress-Vega",
            "Theta pro Tag",
            "Spreads hin und zurück",
            "Min. Aktien-OI",
            "Modellwarnungen",
        ]
        .iter()
        .enumerate()
        {
            let mut cells = vec![t.to_string()];
            for (_, v) in &self.comparison {
                cells.push(v.as_ref().map_or_else(
                    |_| "–".into(),
                    |r| {
                        let b = &r.book;
                        match i {
                            0 => num(r.diag.tracking, 3),
                            1 => pct(r.diag.error),
                            2 => cash(b.residual, 2),
                            3 => percent(b.pct, 3),
                            4 => cash(b.raw, 2),
                            5 => cash(b.stress, 2),
                            6 => cash(b.theta, 0),
                            7 => usd(2. * b.crossing),
                            8 => num(
                                b.rows[1..].iter().map(|r| r.oi).min().unwrap_or_default() as f64,
                                0,
                            ),
                            _ => r.checks.len().to_string(),
                        }
                    },
                ));
            }
            rows.push(cells);
        }
        table(ui, &["Größe", "10 Aktien", "15 Aktien"], &rows);
        let mut next = None;
        for (n, result) in &self.comparison {
            match result {
                Err(e) => para(ui, format!("{n} Aktien  ·  {e}"), AMBER),
                Ok(r) => {
                    let b = region(ui, 61.);
                    let names = r.book.rows[1..]
                        .iter()
                        .map(|r| r.symbol.clone())
                        .collect::<Vec<_>>()
                        .join(", ");
                    wrap(
                        ui.painter(),
                        pos2(b.left(), b.top() + 8.),
                        b.width() - 211.,
                        names,
                        med(13.5),
                        BODY,
                    );
                    let active = s.plan.count == *n;
                    let label = if active {
                        format!("{n} Aktien aktiv")
                    } else {
                        format!("{n} übernehmen")
                    };
                    if button(
                        ui,
                        rect(b.right() - 181., b.top() + 1., 181., 38.),
                        &label,
                        if active { Icon::Check } else { Icon::Right },
                        if active || s.progress.is_some() {
                            Off
                        } else {
                            Primary
                        },
                    ) {
                        next = Some(*n);
                    }
                }
            }
        }
        if let Some(n) = next {
            self.perform(
                self.engine.apply(Settings {
                    count: n,
                    ..s.plan.clone()
                }),
                true,
            );
        }
        para(
            ui,
            "Bei geöffneter Börse werden die ausgewählten Legs vor der Übernahme erneut bewertet. Der 20-Tage-Rückblick verwendet die heutige Titelauswahl.",
            MUTED,
        );
    }

    pub(super) fn liquidity(&mut self, ui: &mut Ui, s: &State) {
        use crate::ui::portfolio::{cell, columns};
        let Some(study) = &s.liquidity else { return };
        let base = &study.variants[0];
        let stamp = s.snap.as_ref().map_or(0, |q| q.captured);
        para(
            ui,
            format!(
                "{} Aktien  ·  Scan vom {} Uhr  ·  SPXW-OI mindestens {} je Leg. Die erste Zeile zeigt die bisherigen Filter. Die weiteren Varianten sind nach Spreadkosten für Ein- und Ausstieg sortiert.",
                s.plan.count,
                when(stamp),
                num(s.plan.required_oi("SPX") as f64, 0)
            ),
            MUTED,
        );
        let sep = [84., 84., 87., 89., 89., 83., 85., 89., 108., 48.];
        let hr = region(ui, 36.);
        let p = ui.painter();
        p.rect_filled(hr, 5, INSET);
        let cols = columns(hr, &sep);
        for (c, n) in cols.iter().zip([
            "OI ab",
            "Spread bis",
            "Min. OI",
            "SPX 100T",
            "SPX 20T",
            "TE 20T",
            "Faktor",
            "Stress",
            "Kosten",
            "Info",
        ]) {
            cell(p, *c, n, MUTED, true);
        }
        let visible = (study.variants.len() as f32 * 39.).min(255.);
        ScrollArea::vertical()
            .id_salt("Kostenvergleich")
            .max_height(visible)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(hr.width());
                for (i, v) in study.variants.iter().enumerate() {
                    let r = region(ui, 39.);
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let p = ui.painter();
                    let resp = hit(ui, r, &format!("Filtervariante {i}"));
                    if resp.clicked() {
                        self.alternative = i;
                    }
                    let selected = self.alternative == i;
                    if selected || resp.hovered() {
                        p.rect_filled(
                            r,
                            5,
                            if selected {
                                mix(PANEL, MINT, 0.10)
                            } else {
                                INSET
                            },
                        );
                    }
                    line(p, r, r.bottom() - 0.5);
                    let ink = if selected { MINT } else { BODY };
                    if selected {
                        icon(
                            p,
                            pos2(r.left() + 11., r.center().y),
                            13.,
                            Icon::Check,
                            MINT,
                        );
                    }
                    let values = [
                        num(v.plan.min_oi as f64, 0),
                        percent(v.plan.max_spread, 1),
                        num(v.min_oi as f64, 0),
                        num(v.training, 3),
                        num(v.tracking, 3),
                        pct(v.error),
                        percent(v.residual, 3),
                        percent(v.stress_pct, 2),
                        usd(v.round_trip),
                        v.checks.len().to_string(),
                    ];
                    for (j, (c, t)) in columns(r, &sep).iter().zip(values).enumerate() {
                        let flag = match j {
                            4 => v.tracking < 0.8,
                            5 => v.error > 0.15,
                            6 => v.residual.abs() > s.plan.tolerance,
                            7 => v.stress_pct.abs() > 5.,
                            9 => !v.checks.is_empty(),
                            _ => false,
                        };
                        cell(p, *c, t, if flag { AMBER } else { ink }, false);
                    }
                    resp.on_hover_text(format!(
                        "{} Aktien  ·  {}",
                        v.names.len(),
                        v.names.join(", ")
                    ));
                }
            });
        ui.add_space(11.);
        para(
            ui,
            format!(
                "{} Filterkombinationen  ·  {} ohne zulässigen Korb  ·  {} identische Stückelungen ausgeblendet",
                study.tried, study.rejected, study.duplicates
            ),
            MUTED,
        );
        let v = &study.variants[self.alternative];
        subtitle(
            ui,
            if self.alternative == 0 {
                "Auswahl mit bisherigen Filtern"
            } else {
                "Ausgewählte Variante"
            },
        );
        para(ui, v.names.join("  ·  "), TEXT);
        if self.alternative != 0 {
            let removed: Vec<_> = base
                .names
                .iter()
                .filter(|n| !v.names.contains(n))
                .cloned()
                .collect();
            let added: Vec<_> = v
                .names
                .iter()
                .filter(|n| !base.names.contains(n))
                .cloned()
                .collect();
            if !added.is_empty() {
                para(
                    ui,
                    format!(
                        "Neu  {}      |      Entfallen  {}",
                        added.join(", "),
                        removed.join(", ")
                    ),
                    BODY,
                );
            }
            let cost = v.round_trip - base.round_trip;
            let te = (v.error - base.error) * 100.;
            details(
                ui,
                &[
                    ("Differenz der Spreadkosten", cash(cost, 2), tonality(-cost)),
                    (
                        "Änderung des Tracking Errors",
                        format!("{} Pp.", signed(te, 2)),
                        tonality(-te),
                    ),
                    (
                        "Änderung des kleinsten Aktien-OI",
                        signed(v.min_oi as f64 - base.min_oi as f64, 0),
                        BODY,
                    ),
                ],
            );
        }
        if let Some(msg) = &v.blocker {
            para(ui, msg, RED);
        }
        if !v.checks.is_empty() {
            para(ui, v.checks.join("  ·  "), AMBER);
        }
        para(
            ui,
            "SPX zeigt die Renditekorrelation, TE den annualisierten Tracking Error über 20 Tage. Faktor und Stress stehen in Prozent des Index-Vegas. Die Kosten gelten für einen vollständigen Ein- und Ausstieg zum Bid/Ask, ohne Gebühren. Eine Neuberechnung setzt die P&L-Referenz zurück.",
            MUTED,
        );
        let (cancel, ok) = footer(
            ui,
            "Filter anwenden",
            Icon::Tune,
            self.alternative != 0
                && v.blocker.is_none()
                && v.checks.is_empty()
                && s.progress.is_none(),
        );
        if cancel {
            self.dialog = None;
        }
        if ok {
            self.perform(self.engine.apply_liquidity(study, self.alternative), true);
        }
    }

    pub(super) fn walk(&mut self, ui: &mut Ui, s: &State) {
        use crate::ui::portfolio::{cell, columns};
        let Some(test) = &s.walk else { return };
        para(
            ui,
            format!(
                "{} Kontrollfenster mit insgesamt {} Tagen. Vor jedem Fenster werden {} Titel, Kursgewichte und IV-Betas aus den vorangegangenen 100 Tagesänderungen ermittelt. Gemeinsames Index-Vega bei Modellstart {} je Punkt.",
                test.windows.len(),
                test.days,
                s.plan.count,
                cash(test.index, 2)
            ),
            BODY,
        );
        let all = test
            .scores
            .iter()
            .zip(["Faktor-Vega", "IV-gewichtetes Vega", "Roh-Vega"])
            .map(|(m, label)| {
                vec![
                    label.to_string(),
                    cash(m.loading, 0),
                    usd(m.rms),
                    cash(m.worst, 0),
                    cash(m.tail, 0),
                ]
            })
            .collect::<Vec<_>>();
        table(
            ui,
            &[
                "Alle Kontrolltage",
                "Rest / Pkt.",
                "RMS / Tag",
                "Schwächster",
                "Ø untere 5 %",
            ],
            &all,
        );
        para(
            ui,
            format!(
                "Rest ist die Steigung des linearen IV-Ergebnisses je SPX-IV-Punkt. RMS misst die typische Größe der täglichen Effekte. Die letzte Spalte mittelt die {} schwächsten Tage je Methode.",
                test.tail_count
            ),
            MUTED,
        );
        subtitle(ui, "Ergebnis je Kontrollfenster");
        let labels = [
            "Zeitraum",
            "SPX-Korr.",
            "Fehler p. a.",
            "Korb-β",
            "Faktor",
            "IV-gew.",
            "Roh",
        ];
        let widths = [164., 85., 89., 78., 90., 90., 90.];
        let h = region(ui, 32.);
        ui.painter().rect_filled(h, 5, INSET);
        for (i, (c, t)) in columns(h, &widths).iter().zip(labels).enumerate() {
            if i == 0 {
                left(ui.painter(), c.left(), c.center().y, t, med(12.5), MUTED);
            } else {
                cell(ui.painter(), *c, t, MUTED, true);
            }
        }
        for f in &test.windows {
            let r = region(ui, 33.);
            let p = ui.painter();
            let resp = ui.interact(r, ui.make_persistent_id(("Zeitraum", f.to)), Sense::hover());
            if resp.hovered() {
                p.rect_filled(r, 5, INSET);
            }
            line(p, r, r.bottom() - 0.5);
            let mut values = vec![
                format!("{} – {}", short(f.from), date(f.to)),
                num(f.correlation, 3),
                percent(f.tracking_error * 100., 2),
                num(f.beta, 3),
            ];
            values.extend(f.scores.iter().map(|m| cash(m.loading, 0)));
            for (i, (c, t)) in columns(r, &widths).iter().zip(values).enumerate() {
                if i == 0 {
                    fit_left(p, *c, &t, med(13.), BODY);
                } else {
                    let ink = if i == 4 {
                        BLUE
                    } else if i == 1 && f.correlation < 0.8 {
                        AMBER
                    } else {
                        BODY
                    };
                    cell(p, *c, t, ink, false);
                }
            }
            resp.on_hover_text(format!(
                "{} Aktien  ·  {}\nFaktor-Vega  ·  RMS {}  ·  Schwächster Tag {}",
                s.plan.count,
                f.names.join(", "),
                usd(f.scores[0].rms),
                cash(f.scores[0].worst, 0)
            ));
        }
        ui.add_space(12.);
        para(
            ui,
            "Die letzten drei Spalten zeigen den Rest in USD pro SPX-IV-Punkt. Die Maus über einer Zeile zeigt die jeweilige Titelauswahl. Für den Kursvergleich gelten die kontinuierlichen Zielgewichte.",
            MUTED,
        );
        for gap in &test.gaps {
            para(ui, format!("Ausgelassen  ·  {gap}"), AMBER);
        }
        para(
            ui,
            "Die verfügbaren Aktien, OI und Spreads stammen aus dem heutigen Scan. Historische Optionsserien, Ausführungskosten und Stückelung fehlen. Der Vergleich untersucht nur IV-Bewegungen.",
            AMBER,
        );
    }
}
