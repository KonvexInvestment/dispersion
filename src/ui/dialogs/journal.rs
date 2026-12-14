use super::*;
use crate::ui::portfolio::{cell, columns};

const WIDTHS: [f32; 7] = [95., 102., 118., 102., 118., 118., 85.];

impl Dashboard {
    pub(super) fn journal(&mut self, ui: &mut Ui, s: &State) {
        let data = &s.journal;
        let entries = &data.events;
        let Some(day) = data.date else {
            para(
                ui,
                "Noch keine Messung für diesen Korb. Das Protokoll beginnt während der gemeinsamen IB-Sitzung mit dem ersten Live-Paket oder einem fehlgeschlagenen Abruf.",
                MUTED,
            );
            para(
                ui,
                "Frozen-Kurse und gespeicherte Aufnahmen zählen nicht als Live-Messung.",
                AMBER,
            );
            self.monitor_link(ui, s);
            return;
        };
        let stats = data.totals();
        let top = region(ui, 48.);
        let first = entries.front().unwrap().at;
        let last = entries.back().unwrap().at;
        left(
            ui.painter(),
            top.left(),
            top.top() + 16.,
            format!(
                "{}   ·   {} bis {} Uhr Berlin   ·   {} Serien   ·   ±{}",
                date(day),
                clock(first),
                clock(last),
                (s.plan.count + 1) * 2,
                percent(s.plan.tolerance, 2)
            ),
            med(14.),
            BODY,
        );
        if button(
            ui,
            rect(top.right() - 175., top.top(), 175., 34.),
            "Protokoll-CSV",
            Icon::Download,
            Quiet,
        ) {
            self.export(s);
        }
        if cfg!(feature = "qa") && s.offline {
            para(
                ui,
                "OFFLINE-TEST  ·  Simulierter Verlauf mit Verbindungsfehler",
                AMBER,
            );
        } else if s.mode(now()) != Mode::Live {
            para(
                ui,
                "Derzeit fehlt eine aktuelle Live-Messung. Die folgenden Werte beziehen sich auf frühere Abrufe.",
                AMBER,
            );
        }
        let (l, r) = panels(region(ui, 127.), 0.5);
        let metric = |v: String| {
            if stats.valid == 0 {
                "–".to_owned()
            } else {
                v
            }
        };
        let outside = stats.valid - stats.inside;
        let p = ui.painter();
        for part in [l, r] {
            block(p, part, 8, BAR, LINE);
        }
        pairs(
            p,
            l,
            9.,
            35.,
            &[
                (
                    "Im Zielband",
                    metric(format!(
                        "{} / {}  ·  {}",
                        stats.inside,
                        stats.valid,
                        pct(stats.inside as f64 / stats.valid.max(1) as f64)
                    )),
                    if stats.valid > 0 && outside == 0 {
                        MINT
                    } else {
                        BODY
                    },
                ),
                (
                    "Außerhalb des Bands",
                    metric(outside.to_string()),
                    if outside > 0 { RED } else { BODY },
                ),
                (
                    "Größter absoluter Rest",
                    metric(percent(stats.max_abs, 3)),
                    if outside > 0 { RED } else { BODY },
                ),
            ],
        );
        pairs(
            p,
            r,
            9.,
            35.,
            &[
                (
                    "Fehler  /  Erholungen",
                    format!("{}  /  {}", stats.failed, stats.recovered),
                    if stats.failed > 0 { AMBER } else { BODY },
                ),
                (
                    "Lücken in der Messreihe",
                    stats.gaps.to_string(),
                    if stats.gaps > 0 { AMBER } else { BODY },
                ),
                (
                    "Größter Paketversatz",
                    metric(format!("{} s", stats.max_skew)),
                    BODY,
                ),
            ],
        );
        ui.add_space(12.);
        if let Some((t, e)) = entries
            .iter()
            .rev()
            .find_map(|e| e.data.as_ref().err().map(|m| (e.at, m)))
        {
            para(
                ui,
                format!("Letzter Fehler um {} Uhr  ·  {e}", clock(t)),
                AMBER,
            );
        }
        if data.dropped > 0 {
            para(
                ui,
                format!(
                    "Speichergrenze erreicht. Die ältesten {} Einträge sind im Vergleich und Export nicht mehr enthalten.",
                    data.dropped
                ),
                AMBER,
            );
        }
        let header = region(ui, 31.);
        let p = ui.painter();
        p.rect_filled(header, 5, INSET);
        let cells = columns(header, &WIDTHS);
        for (c, label) in cells.iter().zip([
            "Berlin",
            "Abruf",
            "Ergebnis",
            "Rest",
            "USD / Pkt.",
            "Stress USD",
            "Versatz",
        ]) {
            cell(p, *c, label, MUTED, true);
        }
        let count = entries.len();
        let height = (count.min(7) as f32 * 30.).min(210.);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical()
                .id_salt("Sitzungsdaten")
                .max_height(height)
                .scroll_bar_visibility(if count > 7 {
                    scroll_area::ScrollBarVisibility::AlwaysVisible
                } else {
                    scroll_area::ScrollBarVisibility::AlwaysHidden
                })
                .show_rows(ui, 30., count, |ui, range| {
                    for i in range {
                        let e = &entries[count - 1 - i];
                        let a = region(ui, 30.);
                        let p = ui.painter();
                        let cols = columns(a, &WIDTHS);
                        line(p, a, a.bottom() - 0.5);
                        cell(p, cols[0], clock(e.at), BODY, false);
                        cell(p, cols[1], e.origin.label(), MUTED, false);
                        match &e.data {
                            Ok(q) => {
                                let col = if q.inside { MINT } else { RED };
                                cell(
                                    p,
                                    cols[2],
                                    if q.inside { "Im Band" } else { "Außerhalb" },
                                    col,
                                    false,
                                );
                                cell(p, cols[3], format!("{} %", signed(q.pct, 3)), col, false);
                                cell(p, cols[4], cash(q.usd, 2), BODY, false);
                                cell(p, cols[5], cash(q.stress, 2), BODY, false);
                                cell(p, cols[6], format!("{} s", q.skew()), BODY, false);
                                if q.gap {
                                    dot(p, a.left() + 8., a.center().y, AMBER);
                                }
                            }
                            Err(reason) => {
                                cell(p, cols[2], "Fehler", AMBER, false);
                                fit_left(
                                    p,
                                    Rect::from_min_max(cols[3].min + vec2(16., 0.), cols[6].max),
                                    reason,
                                    font(13.),
                                    MUTED,
                                );
                            }
                        }
                    }
                });
        });
        ui.add_space(12.);
        para(
            ui,
            "Die Quote zählt vollständige Pakete. Sie sagt nichts über die Zeit zwischen Abrufen aus. Ein Punkt markiert eine Messung nach Fehlern oder einer Pause ab 25 Sekunden. Eine Erholung ist das erste gültige Paket nach einem oder mehreren Fehlern.",
            MUTED,
        );
        para(
            ui,
            "Das Protokoll bleibt im Speicher bis zum nächsten Handelstag mit Abruf, bis zum Modellwechsel oder bis die App geschlossen wird.",
            MUTED,
        );
        self.monitor_link(ui, s);
    }
    fn monitor_link(&mut self, ui: &mut Ui, s: &State) {
        let a = region(ui, 38.);
        if button(
            ui,
            a.with_max_x(a.left() + 175.),
            "Vega-Monitor",
            Icon::Pulse,
            Quiet,
        ) {
            self.open(Dialog::Adjust, s);
        }
    }
}
