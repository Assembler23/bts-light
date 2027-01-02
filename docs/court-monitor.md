# Court-Monitor — TV-Anzeige am Spielfeld

> **Status: umgesetzt.** v0.7.0 brachte die Anzeige, v0.8.0 die
> Geräte-Verwaltung (Zuweisung + Fernsteuerung aus dem Tool). Offen
> bleibt der 2-Felder-pro-TV-Modus → [roadmap.md](roadmap.md).

## Ziel

Pro Spielfeld ein TV (32"–55"), betrieben von einem **Raspberry Pi** im
Vollbild-Browser. Zwei Zustände, automatisch umgeschaltet:

- **Kein Spiel auf dem Feld** → **Werbung** (rotierende Bilder).
- **Spiel auf dem Feld** → **Match-Ansicht** (Layout „A — Geteilt").

Reine Anzeige (read-only) — der Monitor schreibt nie etwas zurück. Er
pollt im Sekundentakt einen `…/state`-Endpunkt.

## Layout „A — Geteilt"

Bildschirm waagerecht geteilt: oben Mannschaft 1, unten Mannschaft 2.

```
┌ FELD 3 ─────────────────── Herreneinzel ┐
│  [DE]  Anna Müller          ●            │
│                  davor 21    ▏ 11 ▕      │
│  ─────────────────────────────────────   │
│                  davor 18    ▏  7 ▕      │
│  [PL]  Hilde Kowalski                    │
└──────────────────── Gruppe 2 · Spiel 14 ┘
```

- **Kopfzeile:** Feldnummer + Disziplin (Herren-/Dameneinzel, Herren-/
  Damendoppel, Mixed). Bei einer Jugend-Altersklasse („U15") steht
  stattdessen Jungen-/Mädcheneinzel bzw. Jungen-/Mädchendoppel.
  <!-- pruef: "Mädcheneinzel" in src-tauri/assets/monitor.html -->
- **Je Mannschaft (Bildschirmhälfte):** Landesflagge + Spielername(n) groß
  links; der **laufende Satzstand** ganz rechts am größten; abgeschlossene
  Sätze als kleinere Spalte daneben.
- **Doppel:** zwei Namen je Hälfte gestapelt, eine Flagge pro Spieler.
- **Aufschlag:** Der **Satzstand der aufschlagenden Mannschaft wird
  farblich hervorgehoben** (zusätzlich ein `●`-Marker am Spieler).
- **Fußzeile:** Runde + Spielnummer (je einzeln abschaltbar).
- Alles über `vh`/`vw`/`vmin` skaliert → füllt jeden TV 32"–55" ohne
  Anpassung.
- **Schriftgrößen** (Turnier-Feedback „Namen zu klein", zuletzt
  12.08.2026 „noch größer, Fläche füllen"): Nachname **15vmin**
  (Doppel **11.5**), Vorname **5vmin** (Doppel 4.4), laufender Satz
  **19vmin**, abgeschlossene Sätze 9.5vmin (Endstand 15). Lange Namen
  werden kleiner gesetzt und erst ab der halben Größe per Ellipsis gekürzt
  (seit v0.9.393, siehe „Spielernamen").
- **Knappe Ränder** (12.08.2026): schmale Kopf-/Fußleisten
  (`padding .9vh/.7vh`) und schmales Seitenpolster der Hälften
  (`0 1.8vw`) füllen möglichst viel der TV-Fläche; die zwei Namen je
  Hälfte im Doppel passen dadurch trotz größerer Schrift (bei ~44vh
  Hälften-Höhe brauchen sie rund 34vh).

Die Anzeige-Seite ist `src-tauri/assets/monitor.html` — eine
eigenständige HTML/CSS/JS-Datei, read-only Geschwister von `tablet.html`.

## Layout „Zähltafel" (`tafel.html`, seit v0.9.274)

Reine Punkte-Anzeige ohne Namen — für ein Tablet am Netz oder einen TV,
der nur den Stand zeigen soll (Spec
[features/zaehltafel-anzeige-huelle.md](features/zaehltafel-anzeige-huelle.md),
ADR [0055](adr/0055-zaehltafel-anzeige-huelle-und-zuweisungsziel.md)).

- **Adresse:** `…/court/<CourtID>/tafel` (LAN und Cloud). Fester Modus wie
  `…/display`; mit `?device=` als zugewiesenes Gerät.
- **Inhalt:** zwei große Punktzahlen des laufenden Satzes, klein darüber die
  gewonnenen Sätze, ein Aufschlag-Punkt unter der aufschlagenden Seite. Links
  steht, wer vom Schiedsrichterstuhl aus links spielt (Seitenwechsel wird
  mitvollzogen); `?spiegel=1` tauscht die Seiten (nur fester Modus). Ohne
  Seiteninformation (vor der Seitenwahl, oder kein zählendes Tablet) steht
  Mannschaft 1 links, ohne Aufschlag-Punkt.
- **Anordnung (seit v0.9.283):** Für den Platz **hinter dem Feld** stehen die
  Punkte **übereinander** — oben die ferne Seite (= „rechts"), unten die nahe;
  der Satzstand steht dann je Seite gelb neben der Kachel. Ohne Angabe folgt
  die Tafel der Ausrichtung des Geräts (Hochformat → übereinander, Querformat
  → nebeneinander, Drehen schaltet live um); `?anordnung=nebeneinander` bzw.
  `?anordnung=uebereinander` übersteuert (nur fester Modus, im Gerätemodus
  gilt immer die Automatik). `?spiegel=1` dreht auch oben/unten.
- **Ansicht per Tipp (seit v0.9.292):** Läuft die Tafel in der
  [Anzeige-Hülle](tablet.md#anzeige-hülle-anzeige-seit-v09275), schaltet ein
  Tipp auf die Zahlen die Ansicht reihum — **ohne PIN**: automatisch →
  links/rechts → rechts/links → oben/unten → unten/oben → automatisch. Das ist
  Spiegelung und Anordnung in **einem** Zyklus; das Etikett nennt zuerst, wo
  die linke Tablet-Seite steht („unten/oben" = übereinander, ungespiegelt).
  Die Tafel selbst schaltet nichts: Sie schickt nur eine `postMessage` an
  die Hülle derselben Herkunft, die das iframe mit den neuen Parametern neu
  lädt. Ohne Hülle (Tafel direkt geöffnet) und im Gerätemodus passiert beim
  Tipp nichts.
- **Spielende:** der letzte gespielte Satz bleibt groß stehen und zählt im
  Satzstand; bei Aufgabe zählt der unvollständige Satz nicht. Ohne Spiel:
  Feldbezeichnung groß.
- **Verbindung:** identisch mit `monitor.html` (Poll, WS-Nudge, ETag/304,
  `seq`, Stillstands-Wächter, Fernbefehle).
- **Zuweisung:** im Panel „Court-Monitore" die Option „Zähltafel – Feld X".
  Der Host liefert dem Gerät den vollen Feld-Stand **plus** `redirectTo`
  auf die Tafel-Seite: `/monitor` springt hin, die Tafel bleibt (Pfad
  passt) und liest den Stand aus derselben Antwort. Wird die Zuweisung
  auf „Feld-Monitor" oder „keine" geändert, geht die Tafel nach drei Polls
  ohne Umleitung zurück auf `/monitor`. **Downgrade:** eine ältere Version
  kennt `court_tafel` nicht und verwirft die Zuweisung still (ADR 0055).

## Titel im Browser-Tab (seit v0.9.446)

Sobald der Monitor sein Feld kennt, heißt der Tab **„Court 8 - Monitor"**
(Regel wie am Tablet, siehe [tablet.md](tablet.md#titel-im-browser-tab-seit-v09446)).
<!-- pruef: / - Monitor"/ in src-tauri/assets/monitor.html -->

## Geräte-Modus & TV-Verwaltung

Monitore sind **generische Geräte**: Jeder Raspberry Pi öffnet *dieselbe*
Adresse (`…/monitor`). Pi-Monitore melden sich mit ihrer CPU-Seriennummer
(`device=pi-<serial>`); ohne `?device` vergibt sich die Seite beim ersten
Start eine eigene, dauerhafte Geräte-ID (im `localStorage`). Solange dem
Gerät kein Feld zugewiesen ist, zeigt der TV groß einen **Kopplungs-Code**
(die **letzten** vier alphanumerischen Zeichen der ID). Bewusst das Ende:
alle Pi-Serials beginnen mit demselben Präfix (`00000000…`), die ersten
vier Zeichen wären sonst für jeden Pi gleich („PI00") und nicht
unterscheidbar.

Im Tool führt die Seite **„Court-Monitore"** (Dashboard → Court-Monitore)
alle Geräte auf, die sich gemeldet haben:

- **Online-Status** je Gerät (grün, wenn der letzte Poll < 6 s her ist).
- **Feld-Zuweisung** per Dropdown (Feld-Monitor, Zähltafel, Info-Anzeigen,
  Werbung, Kombi) — jederzeit umstellbar; der Monitor übernimmt das neue
  Feld beim nächsten Poll (~1 s im LAN, ≤ 3 s Cloud).
- **Identifizieren** — der Monitor blendet Code + Feld groß ein, damit
  man Gerät und TV zuordnen kann. Wirkt in **allen** Anzeigen — Einzelfeld
  (`monitor.html`), Court-Übersicht (`overview.html`) und Kombi
  (`combo.html`) (seit v0.9.93; davor nur Einzelfeld).
- **Neu laden** — der Monitor lädt seine Seite neu (falls er hängt). Seit
  v0.9.255 meldet eine Anzeige, die stillsteht, das von sich aus ins Log
  (`stillstand`, siehe [logging.md](logging.md)) — bleibt ein Bild stehen,
  lohnt vor dem Neuladen ein Blick dorthin: Die Zeile sagt, ob überhaupt noch
  etwas ankam oder ob die Seite es verworfen hat. (Bis v0.9.288 meldete der
  Einzelfeld-Monitor in jeder Spielpause fälschlich `keine_abrufe`, weil ein
  `304` „nichts Neues" nicht als Lebenszeichen zählte — Details in
  logging.md.)

- **TV an / TV aus** — schaltet den Fernseher am Pi über HDMI-CEC (seit
  v0.9.406, siehe „Fernseher an- und ausschalten" unten). Der Knopf
  erscheint nur bei Pis, die das können.

Die Zuweisungen liegen in `monitor-assignments.json` im
App-Config-Verzeichnis und überstehen einen bts-light-Neustart.
Fernbefehle reiten auf dem normalen `…/state`-Poll mit — es gibt keinen
zusätzlichen Verbindungsweg zum Pi, daher funktioniert die Steuerung in
LAN **und** Cloud. Jeder Befehl trägt eine je Gerät hochzählende `id`;
der Monitor führt ihn genau einmal aus (auch nach „Neu laden" kein
Endlos-Reload).

### Fernseher an- und ausschalten

Hängt der Monitor an einem Raspberry Pi mit aktueller SD-Karte, lässt sich
der Fernseher von der Seite **Court-Monitore** aus schalten — der Pi gibt den
Befehl über das HDMI-Kabel (CEC) an den Fernseher weiter.

- Je Gerät zeigt ein Knopf den Zustand des Fernsehers: **TV an**, **TV aus**
  (Standby) oder **TV ?** (der Fernseher antwortet nicht — ohne Strom, oder
  HDMI-CEC ist am Fernseher abgeschaltet). Ein Klick schaltet sofort um,
  ohne Rückfrage; bis der Fernseher reagiert hat, steht dort **TV …**.
  <!-- pruef: "TV ?" in src/pages/CourtMonitorPanel.tsx -->
- Über der Geräteliste schalten **Alle TVs an** und **Alle TVs aus** alle
  gerade gezeigten Fernseher auf einmal; mit dem Hallen-Filter nur die einer
  Halle. Vor „Alle TVs aus" fragt die Seite nach.
  <!-- pruef: "Alle TVs aus" in src/pages/CourtMonitorPanel.tsx -->
- Der Fernseher reagiert nach wenigen Sekunden: Der Pi fragt alle 5 Sekunden
  nach, ob es einen Befehl gibt.
- Ein Befehl wirkt **einmal**. Wer den Fernseher danach mit der Fernbedienung
  schaltet, wird nicht überstimmt.
- **Strom an heißt Fernseher an:** Startet der Pi neu (Steckdosenleiste aus
  und wieder an), weckt er den Fernseher wie bisher — ein früheres „aus"
  gilt dann nicht mehr.
- Ein ausgeschalteter Fernseher lässt den Pi weiterlaufen; nach dem
  Einschalten steht die Anzeige wieder da.

Der Knopf **fehlt**, wenn der Pi nichts meldet: ältere SD-Karte (neu
bespielen oder `setup-monitor.sh` erneut ausführen), CEC für die Karte
abgeschaltet (`bts-cec-aus.txt`), kein Pi (Smart-TV-Browser, Laptop) oder ein
Monitor, der über die **Cloud-Adresse** läuft — geschaltet wird nur im
Hallennetz, direkt am Turnier-PC. Monitore an einem Hallen-PC im
Slave-Betrieb sind ebenfalls nicht schaltbar.

Ob ein Fernseher auf „aus" hört, hängt vom Gerät ab: HDMI-CEC muss am
Fernseher eingeschaltet sein (Namen je Marke in
[pi-setup.md](pi-setup.md)), und einzelne Modelle ignorieren den
Standby-Befehl. Der Pi wiederholt ihn deshalb bis zu dreimal.

<!-- handbuch:aus -->
**Technik.** Der Browser auf dem Pi kann kein CEC. Deshalb fragt der
CEC-Dienst (`bts-cec.sh`) selbst: `GET /pi-tv?device=pi-<Serial>&tv=<Zustand>&start=<0|1>`
am Turnier-PC (nur LAN, ohne Auth wie `/pi-log`). Antwort ist eine
Textzeile: `an <Marke>`, `aus <Marke>` oder `-`. Der Pi führt einen Befehl
aus, wenn sich die Marke ändert; `start=1` (erste Abfrage nach dem
Hochfahren) verwirft das alte Soll. Zustand und Befehle liegen nur im
Arbeitsspeicher (`tablet/tv.rs`, `TvStore`) — nach einem Neustart von
bts-light gibt es keinen Befehl. Die Adresse des Turnier-PCs legt das
Kiosk-Skript für den Dienst in `bts-monitor-pc` ab.
<!-- pruef: "/pi-tv" in src-tauri/src/tablet/server.rs -->
<!-- pruef: "bts-monitor-pc" in pi/paket/bin/bts-monitor.sh -->
<!-- handbuch:an -->

**Direkt-Variante:** Wer einen Monitor fest auf ein Feld nageln will,
nutzt weiterhin `…/court/<Feld>/display` — ohne Zuweisungs-Schritt.

## Niedrig-latente Anzeige (WS-Nudge)

Der Spielstand erscheint auf dem TV **nahezu sofort** (statt erst beim nächsten
Poll). Grundlage ist ein **WebSocket-„Nudge"** (ADR 0016): Ändert sich an einem
Feld etwas (Punkt gezählt, Aufruf/Pause, Feld geräumt), schickt der Server/Relay
an die Monitor-Clients ein winziges `{"court":<id>,"seq":<n>}` — **keine**
Score-Daten. Der Client löst daraufhin seinen **bestehenden** `…/state`- bzw.
`/health`-`fetch` aus. So bleibt der Poll-Endpunkt die **einzige** Datenquelle
(eine Serialisierung, ein Renderpfad) — kein Flackern, kein Rückwärtsspringen.

- **Routen:** `GET /monitor-ws?court={id}` (LAN) bzw. `GET /{ns}/monitor-ws?court={id}`
  (Cloud, durch nginx `/bts-relay/` wie die Tablet-WS). `court` weggelassen →
  Nudges **aller** Felder (Feld-Übersicht `overview.html`); gesetzt → nur dieses
  Feld (fester Court-Monitor). Geräte-zugewiesene Monitore abonnieren alle Felder
  und filtern clientseitig auf ihr aktuelles Feld.
- **`seq`** zählt je Feld monoton hoch und **beginnt bei der Uhrzeit** (seit
  v0.9.239), damit die Zahl einen Neustart von Turnier-PC oder Relay
  übersteht — sonst hielte eine Anzeige mit gemerktem Wert danach jeden
  neuen Stand für veraltet und bliebe stehen.
- **Seit v0.9.239 tragen auch die Voll-Antworten dieselbe Zahl** — in
  `/health` als eigene Karte `seqs` (CourtID → Zahl) **neben** der
  Feld-Liste, in `/court/{id}/state` als Feld `seq`; in LAN und Cloud
  gleich. Die Karte steht bewusst neben der Liste: Die Marke der Antwort
  hängt an der Liste, und eine Zahl darin wechselte bei jedem Anstoß —
  damit wäre die Bestätigung ohne Nutzdaten wirkungslos. Damit ordnet die Anzeige Push und Abruf zueinander: Ein **Push**
  gilt nur bei echt größerer Zahl (ein doppelter Anstoß löste sonst einen
  Abruf ohne neuen Inhalt aus), eine **Voll-Antwort** schon bei gleicher —
  sie darf denselben Stand berichtigen, etwa wenn in BTP ein Satzstand von
  Hand zurückgenommen wird. Fehlt die Zahl (älterer Absender), gilt der
  Stand immer. Die Regel steht als `src/io/monitorSeq.mjs` mit eigenem
  CI-Schritt; beide Anzeige-Seiten tragen eine Inline-Kopie.
- **Herzschlag alle 10 s** (seit v0.9.241, Spec `monitor-livestand-push` S6):
  Neben dem WS-Ping — der für JavaScript unsichtbar ist — schicken Host und
  Relay ein sichtbares `{"hb":<ms>}` **ohne** `court`-Feld, das ältere Seiten
  folgenlos verwerfen. Erst dadurch kann eine Anzeige „die Leitung lebt" von
  „es passiert gerade nichts" unterscheiden: In einer ruhigen Halle vergehen
  zwischen zwei Ballwechseln Minuten, und ein halbtoter Socket meldet
  stundenlang `OPEN`, ohne je etwas zu liefern.
- **Der Relay verabschiedet Anzeigen aktiv** (ebenfalls seit v0.9.241): Kann
  er eine Verbindung nicht eintragen (Host noch nicht da, oder Fan-out-Deckel
  erreicht), schließt er sie sofort statt sie still offen zu lassen — der
  Herzschlag hielte sie sonst für gesund, obwohl nie ein Anstoß käme. Ebenso
  beim Aufräumen eines Namespace, dessen Host weg ist. Die Anzeige fällt
  dadurch auf den Poll und in die Offline-Blende und verbindet sich über
  ihren Reconnect-Wächter neu, sobald der Turnier-PC wieder da ist.
- **Poll bleibt Fallback:** Der Sicherheits-Poll läuft **durchgehend** weiter
  (seit v0.9.241 nicht mehr pausierend) — im 250-ms-Takt, und nur bei
  **gesundem** Kanal und gesetztem Schalter im 4-s-Takt. Er hört **nie ganz**
  auf, denn an ihm hängt mehr als der Spielstand: das Lebenszeichen des
  Geräts (20-s-Fenster), seine Fernbefehle, `redirectTo`, die
  Geräte→Feld-Zuweisung und jede Änderung, die nur die Antwort-Revision hebt,
  ohne anzustoßen (Feld-Beschriftungen, Hallen-Zuordnung, Aufruf-Schwellen,
  Hallen-Farben). Gemessen wird gegen den **letzten tatsächlichen Abruf** —
  in einer regen Halle fällt dadurch kein zusätzlicher an. Gesund heißt: Socket
  offen, letztes Frame (Anstoß **oder** Herzschlag) keine 25 s her, letzter
  Abruf erfolgreich; ein **einziger** Fehlversuch schaltet sofort zurück.
  Bleibt der Herzschlag über 25 s aus, schließt die Anzeige den Socket aktiv,
  damit der Reconnect-Watchdog mit Backoff neu verbindet. Die Regel steht als
  `src/io/pushHealth.mjs` mit eigenem CI-Schritt; beide Anzeige-Seiten tragen
  eine Inline-Kopie. **Kein Regress** — fällt der Push aus, verhält sich die
  Anzeige wie zuvor, nur mit schnellerem Poll.
- **Frist für den Stand-Abruf: Kopfzeilen 5 s, Rumpf 15 s** (seit v0.9.287,
  Turnier 05./06.09.2026): Der Abruf hatte keinen Timeout. Ging eine Antwort
  im WLAN-Roaming zwischen Router und Access-Point verloren, blieb der Abruf
  offen — bei `monitor`, `overview` und `tafel` hielt der In-Flight-Schutz
  jeden weiteren Poll zurück, bei `combo`, `winners`, `preparation` und der
  Feldwahl `lobby` hängt der nächste Abruf am Ende des vorigen. Die Anzeige
  fror **ohne Blende** ein, obwohl Tablets und TL-Web am selben Turnier-PC
  sauber liefen; der WebSocket verband nach 25 s zwar neu, sein Anstoß lief
  aber in denselben blockierten Abruf — und bei Feld-Monitor und Zähltafel
  reist auch der Fernbefehl „Neu laden" über genau diesen Abruf (Übersicht
  und Kombi bekommen ihn über den getrennten Zuweisungs-Check). Erst die
  TCP-Sendewiederholung des Geräts löste den Knoten — nach Minuten. Seit
  v0.9.287 endet ein Abruf als Fehler, wenn die Kopfzeilen nicht binnen 5 s
  da sind oder der Rumpf danach länger als 15 s braucht, und nimmt damit den
  bekannten Weg: Blende, Kanal ungesund, 250-ms-Takt, nächster Abruf auf
  frischer Verbindung. Zwei Budgets, weil die Übersicht unkomprimiert rund
  16 KB wiegt und eine ferne Halle am LTE-Hotspot langsam, aber lebendig sein
  darf; zusammen bleiben sie unter der 25-s-Schwelle des Herzschlags. Drei
  Folgeregeln gehören dazu: Die **ETag-Marke** wird erst nach dem Rumpf
  übernommen (sonst fragte der nächste Abruf mit der Marke eines nie gezeigten
  Standes und bekäme ein 304), die Übersicht **entwarnt** erst nach dem Rumpf
  (sonst käme bei wiederholtem Kopfzeilen-ja/Rumpf-nein nie die Blende), und
  der sekündliche **Zuweisungs-Check** hat denselben In-Flight-Schutz samt
  Frist (sonst parkte er während eines Hängers jede Sekunde einen weiteren
  Abruf auf der toten Leitung). Die Regel steht als `src/io/abrufFrist.mjs`
  mit eigenem CI-Schritt; die acht Anzeige-Seiten (einschließlich der Werbe-Seite `ad`) und `tl.html` tragen eine
  Inline-Kopie.
- **Schalter `push_fallback_slow`** (`config.json`, Abschnitt `court_monitor`;
  **Standard aus**): Erst er erlaubt den 4-s-Takt. Ohne ihn pollt eine frisch
  aktualisierte Installation exakt wie vorher — die Entlastung ist der
  eigentliche Gewinn der Spec und zugleich ihr größtes Risiko, deshalb bleibt
  sie eine bewusste Entscheidung. Der Schalter reist als `pushFallbackSlow`
  zur Anzeige — in `/court/{id}/state` in der `config`, in `/health` im
  `callTimer`-Umschlag (und damit in der Marke der Antwort, sonst käme das
  Umlegen erst mit der nächsten Feld-Änderung an). Er wirkt nach dem nächsten
  Abruf.
- **Auch die Feld-/Match-Zuweisung wird angestoßen** (seit v0.9.238, Spec
  `monitor-livestand-push` S3). Sie ist BTP-Snapshot-getrieben und damit kein
  Einzel-Ereignis wie ein gezählter Punkt; deshalb vergleicht der Turnier-PC
  bei jedem neuen BTP-Stand die Belegung je Feld — Match und Satzstand — mit
  der des Vorgängers und weckt **nur die Abweichungen**. Das deckt Zuweisung,
  Räumung, Feldwechsel und den in BTP von Hand eingetragenen Satzstand ab.
  Über die Cloud tun dasselbe die Relay-Arme `MatchAssigned`/`MatchCleared`,
  jeweils erst nachdem ihr Zwischenstand steht.
- **Pause, Behandlung und Aufschlag stoßen selbst an** (in der Cloud seit
  v0.9.245): Dieser Zustand erschien vorher nur, wenn zufällig ein gezählter
  Punkt hinterherkam — er hatte keinen eigenen Anstoß. Eine begonnene
  Behandlung wird damit sofort sichtbar statt erst beim nächsten
  Sicherheits-Abruf.
- **Die Übersicht wird einmal gerechnet, nicht je Anzeige** (im Hallennetz
  seit v0.9.236, in der Cloud seit v0.9.245): Zwanzig Fernseher fragen viermal
  je Sekunde nach; der Zustand entsteht trotzdem nur, wenn sich wirklich etwas
  geändert hat — und spätestens nach einer Viertelsekunde ohnehin einmal neu,
  falls eine Änderung übersehen wurde. Gemeldet wird an drei Stellen: bei
  jedem Anstoß, bei einer neuen Feldliste und bei einem neuen
  Monitor-Datensatz (Aufruf-Timer, Fallback-Schalter) — die beiden letzten
  stoßen nicht an und brauchen deshalb eine eigene Meldung.
- **Bestätigung „nichts Neues"** (im Hallennetz seit v0.9.236, in der Cloud
  seit v0.9.243): Hat sich seit dem letzten Abruf nichts geändert, antwortet
  der Server mit einer leeren Bestätigung statt mit dem vollen Stand. Die
  Anzeige zeigt einfach weiter, was sie hat. Im Leerlauf sind das über 99 %
  der Abrufe. Die Marke hängt am **ausgelieferten Inhalt**, nicht an der
  Ordnungszahl — sonst wechselte sie bei jedem Anstoß, auch bei einem ohne
  sichtbare Folge, und die Bestätigung wäre wirkungslos.
- **Schmaler Abruf je Feld** (seit v0.9.242, Spec `monitor-livestand-push` S7):
  `…/health?court=<CourtID>` liefert dieselbe Antwortform, aber nur dieses eine
  Feld — samt seiner Ordnungszahl und **ohne** die der Nachbarfelder. In LAN
  und Cloud gleich. Eine unbekannte, negative oder nicht-numerische Nummer
  liefert `courts: []` mit HTTP 200; die Antwort verrät also nicht, welche
  Felder es gibt. Ohne den Parameter ist die Antwort unverändert.
- **Grenzen:** Der Nudge ist reine Anzeige-Beschleunigung; er ändert keine
  Ownership und keine Zählung.


### Cloud: „Keine Verbindung zum Turnier-PC" (seit v0.9.388)

Verliert der Turnier-PC die Verbindung zur Cloud, halten die Cloud-Anzeigen
den letzten Stand 20 Sekunden lang. Danach zeigen Monitor und Zähltafel
**Keine Verbindung zum Turnier-PC** und dunkeln den Stand ab; Feld-Übersicht,
Kombi und „In Vorbereitung" zeigen ihr rotes Banner mit demselben Text
sofort (statt erst nach dem zweiten Fehlversuch).
<!-- pruef: "Keine Verbindung zum Turnier-PC" in src-tauri/assets/monitor.html -->
<!-- pruef: "Keine Verbindung zum Turnier-PC" in src-tauri/assets/tafel.html -->

- Kommt der Turnier-PC zurück, läuft die Anzeige von selbst weiter.
- Ein Gerät **ohne Zuweisung** behält die Kopplungs-Seite mit seinem Code und
  zeigt den Hinweis dazu.
- Jede andere Störung heißt weiter **Verbindung unterbrochen** — dann liegt es
  an der Leitung dieses Geräts.
<!-- pruef: "Verbindung unterbrochen" in src-tauri/assets/monitor.html -->
- Bei „Turnier-PC weg" lädt das Gerät kein Diagnose-Log hoch (es ist nicht
  sein Fehler); der Wechsel steht nur in seinem Log-Puffer. Auch der
  Stillstands-Wächter schweigt dann.
- Die Geräte behalten ihre Zuweisung, solange der Relay die Turnierdaten
  hält (60 Minuten ohne Turnier-PC). Danach zeigen sie die Kopplungs-Seite
  mit ihrem Code und dem Hinweis — und kehren von selbst zu ihrer Anzeige
  zurück, sobald der Turnier-PC wieder da ist.
- Im Hallennetz (LAN) gibt es diese Meldung nicht: Dort ist der Turnier-PC
  selbst der Server.
- Die Stream-Einblendung zeigt nie einen Fehlertext; sie wird rund 80 s nach
  dem Verlust durchsichtig.

Technik: [cloud-relay.md](cloud-relay.md), Abschnitt „Ohne Turnier-PC".

## Datenfluss

Der Monitor braucht **keinen neuen Datenweg** — alle Daten liegen schon
vor:

- Der LAN-Server bzw. der Relay kennt pro Feld das aktuelle Match
  (`MatchBrief`, seit v0.7.0 mit `discipline`, `matchNumber` und je
  Spieler `nationality`) und den Satzstand.
- Zählt ein Tablet das Feld, spiegelt es laufend seinen vollen
  Spielzustand (`court_state`) an den Server/Relay — darin stehen
  Aufschlag-Seite und Pause. Der Monitor liest diesen Zustand **rein
  lesend** mit.

`monitor.html` baut die Anzeige aus dem `…/state`-JSON
([`relay_proto::MonitorState`](../relay-proto/src/lib.rs)): Match-Info +
roher `court_state` + Konfiguration + Werbebild-Liste.

### Verhalten ohne `court_state` (kein zählendes Tablet)

| Wert            | Tablet zählt        | kein Tablet              |
|-----------------|---------------------|--------------------------|
| Satzstand       | live vom Tablet     | aus BTP                  |
| Aufschlag       | angezeigt           | nicht angezeigt          |
| Pausen-Timer    | angezeigt           | nicht angezeigt          |

### Score-Spiegel des Hosts (v0.9.200): Cloud-Anzeigen auch bei LAN-Tablets

Bis v0.9.199 kannte der Relay Satzstand und `court_state` **nur von
Cloud-Tablets** (`score_update`/`state_sync` über die Tablet-WS). Zählte ein
Tablet im LAN — der Normalfall im `LanAndCloud`-Mischbetrieb —, blieben
Cloud-Monitor, Cloud-Court-Anzeige und Cloud-Übersicht auf 0:0 stehen
(Turnier-Befund 13.08.2026, Zwei-Hallen-Turnier).

Seit v0.9.200 spiegelt der Host jeden Feld-Stand als
`HostFrame::ScoreUpdate` (Satzliste + opaker `court_state`) an den Relay,
auf zwei Wegen:

- **Nudge-getrieben** (niedrige Latenz): Der Relay-Client abonniert den
  **eigenen** Monitor-Nudge-Kanal (A1, „alle Felder" wie die LAN-Übersicht)
  und schickt bei jedem Signal den Stand des Felds.
- **2-s-Sweep** im Zuweisungs-Tick, **nach** `push_all_courts` (gleiche
  FIFO-Wire → der Relay kennt das Match, bevor der Spiegel eintrifft). Der
  Sweep fängt die nudge-losen Fälle ein: Reconnect/Relay-Neustart (leerer
  Cache dort), Court-Wechsel und BTP-Handeingaben ohne Tablet. Ein
  Zuweisungs-Push verwirft den Fingerabdruck des Felds, damit der Sweep
  einen zuvor vom Relay verworfenen Spiegel sicher wiederholt.

Beide Wege deduplizieren über einen Fingerabdruck je Feld (das zuletzt
gebaute Frame). Der Relay übernimmt den Stand in
`court_scores`/`court_state` mit dem Stale-Schutz des Tablet-Wegs — plus
zwei Spiegel-Regeln: **Leere Sätze überschreiben keinen vorhandenen
Live-Stand** (frisch ersetzter Turnier-PC ohne `live-scores.json` darf ein
zählendes Cloud-Tablet nicht auf 0:0 zurückwerfen), und ein `court_state`,
dessen **eingebettete** `match.matchId` nicht zum gemeldeten Match passt,
wird verworfen (wie `store_court_state`). Damit zeigen die Cloud-Anzeigen
auch Aufschlag und Pausen-Timer des LAN-Tablets; nur das `serving_team` im
`/{ns}/health` der Übersicht bleibt vorerst `null`.

## Sponsor-Leiste (kleine Werbung neben dem Turnierlogo)

Jedes Werbebild lässt sich im Setup mit dem Haken **„Leiste"**
(`set_court_ad_bar`) als Leisten-Sponsor markieren. Die Markierungen liegen in
`court-ads/court-ad-bar.json` (getrennt von den Labels, abwärtskompatibel).
`/info/ad/state` weist sie als `barAds` aus, dazu `hasLogo`; das Turnierlogo
kommt über den neuen Endpunkt **`/info/logo`** (aus `config.tournament_logo`).

Die markierten Bilder erscheinen — neben dem Turnierlogo — klein in der oberen
Leiste von **Feldübersicht**, **Vorbereitung**, **Court-Monitor** (nur im
laufenden Spiel, der Werbe-Leerlauf bleibt Vollbild) und **Tablet** (breite
Geräte). In der Regel 1–2 Bilder, kein Rotieren. Fehlt ein Motiv, entfernt
`onerror` es. Spec + Phasen (Cloud, badhub-Seiten):
[features/werbung-leisten.md](features/werbung-leisten.md).

## Hintergrundfarbe und Feldbezeichnung je Werbebild (seit v0.9.247)

Das **Leerlauf-Vollbild** (Werbung, solange kein Spiel auf dem Feld läuft)
zieht jedes Bild immer so weit auf, dass es die volle Breite **oder** die volle
Höhe des Bildschirms füllt — je nach Seitenverhältnis, ohne zu verzerren oder
abzuschneiden. Das gilt auch für kleine Bilder (seit v0.9.340; vorher wurden
sie nur verkleinert, nie vergrößert).

Der Hintergrund war bisher immer schwarz. Jedes Bild bekommt jetzt im Setup zwei eigene
Einstellungen — direkt unter seinem Namen, mit Vorschau daneben:

- **Hintergrund**: eine frei wählbare Farbe, die die Fläche füllt, die das
  Bild bei `object-fit: contain` nicht abdeckt. Sponsorlogos, die für weißen
  Grund gemacht sind, stehen damit nicht mehr im schwarzen Kasten.
- **Feld zeigen**: die Feldbezeichnung erscheint klein in der oberen linken
  Ecke. Dafür wird das Bild auf 84 % verkleinert, damit ringsum ein Rand in
  der Hintergrundfarbe bleibt — so steht die Bezeichnung **immer** auf der
  reinen Farbe und nie auf dem Motiv. Ein randfüllendes 16:9-Motiv auf einem
  16:9-Fernseher ließe sonst keinen Platz.

Die **Schriftfarbe** ist nicht einstellbar: Der Host rechnet sie aus der
Hintergrundfarbe (relative Luminanz nach WCAG) und schickt sie mit. Es gibt
also keinen Weg, die Feldbezeichnung unlesbar zu konfigurieren (ADR 0041).

Weitere Regeln:

- Trägt **mindestens ein** Bild eines Feldes den Haken, bleibt die
  Feldbezeichnung über die ganze Rotation stehen und alle Bilder werden gleich
  verkleinert — sonst spränge die Bildgröße im Rotationstakt.
- Ist die Feldbezeichnung **leer** (im Cloud der Fall, solange dem Feld noch
  nie ein Spiel zugewiesen war), entfällt sie samt Verkleinerung: volle
  Bildfläche statt leerem Rand.
- Der Farbwechsel zwischen zwei Bildern blendet weich über.
- Die reine **Werbe-Anzeige** auf Info-Bildschirmen (`/info/ad`) übernimmt die
  Farbe, aber keine Feldbezeichnung — sie hängt an keinem Feld.
- Ohne Einstellung bleibt alles wie vorher: Schwarz, keine Bezeichnung.

Ablage: `court-ads/court-ad-style.json` — die **dritte** Seiten-Datei neben
Labels und Leisten-Markierung. Bewusst nicht in die Labels-Datei mit hinein:
deren Deserializer ist strikt, ein Formatwechsel löschte beim Auto-Update
still alle Anzeigenamen. Command: `set_court_ad_style` (validiert `#rrggbb`,
löst **keinen** badhub-Push aus — anders als der „Leiste"-Haken). Spec:
[features/werbung-hintergrund-und-feld.md](features/werbung-hintergrund-und-feld.md).

## Zwischenspeichern der Bilder (seit v0.9.225)

Werbebilder und Turnierlogo waren ausdrücklich vom Zwischenspeichern
ausgenommen (`Cache-Control: no-store`). Weil die Werbeanzeige ihr Motiv
alle `ad_interval_s` (Standard 10 s) wechselt, holte jedes Gerät dabei jedes
Mal die vollen Bilddaten — bei einem 1-MB-Motiv rund 360 MB je Stunde und
Anzeige, im Cloud-Betrieb über die Internetleitung.

Beide Routen geben jetzt in **beiden** Betriebsarten eine Kennung (`ETag`)
mit und dürfen zwischengespeichert werden. Nach Ablauf der Frist bestätigt
der Server ein unverändertes Bild mit `304` (rund 200 Byte) statt es erneut
zu senden.

| Bild | Kennung aus | Frist |
|---|---|---|
| Werbebild (LAN, `/ads/{datei}`) | Größe + Änderungszeit der Datei — ohne sie zu lesen | 5 Min |
| Werbebild (Cloud, `/{ns}/ads/{index}`) | Inhalt des hochgeladenen Bildes | **1 Min** |
| Turnierlogo (LAN, `/info/logo`) | Inhalt der Base64-Daten | 5 Min |
| Turnierlogo (Cloud, `/{ns}/info/logo`) | Inhalt des hochgeladenen Logos | 5 Min |

Vier Entscheidungen, die dahinterstehen:

- **Kein `immutable`.** Zwar vergibt der Upload eindeutige Namen
  (`ad-<ms>.<endung>`), aber das `court-ads/`-Verzeichnis liegt offen: Wer
  eine Datei von Hand hineinlegt und später ersetzt, bekäme sonst tagelang
  das alte Bild.
- **Cloud-Werbebilder nur eine Minute.** Im Hallennetz bindet der Dateiname
  die Adresse an genau ein Bild, in der Cloud ist die Adresse der
  Listen-**Index**. Löscht die Turnierleitung ein Werbebild, rücken alle
  folgenden Indizes auf — eine Anzeige zeigte dann bis zum Ablauf der Frist
  nicht bloß ein altes, sondern ein **falsches** Motiv. Bei Sponsoren ist
  das etwas anderes als „veraltet". Das Turnierlogo hat eine feste Adresse
  je Namespace und darf deshalb länger gelten.
- **Die Cloud-Kennung hängt am Inhalt, nicht am Upload.** Der Host lädt sein
  Monitor-Bündel bei jedem Verbindungsaufbau neu hoch; wären die Kennungen
  an den Upload gebunden, entwertete jeder WLAN-Wackler sämtliche
  Bild-Zwischenspeicher.
- **Auch die Logo-Kennung hängt am Inhalt** und nicht an `(Länge, MIME)`.
  Sie ist zugleich der Schlüssel des Dekodier-Zwischenstands: Zwei
  verschiedene Logos gleicher Base64-Länge und gleichen Typs hätten sonst
  auch frischen Anzeigen dauerhaft die alten Bytes geliefert.

`If-None-Match` wird nach RFC 9110 ausgewertet — als Liste, mit `*` und mit
schwachem Vergleich. Ein Zwischenspeicher auf dem Weg (nginx vor dem Relay)
darf eine Marke abschwächen; ein reiner Gleichheitstest wäre dann still
wirkungslos, und der ganze Gewinn wäre weg.

**Die Sponsor-Leiste wird bewusst bei jedem Durchlauf neu gebaut**, ohne
Abgleich auf Unverändertheit. Ein solcher Abgleich könnte nur die *Namen*
der Bilder vergleichen, nicht ihren Inhalt — ein ausgetauschtes Logo oder
Werbebild unter gleicher Adresse bliebe dann für immer stehen, weil das
`<img>` nie neu entsteht und der Browser die Adresse nie wieder anfragt.
Teuer ist der Neuaufbau nicht mehr: Mit Kennung und Cache-Frist kostet er
höchstens einmal je Frist eine Bestätigung von rund 200 Byte je Bild.

## Last am Turnier-PC (seit v0.9.223)

Jeder Monitor fragt im 250-ms-Takt nach — der WS-Anstoß senkt die
Latenz, nicht die Zahl der Abrufe (das „frisch"-Fenster von 1,2 s greift
bei realem Ballwechsel-Abstand selten). Bei zwanzig Anzeigen sind das
rund achtzig Abrufe pro Sekunde. Drei Dinge machen die inzwischen
billig:

- Die **Konfiguration** wird geteilt statt kopiert und nur **einmal** je
  Abruf gelesen (vorher zweimal, jedes Mal inklusive des Turnierlogos als
  Base64-Text von bis zu 2,7 MB).
- Die **Werbebild-Liste** kommt aus einem Zwischenstand und wird nur neu
  eingelesen, wenn sich der Ordner geändert hat (vorher ein
  Verzeichnis-Lesen je Abruf). Dasselbe gilt seit v0.9.225 für die
  „Leisten-Sponsor"-Markierungen (`court-ad-bar.json`).
- Der gespiegelte **Spielstand** (`courtState`) geht ohne den
  Verlaufsspeicher des Tabletts an die Anzeigen: `history` (bis zu 50
  Zwischenstände, jeder mit einer Vollkopie des Ballwechsel-Protokolls)
  und `rallyLog` fallen weg — spät im Match zweistellige Kilobyte je
  Abruf. Die Anzeigen lesen daraus ohnehin nur Aufschlag, Pause, Aufgabe
  und Startzeit; das Tablet selbst bekommt beim Wiederverbinden
  weiterhin den vollen Stand (sein Rückgängig-Gedächtnis).
  Seit v0.9.374 fallen auch die **Zettel-Ereignisse** (`events`, also
  Karten) weg, und das **Relay** verschlankt genauso: Vorher reichte es den
  vollen Stand eines Cloud-Tablets an jeden Cloud-Monitor
  (`relay_proto::schlanker_anzeige_stand`, geteilt von Turnier-PC und Relay).

## Antwortcache der Übersicht (seit v0.9.236)

Die Route `/health` liefert allen Übersichts-Anzeigen den Zustand **aller**
Felder. Berechnet wurde er bisher bei **jedem** Abruf neu — je Feld ein
Durchlauf durch alle Spiele plus ein Auswerten des Tablet-Stands. Bei
zwanzig Anzeigen im 250-ms-Takt waren das rund siebzig Berechnungen je
Sekunde (gemessen, siehe Spec).

Jetzt wird einmal gerechnet und das Ergebnis wiederverwendet. Es gilt,
solange **beides** stimmt:

- **die Revision** — sie steigt bei jedem Nudge (ein Feld hat sich
  geändert), bei jedem neuen BTP-Stand und bei jedem Schreibvorgang an der
  Konfiguration (dort stecken Hallen-Farben und Aufruf-Timer);
- **die Hart-TTL von 250 ms** — das Sicherheitsnetz gegen eine
  Änderungsquelle, an die niemand gedacht hat. Schlimmstenfalls ist eine
  Anzeige eine Viertelsekunde alt, statt bis zum nächsten Ereignis falsch
  zu bleiben.

Ist der Zwischenstand kalt oder abgestanden, rechnet der Server wie vorher.
**Er ist Beschleuniger, nicht Wahrheit.**

Dazu bekommt jede Antwort eine Marke (`ETag`). Fragt eine Anzeige mit
dieser Marke nach und hat sich nichts geändert, antwortet der Server mit
einer leeren Bestätigung (HTTP 304) statt mit rund 16 KB. Der Relay kennt
weder Marke noch Zwischenstand — im Cloud-Betrieb läuft alles wie bisher.

Eine Folge davon steckt in der Anzeige selbst: Die Uhr „Zeit seit Aufruf"
lief früher beiläufig mit, weil viermal je Sekunde ein voller Stand kam.
Sie rechnet jetzt aus einem gemerkten Zeitversatz zur Server-Uhr und hat
einen eigenen Sekundentakt, der nur läuft, solange überhaupt eine Uhr
sichtbar ist.

## Feld-Übersicht: nur noch die Ziffern neu (seit v0.9.240)

Die Übersicht (`overview.html`) warf bei jedem eintreffenden Stand das
komplette Board weg und baute alle Kacheln neu — bei zwanzig Feldern rund
siebzig Mal je Sekunde, für eine Änderung von zwei Ziffern. Genau das
ruckelte auf schwächeren Pis.

Jetzt tauscht sie im Normalfall nur die Satzstand-Spalten der betroffenen
Karten aus. **Neu gebaut wird**, sobald sich mehr ändert als der
Punktestand: neuer Satz, anderes Spiel, Feld wird frei oder belegt,
Behandlungspause, Turnierleitung gerufen, andere Feld-Menge oder
-Reihenfolge, andere Halle oder Hallen-Farbe, geänderte Namen oder Nationen,
gewechselte Sichtbarkeit der Aufruf-Uhr — und beim Umschalten der
Hallen-Rotation. **Spätestens alle 30 Sekunden** ohnehin einmal komplett:
Sollte sich je etwas verschoben haben, richtet sich die Anzeige damit von
selbst wieder ein.

Die Zuständigkeitsgrenze steht als `src/io/courtPatch.mjs` mit eigenem
CI-Schritt (32 Prüfungen); `overview.html` trägt eine Inline-Kopie.

Der **Einzelfeld-Monitor bleibt unverändert** — er hat nie ein ganzes Bild
weggeworfen, sondern setzt seine Texte an bestehenden Elementen.

## Messen, was die Anzeigen kosten (seit v0.9.235)

Erste Etappe der Spec
[features/monitor-livestand-push.md](features/monitor-livestand-push.md):
Bevor an der Strecke etwas umgebaut wird, misst sie sich selbst. Drei
Werkzeuge, alle abschaltbar und ohne Wirkung auf die Anzeige:

**1. Zähler im Turnier-PC.** Gezählt werden die Zustands-Abrufe (`/health`
und `/court/{id}/state`, jeweils **getrennt** nach nudge-getrieben und
Fallback-Takt) samt ihrer Antwortgröße, die Bau-Dauer der Übersicht, die
Schreibvorgänge der `live-scores.json` und die verschickten Nudges. Die
Trennung liefert die Anzeige selbst über `&src=push|poll` am Abruf; eine
Seite aus einem älteren Stand sendet den Parameter nicht, ihr Abruf zählt
dann als `poll` — was er auch ist.

**2. Ausgabe.** Alle zehn Sekunden eine Zeile im Diagnose-Log (kommt über
den Log-Upload auch aus einem echten Turnier zurück, siehe
[logging.md](logging.md)), und im LAN zusätzlich `GET /debug/perf` als
JSON. Passiert nichts, wird auch nichts geschrieben. Die Route gibt es
**nur im LAN** — im Internet hätte eine unauthentifizierte Lastauskunft
nichts zu suchen. Sie trägt ausschließlich Zahlen, per Wächter-Test
abgesichert.

**3. Lastskript.** `node scripts/last-monitor.mjs --base
http://<turnier-pc>:8088/` simuliert zwanzig zählende Tablets, zwanzig
Feld-Übersichten und wahlweise feste Court-Monitore — mit demselben
Coalescing und Fallback-Takt wie die echten Seiten. Es misst zusätzlich die
Latenz vom gesendeten Punkt bis zu seinem Erscheinen in der Übersicht.
Gegen den Relay läuft es unverändert, nur mit dessen Basis-Adresse.
**Es braucht belegte Felder:** Ein Stand ohne passende Match-ID wird
verworfen, dann entstünde weder Schreibvorgang noch Nudge.

> ⚠️ **Nicht während eines echten Turniers.** Das Skript gibt sich als
> zählendes Tablet aus: Es **belegt Felder** (ein echtes Tablet bekäme
> danach „Feld belegt") und seine erfundenen Punktstände laufen den
> regulären Weg — bis in den öffentlichen Liveticker auf badhub.de und in
> die Spielzeiten-Statistik. Gedacht ist es für einen Probeaufbau. Der
> Schalter `--trocken` verbindet **kein** Tablet und misst nur die
> Anzeige-Seite; so ist es auch neben einem laufenden Turnier gefahrlos.

**4. Render-Messung auf dem Pi.** In der Browser-Konsole der Übersicht
`localStorage.ovRenderMessen = "1"` setzen; die Seite meldet dann alle zehn
Sekunden, wie oft und wie lange sie gezeichnet hat und wie viele Renders
länger als ein 60-Hz-Bild (16 ms) brauchten. Mit `"2"` zusätzlich jeden
einzelnen Render. Rein diagnostisch, über `localStorage` statt über die
Konfiguration — wie `tlRenderMessen` in der Turnierleitungs-Sicht.

## Endpunkte

Alle Routen gibt es doppelt — vom LAN-Server **und** vom Relay, damit der
Monitor in beiden Modi dieselbe Seite ist. Der Server setzt beim
Ausliefern den Basis-Pfad (`__BASE__`) ein; `monitor.html` baut daraus
absolute URLs, unabhängig von der Verschachtelungstiefe.

| Zweck                  | LAN                            | Cloud                          |
|------------------------|--------------------------------|--------------------------------|
| Anzeige (Gerät)        | `/monitor`                     | `/{ns}/monitor`                |
| Status (Gerät)         | `/monitor/state?device=`       | `/{ns}/monitor/state?device=`  |
| Anzeige (fest)         | `/court/{label}/display`       | `/{ns}/court/{label}/display`  |
| Status (fest)          | `/court/{label}/state`         | `/{ns}/court/{label}/state`    |
| **Court-Übersicht**    | `/info/overview`               | `/{ns}/info/overview`          |
| **Begegnung** (Punktspiel) | `/info/begegnung`          | `/{ns}/info/begegnung`         |
| Begegnungs-Daten       | `/info/begegnung/state`        | `/{ns}/info/begegnung/state`   |
| Begegnung n (Hallenspieltag) | `/info/begegnung/{n}`    | `/{ns}/info/begegnung/{n}`     |
| Zwei Begegnungen       | `/info/begegnungen/{n},{m}`    | `/{ns}/info/begegnungen/{n},{m}` |
| Alle Begegnungen       | `/info/spieltag`               | `/{ns}/info/spieltag`          |
| Spieltag-Daten         | `/info/spieltag/state`         | `/{ns}/info/spieltag/state`    |
| Übersichts-Daten       | `/health`                      | `/{ns}/health`                 |
| **In Vorbereitung**    | `/info/preparation`            | `/{ns}/info/preparation`       |
| Vorbereitungs-Daten    | `/info/preparation/state`      | `/{ns}/info/preparation/state` |
| **Werbung (Rotation)** | `/info/ad`                     | `/{ns}/info/ad`                |
| Flaggen                | `/flags/{code}.svg`            | `/{ns}/flags/{code}.svg`       |
| Flaggen (TL-Seite)     | `/flags/{code}.svg`            | `/flags/{code}.svg` (ns-los)   |
| Werbebild              | `/ads/{datei}`                 | `/{ns}/ads/{index}`            |
| Werbe-/Leisten-Zustand | `/info/ad/state`               | `/{ns}/info/ad/state`          |
| **Perf-Zähler** (S0)   | `/debug/perf`                  | — (bewusst nur LAN)            |
| **Turnierlogo**        | `/info/logo`                   | `/{ns}/info/logo`              |
| Vereinslogo            | `/info/club-logo?name=`        | `/{ns}/info/club-logo?name=` (302 auf badhub) |
| **Stream-Einblendung** | `/stream?courts=`              | `/{ns}/stream?courts=`         |
| **Stream-Werbung**     | `/stream/werbung`              | `/{ns}/stream/werbung`         |
| Werbe-Upload           | —                              | `POST /{ns}/monitor`           |
| Geräte-Steuerung       | —                              | `POST /{ns}/monitor/control`   |
| Geräteliste            | —                              | `GET /{ns}/monitor-devices`    |

Im Cloud-Modus pusht der bts-light-Host die Feld-Zuweisungen + Fernbefehle
alle ~3 s (nur bei Änderung) an `…/monitor/control` und holt von
`…/monitor-devices` die Geräteliste für die „Court-Monitore"-Seite.

**Zugriffsschutz:** Alle Relay-Namespace-Routen haben bewusst kein eigenes
Token – das Zugangsmerkmal ist die 128-Bit-UUID des Namespace
(`install_id`). Wer sie kennt, kann Werbung/Zuweisungen überschreiben oder
ein „Neu laden"/„Identifizieren" auslösen; mehr nicht (die Befehle sind
ein geschlossenes Enum). Das ist dasselbe Modell wie für die Tablet- und
Werbe-Routen und für eine zugangsfreie Plug-and-play-App akzeptiert.

## ETag/304 für den Status-Abruf (seit v0.9.254)

Alle drei Status-Endpunkte (`/monitor/state` am Relay und LAN sowie
`/court/{id}/state` im LAN) tragen jetzt einen **ETag** und beantworten
`If-None-Match` mit **304 ohne Body**. Der Client (`monitor.html`) schickt die
zuletzt gesehene Marke mit und hält den letzten Stand bei 304 — nur bei 200
wird der Zustand übernommen und die Marke aktualisiert. `ad.html` zieht
denselben Weg für seinen 1-s-Reassignment-Poll nach.

**Was in die Marke eingeht:** der Inhalt der Antwort, aber **nicht** die
je-nicht-inhaltlichen Felder — `serverNowMs` (je Aufruf neu) und `seq` (steigt
je Anstoß, auch ohne Inhaltsänderung). Beide bleiben im Body; nur die Marke
ignoriert sie. Dieselbe Begründung wie beim Übersichts-ETag (`uebersicht_marke`,
`relay/src/main.rs` :1808-1813). Muster: `DefaultHasher::new()` mit festem Seed
(wie `bild_marke`) → gleicher Inhalt, gleiche Marke, auch über Neustarts.

**Uhr:** Da 304 keinen Body trägt, speist `monitor.html` seinen Uhr-Offset aus
zwei Quellen — jedem vollen 200 (`serverNowMs`) und dem WS-Herzschlag
(`{"hb":<nowMs>}`). Ein Refetch-Cap (gesund → 10 min, ungesund → 60 s) erzwingt
regelmäßig einen vollen 200. Kanonische Fassung: `src/io/monitorClock.mjs`.

Das Lebenszeichen des Geräts (`monitor_seen`) wird **vor** dem 304-Check
aktualisiert — ein cachetreuer Monitor bleibt online.


Läuft kein Spiel, zeigt der Monitor Werbung:

- Werbebilder werden **direkt im Tool** hochgeladen (Setup → Abschnitt
  „Court-Monitor"). **Ein gemeinsamer Werbesatz** für alle Monitore.
- Sie liegen im App-Datenverzeichnis unter `court-ads/`; der LAN-Server
  liefert sie aus `/ads/` aus.
- **Cloud-Modus:** bts-light lädt die Bilder nach dem Verbinden per
  `POST /{ns}/monitor` zum Relay hoch (Base64-JSON) und prüft alle 30 s
  per Fingerabdruck auf Änderungen. Ad-Änderungen erreichen Cloud-Monitore
  daher binnen ~30 s. **Ops-Hinweis:** nginx muss für `/bts-relay/`
  `client_max_body_size` ≥ 25 MB setzen, sonst scheitert der Upload mit
  HTTP 413 (Standardwert 1 MB ist zu klein).
- Wechsel-Intervall einstellbar (Default 10 s).
- **Fallback** ohne konfigurierte Werbung: neutrale Seite mit Turniername
  und „Kein Spiel auf diesem Feld".
- **Abschaltbar:** Die Option „Werbung im Leerlauf anzeigen" steuert, ob
  ein freies Feld überhaupt Werbung zeigt. Aus → das Feld zeigt immer die
  neutrale Leerlauf-Seite, auch wenn Werbebilder hinterlegt sind.

## Spieldauer-Anzeige

Zählt ein Tablet das Feld, kennt der Monitor den Spielbeginn
(`court_state.startedAt`) und zeigt optional neben der Feldnummer die
laufende Spieldauer in Minuten (Stoppuhr-Symbol). Im Tool ein-/abschaltbar.
Ohne zählendes Tablet bleibt die Anzeige leer.

## Aufruf-Uhr „Zeit seit Aufruf" (Plan 4)

Grundlage ist `on_court_since_ms` (Zeitpunkt des 1. Feld-Aufrufs) + die
Server-Zeit (`serverNowMs`), damit die Anzeige nicht an der oft nicht
synchronen Pi-Uhr driftet. Gated durch die `call_timer`-Einstellung
(`enabled` + `secondCallMinutes`/`thirdCallMinutes`).

- **Einzelanzeige** (`monitor.html`, `renderCallTimer`): hochzählende Uhr
  `M:SS` + Ampel „1. Aufruf → 2. Aufruf → Letzter Aufruf" (neutral/gelb/rot),
  **bis gespielt wird** (seit v0.9.351): Sobald am Tablet die Aufstellung
  bestätigt ist (`court_state.startedAt`), das Spiel beendet ist oder ein
  Punkt im Satzstand steht, verschwindet die Uhr — wie am Tablet und in der
  Übersicht. Vorher lief sie das ganze Spiel über weiter und blinkte ab
  „Letzter Aufruf" rot, obwohl längst gespielt wurde (Schiri-Feedback
  08.11.2026). Auf einem Feld ohne zählendes Tablet erkennt der Monitor den
  Beginn erst am ersten Punkt, den BTP meldet.
- **Multifeld-Übersicht** (`overview.html`, v0.9.156): je Feld ein Chip
  „vor X min · 1./2./Letzter Aufruf" mit derselben Ampel — **nur in der
  Wartephase** (aufgerufen, aber noch nicht am Zählen; `hasStarted()` prüft
  Punkte/Aufschläger). Sobald das Spiel zählt, verschwindet der Chip, damit
  ein Board voller laufender Spiele nicht komplett rot wird. Datenquelle ist
  der `/health`-Poll (`courts` + `serverNowMs` + `callTimer`) — im **Cloud**
  (ab v0.9.193) derselbe Endpunkt `/{ns}/health`, den der Relay aus
  `courts`/`court_matches`/`court_scores`/`court_on_court_since` baut. Bewusst
  weggelassen im Cloud: Aufschlag-Highlight, Verletzungs-/TL-Badges (stehen im
  Relay nicht bereit); Feld × Spiel × Satzstand × Aufruf-Uhr sind vollständig.
  Der Satzstand kommt dabei seit v0.9.200 auch für LAN-Tablets an — über den
  Score-Spiegel des Hosts (siehe oben); davor blieb er im Cloud leer, sobald
  das Tablet nicht selbst über den Relay zählte.

## Entschiedenes Match (kein Geister-Satz)

Endet ein Best-of-3 in zwei Sätzen, schickt das Tablet die Sätze plus
einen leeren dritten 0:0-Eintrag — frühere Monitor-Versionen zeigten den
als „laufenden Satz" als ob ein dritter Satz käme. Sobald das Tablet im
gespiegelten `courtState` `finished: true` meldet, schaltet der Monitor
auf die **Endergebnis-Ansicht** um:

- Ein etwaiger 0:0-Geistersatz am Ende fällt weg.
- Alle wirklich gespielten Sätze werden als „fertig" gerendert; der
  große laufende-Satz-Box entfällt komplett. Die Done-Sätze werden in
  dieser Ansicht etwas größer gesetzt (`.scores.decided .set-done`),
  damit das Endergebnis aus der Distanz lesbar ist.
- Pro Satz wird das Gewinner-Team hell hervorgehoben (`.set-done.won`,
  Verlierer bleibt gedämpft).
- Die Sieger-Hälfte bekommt einen grünen Akzentbalken (`.half.winner`)
  und eine 🏆-Markierung.
- Der Aufschlag-Indikator (`serving`) ist in dieser Ansicht unterdrückt.

Sieger-Bestimmung in [monitor.html](../src-tauri/assets/monitor.html)
(`matchWinner`):

- Bei Aufgabe (`courtState.retired === true`) → `retiredWinner`
  (`'a'`/`'b'`).
- Sonst → Team mit den meisten Satzgewinnen (`a > b` zählt für Team 1).

Per-Satz-Hervorhebung wird bei einer Aufgabe absichtlich **nicht**
angewendet — der letzte Satz ist dort unvollständig, die Punkte-Mehrheit
ist daher kein zuverlässiger Satzgewinner. Der Match-Sieger (🏆 + grüne
Hälfte) bleibt korrekt.

Eingeführt in v0.9.15.

## Hallen-Farbmarke (Mehr-Hallen)

> Spec: [features/hallen-farben.md](features/hallen-farben.md)

Bei Mehr-Hallen-Turnieren tragen die Anzeigen eine kleine Farbmarke in
der Farbe ihrer Halle: `monitor.html` vor dem Feld-Label („● Halle 2 · 6"),
`overview.html` in der Kopfzeile neben dem Hallennamen (auch in der
Hallen-Rotation), `preparation.html` an den Hallen-Chips der Zeilen und —
bei `?halle=`-Filter — in der Kopfzeile. Die Farbe kommt vom Turnier-PC
(`hall_color`/`hallColor` in den bestehenden Zuständen, LAN wie Cloud);
Name/Label bleiben immer stehen. Alte Hosts/Relays liefern das Feld
nicht — die Seiten bleiben dann schlicht farblos. Jede Seite erzwingt die
strikte `#rrggbb`-Form, bevor der Wert in ein Style-Attribut gelangt.

## Spielernamen (Broadcast-Stil)

Namen werden zweizeilig dargestellt: Vorname(n) klein darüber, Nachname
groß darunter — wie in Sport-Übertragungen. Der letzte Namensteil gilt
als Nachname. So bleibt der Nachname auch bei langen Doppel-Namen aus der
Distanz gut lesbar, der Vorname geht nicht verloren, und das Bild ist für
alle Spieler:innen einheitlich. Ein einteiliger Name steht ohne Vornamen-
Zeile.

**Lange Nachnamen (seit v0.9.393):** Passt ein Nachname nicht neben den
Satzstand, setzt die Seite ihn kleiner — so weit, bis er passt, höchstens
bis zur halben Größe. Erst ein Name, der selbst dann nicht passt, wird mit
„…" abgeschnitten. Die beiden Partner eines Doppels bekommen dieselbe
Größe; die beiden Seiten dürfen sich unterscheiden. Vorher blieb von
einem langen Namen im dritten Satz mitunter nur „Tap…" übrig.

**Breitgezogenes Bild am HD-Ready-TV:** Sind Kreise oval und die Schrift
auffällig breit, gibt der Pi ein 4:3-Bild aus (z. B. 1024×768), das der
Fernseher auf 16:9 zieht. Die Namen haben dann rund ein Viertel weniger
Platz. Manche HD-Ready-Fernseher (1366×768) melden dem Pi 1024×768 als
Wunschmodus. Die Anpassung oben fängt das auf. Ein Pi, der mit dem
Einrichtungsskript ab v0.9.393 aufgesetzt wurde, stellt beim Start
zusätzlich selbst auf den größten 16:9-Modus um, den der TV anbietet
(Details: [pi-setup.md](pi-setup.md)).

## Setzplatz (seit v0.9.298)

Ist eine Seite in BTP gesetzt, steht ihr Setzplatz in eckigen Klammern
hinter dem letzten Spieler: `[1]`, `[3/4]`, `[5/8]` — auf dem Court-Monitor,
in der Feld-Übersicht, der Kombi-Anzeige (waagerecht und senkrecht), der
Vorbereitungs-Liste und der Siegerehrung. Ungesetzte Seiten tragen keine
Marke. Einen Schalter dafür gibt es bewusst nicht.
<!-- pruef: "seed" in src-tauri/assets/monitor.html -->

Die Marke wird nie gekürzt; bei langen Doppel-Namen weicht zuerst der Name
(„…"). Die Siegerehrung gibt es nur im LAN — in der Cloud entfällt dort auch
die Marke. Ändert die Turnierleitung eine Setzung in BTP, während das Spiel
schon auf dem Feld liegt, zeigt die Anzeige sie mit dem nächsten Abruf.

## Stile

Seit v0.9.327 wählt man das Aussehen **je Monitor**: Im Court-Monitor-Panel
erscheint neben der Feldzuweisung ein Auswahlfeld **Stil**. Es gibt es nur
bei Feld-Zielen, nicht bei Tafel, Übersicht, Werbung oder Kombi.
<!-- pruef: "Stil" in src/pages/CourtMonitorPanel.tsx -->

| Stil | Aussehen |
|---|---|
| **Standard** | wie bisher: Team 1 oben, Team 2 unten, Vorname klein über dem Nachnamen |
| **International** | dunkle Teamzeilen, je Satz eine gleich breite Spalte, Nachname in Großbuchstaben |
| **Riesen-Stand** | Stand des laufenden Satzes bildschirmfüllend, darüber klein Nachnamen und Satzstand; nach Spielende groß die gewonnenen Sätze |
| **Nur Spieler** | Namen (mit Flagge/Logo und Zeile darunter laut Setup), Federball am Aufschläger und Annehmer-Ring, kein Stand |
| **Hell** | Aufbau wie Standard, heller Grund und dunkle Schrift — für helle Hallen und Beamer |
| **Nur Stand** | Satzstände und laufender Stand groß, keine Namen; die Stand-Karte des aufschlagenden Teams leuchtet |

<!-- pruef: "Riesen-Stand" in src/pages/CourtMonitorPanel.tsx -->
<!-- pruef: "Nur Spieler" in src/pages/CourtMonitorPanel.tsx -->
<!-- pruef: "International" in src/pages/CourtMonitorPanel.tsx -->
<!-- pruef: "Nur Stand" in src/pages/CourtMonitorPanel.tsx -->

**Zwei Monitore an einem Feld:** Den linken Monitor auf **Nur Spieler**,
den rechten auf **Nur Stand** stellen. Beide teilen den Bildschirm gleich
auf, deshalb steht Team 1 auf beiden Monitoren oben auf derselben Höhe.
Links sieht man, wer aufschlägt (Federball) und wer annimmt (○), rechts den Stand.

**Aufschlag und Annahme:** Vor dem Namen des aufschlagenden Spielers steht
ein Federball, vor dem des annehmenden ein Ring ○ — im Doppel jeweils beim
richtigen Partner. Den Annehmer schicken Tablets ab v0.9.327 mit; bei einer
noch nicht neu geladenen Tablet-Seite rechnet der Monitor ihn selbst aus der
mitgeschickten Aufstellung aus.

- Der TV wechselt **ohne Neuladen**, spätestens mit dem nächsten Abruf (im
  LAN sofort, in der Cloud nach höchstens vier Sekunden).
- Stellt man ein Gerät auf ein **anderes Feld**, bleibt der Stil. Stellt man
  es auf Tafel, Übersicht, Werbung oder Kombi, ist er weg — zurück auf einem
  Feld gilt wieder „Standard".
- **Feste Adresse** (`/court/<id>/display`, ohne Zuweisung): Der Stil kommt
  aus der Adresse, z. B. `/court/3/display?stil=riesen`. Erlaubt sind
  `standard`, `international`, `riesen`, `spieler`, `hell`, `stand`; alles andere zeigt
  „Standard". Bei einem zugewiesenen Gerät zählt nur das Panel, ein `?stil=`
  in der Adresse wird dort ignoriert.
  <!-- pruef: "riesen" in src/io/monitorStil.mjs -->
- Leerlauf-Werbung, Pausen-Banner, Aufruf-Uhr und „Identifizieren" verhalten
  sich in allen Stilen gleich.
- Das frühere Auswahlfeld „Layout" im Setup ist entfallen; es hatte nur eine
  Möglichkeit. Hintergrund: [ADR 0068](adr/0068-monitor-stil-als-attribut-am-feld-ziel.md).

## Stream-Einblendung (OBS)

Seit v0.9.328 gibt es eine Score-Leiste **ohne Hintergrund** für Livestreams.
Man bindet sie in OBS als **Browserquelle** ein; Größe und Lage legt man in
OBS fest, die Seite selbst hat keine Einstellungen.

**Adresse zusammenbauen:** Im Court-Monitor-Panel (**Monitore**) steht der
Abschnitt **Stream-Einblendung (OBS)**. Dort tippt man bis zu drei Felder an —
die Reihenfolge des Antippens ist die Reihenfolge in der Leiste —, wählt bei
Bedarf Flagge, Verein oder Turnierlogo ab und kopiert die fertige Adresse fürs
Hallennetz bzw. die Cloud.
<!-- pruef: "Stream-Einblendung (OBS)" in src/pages/CourtMonitorPanel.tsx -->

- Adresse im Hallennetz: `http://<Turnier-PC>:8088/stream?courts=3`
  <!-- pruef: "/stream" in src-tauri/src/tablet/server.rs -->
- über die Cloud: `https://badhub.de/bts-relay/<Kennung>/stream?courts=3`
  <!-- pruef: "/{ns}/stream" in relay/src/main.rs -->
- `courts=3` zeigt ein Feld, `courts=1,2,3` bis zu **drei** Felder
  untereinander. Mehr Felder, doppelte Angaben und Unsinn werden ignoriert.
  <!-- pruef: /MAX_FELDER = 3/ in src/io/streamAnsicht.mjs -->
- Je Feld: Feldnummer (mit Turnierlogo), Namen, Flagge und Verein laut den
  eigenen Stream-Häkchen im Setup, die Sätze und der laufende Satz.
  Beim aufschlagenden Team leuchtet die laufende Zahl amber, davor steht ein
  Punkt. Logos stehen auf weißem Grund, damit sie über jedem Video lesbar
  bleiben. Ein Feld ohne Spiel bekommt keine Zeile.
- **Eigene Einstellungen:** Im Setup unter *Court-Monitor → Anzeige* stehen
  **Stream-Einblendung: Flagge zeigen** (*voreingestellt an*) und
  **Stream-Einblendung: Verein zeigen** (*voreingestellt aus*). Sie gelten nur
  für den Stream und sind unabhängig von den Plätzen am Feld-Monitor — der
  Stream darf also Flaggen zeigen, auch wenn der Monitor Vereinslogos zeigt.
  Was hier aus ist, verlässt den Turnier-PC bzw. das Relay Richtung Stream gar
  nicht erst.
  <!-- pruef: "Stream-Einblendung: Flagge zeigen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: /stream_nations: true/ in src-tauri/src/config.rs -->
  <!-- pruef: /stream_clubs: false/ in src-tauri/src/config.rs -->
- `&nation=0`, `&verein=0`, `&logo=0` blenden Flagge, Verein bzw.
  Turnierlogo aus. **Einschalten** kann die Adresse nichts — was im Setup aus
  ist, kommt gar nicht erst an.
- Nie im Bild: Werbung, Pausen-Banner, „Identifizieren", Fehlermeldungen.
  Bricht die Verbindung ab, bleibt der letzte Stand stehen; nach **60
  Sekunden** ohne Daten wird die Leiste unsichtbar und erscheint von selbst
  wieder, sobald Daten kommen.
  <!-- pruef: /DATEN_FRIST_MS = 60000/ in src/io/streamAnsicht.mjs -->

> **Adresse nur ans eigene Stream-Team.** Die Cloud-Adresse enthält die
> Kennung des Turniers. Wer sie hat, sieht alle Anzeigen des Turniers und kann
> Monitore neu laden oder „Identifizieren" auslösen. Hintergrund:
> [ADR 0069](adr/0069-stream-einblendung-eigene-seite.md).

Über einen Slave-PC einer fernen Halle gibt es die Einblendung nicht — dort
nimmt man die Cloud-Adresse.

## Stream-Werbung (OBS)

Seit v0.9.396 gibt es eine zweite Ebene für den Livestream: die **Sponsoren**
ohne Hintergrund. Man bindet sie in OBS als eigene **Browserquelle** ein, z. B.
als schmalen Streifen am unteren Rand (Quelle 1920 × 120). Die Seite füllt die
Quelle; Größe und Lage legt man in OBS fest.

**Welche Bilder:** Nur Werbebilder mit dem Häkchen **Stream** (Setup →
*Court-Monitor → Werbebilder*, neben „Leiste") erscheinen im Stream. Ohne
Häkchen bleibt die Ebene leer — ein Hallen-Sponsor kommt also nicht von
allein in die Übertragung. Der Schalter „Werbung im Leerlauf anzeigen" wirkt
hier nicht. Die Reihenfolge ist die der Werbebilder im Setup.
<!-- pruef: "In der Stream-Werbung (OBS) zeigen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->

**Adresse zusammenbauen:** Im Court-Monitor-Panel (**Monitore**) steht unter
der Stream-Einblendung der Abschnitt **Stream-Werbung (OBS)**. Dort wählt man
die Darstellung, den Hintergrund und beim Laufband das Tempo und kopiert die
Adresse fürs Hallennetz bzw. die Cloud.
<!-- pruef: "Stream-Werbung (OBS)" in src/pages/CourtMonitorPanel.tsx -->

- Adresse im Hallennetz: `http://<Turnier-PC>:8088/stream/werbung`
  <!-- pruef: "/stream/werbung" in src-tauri/src/tablet/server.rs -->
- über die Cloud: `https://badhub.de/bts-relay/<Kennung>/stream/werbung`
  <!-- pruef: "/{ns}/stream/werbung" in relay/src/main.rs -->
- **Darstellung** (`modus=`):
  - **Rotierend** (`rotation`, Vorgabe): ein Bild, weiche Überblendung im
    Wechsel-Intervall der Monitore. Bei nur einem Bild steht es fest.
  - **Nebeneinander** (`reihe`): alle Bilder gleichzeitig in einer Reihe.
    Passt die Reihe nicht in die Breite, werden alle gemeinsam kleiner;
    abgeschnitten wird nichts.
  - **Laufband** (`band`): die Bilder laufen endlos von rechts nach links,
    auch mit nur einem Bild ohne Lücke.
  <!-- pruef: /MODI = \["rotation", "reihe", "band"\]/ in src/io/streamWerbung.mjs -->
- **Tempo** des Laufbands (`tempo=`): langsam, mittel (Vorgabe) oder schnell
  — 40, 80 bzw. 140 Bildpunkte je Sekunde.
  <!-- pruef: /langsam: 40, mittel: 80, schnell: 140/ in src/io/streamWerbung.mjs -->
- **Hintergrund** (`hintergrund=`): transparent (Vorgabe) oder **Kachel in
  Bildfarbe** — jedes Bild steht dann auf der im Setup gewählten
  Hintergrundfarbe, ohne gesetzte Farbe auf Schwarz. Hilft bei Logos, die vor
  dem Kamerabild schlecht lesbar sind.
- Nie im Bild: Text, Fehlermeldungen. Bricht die Verbindung ab oder startet
  das Relay neu, **bleiben die zuletzt gezeigten Sponsoren stehen**. Die
  Seite fragt alle 20 Sekunden nach.
- Ein neues Häkchen erscheint im Hallennetz nach spätestens 20 Sekunden,
  über die Cloud nach rund einer Minute.
- Über die Cloud kommen höchstens 24 Werbebilder mit zusammen 12 MB an — ein
  angehaktes Bild jenseits davon fehlt nur in der Cloud-Fassung.

Wie bei der Score-Leiste gilt: Die Cloud-Adresse enthält die Kennung des
Turniers, also nur ans eigene Stream-Team geben. Über einen Slave-PC einer
fernen Halle gibt es die Seite nicht — dort die Cloud-Adresse nehmen.
Hintergrund: [ADR 0092](adr/0092-stream-werbung-markierung-und-abriss.md).

## Nation und Verein

Im Setup unter *Court-Monitor → Anzeige* wählt man zwei Plätze am
Spielernamen:

- **Vor dem Namen:** *Nation (Flagge)*, *Vereinslogo* oder *ohne* —
  *voreingestellt Nation (Flagge)*, so wie die Monitore die Flagge schon
  immer gezeigt haben.
  <!-- pruef: "Vor dem Namen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: "Vereinslogo" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: /name_davor: NamenDavor::Flagge/ in src-tauri/src/config.rs -->
- **Unter dem Namen:** *Vereinsname*, *Nation (Text)* (das Kürzel, z. B.
  „GER") oder *ohne* — *voreingestellt ohne*.
  <!-- pruef: "Unter dem Namen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: "Nation (Text)" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: /name_darunter: NamenDarunter::Ohne/ in src-tauri/src/config.rs -->

Die **Anordnung** gilt am Feld-Monitor. Zugleich entscheiden die Plätze,
welche Angaben überhaupt hinausgehen: Nutzt kein Platz die Nation (bzw. den
Verein), verlässt sie den Turnier-PC bzw. das Relay gar nicht erst — auch
nicht Richtung Tafel, Übersicht und Kombi; eine Anzeige kann sie also auch
nicht über ihre Adresse sichtbar machen. Umgekehrt gilt: Nutzt ein Platz die
Nation (auch nur als Text darunter), zeigen Übersicht und Kombi die Flagge;
nutzt einer den Verein, bekommen sie auch den Verein. Ein Vereinslogo erscheint, wenn
badhub eines kennt; sonst bleibt der Platz leer, damit die Namen fluchten.

**Ausgenommen** ist die Siegerehrung (`/info/winners`): Sie zeigt den
Verein der Platzierten wie bisher unabhängig von den Plätzen; Nationen trägt
sie nicht. Die Vorbereitungsliste zeigt weder Nation noch Verein. Die Plätze
sind getrennt von „Vereine anzeigen" für
Tablets und TL-Web. Hintergrund: [ADR 0070](adr/0070-nation-verein-auf-anzeigen-serverseitig.md).

## Pausen-Timer (Retro-Klappanzeige)

Läuft eine Pause (`court_state.pause`), zeigt der Monitor einen
**Countdown im Split-Flap-Stil** (Klappanzeige wie eine alte
Flughafentafel). Greift bei den BWF-Satzpausen (Countdown) und bei
Behandlungspausen (ohne Countdown). Im Tool ein-/abschaltbar.

Seit v0.9.158 ist die Pausenuhr ein **kompakter, halbtransparenter Banner
am oberen Rand** (`#timer-overlay`, Plan 5) statt eines Vollbild-Overlays —
Satzstand und Namen der darunterliegenden Match-View bleiben lesbar. Das
Verhalten (`renderTimer`) ist unverändert; nur Layout/Optik.

## Timer des Turniers (badhub-Turniere, seit v0.9.474)

Läuft bei einem badhub-Turnier der Timer für alle Felder („Spiel nach Zeit“, gestartet in badhub
unter „Spiele → Timer“), zeigen die Anzeigen die Restzeit — auf jeder Anzeige gleich gestaltet:

| Anzeige | Wo |
|---|---|
| Feldmonitor | im Spielkopf neben der Feldnummer; ohne Spiel groß unten im Bild |
| Zähltafel | klein unten in der Mitte |
| Court-Übersicht | rechts in der Kopfleiste |
| Kombi-Anzeige | oben in der Mitte |

Die letzte Minute ist gelb, ein angehaltener Timer trägt **Angehalten**, nach Ablauf blinkt
**Abpfiff** rot. Seit v0.9.479 auch auf Zähltafel, Übersicht und Kombi und über die Cloud (dafür
muss der Relay neu ausgerollt sein). Bei BTP-Turnieren erscheint nichts.
<!-- pruef: "Angehalten" in src/io/turnierTimer.mjs -->
<!-- pruef: "Abpfiff" in src-tauri/assets/overview.html -->

**Signalton (seit v0.9.479):** Auf Wunsch spielt ein Monitor zwei kurze Töne, wenn noch eine
Minute bleibt, und drei lange beim Abpfiff. Standardmäßig ist der Ton **aus**. Eingeschaltet wird
er je Gerät, indem man einmal `?timerton=1` an die Monitor-Adresse hängt, zum Beispiel
`http://bts-light.local:8088/monitor?timerton=1`; das Gerät merkt es sich, auch wenn es später
auf eine andere Anzeige umgeleitet wird. `?timerton=0` schaltet ihn wieder ab. Der Browser spielt
Ton nur mit der Autoplay-Freigabe der Pi-Einrichtung oder nach einem Tastendruck/Klick am Gerät.
<!-- pruef: "timerton" in src/io/turnierTimer.mjs -->

## Leerlauf-Anzeige (kein Spiel auf dem Feld)

Steht kein Spiel auf einem zugewiesenen Feld, zeigt der Monitor
(`#ad-fallback`) den **Turniernamen**, die **Feldnummer sehr groß** und seit
v0.9.158 darunter prominent **badhub.de** (Plan 10) — Orientierung in der
Halle plus dezente Werbung. Gilt für LAN- und Cloud-TVs (gleiche
`monitor.html`).

## Konfiguration

Setup-Wizard, Abschnitt **„Court-Monitor"** ([`CourtMonitorConfig`](../src-tauri/src/config.rs)):

- **Aktivieren** — blendet die Monitor-Adressen in der Oberfläche ein.
- **Werbung im Leerlauf anzeigen** — steuert, ob ein freies Feld Werbung
  zeigt oder die neutrale Leerlauf-Seite.
- **Werbebilder** — hinzufügen/entfernen (JPG, PNG, WEBP, GIF; ≤ 8 MB je
  Bild).
- **Wechsel-Intervall** — 3–30 s.
- **Layout** — Anzeige-Layout des Monitors (aktuell „A — Geteilt").
- **Anzeige-Optionen** — Disziplin / Runde / Spielnummer / Spieldauer /
  Pausen-Timer je einzeln ein-/ausblenden. Eine Live-Vorschau im Setup
  zeigt die Wirkung jeder Option sofort.

Die Einrichtungs-Adresse und die Feld-Zuweisung der Geräte stehen auf der
Seite **„Court-Monitore"** (Dashboard → Court-Monitore).

## Begegnung (`/info/begegnung`, seit v0.9.475)

Die Anzeige für **Punktspiele**: die ganze Begegnung auf einem Bildschirm. Im Kopf stehen die Vereinslogos von Heim
und Gast, die Mannschaftsnamen, die Staffel und groß der **Gesamtstand in Spielen**; darunter klein Sätze und Punkte.
Darunter folgen alle Spiele der Begegnung in Spielreihenfolge, Einzel und Doppel. Die Zeilen teilen sich die
Bildschirmhöhe, bis zu zwölf Spiele passen ohne Blättern; ein dreizehntes und weitere zeigt die Seite nicht. Spec:
[features/punktspiel-monitoransicht.md](features/punktspiel-monitoransicht.md).

**Einrichten:** Dashboard → Court-Monitore → beim Gerät in der Ziel-Auswahl **Begegnung (Punktspiel)**.
<!-- pruef: "Begegnung (Punktspiel)" in src/pages/CourtMonitorPanel.tsx -->
Die Auswahl gibt es nur, wenn als Turnierquelle ein Punktspiel eingestellt ist. Ein TV ohne Geräte-Zuweisung öffnet
die Adresse direkt; sie steht im selben Reiter unter „Begegnung (Punktspiel)“:

| | Adresse |
|---|---|
| Hallennetz | `http://bts-light.local:8088/info/begegnung` |
| Internet (Cloud) | `https://badhub.de/bts-relay/<Kennung>/info/begegnung` |

<!-- pruef: "/info/begegnung" in src-tauri/src/tablet/server.rs -->
<!-- pruef: "/{ns}/info/begegnung" in relay/src/main.rs -->

**Was eine Zeile zeigt:**

| Zustand | Anzeige |
|---|---|
| offen | Die Namen, keine Sätze. Ein nicht besetzter Platz heißt „noch nicht aufgestellt“ |
| läuft | Gelber Rahmen, rechts „Feld 2“, die Sätze mit dem Stand vom Tablet |
| Ergebnis wird übermittelt | Das Spiel ist am Tablet zu Ende, badhub hat das Ergebnis noch nicht bestätigt. Es zählt noch nicht zum Gesamtstand |
| beendet | Die Sätze, der Sieger hell, der Verlierer grau. Bei besonderem Ausgang steht rechts „kampflos“, „Aufgabe“ oder „Disqualifikation“ |

<!-- pruef: "noch nicht aufgestellt" in src-tauri/assets/begegnung.html -->
<!-- pruef: "Ergebnis wird übermittelt" in src-tauri/assets/begegnung.html -->

**Gesamtstand:** Ein Spiel zählt für den Sieger, sobald badhub es als beendet führt, egal ob normal, kampflos, nach
Aufgabe oder Disqualifikation. Das ist dieselbe Regel wie auf der Begegnungsseite in badhub. Sätze und Punkte der
Nebenzeile kommen aus genau diesen Spielen. Sind alle Spiele beendet, steht „Endstand“ neben dem Stand.

**Vereinslogo:** badhub nennt im Punktspiel die Vereine beider Mannschaften; der Turnier-PC holt das Logo und reicht
es an den TV weiter (im Hallennetz braucht der TV dafür kein Internet). Hat ein Verein kein Logo hinterlegt, steht an
derselben Stelle eine gleich große Kachel mit den Initialen. Der Turnier-PC holt per Vereins-ID nur die Logos der
beiden Mannschaften der laufenden Begegnung.

**Kein Punktspiel:** Steht ein Monitor noch vom letzten Spieltag auf dieser Ansicht und der PC fährt jetzt ein
Turnier, zeigt der Bildschirm „Diese Ansicht gibt es nur bei Punktspielen.“ Die Zuweisung bleibt bestehen.
<!-- pruef: "Diese Ansicht gibt es nur bei Punktspielen." in src-tauri/assets/begegnung.html -->

**Technik:** Die Seite fragt den Stand im Sekundentakt (`/info/begegnung/state`) und bekommt bei unverändertem Stand
nur eine kurze Bestätigung (304). Gebaut wird die Antwort im Hallennetz und in der Cloud von derselben Funktion
(`relay_proto::begegnung_anzeige`); Einzelheiten zur Cloud in [cloud-relay.md](cloud-relay.md). Nur Querformat.

## Hallenspieltag: Begegnung n, zwei nebeneinander, alle kompakt (seit v0.9.476)

Zählt ein bts-light mehrere Punktspiele einer Halle (Hallenspieltag, Spec
[features/hallenspieltag.md](features/hallenspieltag.md), ADR 0110), gibt es in der Ziel-Auswahl die Gruppe
**Hallenspieltag**:
<!-- pruef: "Hallenspieltag" in src/pages/CourtMonitorPanel.tsx -->

| Ziel | Adresse | Zeigt |
|---|---|---|
| Begegnung n – Name | `/info/begegnung/<n>` | die Begegnungs-Ansicht oben für Begegnung n |
| Begegnungen n + m nebeneinander | `/info/begegnungen/<n>,<m>` | zwei Spalten mit Kopf (Logos, Gesamtstand) und allen Spielen; Namen verkürzt („V. Nachname“) |
| Alle Begegnungen kompakt | `/info/spieltag` | je Begegnung eine Reihe mit Gesamtstand und den Spielen, die gerade auf einem Feld stehen |

<!-- pruef: "/info/begegnungen/{paar}" in src-tauri/src/tablet/server.rs -->
<!-- pruef: "/{ns}/info/spieltag" in relay/src/main.rs -->
<!-- pruef: "Alle Begegnungen kompakt" in src/pages/CourtMonitorPanel.tsx -->

Die Gruppe erscheint erst ab zwei Begegnungen; mit einer gibt es nur „Begegnung (Punktspiel)“. Die festen Adressen
stehen im selben Reiter unter „Begegnung (Punktspiel)“. Jede Begegnung ist dabei ein Spielort wie eine Halle: Der
Feldmonitor nennt „Begegnung · Feld 3“, die Übersicht gruppiert nach Begegnung. Die beiden neuen Seiten fragen
`/info/spieltag/state` im Sekundentakt mit Marke.

## Spielfolge (`/info/spielfolge`, seit v0.9.341)

Eine Hallen-Anzeige für die Frage „Wann bin ich dran?": oben bzw. links alle
**laufenden Spiele** mit Satzstand, darunter bzw. rechts die **nächsten Spiele
der Warteliste** — in derselben Reihenfolge, die die Turnierleitung im TL-Web
sieht, einschließlich Handsortierung. Spiele mit noch offener Paarung stehen
an ihrer Position mit „A oder B", „aus Spiel 42" oder „noch offen".
Spec: [features/spielfolge-anzeige.md](features/spielfolge-anzeige.md).

**Einrichten:** Dashboard → Court-Monitore → beim Gerät in der Ziel-Auswahl
die Gruppe **Spielfolge (nur LAN)**. Daneben erscheinen zwei Felder:

<!-- pruef: "Spielfolge (nur LAN)" in src/pages/CourtMonitorPanel.tsx -->

- **Anordnung:** „Laufende oben, Warteliste darunter" (Standard), „Zwei
  Spalten" oder „Eine durchgehende Liste".
- **Kommende Spiele:** 1–60, Standard **19**.
<!-- pruef: "const SPIELFOLGE_ANZAHL_STANDARD = 19;" in src/pages/CourtMonitorPanel.tsx -->

Je Zeile der Warteliste: Platznummer, Disziplin + Runde, beide Seiten, die
voraussichtliche Startzeit („ca. 14:35", unsicher „~", nur bei eingeschalteter
Prognose und nicht bei schon gerufenen Spielen) und die Marken „In
Vorbereitung", Wunschfeld („→ Feld 3") und Halle.

**Laufband:** Passt eine Liste nicht auf den Bildschirm, läuft sie langsam
nach oben durch und beginnt nahtlos von vorn. Neue Daten (alle 3 s) setzen das
Band nicht zurück. Passt alles, steht die Anzeige still.

**Nur LAN.** Ein Gerät, das über die Cloud verbunden ist, zeigt mit diesem
Ziel die Kopplungsseite; die Zuweisung reist gar nicht erst zum Relay. Auch
die Slave-Brücke einer fernen Halle liefert die Seite nicht.

**Ohne Panel** lässt sich die Seite direkt öffnen:
`http://bts-light.local:8088/info/spielfolge?anordnung=spalten&anzahl=25&halle=Halle%202`
(alle Parameter optional; `?rotate=` wie überall).
<!-- pruef: "get(info_spielfolge_page)" in src-tauri/src/tablet/server.rs -->

**Bekannte Lücke:** Die Seite kennt den Ansage-Modus (`?ansage=`) nicht. Ein
Pi, der in der Halle ansagt, verstummt, solange er die Spielfolge zeigt.

## Kombi-Anzeige (`combo.html`)

Mehrere Felder auf einem TV (bis zu 3), als Bänder über- oder nebeneinander —
**je Gerät wählbar** (siehe unten). Datenquelle ist `/combo/state` —
derselbe `overview()`-Stand wie die Einzelanzeige.

**Auch über die Cloud und in der fernen Halle** (seit 02.01.2027, allein im
Relay): Der Relay liefert dieselbe Seite unter `/{ns}/info/combo` und den Stand
unter `/{ns}/info/combo/state`. Der Pfad liegt bewusst unter `/info/`, weil die
Slave-Brücke nur `/info/*` durchreicht — so braucht weder der Turnier-PC noch
der Slave-PC ein Update. Die Seite leitet ihren Basis-Pfad aus der eigenen
Adresse ab. **Grenze:** Die Ausrichtung je Gerät (unten) kennt nur der
Turnier-PC; über die Cloud stehen die Felder übereinander. Übergangslösung für
einzelne Geräte: Geräte-ID (eine je Zeile) in
`/opt/bts-relay/kombi-nebeneinander.txt` auf dem Server eintragen — wirkt beim
nächsten Abruf, ohne Neustart.

### Ausrichtung je Gerät (seit v0.9.270)

Bis v0.9.269 galt **ein** globaler Schalter für alle Kombi-Anzeigen. Das passte
nicht zur Halle: Ein TV über dem Mittelgang zwischen zwei Feldern will sie
nebeneinander, ein TV an der Stirnseite über drei Feldern übereinander.

Die Ausrichtung wird deshalb dort gewählt, wo ohnehin die Felder gewählt werden
— **Dashboard → Court-Monitore**, beim Gerät „Kombi-Anzeige → Felder wählen…":

- **Felder übereinander** — ein breites Band je Feld. Für einen TV über oder
  neben den Feldern.
- **Felder nebeneinander** — ein hohes Band je Feld (Team 1 oben, Spielstand
  als Satz-Paare mittig, Team 2 unten). Für einen TV zwischen den Feldern.

Ein neu eingerichtetes Kombi-Gerät wird mit der **zuletzt gewählten**
Ausrichtung vorbelegt — in einer Halle mit gleich montierten TVs stellt man also
nur beim ersten um. Drei Felder nebeneinander sind erlaubt; ob das aus der
letzten Reihe noch lesbar ist, entscheidet die Halle.

Der TV übernimmt die Änderung **binnen etwa einer Sekunde und ohne die Seite neu
zu laden** — der Satzstand bleibt durchgehend sichtbar, auch mitten im Spiel.
Die Ausrichtung reist dafür im laufenden `/combo/state`-Poll mit.

Gespeichert wird sie je Gerät in `monitor-combo-dir.json` neben der
Zuweisungsdatei ([ADR 0049](adr/0049-kombi-ausrichtung-eigene-geraete-datei.md));
sie bleibt deshalb erhalten, wenn ein Gerät zwischenzeitlich ein Einzelfeld
zugewiesen bekommt.

**Beim Update von einer älteren Version** wird der alte globale Schalter
einmalig auf alle vorhandenen Kombi-Geräte übernommen — am Bild ändert sich
nichts. Wird später eine ältere Version installiert, kennt sie die Datei nicht
und alle Kombi-TVs folgen wieder dem globalen Schalter; die Feld-Zuweisungen
bleiben dabei erhalten.

**Grenze:** `?dir=v` in einer **von Hand gebauten** Kiosk-Adresse wirkt weiterhin
— aber nur als Startwert. Eine solche Seite ohne `?device=` ist dem Turnier-PC
unbekannt und folgt Änderungen im Dialog nicht. Für gekoppelte Geräte (der
Normalfall über den Kopplungs-Code) gilt immer die Wahl aus dem Dialog.

- **Satz-Sieger deutlich hinterlegt** (seit v0.9.105): Der gewonnene Satz
  steht nicht nur weiß/grau, sondern als **grüner Block** (`.set.won` /
  `body.vertical .vset.won`) — aus der Ferne sofort als Sieger erkennbar
  (Feld-Wunsch 2026-06-15). Laufender Satz bleibt gelb (`.current`).
- **Pausen-Countdown am betroffenen Feld** (seit v0.9.105): Läuft an einem
  Feld eine Pause (`court_state.pause`), zeigt das Band dieses Felds die
  Restzeit (`Pause`/`Satzpause` + `m:ss`, `Behandlung` ohne Countdown) —
  „an der Seite, wo die Pause ist". `combo.html` rechnet den Countdown
  relativ zur Server-Zeit (`serverNowMs` im `/combo/state`-Payload), weil
  die Pi keine synchrone Uhr haben muss; das Tablet setzt `endsAt` in
  Server-Zeit. Das Feld `CourtOverview.pause` wird in `overview()` 1:1 aus
  dem Tablet-`court_state` übernommen (wie `serving`).

## Ansage-Modus: der TV spricht mit (seit v0.9.313)

Hängt an der Monitor-Adresse `?ansage=<Halle>`, spricht die Seite die
Ansagen dieser Halle mit — dieselben, die auch die
[Ansage-Seite im Browser](announcements.md#ansage-seite-im-browser-seit-v09311)
spricht (Aufrufe, Nachrufe, Freitexte), mit Gong und Stimme über den
Lautsprecher des TVs. Die **Anzeige ändert sich dabei nicht**. Das gilt für
die Einzelfeld-Anzeige (`/monitor`, `/court/<id>/display`), die
Feld-Übersicht (`/info/overview`) und die Kombi-Anzeige (`/combo`).
Spec: [features/ansage-im-browser.md](features/ansage-im-browser.md), Etappe E1b.
<!-- pruef: "ansageMonitorStarten(ANSAGE_BASIS, window, document);" in src-tauri/assets/combo.html -->
<!-- pruef: "ansageMonitorStarten(ANSAGE_BASIS, window, document);" in src-tauri/assets/overview.html -->
<!-- pruef: "ansageMonitorStarten(ANSAGE_BASIS, window, document);" in src-tauri/assets/monitor.html -->

**Voraussetzungen:**

- Am Turnier-PC ist **Audio für Ansage-Seiten erzeugen** eingeschaltet
  (Seite **Ansagen**).
- Der TV hängt **im Hallennetz** am Turnier-PC. Über die Cloud-Adresse
  (`…/bts-relay/…`) bleibt der Modus vorerst stumm und zeigt einen Hinweis —
  die Cloud folgt mit Etappe E4.
- Der Browser darf **ohne Tippen** Ton abspielen. Am TV drückt niemand
  „Ton freischalten"; der Pi startet Chromium deshalb mit
  `--autoplay-policy=no-user-gesture-required` (siehe
  [pi-setup.md](pi-setup.md), „Ton für Ansagen am TV").
<!-- pruef: "--autoplay-policy=no-user-gesture-required" in pi/paket/bin/bts-monitor.sh -->

**Adresse eintragen:** In `bts-monitor-url.txt` auf der Karte des Pi, z. B.

```text
http://bts-light.local:8088/monitor?ansage=Halle%20A
```

Leerzeichen im Hallennamen als `%20` schreiben — das Startskript entfernt
Leerzeichen aus der Datei. Groß-/Kleinschreibung zählt nicht. Bei einem
Turnier mit **einer** Halle reicht `?ansage=` ohne Namen. Der Parameter
wandert bei jeder Umstellung im Tool mit (Feld → Kombi → Übersicht → Werbung
→ zurück); ein Pi bleibt also Sprecher, egal was er gerade zeigt. Sprechen
tun aber nur Einzelfeld, Übersicht und Kombi — zeigt der TV gerade Werbung,
Vorbereitung, Sieger oder die Zähltafel, schweigt er so lange.

**Kleiner Hinweis unten links** — nur, wenn etwas fehlt; läuft alles, sieht
der TV aus wie immer:

| Hinweis | Ursache |
|---|---|
| „Ton gesperrt — der Browser braucht die Autoplay-Freigabe" | Pi ohne das Startflag (alte Einrichtung) — Pi aktualisieren |
| „Die Halle „…" gibt es in diesem Turnier nicht" | Schreibfehler im Hallennamen |
| „Dieses Gerät kann nicht sprechen" | Kein Azure am PC und keine Stimme im Browser (am Pi der Normalfall ohne Azure) |
| „nur im Hallennetz (LAN)" | Cloud-Adresse — folgt mit E4 |
| Grund vom Turnier-PC | z. B. Schalter „Audio für Ansage-Seiten erzeugen" aus |
<!-- pruef: "Ton gesperrt — der Browser braucht die Autoplay-Freigabe" in src/io/ansageKern.mjs -->
<!-- pruef: "kann nicht sprechen (kein Audio vom Turnier-PC" in src/io/ansageKern.mjs -->

Solange ein Hinweis steht, meldet sich der TV **nicht** als Ansage-Gerät —
die Turnierleitung sieht die Halle weiter als „ohne Ansage-Gerät" und weiß,
dass ihr Aufruf dort nicht ankommt. Eine Maus- oder Tastatureingabe am Pi
gibt den Ton notfalls auch ohne Flag frei.

**Ein Pi braucht für Sprache Azure.** Chromium auf dem Pi bringt keine
deutsche Stimme mit; ohne Azure am Turnier-PC erklingt dort nichts (bis die
Windows-Stimme mit Etappe E3 kommt).

**Technik:** Ein eigener `<script>`-Block am Ende der drei Seiten, der ohne
`?ansage` sofort endet. Er trägt Inline-Kopien von `src/io/ansageSeite.mjs`,
`src/io/gongKlang.mjs` und `src/io/ansageKern.mjs` — wortgleich wie
`assets/ansage.html`, gehalten von `scripts/test-ansage-kern.mjs`. Ein Fehler
darin reißt die Anzeige nicht mit. Feed-Abrufe haben eine Frist von 5 s und
laufen nie parallel; kennt der Server den Feed nicht (404, z. B. Slave-Brücke),
fragt die Seite nur noch einmal je Minute.

## Raspberry Pi — Kiosk-Einrichtung

Ausführliche, einsteigertaugliche Schritt-für-Schritt-Anleitung:
**[pi-setup.md](pi-setup.md)**. Kurzfassung:

1. Raspberry Pi OS (Desktop) mit dem Raspberry Pi Imager bespielen –
   dort gleich WLAN voreinstellen.
2. Auf dem Pi das Skript [`pi/setup-monitor.sh`](../pi/setup-monitor.sh)
   ausführen → Kiosk-Autostart steht.
3. Neu starten → der TV zeigt einen Kopplungs-Code; in bts-light unter
   „Court-Monitore" dem Code ein Feld zuweisen.

**Feste Adresse ohne feste IP:** Im LAN-Modus meldet sich der Turnier-PC
per mDNS unter `bts-light.local` (siehe [mDNS](#mdns-bts-lightlocal)). Die
Standard-Monitor-Adresse `http://bts-light.local:8088/monitor` passt
dadurch in **jedem** Turnier-WLAN – ein Master-Image braucht keine
Anpassung. Ist der PC-Port gesperrt, die Cloud-Adresse
(`https://badhub.de/bts-relay/<install_id>/monitor`) verwenden.

**Die Monitore bleiben auf HTTP.** Seit dem verschlüsselten LAN-Zugang
([ADR 0047](adr/0047-lan-tls-konkretisierung.md)) bietet der Server dieselben
Seiten zusätzlich über `https://bts-light.local` an — für die Pis ist das
aber **nicht** vorgesehen und auch nicht nötig:

- Port 8088 bleibt unverändert offen; der Subnetz-Scan der Pis findet den
  Server genau wie bisher. An den Kiosk-Skripten ändert sich nichts.
- Ein Kiosk-Browser könnte die Zertifikatswarnung ohne Tastatur gar nicht
  bestätigen — und `--ignore-certificate-errors` lädt die Seite zwar, stellt
  aber **keinen** Secure Context her. Der einzige Gewinn wäre die
  Verschlüsselung selbst, nicht die Akkuanzeige.
- Die Pis haben **keine Echtzeituhr**. Bootet einer ohne Internet und ohne
  NTP, steht seine Uhr falsch — ein Zertifikat mit „gültig ab heute" würde er
  dann **still** verwerfen. Genau deshalb ist das Zertifikat weit vordatiert;
  aber der einfachere Weg bleibt, die Monitore bei HTTP zu belassen.

## Info-Monitor (Hallen-Display)

Neben dem feld-bezogenen Court-Monitor (ein TV pro Feld) liefert bts-light
zwei **Hallen-weite Info-Anzeigen** unter dedizierten URLs aus — ideal für
ein Display am Halleneingang oder am Schiedsrichter-Tisch der TL. Beide
nutzen denselben Tablet-Server, brauchen also weder Internet noch
badhub.de.

> **TV-Launcher (Tippen sparen):** An einem Smart-TV ohne feste Zuweisung muss
> man nur die **kurze** Adresse `http://bts-light.local:8088` (oder `/tv`) tippen
> — es erscheint ein **Auswahl-Menü**, das man mit der **Fernbedienung
> (Pfeiltasten + OK)** bedient. Es bietet **Lokal** (bts-light: „Alle Hallen",
> je Halle ein Button, „Nächste Spiele") **und Online** (öffentlicher
> badhub-Liveticker je Halle, etwas andere Darstellung — aus dem konfigurierten
> Verband). Kein `?halle=` tippen. Direkt-Kurzpfade ohne Menü: `…/alle`,
> `…/h/1`, `…/h/2` (n-te Halle, alphabetisch), `…/next`. (Pi-Monitore brauchen
> gar nichts zu tippen — die werden im Tool zugewiesen.)

| URL | Was es zeigt |
|---|---|
| `http://bts-light.local:8088/info/overview` | **Court-Übersicht** — alle Felder mit Status („frei" / „läuft" / „Behandlung" / „TL"), aktuellem Spiel, Paarung und Sätzen. Bei Doppeln stehen die zwei Partner untereinander (wie der badhub-Hallen-Monitor). Bei Mehr-Hallen-Turnieren ohne `?halle=` **rotiert** die Anzeige automatisch durch die Hallen (jede einzeln im Vollbild). |
| `http://bts-light.local:8088/info/preparation` | **In Vorbereitung** — Liste der gerufenen und eingeplanten Spiele; aufgerufene mit gold-Pille „In Vorbereitung", Halle und „vor X Min." hervorgehoben. |

Beide Seiten verstehen zwei URL-Parameter:

- **`?halle=<Name>`** — filtert auf eine Halle. Court-Übersicht zeigt nur
  die Felder dieser Halle; Vorbereitungs-Monitor nur die Aufrufe für diese
  Halle. Vergleich getrimmt + case-insensitiv. Beim Court-Grid: kein
  Treffer → alle Felder (Tippfehler-Schutz). Beim Vorbereitungs-Monitor:
  kein Rückfall, der Operator soll explizit sehen, wenn nichts für die
  Halle gerufen ist.
- **`?rotate=90|180|270`** — Pivot-/Hochformat-Monitore: rotiert die
  gesamte Anzeige per CSS-Transform im Browser. Pi-OS-seitig keine
  Änderung nötig (kein `xrandr`, kein `display_rotate=` in config.txt).
  `0` oder weggelassen = normal.
- **`?hallSeconds=<n>`** — nur Court-Übersicht: Intervall der **Hallen-
  Auto-Rotation** in Sekunden (Default 12, min 3). Greift nur, wenn mehrere
  Hallen erkannt werden und **kein** `?halle=` gesetzt ist.

> **Links nicht von Hand bauen:** Die bts-light-Seite **Court-Monitore** zeigt
> unter „Court-Übersicht (Hallen-Display)" die fertigen Links automatisch — den
> öffentlichen Online-Liveticker, die lokale Gesamt-Übersicht und (ab 2 Hallen)
> je Halle einen `?halle=`-Link zum Kopieren auf den Hallen-TV. „Öffnen" zeigt
> die Vorschau am PC. Die Online-Links tragen zusätzlich `&g=<Turnier-GUID>`
> (ADR 0054), damit sie bei mehreren parallelen Turnieren desselben Verbands
> auf das richtige Kind-Turnier zeigen, nicht auf den Verbandsstand.
>
> **Pi direkt einer Halle zuweisen:** Im Zuweisungs-Dropdown eines Geräts
> stehen ab 2 Hallen unter „Informationen" automatisch „Court-Übersicht – alle
> Hallen" **und** je Halle „Court-Übersicht – Halle X". Wählt man eine Halle,
> wird der Pi fest auf `…/info/overview?halle=<Halle>` umgeleitet — kein
> manuelles URL-Eintippen am Pi nötig.

**Mehr-Hallen-Verhalten der Court-Übersicht (ein TV pro Halle ODER ein TV für
alle):**

- **Fester TV pro Halle:** `…/info/overview?halle=Halle%201` → zeigt dauerhaft
  nur diese Halle im Vollbild (bei 12 Feldern ein 4×3-Raster). Empfohlen, wenn
  pro Halle ein Display vorhanden ist.
- **Ein TV für mehrere Hallen:** `…/info/overview` (ohne `?halle=`) → erkennt
  mehrere Hallen und **wechselt automatisch** durch sie (Halle 1 Vollbild →
  nach `hallSeconds` Halle 2 → …). Der Kopf zeigt den Hallennamen + „1 / N".

Beispiele:

- Eingangs-TV Halle 1 im Pivot: `…/info/preparation?halle=Halle%201&rotate=90`
- Fester Court-TV Halle 2: `…/info/overview?halle=Halle%202`
- Ein TV, alle Hallen im 20-Sek-Wechsel: `…/info/overview?hallSeconds=20`

Eingerichtet wird das nach dem Pi-Standardablauf
([pi-setup.md](pi-setup.md)) — nur die `bts-monitor-url.txt` auf der
Boot-Partition zeigt nicht auf `/monitor`, sondern auf die passende
`/info/…`-Variante.

## Siegerehrung (Sieger-Monitor)

Eigener Menüpunkt **„Siegerehrung"** in der App (neben „Monitore"). Dort wählt
der Operator live, welche ausgespielte Disziplin auf dem Sieger-Monitor
erscheint (keine Rotation — ideal zum Fotografieren des Podiums). Die
Disziplin-Auswahl ist global (`set_winners_selection`/`winners_overview`), wirkt
also auf alle Sieger-Monitore gleichzeitig.

Die TV-**Zuweisung** bleibt unter „Monitore": ein Gerät bekommt „Siegerehrung —
ganzes Podium" oder „nur Platz 1/2/3" (drei Einzel-TVs vor dem Podest).

Anzeige (`winners.html`):

- Endpunkte `GET /info/winners` (ganzes Podium) bzw. `?only=1|2|3` (ein Platz je
  TV); Zustand über `GET /info/winners/state` (Disziplinen, `selected`,
  `tournament`).
- Podium: Namen zweizeilig (Vorname / Nachname), mehrere Vornamen gekürzt.
- Einzel-Modus: ganzer Name in **einer Zeile**, per `fitSolo()` dynamisch auf
  ~94 % der Breite skaliert (kurze Namen durch die Höhe begrenzt) — nutzt die
  **volle Breite** statt fixer `vmin`-Größen. Verein größer dargestellt.
- Layout = Flex-Spalte (wie `overview.html`): Header / `main` / Footer jeweils
  über die **volle Breite**. Footer zweizeilig: **Turniername** (klein) über der
  **Disziplin** (groß).
- **Vereinslogos** neben dem Vereinsnamen (sofern in Badhub vorhanden):
  - Quelle: `GET {base}/api/v1/club-logo?name=<verein>` — derselbe Singular-
    Resolver, den auch der Cloud-Modus der Turnierleitungs-Web direkt aus dem
    Browser aufruft (`docs/turnierleitung-web.md`). `base` = Origin aus
    `badhub.url` (kein Slug nötig → auch Teilnehmer aus anderen LVs bekommen
    ihr Logo). Badhub löst den Vereinsnamen **selbst** auf, inklusive gängiger
    Abkürzungen („BC" für „Badminton Club") und Klammerzusätzen
    („(Berlin)") — `tablet/club_logos.rs` dupliziert diese Zuordnung
    **nicht** mehr lokal (Befund 15.08.2026: die frühere Exakt-/Klammer-
    Normalisierung gegen die Plural-Liste `/api/v1/club-logos` traf
    Abkürzungen wie „BC" ≠ „Badminton Club" nicht — der Singular-Resolver
    löst sie trotzdem auf, LAN und Cloud verwenden jetzt denselben Weg).
  - Backend `tablet/club_logos.rs` fragt pro (normalisiertem) Vereinsnamen
    einmal ab und cacht Bildbytes (6 h / 60 s bei Fehler); Endpoint
    `GET /info/club-logo?name=…` liefert das Bild lokal aus (auch für LAN-TVs
    ohne Internet — nur der Turnier-PC braucht welches). SSRF-sicher:
    Bild-Origin (nach Redirect) == badhub-Origin.
  - Kein Treffer / kein Logo / offline → `<img onerror>` entfernt sich, es bleibt
    **nur der Name** (kein Platzhalter).
- Sonderfall „zwei dritte Plätze" (kein Spiel um Platz 3): `?only=3` zeigt beide
  Paare kompakter (`multi`-Modus).

## mDNS: `bts-light.local`

Im LAN-Modus gibt bts-light per mDNS (`tablet/mdns.rs`) den festen Namen
`bts-light.local` bekannt, der auf die aktuelle LAN-IP des Turnier-PCs
zeigt. Tablets und Monitore erreichen den PC darüber, **ohne seine
IP-Adresse zu kennen** – es ist keine feste IP nötig, weder im Router
noch am Laptop. Der Raspberry Pi löst `.local`-Namen über das
vorinstallierte avahi auf. Schlägt mDNS fehl (z. B. blockierende
Firewall), funktioniert die direkte IP-Adresse weiterhin.

**Verifikation 2026-05-25:** Test mit Raspberry Pi (Pi OS Lite 32-bit,
avahi-daemon) im FRITZ!Box-WLAN; bts-light-Bekanntmachung am Mac per
`dns-sd -P bts-light _bts-light._tcp local 8088 bts-light.local. <ip>`
simuliert → vom Pi mit `avahi-resolve -n bts-light.local` aufgelöst →
korrekte IP zurück, auch über die WLAN↔Ethernet-Bridge der FRITZ!Box
hinweg. Der frühere Fehlversuch von einem Windows-PC war ein
Windows-Client-Problem (Windows ist als mDNS-Client unzuverlässig), nicht
ein bts-light-Problem.

## Flaggen

Nationalität ist ein IOC-Code (`GER`, `POL`, …). bts-light bündelt einen
SVG-Flaggensatz (`src-tauri/assets/flags/`, ins Binary kompiliert),
Anzeige per `<code>.svg`. Fehlt der Code, zeigt der Monitor den Namen
ohne Flagge. Ob überhaupt eine Nationalität mitkommt, steuern die Plätze
am Namen (siehe [Nation und Verein](#nation-und-verein)).
Herkunft/Lizenz: [`NOTICE.md`](../NOTICE.md).

## Lizenz-Hinweis

Visuelle Referenz war `phihag/bup` (u. a. PR #43, Einzelturnier-Display).
Davon wurde nur die **Idee** übernommen — **kein Code**, da die
bup-Lizenz unklar ist. Diese Anzeige ist eine eigenständige
Clean-Room-Umsetzung. Das gilt auch für die Stile (Spec
[monitor-stile-und-stream](features/monitor-stile-und-stream.md)): angelehnt
ist nur die Anordnung (Teamzeilen, Satzspalten, großer laufender Stand),
Farben, Maße und Code sind eigene.

## Nicht umgesetzt

- **2-Felder-pro-TV-Modus** (`…/display?courts=3,4`) — siehe
  [roadmap.md](roadmap.md).
- **Pro-Feld unterschiedliche Werbung** — bewusst ein gemeinsamer Satz.

## Meetingpoint in der Anzeige-Hülle (seit v0.9.330)

Die Anzeige-Hülle (`/anzeige`) kennt das Layout **Meetingpoint**
(`?layout=meetingpoint&halle=…`, `src/io/anzeigeZiel.mjs`). Der Hallenname
wird nur kodiert in die Query der Meetingpoint-Seite geschrieben
(`halleAusWert`: getrimmt, ≤ 64 Zeichen, keine Steuerzeichen). Wählt man die
Halle in der Seite selbst, meldet sie sie per `postMessage`
(`bts-anzeige:meetingpoint-halle`) an die Hülle, die sie sich merkt. Die
Meetingpoint-Seite schickt nie `bts-anzeige:naechste-ansicht` — ein Tipp
checkt ein. Bedienung: [meetingpoint.md](meetingpoint.md).

Seit v0.9.363 führt auch die Kachel **Meetingpoint** der Kiosk-Feldwahl
(`/felder`) in dieses Layout, und das Zahnrad der Hülle hat im Hallennetz den
Eintrag **Zur Feldwahl** (Spec
[features/meetingpoint-am-kiosk-tablet.md](features/meetingpoint-am-kiosk-tablet.md),
Details in [tablet.md](tablet.md#anzeige-hülle-anzeige-seit-v09275)).
