# Einstellungen entschlacken: Reiter, Vorlagen, Einrichtungsassistent — Spezifikation

> Status: **abgestimmt 2026-12-13** (via /idee: Brief → Grill → How-To → Review).
> Quelle: Rückmeldung von Nutzern („die Menge an Einstellungen überfordert schnell“).
> Betroffene Crates: `src-tauri` (Config-Schreibpfad, Sync-Takt, Vorlagen) · `src` (Seiten, Reiter, Assistent).
> Kein Relay, kein `relay-proto`, keine Asset-Seiten.
> ADR: [0111 – Einstellungen in Reitern: Teil-Schreiben, Betriebsteil im Takt, Vorlagen im Kern](../adr/0111-einstellungen-in-reitern-teil-schreiben-und-vorlagen.md).

## Kontext / Problem

Alle Einstellungen stehen heute auf **einer** Seite (`src/pages/SetupWizard.tsx`, 3 641 Zeilen,
sechs Gruppen, 23 Abschnitte). Turnierleiter ohne technischen Hintergrund sind davon an zwei
Stellen gleichermaßen überfordert:

- **beim ersten Einrichten** — sie wissen nicht, was sie ausfüllen müssen und was sie ignorieren dürfen;
- **beim Wiederfinden im Betrieb** — eine Einstellung zu einer Funktion (Ansage, Schiedsrichter,
  Monitore …) steht weit weg von der Seite, auf der man die Funktion bedient.

Die Seitenleiste hat bereits Reiter je Funktion (Tablets, Turnierleitung, Check-In, Schiedsrichter,
Ansagen, Monitore, Siegerehrung). Fünf davon sind ausgegraut, bis die Funktion **in den
Einstellungen** eingeschaltet ist — der Klick springt dorthin.

Zusätzlich gilt heute: Jedes Speichern startet die Übertragung neu (`SetupWizard.tsx:1306–1313`),
denn die Sync-Schleife arbeitet mit einer **Kopie** der Config vom Start (`commands.rs:3999`). Ein
Neustart setzt die Merker der SyncEngine zurück — die Ursache zweier Feldtest-Bugs (22.08.2026).

## Zielbild & Erfolgskriterien

Drei Bausteine, in dieser Reihenfolge:

1. **Einstellungen wohnen beim Reiter ihrer Funktion.** Unter „Einstellungen“ bleibt nur, was das
   ganze Programm betrifft. Reiter sind nie mehr ausgegraut; ist eine Funktion aus, zeigt ihr Reiter
   eine kurze Erklärung und „Einschalten“. Ein Suchfeld findet jede Einstellung reiterübergreifend.
2. **Vier Vorlagen** schalten auf einen Schlag die passenden Funktionen ein und aus — mit Vorschau.
3. **Ein Einrichtungsassistent** führt beim ersten Start in höchstens fünf Schritten zum laufenden
   Turnier und ist danach jederzeit wieder aufrufbar.

Erfolgskriterien (alle prüfbar):

- **E1** Unter „Einstellungen“ stehen höchstens **8** Abschnitte (Zielzuordnung unten).
- **E2** Ersteinrichtung mit der Vorlage „Zähl-Tablets“ und Quelle BTP braucht **≤ 5** Assistenten-Schritte.
- **E3** Jede der heutigen 23 Abschnittsüberschriften liefert über die Suche einen Treffer
  (Drift-Test, eingefrorene Liste).
- **E4** Ein Schalter in einem Funktions-Reiter wirkt, ohne dass die Übertragung neu startet; der
  Reiter sagt bei jedem Feld, ob es sofort oder erst nach einem Neustart der Übertragung wirkt.
- **E5** Nach dem Update auf diese Version ist **keine** Config-Datei verändert und **keine**
  Funktion umgeschaltet (Datenformat-Abdruck `release/datenformat.json` bleibt unverändert).

## Nicht-Ziele

- Keine neuen Config-Felder, keine Datenformat-Änderung, kein dauerhaftes „Profil“ einer Vorlage.
- Vorlagen setzen **keine** Detailwerte (Minuten, Stimmen, Drucker, Texte), **keine** Zugänge,
  Passwörter, BTP-Adressen und **nie** die Turnierquelle.
- Kein inhaltlicher Umbau von `AnnounceSettings`, der Monitor-Zuweisung in `CourtMonitorPanel`
  und der TL-Geräte-/Profilverwaltung in `TlWebPanel` — sie bekommen nur Abschnitte dazu.
- Keine Änderung an `src-tauri/assets/*` (Tablet-, Monitor-, TL-Web-Seiten), am Relay, an
  `relay-proto`, am Kopflos-Betrieb (außer dass dessen Sync-Takt die Betriebsteil-Übernahme
  gleich mitbekommt, siehe ADR 0111).
- Die Ansage-Seiten (`AnnouncePage`, `AnnounceSettings`, `AnsageSeitenPanel`) und das Dashboard
  schreiben vorerst weiter die ganze Config (`saveConfig`) — Umstellung ist ein Roadmap-Folgepunkt.
- Kein „Nur Liveticker“-Vorlage (erreichbar über „Ohne Vorlage“).

## Zuordnung der Abschnitte

| Heutiger Abschnitt (`SetupWizard.tsx`) | Neuer Ort |
|---|---|
| Ansage-Slave-Modus + Telefon-Code (:1376) | **Einstellungen** › „Rolle dieses PCs“ |
| Liveticker-Ziel: Verband, Turnier-GUID, Testsystem (:1520) + Badhub-Zugang (:2256) | **Einstellungen** › Liveticker-Ziel |
| Turnierlogo (:1654) | **Einstellungen** (wirkt auch auf Liveticker und Check-In-Branding); im Reiter Monitore ein Verweis |
| Turnierquelle (:1725) | **Einstellungen** |
| BTP-Verbindung (:1951) | **Einstellungen** |
| TP-Datei (:2019) | **Einstellungen** |
| Tablet-Verbindung LAN/Cloud (:2296) | **Einstellungen** |
| Diagnose (:3592) | **Einstellungen** |
| Tablet-Einstellungs-PIN (:2333) | **Tablets** › Einstellungen |
| Zähltafelbediener (:2978) | **Tablets** › Einstellungen |
| Vereine anzeigen (:3451) | **Tablets** › Einstellungen (wirkt nur auf das Tablet, siehe unten) |
| Ballzähler (:3486) | **Tablets** › Einstellungen |
| Behandlungspause (:3510) | **Tablets** › Einstellungen |
| Automatische Feldvergabe (:2351) | **Spielbetrieb** (neuer Reiter) |
| Disziplinen je Halle (:2423) | **Spielbetrieb** |
| Startzeit-Prognose (:2539) | **Spielbetrieb** |
| Aufruf-Timer (:2601) | **Spielbetrieb** (wirkt auch ohne Ansage in Spielübersicht und TL-Web) |
| Meetingpoint (:2666) | **Spielbetrieb**, mit Querverweisen zu Schiedsrichter und Ansagen |
| Ansagen (:2575) | **Ansagen** (Einschalt-Seite) |
| Schiedsrichter (:2882) | **Schiedsrichter** (Einschalt-Seite) |
| Schiedsrichterzettel (:2997) | **Schiedsrichter**, **immer sichtbar** — auch bei ausgeschaltetem SR (Handdruck braucht keinen SR) |
| Court-Monitor inkl. Werbung, „Vor/Unter dem Namen“ (:3118) | **Monitore** (Einschalt-Seite, gemeinsam mit Siegerehrung) |
| Hallen-Check-In (:3545) | **Check-In** (Einschalt-Seite) |

Unter Einstellungen bleiben damit 8 Abschnitte (E1). Dazu kommen im Kopf: Suchfeld,
„Assistent starten“, „Vorlage anwenden …“ und — befristet — die Wegweiser.

**Vereine je Oberfläche.** Jeder Reiter steuert die Vereinsanzeige seiner eigenen Oberfläche —
ohne neues Config-Feld, weil es die Schalter schon getrennt gibt:
- **Tablets:** `display.show_club_names`/`show_club_logos` (heute „Vereine anzeigen“; die
  Beschriftung „gilt für Turnierleitungssicht und Tablet“ ist veraltet und wird auf „Tablet-Spielzettel“
  berichtigt).
- **Turnierleitung:** je TL-Profil (`TlDisplaySettings.show_club_names/logos`, Häkchen im Profil-Editor);
  im Reiter Turnierleitung ein Hinweis, dass die Vereinsanzeige je Profil eingestellt wird.
- **Monitore:** „Vor dem Namen“/„Unter dem Namen“ (`court_monitor.name_davor`/`name_darunter`).

## Speichern und Wirkung

- Jeder Funktions-Reiter schreibt **nur seinen eigenen Teil** der Config über einen Kern-Command
  (ADR 0111) und startet die Übertragung **nicht** neu.
- **Schalter** (an/aus) speichern sofort. **Zahl- und Textfelder** speichert ein Knopf je Abschnitt.
- Wer einen Reiter mit ungespeicherten Eingaben verlässt (Seitenleiste, Wegweiser, Suchtreffer,
  Dashboard-Sprung), bekommt eine Rückfrage **in der Seite**: „Ungespeicherte Änderungen verwerfen?“
  (kein Browser-Dialog).
- Damit Schalter ohne Neustart wirken, übernimmt der Sync-Takt in jedem Durchlauf den
  **Betriebsteil** aus der geteilten Config (wie heute schon das Turnierlogo): `auto_assign`,
  `print`, `scorekeeper`, `prediction`, `checkin` (ohne die GUID), `discipline_hall_rules`,
  `call_timer`, `tl_web.enabled`.
- **Ausnahmen „wirkt nach Neustart der Übertragung“:** Meetingpoint (Merker der Vorab-Rotation),
  und alle Felder unter Einstellungen (Verbindung, Quelle, Liveticker, Diagnose). Diese Felder zeigen
  den Hinweis „wirkt nach Neustart der Übertragung“. Weil Tablet und TL-Web den Meetingpoint sofort
  lesen, die Feldvergabe aber erst nach dem Neustart, speichert der Meetingpoint-Abschnitt (Schalter
  und Werte) **mit** Neustart der Übertragung — sonst liefen beide auseinander.
- **Cloud-Tablets:** Vereine, Ballzähler, Behandlungs-Richtzeit und Tablet-PIN erreichen ein
  Cloud-Tablet erst mit der nächsten Spielzuweisung am Feld; der Reiter sagt das bei diesen Feldern.
- Der Knopf unter **Einstellungen** bleibt **„Speichern & neu starten“** wie heute, schreibt aber nur
  noch die globalen Felder.

## Vorlagen

Eine Vorlage setzt **genau diese zehn Funktionsschalter** — nichts sonst:

| Funktion | Config | Zähl-Tablets | Zähl-Tablets und Ansage | Großes Turnier | Punktspiel |
|---|---|---|---|---|---|
| Turnierleitung (TL-Web) | `tl_web.enabled` | an | an | an | aus |
| Ansagen | `announce.enabled` | aus | an | an | aus |
| Aufruf-Timer | `call_timer.enabled` | aus | an | an | aus |
| Monitore + Siegerehrung | `court_monitor.enabled` | aus | aus | an | an |
| Schiedsrichter | `officials.enabled` | aus | aus | an | aus |
| Meetingpoint | `meetingpoint.enabled` | aus | aus | an | aus |
| Automatische Feldvergabe | `auto_assign.enabled` | aus | aus | an | aus |
| Zettel-Autodruck | `print.auto_enabled` | aus | aus | an¹ | aus |
| Check-In | `checkin.enabled` | aus | aus | aus | aus |
| Zähltafelbediener | `scorekeeper.enabled` | aus | aus | aus | aus |

¹ nur mit Pflichtangabe, siehe unten.

**Wählbarkeit (Quelle × Vorlage):** Die drei Turnier-Vorlagen sind nur bei Quelle **BTP** oder
**badhub-Turnier** wählbar, „Punktspiel“ nur bei Quelle **Punktspiel**. An einem **Ansage-PC**
(`slave_mode`) gibt es keine Vorlagen. Der Kern lehnt eine unpassende Vorlage ab.

**Vorschau.** Vor dem Anwenden zeigt ein Dialog jede Zeile mit alt → neu. Jedes **„aus“** steht
**rot**. Läuft die Übertragung, steht darüber eine Warnung („Das Turnier läuft — ausgeschaltete
Funktionen stoppen sofort.“). Zeilen, die erst nach einem Neustart der Übertragung wirken
(Meetingpoint), sind so gekennzeichnet. Danach ist die Vorlage vergessen; alles bleibt frei änderbar.

**Pflichtangaben:**
- **Zettel-Autodruck** bleibt aus, wenn **kein Drucker ausdrücklich gewählt** ist (leerer
  Druckername zählt hier als „nicht gewählt“). Die Vorschau sagt warum und springt zu
  Schiedsrichter › Zettel › Drucker.
- **Check-In** würde ohne wirksame Turnier-GUID nie einschalten (in keiner Vorlage an; der
  Einschalter im Reiter verweigert ohne GUID und springt zu Einstellungen › Liveticker-Ziel).
- **Hinweise, die nichts blockieren:** Meetingpoint mit „Schiedsrichter erforderlich“, aber
  Schiedsrichter aus; Meetingpoint-Aufruf-Ansage, aber Ansagen aus; „Automatische Feldvergabe
  aus“, während die Turnierleitung sie pausiert hat (das Ausschalten hebt die Pause auf).

## Einrichtungsassistent

**Wann:** Von selbst, solange **kein badhub-Passwort** gesetzt ist (Gate in `App.tsx` wie heute).
Ist das Passwort da und fehlt nur die Turnier-GUID (neues Turnier), öffnet sich **direkt der
Liveticker-Schritt** mit dem GUID-Feld, nicht der ganze Assistent. Danach jederzeit per Knopf
„Assistent starten“ unter Einstellungen; vorhandene Werte sind vorausgefüllt, als Art ist
„Ohne Vorlage“ vorausgewählt.

**Schritte (Haupt-PC):**
1. **Was für ein Turnier?** — Karten: die passenden Vorlagen, „Ohne Vorlage“, „Zusätzlicher Ansage-PC“.
2. **Turnierquelle** — bei „Punktspiel“ fest Punktspiel, direkt mit Kopplung; bei den
   Turnier-Vorlagen BTP oder badhub-Turnier (mit BTP-Verbindungstest bzw. Kopplung).
3. **Liveticker** — Verband, Turnier-GUID (bei badhub-Turnier/Punktspiel aus der Kopplung).
4. **Tablets** — LAN und/oder Cloud (Vorschlag: BTP → LAN, badhub → Cloud; ein bestehendes
   „LAN + Cloud“ bleibt erhalten).
5. **Zusammenfassung** — Vorlagen-Vorschau (wie oben), welche Reiter jetzt aktiv sind; läuft die
   Übertragung, Warnung vor dem Neustart. „Fertig“ speichert in einem Zug und startet die Übertragung
   neu (wie heute).

**Ansage-PC:** Master-Code bzw. Telefon-Code einlösen → Ansagen ein → fertig. Keine Vorlagen,
Verbindungsart bleibt unverändert.

## Suche und Wegweiser

- **Suchfeld** (dauerhaft) im Kopf von Einstellungen. Es durchsucht
  Abschnittsüberschriften und Feldbeschriftungen aller Reiter (Groß/klein, Umlaute und ß egal),
  Treffer auf die Überschrift zuerst. Ein Treffer öffnet den Reiter, rollt zum Abschnitt und hebt ihn
  etwa zwei Sekunden hervor.
- **Wegweiser** (befristet): Unter Einstellungen steht je umgezogenem Abschnitt eine Zeile
  „Ansagen → jetzt im Reiter Ansagen“ mit Sprungknopf. Sie werden nach einer Übergangszeit entfernt
  (Roadmap-Eintrag).

## Betroffene Komponenten / Architekturregeln / Daten

- **Komponenten:** `src/pages/SetupWizard.tsx` (schrumpft auf die globalen Abschnitte), neu
  `src/pages/einstellungen/*` (herausgelöste Abschnitte und Bausteine), neu `src/pages/SpielbetriebPage.tsx`,
  `TabletPanel`, `OfficialsPanel`, `CheckinPanel`, `AnnouncePage`, `CourtMonitorPanel`, `WinnersPage`,
  `TlWebPanel` (Hinweis Vereine), `SideNav`, `App.tsx`, `Dashboard.tsx`, neu
  `components/Einschaltseite.tsx`, `components/VorlagenDialog.tsx`, `pages/Einrichtungsassistent.tsx`;
  `src/api.ts`; Rust neu `src-tauri/src/config_teile.rs`, `src-tauri/src/vorlagen.rs`, Änderungen in
  `commands.rs` (`save_config`-Nebenwirkungen herausziehen, neue Commands, Takt), `config.rs`
  (`betrieb_uebernehmen`), `lib.rs`.
- **R1:** Alle Schreibwege über Tauri-Commands (`config_teile_setzen`, `vorlage_vorschau`,
  `vorlage_anwenden`). **R2–R6:** nicht berührt (keine BTP-, Relay-, Ergebnis- oder Namespace-Pfade).
  **R3:** Die Verbindungsart bleibt globale Einstellung mit Neustart; der Assistent reduziert
  „LAN + Cloud“ nie auf eins.
- **Konfiguration:** **keine neuen Felder**, kein neues Speicherformat, keine Migration (E5).
  Tauri-`identifier` und Updater-Pfad unberührt.
- **Datenschutz:** keine neuen Daten. Vereinsanzeige bleibt je Oberfläche standardmäßig wie heute.
- **Abhängigkeiten:** keine neue Cargo-/npm-Dependency; kein badhub-, Relay- oder BTP-Bezug.

## Akzeptanzkriterien

Reiter und Speichern
- [ ] Jeder Abschnitt aus der Zuordnungstabelle steht im genannten Reiter; unter Einstellungen
      stehen genau die 8 globalen Abschnitte (E1).
- [ ] Kein Eintrag der Seitenleiste ist mehr ausgegraut. Ist Ansagen/Schiedsrichter/Monitore/Check-In
      aus, zeigt der Reiter Erklärung + „Einschalten“; nach dem Klick erscheinen Bedienung und Einstellungen.
- [ ] Monitore und Siegerehrung schalten über denselben Einschalter.
- [ ] Check-In-Reiter ohne wirksame Turnier-GUID: „Einschalten“ ist gesperrt, die Seite nennt den Grund
      und springt zu Einstellungen › Liveticker-Ziel; der Kern lehnt das Einschalten ohne GUID ab.
- [ ] Der Abschnitt Schiedsrichterzettel ist im Reiter Schiedsrichter auch bei ausgeschaltetem SR
      sichtbar und bedienbar (Drucker, Druckprobe).
- [ ] Schalter in einem Funktions-Reiter speichern sofort, ohne die Übertragung neu zu starten
      (Status bleibt „läuft“, keine Neustart-Zeile im Log).
- [ ] „Automatische Feldvergabe“ im Reiter Spielbetrieb ausgeschaltet: Die Automatik legt ab dem
      nächsten Sync-Durchlauf kein Spiel mehr auf, ohne Neustart; eine Pause der Turnierleitung ist aufgehoben.
- [ ] Felder mit „wirkt nach Neustart der Übertragung“ (Meetingpoint, alle globalen) zeigen den Hinweis.
- [ ] Speichern in einem Reiter verändert keinen Config-Teil eines anderen Reiters (auch wenn dieser
      zwischendurch anderswo geändert wurde) und keine vom Kern verwalteten Felder (Kopplung,
      TL-Geräte/Profile, Hallen-Layouts/-Farben, gesperrte Felder, TP-Stand, Ausgabegerät).
- [ ] Verlassen eines Reiters mit ungespeicherten Zahl-/Textfeldern → Rückfrage in der Seite;
      „Verwerfen“ wechselt, „Zurück“ bleibt. Ohne Ungespeichertes keine Rückfrage.
- [ ] Ändert sich ein Config-Teil von außen (TL-Web, anderer Reiter) und das Formular ist unverändert,
      zeigt das Formular den neuen Wert.
- [ ] Der Knopf unter Einstellungen speichert die globalen Felder und startet die Übertragung neu (wie heute).

Suche und Wegweiser
- [ ] Jede der 23 heutigen Überschriften findet über die Suche ihren Abschnitt (E3); „uberschrift“ ohne
      Umlaut findet „Überschrift“.
- [ ] Ein Suchtreffer in einem anderen Reiter öffnet diesen, rollt hin und hebt den Abschnitt hervor.
- [ ] Unter Einstellungen steht je umgezogenem Abschnitt ein Wegweiser mit funktionierendem Sprung.

Vorlagen
- [ ] Jede Vorlage setzt genau die Werte der Tabelle; kein anderes Config-Feld ändert sich
      (Vergleich der serialisierten Config vorher/nachher).
- [ ] Die Vorschau zeigt jede Änderung alt → neu, „aus“ rot; bei laufender Übertragung die Warnung.
- [ ] „Großes Turnier“ ohne gewählten Drucker: Autodruck bleibt aus, Vorschau nennt den Grund mit Sprung.
- [ ] Punktspiel-Vorlage bei Quelle BTP/badhub und Turnier-Vorlagen bei Quelle Punktspiel sind nicht
      wählbar und werden vom Kern abgelehnt; am Ansage-PC gibt es keine Vorlagen (Kern lehnt ab).
- [ ] Zweimal dieselbe Vorlage anwenden → die Vorschau beim zweiten Mal zeigt keine Änderung.
- [ ] Vorschau und tatsächliche Anwendung stimmen überein.

Assistent
- [ ] Frische Installation (kein Passwort) → Assistent erscheint; „Zähl-Tablets“ + BTP ist in 5 Schritten fertig (E2).
- [ ] Bestehende Installation mit Passwort und GUID → nach dem Update erscheint der Assistent **nicht**.
- [ ] Passwort da, GUID fehlt → es öffnet sich direkt der Liveticker-Schritt mit GUID-Feld.
- [ ] „Punktspiel“ führt in Schritt 2 direkt zur Kopplung; die Quelle ist fest.
- [ ] „Zusätzlicher Ansage-PC“ → Master-/Telefon-Code, Ansagen ein, fertig; keine Vorlagen-Schritte.
- [ ] Erneuter Aufruf per Knopf: Werte vorausgefüllt, „Ohne Vorlage“ vorausgewählt; bei laufender
      Übertragung warnt die Zusammenfassung vor dem Neustart.
- [ ] Eine vorhandene Einstellung „LAN + Cloud“ bleibt nach dem Assistenten erhalten.

Abwärtskompatibilität
- [ ] Nach dem Update ist `config.json` unverändert und `tests/datenformat_abdruck.rs` grün ohne neuen Abdruck (E5).

## Tests

- **Rust (`cargo test`):**
  - `config_teile.rs`: je `ConfigTeil` ändert sich nur der eigene Teil; Monitor lässt
    `push_fallback_slow`/`combo_vertical`/`layout` stehen; `Global` hält den TP-Stand-Schutz, die
    GUID-Spiegelung und schreibt nie `badhub_turnier`/`punktspiel`; `Schalter{CheckIn}` ohne GUID → Err;
    `Schalter{Feldvergabe, aus}` hebt die Pause auf; mischen statt ersetzen (fehlende Felder fallen nicht
    auf den Rust-Standard).
  - `config.rs` `betrieb_uebernehmen`: übernimmt genau die Betriebsliste, nie Verbindungsfelder,
    Meetingpoint oder `hall_prefill`.
  - `nach_config_aenderung`: `save_config` verhält sich wie vorher (Regression: SR-Schalter sofort,
    Pause-Aufhebung, Testsystem-Umschaltung, TP-Takt, Logo-Push).
  - `vorlagen.rs`: Sollwerte je Vorlage; Diff berührt nur die zehn Pfade; Autodruck ohne Drucker aus mit
    Grund; Quelle-Matrix und Slave → Err; Vorschau == Anwendung; idempotent; Hinweise (MP ohne SR,
    MP-Ansage ohne Ansagen, Pause).
- **Frontend (`scripts/test-*.mjs`, reine Module unter `src/io/`):**
  - `test-einstellungs-index.mjs`: Drift (jeder Index-Eintrag steht als id + Überschrift in seiner
    Reiter-Datei; jeder `SectionHeader` hat einen Eintrag), eingefrorene 23 Überschriften → Treffer,
    Normalisierung.
  - `test-assistent-schritte.mjs`: Schrittfolgen je Rolle/Vorlage/Quelle, Start bei fehlender GUID, ≤ 5 Schritte.
  - `test-einstellung-teile.mjs`: aus `buildConfig` gelöste Normalisierer (Richtzeit, Aufruf-Timer, PIN …).
- `npm run build` fehlerfrei; `scripts/test-handbuch-fakten.mjs` grün.
- **Manuell:** frische Installation durchklicken (alle vier Vorlagen, Ansage-PC); bestehende Config
  einspielen und prüfen, dass nichts umschaltet; laufendes Testturnier: Feldvergabe im Reiter aus/an ohne Neustart.

## Risiken & Rollback

- **Vorlage mitten im Turnier** schaltet Ansage, SR oder Automatik aus → rote Zeilen und Warnung bei
  laufender Übertragung; die Vorlage wird nie ohne Vorschau angewendet.
- **Betriebsteil-Übernahme im Takt** ist ein neuer Pfad in der Sync-Schleife (Desktop und kopflos).
  Er greift nur, wenn sich ein Feld der Liste ändert; Meetingpoint ist bewusst ausgenommen.
- **Umsteiger** suchen Einstellungen an der alten Stelle → Suche und Wegweiser.
- **Zwei Schreibweisen nebeneinander** (Teil-Schreiben vs. `saveConfig` der Ansage-Seiten): Die
  Schutzliste `keep_host_managed_fields` bleibt bestehen; das Risiko ist nicht größer als heute.
- **Rollback:** Jede Stufe ist ein eigener PR und per Revert zurücknehmbar; das Config-Format ist
  unverändert, eine ältere Version liest die Config wie vorher.

## Offene Fragen / Annahmen

- **A1** Das Feld `show_club_names/logos` im TL-Zustand (`tl.rs` `TlState`) wird von `tl.html` nicht
  gelesen (die Seite nimmt das Profil). In PR 1b prüfen und, falls ungenutzt, den Hinweis im Reiter
  Turnierleitung entsprechend formulieren; am Zustand selbst ändert dieses Feature nichts.
- **A2** Wann die Wegweiser entfallen, ist nicht festgelegt; das Entfernen steht als eigener
  Roadmap-Eintrag und wird dort entschieden.

## Betroffene Doku-Dateien

- `docs/einstellungen.md` — neu gegliedert nach Reitern (Einstellungen, Spielbetrieb, Tablets,
  Ansagen, Schiedsrichter, Monitore, Check-In), Abschnitt Vorlagen; `pruef`-Anker umziehen.
- `docs/erste-schritte.md` — Ersteinrichtung mit dem Assistenten.
- `docs/oberflaechen.md` — neuer Reiter Spielbetrieb, Einschalt-Seiten statt „Ausgegraut, wenn“, Suche.
- `pruef`-Anker in `docs/tp-datei-upload.md`, `docs/meetingpoint.md`, `docs/court-monitor.md`,
  `docs/schiedsrichterzettel.md` (Pfad auf die neuen Dateien).
- `CLAUDE.md` — Tabelle „Was du anfasst → Kapitel“: `src/pages/einstellungen/*` neben `SetupWizard.tsx`.
- `scripts/check-handbuch-aktuell.mjs` — Muster für den neuen Ordner (sonst fälschlich als „Bildschirm“).
- `docs/roadmap.md`, `docs/changelog.md` je Version.

## Umsetzungs-Hinweise

Fünf PRs, je mit Versions-Bump (`src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json`),
Changelog und `code-reviewer`. Kein `security-reviewer` nötig (kein neuer Fremd-Input, keine
Datei-/URL-Wege); Ausnahme: Der Command `config_teile_setzen` nimmt strukturierte Eingaben aus dem
WebView — serde-typisiert, keine freien JSON-Teile.

1. **PR 1a — Herauslösen und Schreibpfad (für Nutzer unsichtbar).** Abschnitte und Bausteine
   (`SectionHeader`, `ChoiceCard`, `ToggleCard`, `Field`, `Gruppe`, `LivetickerZiel`, `Turnierquelle`,
   `BtpVerbindung`, `TabletVerbindung`, `AnsageRolle`) nach `src/pages/einstellungen/`; Normalisierer aus
   `buildConfig` nach `src/io/einstellungTeile.mjs`; `config_teile.rs` + Command `config_teile_setzen`;
   Nebenwirkungen aus `save_config` in `nach_config_aenderung(state, &alt, &neu)`; `betrieb_uebernehmen`
   im Sync-Takt (`start_sync_kern`, neben dem Logo-Nachzug, Desktop und kopflos). `pruef`-Anker-Pfade
   mechanisch umstellen.
2. **PR 1b — Reiter.** `SpielbetriebPage`, Unterreiter „Einstellungen“ in `TabletPanel`, Einschalt-Seiten
   (Muster `TlWebPanel.tsx:90–146`), `SideNav` ohne `enabled`/`focus`, `SettingsFocus` → Sprungziel
   `{view, abschnitt}` mit Hook `useSprungziel`, Ungespeichert-Rückfrage in `App.tsx` `navigate()`,
   Suchindex `src/io/einstellungsIndex.mjs` + Drift-Test, Wegweiser; Einstellungen auf 8 Abschnitte;
   `oberflaechen.md`.
3. **PR 1c — Handbuch.** `einstellungen.md` neu nach Reitern, `erste-schritte.md`.
4. **PR 2 — Vorlagen.** `vorlagen.rs`, Commands `vorlage_vorschau`/`vorlage_anwenden` (atomar über
   `mutate_config_at` + `nach_config_aenderung`), `VorlagenDialog`, Knopf unter Einstellungen; Handbuch-Abschnitt.
5. **PR 3 — Assistent.** `Einrichtungsassistent.tsx`, `src/io/assistentSchritte.mjs` + Test; `App.tsx`
   rendert ihn in der `wizard`-Ansicht, Gate unverändert plus Startschritt; `erste-schritte.md`.

Fallen aus der Code-Untersuchung: `buildConfig` baut Feld für Feld (fehlende Felder → Rust-Standard) —
Teile müssen mischen; die stille Check-In-Abschaltung in `buildConfig` (:1108) darf im Teil-Schreiben
nicht mehr an der GUID hängen; Werbebilder werden schon heute sofort geschrieben (nicht „ungespeichert“);
das Testsystem ist aus `badhub.url` abgeleitet und zieht geschlossen um; der TP-`stand`-Vergleich muss
in `Global`; Formulare müssen von außen geänderte Teile übernehmen, sonst schreibt ein späteres Speichern
alte Werte zurück.
