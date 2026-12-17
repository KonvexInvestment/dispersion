# Modell und Grenzen · Version 0.4.0

Das Werkzeug unterstützt eine Entscheidung über **Long Dispersion**: Es verkauft Straddles auf den SPX (Klasse SPXW, PM-Abrechnung) und kauft Straddles auf große Einzelwerte desselben Verfalls. Die Position verdient, wenn die Einzelwerte untereinander weniger korreliert schwanken, als der Preis der Indexoptionen unterstellt. Sie verliert, wenn die Korrelation steigt, etwa im Ausverkauf.

Die App liest Marktdaten von Interactive Brokers (IB) und rechnet. Sie sendet keine Orders, liest kein Konto und keine Positionen, und sie hat keinen eigenen Internetzugang. Alle Zahlen sind Modellwerte für eine Entscheidung, keine Handelsbestätigung und keine Anlageberatung.

## 1. Eingangsdaten

| Quelle | Inhalt | Prüfung |
|---|---|---|
| SPY-Bestandsdatei von State Street (xlsx) oder CSV | Indexgewichte mit Stand | ≥ 400 Zeilen, Summe 95–101 %, absteigend sortiert; älter als 10 Tage sperrt das Signal |
| Quartalsdatei (CSV) | Termin, Zeitpunkt (vor/nach Börse), Status und zwei Quellen je Titel | fehlende oder widersprüchliche Zeile, Status `unknown`, keine zwei getrennten Quellen, Abdeckung endet vor Verfall oder Prüfdatum älter als 7 Tage → Titel „ungeprüft“ |
| IB-Scan | SPX und die 50 größten Werte nach SPY-Gewicht (GOOG und GOOGL getrennt) | siehe unten |

Der Scan holt je Basiswert die gelisteten Strikes des Verfalls, Geld- und Briefkurse sowie IB-Modellwerte (Tick 13) für Strikes um den geschätzten Forward. Die Suche weitet sich aus, bis der Forward und die 0,5-Delta-IV bestimmbar sind (höchstens ±8 % oder 14 bzw. 24 Strikes). Fehlt im Quote das Open Interest, holt der Scan es für die drei Strikes nahe Delta null nach. Für alle nicht gesperrten Titel kommen Flügel bei 85 bis 115 % des Kurses hinzu. Getrennt davon kommen Tagesschlusskurse (`TRADES`), die tägliche IV von IB, die Cboe-Indizes VIX, COR1M, COR3M, VXAPL, VXAZN, VXGOG, VXGS und VXIBM sowie Kurse für SPY und den Micro-E-mini (MES, erster Kontrakt nach dem Optionsverfall). Ein vollständiger Scan dauerte am 14.12.2026 abends rund neun Minuten (546 und 532 Sekunden).

## 2. Optionsmathematik

- **Forward** je Basiswert aus der Put-Call-Parität: Jeder Strike mit Geld/Brief auf beiden Seiten liefert ein Intervall `[K + (C_bid − P_ask)/D, K + (C_ask − P_bid)/D]`. Der Forward ist die Mitte der Schnittmenge, sonst der mit 1/Breite gewichtete Median der Intervallmitten (markiert). Dividenden stecken damit im Forward.
- **Laufzeit** in Kalendertagen bis 16:00 Uhr New York am Verfallstag, geteilt durch 365. Zins 4,0 %.
- **Bewertung** mit Black-76 auf dem Forward. IV aus dem Mid per Newton-Verfahren mit Bisektion als Rückfall, nur innerhalb der Arbitrage-Schranken.
- **Smile** aus den Mids aus dem Geld. Die Gesamtvarianz σ²T wird linear in ln(K/F) interpoliert, außerhalb flach fortgeschrieben.
- **0,5-Delta-IV**: der Punkt des Smiles mit ln(K/F) = σ²T/2.
- Geprüft gegen Hull (Lehrbuchbeispiel), 200 Punkte aus scipy und eine Payoff-Integration als zweite Methode (`tests/vol.rs`, `scripts/reference_vol.py`).

**Grenze:** Einzelwertoptionen sind amerikanisch. Das europäische Modell auf dem Parity-Forward unterschätzt den Wert vorzeitiger Ausübung, besonders bei Calls im Geld kurz vor einem Dividendentermin. Im Probelauf vom 14.12. lag die eigene IV des ABBV-Calls 280 um 3,4 Punkte über der IB-Modell-IV. Das passt zu dieser Grenze, belegt ist es nicht: Ob ABBV vor dem Verfall am 15.01.2027 ex Dividende geht, wurde nicht geprüft. Titel mit Ex-Dividende vor Verfall werden noch nicht markiert.

## 3. Implizite und realisierte Korrelation

Nach der Konvention des Cboe-Index COR1M/COR3M:

```text
ρ_impl = (σ_I² − Σ wᵢ² σᵢ²) / ((Σ wᵢ σᵢ)² − Σ wᵢ² σᵢ²)
```

- σ_I: 0,5-Delta-IV des SPX, σᵢ: 0,5-Delta-IV des Titels, beide aus dem eigenen Smile des Handelsverfalls.
- wᵢ: SPY-Gewichte der 50 größten Titel, auf die Rechenmenge renormiert. Die Rechenmenge sind die Titel mit gültiger 0,5-Delta-IV und vollständigen Schlusskursen. Ihr Anteil am Top-50-Gewicht muss mindestens 95 % betragen, sonst gibt es kein Signal.
- Realisierte Entsprechung mit denselben Gewichten: dieselbe Formel mit realisierten Volas aus Log-Renditen der letzten 21 und 63 abgeschlossenen Handelstage (Stichprobenvarianz × 252) und der realisierten SPX-Varianz.

Unterschiede zu Cboe: Cboe rechnet mit konstanter Laufzeit (30 Tage bei COR1M) und mit den Indexgewichten von S&P. Hier sind es Mid-IVs des konkreten Verfalls (am 14.12. 32 Tage) und SPY-Gewichte. Am 14.12. abends lag die eigene Rechnung bei 23,95 % und 24,19 % gegen COR1M 23,75 und 24,00, also um +0,20 und +0,19 Punkte daneben.

## 4. Break-even-Korrelation und Signal

Die Break-even-Korrelation ist die realisierte Korrelation, bei der das Buch bis Verfall nach Kosten null verdient. Die Näherung hält das Cash-Gamma bis Verfall konstant:

```text
A = Σ (wᵢ σ_r,ᵢ)²        B = (Σ wᵢ σ_r,ᵢ)² − A
a = 100 · V_I / (2 σ_I)  (V_I: Index-Vega in $ je Vola-Punkt, negativ)
L = Σ_Korb 100 · Vᵢ · (σ_r,ᵢ² − σᵢ²) / (2 σᵢ)
C = Spreads hin und zurück + Hedgekosten bis Verfall
P&L(ρ) = L + a · (A + ρ B − σ_I²) − C
ρ_BE   = (σ_I² − A + (C − L)/a) / B
```

Im Basisfall sind die realisierten Einzelvolas gleich den impliziten (σ_r = σ). Als Empfindlichkeit dienen σ_r = 0,9 σ und 1,1 σ.

**Signalregel** (Heuristik, ohne Backtest der Regel):

1. **Kein Signal (Daten)** hat Vorrang: Gewichte fehlen oder sind zu alt, Quartalsdatei fehlt, Abdeckung unter 95 %, ein Korbtitel fehlt in der Rechenmenge, letzter Schlusskurs nicht aktuell, Kurse eingefroren, Modellkonflikt (Nenner ≤ 0, ρ außerhalb der Grenzen, ρ_BE > 1).
2. ρ_f = höhere der beiden realisierten Korrelationen (21 und 63 Tage).
3. **Einstieg prüfen**, wenn ρ_BE − ρ_f ≥ 5 Punkte und der erwartete Ertrag bei ρ_f mit σ_r = 0,9 σ nicht negativ ist.
4. **Grenzfall**, wenn ρ_BE ≥ ρ_f, aber eine Bedingung aus 3 fehlt.
5. Sonst **Kein Einstieg**, ebenso wenn ρ_BE unter der Untergrenze −1/(n−1) liegt.

Das Signal trägt den Zeitstempel seines ältesten Eingangs und verfällt nach 30 Minuten.

**Befunde gegen das Verfahren:**

- Bei vega-neutraler Gewichtung reicht ein Abstand von genau 5 Punkten nicht für „Einstieg prüfen“. Im Testfall bleibt der Ertrag bei 0,9 σ mit −762 $ negativ. Der Grund: Das vega-neutrale Buch ist lang in Einzelwert-Vega, und das kostet, wenn die Einzelvolas niedriger realisieren als implizit. Erst ein kleineres Aktien-Vega (2.000 $ statt der vega-neutralen 3.000 $) bringt im selben Beispiel „Einstieg prüfen“.
- Die Benchmark-Studie COR1M gegen die realisierte Korrelation des Folgemonats (nicht überlappende 21-Tage-Blöcke, heutige Gewichte) ergibt für das letzte Jahr 11 Blöcke. COR1M lag nur in 6 davon über der realisierten Korrelation, im Mittel um +1,3 Punkte. Die Korrelationsprämie, von der Long Dispersion lebt, war in diesem Jahr klein und unbeständig.
- Am 14.12.2026 abends lautete das Ergebnis **Kein Einstieg**: ρ_impl 24,2 %, ρ_real 28,5 % (21 Tage) und 22,3 % (63 Tage), ρ_BE nach Kosten 19,9 %. Die Kosten bis Verfall betrugen 4.840 $ (Spreads 3.770 $, Hedge 1.070 $).

## 5. Korb, Strikes und Mengen

- **Korb**: die größten Indexwerte in Gewichtsreihenfolge, die alle Filter bestehen: Quartalszahlen geprüft und nicht vor Verfall, OI je Leg mindestens 500 (Aktien) bzw. 100 (SPXW), Spread im Limit, |Δ_Call + Δ_Put| ≤ 0,10, vollständige Historie. Der Grund für einen Ausschluss steht in der Korbwahl.
- **Handelsstrike**: unter den Strikes mit ausreichendem OI und Spread derjenige mit dem kleinsten |Straddle-Delta| nach IB. Vorher wählte die App nach OI. Das führte zum SPXW-Strike 7300, 3 % über dem Kurs, und zu einem Buch-Delta von +7.252 $ je 1 % SPX.
- **Mengen**: vega-neutral, die Summe der Roh-Vegas der Aktien-Straddles (IB-Vegas) gleich dem absoluten Index-Vega. Das Ziel-Vega je Titel ist proportional zum renormierten Indexgewicht. Ein Ganzzahl-Allokator, bei Bedarf mit exakter Branch-and-Bound-Suche, sucht eine Lösung mit Rest ≤ 2 % des Index-Vegas. Ergebnis der Suche ist entweder eine Lösung oder „bewiesen unlösbar“ bzw. „Suche erschöpft“.
- Das frühere Zielband von ±1 % **Faktor-Vega** entfällt. Es setzte geschätzte IV-Betas als exakt voraus. Der Standardfehler der Betas lag bei etwa 14 % des Index-Vegas, die Bandbreite der Schätzung also weit über dem Band (siehe Abschnitt 8).

## 6. Delta-Hedge

Jede Aktie wird mit −round(Σ Δ · 100 · q) Stück abgesichert, der Index mit MES (−round(Δ · 100 · q / 5) Kontrakte) oder SPY (Kursverhältnis, Basis bleibt offen). Gerundet wird kaufmännisch weg von null. Die Mengen werden beim Festlegen des Modells bestimmt und mit ihm gespeichert (Start-Hedge). Danach rechnet die App den Rest je Basiswert aus den aktuellen Deltas gegen diesen festen Hedge und zeigt daneben, welche Mengen ein neuer Hedge jetzt hätte. Ein MES entspricht 5 SPX-Einheiten, rund 350 $ je 1 % SPX. Bei kleinen Indexpositionen bleibt deshalb ein Rest, der mit ganzen Kontrakten nicht kleiner wird. Am 14.12. abends waren das +112 $ je 1 %. Vor dem Hedge glichen sich Aktien- und Indexdelta zufällig auf +14 $ aus. Diese Summe setzt einen Gleichlauf aller Kurse voraus und sagt deshalb wenig.

## 7. Kosten

- Spreads: Ein- und Ausstieg zum halben Spread, |q| · 100 · (Call-Spread + Put-Spread).
- Hedgekosten bis Verfall: je Handelstag die erwartete Nachsteuerung |Γ · 100 · q| · S · σ · √(1/252) · √(2/π) in Stück, Aktien zu 2 Basispunkten, MES zu 1,25 $ plus halbem Tick je Kontrakt. Handelstage nach NYSE-Kalender.

## 8. Datenqualität der IB-IV und Faktor-Diagnose

Der Prüfbefund vor dem Umbau lautete: Seit Oktober 2026 liegt die tägliche IV von IB an Tagen mit SPX −1,5 % oder schwächer um mehrere Punkte zu tief, und IB korrigiert alte Tage nicht. Wo Cboe einen Volaindex auf denselben Basiswert veröffentlicht, wird die Spanne IB-IV minus Cboe-Index geprüft. Ein Tag wird markiert, wenn sie um mehr als 3 · 1,4826 · MAD (mindestens 0,25 Punkte) vom Median der 63 Vortage abweicht. Für Titel ohne Referenz entfällt vorsichtshalber jeder Tag seit 01.10.2026 mit SPX −1,5 % oder schwächer (Kalenderregel, bis 11.12. sechs Handelstage).

Ergebnis vom 14.12. (250 Tage Historie):

| Titel | Referenz | markiert ab Oktober | Fehlalarme vor Oktober |
|---|---|---:|---:|
| SPX | VIX | 9 | 0,7 % |
| AAPL | VXAPL | 7 (u. a. 05.11. −5,8, 20.11. −4,6) | **5,9 %** |
| AMZN | VXAZN | 19 (u. a. 20.11. −12,4) | 0,7 % |
| GOOGL | VXGOG | 8 (u. a. 29.10. −14,5, 10.12. −7,3) | **4,4 %** |
| GS | VXGS | 6 | 0,7 % |
| IBM | VXIBM | 2 | 0,7 % |

Von den 51 Markierungen seit Oktober liegen 48 unter dem Median, die IB-IV war dort also zu tief. Nur 16 fallen auf die sechs Tage der Kalenderregel. Am 05.11. waren fünf der sechs Paare auffällig, am 30.10. keines. Der Fehler trifft also deutlich mehr Tage als die mit SPX −1,5 % oder schwächer. Für Titel ohne Referenz ist die Kalenderregel deshalb lückenhaft, ihre Betas bleiben teilweise verzerrt.

Das Ziel, vor Oktober höchstens 2 % Fehlalarme, verfehlen AAPL (8 von 135 Tagen) und GOOGL (6 von 136). Der größte Fehlalarm liegt bei beiden am 31.07. (AAPL −9,0, GOOGL −4,2 Punkte), kurz nach den Quartalszahlen. Die übrigen liegen zwischen 1,2 und 3,6 Punkten, beide Vorzeichen, ohne erkennbares Muster. Die Regel wurde dafür nicht nachträglich angepasst. Fehlalarme kosten Datenpunkte. Ob sie die Schätzung verzerren, ist nicht geprüft.

Die **Faktor-Diagnose** schätzt für jeden Korbtitel ein IV-Beta zum SPX (OLS auf täglichen IV-Änderungen, gekappt bei ±6 Punkten, geschrumpft zu 0,9 β + 0,1) auf den bereinigten Tagen. Markierte Tage entfernen beide angrenzenden Differenzen, Lücken werden nicht überbrückt. Ein gemeinsamer Block-Bootstrap (Blöcke zu 5 Tagen, 1.000 Ziehungen, fester Startwert) liefert ein 90-%-Band für den Faktor-Rest Σ Vegaᵢ · βᵢ + Index-Vega.

Am 14.12. ergab das für das vega-neutrale Buch einen Faktor-Rest von **−885 $ je SPX-Volapunkt (−26,7 % des Index-Vegas)**, 90-%-Band −43 % bis −11 %. Ohne Bereinigung wären es −36 %. Das vega-gewichtete Mittel der Betas liegt bei 0,73: Steigt die Index-IV um einen Punkt, steigen die Einzel-IVs im Mittel weniger. Genau das ist das Korrelationsrisiko der Position. Die Bereinigung verschiebt einzelne Betas stark (NVDA 1,03 → 1,62, AMZN 0,32 → 0,63). Die Diagnose ändert keine Mengen.

## 9. Risiko

Jedes Leg wird mit Black-76 auf seinem Forward neu bewertet. Ausgangs-IV ist die IB-Modell-IV des Kontrakts, der Smile aus dem Scan liefert die Form.

- **Modi**: Sticky Strike (IV je Strike bleibt), Sticky Moneyness (IV folgt dem Smile bei neuem ln(K/F)), Skew-Versteilung (wie Sticky Moneyness, Index-IV zusätzlich +2 Punkte je −10 % logarithmischer Indexbewegung). Der Plan sah eine Versteilung um den Forward vor. Bei Straddles am Geld hätte sie kaum Wirkung, deshalb folgt sie hier der Indexbewegung.
- **Raster** Kurs −10 bis +10 % gegen IV −5 bis +15 Punkte für alle Legs, dazu proportional ±10 %; mit und ohne gerundeten Hedge.
- **Vega nach Moneyness** (< 90, 90–97,5, 97,5–102,5, 102,5–110, > 110 %) vor und nach ±5/±10 %; ein Verfall.
- **Vanna und Volga** je Basiswert. Bei Straddles am Geld sind beide klein, die Wirkung größerer Bewegungen zeigen die Buckets.
- **Stresstests**: Korrelation +10/+25 Punkte bei festen Einzel-IVs, Index- und Aktien-IV getrennt, −5 % in allen Modi, Gap −8 % mit IV-Sprung, Rally, Einzeltitel ±10 %, Zeitablauf.
- **IB-Neubewertung**: IB berechnet jede Option mit `calculateOptionPrice` für Kurs und IV vor und nach dem Schock. Das eigene Modell rechnet mit denselben Eingaben. Zulässige Abweichung jeweils 2 % des IB-Werts, mindestens 5 $ je Leg, 25 $ je Seite und 50 $ netto.

Beispiel 14.12. abends, vor Spreads: Korrelation +10 Punkte kostet 10.389 $, SPX +10 % bei unveränderten Aktien 74.850 $, sieben Tage Zeitablauf 7.233 $. Nach −10 % ist das Buch mit +1.227 $ je Volapunkt netto long Vega (Sticky Strike): Bei seiner niedrigeren Vola liegt der Index-Straddle nach derselben Bewegung weiter aus dem Geld, sein Vega schrumpft stärker als das der Aktien-Straddles.

## 10. Was das Werkzeug nicht leistet

- Keine Orders, keine Ausführungsqualität, keine Margin, kein Depotabgleich.
- Kein Backtest der Handelsregel. Die COR1M-Studie ist eine Benchmark, keine Trefferquote.
- Break-even als Näherung mit konstantem Cash-Gamma. Sprünge, Gamma-Pfad und Hedge-Häufigkeit sind nicht modelliert.
- Amerikanische Ausübung und Dividendentermine nur über den Parity-Forward.
- SPY-Gewichte statt S&P-Streubesitzgewichten. Die Quartalstermine stützen sich für die meisten Titel nur auf Kalenderschätzungen (siehe Prüfprotokoll).
- Ein Verfall im Buch. Keine Short Dispersion.
