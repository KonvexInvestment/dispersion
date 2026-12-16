# Prüfprotokoll · Version 0.4.0

Stand: 16.12.2026, nach der Live-Abnahme (Abschnitt 8). Alle Abrufe bei Interactive Brokers (IB) waren lesend: keine Orders, keine Konto- oder Positionsdaten. Das Protokoll von 0.3.0 liegt unverändert im [Archiv](./archiv/Pruefung-0.3.0.md).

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
| Tests | `cargo test --release --locked --all-targets`, `cargo clippy … -D warnings` | 104 bestanden, 0 fehlgeschlagen, 2 ignoriert (TWS-Integration). Clippy ohne Befund. Nach den vier Korrekturen vom 16.12. (Stand `d73a70b`): 109 bestanden, 0 fehlgeschlagen, 2 ignoriert |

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

## 8. Live-Abnahme am 16.12.2026

Geplant war Dienstag, der 15.12. Die Abnahme lief einen Tag später, am Mittwoch, 16.12., von 16:17 bis 22:33 Uhr Berlin gegen die laufende TWS, nur lesend. Sie deckte vier Fehler im Scan auf. Alle vier sind am selben Abend korrigiert und mit einem neuen Lauf geprüft (8.1, 8.6, 8.7). Datenordner `local/abnahme/` mit den Gewichten vom 11.12. (5 Tage alt, erlaubt 10) und der Quartalsdatei mit Prüfdatum 14.12. (2 Tage alt, erlaubt 7). Verfall 15.01.2027. Grundlage der Abnahme ist Scan 5 mit Stand `e1b51d9`.

### 8.1 Nachmittag: gescheiterte Scans und zwei Korrekturen

| Scan | Start | Stand | Paare | Ausschlüsse |
|---|---|---|---:|---|
| 1 | 16:17 | `071c7c0` | 17 | 34 Strike-Listen nach 45 s nicht geliefert, SPY ohne Geldkurs |
| 2 | 16:27 | `071c7c0` | 13 | 38 Strike-Listen, SPY |
| 3 | 16:38 | `071c7c0` | 10 | 40 Strike-Listen, NVDA ohne Optionswerte, SPY |
| 4 | 16:49 | `e1b51d9` | 50 | NVDA ohne Optionswerte, SPY ohne Geldkurs |
| 5 | 17:01 | `e1b51d9` | 50 | GOOGL ohne Optionswerte |

- **Strike-Listen.** Am 14.12. lieferten beide Scans mit demselben Code alle 51 Paare. Heute kam die Liste aller Optionen eines Verfalls bei den meisten Titeln nicht innerhalb von 45 s. Einzeln abgefragt dauerte sie 0,1 s (KO), 5,0 s (MCD) und 5,2 s (TSLA). IB beantwortet diese Anfragen offenbar nacheinander. Zehn gleichzeitige Scan-Aufträge ließen die hinteren über die Grenze laufen. Dass die Listen am 14.12. noch aus den Probeläufen im Zwischenspeicher der TWS lagen, ist eine Vermutung.
- **Korrektur `e1b51d9`.** Höchstens zwei Strike-Listen sind gleichzeitig offen, die Zeitgrenze zählt ab dem Absenden, eine zu lange Abfrage wird einmal wiederholt. Zwei Tests stellen einen Server nach, der nacheinander antwortet und auch aufgegebene Anfragen abarbeitet: Vorher gehen von 51 Listen mindestens 25 verloren, danach keine. Scan 4 und Scan 5 lieferten alle Strike-Listen, Scan 5 nach einem Neustart der TWS, also ohne Zwischenspeicher.
- **Weitere API-Verbindungen.** Scan 3 lief als einzige Verbindung zur TWS und scheiterte ebenso. Sie waren nicht die Ursache.
- **Eingefrorene Kurse in der TWS.** Nach Scan 4 lieferte die TWS für 7 von 10 geprüften Aktien keinen Geld- und Briefkurs (SPY, NVDA, AAPL, AMZN, TSLA, QQQ, AVGO). Der letzte Kurs blieb über zehn Minuten gleich. Die TWS lief seit 12:44, belegte 10 GB und ohne verbundenes Programm rund 50 % CPU. Nach einem Neustart um 17:00 liefen alle zehn Kurse.
- **GOOGL in Scan 5.** IB lieferte für GOOGL-Optionen Modellwerte ohne Kurs des Basiswerts. IV, Delta und Preis blieben über eine Minute auf die letzte Stelle gleich. GOOG war unauffällig.
- **Verhalten des Werkzeugs.** Es hat mit keinem alten Kurs gerechnet: Ein Optionsleg zählt nur mit IB-Modellwerten samt Kurs des Basiswerts, der Hedge nur mit Geld- und Briefkurs. Scan 1 deckte 64,7 % des Top-50-Gewichts ab, das Signal lautete „Kein Signal (Daten)“. Die rechnerische implizite Korrelation von 17,97 % lag 7,0 Punkte unter COR1M, `check` meldete das als nicht bestanden. Die Meldung bei NVDA und GOOGL war aber irreführend: „Kein Strike mit gültigem Bid und Ask für Call und Put“, obwohl Geld- und Briefkurse vorlagen und der Kurs des Basiswerts fehlte. Korrigiert in `f985dde`: Die Meldung nennt jetzt den häufigsten Grund der leeren Legs, etwa „16 von 16 Legs: Kurs des Basiswerts in Tick 13 fehlt“.

### 8.2 Ergebnis

| Zeit | Prüfung | bestanden, wenn | Ergebnis |
|---|---|---|---|
| 17:13 | Audit (`export`, `audit.py --selftest`) | 0 Abweichungen, alle Fehler erkannt | 600 Prüfungen, 0 Abweichungen, 9 von 9 erkannt. **Bestanden** |
| 17:13 | IV-Abgleich mit IB | Median ≤ 0,3, 95 % ≤ 1,0 Punkte | 200 Legs, Median 0,24, 95 % 1,31. **Nicht bestanden** (8.3) |
| 17:13 | Abstand zu COR1M | in [−2,43; +1,79] Punkten | 25,21 % gegen 25,00, +0,21. **Bestanden** |
| 17:13 | Straddle-Delta je Paar | ≤ 0,10 | größtes 0,060. **Bestanden** |
| 17:13 | Delta nach Hedge | Aktie ≤ 1 Stück, Index ≤ 2,5 Einheiten | Index +2,36 Einheiten. **Bestanden**, knapp |
| 17:13 | Vega-Rest | ≤ 2 % | +0,24 %. **Bestanden** |
| 17:13–18:13 | Überwachung 60 min | Abdeckung ≥ 90 %, Lücke ≤ 60 s, Versatz ≤ 12 s | 96,4 %, 24 s, 2 s. **Bestanden** (8.4) |
| 18:14 | Neubewertung durch IB | Leg 2 % oder 5 $, Seite 2 % oder 25 $, netto 2 % oder 50 $ | 3 von 7 Schocks. **Nicht bestanden** (8.5) |
| 21:30 | Scan 6 und Hedge-Rest | Abstand zu COR1M im Band, Rest gegen Start-Hedge berichtet | Scan 6: SPX ohne 0,5-Delta-IV, `check` bricht ab, Abstand nicht messbar. **Nicht bestanden** (8.6). Prüfscan 6b mit Korrektur `7475d58`: 22,30 % gegen 21,48, +0,82. **Bestanden**. Rest gegen Start-Hedge um 21:40: −681 $ je 1 % (−490 bis −732), beim Start +169 $ |
| nach 22:05 | Lauf auf eingefrorenen Kursen | „Kein Signal (Daten)“, Neubewertung wie oben | Scan 7 (`7475d58`) bricht ab: „SPXW ohne handelbaren Strike“. **Nicht bestanden** (8.7). Scan 7b mit Korrektur `d73a70b`: „Kein Signal (Daten)“, Audit ohne Abweichung. **Bestanden**. Die Neubewertung lehnt außerhalb der Börsenzeit ab und entfiel |

Der Scan um 18:30 entfiel.

Kennzahlen aus Scan 5 (17:01 Uhr, 620 s, Audit-Export):

| | Scan 5 |
|---|---:|
| Paare · Abdeckung des Top-50-Gewichts | 50 · 95,8 % (ohne GOOGL) |
| ρ implizit (0,5-Delta) | 25,21 % |
| COR1M · COR3M · VIX | 25,00 · 21,88 · 25,23 |
| ρ realisiert 21 T · 63 T | 28,97 % · 22,45 % |
| ρ_BE nach Kosten (0,9σ · 1,1σ) | 21,76 % (14,34 · 27,26) |
| Kosten bis Verfall | 3.730 $ (Spreads 2.740, Hedge 990) |
| E[P&L] bei ρ_f: Basis · 0,9σ · 1,1σ | −7.813 $ · −12.843 $ · −2.253 $ |
| Signal | **Kein Einstieg** |
| Buch | SPXW −2; AAPL 10, NVDA 18, MSFT 5, AMZN 6, META 2, AVGO 3, GOOG 3, TSLA 2, BRK B 1, V 1 |
| Vega-Rest · Theta | +7,71 $ (+0,24 %) · −1.014 $/Tag |
| Delta 1 %: ohne · mit Hedge | −204 $ · +169 $ |
| Faktor-Rest | −932 $ (−29,4 %), 90-%-Band −1.409 bis −422 $ (−44,5 % bis −13,3 %) |
| Gesperrt wegen Quartalszahlen | BAC, JPM, MU, WFC; UNH ungeprüft |

Wie am 14.12. lautet das Signal „Kein Einstieg“: Die realisierte Korrelation der letzten 21 Tage liegt über der impliziten, der Break-even nach Kosten darunter.

### 8.3 IV-Abgleich

13 von 200 Legs weichen um mehr als 1,0 Punkte ab. Rechnet man die halbe Spanne zwischen Geld- und Briefkurs mit dem IB-Vega in Volapunkte um, liegen 185 der 200 Legs und 9 der 13 Ausreißer innerhalb dieser halben Spanne. Dort ist die eigene IV aus dem Mid von der IB-IV nicht zu unterscheiden, etwa bei LRCX (Call 180: Geld 15,10, Brief 17,10). Außerhalb liegen die vier ABBV-Legs: Put 290 +1,88, Call 280 +1,82, Call 290 +1,50, Put 280 +1,31 Punkte, Call und Put am selben Strike in dieselbe Richtung, wie am 14.12. Die Ursache ist weiterhin nicht belegt (Abschnitt 4).

### 8.4 Überwachung

429 von 449 Paketen waren vollständig. Die 20 übrigen sind einzelne Zeitüberschreitungen bei Live-Daten, über die Stunde verteilt. Über die Stunde lag der Vega-Rest zwischen 0,17 und 0,52 %, das Delta gegen den Start-Hedge zwischen −294 und +363 $ je 1 % Gleichlauf, das Theta zwischen −1.024 und −1.001 $ je Tag.

### 8.5 Neubewertung durch IB

IB bewertet jedes Leg mit `calculateOptionPrice` vor und nach dem Schock, mit denselben Eingaben wie das eigene Modell (IV und Kurs aus Tick 13).

| Schock | IB | eigen | Legs in Toleranz | Ergebnis |
|---|---:|---:|---:|---|
| Spot +1 % | −707 $ | −805 $ | 12 von 22 | nicht bestanden |
| Spot −1 % | +344 $ | +71 $ | 11 von 22 | nicht bestanden |
| Spot +5 % | −9.950 $ | −10.062 $ | 22 von 22 | bestanden |
| Spot −5 % | −6.408 $ | −6.747 $ | 21 von 22 | nicht bestanden (Seiten) |
| IV +1 Punkt | +11 $ | +18 $ | 22 von 22 | bestanden |
| IV −1 Punkt | −12 $ | −18 $ | 22 von 22 | bestanden |
| Spot −5 %, IV +8 Punkte | −4.096 $ | −4.334 $ | 22 von 22 | nicht bestanden (netto) |

Die IV-Schocks stimmen je Leg auf höchstens 1,43 $. Bei den Kursschocks weichen etwa bei NVDA Call und Put um fast denselben Betrag ab, gleich ob der Kurs steigt oder fällt: −47 bis −60 $ je Leg. Eine Nachmessung direkt danach zeigt die Ursache bei IB: `calculateOptionPrice` ist nicht stimmig mit den eigenen Deltas. Für den NVDA-Call 120 bei 119,926 $ und 64 % IV liefert IB −0,6057 $ für −1 % und +0,6947 $ für +1 %. Aus IBs eigenen Deltas (0,5217, 0,5433, 0,5647) folgen −0,6385 $ und +0,6642 $. Der IB-Preis am Ausgangskurs liegt damit rund 0,03 $ je Aktie zu tief. Bei 18 Kontrakten sind das rund 56 $, die gemessene Abweichung. Bei 118,40 $ ändert sich IBs Preis für ±1 % um genau ±0,5980 $ und für ±0,1 % um genau ±0,0598 $, also ohne jede Krümmung, während IBs Delta von 0,494 auf 0,537 steigt. Bei AMZN (Call 250, 246,19 $) ändert sich IBs Preis für ±0,1 % ebenfalls um genau ±0,1220 $. Das spricht für ein Rechengitter mit linearer Interpolation, belegt ist das nicht. Das eigene Modell ist in sich stimmig, die Toleranz von 2 % oder 5 $ je Leg ist aber enger als IBs Rechenungenauigkeit. Die Grenze bleibt unverändert, das Ergebnis lautet „nicht bestanden“.

### 8.6 Abend: Strike-Suche beim SPX

Scan 6 (21:30 bis 21:39, Stand `e1b51d9`) lieferte 51 Paare ohne Ausschluss. `check` brach aber ab: „Nur 0 von 10 benötigten Titeln erfüllen die Filter“. Ursache: Der SPX hatte keine 0,5-Delta-IV, ohne sie gibt es keine Korrelation und keinen zulässigen Titel. Die ersten Strikes liegen um den Vortagesschluss (6.893,46). Um 21:30 stand der SPX bei 6.978, 1,2 % darüber. Die Suche ergänzte je Runde einen Strike pro Seite und war bei 6.975 am Budget von 24 Strikes. Der 0,5-Delta-Strike lag oberhalb. Der Scan führte das Problem nicht als Ausschluss, weil der SPX trotzdem ein handelbares Paar hatte.

Korrektur `7475d58`: Liegt der geschätzte 0,5-Delta-Strike (Forward mal e^(σ²T/2)) außerhalb der erfassten Strikes, setzt die Suche dort mit so vielen Strikes neu an wie beim ersten Schritt. `check` nennt eine leere Korrelationsmenge jetzt als Grund. Ein Test stellt Scan 6 nach: Die alte Suche endet bei 6.975, die neue erreicht den 0,5-Delta-Strike mit 22 von 24 Strikes.

Prüfscan 6b (21:47 bis 21:55, Stand `7475d58`, eigener Datenordner, das Abnahme-Modell blieb unverändert):

| | Scan 6b |
|---|---:|
| Paare | 51 von 51, SPX-Strikes 6.995 bis 7.035 neu angesetzt, gehandelt 7.000 |
| Audit | 607 Prüfungen, 0 Abweichungen, 9 von 9 Fehlern erkannt |
| ρ implizit · COR1M | 22,30 % · 21,48, Abstand +0,82 Punkte |
| IV-Abgleich | 204 Legs, Median 0,28, 95 % 1,11. Nicht bestanden |
| Straddle-Delta · Vega-Rest | größtes 0,076 · −0,18 % |
| Delta 1 %: ohne · mit Hedge | −641 $ · −37 $ |
| ρ_f · ρ_BE · Kosten | 29,42 % · 18,81 % · 3.931 $ |
| Signal | **Kein Einstieg** |

Zwischen 17:01 und 21:55 fiel COR1M von 25,00 auf 21,48 und die implizite Korrelation von 25,21 % auf 22,30 %. Das Signal blieb „Kein Einstieg“.

### 8.7 Lauf auf eingefrorenen Kursen

Scan 7 (22:05 bis 22:19, Stand `7475d58`) brach ab: „SPXW ohne handelbaren Strike“. Eine Abfrage um 22:21 zeigte den Grund: Auf die Anfrage nach eingefrorenen Kursen lieferte IB für SPXW Echtzeitkurse, weil SPXW nach 22:15 noch bis 23:00 und über Nacht ab 02:15 gehandelt wird. Aktienoptionen waren seit 22:00 eingefroren. Das Werkzeug verlangte im eingefrorenen Modus aber strikt eingefrorene Kurse und verwarf jedes SPXW-Leg. Ein Scan außerhalb der Börsenzeit hätte damit nur zwischen 23:00 und 02:15 funktioniert. Das Ablaufskript prüfte danach versehentlich noch einmal Scan 5, dieser Beleg ist verworfen.

Korrektur `d73a70b`: Ein eingefrorener Scan nimmt eingefrorene und Echtzeitkurse an und bleibt als eingefroren markiert. Ein Live-Scan nimmt weiter nur Echtzeitkurse.

Scan 7b (22:21 bis 22:33, Stand `d73a70b`): 51 Paare, als eingefroren markiert. Signal „Kein Signal (Daten): Markt geschlossen, Kurse vom Handelsschluss“, wie erwartet. Audit: 607 Prüfungen, 0 Abweichungen, 9 von 9 Fehlern erkannt. Abstand zu COR1M +0,65 Punkte. Der IV-Abgleich verfehlt auf eingefrorenen Kursen das Ziel deutlicher (Median 0,40, 95 % 1,87 Punkte), die Kosten steigen mit den breiteren Spannen nach Handelsschluss auf 8.966 $.

Die Neubewertung durch IB auf eingefrorenen Kursen fand nicht statt. `acceptance reprice` holt die aktuellen Kurse über `Feed::monitor`, das außerhalb der Börsenzeit ablehnt. Diese Sperre stammt unverändert aus 0.3.0.

## 9. Geheimnisprüfung vor der Veröffentlichung

Zwei unabhängige Durchläufe am 14. und 15.12.2026:

- Eigene Mustersuche über alle 294 Objekte der Historie: Kontonummern im IB-Format, E-Mail-Adressen, Heimat- und Laufwerkspfade, IP-Adressen, Tokens, private Schlüssel, Passwörter, Personennamen, Hostnamen. Einziger Treffer ist `127.0.0.1`, die lokale TWS-Adresse. Autor und Committer aller Commits sind KonvexInvestment, keine Nachricht enthält einen Sitzungslink. `target`, `local`, `release` und Testergebnisse kommen in der Historie nicht vor. Die einzigen Binärdateien sind die zwei Demobilder, ohne Metadaten-Blöcke.
- gitleaks 8.30.1 mit Standardregeln: `gitleaks git --log-opts=--all` über 26 Commits und `gitleaks dir` über den ganzen Arbeitsordner einschließlich der nicht versionierten Ordner (2,55 GB). Beide ohne Fund.

Nach der Live-Abnahme am 16.12. wiederholt, auf Stand `d79f191`: gitleaks über 32 Commits und über den Arbeitsordner (2,64 GB, jetzt mit den lokalen Abnahmebelegen), dazu die Mustersuche über alle 378 Objekte. Kein Fund, Autor und Committer weiterhin nur KonvexInvestment.

Beides sucht nach Mustern. Ein Geheimnis in einer Form, die keine Regel kennt, fände keiner der beiden Läufe.

## 10. Offene Punkte

- IV-Abgleich verfehlt das 95-%-Ziel an beiden Prüftagen (1,08 und 1,31 Punkte). Bis auf ABBV liegen die Abweichungen innerhalb der halben Geld-Brief-Spanne. Für ABBV ist amerikanische Ausübung die Vermutung, belegt ist sie nicht. Eine Markierung für Titel mit Ex-Tag vor Verfall fehlt.
- Die Neubewertung durch IB taugt bei kleinen Kursschocks nicht als Referenz, weil IBs Preise um einige Cent je Aktie von den eigenen Deltas abweichen. Eine zweite unabhängige Bewertung, amerikanisch und mit Dividenden, fehlt.
- Die TWS kann über Stunden eingefrorene Kurse liefern, ohne eine Fehlermeldung zu senden. Das Werkzeug schließt die betroffenen Titel aus, erkennt den Zustand der TWS aber nicht als solchen. Abhilfe war ein Neustart der TWS.
- Die Neubewertung durch IB ist außerhalb der Börsenzeit gesperrt und wurde auf eingefrorenen Kursen nicht geprüft.
- Ein Problem der SPX-Kette, etwa eine fehlende 0,5-Delta-IV, erscheint nicht unter den Ausschlüssen des Scans, solange der SPX ein handelbares Paar hat. Sichtbar wird es erst in der Prüfung des Signals.
- Der Index-Hedge lag mit 2,36 von erlaubten 2,5 Einheiten knapp an der Grenze. Ein MES deckt 5 Einheiten ab, bei zwei SPXW-Straddles bleibt das so.
- Die Erweiterung des Loopback-Tests auf alle Scan-Pfade ist nicht umgesetzt. Die Quelltextprüfung deckt die Aufrufe ab, nicht das Verhalten am Protokoll.
- Fehlalarmrate der Qualitätsprüfung bei AAPL und GOOGL über dem Ziel. Die Kalenderregel erfasst nur einen Teil der fehlerhaften Tage.
- Quartalstermine für 43 Titel aus Kalenderschätzungen.
- Keine Prüfung der Signalregel über die Zeit (kein Backtest). Die COR1M-Studie ist eine Benchmark.
