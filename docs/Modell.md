# Was hier vega-neutral bedeutet

Für ein Modell mit vielen Basiswerten gibt es viele verschiedene IV-Bewegungen. Ein einziger Indexstraddle kann deren Effekte nicht gleichzeitig ausgleichen. Das Desk neutralisiert die **lineare Reaktion auf einen geschätzten gemeinsamen SPX-IV-Faktor**. Im Modell ist diese Reaktion laufend messbar. Zwischen zwei Messungen können sich Preise, Greeks, Betas und Spreads erheblich ändern.

Die Anregung aus Nassim N. Talebs [Dynamic Hedging](https://www.wiley.com/en-us/Dynamic%2BHedging%3A%2BManaging%2BVanilla%2Band%2BExotic%2BOptions-p-9780471152804) ist, Vega in seiner Laufzeit und Position auf der Oberfläche zu betrachten und die Stabilität des Hedges unter veränderten Marktbedingungen zu prüfen. Die Regression, Schwellen, Gewichtung und Optimierung unten sind eigene, überprüfbare Entscheidungen für dieses Dashboard.

## 1. Instrumente, Einheiten und Qualität

- Ein Straddle besteht aus einem Call und einem Put auf denselben Basiswert, Strike und Verfall mit gleicher Stückzahl. Beim Index wird die PM-Klasse SPXW verwendet. Das vermeidet einen absichtlichen Mix aus AM- und PM-Abrechnung. [Cboe zu SPX-Serien](https://www.cboe.com/available_weeklys/).
- Alle Beträge stehen in USD. Delta, Gamma, Theta, Vega, Modellpreis, IV und Basiswert kommen je Leg über [IB-Modell-Tick 13](https://www.interactivebrokers.com/docs/tws-api/doc/md/option-greeks). IV wird intern dezimal geführt. Ein Volatilitätspunkt ist der Schritt von 19 % auf 20 %. Die übliche Vega-Einheit beschreibt die Preisänderung bei einem solchen Schritt. [IBKR zu den Greeks](https://www.interactivebrokers.com/campus/trading-lessons/introduction-to-options-the-greeks/).
- IB qualifiziert beide Optionen mit USD, Multiplikator 100 und eigener ConID. Generic Tick 101 wird über Tick 27 für Calls und 28 für Puts ausgewertet. Für die Liquidität zählt das kleinere OI beider Seiten und der größere relative Spread. Der Spread entspricht (Ask − Bid) / Mid. Negative Platzhalter, gekreuzte oder identische Quotes, fehlende Greeks, unpassende Klassen, gemischte Datenmodi oder ein unterbrochener Feed schließen eine verwendbare Messung aus.
- Die IB-Kette liefert mögliche Strikes. Im Bereich von ±5 % um den Referenzkurs werden bis zu sieben Strikes pro Aktie und 200 für SPXW geprüft. Runde Strikes werden in der Vorauswahl bevorzugt. Sind zwei Strikes bezüglich des OI-Filters gleichwertig, entscheidet der höhere Wert von `ln(minimales OI) − 36 × |Strike / Kurs − 1|`. Bis zu sieben ranghohe Paare werden bei Bedarf auf Quotes und Modellwerte geprüft. Eine erneute Preisprüfung verlangt höchstens 5 % Abstand zum IB-Modellkurs. Eine OI-starke Option kann ein erhebliches Delta haben.
- Das Dashboard verwendet zunächst 500 offene Kontrakte pro Leg, höchstens 12 % Spread und maximal 2 % des kleineren OI als Modellgröße. Das sind konfigurierbare Filter und eine feste Größenbegrenzung. Sie ersetzen weder Orderbuchtiefe noch Ausführbarkeit. Fehlende Aktien werden weggelassen und im Scan protokolliert. Auch SPXW muss die Grenzen einhalten, damit die App einen neuen Korb übernimmt. Bei einem bereits festgelegten Korb löst nachlassende Liquidität eine Warnung aus. Ein regulärer OI-Tick mit dem Wert null erlaubt die Risikobewertung, eine fehlende Meldung verhindert den Live-Status.
- Der Verfallsvergleich schaut auf höchstens acht gemeinsame Termine von 14 bis 50 Tagen. Er prüft für SPXW bis zu 24 ausgewählte Strikes. Bei einem noch leeren Modell werden die ersten 10 bzw. 15 konfigurierten Aktien für den Kettenabgleich verwendet. Optional lässt sich das kleinere OI beider Seiten je Aktie des aktiven Korbs abfragen. Dafür wird der Kurs der aktuellen Aufnahme als Referenz für die Strike-Suche verwendet. Neue Preise, Spreads, Greeks und andere mögliche Korbmitglieder werden beim vollständigen Scan geprüft.

## 2. Auswahl und Indexabbildung

Für alle Kandidaten müssen 121 datumsgleiche, abgeschlossene Tageswerte vorliegen. Kurse kommen über IB `TRADES`, implizite Volatilitäten über `OPTION_IMPLIED_VOLATILITY`. Die IV-Zeitreihe ist ein rollierender [30-Tage-Proxy des Basiswerts](https://www.interactivebrokers.com/support/faq/content/volatility-being-calculated-81630337). Sie bildet die Historie des aktuellen Strikes und seine Skew-Dynamik nur näherungsweise ab. Der laufende Handelstag wird vor 17 Uhr in New York aus der Schätzung entfernt.

Die Kursgewichte minimieren den mittleren quadratischen Abstand täglicher Log-Renditen vom SPX in den ersten 100 von 120 Änderungen. Ein quadratischer Konzentrationsterm und eine kleine Strafkomponente für geringe Liquidität stabilisieren die Auswahl. Alle Gewichte sind positiv und summieren sich zu eins. Bei zehn Namen liegt die Zieluntergrenze bei 4 %, bei 15 bei rund 2,67 %. Die Obergrenze beträgt 22 %. Höchstens 40 % der **Anzahl** dürfen auf denselben Sektor entfallen. Es gibt keine Garantie für das globale Optimum. Der Algorithmus fügt Namen schrittweise hinzu und prüft anschließend bis zu acht Tauschrunden.

Die **tatsächlichen** Gewichte in der Anzeige sind Anteile am absoluten Aktien-Roh-Vega nach Stückelung. Dadurch lässt sich prüfen, wie weit sich der umsetzbare Modellkorb vom Kursziel entfernt hat. Die Korrelation und der annualisierte Tracking Error werden für die letzten 20 Renditen mit diesen Gewichten berechnet. Der Tracking Error ist die Stichprobenstandardabweichung der täglichen Renditedifferenzen mal √252.

Heutige Liquidität, Titelliste, Filter, Strike-Auswahl und Optionsgrößen fließen ein. Der Rückblick belegt keine historische Handelbarkeit. Indexgewichte, tägliche Indexumschichtungen, Corporate Actions, individuelle Dividenden und der Hedge-Pfad werden nicht vollständig repliziert.

## 3. Hedge und Ganzzahlen

Für jede Aktie schätzt das Programm aus 120 Änderungen der IB-IV in Volatilitätspunkten eine lineare Steigung. Die reguläre Schätzung begrenzt beide täglichen Änderungen auf das Intervall [−6, +6] und zieht die Steigung um 10 % in Richtung eins. Das Gewicht der SPX-IV selbst ist eins.

```text
x(t)     = 100 × ΔIV_SPX(t)
yᵢ(t)    = 100 × ΔIVᵢ(t)
βᵢ       = 0,9 × Cov(clip(x), clip(yᵢ)) / Var(clip(x)) + 0,1
vᵢ       = 100 × (IB-Vega_Call + IB-Vega_Put)
V_roh    = Σ qᵢ × vᵢ
V_Faktor = Σ qᵢ × vᵢ × βᵢ
Rest %   = 100 × V_Faktor / |q_SPX × v_SPX|
```

Der zweite Faktorwert für Stress verwendet nur Tage mit steigender SPX-IV und den Quotienten Σ(x × yᵢ) / Σ(x²), ohne Begrenzung oder Schrumpfung. Bei zu wenig Bewegung, schwachem IV-Zusammenhang oder unplausibler Steigung scheidet ein Titel aus. Die Schätzung ist kein kausales Modell. Der ausgewiesene gleichgerichtete Beta-Fehler summiert den Effekt eines Standardfehlers je Steigung. Er ist eine Sensitivität, kein Konfidenzintervall für das Portfolio.

Bei nur einem Verfall skaliert ein für alle gleiches Laufzeitgewicht jedes Vega identisch. Es ändert daher die Neutralitätsbedingung nicht. Das Faktor-Vega ist ebenfalls **ein gewichtetes Vega**, dessen Gewichte eine konkret geschätzte IV-Mitbewegung ausdrücken. Roh-Vega misst separat den parallelen Schock um einen Punkt bei allen Werten. Beide Sichtweisen können erheblich voneinander abweichen.

Für Long Dispersion ist die SPXW-Stückzahl negativ und die Aktienseite positiv. Short Dispersion kehrt die Vorzeichen um. Ist G das absolute Index-Vega und w der Kurszielkorb, lautet die anfängliche kontinuierliche Gesamtgröße der Aktienseite `G / Σ(wᵢ × βᵢ)`. Je Name wird der entsprechende Anteil durch das IB-Straddle-Vega geteilt. Ein ganzzahliger Algorithmus verteilt fehlende Kapazität neu und prüft auch gleichzeitige Änderungen an zwei Mengen. Ein Titel erhält mindestens ein Paar und höchstens den ganzzahligen OI-Spielraum. Die Suche minimiert zugleich Faktorrest und Gewichtsverschiebung. Sie behauptet keine exakt erreichbare Null.

Die Standardvorgabe beträgt **±1 % des absoluten SPXW-Vegas** bei zwei Indexstraddles. Das ist eine anfängliche Modellgröße ohne individuelle Budget- oder Marginprüfung. Der bestehende Entwurf behält seine Stückzahlen bei frischen Kursen. Eine neue Berechnung muss explizit übernommen werden. Eine isolierte Änderung des Verfalls ersetzt den Korb erst nach erfolgreichem Scan.

### Vega-Monitor

Ein Klick auf die erste Kennzahl öffnet die Aufteilung des Faktor-Vegas in Aktien und Index. Das Band in USD wird aus dem jeweils gemessenen absoluten SPXW-Vega berechnet. Der Monitor hält für den aktuellen Korb bis zu 60 erfolgreiche Live-Messungen im Arbeitsspeicher. Rote Punkte kennzeichnen Werte außerhalb des Bands. Die Abstände folgen der Messreihenfolge. Eine unterbrochene Verbindung oder ein Abstand von mindestens 25 Sekunden trennt die Linie. Ein neues Modell oder ein Neustart beginnt eine neue Messreihe.

**Sitzungsprotokoll** erfasst die vollständigen Live-Pakete beim Modellstart, bei der laufenden Überwachung und beim manuellen Aktualisieren. Ein fehlgeschlagener Abruf des Monitors oder ein gescheiterter Schnellabruf in der aktiven gemeinsamen Sitzung erzeugt einen Fehlerdatensatz ohne Risikowerte. Die erste erfolgreiche Messung nach einem oder mehreren Fehlern zählt als eine Erholung. Bei mindestens zwei gültigen Messungen zählt eine unterbrochene Verbindung oder ein Messabstand ab 25 Sekunden als Lücke. Der größte Paketversatz ist die maximale Differenz zwischen ältestem und jüngstem lokalen Abruf eines gültigen Pakets. Die Bandquote teilt die Zahl der Pakete innerhalb der Toleranz durch die Zahl aller gültigen Pakete. Aussagen über unbeobachtete Zeitabschnitte sind damit nicht möglich.

Das Protokoll ist nach Handelstag in New York und festgelegtem Modell getrennt. Es hält bis zu 8.192 Einträge im Speicher. Beim ersten protokollierten Abruf an einem neuen Handelstag, beim Modellwechsel oder beim Beenden endet die bisherige Reihe. Die Anzeige nennt Zeiten in Berlin. Der optionale CSV-Export enthält UTC-Zeitstempel, Datenquelle, Modellreferenz, Verfall, vorzeichenbehaftete Indexmenge, Serienanzahl, Band, Paketversatz, Risiko und Fehler. Ein CSV-Export verändert die Messreihe nicht.

Der Anpassungsvorschlag stellt aktuelle und neu berechnete Mengen je Call und Put gegenüber. Als einmalige Kosten zählt die absolute Mengenänderung mal 100 mal die Summe der halben Geld-Brief-Spannen des Paars. Ein Straddle mehr oder weniger zählt als zwei Einzelkontrakte. Drei Verfahren lassen sich direkt vergleichen.

| Verfahren | Ziel |
|---|---|
| Spreadkosten | Bei verlassenem Vega-Band oder zu geringer OI-Kapazität eine zulässige Korrektur mit möglichst geringen einmaligen Spreads finden. Solange Größe und Band passen, ist die Vorgabe, die Mengen zu halten. |
| Halbes Band | Bei demselben Auslöser die engere Hälfte des Bands anstreben. Bei ±1 % ist das Ziel ±0,5 %. |
| Zielgewichte | Die Stückelung der Aktienseite aus den ursprünglichen Kurszielgewichten und den neuen IB-Vegas erneut berechnen. |

Die ersten beiden Methoden suchen ganzzahlige Lösungen mit Branch-and-Bound. Die Suche schließt Zweige anhand der noch erreichbaren Faktor- und Stressbeiträge und einer Untergrenze der Spreadkosten aus. Der Rechenaufwand ist auf 80.000 Knoten je Suche begrenzt. Bei erreichtem Limit kann eine günstigere Lösung existieren. Die App weist auf ein erreichtes Limit hin. Die Anzahl der Indexstraddles bleibt unverändert.

Für eine Übernahme aus dem Monitor gelten zusätzlich zu OI, Spread, Strike-Abstand und Vega-Band folgende Grenzen. Das absolute Stress-Vega darf 5 % des Index-Vegas erreichen, jeder Anteil am Aktien-Roh-Vega maximal 27 %. Zulässig sind höchstens sechs Prozentpunkte Abweichung vom Ziel je Aktie und 15 % für die halbe Summe der absoluten Gewichtsabweichungen. Der Monitor prüft dieselben Mengen nochmals an einem neuen Live-Paket. Er bricht unter anderem bei höheren Spreads, einer Verletzung der Grenzen oder einer inzwischen überflüssigen Korrektur mit der ersten oder zweiten Methode ab. Es erfolgt kein Orderversand.

## 4. Gegenprobe und Korrelation

Die Tabelle **Vega-Hedges im Vergleich** stellt drei idealisierte kontinuierliche Regeln bei identischem Index-Vega gegenüber. Die IV-Steigungen kommen ausschließlich aus den ersten 100 Änderungen. Es folgen 20 Testtage, an denen die Aktien-IV-Änderungen mit den heutigen Kurszielgewichten gewichtet werden. Bei der Roh-Regel beträgt die Größe der Aktienseite G, beim Faktor-Hedge G geteilt durch das gewichtete Trainings-Beta. Für die IV-Gewichtung wird G durch das gewichtete Mittel von Einzel-IV / SPX-IV am letzten Trainingstag geteilt. Das entspricht einem gleich großen prozentualen Schock der Volatilitäten, etwa einer Bewegung von 20 auf 22 % beim Index und 40 auf 44 % bei der Aktie. Die Laufzeitgewichtung allein ergibt hier dieselbe Skalierung wie die Roh-Regel. Die linearen IV-Effekte werden ohne Kosten und ohne Stückelung verglichen.

- **Rest** ist die Regressionssteigung der linearen täglichen IV-P&L auf die SPX-IV-Änderung. Ein kleiner Betrag spricht für wenig lineare SPX-IV-Empfindlichkeit in diesem Fenster.
- **RMS** ist die Wurzel des Durchschnitts der quadrierten täglichen Effekte. Der schwächste Tag ist der kleinste Effekt. Beide können trotz geringerer Steigung schlechter werden.
- **Historisches IV-Restrisiko** oberhalb der Tabelle bezieht sich hingegen auf die heutigen gerundeten Mengen und sämtliche 120 Änderungen.

### Weitere Zeitfenster

Für jeden Block lernt das Programm aus den vorhergehenden 100 Tagesänderungen die Titelauswahl, Kurszielgewichte und IV-Betas neu. Danach werden 20 weitere Änderungen mit festgehaltenen Gewichten und Steigungen ausgewertet. Das nächste Fenster verschiebt sich um 20 Tage. So überschneiden sich die Testtage nicht. Je nach verfügbarer Historie werden bis zu zwölf Blöcke geprüft. Fehlt im anschließenden Test ein Tageswert für ein ausgewähltes Papier, entfällt der Block mit einem Hinweis. Der Algorithmus wählt dafür keinen Ersatztitel anhand späterer Daten.

Für alle Blöcke gilt das gleiche vorzeichenbehaftete Index-Vega des Modellstarts als USD-Skalierung. Die Spalte **Ø untere 5 %** mittelt pro Regel die niedrigsten 5 % ihrer täglichen linearen IV-Effekte, auf ganze Tage aufgerundet. Die Zusammenfassung verwendet alle gültigen Testtage. Die heutige Liste, Sektoren, Optionen, OI und Spreads begrenzen den Suchraum in jedem Fenster. Das Verfahren kann daher die damalige Handelbarkeit, den damaligen Indexbestand oder eine realisierte Options-P&L nicht nachweisen. Kursentwicklung, Gamma, Theta, Stückelung und Transaktionskosten gehen in diese IV-Gegenprobe nicht ein.

Für die Korrelation gilt die Varianzidentität mit `aᵢ = wᵢ × σᵢ`.

```text
ρ = (σ²_Index − Σ aᵢ²) / ((Σ aᵢ)² − Σ aᵢ²)
```

Die Historie vergleicht den **impliziten Proxy** aus 30-Tage-IV mit der **realisierten Korrelation** aus jeweils 21 vergangenen Tagesrenditen. Für Letztere stammt die Portfoliovarianz aus dem Teilkorb selbst. Die Risikoseite verwendet beim Verfalls-Proxy das Call-/Put-Mittel der ausgewählten Strikes. Die Nähe zum Index, Moneyness und Skew beeinflussen die Interpretation. Das Desk repliziert keinen [offiziellen Cboe-Korrelationsindex](https://www.cboe.com/us/indices/implied/). Die Gewichte sind konstant rückgerechnet. Die Differenz ist kein Gewinnversprechen. Werte außerhalb der Gleichkorrelationsgrenzen werden als Modellkonflikt markiert.

## 5. Kosten und Stresstests

Der Mid-Wert ist vorzeichenbehaftet. Eine positive Nettoprämie ist ein Mittelabfluss. Der theoretische Einstieg addiert die halben Spreads aller Legs zum Mid. Die Kosten für Hin- und Rückweg setzen denselben vollen Spread je Kontrakt an. Gebühren, Markteinfluss, Finanzierung, Margin und Hedge-Kosten sind offen.

Die 63 Zellen verwenden einen lokalen europäischen Näherungspreis mit Forward `K + C_IB − P_IB`, linear ablaufendem Carry, ohne Diskontierung und mit einer Untergrenze der IV von 0,1 %. Differenzen zählen, keine lokal erzeugten Greeks. Aktien-IV wird gemäß IV-Beta verschoben. Die detaillierten Szenarien enthalten außerdem unterschiedliche Kurs-Betas, Zeitablauf, einen Einzelwertsprung, einen isolierten Indexanstieg und einen Korrelationsanstieg bei konstanten Einzel-IV. US-Einzeltitel können vorzeitig ausgeübt werden. Diskrete Dividenden, Veränderungen der Volatilitätsfläche und Preissprünge können die Näherung deutlich verzerren.

**Start-Delta neutral** zieht je Basiswert den einmaligen linearen Effekt aus den anfänglichen IB-Deltas ab. Bei SPX ist das ein theoretischer USD-Betrag je Indexpunkt. Ein realer Hedge erfordert ein handelbares Instrument und hat Basisrisiko. Es gibt keine laufende Absicherung. Der Wert kann sich nach dem ersten Schritt bereits ändern.

**IB-Neubewertung** hält Kontrakte und Mengen fest und fragt [calculateOptionPrice](https://www.interactivebrokers.com/docs/tws-api/doc/md/option-greeks) je Leg für Basis und Schock ab. Bei gleichzeitiger Kurs- und IV-Bewegung werden der reine Kurs- und der reine IV-Effekt zusätzlich separat von IB berechnet. Der gemeinsame Rest ist die Wechselwirkung. Die lineare Näherung nutzt das Delta und Vega der IB-Ausgangsberechnung. Ihre Differenz zur vollständigen P&L zeigt die Beiträge jenseits der lokalen Steigungen. Der Broker bestimmt die Preis- und Vega-Werte zum aktuellen Bewertungszeitpunkt. Diese können von eingefrorenen Tick-13-Werten abweichen. Reguläres Faktor-Vega wird vor und nach dem Schock mit denselben regulären Betas ausgewiesen. Der Stress-Schalter ändert nur die angenommenen IV-Bewegungen. Bei unvollständiger Antwort entfällt das gesamte Ergebnis.


### Anpassungsaufwand

Die IB-Neubewertung zeigt den Modellaufwand für eine erneute Neutralisierung nach dem Schock. Der Algorithmus verwendet das neue IB-Vega jeder Option und die bisherigen Zielgewichte, Strikes, Betas, OI-Grenzen und die feste Anzahl der Indexstraddles. Er summiert die absoluten Mengenänderungen je Call und Put. Seine Kostenschätzung multipliziert diese Änderungen mit den jeweiligen halben Ausgangsspreads. Verschlechterungen der Liquidität, Ausführungskosten und ein möglicher Strike-Wechsel bleiben offen. Liegen Strikes nach dem Schock außerhalb des Suchbereichs, zeigt die Anwendung die betroffenen Namen an. Kein Szenario ändert die gespeicherten Mengen.

Für die Varianten **Spreadkosten** und **Halbes Band** prüft die Suche auch den Abstand zum geschockten Kurs und die Stress- und Gewichtsgrenzen. Ohne zulässige Lösung bleibt die rechnerische Neugewichtung ein Anhaltspunkt für den Anpassungsbedarf.

## 6. Kosten, OI und Korbwechsel

**Korbwahl → Kosten & OI** beginnt mit den bestehenden Grenzen. Weitere Kombinationen verwenden nur strengere Werte aus 500, 1.000, 2.000, 3.000, 5.000 und 10.000 für das Aktien-OI je Leg und 12, 10, 8, 6, 4 und 2 % für den maximalen relativen Spread. Die OI-Grenze des Index bleibt fest. Das Spreadlimit gilt für Index und Aktien. Bei Standardwerten ergeben sich 36 Kombinationen einschließlich der Ausgangslage. Der Vergleich benutzt die Kontrakte des letzten Vollscans. Eine erneute Strike-Suche ist erst Teil des nächsten Scans.

Die Liste verdichtet identische Stückelungen, sortiert die Alternativen nach den Kosten für Hin- und Rückweg und zeigt die Werte des Kontrollfensters nur zur Diagnose. Varianten mit Warnungen sind für die unmittelbare Filterübernahme gesperrt. Durch eine Neuberechnung werden die festgelegten Stückzahlen und die P&L-Referenz ersetzt. Bei geöffneter Sitzung wird die gewählte Titelauswahl mit neuen IB-Kursen bewertet. Im geschlossenen Markt oder im Offline-Modus gelten die Werte des vollständigen Scans.

Ein **IB-Scan** stellt bei einem vorhandenen Modell zunächst eine Vorschau bereit. Stimmen beide ConIDs überein, zählen als Aufwand die absolute Mengendifferenz und die halben neuen Spreads. Ein anderer Strike oder Verfall bedeutet Schließen und Wiedereröffnen. In diesem Fall zählen die alten und neuen Mengen mit den jeweils vorliegenden Spreads. Die beiden Kursstände können zeitlich auseinanderliegen. Die Vorschau verfällt spätestens nach 24 Stunden, am Ende der laufenden Sitzung oder bei Beginn einer Sitzung seit einer Frozen-Aufnahme. Ein Live-Vorschlag wird vor der Übernahme mit seinen konkreten Serien und Mengen erneut geprüft.

## 7. Bewertung der festen Modellpositionen

**Kurse laden** erneuert die gemeinsamen IB-Handelszeiten und die Marktdaten der 22 oder 32 Optionsserien. Der Abruf ändert weder Verfall noch Strike, Stückzahl, IV-Beta oder historische Daten. Bei Frozen muss pro Paar zuerst das OI eintreffen. Alle Abrufe müssen im letzten 60-Sekunden-Intervall der Prüfung liegen. Die Abrufzeit begrenzt die Dauer der Abfrage. Der tatsächliche letzte Börsenkurs kann deutlich älter sein. Live erfordert ein vollständiges Paket mit maximal zwölf Sekunden Differenz der lokalen Abfragezeiten und einem Alter des ältesten Abrufs unter 25 Sekunden. Eine alte Auswahl kann weiterhin aktuelle Quotes und gleichzeitig eine Warnung zum Alter des Scans haben.

**Modell-P&L** vergleicht den bei der letzten Festlegung gespeicherten Ausgangspunkt mit einem neuen vollständigen Paket für exakt dieselben ConIDs und Mengen. Vor dem zweiten Paket bleiben die Änderungsfelder leer. Die jüngste Bewertung und der Live-Verlauf werden nicht dauerhaft gespeichert. Die P&L ist eine Modellgröße ohne tatsächliche Ausführungen oder Depotabgleich.

Für ein Leg steht n für die vorzeichenbehaftete Stückzahl mal 100, M für den Mittelwert von Bid und Ask, B für den IB-Modellpreis und h für den halben Spread. Die Indizes 0 und 1 bezeichnen Ausgangs- und Vergleichskurs. Für die IV gilt die dezimale Darstellung.

```text
Mid                 = Σ n × (M₁ − M₀)
Nach Spreads        = Mid − Σ |n| × (h₀ + h₁)
IB-Modell           = Σ n × (B₁ − B₀)
Delta               = Σ n × Delta₀ × ΔS
Gamma               = Σ n × ½ × Gamma₀ × ΔS²
Vega                = Σ n × Vega₀ × 100 × (IV₁ − IV₀)
Theta               = Σ n × Theta₀ × verstrichene Sekunden / 86.400
Gemeinsame IV       = Faktor-Vega₀ × Änderung der SPXW-IV in Punkten
Relative IV         = Vega − Gemeinsame IV
Modellrest          = IB-Modell − Delta − Gamma − Vega − erfasstes Theta
Mid-Modell-Differenz = Mid − IB-Modell
```

Die Änderung der SPXW-IV ist das mit den ursprünglichen Call- und Put-Vegas gewichtete Mittel der beiden IV-Änderungen in Punkten. Dadurch ist der relative IV-Beitrag des Index selbst null. Der gemeinsame Beitrag beschreibt den gewählten Faktor. Der relative Anteil enthält auch Änderungen des Skew und Schätzfehler der Betas.

Der Betrag nach Spreads entspricht einem theoretischen Einstieg zu Ask für Long und Bid für Short sowie dem spiegelbildlichen Ausstieg. Der Delta-Ausgleich zieht den einmaligen anfänglichen Delta-Effekt vom Mid-Ergebnis ab. Theta wird nur bei zwei Intraday-Bewertungen zeitanteilig geschätzt. Sobald ein Frozen-Stand beteiligt ist, bleibt der Zeitanteil im Modellrest. Die offiziellen IB-Greeks und der IB-Modellpreis können von der Entwicklung der quotierten Mittelpunkte abweichen. Modellrest und Mid-Modell-Differenz bleiben getrennt sichtbar.
