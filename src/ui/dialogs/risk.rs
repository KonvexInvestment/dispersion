use super::*;

impl Dashboard {
    pub(super) fn reprice(&mut self, ui: &mut Ui, s: &State) {
        let enabled = matches!(s.mode(now()), Mode::Live | Mode::Frozen);
        let top = region(ui, 76.);
        let w = (top.width() - 2. * GAP) / 3.;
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
            "SPX-IV (Punkte)",
            &mut self.shock.vol,
            -10.0..=40.,
            0.1,
            1,
        );
        self.shock.stress = group(
            ui,
            rect(top.right() - w, top.top(), w, top.height()),
            "Aktien-IV-Beta",
            &["Regulär", "Stress"],
            usize::from(self.shock.stress),
        ) == 1;
        para(
            ui,
            "IB bewertet jede Option zum Modellzeitpunkt im Ausgangszustand und mit isolierten sowie kombinierten Schocks. Das Faktor-Vega verwendet immer das reguläre IV-Beta.",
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
                stress: true,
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
                stress: false,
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
        if r.shock.stress != self.shock.stress
            || r.shock.vol != self.shock.vol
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
                "{} % Spot   ·   {} IV-Pkt.   ·   {}   ·   {} Legs",
                signed(r.shock.spot, 1),
                signed(r.shock.vol, 1),
                if r.shock.stress {
                    "Stress-Beta"
                } else {
                    "IV-Beta"
                },
                r.legs
            ),
        );
        let p = r.pnl + r.delta_hedge;
        details(
            ui,
            &[
                ("P&L SPXW", cash(r.index, 2), BODY),
                ("P&L Aktien", cash(r.stocks, 2), BODY),
                ("Gesamt vor Kosten", cash(r.pnl, 2), tonality(r.pnl)),
                (
                    "Geschätzte Spreads · Hin- und Rückweg",
                    usd(2. * answer.crossing),
                    BODY,
                ),
                ("Statischer Delta-Ausgleich", cash(r.delta_hedge, 2), BODY),
                (
                    "Mit Start-Delta neutral · vor Kosten",
                    cash(p, 2),
                    tonality(p),
                ),
                (
                    "Faktor-Vega davor",
                    format!("{}  ·  {} %", cash(r.before, 2), signed(r.before_pct, 2)),
                    TEXT,
                ),
                (
                    "Faktor-Vega danach",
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
        if let Some(alternatives) = &r.corrections {
            subtitle(ui, "Vega-Korrektur nach dem Schock");
            let mut rows = Vec::new();
            for (method, label) in [
                (Method::Cost, "Spreadkosten"),
                (Method::Buffer, "Halbes Band"),
            ] {
                if let Some(p) = alternatives.get(method) {
                    rows.push(vec![
                        format!("{}{}", label, if p.limited { " *" } else { "" }),
                        p.contracts.to_string(),
                        amount(p.crossing),
                        percent(p.pct, 3),
                        percent(p.stress_pct, 2),
                    ]);
                }
            }
            if !rows.is_empty() {
                table(
                    ui,
                    &["Vorgabe", "Kontrakte", "Kosten", "Faktorrest", "Stress"],
                    &rows,
                );
            }
            if let Some(reason) = &alternatives.message {
                para(ui, reason, AMBER);
            }
            if alternatives.cost.as_ref().is_some_and(|p| p.limited)
                || alternatives.buffer.as_ref().is_some_and(|p| p.limited)
            {
                para(
                    ui,
                    "* Suchlimit erreicht. Günstigere Kombinationen sind möglich.",
                    AMBER,
                );
            }
        }
        subtitle(ui, "Neugewichtung bei gleichen Strikes");
        if let Some(q) = &r.resize {
            details(
                ui,
                &[
                    ("Kontrakte zum Ändern", q.contracts.to_string(), TEXT),
                    ("Geschätzter halber Spread", amount(q.spread), TEXT),
                    (
                        "Faktorrest nach Anpassung",
                        format!("{}  ·  {} %", cash(q.residual, 2), signed(q.pct, 2)),
                        if q.pct.abs() <= s.plan.tolerance {
                            MINT
                        } else {
                            RED
                        },
                    ),
                    ("Abstand zum Zielgewicht", pct(q.distance), BODY),
                ],
            );
            if !q.outside.is_empty() {
                para(
                    ui,
                    format!(
                        "Weiter als 5 % vom Strike entfernt   ·   {}",
                        q.outside.join(", ")
                    ),
                    AMBER,
                );
            }
            para(
                ui,
                "Diese Rechnung hält Strikes, OI-Limits und die heutigen Spreads fest. Die Mengen werden nicht übernommen.",
                MUTED,
            );
        } else {
            para(
                ui,
                "Mit den vorliegenden IB-Greeks ist keine belastbare Anpassung möglich.",
                AMBER,
            );
        }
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
                    "Zielband",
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
            "Ein Wert im Zielband bezieht sich nur auf das geschätzte Faktor-Vega zum Bewertungszeitpunkt. Skew, Delta, Gamma und basiswertspezifische IV-Sprünge bleiben bestehen.",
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
                ("SPXW   ·   Faktor-Vega", cash(b.index, 2), BODY),
                ("Einzelwerte   ·   Faktor-Vega", cash(b.single, 2), BODY),
                (
                    "Rest je SPX-IV-Punkt",
                    format!("{}   ·   {} %", cash(b.residual, 2), signed(b.pct, 3)),
                    color,
                ),
                (
                    "Zielband",
                    format!(
                        "±{}   ·   ±{}",
                        amount(b.index.abs() * target / 100.),
                        percent(target, 2)
                    ),
                    TEXT,
                ),
                ("Rest bei Stress-Betas", cash(b.stress, 2), BODY),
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
        let choices = &r.rebalance;
        let compare = choices
            .target
            .as_ref()
            .is_some_and(|p| !p.changes.is_empty())
            || choices.cost.as_ref().is_some_and(|p| p.available());
        if compare {
            let a = region(ui, 48.);
            left(
                ui.painter(),
                a.left(),
                a.top() + 18.,
                "Anpassung",
                bold(16.),
                TEXT,
            );
            let mode = segments(
                ui,
                rect(a.right() - 455., a.top(), 455., 35.),
                "Vega-Anpassung",
                &["Spreadkosten", "Halbes Band", "Zielgewichte"],
                match self.method {
                    Method::Cost => 0,
                    Method::Buffer => 1,
                    Method::Target => 2,
                },
            );
            self.method = [Method::Cost, Method::Buffer, Method::Target][mode];
        } else {
            self.method = Method::Cost;
        }
        let proposal = choices.get(self.method);
        if let Some(p) = proposal {
            if let Some(block) = &p.blocked {
                para(ui, block, RED);
            }
            if p.changes.is_empty() {
                para(
                    ui,
                    if self.method == Method::Cost && in_band {
                        "Der Rest liegt im Zielband. Für das Faktor-Vega ist keine Mengenänderung nötig."
                    } else {
                        "Die Mengen sind unverändert."
                    },
                    color,
                );
            } else {
                if self.method != Method::Target {
                    if self.method == Method::Buffer {
                        para(
                            ui,
                            format!(
                                "Korrektur auf höchstens ±{} als Reserve für die nächste Kursbewegung.",
                                percent(target * 0.5, 3)
                            ),
                            BODY,
                        );
                    }
                    if p.limited {
                        para(
                            ui,
                            "Suchlimit erreicht. Angezeigt wird die günstigste gefundene Lösung. Eine günstigere Kombination ist möglich.",
                            AMBER,
                        );
                    }
                    if let Some(other) = &choices.target
                        && other.blocked.is_none()
                        && other.crossing > p.crossing + 0.005
                    {
                        para(
                            ui,
                            format!(
                                "Gegenüber der Neugewichtung sinken die geschätzten Spreadkosten um {}. Deren Faktorrest wäre {}.",
                                amount(other.crossing - p.crossing),
                                percent(other.pct, 3)
                            ),
                            MINT,
                        );
                    }
                }
                para(
                    ui,
                    format!(
                        "Rest {}   ·   {} Kontrakte   ·   Spreads {}   ·   Stress-Vega {}   ·   Abstand {}",
                        percent(p.pct, 3),
                        p.contracts,
                        amount(p.crossing),
                        percent(p.stress_pct, 2),
                        pct(p.distance)
                    ),
                    if p.blocked.is_some() { AMBER } else { BODY },
                );
                let rows = p
                    .changes
                    .iter()
                    .map(|z| {
                        vec![
                            z.symbol.clone(),
                            signed((z.target - z.qty) as f64, 0),
                            signed(z.qty as f64, 0),
                            signed(z.target as f64, 0),
                            amount(z.crossing),
                        ]
                    })
                    .collect::<Vec<_>>();
                table(
                    ui,
                    &["Symbol", "Aktuell", "Änderung", "Ziel", "Spreadkosten"],
                    &rows,
                );
                para(
                    ui,
                    if self.method != Method::Target {
                        "Die Suche minimiert die halben Spreads bei festem Index und gleichem Verfall. Die Korrektur hält das Faktorband, die Konzentrationsgrenzen und ±5 % Stress-Vega ein."
                    } else {
                        "Die Neugewichtung nähert die Aktien-Vegas erneut den ursprünglichen Zielgewichten an. Sie kann mehr Kontrakte und höhere Spreads erfordern."
                    },
                    MUTED,
                );
                para(
                    ui,
                    "Stück je Call und Put. Die App prüft die angezeigten Mengen mit einem neuen IB-Paket. Die Änderung betrifft nur das Modell.",
                    MUTED,
                );
            }
        } else {
            para(
                ui,
                choices.message.as_deref().unwrap_or(if self.method==Method::Buffer{
                    if in_band {"Der Rest liegt bereits im normalen Zielband. Die Korrektur startet erst außerhalb."}else{"Keine zulässige Lösung für das halbe Band gefunden."}
                }else{"Derzeit keine neue Stückelung möglich."}),
                AMBER,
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
            "Vega-Modell",
            Icon::Info,
            Quiet,
        ) {
            self.open(Dialog::Model, s);
        }
        if button(
            ui,
            rect(a.right() - 193., a.top(), 193., 38.),
            "Modell anpassen",
            Icon::Scan,
            if mode == Mode::Live && s.progress.is_none() && proposal.is_some_and(|p| p.available())
            {
                Primary
            } else {
                Off
            },
        ) {
            self.perform(self.engine.rebalance(s, self.method), false);
        }
    }
}
