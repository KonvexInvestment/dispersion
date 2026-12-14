use super::*;
use anyhow::Context as _;
use chrono::{DateTime, Utc};
fn quoted(raw: &str) -> String {
    let prefix = if raw.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!(
        "\"{prefix}{}\"",
        raw.replace('"', "\"\"").replace(['\n', '\r'], " ")
    )
}
pub(super) fn csv(s: &State) -> anyhow::Result<String> {
    let r = s.report.as_ref().context("Kein Korb vorhanden")?;
    let q = s.snap.as_ref().context("Scan fehlt")?;
    let mode = if s.offline {
        "Offline"
    } else {
        s.mode(now()).label()
    };
    let check = if r.checks.is_empty() {
        "Modellgrenzen eingehalten".to_owned()
    } else {
        r.checks.join(" / ")
    };
    let side = if s.plan.reverse {
        "Short Dispersion"
    } else {
        "Long Dispersion"
    };
    let dec = |x: f64| x.to_string().replace('.', ",");
    let time = |t: i64| {
        DateTime::<Utc>::from_timestamp(t, 0)
            .map(|t| t.to_rfc3339())
            .unwrap_or_default()
    };
    let mut out = String::from(
        "\u{feff}Modell;Datenmodus;Check;Abruf UTC;Verfall;Symbol;Klasse;ConID;IB-Symbol;Strike;Recht;Stück;Multiplikator;Kurs;Bid;Ask;OI;IV dezimal;Delta;Gamma;Theta;Vega;IV-Beta;Faktor-Vega USD;Vega-Anteil Aktie;Korbrest USD;OI-Abruf UTC;Mengenbasis UTC;Modellpreis;Scan UTC\r\n",
    );
    for row in &r.book.rows {
        for (right, t) in [("Call", &row.call), ("Put", &row.put)] {
            let record = [
                quoted(side),
                quoted(mode),
                quoted(&check),
                quoted(&time(t.received)),
                q.expiry.to_string(),
                quoted(&row.symbol),
                quoted(&row.class),
                t.id.to_string(),
                quoted(&t.local),
                dec(row.strike),
                right.to_owned(),
                row.qty.to_string(),
                "100".to_owned(),
                dec(t.spot),
                dec(t.bid),
                dec(t.ask),
                t.oi.to_string(),
                dec(t.iv),
                dec(t.delta),
                dec(t.gamma),
                dec(t.theta),
                dec(t.vega),
                dec(row.beta.level),
                dec(t.vega * 100. * row.qty as f64 * row.beta.level),
                dec(row.weight),
                dec(r.book.residual),
                quoted(&time(row.oi_time)),
                quoted(&time(s.fixed)),
                dec(t.model),
                quoted(&time(q.captured)),
            ];
            out.push_str(&record.join(";"));
            out.push_str("\r\n");
        }
    }
    Ok(out)
}
pub(super) fn pnl_csv(s: &State) -> anyhow::Result<String> {
    let rows = s.performance()?;
    let q = s.snap.as_ref().context("Scan fehlt")?;
    let mode = if s.offline {
        "Offline"
    } else {
        s.mode(now()).label()
    };
    let mut out = String::from(
        "\u{feff}Modell;Status;Datenmodus;Referenz UTC;Abruf UTC;Verfall;Serie;Call ConID;Put ConID;Straddles;Multiplikator;Basis Mitte;Marke Mitte;Einstieg Spread USD;Ausstieg Spread USD;Mitte P&L USD;Nach Spreads USD;Modell P&L USD;Ohne Anfangsdelta USD;Delta USD;Gamma USD;IV SPX-Faktor USD;IV relativ USD;Theta USD;Modellrest USD;Mitte minus Modell USD;SPX-IV Bewegung Pkt.\r\n",
    );
    let time = |t| {
        DateTime::<Utc>::from_timestamp(t, 0)
            .map(|d| d.to_rfc3339())
            .unwrap_or_default()
    };
    let dec = |x: f64| x.to_string().replace('.', ",");
    let active = s.has_mark();
    let amount = |x: f64| if active { dec(x) } else { String::new() };
    for line in rows.lines {
        let v = line.values;
        let record = [
            quoted(if s.plan.reverse {
                "Short Dispersion"
            } else {
                "Long Dispersion"
            }),
            quoted(if active { "Vergleich" } else { "Nur Referenz" }),
            quoted(mode),
            quoted(&time(s.fixed)),
            if active {
                quoted(&time(s.quote_time()))
            } else {
                String::new()
            },
            q.expiry.to_string(),
            quoted(&line.symbol),
            line.call.to_string(),
            line.put.to_string(),
            line.qty.to_string(),
            "100".into(),
            dec(line.base),
            amount(line.mark),
            dec(v.entry),
            amount(v.exit),
            amount(v.mid),
            amount(v.bid_ask()),
            amount(v.model),
            amount(v.static_delta()),
            amount(v.delta),
            amount(v.gamma),
            amount(v.common),
            amount(v.relative()),
            v.theta.map(amount).unwrap_or_default(),
            amount(v.unexplained()),
            amount(v.difference()),
            amount(rows.index_iv_points),
        ];
        out.push_str(&record.join(";"));
        out.push_str("\r\n");
    }
    Ok(out)
}
/// TWS "Import Financial Instruments" format. ConIDs only, no quantity,
/// side, price or order fields. A watchlist is not a basket order.
pub(super) fn tws_list(r: &Report) -> anyhow::Result<String> {
    let mut ids = std::collections::BTreeSet::new();
    let mut out = String::new();
    for row in &r.book.rows {
        for id in [row.call.id, row.put.id] {
            anyhow::ensure!(
                id > 0 && ids.insert(id),
                "Fehlende oder doppelte IB-Kennung"
            );
            out.push_str(&format!("CON,{id},SMART\r\n"));
        }
    }
    Ok(out)
}
pub(super) fn journal_csv(s: &State) -> anyhow::Result<String> {
    let q = s.snap.as_ref().context("Kein IB-Scan")?;
    let r = s.basis.as_ref().context("Keine Modellreferenz")?;
    anyhow::ensure!(!s.journal.events.is_empty(), "Sitzung hat noch keine Daten");
    let time = |t| {
        DateTime::<Utc>::from_timestamp(t, 0)
            .map(|d| d.to_rfc3339())
            .unwrap_or_default()
    };
    let dec = |x: f64| x.to_string().replace('.', ",");
    let source = if cfg!(feature = "qa") && s.offline {
        "Offline-Test"
    } else {
        anyhow::ensure!(!s.offline, "Kein Live-Protokoll im Offline-Modus");
        "IB"
    };
    let mut out = String::from(
        "\u{feff}Quelle;Modell_UTC;Verfall;SPXW_Paare;Serien;Toleranz_pct;Abruf_UTC;Herkunft;Status;Aeltester_Abruf_UTC;Versatz_s;Index_Vega_USD;Band_USD;Faktor_USD;Rest_pct;Stress_USD;Luecke_davor;Fehler\r\n",
    );
    for e in &s.journal.events {
        let mut row = vec![
            source.to_string(),
            time(s.fixed),
            q.expiry.to_string(),
            r.book.rows[0].qty.to_string(),
            (2 * r.book.rows.len()).to_string(),
            dec(s.plan.tolerance),
            time(e.at),
            e.origin.label().to_string(),
        ];
        match &e.data {
            Ok(v) => row.extend([
                if v.inside { "Im Band" } else { "Außerhalb" }.to_owned(),
                time(v.oldest),
                v.skew().to_string(),
                dec(v.index),
                dec(v.band),
                dec(v.usd),
                dec(v.pct),
                dec(v.stress),
                i32::from(v.gap).to_string(),
                String::new(),
            ]),
            Err(message) => {
                row.push("Fehler".into());
                row.resize(17, String::new());
                row.push(quoted(message));
            }
        }
        out.push_str(&row.join(";"));
        out.push_str("\r\n");
    }
    Ok(out)
}

impl Dashboard {
    pub(super) fn export(&mut self, s: &State) {
        let Some(q) = &s.snap else { return };
        let list = self.dialog == Some(Dialog::Watchlist);
        let journal = self.dialog == Some(Dialog::Journal);
        let pnl = self.page == Page::Pnl && !list;
        let prefix = if journal {
            "Vega_Protokoll"
        } else if list {
            "TWS_Watchlist"
        } else if pnl {
            "Modell_PnL"
        } else {
            "Dispersion"
        };
        let name = if journal {
            format!(
                "{prefix}_{}_{}.csv",
                s.journal.date.unwrap_or_else(today),
                q.expiry
            )
        } else {
            format!("{prefix}_{}_{}.csv", q.expiry, s.mode(now()).label())
        };
        let res = (|| -> anyhow::Result<()> {
            let payload = if journal {
                journal_csv(s)?
            } else if list {
                tws_list(s.report.as_deref().context("Kein Korb")?)?
            } else if pnl {
                pnl_csv(s)?
            } else {
                csv(s)?
            };
            let Some(file) = rfd::FileDialog::new()
                .set_title(if journal {
                    "Sitzungsprotokoll exportieren"
                } else if list {
                    "TWS-Beobachtungsliste speichern"
                } else if pnl {
                    "Modell-P&L exportieren"
                } else {
                    "Modellpositionen exportieren"
                })
                .set_file_name(&name)
                .add_filter("Tabelle (CSV)", &["csv"])
                .save_file()
            else {
                return Ok(());
            };
            anyhow::ensure!(
                file.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("csv")),
                "Dateiendung .csv erforderlich"
            );
            std::fs::write(&file, payload)?;
            if list {
                self.dialog = None;
            }
            self.toast = Some(("CSV gespeichert".to_owned(), Instant::now()));
            Ok(())
        })();
        self.perform(res, false);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn tws_watchlist_is_only_the_conids_of_the_displayed_series() {
        let snap = crate::common::fixture();
        let mut r = dispersion::report::analyze(&snap, &Default::default(), None, None).unwrap();
        let ids = r
            .book
            .rows
            .iter()
            .flat_map(|row| [row.call.id, row.put.id])
            .collect::<Vec<_>>();
        let output = super::tws_list(&r).unwrap();
        assert_eq!(output.lines().count(), 22);
        for (line, id) in output.lines().zip(&ids) {
            assert_eq!(line, format!("CON,{id},SMART"));
        }
        r.book.rows[1].call.id = ids[0];
        assert!(super::tws_list(&r).is_err());
    }
    #[test]
    fn protects_text_fields_against_spreadsheet_formulas() {
        assert_eq!(super::quoted(" =SUM(1)"), "\"' =SUM(1)\"");
        assert_eq!(super::quoted("x\"y"), "\"x\"\"y\"");
    }
}
