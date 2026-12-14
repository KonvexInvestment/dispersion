//! Signal panel of the overview: decision, reasons, correlation figures,
//! break-even with sensitivities and the Cboe comparison.
use super::*;
use dispersion::correlation::{SIGNAL_MINUTES, State as Decision};
use dispersion::report::Report;

fn tone(d: Decision) -> Ink {
    match d {
        Decision::Entry => MINT,
        Decision::Borderline => AMBER,
        Decision::NoEntry => BODY,
        Decision::NoSignal => RED,
    }
}

fn opt(v: Option<f64>) -> String {
    v.map_or("–".into(), pct)
}

impl Dashboard {
    pub(super) fn signal(&mut self, ui: &mut Ui, r: Rect, s: &State, report: &Report) {
        let p = ui.painter();
        panel(p, r);
        heading(
            ui,
            r,
            "Einstiegssignal",
            "Heuristik: „Einstieg prüfen“, wenn die Break-even-Korrelation nach Kosten mindestens 5 Punkte über der höheren realisierten Korrelation (21 und 63 Tage) liegt und der erwartete Ertrag auch bei 10 % niedrigerer realisierter Vola nicht negativ ist. Datenfehler haben Vorrang. Kein Backtest der Regel.",
        );
        let x = r.left() + PAD;
        let Some(sig) = &report.signal else {
            left(p, x, r.top() + 72., "Kein Signal (Daten)", bold(22.), RED);
            wrap(
                p,
                pos2(x, r.top() + 100.),
                r.width() - 2. * PAD,
                report
                    .signal_missing
                    .as_deref()
                    .unwrap_or("Keine Rohdaten im Scan."),
                font(13.5),
                MUTED,
            );
            return;
        };
        // A demo state is read at its own time stamp.
        let at = s.snap.as_deref().filter(|q| q.demo).map_or_else(now, |q| q.captured);
        let expired = at > sig.stamp + SIGNAL_MINUTES * 60;
        let ink = if expired { DIM } else { tone(sig.state) };
        let title = left(p, x, r.top() + 72., sig.state.label(), bold(22.), ink);
        let when = if expired {
            format!("verfallen  ·  Stand {}", clock(sig.stamp))
        } else {
            format!(
                "Stand {}  ·  gültig bis {}",
                clock(sig.stamp),
                clock(sig.stamp + SIGNAL_MINUTES * 60)
            )
        };
        left(p, title.right() + 16., r.top() + 74., when, font(12.8), MUTED);
        let mut y = r.top() + 96.;
        let half = (r.width() - 2. * PAD - GAP) / 2.;
        for why in sig.reasons.iter().take(3) {
            y += wrap(p, pos2(x, y), r.width() - 2. * PAD, why, font(13.), BODY) + 2.;
        }
        let c = report.correlation.as_ref();
        let cap = s.snap.as_ref().and_then(|q| q.capture.as_deref());
        let cor = |sym: &str| {
            cap.and_then(|c| c.reference(sym))
                .and_then(|x| x.last)
                .map_or("–".into(), |v| percent(v, 2))
        };
        let real = |i: usize| c.and_then(|c| c.realized.get(i).copied().flatten());
        let left_items = [
            ("Implizit · 0,5-Delta · Top 50", opt(c.and_then(|c| c.implied)), TEXT),
            ("COR1M  ·  COR3M", format!("{}  ·  {}", cor("COR1M"), cor("COR3M")), MUTED),
            (
                "Realisiert 21T  ·  63T",
                format!("{}  ·  {}", opt(real(0)), opt(real(1))),
                TEXT,
            ),
            (
                "Abdeckung der Gewichte",
                c.map_or("–".into(), |c| {
                    format!("{}  ·  {} Titel", pct(c.coverage), c.members.len())
                }),
                if c.is_some_and(|c| c.coverage >= 0.95) { BODY } else { RED },
            ),
        ];
        let right_items = [
            ("Break-even nach Kosten", opt(sig.base.rho), ink),
            (
                "bei 0,9σ  ·  1,1σ realisiert",
                format!("{}  ·  {}", opt(sig.low.rho), opt(sig.high.rho)),
                MUTED,
            ),
            (
                "E[P&L] bei ρ_f  ·  0,9σ",
                format!(
                    "{}  ·  {}",
                    sig.base.pnl_at_forecast.map_or("–".into(), |v| cash(v, 0)),
                    sig.low.pnl_at_forecast.map_or("–".into(), |v| cash(v, 0))
                ),
                BODY,
            ),
            (
                "Kosten bis Verfall",
                format!(
                    "{}  ·  {} Tage",
                    usd(report.costs.total()),
                    report.costs.days
                ),
                BODY,
            ),
        ];
        let top = (y + 6.).max(r.top() + 140.);
        let height = ((r.bottom() - 10. - top) / 4.).clamp(24., 34.);
        pairs(
            p,
            rect(r.left(), 0., half + 2. * PAD, 0.),
            top,
            height,
            &left_items,
        );
        pairs(
            p,
            rect(r.left() + half + GAP, 0., half + 2. * PAD, 0.),
            top,
            height,
            &right_items,
        );
    }
}
