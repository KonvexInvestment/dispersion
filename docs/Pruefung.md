# Prüfprotokoll · Version 0.4.0

Stand: 15.12.2026, vor Handelsbeginn. Die Live-Abnahme am 15.12.2026 steht noch aus (Abschnitt 8). Alle Abrufe bei Interactive Brokers (IB) waren lesend: keine Orders, keine Konto- oder Positionsdaten. Das Protokoll von 0.3.0 liegt unverändert im [Archiv](./archiv/Pruefung-0.3.0.md).

## 1. Ausgangslage: die Befunde am Code geprüft

Vor dem Umbau wurde jeder Befund der Fremdprüfung am Code und an den gespeicherten Daten nachvollzogen (Stand `9600582`, Astras Version 0.3.0).

| Befund | Am Code bestätigt |
|---|---|
| Kein Einstiegssignal | Die Überschrift „Long Dispersion“ war die Einstellung `reverse`, kein Signal. Die implizite Korrelation nutzte die Vega-Anteile des eigenen Korbs und die IV am gehandelten Strike, die realisierte die Varianz des Teilkorbs. Aus der Aufnahme vom 13.12. ergaben sich 21,48 % implizit, 12,92 % und 37,76 % realisiert. COR1M stand am 11.12. bei 23,04. Prämie, Break-even und COR1M/COR3M fehlten. |
| Strikes nach Open Interest | Rangfolge `ln(OI) − 36·|K/S − 1|` nach erfüllter OI-Grenze. Für SPXW ergab das 7300, 3,08 % über dem Kurs, mit Straddle-Delta −0,386. Strike 7100 hätte Delta 0,017 gehabt, scheiterte aber mit 356 Kontrakten an der OI-Grenze. Buch-Delta +7.252 $ je 1 % Gleichlauf, Theta −2.050 $ je Tag, kein Hedge-Instrument. |
| Faktor-Band ±1 % | Die summierten Standardfehler der Betas ergaben 424 $, das sind 13,7 % des Index-Vegas, bei einem Band von ±1 %. |
| Quartalszahlen | keine Logik vorhanden |
| IB-IV zu tief | Gemessen gegen die Cboe-Indizes: An Tagen mit SPX −1,5 % oder schwächer lag die IB-IV seit Oktober im Mittel 5,5 Punkte zu tief (AMZN), 3,2 (GOOGL) und 2,8 (AAPL), vor Oktober 0,3 bis 0,7 Punkte. Für GS und IBM war der Effekt kaum sichtbar, beim SPX gegen VIX 1,2 gegen 1,0. |
| Testdaten mit β = 1 | `tests/common/mod.rs` gab allen Titeln dieselbe IV-Reihe. |
| Taleb als Dekoration | Die IV-Schocks wurden mit `beta.level` skaliert und parallel je Leg angesetzt, ohne Smile. Die IB-Neubewertung war ebenso beta-skaliert. |

## 2. Unabhängige Belege

| Ergebnis | Beleg | Ergebnis am 14.12. |
|---|---|---|
| Optionsmathematik | Hull (Call 4,76, Put 0,81), 200 Punkte aus scipy, Payoff-Integration als zweite Methode (`tests/vol.rs`, `scripts/reference_vol.py`) | bestanden |
| Rechenweg vom Rohstoff zur Entscheidung | `scripts/audit.py` rechnet Strikes, Forward, IVs, Korrelation, Break-even, Mengen, Hedge, Kosten, Signal, Datenqualität, Betas und Bootstrap-Band aus dem Rohexport nach. Neun gezielte Fehler (Menge, Einheit, fehlender Titel, vertauschte Kontrakte, Vorzeichen, IV, Hedge, Beta, Qualitätsmarke) müssen auffallen. | Live-Scan: 604 Prüfungen, 0 Abweichungen, 9 von 9 Fehlern erkannt |
| Methodennähe zu Cboe | zeitgleicher COR1M-Wert. Erwartetes Band aus der Datenprobe: −2,43 bis +1,79 Punkte | Scan 1: 23,95 % gegen 23,75 (+0,20). Scan 2: 24,19 % gegen 24,00 (+0,19). Bestanden |
| ATM-IV gegen IB | eigene IV aus dem Mid gegen die IB-Modell-IV, zwei Strikes am Forward, beide Rechte. Grenzen: Median ≤ 0,3, 95-%-Quantil ≤ 1,0 Punkte | Scan 2: 204 Legs, Median 0,29, 95 % **1,08**. **Nicht bestanden** (Abschnitt 4) |
| Strikes nahe Delta null | IB-Deltas der gewählten Paare, |Δ_C + Δ_P| ≤ 0,10 | größter Wert 0,092, bestanden |
| Deltaneutral nach Hedge | Rest je Basiswert aus IB-Deltas: Aktie ≤ 1 Stück, Index ≤ ½ MES | größter Indexrest 1,63 Einheiten (Grenze 2,5), bestanden |
| Vega-neutral beim Start | Roh-Vega aus IB-Vegas, Rest ≤ 2 % | +12,74 $ (+0,38 %), bestanden |
| Datenqualität | Markierungen gegen Cboe-Spannen; erwartet AMZN 20.11., AAPL 05.11., GOOGL 10.12.; Fehlalarme vor Oktober ≤ 2 % | alle drei markiert. Fehlalarme: AAPL **5,9 %** und GOOGL **4,4 %** verfehlen das Ziel (Abschnitt 5) |
| Beta-Schätzer | bekannte Betas 0,4 bis 1,6: Abdeckung des 2-SE-Intervalls, Schrumpfung exakt, Kappung, keine Brücken, Bootstrap reproduzierbar (`tests/factor.rs`); Parität mit Python | bestanden |
| Prognosegüte von COR1M | Blockstudie, nicht überlappende 21-Tage-Blöcke, letzte 12 Monate | 11 Blöcke, COR1M nur in 6 über der realisierten Korrelation, im Mittel +1,3 Punkte. Ungünstig für die Strategie, unverändert berichtet |
| Nur lesend | `tests/readonly.rs` durchsucht `src/`, `examples/`, `tests/` und `scripts/` nach Order-, Konto-, Positions-, PnL- und Ausführungsaufrufen und nach den Modulen `ibapi::orders` und `ibapi::accounts` | bestanden. Die geplante Erweiterung des Loopback-Tests auf alle Scan-Pfade ist **nicht umgesetzt** |
| Demobild stimmig | Audit über den Export des Demostands | 527 Prüfungen, 0 Abweichungen, 9 von 9 Fehlern erkannt |
| Oberfläche | QA-Profile durch alle Ansichten und Dialoge bei 1380 × 900 und 990 × 620 | 17 Bilder je Größe. Zwei Überlappungen gefunden und behoben |
| Tests | `cargo test --release --locked --all-targets`, `cargo clippy … -D warnings` | 104 bestanden, 0 fehlgeschlagen, 2 ignoriert (TWS-Integration). Clippy ohne Befund |

## 3. Live-Scans am 14.12.2026

Beide Scans liefen während der US-Sitzung mit Echtzeitkursen (Client 19613), Verfall 15.01.2027, SPX und die 50 größten Werte nach SPY-Gewicht. Alle Werte stammen aus den gespeicherten Scans und dem Audit-Export. Scan 1 wurde dafür mit denselben Gewichten und ohne Quartalsdatei nachgerechnet, so wie er gelaufen war.

| | Scan 1 (21:31 Uhr) | Scan 2 (21:41 Uhr) |
|---|---:|---:|
| Paare | 51 | 51 |
| Abdeckung des Top-50-Gewichts | 100 % | 100 % |
| ρ implizit (0,5-Delta) | 23,95 % | 24,19 % |
| COR1M · COR3M · VIX | 23,75 · 20,48 · 24,09 | 24,00 · 20,55 · 24,17 |
| ρ realisiert 21 T · 63 T | 28,47 % · 22,31 % | 28,47 % · 22,31 % |
| ρ_BE nach Kosten (0,9σ · 1,1σ) | 19,73 % (11,39 · 25,90) | 19,86 % (12,22 · 25,52) |
| Kosten bis Verfall | 4.700 $ | 4.840 $ (Spreads 3.770, Hedge 1.070) |
| E[P&L] bei ρ_f: Basis · 0,9σ | −9.741 $ · −15.421 $ | −9.635 $ · −14.738 $ |
| Signal | Kein Signal (Daten): Quartalsdatei fehlte beim Scan | **Kein Einstieg** |
| Vega-Rest · Theta | +3 $ (+0,08 %) · −1.138 $/Tag | +13 $ (+0,38 %) · −1.001 $/Tag |
| Delta 1 %: ohne · mit Hedge | +1.174 $ · +30 $ | +14 $ · +112 $ |
| Dauer | 546 s | 532 s |

Der Hedge-Rest von +112 $ kommt fast ganz vom Index: Zwei Short-Straddles haben ein Delta von 1,6 SPX-Einheiten, ein MES deckt 5 ab. Ein ganzer MES würde den Rest vergrößern.

Risiko des Buchs aus Scan 2 (Sticky Strike, ohne Hedge, vor Spreads): Korrelation +10 Punkte −10.389 $, +25 Punkte −23.753 $, SPX +10 % bei unveränderten Aktien −74.850 $, sieben Tage Zeitablauf −7.233 $. Nach −10 % aller Kurse ist das Buch mit +1.227 $ je Volapunkt netto long Vega.

## 4. IV-Abgleich: warum er knapp scheitert

Drei Probeläufe zwischen 20:50 und 21:01 Uhr lagen mit 95-%-Quantilen von 0,86, 0,81 und 0,84 Punkten innerhalb der Grenze (164 bis 286 Legs). Scan 2 verfehlt sie mit 1,08 knapp. Die größten Abweichungen:

| Titel | Strike | Recht | eigene IV | IB-IV | Abstand |
|---|---:|---|---:|---:|---:|
| ABBV | 280 | Call | 30,47 % | 27,05 % | +3,42 |
| CAT | 530 | Call | 46,84 % | 45,19 % | +1,64 |
| DIS | 135 | Put | 24,48 % | 22,93 % | +1,56 |
| ABBV | 290 | Put | 27,50 % | 26,04 % | +1,46 |
| ABBV | 290 | Call | 27,43 % | 26,04 % | +1,39 |

Die wahrscheinliche Ursache ist eine Modellgrenze: Die eigene Rechnung ist europäisch (Black-76 auf dem Parity-Forward), Aktienoptionen sind amerikanisch. Der ABBV-Call 280 liegt im Geld. Fällt ein Dividendentermin vor den Verfall, hat die vorzeitige Ausübung einen Wert, den das europäische Modell der IV zuschlägt. **Nicht geprüft** ist, ob ABBV vor dem 15.01.2027 ex Dividende geht. Der Parity-Forward preist bis Verfall 0,90 $ ein (0,31 % des Kurses). Über alle Titel streut diese Größe aber um etwa ±0,2 %, als Beleg reicht sie nicht. Ein Zeitversatz zwischen Aktienkurs und Optionsquote ist als zweite Ursache nicht ausgeschlossen. Für die Korrelation zählt die 0,5-Delta-IV, die an beiden Rechten aus dem Smile kommt. Ein Titel mit Ex-Tag vor Verfall wird bisher nicht markiert.

## 5. Datenqualität der IB-IV und Faktor-Diagnose

Geprüft wurden sechs Paare mit eigenem Cboe-Index über 250 Handelstage. Ergebnis im Einzelnen: [Modell.md, Abschnitt 8](./Modell.md#8-datenqualität-der-ib-iv-und-faktor-diagnose).

- Die drei erwarteten Fehltage sind markiert: AMZN 20.11. (−12,4 Punkte), AAPL 05.11. (−5,8), GOOGL 10.12. (−7,3).
- Von 51 Markierungen seit Oktober liegen 48 im Minus. Nur 16 fallen auf die sechs Tage der Kalenderregel (SPX −1,5 % oder schwächer). Für Titel ohne Cboe-Referenz bleibt die Bereinigung deshalb unvollständig.
- Fehlalarme vor Oktober: 0,7 % bei SPX, AMZN, GS und IBM. AAPL kommt auf 5,9 % (8 von 135 Tagen), GOOGL auf 4,4 % (6 von 136). Die Regel wurde danach nicht angepasst.
- Faktor-Rest des vega-neutralen Buchs: −885 $ je SPX-Volapunkt (−26,7 % des Index-Vegas), 90-%-Band −1.438 bis −350 $ (−43 % bis −11 %). Ohne Bereinigung −1.192 $ (−36 %).

## 6. Quartalstermine

Die Quartalsdatei vom 14.12. enthält 50 Zeilen mit je zwei Quellen. Meist sind das die Pressemitteilung beim Unternehmen oder bei der SEC und ein Kalender von Nasdaq/Zacks oder TipRanks.

- 4 Titel mit bestätigtem Termin vor Verfall, gesperrt: MU 17.12. (nach Börsenschluss), JPM und WFC 14.01., BAC 15.01. (je vor Börsenbeginn).
- 1 Titel ungeprüft, gesperrt: UNH. Der Termin ist nicht angekündigt, frühere Q4-Berichte kamen zwischen dem 12. und 16. Januar.
- 45 Titel ohne Termin bis Verfall. Nur bei GS (19.01.) und JNJ (26.01.) ist der nächste Termin vom Unternehmen angekündigt. Bei 43 Titeln stützt sich „kein Termin vor Verfall“ auf eine Kalenderschätzung für den nächsten Termin. Am knappsten ist NFLX: geschätzt 19.01., vier Tage nach Verfall. Eine frühere Ankündigung würde den Titel betreffen.

Die Quartalsdatei liegt nur lokal und ist nicht Teil des Repos.

## 7. Abnahme-CLI

`examples/acceptance.rs` prüft auf demselben Rechenweg wie die App und schreibt nur nach `local/acceptance/`:

```sh
DISPERSION_HOME=… cargo run --release --example acceptance -- check [scan.json] [--neu]
DISPERSION_HOME=… cargo run --release --example acceptance -- reprice
DISPERSION_HOME=… cargo run --release --example acceptance -- monitor 60
```

`check` legt das Modell samt Start-Hedge fest. `reprice` vergleicht die IB-Neubewertung (`calculateOptionPrice`) für Spot ±1 % und ±5 %, IV ±1 Punkt und −5 % mit +8 Punkten je Leg, je Seite und netto. `monitor` misst Zeitabdeckung, größte Lücke und Versatz. Der Probelauf von `check` auf Scan 2 ergab das Bild aus Abschnitt 2: Bis auf den IV-Abgleich ist alles bestanden.

## 8. Live-Abnahme am 15.12.2026 (ausstehend)

| Zeit (Berlin) | Schritt | bestanden, wenn |
|---|---|---|
| vor 15:30 | Gewichte (Stand 11.12.) und Quartalsdatei im Datenordner, Prüfdatum der Quartalsdatei aktuell | Signal nicht durch Eingangsdaten gesperrt |
| 15:45 | IB-Scan, danach `acceptance check` und Audit (`export`, `audit.py --selftest`) | Audit 0 Abweichungen; IV-Median ≤ 0,3 und 95 % ≤ 1,0; COR1M-Abstand in [−2,43; +1,79]; |Δ| ≤ 0,10; Hedge-Rest im Rahmen; Vega-Rest ≤ 2 % |
| 16:00–17:00 | `acceptance monitor 60` | Zeitabdeckung ≥ 90 %, größte Lücke ≤ 60 s, Versatz ≤ 12 s |
| 17:00 | `acceptance reprice` | je Leg 2 % oder 5 $, je Seite 2 % oder 25 $, netto 2 % oder 50 $ |
| 18:30 und 21:30 | neuer Scan mit `check` | COR1M-Abstand im Band; um 21:30 Hedge-Rest gegen den Start-Hedge berichtet |
| nach 22:00 | Frozen-Lauf: Scan und `reprice` auf eingefrorenen Kursen | Signal „Kein Signal (Daten)“ wegen Frozen; Neubewertung wie oben |

Die Ergebnisse folgen hier, auch Fehlschläge.

## 9. Geheimnisprüfung vor der Veröffentlichung

Zwei unabhängige Durchläufe am 14. und 15.12.2026:

- Eigene Mustersuche über alle 294 Objekte der Historie: Kontonummern im IB-Format, E-Mail-Adressen, Heimat- und Laufwerkspfade, IP-Adressen, Tokens, private Schlüssel, Passwörter, Personennamen, Hostnamen. Einziger Treffer ist `127.0.0.1`, die lokale TWS-Adresse. Autor und Committer aller Commits sind KonvexInvestment, keine Nachricht enthält einen Sitzungslink. `target`, `local`, `release` und Testergebnisse kommen in der Historie nicht vor. Die einzigen Binärdateien sind die zwei Demobilder, ohne Metadaten-Blöcke.
- gitleaks 8.30.1 mit Standardregeln: `gitleaks git --log-opts=--all` über 26 Commits und `gitleaks dir` über den ganzen Arbeitsordner einschließlich der nicht versionierten Ordner (2,55 GB). Beide ohne Fund.

Beides sucht nach Mustern. Ein Geheimnis in einer Form, die keine Regel kennt, fände keiner der beiden Läufe.

## 10. Offene Punkte

- IV-Abgleich verfehlt das 95-%-Ziel knapp, vermutlich wegen amerikanischer Ausübung (Ursache nicht belegt). Eine Markierung für Titel mit Ex-Tag vor Verfall fehlt.
- Die Erweiterung des Loopback-Tests auf alle Scan-Pfade ist nicht umgesetzt. Die Quelltextprüfung deckt die Aufrufe ab, nicht das Verhalten am Protokoll.
- Fehlalarmrate der Qualitätsprüfung bei AAPL und GOOGL über dem Ziel. Die Kalenderregel erfasst nur einen Teil der fehlerhaften Tage.
- Quartalstermine für 43 Titel aus Kalenderschätzungen.
- Keine Prüfung der Signalregel über die Zeit (kein Backtest). Die COR1M-Studie ist eine Benchmark.
