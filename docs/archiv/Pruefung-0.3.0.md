> **Archiv.** Prüfprotokoll der Ausgangsversion 0.3.0 (Codex, GPT-6.3 Astra), unverändert. Es beschreibt Verfahren, die in 0.4.0 ersetzt sind: Faktor-Vega-Band, Strikewahl nach Open Interest, Korrelationsproxy aus Korbgewichten. Der aktuelle Stand steht in [Pruefung.md](../Pruefung.md).

# Prüfstand 0.3.0 vom 13. Dezember 2026

Am Sonntag liefen die ursprünglichen Datenabrufe mit der lokalen TWS, Port 7496, API-Server 228. Verwendet wurden IB-Frozen-Kurse und separat ausgelesenes OI. Die neuesten gemeinsamen Tageswerte stammen vom Freitag, 11. Dezember. Die nächste von IB gemeldete gemeinsame Sitzung beginnt am 14. Dezember um 15:30 Uhr Berliner Zeit. Ein Test während einer geöffneten US-Sitzung steht aus.

Für die Erweiterungen in 0.3.0 war der TWS-Port bei der erneuten Abnahme geschlossen. Die Auswahl, die Kosten und die rollierende Gegenprobe basieren auf dem gespeicherten IB-Scan. Der Transporttest mit einem lokalen Gegenstück zur TWS und alle gezielt veränderten Kurse sind synthetische Tests. Die unten aufgeführten echten IB-Abrufe aus der ersten Prüfrunde werden separat ausgewiesen.

Der direkte [Client-Vergleich](../IB-Vergleich.md) bestätigt die Datenübereinstimmung in der Stichprobe. Kein Test hat Orders übermittelt. Die Positionen sind eine Modellrechnung ohne Depotabgleich, Margin, Provisionen oder Annahmen zum verfügbaren Kapital.

## Daten und Auswahl

Der Suchraum dieser Abnahme besteht aus [80 konfigurierten Aktien](../../universe.txt). Die Optimierung bestimmt innerhalb dieser Vorauswahl einen Zehner- oder 15er-Korb. Eine Rangfolge des gesamten S&P 500 oder eine Überprüfung aller aktuellen Indexmitglieder fand nicht statt. Der [IB-Client-Vergleich](../IB-Vergleich.md) dokumentiert die Grenzen der Scannerabfrage und die Importmöglichkeiten.

Zwei vollständige Scans des endgültigen Suchbereichs lieferten am 13. Dezember um 12:06:14 und 12:15:02 Uhr Berliner Zeit jeweils 80 Aktienpaare und ein SPXW-Paar ohne fehlenden Basiswert. Die ConIDs, Modell-Greeks, IV, OI und Bid/Ask aller 162 Optionsserien waren bei beiden Abrufen identisch. Dieses Ergebnis gilt für den eingefrorenen Markt. 17 Aktien erfüllten die Liquiditäts- und Modellfilter.

Die anfängliche Indexsuche im engeren Bereich ergab Strike 7100 mit 356 offenen Calls und 1.652 Puts. Die Grenze von 500 je Seite war verletzt. Eine unabhängige Kontrolle aller 142 qualifizierten SPXW-Strikes innerhalb von 5 % des eingefrorenen Modellkurses ergab drei hinreichend liquide Paare. Das endgültige Rust-Screening verwendete denselben prozentualen Bereich um die IB-Tageskursreferenz und prüfte 141 mögliche Indexstrikes. Die Kursreferenzen sind geringfügig verschieden.

Der liquidere Strike 7300 liegt 3,08 % über dem IB-Modellkurs von 7.081,69. Der lineare Indexeffekt allein beträgt für zwei Short-Straddles rund **+5.460 USD** bei 1 % SPX-Anstieg. Der gesamte Korb hat bei parallel um 1 % steigenden Kursen ein Delta von **+7.252 USD**. Die Oberfläche warnt vor diesem Richtungsrisiko.

### Gemeinsamer Verfall 15. Januar 2027

Die Stückzahlen gelten jeweils für Call und Put. Das kleinere OI ist die Mindestzahl der offenen Kontrakte über beide Seiten. Sie sagt nichts über die zu diesen Kursen verfügbare Ausführungsgröße aus.

| Basiswert | Strike | Stück je Seite | Kleineres OI |
|---|---:|---:|---:|
| SPXW | 7.300 | −2 | 913 |
| KO | 92,50 | +53 | 6.597 |
| AAPL | 340 | +9 | 11.154 |
| AMZN | 250 | +10 | 18.842 |
| NVDA | 130 | +17 | 25.420 |
| MS | 165 | +11 | 552 |
| CSCO | 120 | +14 | 3.088 |
| LRCX | 180 | +9 | 1.560 |
| META | 680 | +2 | 2.151 |
| UNH | 350 | +4 | 6.125 |
| SBUX | 105 | +12 | 3.270 |

Das ergibt 143 Straddles in elf Positionen und 286 Einzelkontrakte in 22 Optionsserien. MS erreicht die Obergrenze von 2 % des kleineren OI nach Abrundung. Die Netto-Mid-Prämie beträgt 127.775,50 USD. Der theoretische Einstieg bei vollständigem Überqueren der Spreads kostet 136.187 USD. Eine gleich teure Rückabwicklung erhöht die reinen Spreadkosten des Hin- und Rückwegs auf 16.823 USD.

| Kennzahl | 10 Aktien | 15 Aktien |
|---|---:|---:|
| Faktorrest in USD je SPX-IV-Punkt | −0,92 | −0,56 |
| Rest relativ zum Index-Vega | −0,030 % | −0,018 % |
| Roh-Vega in USD | +2.158,87 | +2.042,91 |
| Stress-Vega in USD | −36,10 | −27,26 |
| Theta in USD je Tag | −2.050,21 | −2.112,80 |
| Korrelation mit SPX im 20-Tage-Fenster | 0,980 | 0,986 |
| Annualisierter Tracking Error im Kontrollfenster | 7,2 % | 7,5 % |
| Spreads für Hin- und Rückweg in USD | 16.823 | 17.167 |

Der Zehnerkorb bleibt voreingestellt. Er hatte in der Momentaufnahme einen geringeren Tracking Error und geringere Spreadkosten. Die 15er-Variante erreichte eine leicht höhere Korrelation und ein geringeres Gewicht des größten Einzeltitels. Gegenüber dem Zehnerkorb entfällt SBUX. Hinzu kommen VZ, DIS, NKE, WMT, UBER und PLTR.

### Strengere Aktien-OI-Grenzen

Der Vergleich im Dialog **Kosten & OI** verwendet die IB-Aufnahme um 13:41:02 Uhr und die darin enthaltenen Strikes. Für den Zehnerkorb blieben von 36 Kombinationen fünf übrig, für den 15er-Korb zwei. Die SPXW-Untergrenze beträgt stets 500 je Leg. Die Spreads gelten für Hin- und Rückweg. Der Tracking Error ist auf ein Jahr hochgerechnet.

| Aktien-OI ab | Spread bis | Kleinstes Aktien-OI | SPX-Korrelation 20 Tage | Tracking Error | Faktorrest | Stressrest | Spreads in USD |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 500 | 12 % | 552 | 0,9803 | 7,22 % | −0,030 % | −1,16 % | 16.823 |
| 1.000 | 12 % | 1.560 | 0,9800 | 8,55 % | −0,064 % | +1,22 % | 17.716 |
| 2.000 | 12 % | 2.151 | 0,9770 | 11,79 % | −0,088 % | +2,03 % | 16.690 |
| 3.000 | 12 % | 3.088 | 0,9753 | 11,86 % | +0,020 % | +2,69 % | 16.764 |
| 500 | 10 % | 552 | 0,9478 | 14,19 % | −0,065 % | +5,99 % | 13.836 |

Mit 2.000 OI kommen TSLA und PLTR anstelle von MS und LRCX in die Auswahl. Die geschätzten Kosten sinken um 133 USD und der Tracking Error steigt um 4,57 Prozentpunkte. Für die günstigste Variante in der letzten Zeile erscheinen zwei Risikohinweise. Die unmittelbare Übernahme ist gesperrt. Die Wahl der 2.000er-Grenze in einem separaten Datenordner blieb mit unabhängigem SPXW-Minimum von 500 über den Neustart erhalten. Die unabhängige Gegenrechnung bestätigte den Faktorrest von −2,73355 USD je Punkt.

## Gegenprobe mit historischen IV-Bewegungen

Prüffenster vom 13. November bis 11. Dezember 2026, 20 Änderungen nach 100 Anpassungstagen. Die Beträge gelten für kontinuierliche Regeln auf demselben heutigen Zehnerkorb. Der Rest in dieser Tabelle ist die Steigung der modellierten IV-Tagesergebnisse gegenüber der SPX-IV-Änderung. Er unterscheidet sich vom aktuellen gerundeten Faktorenrest.

| Skalierung | Rest in USD je Punkt | RMS in USD pro Tag | Schwächster IV-Tag in USD |
|---|---:|---:|---:|
| Empirisches IV-Beta | −42 | 5.174 | −12.864 |
| Relative IV-Gewichtung | −2.297 | 8.053 | −18.716 |
| Roh-Vega | −1.186 | 5.237 | −12.658 |

Das Faktorverfahren reduzierte hier das lineare SPX-IV-Risiko. Der schwächste IV-Tag war etwas schlechter als bei reinem Roh-Vega. Im 15er-Korb war auch der RMS des Faktorverfahrens höher als beim Roh-Vega. Die aktuelle Titelauswahl und das kurze Kontrollfenster verhindern eine allgemeine Aussage über die beste Handelsregel. Ein historischer Backtest mit den damals gültigen Indexmitgliedern, tatsächlichen Optionspreisen und dynamischem Hedge wurde nicht unterstellt.

### Rollierende Auswahl über sieben Fenster

Vom 26. Mai bis zum 11. Dezember 2026 sind sieben disjunkte Testfenster mit insgesamt 140 Tagesänderungen auswertbar. Für beide Größen traten keine Lücken auf. Jedem Fenster gingen jeweils 100 Trainingsänderungen voraus. Die Regeln verwenden die heutige Index-Vega-Skalierung und die heutigen Liquiditätsfilter. Der Mittelwert der schwächsten sieben IV-Tage wird pro Methode separat gebildet.

| Aktien | Regel | Steigung USD je Punkt | RMS pro Tag USD | Schwächster Tag USD | Ø untere 5 % USD |
|---:|---|---:|---:|---:|---:|
| 10 | Faktor-Vega | −81 | 3.781 | −12.864 | −8.493 |
| 10 | Relative IV | −2.335 | 4.162 | −18.716 | −11.274 |
| 10 | Roh-Vega | −1.213 | 3.199 | −12.658 | −7.846 |
| 15 | Faktor-Vega | −40 | 4.013 | −13.241 | −8.999 |
| 15 | Relative IV | −2.363 | 4.210 | −19.016 | −11.449 |
| 15 | Roh-Vega | −1.200 | 3.269 | −12.894 | −8.032 |

Das empirische Faktor-Vega hatte in beiden Größen die geringste lineare SPX-IV-Abhängigkeit über alle Testtage. Roh-Vega erreichte den niedrigeren RMS und kleinere Verluste an den schwächsten Tagen. Beim Faktorverfahren schwankte die Steigung einzelner Zehner-Fenster zwischen rund −965 und +296 USD je Punkt. Ein kleiner Gesamtwert garantiert keine stabile Absicherung. Der Rückblick misst nur die linearen IV-Beiträge. Er lässt keine Aussage über realisierte Handelsergebnisse zu.

## IB-Neubewertung

Für alle 22 Serien wurde über IB `calculateOptionPrice` jeweils der Basiswert der Option und die geschockte Bewertung bestimmt. Der Broker berechnet auch den Referenzfall neu. Deshalb weicht sein Ausgangs-Vega vom Tick-13-Stand ab. Bei einem isolierten Schritt des regulären IV-Faktors von +1 bzw. −1 Punkt ergaben sich ungefähr −12 bzw. −27 USD Modell-P&L vor Kosten. Das so neu berechnete Faktor-Vega nach dem Schritt verließ bereits das Zielband.

Ein weiterer Durchlauf am 13. Dezember um 12:18:55 Uhr Berliner Zeit verwendete −5 % bei allen Kursen und +8 Punkte SPX-IV. Die Aktien-IV folgte den Stress-Betas. Gerundet ergab sich folgende Zerlegung.

| Komponente | USD |
|---|---:|
| Kursbewegung allein | −32.159 |
| IV-Bewegung allein | −1.274 |
| Wechselwirkung | +10.098 |
| **Gesamtergebnis vor Kosten** | **−23.335** |
| Näherung aus anfänglichem Delta und Vega | −35.934 |
| Abweichung zur vollständigen IB-Rechnung | +12.599 |
| Theoretischer statischer Delta-Ausgleich | +36.262 |
| Ergebnis mit Ausgleich vor Kosten | +12.927 |
| Ergebnis mit Ausgleich nach Optionsspreads | −3.896 |

Das reguläre Faktor-Vega der IB-Neubewertung stieg von rund +11,05 auf +705,98 USD pro Punkt und damit von +0,37 % auf +35,70 % des jeweiligen Index-Vegas. Die angenommene einmalige Delta-Gegenposition basiert auf den ursprünglichen IB-Ticks. Sie neutralisiert diese Vega-Drift nicht. Der Szenariotest ist keine Schätzung von Ausführungsqualität oder Eintrittswahrscheinlichkeit.


Die ergänzende Stückzahlrechnung am selben Tag um 12:26:17 Uhr hat die nach dem Schock von IB gelieferten Vegas eingesetzt. Beim selben Szenario ergab sich ein Rest von +35,71 %. Die rechnerische Anpassung um insgesamt 76 Einzelkontrakte ergab −0,02 % Rest bei rund 2.285,50 USD einmaligen halben Ausgangsspreads. SPXW, AAPL, NVDA, MS, CSCO, UNH und SBUX lagen danach außerhalb des 5-%-Bereichs. Die Mengenrechnung belegt damit nur den Anpassungsbedarf bei fixierten Strikes. Sie ist keine handelbare Anschlussposition.

## Verfallsvergleich mit dem gewählten Zehnerkorb

Für die fünf gemeinsamen Termine im Suchfenster wurden zunächst bis zu 24 SPXW-Strikes und dann bis zu sieben Strikes pro Aktie nach vorliegendem Open Interest durchsucht. Die Spalten „Aktien“ zählen die heutigen zehn Korbnamen. Die Zahl ist kein Nachweis eines vollständigen alternativen Baskets. Die Strike-Auswahl kann sich ändern, wenn zusätzlich Spreads und Modellwerte vorliegen.

| Termin | SPXW-Strike | Call-OI | Put-OI | Aktien ab 500 je Leg | Kein auswertbares Paar |
|---|---:|---:|---:|---:|---:|
| 31.12.2026 | 7.000 | 12.030 | 23.066 | 3 / 10 | 0 |
| 08.01.2027 | 7.350 | 3.295 | 12.716 | 1 / 10 | 0 |
| **15.01.2027** | **7.300** | **1.121** | **913** | **10 / 10** | **0** |
| 22.01.2027 | 7.400 | 622 | 792 | 1 / 10 | 0 |
| 29.01.2027 | 7.300 | 1.492 | 2.962 | 0 / 10 | 5 |

Die Wahl des 15. Januar berücksichtigt damit die Abdeckung beider Seiten. Am 31. Dezember hat der Index deutlich mehr OI, bei den ausgewählten Aktien reichen die erfassten Serien aber nur in drei Fällen. Ein früherer vollständiger Scan dieses Dezember-Termins ergab ebenfalls zu wenige Namen nach Spread- und OI-Filtern.

## Review und technische Prüfung

Vier fachliche Runden mit Gemini 4 Neon behandelten die Aufteilung von Daten und Risikorechnung, ein konstruiertes Beispiel zur ganzzahligen Neutralisierung, Ausfälle und Persistenz sowie die Grenzen des statischen Delta-Ausgleichs und der historischen Gegenprobe. Die automatische Freigabeprüfung blockierte die Übermittlung privaten Projektquelltexts an den externen Dienst. Die Reviews arbeiteten mit Beschreibungen und fiktiven Fällen. Die Prüfung des konkreten Quelltexts und der IB-Werte erfolgte lokal.

- Jeweils 69 Tests waren erfolgreich im Debug-Build, im Release-Build und im Release-Build mit allen Features. Sie prüfen unter anderem Einheiten, Vorzeichen, Ganzzahlen, Kapazitätsgrenzen, die Trennung von Schätz- und Kontrollfenster, Kurs- und IV-Schocks, Datenmodi, verkürzte Sitzungen, das Veralten der Kurse und das Wiederherstellen der festgelegten Mengen. Ein beschädigter Speicherstand oder nicht zusammengehörige Scan- und Modelldaten dürfen beim Öffnen keinen neuen Korb erzeugen. Die 24 Tests der Anwendung liefen zusätzlich 20-mal mit 16 Testthreads. Die separate TWS-Prüfung benötigt eine angemeldete Sitzung und ist in den 69 Tests nicht enthalten.
- Im Test mit 505 synthetischen, zulässigen Kandidaten hielt der 15er-Korb die Sektor-, Gewichts- und OI-Grenzen sowie das Faktorband ein. Ein weiterer Test stellte bei ansonsten identischen Kurs- und IV-Reihen sicher, dass höheres OI auf beiden Seiten den Ausschlag gibt. Das ist ein Funktionstest. Die tatsächliche IB-Auswahl erfolgte auf der konfigurierten Liste mit 80 Aktien.
- Die unabhängige [Rust-Kontrollrechnung](../../examples/audit.rs) verknüpft die gespeicherten ConIDs mit den Rohfeldern. Sie berechnet Kovarianzen schrittweise, prüft die realisierte Korrelation über alle Aktienpaare und bewertet den Einstieg direkt zu Geld und Brief. Sie gleicht beide IV-Betas, die Vorzeichen, die Kosten, das Delta, Gamma, Theta und Vega, die Korrelationen und den Tracking Error mit dem Dashboard ab. Das Ergebnis der Finder-Aufnahme beträgt −0,91757 USD Faktorrest und 7,221 % annualisierter Tracking Error. Auch die Neuberechnungen mit zehn und 15 Titeln in beiden Richtungen stimmten überein. Dieser Test prüft die Arithmetik bei gegebenen Titeln und Stückzahlen.
- Der Test des nativen Fensters übergibt Maus- und Tastatureingaben an egui und erfasst die Ausgabe des Metal-Renderers. Er deckt die fünf Hauptansichten, den Wechsel auf 15 Titel, Long und Short, das Ausschließen und Wiederaufnehmen von AAPL, die Kontraktdetails, den Vega-Monitor, die Szenarien und die CSV-Daten ab. Die Prüfung umfasst 1.380 × 900 und 990 × 620 logische Punkte. Die lokale Bilddokumentation liegt unter `test-results/` und gehört nicht zum Paket.
- Mit einer separaten Liste aus 18 Symbolen, darunter BRK.B und BF.B, wurden Eingabe, Speichern, Neustart und IB-Scan geprüft. Die Branchen stammten in diesem Test aus den IB-Kontraktdaten.
- Ein abgebrochener Scan und die echte IB-Abfrage für den nicht gelisteten Sonntag, 27. Dezember 2026, ließen die gespeicherte Aufnahme und die festen Mengen unverändert. Die Tests simulierten auch die Rückkehr einer verspäteten Antwort, während schon ein anderer Korb aktiv war.
- Die native IB-Neubewertung von 22 Serien am 13. Dezember um 13:25 Uhr ergab für denselben Stressfall −23.337,06 USD vor Kosten. Die Neuabfrage beim Broker lieferte leicht abweichende Basis- und Schockpreise. Die Terminprüfung fand fünf gemeinsame Termine. Der Aktien-OI-Abgleich für den 15. Januar bestätigte zehn von zehn Namen.
- Beim gesonderten **Offline-Test** wurde nur das SPXW-Vega künstlich bewegt und ein Paket unterbrochen. Der Monitor zeigte 59 vollständige Messungen, davon 24 außerhalb des Zielbands. Der Verlauf ließ die Verbindungslücke offen. Bei −5,613 % Rest ergab die theoretische Anpassung um 18 Einzelkontrakte einen Rest von −0,065 % und geschätzte 524,50 USD einmalige Spreadkosten. Die 22 ursprünglichen Serien und alle Mengen blieben unverändert. Der Testmodus ist in der Finder-App nicht enthalten.

### Anpassung beim simulierten Vega-Schock

Im selben Test bei −5,613 % Faktorrest bleiben die Serien und die Indexmenge fest. Die drei Vorschläge verwenden echte Ausgangsspreads aus der IB-Aufnahme und eine künstliche Veränderung des Index-Vegas. Die Kosten gelten einmalig für den Mengenwechsel.

| Methode | Geänderte Einzelkontrakte | Einmalige Spreads | Neuer Faktorrest | Stressrest | Gewichtsabstand |
|---|---:|---:|---:|---:|---:|
| Spreadkosten | 14 | 291,00 USD | −0,921 % | +0,57 % | 4,00 % |
| Halbes Band | 12 | 317,00 USD | −0,433 % | +1,90 % | 3,92 % |
| Zielgewichte | 18 | 524,50 USD | −0,065 % | −0,87 % | 2,64 % |

Die kostengünstigste gefundene Änderung spart gegenüber der Neugewichtung 233,50 USD. Der Rest liegt dabei deutlich näher am Rand des Bands. Keine der beiden Kostensuchen erreichte das Knotenlimit. Ein zusätzlicher Test verglich 180 kleine Suchprobleme mit der vollständigen Aufzählung aller Mengen. Die angezeigten Mengen werden erneut überprüft. Bei höheren Spreads oder abweichenden Mengen wurde die Anpassung in den Tests blockiert.

### Zusätzliche Abnahme der Version 0.3.0

- 15 native Offline-Abläufe führten zu 65 Bildschirmaufnahmen. Weitere zwei native Starts testeten den tatsächlich geschlossenen TWS-Port. Ein leerer Datenordner zeigte die Verbindungsanleitung. Beim Schnellabruf mit vorhandener Aufnahme wechselte die Anzeige ins Archiv. Die Referenzkurse und Mengen blieben unverändert.
- Das Sitzungsprotokoll des simulierten Vega-Schocks enthält 35 Messungen im Band, 24 außerhalb und einen Fehler. Die 18 CSV-Felder wurden für alle 60 Einträge geprüft. Die fehlenden Risikoangaben blieben leer. Der erste gültige Abruf nach dem Fehler markierte die Lücke. Beide Fenstergrößen erzeugten identische Dateien. Das entspricht 59,3 % im Band unter den vollständigen Paketen dieses absichtlich gestörten Beispiels. Der Wert beschreibt keine tatsächliche IB-Sitzung.
- Ein Zeittest mit künstlichen Daten deckte 2.925 Abrufe im Abstand von acht Sekunden über eine reguläre US-Sitzung ab. Das Protokoll erfasste 2.923 gültige Pakete, zwei aufeinanderfolgende Fehler, eine Lücke und eine Erholung. Der Chart behielt 60 Werte. Tageswechsel in New York, Modellwechsel und die Obergrenze von 8.192 Einträgen wurden separat getestet.
- Der [lokale Protokolltest](../../tests/common/loopback.rs) benutzt den echten Rust-Client und ein ausschließlich für Tests gebautes TWS-Gegenstück auf einem temporären lokalen Port. Über die Nachrichten der API-Version 228 wurden die Kalender für 11 und 16 Basiswerte, die OI-Seite, die Typfolge 1 → 2 → 1 und die 22 bzw. 32 konkreten Serien kontrolliert. Ein verzögerter Feed wurde abgewiesen. Die Bewertung bis zur Modell-P&L nach Spreads stimmte mit den vorgegebenen Testkursen überein. Für die Schockzerlegung liefen 88 Preisberechnungen für 22 Serien und vier Preisstände. Alle Daten dieses Protokolltests waren synthetisch.
- Im Vorschautest fehlte MS absichtlich im Folgescan. Vor und nach dem Verwerfen blieben 81 Kontraktpaare in der isolierten Datei. Erst die Übernahme schrieb 80 Paare. Die Vorschau wies 78 geänderte Einzelkontrakte und 2.059,50 USD geschätzte Spreads aus. Ein geänderter Port beim Neustart löste keinen automatischen Vollscan aus.
- Für die **Modell-P&L** wurden Preise und IV in separaten Kopien synthetisch verschoben. Beim Zehnerkorb ergaben sich −4.222,12 USD zum Mid und −21.188,12 USD nach Spreads. Beim 15er-Korb waren es −1.915,26 und −19.252,26 USD. Die Vergleichsfelder blieben vor dem zweiten Paket leer, der Theta-Beitrag bei Frozen offen. Die Exporte wurden auf 27 Felder je Positionszeile bzw. 30 Felder je Leg geprüft.
- Die Eingabe akzeptierte TWS-Aktien und zeigte bei unpassendem Format einen Fehler. Die Watchlist-Datei enthielt genau 22 bzw. 32 eindeutige ConIDs ohne Mengen und Seiten. Es wurde keine Watchlist in der Benutzer-TWS verändert. Die Übernahme in die TWS selbst wurde nicht getestet.
- Die Warnlogik für Fokusverlust läuft unabhängig vom Zeichnen der Oberfläche. Der Test prüft die Reihenfolge von Bandverletzung, veralteten Kursen, Feed-Fehler und Wiederkehr vollständiger Daten. Eine echte Aufmerksamkeitsmeldung im Dock bei einem Live-Ausfall steht noch aus.

Für eine lokale Wiederholung der Auswertungen genügt die gespeicherte IB-Datei.

```sh
scan="$HOME/Library/Application Support/Dispersion SPX/local/latest.json"
cargo run --release --locked --example audit -- "$scan"
cargo run --release --locked --example liquidity -- "$scan"
cargo run --release --locked --example walk -- "$scan"
```

## Einzelprüfung der TWS-Abonnements in der ersten Prüfrunde

Ein zusätzlicher [TWS-Integrationstest](../../tests/common/tws.rs) abonnierte für beide Größen die tatsächlichen Serien anhand ihrer ConIDs. Er verlangte die Modusbestätigung vor dem Auslesen des OI, löste das Abonnement und holte anschließend die eingefrorenen Modellwerte und Quotes. Am Sonntag um 13:57 Uhr ergab sich folgender Stand.

| Korb | Regulärer OI-Abruf | Frozen-Quotes und Tick 13 | Zusammen | Übereinstimmung mit der Finder-Aufnahme |
|---|---:|---:|---:|---:|
| 10 Aktien und SPXW | 2,00 s | 2,72 s | 4,72 s | 22 / 22 Serien |
| 15 Aktien und SPXW | 2,64 s | 4,38 s | 7,03 s | 32 / 32 Serien |

Die Übereinstimmung umfasst Open Interest, Geld- und Briefkurs, IV, Delta, Gamma, Theta und Vega. Beide Körbe enthalten gemeinsame Serien. Jeder Testlauf misst seinen eigenen Abruf. Bei offener gemeinsamer Sitzung verwendet der Test die reguläre Live-Abfrage und kontrolliert den Zeitversatz. Er schreibt keine Aufnahme und sendet keine Orders.

```sh
DISPERSION_CAPTURE="$HOME/Library/Application Support/Dispersion SPX/local/latest.json" \
cargo test --release --locked --lib tws_readonly -- --ignored --nocapture
```

## Erststart und echte IB-Scans der ersten Prüfrunde

Die native App startete im Finder mit leerem Datenordner. Der erste vollständige Scan an der lokalen TWS endete nach 326 Sekunden um 13:41:02 Uhr Berliner Zeit. Die App speicherte SPXW und 80 Aktienpaare ohne fehlenden Basiswert unter `~/Library/Application Support/Dispersion SPX/local/`. 17 Aktien erfüllten die Filter. Die elf gewählten Positionen stimmten in Kontraktkennungen und Mengen mit dem isolierten Starttest um 13:24:45 Uhr überein.

In den Wiederholungsläufen wechselte bei QCOM beziehungsweise TMUS der ausgewertete Strike gegenüber dem Scan um 12:15:02 Uhr. Beide Titel lagen in allen verglichenen Fällen über dem Spreadlimit und wurden nicht gewählt. Die erfolgreiche Gegenprobe der Positionen belegt daher keine identische Reproduktion aller Kandidaten.

Der letzte vollständige Erststart des nativen Testbuilds nach der Umstellung auf ausdrücklich bestätigten Datenmodus für das Open Interest dauerte 329 Sekunden und endete um 14:04:04 Uhr. Von 81 Basiswerten lieferten alle ein vollständiges Paar. 17 Aktien passierten die Filter. Bei den 22 ausgewählten Serien stimmten ConID, Strike, Menge und sämtliche Leg-Felder bis auf die jeweilige Abrufzeit mit dem gespeicherten Finder-Stand überein. Die unabhängige Gegenrechnung war für beide Korbgrößen identisch.

## Paketprüfung 0.3.0

Das [Mac-Paket](../../release/Dispersion-SPX-macOS-arm64.zip) enthält die App, eine Startanleitung, die Aktienliste, den Client-Vergleich und die Modellbeschreibung. Nach dem Entpacken wurden die Dateien byteweise verglichen. Die lokale Codesignatur und die [SHA-256-Datei](../../release/Dispersion-SPX-macOS-arm64.zip.sha256) wurden geprüft. Zum Nachprüfen genügt im Verzeichnis `release` der Aufruf `shasum -c Dispersion-SPX-macOS-arm64.zip.sha256`. Im Archiv befinden sich keine IB-Aufnahmen. Die App ist ad hoc signiert und nicht von Apple notarisiert.

Die entpackte App und die App in `release/` wurden jeweils über den Finder mit dem gespeicherten Stand neu geöffnet. Beide zeigten die zehn Aktien, zwei SPXW-Straddles und den unveränderten Faktorrest an. Die Prüfsumme der gespeicherten Aufnahme blieb gleich. Die Mach-O-Datei für Apple Silicon verwendet AppKit und Metal. Im nativen Abhängigkeitsbaum und in den verknüpften Frameworks fand sich keine Browser-Engine. Im laufenden Prozess war kein TCP-Listener geöffnet.

Für den Starttest des ZIP wurde die App mit `--offline` geöffnet. Der normale Release startete im Frozen-Modus. Bei einem separaten Test mit über `DISPERSION_HOME` umgeleitetem Datenordner auf der externen SSD blieb der Systemaufruf zum Öffnen der Datei hängen. Der Testprozess wurde beendet. Die reguläre Speicherung in `~/Library/Application Support/Dispersion SPX/local/` funktionierte in beiden Fällen. Der externe Ordner ist für den Betrieb der Finder-App nicht erforderlich.

## Noch ausstehende Intraday-Abnahme

Zum Prüfzeitpunkt war die gemeinsame US-Sitzung geschlossen. Der echte Live-Abruf von 22 beziehungsweise 32 Serien innerhalb des 12-Sekunden-Fensters und die Wiederverbindung nach einem tatsächlichen Ausfall während der Sitzung sind offen. Die Zustands- und Ereignistests prüfen die Programmlogik dafür. Sie können weder Datenabonnements noch die künftige Latenz der TWS bestätigen.
