use super::*;

impl Dashboard {
    pub(super) fn reprice(&mut self, ui: &mut Ui, s: &State) {
        let enabled = matches!(s.mode(now()), Mode::Live | Mode::Frozen);
        let top = region(ui, 76.);
        let w = (top.width() - GAP) / 2.;
        input(
            ui,
            rect(top.left(), top.top(), w, top.height()),
            "Alle Kurse (%)",
            &mut self.shock.spot,
            -30.0..=30.,
            0.1,
            1,
        );
        input(
            ui,
            rect(top.left() + w + GAP, top.top(), w, top.height()),
            "IV aller Legs (Punkte)",
            &mut self.shock.vol,
            -10.0..=40.,
            0.1,
            1,
        );
        para(
            ui,
            "IB bewertet jede Option mit dem Kurs und der IB-Modell-IV jedes Legs im Ausgangszustand und nach dem Schock (calculateOptionPrice). Das eigene Modell (Black-76 auf dem Forward) rechnet mit denselben Eingaben; verglichen wird die Preisänderung je Leg, je Seite und netto. Grenzen: 2 % oder 5 $ je Leg, 25 $ je Seite, 50 $ netto. Die IV-Verschiebung gilt additiv für alle Legs.",
            MUTED,
        );
        if !enabled {
            para(
                ui,
                "Eine aktuelle IB-Aufnahme ist erforderlich. Das Archiv reicht für die lokale Szenariomatrix.",
                AMBER,
            );
        }
        let a = region(ui, 45.);
        if button(
            ui,
            rect(a.left(), a.top(), 118., 37.),
            "−5 % / +8",
            Icon::Pulse,
            Quiet,
        ) {
            self.shock = Shock {
                spot: -5.,
                vol: 8.,
            };
        }
        if button(
            ui,
            rect(a.left() + 129., a.top(), 124., 37.),
            "0 % / +1",
            Icon::Pulse,
            Quiet,
        ) {
            self.shock = Shock {
                spot: 0.,
                vol: 1.,
            };
        }
        if button(
            ui,
            rect(a.right() - 189., a.top(), 189., 37.),
            "Bei IB berechnen",
            Icon::Pulse,
            if enabled && s.progress.is_none() {
                Primary
            } else {
                Off
            },
        ) {
            self.perform(self.engine.reprice(self.shock), false);
        }
        let Some(answer) = &s.reprice else { return };
        let r = &answer.result;
        if r.shock.vol != self.shock.vol
            || r.shock.spot != self.shock.spot
        {
            return;
        }
        let after = r
            .after_pct
            .map_or("–".into(), |x| format!("{} %", signed(x, 2)));
        let col = if r.after_pct.is_some_and(|p| p.abs() <= s.plan.tolerance) {
            MINT
        } else {
            RED
        };
        separator(ui);
        if s.mode(now()) != answer.mode
            || s.report.as_ref().is_none_or(|current| {
                (current.oldest, current.latest) != (answer.oldest, answer.latest)
            })
        {
            para(
                ui,
                "Der Kursstand hat sich geändert. Das Ergebnis bezieht sich auf den früheren Abruf. Für aktuelle Werte bei IB neu berechnen.",
                AMBER,
            );
        }
        subtitle(
            ui,
            &format!(
                "{} % Spot   ·   {} IV-Pkt. alle Legs   ·   {} Legs",
                signed(r.shock.spot, 1),
                signed(r.shock.vol, 1),
                r.legs
            ),
        );
        let p = r.pnl + r.delta_hedge;
        let gap = |ours: f64, ib: f64| format!("{}  ·  Abweichung {}", cash(ours, 2), cash(ours - ib, 2));
        let ok = |pass: bool| if pass { MINT } else { RED };
        details(
            ui,
            &[
                ("P&L SPXW · IB", cash(r.index, 2), BODY),
                ("P&L Aktien · IB", cash(r.stocks, 2), BODY),
                ("Gesamt vor Kosten · IB", cash(r.pnl, 2), tonality(r.pnl)),
                (
                    "Eigenes Modell SPXW",
                    gap(r.ours_index, r.index),
                    ok(dispersion::shock::within(r.ours_index, r.index, dispersion::shock::SIDE_FLOOR)),
                ),
                (
                    "Eigenes Modell Aktien",
                    gap(r.ours_stocks, r.stocks),
                    ok(dispersion::shock::within(r.ours_stocks, r.stocks, dispersion::shock::SIDE_FLOOR)),
                ),
                (
                    "Eigenes Modell gesamt",
                    gap(r.ours_index + r.ours_stocks, r.pnl),
                    ok(r.net_within()),
                ),
                (
                    "Legs innerhalb 2 % oder 5 $",
                    format!(
                        "{} von {}{}",
                        r.legs_within(),
                        r.checks.len(),
                        r.worst_leg().map_or(String::new(), |w| format!(
                            "  ·  größte Abweichung {} {} {}",
                            w.symbol,
                            if w.call { "Call" } else { "Put" },
                            cash(w.ours - w.ib, 2)
                        ))
                    ),
                    ok(r.legs_within() == r.checks.len()),
                ),
                (
                    "Geschätzte Spreads · Hin- und Rückweg",
                    usd(2. * answer.crossing),
                    BODY,
                ),
                ("Gerundeter Hedge aus dem Buch", cash(r.delta_hedge, 2), BODY),
                ("Mit Hedge · vor Kosten", cash(p, 2), tonality(p)),
                (
                    "Vega-Rest davor",
                    format!("{}  ·  {} %", cash(r.before, 2), signed(r.before_pct, 2)),
                    TEXT,
                ),
                (
                    "Vega-Rest danach",
                    format!("{}  ·  {}", cash(r.after, 2), after),
                    col,
                ),
            ],
        );
        para(
            ui,
            format!(
                "{}  ·  Eingaben ab {} Uhr  ·  IB-Modell um {} Uhr",
                answer.mode.label(),
                when(answer.oldest),
                clock(r.finished)
            ),
            MUTED,
        );
        subtitle(ui, "Preisänderung nach Ursachen");
        details(
            ui,
            &[
                ("Nur Kurs", cash(r.spot_only, 2), BODY),
                ("Nur IV", cash(r.iv_only, 2), BODY),
                ("Wechselwirkung", cash(r.interaction, 2), BODY),
                ("Lineare Schätzung · Delta + Vega", cash(r.linear, 2), BODY),
                ("Rest zur IB-Neubewertung", cash(r.nonlinear, 2), BODY),
            ],
        );
        para(
            ui,
            "Kurs, IV und Wechselwirkung ergeben die gesamte Modell-P&L. Die lineare Schätzung verwendet die Ausgangs-Greeks der IB-Neubewertung. Der statische Ausgleich beruht auf den Deltas der ursprünglichen Aufnahme.",
            MUTED,
        );
    }

    pub(super) fn delta(&mut self, ui: &mut Ui, s: &State) {
        let Some(r) = &s.report else { return };
        let b = &r.book;
        let gross = b.rows.iter().map(|r| r.delta1.abs()).sum::<f64>();
        para(
            ui,
            format!(
                "Bei gemeinsam +1 % ergibt sich ein linearer Effekt von {}. Die absoluten Einzeleffekte summieren sich auf {}.",
                cash(b.delta1, 0),
                usd(gross)
            ),
            BODY,
        );
        let rows: Vec<_> = b
            .rows
            .iter()
            .map(|r| {
                let d = 100. * r.qty as f64 * (r.call.delta + r.put.delta);
                vec![
                    r.class.clone(),
                    signed(d, 2),
                    cash(r.delta1, 0),
                    signed(-d, 2),
                ]
            })
            .collect();
        table(
            ui,
            &["Basiswert", "Netto-Δ", "Δ bei +1 %", "Ausgleich"],
            &rows,
        );
        para(
            ui,
            "Aktien in Stück, Index in USD je SPX-Punkt. Der Ausgleich zeigt die rechnerische Gegenposition je Basiswert. Ein handelbarer Index-Hedge hätte eigene Multiplikatoren, Basisrisiko und Kosten.",
            MUTED,
        );
        para(
            ui,
            "„Start-Delta neutral“ zieht den linearen Kurseffekt anhand der anfänglichen IB-Deltas ab. Bei Sprüngen und späteren Kursbewegungen ändert sich das Delta.",
            MUTED,
        );
        let a = region(ui, 39.);
        if button(
            ui,
            a.with_min_x(a.right() - 263.),
            "Szenarien mit Ausgleich",
            Icon::Pulse,
            Primary,
        ) {
            self.hedged = true;
            self.goto(Page::Risk);
        }
    }

    pub(super) fn checks(&mut self, ui: &mut Ui, s: &State) {
        let Some(r) = s.report.as_ref() else { return };
        if r.checks.is_empty() {
            para(ui, "Die geprüften Modellgrenzen sind eingehalten.", MINT);
        } else {
            for check in &r.checks {
                para(ui, format!("•  {check}"), RED);
            }
        }
        if !r.notes.is_empty() {
            subtitle(ui, "Schätzunsicherheit");
            for note in &r.notes {
                para(ui, format!("•  {note}"), AMBER);
            }
        }
        details(
            ui,
            &[
                (
                    "Rest relativ zum Index-Vega",
                    percent(r.book.pct, 3),
                    if r.book.pct.abs() <= s.plan.tolerance {
                        MINT
                    } else {
                        RED
                    },
                ),
                (
                    "Startband",
                    format!("±{}", percent(s.plan.tolerance, 2)),
                    TEXT,
                ),
                (
                    "Mindest-OI · SPXW / Aktien",
                    format!(
                        "{} / {}",
                        num(s.plan.required_oi("SPX") as f64, 0),
                        num(s.plan.min_oi as f64, 0)
                    ),
                    TEXT,
                ),
                (
                    "Maximaler relativer Spread",
                    percent(s.plan.max_spread, 1),
                    TEXT,
                ),
                ("Gewichtsabweichung", pct(r.book.distance), TEXT),
                (
                    "Gemeinsame Tagesschlusswerte",
                    r.diag.common.to_string(),
                    TEXT,
                ),
            ],
        );
        para(
            ui,
            "Das Band gilt für das Roh-Vega zum Bewertungszeitpunkt, also +1 IV-Punkt für alle Werte. Korrelationsänderungen, Skew, Delta, Gamma und einzelne IV-Sprünge bleiben offen; dafür stehen Faktor-Diagnose und Stresstests.",
            MUTED,
        );
        let a = region(ui, 39.);
        if button(
            ui,
            a.with_min_x(a.right() - 197.),
            "Strategie ändern",
            Icon::Tune,
            Primary,
        ) {
            self.open(Dialog::Strategy, s);
        }
    }

    pub(super) fn adjust(&mut self, ui: &mut Ui, s: &State) {
        let Some(r) = &s.report else { return };
        let b = &r.book;
        let mode = s.mode(now());
        let target = s.plan.tolerance;
        let in_band = b.pct.abs() <= target;
        let color = if !in_band {
            RED
        } else if mode == Mode::Live {
            MINT
        } else {
            BODY
        };
        let tone = if mode == Mode::Live { MINT } else { AMBER };
        let a = region(ui, 39.);
        let label = pill(
            ui.painter(),
            a.left(),
            a.center().y - 5.,
            if s.offline { "Offline" } else { mode.label() },
            tone,
        );
        if button(
            ui,
            rect(label.right() + 12., a.top() - 2., 128., 31.),
            "Protokoll",
            Icon::Data,
            Quiet,
        ) {
            self.open(Dialog::Journal, s);
        }
        right(
            ui.painter(),
            a.right(),
            a.center().y - 5.,
            format!("Ältester Abruf   ·   {} Uhr", when(r.oldest)),
            font(13.),
            MUTED,
        );
        details(
            ui,
            &[
                ("SPXW   ·   Vega (IB)", cash(b.index, 2), BODY),
                ("Einzelwerte   ·   Vega (IB)", cash(b.single, 2), BODY),
                (
                    "Vega-Rest je Vola-Punkt",
                    format!("{}   ·   {} %", cash(b.residual, 2), signed(b.pct, 3)),
                    color,
                ),
                (
                    "Startband",
                    format!(
                        "±{}   ·   ±{}",
                        amount(b.index.abs() * target / 100.),
                        percent(target, 2)
                    ),
                    TEXT,
                ),
                (
                    if r.hedge.held {
                        "Delta 1 %   ·   Start-Hedge / neu gehedgt"
                    } else {
                        "Delta 1 %   ·   nach Hedge"
                    },
                    if r.hedge.held {
                        format!("{}   /   {}", cash(r.hedge.after, 0), cash(r.hedge.fresh_after, 0))
                    } else {
                        cash(r.hedge.after, 0)
                    },
                    if r.hedge.lines.iter().any(|l| l.units != l.fresh) { AMBER } else { BODY },
                ),
                ("Theta je Tag", cash(b.theta, 0), BODY),
                (
                    "Paketversatz   ·   Alter",
                    format!(
                        "{} s   ·   {} s",
                        r.latest - r.oldest,
                        (now() - r.oldest).max(0)
                    ),
                    if mode == Mode::Live { BODY } else { AMBER },
                ),
                (
                    "Faktor-Diagnose   ·   90-%-Band",
                    r.factor.as_ref().map_or("–".into(), |f| {
                        format!(
                            "{}   ·   {}",
                            cash(f.residual, 0),
                            f.band.map_or("–".into(), |(lo, hi)| format!(
                                "{} bis {}",
                                cash(lo, 0),
                                cash(hi, 0)
                            ))
                        )
                    }),
                    MUTED,
                ),
            ],
        );
        if s.readings.is_empty() {
            para(
                ui,
                "Der Verlauf beginnt mit dem ersten vollständigen Live-Paket. Eingefrorene Kurse und frühere Aufnahmen belegen keinen aktuellen Hedge.",
                AMBER,
            );
        } else {
            charts::monitor(ui, s);
            if mode != Mode::Live {
                para(
                    ui,
                    "Die Kurve zeigt frühere Messungen. Aktuell liegt kein vollständiges Live-Paket vor.",
                    AMBER,
                );
            }
            para(
                ui,
                "Bis zu 60 Messungen für die festen Mengen. Bei Datenlücken bleibt die Linie unterbrochen. Der Abstand der Punkte entspricht der Messfolge.",
                MUTED,
            );
        }
        let a = region(ui, 40.);
        if button(
            ui,
            rect(a.left(), a.top(), 164., 38.),
            "Grenzwerte",
            Icon::Check,
            Quiet,
        ) {
            self.open(Dialog::Checks, s);
        }
        if button(
            ui,
            rect(a.left() + 176., a.top(), 155., 38.),
            "Verfahren",
            Icon::Info,
            Quiet,
        ) {
            self.open(Dialog::Model, s);
        }
    }
}
