# Ansage-Aufträge in die ferne Halle (Cloud-Slave)

**Status:** freigegeben 27.12.2026 (Kurz-Spec, Schnellumsetzung vor dem
Zwei-Hallen-Turnier in Potsdam am 02./03.01.2027).
**Bezug:** [announcements.md](../announcements.md) („Grenzen"),
[master-slave.md](../master-slave.md), [multi-hall.md](../multi-hall.md),
[cloud-relay.md](../cloud-relay.md).

## Problem

Eine Turnierleitung, zwei Hallen, und die Zweithalle hat **kein Netz zum
Turnier-PC**. Ihre Ansagen spricht ein Cloud-Ansage-Slave. Er bekommt heute
über das Relay nur zwei Dinge: neue Feldbelegungen (spricht er selbst) und
Freitexte.

Alles, was die Turnierleitung im TL-Web oder am Desktop **auslöst**, kommt
dort nicht an. Der Turnier-PC legt dafür einen **Ansage-Auftrag** ab
(`AnnounceJob`), und den holen nur Geräte im Hallennetz ab. Konkret fehlen in
der fernen Halle:

- Feld erneut aufrufen (2./3. Aufruf, je Partei),
- „Bitte mit dem Spielen beginnen",
- Bedienung nachrufen,
- Besetzung (SR/AR) ansagen,
- Vorbereitungs-Nachruf,
- der **erste** Vorbereitungs-Aufruf und die Aufrufe der Meetingpoint-Automatik,
- der Meetingpoint-Nachruf an Fehlende.

Das TL-Web meldet dann ehrlich „In Halle X ist kein Ansage-Gerät verbunden".
Die Turnierleitung kann in der Zweithalle also nicht rufen, obwohl ein
Ansage-Rechner dort steht.

## Ziel

Jeder Ansage-Auftrag einer Halle erklingt in **dieser** Halle, gleich ob ihr
Ansage-Gerät im Hallennetz oder über die Cloud angebunden ist. Ausgelöst wird
wie bisher: TL-Web (Gerät in Haupt- **oder** Zweithalle, LAN oder Cloud) oder
Desktop am Turnier-PC.

## Entscheidungen

1. **Derselbe Weg wie der Freitext.** Der Master schickt jeden neuen Auftrag
   als `HostFrame::AnnounceJob` an das Relay (2-s-Takt, nur neue, nach
   Laufnummer). Das Relay hält die Aufträge im RAM und gibt sie mit
   `GET /{ns}/info/announce/state?jobs_since=…` hallengefiltert an den
   Slave. Kein neuer Endpunkt, kein Rückkanal.
2. **Rumpf bleibt opak.** Das Relay liest nur Laufnummer, Halle und Alter. Die
   Ansageart und ihre Felder reicht es unverändert durch. Eine neue Ansageart
   braucht damit **keinen** Relay-Deploy, und ein älterer Slave überspringt
   eine unbekannte Art (wie im LAN, `announce_jobs_aus_json`).
3. **Verfall nach Relay-Uhr.** Der Master schickt das **Alter** des Auftrags
   mit, nicht seinen Zeitstempel. Das Relay rechnet den Verfall (60 s, wie am
   Turnier-PC) mit der eigenen Uhr. Eine falsch gehende Uhr am Turnier-PC
   kann so weder alles sofort verfallen lassen noch Altes wieder aufleben.
4. **Ohne `court_assigned`.** Die Erst-Ansage einer neuen Feldbelegung
   erkennt der Cloud-Slave weiter selbst. Sie mitzuschicken hieße, jeden
   Aufruf doppelt zu sprechen (dieselbe Regel wie beim LAN-Slave ohne
   `?auto=1`).
5. **Namen frisch beim Slave.** Der Auftrag trägt keine Namen (Struktur
   statt Text). Der Slave löst ihn gegen den Stand auf, den er ohnehin vom
   Relay bekommt: Felder (`courts`) und gerufene Spiele (`prepared`). Steht
   dort inzwischen ein anderes Spiel, schweigt er, genau wie am Turnier-PC.
6. **Reihenfolge sichern.** Ein Vorbereitungs-Auftrag kann eintreffen, bevor
   die Liste der gerufenen Spiele beim Relay aktualisiert ist (sie lief bisher
   im 30-s-Takt). Der Master schickt deshalb die gerufenen Spiele **vor**
   jedem Vorbereitungs-Auftrag mit, falls sie sich geändert haben. Zusätzlich
   wartet der Slave bis zu 10 s auf einen noch nicht auflösbaren Auftrag.
7. **Meetingpoint-Satz reist mit.** Den Zusatz „Bitte zum Meetingpoint
   gehen." kennt nur der Turnier-PC. Er hängt ihn an Vorbereitungs-Aufträge
   an (`meetingpointAnsage`), damit die ferne Halle denselben Satz spricht.
8. **Ehrliche Rückmeldung.** Ein Cloud-Slave, der Aufträge abholt **und**
   Ansagen eingeschaltet hat, meldet das beim Abruf (`ansage=1`). Das Relay
   führt es in der Slave-Liste (`SlaveInfo.ansage`). Der Master fragt die
   Liste alle 10 s ab, und ein solcher Slave zählt als Ansage-Gerät seiner
   Halle (`has_announce_listener`). Ein älterer Slave meldet es nie und zählt
   deshalb zu Recht nicht. Er spricht die Aufträge ja nicht.
9. **Bestandsaufnahme beim Start** wie überall: Was beim ersten Abruf schon
   beim Relay liegt, wird nicht nachträglich gesprochen. Dasselbe gilt nach
   einem Wechsel der Ansage-Halle und solange Ansagen aus sind.

## Grenzen (bewusst)

- Fällt die Internetverbindung des Masters oder des Slaves aus, gehen die
  Aufträge dieser Zeit verloren (Verfall 60 s). Ein Aufruf eine Minute
  später wäre ohnehin falsch.
- Das Relay hält höchstens 64 Aufträge je Namespace, jeder höchstens 4 KiB.
- Die K.-o.-Runde („Viertelfinale") fehlt in Feld-Aufrufen der fernen Halle,
  wie schon bei ihren Erst-Ansagen: Der `MatchBrief` trägt keine Runde.
- **Zuhörer-Meldung hinkt nach:** Fällt der Slave aus, gilt er am Master noch
  bis zu etwa 50 s als Ansage-Gerät (Relay 12 s „online", Abfrage alle 10 s,
  Frist 30 s). In dieser Zeit fehlt die Warnung im TL-Web. „Ansagen an" heißt
  außerdem nur: eingeschaltet — ob der Lautsprecher wirklich klingt, weiß
  der Slave nicht.
- **Uhrsprung am Turnier-PC:** Die Laufnummern hängen an seiner Uhr. Springt
  sie nach einem Neustart um Minuten zurück, schweigt ein durchlaufender
  Slave, bis die neuen Nummern seinen Stand überholt haben. Abhilfe: den
  Slave neu starten.

## Nachtrag aus dem Review (27.12.2026)

- Zwei Abrufe mit demselben Cursor (langsame Leitung) hätten einen Auftrag
  doppelt sprechen lassen. Jetzt gilt nur, was über dem bisherigen Cursor
  liegt, und es ist höchstens ein Abruf zur Zeit unterwegs.
- Das Relay filterte Felder und gerufene Spiele exakt nach dem Hallennamen,
  die Aufträge aber ohne Groß-/Kleinschreibung (`halle_passt`). Jetzt gilt
  überall `halle_passt`.

## Deploy-Reihenfolge

Relay **vor** Client (automatisch beim Merge nach `main`). Ein altes Relay
verwirft den unbekannten Frame, dann bleibt es beim heutigen Verhalten. Ein
alter Slave an neuem Relay bekommt keine Aufträge (er fragt nicht mit
`jobs_since`).

## Akzeptanz

- [ ] TL-Web „Feld erneut aufrufen" für ein Feld der Zweithalle erklingt am
      Cloud-Slave der Zweithalle, nicht am Master (Master auf Haupthalle).
- [ ] Dasselbe für „Bitte mit dem Spielen beginnen", „Bedienung nachrufen",
      „SR/AR ansagen", Vorbereitungs-Aufruf, -Nachruf und Meetingpoint-Aufruf.
- [ ] Ein Aufruf für die Haupthalle erklingt nicht am Slave der Zweithalle.
- [ ] Nach Slave-Neustart wird nichts aus der letzten Minute nachgesprochen.
- [ ] Mit verbundenem Slave (Ansagen an) meldet das TL-Web für die Zweithalle
      **keine** Warnung „kein Ansage-Gerät", mit ausgeschalteten Ansagen am
      Slave schon.
- [ ] Rust-Tests: Serde-Roundtrip des Wire-Typs, Relay-Hallenfilter + Verfall
      nach Alter + Deckel, Host-Auswahl (ohne `court_assigned`, ohne
      Zuhörer-Meldung), Slave-Umwandlung.
