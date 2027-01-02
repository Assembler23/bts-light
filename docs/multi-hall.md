# Mehr-Hallen-Turniere

bts-light unterstützt Turniere, die in **zwei oder mehr Hallen** parallel
gespielt werden — Treiber war der Köpi-Cup (BVBB) mit Halle 1 (4 Felder)
und Halle 2 (7 Felder). Drei eng verzahnte Bausteine machen das möglich:

1. **Stabile Feld-Identität (CourtID)** — Feldnamen wiederholen sich
   über Hallen hinweg („Halle 1 · Feld 1" und „Halle 2 · Feld 1"), die
   BTP-`CourtID` nicht.
2. **Hallen sichtbar machen** — Court-Monitor, Tablet-Übersicht,
   Liveticker-Hallen-Monitor zeigen je Halle einen Abschnitt mit
   Überschrift; QR-Code-Liste und Geräte-Zuweisung gruppieren nach Halle.
3. **LAN und Cloud gleichzeitig** — die Haupthalle bindet ihre
   Tablets/Monitore lokal per LAN an (schnell, offline), die zweite Halle
   übers Cloud-Relay (Internet), **für dieselbe Turnier-Instanz**.

Diese Datei ist der zentrale Einstieg; die Details liegen in den
detaillierten Feature-Docs ([tablet.md](tablet.md),
[court-monitor.md](court-monitor.md), [cloud-relay.md](cloud-relay.md)).

Eingeführt in v0.9.4–v0.9.13 (sieben Schritte, siehe
[roadmap.md](roadmap.md)).

## Feld-Identität: CourtID statt Feldname

**Problem.** Bis v0.9.5 hat bts-light Felder über ihren Namen identifiziert.
In einem Zwei-Hallen-Turnier mit zweimal „Feld 1" kollabierten dadurch
elf physische Felder im Tablet-Server auf sieben — Tablet-Zuweisungen,
Spielstände und Geräte-Zuordnung wurden zwischen den Hallen vertauscht.

**Lösung (v0.9.6).** Die Identität jedes Felds ist jetzt die stabile
BTP-`CourtID` (`i64`). Der Anzeigename („Feld 1") bleibt der **Label** —
nur für die UI, nie für Routing. Der Refactor war breit:

- `BtpCourt { id: i64, name: String, location_id: Option<i64>, sort_order: i64 }`
  und `BtpSnapshot.court_infos: Vec<BtpCourt>` ([`btp/model.rs`](../src-tauri/src/btp/model.rs)).
- `BtpMatch.court_id: Option<i64>` parallel zu `court: Option<String>`
  (Letzteres bleibt für Anzeige/Liveticker).
- `TabletState`: alle Maps `HashMap<i64, …>` statt `HashMap<String, …>`
  (`courts`, `active`, `court_state`).
- Wire-Protokoll: `TabletMsg::Identify` trägt `courtId: i64` und
  `courtLabel: String` ([`relay-proto`](../relay-proto/src/lib.rs));
  Relay-Routing per CourtID.
- Tablet-Server-Routen: `/court/<court_id>` und `/court/<court_id>/sock`.

**Migrationshinweis für bestehende Installationen.** Geräte-Zuweisungen
(Court-Monitor-Pis ↔ Feld) hängen seit dem Refactor an der CourtID — alte
Zuweisungen, die noch am Feldnamen klebten, müssen einmalig neu gemacht
werden. Mit v0.9.13 ist der Refactor stabil; ein etwaiger Namens-Fallback
ist als Restposten in der Roadmap markiert.

## Hallen sichtbar im UI

BTP liefert Hallen als `Locations` (`Location{ID, Name}`) und je Court
eine `LocationID`. Hat das Turnier **≥ 2 Hallen**, gilt:

- **Court-Monitor (`monitor.html`):** Header zeigt „Halle 2 · Feld 6"
  statt nur „Feld 6". Details: [court-monitor.md](court-monitor.md).
- **Tablet-Übersicht (`TabletPanel.tsx`):** Felder, QR-Code-Liste und
  Geräte-Zuweisung sind nach Halle gruppiert. Details:
  [tablet.md](tablet.md).
- **Liveticker-Hallen-Monitor (`/live?display=monitor` auf badhub.de):**
  Das Court-Grid ist nach Halle gruppiert — je Halle ein Abschnitt mit
  Überschrift. `&halle=<Name>` filtert auf eine Halle (fester TV je
  Halle). Quelle: bts-light pusht `event.courts[].hall` ab v0.9.8.
- **Vorbereitungs-Monitor (`/live?display=next&halle=<Name>`):** Ein
  Meeting-Point-TV je Halle zeigt nur die Vorbereitungs-Spiele *seiner*
  Halle. Quelle: bts-light setzt `upcoming_matches[].hall` je gerufenem
  Spiel. Details: [preparation.md](preparation.md).
- **Feld-Raster (Felderübersicht + TL-Web):** Innerhalb einer
  Hallen-Gruppe lassen sich die Felder zusätzlich als **Raster** anordnen
  — dieselbe Anordnung wie in der Halle, statt Formularreihenfolge.
  Host-Einstellung je Halle, wirkt in beiden Oberflächen gleich. Details:
  [features/feld-raster.md](features/feld-raster.md).
- **Hallen-Farben:** Jede Halle trägt eine Farbe als kleine Marke neben
  jeder Hallen-Nennung — automatisch aus einer kuratierten 16-Ton-Palette
  (`hall_colors.rs`, deterministisch über die alphabetisch sortierte
  Hallenliste, ADR 0032), je Halle übersteuerbar auf der Felderübersicht
  (eigenes Config-Feld `hall_colors`, ADR 0031; vom SetupWizard-Speichern
  geschützt). Auf dem Draht reist immer der Hex-Wert (ADR 0033). Die
  Farbe ist nie einziger Informationsträger — Kürzel/Name bleiben stehen.
  Details: [features/hallen-farben.md](features/hallen-farben.md).
  **Bedienung:** Zahnrad am Hallen-Gruppenkopf der Felderübersicht →
  Abschnitt „Hallen-Farbe" im Popover: Palettenton anklicken = Halle
  übersteuern, „Automatisch" = zurück zur Auto-Vergabe. Marken erscheinen
  am Gruppenkopf der Felderübersicht und am Hallen-Kürzel im
  Vorbereitungs-Panel; TL-Web, Monitore und badhub-Aushang folgen in den
  weiteren Etappen der Spec.

- **Spielzeiten je Halle** (seit v0.9.231): Das TL-Web-Panel „Spielzeiten"
  wertet die gemessenen Dauern wahlweise **nach Halle** aus — die Frage,
  wegen der man bei zwei Hallen überhaupt auf die Uhr schaut. Die Halle wird
  beim ersten Aufruf aufs Feld im Messwert festgehalten (ADR 0036), nicht
  zur Anzeigezeit nachgeschlagen: Sobald BTP ein beendetes Spiel vom Feld
  nimmt, wäre sie nicht mehr auflösbar. Details:
  [features/tl-sicht-feinschliff.md](features/tl-sicht-feinschliff.md).

Bei **Ein-Hallen-Turnieren** ist die Halle leer und nichts gruppiert —
alle Ansichten bleiben byte-für-byte wie vorher.

`BtpSnapshot::is_multi_hall()` (`locations.len() >= 2`) ist der
zentrale Test im UI-Code.

## LAN und Cloud gleichzeitig

**Problem.** Bei einem Zwei-Hallen-Turnier ist die Haupthalle (mit dem
bts-light-Laptop + BTP) lokal vernetzt — LAN ist dort schnell und offline-
fähig. Die **zweite Halle** hat ihren eigenen Internet-Zugang, aber kein
LAN zum Turnier-PC.

**Lösung (v0.9.13).** Die Verbindungsart ist nicht mehr ein Entweder-oder:

- `ConnectionMode` (`src-tauri/src/config.rs`) hat drei Varianten —
  `Lan`, `Cloud`, `LanAndCloud` (`#[serde(rename = "lan+cloud")]` nur auf
  der dritten; alte `config.json` lädt unverändert).
- Helper `lan_enabled()` (`Lan | LanAndCloud`) und `cloud_enabled()`
  (`Cloud | LanAndCloud`) als Rückgrat aller Call-Sites — kein
  `_ =>`-Catch-all in `match`-Blöcken, damit der Compiler die
  Vollständigkeit erzwingt.
- `start_sync` (`commands.rs`) spawnt LAN-Server + mDNS und Relay-Client
  in zwei **unabhängigen** `if`-Blöcken. `TabletState` ist als geteilter
  `Arc` ohnehin schon parallelfähig — der Aufwand lag im Config-Modell,
  der Wire-Form und der UI.
- `monitor_devices` vereint im Doppelbetrieb die LAN- und Cloud-Geräte-
  Liste über `merge_device_lists` (`relay-proto`): Dedup je `id`,
  Online-Flag wird ge-ODER-t (online sobald **eine** Quelle es meldet),
  stabile Sortierung.
- Frontend: SetupWizard zeigt LAN und Cloud als **zwei einzeln schaltbare
  Kacheln**; TabletPanel zeigt je Feld zwei QR-Codes (LAN und Cloud);
  CourtMonitorPanel zeigt beide Monitor-Adressen.

**Ein-Modus-Turniere** (nur LAN oder nur Cloud) verhalten sich exakt wie
vorher — Default bleibt `Lan`. Details im Cloud-Pfad:
[cloud-relay.md](cloud-relay.md), Details im LAN-Pfad: [tablet.md](tablet.md).

## Ansagen je Halle (Phase 1, v0.9.128)

Bis v0.9.127 liefen Feld-Ansagen **global** auf dem Haupt-PC (jede neue
Feldbelegung, egal welche Halle). In einem 2-Hallen-Setup soll aber jede Halle
**nur ihre eigenen** Ansagen hören.

- **Einstellung** `AnnounceConfig.announce_hall` (BTP-Location-Name; leer = alle
  Hallen). UI im SetupWizard-Abschnitt „Sprachansagen" (Auswahl erscheint ab
  ≥2 erkannten Hallen). `config.rs`, `src/types.ts`, `SetupWizard.tsx`.
- **Filter:** Am Master entsteht die Erst-Ansage seit v0.9.314 im Kern
  (`tablet/erst_ansage.rs`, Auftrag `court_assigned` mit der Halle des Felds,
  ADR 0064); die Zustellung (`announce_jobs_since`) liefert nur Aufträge der
  eingestellten Halle (oder ohne Halle). Am LAN-Slave sagt `MatchAnnouncer.tsx`
  eine neue Feldbelegung nur an, wenn `court.location == announce_hall`
  (sonst alle). Einzelhallen-Turniere bleiben unverändert (Feld leer).
- **Infobox:** sobald `is_multi_hall()` greift, zeigt die Status-Seite
  (`Dashboard.tsx`) einen Hinweis mit den erkannten Hallen + Sprung zur
  Einstellung.

Damit löst sich **Turnier B** (zwei Hallen, je eigene Turnierleitung): zwei
eigenständige bts-light-Master, jeder auf seine Halle gescoped — sofern beide an
dieselben Turnierdaten kommen (BTP-Zugang). **Turnier A** (eine Turnierleitung,
Ansage-Gerät in der zweiten Halle) folgt in Phase 2/3 (Ansage-Slave als
Info-Display über LAN bzw. Cloud-Relay). Konzept: siehe Master-Slave-Plan.

## Disziplinen je Halle — Vergabe-Constraint (Phase 1b, v0.9.129)

Welche Disziplin/Klasse in welcher Halle gespielt wird, ist einstellbar und
**beschränkt die Feldvergabe** (manuell **und** automatisch).

- **Config:** `AppConfig.discipline_hall_rules: Vec<DisciplineHallRule>`
  (`{ discipline, draw_name, hall }`). `draw_name` leer = **Kategorie-Default**
  (gilt für alle Auslosungen der `discipline`, snake_case `Discipline::as_str()`);
  `draw_name` gesetzt = **Override** für genau diese Auslosung (z. B. „HE A"),
  schlägt den Default. `hall` = BTP-`Location`-Name. (`config.rs`)
- **Auflösung:** `AppConfig::allowed_hall_for(discipline, event_name, draw_name)`
  und `hall_allows_match(…, court_hall)`.
- **Konkurrenz und Standard-Halle (v0.9.497):** `DisciplineHallRule.event_name`
  (BTP-Event des Draws, `BtpMatch.event_name`) erlaubt Regeln für eine ganze
  Konkurrenz („HD-A") oder genau eine Stufe einer Konkurrenz („HD-A · Gruppe
  A" — gleichnamige Gruppen anderer Konkurrenzen bleiben unberührt).
  `discipline = "*"` (`config::STANDARD_HALLE`) ist die **Standard-Halle** für
  jedes Spiel ohne eigene Regel. Vorrang: Stufe+Konkurrenz → Stufe (alte Regel
  ohne Konkurrenz) → Konkurrenz → Disziplin → Standard → `None`. Die Liste der
  Oberfläche baut `src/io/hallenRegeln.mjs` (`scripts/test-hallen-regeln.mjs`).
  Mit Standard-Halle liefert die Kaskade für **jedes** Spiel `HallSource::Rule`:
  Hallen-Vorverteilung (Auto) und Hand-/Aufruf-Halle treten dahinter zurück,
  die Bindung sperrt auch TL-Zuweisungen in die andere Halle. Eine Halle, die
  nicht unter den BTP-Locations steht, legt die Vergabe lahm — die Oberfläche
  warnt.
- **Erzwingung:** Auto-Vergabe filtert in `sync.rs` (Court-Pick-Closure) auf die
  erlaubte Halle; die manuelle Vergabe (`commands::assign_court`) liefert bei
  Verstoß einen **Hard-Block** (`Err`, Hinweistext). Beide nutzen dieselbe Regel.
- **UI:** SetupWizard-Abschnitt „Disziplinen je Halle" (Tabelle, Quelle der
  Auslosungen = `tournament_draws`-Command). In der Spielübersicht
  (`FieldOverviewPage`) werden nicht erlaubte Felder fürs gewählte Spiel
  ausgegraut; ein Drop dorthin wird abgewiesen (Backend erzwingt es zusätzlich).
  Die Regel-Halle kommt seit v0.9.498 fertig aus dem Kern
  (`PreparationCandidate.rule_hall`, `allowed_hall_for`), das Frontend baut
  die Regeln nicht mehr nach. Die Spalte **Halle** der Tabelle „Nicht
  zugewiesene Spiele" zeigt die Halle der Kaskade (`PreparationCandidate.hall`:
  Regel → Hand → BTP-Spielort → Aufruf → Vorverteilung), also auch den in BTP
  gesetzten Spielort.

Damit deckt **Turnier B** auch den Fall ab, dass Kategorie X fest in Halle A und
andere in Halle B laufen (Felder gehen nur in ihre Halle).

**Regel-Halle statt Aufruf (v0.9.493):** Im Mehr-Hallen-Betrieb ohne aktive
Halle verlangt die Auto-Vergabe einen Vorbereitungs-Aufruf; eine Auto- oder
Hand-Halle ersetzt ihn (ADR 0030), eine Regel-Halle bisher nicht — eine Regel
gilt pauschal für ganze Disziplinen. Mit `auto_assign.rule_hall_replaces_call`
(Häkchen im Abschnitt „Disziplinen je Halle", Standard aus) zählt auch die
Regel-Halle als Ersatz (`sync.rs`, `regel_zaehlt`). Die Bindung an die Halle
bleibt. Anlass: Turnier mit fest zugeordneten Disziplinen und einer
Turnierleitung für zwei Hallen (Potsdam, 01/2027).

## Ansage-Slave-Modus (Phase 2, v0.9.130)

Statt Audio über die Leitung zu schicken, läuft in der zweiten Halle ein
**eigener bts-light-Rechner als Ansage-Slave**: er liest dieselbe BTP-Datei
(über das gemeinsame Netz) und sagt **seine** Halle selbst an — mit eigener
Azure-/Web-Speech-Stimme, ohne Audio-Übertragung.

- **Config:** `AppConfig.slave_mode: bool` (`config.rs`). Aktiv →
  `start_sync` (`commands.rs`) startet **keinen** Tablet-Server/mDNS/Relay; die
  Sync-Engine (`sync.rs::run_once`) **liest** BTP + `set_snapshot` (damit der
  `MatchAnnouncer` ansagt), **überspringt** aber Auto-Feldvergabe,
  Liveticker-Push und die Erst-Ansage im Kern (`SyncOutcome::SlaveActive`).
  Schreibt nie nach BTP. Aufträge holt der LAN-Slave vom Master **ohne**
  `?auto=1` — `court_assigned` bleibt draußen, sonst sagte er doppelt an.
- **Halle:** über die bestehende „Ansagen nur für Halle X"-Einstellung
  (`announce.announce_hall`, Phase 1) — der Slave sagt nur seine Halle an.
- **UI:** Schalter „Ansage-Slave-Modus" oben im SetupWizard.
- **Architektur:** genau **ein Master** (mit BTP-Steuerung: Vergabe + Push);
  beliebig viele Slaves (read-only). Voraussetzung: der Slave erreicht den
  BTP-Rechner im selben Netz (LAN/WLAN).
- **Mischbetrieb der Versionsstände** (seit v0.9.230): Im
  Auto-Update-Fenster steht ein Master mit neuerem Stand neben einem Slave
  mit älterem. Erteilt der Master eine Ansageart, die der Slave nicht
  kennt, überspringt dieser den einen Auftrag und spricht die übrigen
  normal. Vorher scheiterte daran die **ganze Charge** — die zweite Halle
  blieb 60 Sekunden lang still, auch für gewöhnliche Aufrufe. Siehe
  [announcements.md](announcements.md).

## Cloud-Ansage-Slave (B1a, v0.9.142)

Sind die Hallen **nicht im selben Netz** (km entfernt, getrennte LTE-Router),
erreicht der LAN-Slave den BTP-Rechner nicht. Dafür der **Cloud-Ansage-Slave**:
- **Master** (cloud-aktiv) pusht zusätzlich pro Feld die **Halle**
  (`HostFrame::MatchAssigned.hall`) und neue **Freitexte**
  (`HostFrame::Freetext`) an den Relay.
- **Relay** speichert je Namespace `court_hall` + `freetext` und liefert
  `GET /{ns}/info/announce/state?hall=&since=` (hallengefilterte Matches +
  neue Freitexte) — `relay/src/main.rs`, `relay-proto` (`AnnounceState`).
- **Slave**: `slave_mode` + **`master_namespace`** (Kopplungs-Code des Masters).
  Statt BTP zu lesen, pollt `CloudAnnounceSlave` (`cloud_announce_state`,
  `src-tauri/src/commands.rs` → `relay_client::fetch_announce_state`) und sagt
  Matches seiner Halle + Freitext lokal an. **Azure-Zugang erbt der Slave seit
  v0.9.145 vom Master** ([ADR 0003](adr/0003-azure-tts-vererbung-relay.md),
  Details [announcements.md](announcements.md)): Master pusht die Config im
  `Courts`-Frame, Relay reicht sie im `AnnounceState` durch, der Slave hält sie
  nur im RAM — vollständige lokale Eingaben hätten Vorrang. Web-Speech-Stimme/
  Tempo bleiben lokal konfiguriert.
- **Pairing-UI**: SetupWizard zeigt den eigenen Kopplungs-Code (`install_id`)
  und nimmt im Slave-Modus den Master-Code entgegen.
- **Einrichtung (Assistent, v0.9.143):** in den Einstellungen führt ein Schritt-
  für-Schritt-Block durch die Kopplung. Der Slave-Schalter ist **immer** sichtbar
  (eine ferne Halle hat kein BTP → kann Mehr-Hallen nicht erkennen). Master zeigt
  seinen Code (Kopieren), Slave trägt ihn ein + wählt seine Halle.
- **Telefon-Code (v0.9.145,
  [ADR 0004](adr/0004-telefon-kopplungscode.md)):** statt der 36-stelligen
  UUID kann der Master einen **8-stelligen Zahlen-Code** erzeugen
  (Einstellungen → „Telefon-Code", braucht laufenden Cloud-Modus; 1 h
  gültig, neuer Code ersetzt den alten). Die ferne Halle tippt ihn ein; der
  SetupWizard löst ihn automatisch beim Relay gegen den vollen
  Kopplungs-Code ein (`pairing_code`/`resolve_pairing_code` in
  `commands.rs` → `relay_client.rs`; Relay-Routen `POST /{ns}/pairing-code`,
  `GET /pair/{code}`). Der lange Code bleibt als Fallback eingebbar.
- **Slave-Online-Anzeige (v0.9.143):** der Slave meldet beim Relay-Poll seine
  Präsenz (`?slave=<install_id>`), der Relay hält `slaves` (id → Halle + last-seen)
  und liefert `GET /{ns}/slaves`; der Master pollt `cloud_slaves` und zeigt in der
  Kopfzeile, ob die ferne Halle verbunden ist (online < 12 s). Rein informativ.
- **Verbindungs-Hinweis am Master (v0.9.145):** verbindet sich eine ferne
  Halle neu (oder nach Ausfall wieder), zeigt der Master zusätzlich einen
  kurzen grünen Banner („Ferne Halle „X" hat sich verbunden ✓",
  `SlaveConnectBanner.tsx`) — die Kopplung ist damit ohne Blick auf die
  Kopfzeile bestätigt. Beim App-Start bereits verbundene Hallen werden
  nicht gemeldet (Baseline).
- **Aufgerufene Spiele + Nachruf am Slave (Cluster C Stufe 2, v0.9.154):** der
  Master pusht seine in Vorbereitung gerufenen Spiele als `HostFrame::Prepared`
  (nur bei Änderung, `push_prepared`/`build_prepared_list` in `relay_client.rs`);
  der Relay hält sie je Namespace (`Namespace.prepared`) und liefert sie
  hallengefiltert in `AnnounceState.prepared`. Der Slave zeigt sie auf der
  Ansagen-Seite unter „Aufgerufene Spiele" (`CloudPrepared`) und kann den
  **Zweit-/Drittaufruf** einer fehlenden Partei **lokal** ansagen — dieselbe
  `playPreparationAnnouncement`-Logik wie am Master, nur läuft die Ansage in
  der Slave-Halle. Kein Rückkanal zum Master. Details:
  [announcements.md](announcements.md).
- **Rollout:** Relay muss **vor** dem Client deployt sein (neuer `HostFrame` +
  `/slaves`-Route).

## Schiedsrichterzettel: nur der Master druckt

Der Zettel-Autodruck (Spec
[features/schiedsrichterzettel-autodruck.md](features/schiedsrichterzettel-autodruck.md))
läuft **ausschließlich auf dem Turnier-PC**, der BTP hält und Felder vergibt.
Ein Ansage-Slave kehrt im Sync-Lauf zurück, bevor Rotation und Feldvergabe
laufen — er kennt die Besetzung eines frisch belegten Felds gar nicht und
hätte nichts zu drucken. Zusätzlich prüft die Auswahl `slave_mode` selbst, so
dass die Zusage nicht an der Position eines Aufrufs hängt.

Für eine zweite Halle richtet man dort einen **Netzwerkdrucker** ein und wählt
ihn am Master in den Einstellungen aus — die Zettel gehen dann quer durchs Netz
in die richtige Halle. Es bleibt **ein** Drucker für alle Hallen; im Modus
„schon beim Aufruf" (ADR 0082) gilt das genauso — auch ein Aufruf am Slave
löst keinen Druck aus. Der Vorabzettel nennt die Halle des Aufrufs.

## Turnierdatei an badhub: nur der Master lädt hoch

Der Upload der TP-Datei (Spec
[features/tp-datei-upload.md](features/tp-datei-upload.md), Handbuch
[Turnierdatei an badhub senden](tp-datei-upload.md)) gehört auf den Turnier-PC,
der BTP hält: Nur dort liegt die offene Datei, und nur dort greift das
Schreib-Gate (ADR 0060), das die eigenen BTP-Writes während der Kopie
zurückhält. Ein Ansage-Slave zeigt weder den Setup-Abschnitt noch den Knopf,
und `pruefe_upload_bedingungen` lehnt im `slave_mode` ab — unabhängig von der
Oberfläche. Dasselbe gilt für die Automatik (Spec
[features/tp-takt-upload.md](features/tp-takt-upload.md)): `start_sync`
startet den Takt-Task nur bei `!slave_mode`, und der Takt-Schritt prüft den
Modus vor jedem Lauf erneut.

## Master-Identität umziehen (v0.9.161, ADR 0006)

Die `install_id` ist Relay-Namespace **und** Bearer-Token (R6) — ein PC-Wechsel
erzeugt sonst eine neue ID und bricht alle gekoppelten Geräte still ab. Unter
**Wartung → „Master-Identität umziehen"** exportiert der alte PC ein Bündel
(`export_identity`: komplette Config **ohne** BTP-/Badhub-Passwort, aber mit
`install_id`), der neue PC importiert es (`import_identity`: übernimmt die
Identität, behält lokal gesetzte Passwörter). Danach laufen Tablets, Monitore
und ferne Hallen ohne Neu-Koppeln weiter. Das Bündel enthält den Bearer-Token
→ wie ein Passwort behandeln; nur **ein** Master gleichzeitig (R4 — der Import
warnt). Datei-I/O läuft über den WebView (Blob-Download / File-Input), die
reine Logik (`identity_bundle`, `apply_imported_identity`) ist testbar in
`commands.rs`. Details: [ADR 0006](adr/0006-master-identitaet-umziehen.md).

**Offline-Warnung (v0.9.162):** Bricht eine zuvor verbundene ferne Halle weg
(z. B. nach einem missglückten Umzug oder Netzausfall), zeigt der Master einen
**persistenten amberfarbenen Warn-Banner** (`SlaveConnectBanner`, Übergang
`online→offline` via `slaveTransition`) — das Wegbrechen wird sichtbar statt
still. Monitore sind bereits über die „Court-Monitore"-Seite (online/offline)
und Tablets über die Felderübersicht (`tablet_connected`) sichtbar; eine
konsolidierte Geräte-Seite bleibt ein möglicher weiterer Schritt.

## Tablets & TVs in der fernen Halle — Direkt-Cloud (Weg A, v0.9.144)

Use-Case: **beide** Hallen haben Tablets **und** TVs, aber Turnierleitung und
Feldvergabe sitzen **nur** in Halle A. Die ferne Halle **steuert nichts**.

Der Ergebnis-Datenpfad dafür existiert bereits vollständig und kennt **keine
Hallentrennung**: Der Master pusht **alle** Felder (auch die der fernen Halle)
an den Relay (`push_all_courts`, kein Hallenfilter), ein Tablet an **jedem**
CourtID bekommt sein `MatchAssigned` und liefert sein Ergebnis über
`/{ns}/result` → Master → `process_result` → `SENDUPDATE` ins **Master-BTP**
(gegen das Court-Match validiert, R5). Deshalb hängen die Tablets/TVs der
fernen Halle **direkt** am Cloud-Relay des Masters — der Slave-PC bleibt
read-only (nur Ansage). Der schwere bidirektionale Rückkanal (Slave→Master,
alter „B2") entfällt damit für diesen Use-Case. Begründung + verworfene
Alternative: [ADR 0002](adr/0002-ferne-halle-direkt-cloud-geraete.md).

Neu gebaut wurde nur das **Onboarding** (die Crew in Halle B braucht die
Adressen ihrer Felder ohne Blick auf den Master):

- `CourtBrief.hall` (serde-default) — der Master füllt es beim `Courts`-Push
  (`relay_client.rs::push_courts`), der Relay liefert es unter `/{ns}/courts`
  mit aus (`relay/src/main.rs::courts_list`).
- Command `slave_devices` (`commands.rs`) → holt die Feldliste des
  Master-Namespace (`relay_client::fetch_courts`), liefert `relay_base`, die
  Hallen-Optionen (`relay_proto::distinct_halls`) und die auf die eigene Halle
  (`announce.announce_hall`) gefilterten `Vec<CourtBrief>`.
- Slave-Dashboard-Panel `SlaveDevicesPanel.tsx` — **zuerst** die Hallen-Auswahl
  (siehe unten), dann je Feld ein Tablet-QR (`<relay_base>/qr/<id>`) und der
  Monitor-Link (`<relay_base>/court/<id>/display`).

### Court-Monitor-Pis der fernen Halle — Slave als Monitor-Brücke

Die Court-Monitor-Pis (Kiosk-Skript `pi/paket/bin/bts-monitor.sh`) suchen den
Anzeige-Server per **Subnetz-Scan auf `:8088/health`** im Hallennetz — sie
kennen keine Cloud-URL. In der fernen Halle läuft aber **kein** LAN-Server
(der Slave sagt nur an). Damit die Pis dort trotzdem ohne Extra-Rechner den
Master-Cloud-Monitor zeigen, betreibt der Cloud-Slave eine **Monitor-Brücke**
(`tablet/slave_bridge.rs`, seit v0.9.146):

- lauscht auf `0.0.0.0:8088` — im `slave_mode` ist der reguläre
  LAN-Tablet-Server aus, der Port also frei;
- `GET /health` → `200` (macht der Subnetz-Scan fündig);
- `GET /monitor[?device=…]` → **302** auf
  `https://badhub.de/bts-relay/<master_namespace>/monitor…` (Query 1:1
  durchgereicht; der **Master-Relay** löst Gerät→Feld wie gewohnt auf);
- zusätzlich mDNS `bts-light.local` (für neue-Image-Pis, die diesen Namen
  laden). Das setzt voraus, dass Slave und Master in **getrennten
  Broadcast-Domains** sitzen (typischer Zwei-Hallen-Fall: eigene Router/
  Netze) — nur dann gibt es keinen `bts-light.local`-Konflikt mit dem
  Master. Bei einer gebrückten Topologie (Site-to-Site-VPN, gemeinsames
  L2) wäre das eine bekannte Grenze.

**Zähltafel** (`/court/{id}/tafel`) und **Anzeige-Hülle** (`/anzeige`) liefert die Brücke seit
v0.9.499 mit aus. Dass keine weitere Seite fehlt, prüft `seiten_rufen_nur_bekannte_wege`
(`slave_bridge.rs`): Jeder Weg, den eine ausgelieferte Seite ruft, muss eine Route haben.

Gestartet in `commands.rs::start_sync` nur bei gültigem `master_namespace`,
beendet in `stop_sync`. So weit der Betrieb **ohne** Träger; seit v0.9.499 ist der Träger
die Vorgabe (unten, „Transport-Bündelung"), und auch Tablets laufen über die Brücke — ihre
Ergebnisse gehen weiter ans Master-BTP.

**Punktestand auf Cloud-Monitoren (v0.9.200):** Der Relay kannte Satzstand
und Spielzustand nur von Tablets, die selbst über die Cloud zählen — zählten
sie im LAN (Master-Halle im `LanAndCloud`-Betrieb), blieben alle
Cloud-Anzeigen auf 0:0 (Turnier-Befund 13.08.2026). Seit v0.9.200 spiegelt
der Master jeden Feld-Stand als `HostFrame::ScoreUpdate` an den Relay;
Details in [court-monitor.md](court-monitor.md) („Score-Spiegel des Hosts")
und [cloud-relay.md](cloud-relay.md).

**Gerätewechsel zwischen LAN und Cloud (v0.9.378):** Der Spiegel lief nur vom
Master zum Relay. Den vollen Zustand eines per **Cloud** gezählten Felds
(Undo-Schritte, Punktverlauf, Aufstellung) kannte nur der Relay — übernahm in
der Master-Halle ein LAN-Tablet so ein Feld, begann es ohne ihn. Seit
v0.9.378 reicht der Relay jeden Zustand eines Cloud-Tablets an den Master
weiter (`RelayFrame::StateSync`), und der Master gibt ihn nach einem
Relay-Neustart einmal zurück. Drei Riegel verhindern, dass die beiden Wege
sich einen älteren Stand unterschieben; zählen ein LAN- und ein Cloud-Tablet
**gleichzeitig** dasselbe Feld, bleibt das ungelöst (Warnung im Log des
Masters). Wire-Ebene: [cloud-relay.md](cloud-relay.md) („Über Kreuz").

### Hallen-Auswahl auf dem Cloud-Slave — warum eigens

`announce_hall` ist die eine Einstellung, die **sowohl** die Ansage (welche
Halle spricht der Slave an) **als auch** den Geräte-Filter steuert. Der Match
im Relay ist ein **Byte-genauer** Vergleich `court_hall == announce_hall`.
Problem: alle Hallen-Dropdowns der App speisen sich aus dem **lokalen BTP**
(`tabletOverview`/`tournamentStats`) — der Cloud-Slave hat **kein** BTP, also
wäre die Liste leer und die Auswahl unsichtbar. Folgen ohne Fix: leeres
`announce_hall` = **alle** Hallen (der Slave sagt Halle A mit an), oder ein
manuell getippter, nicht exakt passender Name = **null** Ansagen/Felder.

Lösung: der Slave zieht die Hallennamen aus der **Relay-Feldliste**
(`slave_devices.all_halls`) und lässt sie im Panel wählen — dieselbe
`announce_hall`. Ohne gewählte Halle zeigt das Panel keine Felder, sondern
fordert die Auswahl ein. Der **Master** wiederum warnt auf dem Dashboard, wenn
bei ≥2 Hallen keine Ansage-Halle gewählt ist (sonst sagt er beide an).

**Voraussetzungen (betrieblich, keine Bugs):**

- **Aufrufe der Turnierleitung** (TL-Web-Knöpfe, Vorbereitungs- und
  Meetingpoint-Aufrufe) erreichen den Cloud-Slave seit v0.9.492 über das
  Relay (Spec [ansage-ferne-halle](features/ansage-ferne-halle.md)); beide
  Rechner brauchen diesen Stand.
- Master läuft mit `Cloud`/`LanAndCloud` und ist durchgängig verbunden (Single
  Point of Failure: fällt der Master oder sein LTE aus, bekommt Halle B keine
  neuen Ansagen/Zuweisungen und Ergebnisse landen nicht im BTP).
- **Ansage-Halle gesetzt** — am Master (= Halle A) und am Slave (= Halle B).
- **Feldvergabe bei zwei gleichzeitig bespielten Hallen:** die „aktive Halle"
  (Tages-Halle) bleibt **leer** → die Auto-Vergabe belegt dann **nur** Matches,
  die pro Halle **„in Vorbereitung" gerufen** wurden (`sync.rs`, `require_call`).
  Die Disziplin-je-Halle-Regeln (Phase 1b) sind dabei ein **Constraint** (ein
  gerufenes Match landet nur in der erlaubten Halle), **kein** selbsttätiger
  Verteiler. Ablauf: TL ruft die nächsten Spiele je Halle in Vorbereitung, die
  Regel sortiert sie in die richtige Halle.

**Grenzen (bekannt):**

- **Ergebnis-Übermittlung ist gepuffert** (Hebel B, ADR 0018): Das Tablet legt
  das Ergebnis in localStorage und wiederholt es bis zur Bestätigung; die
  Host-BTP-Retry-Queue liegt zusätzlich auf Platte (übersteht Host-Neustart,
  turnier-gegated). Der Relay wartet auf die `ResultAck` nur noch **8 s** (statt
  20 s), der Client-Fetch bricht nach ~12 s als Backstop ab und retryt.
  `process_result` quittiert einen Wiederholungs-POST für ein bereits
  geschriebenes **identisches** Ergebnis idempotent mit `ok` (kein Endlos-Retry,
  kein Doppel-Write). Durabilität: gegen App-Neustart, nicht gegen Stromausfall.
- **Cloud-Tablet-PIN = `0000`** (der Relay kennt den Operator-PIN nicht,
  `relay/src/main.rs` `__TABLET_PIN__` leer → `tablet.html`-Fallback), und das
  Cloud-Feldwechsel-Menü listet **alle** Hallen. Ein Helfer in Halle B könnte
  ein Tablet auf ein Halle-A-Feld umstellen — abgemildert durch das
  Hallen-Präfix im Feld-Label („Halle 2 · 6").

- **Kombi-Monitore** gehen seit 02.01.2027 auch über die Cloud
  ([court-monitor.md](court-monitor.md), „Kombi-Anzeige“).
- **Monitore am Slave-PC zuordnen** geht seit v0.9.499 (nächster Abschnitt).
- **Noch offen:** Siegerehrung und Spielfolge über die Cloud.

### Monitore der fernen Halle am Slave-PC zuordnen (v0.9.499, ADR 0112)

Auf dem Dashboard des Slave-PCs steht **Monitore dieser Halle**: je gemeldetem Monitor die
Anzeige wählen (Feld, Zähltafel, Court-Übersicht, In Vorbereitung, Werbung, Kombi samt
Ausrichtung), dazu **Identifizieren** und **Neu laden**. Niemand muss mehr in der anderen
Halle anrufen.

- **Der Turnier-PC bleibt die einzige Wahrheit.** Weg: `slave_monitor_auftrag` →
  `POST /{ns}/monitor/auftrag` (Relay) → `RelayFrame::MonitorAuftrag` →
  `monitor_auftrag::ausfuehren` am Turnier-PC → Quittung zurück. Dort gilt derselbe
  Schreibweg wie an seiner eigenen Oberfläche.
- **Nur die eigene Halle:** Der Turnier-PC nimmt nur Geräte an, die sich über die Cloud
  melden und nicht in seinem Netz hängen, und nur Felder der Halle, die am Slave-PC gewählt ist.
- **Beide Seiten brauchen v0.9.499.** Ist der Turnier-PC älter, sagt der Slave-PC das.
- Ein Monitor **ohne Feldbezug** (neu, Übersicht, Werbung) steht in der Liste jeder fernen
  Halle — der Relay weiß nicht, wo er hängt. „Identifizieren" zeigt, welcher es ist.

## Seiten-Paket: jeder PC für sich (v0.9.433)

Ein Seiten-Paket (Spec
[hotfix-ohne-neustart](features/hotfix-ohne-neustart.md)) tauscht die
Geräte-Seiten des PCs, an dem jemand „Jetzt übernehmen" klickt — und nur
dessen. Für die Betriebsarten heißt das:

- **LAN:** alle Geräte dieses PCs.
- **LAN + Cloud:** nur die Geräte im Hallennetz. Die Cloud-Geräte bekommen
  ihre Seiten vom Relay, das mit jedem Merge nach `main` neu ausgerollt wird.
- **Reine Cloud:** kein Angebot.
- **Slave-Träger** (ferne Halle gebündelt, ADR 0048): liefert seine Seiten
  selbst aus und bekommt deshalb ein eigenes Angebot — dort muss ebenfalls
  jemand klicken. Ein nicht aktualisierter Slave behält seine Seiten samt
  passender Marke; es entsteht keine Neulade-Schleife.

## Offene Punkte

- **Verbindungsweg je Gerät anzeigen.** Im Parallelbetrieb pro Gerät
  (Tablet, Court-Monitor) als Badge sichtbar machen, ob es bts-light über
  LAN oder Cloud erreicht — Wunsch der Turnierleitung, noch nicht
  eingeplant (siehe [roadmap.md](roadmap.md)).
- **Namens-Fallback (Schritt 7 des CourtID-Refactors).** Übergangs-Code,
  der noch über Feldnamen fallback-routet, sollte entfernt werden.

## Beteiligte Dateien (Querverweis)

| Thema | Datei(en) | Doku |
|---|---|---|
| CourtID-Modell | `src-tauri/src/btp/model.rs` (`BtpCourt`, `BtpSnapshot`) | [btp_protocol.md](btp_protocol.md) |
| Tablet-Server-Routing | `src-tauri/src/tablet/server.rs` (`/court/<court_id>`) | [tablet.md](tablet.md) |
| Wire-Routing per CourtID | `relay-proto/src/lib.rs` (`TabletMsg::Identify`) | [cloud-relay.md](cloud-relay.md) |
| Hallen-Gruppierung Tablet | `src/pages/TabletPanel.tsx` (`groupByHall`) | [tablet.md](tablet.md) |
| Hallen-Gruppierung Monitor | `src-tauri/src/tablet/monitor.rs`, `assets/monitor.html` | [court-monitor.md](court-monitor.md) |
| Liveticker-Hallen-Monitor | badhub: `public/assets/js/live.js` (`groupCourtsByHall`, `?halle=`) | badhub: `docs/features/liveticker_bts.md` |
| `LanAndCloud`-Modus | `src-tauri/src/config.rs`, `commands.rs` (`start_sync`, `monitor_devices`) | [cloud-relay.md](cloud-relay.md), [tablet.md](tablet.md) |
| Geräte-Liste vereinen | `relay-proto/src/lib.rs` (`merge_device_lists`) | [cloud-relay.md](cloud-relay.md) |
| Feld-Raster je Halle | `config.rs` (`hall_layouts`), `src/io/hallGrid.mjs`, `FieldOverviewPage.tsx`, `tablet/tl.rs` (`TlHallLayout`), `assets/tl.html` | [features/feld-raster.md](features/feld-raster.md), [turnierleitung-web.md](turnierleitung-web.md) |
| Vorbereitungs-Aufrufe je Halle | `src-tauri/src/tablet/state.rs`, `src/pages/PreparationPanel.tsx` | [preparation.md](preparation.md) |

## Schiedsrichter in mehreren Hallen

Das [Schiedsrichtermanagement](schiedsrichter-management.md) folgt derselben
Architektur: Die Besetzung hängt am Spiel (nicht am Feld), die Anzeige geht
über `MatchBrief` an LAN- **und** Cloud-Tablets — die ferne Halle
eingeschlossen —, und die Ansage wird in der Halle des Felds gesprochen
(`AnnounceJobKind::Officials`). Die feldweisen Schalter sind an der CourtID
geschlüsselt und damit hallenübergreifend eindeutig. Die Zuteilung beim
Aufruf (ADR 0080) nutzt einen Pool über alle Hallen, teilt einen Dienst aber
nur zu, wenn mindestens ein Feld der Aufruf-Halle ihn will.

## Automatische Hallen-Vorverteilung

Die [Hallen-Vorverteilung](features/hallen-vorverteilung.md) macht die
Hallen-Dimension planbar: Die vordersten x Spiele der globalen Warteliste
bekommen automatisch eine Halle im Verhältnis der entsperrten Felder
(gemischt, fortlaufend nachgefüllt; ADR 0029). Die Zuordnung ist seit
ADR 0030 ein **Versprechen**: Regel-, Hand- und Auto-Hallen binden die
automatische Feldvergabe, Auto-Spiele werden ohne Vorbereitungs-Aufruf in
ihrer Halle vergeben. Spieler sehen die Halle früh auf den
Hallen-Monitoren und im badhub-Aushang (`display=next&halle=…`); das
konkrete Feld folgt wie bisher erst kurz vor dem Spiel. Vorverteilung und
aktive Tages-Halle schließen sich aus.

## Schiedsrichterzettel in der fernen Halle

Der Slave schreibt selbst nichts (`slave_bridge.rs` leitet nur um). Es gibt dort
deshalb **keinen Zettel-Bestand und kein Verzeichnis** — die Tablets der fernen
Halle hängen direkt am Master-Relay, ihre Ereignisse landen im Master. Gedruckt
wird am Master oder über die Turnierleitungs-Seite. Dasselbe gilt seit jeher für
den Punktverlauf.

## Transport-Bündelung: der Slave trägt die Geräte (ADR 0048)

Seit dem Träger-Modus kann der Slave-PC die Geräte seiner Halle **selbst
tragen**, statt sie an die Cloud weiterzuleiten. Spec:
[features/ferne-halle-transport-buendelung.md](features/ferne-halle-transport-buendelung.md),
Entscheidung: [ADR 0048](adr/0048-substrom-adressierung-traeger.md).

**Vorgabe an seit v0.9.499** ([ADR 0112](adr/0112-monitore-am-slave-pc-zuordnen.md)),
Schalter: Einstellungen → **Rolle dieses PCs** → **Geräte dieser Halle über diesen PC
verbinden** (`slave_mux.enabled`). Anlass war das Turnier vom 02.01.2027: Ohne Träger
verlinkt die Feldwahl auf badhub.de, und die Kiosk-App lässt nur Adressen des PCs in der
Halle zu — der Tipp aufs Feld tat nichts. Eine ältere `config.json` wird beim ersten Start
einmal umgestellt (Merker `vorgabe_uebernommen`), danach gilt die Wahl. Ohne
Einschalten verhält sich alles exakt wie bisher — Weiterleitung auf den
Master-Relay, „Weg A" aus [ADR 0002](adr/0002-ferne-halle-direkt-cloud-geraete.md).

**Eingeschaltet** liefert der Slave die Seiten selbst aus, terminiert die
WebSockets lokal und bündelt deren Fachverkehr über **eine** Verbindung zum
Relay. In der Halle taucht dann keine badhub-Adresse mehr auf.

**Was das kostet:**

- **Der Slave wird zum alleinigen Weg der Halle.** Heute hängt jedes Gerät
  einzeln an der Cloud; ein Slave-Ausfall kostet nur die Ansage. Danach nimmt
  sein Ausfall der Halle alle Geräte gleichzeitig. Notnagel bleiben die
  weiterhin gültigen Direkt-Cloud-Adressen — mit dem Vorbehalt im nächsten
  Punkt.
- **Bei einem kurzen Aussetzer wird gewartet, nicht umgeleitet.** Steht die
  Trägerverbindung gerade nicht, zeigen Tablets und Anzeigen eine
  Warteseite, die sich alle drei Sekunden selbst neu lädt und von allein
  verschwindet, sobald es weitergeht. Das ist Absicht: Eine automatische
  Umleitung in die Cloud wechselte die Herkunft — ein Tablet verlöre damit
  sein noch nicht bestätigtes Ergebnis, und ein Court-Monitor bekäme eine
  neue Geräte-Kennung und damit **seine Feld-Zuweisung**. Wer bei einem
  längeren Ausfall doch in die Cloud will, tippt die Direkt-Adresse von
  Hand — dann ist es eine bewusste Entscheidung.
- **Umstellen nur zwischen Turnieren.** Die lokale Adresse ist für den Browser
  eine **andere Herkunft** als die Cloud-Adresse, und ein Tablet bewahrt sein
  noch nicht bestätigtes Ergebnis unter der Adresse auf, unter der es erfasst
  wurde. Wer mitten im Spiel umschaltet, verliert es.
- **Die Steuerung bleibt beim Master** (Ausnahme: Monitore zuordnen, oben). Feldvergabe und
  Aufrufe laufen unverändert über die Turnierleitung (TL-Web), deren Geräte
  bewusst **nicht** durch den Träger gehen.
- **Keine Offline-Fähigkeit.** Fällt das Internet aus, steht die Halle wie
  zuvor. Die lokale Ergebnis-Pufferung ist die zweite Hälfte von „Weg B" und
  bleibt aufgeschoben.

**Wer wofür geradesteht:** Stirbt ein einzelnes Gerät, meldet es der Slave —
er hält die echte Verbindung dorthin. Versagt er dabei, räumt der Relay den
Substrom nach 15 s selbst ab, damit ein Ersatzgerät das Feld bekommt. Bricht
der Träger weg, räumt der Relay alle seine Substrome.

Seit v0.9.385 nimmt der Relay am Träger höchstens 4 MiB je Nachricht an
(vorher 64 MiB); der Umschlag einer älteren Tablet-Seite der fernen Halle mit
großem Zustand passt mit Abstand. Der Mengen-Takt gilt je Gerät (Substrom),
nicht für den Träger als Ganzes.

Seit v0.9.380 baut der Slave den Träger mit **10 s Frist** auf und nutzt
denselben Backoff wie der Turnier-PC (Details:
[cloud-relay.md](cloud-relay.md), „Verbindungsaufbau"). Hängt das Senden an den
Relay länger als 20 s, gilt der Träger als tot und wird neu aufgebaut. Solange
er nicht bereit ist, verwirft der Slave die Nachrichten der Geräte, statt sie
zu stauen.

## Turnier-PC weg: was die ferne Halle sieht (seit v0.9.388)

Geräte der fernen Halle hängen an der Cloud (direkt oder über den
Slave-PC). Verliert der Turnier-PC der Haupthalle seine Cloud-Verbindung,
zeigen sie 20 Sekunden lang den letzten Stand und danach „Keine Verbindung
zum Turnier-PC" — auch hinter der Slave-Brücke, die Status und Rumpf des
Relays durchreicht. **Anzeigen im Hallennetz der Haupthalle zählen weiter:**
Sie fragen den Turnier-PC direkt und merken von der Cloud nichts.
Einzelheiten: [cloud-relay.md](cloud-relay.md), „Ohne Turnier-PC".

## Meetingpoint je Halle (seit v0.9.330)

Jede Halle hat ihren eigenen Meetingpoint (`/meetingpoint?halle=<Name>`); die
Seite zeigt nur Partien, die in diese Halle gerufen sind, und der Turnier-PC
lehnt Check-ins für andere Hallen ab. Die ferne Halle erreicht ihn über den
Slave-PC: Im Weiterleitungs-Betrieb leitet die Brücke per 303 in die Cloud,
im Träger-Betrieb liefert sie die Seite selbst aus, reicht
`/meetingpoint/state` lesend durch und `/meetingpoint/checkin` an den Relay
weiter (Muster `/result`). Strikter Modus: Im Mehr-Hallen-Betrieb vergibt die
Automatik eine spielbereite Partie nur an Felder ihrer Aufruf-Halle (ADR
0073); `require_call`/ADR 0030 bleiben unverändert. Die Aufruf-Automatik ruft
nur Spiele mit aufgelöster Halle. Siehe [meetingpoint.md](meetingpoint.md).
