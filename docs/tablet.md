# Digitaler Tablet-Spielzettel

Schiedsrichter zählen am Tablet statt auf Papier. bts-light betreibt dafür
einen eingebetteten Server, an den sich die Tablets im Hallen-WLAN hängen.
Am Spielende wird das Ergebnis nach BTP zurückgeschrieben.

## Architektur

bts-light ist der zentrale Hub – wie der Server der Original-BTS-Software.

```
Tablet Court 1 ─┐
Tablet Court 2 ─┼─ WS/HTTP ─▶ bts-light ──┬─▶ BTP    (SENDUPDATE bei Spielende)
Tablet Court 3 ─┘          (axum :8088)   ├─▶ badhub Liveticker (live)
                                          └─▶ Felder-Übersicht im bts-light-Fenster
```

- **Eingebetteter Server** – `axum` auf `0.0.0.0:8088`, läuft mit der
  Liveticker-Sync-Schleife (startet/stoppt mit „Starten"/„Stoppen").
- **Court → Match automatisch** – das Tablet ist an einen BTP-Court-Namen
  gebunden und zeigt das Spiel, das BTP gerade auf diesem Court hat. Keine
  manuelle Zuweisung – BTP ist die Quelle.
- **Score-Quelle pro Court** – zählt an einem Court ein Tablet, treibt es
  den Live-Score; sonst weiter das BTP-Polling. So überschreibt der
  5-Sekunden-Poll nie den Tablet-Stand.

## Verbindungsart: LAN oder Cloud

Die Tablets erreichen bts-light auf zwei Wegen – umschaltbar im
Setup-Wizard unter „Tablet-Verbindung":

- **LAN** – der hier beschriebene eingebettete Server. Schnell und
  offline, braucht aber den freigegebenen eingehenden Port 8088.
- **Cloud** – über einen Relay auf badhub.de; funktioniert auch hinter
  gesperrten Firmen-Firewalls (nur ausgehende Verbindungen). Details:
  [cloud-relay.md](cloud-relay.md).

LAN und Cloud sind zwei einzeln schaltbare Kacheln – **beide zusammen**
sind erlaubt: Bei einem Zwei-Hallen-Turnier bindet die Haupthalle ihre
Tablets per LAN an, eine zweite Halle übers Cloud-Relay. Bei diesem
Doppelbetrieb zeigt der Spielzettel je Feld beide QR-Codes (je einer pro
Weg); ein Tablet wählt seinen Weg über den gescannten QR-Code.

Dieses Dokument beschreibt den LAN-Modus. Im Cloud-Modus sind Daten- und
BTP-Schreibweg identisch – nur die Strecke Tablet ↔ bts-light läuft über
den Relay statt direkt.

## Verschlüsselter LAN-Zugang (Port 443)

Zusätzlich zum Klartext-Port **8088** bietet der Server denselben Inhalt über
**https** auf Port **443** an; die WebSockets laufen dann über **wss**.
443 ist der Standard-Port für https — die Adresse braucht deshalb **keine**
Portangabe und lässt sich am Telefon diktieren. Ist er belegt, weicht der
Server auf **8443** aus und die Adressen tragen den Port dann mit.
Spec: [features/lan-tls-verschluesselt.md](features/lan-tls-verschluesselt.md),
Entscheidung: [ADR 0047](adr/0047-lan-tls-konkretisierung.md).

**Was man davon hat.** Der Verkehr im Hallennetz ist verschlüsselt – dort
reisen Spielernamen und Lizenznummern. Und nur über den verschlüsselten Weg
meldet ein Tablet seinen **Akkustand** an die Turnierleitung: Die Battery-API
des Browsers liefert ausschließlich im *Secure Context*, den erst https
herstellt.

**Was man dafür tut.** Auf der Seite „Felder" zeigt jedes Feld einen zweiten
QR-Code mit der Marke **LAN 🔒**. Beim ersten Öffnen zeigt der Browser eine
Zertifikatswarnung – das Zertifikat ist selbstsigniert, es gibt in einem
Hallennetz keine Stelle, die es beglaubigen könnte. Einmal „Erweitert →
trotzdem fortfahren", danach ist Ruhe: Das Zertifikat wird beim ersten Start
erzeugt und bleibt liegen, die Ausnahme übersteht Neustarts von App und Tablet.

**Was bewusst NICHT passiert:**

- **8088 bleibt offen.** Nichts wird umgestellt oder abgeschaltet – die
  Court-Monitor-Pis suchen den Server per Subnetz-Scan auf `:8088/health` und
  finden ihn unverändert. Der Anspruch lautet deshalb ehrlich *verschlüsselt,
  wo das Gerät es kann*, nicht „durchgängig verschlüsselt".
- **Kiosk-Geräte bekommen keinen Akkustand.** Court-Monitore starten Chromium
  mit `--ignore-certificate-errors`; das lädt die Seite, stellt aber **keinen**
  Secure Context her. Der Akku-Nutzen gilt nur für handbediente Tablets, an
  denen jemand die Ausnahme wirklich bestätigt.
- **Kein Umschalten im laufenden Turnier.** `https://…` ist für den
  Browser eine **andere Herkunft** als `http://…:8088`; ein Tablet bewahrt sein
  noch nicht bestätigtes Ergebnis dort auf. Wechselt man die Adresse mitten im
  Spiel, ist dieses Ergebnis für das Tablet unsichtbar. Umstellen daher nur
  **zwischen** Turnieren.

**Die Adresse ist die IP, nicht der Name.** Der QR-Code zeigt auf
`https://<ip>/…`. Das ist bewusst so: Chrome unter Android – also genau
die Geräteklasse, für die der verschlüsselte Weg gebaut wurde, weil nur sie den
Akkustand meldet – löst `.local`-Namen vielerorts **nicht** auf; ein QR-Code auf
`bts-light.local` liefe dort ins Leere.

Der Preis: Bekommt der Turnier-PC eine neue IP-Adresse (DHCP), ist die
Zertifikatswarnung einmal erneut zu bestätigen. Wer das vermeiden will, trägt
`https://bts-light.local/court/<nr>` von Hand ein – der Name steht
ebenfalls im Zertifikat und bleibt stabil. Für ein Wochenendturnier lohnt das
selten; die Adresse des Laptops wechselt innerhalb einer DHCP-Laufzeit nicht.

**Wenn etwas klemmt.** Scheitert der verschlüsselte Port (z. B. weil er belegt
ist), läuft der Klartext-Server unbeeinträchtigt weiter; im Log steht der Grund.
Abschalten lässt sich der Zusatzport über `tls.enabled` in der `config.json`.
Die Windows-Firewall-Regel für 443 und 8443 legt der Installer beim interaktiven Setup
an – dabei erscheinen jetzt **zwei** UAC-Abfragen (je eine Regel pro Port).

## Endpunkte des Tablet-Servers

| Route | Zweck |
|---|---|
| `GET /` | Landing-Page mit allen Court-Adressen |
| `GET /court/{name}` | Tablet-Spielzettel-UI für einen Court |
| `GET /court/demo` | Demofeld: Spielzettel im abgekapselten Übungsmodus (siehe unten) |
| `GET /qr/{name}` | QR-Code (SVG) zur Court-URL |
| `GET /ws` | WebSocket (Match-Zuweisung, Live-Score) |
| `POST /result` | Endergebnis vom Tablet → `SENDUPDATE` nach BTP |
| `GET /health` | Status-Schnappschuss |
| `GET /tl` | Turnierleitungs-Oberfläche (Seite) |
| `GET /tl/api/state` | Anzeige-Zustand der Turnierleitungs-Oberfläche |
| `POST /tl/api/command` | Aktion eines Turnierleitungs-Geräts |
| `GET /anzeige` | Anzeige-Hülle fürs Tablet (`?layout=tafel|feld|uebersicht|vorbereitung&court=<CourtID>`) |
| `GET /courts` | Feldliste mit `occupied` (Feldwechsel, Belegt-Warnung) |

Die `/tl/`-Routen gehören zur [Turnierleitungs-Oberfläche](features/turnierleitung-web.md).
Die **Schnittstellen-Routen** verlangen einen Zugang im `Authorization`-Kopf
(`Bearer …`) — bewusst im Kopf und nicht im Pfad, weil Pfade in
Zugriffsprotokollen landen. Ohne freigeschaltetes Feature
(`tl_web.enabled`, Default aus) und ohne bekanntes Gerät antworten sie mit
`401`; die Prüfung liest die Konfiguration frisch von der Platte, damit ein
Widerruf ohne Neustart greift. Der Kern (`tablet/tl.rs`) ist derselbe, den
später auch der Cloud-Weg benutzt — jede Mutation wird genau einmal geprüft,
wie schon bei den Ergebnissen (R5).

Die **Seite selbst** (`GET /tl`) ist bewusst frei zugänglich: Sie enthält
keine Turnierdaten, sondern holt sie erst über die geprüfte Schnittstelle.
Wer sie ohne Zugang öffnet, sieht nur den Hinweis, wie er einen bekommt.
Der Zugang steht beim Koppeln im **Fragment** der Adresse (`…/tl#t=…`) —
ein Fragment wird nie an einen Server gesendet und landet daher in keinem
Protokoll; die Seite legt ihn lokal ab und bereinigt die Adresszeile.

## Datenfluss

1. **Match-Zuweisung** – der Server prüft alle 2 s `match_for_court` und
   schickt dem Tablet `match_assigned` / `match_cleared`.
2. **Live-Score** – jeder Punkt am Tablet → `score_update` → bts-light baut
   ein `tupdate_match` und pusht es an den Liveticker. Der Push läuft
   seit v0.9.223 **hinter** der Tablet-Verbindung (`ScorePushQueue` in
   `tablet/server.rs`), je Feld serialisiert: Vorher wartete die
   WebSocket-Schleife bis zu 15 s auf badhub, während der Server sie
   nach 10 s ohne Lebenszeichen als tot schloss **und das Feld
   freigab** — bei einem hängenden badhub hätte das alle Felder
   zugleich getroffen. Während ein Push unterwegs ist, sammelt sich nur
   der jeweils neueste Stand des Felds an (kein Überholen, keine
   Anfragen-Lawine bei Punkteregen). `score_update` und
   `state_sync` tragen die **Match-ID** des gezählten Spiels: Passt sie
   nicht (mehr) zum aktuellen Match des Felds, verwirft der Server den
   Frame (**Stale-Filter, Cluster A4** — ein nach Doze/Reconnect im alten
   Spiel hängendes Tablet darf beim Neu-Zuweisen nicht den alten Stand
   unters neue Spiel schreiben; Turnier-Befund HM-03 19.07.2026). Alte
   Tablet-Seiten ohne das Feld laufen ungefiltert weiter.
3. **Endergebnis** – „Ergebnis übermitteln" → `POST /result` → bts-light
   meldet sich per LOGIN an und schreibt das Match mit `SENDUPDATE` zurück
   nach BTP (siehe [btp_protocol.md](btp_protocol.md)).

## Das Tablet merkt, wenn es veraltet ist (seit v0.9.266)

> Spec: [`docs/features/tablet-version-abgleich.md`](features/tablet-version-abgleich.md)


Ein Turnier-Tablet läuft tagelang mit derselben geladenen Seite. Ein Update —
etwa ein Relay-Deploy mitten im Turnier — erreicht es nur über ein Neuladen,
und das passiert von selbst nicht.

Deshalb trägt jede ausgelieferte Seite einen **Fingerabdruck** (`seiten_marke`
über das unersetzte `tablet.html`, in `relay-proto`; am Turnier-PC Teil des
`Seitenstand` in `tablet/assets.rs`), und das ohnehin
laufende Lebenszeichen (`pong`) nennt den, den der Server **jetzt** hat.
Weichen beide ab, ist die geladene Seite alt.

**Bewusst ein Fingerabdruck, keine Versionsnummer:** Die Seite steckt in zwei
Binärdateien — Turnier-PC und Relay —, und die tragen verschiedene Versionen
(`bts-light` vs. `bts-relay`). Ein Versionsvergleich meldete im Cloud-Betrieb
dauernd „veraltet", obwohl die Seite dieselbe ist.

**Was dann passiert:**

- **Kein Spiel auf dem Feld** (und kein Ergebnis in der Übermittlung): Die
  Seite lädt sich sofort selbst neu. Das trifft die meisten Geräte zwischen
  zwei Spielen — niemand muss etwas tun.
- **Ein Spiel läuft:** Nur ein Hinweis oben mit dem Knopf „Jetzt laden". Mitten
  im Zählen den Bildschirm springen zu lassen wäre der falsche Moment, auch
  wenn der Stand gesichert ist.

Neu geladen wird immer mit der Marke **in der Adresse** (`?v=…`). Für den
Browser ist das eine andere URL, für die er keinen gespeicherten Eintrag hat —
ein schlichtes `location.reload()` kann dagegen aus dem Zwischenspeicher
bedient werden.

**Zusätzlich der Fernbefehl** (seit v0.9.268): In der Turnierleitung liegt
oben rechts der Knopf **„⟳ Tablets"**. Nach einer Rückfrage laden alle
Zähltablets neu — **auch die mit laufendem Spiel**. Das ist der Unterschied
zum stillen Abgleich: Hier hat jemand bewusst entschieden, also springt der
Bildschirm auch mitten im Zählen. Verloren geht dabei nichts; der Stand liegt
im `localStorage` und beim Server und ist nach einem Augenblick wieder da.

Nötig ist der Knopf selten — ein Tablet holt sich einen neuen Stand zwischen
zwei Spielen von selbst. Er ist für den Fall, dass die Turnierleitung nicht
warten will.

**Was er nicht kann:** Er erreicht nur Geräte, deren geladene Seite ihn schon
kennt. Ein Tablet auf einem älteren Stand verwirft ihn still — dort hilft nur
der Abgleich oder eine Hand am Bildschirm.

**Eine Ausnahme macht er selbst:** Auf einem Gerät ohne nutzbaren Speicher
(Kiosk mit gesperrtem `localStorage`, privater Modus) überlebt der Spielstand
das Neuladen **nicht** — und der Turnier-PC erkennt das Gerät danach nicht
wieder („Feld belegt"). Läuft dort ein Spiel oder steht ein Ergebnis in der
Übermittlung, springt die Seite deshalb nicht, sondern zeigt nur den Hinweis.
Die Entscheidung fällt dann jemand am Gerät.

Ein Befehl, der genau in einen Verbindungsabriss zum Relay fällt, wird beim
Wiederverbinden **nachgeholt** — ein bloßer Netzwackler löst dagegen nichts
aus.

**Keine versionierten Dateinamen nötig:** Alle Seiten sind selbstenthaltend —
kein einziges `<script src>` oder `<link href>`. Es gibt nichts, was getrennt
veralten könnte.

## Titel im Browser-Tab (seit v0.9.446)

Der Tab heißt nach dem Feld: **„Court 8 - Tablet"**. Eine reine Feldnummer
aus BTP bekommt „Court" davor (bei mehreren Hallen „Halle 2 · Court 6"), ein
Feldname mit eigenem Wort („Center Court") bleibt, wie er ist. Ohne bekanntes
Feld bleibt es bei „Spielzettel", das Demofeld heißt „Demofeld – Übungsspiel".
Der Court-Monitor folgt derselben Regel mit „ - Monitor"
([court-monitor.md](court-monitor.md)).
<!-- pruef: "' - Tablet'" in src-tauri/assets/tablet.html -->

## Demofeld: Übungsspiel ohne Turnierbezug (seit v0.9.416)

`/court/demo` (LAN, Relay `/{ns}/court/demo`, Slave-Brücke) liefert dieselbe
`tablet.html` mit `__DEMO__` = `1`, CourtID `0` und dem Namen „Demofeld"
(`relay_proto::demo_tablet_seite`, eine Funktion für alle drei Wege). Der
Modus ist für Schiedsrichter und Helfer gedacht, die das Tablet **mitten im
Turnier** ausprobieren — deshalb ist er vollständig abgekapselt:

- **Kein WebSocket.** `connect()` kehrt sofort zurück; das Tablet meldet sich
  nie als Feld an, belegt also nichts, und Live-Stand, Spiegel, Verlauf,
  Zettel-Ereignisse, Akku und die Meldungen ✚/📣 gehen nirgendwohin.
- **Eine Netzsperre statt vieler Einzelprüfungen** (`demoNetzSperren`):
  `fetch` lässt nur `GET /courts` (Feldwechsel) und `GET /info/ad/state`
  (Sponsor-Leiste) durch. `POST /result` antwortet lokal mit `{ok:true}`,
  damit der Abschluss wie echt durchläuft; alles andere scheitert wie ohne
  Netz. `WebSocket` und `sendBeacon` sind zusätzlich gesperrt. So bleibt der
  Modus dicht, auch wenn später neue Sendestellen dazukommen.
- **Eigener Speicher.** Alle feldbezogenen `localStorage`-Schlüssel hängen an
  `SPEICHER_FELD` (`demo` statt der CourtID) — der Stand eines echten Felds
  auf demselben Gerät bleibt unberührt.
- **Zählweise zur Wahl** (`DEMO_ZAEHLWEISEN`, seit v0.9.422): Sätze bis 21
  (Obergrenze 30, Pause bei 11) oder bis 15 (Obergrenze 21, Pause bei 8).
  Der **Ballzähler** ist immer an (`shuttleCounter` im Demo-Brief); die Zahl
  verlässt das Tablet nicht.
- **Szenarien als Daten** (`DEMO_SZENARIEN`): Titel, Text, Klasse, Namen,
  optional `saetze` in Team-Koordinaten wie `hostSets` — Text und `saetze`
  als Funktion der Zählweise. Gestartet wird über
  `loadMatch` und — mit Zwischenstand — `einstiegMitSaetzen`, also denselben
  Weg wie beim Tablet-Wechsel mitten im Spiel. Ein neues Szenario ist ein
  Eintrag mehr.
- „⋯ Mehr → Feld wechseln · Anzeige …" öffnet ohne PIN (Große Schrift frei
  ausprobierbar; der Schiri-Modus ist seit v0.9.425 ohnehin PIN-frei);
  „Anzeige (nur Spielstand)" ist ausgeblendet.
- Mit englischer Bedienoberfläche heißt das Feld „Practice court"
  (siehe „Sprache der Bedienoberfläche").

Spec: [`features/tablet-demofeld.md`](features/tablet-demofeld.md).

## Ergebnis-Übermittlung verlustsicher (Hebel B, ADR 0018)

Der Ergebnis-Weg ist mehrfach abgesichert, damit ein WLAN-/Cloud-Aussetzer kein
Ergebnis verliert und den Schiri nicht blockiert:

- **Der Klick blockiert nicht.** „Ergebnis übermitteln" legt das Ergebnis als
  `pendingResult` in localStorage und sendet im Hintergrund; die UI zeigt sofort
  „wird übermittelt, wird automatisch wiederholt". Wiederholung alle 5 s **bis der
  Server `ok:true` bestätigt** — übersteht Netzausfall, Reconnect und
  Tablet-Reload. Ein **Backstop-Timeout** (~12 s, `AbortController`) bricht einen
  hängenden Einzel-Fetch ab und startet den Retry sofort.
- **Wiederholt wird nur, was eine Wiederholung retten kann** (seit v0.9.254).
  Bis dahin landete jede Absage im selben Topf, und das Tablet versprach auch
  dann „wird wiederholt, bis es ankommt", wenn der Turnier-PC genau dieses
  Ergebnis dauerhaft ablehnte — es zählte weiter, übertrug seine Punkte, konnte
  sein Spiel aber nie abschließen, und niemand sah den Grund (Feldtest
  22.08.2026, Felder 7 und 19). Die Trennlinie liegt bei **einer** Frage: Kann
  derselbe Payload beim nächsten Versuch angenommen werden?
  - **Ja** → weiter wiederholen: Netzfehler, Zeitüberschreitung, HTTP-Fehler
    und die zustandsabhängigen Absagen („kein Match auf diesem Feld", „Feld
    inzwischen anders belegt"). Die hängen am Turnier-PC, und der nächste
    BTP-Poll kann sie auflösen.
  - **Nein** → aufhören: eine unstimmige Satzliste, ein Satz, der nicht zur
    Zählweise des Spiels passt. Der Host markiert das mit `permanent: true`
    (relay-proto `ResultResponse`), das Tablet zeigt den Klartext-Grund und
    gibt den Knopf wieder frei — der Bediener kann den Stand korrigieren und
    neu senden oder die Turnierleitung holen. Der Grund überlebt einen
    Seiten-Neustart, und das Tablet lädt sein Log sofort hoch.

  **Im Zweifel wird wiederholt:** Nur das ausdrückliche `permanent` des Hosts
  beendet den Versuch — ältere Hosts kennen das Feld nicht, deren Absagen
  gelten unverändert als wiederholbar. Die Regel steht in
  `src/io/resultRetry.mjs` (Test: `scripts/test-result-retry.mjs`), das Tablet
  trägt eine Inline-Kopie.
- **Überholt und geparkt** (seit v0.9.376, Spec
  [tablet-stand-robust](features/tablet-stand-robust.md), Regel C; ADR 0085).
  Zwei Lücken blieben: Ein Auftrag für ein Spiel, das BTP längst beendet
  hatte, wurde ewig wiederholt („kein Match auf diesem Feld" ist
  wiederholbar) — und weil `pendingResult` den Spielwechsel überlebte, lehnte
  `submit()` am Folgespiel still ab.
  - **Überholt:** Liegt das Spiel nicht (mehr) auf dem Feld **und** ist es in
    BTP beendet, mit Sieger, antwortet der Host mit `superseded: true`
    (`absage_fuer_altes_spiel` in `server.rs`). Das ist **nie `ok`** (kein
    Annahme-Weg, R5) und **nie `permanent`** (keine Aussage über den
    Payload). In jedem anderen Fall — BTP noch nicht geladen, Spiel ohne
    Ergebnis vom Feld genommen, Spiel unbekannt — bleibt es bei der
    wiederholbaren Absage. Das Tablet lässt bei „überholt" los und zeigt
    „✓ In BTP steht für dieses Spiel schon ein Ergebnis". Der Wortlaut ist
    bewusst neutral: Auch eine **Korrektur** des Tablets für ein schon
    geschriebenes, vom Feld geräumtes Spiel bekommt „überholt" (ein
    identischer Wiederholungs-POST bleibt über die Idempotenz `ok`). Solche
    Korrekturen laufen damit nur noch über die Turnierleitung — vorher hing
    der Auftrag, bis das Spiel wieder auf dem Feld lag.
  - **Geparkt:** Wechselt das Spiel oder wird das Feld geleert, während ein
    Auftrag offen ist, wandert er in eine eigene Liste (`parkeFremdenAuftrag`
    in `loadMatch`/`clearMatch`/`submit`/`applyPersistedState`; Regeln in
    `src/io/geparkt.mjs`). Eigener Schlüssel `badhub.tablet.geparkt.<Feld>` —
    die Liste überlebt `clearPersistedState`, reist **nicht** im gespiegelten
    Zustand und trägt nur Match-ID, Feld, Sätze und Spielnummer. Höchstens
    fünf Einträge.
  - **Hintergrund-Prüfung** (`pruefeGeparkte`): nach 15 s, dann alle 60 s und
    bei jeder Neuverbindung geht das geparkte Ergebnis erneut an `/result`.
    `ok` und „überholt" lösen den Eintrag auf. Das Spiel, das gerade auf dem
    Feld liegt, wird dabei **ausgelassen** — dafür fragt das Tablet („Jetzt
    senden" / „Verwerfen"), weil es womöglich neu gespielt wird. „Jetzt
    senden" **gibt den Eintrag frei** (`freigeben`), statt ihn in
    `pendingResult` zu legen: Er bleibt geparkt und sichtbar, bis der Host
    annimmt, und sperrt nicht das Ergebnis des neu gespielten Spiels. Nach
    einer Neuverbindung wartet die Prüfung 3 s (bis `match_assigned` sagt,
    was auf dem Feld liegt) und läuft höchstens alle 10 s. Restfenster:
    Liegt das Spiel beim Host schon wieder auf diesem Feld, das Tablet weiß
    es aber noch nicht, nimmt der Host die Hintergrund-Zustellung an.
  - **Karenz von 4 s:** Nach jedem normalen Spielende überholt das
    `match_cleared` (WebSocket) oft die Antwort auf das Ergebnis (HTTP). Der
    Auftrag wird dann für Augenblicke geparkt; die späte Antwort löst ihn auf
    (`geparktAntwort` im veralteten Zweig von `trySubmitPending`). In der
    Karenz zeigt das Band nichts — sonst blitzte nach jedem Spiel „nicht
    zugestellt" auf.
  - **Band und Abfragen:** eigene Zeile unter der Fußleiste (`#geparkt-band`,
    verdeckt keinen Knopf), auf Warte-, Setup- und Zählansicht. Verwerfen ist
    auf beiden Wegen (Band und Rückkehr-Frage) zweistufig und ohne PIN. Fällt
    am Deckel ein Eintrag heraus, steht das im Tablet-Log (`geparkt_deckel`).
    Übernimmt das Tablet einen fremden Stand (`applyPersistedState`), wird ein
    eigener offener Auftrag geparkt oder — beim selben Spiel — behalten. Ein in BTP festes Spiel löst seinen geparkten
    Eintrag auf (`geparktBeiFinalisierungAufloesen`).
  - **Versionsabgleich:** Ein geparktes Ergebnis zählt wie ein offenes — ohne
    nutzbaren Speicher lädt die Seite nicht von selbst neu.
  - **Bewusst hingenommen:** „Überholt" verrät je Match-ID ein Bit (in BTP
    beendet oder nicht) an jeden, der `/result` erreicht. Es trägt weder
    Namen noch Sätze noch den Sieger, und dasselbe steht im Liveticker.
  - **Alter Host/Relay:** kennt `superseded` nicht und antwortet
    wiederholbar; das Tablet parkt dann nur (sicherer Rückfall).
  - Tests: `scripts/test-geparkt.mjs` (Modul und echter Seiten-Code),
    `scripts/test-result-retry.mjs`, `scripts/test-abschluss-ansicht.mjs`,
    Drift in `scripts/test-inline-kopien.mjs`; Rust `process_result_ueberholt_*`,
    `process_result_nicht_ueberholt_*`,
    `process_result_wiedereroeffnetes_match_nimmt_korrektur_an`.
- **Idempotenz (kein Endlos-Retry / Doppel-Write):** Nach einem erfolgreichen
  Write räumt der Server das Feld. Ein Wiederholungs-POST für dasselbe Match mit
  **identischem** Ergebnis (`sets`, Sieger, ScoreStatus) quittiert
  `process_result` deshalb mit `ok` (statt „Kein Match auf diesem Court") — so
  löscht das Tablet `pendingResult` und hört auf zu wiederholen. **R5 bleibt:**
  ein **abweichender** Payload auf ein geräumtes/gewechseltes Feld fällt weiter
  auf Fehler; ein Retry nach Ablauf des kurzen Idempotenz-Fensters (~60 s) auch —
  eine echte spätere Korrektur wird nicht abgewürgt.
- **Host-Retry-Queue auf Platte — und eingereiht heißt angenommen** (seit
  v0.9.254): Scheitert der BTP-Write host-seitig, landet das Ergebnis in der
  BTP-Retry-Queue, und der Host quittiert dem Tablet mit `ok`. Vorher meldete
  er „abgelehnt", obwohl er das Ergebnis bereits sicher verwahrte — das Tablet
  klebte dann an etwas längst Erledigtem. Weil das Tablet daraufhin loslässt,
  ist die Verdrängung bei voller Queue (Deckel 200) jetzt eine `error`-Zeile im
  Log statt eines stillen Verlusts. Der Flush läuft alle 30 s. Diese Queue wird **atomar auf
  Platte** persistiert (`btp-retry.json`, turnier-gegated über den
  Turniernamen) und beim Start wieder geladen — so übersteht ein Ergebnis auch
  einen **Host-App-Neustart** (Durabilität: App-Neustart, nicht Stromausfall).
  Ein Durchlauf hat seit v0.9.223 ein **Startfenster von 20 s**
  (`BTP_RETRY_FLUSH_BUDGET`): Er läuft innerhalb des Poll-Zyklus und
  schreibt nacheinander — ohne Grenze hielten zwanzig gestaute
  Ergebnisse bei trägem BTP den ganzen Zyklus minutenlang an (Liveticker,
  Auto-Vergabe, TL-Anzeige). Nach 20 s wird **kein weiterer Write mehr
  begonnen**; ein bereits laufender läuft aus (er kostet im Extremfall
  ~30 s, zwei TCP-Verbindungen), der Rest bleibt in der Queue und kommt
  beim nächsten Flush dran. Jeder Durchlauf beginnt eine Position weiter
  in der Queue, damit ein zäher Eintrag am Anfang die hinteren nicht
  dauerhaft blockiert.
- **Cloud:** Der Relay wartet auf die `ResultAck` nur noch **8 s** (statt 20 s),
  damit `pending`-Slots bei zäher Leitung schneller frei werden; der Client retryt
  ohnehin (idempotent).

## Match-Setup (Seiten- und Aufschlagwahl)

Sobald ein Match aufs Feld kommt, führt ein kurzer Assistent durch die
Aufstellung:

1. **Seitenwahl** – welches Team steht links?
2. **Aufschlag** – wer schlägt zuerst auf?
3. **Annahme** (nur Doppel) – wer nimmt den Aufschlag an?

- **Aufschlag/Annahme nach jedem Satz neu** (Doppel/Mixed, seit v0.9.105):
  Aufschläger und Annehmer können je Satz wechseln. Endet ein Satz und das
  Match läuft weiter, fragt das Tablet nach der **Satzpause** erneut
  „**Neuer Satz — wer schlägt auf?**" — die Auswahl ist auf das
  **Gewinnerteam des letzten Satzes** beschränkt (BWF: der Satzgewinner
  schlägt zuerst auf), danach folgt die Annehmer-Wahl im Gegnerteam. Bis
  zur Bestätigung ist die Zähltafel gesperrt. **Einzel** braucht keine Wahl
  und läuft mit getauschter Aufstellung automatisch weiter. Die Wahl
  übersteht einen Tablet-Reload (`serveSetupTeam` wird persistiert);
  „↩ Letzten Punkt zurück" in der Satzpause hebt sie wieder auf.
  **Schon in der Satzpause** (seit v0.9.351, Schiri-Feedback 08.11.2026):
  Das Pausen-Overlay zeigt im Doppel „**Aufschlag & Annahme jetzt
  festlegen**". Der Knopf öffnet dieselbe Wahl, während die Pause weiterläuft
  (`setup` ist dann nicht `playing`, das Overlay tritt zurück, die Pausenuhr
  steht klein im Wahl-Dialog). „← Zurück zur Pause" führt ohne Wahl zurück —
  die Wahl bleibt fällig und öffnet sonst wie bisher nach „Weiterspielen".
  Ist sie getroffen, kehrt das Overlay zurück; „Weiterspielen" fragt dann
  nicht noch einmal. Der Status an den Host bleibt `break_game`.
- **Zurück-Schritt:** Ab Schritt 2 gibt es einen **„← Zurück"**-
  Button. Er verwirft die zuletzt getroffene Wahl und springt einen
  Schritt zurück – so lassen sich Fehleingaben korrigieren, ohne das
  Match neu zuweisen zu müssen. (Bei der Per-Satz-Aufschlagwahl entfällt
  das Zurück: das Gewinnerteam steht durch den Satzstand fest.)
- **Sprache (seit v0.9.425):** Die Seite spricht **eine** Sprache —
  Deutsch oder Englisch, umschaltbar unter **⋯ Mehr** (Abschnitt
  „Sprache der Bedienoberfläche"). Vorher standen Titel und Hinweise des
  Assistenten und das Megafon-Popup in beiden Sprachen zugleich.
- **Kopfzeile bleibt sichtbar (seit v0.9.278):** Der Assistent deckt nur
  noch den Bereich unter der Kopfzeile ab. Feldname, Aufruf-Uhr,
  Sponsor-Leiste, Verbindungspunkt und **⋯ Mehr** (bis v0.9.422 das
  Zahnrad; Feldwechsel unter „Gerät") bleiben während der Seitenwahl
  sichtbar und antippbar —
  vorher lag der Scrim über allem, und ein Feldwechsel war erst nach
  der Aufstellung möglich. Technisch: `#setup-modal` beginnt bei
  `--kopf-hoehe`, die ein `ResizeObserver` aus der Kopfzeile misst; die
  anderen Overlays (Pause, Karten, Einstellungen) decken weiterhin alles.

### „Spiel beginnt" (seit v0.9.415)

Nach der Aufstellung zeigt die Leiste die Einspielzeit und darunter den
Knopf **Spiel beginnt**. Der Tipp setzt `STATE.spielBegonnen` (überlebt
Neuladen und Übernahme, zurückgesetzt bei Matchwechsel und „Zurück zur
Seitenwahl"), blendet die Einspielzeit aus und schickt sofort einen
`score_update` mit `playStarted: true` — ab dann jeder Stand dieses Spiels.
Der Host stempelt damit den Nettostart (`handle_score`, Spec
`spielzeiten-prognose`); ohne Tipp stempelt wie bisher der erste Punkt.
<!-- pruef: "Spiel beginnt" in src-tauri/assets/tablet.html -->

### Aufruf-Uhr in der Kopfzeile (seit v0.9.278)

Dieselbe Uhr „Zeit seit Aufruf" wie am Court-Monitor
([court-monitor.md](court-monitor.md), Plan 4), damit der Bediener am
Feld ohne Blick zum TV sieht, wie lange die Spieler schon gerufen sind:
`M:SS · 1. Aufruf`, ab den eingestellten Schwellen gelb **„2. Aufruf"**
und rot pulsierend **„Letzter Aufruf"**.

- **Ab der Zuweisung**, also schon während der Seitenwahl. Sobald das
  Tablet **im Spiel** ist, weicht sie der vorhandenen **Spieldauer** —
  zwei Uhren nebeneinander wären mehr Verwirrung als Nutzen. „Im Spiel"
  heißt: die Aufstellung ist bestätigt (ab da läuft die Spieldauer), oder
  es stehen Punkte (Mid-Game-Einstieg), oder das Spiel ist beendet
  (Walkover/Aufgabe). Auch **serverseitig bekannte Punkte** zählen: Ein
  Ersatz-Tablet ohne lokalen Stand sieht am `sets`-Feld der Antwort, dass
  längst gespielt wird, und zeigt nicht „Letzter Aufruf" in ein laufendes
  Spiel hinein. Die Multifeld-Übersicht am TV blendet ihren Chip erst mit
  dem ersten Punkt aus, die Einzelanzeige lässt die Uhr weiterlaufen —
  in der kurzen Spanne zwischen Aufstellung und erstem Punkt können Tablet
  und TV also verschieden aussehen.
- **Gleicher Schalter wie die Displays:** Sie hängt an
  **Einstellungen → Aufruf-Timer → aktivieren** (standardmäßig aus) und
  nutzt dessen Schwellen. Timer aus → keine Uhr am Tablet, wie am TV.
- **Datenquelle:** der bestehende 30-s-Abruf von `/health` für den
  Uhr-Abgleich, jetzt mit `court=<CourtID>` (schmaler Abruf, Spec
  monitor-livestand-push S7). Die Antwort trägt `match_id`, `sets` und
  `on_court_since_ms` des eigenen Felds sowie `callTimer`; gerechnet wird
  gegen die **Server-Zeit**. Bei `match_assigned` fragt das Tablet sofort
  nach, statt bis zu 30 s zu warten. LAN und Cloud identisch, kein neuer
  Wire-Typ; im Cloud-Modus kommt die neue Tablet-Seite mit dem
  automatischen Relay-Deploy beim Merge.
- **Wächter gegen falsche Stempel:** Nur die jüngste Antwort schreibt
  (30-s-Takt und Sofort-Abruf können sich überholen); eine Antwort, deren
  `match_id` nicht zum gehaltenen Spiel passt (Feldwechsel im Flug,
  Cache-Stand von vor der Zuweisung), setzt den Stempel auf leer; kennt
  der Server das Feld noch gar nicht (Relay direkt nach dem Neustart),
  bleibt der letzte Stand stehen. In beiden Fällen fragt das Tablet nach
  3 s nach, höchstens fünfmal je Zuweisung.
- Stufenlogik in `src/io/aufrufUhr.mjs` (Test `scripts/test-aufruf-uhr.mjs`),
  Inline-Kopie in `tablet.html`. Auf schmalen Geräten (≤ 640 px) zeigt
  die Marke nur die Zeit, die Farbe trägt die Stufe — damit „⋯ Mehr"
  rechts erreichbar bleibt.
- **Bekannte Grenzen (vorbestehend, gelten für die TV-Uhr genauso):** Im
  Cloud-Modus rechnet die Uhr Relay-Zeit gegen einen Host-Stempel, eine
  falsch gehende Turnier-PC-Uhr geht 1:1 in die Anzeige ein
  (Roadmap „Cloud-Aufruf-Uhr driftet"). Seit v0.9.279 übernimmt der erste
  Abgleich nach einem Neustart des Turnier-PCs den persistierten
  Bruttostart aus `match-times.json` — die Uhr läuft nach einem Update
  weiter statt bei null zu beginnen (Spec `update-im-turnierbetrieb`).

## Seiten und Mannschaften korrigieren (seit v0.9.319)

Spec [features/tablet-seiten-korrigieren.md](features/tablet-seiten-korrigieren.md),
[ADR 0067](adr/0067-mannschaften-berichtigt-kipp-ereignis.md). Bedienung im
Handbuch-Kapitel [tablet-bedienen.md](tablet-bedienen.md).

Der Eintrag **⇄ Seiten / Mannschaften korrigieren** (Mehr-Menü, ohne PIN —
bis v0.9.422 ein Knopf ⇄ in der Kopfzeile; in Pause und Ergebnis-Ansicht ein
eigener Knopf, weil deren Overlays die Kopfzeile verdecken) öffnet zwei
Eingriffe:

| Eingriff | Zustand | Gemeldeter Stand | Gesendet |
|---|---|---|---|
| **Seiten tauschen** | wie der automatische Seitenwechsel (`seitenGetauscht` = `swapSides`) | bleibt | nur Stand (`state_sync`/`score_update`) |
| **Mannschaften tauschen** | `teamOnSide` a↔b, `rallyLog` A↔B, `serveSetupTeam` und lokale Karten kippen, `positions` nach Listenposition, `retiredWinner` → neu wählen | kippt (A:B → B:A, alle Sätze) | `score_update`, `rally_sync`, Ereignis `teams_corrected` + `match_event_sync` |

- **Freigabe** (`korrekturErlaubt`): Match + Aufstellung, `setup === 'playing'`,
  nicht `pendingResult`/`submittedOk`/`finalized`/`locked`/`occupied`. Die
  Ergebnis-Ansicht vor dem Abschicken zählt dazu.
- **Eigener Undo-Schritt:** Der Eingriff legt einen Snapshot mit Marker
  `korrektur: {art, eventId, folgeIds, serveSetupTeamVorher}` auf `history`.
  Bei „Mannschaften tauschen" trägt er — als einziger Undo-Stand — eine
  Vollkopie des Punktverlaufs (siehe „Gespiegelter Zustand: Format 2").
  `undo()`, `reopen()`, `setupBack()` und der Rückgängig-Knopf in der Pause nehmen ihn
  zuerst zurück (`korrekturZuruecknehmen`): Snapshot zurück, Ereignisse per
  `retract` am selben Anker, Karten zurückkippen.
- **Doppel:** Nach „Mannschaften tauschen" im laufenden Spiel setzt das Tablet
  `serveSetupTeam` auf das aufschlagende Team und `berichtigtAbfrage` — die
  Aufschläger-/Annehmer-Abfrage öffnet sofort (in einer Pause über `endBreak`).
  Ihr `serve_start` trägt `phase: 'play'` und den aktuellen Anker; der Zettel
  setzt die Rotation dort neu auf. Steht die Satzbeginn-Abfrage schon an, wird
  nur `serveSetupTeam` gekippt.
- **Anker im beendeten Spiel** (`korrekturAnker`): der letzte gespielte Satz,
  nie Satz n+1 (würde bei best of 5 von `is_valid` verworfen).
- **Deckel:** Ohne Platz für Korrektur, Aufschlagfolge und deren Rücknahmen
  (`platzFuerKorrektur`) ist „Mannschaften tauschen" ausgegraut.
- **Kompatibilität:** Nur wenn der `MatchBrief` `teamsCorrection: true` trägt,
  wird „Mannschaften tauschen" angeboten (`STATE.hostKannBerichtigung`, bei
  jedem `match_assigned` frisch gesetzt). Eine ältere App verwürfe Syncs mit der
  neuen Ereignisart.
- Reine Logik in `src/io/seitenKorrektur.mjs` (Test
  `scripts/test-seiten-korrektur.mjs`), Inline-Kopie in `tablet.html`.
- Deutung beim Host: `tablet/berichtigung.rs` `in_endkoordinaten` — siehe
  [schiedsrichterzettel.md](schiedsrichterzettel.md) und
  [punktverlauf.md](punktverlauf.md).

## Ballzähler in der Kopfzeile (seit v0.9.399)

Trägt der `MatchBrief` `shuttleCounter: true`, zeigt die Kopfzeile
**−**, Federball-Symbol (Inline-SVG `.federball`) mit Zahl, **+** (`#ball-zaehler`). Die Zahl (`STATE.shuttles`, 0–99) liegt im
gespiegelten Stand, aber außerhalb des Undo-Stapels; `submit` legt sie als
`shuttles` in den Ergebnis-Body. Ab dem Übermitteln ist sie eingefroren. Ein
älterer Turnier-PC sendet das Feld nicht — dann gibt es keinen Zähler und kein
`shuttles` im Body. Alles Weitere: [ballzaehler.md](ballzaehler.md).

## Zählen hinter dem Feld: Anordnung vorn/hinten (seit v0.9.283)

Der Bediener sitzt oft nicht seitlich am Netz, sondern **hinter dem Feld** an
der Grundlinie. Von dort sind die Teams nicht links/rechts, sondern
**vorn/hinten** — deshalb kennt die Zählansicht zwei Anordnungen (Spec
[features/zaehltafel-anzeige-huelle.md](features/zaehltafel-anzeige-huelle.md),
Erweiterung 06.09.2026):

- **Nebeneinander** (bisher): Plus-Knöpfe links und rechts, Court quer mit
  dem Netz senkrecht.
- **Übereinander**: der Plus-Knopf für die **ferne Seite oben**, für die
  **nahe Seite unten** („Hinten"/„Vorne" statt „Rechts"/„Links"); der Court
  steht hochkant mit dem Netz waagerecht, der Satzstand zeigt oben die ferne,
  unten die nahe Seite. Die Seitenwahl fragt „Welches Team steht vorne
  (unten)?", die Spielerwahl bei Karten sagt „vorne/hinten". Der Federball
  sitzt auch hier im Aufschlagfeld hinter der vorderen Aufschlaglinie — die Zellen sind so
  gedreht, dass die rechte Hand jedes Spielers stimmt (oben: rechtes
  Aufschlagfeld links, unten: rechtes Aufschlagfeld rechts).
- **Platzaufteilung (seit v0.9.284):** Die Plus-Knöpfe sind bewusst
  flache Leisten über die ganze Breite (etwa 5,5 rem hoch) statt eines
  Fünftels der Höhe; der Court bekommt die ganze Höhe der Mittelzeile, und
  der Satzstand (mit Rückgängig-Knopf und ggf. Schiri-Ansage) steht **rechts
  neben dem Court**, senkrecht mittig (ab 480 px Bildschirmbreite; auf
  Handys bleibt der Satzstand über dem Court). Am Fire HD 10 wächst der
  Court so von
  225 × 500 auf rund 410 × 900 Pixel. Dieselbe Idee gilt im Querformat
  (nebeneinander): Die Plus-Spalten sind dort etwa 9 rem breit statt eines
  Fünftels der Breite, der Court wird gut zwei Drittel größer. Die Knöpfe
  bleiben in beiden Fällen ein Tippziel über die volle Breite bzw. Höhe.
- **Wahl** unter „⋯ Mehr → Feld wechseln · Anzeige …" (hinter der PIN),
  Eintrag „Anordnung" reihum:
  **automatisch** (Standard: Hochformat → übereinander, Querformat →
  nebeneinander; Drehen des Tablets schaltet live um, mitten im Spiel, ohne
  Neuladen) · **nebeneinander (links–rechts)** · **übereinander
  (vorn–hinten)**. Die Wahl gilt je Gerät (`localStorage`), nicht je Feld —
  sie beschreibt, wo das Tablet steht.
- **Schiri-Leiste** (seit v0.9.414): Im Querformat nimmt sie den Platz, den
  der Court nicht braucht (ihm bleiben
  26vh; vorher war bei 30vw Schluss — die Eröffnungsansage lief dort aus dem
  Bild), im Hochformat bis 46vw (mit
  „Große Schrift" 50vw). Die Ansage wird eingepasst, siehe
  [Schiri-Modus](umpire-mode.md), Abschnitt „Schriftgröße".
- **Nichts an der Zähllogik ändert sich:** intern bleibt alles links/rechts
  (Seitenwechsel, Aufschlagfolge, Ergebnis, Spiegel zum Host); „vorne" ist
  die Seite „links". Ein Wechsel der Anordnung mitten im Spiel dreht nur die
  Darstellung — wer unten stand, steht danach links.
- **Waagerecht bleiben** die Satz-Historie unter dem Satzstand (`1: 21:18`),
  der Endstand-Dialog („Ergebnis eintragen": Eingabepaar und Untertitel)
  und die Zusammenfassung beim Beenden: dort steht links die Seite „vorne",
  rechts die Seite „hinten". Die Schiri-Ansage „zu meiner Rechten/Linken"
  ist DBV-Wortlaut aus Sicht des Schiedsrichterstuhls (siehe
  [umpire-mode.md](umpire-mode.md)) und dreht nicht mit.

## Am Tablet: Pausen, Court-Grafik, Akkustand

- **Offizielle Pausen** (BWF): Bei 11 Punkten im Satz blendet das Tablet
  eine 60-Sekunden-Pause ein, zwischen den Sätzen eine 2-Minuten-Pause –
  je mit Countdown. Während der Pause ist die Zähltafel gesperrt.
  **Seit v0.9.207 endet die Pause nicht mehr automatisch bei 0**
  (ADR [0028](adr/0028-pause-haelt-bis-weiterspielen.md), Spec
  `spielzeiten-prognose` E9): Nach Ablauf zählt die Anzeige rot hoch
  („überzogen +0:37"), bis der Schiedsrichter „Weiterspielen" tippt — die
  Turnierleitung sieht die Überziehung feldgenau in TL-Web. Auch ein
  Reload/eine Geräte-Übernahme behält eine (auch überzogene) Pause bei.
  Der Pausen-Beginn (`startedAt`, Server-Zeit) reist im gespiegelten
  Spielzustand mit; die Behandlungspause erscheint in TL-Web als
  „Behandlung seit …".
  Auch die **Zettel-Ereignisse** (Karten, Behandlung, Rücknahmen) tragen
  seit der Verletzungsunterbrechung (ADR 0095) diese Server-Zeit statt der
  Tablet-Uhr; ein Undo verschiebt Behandlungen, statt sie zurückzunehmen
  (Details in [schiedsrichterzettel.md](schiedsrichterzettel.md)).
  Damit die Server-Zeiten gegen die richtige Uhr laufen, gleicht das Tablet
  seine eigene alle 30 s über `…/health` ab. **Seit v0.9.243 mit dem
  Basis-Pfad** — vorher war der Abruf absolut geschrieben und landete im
  Cloud-Modus auf `badhub.de/health` statt am Relay; der Abgleich fand dort
  also gar nicht statt, und die Pausen-Enden liefen gegen die ungeprüfte
  Tablet-Uhr.
- **Spieldauer**: läuft als MM:SS in der Kopfzeile ab Matchstart.
- **Court-Grafik**: zeigt Aufschläger (markiert mit einem **Federball**,
  dessen Korken in Flugrichtung zum diagonal gegenüberliegenden
  Aufschlagfeld zeigt; seit v0.9.458 ein eigenes Element `#aufschlag-ball`
  im Aufschlagfeld hinter der vorderen Aufschlaglinie, das bei jedem
  Wechsel ins neue Feld gleitet — `setzeAufschlagBall`, Drehung auf dem
  kürzesten Weg, ohne Flug nach Ausblenden/Ansichtswechsel) und Annehmer auf
  dem Spielfeld – im Einzel ein Name je Hälfte, im Doppel zwei.
- **Verein (optional)**: Ist die turnierweite Vereins-Anzeige im Setup
  („Vereine anzeigen") eingeschaltet, steht unter dem Spielernamen klein der
  **Vereinsname** und/oder das **Vereinslogo**. Der Name steht voll da,
  solange die Zelle Platz hat, und wird erst an der Zellbreite mit „…"
  gekürzt (bis v0.9.457 fest nach 14 Zeichen). Die beiden Schalter reisen
  **in-band** mit der Paarung (`MatchBrief.show_club_names/logos`), das Tablet
  übernimmt eine Änderung also mit der nächsten Zuweisung ohne Neuladen.
  Standard aus. Logos laden im LAN vom Turnier-PC (`/info/club-logo`,
  offline-fähig, unscharfes Namensmatching); im Cloud-Modus direkt über den
  öffentlichen badhub-Resolver (`/api/v1/club-logo`, exakter Name). Fehlt
  eines, bleibt es beim Namen.
- **Punktverlauf** ([punktverlauf.md](punktverlauf.md)): Das Tablet
  protokolliert jeden Ballwechsel (`rallyLog`, überlebt Reload und
  Geräte-Übernahme) und meldet ihn dem Turnier-PC (`rally`-Frame; nach
  Undo/Reconnect/Übernahme ein kompletter `rally_sync`). Der „📈
  Verlauf"-Knopf am Score-Board zeigt je Satz ein Liniendiagramm — aus
  den lokalen Daten, funktioniert also auch offline.
- **Akkustand**: Android-Tablets melden ihren Akkustand an die
  Felder-Übersicht in bts-light – so sieht die Turnierleitung, wenn ein
  Tablet getauscht werden sollte. iPads/Safari geben den Akkustand aus
  Datenschutzgründen nicht her; dort bleibt die Anzeige leer. Seit
  v0.9.293 zeigt das Tablet den Stand **auch selbst** — siehe
  [Akkustand am Tablet](#akkustand-am-tablet-seit-v09293).
- **Kein Ton am Tablet (bewusst):** Das Tablet gibt **weder Gong noch
  Sprachansage** aus – es ist ein reiner Spielzettel am Feld. Gong und
  Ansage laufen ausschließlich auf den Ansage-Rechnern (Turnierleitung +
  ferne-Halle-Slave, `src/io/announcer.ts`), nie in `tablet.html`.

## Aufgeräumte Bedienung (Usability-Durchgang, v0.9.425)

Nach vielen einzelnen Erweiterungen wurden alle Ansichten im Demofeld bei
1280×800, 962×601 (Fire HD 8) und 800×1280 (hochkant) durchgesehen. Geändert:

- **Nur noch ein ↩.** Die Rückgängig-Knöpfe in der Kopfzeile
  (`#undo-btn-top`) und am Satzstand sind entfallen; es bleibt der eine in
  der Fußleiste (siehe „Mehr-Menü, ein Zurück-Knopf, Warte-Ansicht" unten).
  Die Kopfzeile hatte zuvor bis zu elf Elemente.
- **Kopfzeile einzeilig.** Feldname und Spiel enden bei Platzmangel mit „…"
  statt über drei Zeilen umzubrechen. Unter 1000 px Breite steht bei
  bestehender Verbindung nur der grüne Punkt (`.conn:has(.dot.ok)`); andere
  Zustände und der Übungshinweis bleiben Text. Ohne `:has` bleibt alles wie
  vorher.
- **Satzstand größer.** Neben dem Stand steht kein Knopf mehr — „📈 Verlauf"
  sitzt rechts in der Fußleiste (`.subtle`, erscheint mit dem ersten
  Ballwechsel). Die Tafel wird dadurch flacher, die Ziffern wachsen im
  Querformat auf `clamp(1.9rem, 8.5vmin, 4.4rem)` (hochkant gilt weiter die
  eigene Deckelung).
- **Spielende.** Knöpfe als eine Spalte gleicher Breite (vorher wuchsen sie
  über das allgemeine `button { flex: 1 }` zu hohen Blöcken). „Spiel wieder
  öffnen" ist nur noch ein umrandeter Nebenknopf (seit Runde 2 neutral statt
  rot, siehe „Ein Wort je Sache" unten). Die Satzstände stehen als
  Tabelle mit dem Sieger oben (`renderEndstand`/`siegerSeite`, siehe
  „Endstand-Tabelle" unten): Gespeichert sind sie nach Seiten, und nach dem
  letzten Satzwechsel stand der Verlierer links — unter dem Siegernamen las
  man „16:21 · 18:21".
- **Pausen.** Der Seitenwechsel steht als Band `#break-wechsel` im Overlay (in
  jeder Satzpause und bei der Punktepause im Entscheidungssatz); der Toast
  `#switch-toast` erscheint nur noch ohne Pause — er lag vorher über
  Hinweistext und Knöpfen. Hinweistexte gekürzt.
- **Menü.** Scrollt bei Überlauf (vorher lagen Titel und „Schließen" bei
  800 px Höhe außerhalb des Schirms); ab 700 px zweispaltig. Aufbau siehe
  nächster Abschnitt.
- **Dialoge.** „Abbrechen"/„Schließen"/„Zurück" (Klasse `.opt.abbrechen`)
  sind ruhige Rahmen-Knöpfe auf eigener Zeile statt gleichwertiger weißer
  Karten — in „Spiel beenden?" sah Abbrechen wie eine vierte Beendigungsart
  aus. Haupthandlungen in Dialogen sind gefüllt (`.opt.primaer`).
- **Fehler „Ergebnis eintragen".** „Aktueller Satz (läuft)" stand auch ohne
  Haken da: Ein Inline-`style="display:flex"` schlug das `hidden`-Attribut.

### Mehr-Menü, ein Zurück-Knopf, Warte-Ansicht

Zweiter Teil desselben Durchgangs (ebenfalls v0.9.425). Leitgedanke: Was bei
jedem Ballwechsel gebraucht wird, steht offen da; alles Seltene liegt hinter
**einem** Knopf, und nur was das Gerät verstellt, hinter der PIN.

- **Kopfzeile:** rechts nur noch „📣 Turnierleitung" (`#megaphone-btn`,
  ausgeblendet statt ausgegraut, solange nicht gezählt wird) und „⋯ Mehr"
  (`#mehr-btn`). Beide tragen Text (`.header-btn.mit-text`); bis 760 px Breite
  bleibt nur das Zeichen, damit der Feldname nicht abgeschnitten wird. Die
  Knöpfe sind neutral gefärbt (`.neutral`) — Rot bleibt Team B, Zerstörendem
  und der überzogenen Uhr vorbehalten. ⇄ und ✚ sind aus der Kopfzeile ins
  Menü gewandert.
- **Mehr-Menü** (`#settings-modal`, drei Ansichten über
  `zeigeMenueAnsicht('menue' | 'pin' | 'geraet')`):
  1. **Mehr** (ohne PIN): Abschnitt „Spiel" mit „Ergebnis eintragen …",
     „Spiel beenden …", „⇄ Seiten / Mannschaften korrigieren",
     „✚ Verletzung · Behandlung"; Abschnitt „Schiedsrichter" mit
     „Schiri-Modus: an/aus"; Abschnitt „Gerät" mit „Feld wechseln ·
     Anzeige …". `renderMenue` **blendet aus**, was gerade nicht geht (kein
     Spiel, Spielende, gesperrt) — ausgegraute Einträge erklärten nie, warum
     sie nicht gehen. Ohne einen einzigen Spiel-Eintrag fällt auch die
     Abschnitts-Überschrift weg.
  2. **PIN** — nur vor „Gerät". ✕ führt zurück ins Menü, nicht hinaus.
  3. **Gerät**: Feld wechseln, Anzeige (nur Spielstand), Anordnung, Große
     Schrift, Vollbild. Solange die PIN verlangt würde, trägt der
     Menü-Eintrag ein 🔒 (`pinFreigabeAktiv()`; im Demofeld nie).
- **Schiri-Modus ohne PIN.** Bewusste Entscheidung (15.11.2026): Der Modus
  verstellt nichts am Gerät und überträgt nichts; die PIN hielt nur
  Schiedsrichter auf, die sie nicht kannten. Geschützt bleibt, was ein Feld
  lahmlegen kann — der Feldwechsel und die Anzeige.
- **Menü schließt vor dem Dialog** (`ausMenue`): Das Menü liegt auf
  `z-index` 28, die Dialoge („Spiel beenden?", Korrektur, Ergebnis) darunter.
  Ein Eintrag schließt deshalb erst das Menü und öffnet dann seinen Dialog.
- **Ein Zurück-Knopf** (`#undo-btn-bottom`, Fußleiste links, Amber). Sein
  Text sagt, was er tut (`undoText`): „↩ Punkt für Links zurück" (Seite aus
  `seiteDesLetztenPunkts`: Vergleich des obersten `history`-Schnappschusses
  mit dem aktuellen Stand **in Team-Koordinaten**, damit ein Seitenwechsel
  dazwischen nicht die falsche Seite nennt; in der Anordnung „übereinander"
  „Vorne"/„Hinten" über `seiteWort`), „↩ Korrektur zurücknehmen", „↩
  Aufstellung ändern" (frisch nach dem Setup) oder — wenn sich die Seite
  nicht eindeutig ergibt, etwa nach einem Satzende oder einem eingetragenen
  Zwischenstand — „↩ Letzten Punkt zurück". Bewusst **Seiten, keine Namen**:
  Zähltafelbediener kennen die Spieler oft nicht.
- **Fußleiste** (`#fussleiste`): Zurück-Knopf und „📈 Verlauf"; ohne Spiel
  ausgeblendet. „Ergebnis eintragen …" und „Spiel beenden …" liegen im Menü.
- **Warte-Ansicht** (`renderWarten`): Feldname groß, darunter „Warte auf das
  nächste Spiel" mit einem Satz Erklärung. Fehlt die Verbindung länger als
  `OFFLINE_HINWEIS_MS` (10 s, gemessen ab `ws.onclose` bzw. Seitenstart),
  steht dort „Keine Verbindung zum Turnier-PC" — vorher sah ein Tablet ohne
  WLAN genauso aus wie eines, das nur auf ein Spiel wartet. Der Watchdog-Takt
  frischt die Ansicht auf; im Demofeld gibt es den Hinweis nicht. Gemessen
  wird die **eigene** Verbindung des Tablets — im Cloud-Modus also die zum
  Relay. Steht die, während der Turnier-PC selbst offline ist, bleibt es bei
  „Warte auf das nächste Spiel".

### Tipp-Rückmeldung und Satzpunkt am Stand

Dritter Teil (ebenfalls v0.9.425):

- **Sperre unsichtbar, Ziffer leuchtet.** Der Doppel-Eingabe-Schutz
  (`SCORE_COOLDOWN_MS`, 700 ms) dimmte die +1-Flächen bisher auf 40 % — nach
  jedem Punkt sah das wie eine Störung aus. Jetzt nimmt `.plus-btn.cooling`
  nur noch keine Tipps an. Die Rückmeldung „gezählt" gibt die Ziffer selbst
  (`zifferLeuchten`, Klasse `.gezaehlt`, 450 ms: kurz größer, amber
  nachleuchtend; mit `prefers-reduced-motion` nur das Leuchten). Sie
  leuchtet auf der Seite, auf der der Punkt **jetzt steht** — nach dem
  Seitenwechsel im Entscheidungssatz also gegenüber; nach einem Satzende
  (Stand wieder 0:0) gar nicht.
- **Satz-/Spielpunkt am Stand** (`#punkt-lage`, `renderPunktLage`): eine
  Marke **an der Stelle** der Satzbezeichnung („Satz 2 · best of 3 · bis
  21"), in beiden Betriebsarten. Die Bezeichnung behält unsichtbar ihren
  Platz (`.set-zeile.mit-lage`), die Marke liegt darüber — stünde sie
  daneben, bräche die Zeile im Hochformat um und das Feld spränge bei jedem
  Satzpunkt (nachgemessen, Review-Befund). Sie spricht in
  **Seiten** („Satzpunkt links", übereinander „vorne"/„hinten", sonst
  „Satzpunkt beide") und trägt die Farbe der Seite; `umpPunktLage()` liefert
  dafür zusätzlich `seite`. In einer Pause und nach dem Spielende steht sie
  nicht. Die Regel selbst ist unverändert (`src/io/satzpunkt.mjs`); das
  Abzeichen in der Schiri-Leiste zeigt nur noch Karten.

### Endstand-Tabelle und Autovervollständigung

Vierter Teil (ebenfalls v0.9.425):

- **Endstand als Tabelle** (`renderEndstand`, `table.endstand#set-summary`):
  eine Zeile je Mannschaft, die Sätze als Spalten, der Sieger oben und in
  Gold; je Satz ist die gewonnene Zahl hell (`td.gewonnen`), die verlorene
  gedämpft. Hell ist nur ein wirklich **gewonnener** Satz
  (`setWinnerSide`): Bei einer Aufgabe steht der abgebrochene Satz mit in der
  Tabelle, dessen höhere Zahl bleibt gedämpft. Die Zeile
  „21:16 · 18:21 · 21:15" musste man im Kopf den Namen zuordnen. Die Namensspalte kürzt mit „…" (der volle Siegername steht im
  Banner darüber); ohne Aufstellung heißen die Zeilen „Links"/„Rechts", ohne
  Satz (Kampflos) bleibt die Tabelle weg. Aufgebaut per `textContent`, nie
  per `innerHTML` — die Namen kommen aus BTP.
- **Autovervollständigung im Ergebnis-Dialog** (`src/io/satzErgaenzen.mjs`,
  Inline-Kopie `satzErgaenzen`/`gegenfeldNach`, Test
  `scripts/test-satz-ergaenzen.mjs`, Drift in
  `scripts/test-inline-kopien.mjs`): Wer nachträgt, tippt die Punkte des
  Verlierers — die des Siegers stehen damit fest. Unter „Ziel − 1" bekommt
  das Gegenfeld das Ziel (11 → 21), bei „Ziel − 1" die Verlängerung
  (20 → 22, höchstens `satzObergrenze`), ab dem Ziel **nichts** (21 kann
  21:0 bis 21:19 sein). Der Vorschlag ist gelb hinterlegt (`.es-vorschlag`),
  folgt der Eingabe („1" → 21, „11" → 21, „20" → 22) und verschwindet, wenn
  sie keinen mehr hergibt. Ein von Hand gesetzter Wert wird **nie**
  überschrieben — eine **0 gilt als leer** (neben einem Verlierer-Stand
  kann sie in einem beendeten Satz nicht stimmen). Der Merker „ist ein
  Vorschlag" hängt am Satz-Objekt (`SATZ_VORSCHLAG`, eine `WeakMap`), nicht
  an der Zeile: „+ Satz" baut alle Zeilen neu, und der Vorschlag soll danach
  weiter der Eingabe folgen. Nur in den
  Zeilen beendeter Sätze — der laufende Satz im Weiterzählen-Modus ist ja
  gerade nicht zu Ende — und nicht im Zeitformat (`target ≥ 99`). Die
  Plausibilitätsprüfung beim Übernehmen bleibt unverändert und gilt auch
  für Vorschläge. Beim Antippen wird der Feldinhalt markiert, damit die
  vorbelegte „0" überschrieben statt ergänzt wird.

### Setup: Schrittzähler und Feldbild

Fünfter Teil (ebenfalls v0.9.425), siehe auch „Match-Setup" weiter oben.

- **„Schritt n von m"** (`#setup-schritt`, `setupSchritt()`): Über der Frage
  steht, wo man ist. Am Spielbeginn und beim Einstieg in ein laufendes Spiel
  sind es Seite → Aufschläger → Annehmer (Einzel: zwei Schritte). Die
  Aufschlagwahl je Satz und die Neuabfrage nach „Mannschaften tauschen"
  beginnen beim Aufschläger (`serveSetupTeam` gesetzt) und zählen
  „1 von 2". Gibt es nur eine Frage, bleibt der Zähler weg. Vorher wusste
  niemand, ob nach dem Aufschläger noch etwas kommt.
- **Feldbild statt Kachelreihe** (`baueSetupFeld`, `.setup-feld`): Aufschläger
  und Annehmer wählt man auf einem kleinen Feld — jede Mannschaft auf ihrer
  Hälfte (so wie in Schritt 1 gewählt), dazwischen das Netz, darüber
  „links"/„rechts" bzw. „vorne"/„hinten". In der Anordnung übereinander liegt
  die nahe Hälfte unten. Vorher standen vier gleiche Kacheln nebeneinander,
  und wer zu wem gehört, musste man an der Randfarbe und am Zusatz „mit …"
  ablesen (`renderPartnerHint` ist entfallen).
- **Wer nicht wählbar ist, steht trotzdem da** (`.fest`, gestrichelt): Bei der
  Annehmer-Wahl die aufschlagende Mannschaft — der gewählte Aufschläger gelb
  hinterlegt mit „schlägt auf" —, bei der Aufschlagwahl je Satz die
  Mannschaft, die den Satz verloren hat. Das Bild bleibt so vollständig.
- Aufgebaut per DOM und `textContent`, nie per `innerHTML` — die Namen kommen
  aus BTP. Die Seitenwahl (Schritt 1) bleibt bei zwei großen Kacheln: Dort
  steht ja noch niemand auf einer Seite.

### Ein Wort je Sache, Rot nur mit Bedeutung

Sechster Teil (ebenfalls v0.9.425).

- **„Spiel", nicht „Match".** Alle Texte am Tablet sagen „Spiel" (vorher
  gemischt: „Spiel beenden", aber „Match wieder öffnen", „wer gewinnt das
  Match?"). Im Code bleibt `match` der Name der Sache.
- **„Korrektur" heißt nur noch eines:** das ⇄ **Seiten / Mannschaften
  korrigieren** samt „↩ Korrektur zurücknehmen". Vorher trugen drei
  verschiedene Handlungen das Wort:

  | bis v0.9.422 | jetzt |
  |---|---|
  | „Korrektur — Match wieder öffnen" (Spielende) | „Spiel wieder öffnen" |
  | „↩ Korrektur — letzter Punkt zurück" (Pause) | derselbe Text wie am Rückgängig-Knopf der Fußleiste (`undoText`): in der Punktepause „↩ Punkt für Links zurück", in der Satzpause „↩ Letzten Punkt zurück" (die Seiten sind dann schon getauscht, ein Seitenwort führte in die Irre) |
  | „Korrektur nur über die Turnierleitung" (Ergebnis fest) | „Änderung nur über die Turnierleitung" (`src/io/abschlussAnsicht.mjs`) |

- **Rot** steht nur noch für vier Dinge: die **rechte Seite** (`--team-b`:
  +1-Fläche, Stand, Marke, Rand im Feldbild), **Zerstörendes** („Spiel
  abbrechen · Aufgabe", „Court übernehmen", Diagnose löschen, rote Karte),
  eine **überzogene Uhr** (Pause, Einspielzeit, Aufruf) und eine **Störung**
  (Verbindung weg, Akku ≤ 10 %). „Spiel wieder öffnen" zerstört nichts und
  ist deshalb neutral umrandet.
- Im Feldbild des Setups folgt die Randfarbe der **Seite**, nicht der
  Mannschaft — nach einem Seitenwechsel stünde sonst Rot neben der blauen
  +1-Fläche.

### Sprache der Bedienoberfläche

Siebter Teil (ebenfalls v0.9.425). Vorher standen einzelne Texte in beiden
Sprachen zugleich („← Zurück · Back", „Spiel beenden? · End the match?"),
die meisten nur deutsch. Jetzt spricht die Seite **eine** Sprache, und die
wählt, wer zählt: **⋯ Mehr → Sprache · Language → Deutsch / English**, ohne
PIN.

- **Je Gerät.** Die Wahl liegt im `localStorage` (`badhub.tablet.sprache`),
  nicht am Feld — sie überlebt Feldwechsel, Neuladen und das Demofeld. Der
  Turnier-PC erfährt davon nichts; es gibt keinen Standard je Turnier.
- **Ohne Neuladen.** `setzeSprache` zeichnet die Seite neu; ein laufendes
  Spiel, eine Pause und offene Uhren bleiben, wie sie sind.
- **Ein Wörterbuch, deutsch als Schlüssel** (`EN` in `tablet.html`):
  `t('Spiel beenden?')` liefert den englischen Text oder — fehlt er — den
  deutschen. Platzhalter stehen als `{name}`. Festes HTML trägt `data-t`
  (bzw. `data-t-title`/`data-t-aria`) und wird von `statischUebersetzen`
  umgeschrieben. Die Inline-Kopien aus `src/io/` bleiben unberührt; übersetzt
  wird an der Anzeigestelle (`geparktBand`, `abschlussStatus`, …).
- **Was deutsch bleibt — bewusst:**
  - die **Ansagen des Schiri-Modus** samt Karten-Ansagen: Sie werden in der
    Halle vorgelesen, und das Regelwerk gibt den Wortlaut vor,
  - der **Ablehnungsgrund vom Turnier-PC** und alles, was aus BTP kommt
    (Feldname, Klasse, Namen),
  - die **Diagnose** (für die Turnierleitung und den Support).
- **Demofeld:** Feldname („Practice court"), Wasserzeichen („PRACTICE", per
  CSS an `html[lang]`) und die Übungsspiele folgen der Sprache.
- **Vollständigkeit ist geprüft:** `scripts/test-tablet-sprache.mjs` (CI)
  verlangt für jeden Text, der durch `t()` oder `data-t` läuft, einen
  englischen Eintrag, lässt keine verwaisten Einträge zu und vergleicht die
  Platzhalter. Ein neuer Text ohne Übersetzung macht die CI rot.

## Akkustand am Tablet (seit v0.9.293)

Im Kiosk fehlt die Android-Statusleiste — den Akkustand eines Tablets
sah man bisher nur am Turnier-PC. Jetzt zeigt jede Tablet-Seite ihn selbst,
klein und ohne Bedienung:

- **Zählen (`/court/<id>`):** in der Kopfzeile links vom Verbindungs-Punkt
  — sichtbar beim Warten auf die Zuweisung, während der Seiten-/Aufschlag-
  wahl (das Setup beginnt unter der Kopfzeile), beim Zählen und im
  Ergebnis.
- **Feldwahl (`/felder`):** rechts in der Kopfleiste.
- **Anzeige-Hülle (`/anzeige`):** links neben dem Zahnrad, so dezent wie
  dieses.

Darstellung `🔋 73 %`, am Netz `⚡ 73 %`. Unter **20 %** orange, unter
**10 %** rot — nur Farbe, kein Hinweisfenster, nichts blockiert. Ohne Quelle
(iPad; LAN-http ohne Kiosk-App) bleibt das Feld unsichtbar statt „–".

**Quellen** (dieselben wie für die Meldung an den Turnier-PC, in dieser
Reihenfolge): die Brücke der [Kiosk-App](tablet-android-app.md)
(`window.fully.getBatteryLevel()`/`isPlugged()`, funktioniert auch über
http) — sonst die Web-Battery-API des Browsers (nur Android/Chrome im
Secure Context, also Cloud oder LAN-TLS). Die Brücke wird **einmal je
Minute** abgefragt, die Web-API liefert Ereignisse; die Anzeige hat keine
Animation und schreibt nur bei geändertem Text ins DOM — sie kostet selbst
keinen messbaren Akku. Liefert die Brücke beim Start nichts, steht einmalig
`battery_fully_failed` im Geräte-Log. Kanonische Logik in `src/io/akku.mjs` (Test
`scripts/test-akku.mjs`), Inline-Kopien in den drei Seiten; `tablet.html`
speist aus **einer** Quelle sowohl die Kopfzeile als auch den
`battery`-Frame an den Host.

Findet die Kiosk-App keinen Turnier-PC, gibt es keine Seite — dann zeigt die
**Wartekarte** der App den Akkustand selbst, mit denselben Zeichen und
Schwellen (seit v0.9.343, `kern/AkkuAnzeige.kt`, Drift-Test
`scripts/test-kiosk-akku.mjs`; Spec
[features/kiosk-akku-und-ausgang.md](features/kiosk-akku-und-ausgang.md)).

## Meldungen an die Turnierleitung

Zwei Meldungen gehen vom Tablet aus — ✚ über den Eintrag „✚ Verletzung ·
Behandlung" im Mehr-Menü (bis v0.9.422 ein Knopf in der Kopfzeile), 📣 über
den Knopf „📣 Turnierleitung" in der Kopfzeile:

- **✚ Verletzung/Behandlung** – unterbricht das Spiel; „Weiterspielen" hebt
  die Behandlungspause auf. Das Feld wird in der bts-light-Felder-Übersicht rot
  hervorgehoben. In der Behandlungspause gibt es zusätzlich **„Spiel
  abbrechen"** (siehe unten). Details zur Uhr im nächsten Abschnitt.

## Behandlungsuhr (Spec verletzungsunterbrechung, ADR 0095)

- **Uhr:** Nach ✚ zählt eine große Uhr `m:ss` hoch (über 59 Minuten weiter,
  z. B. „75:03"), darunter „Richtzeit 5:00 (Turnier-Vorgabe)". Ab der Richtzeit
  wird sie rot, der Titel lautet „Behandlungspause — Richtzeit überschritten",
  und das Tablet vermerkt einmal `injury_guide_exceeded` im Diagnose-Log. Die
  Pause endet nie von selbst.
- **Richtzeit** kommt aus dem Spiel-Brief (`injuryGuideSecs`, Einstellung
  „Behandlungspause") und wird beim Beginn in `pause.richtSek` eingefroren —
  eine Änderung im Setup gilt ab der nächsten Zuweisung, eine laufende
  Behandlung behält ihre. Fehlt sie (alter Turnier-PC), gelten 300 s.
- **Reload/Übernahme:** Die Uhr rechnet aus `pause.startedAt` (Server-Zeit)
  weiter. Ein alter Stand ohne `startedAt` zeigt weiter nur „✚".
- **✚ in der Pause:** Das Pausen-Overlay hat den Knopf „✚ Verletzung ·
  Behandlung". Er **löst** die Punkte- bzw. Satzpause ab, ohne sie über
  `endBreak()` zu beenden: keine „bitte spielen"-Ansage, und die
  Aufschlagwahl im Doppel öffnet erst, wenn die Behandlung endet. Nach
  Spielende fehlt der ✚-Eintrag im Mehr-Menü (das Megafon bleibt).
- **Zettel-Ereignisse** (nur wenn der Turnier-PC die Darstellung kennt, also
  `injuryGuideSecs > 0`): ✚ erfasst `injury_start` mit Anker und Phase von
  **vor** dem Pausenwechsel und demselben Zeitstempel wie die Uhr; jedes Ende
  über `endBreak()` erfasst `injury_end`. „Spiel abbrechen" und „Match
  beenden → Aufgabe" erfassen zusätzlich `retired`, „Wieder öffnen" nimmt es
  zurück. Die Handeinträge „Behandlung beginnt/endet" im Schiri-Menü sind dann
  ausgeblendet. Hinter einem älteren Turnier-PC läuft nur die Uhr; die
  Handeinträge bleiben.
- **Spiel vom Feld während der Behandlung:** Es wird kein Ende erfunden; der
  Zettel zeigt „Dauer offen". Dasselbe gilt, wenn ein Ersatz-Tablet einen
  älteren Stand desselben Spiels übernimmt.
- **📣 Turnierleitung rufen** – Popup mit Bestätigung;
  meldet, dass ein Offizieller ans Feld soll.

Beide Meldungen erscheinen zusätzlich in einer **app-weiten Leiste** in
bts-light – auf jeder Seite, mit Feldnummer. Aufgelöst werden sie am
Tablet (Behandlung „Weiterspielen" bzw. Meldung zurücknehmen).

Der Ruf nach der Turnierleitung steht seit v0.9.426 außerdem im
**Störungsband der Turnierleitungs-Oberfläche** (TL-Web), mit Feld und Halle
— siehe [turnierleitung-web.md](turnierleitung-web.md). Am Protokoll ändert
sich nichts: Es ist derselbe `official_call`, der schon das Abzeichen „TL
gerufen" an der Feld-Kachel speist.

**Rücknahme durch die Turnierleitung (seit v0.9.435).** Die Wahrheit über den
Ruf liegt am Tablet (`STATE.alertOfficial`, übersteht Neuladen und wird nach
jedem Verbinden neu gemeldet) — eine Rücknahme im TL-Web muss deshalb bis
dorthin durchgreifen, sonst käme der Ruf beim nächsten Neuverbinden wieder:

1. Der Turnier-PC löscht den Ruf in seinem Spiegel sofort (das Band ist leer)
   und merkt sich je Feld „Rücknahme offen" (`ruf_zuruecknehmen` in
   `tablet/state.rs`, nur im Arbeitsspeicher).
2. Er schickt dem Tablet `official_call_cleared` — im Hallennetz über dessen
   Socket (spätestens nach 2 s), über die Cloud als
   `HostFrame::OfficialCallCleared` an den Relay.
3. Das Tablet schaltet das Megafon aus, sichert den Stand, zeigt kurz
   **„Die Turnierleitung hat den Ruf zurückgenommen."** und antwortet
   **immer** mit seinem `alert` (`beiRufZurueckgenommen`).
4. Erst dieses `alert` mit „kein Ruf" löscht den Merker. Bis dahin hält der
   Turnier-PC einen wiedergemeldeten Ruf zurück (`record_alert` gibt `true`
   zurück) und sagt es dem Tablet direkt noch einmal.
<!-- pruef: "Die Turnierleitung hat den Ruf zurückgenommen." in src-tauri/assets/tablet.html -->

Damit Schritt 4 auch nach einem Abriss eintritt, meldet das Tablet beim
Verbinden seine Meldungen jetzt **unbedingt** — auch „keine". Vorher schwieg
ein Tablet ohne Meldung, und der Merker wäre stehen geblieben.

Turnier-PC und Relay nehmen ein `alert` allerdings nur von dem Gerät an, das
das Feld **hält**. Steht ein Tablet vor „Feld belegt", verpufft seine Meldung
vom Verbinden. Es merkt sie deshalb vor und holt sie nach, sobald es das Feld
hat — nach **Übernehmen** ebenso wie nach dem selbsttätigen Wiederanmelden
(`meldungenNachholen`, ausgelöst von der Zuweisung; über die Cloud auch von
„kein Spiel"). Im Hallennetz schickt der Turnier-PC bei einem leeren Feld
nach der Übernahme kein „kein Spiel" — die Vormerkung bleibt dann bis zur
nächsten Zuweisung stehen. Das ist folgenlos: Eine offene Rücknahme endet
ohnehin, sobald das Spiel das Feld verlässt.
Ohne das bliebe nach einem Tablet-Wechsel eine Rücknahme offen, und der erste
echte Ruf des neuen Geräts würde zurückgehalten. Im Hallennetz sagt der
Turnier-PC die offene Rücknahme dem neuen Halter zusätzlich von sich aus
(2-s-Takt des Sockets); über die Cloud gibt es diesen zweiten Weg nicht.

Die Kehrseite fängt die Stand-Übernahme auf: Ein frisches **Ersatz-Tablet**
meldet beim Verbinden „keine" und löscht damit den Ruf am Turnier-PC —
übernimmt es gleich darauf den gesicherten Stand des ausgefallenen Geräts
samt dessen Meldungen, meldet es sie sofort neu (`uebernimmStand`). Der Ruf
steht dann wieder im Band. Das gilt auch für einen Ruf, den die
Turnierleitung zurückgenommen hat, **während das alte Tablet schon
ausgefallen war**: Der gesicherte Stand kennt die Rücknahme nicht, der Ruf
kommt mit dem Ersatz-Tablet einmal zurück und lässt sich dann endgültig
zurücknehmen.

Eine ältere, nicht neu geladene Tablet-Seite kennt die Nachricht nicht: Das
Megafon bleibt dort an, und der Turnier-PC hält weitere Rufe dieses Felds
zurück, bis am Tablet einmal „Meldung zurücknehmen" getippt wurde. Der Merker
überlebt einen Neustart des Turnier-PCs nicht; ein nie bestätigter Ruf
erscheint danach wieder. Die Verletzungsmeldung läuft unverändert durch.

## Spiel abbrechen (Aufgabe)

Gibt ein:e Spieler:in verletzungsbedingt auf, beendet **„Spiel abbrechen"**
in der Behandlungspause das Match. Der laufende Satz wird als Teilstand
übernommen (z. B. 21:10, dann 5:5), danach wählt der Schiedsrichter im
Match-Ende-Overlay manuell den Sieger. Das Ergebnis geht mit dem Status
**Aufgabe** (`ScoreStatus = 2`, „retired") nach BTP.

Der Abbruch ist ein eigener Undo-Schritt: **„Wieder öffnen"** nimmt nur den
Abbruch zurück, der letzte Punkt bleibt stehen (früher ging er dabei
mit verloren).

## „Spiel beenden" (Dialog: Aufgabe oder Kampflos)

Der Eintrag **„Spiel beenden …"** im Mehr-Menü (bis v0.9.422 „Match beenden …"
in der Fußzeile) ist **ab 0:0**
verfügbar (vorher erst ab dem 2. Satz). Ein Tippen öffnet die Rückfrage
**„Spiel beenden?"** (bis v0.9.422 zweisprachig beschriftet) mit den Optionen:

- **Aufgabe – nur dieses Spiel** → Status **Aufgabe**
  (`ScoreStatus = 2`). Der laufende Teilstand wird als Satz übernommen. Es
  zählt **nur dieses Spiel**, keine Folgespiele.
- **Verletzung – auch Folgespiele der Disziplin** → wie Aufgabe, aber
  zusätzlich wird für die **restlichen Spiele der Disziplin** ein Walkover-
  Vorschlag hinterlegt (echte Verletzung, Spieler fällt aus). Siehe
  [walkover.md](walkover.md).
- **Kampflos** → Status **Kampflos** (`ScoreStatus = 1`). Das Spiel
  wird **ohne Sätze** gewertet (z. B. Nichtantritt), die Satzliste wird verworfen.
- **Regulär beenden** → nur sichtbar, wenn schon Sätze
  gespielt wurden; beendet wie der frühere Button manuell anhand der Sätze.
- **Abbrechen**.

Bei Aufgabe **und** Kampflos wählt der Schiedsrichter danach im Match-Ende-
Overlay den Sieger; erst dann lässt sich das Ergebnis übermitteln. Der Status
wird über `POST …/result` (Feld `retired` bzw. `walkover` + `winner`) an
bts-light gemeldet und per `SENDUPDATE` (`ScoreStatus`) nach BTP geschrieben
(LAN- und Cloud-Modus). Aufgabe und Kampflos schließen sich aus — der Server
weist beide gesetzten Flags ab.

## Ergebnis direkt eintragen (niemand hat gezählt)

Der Eintrag **„Ergebnis eintragen …"** im Mehr-Menü (bis v0.9.422 in der
Fußzeile; ohne PIN — ein Spieler muss ihn zur Not selbst bedienen können)
öffnet einen Dialog, in dem die **Satzstände** direkt eingetippt werden.
Anwendungsfall: Es hat niemand live am Tablet gezählt, das reguläre
Ergebnis soll trotzdem übermittelt werden.

- Die Spalten sind mit den Team-Namen der **linken/rechten** Court-Hälfte
  beschriftet; „+ Satz" ergänzt eine Zeile (bis zur Satzanzahl des
  Formats). Der aktuelle Stand ist vorbelegt, falls doch schon gezählt
  wurde.
- **Autovervollständigung** (seit v0.9.425): Stehen die Punkte des
  Verlierers, füllt der Dialog das Gegenfeld selbst aus (11 → 21, 20 → 22) —
  Regel und Grenzen unter „Endstand-Tabelle und Autovervollständigung".
- **Plausibilität clientseitig:** Jeder Satz muss regulär zu Ende gespielt
  sein (`setWinnerSide` gegen Ziel/Cap der BTP-Zählweise; im **Zeitformat**
  `target ≥ 99` genügt ein Satz, sobald er **nicht unentschieden** ist),
  kein Satz darf **über dem Deckel** enden, es muss ein **eindeutiger
  Match-Sieger** herauskommen und es dürfen **keine überzähligen Sätze**
  dabei sein (der Sieg muss erst mit dem letzten Satz feststehen) — sonst
  erscheint eine Meldung im Dialog. Die Satzregel ist dieselbe wie
  serverseitig (`server::sets_fit_format`, siehe [walkover.md](walkover.md)).
- **Und serverseitig noch einmal** (R5): `process_result` prüft getippte
  Endstände seit 09.08.2026 gegen dieselbe Zählweise. Vorher hing die
  Prüfung nur am Weg der Turnierleitung — der Tablet-Weg verließ sich
  darauf, dass die Seite nichts Ungültiges zählen lässt. Für *getippte*
  Ergebnisse gilt das nicht: In einem Turnier bis 15 mit Deckel 21 ging ein
  **27:25** durch, direkt nach BTP und in den Liveticker. `setWinnerSide`
  fragt nämlich nur, ob jemand den Deckel *erreicht* hat — beim Live-Zählen
  genügt das, weil dort beim Deckel Schluss ist. Bei **Aufgabe, Kampflos
  und Disqualifikation** entfällt die Prüfung: Dort bricht das Spiel mitten
  im Satz ab, und genau dieser Stand gehört nach BTP.
- „Übernehmen" füllt die Sätze, markiert das Match als beendet und öffnet
  das **normale Match-Ende-Overlay** (Sieger + „Ergebnis übermitteln") —
  ab da läuft alles über den bewährten, gegen Netzausfälle abgesicherten
  Sende-/Retry-Weg wie beim Live-Zählen. „Spiel wieder öffnen" macht die Eingabe
  rückgängig.

Für Kampflos/Aufgabe ist weiterhin der Dialog **„Spiel beenden"** da.

### Mitten im Spiel einsteigen und weiterzählen (Plan 12b)

Findet sich erst mitten im Spiel jemand zum Zählen, schaltet der Haken
**„Spiel läuft noch"** im selben Dialog den Übernahme-Modus ein:

- Oben die **abgeschlossenen Sätze**, darunter der **aktuelle Satz
  (läuft)** — beides wird plausibilisiert (abgeschlossene Sätze regulär
  zu Ende, das Match darf damit noch **nicht** entschieden sein; der
  laufende Satz darf **noch nicht** entschieden sein).
- „Weiterzählen" übernimmt den Stand und führt durch die gewohnte
  **Aufstellung** (Seitenwahl → Aufschläger → im Doppel Annehmer). Danach
  zählt das Tablet ab dem eingegebenen Stand normal weiter.
- **Aufschlagposition:** `finalizeSetup` platziert die Service-Courts
  regelkonform zum Stand — steht das aufschlagende Team auf einem
  **ungeraden** Punktestand, spielt es aus dem linken Service-Court
  (BWF-Parität, `computeServing`). Der Annehmer steht diagonal im
  gleichen Service-Court der Gegenseite (`computeReceiving`); beide reisen
  als `serving`/`receiving` (`{team, index}`) im gespiegelten Stand zum
  Court-Monitor (Federball bzw. Ring ○). Die Positionslogik ist durch
  `scripts/test-serving.mjs` (CI) abgesichert. Die Intervall-/Decider-Flags
  (`intervalDoneThisGame`, `midGameSwitchDone`) werden aus dem
  eingegebenen Stand abgeleitet, damit die 60-s-Pause bzw. der
  Entscheidungssatz-Seitenwechsel nicht doppelt kommt.

**Bekannte Feinheiten:** Liegt der eingegebene Stand **genau** auf der
Intervall-Schwelle (z. B. 11), gilt die 60-s-Pause als bereits erledigt
(Schutz gegen Doppel-Pause; im Grenzfall eine Annahme). Ein **Fehlgriff
in der Aufstellung** (falsche Seite/Aufschläger) lässt sich am einfachsten
korrigieren, indem man den kurzen Assistenten zu Ende führt und danach über
⇄ „Seiten / Mannschaften korrigieren" neu ansetzt — ein Rückschritt aus der
Seitenwahl heraus gibt es (wie beim normalen Spielstart) nicht.

## Kampflose Wertung nach Aufgabe

**Nur auf ausdrückliche Wahl** (Dialog-Option „Verletzung – auch Folgespiele
der Disziplin") schlägt bts-light vor, die restlichen Spiele der aufgebenden
Mannschaft in derselben Disziplin kampflos (Walkover) für den jeweiligen Gegner
zu werten. Bei „Aufgabe – nur dieses Spiel" passiert das **nicht**. (Früher
kaskadierte jede Aufgabe automatisch.) Eigenes Feature-Dokument:
[walkover.md](walkover.md).

## Spiele in Vorbereitung aufrufen

Der Tablet-Spielzettel hat einen Tab **„In Vorbereitung"**: Die
Turnierleitung wählt dort eingeplante Spiele (feststehende Paarung, noch
nicht auf einem Feld) aus und ruft sie „in die Vorbereitung". Bei einem
Mehr-Hallen-Turnier lässt sich je Aufruf die Halle wählen, sodass die
Spieler rechtzeitig in die richtige Halle gehen.

Ein aufgerufenes Spiel wird im Liveticker-Push mit einem Zeitstempel
markiert und erscheint auf der Aufruf-Anzeige (`/live?display=next`)
hervorgehoben („vor X Min aufgerufen"). Der Aufruf lässt sich
zurücknehmen; kommt das Spiel auf ein Feld, verschwindet er automatisch.
BTP kennt keinen Vorbereitungs-Zustand – bts-light verwaltet ihn selbst.

## Tablet-Übernahme

Pro Court schiedst genau **ein** Tablet aktiv. Öffnet ein zweites Gerät
denselben Court, zeigt es „Dieses Feld wird bereits geschiedst" mit einem
**Übernehmen**-Button – gedacht für den Geräte-Tausch, etwa wenn ein
Tablet ausfällt. Das übernehmende Gerät setzt das **laufende Spiel mit
aktuellem Stand** fort (das aktive Tablet spiegelt seinen Stand dafür
laufend an den Server). Nach der Übernahme ist das alte Gerät gesperrt.

Seit v0.9.275 bietet das Belegt-Overlay zusätzlich „Nur Spielstand
anzeigen" — die
[Anzeige-Hülle](#anzeige-hülle-anzeige-seit-v09275) mit der Zähltafel
dieses Feldes.

### Reconnect ist keine Übernahme (seit v0.9.147)

Jedes Tablet trägt eine **persistente Geräte-Kennung** (`deviceId`,
localStorage, einmalig erzeugt) und sendet sie bei `identify` und
`take_over` mit. Verliert ein Tablet kurz das Netz, hält seine tote
Verbindung das Feld serverseitig noch einige Sekunden — meldet sich
**dasselbe Gerät** zurück, löst es diese alte Session **nahtlos** ab:
kein „Feld belegt"-Overlay, kein manueller Übernehmen-Tap. Nur ein
**fremdes** Gerät sieht weiterhin den Übernehmen-Dialog. Alte
Tablet-Seiten ohne Kennung verhalten sich wie bisher.

### Aufwachen: sofort neu verbinden (seit v0.9.329)

Ein zugeklapptes Tablet darf schlafen — die Hülle schaltet den Bildschirm
aus und spart Strom. Solange es schläft, stehen aber seine Timer still: Der
Verbindungs-Wächter (alle 5 s, tote Verbindung nach 15 s ohne Antwort) merkt
nach dem Aufklappen erst ein, zwei Takte später, dass die alte Verbindung
nicht mehr lebt. Seit v0.9.329 prüft die Seite **im Moment des Aufwachens**
(Seite wieder sichtbar, Seite aus dem Zwischenspeicher, Netz wieder da):

- Keine oder geschlossene Verbindung → sofort neu verbinden.
- Offen, aber länger als 15 s nichts vom Server gehört → die alte Verbindung
  wird stumm abgehängt und sofort durch eine neue ersetzt.
- Offen und frisch (nur kurz verdeckt) → ein Ping; kommt binnen 3 s keine
  Antwort, wird die Verbindung ebenfalls ersetzt.
- Verbindet oder schließt gerade → nichts anfassen (sonst zwei Sockets).

Die Regel steht in `src/io/tabletAufwachen.mjs` (Test
`scripts/test-tablet-aufwachen.mjs`, prüft auch die Inline-Kopie).

Beide Übergänge stehen im Tablet-Log: `seite_verdeckt` beim Zuklappen,
`seite_sichtbar` mit `verdecktMs` und der gewählten Aktion beim Aufklappen,
`ws_wach_ersetzt` beim Ersetzen. Ein Logcheck sieht so, ob ein Tablet
**zugeklappt** war oder **das Netz verlor** (dann fehlt `seite_verdeckt`).
Die Kiosk-App schreibt dasselbe zusätzlich ins Geräte-Log („App vorn" /
„App verdeckt"), siehe [tablet-android-app.md](tablet-android-app.md).
<!-- pruef: "seite_verdeckt" in src-tauri/assets/tablet.html -->
<!-- pruef: "seite_sichtbar" in src-tauri/assets/tablet.html -->
<!-- pruef: "ws_wach_ersetzt" in src-tauri/assets/tablet.html -->

Anlass war der Logcheck vom Berlin-Senior-Cup (31.10.2026): Sechs von acht
Tablet-Trennungen lagen zwischen zwei Spielen, das Log konnte die Ursache
aber nicht zeigen.

### Reconnect-Wahrheit: der Slot-Halter gewinnt (seit v0.9.197)

Bei störanfälligem WLAN (hunderte Fremdgeräte in der Halle) muss das
zählende Tablet die **Wahrheit des laufenden Spiels** halten. Seit v0.9.197
entscheidet das **nicht mehr** ein geräte-lokaler `rev`-Zähler, sondern der
**Slot-Halter** — wer den Feld-Slot laut Server legitim hält (R4: ein aktives
Tablet je Court). Der Server/Relay **berechnet** die Autorität und schickt sie
beim Reconnect explizit im `state_restore` mit (`authoritative`,
`ownership_active`; ADR 0017):

- Kehrt **dasselbe** Gerät zurück und niemand hat übernommen → es **setzt seinen
  lokalen Stand durch** (Server-Cache + TV + Liveticker ziehen nach).
- Hat ein **anderes** Gerät den Slot übernommen **und weitergezählt** → das
  zurückkehrende Tablet **tritt zurück** und überschreibt den Übernehmer nicht —
  auch wenn sein lokaler `rev` höher ist (das war der Bug der reinen
  `rev`-Lösung: die geerbte gemeinsame Basis machte `rev` geräteübergreifend
  unvergleichbar).
- Bei echter **Divergenz** (beide haben nach einem Split gezählt) gewinnt der
  aktuelle Slot-Halter **deterministisch** — der andere Stand geht bewusst
  **still** verloren (Determinismus statt manueller Auflösung).

#### Seit v0.9.377: der weitere Stand gilt (ADR 0083)

Der Slot-Halter allein war zu grob: An einem **freien** Feld ist
`authoritative` immer gesetzt — auch für ein Ersatzgerät, das nie gezählt
hat. Es startete bei 0:0 und überschrieb den gesicherten Stand des
ausgefallenen Geräts. Die Entscheidung fällt deshalb jetzt **am Tablet**,
in zwei Stufen (Spec [tablet-stand-robust](features/tablet-stand-robust.md),
Regel A; Regeln in `src/io/standWahl.mjs`, Inline-Kopie in `tablet.html`).
Server und Relay deuten den Zustand weiter nicht.

**Fortschritt** eines Stands = (abgeschlossene Sätze, Punktsumme samt
laufendem Satz), in dieser Reihenfolge verglichen. `finished`, `retired` und
`walkover` zählen nicht mit — sonst schlüge ein veralteter beendeter Stand
einen wiedereröffneten.

**Stufe 1 — `state_restore`** (`beiStateRestore` → `wahlBeiRestore`), nur im
Ownership-Modus:

| Lage | Ergebnis |
|---|---|
| `authoritative=false` (Übernahme, finalisiert) | Server-Stand übernehmen (wie bisher) |
| kein eigener Stand | Server-Stand übernehmen — der Kernfix |
| eigener Stand gehört zu einem anderen Spiel | vormerken; Stufe 2 entscheidet |
| selbes Spiel, Server-Stand stammt vom eigenen Gerät (`schreiber`) | die Revision ordnet; bei lokal ≥ gilt lokal (Offline-Undo, „Wieder öffnen") |
| selbes Spiel, fremder oder fehlender `schreiber` | der höhere Fortschritt gilt; bei Gleichstand lokal |

`schreiber` reist im gespiegelten Zustand: eine **eigene** Zufallskennung
des Geräts (`badhub.tablet.schreiber`), ohne nutzbaren Speicher je
Seitenaufruf neu. Bewusst nicht die `DEVICE_ID` — an der erkennt der Server
„dasselbe Gerät kommt zurück" und löst die alte Sitzung ohne Dialog ab.
Monitore bekommen `schreiber` nicht (`schlanker_anzeige_stand`). Ersetzt
ein übernommener Stand einen eigenen, abweichenden, zeigt das Tablet kurz
„Spielstand vom Turnier-PC übernommen — bitte prüfen".

**Bewusst hingenommen:** „Der weitere Stand gilt" heißt auch, dass ein
Gerät, das ein freies Feld belegt und einen erfundenen, weiter
fortgeschrittenen Stand hinterlegt, sich gegen das zurückkehrende Tablet
durchsetzt. Wer das kann, kann am Feld ohnehin Punkte und ein Ergebnis
senden; der Turnier-PC prüft Ergebnisse weiter (R5).

**Stufe 2 — `match_assigned`** (`beiMatchAssigned` → `wahlBeiZuweisung`),
nicht für ein finalisiertes Spiel:

1. Ein vorgemerkter Server-Stand passt zum zugewiesenen Spiel → übernehmen.
2. Kein Stand zum Spiel und keine Host-Sätze → bei 0:0 laden (wie bisher).
3. Die Host-Sätze sind weiter als der eigene Stand **und** stehen nicht im
   eigenen Melde-Ring → **Einstieg mit Host-Sätzen** (`einstiegMitSaetzen`):
   Satzstand übernehmen, Aufstellung neu abfragen, Undo und Punktverlauf
   beginnen dort neu. Entscheiden die Host-Sätze das Spiel schon, landet das
   Tablet nach der Seitenwahl direkt in der Beendet-Ansicht.
4. Sonst den eigenen Stand behalten und melden.

**Host-Sätze** (`hostSets`): `match_assigned` trägt auf Frame-Ebene die
Sätze, die der Turnier-PC selbst kennt — abgeschlossene plus laufender, aus
dem von einem Tablet gemeldeten Live-Stand (`TabletState::host_sets`), nach
einem Neustart also aus `live-scores.json`. Die Sätze, die BTP selbst für das
Spiel führt, zählen **nicht**: Ein Spiel, das mit alten Sätzen neu aufs Feld
kommt, beginnt bei 0:0. Die Host-Sätze reisen nur bei Anmeldung und
Zuweisung, nicht je Punkt. Am Tablet bleiben sie in Team-Koordinaten liegen
(`einstiegAB`), bis die Aufstellung steht; `chooseSide` rechnet sie bei jeder
Seitenwahl neu um — auch nach „zurück". Solange keine Seite gewählt ist,
meldet das Tablet keinen Stand; die Host-Sätze bleiben stehen. Fürs selbe
Spiel setzt jede Zuweisung außerdem den Match-Brief des Turnier-PCs ein
(Zählweise, Namen) — ein übernommener Stand bringt sonst den seines
Vorgängers mit.

**Melde-Ring:** Das Tablet merkt sich die letzten acht selbst gemeldeten
Satzlisten des Spiels (eigener Speicher-Schlüssel je Feld, nicht im Spiegel).
Nennt der Turnier-PC genau eine davon, ist das nur das Echo eines eigenen,
inzwischen zurückgenommenen Stands — kein fremder Fortschritt. Grenze: Geht
eine Meldung verloren und nimmt der Bediener offline weiter zurück, als der
Ring reicht, steigt das Tablet mit den Host-Sätzen ein. Selten, sichtbar,
per Korrektur heilbar.

**Sende-Felder:** Übernimmt das Tablet einen fremden Stand, übernimmt es
auch `pendingResult`, `submittedOk` und `resultRejected` — und stellt einen
offenen Auftrag sofort weiter zu (`uebernimmStand`).

**LAN und Cloud über Kreuz (seit v0.9.378):** Der Turnier-PC kennt jetzt
auch den vollen Zustand eines per Cloud gezählten Felds (der Relay reicht ihn
weiter) und gibt ihn einem übernehmenden LAN-Tablet per `state_restore`.
Umgekehrt bekommt der Relay den Zustand eines LAN-Tablets wie bisher über
den Score-Spiegel. Regeln und Riegel:
[cloud-relay.md](cloud-relay.md) („Über Kreuz").

**Legacy-Schalter:** Mit `reconnect_legacy_rev` bleibt das Tablet-Verhalten
wortgleich das alte, und der Turnier-PC schickt keine Host-Sätze — der
Schalter ist der vollständige Laufzeit-Rollback. **Mischversionen:** alte
Seite + neuer Host/Relay verhält sich wie bisher; neue Seite + alter Host
wendet Stufe 1 an, bekommt aber keine Host-Sätze.

Tests: `scripts/test-stand-wahl.mjs` (Modul und echter Seiten-Code), Drift in
`scripts/test-inline-kopien.mjs`; Rust
`push_match_traegt_hostsets_aus_live_scores`,
`hostsets_leer_bei_legacy_schalter`,
`match_assigned_hostsets_roundtrip_und_alt_lesbar`,
`relay_reicht_hostsets_durch_ohne_sie_zu_cachen`.

**Finalisiert-Schutz:** Wird ein Match in BTP **per Hand fertig eingegeben**
(finalisiert, `MatchStatus::Finished`), reist ein `finalized`-Flag im
Match-Frame zum Tablet. Das Tablet **tritt dann zurück**: es pusht keinen Score
mehr und sendet kein Ergebnis, überbügelt das Hand-Ergebnis also nicht. Der
Server verwirft zusätzlich einen Score für ein bereits finalisiertes Match
(ergänzt `process_result`, R5).

Dasselbe Flag kommt auch nach dem **eigenen** Ergebnis zurück, sobald BTP es
angenommen hat. Seit v0.9.291 sperrt die Beendet-Ansicht dann **beide**
Knöpfe — „Ergebnis übermitteln" und „Spiel wieder öffnen" (bis v0.9.422
„Korrektur — Match wieder öffnen") — und
sagt „✓ Ergebnis steht in BTP fest — Änderung nur über die Turnierleitung."
Vorher blieb das Wieder-Öffnen offen, und das Gate schluckte jeden weiteren
Sendeversuch ohne ein Wort (Turnier 12./13.09.2026, Feld 11: 23-mal
`submit_suppressed_finalized` in 90 s). Die Regel dazu ist
`abschlussLage` (`src/io/abschlussAnsicht.mjs`, Test
`scripts/test-abschluss-ansicht.mjs`, Inline-Kopie in `tablet.html`);
`reopen()` hält zusätzlich das Gate, falls das Frame zwischen Render und Tipp
eintraf (`reopen_suppressed_finalized` im Tablet-Log). Eine Korrektur eines
festen Ergebnisses geht nur noch in BTP bzw. über die Turnierleitung.

Kommt das Finalisiert-Frame, während das **eigene Ergebnis noch unterwegs**
ist (`/result` offen oder im 5-s-Retry — Cloud-Timeout ~8 s gegen 5-s-
Sync-Takt, also realistisch), gilt der Sendeauftrag als erledigt: BTP hat ein
Ergebnis, unseres (die Antwort ging verloren) oder ein von Hand eingetragenes,
und der Turnier-PC nähme den Payload ohnehin nicht mehr an (R5). Das Tablet
lässt `pendingResult` dann los (`pending_result_released_finalized`, Regel
`sendeauftragErledigt`, nur für **dasselbe** Match). Vorher blieb der Auftrag
stehen und blockte beim nächsten Spiel still den Sende-Knopf („wird
übermittelt … bis es ankommt"); nach einem Reload wäre er sogar nachgesendet
und am falschen Spiel abgewiesen worden. Eine `/result`-Antwort, die erst
nach dem Loslassen (oder nach einem neuen Auftrag) eintrifft, wird verworfen
(`submit_reply_stale`) — sie darf weder `submittedOk` aufs falsche Spiel
setzen noch eine alte Absage zeigen noch einen Retry für einen erledigten
Auftrag planen.

**Rollback im Turnier:** Die Config `reconnect_legacy_rev` (Default aus =
Ownership aktiv) schaltet zur Laufzeit auf das alte `rev`-Verhalten zurück
(unten). Der Server signalisiert das dem Tablet über `ownership_active=false`;
ältere App-Versionen ohne die Felder fallen per `serde(default)` ebenfalls auf
`rev` zurück (Auto-Update-sicher).

#### Altes `rev`-Verhalten (Legacy-Fallback)

Jede lokale Änderung zählt `rev` im persistierten Snapshot hoch. Schickt
der Server beim Reconnect seinen (während des Aussetzers veralteten)
Spielstand (`state_restore`), gilt **„neuer gewinnt"**: Hat das Tablet
zum selben Match einen gleich neuen oder neueren Stand, behält es ihn
und spiegelt ihn sofort zurück — vorher überbügelte der alte Server-Stand
die weitergezählten Punkte (Turnier-Befund 18.07.2026). Ein frisches Gerät
(Reload ohne Stand, Ersatz-Tablet, echte Übernahme) übernimmt den
Server-Stand unverändert. Dieser Pfad greift, wenn `ownership_active=false`
(Legacy-Schalter an oder alte App/altes Relay).

### Gespiegelter Zustand: Format 2 und Deckel (seit v0.9.374)

Das Tablet spiegelt bei jedem Punkt seinen ganzen Zustand (`state_sync`) —
daraus bekommt ein übernehmendes Gerät das laufende Spiel samt
Rückgängig-Gedächtnis. 96 % davon waren die 50 Undo-Stände, weil jeder eine
Vollkopie des Punktverlaufs und der Zettel-Ereignisse trug: 61–66 KB am Ende
eines normalen Dreisätzers, im Schiri-Modus bis 590 KB. Über 64 KB verwarf das
Relay den Zustand **kommentarlos**; der LAN-Server hatte gar keinen Deckel
(Spec [`tablet-stand-robust`](features/tablet-stand-robust.md), ADR 0084).

- **Format 2** (`fmt: 2`): Ein Undo-Stand trägt statt der Vollkopie die
  **Längen** des Verlaufs je Satz (`rl`); Wiederherstellen kürzt den aktuellen
  Verlauf. Die Ereignis-Kopie entfällt — sie hatte keinen Leser (`undo()` nimmt
  Ereignisse ausdrücklich zurück, ADR 0038). Der Schritt „Mannschaften
  tauschen" behält die Vollkopie, weil er den Verlauf kippt (ADR 0067). Logik:
  `src/io/undoStand.mjs`, Inline-Kopie in `tablet.html`.
- **Größe:** rund 24 KB im Normalspiel, rund 36 KB im schlimmsten Fall (Doppel,
  3 × 30:29, 63 Ereignisse). `scripts/test-stand-groesse.mjs` misst die echte
  `snapshot()`/`standFuerSpiegel()` der Seite gegen 28 bzw. 40 KB.
- **Alte Stände** (alter `localStorage` nach einem Update mitten im Spiel,
  Übernahme von einem Gerät mit alter Seite) wandelt `historyNormalisieren`
  beim Laden um — die volle Rückgängig-Tiefe bleibt. Verlauf und Undo-Liste
  werden aufbereitet, **bevor** `applyPersistedState` den Spielstand anfasst;
  ein unlesbarer Verlauf (fremdes Gerät, beschädigter Speicher) wird
  verworfen statt mitten im Laden zu scheitern.
- **Alte Seite liest neuen Stand** (Übernahme vor dem Nachladen, Rollback): Die
  Punkte stimmen; nach einem „zurück" beginnt der Punktverlauf des laufenden
  Satzes neu „ab Zwischenstand". Bewusst hingenommen.
- **Deckel:** Über 56 000 Bytes kürzt das Tablet **nur im Spiegel** die
  ältesten Undo-Stände (`spiegelKuerzen`); lokal bleibt alles. Gemessen wird
  in UTF-8-Bytes wie am Turnier-PC und am Relay, nicht in Zeichen. Turnier-PC und
  Relay verwerfen über `relay_proto::MAX_STATE_LEN` (64 KiB), behalten den
  vorigen Stand und schreiben **eine** Warnung je Feld und Spiel — nur mit Feld,
  Match und Länge, nie mit Inhalt.
- **Tablet-Log:** `spiegel_gekuerzt`, `persist_speicher_fehler` (Schreiben in
  den `localStorage` gescheitert) und `persist_langsam` (über 30 ms) — je
  höchstens einmal je Spiel.

## Anzeige-Hülle (`/anzeige`, seit v0.9.275)

Ein zweites Tablet am Feld zeigt nur den Spielstand — als **Zähltafel**
(Spec [features/zaehltafel-anzeige-huelle.md](features/zaehltafel-anzeige-huelle.md),
ADR [0055](adr/0055-zaehltafel-anzeige-huelle-und-zuweisungsziel.md)). Die
Hülle `anzeige.html` bettet eine der Anzeige-Seiten in einem seitenfüllenden
Rahmen ein und liefert die Tablet-Bedienung dazu.

- **Einstiege:** am Zähl-Tablet unter „⋯ Mehr → Feld wechseln · Anzeige …"
  der Eintrag „Anzeige (nur Spielstand)" (hinter der PIN) und im Belegt-Overlay eines schon gezählten Feldes „Nur
  Spielstand anzeigen" (ohne PIN — die Anzeige-Seiten sind ohnehin frei
  erreichbar, das Zählen bleibt durch das Overlay geschützt). Beide öffnen
  `…/anzeige?layout=tafel&court=<Feld>`.
- **Layouts:** Zähltafel, Feld-Monitor, Hallen-Übersicht, In Vorbereitung.
  Was geladen wird, entscheidet eine feste Liste; freier Text aus der Adresse
  erreicht den Rahmen nie. Ein unbekanntes Layout wird zur Zähltafel, ein
  unbrauchbares Feld öffnet die Feldwahl (ohne PIN — es wird noch nichts
  angezeigt).
- **Zahnrad** (dieselbe PIN wie am Tablet, im Cloud-Modus immer `0000`;
  nach richtiger Eingabe fünf Minuten lang ohne PIN, siehe
  [tablet-kiosk.md](tablet-kiosk.md)): Anzeige wählen · Feld wechseln ·
  Ansicht (nur Zähltafel, gemerkt je Gerät) · Zum Zählen wechseln · Zur
  Feldwahl (nur im Hallennetz, seit v0.9.363) · Neu laden · Vollbild ·
  Schließen.
- **Zur Feldwahl** führt auf `/felder` und löscht dabei die Marke „zuletzt
  Meetingpoint" im Merker der Hülle (`badhub.anzeige.zuletzt`, nur `layout`
  → `tafel`, die Halle bleibt), damit auf einem wieder zählenden Tablet kein
  „Zurück zum Meetingpoint" stehen bleibt. In der Cloud-Hülle (Basis
  `/bts-relay/<ns>/`) fehlt der Eintrag — dort gibt es keine Feldwahl.
- **Check-In aus der Feldwahl** (seit v0.9.483): Ist der Hallen-Check-In
  eingerichtet (`AppConfig::checkin_bereit`), setzt der Server beim
  Ausliefern von `/felder` die Adresse der badhub-Hallenansicht
  (`checkin_state::hall_url`, über `commands::checkin_hallen_url`) als
  JSON-String in `CHECKIN_URL` ein; sonst bleibt sie leer und die Kachel
  „Check-In" aus. Ohne PIN (die Seite ist öffentlich), löscht die
  Meetingpoint-Marke. Mit `window.fully` (Fully, Kiosk-App) nur, wenn die
  App `window.btsKiosk.checkin()` meldet (Kiosk-App ab v0.9.484, deren
  Adressfilter die Check-In-Seite durchlässt). Der Tipp setzt den Merker
  `bts.felder.checkin`; steht er, zeigt `/felder` oben den PIN-freien Knopf
  „Zurück zum Check-In" (die Kiosk-App lädt nach jedem WLAN-Aussetzer die
  Feldwahl). Feld-, Demo- und Meetingpoint-Tipp löschen ihn, ebenso
  `/felder?ci=0` (Menüpunkt „Zurück zur Feldwahl" der Kiosk-App). Nur LAN-Master
  — die Slave-Feldwahl ist eine eigene Seite.
- **Meetingpoint aus der Feldwahl** (seit v0.9.363, Spec
  [features/meetingpoint-am-kiosk-tablet.md](features/meetingpoint-am-kiosk-tablet.md)):
  `/felder` fragt alle 15 s `GET /meetingpoint/state` (ohne `halle`; 200 =
  an, 404 = aus, Fehler = Stand bleibt) und zeigt danach die Kachel
  „Meetingpoint" (PIN, geteilte 5-Minuten-Freigabe) bzw. — wenn der Merker
  der Hülle `layout: "meetingpoint"` trägt — den PIN-freien Knopf „Zurück zum
  Meetingpoint". Ziel ist `/anzeige?layout=meetingpoint` ohne `halle`, damit
  der Hallen-Merker greift. Ein Feld-Tipp in der Lobby löscht die Marke
  ebenso. Logik: `src/io/lobbyMeetingpoint.mjs` (Inline-Kopien in
  `lobby.html`/`anzeige.html`, Drift-Test `scripts/test-inline-kopien.mjs`).
- **Ansicht** (seit v0.9.292; davor getrennt „Seiten spiegeln" + „Anordnung",
  v0.9.283): Wo welches Team auf dem Bildschirm steht, ist **ein** Zyklus
  mit fünf Stufen — **automatisch** (folgt der Drehung: Hochformat →
  übereinander, Querformat → nebeneinander) · **links/rechts** ·
  **rechts/links** (gespiegelt) · **oben/unten** · **unten/oben**. Das
  Etikett nennt zuerst, wo die linke Tablet-Seite steht; „unten/oben" ist
  das ungespiegelte Übereinander (unten nah, oben fern) für den Platz
  **hinter dem Feld**. Schnellster Weg: **Tipp auf die Zahlen** der Tafel
  schaltet eine Stufe weiter, ohne PIN, und blendet kurz die neue Ansicht
  ein — der Menü-Eintrag „Ansicht: …" macht dasselbe. „Automatisch +
  gespiegelt" gibt es bewusst nicht mehr; ein so eingerichtetes Gerät wird
  beim Update über seine Ausrichtung auf „rechts/links" (quer) bzw.
  „oben/unten" (hoch) gesetzt — es steht also weiter richtig herum, folgt
  aber nicht mehr der Drehung.
- **Zum Zählen wechseln** fragt vorher die Feldliste: Ist das Feld belegt,
  kommt eine Warnung mit Bestätigung — die Zähl-Seite würde bei einem
  abgetauchten Tablet sonst still übernehmen (ADR 0017). Ein älterer Relay
  ohne `occupied` in der Liste → keine Warnung.
- **Wake-Lock** hält das Display wach — nur im verschlüsselten Zugang (Cloud,
  LAN-TLS); über `http://…:8088` fehlt die Browser-API, dort gilt die
  Geräteeinstellung „Bildschirm an lassen" (siehe Voraussetzungen).
- Layout und Feld stehen in der Adresse und werden je Gerät gemerkt; ein
  Neuladen bringt dieselbe Anzeige. Die Hülle öffnet nie den Tablet-Kanal und
  belegt keinen Zähl-Platz.

## Einrichtung im Turnier

1. In bts-light den Liveticker starten (BTP muss verbunden sein) – der
   Tablet-Server startet automatisch mit.
2. „Tablet-Spielzettel" öffnen → pro Court QR-Code/Adresse. Die Adresse ist
   ein Link (**Im Browser öffnen**): Ein Klick öffnet den Spielzettel im
   Standardbrowser des Turnier-PCs — zum Ausprobieren, ohne ein Tablet in
   der Hand. Daneben kopiert **Adresse kopieren** sie in die Zwischenablage.
   <!-- pruef: "Im Browser öffnen" in src/pages/TabletPanel.tsx -->
   <!-- pruef: "Adresse kopieren" in src/pages/TabletPanel.tsx -->
3. Am Spielfeld das Tablet mit dem Hallen-WLAN verbinden, die Court-URL
   öffnen (oder QR scannen).
4. BTP muss das Spiel dem Court zugewiesen haben – dann erscheint es
   automatisch auf dem Tablet.

## Voraussetzungen

- Tablet und bts-light-PC im **selben WLAN**.
- **Bildschirm-Schlaf am Tablet ausschalten** (Keep Screen On — in
  Fully Kiosk die Option „Bildschirm an lassen", sonst in den
  Android-/iPad-Display-Einstellungen den Timeout auf „nie" stellen).
  Turnier-Log 19.07.2026: **140** Doze-Reconnect-Zyklen an einem Tag —
  funktional folgenlos (der Reconnect heilt sich seit v0.9.147 selbst),
  aber jede Doze-Phase macht die Anzeige träge und flutet das Log.
  Ein programmatischer Wake Lock braucht HTTPS (Secure Context) und
  kommt mit ADR 0005 (LAN-HTTPS). Mit der Kiosk-App entfällt das — sie hält
  den Bildschirm selbst wach.
- **Windows-Firewall**: beim ersten Start fragt Windows, ob der Zugriff
  erlaubt werden soll – „Zugriff zulassen" (private Netze). Ohne Freigabe
  erreichen die Tablets bts-light nicht. Auf gesperrten Turnier-PCs ohne
  Admin-Rechte hilft stattdessen der Cloud-Modus ([cloud-relay.md](cloud-relay.md)).
- In **BTP müssen Netzwerk-Edits erlaubt** sein, sonst lehnt BTP den
  `SENDUPDATE` ab – das Tablet zeigt dann einen Fehler.

## Fehlersuche

- bts-light läuft pro Rechner **nur einmal** (Single-Instance). Ein
  zweiter Start würde sonst den Tablet-Server-Port 8088 blockieren.
- Der Server protokolliert ausgelieferte Tablet-Seiten, Tablet
  verbunden/getrennt und Match-Zuweisungen ins Log – siehe
  [logging.md](logging.md). Steht dort kein „Tablet verbunden", erreicht
  das Tablet den Server nicht (WLAN/Firewall prüfen).
- Ein Android-Handy mit Chrome erreicht den Turnier-PC nicht
  („ERR_TOO_MANY_RETRIES", Firefox geht): Chrome fehlt die Android-
  Berechtigung für das lokale Netz (belegt auf Android 17 mit Chrome 156,
  intern `ERR_LOCAL_NETWORK_PERMISSION_MISSING`, http wie https). In den
  Android-Einstellungen bei Chrome **Geräte in der Nähe** bzw. **Lokales
  Netzwerk** zulassen, Chrome neu starten — Einzelheiten in
  [Das Zähltablett bedienen](tablet-bedienen.md).

## Bekannte Vereinfachungen

- Spielsystem ist fest **Best-of-3 bis 21** (BTP liefert das Format nicht
  zuverlässig im aktuellen Parser).
- Liga-Matches (`PlayerMatches`) sind noch nicht abgedeckt.

## Zettel-Ereignisse

Im Schiri-Modus erfasst das Tablet neben den Ballwechseln auch Karten,
Verletzungen, Unterbrechungen, Überstimmungen und die Aufschlagfolge. Sie gehen
als **eigener Strom** (`match_event` / `match_event_sync`) an den Host — nie an
badhub, nie in den Liveticker. Bedienung:
[schiedsrichterzettel.md](schiedsrichterzettel.md).

**Der Unterschied zum Punktverlauf, der leicht zu übersehen ist:** `rally_sync`
**ersetzt** den Stand beim Host, `match_event_sync` **vereinigt** ihn. Für die
Ereignisse hält der Host die Wahrheit — ein Tablet, das ein Feld übernimmt, kennt
die Karten seines Vorgängers nicht und dürfte sie deshalb nie überschreiben.
Daraus folgt: Der Abgleich ist unschädlich und wird bei jeder Gelegenheit
mitgeschickt, an der auch `rally_sync` geht.

### Wann das Tablet komplett abgleicht

`rally_sync` und `match_event_sync` gehen immer als Paar. Die Stellen:

| Anlass | Warum |
|---|---|
| WebSocket (wieder) offen | offline Gezähltes nachziehen |
| `state_restore` (behalten oder übernommen) | der Host soll den Stand des zählenden Geräts tragen |
| Undo, „Wieder öffnen", Korrektur, Satzbeginn mit Zwischenstand | ein einzelner `rally`-Frame könnte das nicht ausdrücken |
| **`match_assigned` für das schon geladene Spiel** (seit v0.9.375) | Nach einem Neustart des Turnier-PCs verwirft er den Abgleich vom Verbindungsaufbau (noch kein BTP-Stand); nach einem Abriss Turnier-PC↔Relay war das Tablet selbst nie getrennt. Geht **vor** dem Finalisiert-Rücksprung raus — auch ein von Hand beendetes Spiel behält so seinen Verlauf. |
| **`match_assigned` für ein anderes Spiel** (seit v0.9.375) | Ein letzter Abgleich des **alten** Spiels unter dessen Kennung, bevor der Stand verworfen wird — für ein Tablet, das das Spielende verschlafen hat. Der Host nimmt ihn nur im 120-s-Fenster und nur als Ergänzung. |
| **unmittelbar vor dem Ergebnis** (seit v0.9.375) | der Zettel wird aus dem gebaut, was der Host beim Ergebnis kennt |
| **einmal nach der Annahme des Ergebnisses** (seit v0.9.375) | war der WebSocket beim Tipp gerade getrennt, ging der Abgleich davor ins Leere |

Die Wiederholungen eines offenen Ergebnisses (alle 5 s) gleichen **nicht**
erneut ab. Der Host nimmt den Abgleich nach dem Spielende noch 120 s an und
lässt ihn dabei nur ergänzen — Einzelheiten in
[punktverlauf.md](punktverlauf.md) („Nachzügler nach dem Spielende"), Spec
[tablet-stand-robust](features/tablet-stand-robust.md) (Regel D), ADR 0085.
Geprüft am echten Seiten-Code: `scripts/test-verlauf-sync.mjs`.

## Anwesenheit am Feld (Meetingpoint)

Seit v0.9.330 (Spec `meetingpoint-spielbereit`, Nr. 11): Trägt der
`MatchBrief` `feldCheck: true` (Host-Schalter
`meetingpoint.field_check_enabled`), zeigt das Tablet in der Seitenwahl
(`renderAnwesenheit`) je Spieler und SR einen Knopf. Ein Tipp schickt
`POST {BASE_PATH}/meetingpoint/checkin` mit `ort: "feld"` — derselbe Weg wie
die Meetingpoint-Seite, in LAN, Cloud und über die Slave-Brücke. Der Host
nimmt ihn nur an, solange die Partie auf dem Feld steht; er ändert nichts an
„spielbereit" und sperrt das Zählen nie. Ein alter Host ohne `feldCheck`
bekommt keinen Knopf angeboten.
