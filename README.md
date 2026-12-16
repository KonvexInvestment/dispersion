# Dispersion · SPX gegen Einzelwerte

Native macOS-App in Rust für die Entscheidung über **Long Dispersion**: SPXW-Straddles verkaufen, Straddles auf große Einzelwerte desselben Verfalls kaufen. Die App liest Marktdaten von Interactive Brokers, rechnet die implizite Korrelation nach Cboe-Konvention, stellt sie der realisierten und der Break-even-Korrelation nach Kosten gegenüber und gibt daraus ein Signal. Dazu kommen ein vega-neutrales Modellbuch mit Strikes nahe Delta null, ein Delta-Hedge sowie Risiko-Szenarien mit Skew und Vega nach Moneyness.

Die App sendet keine Orders und liest weder Konto noch Positionen. Ihre Zahlen sind Modellwerte und keine Anlageberatung.

![Übersicht im Demostand](./docs/bilder/uebersicht.png)

*Demostand mit synthetischen Daten (`examples/demo.rs`): Titel, Kurse, Gewichte und Termine sind erfunden. Alle Kennzahlen entstehen aus diesen Eingaben auf dem echten Rechenweg. Das Python-Audit bestätigt sie (527 Prüfungen, 0 Abweichungen).*

## Einordnung

Das Werkzeug beantwortet eine Frage: Ist die Korrelationsprämie im SPX gerade groß genug, um nach Kosten eine Long-Dispersion-Position zu rechtfertigen? Es macht sichtbar, worauf die Antwort beruht und wo sie unsicher ist. Eine Gewinnchance belegt es nicht. Mehrere Ergebnisse sprechen gegen das Verfahren oder begrenzen es:

- **Kein Einstieg an beiden Prüftagen.** Am 14.12.2026 abends lag die implizite Korrelation bei 24,2 %, die realisierte bei 28,5 % (21 Tage) und die Break-even-Korrelation nach Kosten bei 19,9 %. Bei der Live-Abnahme am 16.12. waren es 25,2 %, 29,0 % und 21,8 %. Das Signal lautete beide Male „Kein Einstieg“.
- **Kleine, unbeständige Prämie.** Im letzten Jahr lag COR1M nur in 6 von 11 Monatsblöcken über der danach realisierten Korrelation, im Mittel um +1,3 Punkte.
- **Vega-neutral heißt nicht korrelationsneutral.** Das Buch ist lang in Einzelwert-Vega. Im Testfall mit genau 5 Punkten Abstand zum Break-even bleibt der Ertrag negativ (−762 $), wenn die Einzelvolas 10 % unter der impliziten realisieren. Das Signal lautet dann „Grenzfall“. Gegen den IV-Faktor ist das vega-neutrale Buch um etwa 27 % des Index-Vegas short (90-%-Band −43 % bis −11 %).
- **Fehlerhafte IB-Historie.** Die tägliche IV von IB liegt seit Oktober 2026 an vielen Tagen zu tief, nicht nur an starken Verlusttagen. Wo es einen Cboe-Volaindex gibt, markiert die App solche Tage. Für alle anderen Titel greift nur eine Kalenderregel, und die erfasst 16 von 51 gefundenen Fehltagen. Bei AAPL und GOOGL gibt es zudem mehr Fehlalarme als geplant (5,9 % und 4,4 % statt höchstens 2 %).
- **Live-Abnahme mit Lücken.** Am 16.12. bestanden das Python-Audit, der Abstand zu COR1M (+0,2 Punkte), die Delta- und Vega-Grenzen und eine Stunde Überwachung. Nicht bestanden haben der IV-Abgleich mit IB und die Neubewertung durch IB (3 von 7 Schocks). IBs eigene Bewertung weicht bei kleinen Kursschocks um einige Cent je Aktie von IBs eigenen Deltas ab und taugt dort nicht als Referenz. Die Abnahme deckte vier Fehler im Scan auf: zu viele gleichzeitige Strike-Listen, eine irreführende Ausschlussmeldung, eine Strike-Suche, die nach einem großen SPX-Tagesgewinn den 0,5-Delta-Strike nicht erreichte, und eingefrorene Scans, die an SPXW-Echtzeitkursen scheiterten. Alle vier sind korrigiert und am selben Abend erneut geprüft. Gegen eingefrorene Kurse der TWS half nur ein Neustart der TWS.
- **Quartalstermine meist geschätzt.** Bei 43 von 45 Titeln ohne Termin vor Verfall stützt sich das auf Kalenderschätzungen für den nächsten Termin.
- **Modellgrenzen.** Der Index ist mit SPY-Gewichten statt S&P-Streubesitzgewichten gerechnet. Die Optionen werden europäisch bewertet, Einzelwertoptionen sind aber amerikanisch. Der Abgleich der eigenen IV mit IB verfehlte das 95-%-Ziel an beiden Prüftagen (1,08 und 1,31 statt 1,0 Punkte). Bis auf ABBV liegen die Abweichungen innerhalb der halben Geld-Brief-Spanne. Ein MES deckt 5 SPX-Einheiten ab, bei kleinen Büchern bleibt deshalb ein Index-Delta. Die Handelsregel ist nicht über die Zeit getestet.

Die Einzelheiten stehen in der [Modellbeschreibung](./docs/Modell.md) und im [Prüfprotokoll](./docs/Pruefung.md).

### Entstehung

Version 0.3.0 hat Codex mit GPT-6.3 Astra gebaut. Sie ist der erste Commit dieses Repos und unverändert. Eine fachliche Prüfung fand sieben Mängel, Version 0.4.0 behebt sie:

| Befund in 0.3.0 | Stand in 0.4.0 |
|---|---|
| kein Einstiegssignal; Korrelation mit Korbgewichten und einem Strike aus dem Geld | Cboe-Konvention mit SPY-Gewichten der 50 größten Werte und 0,5-Delta-IV; Break-even nach Kosten, Vergleich mit COR1M und COR3M, Signal mit Gültigkeit |
| Strikes nach Open Interest; Delta rund 7.000 $ je 1 % SPX, kein Hedge | Strike mit kleinstem Straddle-Delta; Hedge in Aktien und MES oder SPY, gespeichert als Start-Hedge |
| Zielband ±1 % Faktor-Vega trotz rund 14 % Schätzfehler | Mengen vega-neutral auf Roh-Vega, Faktor-Rest nur noch als Diagnose mit Bootstrap-Band |
| Quartalszahlen nicht berücksichtigt | Quartalsdatei mit zwei Quellen je Titel; Termin vor Verfall oder ungeprüft sperrt den Titel |
| fehlerhafte IB-IV-Historie | Prüfung gegen Cboe-Volaindizes, markierte Tage fallen aus der Schätzung |
| Testdaten mit allen Betas gleich 1 | Tests mit bekannten Betas von 0,4 bis 1,6 und Parität mit Python |
| kein Vega nach Strikes, kein Vanna und Volga, keine Skew-Szenarien | Szenarien mit Sticky Strike, Sticky Moneyness und Skew-Versteilung, Vega nach Moneyness (ein Verfall), Vanna und Volga, IB-Neubewertung als Gegenprobe |

## Voraussetzungen

- macOS auf Apple Silicon, Rust 1.95 oder neuer.
- TWS oder IB Gateway, lokal angemeldet, Socket-API aktiv. Die Option „Read-Only API“ kann aktiv bleiben.
- Echtzeitdaten für SPX und SPXW-Optionen, die Aktien und ihre Optionen, die Cboe-Indizes (VIX, COR1M, COR3M, VXAPL, VXAZN, VXGOG, VXGS, VXIBM) sowie SPY und MES. Verzögerte Daten weist die App zurück.
- Zwei Eingangsdateien, die die App nicht selbst beschafft:
  - die **SPY-Bestandsdatei** von State Street (xlsx mit den Spalten „Ticker“ und „Weight“) oder eine CSV `as_of,ticker,weight_pct`. Älter als 10 Tage sperrt das Signal.
  - die **Quartalsdatei** als CSV mit den Spalten `symbol,coverage_until,status,date,timing,source_1,source_2,checked_at,notes`. Status ist `confirmed`, `estimated`, `none_before`, `released` oder `unknown`, Zeitpunkt `BMO`, `AMC` oder `UNK`. Je Titel sind zwei getrennte Quellen nötig, das Prüfdatum darf höchstens 7 Tage alt sein.

## Start

```sh
cargo build --release --locked
./target/release/dispersion            # mit IB, Port 7496
./target/release/dispersion --offline  # nur gespeicherte Daten
```

Unter **IB-Daten → Eingangsdaten** zuerst beide Dateien importieren, dann **IB-Scan** (⌘R) starten. Ein Scan über SPX und 50 Werte dauerte am 14.12.2026 rund neun Minuten.

Ohne IB lässt sich die App mit dem Demostand ansehen:

```sh
DISPERSION_HOME="$PWD/demo" cargo run --release --locked --example demo
DISPERSION_HOME="$PWD/demo" ./target/release/dispersion
```

Ein Demostand öffnet sich nur offline und trägt überall die Kennung „Demo“. Der Generator überschreibt kein `latest.json`, das kein Demostand ist.

`cargo run --release --locked --example package_macos` baut eine Finder-App samt ZIP in `release/`. Sie ist ad hoc signiert und nicht von Apple notarisiert. Die Finder-App speichert unter `~/Library/Application Support/Dispersion SPX/local/`.

## Bedienung

| Ansicht | Inhalt |
|---|---|
| ⌘1 Übersicht | Signal mit Gültigkeit, implizite und realisierte Korrelation, COR1M und COR3M, Break-even und Kosten. Modellpositionen mit Hedge, Greeks und Ziel/Ist. Ein Klick auf eine Zeile zeigt die IB-Daten beider Optionen. Ein Klick auf den Vega-Rest öffnet den **Vega-Monitor**. |
| ⌘2 Korbwahl | Kandidaten in Gewichtsreihenfolge mit dem Grund jedes Ausschlusses, Vergleich 10 gegen 15 Titel. |
| ⌘3 Risiko | Kurs-IV-Raster in drei Modi, Vega nach Moneyness, Vanna und Volga, Stresstests mit und ohne Hedge. Ein Klick in das Raster lässt IB denselben Schock nachrechnen. |
| ⌘4 IB-Daten | Eingangsdaten, Quartalstermine, Datenqualität der IB-IV, Abrufstatus und Sitzungsprotokoll. **Kurse laden** (⌘⇧R) bewertet die festgelegten Serien neu. |
| ⌘5 P&L | Veränderung des Modellbuchs seit der Festlegung, zerlegt nach Greeks. |

![Risikoanalyse im Demostand](./docs/bilder/risiko.png)

⌘, öffnet die Strategie, ⌘F die Kandidatensuche, ⌘E exportiert die aktuelle Ansicht. **TWS-Liste** schreibt die Kontrakte als `CON,ConID,SMART` für eine Watchlist, ohne Mengen.

## Prüfen

```sh
cargo test --release --locked --all-targets
cargo clippy --release --locked --all-features --all-targets -- -D warnings
```

Unabhängige Nachrechnung eines Scans in Python, mit neun absichtlich eingebauten Fehlern als Gegenprobe:

```sh
export DISPERSION_HOME=/pfad/zum/datenordner
cargo run --release --locked --example export -- local/latest.json
python3 -I scripts/audit.py "$DISPERSION_HOME/local/audit.json" --selftest
```

Abnahme im laufenden Handel, nur lesend, Ergebnisse unter `local/acceptance/`:

```sh
cargo run --release --locked --example acceptance -- check       # Modell und Start-Hedge festlegen, prüfen
cargo run --release --locked --example acceptance -- reprice     # IB rechnet sieben Schocks nach
cargo run --release --locked --example acceptance -- monitor 60  # 60 Minuten Überwachung
```

`tests/readonly.rs` durchsucht den gesamten Quelltext nach Order-, Konto-, Positions- und Ausführungsaufrufen.

## Einstellungen

| Einstellung | Wirkung |
|---|---|
| `IB_PORT` | 7496 oder 7497 (TWS), 4001 oder 4002 (Gateway). Standard ist die letzte Verbindung oder 7496. |
| `DISPERSION_HOME` | eigenes Stammverzeichnis mit Unterordner `local/` |
| `--offline` | keine IB-Verbindung |
| Client-IDs | 19613 Scan, 19614 Überwachung, 19615 Neubewertung, 19616 neuer Korb, 19617 Verfälle und OI, 19620 Kurse laden, 19621 und 19622 Abnahme, 19618 Scanner-Probe |

Der Ordner `local/` enthält Marktdaten und Eingangsdateien. Er ist von Git ausgeschlossen und sollte privat bleiben.

## Lizenz

Wahlweise [MIT](./LICENSE-MIT) oder [Apache-2.0](./LICENSE-APACHE).
