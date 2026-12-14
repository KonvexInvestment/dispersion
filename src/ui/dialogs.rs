mod analysis;
mod feed;
mod journal;
mod risk;
use super::*;
use anyhow::{Context as _, Result};
use dispersion::market::Leg;
use std::ops::RangeInclusive;

fn para(ui: &mut Ui, msg: impl ToString, color: Ink) {
    let g = ui
        .painter()
        .layout(msg.to_string(), font(14.), color, ui.available_width() - 2.);
    let r = region(ui, g.size().y + 13.);
    ui.painter().galley(r.min, g, color);
}
fn subtitle(ui: &mut Ui, t: &str) {
    let r = region(ui, 36.);
    left(ui.painter(), r.left(), r.center().y, t, bold(16.), TEXT);
}
fn separator(ui: &mut Ui) {
    let r = region(ui, 18.);
    line(ui.painter(), r, r.center().y);
}
fn group(ui: &Ui, r: Rect, name: &str, options: &[&str], v: usize) -> usize {
    left(ui.painter(), r.left(), r.top() + 11., name, med(13.5), BODY);
    segments(ui, row(r, 26., 36.), name, options, v)
}
fn input<T: emath::Numeric>(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    value: &mut T,
    range: RangeInclusive<T>,
    speed: f64,
    places: usize,
) {
    let p = ui.painter();
    left(p, r.left(), r.top() + 11., label, med(13.5), BODY);
    let b = row(r, 26., 36.);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(label)
            .max_rect(b)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ctrl = DragValue::new(value)
        .speed(speed)
        .range(range)
        .fixed_decimals(places)
        .custom_formatter(move |v, _| format!("{v:.places$}").replace('.', ","))
        .custom_parser(|s| {
            s.trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
        });
    let response = child.add_sized(b.size(), ctrl);
    #[cfg(feature = "qa")]
    super::qa::register(&child, response.rect, label);
    response.on_hover_text("Klicken zum Eingeben oder waagerecht ziehen");
}
fn footer(ui: &mut Ui, action: &str, icon: Icon, enabled: bool) -> (bool, bool) {
    ui.add_space(6.);
    let r = region(ui, 43.);
    let x = r.right() - 192.;
    let cancel = button(
        ui,
        rect(x - 139., r.top(), 128., 39.),
        "Abbrechen",
        Icon::Close,
        Quiet,
    );
    let ok = button(
        ui,
        rect(x, r.top(), 192., 39.),
        action,
        icon,
        if enabled { Primary } else { Off },
    );
    (cancel, ok)
}
fn date_value(text: &str) -> Result<NaiveDate> {
    let s = text.trim();
    NaiveDate::parse_from_str(s, "%d.%m.%Y")
        .or_else(|_| NaiveDate::parse_from_str(s, "%Y-%m-%d"))
        .context("Verfall als TT.MM.JJJJ eingeben.")
}
fn table(ui: &mut Ui, headers: &[&str], values: &[Vec<String>]) {
    let w = ui.available_width();
    let x0 = 0.32;
    let col = (1. - x0) / (headers.len() - 1) as f32;
    for (i, cells) in std::iter::once(headers.iter().map(|x| x.to_string()).collect::<Vec<_>>())
        .chain(values.iter().cloned())
        .enumerate()
    {
        let r = region(ui, 31.);
        let p = ui.painter();
        if i == 0 {
            p.rect_filled(r, 5, INSET);
        } else {
            line(p, r, r.bottom() - 0.5);
        }
        let ink = if i == 0 { MUTED } else { BODY };
        fit_left(
            p,
            rect(r.left() + 11., r.top(), w * x0 - 19., r.height()),
            &cells[0],
            if i == 0 { med(12.5) } else { font(13.25) },
            ink,
        );
        for (k, v) in cells.iter().enumerate().skip(1) {
            let mut f = if i == 0 { med(12.5) } else { med(13.25) };
            let tw = width(p, v, f.clone());
            if tw > w * col - 17. {
                f.size = (f.size * (w * col - 17.) / tw).max(10.);
            }
            right(
                p,
                r.left() + w * (x0 + col * k as f32) - 12.,
                r.center().y,
                v,
                f,
                ink,
            );
        }
    }
    ui.add_space(11.);
}
fn details(ui: &mut Ui, list: &[(&str, String, Ink)]) {
    let r = region(ui, 33. * list.len() as f32 + 13.);
    let p = ui.painter();
    block(p, r, 8, BAR, LINE);
    pairs(p, r, 6., 33., list);
    ui.add_space(13.);
}

impl Dashboard {
    pub(super) fn modal(&mut self, ctx: &Context, s: &State, dlg: Dialog) {
        let (title, w) = match dlg {
            Dialog::Universe => ("Eingangsdaten".into(), 742.),
            Dialog::Strategy => ("Strategie einstellen".to_string(), 622.),
            Dialog::Scan => ("IB-Scan".into(), 742.),
            Dialog::Review => ("Neuen Scan vergleichen".into(), 790.),
            Dialog::Watchlist => ("TWS-Beobachtungsliste".into(), 620.),
            Dialog::Journal => ("Sitzungsprotokoll · Vega-Rest".into(), 824.),
            Dialog::Shock => ("IB-Neubewertung".into(), 734.),
            Dialog::Delta => ("Delta je Basiswert".into(), 695.),
            Dialog::Detail => (format!("{}   ·   Straddle", self.inspected), 675.),
            Dialog::Compare => ("10 oder 15 Aktien".into(), 753.),
            Dialog::Model => ("Verfahren und Grenzen".into(), 680.),
            Dialog::Checks => ("Modellgrenzen".into(), 650.),
            Dialog::Adjust => ("Vega-Monitor".into(), 678.),
        };
        let frame = Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1., DETAIL))
            .inner_margin(23)
            .corner_radius(15);
        let id = Id::unique(("dialog", format!("{dlg:?}")));
        let area = Modal::default_area(id)
            .default_size(vec2(w + 47., ctx.content_rect().height() - 32.))
            .fade_in(false);
        let res = Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Ink::from_black_alpha(155))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.set_max_height(ctx.content_rect().height() - 77.);
                let top = region(ui, 47.);
                left(
                    ui.painter(),
                    top.left(),
                    top.top() + 15.,
                    &title,
                    bold(22.5),
                    TEXT,
                );
                let close = rect(top.right() - 35., top.top() - 2., 35., 34.);
                let resp = hit(ui, close, "Fenster schließen");
                if resp.hovered() {
                    ui.painter().rect_filled(close, 6, LINE);
                }
                icon(ui.painter(), close.center(), 17., Icon::Close, MUTED);
                if resp.clicked() {
                    self.dialog = None;
                }
                ScrollArea::vertical()
                    .id_salt("Dialoginhalt")
                    .max_height(ctx.content_rect().height() - 138.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(w - 7.);
                        if let Some(e) = &self.local_error {
                            para(ui, e, RED);
                        }
                        if let Some(e) = &s.issue
                            && matches!(
                                dlg,
                                Dialog::Strategy
                                    | Dialog::Scan
                                    | Dialog::Review
                                    | Dialog::Shock
                                    | Dialog::Adjust
                            )
                        {
                            para(ui, e, RED);
                        }
                        if let Some(j) = &s.progress {
                            let a = region(ui, 43.);
                            left(
                                ui.painter(),
                                a.left(),
                                a.top() + 9.,
                                &j.label,
                                med(13.5),
                                MINT,
                            );
                            progress(ui, row(a, 26., 4.), j.done, j.total);
                        }
                        match dlg {
                            Dialog::Universe => self.inputs_form(ui, s),
                            Dialog::Strategy => self.strategy(ui, s),
                            Dialog::Scan => self.scan_form(ui, s),
                            Dialog::Review => self.review(ui, s),
                            Dialog::Watchlist => self.watchlist(ui, s),
                            Dialog::Journal => self.journal(ui, s),
                            Dialog::Shock => self.reprice(ui, s),
                            Dialog::Detail => self.inspect(ui, s),
                            Dialog::Delta => self.delta(ui, s),
                            Dialog::Compare => self.compare(ui, s),
                            Dialog::Checks => self.checks(ui, s),
                            Dialog::Adjust => self.adjust(ui, s),
                            Dialog::Model => self.model(ui, s),
                        }
                    });
            });
        if res.should_close() && self.dialog == Some(dlg) {
            self.dialog = None;
        }
    }
    fn inspect(&mut self, ui: &mut Ui, s: &State) {
        let (Some(q), Some(rep)) = (&s.snap, &s.report) else {
            return;
        };
        let Some(r) = rep.book.rows.iter().find(|r| r.symbol == self.inspected) else {
            return;
        };
        let a = region(ui, 37.);
        let tag = pill(
            ui.painter(),
            a.left(),
            a.top() + 11.,
            if r.qty > 0 { "Long" } else { "Short" },
            tonality(r.qty as f64),
        );
        left(
            ui.painter(),
            tag.right() + 13.,
            a.top() + 11.,
            format!(
                "{} × Call + Put   ·   Strike {}   ·   {}   ·   {}",
                r.qty.abs(),
                strike(r.strike),
                date(q.expiry),
                if q.demo { "Demo" } else { s.mode(now()).label() }
            ),
            med(13.5),
            BODY,
        );
        let make =
            |label: &str, f: fn(&Leg) -> String| vec![label.to_string(), f(&r.call), f(&r.put)];
        table(
            ui,
            &["IB-Modell", "Call", "Put"],
            &[
                make("IB-Symbol", |l| l.local.clone()),
                make("ConID", |l| l.id.to_string()),
                make("Geld / Brief", |l| {
                    format!("{} / {}", num(l.bid, 2), num(l.ask, 2))
                }),
                make("Modellpreis", |l| amount(l.model)),
                make("Open Interest", |l| num(l.oi as f64, 0)),
                make("IV", |l| percent(l.iv * 100., 2)),
                make("Delta", |l| num(l.delta, 4)),
                make("Gamma", |l| num(l.gamma, 6)),
                make("Vega", |l| num(l.vega, 4)),
                make("Theta", |l| num(l.theta, 4)),
                make("Abruf", |l| when(l.received)),
            ],
        );
        details(
            ui,
            &[
                ("Faktor-Vega", cash(r.factor, 2), tonality(r.factor)),
                (
                    "IV-Beta · regulär / Stress",
                    format!("{} / {}", num(r.beta.level, 3), num(r.beta.stress, 3)),
                    TEXT,
                ),
                (
                    "Korrelation der IV-Änderungen zum SPX",
                    num(r.beta.fit, 3),
                    TEXT,
                ),
                (
                    "Delta · pro Kurspunkt",
                    cash(100. * r.qty as f64 * (r.call.delta + r.put.delta), 2),
                    TEXT,
                ),
                (
                    "OI-Limit in Straddles",
                    r.cap.to_string(),
                    if r.qty.abs() >= r.cap { AMBER } else { TEXT },
                ),
            ],
        );
        para(
            ui,
            "Oben stehen die einzelnen Optionen vor dem Multiplikator. Unten siehst du die gesamte Position. OI sagt nichts über die zu diesen Kursen verfügbare Ausführungsgröße.",
            MUTED,
        );
        let a = region(ui, 36.);
        if button(
            ui,
            a.with_max_x(a.left() + 171.),
            "ConIDs kopieren",
            Icon::None,
            Quiet,
        ) {
            ui.ctx().copy_text(format!("{}\t{}", r.call.id, r.put.id));
            self.toast = Some(("ConIDs kopiert".to_string(), Instant::now()));
        }
        right(
            ui.painter(),
            a.right(),
            a.center().y,
            format!("OI-Abruf  ·  {}", when(r.oi_time)),
            font(12.5),
            MUTED,
        );
    }

    fn model(&mut self, ui: &mut Ui, s: &State) {
        for (t, v) in [
            (
                "Signal",
                "Implizite Korrelation nach der Konvention von Cboe: SPX und die 50 größten Werte nach SPY-Gewicht, je 0,5-Delta-IV aus dem eigenen Smile des Handelsverfalls. Dagegen steht die realisierte Korrelation mit denselben Gewichten über 21 und 63 Tage; es zählt der höhere Wert. Die Break-even-Korrelation enthält Spreads und Hedgekosten bis Verfall. „Einstieg prüfen“ verlangt 5 Punkte Abstand und keinen erwarteten Verlust bei 0,9-facher Aktienvola. Das Signal verfällt nach 30 Minuten.",
            ),
            (
                "Buch",
                "Je Titel der Strike mit dem kleinsten Straddle-Delta unter den OI- und Spreadgrenzen. Die Mengen gleichen das Roh-Vega aus IB aus: Summe der Aktien-Straddles gegen den SPXW-Short, Ziel je Titel nach Indexgewicht. Titel mit Quartalszahlen vor Verfall oder ungeprüftem Termin kommen nicht in den Korb.",
            ),
            (
                "Hedge",
                "Aktien in Stück, der Index in MES oder SPY. Der Hedge wird beim Festlegen bestimmt und mit dem Modell gespeichert. Danach zeigt die App den Rest gegen diesen Start-Hedge und daneben, was ein neuer Hedge hielte. Ganze MES lassen bei kleinen Indexpositionen einen Rest.",
            ),
            (
                "Faktor-Diagnose",
                "IV-Betas der Korbtitel zum SPX auf Tagen ohne bekannte Fehler der IB-IV, mit 90-%-Band aus einem Block-Bootstrap. Sie zeigt, wie viel Vega bei einem gemeinsamen Volaschock offen bleibt, und ändert keine Mengen.",
            ),
            (
                "Risiko und Grenzen",
                "Jedes Leg wird mit Black-76 auf seinem Forward neu bewertet: Sticky Strike, Sticky Moneyness oder mit steilerem Index-Skew. Die IB-Neubewertung dient als Gegenprobe. Aktienoptionen sind amerikanisch; das Modell rechnet europäisch auf dem Parity-Forward. Keine Orders, keine Margin, kein Depotabgleich.",
            ),
        ] {
            subtitle(ui, t);
            para(ui, v, MUTED);
        }
        if let Some(r) = &s.report {
            para(
                ui,
                format!(
                    "Vega-Rest {} ({} % des SPXW-Vegas, Band ±{}) bei +1 IV-Punkt für alle Werte.{}",
                    cash(r.book.residual, 0),
                    signed(r.book.pct, 2),
                    percent(s.plan.tolerance, 1),
                    r.factor.as_ref().map_or(String::new(), |f| format!(
                        " Faktor-Rest {} % des Index-Vegas.",
                        signed(f.pct(f.residual), 1)
                    ))
                ),
                BODY,
            );
        }
    }
}
