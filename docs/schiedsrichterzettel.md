# Schiedsrichterzettel drucken

Spezifikation: [features/schiedsrichterzettel-druck.md](features/schiedsrichterzettel-druck.md) ·
[features/schiedsrichterzettel-autodruck.md](features/schiedsrichterzettel-autodruck.md) ·
ADR [0037](adr/0037-zettel-ereignisse-eigener-strom.md) ·
[0038](adr/0038-ereignisse-append-only.md) ·
[0039](adr/0039-zettel-html-im-webview.md) ·
[0042](adr/0042-stiller-druck-ueber-elementliste.md) ·
[0043](adr/0043-zettelblatt-nach-dbv-vorbild.md)

Für jedes mit Tablet gezählte Spiel lässt sich ein ausgefüllter Spielzettel
drucken: Punktverlauf, Aufschlagfolge, Karten, Verletzungen, Unterbrechungen,
Überstimmungen und Zeiten.

Offizielle Turniere laufen weiter über das Original-BTS
([umpire-mode.md](umpire-mode.md)).

## Erfassen (am Zähltablett)

Voraussetzung ist der **Schiri-Modus**: ⚙ → PIN → „Schiri-Modus: an".
Dann erscheint in der Ansage-Leiste der Knopf **„Karte / Verwarnung"**, der
zuerst nach der Art des Vorgangs fragt:

| Vorgang | Spieler nötig |
|---|---|
| Karte / Verwarnung (gelb, rot, schwarz) | ja |
| Behandlung beginnt / endet | nein |
| Unterbrechung | nein |
| Überstimmung | nein |
| Oberschiedsrichter gerufen | nein |

Erfassbar ist all das **auch in den Pausen und vor dem ersten Aufschlag** — dort
passieren die meisten dieser Vorgänge. Das Fenster schließt sich von selbst,
sobald die Pause endet.

**Die rote Karte ist nur wählbar, wenn ihr Punkt auch zählen kann.** In einer
Pause, nach Spielende oder unmittelbar nach dem letzten Punkt (700-ms-Sperre
gegen Doppeleingaben) ist sie ausgegraut. Grund: Sonst würde der Punkt still
verschluckt, die Karte aber trotzdem protokolliert — auf dem Zettel stünde eine
rote Karte ohne den Punkt, den sie erzeugt.

### Korrigieren

Ein **Undo** („↩") nimmt nicht nur den Punkt zurück, sondern auch die Ereignisse,
die danach erfasst wurden.

> **Zurückgenommenes verschwindet nicht.** Es steht auf der Anhangseite des
> Zettels, ausdrücklich als „zurückgenommen" bezeichnet, und fehlt nur im Raster.
> Das ist ehrlicher als spurloses Verschwinden — aber es heißt auch: **eine
> versehentlich vergebene Karte bleibt sichtbar.** Wer das nicht möchte, muss vor
> dem Bestätigen genau hinsehen.

**Ausnahme Behandlung** (ADR [0095](adr/0095-behandlung-als-ereignispaar.md)):
Beginn und Ende einer Behandlung sind Zeit-Tatsachen — sie haben stattgefunden,
auch wenn danach ein Punkt korrigiert wird. Ein Undo nimmt sie deshalb nicht
zurück, sondern **verschiebt** sie an die neue Stelle: Das Original wird
zurückgenommen und mit derselben Uhrzeit am neuen Ballwechsel neu erfasst. Auf
dem Zettel erscheint die Behandlung trotzdem nur einmal, mit der Marke „B" am
richtigen Ballwechsel. Das geschieht nur, wenn der Turnier-PC die
Behandlungs-Darstellung kennt (ab v0.9.416, gemeldet über die Richtzeit im
Spiel-Brief); hinter einem älteren Turnier-PC gilt die Regel von oben. Passt die
Verschiebung nicht mehr unter die Höchstzahl von 64 Ereignissen je Spiel,
bleibt die Behandlung an ihrer alten Stelle stehen.

**Uhrzeit:** Alle Ereignisse tragen die Uhrzeit des Turnier-PCs (dieselbe Uhr wie
die Pausen-Uhr), nicht die des Tablets. So passen Beginn und Ende einer
Behandlung auch dann zusammen, wenn das Tablet dazwischen gewechselt wurde.
Nur wenn die Tablet-Seite mitten in einer Behandlung aktualisiert wird, trägt der
Beginn noch die Tablet-Uhr und das Ende schon die Uhr des Turnier-PCs; weichen
beide um einige Sekunden ab, kann die Dauer dieser einen Behandlung entsprechend
daneben liegen oder als „Dauer —" erscheinen.

### Mannschaften getauscht (seit v0.9.319)

Wurde am Tablet die falsche Mannschaft als „links" aufgestellt und danach mit
**⇄ → „Mannschaften tauschen"** berichtigt, steht auf dem Zettel eine
Protokollzeile **„Mannschaften berichtigt"**. Alles, was davor erfasst wurde
(Aufschlagfolge, Karten), druckt der Zettel bei der **richtigen** Mannschaft —
der Turnier-PC rechnet es beim Lesen um (`tablet/berichtigung.rs`, ADR 0067);
gespeichert bleibt der Bestand unverändert.

- Zweimal berichtigt hebt sich auf; eine zurückgenommene Berichtigung steht
  durchgestrichen im Protokoll und wirkt nicht mehr.
- Im Doppel fragt das Tablet danach die Aufstellung neu ab. Ab diesem
  Ballwechsel rechnet das Raster mit der neuen Aufstellung. **Davor** (und in
  früheren Sätzen) kann der Zettel die beiden Spieler **innerhalb** einer
  Mannschaft vertauscht zeigen — wer damals wo stand, weiß niemand.
- „Seiten tauschen" ändert am Zettel nichts: er kennt nur Mannschaften, keine
  Seiten.

### Gerätewechsel

Übernimmt mitten im Spiel ein anderes Tablet das Feld, gehen **keine Ereignisse
verloren**. Der Turnier-PC hält die Wahrheit; das neue Gerät kann nichts
wegnehmen, was es nicht kennt. Ein Tablet, das offline war, bringt seinen
Rückstand beim Wiederverbinden nach.

### Verbindung weg, während eine Karte gezeigt wird

Fällt die Verbindung zum Turnier-PC aus (auch nur die zwischen Turnier-PC und
Internet, im Cloud-Betrieb), erfasst das Tablet weiter. Die Karte kommt nach,
sobald die Verbindung wieder steht — spätestens mit dem Ergebnis: Das Tablet
gleicht Zettel-Ereignisse und Punktverlauf unmittelbar vor dem Übermitteln und
einmal danach komplett ab, und der Turnier-PC nimmt diesen Abgleich noch **zwei
Minuten nach dem Spielende** an, selbst wenn auf dem Feld schon das nächste
Spiel liegt (seit v0.9.375). Wer den Zettel in dieser Zeit schon gedruckt hat
und eine Karte vermisst: noch einmal drucken. Technik:
[punktverlauf.md](punktverlauf.md) („Nachzügler nach dem Spielende").

## Drucken

**Am Turnier-PC:** In der Feldübersicht am belegten Feld und in der Liste der
abgeschlossenen Spiele steht ein Drucker-Symbol. Über der Liste gibt es
zusätzlich **„Zettel drucken"** für den **Stapeldruck** einer ganzen Runde
(höchstens 40 Spiele je Auftrag).

**Auf der Turnierleitungs-Seite:** im Kebab-Menü der Feldkachel unter
**„🖨 Zettel"**.

Beide zeigen eine Vorschau; **Drucken** öffnet den Druckdialog. „Als PDF
speichern" läuft über den Systemdialog des Druckers — deshalb braucht bts-light
dafür weder eine PDF-Bibliothek noch eine zusätzliche Datei-Berechtigung. Das
Vorschaufenster nutzt die Bildschirmbreite und zeigt ein A4-Blatt quer
(297 mm ≈ 1123 px) ohne seitliches Scrollen, sofern der Monitor es hergibt.

> **Das Dokument verlangt seine Flächen ausdrücklich.** Innenlinien und graue
> Zeilen des Rasters entstehen als Hintergrundfläche, und der WebView lässt
> Hintergründe beim Drucken sonst weg — der Ausdruck käme mit Text und
> Außenrahmen, aber ohne Gitter, während die Vorschau vollständig aussieht.
> Das Blatt-CSS setzt deshalb `print-color-adjust: exact`; ein Test in
> `tablet/scoresheet.rs` hält die Zeile fest.

## Das Blatt

**A4 quer, nach dem Vorbild des DBV-Bogens** — der Bogen, den Schiedsrichter
kennen (ADR [0043](adr/0043-zettelblatt-nach-dbv-vorbild.md)):

- **Sechs Blöcke à 33 Spalten**, vier Zeilen je Block. Die erste Spalte trägt den
  Startstand, die übrigen 32 die Ballwechsel. Ein Satz beginnt immer in einem
  neuen Block und läuft, wenn er länger wird, im nächsten weiter. Reichen sechs
  Blöcke nicht, folgt eine zweite Seite mit verkürztem Kopf.
- **Schmale A/R-Spalte** vor dem Raster: „A" beim Aufschläger, „R" beim
  Rückschläger zu Satzbeginn. Ohne aufgezeichnete Aufschlagfolge bleibt sie leer —
  geraten wird nicht.
- **Im Einzel** stehen die Spieler in Zeile 1 und 3, die anderen beiden bleiben
  frei. Der Bogen hat immer vier Zeilen.
- **Kopf:** links Spiel-Nr., Disziplin (Draw-Name plus Klassen-Kürzel,
  z. B. „Gruppe 3 A"; trägt der Draw die Klasse schon — „HE A", „HD-A" —
  bleibt es dabei), Feld und Datum · Mitte die beiden
  Mannschaftskästen mit den Marken „L" und „R" und dazwischen das Satzergebnis ·
  rechts Schiedsrichter, Aufschlagrichter, Beginn, Ende, Dauer. Oben links steht
  das **Turnierlogo** (sofern hinterlegt) und der Turniername — **kein
  Verbandslogo**, das ist geschützt.
- **Marker in der Zelle** in der gewohnten Konvention: **W** Warnung (gelb),
  **F** Fault (rot), **R** Oberschiedsrichter gerufen, **D** Disqualifikation,
  **B** Behandlung (am Beginn der Verletzungsunterbrechung, ADR
  [0095](adr/0095-behandlung-als-ereignispaar.md)). Eine Zelle trägt **bis zu
  zwei** Marken: die wichtigere rechts oben, die zweite links oben (Rangfolge
  D > F > W > R > B). Eine dritte Marke am selben Ballwechsel steht nur im
  Anhang.
- **B** steht in der Zelle des Ballwechsels, nach dem die Behandlung begann —
  auch im Intervall bei 11. Vor dem ersten Ballwechsel eines Satzes, in der
  Satzpause oder vor/nach dem Spiel gibt es keine Trägerzelle; dann steht sie im
  Anhang unter „Ohne Ballwechsel".
- **Fuß:** Unterschriftszeilen „Schiedsrichter" und „Referee".
- **Vorkommnisse** (Karten, Behandlungen, Rücknahmen) stehen auf einer eigenen
  **Anhangseite** mit Uhrzeit, Satz, Stand und Art — der Bogen selbst hat dafür
  keinen Platz. Ein Spiel ohne Vorkommnisse hat auch keine Anhangseite.
- **Behandlungen** erscheinen dort als zwei Zeilen: „Behandlung Beginn" (mit
  Phase, z. B. „(Intervall)") und „Behandlung Ende (Dauer 4:12)". Die Dauer
  rechnet der Zettel aus den beiden Uhrzeiten; ein Ende schließt immer den
  jüngsten noch offenen Beginn. Fehlt das Ende (Spiel vom Feld, Tablet
  gewechselt), heißt es „— Ende —, Dauer offen". Liegt das Ende vor dem Beginn
  oder über sechs Stunden danach, steht „(Dauer —)" — eine Uhr lag daneben,
  geraten wird nicht. Das gilt auch für alte Einträge aus dem Schiri-Menü.
- **Spieler-Spalte nur, wo eine Person gemeint ist:** Aufschlagfolge, Karten und
  Disqualifikation. Behandlung, Aufgabe, Unterbrechung, Überstimmung und
  Oberschiedsrichter-Ruf bleiben leer — auch bei alten Einträgen, die intern eine
  Mannschaft tragen. Eine Behandlung bei „A1" wäre eine Gesundheitsangabe an der
  womöglich falschen Person.

Das Layout ist eine Elementliste in Millimetern
(ADR [0042](adr/0042-stiller-druck-ueber-elementliste.md)); Breite und Höhe des
Blatts sind Kompilierbedingungen, und Wächter-Tests prüfen zusätzlich am
erzeugten Blatt, dass sich nichts überdeckt und nichts über den Rand läuft.

**Musterblatt ansehen:** `cargo test --lib musterblatt -- --ignored --nocapture`
schreibt `target/musterblatt.html`.

## Vorabzettel (Leerzettel)

Für ein Spiel, das noch aussteht, gibt es den **Vorabzettel**: derselbe Bogen mit
gefülltem Kopf — Turnier, Disziplin, Spielnummer, Namen, Verein, dazu Feld, Halle
und Besetzung, **sofern sie schon feststehen** — und leerem Raster. Er wird von
Hand geführt.

**Steht das Spiel noch auf keinem Feld** (es wartet oder ist in Vorbereitung
gerufen), gilt für den Kopf seit v0.9.372 (ADR 0082):

- **Schiedsrichter und Aufschlagrichter** sind dieselben, die die Warteliste im
  TL-Web und der Meetingpoint zeigen. Hat die Turnierleitung umgeteilt und BTP
  das noch nicht übernommen, steht schon die neue Person auf dem Blatt. Ist
  ausdrücklich „ohne" eingeteilt, bleibt die Zeile leer.
- **Feld** bleibt leer — es steht ja noch nicht fest.
- **Halle**: die Halle aus BTP, sonst die Halle, für die das Spiel gerufen wurde.
- **Datum**: das Druckdatum. Eine Uhrzeit wird nicht eingetragen.

Steht das Spiel schon auf dem Feld, gilt wie bisher die Besetzung aus BTP und
das Datum des Spiels.

Technisch ist das ein eigener Modus, **keine** Änderung des Archivabrufs: Ein
Spiel ohne Aufzeichnung liefert normal weiterhin nichts (404), vorab dagegen ein
vollständiges Blatt. An der Route hängt dafür `?vorab=1`.

**Wo er zu finden ist:**

- **Turnier-PC**, Tab „In Vorbereitung": Spiele anhaken, dann **🖨 Zettel**
  neben „Aufrufen" — ein Blatt je ausgewähltem Spiel, höchstens 40 je Auftrag.
- **TL-Web**, Spielliste: im ⋮-Menü jeder Zeile **Zettel (leer) drucken**. Gedruckt
  wird über das Gerät, auf dem TL-Web läuft.
- **Aus der Vorschau heraus:** Wurde zu einem Spiel nichts gezählt, meldet das
  Fenster „Zu diesem Spiel wurde nichts gezählt" und bietet den Knopf
  **„Leeres Blatt"** an — ein Klick holt denselben Vorabzettel nach. Bewusst
  ein eigener Klick statt eines stillen Rückfalls: Der Nachdruck eines per
  Papier erfassten Spiels soll nicht wie ein gezählter Zettel aussehen.

## Automatisch drucken

Ist im Setup **„Zettel automatisch drucken"** eingeschaltet, geht das Blatt von
selbst an den eingestellten Drucker. **Wann**, legt die Auswahl **„Drucken:"**
darunter fest — **„bei der Feldvergabe"** (Voreinstellung, dieser Abschnitt)
oder **„schon beim Aufruf in die Vorbereitung"** (nächster Abschnitt).
<!-- pruef: "Zettel automatisch drucken" in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->

Bei der Feldvergabe druckt bts-light, sobald ein Spiel

- **auf einem Feld steht** (gleich ob von Hand, über TL-Web oder durch die
  automatische Feldvergabe zugewiesen) **und**
- ihm ein **Schiedsrichter** zugeordnet ist.

Geprüft wird ein **Zustand, kein Moment**: Der Schiedsrichter darf nach der
Feldvergabe dazukommen — durch die Rotation oder von Hand —, dann löst der
nächste Sync-Lauf aus. Umgekehrt genauso. Ein **Aufschlagrichter allein genügt
nicht**; der Zettel gehört dem, der ihn führt.

Vier Dinge, auf die Verlass ist:

- **Höchstens ein Blatt je Spiel.** Ein Feldwechsel oder ein Schiedsrichter-Tausch
  erzeugt keinen zweiten Zettel — Änderungen trägt man von Hand nach. Zwei Zettel
  zum selben Spiel wären am Feld gefährlicher als eine Korrektur mit dem Stift.
- **Ein App-Neustart druckt nichts nach.** Der Vermerk liegt in `gedruckt.json`
  beim Turnier. Ohne ihn sähe der frisch gestartete Host jedes belegte Feld als
  neu zugewiesen — bei zwanzig Feldern zwanzig Blatt.
- **Ein Turnierwechsel beginnt frisch.** Match-IDs gelten nur innerhalb eines
  Turniers.
- **Nur der Turnier-PC druckt.** Ein Ansage-Slave in der zweiten Halle vergibt
  keine Felder und druckt deshalb auch nicht; für Halle 2 richtet man dort einen
  Netzwerkdrucker ein und wählt ihn am Master aus.

**Ohne Schiedsrichterverwaltung bleibt die Automatik stumm.** Ist im Setup „Mit
Schiedsrichtern spielen" aus, kennt bts-light nie einen SR — dann gibt es
bauartbedingt nichts zu drucken. Der Einstellungstext sagt das an Ort und Stelle.

**Wenn der Drucker schweigt**, erscheint app-weit ein gelber Hinweis („Zettel für
Feld 3 …" bzw. „Zettel für Spiel-Nr. 12 …") und der Vorgang steht im Log. Der Druck **wiederholt sich nicht** —
sonst liefe er im Sekundentakt gegen einen ausgeschalteten Drucker. Nach dem
Beheben druckt man den Zettel von Hand nach.

## Schon beim Aufruf drucken

Mit **„Drucken: schon beim Aufruf in die Vorbereitung"** (seit v0.9.373, Spec
[zettel-druck-bei-aufruf](features/zettel-druck-bei-aufruf.md), ADR 0082) kommt
der Zettel, sobald ein Spiel **gerufen** ist — so gehen Spieler und
Schiedsrichter mit dem Blatt zum Feld.
<!-- pruef: "schon beim Aufruf in die Vorbereitung" in src/pages/einstellungen/SchiedsrichterAbschnitte.tsx -->

- **Gerufen** heißt: über „In Vorbereitung" am Turnier-PC, im TL-Web oder von
  der Meetingpoint-Automatik. Eine gelbe Markierung in BTP, die
  Hallen-Vorverteilung oder ein Wunschfeld zählen nicht; ein Aufruf am Slave-PC
  auch nicht.
- Gedruckt wird nur, wenn die **Paarung vollständig** ist und ein
  **Schiedsrichter** feststeht. Fehlt er beim Aufruf, kommt der Zettel, sobald er
  zugeteilt wird — in der Vorbereitung oder erst am Feld.
- Auf dem Blatt steht der Schiedsrichter, den auch Warteliste und Meetingpoint
  zeigen. Das **Feld bleibt leer**, es stehen Halle und Druckdatum drauf.
- Ein Spiel, das **ohne Aufruf** direkt aufs Feld kommt, druckt dort wie bei der
  Feldvergabe.

**Wenn sich der Schiedsrichter ändert**, bevor das Spiel auf dem Feld steht:

- Steht der neue Schiedsrichter **20 Sekunden** unverändert fest, kommt ein
  **neuer Zettel**. Wird schnell hin- und hergeteilt, kommt nur der letzte; geht
  es zurück auf den gedruckten, kommt keiner.
- Kommt das Spiel aufs Feld und pfeift dort ein anderer Schiedsrichter als auf
  dem Blatt, kommt **sofort** ein neuer Zettel, dann mit Feldnummer. bts-light
  wartet dafür ab, bis BTP die Besetzung bestätigt hat.
- Wird der Schiedsrichter **entfernt** (das Spiel kommt auf ein Feld ohne
  Schiedsrichter, der Aufruf wird zurückgenommen, die Turnierleitung nimmt ihn
  heraus), kommt **kein** Zettel, sondern der gelbe Hinweis **„Zettel für
  Spiel-Nr. N ungültig – Schiedsrichter entfernt"**. Den alten Zettel einsammeln.
- Steht das Spiel auf dem Feld, kommt kein weiterer Zettel mehr.

Es gibt nur **einen** gelben Hinweis; kommen mehrere kurz nacheinander, steht
der letzte da, alle anderen im Log. Darum nennt jeder die Spiel-Nr.

**Umschalten mitten im Turnier** erzeugt keinen Schwall: Spiele, die in diesem
Moment schon gerufen sind und einen Schiedsrichter haben, gelten als erledigt
und bekommen auch am Feld keinen Zettel (bei Bedarf von Hand drucken). Gerufene
Spiele ohne Schiedsrichter drucken, sobald einer kommt. Dasselbe gilt, wenn der
Haken eingeschaltet wird, während „schon beim Aufruf" gewählt ist. Zurück auf
„bei der Feldvergabe": Vorab gedruckte Spiele bekommen am Feld keinen zweiten
Zettel.

## Drucker einstellen

Im Setup steht der Abschnitt **Schiedsrichterzettel**:

- **Drucker suchen** listet die im System eingerichteten Drucker auf.
- **Windows-Standarddrucker** ist die Vorgabe; sie bleibt richtig, auch wenn
  sich der Standarddrucker später ändert.
- Ein früher gewählter Drucker, den Windows gerade nicht meldet (aus,
  abgezogen), bleibt wählbar — sonst fiele die Einstellung beim nächsten
  Speichern still auf „Standard" zurück.

Gedruckt wird **ohne Dialog** auf dem Rechner, auf dem BTS Light läuft. Das
Papierformat stellt BTS Light selbst ein: **A4 quer**. Das ist keine Kosmetik —
mit der Treibervorgabe kam im Test US-Letter heraus (279 mm breit), und das
275-mm-Raster hätte rechts seine letzte Spalte verloren.

**Druckprobe ohne Papier:** `cargo test --lib druck_nach_pdf -- --ignored
--nocapture` schickt ein Blatt an „Microsoft Print to PDF" und legt
`target/druckprobe.pdf` ab — derselbe Weg wie zum echten Drucker, nur ohne
Baum.

## Was es *nicht* gibt

- **Keinen ausgefüllten Zettel für Spiele ohne Tablet.** Ein von Hand
  eingetragenes Ergebnis hat keine Datenbasis; ein halb ausgefüllter Bogen wäre
  irreführender als keiner. Was es dafür gibt, ist der Vorabzettel oben — leer
  und ehrlich.
- **Kein nachträgliches Bearbeiten** eines abgeschlossenen Zettels.
- **Keine Aufschlagfolge bei Altbestand.** Spiele, die vor dieser Version gezählt
  wurden, haben kein `serve_start`. Der Zettel fällt dann im Doppel auf zwei
  Zeilen (eine je Mannschaft) zurück und sagt das oben dazu.

## Datenschutz

Der Zettel trägt **Spielernamen** und den **Verein**, sofern BTP ihn kennt — das
ist sein Zweck. Der Verein steht dabei **unabhängig** vom turnierweiten Schalter
„Vereine anzeigen" auf dem Blatt: Der Bogen hat eine vorgedruckte Vereinszeile,
und der Verein steht ohnehin auf Aushang und Meldeliste (ADR 0043). Kein
Geburtsjahr, keine Lizenznummer.

Karten sind personenbezogene Sanktionsdaten und erscheinen **ausschließlich auf
dem Zettel**: nie im Anzeige-Zustand der Turnierleitungs-Seite, nie im
Punktverlauf-Graph, nie im badhub-Push, nie im Liveticker. Ein Wächter-Test
erzwingt das (`sanktionsdaten_erreichen_den_anzeige_zustand_nie`) — es ist keine
Zusage, sondern eine Typ- und Testgrenze.

In den gespeicherten Dateien (`zettel/<slug>.json`) stehen **keine Namen**, nur
Mannschafts- und Spieler-Nummern. Die Namen kommen erst beim Drucken aus dem
BTP-Snapshot.

Der Cloud-Relay **hält keine Zettel vor**. Ist der Turnier-PC getrennt, gibt es
keinen Zettel — und kein zwischengespeichertes Dokument.
