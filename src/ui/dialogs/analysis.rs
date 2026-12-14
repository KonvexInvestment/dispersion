use super::*;

impl Dashboard {
    pub(super) fn strategy(&mut self, ui: &mut Ui, s: &State) {
        let p = &mut self.draft;
        let b = region(ui, 80.);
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
            "Vega-Band Start (%)",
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
        let side = "Long Dispersion  ·  Short SPXW  ·  Long Einzelwerte";
        para(
            ui,
            format!(
                "{side}  ·  Ein Straddle umfasst einen Call und einen Put. Das Vega-Band bezieht sich auf das absolute SPXW-Vega aus IB-Vegas. Je Aktie gilt eine Obergrenze von 2 % des kleineren Open Interest."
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
            "Vega-Rest",
            "Vega-Rest in % des SPXW-Vegas",
            "Faktor-Rest · bereinigte Betas",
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
                            4 => r.factor.as_ref().map_or("–".into(), |f| {
                                format!("{}  ·  {} %", cash(f.residual, 0), signed(f.pct(f.residual), 1))
                            }),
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
}
