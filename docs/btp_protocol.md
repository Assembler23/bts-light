# TP-Network-Protokoll (BTP / BLP)

Clean-Room-Spezifikation des TP-Network-Protokolls von Visual Reality /
tournamentsoftware.com, abgeleitet aus beobachtetem Verhalten und öffentlicher
Doku. Grundlage für die Rust-Implementierung in `src-tauri/src/btp/`.

Kein Code aus phihag/bts wurde übernommen – siehe [NOTICE.md](../NOTICE.md).

## Transport

> **Vorbedingung in BTP:** Der TCP-Dienst läuft nur, wenn in BTP unter
> **Extras → Tournament Planner Network…** das Häkchen „Enabled" gesetzt
> ist. Sonst verweigert der Port die Verbindung (`os error 10061`);
> `btp::client::ClientError::Connect` hängt in diesem Fall die Anleitung an
> den Fehlertext (`TP_NETWORK_HINWEIS`).

- **TCP**, Port **9901** (BTP, Einzelturniere) bzw. **9911** (BLP, Liga/Team).
- BTP läuft als Server, der Client verbindet sich.
- **Jeder Request ist eine eigene, kurzlebige TCP-Verbindung.** Der Server
  antwortet mit genau einer Nachricht und schließt dann die Verbindung. Es gibt
  keine persistente, gemultiplexte Session.
- Timeouts (Referenzwerte): Connect 5000 ms, Read/Idle 10000 ms.

## Frame-Format

```
[ 4-Byte Längen-Header ][ Payload ]
```

- Header: 4 Bytes, **signed i32, Big-Endian**.
- Der Header-Wert ist die Länge **nur des Payloads** – er zählt sich selbst
  nicht mit. Gesamtframe = `4 + payload_len`.
- Payload: gzip-komprimiertes UTF-8-XML (siehe unten).
- **Toleranz beim Lesen:** Echte BTP-Server senden gelegentlich einen falschen
  Längenwert. Der Reader soll bei Abweichung dem tatsächlich empfangenen
  Byte-Count vertrauen statt hart zu scheitern.

## Kompression

- **gzip** (mit gzip-Wrapper: Magic `1f 8b`, Header, DEFLATE-Body, CRC32, ISIZE).
  Kein raw deflate, kein bare zlib (`78 9c`).
- **Beide Richtungen** komprimiert – Request- wie Response-Payload.
- Kein Sonderfall für kleine/leere Payloads: jeder Request wird gzip-komprimiert.

## VISUALXML

Der Payload ist ein XML-Dokument:

```xml
<?xml version="1.0" encoding="UTF-8"?><VISUALXML VERSION="1.0">...</VISUALXML>
```

Zwei Strukturelemente unter dem Root, beide mit `ID`-Attribut (logischer
Feldname):

- **`<GROUP ID="...">`** – Container/Objekt. Kinder sind weitere `GROUP`/`ITEM`.
  Auch für **Listen**: N gleichnamige `GROUP`-Elemente = Liste mit N Einträgen.
- **`<ITEM ID="..." TYPE="...">`** – skalarer Leaf-Wert.

| TYPE | Kodierung | Dekodiert als |
|---|---|---|
| `String` | Text-Inhalt | String |
| `Integer` | Text-Inhalt, Basis 10 | Integer |
| `Float` | Text-Inhalt | Float |
| `Bool` | Text-Inhalt `true`/`false` | Boolean |
| `DateTime` | ein Kind-Element `<DATETIME>` (kein Text) | strukturiertes Datum |

**DateTime:** `<ITEM TYPE="DateTime" ID="..."><DATETIME .../></ITEM>` mit
Attributen am `<DATETIME>`:

| Attr | Bedeutung |
|---|---|
| `Y` | Jahr (4-stellig) |
| `MM` | Monat **1–12** |
| `D` | Tag |
| `H` | Stunde (24h) |
| `M` | Minute |
| `S` | Sekunde |
| `MS` | Millisekunde |

Achtung asymmetrisch: Monat = `MM`, Minute = `M`. Beispiel (Timestamp
1652529397790, Europe/Berlin):

```xml
<ITEM TYPE="DateTime" ID="test_date"><DATETIME Y="2022" MM="5" D="14" H="13" M="56" S="37" MS="790"/></ITEM>
```

Das Datum wird in der lokalen Zeitzone des Turniers kodiert.

**Listen/Verschachtelung:** Keine Array-Syntax. Eine Liste von N Matches sind N
`<GROUP ID="Match">`-Geschwister in einem `<GROUP ID="Matches">`. **Eine leere
Liste fehlt komplett** – der Container wird weggelassen, nicht leer gesendet.
Konsequenz: Jedes dekodierte Feld ist faktisch eine Liste (Konsumenten greifen
immer Element `[0]`).

## Nachrichten-Skelett

Objektform vor der XML-Kodierung:

```
Header  { Version { Hi:1, Lo:1 } }
Action  { ID: <action> [, Password: <pw>] [, Unicode: <session-key>] }
Client  { IP: "bts-light" }
```

- `Header.Version` = `Hi:1, Lo:1` – in **jeder** Nachricht, kein separater
  Handshake.
- `Client.IP` = freier Client-Identifier.
- `Action.Password` (`ITEM String`) nur wenn gesetzt, sonst weggelassen.

## Requests

Drei Action-IDs:

- **`LOGIN`** – Authentifizierung, liefert Session-Key.
- **`SENDTOURNAMENTINFO`** – kompletter Turnier-Snapshot.
- **`SENDUPDATE`** – ein Match-Ergebnis zurück nach BTP schreiben (siehe
  Abschnitt „Schreiben: SENDUPDATE").

`SENDUPDATE` benötigt zusätzlich `Action.Unicode` (Session-Key aus LOGIN) und
einen `Update`-Container.

## Login-Flow

1. TCP-Connect zu Port 9901 / 9911.
2. Sofort einen `LOGIN`-Request senden (ein vollständiger Frame).
3. Server antwortet mit einem Frame, dann schließt er die Verbindung.
   Auswertung:
   - `Action.ID` muss `"REPLY"` sein, sonst „ungültige Login-Antwort".
   - `Action.Result` muss Integer `1` sein, sonst „falsches Passwort".
   - Bei Erfolg: `Action.Unicode` = Session-Key, speichern.
4. Für `SENDTOURNAMENTINFO` / `SENDUPDATE` jeweils eine **neue** Verbindung
   öffnen.

## Response: SENDTOURNAMENTINFO

> **Leer-Snapshot-Guard** (`sync.rs`, seit Cluster A): BTP kann vereinzelt
> einen Abruf lang einen leeren Turnier-Stand liefern (Turnier-Befund
> 19.07.2026, u. a. während eines Gruppen-Umbaus in BTP). Ein Snapshot
> **ohne Matches direkt nach gefüllten Daten** wird deshalb verworfen und
> erst übernommen, wenn der Folge-Abruf ihn bestätigt — vorher ändert der
> Zyklus keinerlei Zustand (keine Feld-Freigabe, keine Auto-Vergabe, kein
> Liveticker-Push). Das Dashboard zeigt den verworfenen Abruf als
> orangene Warnung (kein Rot — der Guard heilt sich selbst).
> Bewusste Grenzen: Nach einem App-**Neustart** kennt der Guard noch
> keinen gefüllten Stand — ein Aussetzer exakt im allerersten Poll würde
> durchrutschen (akzeptiertes Restrisiko). BTP-**Verbindungsfehler**
> zwischen zwei leeren Abrufen setzen den Bestätigungs-Zähler nicht
> zurück (BTP hat zweimal „leer" gesagt — der Fehl-Poll dazwischen ändert
> daran nichts).

Struktur: `VISUALXML > Result > Tournament`. Top-Level-Container unter
`Tournament` (jeder ist eine `GROUP`, jeder optional – fehlt wenn leer):

- `Settings` → `Setting{ID,Value}` – Turniername = Setting mit `ID == 1001`.
  **Kein verlässliches Turnier-Startdatum:** Der echte Mitschnitt (Probe
  2026-08-11, Punktverlauf-Feature) enthält als einzigen Datums-Kandidaten
  Setting `1094`, einen OLE-Automation-Zeitstempel (Tage seit 1899-12-30,
  mit Uhrzeit-Bruchteil), der exakt der **Aufnahmezeit** des Mitschnitts
  entspricht — also „zuletzt gespeichert", nicht „Turnierbeginn".
  Setting `1005` trägt nur das Jahr (Integer). Wer ein Turnierdatum
  braucht (z. B. der Dateischlüssel des Punktverlaufs), stempelt deshalb
  das **Erstsichtungs-Datum** selbst (Fallback laut
  [Spec](features/punktverlauf-graph.md)).
- `Events` → `Event`
- `Draws` → `Draw`
- `Matches` → `Match`
- `PlayerMatches` → `PlayerMatch` – **nur im Liga-Modus**; Präsenz dieses
  Containers signalisiert Liga-Modus
- `Players` → `Player`
- `Entries` → `Entry`
- `Stages` → `Stage{ID, EventID, StageType}` – Turnierabschnitte je Event.
  `StageType`: **1 = Hauptfeld, 2 = Qualifikation, 8 = Playoff, 9998 =
  Reserve, 9999 = Ausschließen** (am Mitschnitt + laufendem Turnier
  gemessen). Der Typ ist stabil; der Stage-**Name** ist frei benennbar.
- `StageEntries` → `StageEntry{ID, EntryID, StageID, Status, Seed1?, Seed2?}` – die
  **maßgebliche Zuordnung Meldung → Stage** (Struktur-Probe 12.08.2026,
  `tests/checkin_roster_probe.rs`). Ein Turnier mit 424 Meldungen hat 424
  `StageEntry`-Einträge; darüber steht, ob eine Meldung im Hauptfeld,
  in Reserve oder in Ausschließen liegt. **`Entry.StageID` bleibt in
  echten Daten leer** — der Hauptfeld-Filter der Check-In-Liste liest
  deshalb primär `StageEntries` ([spieler-check-in.md](spieler-check-in.md)).
  **Setzplätze** stehen ebenfalls hier (Probe 12.10.2026,
  `tests/btp_seed_probe.rs`, lokales Test-BTP, 13 Konkurrenzen):
  - `Seed1` = Setzplatz bzw. untere Grenze, `Seed2` = obere Grenze eines
    geteilten Platzes. Beides `Int`. Beispiele: `Seed1=1` → „1“,
    `Seed1=3 Seed2=4` → „3/4“, `Seed1=5 Seed2=8` → „5/8“.
  - Ungesetzte Meldungen haben **gar kein** Seed-Feld (nicht `0`).
  - Die Setzung hängt **je Stage**, nicht je Meldung: Eine gesetzte
    Meldung, die aus der Gruppe ins Playoff kommt, trägt sie an beiden
    `StageEntry`-Einträgen (Hauptfeld **und** Playoff). Im Messturnier
    waren die Werte an beiden stets gleich; dass BTP sie je Stage
    unterschiedlich setzen *kann*, ist nicht ausgeschlossen.
  - Ausreißer: Ein Eintrag hatte nur `Seed2=6` ohne `Seed1`. Ein Parser
    muss den Fall verkraften, ohne ihn zu erfinden.
  - Am `Event` gibt es zusätzlich `SeparateSeeding` (Bool, im Messturnier
    überall `false`). Was der Schalter bewirkt, ist nicht gemessen.

  bts-light liest die Setzplätze **noch nicht** aus.
- `Courts` → `Court`
- `Locations` → `Location` – Standorte/Hallen, von `Court.LocationID` referenziert
- `Officials` → `Official` (Schiedsrichter)
- `Teams` → `Team` (Liga-Modus)

**Match:** `ID`, `DrawID`, `PlanningID`, `MatchNr`, `RoundName`, `IsMatch`
(Bool), `IsPlayable` (Bool), `From1`/`From2` (Feeder-PlanningIDs), `EntryID`,
`Winner` (1 oder 2), `Sets`, `PlannedTime` (DateTime), `CourtID`,
`Official1ID`, `Official2ID`, `Shuttles` (immer ausgeliefert, auch bei 0 — siehe
„Ballzahl `Match.Shuttles`"), `DisplayOrder`. Liga-`PlayerMatch`
zusätzlich: `TeamMatchID`, `MatchTypeID`, `MatchTypeNo`, `MatchOrder`,
`Team1Player1ID`, `Team1Player2ID`, `Team2Player1ID`, `Team2Player2ID`.

### Wo gespielt wird: `Match.LocationID` — wenn das Turnier sie pflegt

**Ein angesetztes Spiel kann den Spielort tragen.** Das Feld heißt
`Match.LocationID` und verweist auf einen `Locations > Location`-Eintrag.
Am 09.08.2026 an einem laufenden Turnier gemessen: **48 Matches** trugen
eine `LocationID`, die meisten davon **ohne** jede Feldzuweisung — also
genau die Information, wo ein wartendes Spiel stattfinden soll.

bts-light liest sie seither (`BtpMatch::location_id`,
`assign::hall_for_match` mit `HallSource::Btp`).

#### Warum hier zuvor das Gegenteil stand

Der erste Befund (08.08.) lautete: „Es gibt keinen Spielort an der
Ansetzung." Er stützte sich auf zwei Mitschnitte, in denen **kein einziges**
Match eine `LocationID` trug — beide Turniere pflegten die Spalte schlicht
nicht. Der Schluss von „liegt in diesen Daten nicht vor" auf „gibt es nicht"
war zu weit. Die damals notierte Einschränkung („was ein Turnier liefert,
das die Spalte pflegt, ist unbeantwortet") war der Kern der Sache — und ist
jetzt beantwortet.

Für Turniere **ohne** gepflegten Spielort bleibt alles beim Alten; die
folgende Messung beschreibt genau diesen Fall:

- `Match` trägt **keine** `LocationID`. `CourtID` erscheint erst, wenn das
  Spiel auf dem Feld steht (im Zwei-Hallen-Mitschnitt bei 5 von 36
  Paarungen, je zusammen mit `StartTime`).
- `Draw`, `Event` und `Stage` tragen ebenfalls keinen Ortsbezug — ihre
  Felder sind Größe, Typ, Reihenfolge und Namen, sonst nichts.
- Die einzige Ortsangabe im ganzen Protokoll ist **`Court.LocationID`**: Ein
  *Feld* gehört zu einer Halle.

Der Spielplan-Export („Spiele von …") dieser Turniere hat die Spalten
**Feld** und **Spielort** — in allen 540 Zeilen leer. Genau das ist der
Unterschied zum Turnier oben: Wird die Spalte gepflegt, steht sie als
`Match.LocationID` im Mitschnitt; wird sie es nicht, fehlt sie ganz.

Für solche Turniere muss die Halle eines wartenden Spiels abgeleitet werden
(`assign::hall_for_match`), Kaskade: **Disziplin/Klasse→Halle-Regel → Hand →
BTP-`LocationID` → Vorbereitungs-Aufruf → automatische Vorverteilung →
unbekannt** (die Auto-Stufe kommt aus Spec
[`features/hallen-vorverteilung.md`](features/hallen-vorverteilung.md) und
füllt nur Spiele, die sonst gar keine Halle hätten).
Ein Test in `btp_capture.rs` hält fest, dass es solche Turniere gibt, damit
die abgeleitete Kaskade nicht als überflüssig verschwindet.

Seit ADR 0030 **bindet** die aufgelöste Halle die automatische Feldvergabe:
Im Mehr-Hallen-Betrieb bekommt ein Spiel mit Regel-, Hand- oder Auto-Halle
nur Felder seiner Halle; AUTO-vorverteilte Spiele werden zudem ohne
Vorbereitungs-Aufruf vergeben (die Vorverteilung ersetzt die
Aufruf-Pflicht). BTP-Ort und Aufruf-Halle binden bewusst nicht hart.

**Das Messwerkzeug** dafür liegt in `tests/btp_location_probe.rs`: Es zählt
gegen ein laufendes BTP, welche Felder an Matches vorkommen, und zeigt
alles Ortsverdächtige. So lässt sich für jedes neue Turnier in Sekunden
klären, womit man es zu tun hat.

#### Schreibversuch gemessen (10.08.2026)

Der Lesebefund oben klärt nur, ob BTP eine `LocationID` **liefert** — nicht,
ob sie sich auch **setzen** lässt. Probe dazu: `tests/btp_location_probe.rs`,
Test `does_btp_accept_a_location_write_for_a_scheduled_match`. Sie schickt
gegen ein laufendes Test-BTP einen minimalen `SENDUPDATE`, der an einem
angesetzten Match ausschließlich `ID, DrawID, PlanningID, LocationID`
setzt.

**Befund:** BTP beantwortet den Schreibversuch mit `Result=1` (Erfolg) —
übernimmt den Wert aber nicht. Beleg: `LocationID` VORHER `None`, Ziel `1`
gesendet, NACHHER weiterhin `None`. Alle anderen Felder (`CourtID`, `Sets`,
`Winner`, `Status`) blieben dabei unverändert; der Restore-Schritt lief
ebenfalls erfolgreich und wurde verifiziert.

**Folgerung:** Eine Spielort-Rückschreibung nach BTP ist über diese
`SENDUPDATE`-Form nicht möglich — `Match.LocationID` verhält sich wie ein
serverseitig abgeleitetes, nur lesbares Feld. Allgemeiner gilt: `Result=1`
ist bei einem unbekannten Feld kein verlässliches Erfolgssignal — jeder
künftige Schreibpfad muss den Wert zur Kontrolle zurücklesen.

**Varianten-Matrix gemessen (11.08.2026, Test-BTP „TEST Köpi-Cup"):**
Die Messung oben deckte nur die minimale Form ab; drei weitere Formen
wurden daraufhin geprüft (`which_location_write_variant_sticks` in
`tests/btp_location_probe.rs`, wiederholbar gegen jedes Test-BTP):

| Variante | Ergebnis |
|---|---|
| LocationID **mit gespiegelter `PlannedTime`** (BTPs Ansetzungs-Dialog pflegt Zeit + Ort zusammen) | `Result=1`, still ignoriert |
| **Voller Match-Knoten gespiegelt** (ohne `Status`), nur LocationID ersetzt | `Result=1`, still ignoriert |
| LocationID **als String** (BTP typisiert gemischt) | `Result=1`, still ignoriert |

Alle Restores verifiziert, keine Nebenwirkungen. Zusammen mit der
Minimal-Form sind damit **vier** Schreibformen ausgeschlossen — und das,
obwohl `CourtID` in exakt derselben Knotenform nachweislich ankommt.

**Auch der „Feld-Trick" scheitert (gemessen 11.08.2026):** Die Idee war,
ein Feld zuzuweisen (das kommt an, und am Feld hängt die Halle) und es
danach wieder zu entfernen — in der Hoffnung, die abgeleitete
`Match.LocationID` bliebe stehen. Messung
(`does_assign_then_free_leave_the_location_behind`, ebenda): Die
Zuweisung setzt **gar keine** `Match.LocationID` — selbst während das
Spiel mit `CourtID` und Status `OnCourt` auf dem Feld steht, bleibt sie
leer; nach voller wie halber Freigabe ebenso. `Match.LocationID` wird
also **nicht** vom Feld abgeleitet, sondern kommt ausschließlich aus
BTPs eigener Spielort-Planung (die „Spielort"-Spalte). Es gibt auf dem
Draht nichts, das kleben bleiben könnte.

**Selbst die letilo/bts-Schreibform scheitert (gemessen 11.08.2026).**
Der Vorgänger `letilo/bts` (Branch `feat/multilocation`,
`btp_proto.js` `update_request`) schreibt `Match.LocationID` **zusammen
mit `Status`, `Highlight` und `DisplayOrder`** — der vollen
Planungsraster-Identität, die alle vier Proben oben wegließen. Diese
fünfte Form 1:1 nachgebaut
(`location_write_full_planning_node_like_letilo`): `Result=1`, aber
`LocationID` bleibt `None` — still ignoriert, Status verifiziert
zurückgestellt. **Wichtig:** letilo verlässt sich dort auf `Result=1`
als Erfolg und markiert das Match als synchronisiert — bemerkt also gar
nicht, dass BTP den Ort verwirft. Der Vorgänger „konnte" den
Spielort-Rücksync also nur scheinbar; tatsächlich ist er nie angekommen.

Der Wire-Weg ist damit **vollständig ausgereizt** (fünf Schreibformen +
Feld-Trick, alle still verworfen, während `CourtID` im selben Knoten
ankommt): `Match.LocationID` ist über den Connector **nur lesbar**. Was
bleibt: Spielort-Pflege in BTP selbst (bts-light liest sie bereits
automatisch), eine Messung gegen eine neuere BTP-Version (Proben
wiederverwendbar) oder eine Anfrage an Visual Reality, das Feld im
Connector schreibbar zu machen. Deshalb bleibt die Hallen-Festlegung in
TL-Web (`TlAction::SetHall`) bewusst host-lokal (bts-light + Liveticker)
statt nach BTP zurückzuschreiben.

### Officials: Struktur & Schreibweg (gemessen 13.08.2026)

Messgrundlage für das [Schiedsrichtermanagement](features/schiedsrichter-management.md)
(Probe: `tests/btp_officials_probe.rs`, Test-BTP „TEST Köpi-Cup" mit drei
gepflegten Schiedsrichtern; ADR
[0021](adr/0021-officials-ruecksync-eigenstaendiger-write.md)):

- **Struktur:** `Officials > Official{ID, Name, FirstName, Country}` —
  **kein Verein/ClubID** auf dem Draht, auch nachdem in BTP am
  Schiedsrichter gepflegt wurde (nur `Country` kam hinzu; BTP lässt leere
  Felder generell weg). Der Verein eines Schiedsrichters muss also in
  bts-light gepflegt werden.
- **Semantik:** `Match.Official1ID` = Schiedsrichter, `Match.Official2ID`
  = Aufschlagrichter (am Testturnier gegen die BTP-Maske verifiziert).
  Beide Felder erscheinen nur, wenn gepflegt.
- **Schreibweg — anders als `LocationID` funktioniert er:** Ein
  `SENDUPDATE` mit `Match{ID, DrawID, PlanningID, Official1ID,
  Official2ID}` (bewusst **ohne `Status`**, Check-in-Bits-Falle) wird
  **übernommen** — eigenständig (V1) genauso wie eingebettet in die
  Feldzuweisungs-Form mit `CourtID` + `Courts`-Block (V2). Löschen per
  Wert `0`. Keine Nebenwirkungen an `CourtID`/`Sets`/`Winner`/`Status`;
  Restores verifiziert. **Gilt nur für Spiele ohne Feld** — an einem Spiel
  mit Feld löscht ein Officials-Write ohne bzw. mit falscher `CourtID` das
  Feld (Messung 09.11.2026, nächster Punkt).
- **CourtID im Officials-Write ist verbindlich (Messung 09.11.2026,
  `tests/btp_officials_ohne_feld_probe.rs`, Testturnier, BTP lokal):**

  | Fall | Ergebnis |
  |---|---|
  | 1 `CourtID 0` an einem Spiel ohne Feld | Officials übernommen, Feld bleibt leer |
  | 2 Feld vergeben, sofort danach `CourtID 0` | **Feld gelöscht** |
  | 3 Feld vergeben, sofort danach ohne `CourtID`-Element | **Feld gelöscht** |
  | 4 Löschen mit `0`, Spiel ohne Feld | gelöscht |
  | K1 nur Feld vergeben | Feld steht |
  | K2 Feld steht bestätigt, dann `CourtID 0` | **Feld gelöscht** |
  | K3 Feld steht bestätigt, dann ohne `CourtID` | **Feld gelöscht** |
  | K4 Feld steht, dann mit der richtigen `CourtID` | Feld bleibt |

  Es ist **kein Wettlauf**: BTP setzt bei jedem Officials-Write die
  CourtID auf den Wert im Write, ein fehlendes Element zählt wie `0`. Ein
  Write darf deshalb nur eine CourtID tragen, die BTP **jetzt** zeigt.
  `write_officials_to_btp` liest seit v0.9.367 unmittelbar vor dem Write
  frisch und setzt die CourtID daraus ein (`sync::feld_aus_frischem_stand`);
  Spiele mit gerade laufender eigener Feldvergabe (`reserved_courts`,
  **nach** dem Lesen genommen) und in BTP inzwischen umgeteilte Spiele
  bleiben bis zum nächsten Zyklus liegen. Restfenster: eine Hand-Vergabe in
  BTP, die BTP beim frischen Lesen noch nicht zeigt (asynchrone Übernahme,
  siehe unten).
- **Gleiche Form, offener Pfad:** Ergebnis-Writes ohne Feldfreigabe
  (`update_request` mit `free_court_id: None`, z. B. kampflos aus TL-Web
  und Desktop sowie der Wiederholungspfad in `sync.rs`) tragen `Official*`,
  aber keine `CourtID`. Stand das Spiel doch auf einem Feld, verliert BTP
  danach den Spielort. Folge gering (Spiel ist beendet), Roadmap-Punkt.
- **Asynchrone Übernahme:** Die Antwort ist sofort `Result=1`, aber ein
  unmittelbar folgender `SENDTOURNAMENTINFO` zeigt noch den alten Stand;
  nach ≤1 s steht der neue Wert. Schreibpfade müssen also tolerant
  zurücklesen (Poll statt Einmal-Check) — die erste Messfassung ohne
  Poll-Schleife hatte deshalb fälschlich „ignoriert" gemeldet.

bts-light liest die Officials seither: `BtpOfficial` +
`BtpSnapshot::officials` (`official_list`, fehlender Container ⇒ leere
Liste) und `BtpMatch::official1_id`/`official2_id` (0 gilt als „nicht
gesetzt", wie bei `LocationID`) in
[`btp/model.rs`](../src-tauri/src/btp/model.rs).

### Die Reihenfolge der angesetzten Spiele

**Seit 30.10.2026 (v0.9.317): `PlannedTime → DisplayOrder → DrawID →
MatchNr → ID`.** Gemessen am „Liveticker Test Turnier" gegen die
BTP-Ansicht **„Spiele – Angesetzt"** und gegen die TP-Datei:

- `DisplayOrder` im Protokoll ist `PlayerMatch.matchorder` in der Datei.
  Es ist die Reihenfolge **innerhalb eines Zeitfensters**, die BTP in der
  Liste zeigt. Jedes Zeitfenster zählt neu ab 1 (10:20: XD #13/#14/#15 =
  1/2/3, HE-A Gruppe E = 13/14). Die BTP-Liste folgt dem in allen
  Zeitfenstern des Testturniers Position für Position.
- **Ohne Wert (0) steht ein Spiel in BTP vor den geordneten seines
  Zeitfensters, nicht dahinter.** Das Modell macht aus 0 `None`, der
  Sortierschlüssel wieder 0.
- Bei gleichem `DisplayOrder` (praktisch: alle 0) entscheiden wie bisher
  Auslosung und Spielnummer. Wie BTP selbst unter lauter Nullen ordnet, ist
  nur für gerufene Spiele gesehen (dort nach Feld). Für die Warteliste ist
  es nicht gemessen, die Auslosung bleibt die Annahme aus der Messung von
  2026.
- Die TP-Datei kennt außerdem die Tabellen `OrderOfPlay`/`OrderOfPlayItem`
  (Druck-Spielplan) und `tournamentschedule`. In den untersuchten Dateien
  sind sie leer oder tragen keine Reihenfolge, die das Protokoll nicht schon
  liefert. Der Weg über die Datei ist für die Reihenfolge also unnötig.

Der Rest dieses Abschnitts ist die Vorgeschichte.

**`PlannedTime` + Auslosung (`DrawID`) ergeben zusammen die gedruckte
Spielliste.** Beides ist nötig, und beides war lange falsch bzw. gar nicht
ausgewertet:

- **`PlannedTime` ist ein `ITEM` vom Typ `DateTime`**, dessen Wert der
  Knoten `<DATETIME Y="2027" MM="2" D="5" H="9" M="0" …/>` ist — Attribute,
  keine Kind-Knoten, und die Kurznamen `D`/`H`/`M` statt `Day`/`Hour`/
  `Minute`. Wer nach Kind-Knoten sucht, findet **nie** etwas und hält jedes
  Turnier für unangesetzt.
- **Alle Spiele eines Zeitfensters tragen dieselbe Zeit** — ein ganzer
  Vormittag steht auf 9:00. Die Reihenfolge *innerhalb* des Fensters gibt
  die Auslosung (`DrawID`) vor, dann die Spielnummer. Ohne einen der beiden
  Schlüssel läuft die reine Spielnummer quer: Aus der gedruckten Liste
  (Nr 2, 6, 2, 6 …) wird „erst alle Nummer 2, dann alle Nummer 6".
- **`PlannedTime` ist Wandzeit des Turnier-PCs, keine UTC.** Die eine
  Umrechnung nach Unix-ms ist `btp/model.rs` `planned_time_unix_ms`
  (lokale Zone des Rechners, `None` bei mehrdeutiger Zeit in der
  Zeitumstellung). Zwei Abnehmer teilen sie: der Liveticker-Spielplan
  (`planned_ts`) und der TL-Zustand (Abweichung des Starts an beendeten
  Spielen, Spec `tl-zeitplan`). Für die Anzeige der Uhrzeit rechnet niemand
  um — die Seite liest die Ziffern.
- **Bis 09.08.2026 stand hier `DisplayOrder`** statt `DrawID`. Gemessen an
  einem echten Turnier trugen aber nur rund 10 % der Spiele einen Wert — die
  ohne landeten hinter allen anderen, das erste Spiel des Tages stand
  plötzlich an fünfter Stelle. `DrawID` ist an jedem Match gesetzt und
  reproduziert dieselbe Reihenfolge zuverlässig. *(Nachtrag 30.10.2026: Das
  Problem war nicht `DisplayOrder` selbst, sondern dass Spiele **ohne** Wert
  hinten statt vorn einsortiert wurden. Seit v0.9.317 steht `DisplayOrder`
  wieder vor der Auslosung, siehe oben.)*

Belegt an einem echten Turnier (878 Paarungen, 759 davon angesetzt): Die
Sortierung `PlannedTime → DrawID → MatchNr → ID` reproduziert die aus BTP
exportierte Spielliste **Position für Position**.

Implementierung: `parse_planned_time` in
[model.rs](../src-tauri/src/btp/model.rs), `sort_key`/`sort_key_parts` in
[assign.rs](../src-tauri/src/tablet/assign.rs).

**Diese eine Definition gilt überall**, wo Spiele in eine Reihenfolge
kommen — sonst zeigt jede Ansicht eine andere „nächste Begegnung", und
niemand weiß mehr, welche stimmt:

| Wo | Über |
|---|---|
| Automatische Feldvergabe | `sync.rs` → `assign::resolve_and_sort_key` |
| Turnierleitungs-Oberfläche (Warteliste) | `tablet/tl.rs` → `assign::resolve_and_sort_key` |
| Vorbereitungs-Kandidaten (Desktop) | `commands.rs` → `assign::resolve_and_sort_key` |
| Vorbereitungs-Kandidaten (Tablet/Monitor) | `tablet/server.rs` → `assign::resolve_and_sort_key` |
| **Liveticker „anstehende Spiele"** | `badhub/payload.rs` → `assign::resolve_and_sort_key` |

Der Liveticker sortierte bis 12.08.2026 **allein nach Spielnummer** — die
Ansicht mit den meisten Augen zeigte damit eine Reihenfolge, die im
Turnierplan nirgends stand. Bei nur 15 Einträgen konnten die tatsächlich
nächsten Spiele sogar ganz herausfallen.

**Seit 14.08.2026 (Spec `spielliste-manuelle-reihenfolge`, ADR 0023)**
kennt jede der fünf Stellen zusätzlich einen **manuellen Präfix** — seit
15.08.2026 **hallenübergreifend** statt je Halle getrennt (ADR 0026, löst
die Hallen-Frage von ADR 0023 ab). `assign::resolve_and_sort_key` bündelt
Hallen-Auflösung (`assign::hall_for_match`, weiterhin nötig für die
Anzeige) + globalen Präfix-Rang-Nachschlag
(`tablet/queue_order.rs::QueueOrderStore::rank`) +
`assign::sort_key_with_manual_order` zu **einem** verpflichtenden Helfer —
genau der Punkt, den diese Tabelle seit jeher schützen soll. Ein
Cross-Site-Regressionstest (`tests/queue_order_consistency.rs`, inkl.
Zwei-Hallen-Szenario) vergleicht TL-Web, Desktop und Liveticker
gegeneinander. `DisplayOrder` selbst lässt sich **nicht** nach BTP
zurückschreiben (siehe Abschnitt weiter unten) — die manuelle Reihenfolge
bleibt daher rein host-lokal.

**Gerufene Spiele** (seit v0.9.347, ADR 0077): Unter ihnen entscheidet der
**Aufruf-Rang**, die Position in der Aufrufliste (`MeetingpointStore.calls`).
`sort_key_with_manual_order` nimmt dafür `call_rank: Option<usize>` statt
eines bloßen `called: bool`. Der Schlüssel ist `(nicht gerufen, Aufruf-Rang,
Präfix-Rang, PlannedTime, DisplayOrder, DrawID, Spielnummer, ID)`. Ein Aufruf
nimmt das Spiel aus dem Präfix. Für den Liveticker stempelt
`apply_preparation_calls` den Rang als `BtpMatch.preparation_call_rank`. Damit
folgen alle Sortierstellen derselben Ordnung wie `build_prepared_list` (der
Cloud-Vorbereitungsmonitor), der schon immer die Aufrufreihenfolge zeigte.

### `DisplayOrder` zurückschreiben — geht nicht

Gemessen am 14.08.2026 (`btp_displayorder_probe.rs`,
`does_btp_accept_a_displayorder_write_for_a_scheduled_match`): Ein
`SENDUPDATE`, der an einem angesetzten, noch nicht zugewiesenen Match
ausschließlich `ID, DrawID, PlanningID, DisplayOrder` schreibt, liefert
`Result=1` — aber der nachfolgende Snapshot zeigt weiterhin den alten
Wert. **Stiller No-Op, exakt dasselbe Verhalten wie bei `LocationID`**
(siehe oben). Eine manuelle Spiel-Reihenfolge lässt sich also **nicht**
nach BTP zurückschreiben; sie kann nur lokal in bts-light geführt und den
fünf Sortier-Stellen aus der Tabelle oben vorgeschaltet werden.

**Player:** `ID`, `Firstname`, `Lastname`, `Asianname` (wenn gesetzt → Anzeige
`NACHNAME Vorname`), `Country` (Nationalität), `GenderID` (1 = m, 2 = w),
`MemberID` (Lizenznummer, Format `08-012002`), `ClubID` (→ `Clubs`),
`CheckedIn`/`FirstCheckIn` (Bool), `LastTimeOnCourt` (DateTime).

`MemberID` und `ClubID` sind **optional** und in vielen Turnieren leer (im
Fixture-Mitschnitt fehlen beide) — Auswertungen dürfen sich nicht darauf
verlassen. `CheckedIn`/`FirstCheckIn` hängen **am Spieler und gelten
turnierweit**; sie können „in Klasse A anwesend, in Klasse B noch nicht" nicht
abbilden (siehe [features/spieler-check-in.md](features/spieler-check-in.md)).
Kein Geburtsjahr auslesen oder speichern — Projektregel.

**Court:** `ID`, `Name`, `LocationID` (→ `Location`, ordnet das Feld einer
Halle/einem Standort zu), `MatchID`, `SortOrder` (BTP-Sortierreihenfolge).

**Location:** `ID`, `Name`. Bei Ein-Hallen-Turnieren genau eine („Main
Location"); bei mehreren Hallen je ein Eintrag, `Court.LocationID` zeigt
auf den jeweiligen.

**Official:** `ID`, `Name`, `FirstName` (Schreibweise weicht von Player ab),
`Country`. **Mehr nicht** — insbesondere keine `ClubID` (gemessen
13.08.2026, siehe „Officials: Struktur & Schreibweg"). Am Match:
`Official1ID` = Schiedsrichter, `Official2ID` = Aufschlagrichter.

**Event:** `ID`, `Name`, `GameTypeID` (1 = Einzel, 2 = Doppel),
`GenderID` (1 = Herren, 2 = Damen, 3 = Mixed).
**Stage:** `ID`, `Name`, `EventID`, **`StageType`**, `DisplayOrder`. Der
`StageType` ist der stabile Schlüssel (der Name ist frei benennbar) —
gemessen an beiden Turnier-Mitschnitten: **1 = Hauptfeld,
2 = Qualifikation, 8 = Playoff, 9998 = Reserve, 9999 = Ausschließen**.
Der Hauptfeld-Filter der Check-In-Meldeliste hängt daran
(`non_main_stage_entries()` in [`btp/model.rs`](../src-tauri/src/btp/model.rs),
[docs/spieler-check-in.md](spieler-check-in.md)).
**Draw:** `ID`, `Name`, `EventID`, `StageID`, `DrawTypeID`, `DrawSize`,
`Position`, `DisplayOrder` u. a. — über `StageID` hängt der Draw an seiner
Stage.
**Entry:** `ID`, **`EventID`**, `Player1ID`, `Player2ID` (zweiter Spieler nur
bei Doppel). Eine `StageID` am Entry wurde in den Mitschnitten (nur
Hauptfeld-Meldungen) **nie beobachtet**; da BTP leere Felder generell
weglässt, ist offen, ob sie bei Reserve-/Quali-Meldungen erscheint — der
Parser liest sie opportunistisch (s. o.).

> **`Entry.EventID` ist die Meldeliste.** Ein `Entry` kennt seine Klasse
> **direkt** — unabhängig davon, ob für sie schon eine Auslosung existiert.
> Wer die Teilnehmer einer Klasse **vor** der Auslosung braucht, geht also
> `Entries → Entry.EventID → Event`, **nicht** über die Slot-Kette unten
> (die setzt Matches voraus). Belegt am Mitschnitt
> `tests/fixtures/btp-tournament-2halls.bin`. Der Parser
> ([`btp/model.rs`](../src-tauri/src/btp/model.rs) `entry_map`) wertet heute
> nur `EntryID → PlayerIDs` aus und verwirft die `EventID` — für die
> Teilnehmer-Auflösung eines Matches reicht das, für eine Meldeliste nicht.
**Team:** `ID`, `Name`.

Die **Disziplin** eines Matches ergibt sich aus dem Event seines Draws:
`Match.DrawID → Draw.EventID → Event{GameTypeID, GenderID}`. Der Draw-Name
allein (z. B. „Gruppe A") trägt sie nicht.

**Rückfall auf den Namen** (seit v0.9.297, `Discipline::resolve`): Liefert
das Event eine `GenderID` außerhalb 1–3 — so bei einem DBV-Jugendturnier
10/2026 („JE U15", „MD U17"; der genaue Wert ist ungemessen) —, wird die
Disziplin aus Event- und dann Draw-Namen gelesen (JE → Herreneinzel-Schlüssel
`mens_singles` usw.; die Jugend-Benennung macht `src/io/disziplinName.mjs` an
der Klasse „U"+Zahl fest). Seit v0.9.307 auch englisch: MS, WS, WD, XD, MIX;
**MD** gilt als Herrendoppel, wenn das Turnier irgendwo MS/WS/WD/XD benutzt
(`englisches_schema`), sonst als Mädchendoppel.

## Score

Satz-Ergebnisse hängen am Match unter `Sets`:

```
Match.Sets → GROUP "Sets" mit N × GROUP "Set"
jedes Set  → ITEM "T1" (Integer), ITEM "T2" (Integer)
```

`T1`/`T2` = Punkte von Seite 1/2 in diesem Satz. Reihenfolge = Spielreihenfolge.
Kein Satz-Sieger-Flag – wird aus den Punkten abgeleitet. `Winner` (1/2) ist ein
separates Match-Feld.

## Teilnehmer-Auflösung (From → Slot → Entry → Player)

`Matches` enthält zweierlei Einträge:

- **Teilnehmer-Slots** – tragen `PlanningID` + `EntryID`, aber kein
  `IsMatch=true`. Sie ordnen einer Planungsposition einen `Entry` zu.
- **Echte Paarungen** – tragen `IsMatch=true` und verweisen über
  `From1`/`From2` auf die `PlanningID` zweier Slots. Jede Round-Robin-Paarung
  taucht zusätzlich gespiegelt (ohne `IsMatch`) auf; diese Spiegel werden
  verworfen.

Auflösungskette einer Paarung:

```
Match.From1 → Slot.PlanningID → Slot.EntryID → Entry.Player{1,2}ID → Player
```

**Wichtig – PlanningIDs sind nur pro Draw eindeutig.** BTP vergibt in jedem
Draw dieselben Slot-PlanningIDs (1000, 2000, 3000 …). Der Slot-Lookup muss
daher mit `(DrawID, PlanningID)` geschlüsselt werden; `From1`/`From2` zeigen
immer auf einen Slot im selben Draw wie das Match. Ein globaler, nur über
`PlanningID` geschlüsselter Lookup lässt Slots verschiedener Draws
kollidieren – Folge: Paarungen lösen zu fremden Spielern auf ("Hilde gegen
Hilde"). In einem 116-Draw-Turnier waren so 95 % aller Teilnehmer falsch.

In einem KO-Draw bekommt eine beendete Paarung selbst eine `EntryID` (den
Sieger) zugewiesen und wirkt damit als Feeder-Slot für die nächste Runde –
derselbe `(DrawID, PlanningID)`-Lookup deckt das mit ab.

### Setzplatz einer Spielseite (seit v0.9.298)

Die Setzung steht an `StageEntry.Seed1`/`Seed2` (Messung 12.10.2026,
`tests/btp_seed_probe.rs`) — **je Stage**, nicht je Meldung. `btp/model.rs`
löst sie einmal je Snapshot auf (`SeedIndex`, ADR 0059):

1. Ein offener Platz (`entry_id == 0`) hat keine Setzung.
2. Sonst gilt die Setzung der Meldung an der Stage des Draws
   (`Draw.StageID`) des Spiels.
3. Fehlt sie dort, gilt die Setzung der Meldung an der Stage mit
   `StageType 1` (Hauptfeld) — z. B. ein Playoff-Eintrag ohne eigene Setzung.

Die Meldung selbst (`BtpEntry.seed`, Check-In) trägt nur die
Hauptfeld-Setzung. Formatiert wird an genau einer Stelle,
`model::seed_text`: Werte ≤ 0 gelten als fehlend, nur `Seed2` zeigt diesen
Wert, gleiche Werte zeigen eine Zahl, eine Spanne steht aufsteigend als
„3/4". Die Abnehmer setzen nur noch die Klammern.

### Rückwärts: das Vorspiel eines offenen Platzes finden

Für die Anzeige noch offener Paarungen (Spec
[features/tl-offene-paarungen.md](features/tl-offene-paarungen.md)) wird die
Kette **andersherum** gelesen: Zu einem offenen Platz sucht man das Spiel,
dessen Ausgang ihn füllen wird.

```
Match.From1 (Slot-PlanningID) → Spiel o mit o.planning_id == From1
                                 UND o.draw_id == Match.DrawID
```

Die Draw-Bindung ist auch hier zwingend — ohne sie trifft man Spiele fremder
Auslosungen. `correction_blocker` in `tablet/tl.rs` nutzt dieselbe Kante in
Gegenrichtung (Nachfolger statt Vorgänger).

**Welche Seite den Platz füllt, sagt BTP nicht.** In einem normalen KO-Baum ist
es der Sieger, bei Platzierungsspielen („3/4") der Verlierer. Deshalb wird der
Rückfalltext neutral als „aus Spiel *Nr*" formuliert, nie als „Sieger aus".

**Nicht jeder offene Platz hat ein Vorspiel.** Setzplätze, Freilose und
Speisungen über Draw-Grenzen (`StageEntries`, etwa Gruppen-Qualifikanten für
einen KO-Draw) laufen ins Leere — dort bleibt nur „noch offen".

**Messung am Mitschnitt** (`tests/fixtures/btp-tournament-2halls.bin`,
Test `der_mitschnitt_sagt_wie_viele_spiele_mit_offenem_platz_btp_liefert`,
30.08.2026):

| | |
|---|---|
| Paarungen mit `IsMatch=true` | 36 |
| davon mit mindestens einem offenen Platz | 22 |
| offene Plätze mit auffindbarem Vorspiel | 8 |
| offene Plätze **ohne** Vorspiel | 34 |
| Plätze mit gesetzter `EntryID`, aber unauflösbaren Namen | 0 |
| offene Plätze an bereits entschiedenen Spielen | **0** |

Die letzte Zeile ist die wichtige: Es gibt **keine** Spiele, die BTP mit
offenem Platz als beendet führt — also keine Freilos-Zeilen, die sich nie
füllen. Die Übermacht der Plätze ohne Vorspiel (34 zu 8) ist dagegen ein
Artefakt dieses Mini-Turniers: Fünf Spieler, neun Auslosungen, KO-Draws, die
aus Gruppen gespeist werden. In einem Turnier mit echten KO-Bäumen wächst der
Anteil auflösbarer Plätze mit jeder Runde.

## Schreiben: SENDUPDATE

> **„BTP nur lesen“ (seit v0.9.481, Spec `btp-nur-lesen`):** Steht der Schalter
> `btp_nur_lesen` (Quelle BTP), lehnen alle fünf Schreib-Weichen in
> `quelle/mod.rs` (`write_result_to_btp`, `write_result_settled`,
> `write_courts_to_btp`, `write_officials_to_btp`, `write_highlight_to_btp`)
> sofort ab — **vor** dem `LOGIN`, es wird kein Socket geöffnet. Gelesen wird
> weiter per `SENDTOURNAMENTINFO` im 5-s-Takt; das ist eine Anfrage ohne
> Anmeldung und ohne Zustand in BTP. `schreiben_moeglich`/`nachschub_moeglich`
> sind dann falsch: Auto-Vergabe, Schiedsrichter-Abgleich, Aufrufmarke (P1)
> und Nachschub-Queue laufen gar nicht erst an. Für ein zweites Programm, das
> selbst in BTP schreibt (fremdes Livescoring), ist bts-light damit ein
> reiner Leser.

`SENDUPDATE` schreibt ein Match-Ergebnis zurück nach BTP – die Grundlage
für den digitalen Spielzettel (Tablet → bts-light → BTP).

Die Schreibwege (`write_result_to_btp`, `write_courts_to_btp`,
`write_officials_to_btp`, `write_highlight_to_btp`, `write_result_settled`)
liegen seit v0.9.448 in `src-tauri/src/quelle/btp.rs` (BTP als eine von zwei
Turnierquellen, [features/turnierquelle.md](features/turnierquelle.md)).
Seit v0.9.449 rufen alle Aufrufer sie über die Weichen in `quelle/mod.rs` auf:
bei Quelle BTP unverändert derselbe Aufruf, bei Quelle badhub geht nichts an
BTP (Schreibsperre bis Paket L3).

Request-Aufbau (zusätzlich zum Nachrichten-Skelett):

```
Action  { ID: "SENDUPDATE", Unicode: <session-key> [, Password: <pw>] }
Update {
  Tournament {
    Courts {                        (nur bei Tablet-Ergebnis: Feldfreigabe)
      Court { ID: <BTP-Court-ID> }  (Court OHNE MatchID = Feld frei)
    }
    Matches {                       (bei Liga stattdessen PlayerMatches)
      Match {
        ID:          <BTP-Match-ID>
        Sets { Set { T1, T2 } ... } (ein Set-Knoten je Satz, Spielreihenfolge)
        Winner:      1 | 2
        ScoreStatus: 0              (0 = regulär; 1/2/3 = Walkover/Aufgabe/Disq.)
        Duration:    <Minuten>      (Spieldauer seit dem 1. Aufruf, ganze Minuten)
        Status:      0
        CourtID:     <BTP-Court-ID> (das ECHTE Feld bleibt am Match — s. u.)
        DrawID:      <Draw des Matches>
        PlanningID:  <Planungsposition im Draw>
        Official1ID: <SR-ID>         (nur bei Schiedsrichter-Betrieb — s. u.)
        Official2ID: <AR-ID>
      }
    }
    Players {                       (nur bei Tablet-Ergebnis: Spielende je Spieler)
      Player {
        ID:              <BTP-Player-ID>
        LastTimeOnCourt: <DateTime, lokale Uhrzeit des Spielendes>
        CheckedIn:       false      (Spieler wieder für die Planung verfügbar)
      }
    }
  }
}
```

- Das Match wird über `ID` + `DrawID` + `PlanningID` adressiert.
- `Sets` enthält je Satz einen `Set`-Knoten mit `T1`/`T2` (Punkte Team 1/2).
- **`CourtID` bleibt das echte Feld** (seit v0.9.147): BTP zeigt so am
  beendeten Spiel, WO es lief. Die Freigabe des Felds übernimmt allein der
  `Courts`-Block (Court ohne MatchID = frei) — genau wie im Original-BTS
  (letilo-bts `btp_proto.js`). `CourtID: 0` zu schreiben (so der frühere
  Stand) löschte die Feld-Info am Match (Tilo-Feedback 18.07.2026).
- **`Duration`** ist die **Bruttozeit** (Spec
  [`features/spielzeiten-prognose.md`](features/spielzeiten-prognose.md)):
  erste Feldzuweisung des Matches bis zum Ergebnis-Eingang, in ganzen
  Minuten. Quelle ist seit ADR 0027 der persistente Zeiten-Store
  (`match-times.json`) — die Dauer überlebt damit App-Neustart und
  Feldwechsel; `on_court_since` (RAM) bleibt nur Fallback, solange der
  erste Sync-Poll noch nicht gestempelt hat. Auch das manuelle
  Backend-Ergebnis und die TL-Web-Wertung senden so eine echte Dauer
  (früher 0). 0 nur noch, wenn wirklich kein Startzeitpunkt bekannt ist —
  und **bewusst immer 0 beim Walkover** (kampflos wurde nicht gespielt).
- **`Players`-Block = Spielende-Uhrzeit:** BTP kennt kein „Spielende" am
  Match — Tilos Mechanismus setzt je Spieler `LastTimeOnCourt` (lokale
  Uhrzeit) und `CheckedIn: false` (wieder einplanbar). Entfällt beim
  Walkover aus der Turnierleitung (niemand stand auf dem Feld) und für
  Spieler ohne bekannte BTP-PlayerID.
- Antwort wie beim Login: `Action.ID = "REPLY"`, Erfolg bei
  `Action.Result == 1`.
- Jeder `SENDUPDATE` läuft über eine eigene, frische TCP-Verbindung.

> ⚠️ **`Status` niemals aus dem Ergebnis-Request entfernen.** Ohne dieses
> Feld schließt BTP das Match **nicht** ab: Die Sätze sind nach Doppelklick
> sichtbar, aber die Turnierleitung muss je Spiel manuell den Sieger wählen
> und speichern (Live-Befund Zwei-Hallen-Turnier 17.07.2026). Das
> Original-BTS schreibt `Status` in jedem Ergebnis-Update mit
> (letilo-bts `btp_proto.js`). Regressionsgeschichte: v0.9.103 entfernte
> `Status` zu Recht aus der **Feldzuweisung** (`court_assign_request`,
> Check-in-Bits der Spieler) — und versehentlich auch hier.
>
> **Ergebnis + Feldfreigabe = EIN Request** (seit dem Fix): Der frühere
> zweite SENDUPDATE mit „nacktem" Match-Knoten (nur `ID`+`CourtID=0`)
> konnte das gerade geschriebene Ergebnis wieder entwerten. Bei Walkover
> aus der Turnierleitung (`free_court_id = None`) entfallen `Courts`-Block
> und `CourtID`.

> ⚠️ **`Official1ID`/`Official2ID` niemals aus dem Ergebnis-Request weglassen,
> sobald Schiedsrichter-Betrieb läuft** (Live-Befund 14.08.2026, dieselbe
> Fehlerklasse wie `Status` oben). Ohne dieses Feld löschte BTP die
> Schiedsrichter-Besetzung eines Matches bei **jedem** Ergebnis-Eintrag —
> egal ob die Zuweisung Sekunden oder über eine Stunde alt war. Fix:
> `MatchUpdate::officials` reassertiert die aktuell bekannte Besetzung
> (BTP-Wert gewinnt, sonst lokale Zuweisung, sonst explizit `(0, 0)`) in
> jedem Ergebnis-Write. `None` nur ohne Schiedsrichter-Betrieb — dann bleibt
> der Request unverändert zum Bestand. Details:
> [schiedsrichter-management.md](schiedsrichter-management.md#ergebnis-write-löschte-die-besetzung-live-befund-14082026-fortsetzung).

### `Match.Highlight` — Zeilenfarbe und Vorbereitungs-Aufruf (P1)

**Was das Feld ist (gemessen 05.09.2026, `tests/btp_highlight_probe.rs`):**
BTPs Kontextmenü „Hervorheben" — sechs Farben plus „keine". Der Wert ist ein
**Index**, kein Farbwert; jedes `Match` trägt das Feld (Archiv-Mitschnitte:
überall `0`). Zuordnung per Pixelmessung am Planer:

| Wert | Farbe | Hex |
|---|---|---|
| 0 | keine | – |
| 1 | Gelb | `#FFD838` |
| 2 | Pink | `#FF79AB` |
| 3 | Orange | `#FBAD4B` |
| 4 | Blau | `#1DACE6` |
| 5 | Grün | `#5CE1B8` |
| 6 | Lila | `#C56BFF` |

bts-light liest den Wert (`BtpMatch::highlight`, Werte außerhalb 0–6 gelten
als 0) und zeigt ihn in der Turnierleitungs-Sicht (Spec
[`features/tl-zeilenfarbe.md`](features/tl-zeilenfarbe.md)).

**Schreiben:** `highlight_request` (proto.rs) schreibt `Match.Highlight` mit
einem Wert 0–6 plus Identität (`ID`/`DrawID`/`PlanningID`) — **kein**
`Status` (dieselbe Check-in-Falle wie oben) und keine Ergebnisfelder.
Gemessen: BTP antwortet `Result=1`, der Wert hält beim Nachlesen (Setzen,
Löschen, Zurücksetzen), der Planer **zeichnet die Farbe sofort** und behält
sie über eigene Bedienschritte hinweg; keine Nebenwirkung am
Check-in-`Status`.

**BTP setzt bei jedem Match-Write alle vier Planungsfelder** (Messung
09.11.2026, `tests/btp_highlight_sr_write_probe.rs`, Testturnier):
`CourtID`, `Official1ID`, `Official2ID` und `Highlight` übernimmt BTP aus dem
Knoten — ein **fehlendes Element heißt 0**. Gemessen:

| Write | ohne das Feld | mit dem Feld |
|---|---|---|
| Schiedsrichter-Write, Farbe 3 vorher | Farbe → 0 | Farbe bleibt 3 |
| Farb-Write an wartendem Spiel mit SR/AR | Besetzung → leer | Besetzung bleibt |
| Farb-Write an laufendem Spiel | Feld **und** SR → leer | Feld und SR bleiben |

Im Betrieb hieß das: Gerufene Spiele verloren ihr Gelb, sobald die Rotation
ihnen SR/AR schrieb (Feldbefund 09.11.2026), und ein Farb-Tipp im TL-Web an
einem laufenden Spiel nahm diesem Feld und Schiedsrichter. **Seit v0.9.369**
trägt deshalb

- der **Farb-Write** `CourtID` und `Official1ID/2ID`
  (`HighlightEntry.court_id`/`officials`), unmittelbar vorher frisch gelesen
  (`server.rs::write_highlight_to_btp` → `sync::planung_aus_frischem_stand`);
- der **eigenständige Schiedsrichter-Write** die Farbe
  (`MatchCourt.highlight = Some(..)`, frisch gelesen in
  `sync::feld_aus_frischem_stand`).

**Frisch gelesen heißt nicht übernommen.** BTP zeigt einen eigenen Write
beim Nachlesen erst nach **350–840 ms** (gemessen 09.11.2026, je drei
Durchgänge für Farbe und Besetzung, `how_fast_does_btp_show_own_writes`).
Im selben Sync-Lauf schreibt bts-light aber das Aufruf-Gelb und
Millisekunden später SR/AR; ein TL-Farb-Tipp kann neben einem
Schiedsrichter-Write liegen. Der zweite Write läse dann den alten Wert und
löschte den ersten. Deshalb merkt sich jeder Match-Write **vor dem Senden**
die vier Werte, die er setzt (`btp::eigene_writes`, 5 s Haltezeit, bei Fehler
zurückgenommen); beide Frisch-Lese-Helfer legen diesen Merkstand über den
gelesenen Stand. Zeigt BTP den gemerkten Stand schon, wird er sofort
verworfen; ein Ergebnis-Write verwirft ihn ebenfalls. Weil das Schreib-Gate
Writes parallel laufen lässt, reiht ein eigener Mutex
(`eigene_writes::SERIELL`) alle Match-Writes vom frischen Lesen bis zur
BTP-Antwort hintereinander — sonst lasen zwei parallele Writes (TL-Farb-Tipp
neben dem Sync-Lauf) beide den alten Stand, und der später ankommende setzte
den anderen zurück. Restfenster: Ändert jemand in BTP von Hand dasselbe
Spiel, bevor BTP unseren Write zeigt, schreibt ein folgender eigener Write
den eigenen Wert zurück.

Feldvergabe und Freigabe (`court_assign_request` mit `Courts`-Block) lassen
`Highlight` bewusst weg (`None`): Dort ist das Löschen der Aufrufmarke
gewollt. Eine **Handfarbe** geht beim Ruf aufs Feld damit ebenfalls verloren
— bekannte Grenze, siehe Roadmap.

Zwei Schreiber nutzen den Request:

- **Zeilenfarbe der Turnierleitungs-Seite** (`TlAction::SetHighlight`,
  `tl.rs::execute_highlight_action`): ein Write je Tipp, ohne
  Nachschub-Queue (ein Nachtrag Minuten später überschriebe eine inzwischen
  im Planer gewählte Farbe). Nach Erfolg legt ein 20-s-Echo
  (`TabletState::remember_highlight`) den Wert über die nächsten Snapshots,
  bis BTP ihn selbst liefert.
- **Vorbereitungs-Aufruf (P1)**: der Sync-Loop (`sync.rs`,
  `reconcile_highlights`) gleicht die Menge gerufener, noch ruf-barer Spiele
  gegen den zuletzt geschriebenen Stand ab und schreibt **nur den Diff** —
  `1` (Gelb) beim Aufruf, `0` beim Ruf aufs Feld / Rücknahme / Spielende.
  So sieht die Turnierleitung „in Vorbereitung"-Aufrufe direkt im
  BTP-Planer (Vorbild Original-BTS). **Die Handfarbe hat Vorrang
  (ADR 0056):** `1` geht nur an Spiele, die `0` tragen und nicht über die
  Web-Sicht angefasst wurden; gelöscht wird nur, wenn BTP noch `1` liefert.
  Eine andere Farbe an einem gerufenen Spiel bleibt stehen. Gelb an einem
  gerufenen Spiel gilt immer als Aufrufmarke (auch nach Sync-Neustart).
  Seit v0.9.330 überleben die Aufrufe auch einen **App-Neustart**
  (`meetingpoint.json`, ADR 0071): Das Gelb eines gerufenen Spiels wird
  danach weiter als Aufrufmarke geführt und beim Ruf aufs Feld gelöscht —
  vorher blieb es nach einem Neustart verwaist stehen.

Ein früher unerklärter Einzelfall — ein Spiel, das bts-light kurz zuvor
automatisch aufs Feld gelegt hatte, stand beim Lesen auf `1`, wurde im
Planer weiß gezeichnet und lag später ohne Farb-Write auf `0` — passt zur
Messung vom 09.11.2026: Der Zuweisungs-Write trägt kein `Highlight`, BTP
setzt es also auf 0. Unabhängig davon gilt nirgends die Annahme, eine Farbe
halte ewig — BTP ist die Wahrheit (R2).

**Voraussetzungen / Caveats:**

- BTP muss Netzwerk-Edits zulassen (Einstellung im BTP) – sonst antwortet
  es mit `Result != 1`.
- Kein Konflikt-Check: „last write wins". Ein zwischenzeitlich in BTP
  manuell geändertes Ergebnis wird überschrieben.
- Liga-Matches (`PlayerMatches`, Port 9911) sind noch nicht abgedeckt –
  sie tragen statt `DrawID`/`PlanningID` Felder wie `TeamMatchID`,
  `MatchTypeID`, `Team1Player1ID` usw.
- Implementierung: [src-tauri/src/btp/proto.rs](../src-tauri/src/btp/proto.rs)
  (`update_request`, `parse_update_response`, `MatchUpdate`).

### Ballzahl `Match.Shuttles` — gemessen 13.11.2026: „fehlt" heißt 0

BTP führt je Spiel die Zahl der verbrauchten Bälle im Feld `Shuttles`.
bts-light liest und schreibt es **noch nicht**. Geplant ist der Ballzähler am
Tablet (Spec [features/tablet-ballzaehler.md](features/tablet-ballzaehler.md),
ADR 0093): Die Zahl soll mit dem Ergebnis nach BTP gehen.

**Befund (13.11.2026, Testturnier „Liveticker Test Turnier", 245
Match-Knoten):** `Shuttles` gehört in dieselbe Klasse wie `CourtID`,
`Official1ID`/`Official2ID` und `Highlight`. BTP übernimmt es aus **jedem**
Match-Write und liest ein fehlendes Element als 0.

| Frage | Befund |
|---|---|
| Auslieferung in `SENDTOURNAMENTINFO` | An **allen** 245 Match-Knoten als `Integer`, auch bei 0 (241 Knoten mit 0, 4 mit einem Handwert). |
| `Shuttles` in einem Match-Write (Farb-Write-Form) | Angenommen, am wartenden Spiel nach 420 ms sichtbar; ebenso am laufenden Spiel. |
| Farb-Write ohne `Shuttles` | Ballzahl danach **0** — am wartenden, am laufenden und am gewerteten Spiel (sichtbar nach 317–622 ms). |
| Schiedsrichter-Write ohne `Shuttles` | Ballzahl danach **0** — in allen drei Lagen (362–682 ms). |
| Ergebnis-Write mit `Shuttles = 5` | Angenommen; Wertung und Ballzahl nach 349 ms sichtbar. |
| Zweiter Ergebnis-Write ohne `Shuttles` | Ballzahl danach **0** (ohne Marker gemessen, 3 s Wartezeit). |

**Schreibregel daraus (Zweig B der Spec), umgesetzt seit v0.9.398:** Jeder
Match-Write von bts-light trägt `Shuttles` mit dem zuletzt gelesenen Wert —
auch bei ausgeschaltetem Ballzähler. Vorher löschte schon eine Feldvergabe,
ein Farb- oder Schiedsrichter-Write eine in BTP von Hand eingetragene Zahl.

- `Shuttles` ist das fünfte Planungsfeld neben `CourtID`, `Official1ID`,
  `Official2ID` und `Highlight` (`btp::eigene_writes::Planung`): Farb- und
  Schiedsrichter-Write nehmen den Wert aus dem unmittelbar vorher frisch
  gelesenen Stand bzw. aus dem eigenen Merkstand; Feldvergabe und -freigabe
  aus dem Snapshot.
- Der Ergebnis-Write (`MatchUpdate.shuttles`) trägt die Zahl des Tablets oder
  der Turnierleitung, sonst den BTP-Wert des Spiels
  (`server::ballzahl_fuer_write`).
- Bei **0** bleibt das Element weg (`proto::push_shuttles_node`). Das ist für
  BTP gleichwertig, und die Requests eines Turniers ohne Ballzahlen bleiben
  Byte für Byte wie zuvor.

**Nebenbefund am gewerteten Spiel:** Nach dem Farb- und nach dem
Schiedsrichter-Write las das Werkzeug das gewertete Spiel **ohne Sieger**
(`Winner` nicht mehr 1/2); erst der zweite Ergebnis-Write stellte ihn wieder
her. Ein Match-Write ohne Ergebnis-Felder nimmt einem beendeten Spiel also
die Wertung — dieselbe Fehlerklasse wie der „nackte" Match-Knoten oben. Ob
dabei auch die Sätze fallen, ist nicht gemessen. Unmittelbar nach dem
Ergebnis-Write mit Feldfreigabe stand am Match noch die alte `CourtID`; nach
dem zweiten Ergebnis-Write (ohne Freigabe-Block) war sie leer.

**Folge, seit v0.9.398:** Farb- und Schiedsrichter-Writes gehen nicht mehr an
gewertete Spiele. `sync::officials_entries` überspringt sie, und
`server::ist_gewertet` filtert unmittelbar vor dem Senden noch einmal — gegen
den frisch gelesenen Stand und gegen einen eigenen Ergebnis-Write der letzten
5 s, den BTP noch nicht zeigt (`EigeneWrites::wertung_merken`). Die Besetzung
eines beendeten Spiels reist im Ergebnis-Write mit; eine Farbe an einem
gewerteten Spiel lehnt das TL-Web mit einer Meldung ab.

Der Feld-Write (`court_assign_request`) hat dieselbe Form wie der
Schiedsrichter-Write. Dass auch er den Sieger nimmt, ist **nicht gemessen**,
aber anzunehmen. Deshalb lässt bts-light beim Freigeben oder Umhängen eines
schon gewerteten Spiels den Match-Knoten weg und schickt nur den
`Courts`-Block (`commands.rs::free_court`, `tl.rs::plan_court_action`,
`write_courts_to_btp` für die 5 s nach einem eigenen Ergebnis).

**Bekannte Grenze:** Feldvergabe, Freigabe, kampflose Wertung und
Disqualifikation nehmen die Ballzahl aus dem Snapshot des letzten Polls, ein
Nachschub-Eintrag den Wert vom Einreihen. Ändert jemand die Zahl in BTP von
Hand genau dazwischen, schreibt bts-light den älteren Wert zurück — dasselbe
Fenster wie bei `CourtID`.

Das Messwerkzeug `src-tauri/tests/btp_shuttles_probe.rs` hat das am echten
BTP (Windows-PC, **Testturnier**) gemessen, in dieser Reihenfolge:

| Messung | Schreibt? | Frage |
|---|---|---|
| `does_btp_deliver_shuttles` | nein | Kommt `Shuttles` in `SENDTOURNAMENTINFO` an, mit welchem Typ, fehlt es bei 0? Vorher in BTP an einem Spiel von Hand eine Ballzahl eintragen. Nennt außerdem die Spiele auf einem Feld. |
| `does_a_waiting_match_keep_shuttles` | ja, stellt zurück | Nimmt BTP `Shuttles` in einem Match-Write an? Bleibt der Wert nach einem Farb- und einem Schiedsrichter-Write ohne `Shuttles`? Latenz bis zum Nachlesen. |
| `does_a_result_write_carry_shuttles` | **ja, wertet ein Spiel — nicht umkehrbar** | Dasselbe am laufenden Spiel, dann Ergebnis-Write mit `Shuttles`, danach Farb- und Schiedsrichter-Write am **gewerteten** Spiel und ein zweiter Ergebnis-Write ohne `Shuttles`. Läuft nur mit `BTP_SHUTTLES_MATCH=<DrawID>:<Match-ID>` eines Spiels, das auf einem Feld steht (dieselbe Adressierung wie im `SENDUPDATE`). |

```text
cargo test -p bts-light --test btp_shuttles_probe does_btp_deliver_shuttles -- --ignored --nocapture
cargo test -p bts-light --test btp_shuttles_probe does_a_waiting_match_keep_shuttles -- --ignored --nocapture
$env:BTP_SHUTTLES_MATCH = "<DrawID>:<Match-ID>"
cargo test -p bts-light --test btp_shuttles_probe does_a_result_write_carry_shuttles -- --ignored --nocapture
```

`BTP_HOST`, `BTP_PORT` und `BTP_PASSWORD` wie bei den anderen Messwerkzeugen.
Die Writes entstehen aus den echten Schreibfunktionen (`highlight_request`,
`court_assign_request`, `update_request`); `Shuttles` wird nachträglich in den
Match-Knoten gehängt.

- Jeder Folge-Write ohne `Shuttles` ändert die Zeilenfarbe auf einen Marker und
  stellt sie danach zurück. Erst wenn der Marker beim Nachlesen steht, zählt
  der Write als verarbeitet; sonst meldet das Werkzeug „nicht belegt" statt
  „bleibt".
- Während der Messung darf bts-light **nicht** gegen dasselbe BTP laufen, und
  in BTP fasst niemand das Zielspiel an.
- Bricht ein Lauf mit einer Fehlermeldung ab, können am Zielspiel eine Ballzahl
  (2, 3 oder 5) und die Marker-Farbe stehen bleiben — von Hand löschen.
- Messung 3 schreibt an ein **gewertetes** Spiel und nimmt ihm dabei
  zwischenzeitlich die Wertung (Nebenbefund oben). Jeder Stand im Protokoll
  zeigt deshalb auch den Sieger.

## Offen: Was macht BTP beim Überschreiben einer Wertung?

**Muss an einem Test-BTP beantwortet werden, bevor die Ergebnis-Korrektur in
der Turnierleitungs-Oberfläche freigeschaltet wird** (Schritt 12 der
[TL-Web-Spec](features/turnierleitung-web.md), offener Punkt 1). Bis dahin
lehnt der Host jedes `overwrite` mit „noch nicht freigeschaltet" ab.

**Warum die Frage zählt.** Eine beendete KO-Paarung bekommt selbst eine
`EntryID` — den Sieger — und wirkt damit als Feeder-Slot der nächsten Runde
(siehe oben). Der Sieger steht also **sofort** im nächsten Spiel. Eine
strenge Auslegung („Nachfolger existiert und ist besetzt → nicht
korrigierbar") hieße damit praktisch: nur im Finale und in Gruppen. Deshalb
muss man wissen, ob BTP beim Überschreiben den Baum **selbst neu rechnet**.

**Vorbefund an echten Daten (08.08.2026).** Ein Mitschnitt aus einem
laufenden Turnier („TEST Köpi-Cup", 878 echte Paarungen) zeigt: Von den
9 bereits gewerteten Spielen hatten **alle 9** ein Folgespiel im selben
Draw. Die konservative Regel sperrt die Korrektur dort also in **100 %**
der Fälle — die Sorge aus der Spec ist damit keine Theorie. Ohne das
Experiment bleibt die Ergebnis-Korrektur in der Turnierleitungs-Oberfläche
praktisch wirkungslos, und die Turnierleitung muss weiter in BTP wechseln.

### Aufbau

Ein Test-Turnier mit einem KO-Draw für vier Teilnehmer (zwei Halbfinals, ein
Finale) und einer Gruppe mit drei Teilnehmern. Namen frei erfunden — das
Turnier wird nicht veröffentlicht.

Nach **jedem** Schritt einen Mitschnitt ziehen und durchnummeriert ablegen:

```powershell
.\tools\capture-btp.ps1 -Password "<TP-Network-Passwort>"
# btp-tournament.bin wegkopieren, z. B. nach ov-1-hf1-gewertet.bin
```

### Die Versuche

| # | Handlung | Zu beobachten |
|---|---|---|
| 1 | HF1 werten (A gewinnt) | Bekommt die HF1-Paarung eine `EntryID`? Welche? Steht A im Finale? |
| 2 | HF1 **überschreiben** (B gewinnt), Finale noch **nicht** aufgerufen | Ändert sich die `EntryID` der HF1-Paarung auf B? Steht jetzt B im Finale — oder bleibt A stehen? Antwortet `SENDUPDATE` überhaupt mit `Result=1`? |
| 3 | Finale auf ein Feld legen (läuft), dann HF1 überschreiben | Wird der Baum trotzdem umgerechnet, während das Folgespiel läuft? Bleibt das Finale auf dem Feld? |
| 4 | Finale werten, dann HF1 überschreiben | Was passiert mit der Wertung des Finales? Bleibt sie stehen, wird sie verworfen, wird sie widersprüchlich? |
| 5 | In der **Gruppe** ein bereits gewertetes Spiel überschreiben | Werden `Rank`, `SetRatio`, `GameRatio` der Tabelle neu gerechnet? |
| 6 | Ein Spiel überschreiben, das in BTP von Hand geändert wurde | Bestätigt „last write wins" auch beim Überschreiben? |

Bei jedem Versuch zusätzlich festhalten: Was zeigt die **BTP-Oberfläche**
danach an — und stimmt sie mit dem überein, was über die Schnittstelle kommt?

### Zwischenstand des Experiments (08.08.2026, „TEST Köpi-Cup")

Ausgeführt über `src-tauri/tests/btp_overwrite_experiment.rs` (schreibt
per `SENDUPDATE`, wie bts-light selbst). **Gemessen:**

1. **BTP nimmt Überschreib-Requests an** — `Result=1`, keine Ablehnung.
2. **Wirken tun sie nicht immer.** Bei einem Spiel, das BTP selbst gewertet
   hatte, wechselte `Winner` von 1 auf 2. Bei einem Spiel, das derselbe
   Versuch kurz zuvor gewertet hatte, blieb `Winner` auf 1 — **trotz
   `Result=1`**. Ein Überschreiben kann also stillschweigend wirkungslos
   sein, und der Erfolgscode sagt darüber nichts.
3. **Das Folgespiel wurde nie besetzt** — auch nicht, nachdem *beide*
   Vorgänger gewertet waren: `EntryID` leer, Teilnehmerzahl 0/0. Die
   Annahme aus der Teilnehmer-Auflösung („eine beendete Paarung bekommt
   selbst eine `EntryID` und wird zum Feeder-Slot") trifft hier **nicht**
   zu.
4. Nebenbei: `ScoreStatus` verschwand nach dem Überschreiben aus der
   Antwort (`0` → Feld fehlt).

**Damit ist die Kernfrage offen.** Ob BTP den Baum neu rechnet, ließ sich
nicht messen, weil in diesem Turnier gar nichts umzurechnen war — kein
Folgespiel war je besetzt. Was noch fehlt: ein Draw, in dem BTP die
nächste Runde nachweislich füllt (also ein weiter fortgeschrittenes
Turnier oder ein Draw-Typ, bei dem die Auflösung greift), und darin die
Versuche 2 bis 4.

Befund (2) ist unabhängig davon wichtig: Eine Korrektur darf sich **nicht**
auf `Result=1` verlassen. Sie muss nachlesen, ob der Sieger wirklich
gewechselt hat, und andernfalls sagen, dass nichts geschehen ist.

### Auswertung

1. Die aussagekräftigsten Mitschnitte als Fixtures nach
   `src-tauri/tests/fixtures/` legen und mit einem Test in
   `btp_capture.rs` einfrieren — so ist das Verhalten dokumentiert, auch
   wenn kein BTP zur Hand ist.
2. Ergebnis in ein **eigenes ADR** gießen (welche Fälle die Oberfläche
   freigibt und warum), dann `plan_result_action` entsprechend öffnen.
3. Zeigt sich, dass BTP den Baum **nicht** neu rechnet, bleibt die
   Korrektur auf die Fälle beschränkt, in denen es nichts umzurechnen gibt:
   kein Nachfolger, oder Gruppen-Auslosung.

## Fehlerfälle

- **Falsches Passwort:** LOGIN liefert trotzdem `Action ID="REPLY"`, aber
  `Result != 1`.
- **`Result`** ist der generische Status-Indikator in `Action`-Antworten;
  `1` = Erfolg.
- **Verbindungsabbruch:** Socket-Error / Timeout / vorzeitiges `end`.
- **Malformed Frame:** zu wenige Bytes (`< 4`) oder gunzip-Fehler.
- Es gibt keine In-Band-Fehlertexte über numerische `Result`-Codes hinaus.

### Nachschub-Queue für Ergebnis-Writes (Cluster A5)

Schlägt ein Ergebnis-`SENDUPDATE` fehl (BTP nicht erreichbar oder
`Result != 1`), landet der komplette `MatchUpdate` in einer
Nachschub-Queue (je Match ein Eintrag, neuester Stand gewinnt). Der
Sync-Loop schiebt die Einträge nach, sobald BTP wieder antwortet —
frühestens alle 30 s (Tilos `needsync`-Prinzip, aber **periodisch**
statt nur beim Reconnect; bei Tilo bleiben fachliche Rejects bis zum
nächsten Socket-Fehler liegen). Schutzregeln beim Nachschub:

- **Nie überschreiben:** Kennt BTP für das Match inzwischen ein Ergebnis
  (z. B. von der Turnierleitung manuell nachgetragen), wird der Eintrag
  verworfen.
- **Spieler-Checkout nur binnen 5 min seit Spielende** (Tilos Guard):
  danach geht das Ergebnis OHNE Players-Block raus — späte Replays
  dürfen Spieler nicht erneut auschecken/umstempeln.
- **Feld-Freigabe nur, solange das Feld laut Snapshot noch dieses Match
  trägt** — sonst räumte das Replay einem neu belegten Feld die frische
  Zuweisung weg.
- Einträge älter als 24 h verfallen.

Das Tablet wiederholt seine Übermittlung unabhängig davon selbst; gelingt
sie, wird der Queue-Eintrag entfernt und der Flush prüft das direkt vor
jedem Write erneut. **Race-Selbstheilung:** Geht während eines
(hängenden) Nachschub-Writes eine Korrektur direkt durch, hätte der
ältere Stand sie überschrieben — der Flush erkennt das (Vermerk der
erfolgreichen Direkt-Writes) und schreibt die neuere Korrektur sofort
erneut; schlägt auch das fehl, wird sie wieder eingereiht. Ein doppelter
*identischer* Write ist unschädlich (Players-Block setzt Werte, er
toggelt nichts). Die Queue lebt im Speicher — ein App-Neustart leert sie
(das Tablet hält sein Ergebnis ohnehin bis zum `ok:true`). Bei bestätigt
leerem Turnier-Stand (Leer-Snapshot-Guard) pausiert der Nachschub.

### Officials schreiben (Umsetzung ab v0.9.201, überarbeitet v0.9.202)

Eine Wire-Form für beide Anlässe (`proto.rs::court_assign_request` mit
`MatchCourt`-Knoten): `Match{ID, DrawID, PlanningID, CourtID,
[Official1ID, Official2ID]}`, `0` löscht Dienst bzw. Feldzuordnung. Ohne
`Status` (Check-in-Bitfeld, Regression v0.9.103) und ohne Ergebnisfelder.
BTP übernimmt asynchron (≤ 1 s) — zurückgelesen wird über den nächsten
Snapshot, nicht per Einmal-Check.

- **eigenständig** (`sync.rs::reconcile_officials`) — leerer `Courts`-Block,
  nur `Matches`, `CourtID` immer aus dem aktuellen Snapshot mitgeschrieben
  (`m.court_id.unwrap_or(0)`).
- **eingebettet** beim Ruf aufs Feld und beim Freigeben — zusätzlich der
  `Courts`-Block. Seit v0.9.405 **immer** mit `Official1ID`/`Official2ID`
  (`TabletState::officials_fuer_feld_write`): Ein fehlendes Element heißt
  für BTP 0, der Feld-Write löschte sonst eine schon bestätigte
  Aufruf-Besetzung (Feldbefund 14.11.2026, siehe
  [schiedsrichter-management.md](schiedsrichter-management.md)).

**Race mit einer frischen Feldzuweisung, behoben (Live-Befund 14.08.2026,
verschärft/bestätigt nach einem verworfenen Zwischenfix).** Ursprünglich
schickte die eigenständige Form **kein** `CourtID`-Feld (Muster
`officials_request`, mittlerweile entfernt). Folgte dieser Write binnen
Sekunden auf ein `court_assign_request` **desselben** Matches, verlor BTP
dabei die eben erst angekommene `CourtID` wieder — zwei `SENDUPDATE`s zum
selben Match in enger Folge brachten BTPs eigene Persistenz durcheinander.

Ein erster Fix (feste Karenzzeit, 10 s) reichte nicht: Am selben Turnier
gemessen lag der tatsächliche Abstand zwischen Feldzuweisung und
eigenständigem Schiedsrichter-Write teils bei 11–18 s. **Der eigentliche
Fix:** Die eigenständige Form schreibt die `CourtID` jetzt immer mit — dann
ist die Reihenfolge zweier Requests zum selben Match folgenlos, egal wie
knapp oder weit sie zeitlich auseinanderliegen. Details:
[schiedsrichter-management.md](schiedsrichter-management.md#courtid-immer-mitschreiben-live-befund-14082026).

### Match-ID und Turnier-GUID gegen die TP-Datei (gemessen 26.10.2026)

Grundlage der Spec `tp-datei-upload` (TP-Datei während des Turniertags an badhub,
Spec in Arbeit, Phase 1). Messwerkzeug für die **Protokollseite**:
`tests/btp_tp_match_probe.rs` gegen ein lokales BTP mit geöffneter `.TP`-Datei.
Die **Dateiseite** wurde ad hoc mit `access-parser` 0.0.6 (Python) gelesen, kein
Repo-Werkzeug (Jet 4, 76 Tabellen, 3,6 MB, Turnier mit 13 Konkurrenzen).

- **`Match.ID` im Protokoll = `PlayerMatch.id` in der Datei.** Beide liefern 959
  Match-Zeilen (inkl. Slots und Spiegel-Einträge; `IsMatch=true` bei 361) im
  ID-Bereich 1–1874. Stichprobe ID 5: `DrawID`/`draw` 1,
  `PlanningID`/`planning` 2001, `From1`/`van1` 2000, `From2`/`van2` 1000,
  `Round`/`roundnr` 3, `MatchNr`/`matchnr` 6, `Duration`/`duration` 39,
  `CourtID`/`court` 11, `PlannedTime`/`plandate` identisch. Ein Join
  Liveticker ↔ TP-Datei ↔ `tournament_matches.match_id` braucht keine Abbildung.
- **Die Turnier-GUID reist nicht im Snapshot** (kein GUID-artiger String im
  ganzen Baum). In der Datei steht sie in `Settings` unter `LinkCode`
  (`99F55FAB-…`, gleich der GUID aus turnier.de bzw. `tournament_uuid`).
  Daneben `WebID` = turnier.de-Kurz-ID (`529398`, badhub `external_id`) und
  `UniCode`/`SiteCode` (Tournament-Software-interne Kennungen).
- **Die GUID lässt sich ohne Jet-Parser lesen** (gemessen 28.10.2026 an 30
  TP-Dateien aus BBB-Ranglisten und BBEM): `Settings` ist eine
  name/value-Tabelle, Jet legt die Werte als komprimierten Unicode ab, im
  Dateibild steht `FF FE LinkCode FF FE <GUID>` — in **jeder** Datei genau
  einmal, die unkomprimierte UCS-2-Form nie. GUID-förmige Strings **ohne**
  diesen Anker gibt es bis zu 1.491 je Datei (Spieler, Jet-Interna). Seit
  v0.9.302 liest `badhub/tp_guid.rs` so die Kennung beim Wählen der Datei und
  vor jedem Upload (3,6 MB in 30 ms, Debug-Build). Sonde:
  `BTS_TP_DATEI=<Pfad> cargo test guid_aus_echter_datei -- --ignored --nocapture`.
- **Offene Datei lesbar:** BTP hält die `.TP` mit einer `.ldb`-Sperrdatei;
  exklusives Öffnen scheitert, lesendes Öffnen mit Freigabe (`FileShare::ReadWrite`)
  und `CopyFile` gelingen. Zwei Kopien im Abstand von 2 s hatten denselben
  SHA-256; Kopf `Standard Jet DB`.
- **BTP-Prozess:** heißt `btp.exe`, Fenstertitel
  `Badminton Turnier Planer - <Dateiname ohne .TP>`. Eine Automatik zum Finden
  der Datei hätte damit einen Anhaltspunkt (nicht umgesetzt).
- **Pfad aus dem Prozess (gemessen 15.11.2026, umgesetzt in v0.9.423 — `tp_finden/`, Spec [tp-datei-finden](features/tp-datei-finden.md), ADR 0096):**
  `tests/btp_tp_pfad_probe.rs` liest Kommandozeile, Fenstertitel und die
  offenen Datei-Handles von `btp.exe` und meldet, ob daraus der volle Pfad
  der `.TP` folgt. Die zu messenden Fälle (Doppelklick-Start, „Datei →
  Öffnen", BTP als Administrator, Netzlaufwerk, zwei BTP-Fenster,
  Virenscanner) stehen im Kopf der Sonde; **Ergebnisse hier nachtragen.**
  - **Fall „Doppelklick-Start" (gemessen 15.11.2026):** Die Kommandozeile
    trägt den vollen Pfad als zweites, in Anführungszeichen gesetztes
    Argument. Die Handles liefern **genau eine** `.tp` — denselben Pfad,
    lesbar, mit Jet-Kopf; die Datei lag in einem OneDrive-Ordner mit
    Leerzeichen im Pfad. Durchgang 62 ms, kein Hänger (253 Handles
    dupliziert, davon 19 Dateien, 2 Pipes; Windows zählt 409).
  - **Der Fenstertitel nennt den Turniernamen, nicht den Dateinamen**
    (`Liveticker Test Turnier` bei Datei `LivetickerTestTurnier.TP`) — die
    Angabe oben stimmte nur zufällig. Als Gegenprobe taugt er nicht; die
    Zuordnung muss über die Turnier-GUID aus der Datei laufen.
  - BTP hält daneben eine zweite Sperrdatei `tp.ldb` unter
    `C:\ProgramData\Visual Reality\Badminton Turnier Planer\` (eigene
    Programmdatenbank). Sie endet nicht auf `.tp` und stört die Suche nicht.
  - **Fall „Datei → Öffnen" (gemessen 15.11.2026):** Die Kommandozeile
    ist leer (nur `btp.exe`), die Handles liefern trotzdem genau die eine
    `.tp` mit vollem Pfad, lesbar, mit Jet-Kopf (71 ms, kein Hänger).
    **Die Handles sind damit der tragende Weg**; die Kommandozeile allein
    reicht nicht und bringt daneben nichts Zusätzliches.
  - **Fall „BTP als Administrator" (gemessen 15.11.2026):** Aus einem
    normal gestarteten Prozess verweigert Windows den Handle-Zugriff sofort
    (`OpenProcess` mit `PROCESS_DUP_HANDLE` → Fehler 5, nach 0,5 ms); auch
    die Kommandozeile bleibt leer. Lesbar bleiben Fenstertitel und
    Handle-Zahl. Die Automatik erkennt den Fall also eindeutig und muss auf
    die Handauswahl verweisen — kein Hänger, kein halbes Ergebnis.
  - **Fall „zwei BTP-Fenster" entfällt (15.11.2026):** BTP lässt sich
    nicht ein zweites Mal starten und meldet, dass es schon aktiv ist. Je
    Windows-Sitzung gibt es also höchstens ein `btp.exe` und damit höchstens
    eine offene `.tp` — eine Auswahl zwischen mehreren Treffern braucht die
    Automatik nicht. (Ungeprüft: zwei Windows-Benutzer am selben PC.)
  - **Handle-Kopie ohne Rechte genügt (gemessen 15.11.2026):** Mit Zugriff 0
    (kein `DUPLICATE_SAME_ACCESS`) liefern `GetFileType` und
    `GetFinalPathNameByHandleW` dieselben 19 Dateien samt der `.tp` wie mit
    BTPs Rechten. Mit „nur Attribute lesen" (0x80) kamen nur 7 Dateien — die
    `.tp` war dabei, aber die Variante ist die schlechtere. Die Suche
    kopiert deshalb ohne Rechte und hält nie BTPs Schreibrecht.
  - Offen: USB-Stick, Virenscanner. Dateien im Netz öffnet die Suche bewusst
    nicht (nur lokale Laufwerke).
  Aufruf am Windows-PC mit laufendem BTP:
  `cargo test -p bts-light --test btp_tp_pfad_probe -- --ignored --nocapture`.
- `stage`/`stageentry` erschienen mit `access-parser.parse_table()` zunächst
  **leer** — ein Artefakt der bekannten Null-Bitmap-Schwäche des Parsers; der
  badhub-Extraktor mit seiner Reparatur (`tabelle_lesen`) liest aus derselben
  Datei 79 gesetzte Meldungen. Lehre: rohe Tabellen nur über den Extraktor lesen.

## Schreib-Gate für den TP-Upload (ADR 0060)

Seit v0.9.300 gibt es eine weitere Stelle, an der ein BTP-Write **warten**
kann: Der TP-Datei-Upload (Spec [features/tp-datei-upload.md](features/tp-datei-upload.md))
kopiert die offene Datei und hält dafür die vier Write-Funktionen in
`tablet/server.rs` (`write_result_to_btp`, `write_courts_to_btp`,
`write_officials_to_btp`, `write_highlight_to_btp`) kurz zurück. Mechanik in
`btp/write_gate.rs`: ein prozessweites `tokio::sync::RwLock` — jeder Write
hält die Lesesperre (Writes blockieren sich nicht), die Kopie nimmt die
Schreibsperre, wartet höchstens 20 s auf laufende Writes (sonst „BTP ist
gerade beschäftigt“), lässt 3 s Ruhe für den Jet-Nachlauf und liest dann
zweimal mit 2 s Abstand (Byte-Vergleich, eine Wiederholung). Erst nach dem
Lesen wird die Sperre freigegeben, dann gesendet.

Folge für die Writes: Ein Write, der während der Kopie eintrifft, wartet die
Kopie ab (typisch 5 s, mit Wiederholung bis etwa 9 s); einer, der eintrifft,
während die Kopie noch auf einen langen Write wartet, wartet Rest-Wartephase
plus Kopie. Nichts wird verworfen; der Nachschub (`flush_btp_retries`) läuft
ohnehin verzögert. Die Konstanten `RUHE`, `MAX_WARTEZEIT`, `LESEABSTAND` sind
Startwerte bis zur Nachlauf-Messung (Datei nach bestätigtem `SENDUPDATE`
sekündlich hashen, bis Ruhe — siehe Spec, „Offene Fragen“).

**Zweiter Leser außerhalb des Gates (Stufe 2, ADR 0061).** Die Automatik
(Spec [features/tp-takt-upload.md](features/tp-takt-upload.md)) liest die
Datei je Takt **einmal ohne** Schreibsperre und bildet den SHA-256
(`badhub/tp_upload.rs` `lesen` + `sha256`, gemessen ~40 ms für 3 MB). Nur
wenn der Hash vom zuletzt gesendeten Stand abweicht, folgt der Weg oben mit
Gate. Eine halb geschriebene Seite in dieser Schnell-Lesung kostet höchstens
einen überflüssigen Gate-Lauf, nie einen falschen Upload — gesendet wird
weiterhin nur, was unter dem Gate zweimal gleich gelesen wurde. Für die Writes
ändert sich nichts: Sie warten nur, wenn tatsächlich kopiert wird, also
höchstens alle 5 Minuten (Mindesttakt) und nur bei geänderter Datei.
