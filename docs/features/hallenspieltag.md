# Hallenspieltag: mehrere Punktspiele in einer Halle — Spezifikation

> Status: **umgesetzt mit v0.9.476 (28.11.2026)**. Auftrag von Tilo vom 28.11.2026: mehrere Punktspiele eines
> Vereins in einer Halle mit Live-Scoring, bts-light und badhub, mit mehreren Monitoransichten — je Punktspiel und
> zwei Punktspiele auf einem Monitor. Entscheidung: [ADR 0110](../adr/0110-hallenspieltag-mehrere-begegnungen-ein-zaehlwerk.md);
> in badhub ADR-0102 und `docs/features/live_scoring.md` (Vertrag, Schema 2).

## Zielbild

Ein Verein trägt am selben Tag mehrere Heimspiele in einer Halle aus. In Mein Badhub legt er sie zu einem
**Hallenspieltag** zusammen (höchstens 4 Begegnungen, 8 Felder) und teilt jeder Begegnung feste Felder zu, z. B.
1. Mannschaft Felder 1–2, 3. Mannschaft Felder 3–4. **Ein** bts-light (am PC oder ohne Oberfläche auf dem Server)
zählt den ganzen Spieltag: dieselben Tablets, ein Relay-Namespace, eine Turnierleitung.

## Verhalten

| Bereich | Verhalten |
|---|---|
| Kopplung | ein Code je Spieltag; die Kopplung heißt wie der Spieltag, die Bestätigung nennt „2 Begegnungen, 16 Spiele auf 4 Feldern“ |
| Spiele | Match-ID `mid` (101 … für Begegnung 1, 201 … für Begegnung 2); Bezeichnung „Heim 3 1.HD“ (Kurzname der Heimmannschaft vor der Disziplin), Runde = „Heim – Gast“ |
| Felder | Hallenfelder 1 bis 8; jede Begegnung ist ein Spielort mit ihren Feldern. Monitore zeigen „TV Heim 3 – BC Gast 2 · Feld 3“, Übersicht und Geräteliste gruppieren nach Begegnung |
| Feldvergabe | automatisch nur auf Felder der eigenen Begegnung (Hallenbindung). Ein Aufruf von Hand auf ein fremdes Feld geht nicht an badhub; die Turnierleitung liest „1.HE (…) gehört auf die Felder 1–2, nicht auf Feld 3.“ |
| Gespielte Begegnung | führt nuLiga eine Begegnung schon als gespielt (`steuerbar: false`), gehen für sie keine Meldungen mehr hinaus; die anderen laufen weiter |
| Liveticker | unter der Kennung des Spieltags, Spiele als `btp_<mid>` |
| Eine Begegnung | alles wie bisher: keine Spielorte, Bezeichnung nur die Disziplin, Frame ohne `sichten` |

## Monitoransichten

| Ansicht | Adresse (LAN; Cloud: `/bts-relay/<Kennung>` davor) | Inhalt |
|---|---|---|
| Begegnung n | `/info/begegnung/<n>` (`/info/begegnung` = 1) | die Ansicht aus ADR 0109 für Begegnung n |
| Zwei nebeneinander | `/info/begegnungen/<n>,<m>` | zwei Spalten: Kopf mit Logos/Initialen, Mannschaften, Gesamtstand, Sätze und Punkte; darunter bis zu zehn Spiele mit Disziplin, Feld bzw. Zustand, verkürzten Namen („V. Nachname“, ein fehlender Platz „offen“) und Sätzen |
| Alle kompakt | `/info/spieltag` | je Begegnung eine Reihe: Logos, Mannschaften, Staffel, Gesamtstand und bis zu vier Spiele auf dem Feld (Feldnummer, Disziplin, Sätze) |

Gesamtstand, „Ergebnis wird übermittelt“ und Endstand wie in ADR 0109. Am PC: Dashboard → Court-Monitore, Gruppe
**Hallenspieltag** in der Ziel-Auswahl (erst ab zwei Begegnungen); die festen Adressen stehen im selben Reiter.
Ohne PC: Links und QR-Codes in Mein Badhub beim Spieltag.

**Erfolgskriterien:** 2 × 8 Spiele mit Doppelnamen auf 1080p quer ohne Überlauf (Vorschau mit headless Chrome am
28.11.2026 angesehen); ein Punkt am Tablet steht nach höchstens gut einer Sekunde (Sekundentakt mit Marke wie
`/info/begegnung`).

## Nicht-Ziele

Begegnungen verschiedener Vereine; ein gemeinsamer Feldpool; mehr als vier Begegnungen; Hochformat; die neuen
Ansichten bei Turnieren.

## Umsetzung

| Teil | Wo |
|---|---|
| Paket Schema 2, Lesen von Schema 1 | `quelle/punktspiel.rs` `Paket`, `PaketV1::zu_paket`, `paket_lesen`, `Paket::pruefen` |
| Abbildung mit Spielorten, Kurznamen | `abbilden`, `kurznamen` |
| Feldbindung der Meldungen | `feld_meldungen`, `feld_fehler`, `feld_vergabe` |
| Meldung `mid`/`nr` | `Meldung` (eigene `Serialize`) |
| Sichten, Anzeige | `sichten_aus`, `begegnung_sichten`, `spieltag_anzeige`; `relay-proto` `sichten_deckeln`, `sicht_an`, `spieltag_anzeige`, `SpieltagAnzeige`, `BegegnungSicht.position` |
| Frame | `HostFrame::Begegnung.sichten`, `relay_client::begegnung_frame` |
| Routen | `tablet/server.rs` und `relay/` (`/info/begegnung/{nr}`, `/info/begegnungen/{paar}`, `/info/spieltag`, `/info/spieltag/state`, `?pos=`) |
| Ziele | `MonitorTarget::InfoBegegnungNr`, `InfoBegegnungen`, `InfoSpieltag`; Weiterleitung im Relay |
| Seite | `assets/spieltag.html`, Logik `src/io/spieltagAnsicht.mjs` (Inline-Kopie, `scripts/test-spieltag-ansicht.mjs`) |
| Panel | `pages/CourtMonitorPanel.tsx` (Gruppe „Hallenspieltag“, `spieltagPfade`), Command `punktspiel_begegnungen` |

## Tests

`quelle/punktspiel/tests.rs` (Schema 2 lesen und ablehnen, Abbildung mit Spielorten, Kurznamen, Feldbindung,
Punktestand über `mid`, Sichten, Weg gegen die Attrappe mit Schema 2), `relay-proto` (Spieltag-Anzeige, Deckel,
Ziele), `relay` (Frame mit Sichten, alter Host, `?pos=`, Spieltag-Stand, Seitenadressen, Ziele), `tablet/server.rs`
(LAN-Routen), `relay_client.rs` (Frame), `scripts/test-spieltag-ansicht.mjs`.

## Offen

- Hallentest mit zwei Begegnungen und echten Tablets.
- Ansage: nennt die Begegnung über die Spielbezeichnung („Herrendoppel Heim 3 1.HD“); eine eigene Formulierung
  („Begegnung TV Heim 3 gegen BC Gast 2“) gibt es nicht.
