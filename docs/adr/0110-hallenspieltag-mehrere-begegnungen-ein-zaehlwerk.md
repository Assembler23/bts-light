# 0110 — Hallenspieltag: mehrere Begegnungen in einem Zählwerk, Begegnung als Spielort, Ansichten je Begegnung, zu zweit und kompakt

- **Status:** accepted
- **Datum:** 2026-11-28
- **Baut auf:** [ADR 0107](0107-punktspiel-als-dritte-turnierquelle.md), [ADR 0108](0108-bts-light-ohne-oberflaeche-fuer-punktspiele.md),
  [ADR 0109](0109-begegnungs-sicht-ueber-den-relay-und-logo-per-vereins-id.md); badhub ADR-0102 (Hallenspieltag)

## Kontext

Ein Verein trägt oft mehrere Heimspiele gleichzeitig in einer Halle aus (1. und 3. Mannschaft, je zwei Felder).
Bisher bediente ein bts-light genau eine Begegnung: ein Paket, Match-ID = Spielnummer, Felder 1–4, ein
Relay-Namespace, eine Ansicht `/info/begegnung`. Zwei Begegnungen hießen zwei Zählwerke, zweimal „Feld 1“ und keine
gemeinsame Übersicht.

badhub fasst solche Begegnungen seit ADR-0102 zu einem **Hallenspieltag** zusammen: eine Kopplung je Spieltag, ein
Paket mit allen Begegnungen (Schema 2), Felder der Halle in festen Bereichen je Begegnung, im Spieltag eindeutige
Match-ID `mid = position × 100 + nr`, Meldungen mit `mid`, Liveticker unter der Kennung des Spieltags.

## Entscheidung

1. **Eine Quelle, ein Zählwerk je Spieltag.** `quelle::punktspiel` liest Schema 2 (`?schema=2`) und führt intern
   immer einen Spieltag mit einer oder mehreren Begegnungen. Ein Paket in Schema 1 (badhub vor dem Hallenspieltag)
   wird zu einem Spieltag mit einer Begegnung (`Paket::alt`), Meldungen gehen dann weiter mit `nr`. Gekoppelt wird
   der Spieltag: seine Kennung ist Schlüssel des Tokens und GUID des Livetickers.
2. **Match-ID = `mid`, Felder = Hallenfelder.** Snapshot, Tablets, Liveticker und Punktverlauf arbeiten mit `mid`;
   die Felder heißen wie in der Halle (1 bis 8).
3. **Begegnung = Spielort.** Bei mehreren Begegnungen ist jede ein `BtpLocation` mit ihren Feldern, ihre Spiele
   hängen daran. Damit gelten die vorhandenen Mehr-Hallen-Bausteine: Monitore nennen „Begegnung · Feld 3“, Übersicht
   und Geräteliste gruppieren nach Begegnung, und die Feldvergabe hält ein Spiel auf den Feldern seiner Begegnung
   (Hallenbindung). Zusätzlich meldet bts-light einen Aufruf auf ein fremdes Feld nicht an badhub und nennt der
   Turnierleitung den Grund (`feld_fehler`). Spielbezeichnung im Spieltag: Kurzname der Heimmannschaft vor der
   Disziplin („Heim 3 1.HD“) — so steht die Begegnung auch in Liste und Ansage.
4. **Sichten aller Begegnungen in einem Frame.** `HostFrame::Begegnung` bekommt `sichten` (höchstens 4, je Sicht
   die Deckel aus ADR 0109); `sicht` trägt weiter die erste. Ein Relay ohne `sichten` zeigt so Position 1, ein Host
   ohne `sichten` wird wie bisher gelesen. Mit nur einer Begegnung bleibt `sichten` leer, der Frame sieht aus wie
   vorher. `BegegnungSicht.position` nennt die Position; eine Zeile trägt die `mid`.
5. **Drei neue Ansichten, LAN und Cloud gleich:**
   - `/info/begegnung/<n>` — Begegnung n, dieselbe Seite wie `/info/begegnung` (= Position 1), Stand über
     `/info/begegnung/state?pos=n`;
   - `/info/begegnungen/<n>,<m>` — zwei Begegnungen nebeneinander (neue Seite `spieltag.html`): je Spalte Kopf
     mit Logos und Gesamtstand, alle Spiele, Namen als „V. Nachname“;
   - `/info/spieltag` — alle Begegnungen kompakt: je Begegnung eine Reihe mit Logos, Namen, Gesamtstand und den
     Spielen, die gerade auf einem Feld stehen.
   Stand der beiden neuen Seiten: `/info/spieltag/state` (`SpieltagAnzeige`, gerechnet von
   `relay_proto::spieltag_anzeige` an Host und Relay). Monitor-Ziele: `InfoBegegnungNr`, `InfoBegegnungen`,
   `InfoSpieltag`. **Relay vor Client**: ein Relay ohne diese Ziele lehnt den ganzen Zuweisungs-Upload ab.

## Alternativen

- **Je Begegnung ein Relay-Namespace und ein Prozess** (Stand vor dieser ADR). Verworfen: zweimal „Feld 1“,
  getrennte Tablets und Monitore, keine gemeinsame Übersicht.
- **Feldbindung nur in `feld_meldungen`, ohne Spielort.** Verworfen: Die automatische Vergabe schlüge dann Spiele
  auf fremde Felder vor, die bts-light anschließend ablehnt. Der Spielort nutzt die vorhandene Hallenbindung.
- **Ein eigener Frame je Begegnung** (`HostFrame::Begegnung` mit Position). Verworfen: Jede Änderung einer
  Begegnung bräuchte eine eigene Räumlogik am Relay; ein Frame mit allen ersetzt den Stand atomar.
- **Doppelansicht als Seite mit zwei `<iframe>` der Einzelansicht.** Verworfen: Die Einzelansicht ist für die volle
  Breite gebaut; Namen und Sätze passten in der halben Breite nicht.

## Konsequenzen

- bts-light ab v0.9.476 braucht ein badhub, das `?schema=2` versteht, nur für mehrere Begegnungen. Mit einem
  älteren badhub läuft alles wie bisher (Schema 1). Ein älteres bts-light bekommt von badhub bei mehreren
  Begegnungen 409 `zaehlwerk_zu_alt`.
- Wird eine Begegnung nach der Kopplung zu einem Spieltag mit neuer Kennung zusammengelegt, liefert badhub einen
  anderen Spieltag; bts-light meldet das und verlangt eine neue Kopplung.
- Monitore über die Cloud zeigen Begegnung n und die neuen Ansichten erst, wenn der Relay ausgerollt ist.
- Sichten und Anzeige bleiben eine Positivliste (nur Namen); `position` ist keine Personenangabe.
