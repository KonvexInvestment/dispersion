# IB-Schnittstelle für das Dispersion Desk

**Entscheidung vom 13. Dezember 2026**  
Für dieses Projekt läuft [rust-ibapi 6.2.0](https://docs.rs/ibapi/6.2.0/ibapi/) direkt im Rust-Prozess. Die Gegenprobe mit [ib_async 3.1.0](https://pypi.org/project/ib_async/3.1.0/) bestätigt dieselben Marktdaten an derselben TWS. Ein zusätzlicher Python-Dienst mit separater Fehlerbehandlung und einem zweiten Paketbestand würde hier keinen Datenvorteil bringen.

| Kriterium | rust-ibapi 6.2.0 | ib_async 3.1.0 |
|---|---|---|
| Laufzeit | Rust, Tokio, egui und Metal in einem Programm | Python ab 3.11, asyncio, Protobuf-Bindings |
| TWS-Anschluss | Im Test API-Server 228 | Im Test API-Server 228. Die [Release-Information](https://pypi.org/project/ib_async/) nennt für 3.x Versionen 226–228 |
| Datenhaltung | Typisierte Ereignisse. Anwendung prüft Datenart, Kontrakt, Zeit und Vollständigkeit | Gepoolte Ticker, Qualifizierung und Modellfelder. Anwendung muss Aktualität und Modus ebenfalls prüfen |
| Vorteil | Gemeinsames Typ- und Fehlermodell für Datenerfassung, Risikorechnung und Desktop-Oberfläche | Kurze explorative Analysen in einer Python-Umgebung |
| Ergebnis | Eingesetzt und in Cargo.lock fixiert | Separat geprüft, keine Laufzeitabhängigkeit |

Beide Projekte entwickeln eigene Clients für die IBKR-Schnittstelle. Datenrechte und IB-Modell bleiben dieselben. Für die verwendeten Rust-Funktionen sind die [Versionshinweise 6.1 und 6.2](https://github.com/wboayue/rust-ibapi/releases) relevant, insbesondere die Zustandsanzeige der Datenfarmen. Der erste Versuch mit einer vollständigen Optionsliste je Basiswert und Termin führte bei 74 Aktien zu Zeitüberschreitungen. Die tatsächliche Implementierung nutzt deshalb erst Kettenparameter und dann konkrete Kontrakte.

## Direkter Test an TWS

Am Sonntag, 13.12.2026, wurden ohne Order- oder Kontosynchronisation über Port 7496 dieselben Kontrakte und Tagesreihen geprüft. Der Python-Test verwendete eine isolierte Installation von Version 3.1.0 mit Python 3.11, readonly und StartupFetchNONE. Die Rust-Seite verwendete den echten Dashboard-Scan.

| Prüfung | Beobachtung |
|---|---|
| SPXW 7300 und AAPL 340, je Call und Put, Verfall 15.01.2027 | Alle vier ConIDs identisch |
| Modell-IV, Delta, Gamma, Theta und Vega | Absolute Differenz in allen 20 Feldern 0 |
| Eingefrorene Geld- und Briefkurse | 8 von 8 identisch |
| Open Interest | 4 von 4 identisch |
| Ein Monat Tagesdaten für SPX und AAPL, TRADES und OPTION_IMPLIED_VOLATILITY | 4 × 21 Schlusswerte identisch, Vergleich mit numerischer Toleranz |

Beim ursprünglich engeren Suchbereich lag der nachgeprüfte SPXW-Strike bei 7100. Nach Erweiterung der Liquiditätssuche wurde derselbe Test mit dem endgültigen Strike 7300 wiederholt. Beide Prüfungen zeigten bei allen verglichenen Feldern Übereinstimmung. Für ib_async 3.1.0 mussten die ConIDs vor dem abonnierenden reqMktData-Aufruf qualifiziert werden.

Die Stichprobe prüft die Felder. Sie liefert keine Aussage zu relativer Latenz, Intraday-Verfügbarkeit oder dauerhafter Verbindungsstabilität.

### Umfang des Vergleichs

Die Gegenprobe lief einmalig außerhalb des Programms. Die App nutzt ausschließlich den Rust-Client. Die Stichprobe umfasste beide Optionsrechte, die zugehörigen Bid/Ask-Werte, Modellfelder, das Open Interest und beide Arten von Tageshistorien. Der Vergleich erfolgte je Datum und je ConID, um eine fehlerhafte Zuordnung zu vermeiden.

## Relevante IB-Eigenheiten

- [Options & Greeks](https://www.interactivebrokers.com/docs/tws-api/doc/md/option-greeks) beschreibt die Modellberechnung und die erforderlichen Abos für Basiswert und Option. Der Datenpfad akzeptiert ausschließlich Modell-Tick 13 für Positions-Greeks.
- [Streaming Data](https://www.interactivebrokers.com/docs/tws-api/doc/md/streaming-data) dokumentiert Generic Tick 101 und die Antworttypen 27 und 28. Im Test gab es an der Call-Option einen zusätzlichen Nullwert für den Put. Der Code wertet nur die passende Seite aus.
- Bei geschlossenem Markt lieferte Typ 1 das OI, für Bid/Ask kamen negative Platzhalter. [Typ 2](https://www.interactivebrokers.com/docs/tws-api/doc/md/delayed-data) lieferte die letzten verfügbaren Quotes und Modellwerte. Die beiden Schritte werden über denselben eindeutig qualifizierten Kontrakt verbunden. Ein solcher Stand bleibt als Frozen markiert.
- [IBKR zur Optionskette](https://www.interactivebrokers.com/support/faq/content/download-option-chain-historical-data-47452646) erklärt, warum eine Strike-Liste zusammen mit einer Terminliste kein Nachweis einer konkreten Serie ist. [IB-Datenlimits](https://www.interactivebrokers.com/docs/tws-api/doc/md/market-data-limitations) und die gleichzeitig in TWS genutzten Marktdatenlinien können die Erfassung einschränken.

- Die über [reqScannerParameters](https://www.interactivebrokers.com/docs/tws-api/doc/market-scanner/parameters) abgefragten 2.085.873 Bytes der lokalen TWS enthielten Beta-Felder zum S&P 500. In dieser Antwort fand sich kein Filter, der eine vollständige SPX-Mitgliederliste liefert. Die Titelliste ist daher Konfiguration. Unter **IB-Daten → Aktienliste** kann eine eigene Auswahl verwendet werden. Bei einem Kürzel pro Zeile stammt die Branche aus IB-ContractDetails. Im Test waren die IB-Basiswerte `BRK B` und `BF B` mit den Optionsklassen `BRKB` und `BFB` verbunden. Die Abfrage lässt sich über `cargo run --release --example universe_probe` wiederholen.

## Aktuelle Kontrakte und Watchlists

**Kurse laden** benutzt eine eigene Verbindung mit Client-ID 19620. Zuerst werden die IB-Handelsfenster aller festgelegten Basiswerte abgeglichen. In der gemeinsamen Sitzung verlangt der Monitor Typ 1 mit Kursen, OI und Modellwerten je Serie. Außerhalb der Sitzung kombiniert der Schnellabruf Typ 1 für das OI mit Typ 2 für die Quotes und Modellwerte. Jede Option ist über ihre ursprüngliche ConID, lokale Bezeichnung, Klasse, Verfall, Strike und Seite bestimmt. Das Ergebnis verändert weder die festgelegten Mengen noch den gespeicherten Scan.

Der [TWS-Scanner](https://www.interactivebrokers.com/docs/tws-api/doc/market-scanner/understanding-market-scanners) liefert höchstens 50 Treffer pro Scan-Code. Die Antwort enthält Kontrakte. Sie belegt keine vollständige Indexzusammensetzung. Die eigene Aktienliste dient als Suchraum für die anschließende IB-Abfrage von Kontrakten, historischen Kursen und Volatilitäten, OI und Modellwerten.

Auch in der Antwort auf die Frage nach allen Mitgliedern eines Index und den Positionen eines ETF vom 23. April 2024 beschrieb [Interactive Brokers](https://www.interactivebrokers.com/campus/trading-lessons/requesting-market-data/) diese Daten als damals nicht per API verfügbar. Maßgeblich für diese App bleiben die aktuell abgefragten Scanner-Parameter der lokalen TWS. Ein vollständiger, zeitpunktgetreuer SPX-Bestand wurde im Test nicht ermittelt.

Der Import und der Export verwenden unterschiedliche Varianten des [IBKR-Tickerformats](https://www.ibkrguides.com/traderworkstation/import-tickers-from-a-file.htm).

- **IB-Daten → Aktienliste** akzeptiert US-Aktien in Großschreibung, beispielsweise `SYM,AAPL,SMART` und `DES,AAPL,STK,SMART,,,,`. Die App ermittelt die Kontrakte und Branchen neu. Gruppenzeilen und Einzelsymbole müssen in getrennten Dateien stehen.
- **Übersicht → TWS-Liste** erzeugt pro Call und Put eine Zeile `CON,ConID,SMART`. In TWS Mosaic steht der Instrumentenimport im Kontextmenü der Watchlist unter **Import/Export → Import Financial Instruments**. Die Datei enthält ausschließlich Kontraktkennungen. Die App verändert die TWS-Watchlist nicht selbst.

