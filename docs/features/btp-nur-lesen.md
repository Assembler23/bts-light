# BTP nur lesen (Spec)

Stand: 04.12.2026 · Status: **freigegeben 04.12.2026, umgesetzt in v0.9.482**

## Warum

Ein Turnier wird mit BTP geführt, die Ergebnisse trägt ein **fremdes
Livescoring-Programm** in BTP ein. Dieses Programm schreibt nicht nach badhub.
Der Veranstalter will trotzdem den badhub-Liveticker haben. bts-light soll
dafür nur **beobachten**: BTP regelmäßig lesen und den Stand an badhub
schicken. Es darf BTP und die TP-Datei nicht verändern und das andere Programm
nicht stören.

## Ziele

- Ein Schalter **„BTP nur lesen“** im Setup, im Abschnitt BTP. Standard: aus.
- Bei eingeschaltetem Schalter verlässt **kein einziger Schreibvorgang** bts-light
  in Richtung BTP. Das gilt auch für `LOGIN`, denn eine Anmeldung gibt es nur
  zum Schreiben.
- Liveticker-Push an badhub läuft wie gewohnt, im bisherigen 5-s-Takt
  (`POLL_INTERVAL`).
- Was nur liest, bleibt verfügbar: Monitore, Übersicht, TL-Web als Ansicht,
  Check-In-Push, Punktverlauf (soweit vorhanden) und der TP-Upload, falls
  eingeschaltet. Der Upload öffnet die TP-Datei schon heute nur lesend.

## Nicht-Ziele

- Kein eigener Takt für den Abruf und keine neue Einstellung dafür. 5 s reichen.
- Keine Umbauten an der TL-Web-Oberfläche, um Knöpfe auszublenden. Abgelehnt
  wird im Kern, mit klarer Meldung. Das Ausblenden kann später folgen.
- Keine Änderung am Ansage-Slave.

## Anti-Ziele (wäre ein Fehlschlag, auch wenn es „funktioniert“)

- bts-light schreibt doch etwas nach BTP, etwa eine gelbe Aufrufmarke, eine
  Feldvergabe, Schiedsrichter oder einen Nachschub aus einer alten Warteschlange.
- Fehlermeldungen in jedem Takt, weil eine Automatik ins Leere schreibt.
- Das Tablet zeigt „Ergebnis gesendet“, obwohl nichts angekommen ist.

## Erwogene Wege

| Weg | Inhalt | Urteil |
|---|---|---|
| **A – eigener Schalter** | Feld in `AppConfig`, die Sperre greift in den Schreib-Weichen von `quelle/mod.rs` | **gewählt**: eindeutig, sichtbar, Sperre an einer Stelle |
| B – Ansage-Slave erweitern | Slave + „Liveticker trotzdem senden“ | verworfen: mischt zwei Bedeutungen; Slave liest bei badhub vom Master |
| C – Betrieb ohne Oberfläche | wie der Punktspiel-Dienst | verworfen: zu schwer für „installieren, Haken, fertig“ |

## Entwurf

1. **Einstellung:** `AppConfig.btp_nur_lesen: bool` (serde-Default `false`).
   Gespeichertes Format → Eintrag in `release/datenformat.json` /
   `tests/datenformat_abdruck.rs`.
2. **Sperre an der Quelle:** Ein Helfer `quelle::btp_nur_lesen(config)`
   (wahr nur bei Quelle BTP mit gesetztem Schalter).
   - `schreiben_moeglich` → `false`. Damit schweigen Auto-Feldvergabe und
     Schiedsrichter-Abgleich ohne Warnung im Takt, wie bei badhub ohne Lease.
   - `nachschub_moeglich` → `false`: kein Ergebnis-Nachschub.
   - Jede Schreib-Weiche (`write_result_to_btp`, `write_result_settled`,
     `write_courts_to_btp`, `write_officials_to_btp`, `write_highlight_to_btp`)
     liefert bei Nur-Lesen sofort einen Fehler mit dem Text
     *„BTP ist auf ‚nur lesen‘ gestellt – Eingaben im führenden Programm.“*,
     **bevor** ein Socket geöffnet wird. Das ist der eigentliche Riegel. Die
     Punkte oben verhindern nur Lärm.
   - Zeilenfarbe/Aufrufmarke: `reconcile_highlights` läuft gar nicht erst,
     solange `schreiben_moeglich` falsch ist. Sonst würde der Diff jeden Takt
     neu versucht.
3. **Tablet und TL-Web:** Ein Ergebnis, eine Feldzuweisung oder eine Farbe
   scheitert über die Weiche mit der Meldung oben. Das Tablet zeigt sie wie
   heute jede BTP-Ablehnung. Es landet nichts in der Nachschub-Warteschlange.
4. **Oberfläche Desktop:** Schalter im `SetupWizard` (BTP-Abschnitt) mit
   Erklärsatz. Im Dashboard steht neben dem Verbindungsstatus eine Marke
   „nur lesen“, damit niemand sich über fehlende Feldvergabe wundert.
5. **Wirksam:** beim nächsten Stoppen/Starten, wie alle Einstellungen.

## Tests (TDD)

- Pro Schreib-Weiche: Bei Nur-Lesen kommt der Fehler, und ein
  Test-TCP-Listener sieht **keine** Verbindung.
- `schreiben_moeglich`/`nachschub_moeglich` sind bei Nur-Lesen falsch, bei BTP
  ohne Schalter unverändert wahr.
- Sync-Lauf mit Nur-Lesen und gerufenem Spiel: kein Highlight-Write.
- Config-Roundtrip: altes `config.json` ohne Feld → `false`.

## Dokumentation

`docs/einstellungen.md` (Schalter, mit `pruef`-Anker), `docs/btp_protocol.md`
(Schreibwege, Sperre), `docs/oberflaechen.md` (Marke), `docs/roadmap.md`,
`docs/changelog.md`.

## Dem Bauenden überlassen

Genauer Wortlaut von Marke und Erklärsatz; ob die Marke im Dashboard oder in
der Statuszeile sitzt.
