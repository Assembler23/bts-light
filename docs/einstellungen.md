# Einstellungen — was jede Option bewirkt

Diese Seite geht die Einstellungen der Windows-App der Reihe nach durch: was
eine Option tut, was voreingestellt ist, und ab wann eine Änderung wirkt.

**Wo die Einstellungen stehen (seit v0.9.487).** Unter **Einstellungen** steht
nur noch, was das ganze Programm betrifft: Rolle dieses PCs, Liveticker-Ziel,
Turnierlogo, Turnierquelle, BTP-Verbindung, TP-Datei, Tablet-Verbindung und
Diagnose. Alles, was zu einer Funktion gehört, steht im **Reiter dieser
Funktion** — Feldvergabe, Prognose, Aufruf-Timer und Meetingpoint im neuen
Reiter **Spielbetrieb**; PIN, Zähltafelbediener, Vereine, Ballzähler und
Behandlungspause unter **Tablets › Einstellungen**; dazu die Reiter Ansagen,
Schiedsrichter, Monitore und Check-In. Ist eine Funktion aus, zeigt ihr Reiter
eine kurze Erklärung und **Einschalten**.
<!-- pruef: "Spielbetrieb" in src/components/SideNav.tsx -->

Oben unter Einstellungen findet das **Suchfeld** jede Einstellung über alle
Reiter („Werbung", „Drucker", „PIN" …); ein Treffer öffnet den Reiter und hebt
den Abschnitt kurz hervor. Darunter zeigt **„Neu sortiert"** für eine
Übergangszeit, wohin die früheren Abschnitte gezogen sind.
<!-- pruef: "Einstellung suchen, z. B. Werbung, Drucker, PIN …" in src/components/EinstellungsSuche.tsx -->

**Speichern.** In den Funktions-Reitern speichert ein Häkchen oder eine Auswahl
sofort; Zahl- und Textfelder speichert der Knopf **Speichern** des Abschnitts.
Die Übertragung läuft dabei weiter. Jeder Abschnitt sagt unten, ab wann er
wirkt. Ausnahme ist der **Meetingpoint**: Er speichert mit **Speichern & neu
starten**. Unter Einstellungen startet **Speichern & neu starten** die
Übertragung neu, wie bisher; der Knopf klebt unten am Fenster.
<!-- pruef: "Speichern & neu starten" in src/pages/SetupWizard.tsx -->

Wer einen Reiter mit ungespeicherten Eingaben verlässt, wird oben gefragt:
**Ungespeicherte Änderungen verwerfen?**
<!-- pruef: "Ungespeicherte Änderungen verwerfen?" in src/App.tsx -->

Oben unter Einstellungen öffnet **Einrichtungsassistent starten** den
Assistenten vom ersten Start noch einmal (siehe
[Erste Schritte](erste-schritte.md)).

Dieses Kapitel folgt den Reitern der linken Leiste: erst **Einstellungen**,
dann Spielbetrieb, Tablets, Ansagen, Schiedsrichter, Monitore und Check-In.

## Zwei Dinge vorweg

**Speichern unter Einstellungen startet die Übertragung neu.** Der Knopf
**Speichern & neu starten** hält die Verbindung zu BTP und badhub an und baut
sie neu auf. Tablets, Court-Monitore und Turnierleitungs-Geräte verbinden sich
dabei neu — das dauert wenige Sekunden und unterbricht nichts dauerhaft, aber
**mitten im Spielbetrieb merkt man es**. Die Reiter der Funktionen speichern
dagegen ohne Neustart (außer dem Meetingpoint).

**Nicht alles wirkt sofort.** Unter jedem Abschnitt in den Reitern steht, ab
wann er wirkt: sofort, mit der nächsten Spielzuweisung am Tablet, oder nach
einem Neustart der Übertragung.

Der Knopf **Speichern & neu starten** bleibt **gesperrt**, solange etwas
Wichtiges fehlt:

- keine BTP-Adresse,
- keine gültige Turnier-Kennung (im Slave-Modus entfällt diese Bedingung),
- weder LAN noch Cloud aktiv,
- oder — bei „Anderes Turnier (manuell)" — keine Badhub-URL beziehungsweise
  kein Badhub-Passwort. **Diese Bedingung gilt auch im Slave-Modus.**

## Reiter „Einstellungen“

Was das ganze Programm betrifft. Gespeichert wird mit **Speichern & neu starten**.

### Vorlagen

Oben unter Einstellungen stehen **Vorlagen** für typische Turniere. Eine
Vorlage schaltet zehn Funktionen auf einmal ein oder aus — nicht mehr: Zugänge,
Verbindung und Detailwerte (Minuten, Stimmen, Drucker …) bleiben, wie sie sind.
<!-- pruef: "Vorlagen" in src/components/VorlagenWahl.tsx -->

| Funktion | Zähl-Tablets | Zähl-Tablets und Ansage | Großes Turnier | Punktspiel |
|---|---|---|---|---|
| Turnierleitung im Browser | an | an | an | aus |
| Ansagen | aus | an | an | aus |
| Aufruf-Timer | aus | an | an | aus |
| Monitore und Siegerehrung | aus | aus | an | an |
| Schiedsrichter | aus | aus | an | aus |
| Meetingpoint | aus | aus | an | aus |
| Automatische Feldvergabe | aus | aus | an | aus |
| Zettel automatisch drucken | aus | aus | an¹ | aus |
| Hallen-Check-In | aus | aus | aus | aus |
| Zähltafelbediener | aus | aus | aus | aus |
<!-- pruef: "Zähl-Tablets und Ansage" in src-tauri/src/vorlagen.rs -->
<!-- pruef: /F::Monitore => matches!\(self, V::GrossesTurnier \| V::Punktspiel\)/ in src-tauri/src/vorlagen.rs -->

¹ Nur, wenn unter Schiedsrichter › Schiedsrichterzettel ausdrücklich ein
**Drucker gewählt** ist. Ohne Drucker bleibt der Autodruck aus, und die
Vorschau sagt warum.

Vor dem Anwenden zeigt eine **Vorschau** jede Funktion mit alt → neu; was
ausgeschaltet wird, steht **rot**. Läuft das Turnier, warnt sie: „Das Turnier
läuft — ausgeschaltete Funktionen stoppen sofort.“ Ändert die Vorlage den
Meetingpoint, heißt der Knopf **Anwenden & neu starten**. Danach ist die
Vorlage vergessen — jede Funktion bleibt in ihrem Reiter frei änderbar.
<!-- pruef: "Das Turnier läuft — ausgeschaltete Funktionen stoppen sofort." in src/components/VorlagenWahl.tsx -->
<!-- pruef: "Anwenden & neu starten" in src/components/VorlagenWahl.tsx -->

Welche Vorlagen erscheinen, hängt von der **Turnierquelle** ab: „Punktspiel“
nur bei Quelle Punktspiel, die drei anderen nur bei BTP oder badhub-Turnier.
Am **zusätzlichen Ansage-PC** gibt es keine Vorlagen.

### Ansage-Slave-Modus (zweite Halle)

Ganz oben, noch vor allem anderen. **Voreingestellt: aus.**

Ist der Schalter an, arbeitet dieser PC als **Slave** — als zweiter Rechner in
einer weiteren Halle. Er schickt dann **nichts** an den Liveticker, druckt keine
Schiedsrichterzettel und betreibt keinen eigenen Tablet-Server; er reicht seine
Halle an den Master durch. Entsprechend verlangt er keine Turnier-Kennung, und
mit einer Verbands-Kachel auch kein badhub-Passwort. (Im Modus „Anderes Turnier
(manuell)" bleiben Badhub-URL und -Passwort dagegen Pflicht.)

Genau ein Rechner im Turnier ist der Master. Mehr dazu:
[Mehr-Hallen-Turniere](multi-hall.md).

**Ferne Halle über Cloud einrichten** *(nur sichtbar, wenn der Slave-Modus an
ist)* — hier trägst du den Code des Masters ein. Zwei Formen sind möglich:

- Der **Telefon-Code**: acht Ziffern. Sobald die achte Ziffer steht, löst die
  Software ihn selbst ein und ersetzt ihn durch den langen Kopplungs-Code. Du
  siehst dabei „Telefon-Code wird eingelöst …" und dann eine Bestätigung.
- Der **lange Kopplungs-Code** direkt, wenn du ihn abtippen oder einfügen
  kannst.

Bleibt das Feld **leer**, arbeitet der PC als LAN-Slave und liest BTP selbst.

**Geräte dieser Halle über diesen PC verbinden** *(seit v0.9.499,
voreingestellt an)* — Tablets und Monitore der zweiten Halle hängen dann an
diesem PC, und er reicht alles an den Master weiter. Für Kiosk-Tablets ist das
nötig. Der PC muss dafür durchlaufen. Stelle den Haken nur **zwischen zwei
Turnieren** um: Die Geräte wechseln ihre Adresse, und ein noch nicht
übertragenes Ergebnis geht dabei verloren.

**Telefon-Code erzeugen** *(nur am Master sichtbar, also wenn der Slave-Modus
aus ist)* — erzeugt einen achtstelligen Code, den du der fernen Halle am
Telefon durchgeben kannst. Voraussetzung: Der Cloud-Weg ist aktiv und die
Übertragung läuft. Darunter steht zusätzlich der lange Kopplungs-Code mit einem
Knopf zum Kopieren.

### 1 · Liveticker-Ziel

**Verband wählen.** Eine Aufklappliste mit dem Logo jedes Verbands: BVBB,
BVRP, HBV, BBV (Bayern), BWBV, NBV, BVS (Sachsen), BVR (Rheinland), SBV
(Saarland), BrBV (Bremen), **GR-NO** für Turniere der DBV-Gruppe Nord (etwa die
Norddeutschen Meisterschaften) und **DBV** für Turniere des Deutschen
Badminton-Verbands; ganz unten **Anderes Turnier (manuell)**. Die Liste lässt
sich auch mit den Pfeiltasten bedienen. Die Logos sind eingebaut und
erscheinen auch ohne Internet. Ein Turnier gehört unter den Eintrag
des Verbands, unter dem es auf badhub steht — nur dann verlinken sich
Turnierseite und Liveticker, und die TP-Datei wird angenommen. Die Wahl
<!-- pruef: /id: "dbv"/ in src/presets.ts -->
<!-- pruef: /id: "gr-no"/ in src/presets.ts -->
<!-- pruef: /id: "bvs"/ in src/presets.ts -->
<!-- pruef: /id: "bvr"/ in src/presets.ts -->
<!-- pruef: /id: "sbv"/ in src/presets.ts -->
<!-- pruef: /id: "brbv"/ in src/presets.ts -->
setzt Adresse und Zugangspasswort des Livetickers automatisch — du musst nichts
eintippen. Voreingestellt ist BVBB, sofern sich aus einer vorhandenen
Einrichtung nichts anderes ergibt.
<!-- pruef: "Anderes Turnier (manuell)" in src/components/VerbandWahl.tsx -->

Rechts neben der Liste sitzt ein Knopf **Code**. Er kopiert den Einzeiler für
die „Jetzt live"-Box in die Zwischenablage — den kann eine Vereins-Webseite
einbinden, um den Liveticker direkt anzuzeigen.

**Turnier bei turnier.de** — **Pflichtfeld** (außer im Slave-Modus). Du kannst
die komplette turnier.de-Adresse hineinkopieren; die Turnier-Kennung wird
selbst herausgezogen. Sieht die Eingabe nicht nach einer Kennung aus, warnt die
Seite. Ohne gültige Kennung **startet die Übertragung nicht** — die Meldung
lautet dann „Die Turnier-Kennung von turnier.de fehlt".

Bei der Turnierquelle **badhub** steht an dieser Stelle kein Eingabefeld,
sondern die Kennung des gekoppelten Turniers („Kommt aus der Kopplung mit …").
Liveticker, Check-In und Aushang laufen dann immer unter diesem Turnier — ein
im Feld stehen gebliebener Wert eines früheren Turniers gilt erst wieder, wenn
du auf BTP zurückstellst.
<!-- pruef: "Kommt aus der Kopplung mit" in src/pages/SetupWizard.tsx -->

Diese Kennung hängt an mehr als am Liveticker: Der Hallen-Check-In sendet ohne
sie nichts, und Punktverlauf sowie abgelegte Schiedsrichterzettel werden damit
dem richtigen Turnier zugeordnet.

**Anderes Turnier (manuell)** — blendet den Abschnitt „3 · Badhub-Zugang" ein,
in dem du Adresse und Passwort selbst einträgst. Für Betreiber mit eigener
Instanz.

**Testsystem (test.badhub.de)** — ein Probelauf ohne Folgen. Liveticker,
Check-In, Cloud-Verbindung der Tablets und Diagnose-Logs gehen dann auf das
Testsystem, die Produktiv-Datenbank bleibt unberührt. Der Schalter erscheint
nur, wenn die eingestellte Adresse überhaupt auf badhub.de zeigt; bei einer
eigenen Instanz bleibt sie unverändert.

> Die **Cloud-Verbindung der Tablets** zieht erst beim Neustart der Übertragung
> nach — also mit dem Speichern.

**Liveticker-Passwort des Testsystems** *(nur bei aktivem Testsystem und
gewähltem Verband — im manuellen Modus steht das Passwort in Abschnitt 3)* — das
Testsystem hat eigene Zugangsdaten. Produktiv gilt immer das Passwort des
gewählten Verbands.

### Turnierlogo (optional)

Erscheint oben auf der Live-Seite, auf Schiedsrichterzetteln, auf dem Aushang
und auf den Anzeigen in der Halle. BTP liefert kein Logo — deshalb hier.

- **Logo wählen / ersetzen** — PNG, JPG, WEBP, GIF oder SVG, **höchstens 2 MB**.
  Andere Dateien und zu große Bilder werden mit einer Meldung abgewiesen.
- **Entfernen** *(nur wenn ein Logo hinterlegt ist)*.
- **Hintergrundfarbe** *(nur wenn ein Logo hinterlegt ist)* — für Logos, die
  auf Weiß schlecht stehen. Ohne eigene Farbe gilt der badhub-Standard.

Ein **neues Bild** wird zusätzlich einmalig an den Check-In übertragen; eine
reine Farbänderung nicht.

**badhub ist Master.** Ist in badhub in den **Einstellungen des Turniers** ein
Turnierlogo hinterlegt, übernimmt bts-light es automatisch (Abfrage alle zehn
Minuten, solange die Übertragung läuft) und zeigt hier den Hinweis
<!-- pruef: "Dieses Logo kommt aus badhub" in src/pages/SetupWizard.tsx -->
„Dieses Logo kommt aus badhub“ — Wählen und Entfernen gibt es dann nur in
badhub, die Hintergrundfarbe bleibt hier einstellbar. Entfernt badhub das Logo,
verschwindet es auch hier. Hat badhub keins, gilt das hier hochgeladene und geht
wie bisher an badhub.

### Turnierquelle

*Im Ansage-Slave-Modus nur, wenn schon „badhub-Turnier“ gewählt ist (Standby-PC, seit v0.9.455).*
<!-- pruef: "Turnierquelle" in src/pages/SetupWizard.tsx -->

Woher bts-light das Turnier liest. **BTP** ist vorausgewählt — so läuft jede
bestehende Einrichtung nach einem Update unverändert weiter.
<!-- pruef: /#\[default\]\s*#\[serde\(other\)\]\s*Btp/ in src-tauri/src/config.rs -->

| Wahl | Bedeutung |
|---|---|
| **BTP** | Das Turnier läuft im Tournament Planner (die Abschnitte „BTP-Verbindung“ und „TP-Datei“ darunter). |
| **badhub-Turnier** | Das Turnier ist in badhub organisiert. Die BTP-Abschnitte verschwinden. |
<!-- pruef: "badhub-Turnier" in src/pages/SetupWizard.tsx -->
| **Punktspiel** | Ein Ligaspiel aus badhub live zählen (seit v0.9.463). Die BTP-Abschnitte verschwinden. |
<!-- pruef: "Ein Ligaspiel aus badhub live zählen." in src/pages/SetupWizard.tsx -->

**Punktspiel koppeln:** In **Mein Badhub** unter **Live-Scoring** das Heimspiel öffnen, Felder und Aufstellung
eintragen und **„Kopplungscode erzeugen“** wählen. Den Code hier unter **Kopplungscode** eintragen, dem PC einen
Namen geben und **Koppeln**. Der Code gilt 10 Minuten und nur einmal. Danach zeigt bts-light die Einzelspiele des
Punktspiels wie Turnierspiele. Feldvergabe und Ergebnisse gehen direkt an badhub, der Turnier-PC braucht dafür am
Spieltag Internet. Die Aufstellung ändert man in badhub; sie erscheint hier nach wenigen Sekunden. Ein Spiel, dessen Aufstellung noch nicht vollständig ist, lässt sich nicht aufrufen. Koppelt man einen
zweiten PC an dasselbe Punktspiel, verliert der erste den Zugang. Im Ansage-Slave-Modus gibt es diese Wahl nicht.
<!-- pruef: "Kopplungscode erzeugen" in src/pages/SetupWizard.tsx -->

**badhub-Turnier koppeln:** In badhub im Bereich **Turniertag** auf **„bts-light
koppeln“** klicken, den angezeigten Code hier unter **Kopplungscode** eintragen,
<!-- pruef: "Kopplungscode" in src/pages/SetupWizard.tsx -->
einen Namen für diesen PC vergeben (voreingestellt „Turnier-PC“) und
<!-- pruef: "Turnier-PC" in src/pages/SetupWizard.tsx -->
**Koppeln** drücken. bts-light lädt das Turnierpaket und meldet „Gekoppelt mit
<!-- pruef: "Gekoppelt mit" in src/pages/SetupWizard.tsx -->
…“ samt Zahl der Konkurrenzen und Spiele. Gespeichert werden darf erst mit
gekoppeltem Turnier.

- Das Paket liegt danach auf diesem PC; fällt das Internet aus, zeigt die Halle
  den letzten Stand weiter. Mit Netz holt bts-light neue Ergebnisse aus badhub
  alle 5 Sekunden und die übrigen Angaben (Namen, Vereine, Schiedsrichter) jede
  Minute nach.
  <!-- pruef: /EREIGNIS_TAKT: Duration = Duration::from_secs\(5\)/ in src-tauri/src/quelle/badhub/mod.rs -->
  <!-- pruef: /PAKET_TAKT: Duration = Duration::from_secs\(60\)/ in src-tauri/src/quelle/badhub/mod.rs -->
- Namen und Vereine liegen **verschlüsselt** auf der Platte, gebunden an das
  Windows-Benutzerkonto.
- **Steuerung (Lease):** Beim Start der Übertragung übernimmt bts-light die
  Steuerung des Turniers von badhub. Ab dann gelten Ergebnisse vom Tablet,
  Feldvergabe (auch die automatische) und Schiedsrichter **sofort in der Halle**
  — auch ganz ohne Internet. bts-light hält sie auf der Platte fest und lädt sie
  zu badhub hoch, sobald Netz da ist. Den Stand zeigt das Dashboard, siehe
  [Oberflächen](oberflaechen.md) („badhub-Abgleich“).
  <!-- pruef: "badhub: aktuell" in src-tauri/src/quelle/badhub/mod.rs -->
- Fehlt beim allerersten Start das Internet, übernimmt bts-light die Steuerung
  noch nicht — Eingaben sind dann gesperrt, bis badhub einmal erreichbar war.
  Danach gilt die Steuerung auch ohne Netz weiter (auch nach einem Neustart).
- Zeilenfarben gibt es nur bei BTP; bei einem badhub-Turnier bleiben sie in
  bts-light.
- Die Kopplung gilt für diesen PC. Beim Umzug auf einen neuen PC (Identität
  übernehmen) wird dort neu gekoppelt. Neu koppeln geht nicht, solange noch
  Eingaben auf den Abgleich warten.
- Ein **Ansage-Slave** wird ebenfalls mit einem eigenen Code gekoppelt (für
  Namen und Felder), übernimmt aber keine Steuerung: Er liest den Stand vom
  Turnier-PC, dessen Adresse im Feld **Adresse des Turnier-PCs (Master)** steht.
  <!-- pruef: "Adresse des Turnier-PCs (Master)" in src/pages/SetupWizard.tsx -->
- **Notfall-Sicherung (seit v0.9.455):** Am Turnier-PC unter **Ordner für die
  Notfall-Sicherung (leer = aus)** einen Ordner eintragen oder mit **Ordner
  wählen** aussuchen, am besten einen USB-Stick oder ein Netzlaufwerk.
  Voreingestellt ist keiner. bts-light schreibt dort höchstens alle 30 Sekunden
  nach einer Eingabe und beim Anhalten die Datei `notfall-<Turnier>.btsk`. Sie
  enthält nur die Eingaben, keine Namen und keine Zugangsdaten.
  <!-- pruef: "Ordner für die Notfall-Sicherung (leer = aus)" in src/pages/SetupWizard.tsx -->
  <!-- pruef: "Ordner wählen" in src/pages/SetupWizard.tsx -->
  <!-- pruef: /SICHERUNG_TAKT_MS: u64 = 30_000/ in src-tauri/src/quelle/badhub/standby.rs -->
  <!-- pruef: "notfall-{}.btsk" in src-tauri/src/quelle/badhub/standby.rs -->
- **Standby-PC (seit v0.9.455):** Ein zweiter PC kann als Ansage-Slave des
  Turnier-PCs laufen und in badhub (Bereich Turniertag) als **Standby**
  eingetragen werden. Er spiegelt dann laufend die Eingaben des Turnier-PCs und
  kann das Turnier übernehmen, wenn dieser ausfällt — auch ganz ohne Internet.
  Die Bedienung steht unter [Oberflächen](oberflaechen.md) („Standby-PC“).
  Dazu gehört der **Slave-Schlüssel**: Er steht am Turnier-PC auf der Seite Status im Kasten „badhub-Abgleich“ und
  wird am Slave eingetragen und mit **Schlüssel übernehmen** gespeichert. Ohne ihn gibt der Turnier-PC keinen Stand
  heraus.
  <!-- pruef: "Schlüssel übernehmen" in src/pages/SetupWizard.tsx -->

### 2 · BTP-Verbindung

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **BTP-Adresse** | `127.0.0.1` | Der Rechner, auf dem der Tournament Planner läuft. `127.0.0.1` heißt „derselbe PC". |
| **Port** | `9901` | Der Netzwerk-Port des TP-Netzwerkdienstes. Leer oder unsinnig ⇒ es gilt wieder 9901. |
<!-- pruef: /port: 9901,/ in src-tauri/src/config.rs -->
| **BTP-Passwort (falls gesetzt)** | leer | Nur nötig, wenn im Tournament Planner eines vergeben wurde. |

**Verbindung testen** prüft sofort und zeigt bei Erfolg den Turniernamen an —
das ist die schnellste Kontrolle, ob du beim richtigen Turnier bist. Der Test
**speichert nichts**; zum Übernehmen musst du unten trotzdem speichern.

#### BTP nur lesen

Der Haken **BTP nur lesen** ist für Turniere gedacht, in denen ein **anderes
Programm** die Ergebnisse in BTP einträgt. bts-light schaut dann nur zu: Es
liest BTP alle paar Sekunden und schickt den Stand an den badhub-Liveticker.
<!-- pruef: "BTP nur lesen" in src/pages/SetupWizard.tsx -->

Voreinstellung: **aus**.
<!-- pruef: /pub btp_nur_lesen: bool/ in src-tauri/src/config.rs -->

Mit dem Haken schreibt bts-light **nichts** nach BTP. Es meldet sich dort nicht
einmal zum Schreiben an. Das heißt:

- keine automatische Feldvergabe,
- keine Schiedsrichter-Besetzung,
- keine gelbe Aufrufmarke,
- kein Nachschieben alter Ergebnisse.

Gibt jemand an einem Tablet oder im TL-Web ein Ergebnis ein, weist bts-light
die Eingabe mit der Meldung „BTP ist auf ‚nur lesen‘ gestellt“ ab. Dasselbe
gilt für eine Feldzuweisung. Die Eingabe gehört dann in das führende Programm.

Weiter laufen alle Funktionen, die nur lesen: Liveticker, Monitore,
Übersicht, TL-Web als Ansicht und der Versand der TP-Datei. Die TP-Datei wird
dabei nur gelesen. Im Dashboard steht oben ein Hinweis „BTP nur lesen“.

Der Haken wirkt nach dem nächsten **Stoppen und Starten** der Übertragung.
Das Speichern der Einstellungen startet die Übertragung ohnehin neu.

Auch die **Schiedsrichter-Automatik** ruht: bts-light teilt niemanden mehr
selbst ein, weil diese Besetzung nie in BTP ankäme. Teilst du im TL-Web von
Hand jemanden ein, bleibt das nur in bts-light sichtbar und erreicht BTP
nicht. Am besten lässt du „Mit Schiedsrichtern spielen“ aus.

Ergebnisse, die vor dem Setzen des Hakens noch auf einen zweiten Versuch
warteten, bleiben liegen. Nimmst du den Haken wieder heraus, schickt
bts-light sie nach.

**Nicht auf eine ältere Fassung zurückwechseln**, solange der Haken gesetzt
ist. Fassungen vor v0.9.482 kennen ihn nicht und würden wieder nach BTP
schreiben.

### TP-Datei (Turnierdatenbank)

*Nicht im Ansage-Slave-Modus — nur der Master lädt hoch.*
<!-- pruef: "TP-Datei (Turnierdatenbank)" in src/pages/SetupWizard.tsx -->

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **TP-Datei wählen** | keine | Die Turnierdatei, mit der BTP gerade arbeitet (`.TP`). Sie lässt sich im Status-Fenster an badhub senden — für einen vorläufigen Turnierstand noch am Turniertag, siehe [Turnierdatei an badhub senden](tp-datei-upload.md). Beim Wählen prüft die App Dateityp und Größe (höchstens 32 MB) und zeigt „Turnierdatei erkannt, 3,6 MB". Gespeichert wird nur, was die Prüfung besteht. Die Turnier-Kennung liest die App aus der Datei mit: Fehlt sie unter „1 · Liveticker-Ziel", wird sie übernommen; gehört die Datei zu einem anderen Turnier als die eingetragene Kennung, fragt die App, ob sie die Kennung aus der Datei übernehmen soll. |
<!-- pruef: /TP_MAX_BYTES: u64 = 32 \* 1024 \* 1024/ in src-tauri/src/badhub/tp_upload.rs -->
| **TP-Datei automatisch finden** | an | Sucht die Datei, die in BTP gerade geöffnet ist, und trägt sie ein — ohne Dateidialog: beim Öffnen der Einstellungen, beim Programmstart, beim Start der Übertragung und danach jede Minute. Außerhalb der Einstellungen wird nur ein neuer Ort derselben Turnierdatei still übernommen; bei einem anderen Turnier erscheint oben im Fenster eine Rückfrage. Nur wenn BTP auf demselben PC läuft (BTP-Adresse `127.0.0.1`/`localhost`), nicht als Administrator und nicht im Slave-Modus; sonst sagt die App, warum. Passt die Turnier-Kennung der Datei oder ist noch keine eingetragen, wird still übernommen; bei einem anderen Turnier fragt die App. Geht von selbst aus, wenn du die Datei von Hand wählst, entfernst oder eine Rückfrage verneinst. Der Knopf **In BTP geöffnete Datei suchen** sucht auch bei ausgeschaltetem Häkchen. Siehe [Einrichten](tp-datei-upload.md#einrichten-die-datei-wählen). |
<!-- pruef: "TP-Datei automatisch finden" in src/pages/SetupWizard.tsx -->
<!-- pruef: "finden_automatisch: true" in src-tauri/src/config.rs -->
| **Entfernen** | — | Löscht die Auswahl wieder (und schaltet das automatische Senden und das automatische Finden aus). |
| **Automatisch senden, solange der Liveticker läuft** | aus | Sendet die Datei von selbst, wenn sie sich geändert hat — nur bei laufendem Liveticker. Jede Änderung in BTP wird damit ohne Klick auf badhub sichtbar, auch eine frische Auslosung. Siehe [Automatisch senden](tp-datei-upload.md#automatisch-senden). |
<!-- pruef: "Automatisch senden, solange der Liveticker läuft" in src/pages/SetupWizard.tsx -->
| **alle … Minuten** | 15 | Takt der Prüfung; weniger als 5 Minuten nimmt die App nicht an (wird angehoben). Eine unveränderte Datei kostet nichts — weder BTP noch badhub. |
<!-- pruef: /TP_TAKT_STANDARD_MINUTEN: u16 = 15/ in src-tauri/src/config.rs -->
<!-- pruef: /TP_TAKT_MIN_MINUTEN: u16 = 5/ in src-tauri/src/config.rs -->
| **Bei neuen Spielen und Paarungen sofort prüfen** | an | Zieht die Prüfung auf etwa 30 Sekunden vor, sobald BTP neue Spiele (Auslosung) oder eine gefüllte Paarung meldet. Ergebnisse lösen nichts aus. Abschalten, falls Netz oder badhub zu viel abbekommen — dann bleibt der Takt. Siehe [Automatisch senden](tp-datei-upload.md#automatisch-senden). |
<!-- pruef: "Bei neuen Spielen und Paarungen sofort prüfen" in src/pages/SetupWizard.tsx -->
| **höchstens alle … Minuten** | 5 | Drossel: so oft darf ein solches Ereignis höchstens einen Upload auslösen; weniger als 5 wird angehoben. |
<!-- pruef: /TP_EREIGNIS_STANDARD_MINUTEN: u16 = 5/ in src-tauri/src/config.rs -->

Die Datei ist an die **Turnier-Kennung** aus „1 · Liveticker-Ziel" gebunden,
die beim Wählen eingetragen war. Ändert sich die Kennung, bleibt der Pfad
stehen, und es heißt **„Datei neu wählen"**, bis du die Datei erneut gewählt
hast. Läuft bts-light nicht auf dem BTP-Rechner, steht hier ein Hinweis
(Upload nur vom BTP-Rechner empfohlen).

### 3 · Badhub-Zugang

*Nur sichtbar, wenn oben „Anderes Turnier (manuell)" gewählt ist.*

**Badhub-URL** und **Badhub-Passwort** sind dann Pflicht. **Live-Seite (URL,
optional)** ist die öffentliche Adresse, die auf dem Aushang und in den
QR-Codes landet.

### Tablet-Verbindung

Wie erreichen die Zähl-Tablets diesen PC? **Beide Wege lassen sich zusammen
aktivieren** — mindestens einer muss an sein, sonst bleibt der Speichern-Knopf
gesperrt.

- **LAN – lokales Netz** *(voreingestellt an)*: Die Tablets verbinden sich
  direkt im Hallen-WLAN. Schnell und ohne Internet — braucht aber einen
  freigegebenen Port in der Windows-Firewall.
- **Über badhub.de – Cloud** *(voreingestellt aus)*: PC und Tablets verbinden
  sich nur nach außen. Funktioniert auch hinter gesperrten Firmen-Firewalls,
  setzt aber Internet voraus. Näheres: [Cloud-Verbindung](cloud-relay.md).
<!-- Ausgeliefert wird ConnectionMode::Lan. Stuende hier Cloud oder
     LanCloud als #[default], waere der Satz oben falsch — genau dieser
     Fehler stand am 06.09.2026 im Entwurf. -->
<!-- pruef: /#\[default\]\s*\n\s*Lan,/ in src-tauri/src/config.rs -->

### Diagnose

**Diagnose-Logs automatisch an badhub senden.** Ist der Schalter an, wird etwa
alle zehn Minuten die aktuelle Logdatei übertragen. Sie enthält nur technische
Daten, **keine Spielernamen**. Das hilft, einen Fehler nach dem Turnier
nachzuvollziehen.

**Bei einer Neuinstallation ist er an** — der Einrichtungs-Assistent zeigt das
Häkchen gesetzt, du kannst es dort oder hier jederzeit abwählen. Ein Update
ändert daran nichts: Was du einmal eingestellt hast, bleibt bestehen — in beide
Richtungen; eine ältere Installation ohne den Schalter bleibt aus. Details:
[Diagnose-Logs](logging.md).
<!-- pruef: "upload_logs: true" in src-tauri/src/config.rs -->

## Reiter „Spielbetrieb“

Wie Spiele aufs Feld kommen. Speichern ohne Neustart; nur der Meetingpoint startet die Übertragung neu.

### Automatische Feldvergabe

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Automatische Feldvergabe aktivieren** | aus | Freie Felder werden selbst belegt. |
| **Wartezeit, bis ein freies Feld belegt wird (Minuten)** | 1 | `0` = sofort. |
| **Pause nach Spielende je Spieler (Minuten)** | 0 | `0` = es gilt die Pausenregel aus BTP. |
| **Aktive Halle (Tages-Halle, leer = alle)** | leer | Beschränkt die Vergabe auf eine Halle. |

Die drei unteren Felder sind nur sichtbar, wenn die Automatik an ist.
**Gesperrte Felder werden nie automatisch belegt.**

Eine in der Turnierleitungs-Oberfläche gesetzte **Pause** der Automatik
übersteht das Speichern. Schaltest du die Automatik hier **aus**,
ist die Pause damit aufgehoben — nach dem Wiedereinschalten läuft sie sofort
(Details: [Turnierleitungs-Oberfläche im Browser](turnierleitung-web.md)).

Zwei Besonderheiten im Mehr-Hallen-Betrieb:

- **Ohne** gesetzte aktive Halle werden nur Spiele verteilt, die du für die
  jeweilige Halle ausdrücklich „in Vorbereitung" gerufen hast.
- **Mit** gesetzter aktiver Halle ist die automatische Hallen-Vorverteilung
  ausgeschlossen — beides zusammen geht nicht.

### Disziplinen je Halle

*Erscheint erst, wenn mindestens zwei Hallen erkannt wurden oder schon Regeln
bestehen. Die Hallen kommen aus BTP, also erst nach der Verbindung.*

Hier legst du fest, in welcher Halle gespielt wird (seit v0.9.497 neu
gegliedert):

- **Standard-Halle** (oben, Voreinstellung **keine**): gilt für jedes Spiel,
  für das keine eigene Zeile steht. Damit trägst du darunter nur noch die
  **Ausnahmen** ein. Mit Standard-Halle ist **jedes** Spiel fest an seine
  Halle gebunden: Die automatische Hallen-Vorverteilung wirkt dann nicht, und
  ein Spiel lässt sich auch von Hand nicht in eine andere Halle legen. Steht
  dort eine Halle, die BTP nicht kennt (umbenannt?), warnt der Abschnitt —
  sonst würde kein Spiel vergeben.
  <!-- pruef: "Standard-Halle" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
  <!-- pruef: "kennt BTP nicht als Halle" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
  <!-- pruef: "Keine – Spiele ohne Regel überall erlaubt" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
- Je Zeile wählst du aus einer nach Disziplin gegliederten Liste:
  - **„Alle HD – ganze Disziplin"** — alle Konkurrenzen der Disziplin,
  - **„HD-A – ganze Konkurrenz"** — alle Stufen dieser Konkurrenz,
  - **„HD-A · Gruppe A"** — genau diese Stufe. Stufen stehen nur bei
    Konkurrenzen mit mehr als einer Stufe in der Liste.
  <!-- pruef: "ganze Konkurrenz" in src/io/hallenRegeln.mjs -->
- Schon vergebene Einträge sind in der Liste **ausgegraut** („schon
  vergeben"). Eine Zeile mit der Standard-Halle als Halle für eine ganze
  Disziplin bekommt den Hinweis, dass sie nichts ändert.
  <!-- pruef: "(schon vergeben)" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
- Es gilt immer die **genaueste** Angabe: Stufe vor Konkurrenz vor Disziplin
  vor Standard-Halle. Ältere Regeln auf eine Stufe ohne Konkurrenz (aus
  Versionen vor v0.9.497) gelten weiter für diese Stufe in allen
  Konkurrenzen der Disziplin.

Ohne Standard-Halle und ohne Regel gibt es keine Einschränkung. Eine Zeile, in
der die Halle noch auf „Halle wählen …" steht, ist unvollständig und
**verschwindet beim Speichern**. Felder ohne Hallenangabe bleiben immer
erlaubt.

Darunter steht das Häkchen **Spiele mit fester Halle ohne
Vorbereitungs-Aufruf vergeben** (Voreinstellung **aus**).
<!-- pruef: "Spiele mit fester Halle ohne Vorbereitungs-Aufruf vergeben" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
<!-- pruef: "rule_hall_replaces_call: false" in src-tauri/src/config.rs -->

Bei mehreren Hallen ohne aktive Halle vergibt die automatische Feldvergabe ein
Spiel sonst erst, wenn es „in Vorbereitung" für seine Halle gerufen wurde —
die Regel allein reicht nicht. Spielt jede Disziplin fest in einer Halle, setzt
du das Häkchen: Dann belegt die Automatik ein Spiel mit Regel direkt in seiner
Halle, ohne Aufruf. In die andere Halle rutscht es trotzdem nie. Mit
Standard-Halle hat jedes Spiel eine Halle; ohne sie brauchen Spiele ohne Regel
weiterhin einen Aufruf. Ist am Meetingpoint „Automatische
Feldvergabe nur für spielbereite Partien" an, muss die Partie dort weiterhin
bereit gemeldet sein.

### Startzeit-Prognose

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Prognose anzeigen** | **an** | Zeigt geschätzte Startzeiten als „~hh:mm". |
| **Angenommene Spieldauer ohne Messwerte (Minuten)** | 25 | Nur wirksam, solange zu wenige echte Messwerte vorliegen. |

Sobald genügend Spiele gemessen sind, rechnet die Software mit den echten
Zeiten und der eingetragene Wert spielt keine Rolle mehr. Mehr dazu:
[Spielzeiten & Startzeit-Prognose](spielzeiten-prognose.md).

### Aufruf-Timer

Hält fest, wie lange ein Feld schon gerufen ist, und stuft den Aufruf hoch.

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Aufruf-Timer aktivieren** | aus | Schaltet die Stufen 2. und 3. Aufruf ein. |
| **2. Aufruf nach (Minuten)** | 2 | Ab hier gilt der Aufruf als zweiter. |
| **3./letzter Aufruf nach (Minuten)** | 4 | Ab hier als dritter und letzter. |
| **Feld färbt sich rot, wenn nach (Minuten) noch kein Punkt gefallen ist** | 5 | Einfärbung in der **Turnierleitungs-Oberfläche**. |

Die beiden Aufruf-Zeiten sind nur sichtbar, wenn der Timer an ist. **Die rote
Einfärbung steht bewusst außerhalb** — sie wirkt auch ohne Aufruf-Timer.

Sie erscheint in der [Turnierleitungs-Oberfläche im Browser](turnierleitung-web.md),
nicht in der Spielübersicht der Windows-App. Dort bedeutet Rot etwas anderes,
nämlich **Feld gesperrt**.

Trägst du für den 3. Aufruf eine Zeit ein, die **nicht nach** dem 2. liegt,
warnt die Seite und hebt den Wert beim Speichern selbst an. Sobald der erste
Punkt gezählt ist, endet die Stufenzählung.

### Meetingpoint

Gerufene Partien checken sich am Meetingpoint einzeln ein; Details und
Bedienung in [meetingpoint.md](meetingpoint.md). Alles ist ab Werk aus.

Als einziger Abschnitt im Reiter Spielbetrieb speichert der Meetingpoint mit
**Speichern & neu starten**: Tablets und Turnierleitung lesen ihn sofort, die
Feldvergabe erst nach dem Neustart — ohne Neustart arbeiteten beide kurz mit
verschiedenen Einstellungen.

| Einstellung | Standard | Wirkung |
|---|---|---|
| **Meetingpoint verwenden** | aus | Seite `/meetingpoint`, Check-in, Anzeige in TL-Web und Spielübersicht |
| **Schiedsrichter muss für „spielbereit“ eingecheckt sein** | aus | SR zählt mit (die SR-Zuteilung beim Aufruf gilt seit v0.9.359 auch ohne diesen Schalter) |
| **Automatische Feldvergabe nur für spielbereite Partien** | aus | Strikter Modus: nicht gerufene/nicht eingecheckte Spiele bekommen automatisch kein Feld |
| **Partien automatisch zum Meetingpoint rufen** | aus | feste Anzahl je Halle (2) oder nach Restzeit (10 Min., Puffer 1), höchstens 4 je Halle; auf Wunsch nur angesetzte Spiele (Standard: alle) |
| **Warnung, wenn eine Partie nicht vollständig erscheint** | aus, 5 Min. | Marke an der Partie im TL-Web wird orange, nennt die Fehlenden |
| **Fehlende automatisch zum Meetingpoint ansagen (einmal)** | aus, 5 Min. | eine Ansage je Partie mit den Namen der Fehlenden |
| **Anwesenheit zusätzlich am Zähl-Tablet bestätigen lassen** | aus | Knöpfe bei der Seitenwahl am Tablet, nur Anzeige |
| **Zusatz in der Vorbereitungs-Ansage** (Deutsch/Englisch) | „Bitte zum Meetingpoint gehen.“ / „Please proceed to the meeting point.“ | wird bei eingeschaltetem Meetingpoint ans Ende jedes Vorbereitungs-Aufrufs und der Ansage der Fehlenden gesprochen; frei änderbar, leer = kein Zusatz |
<!-- pruef: "Zusatz in der Vorbereitungs-Ansage" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
<!-- pruef: "Bitte zum Meetingpoint gehen." in src-tauri/src/config.rs -->
<!-- pruef: "Anwesenheit zusätzlich am Zähl-Tablet bestätigen lassen" in src/pages/einstellungen/SpielbetriebAbschnitte.tsx -->
<!-- pruef: /missing_warn_enabled: false,\n            missing_warn_minutes: 5,/ in src-tauri/src/config.rs -->

## Reiter „Tablets › Einstellungen“

Der Unterreiter **Einstellungen** der Seite Tablets.

### Tablet-Einstellungs-PIN

**PIN** — **voreingestellt `0000`**, nur Ziffern, höchstens
acht.
<!-- pruef: /"0000"\.to_string\(\)/ in src-tauri/src/config.rs --> Schützt das Zahnrad-Menü am Zähltablett davor, dass jemand aus Versehen
das Feld wechselt. Ein leeres Feld setzt die PIN auf `0000` zurück. Das ist ein
Bedien-Schutz, **keine Gerätesperre** — die macht der Kiosk-Browser, siehe
[Einstellungs-PIN & Kiosk-Sperre](tablet-kiosk.md).

### Zähltafelbediener

**Zähltafelbediener-Warteschlange führen** — **voreingestellt aus**. Ist sie an,
kommt der Verlierer eines regulär beendeten Spiels in die Warteschlange.
**Walkover und Aufgabe erzeugen keinen Eintrag.** Details:
[Zähltafelbediener einteilen](zaehltafelbediener.md).

### Vereine anzeigen

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Vereinsnamen anzeigen** | aus | Verein unter den Spielernamen. |
| **Vereinslogos anzeigen** | aus | Wappen neben den Namen. |

Beides gilt für den **Tablet-Spielzettel**, für alle Tablets gleich, nicht je
Gerät. Die Tablets übernehmen die Änderung mit der nächsten Spielzuweisung.
Die Turnierleitungs-Oberfläche stellt die Vereinsanzeige **je Profil** ein
(dort unter „Profil bearbeiten"), die Monitore über **Vor/Unter dem Namen**
im Reiter Monitore. Ist für einen Verein kein Logo
hinterlegt, bleibt die Zeile schlicht ohne Wappen.

### Ballzähler

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Bälle am Tablet zählen** | aus | Zähler für die verbrauchten Bälle in der Kopfzeile des Zähl-Tablets. Die Zahl geht mit dem Ergebnis nach BTP. |
<!-- pruef: "Bälle am Tablet zählen" in src/pages/einstellungen/TabletAbschnitte.tsx -->
<!-- pruef: /pub shuttle_counter: bool/ in src-tauri/src/config.rs -->

Die Tablets übernehmen die Änderung mit der **nächsten Spielzuweisung**. Ist
der Schalter an, zeigt die Turnierleitungssicht die Zahl an laufenden und
beendeten Spielen, und der Dialog „Ergebnis eintragen" bzw. „Ergebnis
korrigieren" hat ein Feld **Bälle**. Wie am Tablet gezählt wird, steht in
[Das Zähl-Tablet bedienen](tablet-bedienen.md).

### Behandlungspause

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Richtzeit** | 5 Minuten | Nach so vielen Minuten wird die Behandlungsuhr am Zähl-Tablet rot und zeigt „Richtzeit überschritten"; in der Turnierleitungssicht wird das Badge „Behandlung seit …" rot. Einstellbar von 1 bis 30 Minuten. |
<!-- pruef: "Behandlungspause" in src/pages/einstellungen/TabletAbschnitte.tsx -->
<!-- pruef: /RICHTZEIT_STANDARD_S: u32 = 300/ in src-tauri/src/config.rs -->
<!-- pruef: /RICHTZEIT_MIN_S: u32 = 60/ in src-tauri/src/config.rs -->
<!-- pruef: /RICHTZEIT_MAX_S: u32 = 1800/ in src-tauri/src/config.rs -->

Die Richtzeit ist eine **Turnier-Vorgabe, keine Regel**: Die Uhr zählt
weiter, und die Pause endet nur, wenn am Tablet „Weiterspielen" gedrückt wird.
Ein „aus" gibt es nicht — wer die rote Uhr nicht will, stellt 30 Minuten ein.
Die Tablets übernehmen eine Änderung mit der **nächsten Spielzuweisung**; eine
schon laufende Behandlung behält ihre Richtzeit. Die Turnierleitungssicht
rechnet sofort mit dem neuen Wert, deshalb kann ihr Badge in diesem Moment
kurz anders gefärbt sein als die Uhr am Tablet.

## Reiter „Ansagen“

### Ansagen

Ansagen sind **voreingestellt aus**. Solange sie aus sind, zeigt der Reiter
**Ansagen** nur eine kurze Erklärung und **Einschalten**; danach stehen dort
Stimme, Tempo, Gong, Aussprache und Halle. Details:
[Sprachansagen für Feld-Aufrufe](announcements.md). Das **Tempo** gilt seit
v0.9.335 für jede Stimme, auch für Azure. Seit v0.9.336 lässt sich die
Cloud-Stimme dort zwischen **Azure**, **ElevenLabs**, **OpenAI** und
**Gemini** umschalten (Auswahl **Sprachdienst**, wirkt sofort, sobald der
Dienst eingerichtet ist); Details:
[Weitere Sprachdienste](announcements.md#weitere-sprachdienste-elevenlabs-openai-gemini-seit-v09336).
Seit v0.9.496 gibt es dort **OpenAI Realtime (gpt-realtime-2.1-mini)** als
Nachfolger des alten OpenAI-Eintrags, den OpenAI am 06.01.2027 abschaltet —
gleicher Schlüssel, gleiche Stimme; Details:
[Weitere Sprachdienste](announcements.md#weitere-sprachdienste-elevenlabs-openai-gemini-seit-v09336).
Seit v0.9.477 stehen dort zusätzlich Modelle mit „OpenRouter:" davor. Sie
brauchen nur einen **OpenRouter-Schlüssel**; Details:
[Sprachdienste über OpenRouter](announcements.md#sprachdienste-über-openrouter-seit-v09477).
Darunter steht seit v0.9.366 das Häkchen **Ansage in Teilen vertonen (spart
Zeichen)** — **voreingestellt aus**, wirkt sofort. Es vertont Feld,
Disziplin, Runde und Namen einzeln, sodass Wiederholungen nichts mehr kosten;
die Stimme kann zwischen den Teilen leicht anders klingen, deshalb vorher
anhören.
<!-- pruef: "Ansage in Teilen vertonen (spart Zeichen)" in src/components/AnnounceSettings.tsx -->
<!-- pruef: "teile: false" in src-tauri/src/config.rs -->

Das Häkchen **Halle in der Ansage nennen** (seit v0.9.498, **voreingestellt
an**) steuert das „Bitte in Halle 2." im Aufruf in die Vorbereitung und die
Halle im Meetingpoint-Nachruf („Bitte zum Meetingpoint."). Bei zwei Hallen mit
fest verteilten Disziplinen kann es aus; die Feldansage nennt ohnehin keine
Halle. Es gilt je PC: in einem 2-Hallen-Turnier also an jedem Ansage-PC
setzen, auch am Cloud-Slave.
<!-- pruef: "Halle in der Ansage nennen" in src/components/AnnounceSettings.tsx -->
<!-- pruef: "announce_hall_name: true" in src-tauri/src/config.rs -->

Der Schalter wirkt **sofort**, ohne Neustart; eine laufende Ansage wird beim
Ausschalten abgebrochen.

**Audio für Ansage-Seiten erzeugen** — **voreingestellt aus**, auf der Seite
**Ansagen**. Lässt Tablets, Handys oder einen Pi im Browser ansagen
(`/ansage`); unabhängig davon, ob der PC selbst spricht. Mit Azure kostet
jede Ansage, die eine Seite hört, einen Azure-Aufruf. Siehe
[Ansage-Seite im Browser](announcements.md#ansage-seite-im-browser-seit-v09311).
<!-- pruef: "page_audio: false" in src-tauri/src/config.rs -->

**Alter Abspielweg (über das Programmfenster)** — **voreingestellt aus**, in
den Ansage-Einstellungen. Notfall-Schalter seit v0.9.318: Die Ansage läuft
dann wie bis v0.9.317 und folgt einem Wechsel des Ausgabegeräts (Klinke,
USB-Box) nicht mehr von selbst. Befristet. Siehe
[Ausgabegerät](announcements.md#ausgabegerät-seit-v09318).
<!-- pruef: "legacy_output: false" in src-tauri/src/config.rs -->

**Ansage über:** — **voreingestellt Windows-Standard**, auf der Seite
**Ansagen**. Legt seit v0.9.321 ein festes Ausgabegerät für die Ansage fest;
gilt nur für diesen PC. Siehe
[Ausgabegerät](announcements.md#ausgabegerät-seit-v09318).
<!-- pruef: "output_device: String::new()" in src-tauri/src/config.rs -->

## Reiter „Schiedsrichter“

### Schiedsrichter

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Einschalten** (Reiter Schiedsrichter) | aus | Schaltet die Schiedsrichter-Verwaltung frei. |
| **Schiedsrichter automatisch rotieren** | aus | Nächster Einsatz wird selbst vorgeschlagen. |
| **Aufschlagrichter automatisch rotieren** | aus | Dasselbe für Aufschlagrichter. |
| **Einteilungsprinzip** | Abwechselnd | Wie die Automatik SR und AR verteilt (seit v0.9.362, siehe unten). |
<!-- pruef: "abwechselnd" in src-tauri/src/config.rs -->

Die Rotations-Schalter und das Einteilungsprinzip sind nur sichtbar, wenn der
erste Schalter an ist. Bei der Rotation werden übersprungen: wer pausiert, wer
gerade im Einsatz ist, und wer einen Vereins- oder Personenkonflikt mit dem
Spiel hat.

**Einteilungsprinzip:**

- **Abwechselnd** — eine Liste. Der erste Freie wird Schiedsrichter, der
  nächste Aufschlagrichter. Nach dem Spiel rücken beide ans Ende, sodass ein
  Paar beim nächsten Mal meist die Dienste tauscht.
  <!-- pruef: /"Abwechselnd",/ in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->
- **Rollenwechsel** — eine Liste. Jeder bekommt den Dienst, den er im letzten
  Spiel nicht hatte; wer zuletzt Schiedsrichter war, wird Aufschlagrichter.
  <!-- pruef: /"Rollenwechsel",/ in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->
- **Getrennte Listen** — eine eigene Reihenfolge für Schiedsrichter und eine
  für Aufschlagrichter.
  <!-- pruef: /"Getrennte Listen",/ in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->

Wer nur Schiedsrichter oder nur Aufschlagrichter machen darf, stellt man in
der Schiedsrichter-Liste ein („SR und AR", „nur SR", „nur AR"). Die Automatik
hält sich in jedem Prinzip daran; von Hand lässt sich trotzdem einteilen, dann
erscheint eine Warnung („SR: nur AR").

Diese Einstellungen wirken **sofort**, nicht erst beim nächsten Neustart.
Sperrlisten und Reihenfolge gehören zum Turnier, nicht zur Einrichtung, und
stehen deshalb nicht hier. Details:
[Schiedsrichter verwalten](schiedsrichter-management.md).

### Schiedsrichterzettel

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Zettel automatisch drucken** | aus | Druckt den Zettel von allein. |
| **Drucken:** | bei der Feldvergabe | **bei der Feldvergabe**: sobald das Spiel auf einem Feld steht. **schon beim Aufruf in die Vorbereitung**: sobald das Spiel gerufen ist. Ausgegraut, solange der Haken darüber oder „Mit Schiedsrichtern spielen" aus ist. |
| **Drucker** | leer = Windows-Standarddrucker | Zieldrucker für den Zettel. |

<!-- pruef: "Zettel automatisch drucken" in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->
<!-- pruef: "bei der Feldvergabe" in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->
<!-- pruef: "schon beim Aufruf in die Vorbereitung" in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->
<!-- pruef: /#\[default\]\s*#\[serde\(other\)\]\s*Feldvergabe/ in src-tauri/src/config.rs -->

> **Autodruck braucht Schiedsrichter.** Gedruckt wird nur für Spiele, denen ein
> **Schiedsrichter** zugeordnet ist. Ist oben „Mit Schiedsrichtern spielen"
> aus, druckt die Automatik nie. Ein Aufschlagrichter allein genügt nicht.

Die Drucker-Liste ist **zunächst leer** — sie füllt sich erst, wenn du
**Drucker suchen** drückst. Ein bereits eingestellter Drucker bleibt auch dann
wählbar, wenn Windows ihn gerade nicht meldet.

Gedruckt wird **A4 quer**, ohne Dialog, auf dem Rechner, auf dem BTS Light
läuft. Bei der Feldvergabe wird jedes Spiel **genau einmal** gedruckt. Beim
Aufruf kann ein zweiter Zettel kommen: wenn der Schiedsrichter vor der
Feldvergabe wechselt. Ein Neustart druckt nichts nach. Details: [Schiedsrichterzettel drucken](schiedsrichterzettel.md).

## Reiter „Monitore“

### Court-Monitor

Monitore sind **voreingestellt aus**. Solange sie aus sind, zeigen die Reiter
**Monitore** und **Siegerehrung** nur **Einschalten** — der Schalter gilt für
beide. Die Anzeige-Seiten selbst sind **immer** erreichbar; ein bereits
eingerichteter Monitor hört also nicht auf zu arbeiten, wenn der Schalter aus
ist.

Die folgenden Einstellungen stehen im Reiter **Monitore** unter der
Geräteverwaltung, sobald die Monitore an sind.

#### Werbebilder

- **Werbung im Leerlauf anzeigen** *(voreingestellt an)* — ist sie aus, zeigt
  ein freies Feld eine neutrale Leerlauf-Seite statt der Bilder.
- **Werbebild hinzufügen** — JPG, PNG, WEBP oder GIF, **höchstens 8 MB** je
  Bild. Mehrfachauswahl möglich.
- Je Bild: ein **Anzeigename** (höchstens 80 Zeichen; bleibt er leer, trägt das
  Bild keinen Namen — „Werbebild 1", „Werbebild 2" … ist nur der graue
  Platzhalter im Eingabefeld),
  ein Häkchen **Leiste** (kleine Sponsorenleiste neben dem Turnierlogo), ein
  Häkchen **Stream** (das Bild erscheint in der Stream-Werbung für OBS,
  *voreingestellt aus* — ohne Häkchen kommt kein Bild in den Stream), eine
  **Hintergrundfarbe** und ein Häkchen **Feld zeigen** (die Feldbezeichnung
  steht dann auf dem Bild). Eine Vorschau zeigt sofort, wie die Beschriftung
  auf der gewählten Farbe wirkt.
  <!-- pruef: "In der Stream-Werbung (OBS) zeigen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  Das Häkchen **Stream** hängt nicht am Schalter „Werbung im Leerlauf
  anzeigen". Über die Cloud kommt eine Änderung nach spätestens rund einer
  Minute im Stream an.
- Das Papierkorb-Symbol entfernt ein Bild samt seiner Einstellungen.

> Diese Angaben werden **beim Klick beziehungsweise beim Verlassen des Feldes
> sofort gespeichert**.

#### Anzeige

- **Wechsel-Intervall** — Schieberegler von 3 bis 30 Sekunden,
  **voreingestellt 10**.
- Vier Häkchen, **alle voreingestellt an**: **Disziplin in der Kopfzeile**,
  **Runde in der Fußzeile**, **Spielnummer in der Fußzeile**, **Spieldauer in
  der Kopfzeile (Stoppuhr)**.
- **Pausen-Countdown (Retro-Klappanzeige)** *(voreingestellt an)* — erscheint
  am Monitor nur während einer Spielpause.
- **Vor dem Namen** *(voreingestellt Nation (Flagge))* — Nation (Flagge),
  Vereinslogo oder ohne — und **Unter dem Namen** *(voreingestellt ohne)* —
  Vereinsname, Nation (Text) oder ohne. Die Anordnung gilt am Feld-Monitor;
  was kein Platz nutzt, verlässt den Turnier-PC gar nicht erst, auch nicht
  Richtung Tafel, Übersicht und Kombi. Nutzt ein Platz die Nation, zeigen
  Übersicht und Kombi die Flagge.
  <!-- pruef: "Unter dem Namen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: /name_davor: NamenDavor::Flagge/ in src-tauri/src/config.rs -->
  <!-- pruef: /name_darunter: NamenDarunter::Ohne/ in src-tauri/src/config.rs -->
- **Stream-Einblendung: Flagge zeigen** *(voreingestellt an)* und
  **Stream-Einblendung: Verein zeigen** *(voreingestellt aus)* — nur für die
  OBS-Einblendung, unabhängig von den Plätzen am Feld-Monitor.
  <!-- pruef: "Stream-Einblendung: Verein zeigen" in src/pages/einstellungen/MonitorAbschnitt.tsx -->
  <!-- pruef: /stream_nations: true/ in src-tauri/src/config.rs -->

Das Aussehen eines einzelnen Monitors (Standard, International, Riesen-Stand,
Nur Spieler, Hell, Nur Stand) wählt man nicht hier, sondern im Court-Monitor-Panel neben
der Feldzuweisung.

Die Vorschau daneben ändert sich mit den Häkchen. Auch Wechsel-Intervall und
Häkchen speichern sofort (der Regler beim Loslassen) und greifen ohne weiteres
Zutun, die Monitore müssen nicht neu geladen werden. Details:
[Court-Monitor — TV-Anzeige am Spielfeld](court-monitor.md).

## Reiter „Check-In“

### Hallen-Check-In

| Feld | Voreinstellung | Bedeutung |
|---|---|---|
| **Einschalten** (Reiter Check-In) | aus | Spieler bestätigen ihre Anwesenheit über eine Webseite. |
| **Namen in der „Es fehlen noch"-Ansage** | 8 | Wie viele Namen die Ansage vorliest. `0` = nie Namen, nur die Anzahl. |

**Wichtig:** Ohne gültige Turnier-Kennung (Einstellungen › Liveticker-Ziel)
lässt sich der Check-In nicht einschalten; der Reiter bietet dann den Sprung
dorthin an. Die Zahl der Namen steht unter dem Check-In im Abschnitt
**Ansage „Es fehlen noch“**. Details: [Hallen-Check-In](spieler-check-in.md).

## Wartung

Eigener Menüpunkt, nicht Teil der Einstellungen.

**Updates & Logs**

- **Nach Update prüfen** — sucht sofort nach einer neuen Version. Beim
  Programmstart geschieht das ohnehin automatisch; die eigentliche Installation
  läuft über das Banner am oberen Rand.
- **Logs öffnen** — öffnet den Ordner mit den Logdateien im Explorer.
- Darunter steht die installierte Version.

**Master-Identität umziehen**

Damit ziehst du auf einen anderen PC um, ohne alle Tablets, Monitore und fernen
Hallen neu koppeln zu müssen.

- **Identität exportieren** legt eine Datei `bts-light-identitaet.json` an.
  **Passwörter sind darin nicht enthalten** — BTP-Passwort, badhub-Passwort und
  die Schlüssel aller Sprachdienste (Azure, ElevenLabs, OpenAI, Gemini,
  OpenRouter)
  werden entfernt. Trotzdem enthält sie den Kopplungs-Token
  und ist **wie ein Passwort zu behandeln**.
- **Identität importieren** übernimmt eine solche Datei nach einer
  ausdrücklichen Rückfrage. Vorhandene Passwörter auf diesem PC bleiben
  erhalten, wenn die Datei keine mitbringt.

Zwei Dinge sind dabei wichtig: **Der bisherige Master darf danach nicht mehr
laufen** — es darf immer nur einen geben. Und nach dem Import muss BTS Light
**neu gestartet** werden. **Turnierleitungs-Geräte wandern nicht mit** und
müssen am neuen PC neu gekoppelt werden.

## Was hier nicht eingestellt wird

| Wo | Was |
|---|---|
| Reiter **Turnierleitung** | Kopplung der Turnierleitungs-Geräte; Panel-Profile in der Turnierleitungs-Oberfläche selbst |
| Reiter **Monitore** (oben) | Zuweisung der einzelnen Anzeigegeräte zu Feldern |
| **Feldübersicht** / Turnierleitungs-Oberfläche | Feld sperren, Feldvergabe von Hand, Spielreihenfolge |
| Tournament Planner | Auslosungen, Zeitplan, Meldungen — BTS Light ändert daran nichts |
