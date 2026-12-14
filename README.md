# Dispersion · SPX 0.3.0

Native macOS-Anwendung in Rust für SPXW gegen zehn oder 15 Einzelwerte. Die Standardstrategie verkauft zwei Indexstraddles und kauft Aktienstraddles. Die App modelliert feste Stückzahlen und überwacht ihr Risiko. Sie fragt ausschließlich Marktdaten ab, sendet keine Orders und liest kein Depot.

## Start

1. Öffne [Dispersion.app](./release/Dispersion.app) per Doppelklick im Finder. Die App lädt die zuletzt gespeicherte IB-Aufnahme deines Benutzerkontos. Für einen anderen Mac mit Apple Silicon gibt es das [Paket inkl. Anleitung](./release/Dispersion-SPX-macOS-arm64.zip). Es enthält keine Marktdaten. Eine Rust-Installation ist für die fertige App nicht erforderlich.
2. Für den Datenabruf müssen TWS oder IB Gateway lokal angemeldet und die Socket-API aktiviert sein. Die IB-Option „Read-Only API“ kann aktiv bleiben. Erforderlich sind Berechtigungen für SPX, die Aktien, die Optionen und die Tageshistorien. [IBKR zu den Voraussetzungen für die Greeks](https://www.interactivebrokers.com/docs/tws-api/doc/md/option-greeks).
3. Ohne Aufnahme startet die App mit einem IB-Scan auf 7496. Für 80 Aktien und den Index dauerte der native Ersttest rund sechs Minuten. Unter **IB-Scan** kannst du Anschluss und Verfall wählen. **Verfälle und SPXW-OI prüfen** sucht gemeinsame Termine. Die Spalte **Aktien-OI** prüft die Abdeckung des bisherigen Korbs je Termin.
4. **Kurse laden** aktualisiert die 22 oder 32 Serien eines bestehenden Korbs in einem gemeinsamen Abruf. Auswahl, Stückzahlen und Referenzkurse bleiben fest. **IB-Scan** prüft dagegen das gesamte konfigurierte Universum für den gewählten Verfall. Bei vorhandenem Modell erscheint **Vergleichen**. Die Vorschau zeigt Änderungen und einmalige Spreadkosten. **Scan übernehmen** ersetzt den bisherigen Korb. **Scan verwerfen** oder Beenden verwirft die Vorschau.
5. Ein Neustart öffnet das zuletzt festgelegte Modell. Nur die Referenz ist dauerhaft gespeichert. Die letzte Kursbewertung, der Messverlauf und ein offener Vergleich bleiben im Arbeitsspeicher. Schließe das Fenster oder nutze ⌘Q zum Beenden.

Der Release ist für Apple Silicon kompiliert und lokal ad hoc signiert. Eine Apple-Notarisierung liegt nicht vor. Die Oberfläche wird mit egui/eframe, winit und wgpu über Metal gezeichnet. Der Rust-Prozess verbindet sich direkt per TCP mit dem lokalen IB-Port.

## Bedienung

| Bereich | Was du hier prüfen kannst |
|---|---|
| Übersicht | Faktor-Vega, Korrelation, Theta und Stückzahlen. Die Positionszeile öffnet Bid/Ask, ConID, OI, IV und IB-Modell-Greeks je Call und Put. **Hedge**, **Greeks** und **Ziel / Ist** ändern die Spalten. **CSV** speichert eine Zeile pro Leg. **TWS-Liste** exportiert die Optionenkontrakte für eine Watchlist. |
| Korbwahl | 10 und 15 Titel vergleichen. **Kosten & OI** prüft strengere Liquiditätsgrenzen auf demselben Scan. Neben Mindest-OI und Spreads sind die Folgen für Abbildung und Stress-Vega sichtbar. Ein Ausschluss, eine Wiederaufnahme oder **Filter anwenden** berechnet den Modellkorb neu. |
| Risiko | Faktor-Vega, Roh-Vega, Stress-Beta, Nettoprämie, Spreadkosten und 63 lokale Kurs-/IV-Szenarien. Ein Klick in die Matrix öffnet die gesonderte **IB-Neubewertung** für den ausgewählten Schock. Der Delta-Schalter wirkt auf Matrix und Stresstests. **Weitere Zeitfenster** vergleicht drei Vega-Regeln mit rollierender Titelauswahl. |
| IB-Daten | Empfangszeiten in Berlin, Verfall, Abdeckung, fehlende Kontrakte und Fehler. **Sitzungsprotokoll** zeigt die gültigen Live-Messungen und die gescheiterten Abrufe des Handelstages. **Aktienliste** lädt oder bearbeitet die Vorauswahl für den nächsten Scan. |
| P&L | Veränderung des Modellkorbs seit der letzten Festlegung. Zeigt Mid, Bid/Ask, IB-Modellwert und die Beiträge von Delta, Gamma, gemeinsamer und relativer IV sowie gegebenenfalls Theta. Erst nach einem zweiten Kurspaket erscheint ein Ergebnis. Der Export enthält eine Zeile pro Straddle-Position. |
| Strategie | Richtung, Korbgröße, Anzahl der SPXW-Straddles, Vega-Band, getrenntes Mindest-OI für Aktien und Index sowie ein gemeinsames Spreadlimit. Ein neuer Scan berücksichtigt OI und Spread auch bei der Strike-Suche. |

Mit ⌘1 bis ⌘5 wechselst du zwischen den fünf Ansichten. ⌘⇧R lädt die Kurse des Korbs. ⌘R öffnet den Scan, ⌘, die Strategie, ⌘F die Kandidatensuche und ⌘E den Export der aktuellen Ansicht. Esc schließt Dialoge. Zahlenfelder lassen sich durch Klicken und Eingeben oder horizontales Ziehen ändern.

## Was „neutral“ bedeutet

Das Ziel ist ein Faktor-Vega innerhalb von **±1 % des absoluten SPXW-Vegas**. Das Modell schätzt, wie die implizite Volatilität jeder Aktie auf einen Punkt SPX-IV reagiert. Alle Positions-Greeks stammen von IB. Ein neues Modell muss das gewählte Band und die Liquiditätsgrenzen einhalten. Bei zu geringer Kapazität oder verletzten Grenzen bleibt der bisherige Korb erhalten.

Ein einzelner Volatilitätsfaktor kann weitere Risiken offenlassen. Bei einem isolierten Anstieg des Index ist der Verlust der Short-Call-Seite theoretisch unbegrenzt. Siehe [Options Industry Council zum Short Straddle](https://www.optionseducation.org/strategies/all-strategies/short-straddle). Im Test des ausgewählten Korbs verschob sich das Faktor-Vega schon bei einem einzelnen größeren Schock deutlich. Die [Modellbeschreibung](./docs/Modell.md) erklärt die Schätzung, die Gegenprobe und die Grenzen des Verfahrens.

### Überwachung

- **Live** verlangt für alle ausgewählten Legs vollständige Echtzeitwerte und aktuelle OI-Pakete. Jedes Kurspaket darf höchstens 12 Sekunden Zeitversatz haben. Ab einem Alter von 25 Sekunden erlischt der Live-Status. Es zählen lokale Abrufzeiten. Ein Börsenzeitstempel für jede einzelne Modellberechnung ist damit nicht belegt.
- **Frozen** bezeichnet zuletzt verfügbare IB-Werte außerhalb der gemeinsamen Sitzung. Sie können zeitlich auseinanderliegen. Das Open Interest belegt keine ausführbare Liquidität. **Archiv** kennzeichnet ältere Aufnahmen oder einen Stand ohne gültiges Live-Paket. **Offline** öffnet keine IB-Verbindung. Verzögerte Daten der Typen 3 und 4 werden verworfen. [IBKR zu den Datenarten](https://www.interactivebrokers.com/docs/tws-api/doc/md/delayed-data).
- Bei laufender App überwacht ein eigener Rust-Task die Positionen auch während eines neuen Scans. Das gilt bei minimiertem Fenster, solange das System wach ist. Für das aktive Handelsfenster zählt die Schnittmenge der IB-Kalender mit Montag bis Freitag von 09:30 bis 16:00 Uhr New Yorker Zeit. Nach einem vollständigen Paket folgt die nächste Abfrage nach acht Sekunden. Nach Fehlern beträgt die Pause 25 Sekunden. Bei einer Bandverletzung, einem veralteten Live-Paket oder einem Verbindungsfehler aktualisiert die App den Fenstertitel und fordert bei fehlendem Fokus Aufmerksamkeit über macOS an.
- **Kurse laden** prüft auch den IB-Kalender. Neue Quotes aktualisieren weder Tageshistorien noch Auswahl oder Betas. Bei einem mehr als 24 Stunden alten Scan warnt die App bei der Neubewertung vor der alten Auswahl. Ein Vollscan erneuert die Grundlagen.
- Klicke auf **Faktor-Vega** in der Übersicht oder der Kopfzeile. Der **Vega-Monitor** zeigt das Band in USD, bis zu 60 vollständige Live-Messungen und drei mögliche Anpassungen. **Spreadkosten** sucht die günstigste gefundene Rückkehr ins Band, **Halbes Band** lässt einen zusätzlichen Puffer, **Zielgewichte** berechnet die Mengen neu. **Modell anpassen** prüft die angezeigte Änderung nochmals mit Live-Daten. Die Stückzahlen ändern sich nur durch eine bestätigte Modelländerung. Rote Punkte zeigen Überschreitungen, Unterbrechungen trennen die Linie. Preis- und IV-Bewegungen zwischen den Messzeitpunkten können das Band jederzeit verletzen.
- Für einen neuen Intraday-Scan bewertet die App den ausgewählten Korb in einem gemeinsamen Paket. Falls sich durch neue Spreads und OI ein Titel ändert, folgt ein vollständiges weiteres Paket. Bei instabiler Auswahl wird der neue Korb verworfen. Eine fehlgeschlagene oder abgebrochene Abfrage ändert den aktiven Entwurf nicht.
- **Vega-Monitor → Protokoll** zählt gültige Messungen innerhalb und außerhalb des Bands, den größten Faktorrest, Paketversatz, Lücken und Erholungen. **Protokoll-CSV** oder ⌘E im Dialog exportiert bis zu 8.192 Einträge. Nur vollständige Pakete gehen in die Bandquote ein. Die Quote ist kein Zeitanteil. Exportiere den Verlauf vor einem Modellwechsel, vor dem ersten Abruf des nächsten Handelstags oder vor dem Beenden, wenn du ihn behalten möchtest.

## Aktienliste und lokale Daten

Die [Vorgabe](./universe.txt) umfasst 80 manuell ausgewählte S&P-500-Titel aus elf Sektoren. Die Optimierung gilt für diese Liste. Die App prüft die Instrumente und Kurse bei IB. Die laufende Indexmitgliedschaft und die offiziellen Indexgewichte sind nicht Teil der Prüfung.

Unter **IB-Daten → Aktienliste** kannst du bis zu 505 eindeutige Titel als UTF-8-Text laden oder einfügen. Für ein Kürzel pro Zeile liefert IB die Branchen über `ContractDetails.industry`. Für eigene Sektorgruppen steht pro Zeile zunächst der Sektorname, danach die Symbole mit Leerzeichen. Verwende ein einheitliches Format. `BRK.B` und `BF.B` werden auf die IB-Optionsklassen `BRKB` und `BFB` abgebildet. SPX wird automatisch ergänzt. Große Listen verlängern die Scanzeit.

Die Aktienliste versteht auch US-Aktien im [IBKR-Tickerformat](https://www.ibkrguides.com/traderworkstation/import-tickers-from-a-file.htm) mit Zeilen wie `SYM,AAPL,SMART` oder `DES,AAPL,STK,SMART,,,,`. Der Export **TWS-Liste** enthält pro Option `CON,ConID,SMART`. Diese Datei dient dem Import von Instrumenten in TWS und enthält weder Stückzahlen noch Orderanweisungen.

**Datenpfad kopieren** liefert den verwendeten Ordner. Die Finder-App speichert unter `~/Library/Application Support/Dispersion SPX/local/`. Beim Start direkt aus Cargo gilt `local/` im Arbeitsverzeichnis. Die Datei `latest.json` enthält die Aufnahme und das festgelegte Modell. Sie wird vollständig ersetzt, nachdem die neue Datei geschrieben und synchronisiert wurde. Die Datei `universe.txt` überschreibt die Standardliste beim nächsten Scan. Beim Teilen des Projekts die lokalen Daten und Bildschirmaufnahmen privat halten.

## Build und Prüfung

Für die Entwicklung wurden Rust 1.95 und Cargo verwendet. Der Build benötigt ein macOS-System mit Apple Silicon.

```sh
cargo build --release --locked
cargo run --release --locked --example package_macos
cargo test --release --locked --all-targets
cargo clippy --release --locked --all-features --all-targets -- -D warnings
```

Die folgende lokale Gegenrechnung liest nur die gespeicherten Werte und sendet keine IB-Anfrage.

```sh
cargo run --release --locked --example audit -- "$HOME/Library/Application Support/Dispersion SPX/local/latest.json"
```

Der Paketbau erzeugt eine Finder-App, das ZIP mit Anleitung und eine SHA-256-Datei in `release/`. Das QA-Feature ist in der ausgelieferten App deaktiviert. Die [Testdokumentation](./docs/Pruefung.md) enthält den Feldvergleich, den Erststart an TWS, den nativen Bedienungstest und die noch ausstehende Intraday-Abnahme. Die [IB-Client-Auswahl](./docs/IB-Vergleich.md) begründet die Entscheidung für rust-ibapi.

| Einstellung | Verhalten |
|---|---|
| `IB_PORT` | Letzte Verbindung oder 7496. Zulässig sind 7496 und 7497 für TWS sowie 4001 und 4002 für Gateway. Mit abweichendem Port öffnet sich ein bestehender Korb im Archiv. Ein vollständiger Scan mit Übernahme ist für den Wechsel erforderlich. |
| `DISPERSION_HOME` | Optionales Stammverzeichnis für einen separaten Datenbestand mit eigenem Unterordner `local/`. |
| `--offline` | Öffnet die native App mit gespeicherten Daten und ohne IB-Zugriff. Beispiel `./target/release/dispersion --offline`. |
| Client-IDs | 19613 für Scans, 19614 für Überwachung, 19615 für Neubewertung, 19616 für ein neues Modell, 19617 für Termine, 19620 für **Kurse laden**. Die getrennten Entwicklertests verwenden 19618 und 19619. |

## Wenn eine Abfrage scheitert

Prüfe zuerst den lokalen Socket-Port und die Anmeldung in TWS oder IB Gateway. Fehlende Modell-Greeks oder OI können mit den Berechtigungen oder belegten Marktdatenlinien zusammenhängen. Details stehen unter **IB-Daten**. Wenn zu wenige Aktien die Grenzen einhalten, prüfe einen anderen gemeinsamen Verfall. Die App erfindet keine Ersatzkurse und hebt keine Limits eigenständig auf.
