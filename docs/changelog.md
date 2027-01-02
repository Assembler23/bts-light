# Änderungsverlauf

Pro veröffentlichter Version die wesentlichen Änderungen. Die Versionen
werden über das Auto-Update (badhub.de) ausgeliefert; Tablet-Änderungen
erreichen den Cloud-Modus zusätzlich sofort über den Relay-Redeploy.


## v0.9.500

- **KI-Stimme fällt seltener aus** – bei wackligem Internet sprach oft die Windows-Stimme, obwohl der Sprachdienst
  erreichbar war. bts-light wartet jetzt 3 statt 1,5 Sekunden auf die Verbindung und versucht es danach sofort noch
  einmal. Bei einem echten Ausfall dauert es dafür vor der ersten Ansage bis zu 8 Sekunden; alle weiteren kommen
  wie bisher sofort von der Windows-Stimme.
- **OpenAI Realtime** – das Programmfenster brach eine Ansage nach 4,5 Sekunden ab, obwohl 10 erlaubt sind. Behoben.
  Zur Erinnerung: Das alte OpenAI-Modell endet am 06.01.2027, danach unter Ansagen „OpenAI Realtime“ wählen.

## v0.9.499

**Nur zwischen zwei Turnieren einspielen, und zwar auf Turnier-PC und Slave-PC.**

- **Ferne Halle: Kiosk-Tablets gehen ohne Handgriff** – der Slave-PC verbindet Tablets und Monitore seiner Halle jetzt
  von sich aus selbst. Bisher zeigten die Felder der Feldwahl auf badhub.de, und die Kiosk-App ließ den Tipp darauf
  stumm ins Leere laufen. Bestehende Slave-PCs stellen sich beim ersten Start um. Der Slave-PC muss dann durchlaufen;
  abschaltbar unter Einstellungen → Rolle dieses PCs.
- **Monitore am Slave-PC zuordnen** – neu auf seinem Dashboard: **Monitore dieser Halle** mit Feld, Zähltafel, Kombi,
  Court-Übersicht, In Vorbereitung und Werbung, dazu Identifizieren und Neu laden. Der Turnier-PC prüft und speichert.
- **Kombi in der fernen Halle auch nebeneinander** – die Ausrichtung kommt jetzt dort an.
- **Zähltafel und „Mehr → Anzeige“** funktionieren in der fernen Halle auch über den Slave-PC.

## v0.9.498

- **Ansage: Halle abschaltbar** – neues Häkchen **Halle in der Ansage nennen** auf der Seite Ansagen
  (voreingestellt an). Aus, fällt „Bitte in Halle 2.“ beim Aufruf in die Vorbereitung weg, und der
  Meetingpoint-Nachruf sagt nur „Bitte zum Meetingpoint.“ Gedacht für zwei Hallen mit fest verteilten
  Disziplinen. Gilt je PC, also an jedem Ansage-PC einzeln setzen.
- **Felderübersicht: Spalte „Halle“ zeigt den Spielort aus BTP** – in der Tabelle „Nicht zugewiesene Spiele“ stand
  bisher nur die Halle aus „Disziplinen je Halle“; Spiele, deren Spielort in BTP gesetzt ist, zeigten „—“, obwohl die
  Feldvergabe sie richtig in ihre Halle legt. Jetzt steht dort dieselbe Halle, die auch die Vergabe benutzt. Dazu
  behoben: Die Vorab-Prüfung beim Ziehen auf ein Feld kannte Standard-Halle und Konkurrenz-Regeln aus v0.9.497 noch
  nicht (der Kern wies falsche Felder trotzdem ab).

## v0.9.497

- **Disziplinen je Halle übersichtlicher** – die Auswahl ist nach Disziplin gegliedert und sagt, was gemeint ist:
  „Alle HD – ganze Disziplin“, „HD-A – ganze Konkurrenz“ oder „HD-A · Gruppe A“ (genau diese Stufe; gleichnamige
  Gruppen anderer Konkurrenzen bleiben unberührt). Schon vergebene Einträge sind ausgegraut.
- **Standard-Halle** – neue Auswahl oben: Sie gilt für jedes Spiel ohne eigene Regel, darunter stehen nur noch die
  Ausnahmen. Voreinstellung „Keine“, bestehende Regeln wirken unverändert.

## v0.9.496

- **Ansage: OpenAI Realtime als Nachfolger** – OpenAI schaltet `gpt-4o-mini-tts` am 06.01.2027 ab. Neu in der
  Auswahl **Sprachdienst**: „OpenAI Realtime (gpt-realtime-2.1-mini)“ mit demselben Schlüssel und derselben Stimme.
  Der bisherige OpenAI-Eintrag bleibt bis zur Abschaltung daneben, damit man zurückschalten kann. Das Realtime-Modell
  liest nicht garantiert wörtlich; die App prüft das Transkript, erzeugt bei Abweichung einmal neu und lässt sonst
  für diese Ansage die Ersatzstimme sprechen. Neue Stimmen in der Liste: Marin und Cedar.

## v0.9.495

- **Kiosk-App: Helligkeit wählbar** – im Kiosk-Menü (drei Finger, PIN) gibt es jetzt „Helligkeit“ mit Dunkel
  (20 %), Normal (30 %) und Hell (60 %). Das Tablet merkt sich die Wahl. **Neuer Standard ist Dunkel (20 %)** statt
  bisher fest 30 %, damit der Akku länger hält.
- **Kiosk-App: „Punkt zurück“ nicht mehr abgeschnitten** – nach PIN-Eingabe, Kiosk-Menü oder dem Fixieren
  beim Start konnte die Android-Leiste unten stehen bleiben und die Schaltfläche verdecken. Die App blendet sie jetzt wieder aus; bleibt
  sie doch einmal stehen, rückt die Seite darüber.
- Beides kommt mit der **Tablet-App**, nicht über das Auto-Update des Turnier-PCs: Die neue APK muss einmal auf
  jedes Tablet.

## v0.9.494

- **Turnierkern 0.29.0** – gleiche Version wie badhub. Neu im Kern: Im Schleifchenturnier mit Spielstärke spielt
  stark möglichst mit schwach; bisher konnten zwei Starke gegen zwei Starke gelost werden.
- **BTP-Turniere** bleiben unverändert.

## v0.9.493

- **Feste Halle ohne Vorbereitungs-Aufruf** – neues Häkchen unter „Disziplinen je Halle“: Spielt jede Disziplin
  fest in einer Halle, vergibt die automatische Feldvergabe ein Spiel direkt in seiner Halle, ohne dass es vorher
  „in Vorbereitung“ gerufen werden muss. Standard aus; ohne Häkchen bleibt der Aufruf wie bisher Pflicht. In die
  andere Halle rutscht ein Spiel weiterhin nie.

## v0.9.492

- **Aufrufe der Turnierleitung jetzt auch in der fernen Halle** (Spec `ansage-ferne-halle`) – ein Ansage-PC, der
  über die Cloud an den Turnier-PC gekoppelt ist (kein gemeinsames Netz), spricht jetzt alle Aufrufe seiner Halle:
  Feld erneut aufrufen, „Bitte mit dem Spielen beginnen“, Bedienung nachrufen, SR/AR ansagen, Vorbereitungs-Aufruf
  und -Nachruf sowie die Aufrufe des Meetingpoints. Gedrückt wird wie gewohnt im Turnierleitungs-Web, aus jeder
  Halle. Das TL-Web meldet „kein Ansage-Gerät“ nur noch, wenn dort wirklich keins spricht. Turnier-PC **und**
  Ansage-PC brauchen diese Version.

## v0.9.491

- **Sicherheits-Update der Abhängigkeiten** – cookie 0.18.3 (über Tauri; CVE-2026-140014: Nonces privater
  Cookies konnten sich in geforkten Prozessen wiederholen). Die betroffene Funktion (Feature `private`) ist in
  bts-light gar nicht eingebaut; das Update schließt den Hinweis trotzdem. Für Nutzer ändert sich nichts.

## v0.9.490

- **Liveticker-Ziel als Aufklappliste mit Verbandslogo** – statt elf Kacheln untereinander eine Liste mit den
  Logos der Verbände (von badhub.de, eingebaut, auch ohne Internet), „Anderes Turnier (manuell)“ ganz unten,
  bedienbar mit Pfeiltasten. Der Knopf „Code“ steht einmal neben der Liste. Neu in der Liste: **BrBV – Bremer
  Badminton-Verband** (damit stehen dieselben Verbände zur Wahl wie auf badhub).
- **Assistent: „Nur speichern, Liveticker noch nicht starten“** – im letzten Schritt neben „Speichern & Liveticker
  starten“. Läuft die Übertragung schon, heißt der Knopf „Speichern & neu starten“. Eine Fehlermeldung nach dem
  Speichern sagt jetzt richtig, ob das Speichern oder nur der Start der Übertragung scheiterte.
## v0.9.489

- **Einrichtungsassistent** (Spec `einstellungen-entschlacken`, ADR 0111) – der erste Start führt in höchstens
  fünf Schritten: Was für ein Turnier? (Vorlage, „Ohne Vorlage“ oder „Zusätzlicher Ansage-PC“) → Turnierquelle →
  Liveticker → Tablets → Zusammenfassung mit der Vorschau der Vorlage. Fehlt nur die Turnier-Kennung, öffnet er
  direkt beim Liveticker-Schritt. Unter Einstellungen lässt er sich mit „Einrichtungsassistent starten“ erneut
  öffnen (Werte vorausgefüllt, „Ohne Vorlage“ vorgewählt, Abbrechen möglich). Der Ansage-PC-Weg schaltet die
  Ansagen ein, ohne Vorlagen.
## v0.9.488

- **Vorlagen für typische Turniere** (Spec `einstellungen-entschlacken`, ADR 0111) – oben unter Einstellungen:
  **Zähl-Tablets**, **Zähl-Tablets und Ansage**, **Großes Turnier** und (bei Quelle Punktspiel) **Punktspiel**.
  Eine Vorlage schaltet zehn Funktionen auf einmal ein und aus; eine Vorschau zeigt vorher jede Änderung,
  Ausgeschaltetes rot, und warnt bei laufendem Turnier. Zugänge und Detailwerte bleiben unberührt; der
  Zettel-Autodruck bleibt ohne gewählten Drucker aus. Am Ansage-PC gibt es keine Vorlagen.

## v0.9.487

- **Einstellungen wohnen beim Reiter ihrer Funktion** (Spec `einstellungen-entschlacken`, ADR 0111) – unter
  „Einstellungen“ steht nur noch, was das ganze Programm betrifft (Rolle dieses PCs, Liveticker-Ziel,
  Turnierlogo, Turnierquelle, BTP, TP-Datei, Tablet-Verbindung, Diagnose). Feldvergabe, Disziplinen je Halle,
  Prognose, Aufruf-Timer und Meetingpoint stehen im neuen Reiter **Spielbetrieb**; PIN, Zähltafelbediener,
  Vereine, Ballzähler und Behandlungspause unter **Tablets › Einstellungen**; Rotation und Zettel-Druck unter
  **Schiedsrichter**; die Monitor-Einstellungen unter **Monitore**.
- **Kein Reiter mehr ausgegraut** – ist Ansagen, Schiedsrichter, Monitore/Siegerehrung oder Check-In aus,
  zeigt der Reiter eine kurze Erklärung und „Einschalten“. Der Check-In lässt sich ohne Turnier-Kennung nicht
  einschalten; der Reiter springt dann zum Liveticker-Ziel.
- **Speichern ohne Neustart** – Häkchen in den Reitern speichern sofort, Zahl- und Textfelder per Knopf je
  Abschnitt; die Übertragung läuft dabei weiter. Nur der Meetingpoint speichert mit Neustart. Wer einen Reiter
  mit ungespeicherten Eingaben verlässt, wird gefragt.
- **Suche und Wegweiser** – ein Suchfeld oben unter Einstellungen findet jede Einstellung in allen Reitern
  und springt hin; „Neu sortiert“ zeigt für eine Übergangszeit, wohin die früheren Abschnitte gezogen sind.

## v0.9.486

- **Einstellungen: Grundlage für die Reiter** (Spec `einstellungen-entschlacken`, ADR 0111, ohne sichtbare
  Änderung) – der Kern kann jetzt einzelne Teile der Einstellungen schreiben, ohne die Übertragung neu zu
  starten (`config_teile_setzen`). Damit solche Änderungen trotzdem wirken, holt die laufende Übertragung
  Feldvergabe, Autodruck, Zähltafelbediener, Prognose, Check-In, Disziplinen je Halle, Aufruf-Timer und den
  Schalter der Turnierleitungs-Oberfläche in jedem Durchlauf neu aus den Einstellungen.

## v0.9.485

- **Aufruf-Automatik: nur angesetzte Spiele** – neues Häkchen „Nur angesetzte Spiele automatisch rufen“ bei
  der Aufruf-Automatik des Meetingpoints. Ist es gesetzt, ruft die Automatik nur Spiele, die in BTP eine
  geplante Zeit haben; Spiele ohne Ansetzung bleiben für den Aufruf von Hand. Standard: aus.

## v0.9.484

- **Check-In-Kachel in der Kiosk-App** – die Kiosk-App auf den Fire-Tablets lässt jetzt genau die
  badhub-Hallenansicht des Check-Ins durch; die Kachel „Check-In“ erscheint dort ab dieser App-Version.
  Zurück zur Feldwahl über das versteckte Menü (drei Finger halten, PIN) → „Zurück zur Feldwahl“. Fällt das
  Tablet nach einem WLAN-Aussetzer auf die Feldwahl zurück, bringt der Knopf „Zurück zum Check-In“ ohne PIN
  wieder hin. Die Tablets brauchen die neue APK.

## v0.9.483

- **Check-In-Kachel in der Feldwahl** – ist der Hallen-Check-In eingerichtet, zeigt die Feldwahl der Tablets
  (`/felder`) eine Kachel „Check-In“. Sie öffnet die badhub-Hallenansicht, an der sich die Spieler selbst
  anmelden — ein Tablet ersetzt so den Touch-Monitor. Braucht Internet; in der Kiosk-App ausgeblendet, weil
  die App nur den Turnier-PC erreicht.

## v0.9.482

- **BTP nur lesen** – neuer Haken im Setup (Abschnitt BTP-Verbindung) für Turniere, in denen ein anderes
  Programm die Ergebnisse in BTP einträgt. bts-light liest BTP dann nur und schickt den Stand an den
  badhub-Liveticker; nach BTP geht nichts mehr – keine Feldvergabe, keine Schiedsrichter, keine
  Aufrufmarke, kein Nachschub. Ergebnisse von Tablets und aus dem TL-Web werden mit einem Hinweis
  abgelehnt. Das Dashboard zeigt „BTP nur lesen“. Standard: aus.

## v0.9.481

- **Turnierkern 0.28.0** – gleiche Version wie badhub. Neu im Kern: Im Schleifchenturnier lässt sich die nächste
  Runde schon auslosen, während die laufende noch gespielt wird (höchstens zwei Runden zugleich offen). Sind
  Felder frei, muss niemand auf die letzten Spiele warten.
- **Aufruf bei badhub-Turnieren** – ein Spiel der vorab gelosten Runde kommt erst aufs Feld, wenn alle vier frei
  sind. Die Automatik überspringt es bis dahin wie jedes Spiel mit belegten Personen; von Hand lehnt der Kern den
  Aufruf mit Hinweis ab.
- **Ergebnisse im Schleifchenturnier** lassen sich jetzt in jeder Runde korrigieren, nicht nur in der letzten.
- **BTP-Turniere** bleiben unverändert.

## v0.9.480

- **Turnierkern 0.27.0** – gleiche Version wie badhub. Neu im Kern: Feldnamen und Hallennamen, geplante
  Feldsperren, Zeitfenster und Hallen je Konkurrenz, Wegezeit zwischen Orten, Abwesenheiten, Schieben mit
  Nachrücken und Zusammenschieben im Zeitplan (badhub ADR-0105).
- **Feld sperren bei badhub-Turnieren** – „Feld sperren“ in der Turnierleitung (und im Setup) wird bei einem
  badhub-Turnier zum Kernbefehl `feld_sperren` und steht damit im Protokoll: badhub sieht die Sperre, sie
  übersteht Neustart und Standby-Übernahme. Im Zeitplan geplante Sperren (z. B. „Siegerehrung“) werden zur
  Zeit automatisch aktiv und danach wieder frei; die Automatik lässt solche Felder aus, das Feld zeigt
  „gesperrt · Siegerehrung bis 13:00“. Freigeben während einer geplanten Sperre hebt sie bis zu ihrem Ende auf.
- **Eigene Feldnamen** – benennt badhub Felder („Center Court“) oder Hallen um, erscheinen diese Namen auch hier.
- **BTP-Turniere** bleiben unverändert (lokale Sperrliste wie bisher).

## v0.9.479

- **Turnierkern 0.26.0** – gleiche Version wie badhub. Neu ist dort das Unentschieden beim Spiel nach Zeit
  (nur in Gruppe, Schweizer System und Schleifchenturnier); ein solches Spiel erscheint als beendet ohne Sieger.
- **Timer auf allen Anzeigen** – der Timer eines badhub-Turniers („Spiel nach Zeit“) steht jetzt auch
  auf der Zähltafel, in der Court-Übersicht (Kopfleiste) und auf der Kombi-Anzeige, mit denselben
  Farben wie am Feldmonitor (letzte Minute gelb, „Angehalten“, blinkendes „Abpfiff“). Monitore über
  die Cloud zeigen ihn ebenfalls; dafür muss der Relay neu ausgerollt werden.
- **Signalton zum Timer** – auf Wunsch je Monitor: zwei kurze Töne bei noch einer Minute, drei lange
  beim Abpfiff. Standardmäßig aus; eingeschaltet mit `?timerton=1` an der Monitor-Adresse, das Gerät
  merkt es sich. Bei BTP-Turnieren ändert sich nichts.

## v0.9.478

- **Sicherheits-Updates der Abhängigkeiten** – rustls 0.23.46 (TLS-Bibliothek, vier Hinweise), quinn-proto
  0.11.18 und serde_with 3.21.0. Jeweils die kleinste abgesicherte Version. Für Nutzer
  ändert sich nichts. glib (nur Linux-Build, nicht im Windows-Installer) bleibt, bis Tauri es anhebt.

## v0.9.477

- **Sprachdienste über OpenRouter** – auf der Seite Ansagen gibt es zusätzlich Einträge mit „OpenRouter:"
  davor: ElevenLabs v2/v3/v4/Flash, Gemini 3.8 Flash/Flash-Lite und neu Microsoft MAI-Voice 2.1 mit
  deutschen Stimmen. Alle brauchen nur **einen** OpenRouter-Schlüssel, und die Kosten laufen gesammelt im
  OpenRouter-Konto auf. „Dienste prüfen" zeigt die Antwortzeit je Modell, zum Vergleich mit dem direkten
  Zugang. Die bisherigen Dienste und Schlüssel bleiben unverändert. Für ferne Hallen muss der Relay
  neu ausgerollt werden.

## v0.9.476

- **Mehrere Punktspiele in einer Halle (Hallenspieltag)** – legt ein Verein in Mein Badhub mehrere Heimspiele
  desselben Tages zu einem Hallenspieltag zusammen, zählt **ein** bts-light alle: ein Kopplungscode, dieselben
  Tablets, eine Turnierleitung. Jede Begegnung hat ihre festen Felder (z. B. 1–2 und 3–4); die Felder heißen wie in
  der Halle, und ein Spiel lässt sich nur auf die Felder seiner Begegnung rufen. Monitore und Übersicht zeigen die
  Begegnung wie eine Halle, die Spiele heißen „Heim 3 1.HD“. Neue Ansichten unter Court-Monitore, Gruppe
  „Hallenspieltag“: eine bestimmte Begegnung (`/info/begegnung/2`), **zwei Begegnungen nebeneinander**
  (`/info/begegnungen/1,2`) und **alle Begegnungen kompakt** (`/info/spieltag`). Läuft im Hallennetz und über die
  Cloud, mit und ohne Windows-PC. Ein einzelnes Punktspiel und alle Turniere laufen wie bisher.

## v0.9.475

- **Monitoransicht „Begegnung“ für Punktspiele** – ein TV zeigt die ganze Begegnung: im Kopf die
  Vereinslogos von Heim und Gast, die Mannschaftsnamen und groß der Gesamtstand in Spielen, darunter
  alle Spiele mit Spielern, Sätzen und Zustand (offen, läuft auf Feld n, beendet). Laufende Spiele
  zeigen den Stand vom Tablet. Zuweisen unter Court-Monitore als „Begegnung (Punktspiel)“ oder die
  Adresse `/info/begegnung` direkt am TV öffnen. Läuft im Hallennetz und über die Cloud, also auch
  beim Punktspiel ohne Windows-PC. Hat ein Verein kein Logo, stehen seine Initialen in einer Kachel.
  Bei Turnieren ändert sich nichts.

## v0.9.474

- **Timer auf den Feldmonitoren** – läuft bei einem badhub-Turnier der Timer für alle Felder
  („Spiel nach Zeit“), zeigen die Feldmonitore die Restzeit: im Spielkopf neben der Feldnummer,
  ohne Spiel auf dem Feld groß unten im Bild. Die letzte Minute ist gelb, angehalten steht
  „Angehalten“ daneben, nach Ablauf blinkt „Abpfiff“. Gestartet und angehalten wird der Timer
  wie bisher in badhub unter „Spiele → Timer“. Voraussetzung: der Turnier-PC steuert das Turnier
  (Lease) und die Monitore hängen im Hallennetz – Monitore über die Cloud zeigen den Timer noch
  nicht. Bei BTP-Turnieren ändert sich nichts.

## v0.9.473

- **Turnierkern 0.25.0** – gleiche Version wie badhub. Neu ist dort das Schleifchenturnier:
  alle melden einzeln, jede Runde lost badhub neue Doppel. bts-light zeigt bei solchen
  Spielen beide Personen je Seite auf Feldern, Monitoren und Tablets.

## v0.9.472

- **Turnierkern 0.24.0** – gleiche Version wie badhub. Turniere können dort „nach Zeit“ spielen
  (zum Beispiel 1 × 10 Minuten, es zählt der Stand beim Abpfiff) und einen Timer für alle Felder
  starten. Der Timer wird in badhub gesteuert und angezeigt; bts-light nimmt die Timer-Befehle
  an. Am Tablet wird ein Spiel nach Zeit noch nicht mitgezählt – das Ergebnis trägt die
  Turnierleitung ein.

## v0.9.471

- **Turnierkern 0.23.0** – gleiche Version wie badhub. Turniere können dort eine
  Forderungs-Leiter spielen; Forderungen trägt die Turnierleitung in badhub ein, bts-light
  führt die Spiele wie gewohnt auf Feldern und Tablets.

## v0.9.470

- **Turnierkern 0.22.0** – gleiche Version wie badhub. Turniere können dort „KO mit Ausspielen der
  Plätze“ und „Doppel-KO“ spielen; bts-light führt ihre Spiele wie KO-Spiele, die Bezeichnung
  („Verliererrunde“, „Spiel um Platz 5“, „Endspiel“) kommt mit dem Turnierpaket.

## v0.9.469

- **Turnierkern 0.21.0** – gleiche Version wie badhub. Turniere können dort die Spielsysteme
  „Leiter in Runden“ und „Schweizer System“ spielen; bts-light zeigt ihre Spiele wie die einer
  Gruppe, gepaart wird die nächste Runde in badhub.

## v0.9.468

- **Turnierkern 0.20.0** – gleiche Version wie badhub. Meldungen können dort den Status
  „fehlt unentschuldigt“ tragen; ohne diese Version liest bts-light ein solches Turnier nicht.

## v0.9.467

- **Punktspiele: Punktverlauf direkt an badhub.** bts-light schickt Ballwechsel, Aufschlag
  und Pausen der Spiele jetzt auch über die Kopplung der Begegnung. Damit zeigt badhub den
  Punktverlauf auch, wenn ohne PC gezählt wird. Für Turniere ändert sich nichts.

## v0.9.466

- **Punktspiele ohne PC: Monitore zeigen den Verein.** Feldmonitor und Stream zeigen
  unter dem Namen die Mannschaft statt einer Flagge davor. Für den Betrieb in der Halle
  ändert sich nichts.

## v0.9.465

- **Punktspiele ohne PC: Dienst für den Server.** `bts-light --kopflos-dienst <spool>`
  startet zu jedem Auftrag aus badhub einen Prozess, startet ihn nach einem Absturz neu
  und räumt ab, sobald badhub das Ende meldet. Dazu Dienstdatei, Einrichtungsskript und
  ein Workflow, der das Linux-Programm auf den Server bringt. Für den Betrieb in der
  Halle ändert sich nichts.

## v0.9.464

- **Punktspiel: laufender Punktestand geht an badhub.** bts-light meldet bei einem
  Punktspiel nach jedem Abgleich den Stand der laufenden Spiele an badhub. Dort steht er
  öffentlich an der Begegnung und im Liveticker, auch wenn der Liveticker-Zugang des
  Verbands nicht eingerichtet ist.
- **Koppeln am Testsystem: klare Meldung.** Verlangt ein Server vor badhub eine eigene
  Anmeldung (Passwortschutz), sagt bts-light das, statt „Kopplungscode falsch“ zu melden.
- **Vorbereitung „ohne PC“.** bts-light lässt sich mit `--kopflos <ordner>` ohne Fenster
  starten und zählt dann ein Punktspiel als Serverprozess über den Cloud-Weg. Für den
  Betrieb in der Halle ändert sich nichts. BTP- und badhub-Turniere laufen unverändert.

## v0.9.463

- **Punktspiele live zählen.** Neue Turnierquelle „Punktspiel“: bts-light koppelt sich
  mit einem Code aus Mein Badhub (Live-Scoring) an ein Ligaspiel und zeigt dessen
  Einzelspiele mit der Aufstellung aus badhub. Aufrufen, auf dem Tablet zählen und
  Ergebnis melden gehen wie bei einem Turnier; Feldvergabe und Ergebnisse stehen
  sofort in badhub, der Liveticker läuft unter dem Punktspiel. Dafür braucht der
  Turnier-PC am Spieltag Internet. BTP- und badhub-Turniere laufen unverändert.

## v0.9.462

- **Cloud-Weg bei badhub-Turnieren von selbst an.** Wer im Setup die Quelle
  „badhub-Turnier“ wählt oder ein Turnier koppelt, bekommt den Cloud-Weg als
  Vorgabe eingeschaltet (LAN bleibt, wie es war). Ohne ihn meldet bts-light
  beim Übernehmen der Steuerung keinen Rückweg, und Eingaben aus badhub
  (Ergebnisse, Meldungen, Auslosung, Zeitplan) enden dort mit „nicht
  erreichbar“. Wer ihn bewusst ausschaltet, sieht im Setup einen Hinweis.
  Bestehende Einrichtungen bleiben unverändert – dort den Schalter „Über
  badhub.de – Cloud“ einmal von Hand setzen.

## v0.9.461

- **Online nichts sperren.** Während bts-light ein badhub-Turnier steuert, kann
  die Turnierleitung in badhub weiterarbeiten: Meldungen, Personen tauschen,
  Zeitplan, Zählweise, Setzliste, Auslosung und Konkurrenzen kommen übers Relay
  an den Turnier-PC. Er prüft sie im Kern wie eine eigene Eingabe und schickt
  das Ergebnis gleich mit zurück, sodass es in badhub sofort steht. Ohne
  Verbindung bleibt badhub für das Turnier gesperrt – wie bisher.
- Eröffnen und Absagen eines Turniers gehen weiter nur in badhub ohne
  Steuerung durch bts-light.
- Das Relay reicht die neue Antwort durch (wird mit diesem Stand neu ausgerollt).
- **Turnierkern 0.19.0** – gleiche Version wie badhub (Planwerkstatt: Zeitplan in
  Blöcken, mehrere Zeiten auf einmal setzen).
- BTP-Turniere laufen unverändert.

## v0.9.460

- **Turnierkern 0.18.0** – gleiche Version wie badhub. Dort lässt sich die
  Auslosung jetzt auch nach der Freigabe ändern (Plätze tauschen, Meldung
  ersetzen, im KO eine Rast besetzen). bts-light liest solche Turniere damit
  richtig; ohne dieses Update lehnt es Eingaben in badhub-Turnieren mit „bitte
  bts-light aktualisieren“ ab.
- **Auslosung ändern, während bts-light steuert.** badhub schickt die drei
  Änderungen übers Relay an den Turnier-PC; er prüft sie im Kern wie jede
  Eingabe der Halle und lädt sie hoch. Gesperrt bleibt, was ein gespieltes oder
  laufendes Spiel verändern würde.
- Eine nachträglich besetzte Rast bringt ein Spiel der ersten Runde mit der
  höchsten Spielnummer – die Nummer sagt nichts mehr über die Runde.
- BTP-Turniere laufen unverändert.

## v0.9.459

- **Nettospielzeit an badhub.** Bei badhub-Turnieren geht mit jedem Ergebnis vom
  Tablet die gemessene Nettozeit (erster Punkt bis Spielende) mit; badhub zeigt
  im Spiel-Dialog Brutto und Netto. Dafür Turnierkern 0.17.0 – gleiche Version
  wie badhub, ohne dieses Update lehnt bts-light Eingaben in badhub-Turnieren mit
  „bitte bts-light aktualisieren“ ab.
- BTP-Turniere laufen unverändert (BTP bekommt weiter nur die Bruttozeit).

## v0.9.458

- **Tablet: Federball im Aufschlagfeld.** Der Ball, der den Aufschläger
  markiert, sitzt jetzt im Aufschlagfeld selbst — direkt hinter der vorderen
  Aufschlaglinie an der Mittellinie — statt am Netz. Wechselt der Aufschlag,
  gleitet er mit einer kurzen Animation ins neue Feld.
- **Tablet: Vereinsname ausgeschrieben.** Ist die Vereinsanzeige an, steht der
  Name voll da, solange das Feld Platz hat; erst danach wird mit „…" gekürzt.

## v0.9.457

- **Turnierkern 0.16.0** für badhub-Turniere – gleiche Version wie badhub. Ohne
  dieses Update lehnt bts-light Eingaben in badhub-Turnieren mit „bitte
  bts-light aktualisieren“ ab.
- Neu im Kern: Spieltage je Konkurrenz im Zeitplan (eine Konkurrenz spielt nur
  an ihren Tagen) und das Setzschema nach DBV-Spielordnung (Kern 0.15.0).
- BTP-Turniere laufen unverändert.

## v0.9.455

- **Standby-PC für badhub-Turniere.** Ein zweiter PC kann als Ansage-Slave des
  Turnier-PCs laufen und in badhub als Standby eingetragen werden. Er spiegelt
  laufend alle Eingaben. Fällt der Turnier-PC aus, übernimmt er mit
  **Hauptrechner ausgefallen – Turnier übernehmen** — auch ganz ohne Internet.
  Sobald wieder Netz da ist, meldet er die Übernahme an badhub. Was badhub dabei
  abweist, zeigen Dashboard und TL-Web an. Tablets und Monitore koppeln danach
  neu.
- **Notfall-Sicherung:** Im Assistenten lässt sich ein Ordner wählen,
  z. B. ein USB-Stick. Der Turnier-PC legt dort laufend eine Sicherung der
  Eingaben ab (ohne Namen), die ein Standby-PC einlesen kann. Voreingestellt
  aus.
- BTP-Turniere laufen unverändert.

## v0.9.452
## v0.9.454

- **Rückzug während des Turniers** (badhub-Turniere). Im TL-Web trägt der neue
  Knopf **Rückzug** ein, dass ein Spieler oder Paar aufhört: Offene KO-Spiele
  gehen kampflos an die Gegner, in der Gruppe wählt die Turnierleitung
  **Ergebnisse behalten** oder **streichen**. Entfallene Spiele verschwinden
  aus Warteliste und Automatik; ein Versehen lässt sich zurücknehmen. Auch ein
  Rückzug aus badhub kommt in der Halle an.
- BTP-Turniere laufen unverändert.
- Braucht das aktualisierte Relay auf badhub.de (wird vor dem Release
  eingespielt).

## v0.9.452

- **Zählweise je Spiel bei badhub-Turnieren.** badhub kann die Zählweise
  jetzt für das Turnier, je Konkurrenz, getrennt für Gruppen- und KO-Phase und
  für einzelne Spiele festlegen (3×21, 3×15, 5×11 wie in der Bundesliga …).
  Tablet und TL-Web bekommen das Zählformat jedes Spiels einzeln: Satzziel,
  Obergrenze und Pause (bei 11er-Sätzen keine Pause im Satz).
- Turnierkern 0.14.0 (passend zu badhub). Ältere Versionen zeigen bei
  badhub-Turnieren den Hinweis auf die abweichende Kern-Version.
- BTP-Turniere laufen unverändert.

## v0.9.451

- **Turnier beenden auch im TL-Web.** Bei einem badhub-Turnier steht im Kopf
  der Turnierleitung der Knopf **Turnier beenden**: Er gibt die Steuerung an
  badhub zurück, genau wie der Knopf im Hauptfenster — mit Rückfrage und nur,
  wenn alles bei badhub angekommen ist. Sonst sagt die Seite, wie viele
  Ereignisse noch warten.
- Große badhub-Turniere: bts-light lädt das Turnierpaket in Teilen nach, wenn
  badhub es kürzt. Bricht dabei das Internet ab, bleibt das Geladene stehen
  und der Rest kommt mit der Übertragung nach; die Steuerung übernimmt
  bts-light erst mit vollständigem Stand.
- Behoben: Nach **Steuerung wieder übernehmen** konnte ein großes
  badhub-Turnier hängen bleiben (keine Steuerung, keine Übertragung). Ein so
  hängender Stand heilt beim nächsten Start von selbst.
- BTP-Turniere laufen unverändert.
- Braucht das aktualisierte Relay auf badhub.de (wird vor dem Release
  eingespielt).

## v0.9.450

- **badhub-Turniere aus der Halle steuern.** Beim Start der Übertragung
  übernimmt bts-light die Steuerung eines gekoppelten badhub-Turniers.
  Ergebnisse vom Tablet, Walkover, Aufgabe und Disqualifikation, Feldvergabe
  (von Hand und automatisch) und Schiedsrichter gelten sofort in der Halle —
  auch ganz ohne Internet — und gehen an badhub, sobald Netz da ist.
- Im Dashboard und im TL-Web steht der Abgleich: „badhub: aktuell" oder
  „5 Ereignisse warten, letzter Kontakt 10:47". Holt die Turnierleitung die
  Steuerung in badhub zurück, erscheint ein roter Hinweis und Eingaben am
  Turnier-PC sind gesperrt.
- Neuer Knopf **Turnier beenden / Steuerung an badhub zurückgeben** (erst,
  wenn alles bei badhub angekommen ist); danach werden die Namen vom PC
  gelöscht, spätestens 14 Tage nach Turnierende ohnehin.
- Eingaben in badhub während des Turniers kommen über die Cloud-Verbindung in
  der Halle an (badhub-Seite folgt).
- Ein Ansage-Slave liest ein badhub-Turnier jetzt vom Turnier-PC.
- BTP-Turniere laufen unverändert.
- Braucht das aktualisierte Relay auf badhub.de (wird vor dem Release
  eingespielt).

## v0.9.449

- **Turniere aus badhub anzeigen.** In den Einstellungen gibt es den neuen
  Abschnitt **Turnierquelle**: BTP wie bisher (vorausgewählt) oder
  **badhub-Turnier**. Mit dem Kopplungscode aus badhub lädt bts-light das
  Turnierpaket und zeigt das Turnier auf Tablets, Monitoren und im TL-Web —
  auch ohne Internet mit dem zuletzt geladenen Stand. Neue Ergebnisse aus
  badhub kommen online nach wenigen Sekunden an.
- In dieser Version **nur anzeigen**: Ergebnisse, Feldvergabe und
  Schiedsrichter trägt die Turnierleitung bei badhub-Turnieren noch in badhub
  ein. BTP-Turniere laufen unverändert.
- Braucht badhub mit der Gerätekopplung (`/api/torg/v1`).

## v0.9.446

- **Tab-Titel nennt das Feld.** Das Zähl-Tablet heißt im Browser-Tab jetzt
  „Court 8 - Tablet" statt „Spielzettel", der Court-Monitor „Court 8 -
  Monitor" statt „Court-Monitor – 8". Bei mehreren offenen Tabs sieht man so
  sofort, welcher zu welchem Feld gehört.

## v0.9.445

- **Mehr Links zu badhub in der Turnierleitungs-Ansicht.** Der Turniername
  oben führt auf die Turnierseite, daneben steht ein Link zum Liveticker,
  und die Klasse eines Spiels („MX-B") öffnet die Konkurrenz — bei Gruppen
  direkt die Gruppe. Spielernamen führen auf die Spieleransicht in genau
  diesem Turnier, auch wenn zwei Turniere gleichzeitig laufen.
- **Testturnier verlinkt auf das Testsystem.** Sendet der Liveticker an
  test.badhub.de, zeigen auch alle Links der Turnierleitung dorthin.
- Braucht badhub mit der neuen Weiterleitung `/checkin/<GUID>/turnier`.

## v0.9.444

- **Gemini bekommt mehr Zeit.** Die Ansage mit Gemini darf jetzt 10 s statt
  4 s dauern, bevor die Ersatzstimme einspringt. Gemini braucht oft länger
  als die anderen Dienste und fiel sonst auch bei gutem Internet ständig auf
  die Ersatzstimme zurück. Für Azure, ElevenLabs und OpenAI bleibt es bei 4 s.

## v0.9.443

- **Ansage ohne Internet hängt nicht mehr.** Fällt das Internet aus, spricht
  nach höchstens 4 Sekunden die Ersatzstimme statt nach 20–30 Sekunden
  Stille. Danach merkt sich bts-light den ausgefallenen Sprachdienst und
  spricht sofort mit der Ersatzstimme — bis eine Prüfung im Hintergrund (alle
  15 s, ohne Zeichenverbrauch) ihn wieder erreicht. Ansagen, die schon im
  Cache liegen, spielen weiter in der Cloud-Stimme.
- **Klarerer Grund im Rückfall-Banner**, zum Beispiel „keine Verbindung zum
  Sprachdienst" — ohne Adresse und ohne Antworttext des Dienstes.
- **Kein zweiter Versuch mehr nach Drossel, Schlüssel- oder Netzfehler:**
  Scheitert ein Teil einer geteilten Ansage daran, spricht gleich die
  Ersatzstimme; die ganze Ansage wird nur noch nach einem abgelehnten Inhalt
  ein zweites Mal angefragt.
- **Gemini:** braucht oft länger als 4 s und kann deshalb auch bei gutem Netz
  an der Frist scheitern — vor dem Turnier anhören.

## v0.9.442

- **Keine Änderung an der App.** Diese Fassung gibt es, damit der schnelle
  Wechsel und der Weg zurück („Zurück zu v0.9.441") am Turnier-PC erprobt
  werden können — beides braucht eine neuere veröffentlichte Fassung. Neu im
  Repository sind nur das Feldtest-Protokoll und ein Werkzeug, das die
  Unterbrechungen aus den Logs auswertet.

## v0.9.441

- **Zurück zur vorigen Fassung der App.** Macht ein Update Ärger, führt ein
  Klick zurück: Direkt nach dem schnellen Wechsel steht **Zurück zu v…** im
  Banner, dauerhaft unter **Wartung**. BTS Light hebt dafür genau eine vorige
  Fassung neben dem Programm auf — auch vor einem Update über das
  Installationsprogramm („Jetzt neu starten", „Beim Beenden einbauen"). Der
  Weg zurück unterbricht wie der schnelle Wechsel nur wenige Sekunden; läuft
  die vorige Fassung nicht an, läuft danach wieder die jetzige.
- **Zurückgenommen heißt zurückgenommen.** Eine Fassung, von der du
  zurückgewechselt bist, wird nicht noch einmal angeboten — die nächste
  neuere schon. Unter Wartung steht, welche Fassung das war.
- **Grauer Knopf mit Begründung**, wenn die vorige Fassung die Daten der
  neuen nicht lesen kann.
- **Aufräumen beim Start:** Reste eines früheren Wechsels, eine veraltete
  vorige Fassung und alte Installationsprogramme im Temp-Ordner verschwinden
  von selbst.
- Der Rückweg gilt erst ab dieser Fassung: Wer per schnellem Wechsel von
  v0.9.440 kommt, hat für diesen einen Schritt noch keinen.

## v0.9.440

- **Ballzähler: Federball besser zu erkennen.** Das Symbol neben der Zahl der
  verbrauchten Bälle ist neu gezeichnet — ein Federkranz mit Korkkappe statt
  der dünnen Strichzeichnung. Es gilt am Zähl-Tablet und in der
  Turnierleitungs-Oberfläche; an der Bedienung ändert sich nichts.

## v0.9.439

- **Update im laufenden Turnier: wenige Sekunden statt zwanzig.** Liegt ein
  Update bereit, legt bts-light die neue Fassung fertig neben sich und
  startet sie zur Probe. Dann bietet das Banner **Jetzt wechseln** an: Die
  Übertragung hält nur für wenige Sekunden an und läuft von selbst weiter,
  die Tablets zählen in der Zwischenzeit weiter.
- **Startet die neue Fassung nicht, kommt die alte von selbst zurück.** Ein
  Wächter stellt nach wenigen Sekunden die vorige Fassung wieder her und
  startet sie samt Übertragung. Oben steht dann in Rot, welche Fassung sich
  nicht starten ließ.
- **Wo der schnelle Wechsel nicht geht, bleibt alles wie bisher.** Dann steht
  weiter **Jetzt neu starten** im Banner (Installationsprogramm, etwa 20
  Sekunden). Das gilt auch für das erste Update auf diese Fassung — den
  schnellen Wechsel gibt es erst **von** ihr aus zur nächsten.
- Die Deinstallation räumt die Hilfsdateien des Wechsels mit weg.

## v0.9.438

- **Turnierleitungs-Oberfläche: keine leeren Hallen-Knöpfe bei nur einer
  Halle.** Im Kopf der Spielliste standen bei Turnieren mit einer einzigen
  Halle ein leerer Knopf, ein leeres Zahlenfeld und „Auto-Hallen räumen" —
  die Bedienung der Hallen-Vorverteilung, die es dort gar nicht braucht. Sie
  sollte schon immer ausgeblendet sein, eine Stilregel hat das Ausblenden
  aber überstimmt. Bei mehreren Hallen ändert sich nichts.

## v0.9.437

- **Intern: Messwerkzeug für den Wechsel ohne Installer.** bts-light kennt
  jetzt die Bausteine des Wechsels — Probelauf der neuen Programmdatei,
  Tausch per Umbenennen und einen Wächter, der bei einem Fehlstart die alte
  Version wiederherstellt. Sie sind noch **nicht** angeschlossen: Erst misst
  eine Sonde am Windows-PC, ob die Annahmen stimmen. Im Betrieb merkt man
  davon nichts; neu sind nur zwei Startschalter der Programmdatei
  (`--selbsttest`, `--waechter`), die ohne Fenster enden.

## v0.9.436

- **Intern: Vorarbeit für den Wechsel ohne Installer.** Ein Release legt
  künftig zusätzlich die Programmdatei und einen signierten „Kern-Kopf" ab,
  der sie per Prüfsumme benennt. bts-light kann beides prüfen, nutzt es aber
  noch nicht. Dazu wacht ein Test darüber, dass bei jeder Änderung an
  gespeicherten Einstellungen entschieden wird, ob man danach noch zur
  vorigen Version zurück kann. Für den Betrieb ändert sich nichts.

## v0.9.435

- **TL-Web: Ruf nach der Turnierleitung zurücknehmen.** Ruft ein Feld über
  das Megafon am Zähl-Tablet, steht im Störungsband hinter dem Feld jetzt der
  Knopf **zurücknehmen**; derselbe Schritt steht als **Ruf zurücknehmen** im
  ⋯-Menü der Feld-Kachel. Nach einer Rückfrage ist die Meldung überall weg —
  auf allen Geräten der Turnierleitung, am Turnier-PC und am Tablet, wo das
  Megafon ausgeht und kurz „Die Turnierleitung hat den Ruf zurückgenommen."
  erscheint. Bisher ging das nur am Tablet selbst. Über das Internet wirkt es
  nach dem Relay-Deploy; ein Tablet, dessen Seite seit dem Update nicht neu
  geladen wurde, behält das Megafon an, bis dort „Meldung zurücknehmen"
  getippt wird (**Tablets neu laden** hilft).
- **Störungsband auf dem Handy:** Feld und Knopf bleiben beim Umbruch
  zusammen; rufen mehrere Felder, steht jedes mit seinem Knopf für sich.

## v0.9.434

- **Nach einem Update läuft die Übertragung schneller wieder.** Den
  Wiederanlauf übernimmt jetzt das Programm selbst gleich beim Start, statt zu
  warten, bis das Fenster geladen ist.
- **Die Unterbrechung wird gemessen.** In der Logdatei steht nach jedem Update,
  wie lange die Geräte im Hallennetz den PC nicht erreicht haben („Lücke N
  ms"). Das ist die Grundlage, um den geplanten Wechsel ohne Installer zu
  bewerten.
- **Roter Balken, wenn der Anschluss für die Hallengeräte belegt ist.** Konnte
  bts-light Port 8088 nicht öffnen — etwa weil es doppelt läuft —, stand das
  bisher nur in der Logdatei. Jetzt sagt es der Balken oben in der App.

## v0.9.433

- **Verbesserungen für Tablets und Anzeigen ohne Neustart.** Lässt sich ein
  Fehler an einer Geräte-Seite (Zähl-Tablet, Monitor,
  Turnierleitungs-Oberfläche) ohne neue Programmversion beheben, lädt
  bts-light das Paket im Hintergrund und zeigt oben ein blaues Band. **Jetzt
  übernehmen** tauscht die Seiten sofort — keine Verbindung reißt ab, die
  Übertragung läuft weiter. Tablets ohne laufendes Spiel laden von selbst
  neu, Tablets im Spiel zeigen nur einen Hinweis.
- **Ein Klick zurück.** „Zurück zum vorigen Stand" nimmt die Änderung wieder
  weg, im Band direkt nach dem Übernehmen und dauerhaft unter **Wartung**.
  Ein zurückgenommener Stand wird nicht noch einmal angeboten.
- **Gilt für die Geräte dieses PCs.** Geräte über die Cloud bekommen ihre
  Seiten weiter vom Server; im reinen Cloud-Betrieb erscheint das Band nicht.
- bts-light sucht jetzt nicht nur beim Start, sondern etwa alle zwanzig
  Minuten nach Updates und Paketen.
- Unter **Wartung** steht der Seiten-Stand („App v… · Seiten-Stand N").

## v0.9.432

- **Intern: Seiten-Paket prüfen und ablegen.** bts-light kann ein signiertes
  Paket mit allen Geräte-Seiten prüfen (Signatur des Updater-Schlüssels über
  die rohen Bytes, Größendeckel, exakt dieselbe Seitenmenge, keine leere
  Seite, Platzhalter, genau diese App-Version, steigende Folge) und im App-Datenverzeichnis
  ablegen. Ein abgelegtes Paket wird bei jedem Start neu geprüft; jeder
  Fehler führt zu den eingebauten Seiten. Noch lädt und bietet die App kein
  Paket an — das folgt. Zweiter Baustein für „Hotfix ohne Neustart".

## v0.9.431

- **Intern: Geräte-Seiten austauschbar gemacht.** Tablet-, Monitor-, TL-Seite
  und die übrigen Seiten des Turnier-PCs kommen nicht mehr aus festen
  Konstanten, sondern aus einem gemeinsamen Seitenstand, der auch die Marke
  des Versionsabgleichs trägt. Am Verhalten ändert sich nichts. Es ist der
  erste Baustein für „Hotfix ohne Neustart" (Spec
  `features/hotfix-ohne-neustart.md`): Später lässt sich ein Fix an einer
  Seite im laufenden Turnier einspielen, ohne bts-light neu zu starten.

## v0.9.430

- **Turnierleitungs-Oberfläche mit einem Klick am Turnier-PC.** In der
  Kopfzeile steht neben Start/Stopp der Knopf **Turnierleitung**, in der
  Spielübersicht oben rechts **Turnierleitung öffnen**. Ein Klick öffnet die
  Oberfläche angemeldet im Browser dieses PCs — ohne Freischalten, Koppeln
  und Adresse kopieren. Beim ersten Mal legt bts-light dafür den Zugang
  „Dieser PC" an (sichtbar und entziehbar in der Geräteliste) und schaltet
  die Oberfläche frei, falls sie aus war.
- **Kein zweiter Tab beim zweiten Klick.** Ist die Oberfläche schon offen,
  räumen die Seiten selbst auf: Ein verdeckter alter Tab schließt sich, ein
  sichtbarer bleibt und der neue geht wieder. Ein Tab, in dem gerade etwas
  offen ist (Dialog, Suche, gewählte Partie, angefangene Eingabe), schließt
  sich nie. Gilt in Chrome und Edge; Firefox erlaubt das nicht, dort bleiben
  zwei Tabs. Über das Internet wirkt das nach dem Relay-Deploy.
- **Wunschfeld: Felder stehen unter ihrer Halle.** Bei mehreren Hallen zeigt
  der Wähler im ⋯-Menü die Felder nach Halle geordnet, und die Bestätigung
  nennt Feld und Halle — „Feld 1" gibt es in jeder. Bindet eine Hallen-Regel
  das Spiel, bietet die Liste nur noch die Felder dieser Halle an (bisher
  standen alle da, und der Turnier-PC lehnte die falschen erst nach der Wahl
  ab). Behebt einen Fehler seit v0.9.262: Der Wähler prüfte die Halle an
  einem Feld, das es nicht gab.

## v0.9.429

- **TL-Web: „Aufgaben" aus der Standardansicht.** Das Panel mit den
  Vorschlägen zur kampflosen Wertung nach einer Spielaufgabe stand fast immer
  leer da. Im Standardprofil ist es jetzt ausgeblendet (einschaltbar im
  Profil-Editor); in gespeicherten Profilen erscheint es nur noch, solange ein
  Vorschlag offen ist. Die Vorschläge stehen weiterhin in der App am
  Turnier-PC.
- **TL-Web: „Spielzeiten" steht im Standardprofil unten** in der zweiten
  Spalte, hinter „Anfangszeiten". Gespeicherte Profile bleiben, wie sie sind.

## v0.9.428

- **Gong vor der Ansage ist voreingestellt aus.** Bisher wollte ihn kein
  Verein, also musste ihn jeder erst abschalten. Neue Installationen starten
  ohne Gong; wer ihn möchte, setzt das Häkchen auf der Seite **Ansagen**.
  Bestehende Installationen behalten ihre gespeicherte Einstellung.
- **„Kein Tablet" im TL-Web nur noch als Sinnbild.** An einer belegten
  Feldkachel ohne verbundenes Tablet steht statt des Wortes ein kleines 📵 —
  die Angabe wird selten gebraucht und nahm zu viel Platz weg. Der Wortlaut
  steht im Tooltip.

## v0.9.427

- **Aufgeräumte ⋮-Menüs im TL-Web.** Die Menüs an Feldkachel, Wartelisten-
  Zeile und beendetem Spiel waren mit jedem Feature gewachsen. Jetzt sind sie
  in Gruppen gegliedert (Kachel: Ansagen · Spiel · Feld; Warteliste: Aufruf
  und Reihenfolge · Meetingpoint · Nachruf · Spiel · Feldvergabe ·
  Hervorheben), die Einträge sind flach, kleiner gesetzt und tragen
  einheitliche Sinnbilder. Aufruf und Nachruf „nur für eine Partei" sowie die
  drei Richtungen der Gerufenen-Reihenfolge stehen je in einer Zeile statt in
  dreien. Mit der Maus sind die Einträge dichter, mit dem Finger bleibt die
  gewohnte Trefffläche.
- **Menü schließt beim Tipp daneben.** Ein Tipp irgendwo auf der Seite (oder
  Escape) schließt ein offenes ⋮-Menü — bisher ging das nur über ⋮ selbst.
- **Meetingpoint: mehrere Personen in einem Zug einchecken.** Die
  Personen-Umschalter im ⋮-Menü lassen das Menü offen; es muss nicht mehr für
  jede Person neu geöffnet werden.

## v0.9.426

- **„Turnierleitung rufen" kommt im TL-Web an.** Drückt jemand am Zähl-Tablet
  📣, steht oben im Störungsband der Turnierleitungs-Oberfläche
  „📣 Turnierleitung ans Feld gerufen: Feld 3 (Halle 1)" — auf jedem Gerät, in
  jedem Profil und unabhängig vom Hallenfilter. Bisher gab es dort nur das
  kleine Abzeichen an der Feld-Kachel; wer die Kacheln gerade nicht im Blick
  hatte, erfuhr vom Ruf nichts. Die Zeile bleibt, bis der Ruf am Tablet
  zurückgenommen wird oder das Spiel das Feld verlässt.
- **Das Störungsband trägt mehrere Meldungen.** Ruf, „Ergebnis fehlt" und
  Meetingpoint-Hinweis stehen untereinander, statt dass eine die andere
  verdeckt. Ohne Verbindung steht weiterhin nur die Verbindungsmeldung da.
- **Behoben:** Die Zeile „Ergebnis fehlt" nannte die Halle nie, obwohl sie es
  sollte.
- **Spielbereit = grün.** In der Spielliste des TL-Web wird eine gerufene
  Partie grün statt gelb, sobald am Meetingpoint alle eingecheckt sind. Eine
  von Hand gesetzte andere Farbe bleibt stehen. In BTP ändert sich nichts.

## v0.9.425

- **Zähl-Tablet aufgeräumt.** Alle Ansichten wurden im Zusammenhang
  durchgesehen; vieles war nach und nach dazugekommen.
  - **Ein Menü für alles Seltene:** Oben rechts steht „⋯ Mehr". Dort liegen
    „Ergebnis eintragen …", „Spiel beenden …" (bisher „Match beenden …"),
    „⇄ Seiten / Mannschaften korrigieren" und „✚ Verletzung · Behandlung" —
    alles **ohne PIN**, und nur, was gerade geht. Das Zahnrad gibt es nicht
    mehr.
  - **Schiri-Modus ohne PIN:** Er steht im selben Menü und lässt sich frei
    ein- und ausschalten. Die PIN schützt nur noch „Feld wechseln ·
    Anzeige …".
  - **Ein Zurück-Knopf statt drei:** Er sitzt unten links und sagt, was er
    zurücknimmt — „↩ Punkt für Links zurück", „↩ Korrektur zurücknehmen",
    direkt nach der Aufstellung „↩ Aufstellung ändern".
  - **Kopfzeile:** rechts nur noch „📣 Turnierleitung" (beschriftet, erscheint
    erst im Spiel) und „⋯ Mehr". Feld und Spiel stehen je in einer Zeile; auf
    kleineren Tablets zeigt die Verbindung bei bestehender Verbindung nur den
    grünen Punkt.
  - **Warten auf das Spiel:** Die Ansicht sagt „Warte auf das nächste Spiel" —
    und nach zehn Sekunden ohne Verbindung „Keine Verbindung zum Turnier-PC",
    statt gleich auszusehen.
  - **Spielstand größer (Querformat):** Neben dem Stand steht kein Knopf mehr;
    „📈 Verlauf" sitzt unten rechts.
  - **Spielende:** Der Endstand steht als kleine Tabelle – eine Zeile je
    Mannschaft, die Sätze als Spalten, der Sieger oben (vorher „16:21 · 18:21"
    unter dem Siegernamen). „Ergebnis übermitteln" ist der große Knopf, „Spiel
    wieder öffnen" nur noch schmal umrandet statt ein riesiger roter Block.
  - **Ein Wort je Sache:** Am Tablet heißt es überall „Spiel" (nicht mehr mal
    „Match"). „Korrektur" meint nur noch das ⇄ Seiten/Mannschaften-Korrigieren:
    Aus „Korrektur — Match wieder öffnen" wurde „Spiel wieder öffnen", aus
    „↩ Korrektur — letzter Punkt zurück" in der Pause derselbe Text wie am
    Rückgängig-Knopf („↩ Punkt für Links zurück", nach einem Satz „↩ Letzten
    Punkt zurück"), aus „Korrektur nur über die
    Turnierleitung" „Änderung nur über die Turnierleitung".
  - **Rot nur mit Bedeutung:** rechte Seite, Zerstörendes, überzogene Uhr,
    Störung. „Spiel wieder öffnen" ist deshalb neutral umrandet; im Feldbild
    des Setups folgt die Randfarbe der Seite.
  - **Setup mit Schrittzähler und Feldbild:** Über jeder Frage des
    Assistenten steht „Schritt 2 von 3". Aufschläger und Annehmer wählt man
    auf einem kleinen Feld – jede Mannschaft auf ihrer Hälfte, dazwischen das
    Netz; der gewählte Aufschläger steht bei der Annehmer-Wahl markiert da.
  - **Ergebnis eintragen ergänzt den Sieger:** Tippst du die Punkte des
    Verlierers, füllt das Tablet das Gegenfeld selbst aus (11 → 21, 20 → 22).
    Der Vorschlag ist gelb hinterlegt und lässt sich übertippen.
  - **Pausen:** Der Seitenwechsel steht als oranges Band in der Pause, statt
    als Hinweis über Text und Knöpfen zu liegen.
  - **Menü:** passt wieder auf den Schirm (Titel und „Schließen" waren
    abgeschnitten), zweispaltig, „Große Schrift" und „Vollbild" jetzt unter
    „Anzeige".
  - **Dialoge:** „Abbrechen" ist überall ein ruhiger Rahmen-Knopf und sieht
    nicht mehr wie eine weitere Wahl aus.
  - **Gezählt? Die Ziffer leuchtet.** Nach jedem Punkt springt die gezählte
    Zahl kurz auf. Die +1-Flächen werden dafür nicht mehr blass — die kurze
    Sperre gegen Doppeltipps bleibt, man sieht sie nur nicht mehr.
  - **Satzpunkt und Spielpunkt am Stand:** „Satzpunkt links" (bzw. rechts,
    vorne, hinten, beide) steht über dem Stand — für alle, nicht nur im
    Schiri-Modus.
  - **Deutsch oder English:** Unter „⋯ Mehr" lässt sich die Sprache des
    Tablets umstellen — ohne PIN, auch mitten im Spiel, je Gerät gespeichert.
    Die Seite spricht damit **eine** Sprache; Doppel-Beschriftungen wie
    „Zurück · Back" oder „Spiel beenden? · End the match?" gibt es nicht
    mehr. Deutsch bleiben die Ansagetexte des Schiri-Modus (zum Vorlesen),
    die Diagnose, Namen aus BTP und ein Ablehnungsgrund der Turnierleitung.
  - **Fehlerbehebung:** „Ergebnis eintragen" zeigte „Aktueller Satz (läuft)"
    auch ohne Haken bei „Spiel läuft noch".

## v0.9.424

- **TP-Datei: die Suche läuft jetzt von selbst mit.** bts-light sieht beim
  Programmstart, beim Start der Übertragung und danach **jede Minute** nach,
  welche Datei in BTP geöffnet ist. Liegt die Datei deines Turniers
  inzwischen woanders (verschoben, „Speichern unter"), wird der neue Pfad
  ohne Zutun übernommen — ein angehaltener automatischer Upload läuft
  wieder an. Ist in BTP ein **anderes Turnier** geöffnet, ändert sich
  nichts von allein: Oben im Fenster erscheint ein orangefarbener Balken
  mit der Frage, ob Datei und Turnier-Kennung übernommen werden sollen.
  **Ja** übernimmt beides und startet eine laufende Übertragung kurz neu;
  **Nein** lässt alles, wie es ist, und schaltet die Suche aus. Der Pfad
  der TP-Datei reist nicht mehr im Identitäts-Bündel mit — er gilt je PC.

## v0.9.423

- **TP-Datei: bts-light findet sie selbst.** Im Setup-Abschnitt „TP-Datei
  (Turnierdatenbank)" sucht bts-light beim Öffnen die Datei, die in BTP
  gerade geöffnet ist, und trägt sie ein — ohne Dateidialog. Ist noch keine
  Turnier-Kennung eingetragen, kommt sie gleich mit. Gehört die Datei zu
  einem anderen Turnier als die eingetragene Kennung, fragt bts-light nach;
  bei „Nein" schaltet sich die Suche ab. Neu sind der Schalter **TP-Datei
  automatisch finden** (Standard an) und der Knopf **In BTP geöffnete Datei
  suchen**. Wer die Datei von Hand wählt, schaltet die Suche aus.
  Voraussetzung: BTP läuft auf demselben PC und nicht als Administrator —
  sonst sagt das Setup, warum, und die Handwahl bleibt.

## v0.9.422

- **Demofeld: Zählweise wählbar, Ballzähler an.** Über den Übungsspielen
  steht jetzt die Wahl **Sätze bis 21** oder **Sätze bis 15** (Obergrenze
  21, Pause bei 8). Die Zwischenstände passen sich an — Verlängerung ab
  13:13, Spielpunkt bei 14:12. Der Ballzähler ist auf dem Demofeld immer
  eingeschaltet, damit er sich mitüben lässt; wie alles dort bleibt die
  Zahl auf dem Tablet.

## v0.9.421

- **Schiri-Modus: „Satzpunkt" wirklich nur einmal je Satz.** Rückmeldung der
  Schiedsrichter: Das Tablet sagte den Satz- bzw. Spielpunkt in der
  Verlängerung bei jedem neuen Vorsprung wieder an (21:20, 22:21 …). Jetzt
  steht das Wort nur beim ersten Mal in der Ansage („20 Satzpunkt 19"),
  danach nur noch der Stand. Ausnahme bleibt der letzte Punkt vor der
  Obergrenze: „29 Satzpunkt 28" und „29 Satzpunkt beide" (im 15er-Satz bei
  20, im 11er-Satz bei 14). Das Abzeichen „Satzpunkt" bleibt sichtbar,
  solange er besteht.
- **Schiri-Modus: Satz- und Spielende ohne „mit".** Die Ansage lautet jetzt
  „Das Spiel wurde gewonnen von … 21:17 und 21:15." bzw. „Der erste Satz
  wurde gewonnen von … 21:12." — das „mit" vor dem Stand ist gestrichen.

## v0.9.420

- **Zähl-Tablet: Uhr für die Behandlungspause.** Nach ✚ zählt eine große Uhr
  die Behandlung hoch, darunter steht die Richtzeit des Turniers. Ist sie
  erreicht, wird die Uhr rot („Behandlungspause — Richtzeit überschritten") und
  zählt weiter; die Pause endet nur mit „Weiterspielen".
  - **✚ auch in der Pause:** In der Pause bei 11 und in der Satzpause gibt es
    den Knopf „✚ Verletzung · Behandlung" — die Pause wird zur
    Behandlungspause. Nach Spielende ist ✚ gesperrt.
  - **Automatisch auf dem Zettel:** Beginn, Ende und Dauer der Behandlung
    sowie eine „Aufgabe" stehen ohne weiteren Tipp auf dem
    Schiedsrichterzettel — in jedem Modus, ohne Spielername. Die Einträge
    „Behandlung beginnt/endet" im Schiri-Menü entfallen dafür. Hinter einem
    Turnier-PC vor v0.9.418 läuft nur die Uhr.
  - **Behoben:** Nach „Spiel abbrechen" nahm „Wieder öffnen" auch den letzten
    Punkt zurück. Jetzt nimmt es nur den Abbruch zurück.

## v0.9.419

- **Schiedsrichterzettel: Korrektur löscht keine Behandlung mehr.** Wird nach
  einer Behandlung ein Punkt zurückgenommen, verschiebt das Tablet Beginn und
  Ende der Behandlung an die richtige Stelle, statt sie zu streichen — auf dem
  Zettel steht sie einmal, mit dem „B" am richtigen Ballwechsel. (Wirkt mit
  einem Turnier-PC ab v0.9.418.)
- **Uhrzeiten auf dem Zettel** kommen jetzt einheitlich von der Uhr des
  Turnier-PCs statt vom jeweiligen Tablet.

## v0.9.418

- **Richtzeit für die Behandlungspause.** Neuer Abschnitt
  **„Behandlungspause"** in den Einstellungen: Nach wie vielen Minuten eine
  Behandlung als zu lang gilt (Standard 5, einstellbar 1–30). In der
  Turnierleitungssicht wird das Badge „Behandlung seit …" ab dieser Zeit rot
  („Richtzeit überschritten"). Die Richtzeit ist eine Turnier-Vorgabe, keine
  Regel — die Pause endet weiter nur am Tablet. Die Uhr am Tablet folgt mit
  einer der nächsten Versionen; die Tablets übernehmen die Einstellung mit der
  nächsten Spielzuweisung.

## v0.9.417

- **Schiedsrichterzettel: Behandlungen mit Dauer.** Eine
  Verletzungsunterbrechung steht jetzt vollständig auf dem Zettel: Im Raster
  markiert ein **„B"** den Ballwechsel, nach dem die Behandlung begann (auch
  im Intervall bei 11), im Anhang stehen „Behandlung Beginn" und
  „Behandlung Ende (Dauer 4:12)". Fehlt das Ende, heißt es „Dauer offen";
  passen die Uhrzeiten nicht zusammen, „Dauer —". Gilt auch für Einträge, die
  schon über das Schiri-Menü erfasst wurden.
  - Eine Zelle trägt jetzt **bis zu zwei Marken** (die wichtigere rechts
    oben, die zweite links oben).
  - Die **Spieler-Spalte** im Anhang ist nur noch bei Aufschlagfolge, Karten
    und Disqualifikation gefüllt. Behandlung, Aufgabe, Unterbrechung,
    Überstimmung und „Oberschiedsrichter gerufen" stehen ohne Spieler — eine
    Behandlung bei „A1" wäre eine Gesundheitsangabe an der womöglich falschen
    Person.

## v0.9.416

- **Demofeld zum Üben am Tablet.** Schiedsrichter und Helfer können das
  Zähltablett jetzt ausprobieren, auch mitten im laufenden Turnier: In der
  Feldwahl gibt es die Kachel **Demofeld**, im Zahnrad-Menü steht sie unter
  „Feld wechseln". Zur Wahl stehen Übungsspiele mit ausgedachten Namen:
  Einzel, Doppel und Mixed ab 0:0 sowie Entscheidungssatz, Verlängerung ab
  19:19 und Spielpunkt bis zum Übermitteln. Das Demofeld belegt kein Feld
  und überträgt nichts: nicht an die Turnierleitung, nicht an BTP, nicht an
  die Monitore und nicht an den Liveticker. Im Cloud-Modus ist es nach dem
  Relay-Deploy sofort da.

## v0.9.415

- **Nettozeit ab dem ersten Aufschlag.** Die gemessene reine Spielzeit
  begann bisher erst mit dem ersten gezählten Punkt — der erste Ballwechsel
  fehlte also. In der Einspielzeit-Leiste am Tablet gibt es jetzt den Knopf
  **„Spiel beginnt"**: Ein Tipp beim ersten Aufschlag beendet die
  Einspielzeit, und die Nettozeit zählt ab diesem Moment. Ohne Tipp bleibt
  es beim ersten Punkt.

## v0.9.414

- **Zähl-Tablet: Ansagen besser lesbar.** Schiedsrichter mit schwächerem
  Sehvermögen wünschten sich größere Ansagetexte und mehr Kontrast.
  - Die **Ansage im Schiri-Modus wächst mit**: Sie nimmt die größte Schrift,
    die in die Leiste passt. Kurze Ansagen („7 beide", „20 Satzpunkt 15")
    stehen bis gut anderthalbmal so groß da wie bisher, lange bleiben wie
    sie waren.
  - Neuer Eintrag **„Große Schrift"** im Zahnrad-Menü (je Tablet, Standard
    aus): noch größere Ansage, Schwarz auf Weiß, dunkleres Feldgrün unter
    den Spielernamen, größere Marken und Karten-Hinweise.
  - **Behoben:** In der Anordnung „übereinander" lief die Eröffnungsansage
    über Kopfzeile und Plus-Knopf hinaus. Sie wird jetzt eingepasst; reicht
    der Platz gar nicht, scrollt die Leiste.
  - **Behoben:** In Pause und Spielende schien die Ansage-Leiste als
    Geisterschrift hinter Countdown und Knöpfen durch.
  - Marke („Satzpunkt", „Verwarnung") und Karten-Hinweise sind auch ohne
    den Schalter etwas größer.

## v0.9.413

- **Keine falsche Pause mehr nach Freilos oder kampflosem Sieg.** Wurde
  eine Disziplin ausgelost, während ein Spieler schon in der Warteliste
  einer anderen Disziplin stand, bekam er wegen seines Freiloses sofort die
  volle Mindestpause (Eieruhr) — obwohl er gar nicht gespielt hatte. Freilos
  und kampflose Siege lösen jetzt keine Pause mehr aus und zählen auch bei
  „Zuletzt gespielt" nicht. Aufgabe und Disqualifikation schon.

## v0.9.412

- **Turnierleitung im Browser: Panel „Zeitplan".** Ein neues Panel zeigt
  groß, ob das Turnier im Zeitplan liegt: **„Im Zeitplan"**, **„18 min
  dahinter"** oder **„12 min davor"**. Gemessen wird am nächsten
  Zeitfenster, das noch nicht begonnen hat: voraussichtlicher Start gegen
  die in BTP geplante Zeit. Das Panel ist zunächst ausgeblendet —
  einschalten im Profil-Editor. Es braucht die eingeschaltete
  Startzeit-Prognose.

## v0.9.411

- **Turnierleitung im Browser: geplante Zeiten anzeigen.** Neues Häkchen
  **„Geplante Zeiten anzeigen"** im Profil (Standard aus): In der Warteliste
  steht an jedem Spiel die Zeit, zu der es in BTP angesetzt ist („geplant
  10:20"). An beendeten Spielen steht zusätzlich, wie viel später oder
  früher es tatsächlich aufs Feld ging („geplant 10:20 · +18 min"). So sieht
  man, ob das Turnier im Zeitplan liegt.

## v0.9.410

- **Meetingpoint: Größerer Titel.** „Meetingpoint" und der Hallenname oben
  auf der Seite wachsen auf großen Bildschirmen mit — so erkennt man auch von
  Weitem, wo der Meetingpoint ist. Auf Handys bleibt die Schrift wie bisher.

## v0.9.408

- **Meetingpoint: Spielbereite Partien werden grün.** Sind alle nötigen
  Personen eingecheckt, färbt sich die ganze Karte grün statt nur ihr Rand —
  gut zu sehen auch aus der Entfernung.

## v0.9.407

- **Ansage: Mit Schiedsrichter endet die Feld-Ansage wieder mit dem Feld.**
  Wurden Schiedsrichter oder Aufschlagrichter mitangesagt, hörte man zuletzt
  deren Namen. Jetzt folgt danach noch einmal das Feld („… Schiedsrichter:
  Anna Schulz. Aufschlagrichter: Bob Meier. Feld 3."). Das gilt auch für den
  Knopf „SR/AR ansagen". Ohne Schiedsrichter bleibt die Ansage unverändert.

## v0.9.406

- **Fernseher der Court-Monitore an- und ausschalten.** Auf der Seite
  „Court-Monitore" hat jeder Monitor an einem Raspberry Pi jetzt einen Knopf
  **TV an** / **TV aus**, dazu **Alle TVs an** und **Alle TVs aus** über der
  Liste (mit Hallen-Filter nur die einer Halle). Der Pi schaltet den
  Fernseher über das HDMI-Kabel (CEC). Voraussetzung: SD-Karte mit dem neuen
  Pi-Image (oder `setup-monitor.sh` erneut ausführen), HDMI-CEC am Fernseher
  eingeschaltet, Monitor im Hallennetz (nicht über die Cloud-Adresse). Nach
  einem Neustart des Pi geht der Fernseher wie bisher von selbst an.

## v0.9.405

- **Schiedsrichter: Die beim Aufruf zugeteilte Besetzung bleibt auf dem
  Feld.** Bisher konnte ein gerufenes Spiel beim Ruf aufs Feld einen anderen
  Schiedsrichter bekommen als den, der am Meetingpoint stand — sichtbar
  wurde das, wenn sich die Schiedsrichter-Liste inzwischen geändert hatte
  (z. B. jemand kam aus der Pause zurück). Ursache: Die Feldvergabe schrieb
  SR/AR nicht mit, und BTP wertet das als „keiner". Auch „Vom Feld nehmen"
  lässt die Besetzung jetzt stehen.

## v0.9.404

- **Ballzähler: Federball statt Schläger.** Am Zähl-Tablet und in der
  Turnierleitungssicht steht neben der Ballzahl jetzt ein Federball ohne
  Schläger (dasselbe Symbol wie auf Monitor und Tafel). Das bisherige
  🏸-Zeichen zeigte Schläger und Ball und las sich nicht eindeutig als
  „Bälle".

## v0.9.403

- **Tablet: Pausen-Ansicht aufgeräumt.** Die Knöpfe der Satz- und
  Behandlungspause stehen jetzt als eine Spalte gleicher Breite
  untereinander; „Weiterspielen" ist als Haupthandlung deutlich größer, die
  Nebenwege (Aufschlag festlegen, Korrektur, Seiten korrigieren, Aufgabe)
  sind einheitlich flach. Bisher war jeder Knopf nur so breit wie sein Text
  und unterschiedlich hoch. Reicht die Bildschirmhöhe nicht, lässt sich die
  Ansicht scrollen.

## v0.9.402

- **Schiri-Modus: Ansagen wörtlich nach dem Vokabular (Anhang 4, 06/2026).**
  Rückmeldung der Schiedsrichter: Im Doppel heißt es „X schlägt auf **zu** Y"
  (das „zu" fehlte), im Einzel nur „X schlägt auf" (bisher wurde auch dort
  ein Rückschläger genannt). Zwischen den Namen eines Doppels steht „und"
  statt „/". Eröffnung und Satzbeginn folgen der Satzform des Vokabulars
  („…, Null beide, bitte spielen.", „Zweiter Satz, null beide, bitte
  spielen."). Bei Aufgabe: „{Name} aufgegeben. Das Spiel wurde gewonnen von
  … mit …". In der Behandlungspause: „Das Spiel ist unterbrochen." Schwarze
  Karte: „disqualifiziert wegen unsportlichem Verhalten."

## v0.9.401

- **Schiri-Modus: „Satzpunkt" nur beim ersten Erreichen.** Die Ansage am
  Tablet nennt den Satz- bzw. Spielpunkt jetzt nur in dem Moment, in dem er
  entsteht („20 Satzpunkt 15"), und danach wieder den reinen Stand („20:16"),
  wie es das DBV-Vokabular vorsieht. Nach einem Gleichstand in der
  Verlängerung und an der Obergrenze („29 Satzpunkt beide") wird er erneut
  angesagt. Gilt für alle Zählweisen (21, 15, 11 Punkte). Das Abzeichen
  „Satzpunkt" bleibt sichtbar, solange er besteht.

## v0.9.400

- **Ballzähler: Schalter im Setup und Anzeige für die Turnierleitung.** Der
  neue Abschnitt „Ballzähler" im Setup schaltet das Zählen am Tablet ein
  (Standard aus). Die Turnierleitungssicht zeigt dann die gezählten Bälle an
  der Feldkachel und an beendeten Spielen. Beim Eintragen oder Korrigieren
  eines Ergebnisses lässt sich die Ballzahl angeben; ein leeres Feld lässt den
  Wert in BTP unverändert.

## v0.9.399

- **Bälle am Tablet zählen.** Ist der Ballzähler eingeschaltet, steht in der
  Kopfzeile des Zähl-Tablets **− 🏸 Zahl +**. Jeder neue Ball wird mit **+**
  getippt; die Zahl geht mit dem Ergebnis nach BTP. „Punkt zurück" ändert sie
  nicht, nach dem Übermitteln ist sie eingefroren. Der Schalter ist
  standardmäßig aus; der Setup-Schalter in der App folgt mit der nächsten
  Version.

## v0.9.398

- **Ballzahl in BTP bleibt erhalten.** Wer in BTP an einem Spiel von Hand die
  verbrauchten Bälle eingetragen hat, verlor die Zahl bisher, sobald bts-light
  dasselbe Spiel anfasste — beim Ruf aufs Feld, bei einer Zeilenfarbe, bei
  einer Schiedsrichter-Zuweisung oder beim Ergebnis. bts-light schreibt die
  Zahl jetzt bei jedem dieser Schritte unverändert zurück (gemessen am
  13.11.2026).
- **Wertung bleibt stehen.** Eine Zeilenfarbe oder eine Schiedsrichter-Änderung
  an einem bereits gewerteten Spiel konnte ihm in BTP den Sieger nehmen. Beides
  geht nicht mehr an gewertete Spiele; das TL-Web meldet es bei der Farbe.
  Auch „Feld freigeben" fasst ein schon gewertetes Spiel nicht mehr an, es
  räumt nur das Feld.
- **Vorarbeit für den Ballzähler am Tablet.** Übertragung und Prüfung der
  gezählten Bälle (0–99) sind eingebaut, Zähler und Schalter folgen mit den
  nächsten Versionen. Bis dahin ändert sich an Tablet und TL-Web nichts.

## v0.9.397

- **Pi-Monitore: Nur-Lese-Modus ausgebaut.** Der Schreibschutz der SD-Karte
  machte nach dem Pi Zero 2 W auch am Pi 3 Ärger. Das Pi-Image lässt die
  Karte jetzt immer beschreibbar; der zweite Neustart nach dem Einschalten
  entfällt. Strom abziehen geht weiterhin — der Pi schreibt im Betrieb nur
  sein kurzes Log. Karten mit dem bisherigen Image neu bespielen oder am PC
  die Datei `bts-schreiben-erlaubt.txt` auf dem Karten-Laufwerk anlegen.

## v0.9.396

- **Stream-Werbung für OBS.** Neben der Score-Leiste gibt es eine zweite
  durchsichtige Ebene für den Livestream: die Sponsoren mit dem Häkchen
  „Stream" — rotierend, nebeneinander oder als Laufband (Tempo langsam,
  mittel, schnell), auf Wunsch jedes Bild als Kachel in seiner Setup-Farbe.
  Die Adresse baut der neue Abschnitt „Stream-Werbung (OBS)" im Panel
  Monitore zusammen, fürs Hallennetz (`/stream/werbung`) und die Cloud.
  Startet das Relay neu oder bricht die Verbindung ab, bleiben die
  Sponsoren stehen.

## v0.9.395

- **Werbebilder: neues Häkchen „Stream".** Im Setup lässt sich je Werbebild
  festlegen, ob es in der kommenden Stream-Werbung für OBS erscheinen darf
  (voreingestellt aus). Die Auswahl reist auch in die Cloud. Die zugehörige
  OBS-Ebene mit rotierenden, nebeneinander stehenden oder durchlaufenden
  Sponsoren folgt mit der nächsten Version (Spec `stream-werbung`).

## v0.9.394

- **Pi Zero 2 W: Bild statt schwarzem Bildschirm.** Das neue Pi-Image
  schaltete den Schreibschutz (Nur-Lese-Modus) auch am Zero 2 W ein. Mit
  seinen 512 MB Arbeitsspeicher blieb der Bildschirm dann schwarz — mit
  abgeschaltetem Schreibschutz lief dieselbe Karte sofort. Jetzt lässt der
  Pi die Karte bei weniger als etwa 700 MB Arbeitsspeicher beschreibbar. Pi 3 B+
  und neuer behalten den Schreibschutz. Ein Zero mit dem älteren Image
  braucht das neue Image oder einmal von Hand am PC: auf dem Karten-Laufwerk
  `bts-schreiben-erlaubt.txt` anlegen und in `cmdline.txt` den Eintrag
  `overlayroot=tmpfs` löschen.

## v0.9.393

- **Court-Monitor: lange Namen werden kleiner statt abgeschnitten.** Passte
  ein Nachname nicht neben den Satzstand, blieb im dritten Satz mitunter
  nur „Tap…" stehen — besonders an HD-Ready-Fernsehern, an denen der Pi ein
  4:3-Bild ausgibt. Jetzt setzt die Anzeige den Namen so weit kleiner, bis
  er passt (höchstens bis zur halben Größe), und kürzt erst danach. Kurze
  Namen bleiben so groß wie bisher.
- **Pi: 16:9-Bild auch an HD-Ready-Fernsehern.** Meldet der TV dem Pi
  1024×768 als Wunschmodus, stellt ein neu eingerichteter Pi beim Start auf
  den größten 16:9-Modus um, den der TV anbietet — das Bild ist dann nicht
  mehr breitgezogen. Schon eingerichtete Pis brauchen dafür das
  Einrichtungsskript noch einmal oder das neue Image.

## v0.9.392

- **Keine „Deutsch / Englisch"-Leiste mehr auf den Pi-Monitoren.** Chromium
  hielt die Anzeige wegen der vielen Namen für englisch und blendete oben
  das Angebot zum Übersetzen ein. Die Schalter beim Browser-Start haben das
  nicht mehr verhindert. Jetzt lehnen alle Seiten (Monitor, Übersicht,
  Kombi, Tafel, Tablet, Turnierleitung …) die Übersetzung selbst ab — das
  wirkt nach dem App-Update auch auf schon eingerichteten Pis, ohne sie neu
  aufzusetzen; im Cloud-Modus sofort. Neu eingerichtete Pis schalten das
  Übersetzen zusätzlich per Browser-Richtlinie ab.

## v0.9.391

- **Messzeile für die Strecke zu badhub.** Im Diagnose-Log steht jetzt je
  Minute eine Zeile `badhub-Messung`: wie viele Nachrichten je Art
  hinausgingen, wie lange sie brauchten (Median, Maximum), wie groß die
  größte war und wie oft der Spielplan unverändert gesendet wurde. Nur
  Zahlen, keine Namen. Damit lässt sich nach dem nächsten Turnier
  entscheiden, wie die Strecke weiter entlastet wird. Die bisherige Messzeile
  je Sendung kam im Log nie an.

## v0.9.390

- **Das Dashboard sagt, wenn ein anderer PC dasselbe Turnier in der Cloud
  hält.** Läuft die Übertragung desselben Turniers versehentlich auf zwei
  PCs, bekam der zweite bisher keine Cloud-Verbindung — und nichts wies
  darauf hin. Jetzt erscheint oben in der App **„Ein anderer PC ist mit
  diesem Turnier verbunden"**, sobald das länger als 30 Sekunden so ist.
  Braucht den Relay ab v0.9.388.
- Lehnt der Relay den Upload der Werbebilder kurz ab (er ist beschäftigt
  oder hat den Turnier-PC noch nicht eingetragen), versucht die App es nach
  3 Sekunden erneut statt erst nach rund einer Minute.
- Damit ist die Spec `relay-haerten` umgesetzt (neunter und letzter
  Schritt).

## v0.9.389

- **Der Cloud-Relay vergisst ein Turnier, wenn der Turnier-PC lange weg
  ist** (wirkt mit dem Relay sofort). Bisher blieben Namen, Werbebilder und
  Listen im Speicher, solange irgendein Tablet verbunden war — notfalls
  tagelang. Jetzt gilt: Nach **60 Minuten** ohne Turnier-PC löscht der Relay
  die Turnierdaten. Ein Tablet, das noch am Feld hängt, behält seinen Stand
  (samt den Namen seines Spiels) und kann weiterzählen; kommt der Turnier-PC zurück, steht das Spiel nicht
  auf 0:0. Kommt er früher zurück, ist nichts verloren. Der Zugang zum
  Sprachdienst wird schon im Moment der Trennung vergessen. Außerdem behalten
  Cloud-Anzeigen ihre Zuweisung jetzt die ganze Zeit: Sie zeigen „Keine
  Verbindung zum Turnier-PC" statt nach wenigen Sekunden auf die
  Kopplungs-Seite zu fallen. Achter Schritt der Spec `relay-haerten`
  (ADR 0089).

## v0.9.388

- **Cloud-Anzeigen sagen ehrlich, wenn der Turnier-PC weg ist.** Verliert
  der Turnier-PC die Verbindung zur Cloud, zeigen Monitore, Zähltafel,
  Feld-Übersicht und „In Vorbereitung" 20 Sekunden lang weiter den letzten
  Stand — ein kurzer Wackler bleibt unsichtbar. Danach steht **„Keine
  Verbindung zum Turnier-PC"** auf dem Bildschirm, und der Stand wird
  abgedunkelt. Bisher blieb dort der alte Stand stehen oder eine leere Seite,
  beides sah aus wie „alles in Ordnung". Ist der Turnier-PC zurück, läuft die
  Anzeige von selbst weiter. Anzeigen im Hallennetz (LAN) sind nicht
  betroffen. Wirkt für Monitor, Tafel, Übersicht und „In Vorbereitung" mit
  dem Relay sofort, für die Kombi-Ansicht mit diesem App-Update. Siebter
  Schritt der Spec `relay-haerten` (ADR 0088).
- Ein zweiter Turnier-PC am selben Turnier bekommt vom Relay jetzt den Grund
  der Abweisung genannt (Vorbereitung für eine Meldung im Dashboard).

## v0.9.387

- **Der Cloud-Relay schützt sich gegen erfundene Turniere** (wirkt mit dem
  Relay sofort). Werbebilder und Logo nimmt er nur noch von einem Turnier
  an, dessen Turnier-PC verbunden ist; für alle Turniere zusammen gilt eine
  Obergrenze von 256 MiB. Im Relay-Log steht nur noch der Anfang der
  Turnier-Kennung, und Logdateien verfallen nach 30 Tagen. Für die Halle
  ändert sich nichts.
  Sechster Schritt der Spec `relay-haerten` (ADR 0090).

## v0.9.386

- **Ein hängendes Gerät kann den Cloud-Relay nicht mehr volllaufen lassen**
  (wirkt mit dem Relay sofort). Nahm ein Tablet, ein Monitor oder der
  Turnier-PC seine Nachrichten nicht ab — etwa bei einer sehr schlechten
  Leitung —, sammelte der Relay sie bisher unbegrenzt. Jetzt hat jede
  Verbindung einen festen Vorrat. Ist er voll, trennt der Relay dieses eine
  Gerät; es verbindet sich neu und bekommt den aktuellen Stand. Im normalen
  Betrieb kommt das nicht vor. Tablet-Nachrichten können den Turnier-PC dabei
  nie aus der Cloud werfen. Fünfter Schritt der Spec `relay-haerten`
  (ADR 0090).

## v0.9.385

- **Der Cloud-Relay nimmt nichts Übergroßes und nichts im Dauerfeuer mehr
  an** (wirkt mit dem Relay sofort). Bisher durfte eine einzelne Nachricht
  bis zu 64 MB groß sein, und ein Gerät konnte beliebig schnell senden. Jetzt
  gelten feste Obergrenzen je Verbindung — weit über allem, was ein Tablet,
  ein Monitor oder der Turnier-PC je sendet (auch 50 „zurück"-Schritte in
  schnellster Folge kommen durch). Zu große oder zu viele Angaben
  werden gekürzt oder verworfen und einmal im Relay-Log vermerkt; die
  Verbindung bleibt dabei bestehen. Getrennt wird nur bei offenkundigem
  Missbrauch. Für den Turnierbetrieb ändert sich nichts. Vierter Schritt der
  Spec `relay-haerten` (ADR 0090).

## v0.9.384

- **Cloud-Tablets: Zurück-Übernehmen funktioniert, und ein Tablet sperrt sich
  nicht mehr selbst aus** (wirkt mit dem Relay sofort). Übernahm ein zweites
  Tablet ein Feld und das erste holte es sich zurück, zählte das erste zwar
  weiter, seine Punkte kamen aber nicht an. Und ein Tablet, das an einem Feld
  ohne Spiel wartete, konnte sich bei seiner eigenen wiederholten Anmeldung
  aussperren, wenn der Turnier-PC gerade nicht verbunden war. Beides ist
  behoben.
- Der Relay räumt jetzt auf, was ein Tablet für ein Feld hinterlässt, das der
  Turnier-PC gar nicht kennt, und führt je Turnier höchstens 128 Felder. Eine
  Verbindung kann nur noch ein Feld belegen — vorher blieben bei mehreren
  Anmeldungen tote Feld-Einträge stehen, die das Turnier bis zum Neustart des
  Relays festhielten. Der Akkustand kommt nur noch vom zählenden Tablet.
  Dritter Schritt der Spec `relay-haerten`.

## v0.9.383

- **Der Punktverlauf geht bei badhub nicht mehr still verloren.** badhub
  verwirft den Verlauf eines Spiels, das es noch nicht kennt, und meldet
  trotzdem Erfolg — bts-light hielt ihn dann für übertragen und schickte ihn
  nie wieder. Jetzt wertet bts-light die Antwort aus und versucht es erneut,
  bis zu dreimal; danach wartet es auf die nächste Änderung oder den nächsten
  vollen Turnierstand. Lehnt badhub ein ganzes Paket ab, kommt beim nächsten
  Mal eine andere Auswahl dran, statt dass dieselben Spiele alle übrigen
  aufhalten. Außerdem baut bts-light den Verlauf nur noch für Spiele, die
  sich geändert haben, statt alle fünf Sekunden für alle. Spec
  `badhub-push-entkoppeln`, Schritt 4.

## v0.9.382

- **Der Hallenbetrieb wartet nicht mehr auf das Internet.** Bisher schickte
  der Abgleich mit BTP den Turnierstand selbst an badhub und wartete auf die
  Antwort. Antwortete badhub zäh oder gar nicht, kamen Feldvergabe,
  Schiedsrichter-Rotation, Zetteldruck und Ansagen entsprechend später dran.
  Jetzt übernimmt ein eigener Sender die Übertragung: Der Abgleich legt
  seinen Stand nur noch ab und läuft im gewohnten Fünf-Sekunden-Takt weiter.
  Liegt beim Sender noch ein älterer Stand, ersetzt ihn der neue.
- Die Statuszeile zählt „nächster Versuch in … s" jetzt herunter und zeigt im
  Gutfall „Verbunden – Liveticker aktuell". Ein BTP-Fehler hat weiter
  Vorrang. Zweiter Schritt der Spec `badhub-push-entkoppeln` (ADR 0086).

## v0.9.381

- **Störungen der Internet-Strecke kosten die Halle weniger.** Antwortete
  badhub nicht, versuchte bts-light es bisher alle fünf Sekunden mit dem
  vollen Turnierstand samt Logo, und jeder Versuch hielt den Abgleich mit BTP
  auf. Jetzt wächst der Abstand zwischen den Versuchen (5, 10, 20, 40, dann
  60 Sekunden), sie gehen ohne Logo hinaus, und Meldeliste, Spielplan und
  Punktverlauf warten, bis die Strecke wieder steht. In der Statuszeile steht
  dann „Internet-Strecke gestört — Halle läuft weiter".
- **Ein falsches Passwort sperrt die Halle nicht mehr aus.** Lehnt badhub das
  Passwort ab, hält die Übertragung an, bis die Einstellungen gespeichert
  werden — vorher lief sie weiter, und badhub sperrte die Hallen-Adresse nach
  wenigen Sekunden für eine Viertelstunde, bei längerem Betrieb für einen Tag.
  Sperrt badhub trotzdem, wartet bts-light die genannte Zeit ab (höchstens
  eine Stunde) und nennt in der Statuszeile die Uhrzeit des nächsten Versuchs.
- **Eine Anmeldeseite im WLAN gilt nicht mehr als Erfolg.** Antwortet statt
  badhub die Anmeldeseite eines Hotel- oder Hallen-WLANs, hielt bts-light die
  Daten bisher für übertragen.
- BTP- und Übertragungsfehler stehen jetzt im Diagnose-Log: je Wechsel eine
  Zeile statt keiner oder einer alle fünf Sekunden. Erster Schritt der Spec
  `badhub-push-entkoppeln` (ADR 0086).

## v0.9.380

- **Der Verbindungsaufbau zur Cloud hängt nicht mehr fest.** Hinter einem
  Hotel- oder Hallen-WLAN mit Anmeldeseite konnte der Versuch, den Relay zu
  erreichen, unbegrenzt stehen bleiben. Jetzt gibt der Turnier-PC nach zehn
  Sekunden auf und versucht es erneut. Die Pause zwischen den Versuchen
  wächst wie bisher bis 30 Sekunden, springt aber erst zurück, wenn die
  Verbindung eine halbe Minute gehalten hat — vorher genügte der bloße
  Aufbau, und eine sofort wieder geschlossene Verbindung wurde im
  Sekundentakt neu versucht. Ist der Platz des Turnier-PCs am Relay noch
  belegt (etwa nach einem Netzwechsel), fragt er höchstens alle fünf Sekunden
  nach. Dasselbe gilt für die Verbindung der fernen Halle. Zweiter Schritt
  der Spec `relay-haerten`.

## v0.9.379

- **Ein träges BTP wirft den Turnier-PC nicht mehr aus der Cloud.** Kam ein
  Ergebnis von einem Cloud-Tablet, wartete die Verbindung zum Relay bisher,
  bis es in BTP stand. Dauerte das länger als 15 Sekunden — etwa während die
  Turnierdatei für badhub kopiert wurde —, hielt der Relay den Turnier-PC für
  tot und trennte ihn; alle Cloud-Tablets und -Monitore hingen dann kurz in
  der Luft. Ergebnisse werden jetzt je Feld nacheinander im Hintergrund
  geschrieben, die Verbindung bleibt dabei ansprechbar. Auch das Hochladen
  der Werbebilder und der Abgleich der Monitor-Zuweisungen halten sie nicht
  mehr auf; der Bilder-Upload hat zwei Minuten Zeit statt 15 Sekunden und
  wartet nach einem Fehlschlag länger, bevor er es wieder versucht. Erster
  Schritt der Spec `relay-haerten` (ADR 0091).

## v0.9.378

- **Gerätewechsel zwischen Hallennetz und Cloud ohne Verlust.** Zählte ein
  Tablet über die Cloud und übernahm ein Tablet im Hallennetz dasselbe Feld,
  bekam es bisher nur den Satzstand, nicht die „zurück"-Schritte und den
  Punktverlauf. Der Relay reicht den vollen Stand eines Cloud-Tablets jetzt
  an den Turnier-PC weiter. Nach einem Neustart des Relays gibt der
  Turnier-PC ihn einmal zurück, sodass auch ein Ersatzgerät in der Cloud ihn
  wieder bekommt. Drei Sperren verhindern, dass sich die beiden Wege
  gegenseitig einen älteren Stand unterschieben. Letzter Schritt der Spec
  `tablet-stand-robust` (ADR 0083).

## v0.9.377

- **Ein Ersatz-Tablet beginnt nicht mehr bei 0:0.** Fiel ein Zähl-Tablet
  mitten im Spiel aus und meldete sich ein anderes Gerät am selben Feld an,
  startete es bisher bei 0:0 und überschrieb damit den gesicherten Stand.
  Jetzt übernimmt es den Stand des ausgefallenen Geräts samt den letzten
  „zurück"-Schritten. Gibt es keinen gesicherten Stand mehr — etwa nach einem
  Neustart des Turnier-PCs —, steigt es mit den Sätzen ein, die der
  Turnier-PC kennt, und fragt nur die Aufstellung neu ab. Kommt das alte
  Gerät später zurück, gilt der Stand, der weiter ist. Wer am selben Gerät
  offline einen Punkt zurückgenommen hat, bekommt ihn nicht wieder. Ein noch
  offenes Ergebnis des ausgefallenen Geräts stellt das Ersatzgerät gleich
  weiter zu. Vierter Schritt der Spec `tablet-stand-robust` (ADR 0083).

## v0.9.376

- **Ein altes Ergebnis blockiert nicht mehr das nächste Spiel.** Konnte ein
  Tablet sein Ergebnis nicht zustellen und kam schon das nächste Spiel aufs
  Feld, blieb „Ergebnis übermitteln" dort gesperrt. Jetzt wird das alte
  Ergebnis **geparkt**: Es steht als oranges Band unten am Tablet
  („Ergebnis von Spiel Nr. … nicht zugestellt — Turnierleitung informieren"),
  wird im Hintergrund weiter zugestellt und überlebt Neuladen und Leeren des
  Felds. Steht für das Spiel in BTP schon ein Ergebnis, meldet der Turnier-PC
  das neu als „überholt" — das Band verschwindet dann von selbst („… stand
  schon in BTP"). Kommt das Spiel auf dasselbe Feld zurück, fragt das Tablet:
  „Jetzt senden" oder „Verwerfen". Dritter Schritt der Spec
  `tablet-stand-robust` (ADR 0085).

## v0.9.375

- **Punktverlauf und Schiedsrichterzettel sind nach einem Verbindungsabriss
  wieder vollständig.** Fehlten bisher Ballwechsel oder eine Karte, weil das
  Internet oder der Turnier-PC kurz weg war, blieb die Lücke oft für immer —
  vor allem, wenn das Ergebnis schon übermittelt war. Das Tablet schickt
  Verlauf und Zettel-Ereignisse jetzt zusätzlich komplett, sobald der
  Turnier-PC das Spiel (wieder) meldet, unmittelbar vor dem Ergebnis und
  einmal danach. Der Turnier-PC nimmt diesen Abgleich noch zwei Minuten nach
  dem Spielende an, auch wenn auf dem Feld schon das nächste Spiel liegt; er
  kann den abgeschlossenen Verlauf dabei nur ergänzen, nicht kürzen oder
  umschreiben. Zweiter
  Schritt der Spec `tablet-stand-robust` (ADR 0085).

## v0.9.374

- **Tablet-Stand: kleiner und nie mehr still verworfen.** Das Zähl-Tablet
  sichert seinen Spielstand bei jedem Punkt beim Turnier-PC bzw. in der Cloud,
  damit ein Ersatzgerät das Spiel übernehmen kann. Dieser Stand ist jetzt
  rund 24 KB groß statt 61–590 KB — bei unverändert 50 Schritten „zurück". In
  der Cloud ging er vorher ab 64 KB kommentarlos verloren (im Schiri-Modus mit
  Karten schon ab Mitte des zweiten Satzes); Monitore zeigten dann einen alten
  Aufschlag, und ein Ersatzgerät bekam einen alten Stand. Wird ein Stand doch
  einmal zu groß, steht das jetzt im Protokoll. Hallen-Monitore in der Cloud
  bekommen außerdem keine Karten-Ereignisse mehr mitgeschickt. Erster Schritt
  der Spec `tablet-stand-robust` (ADR 0084).

## v0.9.373

- **Schiedsrichterzettel schon beim Aufruf drucken.** Unter „Zettel
  automatisch drucken" gibt es die Auswahl „Drucken: bei der Feldvergabe /
  schon beim Aufruf in die Vorbereitung". Beim Aufruf kommt der Zettel,
  sobald das gerufene Spiel einen Schiedsrichter hat — sonst, sobald einer
  zugeteilt wird. Wechselt der Schiedsrichter vor der Feldvergabe, kommt nach
  20 Sekunden ein neuer Zettel, bei der Feldvergabe sofort; wird er entfernt,
  gibt es eine Warnung. Umschalten mitten im Turnier druckt keinen Schwall.
  Voreinstellung bleibt die Feldvergabe.

## v0.9.372

- **Vorabzettel nennt den richtigen Schiedsrichter.** Der leere
  Schiedsrichterzettel eines Spiels, das noch auf kein Feld gegangen ist,
  zeigt jetzt dieselben Schiedsrichter wie Warteliste und Meetingpoint —
  auch direkt nach einer Umteilung, die BTP noch nicht übernommen hat.
  Dazu trägt er die Halle des Aufrufs und das Druckdatum. Erster Schritt
  zum Zettel-Druck beim Aufruf (Spec `zettel-druck-bei-aufruf`, ADR 0082).

## v0.9.371

- **Suche in der Turnierleitungs-Seite mit der Tastatur.** Die Pfeiltasten
  wählen einen Treffer, Enter springt hin. Enter ohne Auswahl springt gleich
  zum ersten Treffer — auch direkt nach dem Tippen, ohne auf die Liste zu
  warten. Escape im Suchfeld leert den Begriff.

## v0.9.370

- **TL-Web: „Spiel komplett ansagen".** Im ⋯-Menü jeder belegten Feldkachel
  lässt sich das Spiel jetzt jederzeit noch einmal vollständig ansagen —
  auch wenn es schon läuft oder der letzte Aufruf gesprochen ist. Es zählt
  nicht als Aufruf. Braucht den Relay-Stand dieses Merges.

## v0.9.369

- **Gelbe Aufrufmarke bleibt stehen.** Gerufene Spiele verloren ihre gelbe
  Farbe in BTP, sobald ihnen Schiedsrichter zugeteilt wurden. Eine Messung
  ergab: BTP setzt bei jedem Spiel-Write Feld, Schiedsrichter,
  Aufschlagrichter und Farbe neu, und was im Write fehlt, wird gelöscht.
  Schiedsrichter- und Farb-Writes schicken die übrigen Felder jetzt so mit,
  wie BTP sie gerade zeigt — oder wie bts-light sie eben selbst geschrieben
  hat, denn BTP zeigt einen Write erst nach bis zu einer Sekunde.
- **Farbe setzen nimmt kein Feld mehr weg.** Aus demselben Grund nahm eine
  Zeilenfarbe aus der Turnierleitungs-Seite einem laufenden Spiel Feld und
  Schiedsrichter und einem wartenden Spiel seine Besetzung. Behoben.

## v0.9.368

- **Spielersuche in der Turnierleitungs-Seite.** Oben in der Kopfleiste
  steht ein Suchfeld „Spieler oder SR suchen". Es findet alle Spiele einer
  Person im ganzen Turnier — am Feld, in der Warteliste (mit erwarteter
  Startzeit) und beendet (mit Ergebnis), auch vom Vortag. Ein Tipp springt
  zur Zeile. Schiedsrichter werden mit eingeschaltetem
  Schiedsrichter-Betrieb gefunden. Im Profil abschaltbar
  („Spielersuche zeigen"). Die Suche läuft am Turnier-PC; über die Cloud
  reicht der Relay sie nur durch.

## v0.9.367

- **Schiedsrichter-Write löscht kein Feld mehr.** Eine Messung an BTP
  ergab: Jeder Schiedsrichter-Write setzt das Feld des Spiels auf den Wert
  im Write. Vergab die Turnierleitung in BTP von Hand ein Feld, während
  bts-light gerade SR/AR für dasselbe Spiel schrieb, war das Feld wieder
  weg. bts-light liest den BTP-Stand jetzt unmittelbar vor jedem
  Schiedsrichter-Write neu und schreibt das Feld von diesem Moment mit.

## v0.9.366

- **Cloud-Ansage in Teilen (spart Zeichen).** Neues Häkchen „Ansage in Teilen
  vertonen" auf der Seite „Ansagen", voreingestellt aus. Feld, Disziplin,
  Runde und Namen werden einzeln vertont und gemerkt — wiederkehrende Teile
  kosten beim Anbieter nur einmal, geschätzt 50–60 % weniger Zeichen. Die
  Stimme kann zwischen den Teilen leicht anders klingen; bitte vor dem
  Turnier anhören.

## v0.9.365

- **TL-Web: AR-Reihenfolge und Rolle.** Bei „Getrennte Listen" zeigt die
  Turnierleitungs-Seite auch die AR-Reihenfolge, ziehbar wie die SR-Liste.
  Im Dialog einer Person lässt sich die Rolle wählen (SR und AR / nur SR /
  nur AR).
- Cloud: Der Relay kommt mit dem Deploy beim Merge — vor dem App-Update.

## v0.9.364

- **Vorschau „als Nächstes SR/AR".** Die Schiedsrichter-Liste am Turnier-PC
  und im TL-Web zeigt, wen die Automatik als Nächstes einsetzen würde —
  passend zum Einteilungsprinzip und zur Rolle. Im TL-Web steht oben
  „nächster SR: … · AR: …".
- **Getrennte Listen am Turnier-PC:** In diesem Modus zeigt das
  Schiedsrichter-Panel eine SR- und eine AR-Liste, jede einzeln umsortierbar.
- TL-Web: Marke „nur SR"/„nur AR" in der Liste und im Einteilungsdialog.

## v0.9.363

- **Tablet als Meetingpoint auslegen.** Die Feldwahl der Tablets (`/felder`)
  zeigt bei eingeschaltetem Meetingpoint eine Kachel **Meetingpoint**. Nach
  der PIN zeigt das Tablet die Meetingpoint-Seite, ohne ein Feld zu belegen.
  Fällt es nach einem WLAN-Aussetzer auf die Feldwahl zurück, bringt der
  Knopf **Zurück zum Meetingpoint** es ohne PIN wieder hin. Im Zahnrad der
  Anzeige führt **Zur Feldwahl** zurück zum Zählen. Nur im Hallennetz.

## v0.9.362

- **Einteilungsprinzip im Setup wählbar.** Unter „Schiedsrichter":
  Abwechselnd (Standard), Rollenwechsel (jeder macht abwechselnd SR und AR)
  oder getrennte Listen für SR und AR.
- **Rolle je Schiedsrichter:** In der Schiedsrichter-Liste „SR und AR",
  „nur SR" oder „nur AR". Die Automatik hält sich daran; wer von Hand gegen
  die Rolle einteilt, sieht die Warnung „SR: nur AR" bzw. „AR: nur SR".
- Der veraltete Hinweis „wird gerade schrittweise ausgebaut" im Setup ist weg.

## v0.9.361

- **Meetingpoint-Seite zeigt den Aufschlagrichter.** Unter dem
  Schiedsrichter einer gerufenen Partie steht jetzt auch der
  Aufschlagrichter — nur zur Information, einchecken muss er sich nicht.
- Cloud: Die Seite und der Relay kommen mit dem Relay-Deploy beim Merge.

## v0.9.360

- **Die Aufruf-Ansage nennt Schiedsrichter und Aufschlagrichter.** „In
  Vorbereitung … Bitte in Halle A. Schiedsrichter: … Aufschlagrichter: …" —
  nur beim ersten Aufruf, nach dem Häkchen für die Besetzungs-Ansage. Auch
  der Knopf „Ansage" im Vorbereitungs-Tab nennt sie.
- **Vorbereitungs-Tab:** Unter einem gerufenen Spiel steht „SR: … · AR: …".
  Der Zusatz „vorläufig" am Meetingpoint-Schiedsrichter entfällt — seit
  v0.9.359 ist die Zuteilung beim Aufruf fest.

## v0.9.359

- **Schiedsrichter und Aufschlagrichter schon beim Aufruf.** Wird ein Spiel
  in Vorbereitung gerufen, teilt die Rotation SR und AR fest zu — auch ohne
  Meetingpoint. Die beiden stehen sofort an der gerufenen Zeile und in BTP und
  können sich vor dem Feldaufruf treffen. Wer frei wird, rückt an die
  vorderste gerufene Partie mit Lücke nach. Rücknahme des Aufrufs gibt die
  Zuteilung wieder frei; Einteilungen von Hand bleiben.
- Der bisherige „vorläufige" Meetingpoint-Schiedsrichter entfällt; ein noch
  gespeicherter wird einmalig übernommen.

## v0.9.358

- **„Ohne Schiedsrichter" bleibt stehen.** Setzt die Turnierleitung ein
  wartendes Spiel auf „Ohne Schiedsrichter", bekommt es auch später keinen
  vorläufigen Schiedsrichter mehr zugeteilt. Bisher konnte der
  Meetingpoint die Lücke im nächsten Takt wieder füllen.
- **TL-Web-Warteliste zeigt Umteilungen sofort.** Die Marke „SR: … · AR: …"
  an wartenden Spielen zeigt die frische Einteilung, nicht mehr erst den von
  BTP bestätigten Stand.
- Messwerkzeug für BTP (Schiedsrichter an Spielen ohne Feld) als Vorbereitung
  der Zuteilung beim Aufruf.

## v0.9.357

- **Schiedsrichter-Paare tauschen die Dienste.** Nach Spielende rücken
  Aufschlagrichter und Schiedsrichter in dieser Folge ans Ende der Rotation.
  Kommt das Paar wieder dran, wird der bisherige Aufschlagrichter
  Schiedsrichter und umgekehrt. Bisher bekamen dieselben Leute immer wieder
  denselben Dienst.
- **Rotationsmodus wirkt** (noch ohne Auswahl im Setup, kommt mit der
  nächsten Version): getrennte SR-/AR-Listen, abwechselnd (Standard) oder
  Rollenwechsel je Person; die Rolle „nur SR"/„nur AR" wird beachtet, auch
  beim vorläufigen Meetingpoint-Schiedsrichter.

## v0.9.356

- **Vorbereitung Rotationsmodus (Schiedsrichter).** Unsichtbarer Unterbau für
  die drei Einteilungsprinzipien (getrennte Listen, abwechselnd,
  Rollenwechsel; ADR 0079): Einstellung `officials.rotation_mode` (Standard
  „Abwechselnd"), Einsatzrolle je Official und eine eigene AR-Liste. Am
  Verhalten der Rotation ändert sich in dieser Version noch nichts.

## v0.9.355

- **Schiedsrichter in der TL-Web-Warteliste einteilen.** Im ⋮-Menü jeder
  Wartelisten-Zeile steht „Schiedsrichter einteilen", auch an offenen
  Paarungen. Der Dialog nennt Spielnummer und Paarung, wählt die aktuelle
  Besetzung vor und kennzeichnet „(im Dienst)", „(reserviert Sp. N)" und
  „(Pause)". Die eingeteilte Person ist für dieses Spiel reserviert. Der
  Eintrag erscheint nur an einem Turnier-PC ab v0.9.354.
- **SR und AR tauschen:** Wählt man an Kachel oder Warteliste als
  Schiedsrichter den bisherigen Aufschlagrichter (oder umgekehrt), tauscht
  der Dialog beide, ohne dass eine Person kurz beides wäre. Eine Ablehnung
  des Turnier-PCs erscheint als Meldung, die Auswahl springt auf den
  gespeicherten Stand zurück.
- **Schiedsrichter-Liste im TL-Web:** Marke „reserviert Sp. N"; die Vorschau
  „nächster: …" überspringt Reservierte.
- Cloud: Die Seite kommt mit dem Relay-Deploy beim Merge.

## v0.9.354

- **Schiedsrichter-Einteilung wird geprüft.** Der Turnier-PC lehnt eine
  Einteilung (TL-Web und Desktop) mit verständlicher Meldung ab, wenn das
  Spiel schon beendet ist oder im Turnierstand fehlt, die Person nicht in der
  BTP-Liste steht oder dieselbe Person Schiedsrichter und Aufschlagrichter
  desselben Spiels wäre. Dann wird nichts gespeichert. Wer SR und AR tauschen
  will, löst zuerst einen der beiden Dienste.
- **Warnungen an der Warteliste:** Die SR-Marke eines wartenden Spiels warnt
  zusätzlich bei „SR doppelt" (an zwei wartenden Spielen eingeteilt) und
  „SR in Pause".
- **Desktop-App:** Die Schiedsrichter-Liste zeigt „reserviert Sp. N" für
  Personen, die für ein wartendes Spiel eingeteilt sind.
- Vorarbeit für die Einteilung direkt an der TL-Web-Warteliste (folgt mit dem
  nächsten Relay-Deploy): Der Turnier-PC meldet die Fähigkeit und liefert die
  Besetzung auch an offenen Paarungen. Das Protokoll nennt
  „Schiedsrichter für Spiel N (Warteliste)" statt „(Feld 0)".

## v0.9.353

- **Walkover zählt nicht mehr als Schiedsrichter-Einsatz.** Ein kampflos
  entschiedenes Spiel erscheint weder im Einsatz-Zähler (TL-Web und Desktop)
  noch in der Einsatz-Liste eines Schiedsrichters. Aufgabe und
  Disqualifikation zählen weiter. **Statistik-Änderung:** Wer im laufenden
  Turnier Walkover-Spiele in der Besetzung hatte, sieht nach dem Update einen
  kleineren Zähler. Die Rotation bleibt unverändert.

## v0.9.352

- **Fest eingeteilte Schiedsrichter bleiben für ihr Spiel reserviert.** Wer
  für ein wartendes Spiel als Schiedsrichter oder Aufschlagrichter feststeht
  (von Hand eingeteilt oder in BTP vorab eingetragen), wird von der Rotation
  und von der vorläufigen Zuteilung des Meetingpoints nirgends sonst
  eingesetzt, bis sein Spiel beendet ist. Das gilt für Spiele, die heute oder
  früher angesetzt sind oder keine Ansetzung haben.
- **Die automatische Feldvergabe wartet auf den Schiedsrichter.** Pfeift der
  eingeteilte Schiedsrichter noch auf einem anderen Feld, kommt sein Spiel
  erst danach aufs Feld; die Automatik nimmt solange das nächste. Die
  Vergabe von Hand bleibt jederzeit möglich.
- **Achtung bei laufenden Turnieren:** Mit diesem Update nehmen alle
  BTP-Vorabeinträge für heute ihre Schiedsrichter sofort aus der Rotation.
  Wer viele Schiedsrichter in BTP vorab einträgt, spielt das Update am besten
  vor Turnierbeginn ein. Ohne Schiedsrichter-Betrieb ändert sich nichts.

## v0.9.351

Rückmeldungen der Schiedsrichter vom ersten echten Einsatz des Schiri-Modus:

- **„Satzpunkt" statt „Satzball".** Die Ansage nennt den Satz- bzw.
  Spielpunkt jetzt im Wortlaut des DBV-Vokabulars zwischen den Ständen
  („20 Satzpunkt 6", „29 Satzpunkt beide"). Auch die Verlängerung bis 29:29
  wird richtig erkannt. Im TL-Web heißen die Abzeichen ebenso.
- **„Feldseiten wechseln" nur noch im Entscheidungssatz.** Nach einem Satz
  sagt die Ansage keinen Seitenwechsel mehr an. Bei der Punktepause im
  Entscheidungssatz kommt „Feldseiten wechseln" dagegen neu dazu.
- **Aufschlag und Annahme schon in der Satzpause.** Im Doppel lassen sich
  Aufschläger und Annehmer des nächsten Satzes während der Pause eintragen.
- **Einspielzeit groß.** Nach abgeschlossener Wahl zeigt das Tablet die
  Einspielzeit groß an, bis der erste Ballwechsel gespielt ist, auch ohne
  Schiri-Modus. Nach 2 Minuten wird sie rot.
- **Court-Monitor: Die Aufruf-Uhr verschwindet, sobald gespielt wird.**
  Bisher lief sie das ganze Spiel über weiter und blinkte rot.
- **Felder ohne Tabletbedienung rufen keinen Bediener mehr auf.** Ist für
  ein Feld „Bediener" abgeschaltet, nennt und sagt bts-light dort auch den
  Verlierer des Vorspiels nicht mehr als Tabletbedienung an.

## v0.9.350

- **Umteilen eines Schiedsrichters ersetzt den Eintrag in BTP.** Stand in
  BTP schon ein Schiedsrichter oder Aufschlagrichter am Spiel und die
  Turnierleitung teilte jemand anderen ein (Feld-Kachel im TL-Web oder
  Turnier-PC), verwarf bts-light die neue Einteilung, ohne sie nach BTP zu
  schreiben. Jetzt geht sie nach BTP und ersetzt den alten Eintrag. Ändert
  danach jemand die Besetzung direkt in BTP, gilt BTP.

## v0.9.349

- **Feldzuweisung in BTP geht nicht mehr verloren, wenn ein Schiedsrichter
  mitreist.** Legte die automatische Feldvergabe ein Spiel aufs Feld, an
  dem bts-light schon einen Schiedsrichter eingetragen hatte (z. B. den
  vorläufigen SR des Meetingpoints), konnte direkt danach ein zweiter
  Schreibvorgang die frische Feldzuweisung in BTP wieder löschen. Der
  Schiedsrichter-Abgleich wartet jetzt, bis BTP die Feldzuweisung bestätigt.

## v0.9.348

- **Schiedsrichter in der Warteliste des TL-Web.** Steht für ein wartendes
  Spiel schon ein Schiedsrichter oder Aufschlagrichter fest (in BTP vorab
  eingetragen oder von Hand zugewiesen), zeigt die Zeile „SR: … · AR: …",
  bei einem Konflikt in Warnfarbe. Bisher erschien die Besetzung erst, wenn
  das Spiel auf dem Feld stand. Zuweisen in der Warteliste folgt.

## v0.9.347

- **Wer zuerst gerufen ist, kommt zuerst aufs Feld.** Gerufene Spiele („In
  Vorbereitung" bzw. zum Meetingpoint) gehen jetzt in der Reihenfolge ihres
  Aufrufs aufs Feld, nicht mehr nach der Spielliste. Ein später nachgeholtes
  Spiel drängelt sich nicht mehr vor die Wartenden. Das gilt auch ohne
  Meetingpoint. Ein Spiel, das in der Warteliste nach oben gezogen wurde, wird
  als Nächstes gerufen und stellt sich dann hinten an. Kann die erste Gerufene
  gerade nicht aufs Feld (Spieler noch auf dem Feld, im strikten Modus nicht
  vollständig), kommt die nächste dran.
- **Gerufene umsortieren:** im TL-Web am Griff oder über das ⋮-Menü
  („An den Anfang der Gerufenen", „Eine Position nach oben/unten"), in der
  Desktop-App im Block „In Vorbereitung" (Griff und Pfeile). Im
  Mehr-Hallen-Turnier jeweils innerhalb der Aufruf-Halle.
- **Meetingpoint: „Aufgerufen – Feld 3".** Kommt eine Partie aufs Feld, bleibt
  ihre Karte noch 2 Minuten gelb oben stehen und nennt das Feld.
- Ein einzelner Abruf, in dem BTP eine Paarung leer meldet, kostet einen Aufruf
  nicht mehr seinen Platz. Gelöscht wird erst nach drei Abrufen.
- Beim ersten Start nach dem Update werden schon gerufene Spiele einmal so
  geordnet, wie sie bisher vergeben worden wären. So springt mitten im
  Turnier nichts.

## v0.9.346

- **Meetingpoint: Reihenfolge wie auf dem Feld.** Die Meetingpoint-Seite
  sortiert die gerufenen Partien jetzt so, wie sie aufs Feld kommen — nach der
  Spielliste samt Umsortierung im TL-Web. Bisher stand der älteste Aufruf
  oben; vergeben wurde aber nach der Spielliste. Eine Partie, die die
  Aufruf-Automatik übersprungen und später nachgeholt hatte, stand deshalb
  unten, kam aber vor allen anderen aufs Feld. In der Cloud wirkt die
  Änderung, sobald der Relay und die App aktualisiert sind.

## v0.9.345

- **Meetingpoint: „Feld frei in ca. 6 min".** Jede gerufene Partie zeigt auf
  der Meetingpoint-Seite, wann nach der Prognose ein Feld für sie frei wird —
  bei unsicherer Prognose mit „(grob geschätzt)", am Ende „Feld wird jetzt
  frei". Voraussetzung: Startzeit-Prognose eingeschaltet. In der Cloud
  erscheint die Zeile, sobald der Relay aktualisiert ist.

## v0.9.344

- **Turnierleitung (Web): Profil-Editor aufgeräumt.** Die Einstellungen eines
  Profils stehen jetzt in Gruppen — **Aufbau der Seite** (Spalten und
  Panels), **Spielangaben**, **Spieler**, **Spielliste**, **Felder** und
  **Spielzeiten** — statt in einer langen Häkchenliste. Erläuterungen stehen
  klein unter dem Häkchen, die Spaltenzahl wird nebeneinander gewählt, und
  **Speichern** bleibt beim Scrollen unten sichtbar. An den Einstellungen
  selbst ändert sich nichts.

## v0.9.343

- **Tablet-App: Akku ohne Turnier-PC.** Findet die Kiosk-App keinen
  Turnier-PC (etwa zu Hause nach dem Turnier), zeigt die Wartekarte rechts
  oben den Akkustand.
- **Tablet-App: einfacher raus.** Das versteckte Menü öffnet jetzt auch mit
  **drei Fingern, zwei Sekunden irgendwo gehalten** (danach die Kiosk-PIN) —
  die Ecke links oben war auf der Zählseite oft belegt. Der Menüpunkt heißt
  jetzt „Kiosk verlassen und App schließen".

## v0.9.342

- **Turnierleitung (Web): „Zuletzt gespielt".** Neues Häkchen im Profil
  „Zuletzt gespielt zeigen": An jeder Seite einer wartenden oder gerufenen
  Paarung steht dann, wie lange ihr letztes Spiel her ist („vor 42 min") —
  unabhängig von der Pflichtpause. Walkover zählen nicht. Standard: aus.

## v0.9.341

- **Neue Hallen-Anzeige „Spielfolge".** Ein TV zeigt alle laufenden Spiele und
  die nächsten Spiele der Warteliste (Standard 19, je Gerät einstellbar) — in
  der Reihenfolge der Turnierleitung, mit Platznummer, voraussichtlicher
  Startzeit und „In Vorbereitung". Drei Anordnungen zur Wahl; passt die Liste
  nicht auf den Bildschirm, läuft sie langsam durch. Einrichten im Dashboard
  unter Court-Monitore → „Spielfolge". Zunächst nur im LAN-Betrieb.

## v0.9.340

- **Werbebilder füllen den Monitor.** Im Leerlauf eines Court-Monitors wird
  jedes Werbebild jetzt immer bis an den Rand aufgezogen — volle Breite oder
  volle Höhe, je nach Seitenverhältnis. Bisher blieben kleine Bilder in
  ihrer Originalgröße klein in der Mitte stehen. Mit „Feld zeigen" bleibt
  der Rand für die Feldbezeichnung wie gewohnt frei.

## v0.9.339

- **Neue Liveticker-Kachel: DBV-Gruppe Nord.** In den Einstellungen steht
  jetzt eine elfte Verbands-Kachel „GR-NO“ für Turniere, die auf badhub unter
  der Gruppe Nord geführt werden — etwa die Norddeutschen Meisterschaften.
  Damit verlinken sich Turnierseite und Liveticker, und die TP-Datei wird
  angenommen; über die BVBB-Kachel ginge beides nicht, weil das Turnier nicht
  zum BVBB gehört.

## v0.9.338

- **Gemini auf 3.8 umgestellt.** Google schaltet die bisherigen
  Gemini-Sprachmodelle am 17.11.2026 ab. Zur Auswahl stehen jetzt
  „Gemini 3.8 Flash TTS" und das günstigere „Gemini 3.8 Flash-Lite TTS";
  eine alte Gemini-Auswahl wird automatisch auf 3.8 Flash umgestellt. Die
  Sprechanweisung steht jetzt getrennt vom Text und wird nicht mehr
  mitgesprochen.
  Ansage-Slaves mit Gemini bitte mit aktualisieren: Ein älterer Slave
  erkennt die neuen Gemini-Werte nicht und spricht dann mit der Ersatzstimme.

## v0.9.337

- **Verbrauch der Cloud-Stimme sichtbar.** Auf der Seite „Ansagen" zeigt ein
  Zähler je Tag und Dienst, wie viele Zeichen an Azure, ElevenLabs, OpenAI
  oder Gemini gingen und wie viele Ansagen aus dem Cache kamen — damit nach
  einem Turnier feststeht, welches Kontingent man wirklich braucht. Es werden
  nur Zahlen gespeichert, keine Namen.
- **Ansage-Seiten zahlen Wiederholungen nicht doppelt.** Nachruf, „nochmal"
  oder dieselbe Ansage in einer zweiten Halle kommen jetzt aus einem kurzen
  Zwischenspeicher im Arbeitsspeicher statt neu vom Anbieter.

## v0.9.336

- **Weitere Ansage-Stimmen: ElevenLabs, OpenAI, Gemini.** Auf der Seite
  „Ansagen" lässt sich die Cloud-Stimme jetzt zwischen Azure, ElevenLabs (v2,
  v3, v4, Flash v2.5), OpenAI und Gemini umschalten — bei eingerichtetem
  Dienst sofort, ohne Speichern, zum Vergleichen in der Halle. Die neuen
  Dienste bekommen die Namen so, wie sie in BTP stehen, und nur die eigenen
  Aussprache-Korrekturen. Ohne Schlüssel oder bei einem Fehler spricht die
  Windows-Stimme. Die Schlüssel bleiben beim Identitäts-Export außen vor; an
  Ansage-Slaves geht nur der Zugang des gewählten Dienstes. Der Knopf
  „Dienste prüfen" zeigt je Dienst, ob Schlüssel und Kontingent noch reichen.

## v0.9.335

- **Azure-Ansagen langsamer und mit Pausen.** Der Tempo-Regler der Ansagen
  wirkt jetzt auch bei der Azure-Stimme — bisher sprach sie immer im
  Normaltempo, für die Halle zu schnell. Zwischen Feld, Klasse, Paarung und
  Halle stehen echte Pausen, und fremdsprachige Namen werden kurz abgesetzt,
  damit an den Sprachwechseln nichts mehr verschluckt wird.

## v0.9.334

- **Prognose an badhub auch ohne offene Turnierleitung.** Die voraussichtliche
  Startzeit im Spielplan an badhub entstand bisher nur, solange irgendwo eine
  Turnierleitungs-Seite offen war. Ohne sie fehlte die Zeit auf der
  Spielerseite oder zeigte einen längst vergangenen Stand. bts-light rechnet
  die Prognose jetzt bei jedem Spielplan-Versand selbst mit (höchstens einmal
  pro Minute).

## v0.9.332

- **Speichern-Knopf klebt unten.** In den Einstellungen bleibt der Knopf
  „Speichern" immer am unteren Fensterrand sichtbar — wer mitten auf der
  Seite etwas ändert, muss nicht mehr ans Ende scrollen und vergisst das
  Speichern seltener.
- **Sprungleiste ohne Scrollen.** Die Leiste oben zeigt alle sechs Bereiche
  in zwei Reihen mit kurzen Namen, statt seitlich zu scrollen.
- **QR-Codes passen in ihren Kasten.** Die QR-Codes der Meetingpoint-Seite
  (Tablets → QR-Codes) und der Ansage-Seite ragten über ihren Rahmen hinaus;
  sie werden jetzt auf die Kastengröße verkleinert.

## v0.9.331

- **Ein Aufruf in die Vorbereitung wird jetzt angesagt.** Wer ein Spiel von
  Hand ruft (Desktop „Aufrufen" oder TL-Web „In Vorbereitung rufen"), hört
  sofort „In Vorbereitung … Bitte in Halle X" — wie bisher schon bei der
  Aufruf-Automatik des Meetingpoints. Bisher trug der Hand-Aufruf nur ein;
  im TL-Web gab es für die erste Ansage gar keinen Weg. Ein erneuter Aufruf
  in dieselbe Halle wird nicht noch einmal angesagt. Der „Ansage"-Knopf am
  Desktop bleibt zum Wiederholen; die Nachruf-Knöpfe beginnen wie gewohnt
  bei „Zweiter Aufruf". Voraussetzung ist ein laufendes Ansage-Gerät der
  Halle (Desktop-App oder Ansage-Seite).
- **Einstellungen übersichtlich gegliedert.** Die lange Einstellungsseite ist
  in sechs Bereiche geordnet (Turnier & Verbindung, Feldvergabe & Planung,
  Aufruf/Ansage/Meetingpoint, Schiedsrichter & Zähltafel, Anzeigen &
  Check-In, Diagnose), jeder in eigenem Kasten mit kurzer Erklärung. Eine
  Leiste oben springt per Klick zum Bereich und bleibt beim Scrollen
  stehen. An den Einstellungen selbst ändert sich nichts.
- **TL-Web: „Erste Ansage wiederholen".** Im ⋮-Menü eines gerufenen Spiels
  (Gruppe „Nachruf") spielt der neue Knopf die Ansage „In Vorbereitung …"
  noch einmal ab, wenn die Halle sie überhört hat. Er zählt nicht als
  Nachruf: Der nächste Nachruf bleibt „Zweiter Aufruf". Braucht den
  Turnier-PC ab v0.9.331 (sonst ist der Knopf ausgeblendet).
- **Ansage nennt den Meetingpoint.** Bei eingeschaltetem Meetingpoint endet
  jede Vorbereitungs-Ansage mit „Bitte zum Meetingpoint gehen.“ (englisch
  „Please proceed to the meeting point.“). Der Satz ist unter Einstellungen →
  Meetingpoint änderbar, um den Ort in der Halle genauer zu nennen; leer =
  kein Zusatz. Auch die automatische Ansage der Fehlenden endet mit diesem
  Satz.
- **Meetingpoint-Adresse zum Scannen.** Unter Tablets → QR-Codes steht bei
  eingeschaltetem Meetingpoint die Adresse der Meetingpoint-Seite je Halle
  (Hallennetz, verschlüsselt und Cloud) mit QR-Code, Link und Kopier-Knopf
  — bisher musste man sie selbst zusammensetzen.

## v0.9.330

- **Aufrufe „in Vorbereitung" überleben Neustart und Update.** Die
  gerufenen Spiele stehen nach einem App-Neustart oder Update wieder da,
  mit ihrem ursprünglichen Aufrufzeitpunkt; das gelbe BTP-Highlight bleibt
  richtig zugeordnet und verschwindet wie gewohnt, wenn das Spiel aufs Feld
  kommt.
- **„Vom Feld nehmen" holt den Aufruf zurück.** Wird ein gerufenes Spiel
  wieder vom Feld genommen, steht es wieder als gerufen in der Liste.
- **Erneut in dieselbe Halle rufen setzt die Uhr nicht zurück.** „In
  Vorbereitung · seit X Min" zählt ab dem ersten Aufruf weiter; ein Aufruf
  in eine andere Halle beginnt neu.
- **Neu: Meetingpoint.** Zum Meetingpoint gerufene Partien checken sich an
  einem Tablet oder Touch-Bildschirm je Halle einzeln ein
  (`/meetingpoint?halle=…`, Hallennetz, Cloud und Slave-PC; auch als Ansicht
  der Anzeige-Hülle). Die Turnierleitung sieht im TL-Web und am Turnier-PC,
  wer da ist und welche Partie **spielbereit** ist, kann von Hand korrigieren
  und die Liste auf spielbereite Partien filtern. Alles ab Werk aus
  (Einstellungen → Meetingpoint). Handbuch: „Meetingpoint".
- **Nur spielbereite Partien aufs Feld** (Schalter): Die automatische
  Feldvergabe nimmt dann nur eingecheckte Partien; ein Wunschfeld hält sein
  Feld erst ab Spielbereitschaft frei; das TL-Web warnt, wenn ein Feld frei
  steht und nichts bereit ist.
- **Schiedsrichter schon beim Aufruf:** Mit Rotation bekommt eine gerufene
  Partie vorläufig den nächsten freien Schiedsrichter (in BTP erst, wenn sie
  aufs Feld kommt). Optional muss er für „spielbereit" eingecheckt sein;
  einzelne Partien lassen sich auf „ohne Schiedsrichter" setzen.
- **Aufruf-Automatik:** ruft je Halle eine feste Anzahl Partien zum
  Meetingpoint oder so viele, wie laut Restzeit bald Felder frei werden.
- **Fehlende:** Warnung im TL-Web und einmalige Ansage der Fehlenden mit
  Namen, beides einstellbar.
- **Anwesenheit am Zähl-Tablet** (optional): Spieler und Schiedsrichter
  bestätigen bei der Seitenwahl, dass sie da sind — nur als Hinweis.
- **Reihenfolge beim Ausrollen:** Relay vor der App deployen (neue Routen
  und Aktionen).

## v0.9.329

- **Tablet nach dem Aufklappen schneller wieder bereit.** Wird ein
  zugeklapptes Zähl-Tablet geöffnet, prüft es seine Verbindung sofort statt
  erst im nächsten 5-s-Takt: Eine tote Verbindung wird direkt ersetzt, eine
  zweifelhafte mit einem Ping geprüft (3 s). Das nächste Spiel steht damit
  früher auf dem Tablet. Schlafen darf das Tablet weiterhin.
- **Zuklappen und Aufklappen stehen im Log.** Tablet-Log (`seite_verdeckt`,
  `seite_sichtbar`, `ws_wach_ersetzt`) und Geräte-Log der Kiosk-App („App
  vorn" / „App verdeckt") zeigen jetzt, ob ein Tablet zugeklappt war oder
  das Netz verlor.

## v0.9.328

- **Neu: Stream-Einblendung für OBS.** Unter `/stream?courts=3` (im
  Hallennetz) bzw. über die Cloud-Adresse gibt es eine durchsichtige
  Score-Leiste für ein bis drei Felder — Namen, Sätze, laufender Satz,
  Aufschlag. Als Browserquelle in OBS einbinden, Größe und Lage dort
  festlegen. Flagge, Verein und Turnierlogo lassen sich per Adresse
  ausblenden (`&nation=0`, `&verein=0`, `&logo=0`). Bricht die Verbindung ab,
  verschwindet die Leiste nach 60 Sekunden, statt einen alten Stand zu zeigen.
  Die fertige Adresse baut der neue Abschnitt **Stream-Einblendung (OBS)** im
  Court-Monitor-Panel: Felder antippen, Häkchen setzen, kopieren.
- **Eigene Einstellungen für den Stream.** Im Setup legen *Stream-Einblendung:
  Flagge zeigen* (an) und *Stream-Einblendung: Verein zeigen* (aus) fest, was
  die Leiste zeigt — unabhängig davon, was die Feld-Monitore zeigen.
  Die Adresse nur ans eigene Stream-Team geben.

## v0.9.327

- **Neu: Stile für die Court-Monitore.** Im Court-Monitor-Panel wählt man je
  Monitor neben dem Feld einen **Stil**: *Standard* (wie bisher),
  *International* (Teamzeilen mit einer Spalte je Satz), *Riesen-Stand* (der
  laufende Satz bildschirmfüllend), *Nur Spieler* (Namen ohne Stand), *Hell*
  (heller Grund für helle Hallen und Beamer) und *Nur Stand* (Stand ohne
  Namen). *Nur Spieler* links und *Nur Stand* rechts ergeben zwei Monitore
  für ein Feld, Team 1 steht auf beiden auf derselben Höhe. Der TV wechselt ohne
  Neuladen, in LAN und Cloud. Feste Adressen nehmen den Stil aus der Adresse
  (`/court/3/display?stil=riesen`). Das wirkungslose Auswahlfeld „Layout" im
  Setup ist entfallen.
- **Neu: Nation und Verein am Namen wählbar.** Im Setup (Court-Monitor →
  Anzeige) wählt man, was **vor** dem Namen steht — Flagge (wie bisher),
  Vereinslogo oder nichts — und was **darunter** — Vereinsname, Nation als
  Kürzel oder nichts. Was kein Platz zeigt, verlässt den Turnier-PC bzw. das
  Relay gar nicht erst, auch nicht Richtung Tafel, Übersicht und Kombi.
  Vereinslogos kommen in der Cloud jetzt ebenfalls an.
- **Neu: Aufschläger und Annehmer am Monitor.** Vor dem aufschlagenden
  Spieler steht jetzt ein Federball statt des gelben Punkts, vor dem
  annehmenden ein Ring ○ — im Doppel beim
  richtigen Partner. Das Tablet schickt den Annehmer dafür mit.
  Der Federball am Zähl-Tablet hat dieselbe ruhige Form bekommen, dort mit
  weißem Kranz für das grüne Feld.
- **Vereinslogos auch im Testmodus.** Steht bts-light auf dem badhub-
  Testsystem, blieben die Vereinslogos leer: Das Testsystem verweist für die
  Bilder auf badhub.de, und der Turnier-PC nahm aus Sicherheitsgründen nur
  Bilder vom gefragten Server an. Genau diese eine Weiterleitung ist jetzt
  erlaubt.

## v0.9.326

- **„Automatik pausiert" am Turnier-PC sichtbar — mit Knopf „Fortsetzen".**
  Ist die automatische Feldvergabe eingeschaltet und in der Turnierleitungs-
  Oberfläche pausiert, zeigt die Windows-App jetzt oben einen orangefarbenen
  Balken. **Fortsetzen** hebt die Pause auf — dauerhaft, genau wie „Automatik
  läuft" im Browser. Der Umweg über das Aus- und Einschalten der Automatik in
  den Einstellungen ist nicht mehr nötig.

## v0.9.325

- **Geändert: Diagnose-Logs sind bei einer Neuinstallation standardmäßig
  an.** Der Schalter **Einstellungen → Diagnose → „Diagnose-Logs senden"**
  war bisher ein Opt-in — dadurch erreichte uns ausgerechnet von den
  Turnieren, bei denen etwas schiefging, meist nichts. Der Assistent zeigt
  das Häkchen beim ersten Start jetzt gesetzt; **abwählen bleibt jederzeit
  möglich** und die Entscheidung steht dauerhaft in der `config.json`. Wer
  den Schalter bewusst abgewählt hat, bleibt abgewählt; ein Update einer
  bestehenden Installation schaltet nichts stillschweigend ein — das gilt
  nur für Neuinstallationen. Inhalt und Umfang der Logs ändern sich nicht
  (technische Daten, keine Spielernamen).

## v0.9.324

- **TL-Web: Das ⋮-Menü schließt nach der Wahl von selbst.** Bisher blieb es
  nach jedem Eintrag offen und musste von Hand zugeklappt werden. Jetzt geht
  es nach einem Tipp auf einen Eintrag zu — an der Wartelisten-Zeile, an der
  Feldkachel (⋯) und am beendeten Spiel. Beim Hallen-Wähler und beim
  Wunschfeld bleibt es offen, bis eine Halle bzw. ein Feld gewählt ist.
- **TL-Web: Ruhigere Warteliste.** „In Vorbereitung rufen" (bisher das
  Megafon) und „An den Anfang der Spielliste" (bisher ↑) stehen nicht mehr
  als Knöpfe an jeder Zeile, sondern ganz oben im ⋮-Menü. Weil das Menü
  danach zugeht, kostet keine der beiden Aktionen einen Tipp mehr als vorher.
  Die vier Verschiebe-Knöpfe aus dem Profil-Schalter bleiben an der Zeile.

## v0.9.323

- **Pause der Feld-Automatik bleibt bestehen.** Wurde die automatische
  Feldvergabe in der Turnierleitungs-Oberfläche pausiert, lief sie nach einem
  Neustart, einem Update — und sogar nach jedem Speichern der Einstellungen —
  wieder an. Die Pause wird jetzt gespeichert und gilt bis „Automatik läuft"
  gedrückt wird oder BTP ein anderes Turnier meldet. Ohne Turnierleitungs-
  Gerät hebt man sie am Turnier-PC auf, indem man die Automatik in den
  Einstellungen aus- und wieder einschaltet.

## v0.9.322

- **Zähl-Tablet: ⇄ und ⚙ in der Kopfzeile gut erkennbar.** Die beiden Knöpfe
  standen weiß auf Hellgrau und waren auf dem Tablet kaum zu sehen. Sie haben
  jetzt einen dunklen Grund wie die roten und orangen Knöpfe daneben.

## v0.9.321

- **Ausgabegerät der Ansage wählbar.** Auf der Seite **Ansagen** legt „Ansage
  über:" fest, über welches Gerät die Ansage kommt — z. B. den Ausgang zur
  Hallenanlage, unabhängig vom Windows-Standard. Fehlt das Gerät, spricht der
  Windows-Standard, ein Banner sagt es und verschwindet, sobald es zurück ist.
  Die Wahl gilt nur für diesen PC.

## v0.9.320

- **Ansage-Seiten sprechen ohne Azure mit der Windows-Stimme.** Tablets,
  Handys und Pis mit der Seite `/ansage` bekamen bisher nur mit Azure fertiges
  Audio vom Turnier-PC; ohne Azure sprach das Gerät selbst — und ein Pi hat oft
  keine Stimme. Jetzt vertont der PC die Ansage mit seiner Windows-Stimme, so
  klingt jede Halle gleich.

## v0.9.319

- **Zähl-Tablet: Seiten oder Mannschaften korrigieren.** Neuer Knopf **⇄** in
  der Kopfzeile (ohne PIN, mit Rückfrage), auch in Pause und Ergebnis-Ansicht:
  **„Seiten tauschen"**, wenn Tablet und Feld nicht mehr zusammenpassen —
  Namen und Punkte wandern gemeinsam, der Stand bleibt; **„Mannschaften
  tauschen"**, wenn bei der Aufstellung die falsche Mannschaft links gewählt
  wurde — nur die Namen wechseln, der gemeldete Stand dreht sich in allen
  Sätzen. Im Doppel fragt das Tablet danach die Aufstellung neu ab.
  „↩ Korrektur zurücknehmen" macht beides rückgängig. Zettel und
  badhub-Verlauf ordnen alles davor der richtigen Mannschaft zu (neues
  Ereignis `teams_corrected`, ADR 0067). „Mannschaften tauschen" erscheint
  erst, wenn auch der Turnier-PC diese Version hat.

## v0.9.318

- **Ansage folgt dem Ausgabegerät.** Gong und Stimme spielt jetzt der
  Programmkern direkt über Windows und fragt vor **jeder** Ansage, welches
  Gerät gerade Standard ist. Klinke zur Hallenanlage einstecken oder USB-Box
  abziehen genügt, die nächste Ansage kommt über das neue Gerät, ohne
  Neustart. Bisher blieb die Ansage nach so einem Wechsel stumm oder auf dem
  alten Lautsprecher (Senior-Cup, 31.10.2026). Auf der Seite **Ansagen**
  steht, worüber die Ansage läuft.
- **Windows-Stimme ohne Azure.** Ohne Azure spricht die Windows-Stimme jetzt
  über denselben Weg wie der Gong. Es sind dieselben Stimmen wie bisher, das
  Tempo kann leicht abweichen. Die Stimmenliste kommt aus Windows; früher
  gewählte Stimmen gelten weiter.
- **Rückfall und Notfall-Schalter.** Klappt die Ausgabe über Windows nicht,
  spielt das Programmfenster wie früher und ein Banner sagt es. Der Schalter
  „Alter Abspielweg (über das Programmfenster)" in den Ansage-Einstellungen
  holt das alte Verhalten ohne Update zurück; er fällt in drei Versionen weg.

## v0.9.317

- **Spielliste in derselben Reihenfolge wie BTP.** Innerhalb eines
  Zeitfensters folgen Warteliste, automatische Feldvergabe, Vorbereitung
  und Liveticker jetzt der Reihenfolge, die BTP unter „Spiele – Angesetzt"
  zeigt. Bisher entschied dort die Auslosung, sodass zum Beispiel eine
  Gruppe vor den Mixed-Spielen stand, die in BTP vorher dran waren. Eine
  manuell umsortierte Liste im TL-Web bleibt unverändert vorn.

## v0.9.316

- **Ansage-Seite hochkant: große Ansage füllt den Bildschirm.** Auf Handys
  im Hochformat ist die Liste der letzten Ansagen jetzt auf eine Leiste
  „Letzte Ansagen ▾" eingeklappt und per Tipp aufklappbar; die große
  Ansage bekommt dadurch auf einem üblichen Handy gut drei Viertel statt
  knapp die Hälfte der Höhe (gemessen 360×640: 77 % statt 43 %).
  Ein eigener ↻-Knopf an der großen Ansage wiederholt die letzte auch ohne
  Aufklappen. Quer bleibt alles wie bisher.
- **Handbuch: Android-Handy erreicht den Turnier-PC nicht.** Neuer Hinweis
  für Chrome auf neueren Android-Versionen („ERR_TOO_MANY_RETRIES", in
  Firefox geht es): Chrome braucht die Berechtigung für das lokale Netz.

## v0.9.315

- **Ansage-Seite: mitlesen und wiederholen.** Die Seite `/ansage` zeigt die
  zuletzt gespielte Ansage sehr groß — die Schrift passt sich der Textlänge
  und dem Bildschirm an, damit auch Hörlose mitlesen können. Darunter stehen
  die fünf letzten Ansagen mit Uhrzeit und einem kleinen ↻-Knopf, der die
  Ansage nur auf diesem Gerät noch einmal abspielt (mit Gong, nach einer
  laufenden Ansage; das Audio hält die Seite dafür im Speicher). Die Liste
  lebt nur in der offenen Seite.

## v0.9.314

- **Automatischer Feld-Aufruf jetzt auch auf den Ansage-Seiten (Etappe 2).**
  Kommt ein neues Spiel auf ein Feld, entsteht der Aufruf jetzt im
  Programmkern statt in der Oberfläche. Er erklingt wie bisher am Turnier-PC
  (bei „Ansagen aktivieren") — mit Klasse, Runde, Schiedsrichtern und
  Tabletbedienung gemäß den Schaltern — und zusätzlich auf den Ansage-Seiten
  im Browser. App-Start, Speichern der Einstellungen und ein Turnierwechsel
  rufen laufende Spiele weiterhin **nicht** erneut auf. Ein LAN-Ansage-Slave
  erkennt neue Spiele wie bisher selbst und sagt nicht doppelt an; der
  Cloud-Slave ist unverändert. **Hinweis für den Turnierbetrieb:** Diese
  Version ändert den automatischen Aufruf am PC — zurück geht es nur über die
  Vorgängerversion; bitte vor dem ersten Turnier einmal testen.

## v0.9.313

- **Ansage am TV (Etappe 1b).** Einzelfeld-Anzeige, Feld-Übersicht und
  Kombi-Anzeige sprechen mit `?ansage=<Halle>` an der Adresse die Ansagen
  ihrer Halle mit — dieselben wie die Seite `/ansage`, die Anzeige bleibt
  unverändert. Der Pi startet Chromium dafür mit Autoplay-Freigabe; ohne sie
  zeigt der TV unten links einen kleinen Hinweis und meldet sich nicht als
  Ansage-Gerät. **Bestehende Pis bekommen die Freigabe erst, wenn
  `setup-monitor.sh` neu läuft oder ein neues Master-Image aufgespielt wird.**
  Der Parameter wandert bei jeder Umstellung im Tool mit. Nur im Hallennetz;
  über die Cloud bleibt der Modus vorerst still.
- **Ansage-Seite robuster.** Die Abfrage hat jetzt eine Frist von 5 s und
  läuft nie doppelt; kennt der Server den Feed nicht, fragt die Seite nur
  noch einmal je Minute. Die Abspiel-Logik steckt in einem gemeinsamen
  Modul für `/ansage` und die Monitor-Seiten.

## v0.9.312

- **Ansage: Klasse klar abgesetzt.** Aus „Herreneinzel A" wurde beim
  Sprechen oft „Herreneinzela". Die Klasse kommt jetzt nach einer kurzen
  Pause („Herreneinzel, A"); mit Azure wird ein Buchstaben-Kürzel
  buchstabiert, sodass auch die englische Stimme „A" nicht als Artikel liest.
  Angezeigt wird es weiter als „Herreneinzel A".

## v0.9.311

- **Ansagen im Browser (Etappe 1).** Tablets, Handys oder ein Pi im
  Hallennetz können jetzt Ansagen sprechen, ohne eigenes Programm: Seite
  `/ansage` öffnen, Halle wählen, „Ton freischalten". Der Turnier-PC baut und
  vertont die Ansage (Azure), die Seite spielt sie nur ab — Aufrufe der
  Turnierleitung, Freitexte und die Ansage-Knöpfe der App. Einschalten auf der
  Seite **Ansagen** mit „Audio für Ansage-Seiten erzeugen" (voreingestellt
  aus); dort stehen auch Link und QR-Code je Halle. Die automatische Ansage
  beim neuen Spiel und die Cloud folgen in späteren Etappen.

## v0.9.310

- **Turnierleitung: Zugangs-Adresse anklickbar.** Die Adresse unter dem
  QR-Code eines neu gekoppelten Geräts öffnet per Klick direkt im Browser —
  praktisch zum Testen am Turnier-PC selbst.

## v0.9.309

- **Punktverlauf und Aufschlag an badhub.** bts-light schickt den
  Punkt-für-Punkt-Verlauf der Tablet-Spiele samt Aufstellung zu Satzbeginn
  an badhub. badhub speichert ihn dauerhaft und kann damit zeigen, wer
  aufschlägt, von welcher Seite und wer annimmt. Karten, Disqualifikationen,
  Verletzungen und Namen gehen dabei nicht mit.

## v0.9.308

- **Check-In: Hallen-Ansicht und Zeitplan per Knopf.** Die Check-In-Seite in
  bts-light öffnet jetzt auch die Hallen-Ansicht von badhub (für das
  Check-In-Tablet oder den Monitor in der Halle) und den Zeitplan mit allen
  Anfangszeiten. Beide Knöpfe stehen vorn.

## v0.9.307

- **Englische Disziplin-Kürzel.** Events wie „MS A", „WD-B" oder „XD C"
  verlieren ihre Klasse nicht mehr, und ohne verwertbare BTP-Angabe wird die
  Disziplin auch aus MS/WS/WD/XD/MIX gelesen. GD bleibt Gemischtes Doppel. **MD** heißt
  Herrendoppel, wenn das Turnier englische Kürzel benutzt, sonst wie bisher
  Mädchendoppel.

## v0.9.306

- **Check-In: klare Meldung, warum badhub ablehnt.** Statt „Zugang
  abgelehnt — Passwort und Turnier-Kennung prüfen" sagt bts-light jetzt, was
  nicht passt: Das **Liveticker-Passwort** ist badhub unbekannt, oder die
  **Turnier-Kennung** gehört zu einem anderen Zugang (dann ist das Passwort in
  Ordnung). Nach zu vielen Fehlversuchen nennt die Meldung, wie lange badhub
  den Anschluss höchstens sperrt (das trifft auch den Liveticker), statt nach
  einem Netzproblem auszusehen.

## v0.9.305

- **Turnierdatei sofort bei neuen Spielen senden.** Mit eingeschalteter
  Automatik wartet bts-light nicht mehr auf den nächsten Takt, wenn in BTP
  ausgelost wird oder sich nach einem Ergebnis die nächste Paarung füllt:
  Die Prüfung kommt nach etwa einer halben Minute. Ergebnisse allein lösen
  nichts aus, die zeigt badhub aus dem Liveticker. Im Setup lässt sich das
  mit **Bei neuen Spielen und Paarungen sofort prüfen** abschalten und mit
  **höchstens alle … Minuten** drosseln (Voreinstellung 5). Anleitung:
  [Automatisch senden](tp-datei-upload.md#automatisch-senden).

## v0.9.304

- **Tablet-Adresse anklickbar.** Im Tablet-Spielzettel ist die Adresse je
  Feld (neben dem QR-Code und in der QR-Vergrößerung) jetzt ein Link: Ein
  Klick öffnet den Spielzettel im Standardbrowser des Turnier-PCs. Der
  Öffner lässt dafür zusätzlich zu `https` und `localhost` die Adresse des
  eigenen LAN-Servers zu — und sonst nichts.

## v0.9.303

- **Rückfrage statt Ablehnung bei abweichender Kennung.** Gehört die gewählte
  TP-Datei zu einem anderen Turnier als die unter „1 · Liveticker-Ziel"
  eingetragene Kennung (oder steht dort etwas, das keine Kennung ist), fragt
  das Setup jetzt: **Kennung übernehmen** ersetzt die Kennung durch die aus der
  Datei und speichert die Datei, **Abbrechen** speichert nichts. Der Hinweis
  sagt dazu, dass die Kennung auch Liveticker, Check-In und Aushang steuert.

## v0.9.302

- **Turnier-Kennung aus der Turnierdatei.** Beim Wählen der TP-Datei liest
  bts-light die turnier.de-Kennung mit, die BTP in die Datei schreibt. Ist
  unter „1 · Liveticker-Ziel" noch keine eingetragen, wird sie übernommen —
  Abtippen von turnier.de entfällt. Gehört die Datei zu einem anderen Turnier
  als die eingetragene Kennung, wird sie abgelehnt (etwa die Datei vom
  Vorjahr), und auch vor jedem Senden — per Knopf wie per Automatik — prüft
  bts-light die Kennung in der Datei: Hat BTP inzwischen eine andere
  Turnierdatei geöffnet, geht nichts übers Netz, die Automatik hält mit
  Grund an. Anleitung: [Einrichten](tp-datei-upload.md#einrichten-die-datei-wählen).

## v0.9.301

- **Turnierdatei automatisch senden.** In den Einstellungen, Abschnitt
  „TP-Datei (Turnierdatenbank)", gibt es das Häkchen **Automatisch senden,
  solange der Liveticker läuft** mit einem Takt in Minuten (Voreinstellung 15,
  mindestens 5; Standard aus). Solange der Liveticker läuft, prüft bts-light im
  Takt, ob sich die Turnierdatei geändert hat, und sendet sie nur dann — eine
  unveränderte Datei kostet weder BTP noch badhub etwas. Das Status-Fenster
  zeigt Takt, nächste Prüfung und das letzte Ergebnis; bei Fehlern, die ein
  neuer Versuch nicht heilt (etwa „Turnier bereits endgültig importiert"), hält
  die Automatik sichtbar an und läuft nach einer Korrektur im Setup oder einem
  gelungenen Klick weiter. Der Knopf bleibt für „jetzt sofort" und für den
  Vorabend. Anleitung: [Automatisch senden](tp-datei-upload.md#automatisch-senden).

## v0.9.300

- **Turnierdatei an badhub senden.** In den Einstellungen lässt sich die
  Turnierdatei wählen, mit der BTP gerade arbeitet (Abschnitt „TP-Datei
  (Turnierdatenbank)"); im Status-Fenster schickt der Knopf **TP-Datei an
  badhub senden** sie an badhub.de. Dort entsteht noch am Turniertag ein
  vorläufiger Stand mit Auslosungen, Gruppentabellen, KO-Bäumen und
  Spielliste, ergänzt um die Ergebnisse aus dem Liveticker. **Alles aus der
  Datei wird sichtbar** — Auslosungen also erst senden, wenn sie veröffentlicht
  werden dürfen. Während des Sendens wartet bts-light einige Sekunden mit
  eigenen Schreibzugriffen auf BTP; Ergebnisse von den Tablets gehen dabei
  nicht verloren. Im Ansage-Slave-Modus gibt es den Knopf nicht. Anleitung:
  [Turnierdatei an badhub senden](tp-datei-upload.md).

## v0.9.299

- **Setzplätze an badhub.** Liveticker und Check-In-Meldeliste bekommen den
  Setzplatz jetzt mit (`p0_seed`/`p1_seed` am Spiel, `seed` an der Meldung).
  Sichtbar wird er auf badhub.de erst, wenn dort die passende Anzeige
  ausgerollt ist; bis dahin ändert sich am Liveticker nichts. Nach dem Update
  sendet bts-light die Meldeliste einmal neu.

## v0.9.298

- **Setzplätze aus BTP.** Gesetzte Spieler und Paare tragen jetzt ihren
  Setzplatz hinter dem Namen, z. B. `[1]` oder `[3/4]`: auf Court-Monitor,
  Feld-Übersicht, Kombi-Anzeige, Vorbereitungs-Liste und Siegerehrung, in der
  Turnierleitungs-Oberfläche (Spielliste und Feldkacheln; im Profil mit
  „Setzplätze zeigen" abschaltbar) und auf der Check-In-Seite der App. Ändert
  die Turnierleitung eine Setzung in BTP, ziehen die Anzeigen nach — auch an
  einem Feld, auf dem das Spiel schon läuft. Liveticker und badhub-Check-In
  folgen in einem späteren Update.
- **Kombi-Anzeige hochkant: Aufschlag-Punkt sichtbar.** In der senkrechten
  Kombi-Ansicht war der Punkt beim aufschlagenden Spieler nie zu sehen, und
  lange Namen wurden samt allem dahinter abgeschnitten. Jetzt steht der Punkt
  wie in der waagerechten Ansicht da, und gekürzt wird nur der Name.

## v0.9.297

- **Jugendturniere: Disziplin wird wieder angesagt.** Bei einem
  DBV-Jugendturnier („JE U15", „MD U17") kennzeichnet BTP Jungen und
  Mädchen anders als Herren und Damen. bts-light hielt die Disziplin
  deshalb für unbekannt, und die Ansage ließ Disziplin und Altersklasse
  ganz weg; in der Turnierleitung stand nur „U15". Jetzt liest bts-light
  die Disziplin in diesem Fall aus dem Namen der Konkurrenz — angesagt
  wird „Jungeneinzel U15", die Turnierleitung zeigt `JE-U15`. Ausnahme:
  „U11 offenes Doppel" nennt kein Geschlecht und bleibt ohne Disziplin.

## v0.9.296

- **Jugendturniere: Altersklasse und Jungen-/Mädchen-Disziplin.** Bei
  Events wie „JE U15", „MD U17" oder „U11 offenes Doppel" ging die
  Altersklasse verloren: Die Turnierleitung zeigte nur „HE", Monitor und
  Ansage sagten „Herreneinzel", und die Spielzeit-Prognose warf U11 bis U19
  in einen Topf. Jetzt wird „U15" erkannt, und die Disziplin heißt
  `JE-U15` in der Turnierleitung, „Jungeneinzel U15" in der Ansage und
  „Jungeneinzel" auf dem Court-Monitor (Mädchen entsprechend, Mixed als
  `MX-U15`). Nebenbei erkennt bts-light jetzt auch zweiteilige Namen wie
  „Herren A" oder „Damen O35" — dort erscheint die Klasse neu in Ansage,
  Spielzeiten-Gruppen und Hallen-Regeln.

## v0.9.295

- **Vier weitere Liveticker-Ziele: Sachsen, Rheinland, Saarland — und der
  DBV.** In den Einstellungen stehen jetzt zehn Verbands-Kacheln statt sechs;
  damit lassen sich auch Turniere des Deutschen Badminton-Verbands direkt
  auswählen, ohne Zugangsdaten von Hand einzutragen. Die zugehörigen
  Liveticker-Mandanten sind auf badhub.de angelegt
  (`scripts/provision_liveticker_tenants.php`, Runde 2).

## v0.9.293

- **Akkustand am Tablet sichtbar.** Im Kiosk fehlt die Android-Statusleiste
  — ob ein Tablet ans Ladegerät muss, sah man nur am Turnier-PC. Jetzt
  steht der Stand klein auf dem Tablet selbst: in der Kopfzeile beim
  Zählen (auch beim Warten auf die Zuweisung und in der Seiten-/
  Aufschlagwahl), in der Feldwahl und in der Anzeige-Hülle neben dem
  Zahnrad. `🔋 73 %`, am Netz `⚡`; unter 20 % orange, unter 10 % rot. Quelle
  ist die Brücke der Kiosk-App (sonst die Web-Battery-API), abgefragt einmal
  je Minute — die Anzeige kostet selbst keinen Akku. Ohne Quelle (iPad)
  bleibt sie weg.

## v0.9.292

- **Zähltafel am Tablet: Ansicht per Tipp auf die Zahlen.** In der
  Anzeige-Hülle schaltet ein Tipp auf die Punktzahlen die Ansicht reihum —
  ohne PIN: automatisch → links/rechts → rechts/links → oben/unten →
  unten/oben. Das fasst „Seiten spiegeln" und „Anordnung" zu **einem**
  Zyklus zusammen; ein kurzes Etikett nennt die neue Ansicht. Im Zahnrad-
  Menü ersetzt der Eintrag „Ansicht: …" die beiden bisherigen Einträge.
  Bestehende Geräteeinstellungen werden einmalig übernommen; ein
  gespiegeltes Gerät mit Automatik-Anordnung wird über seine Ausrichtung
  auf „rechts/links" bzw. „oben/unten" gesetzt und bleibt so richtig herum
  („automatisch + gespiegelt" gibt es nicht mehr). Cloud-Anzeigen bekommen es
  mit dem Relay-Redeploy, LAN mit dem Update.

## v0.9.291

- **Court-Monitore: kein falscher `stillstand` mehr in Spielpausen.** Beim
  Turnier am 12./13.09.2026 meldete jeder Pi-Monitor ~50-mal am Tag
  `stillstand keine_abrufe` — im exakten 10-Minuten-Raster, mit gesundem
  Push-Kanal, geglücktem Abruf und frischem Herzschlag. Kein Hänger, sondern
  Buchführung: `monitor.html` zählte ein `304` „nichts Neues" weder als
  Abruf noch als bestätigten Stand (die Feld-Übersicht tat das schon seit
  v0.9.255), und einen vollen `200` erzwingt der Refetch-Cap bei gesundem
  Kanal nur alle 10 Minuten. Jede Meldung löste einen Log-Upload aus, und
  ein echter Stillstand wäre im Rauschen unsichtbar geblieben. Der
  Court-Monitor verbucht das `304` jetzt wie die Übersicht; der Wächter-Test
  prüft die Buchführung beider Seiten im Quelltext.
- **PC-Log: Hauptfeld-Filter der Check-In-Liste meldet sich nur noch bei
  Änderung.** Die Zeile „Meldungen ausserhalb des Hauptfelds … gefiltert"
  stand mit jedem BTP-Abruf alle 5 s im Log — am 12.09.2026 waren das
  10 000 von 17 000 Zeilen. Jetzt erscheint sie, wenn sich die Zahl ändert
  (mit dem alten Wert), auch beim Rückgang auf 0.
- **Tablet: Korrektur nach festem Ergebnis gesperrt.** Auf Feld 11 war am
  12.09.2026 das Ergebnis gesendet und in BTP fest; trotzdem ließ sich
  „Korrektur — Match wieder öffnen" drücken, und danach schluckte das
  Finalisiert-Gate 23-mal „Ergebnis übermitteln" — ohne ein Wort auf dem
  Schirm. Jetzt sperrt die Beendet-Ansicht bei festem Ergebnis beide Knöpfe
  und sagt „Ergebnis steht in BTP fest — Korrektur nur über die
  Turnierleitung"; `reopen()` hält das Gate zusätzlich selbst. Trifft das
  Finalisiert-Frame ein, während das eigene Ergebnis noch im Retry ist,
  lässt das Tablet den Sendeauftrag los (BTP hat das Ergebnis) — vorher
  blieb er stehen und blockte beim nächsten Spiel still den Sende-Knopf.

## v0.9.288

- **Turnierleitung nennt die Klasse wieder — auch bei „HD-A"-Namen.** Bei
  der BBB-Rangliste am 12.09.2026 stand in der Turnierleitungs-Oberfläche
  nur „HD" statt „HD-A": BTP führt dort Events und K.-o.-Draws als „HD-A",
  „DD-B", „MX-C" — Disziplin und Klasse mit Bindestrich in einem Wort. Die
  Klassen-Erkennung (`model::class_label`) trennte nur an Leerzeichen und
  fand darin kein Kürzel. Jetzt trennt sie auch am Bindestrich; betrifft
  gleichermaßen die Sprachansage („Herrendoppel A"), die Spielzeiten-
  Auswertung nach Konkurrenz und die Klassen-Kürzel im badhub-Push. Der
  Schiedsrichterzettel hängt das Kürzel im Kopf nur noch an, wenn der
  Draw-Name es nicht schon trägt — sonst stünde dort „HD-A A" (und schon
  bisher „HE A A").

## v0.9.287

- **Court-Monitore: Frist für den Stand-Abruf (Kopfzeilen 5 s, Rumpf
  15 s).** Beim Turnier am 05./06.09.2026 (LAN, sechs Pi-Monitore hinter
  Router + Access-Point) froren die Anzeigen phasenweise ohne Offline-Blende
  ein, während Tablets und TL-Web am selben Turnier-PC sauber liefen.
  Ursache: Der Stand-Abruf der Anzeige-Seiten hatte keinen Timeout. Ging
  eine Antwort im WLAN-Roaming verloren, blieb der Abruf offen, der
  In-Flight-Schutz (bzw. die Abruf-Kette bei Kombi/Sieger/Vorbereitung/
  Feldwahl) ließ keinen weiteren zu, und bei Feld-Monitor und Zähltafel kam
  selbst der Fernbefehl „Neu laden" nicht mehr an — bis die
  TCP-Sendewiederholung nach Minuten griff. Jetzt endet jeder Stand-Abruf
  als Fehler, wenn die Kopfzeilen nicht binnen 5 s da sind oder der Rumpf
  danach länger als 15 s braucht, und nimmt den bekannten Weg: Blende,
  schneller Takt, nächster Abruf auf frischer Verbindung. Dazu drei
  Folgeregeln aus dem Review: ETag-Marke erst nach dem Rumpf übernehmen,
  Übersicht erst nach dem Rumpf entwarnen, Zuweisungs-Check mit
  In-Flight-Schutz und Frist. Betrifft `monitor`, `overview`, `tafel`,
  `combo`, `winners`, `preparation`, `ad` (Werbe-Seite), `lobby` (Feldwahl der Tablets) und den
  Stand-Abruf der Turnierleitungs-Oberfläche `tl` — dort hielt derselbe
  Hänger `pollLaeuft` fest, während die Kopfzeile „aktuell" meldete. Regel in
  `src/io/abrufFrist.mjs` mit eigenem CI-Schritt. Im Cloud-Modus greift die
  Änderung erst mit dem Relay-Redeploy.

## v0.9.286

- **Release-Seite bietet die Tablet-APK an.** Auf
  `badhub.de/download/bts-light/` gibt es den Abschnitt „Zähl-Tablets:
  Android-App für Fire-Tablets“ mit der neuesten APK und je Version einen
  Knopf „Tablet-APK“ — nur für Dateien, die wirklich auf dem Server liegen.
  Der feste Name `bts-light-tablet.apk` erscheint erst mit einer signierten
  APK; bis dahin die versionierte Debug-Fassung mit Hinweis.

## v0.9.285

- **Tablet-App (Android): Einrichtung entschlackt das Fire-Tablet.**
  `setup-tablet.ps1`/`.sh` legen nach dem Gerätebesitzer-Schritt 114 Pakete
  nach der Fire-Tools-Debloat-Liste still (Alexa, Video, Musik, Bücher,
  Fotos, Shopping, Kids, Karten, Metriken, Werbe-IDs, Sync, Push,
  Fernwartung, OTA-Update-Dienst) — je Paket deaktivieren **und** anhalten,
  Letzteres greift auch bei Amazons geschützten Paketen. Feldtest: 81
  installiert, 57 deaktiviert, 81 angehalten, Amazon-Prozesse 26 → 17.
  Bewusst ausgenommen: WebView, Silk, Appstore, Launcher, Kindersicherung,
  Middleware und die Fire-Tastatur. Als Gerätebesitzer versteckt die App
  dieselbe Liste; Quelle `kern/Entschlackung.kt` mit Wächter-Test, Drift-Test
  `scripts/test-entschlackung-liste.mjs` für die Skript-Kopien.
- **Tablet-App (Android): Autostart nach dem Einschalten ohne
  Gerätebesitzer.** Das Skript erlaubt Hintergrund-Aktivitätsstarts per
  `device_config`, damit der Boot-Empfänger die App starten darf (Feldtest:
  Fokus nach jedem Neustart auf der App, überlebt Neustarts). Den Dialog
  „App ist auf dem Bildschirm fixiert", den Android ohne Gerätebesitzer bei
  jedem Fixieren zeigt, bestätigt der neue Bedienungshilfe-Dienst „Fixieren
  bestätigen" selbst (nur SystemUI-Fenster, nur der Knopf „Verstanden", nie
  Amazons Touch-Kästchen); das Skript schaltet ihn per adb ein. Die App
  prüft nach dem Start mehrfach, ob sie fixiert ist, und heftet sonst nach.
- **Tablet-App (Android): Akku.** Die App dimmt ihr Fenster auf 30 %; das
  Skript schaltet den Energiesparmodus über die Automatik-Schwelle ein
  (greift, sobald das Kabel ab ist) und hält den Nachtmodus draußen.
- **Tablet-Einrichtung: Hallen-WLAN per Skript, Schalter zum Behalten.**
  `-Wlan`/`-WlanPasswort` bzw. `WLAN_SSID`/`WLAN_PASSWORT` verbinden das WLAN
  vor der Einrichtung; `-OhneEntschlacken` / `behalten` lässt die
  Amazon-Apps stehen. Doku: vorher einmal von Hand Fire OS aktualisieren;
  warum es kein Abbild für viele Tablets gibt.
- **Tablet-App (Android): Fixieren auf Fire OS wieder an, Toddler Mode
  eingegrenzt.** Der Touch-Ausfall beim Fixieren (v0.9.284) kommt allein vom
  Kindersicherungs-Schalter „App fixieren → Touch-Funktion deaktivieren".
  Die App fixiert auf Fire-Tablets jetzt wieder (Home/Zuletzt gesperrt) und
  verweigert es nur, wenn dieser Schalter an ist — mit klarem Hinweis auf
  der Wartekarte. Das Einrichtungsskript schaltet den Schalter aus, hält den
  Bildschirm am Ladekabel wach, schaltet den Sperrbildschirm ab und läuft
  bei fehlgeschlagenem Gerätebesitzer-Schritt weiter.
- **Befund: Auf Fire OS 8 ist der Gerätebesitzer nicht erreichbar, auch
  nicht nach Werksreset.** Amazons Kindersicherung ist nach dem ersten
  Start sofort wieder Profile Owner. Die Doku rät auf Fire-Tablets nicht
  mehr zum Reset; die Einrichtung läuft dort ohne Besitzer (App, Apps
  stilllegen, Bildschirm-an, Sperrbildschirm aus). Autostart und harte
  Sperre auf Fire OS stehen als offener Punkt in der Roadmap.

## v0.9.284

- **Zähl-Tablet: größeres Feld, kleinere Knöpfe.** Die +1-Knöpfe sind jetzt
  feste schmale Leisten statt eines Fünftels des Bildschirms: in der
  Anordnung **übereinander** volle Breite und ~5,5 rem hoch, **nebeneinander**
  volle Höhe und ~9 rem breit. Im Hochformat hinter dem Feld (ab 480 px
  Breite) steht der Satzstand mit Rückgängig-Knopf und Schiri-Ansage rechts
  neben dem Court, der damit die ganze Höhe bekommt (Fire HD 10: rund
  410 × 900 statt 225 × 500 Pixel). Im Querformat nebeneinander wächst das
  Feld um gut zwei Drittel. Nur Darstellung, keine Änderung an Zähllogik
  oder Bedienung.
- **Zahnrad-PIN fünf Minuten lang gemerkt.** Nach einer richtigen Eingabe
  öffnet das Zahnrad an Zählseite und Anzeige-Hülle fünf Minuten lang ohne
  erneute PIN, auch über Feldwechsel und „Neu laden" hinweg (gemerkt je
  Gerät). Die Frist läuft ab der Eingabe und verlängert sich nicht von
  selbst. Regel `src/io/pinFreigabe.mjs` mit eigenem Test.
- **Tablet-App (Android): kein Anheften auf Fire OS ohne Gerätebesitzer.**
  Fire OS schaltete beim „Bildschirm anheften" seinen Toddler Mode ein und
  schluckte danach jeden Touch — die App war unbedienbar, auch die
  Ecken-Geste kam nie an (Feldtest auf zwei Fire HD 10). Ohne Gerätebesitzer
  heftet die App auf Amazon-Geräten jetzt nicht mehr an (Vollbild und
  Bildschirm-an bleiben), die Wartekarte sagt es. Andere Android-Geräte und
  der Gerätebesitzer-Modus sind unverändert. Doku ergänzt: Warum der
  Werksreset nötig ist (Kindersicherung als Profile Owner) und Autostart
  ohne Besitzer.

## v0.9.283

- **Neu: Zähltafel für den Platz hinter dem Feld.** Die Punkte stehen jetzt
  auch **übereinander** (oben die ferne Seite, unten die nahe, Satzstand je
  Seite neben der Kachel). Ohne Einstellung folgt die Tafel der Drehung des
  Tablets: Hochformat → übereinander, Querformat → nebeneinander, live ohne
  Neuladen. Im Zahnrad-Menü der Anzeige-Hülle lässt sich das unter
  „Anordnung" fest übersteuern (gemerkt je Gerät); „Seiten spiegeln" wirkt in
  beiden Anordnungen. Adresse: `…/court/<Feld>/tafel?anordnung=uebereinander`.
  Spec `docs/features/zaehltafel-anzeige-huelle.md` (Erweiterung 06.09.2026).
- **Neu: Zähl-Tablet hinter dem Feld.** Dieselbe Anordnung am Zähl-Tablet:
  im Hochformat (oder fest gewählt) liegen die Plus-Knöpfe **oben (Hinten)
  und unten (Vorne)**, der Court steht hochkant mit dem Netz waagerecht, der
  Satzstand oben/unten; Seitenwahl und Kartenwahl sagen „vorne/hinten". Im
  Zahnrad-Menü unter „Anordnung" (automatisch · nebeneinander ·
  übereinander), gemerkt je Gerät. Die Zähllogik bleibt links/rechts; das
  Drehen mitten im Spiel dreht nur die Darstellung.

## v0.9.282

- **Tablet-Kiosk-App für Android / Fire-Tablets.** Eigene App findet den
  Turnier-PC selbst (gemerkte IP → Subnetz-Scan → mDNS), zeigt die
  Felder-Lobby im Vollbild, sperrt als Gerätebesitzer, meldet den Akku und
  schickt ihr Log an `/pi-log`. APK:
  `badhub.de/download/bts-light/bts-light-tablet.apk`. Spec
  `docs/features/tablet-android-kiosk-app.md`, ADR 0058.

## v0.9.281

- **Hilfe, wenn BTP die Verbindung verweigert.** Meldet BTP „Verbindung
  verweigert" (meist beim ersten Start auf einem neuen Turnier-PC), nennt
  der Fehlertext jetzt direkt die Ursache und den Weg: In BTP unter
  **Extras → Tournament Planner Network…** das Häkchen „Enabled" setzen.
  Derselbe Hinweis steht im Assistenten unter der BTP-Verbindung und im
  Handbuch („Was ist BTS Light?").

## v0.9.280

- **Behoben: Umsortieren per Ziehen in der TL-Web-Spielliste.** Seit
  v0.9.271 sprang die Zeile nach dem ersten Umhängen zurück, und nichts wurde
  gesendet (der Browser gab den Zeigerfang des umgehängten Elements frei, das
  Sicherheitsnetz hielt das für einen Abbruch). Maus und Touch nachgemessen.
- **Behoben: „An den Anfang" zweimal hintereinander** warf das zuerst
  geschobene Spiel wieder nach unten; jetzt rückt es auf Platz zwei — der
  manuell sortierte Block bleibt bei jedem Zug vollständig.
- **Neu: Vier Verschiebe-Knöpfe an jeder Wartelisten-Zeile** (Profil-
  Häkchen, Standard aus): ⤒ Anfang, ↑ eine hoch, ↓ eine runter, ⤓ Ende — für
  Geräte, auf denen Ziehen nicht praktikabel ist.
- **Neu: „↩ Vom Feld nehmen" im ⋯-Menü einer belegten Feld-Kachel** (TL-Web),
  ohne die Kachel vorher auswählen zu müssen.
## v0.9.279

- **Neu: Update ohne Bedien-Lücke im Turnierbetrieb.** Das Update wird im
  Hintergrund vorgeladen; das Banner zeigt, wie viele Felder belegt sind,
  und bietet zwei Wege: **„Jetzt neu starten"** (etwa 20 s Lücke, die
  Übertragung läuft danach **von selbst** wieder an, die Aufruf-Uhr belegter
  Felder läuft weiter) oder **„Beim Beenden einbauen"** (stiller Installer
  beim Schließen, keine App danach). Bisher blieb die Übertragung nach dem
  Neustart stehen, bis jemand „Starten" drückte, und die Aufruf-Uhr begann
  bei null. Spec `docs/features/update-im-turnierbetrieb.md`, ADR 0057.

## v0.9.278

- **Neu: Aufruf-Uhr am Zähl-Tablet.** Die Kopfzeile zeigt dieselbe Uhr
  „Zeit seit Aufruf" wie der Court-Monitor: `M:SS · 1. Aufruf`, ab den
  Schwellen gelb „2. Aufruf" und rot „Letzter Aufruf" — schon während der
  Seitenwahl. Sobald die Aufstellung bestätigt ist (oder Punkte stehen),
  weicht sie der Spieldauer. Hängt wie die Displays an **Einstellungen →
  Aufruf-Timer** (standardmäßig aus). Gerechnet gegen die Server-Zeit; LAN
  und Cloud gleich, kein neuer Wire-Typ (Cloud-Tablets bekommen die Seite
  mit dem automatischen Relay-Deploy).
- **Geändert: Kopfzeile bleibt während der Seitenwahl sichtbar.** Der
  Aufstellungs-Assistent deckt nur noch den Bereich darunter ab — Feldname,
  Aufruf-Uhr und Zahnrad (Einstellungen, Feldwechsel) sind antippbar, bevor
  eine Seite gewählt wurde.

## v0.9.277

- **Neu: Zeilenfarbe wie in BTP — auch aus der Turnierleitungs-Sicht.** Die
  Spielliste zeigt die Farben aus BTPs Menü „Hervorheben" als
  Zeilenhintergrund (Gelb, Pink, Orange, Blau, Grün, Lila, exakt die Töne
  des Planers), laufende Spiele tragen einen Farbpunkt in der Feldkachel.
  Im ⋮-Menü einer Zeile steht die Gruppe **„Hervorheben"**: ein Tipp
  schreibt die Farbe nach BTP, wo sie sofort erscheint. Gemessen am echten
  BTP: `Match.Highlight` ist ein Index 0–6, BTP nimmt jeden Wert per
  `SENDUPDATE` an. Spec `docs/features/tl-zeilenfarbe.md`, ADR 0056.
- **Geändert: Der Vorbereitungs-Aufruf überschreibt keine Handfarbe mehr.**
  Er nutzte dasselbe BTP-Feld (Gelb beim Aufruf, Löschen beim Ruf aufs
  Feld) und hätte eine im Planer gesetzte Farbe still überschrieben und
  gelöscht. Jetzt weicht die Aufrufmarke: Gelb geht nur an Spiele ohne
  Farbe, gelöscht wird nur das eigene Gelb.
- Messwerkzeug `tests/btp_highlight_probe.rs` (ignoriert, braucht ein
  laufendes BTP): Farbverteilung lesen, Schreibprobe mit Rückstellung, eine
  Farbe zur Sichtprüfung setzen.

## v0.9.276

- **Neu: Zwei Turniere desselben Verbands am selben Tag stören sich nicht mehr
  im Liveticker.** Bisher schrieben zwei Installationen mit dem Preset „BVBB"
  abwechselnd denselben Live-Stand — auf badhub flackerte mal das eine, mal das
  andere Turnier. badhub führt jetzt jedes Turnier unter seiner turnier.de-
  Kennung getrennt (ADR 0054); bts-light schickt die Kennung in jeder
  Nachricht mit.

  Dafür ist die **Turnier-Kennung von turnier.de jetzt ein Pflichtfeld** im
  Setup unter „1 · Liveticker-Ziel" (die Adresse des Turniers einfügen genügt).
  Wer sie schon für den Hallen-Check-In eingetragen hatte, muss nichts tun —
  der Wert wird übernommen. Ohne Kennung startet die Übertragung nicht —
  fehlt sie nach dem Update, öffnet die App beim Start den Assistenten.

- **Aushang und Liveticker-Link zeigen direkt aufs eigene Turnier**
  (`…&g=<Kennung>`), statt auf die Verbandsseite mit Auswahl.

- Voraussetzung badhub-seitig: Migration 208 (Kind-Turniere). Gegen ein
  älteres badhub verhält sich die App wie bisher.

## v0.9.275

- **Neu: Anzeige-Hülle fürs Tablet.** Unter `…/anzeige` zeigt ein Tablet
  eine der Anzeige-Seiten — Zähltafel, Feld-Monitor, Hallen-Übersicht oder
  „In Vorbereitung" — mit Zahnrad und PIN, Feldwechsel, Seiten spiegeln,
  Weg zurück zum Zählen (mit Warnung, wenn das Feld schon gezählt wird),
  Vollbild und Wake-Lock. Einstiege im Zahnrad-Menü des Zähl-Tablets und im
  Belegt-Overlay („Nur Spielstand anzeigen"). Die Cloud-Feldliste nennt jetzt,
  ob ein Feld gezählt wird. Spec `docs/features/zaehltafel-anzeige-huelle.md`.

## v0.9.274

- **Neu: Zähltafel-Layout.** Unter `…/court/<Feld>/tafel` zeigt eine Seite
  nur den Spielstand — zwei große Punktzahlen, der Satzstand klein darüber,
  ein Aufschlag-Punkt — ohne Namen, wie eine klassische Zähltafel. Gedacht für
  ein Tablet am Netz; als Court-Monitor-Zuweisung „Zähltafel – Feld X" läuft
  sie auch auf den TVs. Seiten folgen dem Zähl-Tablet, `?spiegel=1` dreht sie.
  Spec `docs/features/zaehltafel-anzeige-huelle.md`, ADR 0055. Die Tablet-Hülle
  mit Zahnrad-Menü folgt in einer eigenen Version.

## v0.9.273

- **Neu: Spiele mit noch offener Paarung in der Turnierleitungs-Liste.**
  Bisher zeigte die TL-Seite nur Spiele, deren Teilnehmer feststanden — ein
  Viertelfinale, dessen Vorrunde noch lief, fehlte darin komplett, obwohl BTP
  es längst führt. Das war beim Planen des Tages verwirrend: In BTP steht es,
  in der App nicht.

  Diese Spiele erscheinen jetzt an ihrer regulären Stelle der Reihenfolge,
  ruhiger gefärbt und mit der Marke **⋯ noch offen**. Wo BTP es hergibt,
  stehen die möglichen Teilnehmer da („Müller oder Schmidt"); sonst die
  Herkunft („aus Spiel 42") oder schlicht „noch offen". Steht eine Seite schon
  fest, zeigt sie ihre echten Namen.

  **Umsortieren geht** — auch die manuell gesetzte Position bleibt erhalten,
  wenn die Paarung später feststeht. **Rufen, zuweisen, Ergebnis eintragen und
  Zettel drucken gehen nicht:** Es gibt niemanden anzusagen oder
  aufzuschreiben, also fehlen diese Knöpfe ganz. Die automatische Feldvergabe
  überspringt solche Spiele wie bisher, und sie bekommen keine
  Startzeit-Prognose — sonst verschöben sie die aller anderen.

  Wer die kurze Arbeitsliste bevorzugt, nimmt im **Profile**-Dialog das
  Häkchen „Spiele mit noch offener Paarung zeigen" heraus. Der Schalter gilt
  je Gerät und steht überall auf **an**, auch an Geräten, die es vor diesem
  Update schon gab.

  Über die Cloud gilt: Reicht der Platz nicht für alles, lässt der Turnier-PC
  zuerst die offenen Spiele weg. Die Arbeitsliste wird durch dieses Feature
  also nie kürzer als vorher.

## v0.9.272

- **Neu: Testsystem-Schalter.** Unter **Einstellungen → 1 · Liveticker-Ziel**
  lässt sich die ganze Installation auf **test.badhub.de** umstellen — für
  Probeturniere, Schulungen und Feldtests, ohne dass etwas im öffentlichen
  Liveticker erscheint. Mit umgestellt werden Liveticker-Push, Hallen-Check-In,
  die Cloud-Verbindung der Tablets und die Diagnose-Logs.

  Solange der Schalter an ist, steht in der Kopfzeile jeder Seite
  **„… · TESTSYSTEM"** — damit ein vergessener Probelauf nicht als echtes
  Turnier startet. Braucht das Testsystem ein eigenes Liveticker-Passwort,
  gibt es dafür direkt darunter ein Feld. Die Umstellung der Tablet-Cloud
  greift, wie jeder Wechsel der Verbindungsart, beim nächsten Stoppen und
  Starten der Übertragung.

  Wer eine **eigene** badhub-Instanz betreibt, ist nicht betroffen: Der
  Schalter rührt nur Adressen auf `badhub.de` an.

  Auf dem Testsystem sind die dafür nötigen Endpunkte seit dem 26.08.2026
  freigeschaltet. Die **Cloud-Verbindung der Tablets** funktioniert dort
  allerdings nicht — auf `test.badhub.de` läuft kein Relay; für einen Testlauf
  die Tablets auf **LAN** stellen.

- **Klarere Meldung, wenn ein Server die Anfrage gar nicht durchlässt.**
  Verlangt ein vorgelagerter Webserver eine HTTP-Anmeldung, bevor bts-light
  überhaupt antworten darf, hieß es bisher „Badhub lehnte die Anmeldung ab –
  Passwort prüfen" — und man suchte am völlig richtigen Liveticker-Passwort.
  Jetzt benennt die Meldung die Ursache. Betrifft in der Praxis nur das
  Testsystem: `test.badhub.de` liegt hinter einer solchen Wand, die für einen
  Testbetrieb erst geöffnet werden muss.

## v0.9.271

- **Spiele umsortieren geht endlich flüssig (Turnierleitungsseite).** Das
  Ziehen einer Zeile in der Warteliste war mit dem Scrollen der Liste kaum zu
  vereinbaren — bei fünfzig oder sechzig Spielen wurde daraus eine Geduldsprobe.
  Drei Dinge sind jetzt anders:

  **Halten statt wackeln.** Wer die Zeile an den unteren oder oberen Rand der
  Liste zieht und dort **stehen bleibt**, scrollt weiter. Bisher rührte sich die
  Liste nur, solange der Finger bzw. die Maus sich bewegte — man musste am Rand
  hin- und herwackeln, damit es weiterging. Das Tempo richtet sich danach, wie
  nah am Rand man ist: knapp innerhalb kriecht es (zum genauen Einsortieren),
  ganz am Rand überstreicht es die ganze Liste in gut zwei Sekunden.

  **Über den Rand hinaus ist erlaubt.** Fährt man unter die Liste hinaus, fror
  die Zeile bisher ein und nichts passierte mehr. Jetzt heißt das schlicht
  „weiter nach unten". Seitlich weit hinaus zu fahren lässt die Reihenfolge
  weiterhin unangetastet — ein Zug zu den Feldkacheln soll nicht versehentlich
  umsortieren.

  **Die Liste endet nicht mehr mitten im Zug.** Sehr lange Wartelisten laden in
  Schritten nach. Während eines Zugs war das gesperrt, die Liste hörte deshalb
  dort auf, wo sie beim Anfassen stand — bei sechzig Spielen waren die letzten
  zwanzig unerreichbar. Jetzt lädt sie auch beim Ziehen nach.

  Auf Tablets wie mit der Maus. Wer lieber ohne Ziehen arbeitet: Der Griff (⠿)
  lässt sich anfokussieren und mit den Pfeiltasten ↑/↓ bedienen — das gab es
  schon vorher.

- **Ein Tipp auf den Zieh-Griff bleibt folgenlos.** Erst ab ein paar Pixeln
  Bewegung wird aus dem Berühren ein Zug. Ohne diese Schwelle hätte das neue
  Auto-Scrollen einen unangenehmen Nebeneffekt gehabt: Wer den Griff der
  obersten sichtbaren Zeile nur berührt und kurz hält, hat den Finger schon im
  Randbereich — die Liste wäre gescrollt und die Reihenfolge hätte sich
  geändert, ohne dass sich der Finger bewegt.

- **Einen begonnenen Zug abbrechen.** Weit seitlich aus der Liste fahren und
  dort loslassen: Die Zeile springt zurück, es wird nichts geschickt. Solange
  man seitlich draußen ist, ruht der Zug ganz — bisher scrollte die Liste dabei
  weiter, und die Zeile landete beim Zurückkommen irgendwo.

- **Behoben: ein abgebrochener Zug konnte die Liste bis zum Anschlag
  durchscrollen.** Kam das Ende einer Ziehgeste nie an — weil das Fenster den
  Fokus verlor oder das Gerät dazwischenfunkte —, lief das Auto-Scrollen weiter.
  Jetzt wird der Zug in dem Fall verworfen.

- **Behoben: ein Panel ließ sich nicht mehr in eine weiter entfernte Spalte
  ziehen.** Der Zug blieb an der Grenze der Ausgangsspalte hängen, obwohl das
  Verschieben über Spaltengrenzen ausdrücklich vorgesehen ist. Betraf die
  Anordnung der Panels auf der Turnierleitungsseite, nicht die Spielliste.

- **„Nach ganz vorn" ist jetzt ein Knopf an der Zeile.** Das **↑** rechts an
  einem wartenden Spiel setzt es mit einem Tipp an die Spitze der Liste — kein
  Ziehen, kein Scrollen, egal wie lang die Liste ist.

  Den Befehl gab es schon, aber nur im ⋮-Menü, und dort stand er in keiner
  Anleitung. Die Rückmeldung „Umsortieren ist hakelig" kam von jemandem, der
  ihn deshalb nicht kannte — der häufigste Handgriff war die ganze Zeit einen
  Tipp entfernt und nicht auffindbar.

  Die Zeile bleibt dabei genauso kompakt: Megafon, ↑ und ⋮ stehen jetzt als
  Dreiergruppe zusammen, statt einzeln um Platz zu konkurrieren.

- **Behoben: Knöpfe an einer Wartelisten-Zeile reagierten nicht auf die
  Eingabetaste.** Wer sich mit Tab zum Megafon, zum ↑ oder zum ⋮-Menü
  bewegte und Enter drückte, wählte stattdessen das Spiel zum Zuweisen aus —
  der Knopf löste nie aus. Betraf alle drei; mit dem neuen ↑ fiel es auf.

- **Behoben: ein Spiel hin und wieder zurück zu schieben, wirkte beim zweiten
  Mal nicht.** Wer ein Spiel vor ein anderes setzte, es dann woandershin schob
  und kurz darauf wieder an dieselbe Stelle, sah eine Bestätigung — aber die
  Reihenfolge blieb, wie sie war. Der Turnier-PC hielt den Zug für einen
  Doppelklick, wenn alles innerhalb von zwanzig Sekunden passierte. Jetzt
  zählt jeder Zug für sich.

## v0.9.270

- **Kombi-Anzeige: Ausrichtung jetzt je Bildschirm.** Ob die Felder einer
  Kombi-Anzeige über- oder nebeneinander stehen, wird nicht mehr einmal für
  alle festgelegt, sondern beim jeweiligen Gerät — dort, wo ohnehin die Felder
  gewählt werden (**Court-Monitore → Kombi-Anzeige → Felder wählen…**).

  Das war vorher ein Kompromiss: Wer einen TV über dem Mittelgang zwischen zwei
  Feldern hängen hat und einen zweiten an der Stirnseite über drei Feldern,
  musste sich für eine Aufstellung entscheiden — der andere Bildschirm stand
  dann falsch herum.

  Ein neues Kombi-Gerät übernimmt die zuletzt gewählte Ausrichtung als
  Vorschlag; in einer Halle mit gleich montierten TVs stellt man also nur beim
  ersten um. Die Änderung erscheint auf dem Bildschirm binnen etwa einer
  Sekunde, **ohne dass die Seite neu lädt** — der Satzstand bleibt sichtbar,
  auch mitten im Spiel.

  **Für bestehende Turniere ändert sich nichts:** Der bisherige globale
  Schalter wird beim ersten Start einmalig auf alle vorhandenen Kombi-Geräte
  übernommen. Er verschwindet dafür aus den Einstellungen.

- **Behoben: hochkant montierte Kombi-Anzeigen luden endlos neu.** Eine
  Kombi-Adresse mit gedrehter Anzeige (`?rotate=90`) hielt sich selbst für
  falsch zugewiesen und baute die Seite jede Sekunde neu auf. Der Fehler steckte
  seit jeher nur in der Kombi-Anzeige — die übrigen Anzeigeseiten kannten die
  Ausnahme bereits.

## v0.9.269

- **Neu: verschlüsselter Zugang im Hallennetz (https + wss).** Der
  Tablet-Server bietet seine Seiten zusätzlich über Port **8443**
  verschlüsselt an. Auf der Seite „Felder" trägt jedes Feld dafür einen
  zweiten QR-Code mit der Marke **LAN 🔒**.

  Der spürbare Gewinn für die Turnierleitung: Über diesen Weg meldet ein
  Tablet seinen **Akkustand**. Bisher blieb die Anzeige im LAN-Betrieb leer,
  weil der Browser die Akku-Auskunft nur auf verschlüsselten Seiten
  herausgibt. Nebenbei reisen Spielernamen und Lizenznummern nicht mehr im
  Klartext durchs Hallennetz.

  Beim ersten Öffnen zeigt der Browser eine Zertifikatswarnung — einmal
  „Erweitert → trotzdem fortfahren", danach ist Ruhe, auch über Neustarts
  hinweg.

  Die Adresse braucht **keine Portangabe** (`https://192.168.1.50`) — der
  Server nutzt den Standard-Port 443. Ist der auf dem Turnier-PC belegt,
  weicht er auf 8443 aus; die angezeigten Adressen und QR-Codes tragen den
  Port dann mit.

  **Es ändert sich nichts von selbst.** Port 8088 bleibt unverändert offen,
  die Court-Monitore laufen weiter wie bisher, und der bisherige QR-Code
  bleibt die Vorgabe. Wer umstellen will, tut das **zwischen** Turnieren:
  Für den Browser ist die neue Adresse eine andere Herkunft, und ein Tablet
  bewahrt ein noch nicht bestätigtes Ergebnis dort auf.

  Zwei bewusste Grenzen: Court-Monitor-Pis bekommen zwar Verschlüsselung,
  aber keinen Akkustand — ihr Kiosk-Browser umgeht die Warnung, statt sie zu
  bestätigen. Und beim interaktiven Setup erscheinen jetzt **zwei**
  Firewall-Abfragen statt einer.

  Details: [tablet.md](tablet.md), Spec
  [features/lan-tls-verschluesselt.md](features/lan-tls-verschluesselt.md),
  [ADR 0047](adr/0047-lan-tls-konkretisierung.md).

## v0.9.268

- **Neu: „⟳ Tablets" in der Turnierleitung.** Der Knopf oben rechts lässt nach
  einer Rückfrage **alle Zähltablets** ihre Seite neu laden — auch die mit
  laufendem Spiel, deren Bildschirm dabei kurz springt. Der Spielstand geht
  nicht verloren.

  Gebraucht wird er selten: Ein Tablet holt sich einen neuen Stand seit
  v0.9.266 zwischen zwei Spielen von selbst. Der Knopf ist für den Fall, dass
  die Turnierleitung nicht warten will — etwa nach einem Update in der Pause.

  Zwei Dinge, die im Betrieb auffallen können: Ein Tablet, dessen geladene
  Seite älter als dieses Update ist, kennt den Befehl noch nicht und verwirft
  ihn still. Und ein Gerät, das nichts speichern darf (Kiosk mit gesperrtem
  Browser-Speicher), springt mitten im Spiel bewusst nicht — dort überlebte
  der Stand das Neuladen nicht; es zeigt stattdessen den Hinweis.

## v0.9.267

- **Der Beendet-Tab im Liveticker zeigt wieder den ganzen Turniertag.** Am
  Köpi-Cup 2026 hörte die Liste der beendeten Spiele mitten am zweiten
  Turniertag auf: 500 Einträge, dann nichts mehr — wer sein Ergebnis suchte
  und früh gespielt hatte, fand es nicht. Die Grenze war als Schutz für
  extrem große Turniere gedacht und lange großzügig bemessen; ein Turniertag
  mit über 500 Spielen hat sie eingeholt. Sie liegt jetzt bei 1000.

  **Die Liste „in Vorbereitung" reichte ebenfalls nicht weit genug.** Sie
  kappte bei 15 Spielen — und zwar des gesamten Turniers, nicht je Halle oder
  je Klasse. Wessen Spiel weiter hinten lag, tauchte dort nie auf. Auch das
  war einmal richtig, als badhub diese Liste noch als einzige Quelle des
  Vorbereitungs-Tabs las; inzwischen holt sich badhub den Spielplan
  zusätzlich über einen eigenen Weg, und die Liste ist nur noch der
  Rückfallweg. Sie reicht jetzt bis 150 Spiele.

  Beides betrifft ausschließlich, wie viel bts-light an badhub meldet. Am
  Bild in der Halle und an den Tablets ändert sich nichts, und die gemeldete
  Datenmenge bleibt mit rund 370 KiB weit unter dem, was badhub annimmt.

## v0.9.266

- **Neu: Das Tablet merkt, wenn es veraltet ist.** Ein Turnier-Tablet läuft
  tagelang mit derselben geladenen Seite; ein Update erreicht es nur über ein
  Neuladen, und das passiert von selbst nicht. Jetzt vergleicht die Seite bei
  jedem Lebenszeichen, ob der Turnier-PC noch dieselbe Fassung ausliefert.

  **Steht kein Spiel auf dem Feld, lädt sie sich sofort selbst neu** — das
  trifft die meisten Geräte zwischen zwei Spielen, und niemand muss etwas tun.
  Läuft gerade ein Spiel, erscheint oben nur ein Hinweis mit dem Knopf „Jetzt
  laden": Mitten im Zählen darf der Bildschirm nicht springen.

  Neu geladen wird mit einer eigenen Adresse, die der Browser nicht aus seinem
  Zwischenspeicher bedienen kann.

## v0.9.265

- **Satz- und Spielende werden jetzt im offiziellen Wortlaut angesagt.** Statt
  „Den ersten Satz gewinnt X" heißt es „**Der erste Satz wurde gewonnen von**
  X mit 21:12.", und am Ende „**Das Spiel wurde gewonnen von** X mit 21:17,
  15:21 **und** 24:22." — die Satzbilanz („zwei Sätze zu eins") entfällt, die
  Stände sagen sie ohnehin.
- **Neu: der Zwischenstand nach einem Ausgleich.** Steht es nach dem Satz
  gleich, folgt „**Einen Satz beide.**" (bei längeren Formaten „Zwei Sätze
  beide."). Das fehlte bisher ganz — dabei ist es im Saal genau die Angabe,
  auf die es ankommt. Bei Führung bleibt es wie gehabt beim Satzergebnis.

## v0.9.264

- **Behoben: Die Disqualifikation nannte den falschen Grund.** Bei Gelb und Rot
  heißt es „wegen unsportlichen Verhaltens", bei Schwarz dagegen „wegen
  **grober Unsportlichkeit**" — v0.9.263 hatte hier den Zusatz von Gelb/Rot
  übernommen. Richtig war daran nur, dass überhaupt ein Grund fehlte.
- **Die Eröffnung sagt jetzt „und zu meiner Linken".** Kleines Wort, aber es
  gehört zur Ansage. Die Reihenfolge ist übrigens fest: immer erst rechts,
  unabhängig davon, wer aufschlägt.
- **Nach jeder Pause kommt die Freigabe.** Bisher sprang die Ansage nach der
  Unterbrechung auf den reinen Punktestand zurück; jetzt heißt es „{Stand},
  bitte spielen." — bis zum nächsten Ballwechsel.

## v0.9.263

- **Behoben: Die Pause hieß auch bei 15er-Zählweise „Pause bei 11 Punkten".**
  Die Unterbrechung kommt bei 21er-Sätzen nach 11 Punkten, bei 15ern nach 8 —
  die Überschrift nannte aber immer 11. Sie folgt jetzt der Zählweise des
  Spiels. Der Zeitpunkt der Pause selbst war schon immer richtig.
- **Behoben: Der Entscheidungssatz wurde als „Dritter Satz" angesagt.** Steht
  es Satz gegen Satz, heißt er in der Ansage „Entscheidungssatz" — so sagt es
  das Regelwerk. Bei welcher Nummer das eintritt, hängt von der Zählweise ab.
- **Behoben: Die Disqualifikation wurde verkürzt angesagt.** Statt nur
  „{Name}, disqualifiziert." heißt es jetzt vollständig „{Name},
  disqualifiziert wegen unsportlichen Verhaltens." — wie bei Verwarnung und
  Fehler, wo der Grund schon immer dabeistand.

## v0.9.262

- **Neu: Wunschfeld für einzelne Spiele.** Im ⋯-Menü eines Spiels lässt sich
  jetzt ein Feld wählen. Die Automatik legt dieses Spiel dann nur dorthin — und
  hält das Feld frei, sobald das Spiel dran ist. Damit landet das Endspiel auf
  dem Hauptfeld, statt auf dem, das zufällig zuerst frei wird.

  **Freigehalten wird erst ab Spielbereitschaft**, nicht schon beim Setzen:
  Solange die Spieler noch im Halbfinale stehen oder ihre Pflichtpause läuft,
  darf ein anderes Spiel auf das Feld. So steht das Hauptfeld nicht den halben
  Tag leer, nur weil jemand morgens vorausgeplant hat.

  In der Liste zeigt eine Marke das gewählte Feld und färbt sich, wenn es
  gerade belegt ist — man sieht also auch, worauf ein Spiel wartet. Von Hand
  bleibt alles möglich, es kommt nur eine Rückfrage. Der Wunsch verschwindet
  von selbst, sobald das Spiel auf dem Feld steht.

  Für Spiele mit Wunschfeld gibt es keine Startzeit-Prognose: Die Vorhersage
  rechnet mit Hallen, nicht mit einzelnen Feldern, und wäre hier systematisch
  zu früh — sie würde auch die Zeiten aller nachfolgenden Spiele verschieben.

## v0.9.261

- **Neu: Die Anzeigen kosten deutlich weniger Daten — die Anzeige bleibt
  dieselbe.** Bisher luden die Court-Monitore den kompletten Spielfeldzustand
  im Sekundentakt neu; gemessen waren das zuletzt rund 29 GB je
  Turnierwochenende über die Cloud. Jetzt fragen die Geräte mit ihrer
  bekannten Marke (ETag): Ist der Zustand unverändert, antwortet der Relay mit
  „unverändert" (304) und überträgt nichts. Im Turnierbetrieb ist das der
  Normalfall — gezählt wird nur, wenn sich wirklich etwas ändert. Erwartung:
  rund 90 % weniger Datenverkehr (gemessen wird das nach dem nächsten
  Turnier). Im LAN funktioniert dasselbe Verfahren für die eigenen Monitore.
- **Neu: Der Pausen-Countdown rechnet mit der Server-Uhr.** Bisher kam die
  Restzeit aus der Geräte-Uhr; nach Wochen im Dauerbetrieb gehen die
  Pi-Uhren oft nach, und der Countdown lief langsamer als die Realität.
  Jetzt stammt der Offset aus dem Abruf selbst (und aus dem Herzschlag des
  Push-Kanals) — er überlebt auch eine lange „unverändert"-Reihe, und die
  Spieldauer in der Kopfzeile zählt aus derselben Quelle weiter.
- **Neu: Nach einem Verbindungsbruch holt ein Monitor zuverlässig auf.**
  Kommt der Relay nicht mehr an, pollt er trotzdem weiter — im gesunden
  Zustand bis zu 10 Minuten, im ungesunden alle 60 Sekunden —, damit er
  nach einer Unterbrechung sofort wieder den aktuellen Stand hat.
- **Neu: Die Werbe-Anzeige nutzt dasselbe Verfahren.** Ihr 1-Sekunden-Abruf
  (rund 9,9 KB/s je Gerät) wird ebenfalls auf Marke + 304 umgestellt.

## v0.9.260

- **Behoben: Eine von Hand gesetzte Halle legte das Spiel still.** Im
  Mehr-Hallen-Betrieb braucht ein Spiel einen Vorbereitungs-Aufruf, damit die
  Automatik es vergibt — oder eine Halle aus der Vorverteilung, die den Aufruf
  ersetzt. Wies die Turnierleitung einem Spiel von Hand eine Halle zu, wurde
  die automatische Zuordnung dabei geräumt (richtig so, die Turnierleitung
  entscheidet) — und mit ihr fiel der Aufruf-Ersatz weg. Das Spiel, das eben
  noch verteilt wurde, war danach für die Automatik unsichtbar.

  Die Wirkung war damit das Gegenteil der Absicht: Ausgerechnet der Griff, mit
  dem man steuern will, ließ das Spiel liegen — ohne Hinweis. Eine von Hand
  gesetzte Halle ersetzt den Aufruf jetzt genauso wie eine vorverteilte.

  Die Bindung bleibt unverändert: Ein Spiel mit Hand-Halle wartet weiterhin auf
  ein Feld seiner Halle, statt in die andere zu rutschen.

## v0.9.259

- **Neu: Die Turnierleitung erfährt es, wenn ein Ergebnis fehlt.** Ist ein
  Spiel nach seinen Sätzen entschieden — die Endpunkte sind erreicht —, das
  Feld aber weiterhin belegt, meldet die Turnierleitungs-Oberfläche das nach
  einer Minute: als rote Marke an der Feld-Kachel und als Zeile im Störungsband
  oben. Bisher fiel so ein Fall nur auf, wenn jemand zufällig hinsah und den
  Satzstand selbst deutete.

  Die Meldung nennt Feld und Halle und zeigt sich auch dann, wenn das Gerät auf
  eine andere Halle gefiltert ist — sonst verschwiege sie genau den Fall, für
  den sie gedacht ist.

  **Sie schweigt bewusst**, wenn das Ergebnis bereits beim Turnier-PC liegt und
  nur auf BTP wartet: Dorthin muss niemand laufen. Ebenso in der Satzpause,
  während ein Satz läuft, bei Aufgabe und kampflosen Wertungen und dann, wenn
  die Zählweise eines Spiels unbekannt ist. Falsche Warnungen kosten den
  Glauben an alle anderen.

  Wer sie trotzdem loswerden will, setzt `finished_warning_seconds` in der
  Konfiguration auf `0` — das wirkt sofort, ohne neue Version.

## v0.9.258

- **Neu: Felder sperren von der Turnierleitungs-Oberfläche.** Fällt ein Feld
  aus — gerissenes Netz, defekte Beleuchtung, nasser Boden —, musste die
  Turnierleitung bisher quer durch die Halle zum Turnier-PC, um es aus der
  automatischen Vergabe zu nehmen. Jetzt steht im ⋯-Menü jeder Feld-Kachel
  „Feld sperren". Es ist dieselbe Sperre wie am PC, nicht eine zweite.

  Läuft gerade ein Spiel darauf, sagt der Eintrag das ehrlich („Feld nach
  diesem Spiel sperren") — die Partie zählt ungestört zu Ende. Das Freigeben
  fragt nach, das Sperren nicht: Eine zu viel gesetzte Sperre fällt sofort
  auf, ein versehentlich freigegebenes Feld bekommt dagegen sofort wieder ein
  Spiel.

  Wird das letzte offene Feld einer Halle gesperrt, verlieren die dorthin
  vorverteilten Spiele ihre Hallenbindung und gehen in die andere Halle —
  sonst warteten sie stumm auf ein Feld, das es nicht mehr gibt.
- **Behoben: Eine gesetzte Feldsperre verschwand beim Speichern der
  Einstellungen.** Wer ein Feld sperrte und danach am Turnier-PC irgendeine
  Einstellung speicherte, hatte die Sperre still verloren — die Automatik legte
  wieder Spiele darauf. Der Fehler war seit Längerem bekannt und wog bisher
  wenig, weil nur am PC gesperrt wurde; mit der Bedienung aus der Halle wäre er
  teuer geworden.
- **Sperren gelten jetzt für ein Turnier.** Bisher stand eine Sperre auch am
  nächsten Turniertag noch in der Liste — und traf dort ein beliebiges anderes
  Feld, weil die Feldnummern aus BTP je Turnier neu vergeben werden. Beim
  Turnierwechsel werden sie verworfen.

## v0.9.257

- **Behoben: Eine Halle hinzunehmen rief die halbe Vergangenheit nach.** Stellte
  man am Ansage-Gerät die Halle um oder auf „alle Hallen", sagte es schlagartig
  jedes dort laufende Spiel noch einmal an. Jetzt gilt, was man erwartet: Ab
  dem Umschalten werden **neue** Aufrufe angesagt, laufende Spiele bleiben
  stumm.
- **Behoben: Die Hallen-Auswahl wählte sich gegenseitig ab.** Die Halle lässt
  sich an drei Stellen setzen — auf dem Dashboard, in den Ansage-Einstellungen
  und (am Cloud-Slave) im Geräte-Panel. Wurde sie an einer Stelle geändert,
  arbeitete die Ansage-Seite noch mit ihrem alten Stand und schrieb ihn beim
  nächsten Speichern zurück; die eben gewählte Halle war wieder weg. Die
  Auswahl wird jetzt überall nachgezogen.
## v0.9.255

- **Neu: Anzeigen melden es, wenn sie stillstehen.** Court-Monitore froren
  gelegentlich auf einem alten Stand ein — die Seite lief weiter und zeigte
  weiter ein gültiges Bild, sie übernahm nur nichts Neues mehr. Bisher
  hinterließ genau das keine Spur: Der Log-Upload der Anzeigen hängt an
  JS-Fehlern und am Schließen der Seite, und ein stiller Hänger ist beides
  nicht. Übrig blieb „hängt öfters mal" ohne Anhaltspunkt.

  Beide Anzeige-Seiten prüfen sich jetzt alle zehn Sekunden selbst: Kam
  überhaupt noch eine Antwort zurück, und wurde noch ein Stand übernommen oder
  bestätigt? Bleibt eines davon länger als eine Minute aus, schreiben sie das
  ins Log und laden es sofort hoch — samt der Angabe, ob gar nichts mehr
  ankommt (Netz, Gerät) oder ob die Seite die Antworten verwirft. Genau diese
  Unterscheidung war am hängenden Monitor bisher nicht möglich. Erholt sich
  die Anzeige, steht auch das im Log.

  Eine ruhige Halle löst dabei nichts aus: Die Bestätigung „nichts Neues"
  zählt wie ein übernommener Stand.

  **Am Bild ändert sich nichts.** Der Wächter stellt fest und schweigt
  ansonsten — er lädt die Seite nicht neu und greift nicht ein. Solange
  ungeklärt ist, woran das Einfrieren liegt, würde eine Selbstheilung die
  Spur verwischen, wegen der er gebaut wurde.
## v0.9.254

- **Behoben: Tablets, die zählen, aber ihr Spiel nicht abschließen können.**
  Am Turnier standen Geräte, die ihre Punkte weiter übertrugen, das Ergebnis
  aber nicht loswurden — auf dem Schirm stand dabei durchgehend „wird
  automatisch wiederholt, bis es ankommt". Ein Versprechen, das nie eingelöst
  wurde: Der Turnier-PC lehnte genau dieses Ergebnis dauerhaft ab, und keine
  Wiederholung konnte daran etwas ändern. Das Tablet unterscheidet jetzt, ob
  eine Wiederholung überhaupt etwas retten kann. Netzfehler und Absagen, die
  am Turnier-PC hängen, werden weiter wiederholt wie bisher. Eine inhaltliche
  Ablehnung — etwa ein Satz, der nicht zur Zählweise des Spiels passt — beendet
  den Versuch, nennt den Grund im Klartext und gibt den Absende-Knopf wieder
  frei. Im Zweifel wird wiederholt.
- **Ein eingereihtes Ergebnis gilt als angenommen.** Scheitert das Schreiben
  nach BTP, legt der Turnier-PC das Ergebnis in seine Nachschub-Queue und
  reicht es später nach — es ist dort sicherer aufgehoben als im Tablet, denn
  die Queue liegt auf der Platte. Trotzdem meldete er dem Tablet bisher
  „abgelehnt", das daraufhin an einem längst erledigten Ergebnis klebte. Jetzt
  quittiert er es.
- **Abgelehnte Ergebnisse stehen im Log.** Bisher protokollierte der
  Turnier-PC nur den Erfolg; ein Tablet, das nicht abschließen konnte,
  hinterließ dort keine Spur. Jetzt nennt jede Ablehnung Feld, Spiel und
  Grund. Läuft die Nachschub-Queue über (Deckel 200, nur nach sehr langem
  BTP-Ausfall), ist auch das eine Fehlerzeile statt eines stillen Verlusts.

## v0.9.253

- **Behoben: Die Schiri-Rotation setzte Schiedsrichter in laufende Spiele.**
  Wurde die Automatik mitten im Turnier eingeschaltet, bekamen sofort alle
  gerade laufenden Partien eine Besetzung. Dieselbe Wirkung hatte jedes
  Speichern der Einstellungen (das stoppt und startet die Übertragung) und
  jeder App-Neustart: Die Rotation kannte danach keinen Vorher-Stand mehr und
  hielt jedes belegte Feld für frisch belegt. Jetzt ist ihr **erster Blick**
  immer nur Ausgangslage — bestückt wird ausschließlich ein Feld, dessen
  Wechsel sie selbst beobachtet hat. Laufende Spiele bleiben unangetastet.
- **Behoben: Das Speichern der Einstellungen schickte alle Spieler in die
  Pause.** Der Zeitpunkt „Spiel beendet" lag nur im Arbeitsspeicher; nach
  einem Neustart der Übertragung galten schlagartig alle beendeten Spiele als
  soeben beendet, und jede Mindestpause lief von vorn los — auch wenn an der
  Wartezeit gar nichts geändert worden war. Der Stempel liegt jetzt bei den
  Spielzeiten auf der Platte und überlebt Neustart wie Speichern.
- **Behoben: Eine geänderte Pausenzeit wirkte rückwirkend.** Wer die
  Mindestpause umstellte, verlängerte oder verkürzte damit auch alle schon
  laufenden Pausen. Die geltende Länge wird jetzt **beim Spielende
  eingefroren**: Die neue Zeit gilt für Spiele, die danach enden; bereits
  laufende Pausen bleiben, wie sie angekündigt waren.
- **Neu: Ein pausierendes Spiel lässt sich trotzdem aufs Feld schieben.** Die
  Zeile ist in der Turnierleitungs-Oberfläche wieder wählbar und ziehbar; vor
  dem Schreiben kommt eine Rückfrage, die nennt, wer noch bis wann pausiert.
  Trifft zugleich die andere Halle zu, stehen beide Gründe in **einer**
  Rückfrage. Wer gerade auf einem anderen Feld spielt, bleibt unwählbar — das
  lehnt der Turnier-PC ohnehin ab.
## v0.9.252

- **Neu: Aushang für die Halle.** Ein A4-Blatt mit zwei QR-Codes zum Ausdrucken
  und Aufhängen: links die Teilnehmerliste, über die jede Spielerin und jeder
  Spieler auf das eigene Profil kommt — mit Halle, sobald sie feststeht, der
  Zahl der Spiele bis zum eigenen Aufruf und der Zeitprognose fürs nächste
  Spiel. Rechts der Liveticker für alle, die mitfiebern. Turnierlogo und
  Turniername stehen im Kopf, beide Adressen zusätzlich im Klartext. Zu finden
  auf dem Hauptbildschirm unter „Aushang für die Halle"; gedruckt wird über den
  normalen Druckdialog, der auch „als PDF speichern" anbietet. Voraussetzung
  ist die öffentliche Live-Seite in den Einstellungen — fehlt sie, sagt die
  Vorschau das, statt ein Kürzel zu raten.
## v0.9.251

- **Behoben: Der Zähltafelbediener wechselte mitten im laufenden Spiel.**
  Stand beim Belegen eines Feldes niemand in der Warteschlange, blieb das Feld
  zunächst ohne Bediener und zeigte den Hinweis auf den Verlierer des
  Vorspiels. Sobald danach irgendwo jemand fertig wurde, hängte die App diesen
  Wartenden nachträglich dem längst laufenden Spiel an — am Feld stand
  plötzlich ein anderer Name, obwohl sich nichts geändert hatte. Die Vergabe
  gehört zum Aufruf: Findet sie niemanden, bleibt dieses Spiel ohne Bediener,
  und wer später frei wird, ist für das nächste Spiel dran.

## v0.9.250

- **Behoben: Der gedruckte Schiedsrichterzettel hatte kein Gitter.** Innenlinien
  des Rasters und graue Zeilen fehlten auf dem Papier, während die Vorschau am
  Bildschirm vollständig aussah — der WebView lässt Hintergrundfarben beim
  Drucken weg, und genau daraus bestehen die Linien. Das Blatt verlangt sie
  jetzt ausdrücklich. Betrifft alle Zettel-Drucke: Turnier-PC wie
  Turnierleitungs-Seite.
- **Das Vorschaufenster nutzt jetzt die Bildschirmbreite** und zeigt ein
  A4-Blatt quer ohne seitliches Scrollen, sofern der Monitor es hergibt.
- **Neu: „Leeres Blatt" aus der Vorschau heraus.** Wurde zu einem Spiel nichts
  gezählt, sagt das Fenster das — und bietet einen Knopf, der den leeren
  Vorabzettel nachholt. Bisher gab es das leere Blatt nur über „In Vorbereitung"
  und das TL-Kebab.

## v0.9.249

- **Der Schiedsrichterzettel sieht jetzt aus wie der gewohnte Bogen.** Sechs
  Blöcke à 33 Spalten, vier Zeilen je Block, A/R-Spalte, Satzergebnis im Kopf,
  Unterschriftszeilen für Schiedsrichter und Referee. Die Zeichen in der Zelle
  folgen der üblichen Konvention: **W** Warnung, **F** Fehler, **R**
  Oberschiedsrichter gerufen, **D** Disqualifikation. Oben links steht das
  Turnierlogo, kein Verbandslogo.
- **Neu: der leere Zettel zum Mitgeben.** Für ein Spiel, das noch aussteht,
  lässt sich das Blatt vorab drucken — Kopf, Namen und Verein sind gedruckt,
  das Raster bleibt frei und wird von Hand geführt. Zu finden am Turnier-PC im
  Tab „In Vorbereitung" (Spiele anhaken, dann „Zettel") und in der
  Turnierleitungs-Seite im ⋮-Menü jeder Zeile.
- **Neu: Zettel drucken sich auf Wunsch von selbst.** Ist der Autodruck
  eingeschaltet, geht das Blatt an den eingestellten Drucker, sobald ein Spiel
  auf einem Feld steht **und** ein Schiedsrichter zugeordnet ist — egal, in
  welcher Reihenfolge beides passiert, und auch bei der automatischen
  Feldvergabe. Gedruckt wird ohne Dialog, höchstens ein Blatt je Spiel; ein
  Neustart der App druckt nichts nach.
- **Der Drucker ist im Setup wählbar** (Abschnitt „Schiedsrichterzettel"),
  Vorgabe ist der Windows-Standarddrucker. Das Papierformat stellt BTS Light
  selbst ein: A4 quer. Antwortet der Drucker nicht, erscheint ein Hinweis in
  der App statt eines stummen Fehlschlags.
- Der Vermerk „Internes Turnier-Archiv — kein amtlicher Beleg" entfällt; der
  Verein steht jetzt immer auf dem Blatt, wenn BTP ihn kennt.

## v0.9.248

- **In einer fernen Halle wird der Schiedsrichter jetzt mit angesagt.** Bei
  Turnieren, deren zweite Halle über die Cloud angebunden ist, nannte die
  Ansage dort Spieler und Bedienung, aber nie Schiedsrichter oder
  Aufschlagrichter — obwohl beide längst bis dorthin übertragen wurden. Die
  Halle sagt damit jetzt dasselbe an wie der Turnier-PC.

## v0.9.247

- **Werbebilder bekommen eine eigene Hintergrundfarbe.** Bisher lag die
  Vollbild-Werbung am freien Feld immer auf Schwarz — ein Sponsorlogo, das für
  weißen Grund gemacht ist, stand damit im schwarzen Kasten. Die Farbe wird je
  Bild eingestellt, mit Vorschau direkt daneben.
- **Auf Wunsch steht die Feldbezeichnung über der Werbung.** Bisher verschwand
  sie, sobald ein Werbebild lief — der Zuschauer sah nicht mehr, welches Feld
  der Bildschirm zeigt. Das Bild wird dafür etwas verkleinert, damit die
  Bezeichnung immer auf der Hintergrundfarbe steht und nie auf dem Motiv.
- **Die Schriftfarbe wählt das Programm selbst** — hell auf dunklem Grund,
  dunkel auf hellem. Unlesbar einstellen kann man sie also nicht.
- Beides wirkt im Hallennetz wie in der Cloud. Ohne Einstellung sieht alles aus
  wie bisher.

## v0.9.246

- **Der Schiedsrichter wird jetzt auch bei der automatischen Feldansage genannt.**
  Bisher hörte man ihn nur beim manuellen Aufruf und beim 2./3. Aufruf — die
  automatische Ansage neu belegter Felder ließ Schiedsrichter und
  Aufschlagrichter weg. Dieselbe Belegung klang dadurch je nach Auslöser anders.
- **Die Zähltafelbedienung wird jetzt angesagt, auch wenn sie nicht zugewiesen
  wurde.** Turniere, die nur mit dem pro-Feld-Hinweis („Verlierer des vorigen
  Spiels") arbeiten, hörten vorher nie eine Bedienungs-Ansage, obwohl der Name
  am Bildschirm stand.
- **Beides ist jetzt abschaltbar** — zwei neue Häkchen in den
  Ansage-Einstellungen: „Zähltafelbedienung mit ansagen" und „Schiedsrichter mit
  ansagen" (beide ab Werk an). Die eigenen Knöpfe „SR/AR ansagen" und
  „Bedienung nachrufen" bleiben davon unberührt.
- **Der Schiedsrichterzettel passt wieder aufs Blatt.** Raster und Namensspalte
  waren zusammen 16 mm breiter als die bedruckbare Fläche, und Name plus Verein
  brauchten mehr Höhe als ihre Zeile — die Spielernamen wirkten dadurch zu groß.
  Lange Doppelnamen werden jetzt gekürzt, statt das Raster vom Blatt zu
  schieben.
- **Der Zettel ist in der Turnierleitungs-Seite jetzt auch an beendeten Spielen
  abrufbar** — dort im ⋮-Menü zusammen mit „Ergebnis korrigieren" und
  „Punktverlauf", statt loser Knöpfe an der Zeile.

## v0.9.245

- **Der Cloud-Server rechnet die Feld-Übersicht nur noch einmal aus, statt für
  jede Anzeige einzeln.** Zwanzig Fernseher in einer Halle fragen viermal je
  Sekunde nach; bisher baute der Server jede dieser achtzig Antworten von
  Grund auf neu — auch die, die am Ende nur „nichts Neues" lautete. Jetzt
  entsteht sie einmal und gilt, bis sich wirklich etwas ändert.
- **Spätestens nach einer Viertelsekunde** wird ohnehin neu gerechnet. Sollte
  also je eine Änderung übersehen werden, hängt die Anzeige nicht daran fest.
- Im Hallennetz gab es das schon seit v0.9.236; die Cloud zieht damit nach.
  Nachtrag zur Spec `monitor-livestand-push` (Etappe S9).

## v0.9.244

- **Ausgefüllte Schiedsrichterzettel lassen sich drucken.** Für jedes mit Tablet
  gezählte Spiel: Punktverlauf, Aufschlagfolge, Karten, Verletzungen,
  Unterbrechungen, Überstimmungen und Zeiten auf einem A4-Blatt quer — am
  Turnier-PC und auf der Turnierleitungs-Seite, einzeln oder als Stapel für eine
  ganze Runde. Bedienung: [schiedsrichterzettel.md](schiedsrichterzettel.md).
- **Karten überleben jetzt einen Gerätewechsel.** Bisher lagen sie nur im
  Speicher des jeweiligen Tablets, erreichten den Turnier-PC nie und waren nach
  dem Turnier verloren. Sie gehen weiterhin **nicht** zu badhub und **nicht** in
  den Liveticker.
- **Ein Undo nimmt jetzt auch die Karte zurück, nicht nur den Punkt.** Bisher
  blieb eine rote Karte nach dem Zurücknehmen ihres Punktes stehen.
  Zurückgenommenes verschwindet aber nicht spurlos: Es steht durchgestrichen im
  Protokoll des Zettels.
- **Die rote Karte ist nur noch wählbar, wenn ihr Punkt auch zählen kann.**
  Vorher konnte er in einer Pause oder unmittelbar nach dem letzten Punkt still
  verschluckt werden, während die Karte trotzdem protokolliert wurde.
- **Vorgänge sind auch in Pausen erfassbar** — dort passieren die meisten
  Verletzungs- und Unterbrechungs-Meldungen. Neu erfassbar: Behandlung
  Beginn/Ende, Unterbrechung, Überstimmung, Oberschiedsrichter gerufen.
- Ein per Walkover gewertetes Spiel wird jetzt auch im Punktverlauf und im
  Zettel abgeschlossen — bisher tat das jeder Ergebnisweg **außer** diesem.

> **Reihenfolge beim Ausrollen:** erst den Relay, dann die App. Ein alter Relay
> verwirft die neuen Tablet-Frames still.

## v0.9.243

- **Die Cloud-Anzeigen laden nicht mehr bei jedem Abruf den ganzen Stand
  herunter.** Hat sich nichts geändert, antwortet der Server jetzt auch dort
  mit einer leeren Bestätigung — im Hallennetz war das schon seit v0.9.236 so.
  Gemessen an einem Testturnier mit zwanzig Feldern: **0,61 MB/s vorher,
  praktisch nichts nachher**, bei genau demselben Bild auf dem Bildschirm.
- Das betrifft alle Turniere, die über die Cloud angebunden sind — also die,
  die hinter einer Firmen-Firewall spielen.
- Nachtrag zur Spec `monitor-livestand-push` (Etappe S8): Die Messung nach der
  letzten Etappe hat gezeigt, dass diese Einsparung bisher nur im Hallennetz
  ankam.

## v0.9.242

- **Eine Anzeige kann jetzt den Stand eines einzelnen Feldes abrufen**, statt
  immer die ganze Halle zu bekommen: `…/health?court=<Feldnummer>` liefert
  dieselbe Antwort wie sonst, nur mit diesem einen Feld darin. Im LAN wie in
  der Cloud.
- Ohne den Zusatz ändert sich nichts — die Feld-Übersicht bekommt weiterhin
  alle Felder.
- Eine unbekannte oder unsinnige Feldnummer liefert einfach eine leere Liste.
  Bewusst so: Wer von außen Feldnummern durchprobiert, soll an der Antwort
  nicht ablesen können, welche es gibt.
- Achte Etappe (S7) und damit die letzte der Spec `monitor-livestand-push`.
  Welche Anzeige den schmalen Abruf nutzen soll, entscheidet die Nachmessung —
  heute holt der Einzelfeld-Monitor seinen Stand über einen eigenen Weg.

## v0.9.241

- **Die Anzeigen merken jetzt zuverlässig, ob ihre Leitung noch lebt.** Der
  Server schickt alle zehn Sekunden ein stilles Lebenszeichen über dieselbe
  Leitung, über die auch die Spielstände angestoßen werden. Vorher schloss
  eine Anzeige aus „es kommt gerade nichts" auf „die Leitung ist tot" — in
  einer ruhigen Halle zwischen zwei Ballwechseln also ständig. Umgekehrt
  konnte eine Leitung stundenlang als offen gelten, ohne dass je etwas
  ankam.
- **Bleibt das Lebenszeichen über 25 Sekunden aus**, baut die Anzeige die
  Verbindung von sich aus neu auf, statt auf eine tote zu warten. Ein
  einzelner fehlgeschlagener Abruf genügt außerdem, um sofort wieder in den
  schnellen Sicherheitstakt zu gehen.
- **Neuer Schalter „Sicherheitsabruf entlasten"** (in der `config.json`:
  `push_fallback_slow`, standardmäßig **aus**). Ist er gesetzt, fragt eine
  Anzeige mit gesunder Leitung nur noch alle vier Sekunden nach, statt
  viermal je Sekunde — die eigentliche Entlastung dieser Reihe. Wer ihn
  nicht setzt, merkt von dieser Version nichts.
- Siebte Etappe (S6) der Spec `monitor-livestand-push`; offen bleibt nur
  noch der schmale Einzelfeld-Abruf.

## v0.9.240

- **Die Feld-Übersicht zeichnet bei einem Punkt nur noch die Ziffern neu.**
  Bisher warf sie bei jedem eintreffenden Stand das komplette Bild weg und
  baute alle Feldkacheln von vorn auf — bei zwanzig Feldern rund siebzig Mal
  je Sekunde, für eine Änderung von zwei Ziffern. Das war der Grund, warum
  die Anzeigen auf schwächeren Raspberry Pis ruckelten.
- **Neu gebaut wird weiterhin, sobald sich mehr ändert als der Punktestand:**
  neuer Satz, anderes Spiel, Feld wird frei oder belegt, Behandlungspause,
  Turnierleitung gerufen, andere Feld-Reihenfolge, andere Halle oder
  Hallen-Farbe, geänderte Namen — und beim Umschalten der Hallen-Anzeige.
- **Spätestens alle 30 Sekunden** wird ohnehin einmal komplett neu gezeichnet.
  Sollte sich also je etwas verschieben, richtet sich die Anzeige von selbst
  wieder ein, statt bis zum nächsten Spielwechsel falsch zu bleiben.
- Am Einzelfeld-Monitor ändert sich nichts — der hat nie ein ganzes Bild
  weggeworfen.
- Sechste von sieben Etappen der Spec `monitor-livestand-push`.

## v0.9.239

- **Die Anzeigen können jetzt erkennen, welcher Stand neuer ist.** Jeder
  Feld-Stand trägt eine laufende Nummer — dieselbe, die schon im Anstoß
  über die Leitung geht. Damit kann eine Anzeige zwei Antworten, die sich
  überholen, richtig einordnen statt die zweite blind anzuwenden. Für die
  Turnierleitung ändert sich nichts; es ist die Grundlage dafür, dass die
  Anzeigen in der nächsten Etappe nur noch die betroffene Feldkachel neu
  zeichnen statt das ganze Bild.
- **Die Nummer übersteht einen Neustart.** Sie beginnt bei der Uhrzeit statt
  bei eins — sonst hätte eine Anzeige nach einem Neustart des Turnier-PCs
  jeden neuen Stand für veraltet gehalten und wäre stehengeblieben, bis der
  Zähler den alten Wert überholt hat.
- Ältere Stände ohne diese Nummer werden weiterhin normal angezeigt.
- Fünfte von sieben Etappen der Spec `monitor-livestand-push`.

## v0.9.238

- **Eine Feldzuweisung erscheint jetzt sofort auf den Anzeigen.** Bisher
  erfuhren Court-Monitore und Übersichts-TVs nur von gezählten Punkten
  unmittelbar; dass ein Spiel neu aufs Feld kommt, das Feld frei wird oder
  ein Spiel auf ein anderes Feld wandert, fanden sie erst bei ihrer nächsten
  regelmäßigen Abfrage heraus.
- **Auch ein in BTP von Hand eingetragener Spielstand erscheint sofort.**
  Wird gezählt, ohne dass ein Tablet beteiligt ist, war dieser Sprung für
  die Anzeigen bisher unsichtbar bis zur nächsten Abfrage.
- Geweckt wird dabei **nur das betroffene Feld** — bei einem Feldwechsel
  genau zwei: das frei gewordene und das neu belegte. Ändert sich nichts,
  passiert nichts; sonst weckte jeder Abgleich mit BTP alle Anzeigen.
- Gilt im Heim-Netz **und** über die Cloud.
- Vierte von sieben Etappen der Spec `monitor-livestand-push`; damit sind
  die beiden letzten offenen Punkte aus dem Anzeige-Umbau von v0.9.196
  erledigt.

## v0.9.237

- **Ein gezählter Punkt schreibt nicht mehr auf die Festplatte.** Bisher
  sicherte der Turnier-PC bei **jedem** Punkt den kompletten Spielstand
  aller Felder — und wartete dabei, gemessene 20 Millisekunden, mitten in
  der Verarbeitung des Tablet-Signals. Jetzt merkt er sich nur, dass etwas
  zu sichern ist; geschrieben wird einmal pro Sekunde im Hintergrund.
- **An den kritischen Stellen wird weiterhin sofort gesichert**, bevor
  irgendetwas weitergeht: beim Eintragen eines Ergebnisses, beim Freigeben
  eines Feldes, beim Stoppen der Übertragung und beim Beenden der App.
- **Unverändertes wird gar nicht mehr geschrieben.** Läuft gerade kein
  Spiel, bleibt die Platte still.
- Bewusst in Kauf genommen: Stürzt der PC zwischen zwei Sekunden ab, fehlt
  der letzte Punkt in der Datei. Die Tablets sind die Wahrheit — sie
  schicken ihren Stand beim Wiederverbinden erneut, und der Stand ist
  sofort wieder da.
- Dritte von sieben Etappen der Spec `monitor-livestand-push`. Es war der
  teuerste Einzelposten der Messung aus v0.9.235.

## v0.9.236

- **Der Turnier-PC rechnet für die Anzeigen nur noch, wenn sich etwas
  geändert hat.** Bisher berechnete er bei jedem Abruf jeder Anzeige den
  Zustand **aller** Felder neu — bei zwanzig Anzeigen rund siebzig Mal je
  Sekunde für eine Information, die sich alle paar Sekunden um ein paar
  Punkte ändert. Jetzt rechnet er einmal und gibt das Ergebnis aus, bis ein
  Punkt fällt, BTP etwas Neues meldet oder eine Einstellung gespeichert
  wird. Spätestens nach einer Viertelsekunde rechnet er ohnehin neu.
- **Hat sich nichts geändert, kommt auch nichts über die Leitung.** Die
  Anzeige fragt „ist es noch dasselbe?" und bekommt eine leere Bestätigung
  statt rund 16 Kilobyte. Für die Turnierleitung ändert sich nichts: Die
  Anzeigen reagieren genauso schnell wie vorher.
- Zwei Dinge im Hintergrund, damit das nicht auffällt: Die Uhr „Zeit seit
  Aufruf" läuft jetzt aus einem gemerkten Zeitversatz weiter, statt bei
  jedem Abruf neu gestellt zu werden — sonst wäre sie stehengeblieben,
  sobald nichts mehr übertragen wird.
- Zweite von sieben Etappen der Spec `monitor-livestand-push`. Die
  Vorher-Messung aus v0.9.235 hatte 74 Berechnungen je Sekunde und
  1,13 MB/s gezeigt.

## v0.9.235

- **Der Turnier-PC misst jetzt, was seine Anzeigen kosten.** Für die
  Turnierleitung ändert sich **nichts** — kein Knopf, keine andere
  Darstellung, kein neues Verhalten. Im Hintergrund zählt bts-light mit,
  wie oft Monitore und Übersichten ihren Stand holen, wie groß die
  Antworten sind, wie lange die Berechnung dauert und wie oft der
  Spielstand auf die Platte geschrieben wird.
- Alle zehn Sekunden steht eine Zeile davon im Diagnose-Log — so kommen
  die Zahlen über den Log-Upload auch aus einem echten Turnier zurück, wo
  niemand mit einem Messgerät danebensteht. Läuft keine Anzeige, wird auch
  nichts geschrieben.
- Im Heim-Netz (nicht über die Cloud) gibt es die Werte zusätzlich unter
  `http://<turnier-pc>:8088/debug/perf`. Sie enthalten ausschließlich
  Zahlen — keine Namen, keine Spiele.
- Dazu ein Lastskript (`scripts/last-monitor.mjs`), das ein volles Turnier
  mit zwanzig Tablets und zwanzig Anzeigen nachstellt, und eine
  abschaltbare Render-Messung auf den Monitor-Seiten.
- Erste von sieben Etappen der Spec `monitor-livestand-push`: Bevor an der
  Anzeige-Strecke etwas umgebaut wird, soll belegt sein, was sie heute
  kostet. Die Entlastung selbst kommt in den folgenden Etappen.

## v0.9.234

- **Das Turnierlogo wird nur noch bei Änderung übertragen.** Bisher reiste
  es als Base64 — bis zu 2,7 MB — in **jedem** vollen Turnier-Stand mit,
  also mindestens jede Minute und bei vielen Feldern alle paar Sekunden.
  Jetzt geht es hinaus, wenn es sich geändert hat, das Turnier gewechselt
  hat oder der Turnier-PC neu gestartet wurde; ansonsten höchstens alle
  zehn Minuten einmal zur Sicherheit. Auf einem Turniertag spart das
  leicht mehrere Gigabyte.
- Ein **fehlgeschlagener** Push zählt dabei nicht als übertragen: Kommt
  der Stand nicht an, reist das Logo im nächsten Anlauf wieder mit.
- ⚠️ **Setzt badhub-PR #473 voraus** (Vertrag „weggelassen heißt
  unverändert"). Ohne diesen Stand auf badhub-Seite würde ein
  weggelassenes Logo dort als „kein Logo" gelten und der Liveticker das
  Bild ausblenden.

## v0.9.232

- **Die Zähltafelbedienung lässt sich jetzt nachrufen.** Kommt sie nicht ans
  Feld, blieb bisher nur, die **Spieler** noch einmal zu rufen — was die
  Aufruf-Zählung verfälscht. Der neue Knopf „Bedienung nachrufen" im
  ⋯-Menü der Feld-Kachel sagt stattdessen:
  **„Feld 3. Meier, bitte als Tabletbedienung melden."** Ab dem zweiten Mal
  mit „Zweiter Aufruf." bzw. „Dritter und letzter Aufruf." davor.
- **Die Aufruf-Zählung der Spieler bleibt davon unberührt.** Der Turnier-PC
  führt für die Bedienung einen eigenen Zähler; das Abzeichen an der Kachel
  steht still.
- Den Knopf gibt es nur, wenn dem Feld überhaupt eine Bedienung zugewiesen
  ist. Ein Spielwechsel auf dem Feld setzt den Zähler zurück.
- Damit ist der letzte offene Baustein aus ADR 0007 erledigt — und die Spec
  `tl-sicht-feinschliff` vollständig umgesetzt (Punkt 2 von 4).

## v0.9.231

- **Die Spielzeiten lassen sich jetzt nach vier Achsen auswerten.** Das
  Panel „Spielzeiten" zeigt dieselben gemessenen Dauern wahlweise nach
  **Konkurrenz** (wie bisher, z. B. „HE-A"), nach **Klasse**, nach
  **Disziplin** oder nach **Halle**. Umgestellt wird im Profil-Editor
  („Spielzeiten gruppieren nach"); die Wahl gilt für alle Geräte mit
  diesem Profil.
- Damit ist endlich die Frage beantwortbar, wegen der man bei zwei Hallen
  überhaupt auf die Uhr schaut: **Läuft eine Halle systematisch langsamer
  als die andere?**
- **An den Prognosen ändert sich nichts.** Die Auswertung ist reine
  Rückschau; „dran ca. hh:mm" rechnet unverändert weiter.
- Zwei Dinge zur Hallen-Auswertung: Bei Ein-Hallen-Turnieren gibt es sie
  nicht, und Spiele, die **vor** diesem Update gemessen wurden, kennen ihre
  Halle nicht mehr — sie stehen in einer Zeile „ohne Halle". Wer mitten im
  Turnier aktualisiert, beginnt die Hallen-Auswertung also praktisch neu.
  Die anderen drei Achsen sind davon nicht betroffen.
- Bei sehr großen Turnieren über die Cloud-Verbindung wird die Auswertung
  notfalls weggelassen, damit Felder und Spielliste vollständig ankommen.
- Dritte Umsetzungsstufe der Spec `tl-sicht-feinschliff` (Punkt 1 von 4),
  ADR 0036.
## v0.9.230

- **„Bitte anfangen" — neue Ansage für ein Feld, auf dem nichts passiert.**
  Steht ein Spiel auf dem Feld, ohne dass ein Punkt fällt, löst der neue
  Knopf im ⋯-Menü der Feld-Kachel die Ansage **„Feld 3. Bitte mit dem
  Spielen beginnen."** aus (englisch: „Court 3. Please start playing.").
  Bisher blieb der Turnierleitung nur hinzulaufen oder einen Aufruf zu
  wiederholen — was die Aufruf-Zählung verfälschte.
- **Die Ansage ist ausdrücklich kein Aufruf.** Sie zählt keine Stufe hoch,
  lässt das Aufruf-Abzeichen stehen und darf beliebig oft wiederholt
  werden. Die Zählung, an der die kampflose Wertung hängt, bleibt davon
  unberührt.
- **Ein Ansage-Rechner mit älterem Stand verstummt nicht mehr.** Kannte er
  eine Ansageart nicht, verwarf er bisher die **gesamte** Auftragsliste —
  die zweite Halle blieb eine Minute lang still, auch für ganz normale
  Aufrufe. Jetzt überspringt er nur den unbekannten Auftrag. Das trifft
  jeden Zwei-Rechner-Aufbau im Zeitfenster, in dem erst einer aktualisiert
  ist.
- Zweite Umsetzungsstufe der Spec `tl-sicht-feinschliff` (Punkt 3 von 4).
  ⚠️ **Relay-Deploy vor dem Client-Release** — die neue Aktion würde ein
  altes Relay sonst abweisen. Der Deploy läuft automatisch beim Merge nach
  `main`.
## v0.9.229

- **Die Spielliste schiebt die anderen Panels nicht mehr weg.** Lädt sie
  beim Herunterscrollen weitere Spiele nach, wuchs bisher auch ihre
  **Box** mit — die Nachbar-Panels wurden dabei bis auf ihre Mindesthöhe
  zusammengedrückt. Schlimmer noch: Danach ließ sich der Trennsteg
  zwischen den Panels **gar nicht mehr sinnvoll ziehen**; die Aufteilung
  blieb einfach stehen, egal wie weit man zog.
- Beides hatte dieselbe Ursache und ist behoben: Die Höhenverteilung
  richtet sich jetzt allein nach dem gezogenen Verhältnis, nicht mehr
  danach, wie viele Zeilen ein Panel gerade enthält.
- **Das Panel „Felder" gibt ungenutzte Höhe jetzt wirklich ab.** Bei
  wenigen Feldern blieb unter den Kacheln ein leerer Block stehen, statt
  den Platz an die Spielliste weiterzureichen — die Automatik dafür rechnete
  sich seit jeher selbst aus (sie maß den sichtbaren Ausschnitt statt der
  Kacheln und kam damit immer auf die Höhe, die das Panel ohnehin schon
  hatte).
- **Und der Trennsteg über den Feldern lässt sich wieder ziehen.** Die
  Bedarfs-Automatik nagelte das Panel fest: Man zog, nichts bewegte sich,
  und beim Loslassen sprang es. Jetzt tritt die Automatik zurück, sobald
  von Hand gezogen wird.
- Sichtbare Folge der Umstellung: Ein Panel mit wenig Inhalt behält seinen
  Anteil, auch wenn darunter Platz frei bleibt. Wer das anders möchte,
  zieht den Steg — das wirkt jetzt wieder zuverlässig.
## v0.9.228

- **Spielernamen sind jetzt überall anklickbar.** Auf der
  Turnierleitungs-Seite führte bisher nur die Spielliste auf die
  badhub-Spielerseite. Jetzt tun es auch die **Feld-Kacheln der laufenden
  Spiele** und die Liste der **beendeten Spiele** — also genau die
  Stellen, an denen man während des Turniers nachschlägt. Erkennbar wie
  gewohnt an der gepunkteten Unterstreichung; wer in BTP keine
  Lizenznummer hat, bleibt unverlinkt.
- Ein Klick auf einen Namen in der Feld-Kachel öffnet **nur** die
  Spielerseite und nimmt das Spiel nicht zusätzlich auf. Ein vom Namen
  aus begonnener Zug auf ein anderes Feld funktioniert weiter.
- **Große Turniere bleiben in der Cloud bedienbar.** Beim Prüfen der
  Zusatzdaten fiel auf, dass der Turnierstand für die Cloud-Verbindung bei
  vielen Feldern an seine Größengrenze stößt — dann hätte die
  Turnierleitungs-Seite gar nichts mehr angezeigt. Jetzt kürzt der
  Turnier-PC notfalls die **Ergebnisliste** (reine Rückschau, in BTP
  vollständig vorhanden); Felder und Spielliste bleiben in jedem Fall
  vollständig. Betrifft Turniere ab etwa 30 Feldern.
- Erste Umsetzungsstufe der Spec `tl-sicht-feinschliff` (Punkt 4 von 4).
  ⚠️ Cloud-Geräte sehen die Links erst nach dem **Relay-Deploy** — der
  läuft automatisch beim Merge nach `main`.

## v0.9.226

- **Ein entferntes Turnierlogo verschwindet auch im Liveticker.** Die
  Logo-Felder reisen jetzt auch dann mit, wenn kein Logo gesetzt ist —
  vorher blieben sie einfach weg. badhub bekommt für diese Felder gerade
  den Vertrag „weggelassen heißt unverändert, leer heißt löschen"
  (badhub-PR #473); ohne das ausdrücklich leere Feld ließe sich ein
  einmal gesetztes Logo danach nicht mehr entfernen. Für den heutigen
  Liveticker ändert sich nichts: Ein leeres Feld wirkt dort genauso wie
  ein fehlendes.
- Damit ist die Voraussetzung geschaffen, das Logo künftig **nur noch bei
  Änderung** mitzuschicken. Heute reist es als Base64 in jedem vollen
  Turnier-Stand mit — mindestens minütlich, bei vielen Feldern alle paar
  Sekunden. Das kommt, sobald badhub den Vertrag ausgerollt hat.

## v0.9.225

- **Werbebilder und Turnierlogo werden nicht mehr bei jedem Blick neu
  geladen.** Beide Bild-Routen (im Hallennetz wie über die Cloud) geben
  jetzt eine Kennung mit und bestätigen ein unverändertes Bild mit rund
  200 Byte, statt es erneut zu übertragen. Vorher waren sie ausdrücklich
  vom Zwischenspeichern ausgenommen: Weil die Werbeanzeigen ihr Motiv
  alle paar Sekunden wechseln, holte jedes Gerät dabei jedes Mal die
  vollen Bilddaten — bei einem 1-MB-Motiv rund 360 MB je Stunde und
  Anzeige, im Cloud-Betrieb über die Internetleitung.
- **Ausgetauschte Bilder erscheinen weiterhin zeitnah:** im Hallennetz
  binnen fünf Minuten, bei Werbebildern über die Cloud binnen einer
  Minute. Die kürzere Frist hat einen Grund — über die Cloud werden
  Werbebilder nach ihrer Position adressiert, und beim Löschen eines
  Bildes rücken alle folgenden auf. Eine Anzeige zeigte sonst länger
  nicht bloß ein altes, sondern ein falsches Motiv.
- Die „Leisten-Sponsor"-Markierungen werden gemerkt statt bei jedem
  Abruf von der Platte gelesen.

## v0.9.224

- **Cloud-Tablets bekommen beim Wiederverbinden wieder den vollen
  Stand.** In v0.9.223 ging an den Relay versehentlich die schlanke
  Anzeige-Fassung — der Relay reicht diesen Stand aber nicht nur an
  Monitore weiter, sondern auch als Wiederherstellung an ein
  **Cloud-Tablet**, das sich neu verbindet oder ein Feld übernimmt. Ein
  Ersatz-Tablet hätte mitten im Spiel ohne Rückgängig-Gedächtnis
  dagestanden. (Betraf keine ausgelieferte Version.) Die Ersparnis für
  Anzeigen bleibt im Hallennetz unverändert erhalten; ein Test hält den
  Unterschied jetzt fest.
- **Weitere heiße Routen kopieren die Konfiguration nicht mehr:** die
  Feld-Übersicht (`/health`, 250-ms-Takt je Anzeige), die
  Zugangsprüfung jeder Turnierleitungs-Anfrage, Werbe-Status,
  Turnierlogo und Hallenfarben.
- **Nachschub nach BTP:** Der Mindestabstand zwischen zwei Durchläufen
  wird jetzt am **Ende** gemessen. Vorher konnte ein langer Durchlauf
  den Abstand selbst aufbrauchen und der nächste Zyklus sofort wieder
  hineinlaufen — genau das Aushungern, das die Grenze verhindern soll.
- Eine leere Werbebild-Liste wird nicht mehr gemerkt: Sie kann auch aus
  einem kurzzeitig fehlgeschlagenen Verzeichnis-Lesen stammen, und
  gemerkt hieße „dieses Turnier hat keine Werbung" bis zum Neustart.

## v0.9.223

- **Ein lahmes badhub kann keine Tablets mehr abwerfen.** Der
  Live-Score-Push lief bisher **innerhalb** der Tablet-Verbindung, mit
  15 Sekunden Zeitlimit — der Server erwartet aber spätestens nach 10
  Sekunden ein Lebenszeichen desselben Sockets und schloss ihn sonst
  **samt Freigabe des Felds**. Bei einem hängenden badhub hätte das alle
  Felder gleichzeitig getroffen. Der Push läuft jetzt hinter der
  Verbindung: je Feld immer nur einer unterwegs (keine überholenden,
  veralteten Stände), währenddessen sammelt sich nur der neueste Stand
  an — ein Punkteregen wird dadurch zusätzlich zusammengefasst statt in
  eine Anfragen-Lawine übersetzt.
- **Der Nachschub nach BTP hält den Zyklus nicht mehr auf.** Die
  Wiederholungs-Warteschlange arbeitete alle Einträge nacheinander im
  5-Sekunden-Zyklus ab; bei zwanzig gestauten Ergebnissen und trägem BTP
  standen Liveticker, automatische Feldvergabe und
  Turnierleitungs-Anzeige minutenlang. Jetzt werden nach 20 Sekunden
  keine weiteren Writes mehr begonnen (ein laufender läuft aus), und
  jeder Durchlauf beginnt eine Position weiter — so blockiert ein zäher
  Eintrag die übrigen nicht. Der Rest folgt beim nächsten Versuch,
  verloren geht nichts.
- Der verzögerte Live-Score wird **vor dem Senden noch einmal geprüft**:
  Ist das Spiel inzwischen beendet oder das Feld neu belegt, wird er
  verworfen — sonst hätte ein spät eintreffender Stand ein bereits
  korrigiertes Endergebnis im Liveticker überschreiben können.
- **Court-Monitore kosten den Turnier-PC deutlich weniger.** Jeder Abruf
  (bei zwanzig Anzeigen rund achtzig pro Sekunde) kopierte bisher
  **zweimal** die komplette Konfiguration — darin das Turnierlogo als
  Base64-Text, bis zu 2,7 MB — und las das Werbebild-Verzeichnis neu ein.
  Jetzt wird die Konfiguration geteilt statt kopiert, einmal statt
  zweimal gelesen, und die Bilderliste kommt aus einem Zwischenstand,
  der nur bei Änderung des Ordners neu entsteht.
- **Anzeigen bekommen den Spielstand ohne Wiedergabe-Ballast.** Der vom
  Tablet gespiegelte Stand trägt dessen Verlaufsspeicher (bis zu 50
  Zwischenstände, jeder mit einer Vollkopie des Ballwechsel-Protokolls) —
  spät im Match zweistellige Kilobyte, die bei **jedem** Monitor-Abruf
  durchs Hallen-WLAN gingen. Court-Monitore, Feld-Übersicht, Kombi,
  Cloud-Spiegel und die Turnierleitungs-Seite bekommen jetzt eine
  schlanke Fassung ohne `history`/`rallyLog`; das Tablet selbst erhält
  beim Wiederverbinden weiterhin alles (sein Rückgängig-Gedächtnis).

## v0.9.222

- **Turnier-PC liest die Konfiguration nicht mehr bei jeder Anfrage von
  der Platte.** `config.json` wurde auf den heißesten Pfaden (jede
  TL-Anfrage prüft damit den Zugang, jeder Monitor-Abruf seine
  Einstellungen) jedes Mal gelesen **und neu geparst**. Jetzt entscheidet
  ein Blick auf Änderungszeit und Größe der Datei: unverändert = gemerkte
  Fassung. Semantik unverändert — jede geschriebene Änderung greift
  weiterhin sofort (ein Widerruf also auch), ein unlesbarer
  Zwischenstand meldet weiterhin einen Fehler statt „keine Geräte".
- **Beendet-Liste wird abgeglichen statt neu gebaut.** Bisher baute
  jedes Spielende die ganze Liste neu und verdrahtete sie neu; jetzt
  fügt ein neues Ergebnis genau eine Zeile ein (Abgleich je Spiel, wie
  bei Feldern und Spielliste). Ein Nachlade-Fenster braucht sie nicht —
  der Turnier-PC liefert ohnehin höchstens 30 beendete Spiele.
- **Zeilen der Beendet-Liste außerhalb des Sichtbereichs kosten kein
  Layout mehr** (`content-visibility`). Bewusst nur dort: Die Spielzeile
  enthält ihr fest positioniertes ⋮-Menü, das dadurch an der Zeilenkante
  abgeschnitten würde, und bei den Feldkacheln misst die
  Kachel-Anpassung die echte Größe.

## v0.9.221

- **TL-Web wird geweckt, statt zu fragen** (Spec `tl-web-push`, ADR
  0034). Neuer Anstoß-Kanal `/tl-ws` in LAN-Server **und** Relay: Er
  trägt ausschließlich die Revisionsnummer (`{"rev":n}`) — die Daten
  holt die Seite weiterhin über `GET /tl/api/state`, mit unveränderter
  Auth, ETag-Logik, Kürzungsleiter und Profil-Header. Wirkung: Eine
  Änderung ist in unter einer Sekunde sichtbar (statt bis zu zwei), und
  ein Tablet fragt im ruhigen Betrieb nur noch alle 30 Sekunden nach
  statt zweimal pro Sekunde. Der Zugang reist im **ersten Frame**
  (WebSockets tragen keine Kopfzeilen, und in Adressen gehört er nicht).
- **Turnier-PC rechnet den TL-Zustand zentral.** Ein Sekundentakt baut
  ihn einmal, legt die fertige Antwort in einen Cache und nudgt bei
  neuer Revision; die LAN-Anfragen aller Geräte werden damit zu
  Cache-Reads. Bisher rechnete der PC je Gerät **und** Anfrage einen
  vollen Snapshot-Clone plus zwei JSON-Serialisierungen — bei acht
  Geräten rund acht Rechnungen pro Sekunde, jetzt eine.
- **Kein Bruch:** Ohne erreichbaren Kanal (älterer Turnier-PC, älterer
  Relay, Netz ohne WebSocket) verhält sich die Seite exakt wie zuvor
  (2-Sekunden-Poll); nginx bleibt unangetastet.

## v0.9.220

- **TL-Web: Schriftgröße pro Gerät.** Im Profil-Overlay gibt es unten
  einen geräte-lokalen Abschnitt „Schriftgröße — nur dieses Gerät"
  (85/100/115/130 %, gespeichert in `localStorage`, bewusst NICHT im
  geteilten Profil: jedes Tablet stellt seine Größe selbst ein). Der
  Zoom wirkt auf die Root-Schriftgröße; dafür sind jetzt auch die
  px-Trefflächen (Knopf-Mindesthöhen, Kebab-Flächen, Stege,
  Logo-/Flaggen-Größen) auf rem umgestellt — alles skaliert mit, und
  die Kompaktstufen der Feldkacheln passen sich über `fitCourts()` von
  selbst an (Feldtest 17.08.2026, Punkt „Schriftgrößen optimieren").

## v0.9.219

- **TL-Web: Render-Sparsamkeit** (Feldtest 17.08.2026, „Performance im
  Blick"). Bisher baute jede Zustandsänderung — auch ein einzelner
  Punktgewinn — die komplette Seite per `innerHTML` neu, samt aller
  Event-Listener. Jetzt zweistufig: (1) **Panel-Kurzschluss** — jedes
  Panel überspringt Neuaufbau und Verdrahtung, wenn sein HTML unverändert
  ist; ein Punktgewinn zeichnet nur noch das Felder-Panel. (2)
  **Keyed-Abgleich** für die zwei heißesten Listen: Feldkacheln und
  Spielzeilen werden je `court_id`/`match_id` abgeglichen — nur die
  geänderte Kachel/Zeile wird ersetzt und neu verdrahtet, der Rest bleibt
  samt offenem ⋯-Menü, Fokus und Scroll-Position stehen. Sekündlich
  tickende Zeittexte stehen nicht mehr im erzeugten HTML (sie hebelten
  den Abgleich aus) — `tickClocks()` füllt sie direkt nach jedem Render.
  Diagnose: `localStorage.tlRenderMessen = "1"` protokolliert die
  Render-Dauer in der Browser-Konsole. Nebenbei behoben: Die
  Spielzeilen-Griffe bekamen bei jedem Neuzeichnen doppelte
  Drag-Listener; neue Panels materialisieren wie gehabt, aber Listen
  ohne Änderung verlieren ihre Listener nicht mehr.

## v0.9.218

- **TL-Web: neues Panel „Anfangszeiten".** Der heutige Check-In-Zeitplan
  als Kachel (Feldtest 17.08.2026, Vorbild badhubs `…/zeitplan`-Seite):
  je Klasse Anfangszeit, Anmeldeschluss und der Check-In-Stand
  („12/16", grün wenn vollzählig) — nach Anfangszeit sortiert,
  durchgelaufene Schlüsse bleiben ausgegraut sichtbar. Bewusst nur
  Zähler, nie Spielernamen (die hat die Desktop-Check-In-Seite). Der
  Turnier-PC fragt badhub dafür höchstens minütlich (`/tl/stand`) über
  einen eigenen, vom Liveticker entkoppelten Tick; das Panel erscheint
  nur, wenn Check-In **und** TL-Web eingerichtet sind und badhub
  antwortet. Kurze Aussetzer leeren das Panel nicht; nach fünf Minuten
  ohne Abruf erscheint eine ⚠-Veraltet-Zeile. Die Zähler rechnen
  Abgemeldete heraus (wie die Desktop-Seite); ohne eigenen
  Anmeldeschluss gilt die Anfangszeit (wie die Ansage); Ablehnungen
  pausieren 30 Minuten statt minütlich anzuklopfen; neue Panels landen
  in Bestandsprofilen in der letzten Spalte statt in der Felder-Spalte;
  die Relay-Kürzungsleiter opfert das Panel notfalls, bevor der
  Cloud-Zustand zu groß würde.

## v0.9.217

- **TL-Web: Punktverlauf-Knopf ins ⋯-Menü der Feldkachel.** Der 📈-Knopf
  saß als letzte eigene Fläche in der Fußzeile der Kachel — jetzt steht
  er als „📈 Punktverlauf" im Menü, wie alle anderen Kachel-Aktionen
  (Feldtest 17.08.2026: weiter aufräumen). Verhalten unverändert: nur
  sichtbar, wenn ein Verlauf existiert; geladen wird erst beim Klick.
  Die Beendet-Liste behält ihren direkten 📈-Knopf.

## v0.9.216

- **TL-Web: Profil-Option „Aufrufe unbegrenzt".** Neues Häkchen im
  Anzeige-Abschnitt des Profil-Editors (Feldtest 17.08.2026): Der
  Aufruf-Knopf am Feld bleibt damit immer verfügbar — auch bei laufendem
  Spiel und über den dritten Aufruf hinaus („Erneut aufrufen"). Der
  Turnier-PC zählt die Stufe dann ehrlich weiter (4, 5, …); ab dem
  vierten Aufruf — und bei laufenden Spielen grundsätzlich — spricht das
  Ansage-Gerät die schlichte Feld-Ansage ohne Stufenwort statt noch
  einmal „Dritter und letzter Aufruf". Führt **kein** Profil die Option,
  hält der Turnier-PC den alten 3er-Deckel selbst — alles bleibt beim
  Alten; alte Browser-Profile ohne das Feld lesen sich als „aus"
  (`unlimitedCourtCalls`, `#[serde(default)]`). Der Aufruf-Knopf der
  Desktop-Felderübersicht folgt derselben Regel, und der Uhr-Chip
  („Letzter Aufruf") erlischt, sobald die Stufe gesprochen ist.

## v0.9.215

- **TL-Web: ⋮-Menü der Spielzeilen wird nicht mehr abgeschnitten.** Das
  Menü einer Zeile am unteren Panel-Rand ragte nicht über die Panel-Kante
  hinaus (die `overflow`-Klemmen der Panels schneiden auch hoch gestapelte
  Kinder — ein höherer z-index hätte nichts geändert). Es hängt jetzt wie
  das Kachel-Menü am Ansichtsfenster: `position: fixed` plus die geteilte
  Platzierungsfunktion (`platziereKebabMenue`), die unter dem Auslöser
  öffnet, wenn Platz ist, sonst darüber (Feldtest 17.08.2026). Offene
  Menüs folgen ihrem Auslöser beim Rollen und bei Größenwechseln nach
  (`folgeOffenenKebabs`); rollt er aus dem Sichtfenster, schließt das
  Menü. z-index jetzt über der Action-Bar, damit ein nach oben
  aufgeklapptes Menü nicht unter ihr verschwindet.

## v0.9.214

- **TL-Web-Spielliste: Symbolik statt Hinweistexte.** Die Texte „nicht
  bereit", „X spielt gerade", „pausiert noch bis …" und „ohne Halle" sind
  weg — sie machten die Liste unübersichtlich. Stattdessen: Wer gerade auf
  einem Feld steht, trägt einen **roten** Namens-Hintergrund
  (`title="spielt gerade"`); wer noch in der Mindestpause ist, einen
  **orangen**, daneben zählt eine **Eieruhr** die verbleibende Wartezeit
  sekündlich herunter. Ein Spiel ohne Hallenzuordnung erkennt man am
  fehlenden Hallen-Kürzel.
- **Jeder Name der Spielliste verlinkt auf die badhub-Spielerseite**
  (`badhub.de/spieler/<Nr>/live`, neuer Tab). Dafür reist die BTP-
  Lizenznummer (`MemberID`) jetzt in den Wartelisten-Einträgen des
  TL-Zustands mit — bewusste Datenschutz-Freigabe wie zuvor Nation und
  Verein: Die Nummer ist der öffentliche URL-Schlüssel genau dieser
  badhub-Seite und steht hier hinter dem Gerätezugang. Laufende und
  beendete Spiele bleiben ohne Lizenznummer (Wächter-Test angepasst).
  Die Namens-Färbung ordnet über `blocked.player_keys`
  (Lizenznummer statt Namensvergleich) — zwei gleichnamige Spieler einer
  Paarung färben nicht mehr gemeinsam.

## 0.9.213

- **Disziplin und Klassenkürzel jetzt auch im `tset`**: Der Liveticker liest
  `n` (= `draw_name + round_name`) und zeigte bei Gruppenturnieren deshalb
  nur „Gruppe 1 G1" — die Disziplin kam dort nie an. Sie ging bisher nur im
  `sched`-Kanal raus, der badhubs Spielerseite speist. Beide Felder sind
  optional serialisiert: ein Empfänger, der sie nicht kennt, sieht keinen
  Unterschied.

## v0.9.212

- **Startzeit-Prognose rechnet mit dem Live-Spielstand** (Spec
  [features/spielzeiten-prognose.md](features/spielzeiten-prognose.md),
  Etappe D): Die Restzeit belegter Felder kommt jetzt aus Satzstand,
  Zählsystem und dem gemessenen Eigentempo des laufenden Spiels — ein
  Spiel bei 14:6 im dritten Satz gibt sein Feld in der Simulation gleich
  frei, ein 0:0-Spiel hält es die volle erwartete Dauer. Ein möglicher
  Entscheidungssatz zählt mit seiner Wahrscheinlichkeit (aus Satzstand
  und Punktstärke: 15:5 + 10:6 vorn ⇒ dritter Satz fast ausgeschlossen,
  15:5 + 7:11 hinten ⇒ sehr wahrscheinlich, 13:13 unter Gleichstarken
  ⇒ etwa halber Satz). Alle Prognosen der Warteliste („dran ca. hh:mm")
  werden dadurch deutlich genauer. Felder ohne Live-Zählung behalten das
  bisherige Modell.
- **Neu in TL-Web:** Profil-Schalter „Restzeit laufender Spiele zeigen"
  (Standard: aus) — die Schätzung („~12 min Rest") in der Fußzeile jeder
  belegten Feldkachel. Cloud: Relay-Deploy läuft beim Merge automatisch;
  alte Hosts senden das Feld nicht, alte Seiten ignorieren es.

## v0.9.211

- **Disziplin, Klassenkürzel und Hallenfarbe im `sched`-Payload**: badhubs
  Spielerseite zeigte bisher nur „Gruppe 1 G1" — das ist `draw_name +
  round_name`, und `draw_name` ist bei Gruppenturnieren die
  Auslosungsgruppe, nicht die Klasse. Die Disziplin („HE") und das
  Klassenkürzel („A") lagen hier längst vor, wurden aber nie gesendet;
  badhub konnte sie deshalb nicht anzeigen, egal was es tat. Dazu die
  Farbmarke der Halle aus derselben Quelle wie im `tset`, damit Liveticker
  und Spielerseite dieselbe Marke zeigen.

## v0.9.210

- **Hallen-Farben** (Spec
  [features/hallen-farben.md](features/hallen-farben.md), ADR
  [0031](adr/0031-hallen-farben-eigener-config-store.md)/[0032](adr/0032-hallen-farben-deterministische-auto-palette.md)/[0033](adr/0033-hallen-farben-hex-auf-dem-draht.md)):
  Bei Mehr-Hallen-Turnieren trägt jede Halle eine Farbe als kleine Marke
  neben jeder Hallen-Nennung — Felderübersicht und Vorbereitungs-Panel der
  Desktop-App, TL-Web (Hallen-Filter, Feld-Gruppen, Wartelisten- und
  Beendet-Zeilen inkl. „·A", Spielort-Wähler), Monitor-/Übersichts-/
  Vorbereitungs-Seiten (LAN und Cloud) und der badhub-Push
  (`hall_color` in `tset`-Courts und -Aufrufen; die badhub-Anzeige folgt
  als eigener badhub-PR). Farben kommen automatisch aus einer kuratierten
  16-Ton-Palette (deterministisch; Grün/Violett der Feldzustände bleiben
  ausgespart, ein kräftiges Rot ist auf Nutzerwunsch dabei — die Marke ist
  nie der Zustands-Streifen) und lassen
  sich je Halle im Hallen-Editor der Felderübersicht übersteuern
  („Automatisch" setzt zurück). Kürzel/Name bleiben überall stehen —
  die Farbe ist nie einziger Informationsträger. Ein-Hallen-Turniere
  bleiben unverändert. Cloud: Relay-Deploy vor App-Release (optionale
  Felder, alte Gegenstellen degradieren farblos).
- TL-Web-Beendet-Zeilen nennen jetzt ihre Halle (Kürzel + Marke); die
  Vorbereitungs-Seite kann die Kopfzeile je `?halle=`-Filter einfärben.

## v0.9.209

- **Vollständiger Spielplan an badhub** (`sched`, Spec
  [features/spielplan-an-badhub.md](features/spielplan-an-badhub.md)):
  Neben dem `tset` geht jetzt höchstens minütlich ein zweiter Payload mit
  **allen** Spielen des Turniers an badhub — je Spiel angesetzte Zeit
  (BTP `PlannedTime` als Unix-ms), prognostizierte Startzeit aus der
  Spielzeiten-Messung, Warteschlangen-Position innerhalb der Halle sowie
  Halle und Feld. Damit zeigt badhubs Spielerseite
  `/spieler/{lizenz}/live` einem Teilnehmer seinen ganzen Turniertag statt
  nur des nächsten Spiels. Grund: der `tset` kappt bei 15 kommenden Spielen
  des gesamten Turniers — wessen Spiel weiter hinten liegt, tauchte dort
  nie auf.
- Der Liveticker bleibt unverändert: `sched` läuft getrennt und mit eigenem
  Fehlerpfad. Kennt badhub den Nachrichtentyp noch nicht (400/404), pausiert
  der Versand, statt jeden Zyklus anzuklopfen.

## v0.9.208

- **Automatische Hallen-Vorverteilung** (Spec
  [features/hallen-vorverteilung.md](features/hallen-vorverteilung.md),
  ADR [0029](adr/0029-hallen-vorverteilung-eigener-store.md)/[0030](adr/0030-halle-bindet-die-feldvergabe.md)):
  Bei Mehr-Hallen-Turnieren verteilt die Automatik die vordersten x Spiele
  der Warteliste auf die Hallen — im Verhältnis der entsperrten Felder,
  gemischt (2:1 → A, A, B, …) und fortlaufend nachgefüllt. Spieler sehen
  ihre Halle früh (Hallen-Kürzel „·A" in TL-Web, Hallen-Monitore, badhub
  `display=next&halle=…`). Bedienung im Kopf des Spiele-Panels (Schalter,
  x, „Auto-Hallen räumen"); Hand-Eingriff und Vorbereitungs-Aufruf
  übersteuern die Automatik; Tages-Halle und Vorverteilung schließen sich
  aus. Neuer turniergebundener Store `auto-halls.json`.
- **⚠ Verhaltensänderung (ADR 0030):** Eine gesetzte Halle (Regel, Hand
  oder Auto) **bindet** jetzt die automatische Feldvergabe — bisher waren
  Hand-Hallen reine Anzeige. Auto-vorverteilte Spiele werden ohne
  Vorbereitungs-Aufruf vergeben. Cloud: Relay-Deploy nötig (neue
  TL-Aktionen + Seite).

## v0.9.207

- **Satzpausen enden erst mit „Weiterspielen"** (Spec
  `spielzeiten-prognose` E9, ADR
  [0028](adr/0028-pause-haelt-bis-weiterspielen.md)): Das Tablet beendet
  die BWF-Pausen (60 s/120 s) nicht mehr automatisch bei 0 — nach Ablauf
  zählt das Overlay rot hoch („überzogen +0:37"), bis der Schiedsrichter
  weiterspielt; auch Reload/Übernahme behalten die Pause. Diagnose-Log
  meldet `break_overrun`.
- **Pausen in der TL-Sicht**: Die Feldkachel zeigt den Pausen-Countdown,
  nach Ablauf rot „überzogen +m:ss"; Behandlungspausen erscheinen erstmals
  („Behandlung seit …" — sie fielen bisher beim Parse heraus). Cloud-Seiten
  brauchen den Relay-Deploy (tablet.html + tl.html einkompiliert).

## v0.9.206

- **Startzeit-Prognose in TL-Web** (Spec
  [features/spielzeiten-prognose.md](features/spielzeiten-prognose.md),
  Bedienung [spielzeiten-prognose.md](spielzeiten-prognose.md)): Jedes
  wartende Spiel zeigt den voraussichtlichen Aufruf („🕐 14:32", „~" =
  noch ohne Messwerte, „gleich" = als Nächstes dran) — simuliert aus den
  Median-Spielzeiten je Klasse × Disziplin, Feldern, Reihenfolge,
  Hallen-Regeln, Spieler-Mindestpausen und 2 min Übergangspuffer. Neues
  Panel **„Spielzeiten"** mit Brutto/Netto/Anlaufzeit-Medianen je Gruppe;
  beendete Spiele tragen ihre Ist-Zeiten. Neuer SetupWizard-Abschnitt
  „Startzeit-Prognose" (an/aus, Startwert 25 min). Die Prognose bewegt die
  TL-Revision nicht (zeitabgeleitet); Cloud-Seiten brauchen den
  Relay-Deploy.
- **Spielzeiten-Messung, Etappe A** (Spec
  [features/spielzeiten-prognose.md](features/spielzeiten-prognose.md),
  ADR [0027](adr/0027-spielzeit-stempel-hostseitig.md)): Der Host misst je
  Match Bruttostart (erste Feldzuweisung), Nettostart (erster Punkt) und
  Spielende — persistiert turniergebunden in `match-times.json`
  (ADR-0022-Muster), immun gegen Feldwechsel und App-Neustart, Reset nur
  bei bestätigter Feldabnahme durch BTP (3 Polls).
- **BTP-`Duration` neustartfest und auf allen Pfaden.** Die Spieldauer
  kommt jetzt aus dem Zeiten-Store: Ein Tablet-Ergebnis nach App-Neustart
  mitten im Spiel sendet nicht mehr 0; das manuelle Backend-Ergebnis, die
  Disqualifikation und die TL-Web-Wertung senden erstmals eine echte
  Dauer. Walkover bleibt bewusst `Duration: 0` (kampflos wurde nicht
  gespielt). Details: [btp_protocol.md](btp_protocol.md).

## v0.9.204

- **Spielliste vereinfacht: hallenübergreifende Reihenfolge, eine Liste**
  (ADR [0026](adr/0026-spielliste-eine-globale-reihenfolge-eine-liste.md),
  löst [ADR 0023](adr/0023-manuelle-spielreihenfolge-praefix-je-halle.md)
  in der Hallen-Frage ab). Die manuelle Spielreihenfolge galt bisher **je
  Halle getrennt** — die Warteliste zerschnitt zusätzlich in
  Hallen-Gruppen und in vier Unterabschnitte („In Vorbereitung gerufen",
  „Spielbereit", „Noch nicht bereit", „Ohne Hallenzuordnung"). Beides war
  im Betrieb unpraktisch: Die Turnierleitung denkt die Spiele als eine
  Abfolge, nicht als Blöcke. Jetzt gibt es **eine globale Reihenfolge**
  und **ein Panel „Spiele"** (alle angesetzten Spiele, gerufene oben
  angepinnt, Rest nach manueller bzw. BTP-Reihenfolge); der bisherige
  Status steht als Abzeichen an der Zeile, die Halle als Kürzel. Alle
  Spiele werden gezeigt, mit Nachladen beim Scrollen. Die Feldkacheln
  bleiben nach Halle gruppiert — das bildet weiterhin die physische
  Realität ab.
- **Panels zuklappbar.** Zusätzlich zum Aus-/Einblenden lässt sich jedes
  Panel auf seine Kopfzeile reduzieren; „Schiedsrichter" und „Spiele"
  zeigen dabei den jeweils nächsten Eintrag im Kopf.
- **Mehrspalten-Layout.** 1 bis 3 Spalten je Profil, jedes Panel bekommt
  seine Spalte zugeordnet, Spaltenbreiten sind ziehbar. „Felder" ist damit
  ein Panel wie jedes andere; die bisherige Einstellung „Spielliste
  rechts/darunter" geht als Zwei-Spalten-Preset darin auf. Unter dem
  Tablet-Breakpoint werden Spalten immer gestapelt, unabhängig vom Profil.
- **Feldkachel und Spielzeile entschlackt.** Neues ⋯-Menü an der
  Feldkachel (einteilen, ansagen, Aufruf wiederholen, 2. Aufruf Partei
  A/B, Ergebnis eintragen); das ⋮-Menü der Spielzeile bekam „Nach oben
  schieben" und „Ergebnis eintragen" dazu.
- **Zweiter Aufruf am Feld — jetzt auch je Partei.** Bisher gab es am
  Feld nur einen ungeteilten Nachruf; jetzt lässt sich gezielt „2. Aufruf
  für Partei A" oder „für Partei B" auslösen (Roadmap-Wunsch vom
  17.07.2026 damit erledigt). Die Aufruf-Stufe zählt weiterhin einmal je
  Feld — ruft man nacheinander beide Parteien, zählt das als eine Runde.

## v0.9.203

- **Turnierleitungs-Oberfläche: Panels und Profile** (Spec
  [tl-web-panelsystem](features/tl-web-panelsystem.md), ADR
  [0024](adr/0024-tl-panel-profile-verwaltung-im-web.md) ·
  [0025](adr/0025-tl-panel-profile-transport-persistenz.md)). Die Seite war
  durch die vielen Einzelfeatures der letzten Wochen unübersichtlich
  geworden: neun fest verdrahtete Abschnitte, die sich nur zuklappen, aber
  nie wirklich abschalten ließen, fünf gewachsene Abzeichen-Farbfamilien
  und Wartelisten-Zeilen mit bis zu zehn Bedienelementen. Jetzt ist jeder
  Abschnitt ein **Panel** mit einheitlicher Kopfzeile — einzeln dauerhaft
  aus-/einblendbar, per eigenem Griff umsortierbar und über Trennstege in
  der Höhe frei verteilbar. Was davon wie aussieht, steckt in **benannten
  Profilen** („Tablet", „Wandmonitor"), die serverseitig liegen, an der
  Geräte-Identität hängen (also ein Neuladen und den Wechsel zwischen
  Hallennetz und Cloud überstehen) und turnierübergreifend erhalten
  bleiben. Sie ersetzen das alte, auf `localStorage` verstreute
  „Anzeige"-Klappmenü — ein Konfigurationsort statt drei. Dazu ein
  vereinheitlichtes **Abzeichen-System mit drei Dringlichkeitsstufen**
  (Info/Warnung/Alarm; „Matchball" bleibt als reine Info optisch klar vom
  Alarm-Rot „überfällig" getrennt) und **entschlackte Wartelisten-Zeilen**
  — Nachruf, Auto-Vergabe-Umschalter und Hallen-Wähler liegen jetzt hinter
  einem ⋮-Menü. Die Profil-Verwaltung läuft bewusst direkt in der
  Weboberfläche (zweite benannte Ausnahme von „kein Setup aus dem Web",
  begründet in ADR 0024) — reine Darstellungs-Präferenzen ohne
  Sicherheitsbezug. Bestehende Installationen aktualisieren ohne
  Migration: Ohne angelegtes Profil läuft die Seite auf einem eingebauten
  Standard mit den bisherigen Voreinstellungen.
- **Datenverlust-Pfad in der Konfiguration geschlossen** (im Zuge des
  Panelsystems gefunden). Bis hierher schrieb ausschließlich der
  Setup-Assistent die `config.json`; mit den Profilen kam ein zweiter
  Schreibweg aus der Weboberfläche dazu. Beide arbeiten jetzt auf
  **einem** gemeinsamen Konfigurationsstand — sonst hätte ein späteres
  Speichern im Setup-Assistenten die zwischenzeitlich in der
  Weboberfläche angelegten Profile kommentarlos überschrieben.

## v0.9.202

- **Schiedsrichter-Rückschreib-Race nach frischer Feldzuweisung behoben**
  (Live-Befund 14.08.2026, Zwei-Hallen-Turnier). Ein eigenständiges
  Schiedsrichter-`SENDUPDATE` ohne `CourtID`-Feld ließ BTP, wenn es kurz
  nach einer Feldzuweisung auf dasselbe Match traf, die eben erst
  angekommene Feldzuweisung wieder verlieren — zwei `SENDUPDATE`s zum
  selben Match in enger Folge brachten BTPs eigene Persistenz
  durcheinander. Ein erster Fix (feste 10-Sekunden-Karenzzeit) reichte
  nicht — der reale Abstand zwischen Feldzuweisung und Schiedsrichter-Write
  lag am Turnier teils bei 11–18 Sekunden. Der eigentliche Fix: Der
  Schiedsrichter-Abgleich schreibt jetzt bei **jedem** Write die aktuell
  bekannte `CourtID` mit — dann ist die Reihenfolge zweier Requests zum
  selben Match folgenlos, unabhängig vom zeitlichen Abstand. Dabei
  zusätzlich behoben: Werden mehrere Felder im selben Zyklus fertig,
  rücken ihre Schiedsrichter jetzt deterministisch nach Feldnummer
  sortiert ans Ende der Rotation statt in zufälliger Reihenfolge.
- **Schiedsrichter-Besetzung ging bei jedem Spielabschluss verloren,
  behoben** (Live-Befund 14.08.2026, Fortsetzung). Das Ergebnis-`SENDUPDATE`
  trug `Official1ID`/`Official2ID` gar nicht — BTP hat die Besetzung eines
  Matches dadurch bei jedem Ergebnis-Eintrag gelöscht, egal wie alt die
  Zuweisung war. Das erklärte drei Symptome auf einmal: Rotation rückte
  niemanden ans Ende, der Einsatz-Zähler zählte nicht hoch, beendete Spiele
  zeigten keine Schiedsrichter. Jeder Ergebnis-Schreibweg (Tablet, Desktop,
  TL-Web, Disqualifikation, Walkover, Nachschub-Queue) reassertiert jetzt
  die aktuell bekannte Besetzung im selben Request.
- **Spiele von der automatischen Feldvergabe ausnehmen** (Spec
  [feldvergabe-ausnahme](features/feldvergabe-ausnahme.md)). Die
  Turnierleitung kann ein einzelnes Spiel per Knopfdruck — in TL-Web und
  am Turnier-PC — temporär von der automatischen Feldvergabe ausnehmen,
  bis es manuell reaktiviert wird oder das Match endet. Manuelles
  Zuweisen bleibt für ein ausgenommenes Spiel jederzeit möglich; ein
  Badge markiert die Zeile in beiden Oberflächen. Der Zustand ist
  turniergebunden persistiert (eigene Datei, Muster ADR 0022) und
  überlebt damit einen Neustart des Turnier-PCs.

## v0.9.201

- **Beim Start werden nicht mehr alle laufenden Spiele angesagt.** Die
  ersten Abrufe der Feld-Ansage kommen, bevor der Sync-Lauf seinen ersten
  BTP-Schnappschuss hat — sie liefern **null Felder**. Dieser leere Stand
  galt als Baseline, und beim nächsten Abruf war damit jedes belegte Feld
  „frisch aufgerufen": Wer die App mitten im Turnier startete, hörte alle
  laufenden Spiele am Stück. Die Baseline gilt jetzt erst als gesetzt, wenn
  überhaupt Felder dabei sind; Felder **ohne** Spiel bleiben ein gültiger
  Anfangsstand, damit der erste Aufruf des Turniertags weiterhin angesagt
  wird. (Der Fall „Ansage-Halle im Betrieb umschalten" hat dieselbe
  Fehlerklasse und ist bewusst unverändert — siehe
  [announcements.md](announcements.md).)
- **Schiedsrichtermanagement** (Spec
  [schiedsrichter-management](features/schiedsrichter-management.md),
  ADR 0021/0022) — standardmäßig **aus**; Turniere ohne Schiedsrichter
  verhalten sich unverändert. Eingeschaltet unter Einstellungen →
  Schiedsrichter:
  - **Liste aus BTP.** Der `Officials`-Container wird gelesen; BTS Light
    pflegt nur die Zusatzdaten, die BTP nicht kennt — Rotationsreihenfolge,
    Pausen, Stammverein (BTP überträgt keinen), Sperrlisten und die
    feldweisen Schalter. Alles turniergebunden in
    `officials-state.json`, beim Turnierwechsel verworfen.
  - **Einteilung je Spiel** aus dem Client (neuer Menüpunkt
    „Schiedsrichter") und aus TL-Web, jederzeit änderbar, auch mitten im
    Spiel. Eine Zuweisung mit Konflikt (eigener Verein, gesperrter Verein,
    gesperrter Spieler) wird **ausgeführt** und nur gekennzeichnet — die
    Turnierleitung entscheidet.
  - **Automatische Rotation**, getrennt für Schiedsrichter und
    Aufschlagrichter und je Feld abschaltbar: Ein neu belegtes Feld bekommt
    den nächsten nicht pausierten, dienstfreien, konfliktfreien Official;
    nach dem Spiel rückt er ans Ende. Von Hand gelöste Zuweisungen füllt die
    Rotation **nicht** wieder auf.
  - **Feldweise Tabletbediener-Vergabe:** Auf Feldern, die der
    Schiedsrichter selbst bedient, verbraucht das Feld keinen Wartenden aus
    der Zähltafel-Schlange mehr (Default unverändert „alle Felder aktiv").
  - **Anzeige** am Schiri-Tablet (LAN, Cloud und ferne Halle), in der
    Spielübersicht und in TL-Web; **Ansage** von Schiedsrichter und
    Aufschlagrichter am Ende der Feld-Ansage, plus manueller Knopf für
    nachträgliche Zuweisungen.
  - **Rücksync nach BTP** bei jeder Änderung (eigenständiges Match-Update,
    Löschen als `0`, ohne `Status`-Feld) und zusätzlich eingebettet in das
    Zuweisungs-Update beim Ruf aufs Feld. Ein fehlgeschlagener Write wird im
    nächsten Sync-Zyklus wiederholt.
  - **Datenschutz:** Sperrlisten und Stammverein stehen nie im Zustand, den
    alle Turnierleitungs-Geräte bekommen — sie kommen nur auf gezielte, per
    Geräte-Token authentifizierte Anfrage. Zwei Wächter-Tests halten das
    fest.
  - **Cloud-Hinweis:** Die Schiedsrichter-Bedienung in TL-Web funktioniert
    über den Cloud-Weg erst nach dem Relay-Deploy; im Hallennetz sofort.

## v0.9.200

> **Nie veröffentlicht** — der Tag wurde nicht gesetzt. Die Änderungen sind
> in `main` und gehen mit v0.9.201 gemeinsam an die Installationen.

- **Cloud-Monitore und Cloud-Übersicht zeigen jetzt auch die Stände von
  LAN-Tablets.** Der Relay kannte Punktestand und Spielzustand bisher nur
  von Tablets, die selbst über die Cloud zählen — im `LanAndCloud`-
  Mischbetrieb (Tablets im Hallen-LAN, Anzeigen über badhub.de) blieben
  Cloud-Monitor, Court-Anzeige und Feld-Übersicht deshalb auf 0:0 stehen
  (Turnier-Befund 13.08.2026, Zwei-Hallen-Turnier). Der Host spiegelt jetzt
  jeden Feld-Stand (Satzliste + Tablet-Spielzustand mit Aufschlag/Pause) als
  `HostFrame::ScoreUpdate` an den Relay — nudge-getrieben plus 2-s-Sweep
  nach dem Zuweisungs-Push (fängt Relay-Neustarts, Court-Wechsel und
  BTP-Handeingaben ein), dedupliziert per Fingerabdruck. Der Relay übernimmt
  den Spiegel mit Stale-Schutz; leere Sätze überschreiben keinen Live-Stand
  eines zählenden Cloud-Tablets. Nebeneffekt: Ein Ersatz-Cloud-Tablet
  bekommt beim Verbinden den echten Stand statt 0:0 restauriert. Relay-Teil
  greift mit dem automatischen Relay-Deploy sofort; die App braucht dieses
  Update. Doku: `docs/court-monitor.md` („Score-Spiegel des Hosts").
- **Schiedsrichter: die ersten Schalter im Setup.** Der neue Abschnitt
  „Schiedsrichter" hat den globalen Schalter „Mit Schiedsrichtern spielen"
  und die beiden Rotations-Schalter (SR/AR). **Standardmäßig aus** — wer
  ohne Schiedsrichter arbeitet, merkt nichts. Die eigentliche Bedienung
  (Zuweisung je Spiel, Reihenfolge, Sperrlisten, Ansage) kommt mit den
  nächsten Schritten; der Hinweis im Abschnitt sagt das auch. Grundlage
  ist der BTP-Parser für die Schiedsrichterliste und die SR-/AR-Felder am
  Spiel. Spec `docs/features/schiedsrichter-management.md`, ADR 0021/0022.

## v0.9.199

- **Tote Cloud-Verbindungen werden schneller erkannt (Cluster-Hebel D).** Zwei
  passive Strecken fielen bisher erst spät auf. Ein **totes Tablet** belegte
  seinen Court-Slot bis zum ~30-s-Ping — jetzt pingt der Relay jedes Tablet
  alle 5 s und gibt den Slot bei 15 s Stille frei (wie beim Host). Und ein
  **half-open Master** (Netz weg ohne sauberes Trennen) reconnectet jetzt in
  ~15 s statt erst nach dem OS-TCP-Timeout (Minuten). Der Browser antwortet auf
  Protokoll-Ebene, also wird kein lebendes — auch kein in den Hintergrund
  gelegtes — Tablet fälschlich gedroppt, und ein kurzer WLAN-Hänger (< 15 s)
  ebenso wenig. Kein Bedienunterschied; nur schnelleres Aufräumen toter
  Verbindungen. Spec `docs/features/tote-verbindungen.md`, ADR 0020.

## v0.9.198

- **Ergebnisse gehen auch bei Cloud-Aussetzern und Neustarts nicht verloren.**
  Der Ergebnis-Weg ist jetzt rundum abgesichert (Cluster-Hebel B): Ein bereits
  erfolgreich übermitteltes Ergebnis, dessen Bestätigung im Netz verloren ging,
  ließ das Tablet früher **endlos** wiederholen (und konnte doppelt schreiben) —
  jetzt quittiert der Server einen solchen Wiederholungsversuch idempotent, das
  Tablet ist fertig. Ein hängender Sende-Versuch bricht nach ~12 s ab und
  wiederholt sofort (statt bis 20 s zu warten; der Relay wartet nur noch 8 s).
  Und die host-seitige Nachschub-Warteschlange liegt nun **auf Platte** — ein
  Neustart des Turnier-PCs verliert kein noch offenes Ergebnis mehr. Kein
  sichtbarer Bedienunterschied; nur zuverlässiger. Spec
  `docs/features/ergebnis-puffer.md`, ADR 0018.

## v0.9.197

- **Das zählende Tablet bleibt bei Verbindungsabrissen die Wahrheit.** Bei
  störanfälligem WLAN (viele Fremdgeräte in der Halle) kann ein Tablet kurz die
  Verbindung verlieren. Kehrt es im selben Spiel zurück und hat **niemand
  übernommen**, setzt es jetzt seinen lokalen Stand zuverlässig durch — statt
  ihn womöglich mit einem veralteten Server-Stand zu überschreiben. Hat dagegen
  ein **anderes** Tablet übernommen und weitergezählt, tritt das zurückkehrende
  Gerät zurück (kein Überschreiben). Und wurde das Spiel in der Zwischenzeit
  **per Hand fertig eingegeben**, überbügelt das Tablet dieses Ergebnis nicht
  mehr. Die Entscheidung trifft jetzt der Server anhand des „Feld-Halters"
  (statt eines geräte-lokalen Zählers) — deterministisch und im LAN wie Cloud.
  Zweiter Baustein des Robustheits-Pakets (Spec `docs/features/turnier-robustheit.md`,
  ADR 0017). Im Notfall per Einstellung `reconnect_legacy_rev` zur Laufzeit aufs
  alte Verhalten zurückschaltbar.

## v0.9.196

- **Spielstand erscheint auf dem TV nahezu sofort.** Court-Monitor und
  Feld-Übersicht bekommen den neuen Stand jetzt per WebSocket-„Nudge"
  angestoßen, statt bis zu 1 s (Monitor) bzw. 5 s (Übersicht) auf den nächsten
  Poll zu warten. Der Nudge trägt nur „Feld X geändert" — die Anzeige holt sich
  wie bisher den vollen Stand, es gibt also kein Flackern. Reißt die Verbindung
  ab (WLAN-Wechsel), übernimmt sofort ein schnelles Poll (250 ms) und der Push
  verbindet sich im Hintergrund neu — kein Stillstand. Gilt für LAN und Cloud
  (beide Hallen). Erster Baustein des Robustheits-Pakets „Echtzeit-Score-Strecke"
  (Spec `docs/features/turnier-robustheit.md`, ADR 0016).

## v0.9.195

- **Turnierlogo für den Check-In sparsamer übertragen.** Das Logo reist jetzt
  **einmalig beim Speichern** an den badhub-Check-In (über denselben
  `/api/checkin-branding`-Weg wie die Sponsoren) — statt es bisher alle 60 s
  base64 im Liveticker-Heartbeat mitzuschicken. Ändert der Operator das Logo,
  wird es einmal gesendet; sonst nichts. Sponsoren und Logo lösen unabhängig aus
  (das Häkchen die Sponsoren, das Speichern das Logo), sodass nicht bei jedem
  Sponsor-Toggle das ganze Logo mitreist. *Der eigentliche Verzicht auf das Logo
  im Heartbeat folgt in einem späteren Schritt, sobald die badhub-Version
  ausgerollt ist — bis dahin ändert sich für die Anzeige nichts.*

## v0.9.194

- **Sponsor-Werbebilder erscheinen auf den badhub-Check-In-Seiten.** Markiert
  man ein Werbebild mit dem Haken „Leiste", schiebt bts-light es jetzt auch an
  den Hallen-Check-In auf badhub (`POST /api/checkin-branding`, Bearer =
  Liveticker-Passwort — kein zweiter Zugang). So steht der Sponsor nicht nur in
  den Hallen-Anzeigen, sondern auch auf der Check-In-/Zeitplan-Seite der Spieler.
  Übertragen werden bis zu 4 Bilder als Base64, **nur beim Umschalten des
  Häkchens** (kein Heartbeat). Rein additiv: ohne badhub-Passwort passiert
  nichts, und solange badhub den Endpunkt noch nicht kennt, wird still nichts
  gesendet (kein Fehler). *Hinweis: sichtbar wird das erst, sobald die
  zugehörige badhub-Version ausgerollt ist.*

## v0.9.193

- **Cloud-Monitore: „Court-Übersicht" funktioniert jetzt.** Als letzter Schritt
  der Cloud-Info-Reihe (nach „In Vorbereitung" v0.9.191 und „Werbung" v0.9.192)
  liefert der Relay nun auch die **Feld-Übersicht** im Cloud aus: `overview.html`
  ist BASE-fähig, der Relay serviert `/{ns}/info/overview` und ihre Daten über
  `/{ns}/health` — denselben Endpunkt, den die Seite ohnehin pollt (LAN und
  Cloud teilen die Vertragsform). Weist man einem Cloud-Monitor „Court-Übersicht"
  zu, zeigt er jetzt alle Felder mit Spiel, Paarung, Satzstand und Aufruf-Uhr.
  Bewusst **weggelassen im Cloud**, weil im Relay nicht vorhanden: Aufschlag-
  Highlight sowie Verletzungs-/TL-Badges. **Siegerehrung** bleibt LAN-only (dem
  Relay fehlen die Ergebnisdaten). Damit ist die Cloud-Info-Monitor-Reihe
  abgeschlossen.

## v0.9.192

- **Cloud-Monitore: „Werbung" (Rotation) funktioniert jetzt.** Nach „In
  Vorbereitung" (v0.9.191) liefert der Relay nun auch die **Werbe-Rotation**
  im Cloud aus: `ad.html` ist BASE-fähig, der Relay serviert `/{ns}/info/ad`
  und die volle Bilderliste über `/{ns}/info/ad/state` (Indizes). Weist man
  einem Cloud-Monitor „Werbung" zu, rotiert er die hinterlegten Werbebilder.
  (Werbe-**Einzelbild** ist dateinamenbasiert und bleibt LAN-only; **Court-
  Übersicht** folgt, **Siegerehrung** bleibt LAN-only.)

## v0.9.191

- **Cloud-Monitore: „In Vorbereitung" funktioniert jetzt (+ Fundament für die
  übrigen Info-Sichten).** Wies man einem Court-Monitor im Cloud-Modus eine
  Nicht-Court-Sicht zu, blieb er auf dem bts-light-Logo hängen — der Relay
  transportierte nur die Feld-Zuweisung (CourtID) und verwarf alle anderen
  Ziele; die Info-Seiten waren zudem LAN-gebaut (absolute Pfade). Neu: das
  **vollständige Ziel** reist zum Relay (`MonitorControl.targets`), und die
  Seiten lösen ihren Basis-Pfad selbst auf (LAN wie Cloud). **„In Vorbereitung"**
  liefert der Relay jetzt komplett aus (Seite + Daten) und leitet dorthin um.
  **Werbung**, **Court-Übersicht** und **Siegerehrung** zeigen im Cloud vorerst
  weiter die Kopplungs-Seite (**nicht** 404) — der Relay leitet bewusst nur auf
  Sichten um, die er auch ausliefert. Werbung/Übersicht folgen; Siegerehrung
  bleibt LAN-only (dem Relay fehlen die Ergebnisdaten). Details:
  [features/cloud-info-monitor.md](features/cloud-info-monitor.md).

## v0.9.190

- **Sponsor-Leiste (Phase 2): auch im Cloud-Modus.** Die kleine Werbung neben
  dem Turnierlogo erscheint jetzt auch auf **Cloud-Monitoren** (im laufenden
  Spiel) und **Cloud-Tablets** (breite Geräte). Der bts-light-Host schickt die
  Leisten-Markierungen und das Turnierlogo mit dem (änderungs-gegateten)
  Monitor-Upload zum Relay; das Relay liefert sie über `/{ns}/info/logo` und
  `/{ns}/info/ad/state` aus. Feldübersicht/Vorbereitung bleiben vorerst
  LAN-only (Cloud-Info-Anzeigen sind noch nicht ausgebaut). Die badhub-Seiten
  (Check-in/Zeitplan) folgen in Phase 3.

## v0.9.189

- **Sponsor-Leiste (Phase 1): kleine Werbung neben dem Turnierlogo.** Jedes
  Werbebild kann im Setup („Court-Monitor" → Werbebild-Liste) mit dem Haken
  **„Leiste"** markiert werden. Die markierten Bilder erscheinen dann — neben
  dem **Turnierlogo** — klein in der **oberen Leiste** von **Feldübersicht**,
  **Vorbereitung**, **Court-Monitor** (nur im laufenden Spiel; der Werbe-
  Leerlauf bleibt Vollbild) und **Tablet-Spielzettel** (auf breiten Geräten).
  In der Regel 1–2 Sponsorbilder, kein Rotieren. Neuer Endpunkt `/info/logo`
  liefert das Turnierlogo an die Anzeigeseiten (bisher kannte es keine davon).
  Fehlt ein Bild/Logo, bleibt die Leiste ohne dieses Motiv (kurz cachebar,
  auch der Fehltreffer). *Cloud-Modus (Relay) und die badhub-Seiten
  (Check-in/Zeitplan) folgen in den nächsten Phasen.*

## v0.9.188

- **Turnierleitungssicht: Vereinsname/-logo je Gerät ein-/ausblendbar.** Im
  Anzeige-Menü (Kopfzeile) gibt es jetzt „Vereinsnamen zeigen" und
  „Vereinslogos zeigen" — wie bei den Nationen je Gerät und gespeichert.
  Voreinstellung ist die zentrale Setup-Wahl („Vereine anzeigen"); jedes Gerät
  darf sie für sich überstimmen. Darstellung überarbeitet: Der **Vereinsname**
  steht jetzt in einer eigenen Zeile **unter** dem Spielernamen (mit Wappen
  davor). Ist **nur das Logo** eingeschaltet (ohne Name), steht das Wappen
  kompakt **vor** dem Namen, direkt hinter der Nation.
- **Datensparsam: Logos werden gecacht.** Der Vereinslogo-Endpoint des
  Turnier-PCs (`/info/club-logo`) beantwortet jetzt auch den **Fehltreffer**
  (kein Logo) cachebar (1 h) — vorher fragte der Browser bei jedem Neuaufbau
  (Poll alle ~2 s) für jeden Verein ohne Logo erneut an. Treffer werden wie
  bisher lange gecacht (1 Tag); der Cloud-Resolver cacht ebenfalls. Zusätzlich
  merkt sich die Seite fehlende Wappen je Sitzung und lädt sie nicht neu.

## v0.9.187

- **Vereine anzeigen (optional, turnierweit).** In der Turnierleitungssicht
  und auf dem Tablet-Spielzettel lassen sich jetzt **Vereinsname** und
  **Vereinslogo** je Spieler einblenden — zwei getrennt schaltbare Optionen
  im Setup unter „Vereine anzeigen". Die Einstellung gilt **zentral für alle
  Geräte** (nicht je Gerät); Tablets übernehmen sie beim nächsten Neuladen
  bzw. mit der nächsten Paarung. Standardmäßig aus. Die Logos stammen aus dem
  badhub-Bestand (wie auf der Siegerliste); fehlt zu einem Verein ein Logo,
  bleibt es beim Namen. Im Hallennetz (LAN) holt der Turnier-PC die Logos
  (funktioniert ohne Internet am Anzeigegerät, unscharfes Namensmatching); im
  Cloud-Modus laden sie direkt über den öffentlichen badhub-Logo-Resolver
  (`/api/v1/club-logo`, exakter Vereinsname). Der Name wird in beiden Fällen
  angezeigt.

## v0.9.186

- **Check-In-Hauptfeld-Filter wirkt jetzt wirklich.** Der Filter aus
  v0.9.185 las die falsche Stelle (`Entry.StageID`, in echten Turnieren
  leer) und ließ deshalb an echten Daten alle Reservisten und
  Ausgeschlossenen auf der Liste. Er liest die Zuordnung jetzt aus dem
  `StageEntries`-Container von BTP — am laufenden Turnier bestätigt
  (z. B. HE-C: 31 → 26, die 1 Reserve und 4 Ausschließen fliegen raus).
  **Wer v0.9.185 nutzt, sollte auf diese Version aktualisieren** —
  vorher greift der Filter je nach Turnier gar nicht.
- **Court-Monitor: größere Schrift, mehr Fläche.** Namen (Einzel und
  Doppel) und Satzstand deutlich größer, die Ränder knapper — aus
  Hallendistanz auf großen TVs besser lesbar.

## v0.9.185

- **Check-In-Liste zeigt nur noch Hauptfeld-Meldungen.** Reservisten,
  Ausgeschlossene und reine Qualifikations-Teilnehmer erscheinen nicht mehr
  auf der Check-In-Seite; wer sich qualifiziert, taucht automatisch wieder
  auf. Vor der Auslosung ändert sich nichts — unplatzierte Meldungen bleiben
  vollständig. Gefiltert wird über den BTP-Stage-Typ, umbenannte Stages
  stören also nicht.

## v0.9.184

Fasst die nie einzeln veröffentlichten Stände v0.9.182/183 mit zusammen.

- **BVBB-Zugang aktualisiert.** Das Liveticker-Passwort des BVBB-Presets
  wurde badhub-seitig geändert; dieses Update bringt den neuen Zugang
  mit. **Wichtig für BVBB-Installationen:** Nach dem Update einmal die
  Einstellungen öffnen, „BVBB" erneut auswählen und speichern — die
  gespeicherte Konfiguration behält sonst das alte Passwort, und der
  Liveticker-Push bliebe abgelehnt.
- **Federball-Marker größer und realistischer.** Der Aufschlag-Marker
  auf der Tablet-Court-Grafik skaliert jetzt mit dem Bildschirm (bis
  doppelt so groß) und ist als echter Federball gezeichnet — fünf
  Federn, Bund, gewölbter Korken; aus Armlänge klar erkennbar.
- **Spiel in die andere Halle holen.** Die Turnierleitungs-Seite lässt
  beim Zuweisen und Umhängen jetzt auch Felder der anderen Halle zu —
  mit Sicherheitsabfrage („… gehört nach X — wirklich auf Feld Y in Z
  legen?") statt hartem Verbot. Manchmal muss ein Spiel bewusst
  umziehen, etwa wenn eine Halle voll läuft.

## v0.9.181

Das große Stück dieses Releases ist der **Punktverlauf-Graph**; dazu der
Federball als Aufschlag-Marker am Tablet. Cloud-Geräte (TL-Web, Tablets
über den Relay) haben beides schon über den Relay-Deploy — dieses Release
bringt es in die App und ins Hallennetz.

- **Punktverlauf-Graph pro Satz.** Zu jedem tablet-gezählten Spiel gibt es
  jetzt je Satz ein Liniendiagramm des Punktverlaufs (eine Linie je
  Partei, x = Ballwechsel, y = Punkte) — per Fingertipp/Klick als Overlay:
  am Tablet (auch offline), im TL-Web an Feldkachel und Beendet-Liste, im
  Desktop an Felderübersicht und Beendet-Tabelle. Bei laufenden Spielen
  wächst die Kurve live mit. Verläufe werden dauerhaft je Turnier
  gespeichert (ohne Spielernamen) und überstehen Neustarts, Undo,
  Tablet-Wechsel und Offline-Phasen; Zwischenstand-Einstiege, Aufgaben
  und nachträgliche Ergebnis-Korrekturen sind gekennzeichnet. Spiele ohne
  Tablet-Zählung (Papier) haben keinen Graphen — dort erscheint der
  Knopf gar nicht erst.
- **Federball statt gelbem Punkt.** Der Aufschlag-Marker auf der
  Court-Grafik des Tablets ist jetzt ein Federball, dessen Korken in
  Flugrichtung zum diagonal gegenüberliegenden Aufschlagfeld zeigt —
  der gelbe Kreis las sich wie ein Tennisball.

## v0.9.180

Nacharbeit aus dem lokalen Test des 10.08.: zwei Wünsche und zwei Befunde
der Turnierleitungs-Seite, dazu Komfort im Check-In. Der Flaggen-Fix
braucht diesen Release ausdrücklich — er liegt im Relay, das hierbei
automatisch mit deployt wird.

- **Flaggen zurück in der Cloud-TL-Sicht — und das Sekundenzucken ist weg.**
  Beides hatte dieselbe Ursache: Die Turnierleitungs-Seite hängt in der
  Cloud bewusst ohne Namespace in der Adresse und fand dort keine
  Flaggen-Route — jede Flagge lief in ein 404, der Rückfall auf das Kürzel
  ließ die Listen bei jedem Abruf sichtbar springen. Das Relay liefert die
  Länderflaggen jetzt auch namespace-los; zusätzlich merkt sich die Seite
  fehlgeschlagene Kürzel, sodass auch eine wirklich fehlende Flaggendatei
  nichts mehr springen lässt.
- **Spielliste per Trennsteg ziehbar.** Zwischen Feldern und Spielliste
  sitzt ein Griff: nebeneinander verschiebt er die Breite der Liste,
  gestapelt ihre Höhe — je Gerät und Anordnung gespeichert. Doppeltipp auf
  den Steg stellt die automatische, bedarfsgerechte Aufteilung wieder her;
  ein bloßer Tipp verstellt nichts.
- **Check-In: Links zur öffentlichen Seite.** Im Kopf des Check-In-Panels:
  „Check-In-Seite öffnen", „Link kopieren" (fürs Weitergeben per
  Messenger) und „Aushang (QR)" für den druckbaren Hallen-Aushang.
- **Check-In: Doppel stehen als Paar in einer Zeile** („Müller / Schmidt"),
  jede Hälfte mit eigenem Zustand und eigenen Knöpfen — ein- und
  ausgecheckt wird weiterhin einzeln. Meldet badhub noch keine
  Meldungs-Kennungen, bleiben die Zeilen wie bisher einzeln.

## v0.9.179

Nachmittags-Runde des 10.08.: Feinschliff der Turnierleitungs-Seite aus dem
Live-Test, dazu der Abgemeldet-Zustand im Check-In. Cloud-TL-Geräte hatten
alle Seiten-Änderungen bereits über den Relay-Deploy; dieses Release bringt
sie in die App (LAN-Weg) und liefert die App-seitigen Anteile.

- **Felder immer vollständig sichtbar.** Die Turnierleitungs-Seite rollt
  nicht mehr als Ganzes: Die Feldkacheln passen sich stufenweise an
  (kleinere Abstände, dann kleinere Schrift), nur die Spielliste rollt in
  ihrem eigenen Bereich — rechts wie im „Spielliste darunter"-Modus, der
  den Feldern jetzt bedarfsgerecht Platz gibt statt fester Prozente.
- **Ziehen funktioniert auf Tablets.** Statt Halten-und-Hoffen gibt es an
  jeder ziehbaren Zeile und Kachel einen Zieh-Griff (⠿) — dort startet das
  Ziehen sofort, Wischen daneben rollt normal. Am echten Android-Tablet
  bestätigt; der erste Anlauf über langes Drücken verlor das Wettrennen
  gegen die Scroll-Erkennung des Browsers und ist wieder ausgebaut.
- **Spielliste aufgeräumt:** Disziplin, Runde und Gruppe lassen sich im
  Anzeige-Menü einzeln ausblenden (je Gerät gespeichert).
- **Feld-Raster: Nummerierung wahlweise spaltenweise** (vertikal) — für
  Hallen, die ihre Felder spaltenweise zählen; Schlangen-Nummerierung
  wechselt dann je Spalte die Richtung.
- **Spielort: Klarheit statt stiller Grenze.** Gemessen am echten BTP:
  Die Schnittstelle verwirft Spielort-Änderungen (antwortet dabei sogar
  mit „Erfolg") — eine Rückschreibung des Hallen-Wählers ist unmöglich.
  Der Wähler sagt das jetzt selbst; der Messbefund steht im
  Protokoll-Dossier, das Messwerkzeug bleibt im Repo.
- **Check-In: Abgemeldete sichtbar.** Wer in badhub abgemeldet ist,
  erscheint in der Turnierleitungs-Sicht grau und durchgestrichen, zählt
  nicht mehr als fehlend und wird nicht mehr ausgerufen; Einchecken von
  Hand bleibt möglich und überschreibt die Abmeldung.

## v0.9.178

Fünf Ausbauten der Turnierleitungs-Oberfläche im Browser (TL-Web), alle am
Testturnier live geprüft. Cloud-Geräte sehen die neue Seite erst nach dem
Relay-Deploy.

- **Zähltafel-Warteschlange bedienen.** Die Warteschlange der
  Zähltafelbediener lässt sich jetzt auch aus dem Browser pflegen: vorziehen,
  entfernen, von Hand hinzufügen — dieselben Aktionen wie am Turnier-PC.
  Sichtbar nur, wenn die Zähltafel-Verwaltung eingeschaltet ist.
- **Beendete Spiele in der Ansicht.** Ein zugeklappter Abschnitt zeigt die
  letzten Ergebnisse, neueste zuerst; Aufgabe, kampflos und Disqualifikation
  tragen eine eigene Kennzeichnung — ein in BTP gewertetes 14:16, 15:10 sieht
  nicht mehr wie ein Fehler aus.
- **Satz- und Matchball an der Feldkachel.** Steht auf einem Feld der letzte
  Punkt eines Satzes oder des Matches an, bekommt die Kachel ein Abzeichen
  („Satzball" gelb, „Matchball" rot und pulsierend — das Feld wird gleich
  frei). Nur für die Turnierleitung, nie auf den Hallen-TVs.
- **Ergebnis-Dialog statt Freitext.** Ergebnisse werden in Satzfelder
  getippt — auch für Spiele, die nie auf einem Feld standen (jemand hat auf
  Papier abgerechnet), und als Korrektur direkt aus der Beendet-Liste, solange
  kein Folgespiel daran hängt. Die Eingabespalten sind mit den Teamnamen
  beschriftet, damit eine plausible, aber seitenvertauschte Korrektur nicht
  still den Sieger dreht; Ablehnungen des Turnier-PCs erscheinen im Dialog.
  Die Zugangs-Adresse der Seite hat jetzt einen Kopier-Knopf.
- **Felder wie in der Halle anordnen.** Je Halle lässt sich ein Raster
  hinterlegen (Spalten, Start-Ecke, Schlangen-Nummerierung) — Felderübersicht
  der App und TL-Web zeigen die Felder dann in der echten Hallen-Anordnung.
  In TL-Web zusätzlich je Gerät wählbar, ob die Spielliste rechts neben oder
  unter den Feldern steht. Details: [feld-raster](features/feld-raster.md),
  [turnierleitung-web.md](turnierleitung-web.md).

## v0.9.177

- **Check-In-Sicht für die Turnierleitung.** Der neue Punkt *Check-In* zeigt
  je Spielklasse, wer da ist und wer fehlt — schon vor der Auslosung, ohne
  jemanden am Anmeldetisch zu fragen. Spieler lassen sich von Hand auf
  anwesend setzen und wieder zurücknehmen; wer zurückgesetzt wurde, kann sich
  nicht selbst erneut eintragen, bis die Turnierleitung ihn wieder freigibt.
  Anfangszeit und Anmeldeschluss sind am Turniertag direkt hier änderbar, wenn
  ein Turnier in Verzug gerät.
- **Zwei Ansagen je Klasse, immer auf Knopfdruck.** „Noch N Minuten bis
  Anmeldeschluss" und die Namen der Fehlenden — bei vielen Fehlenden nur noch
  deren Anzahl, damit die Ansage nicht minutenlang läuft. Der Text entsteht
  aus dem aktuellen Stand, nicht aus dem, was zuletzt auf dem Bildschirm
  stand; niemand wird ausgerufen, der inzwischen eingecheckt hat.
- **Ohne Internet passiert nichts Schlimmes.** Ist badhub nicht erreichbar
  oder kennt es den Check-In noch nicht, steht dort ein ruhiger Hinweis statt
  einer Fehlermeldung — das Turnier läuft unverändert weiter. Der Punkt bleibt
  ausgegraut, solange der Check-In nicht eingerichtet ist. Details:
  [spieler-check-in.md](spieler-check-in.md).

## v0.9.176

- **Turnierleitung im Browser.** Felder vergeben, ohne am Turnier-PC zu
  stehen: Die neue Oberfläche läuft auf Tablet, Telefon oder einem zweiten
  Rechner — im Hallennetz und, wenn gewünscht, über das Internet. Mehrere
  Helfer arbeiten gleichzeitig; weist einer ein Feld zu, das ein anderer im
  selben Moment belegt, gewinnt genau einer und der andere erfährt, was dort
  jetzt steht. Spiele lassen sich per Antippen oder Ziehen auf Felder legen,
  umhängen und herunternehmen; Zeiten, Live-Spielstände, Aufrufe,
  Vorbereitungs-Aufrufe, Ergebnisse und kampflose Wertungen sind von dort
  bedienbar. Einzurichten unter *Turnierleitung*: freischalten, Namen
  eintragen, QR-Code scannen. Standardmäßig **aus** — Turniere ohne diese
  Oberfläche verhalten sich unverändert. Bedienung und Grenzen:
  [turnierleitung-web.md](turnierleitung-web.md).
- **Ansagen aus der Oberfläche.** Die Seite spricht nie selbst — sie steht
  im Zweifel im Büro. Sie beauftragt, gesprochen wird dort, wo die Anlage
  hängt: mit derselben Stimme, demselben Gong und denselben
  Aussprache-Korrekturen wie ein Aufruf vom Turnier-PC. Hört in der Zielhalle
  niemand zu, sagt die Seite das im Klartext.
- **Die Aufruf-Stufe zählt jetzt der Turnier-PC.** Zweiter und dritter
  Aufruf zeigen auf allen Geräten dieselbe Zahl — auch in der Desktop-App.
  Vorher zählte jede Oberfläche für sich.
- **Die Spielreihenfolge folgt endlich dem Turnierplan.** Zwei Fehler in der
  Auswertung des BTP-Mitschnitts hatten dafür gesorgt, dass Warteliste,
  automatische Feldvergabe **und der Liveticker** eine Reihenfolge zeigten,
  die im gedruckten Plan nirgends stand: Die angesetzte Zeit wurde nie
  gelesen (BTP liefert sie in einer Form, die der Parser nicht kannte), und
  die Ansetzungsreihenfolge innerhalb eines Zeitfensters war gar nicht
  bekannt. An einem echten Turnier gegengeprüft: Die neue Sortierung
  reproduziert die aus BTP exportierte Spielliste Position für Position. Der
  Liveticker zeigte die anstehenden Spiele zuvor sogar in umgekehrter
  Reihenfolge.
- **Ergebnisse korrigieren**, solange nichts daran hängt (Finale,
  Gruppenspiel). Sobald der Sieger im nächsten Spiel steht, wird mit
  Begründung abgelehnt: Was BTP beim Überschreiben mit dem Turnierbaum
  macht, ist noch nicht abschließend geklärt.
- **Ein Feld war nach dem ersten Ergebnis für immer blockiert.** Sobald auf
  einem Feld ein Spiel fertig wurde, stand es dauerhaft auf „wird geräumt"
  und nahm kein neues Spiel mehr an — weder von Hand noch über die
  Automatik. Ursache: Das beendete Spiel **behält** in BTP seine
  Feldangabe (Turnier-Doku „wo wurde gespielt", bewusst so seit Juli), und
  die Belegungsprüfung las das als „Feld besetzt". Sie fragt jetzt nach
  einem *laufenden* Spiel. Vor Doppelvergabe schützt weiterhin die
  Wartezeit der automatischen Vergabe.
- **Punkte zählen ohne Bremse.** Nach jedem Punkt waren die +1-Flächen drei
  Sekunden gesperrt; das war als Schutz gegen versehentliche Doppel-Taps
  gedacht und fühlte sich am Gerät zäh an. Jetzt 0,7 Sekunden — genug gegen
  den zitternden Finger, kurz genug für schnelle Ballwechsel.
- **Kein unmögliches Ergebnis mehr am Tablet.** In einem Turnier bis 15 mit
  Deckel 21 ließ sich über „Ergebnis eintragen" ein **27:25** speichern — und
  von dort ging es ungebremst nach BTP und in den Liveticker. Getippte
  Endstände werden jetzt gegen die Zählweise des Spiels geprüft, in der
  Oberfläche **und** am Turnier-PC. Bei Aufgabe, Kampflos und
  Disqualifikation bleibt der unfertige Satz erlaubt — dort bricht das Spiel
  ja mitten drin ab.
- **Der Spielort aus BTP wird gelesen.** Pflegst du im Turnierplan die
  Spalte „Spielort", steht die Halle jetzt an jedem wartenden Spiel — ohne
  dass jemand etwas eintragen muss. Damit greift auch der Hallenfilter des
  Livetickers (`display=next&halle=…`), der bislang leer blieb, sobald ein
  Turnier seine Aufrufe über BTP statt über bts-light machte.
- **Und wo BTP nichts liefert, setzt die Turnierleitung den Ort selbst.**
  Ein kleiner Hallen-Wähler an jeder Zeile der Warteliste, ohne das Spiel
  auf ein Feld zu legen; die Festlegung überlebt einen Neustart des
  Turnier-PCs. Einen Ort zu setzen gilt dabei nicht als Aufruf.
- **Flaggen in der Turnierleitung.** Ist die Nationen-Anzeige eingeschaltet,
  steht jetzt die Flagge neben dem Namen statt eines Kürzels — dieselben
  Bilder wie auf dem Court-Monitor.
- **Jedes Feld zeigt seinen Zustand als Farbe:** aufgerufen, überfällig (kein
  einziger Punkt nach der eingestellten Zeit — da muss jemand hin), im
  Spiel, beendet. Die Schwelle steht unter *Aufruf-Timer*, Standard fünf
  Minuten, und gilt für alle Geräte.
- **Besser lesbar in der Turnierleitung:** Jedes Spiel nennt seine Klasse als
  `HE-C`/`HD-D`, die Paarung steht mit dem „vs." in der Mitte und im Doppel
  die Partner untereinander, und die Felder bleiben stehen, während die
  Spielliste läuft — bei 120 wartenden Spielen war sonst kein Feld mehr zu
  sehen, auf das man etwas hätte ziehen können. Zwei Schalter je Gerät im
  Kopf: Spielnummer und Nationen ein- oder ausblenden.
- **Uhren gehen auch in ruhigen Phasen richtig.** Ändert sich am Turnier
  minutenlang nichts, antwortet der Turnier-PC nur noch mit „unverändert" —
  und dabei wurde die Zeit nicht mehr nachgezogen. Ein Tablet, dessen Uhr
  sich zwischendurch stellt (Funkzeit nach dem Aufwachen, Zeitumstellung),
  zeigte dann überall falsche Dauern, ausgerechnet dort, wo man auf „seit
  wann aufgerufen" schaut.

## v0.9.175

- **Hallen-Check-In, erste Stufe (Datenlieferung).** bts-light liest jetzt die
  **Meldeliste je Spielklasse** aus BTP und schickt sie an badhub — die
  Grundlage dafür, dass Spieler vor Beginn ihrer Klasse über eine Webseite
  selbst bestätigen können, dass sie in der Halle sind. Möglich wird das durch
  `Entry.EventID`: eine Meldung kennt ihre Klasse direkt und braucht dafür
  weder Auslosung noch Spielplan, die Liste steht also **vor der Auslosung**
  bereit. Einzurichten im Einrichtungs-Assistenten unter *Hallen-Check-In*:
  Häkchen setzen und die Adresse des Turniers bei turnier.de einfügen — die
  Kennung wird daraus automatisch herausgelesen.
- **Standardmäßig aus.** Ohne Häkchen und gültige Turnier-Kennung wird nichts
  gesendet; bestehende Installationen ändern ihr Verhalten nicht. Gesendet wird
  außerdem nur bei echter Änderung der Meldeliste (Nachmeldung, Abmeldung,
  korrigierter Name), nicht im Poll-Takt.
- **Stört den Liveticker nicht.** Der Check-In-Push läuft *nach* dem
  Liveticker-Push und mit eigenem Fehlerpfad. Kennt badhub das Feature noch
  nicht, pausiert bts-light 30 Minuten und versucht es dann erneut. Im
  Ansage-Slave-Modus wird grundsätzlich nichts gesendet — es schreibt genau ein
  Master.
- Sichtbar wird der Check-In für Spieler und Turnierleitung erst mit den
  folgenden Stufen (öffentliche Seite, Turnierleitungs-Sicht, Ansagen).
  Details: [spieler-check-in.md](spieler-check-in.md).

## v0.9.174

- **2./3. Aufruf mit Ansage aus der Spielübersicht.** Der „Aufrufen"-Knopf je
  Feld zählt bei wiederholtem Drücken hoch: 1× = normaler Aufruf, danach
  **„2. Aufruf" / „3. Aufruf"** — jeweils als vollständige Ansage (Gong, Feld,
  Disziplin, „Zweiter/Dritter und letzter Aufruf", Spieler). Die Stufe wird je
  Feld+Match geführt (neues Spiel auf dem Feld → beginnt wieder bei 1). Wirkt auf
  Standard- und Azure-Stimme. Der Knopf zeigt die nächste Stufe an.

## v0.9.173

- **Live-Spielstand wieder in der Spielübersicht.** Auf der Karte eines belegten
  Felds steht jetzt wieder der aktuelle Satzstand (inkl. laufendem Satz).
- **Aufruf-Timer verschwindet, sobald gespielt wird.** Der 1./2.-Aufruf-Timer
  zählt nur die Wartezeit, bis die Spieler ans Feld kommen — er wird jetzt
  ausgeblendet, sobald die ersten Punkte gefallen sind.
- **„Feld freigeben" nur noch als Mülleimer-Icon oben** (neben dem Schloss,
  v0.9.172): der frühere amber „Freigeben"-Knopf im Kartentext rutschte teils aus
  dem sichtbaren Bereich und ist jetzt entfernt.

## v0.9.172

- **„Feld freigeben" wieder griffbereit in der Spielübersicht.** Neben dem
  Sperren-Schloss jedes Felds gibt es jetzt ein **Papierkorb-Icon** (Tooltip
  „Feld freigeben"), das bei belegtem Feld immer sichtbar ist — auch wenn das
  Feld **gesperrt** ist (vorher steckte „Freigeben" nur im Kartentext eines
  belegten, *ungesperrten* Felds und wirkte dadurch verschwunden). Löst den
  bestehenden Sicherheits-Dialog aus; die eigentliche Freigabe (`free_court`,
  Schreibpfad nach BTP) ist unverändert.

## v0.9.171

- **Aussprache-Wörterbuch: Warm-up-Nachladen nach dem Start.** Ergänzend zum
  serverseitigen On-Load-Trigger (badhub stößt beim Turnier-Push die
  Generierung sofort an) lädt der Client das Wörterbuch nach dem Start in einem
  kurzen Warm-up (nach ~2/7/15 Min) statt erst beim nächsten 30-Min-Poll — so
  sind frisch generierte Aussprachen eines gerade geladenen Turniers binnen
  weniger Minuten am Feld. Danach normaler 30-Min-Takt.

## v0.9.170

- **Aussprache-Wörterbuch schneller aktualisiert.** Der Client lädt das geteilte
  Wörterbuch jetzt **alle 30 Min** statt alle 3 h (offline weiter aus dem Cache).
  Zusammen mit dem serverseitig auf **15 Min** verkürzten Generier-Takt und dem
  **5-Min**-Edge-Cache erreichen Auto-Aussprachen eines laufenden Turniers zeitnah
  die Ansage — statt erst Stunden später. Reine Intervall-Änderung, kein
  Verhaltenswechsel.

## v0.9.169

- **Pro-Disziplin-Stimmen werden an die ferne Halle vererbt.** Die am Master
  eingestellte Stimme je Disziplin (v0.9.168) kommt jetzt über den Relay auch
  bei einer fernen Cloud-Halle an — sie sagt dieselben Disziplinen mit denselben
  Stimmen an wie der Master. Umgesetzt entlang des bestehenden Azure-Vererbungs-
  Pfads (ADR 0003): `AzureTtsShare.discipline_voices` (Master → Relay → Slave)
  + `CloudAnnounce.azure_discipline_voices` fürs Slave-Frontend, alles serde-
  abwärtskompatibel. Betrifft die automatische Feld-Ansage der fernen Halle
  (`CloudAnnounceSlave`). **Relay-Redeploy nötig** (relay-proto geändert) — läuft
  automatisch beim Merge.

## v0.9.168

- **Azure-Stimme je Disziplin wählbar (optional).** In den Ansage-Einstellungen
  lässt sich bei aktivem Azure pro Disziplin eine eigene Stimme hinterlegen —
  z. B. Herreneinzel/-doppel mit der männlichen (Florian), Damen-Disziplinen mit
  der weiblichen Stimme (Seraphina); Mixed frei wählbar. Nichts gesetzt = die
  Standard-Stimme wie bisher (opt-in, kein Zwang). Beide Stimmen sind
  mehrsprachig → Aussprache-Korrekturen (IPA/`say`) wirken unverändert.
  Auswahl-Logik node-testbar (`src/io/disciplineVoice.mjs`). *Hinweis:* Die
  **Vererbung** dieser Pro-Disziplin-Stimmen an eine rein *geerbte* ferne
  Cloud-Halle folgt später — eine ferne Halle mit eigener Azure-Config nutzt ihre
  eigene Zuordnung, eine geerbte vorerst die eine Master-Stimme.

## v0.9.167

- **Phonetische Aussprache-Korrektur wirkt jetzt auch bei Azure.** Bislang
  griff die im Setup getippte Ersatzschreibweise (`say`, z. B. „Chybych" →
  „Chübüch") **nur** auf der Standard-Stimme; die hochwertige Azure-Stimme
  ignorierte sie und sprach den Rohnamen — bei ungewöhnlichen Namen bis zum
  Buchstabieren. Jetzt nutzt auch Azure die Ersatzschreibweise. Rangfolge je
  Name: IPA-Lautschrift (präzise) → Ersatzschreibweise → automatische
  Sprach-Erkennung. Eine einmal eingetragene Korrektur wirkt damit auf beiden
  Stimmen (und wird, wenn geteilt, an alle verteilt).

## v0.9.166

- **Bediener-Ansage auch in der fernen Halle (Cloud).** Ist die
  Zähltafelbediener-Verwaltung aktiv, sagt jetzt auch die **ferne Halle** über
  die Cloud „Tabletbedienung: {Name}" mit an — der zugewiesene Bediener wird
  dafür über den Relay mitgeschickt. Bisher nannte ihn nur der Master-PC.

## v0.9.165

- **Ansage „Tabletbedienung: {Name}" (Zähltafelbediener, Phase 1 Scheibe 3).**
  Ist die Zähltafelbediener-Verwaltung aktiv, nennt die Feld-Ansage am Ende den
  zugewiesenen Bediener — genau wie im Original-BTS. Gilt für die automatische
  Feld-Ansage und den manuellen „Ansagen"-Knopf, für Standard- und
  Azure-Stimme. Der reine pro-Feld-Hinweis (ohne aktivierte Verwaltung) wird
  weiterhin nicht angesagt.

## v0.9.164

- **Zähltafelbediener werden beim Feld-Aufruf zugewiesen (Phase 1, Scheibe 2).**
  Ist die Verwaltung aktiv, bekommt jedes belegte Feld automatisch einen
  Bediener aus der Warteschlange — **bevorzugt jemand, der zuletzt auf genau
  diesem Feld gespielt hat** (also der Verlierer des Vorspiels), sonst der
  Älteste in der Schlange. Der zugewiesene Bediener steht je Feld in der
  Spielübersicht („Bediener: …"); wird das Feld frei oder wechselt das Spiel,
  wird die Zuweisung wieder gelöst. (Ansage „Tabletbedienung: …" folgt als
  nächster Schritt.)

## v0.9.163

- **Zähltafelbediener-Warteschlange (wie im Original-BTS), Phase 1.** Neu unter
  Einstellungen → „Zähltafelbediener": Ist die Verwaltung aktiviert, kommt der
  **Verlierer** eines regulär beendeten Spiels automatisch in eine
  Warteschlange — er ist als nächster Zähltafelbediener dran. In der
  Spielübersicht zeigt „Nächste Zähltafelbediener" die Reihenfolge; du kannst
  vorziehen, entfernen und manuell jemanden hinzufügen. Walkover/Aufgabe
  erzeugen keinen Eintrag. (Automatische Zuweisung ans Feld, Ansage und
  BTP-Auscheck folgen in weiteren Schritten — siehe
  [docs/zaehltafelbediener.md](docs/zaehltafelbediener.md).)

## v0.9.162

- **Warnung, wenn eine ferne Halle offline geht.** Bisher meldete der Master
  nur, wenn sich eine ferne Halle **verbindet** (grüner Hinweis). Jetzt
  erscheint auch ein **amberfarbener Warn-Banner, wenn eine zuvor verbundene
  ferne Halle wegbricht** (z. B. nach einem PC-Wechsel oder Netzausfall) — er
  bleibt stehen, bis die Halle zurück ist oder man ihn wegklickt. So fällt ein
  Wegbrechen sofort auf, statt still zu passieren (Teil der Geräte-Übersicht
  aus [ADR 0006](adr/0006-master-identitaet-umziehen.md)).

## v0.9.161

- **Master-Identität auf einen neuen PC umziehen.** Muss der Turnier-PC
  gewechselt werden, lässt sich die Identität jetzt mitnehmen: unter Wartung →
  „Master-Identität umziehen" am alten PC **exportieren** (eine Datei mit der
  Kopplungs-Kennung + allen Einstellungen, ohne Passwörter), am neuen PC
  **importieren**. Danach bleiben alle gekoppelten Geräte — Tablets, Monitore,
  ferne Hallen — ohne Neu-Koppeln verbunden. Die Datei enthält den
  Kopplungs-Token und ist wie ein Passwort zu behandeln; es darf immer nur ein
  Master gleichzeitig laufen (Import fragt zur Sicherheit nach). Grundlage:
  [ADR 0006](adr/0006-master-identitaet-umziehen.md).

## v0.9.160

- **„In Vorbereitung"-Aufrufe erscheinen jetzt auch in BTP.** Ruft die
  Turnierleitung ein Spiel in die Vorbereitung, setzt bts-light das
  `Highlight`-Feld des Matches in BTP (wie das Original-BTS) — die Aufrufe
  sind so direkt im BTP-Planer sichtbar. Beim Ruf aufs Feld, bei Rücknahme
  oder Spielende wird die Markierung automatisch wieder entfernt. Der Abgleich
  läuft im Hintergrund und schreibt nur, wenn sich etwas geändert hat.

## v0.9.159

- **Disqualifikation aus der Turnierleitung.** Im „Ergebnis eintragen"-Dialog
  (Felderübersicht) gibt es jetzt einen Abschnitt „Disqualifikation": ein Team
  disqualifizieren, der Gegner gewinnt (BTP-ScoreStatus 3). Ein oben
  eingetippter Zwischenstand bleibt erhalten – anders als beim regulären
  Eintrag muss der Satz nicht zu Ende gespielt sein. Steht das Spiel noch auf
  einem Feld, wird es dabei freigegeben. Nutzt denselben abgesicherten
  BTP-Schreibweg (mit automatischem Nachreichen bei Verbindungsproblemen) wie
  die normale Ergebnis-Eingabe.

## v0.9.158

- **Pausenuhr verdeckt den Spielstand nicht mehr (TV).** Die Split-Flap-
  Pausenuhr (60-Sekunden-Pause, Satzpause, Behandlung) lag bisher vollflächig
  über der Anzeige. Jetzt ist sie ein kompakter, halbtransparenter **Banner
  am oberen Rand** – Satzstand und Namen bleiben darunter sichtbar.
- **TV im Leerlauf zeigt badhub.de.** Steht auf einem Feld kein Spiel, zeigt
  der Monitor weiterhin groß die Feldnummer und darunter jetzt prominent
  **badhub.de** – Orientierung in der Halle und dezente Werbung in einem.

## v0.9.157

- **Satz- und Matchball in der Felderübersicht.** Läuft an einem Feld ein
  Satz- oder Matchball, markiert die Turnierleitungs-Felderübersicht das
  betroffene Feld: gelbes Badge „Satzball", rotes pulsierendes „Matchball"
  (das Feld wird gleich frei). Das hilft beim Planen des nächsten Spiels.
  Rein informativ, nur in der bts-light-Oberfläche – die Hallen-TVs bleiben
  unverändert. Die Erkennung nutzt dasselbe Prinzip wie das Tablet
  (Führender einen Punkt vom Satzgewinn entfernt; Matchball, wenn damit der
  entscheidende Satz fällt).

## v0.9.156

- **„Zeit seit Aufruf" auf der großen Court-Übersicht (TV).** Die
  Multifeld-Anzeige (`overview.html`) zeigt jetzt je Feld, das aufgerufen
  wurde, aber noch nicht spielt, wie lange der Aufruf her ist – mit derselben
  Ampel wie die Einzelanzeige („1. Aufruf → 2. Aufruf → Letzter Aufruf", gelb/
  rot). Sobald das Spiel zählt, verschwindet der Hinweis wieder (der Satzstand
  ist dann der Status), damit das Board nicht in einer Farbwand endet. Nutzt
  den vorhandenen Aufruf-Zeitstempel; die Turnierleitung sieht so auf einen
  Blick, wo eine Partei zu lange auf sich warten lässt.

## v0.9.155

- **Gong überlappt nicht mehr das erste Wort der Ansage.** Der Aufruf-Gong
  wartet jetzt auf sein **echtes Ende** (statt auf eine feste Stoppuhr), bevor
  die Sprachausgabe einsetzt – plus eine kurze Atempause. Startet der Ton auf
  dem Ansage-Rechner minimal verzögert (kommt unter Windows vor), verschiebt
  sich der Sprechbeginn automatisch mit, statt in den Gong-Nachklang zu fallen.
  Betrifft Feld-Ansage, Freitext und die ferne-Halle-Ansage gleichermaßen.
  Das **Tablet** bleibt wie bisher ganz ohne Ton (reiner Spielzettel).

## v0.9.154

- **Zweiter und dritter Aufruf einer einzelnen Partei — jetzt auch in der
  fernen Halle.** Fehlt beim Aufruf nur eine Seite, ruft man gezielt diese
  Partei nach: „Zweiter Aufruf für …", beim nächsten Mal „Dritter und letzter
  Aufruf für …" (nur die genannten Namen, kurz gehalten). Das geht jetzt nicht
  nur an der Turnierleitung (Tab „In Vorbereitung"), sondern auch am
  **Slave-PC der fernen Halle**: dort zeigt die Ansagen-Seite unter
  „Aufgerufene Spiele" die in Vorbereitung gerufenen Spiele der eigenen Halle,
  und der Nachruf läuft **lokal auf dem Slave-Rechner** — genau da, wo die
  fehlende Partei steht. Die Aufruf-Liste schiebt der Master automatisch über
  die Cloud in die ferne Halle.

## v0.9.153

- **Ferne Halle per Telefon-Code koppeln.** Statt die lange install-ID
  abzutippen, erzeugt der Master-PC einen **8-stelligen Zahlen-Code** (im
  Setup unter „Telefon-Code"), den man der fernen Halle einfach durchsagt —
  dort eingegeben, verbindet sich der Slave automatisch mit dem Master. Der
  Code ist **1 Stunde gültig** (bequem beim Turnier-Aufbau).
- **Sprachansagen in der fernen Halle ohne eigene Azure-Einrichtung.** Ein
  Cloud-Slave übernimmt die Azure-Sprachkonfiguration automatisch vom Master
  (nur im Arbeitsspeicher); ein Hinweis-Banner zeigt, wenn stattdessen die
  Standardstimme genutzt wird.

## v0.9.152

- **Mitten im Spiel einsteigen und weiterzählen.** Findet sich erst während
  eines laufenden Spiels jemand zum Zählen, schaltet der Haken „Spiel läuft
  noch" im „Ergebnis eintragen"-Dialog den Übernahme-Modus ein: abgeschlossene
  Sätze und den aktuellen Satzstand eingeben, „Weiterzählen" führt durch die
  Aufstellung (Seite, Aufschläger, im Doppel Annehmer) — danach zählt das
  Tablet ab dem eingegebenen Stand ganz normal weiter. Die Aufschlagposition
  wird regelkonform aus dem Stand abgeleitet.

## v0.9.151

- **Endstand direkt am Tablet eintragen.** Hat niemand live am Tablet gezählt,
  lässt sich das Ergebnis jetzt am Tablet selbst eingeben: der offen sichtbare
  Knopf „Ergebnis eintragen …" öffnet einen Dialog für die Satzstände. Jeder
  Satz muss regulär zu Ende gespielt sein und es muss ein eindeutiger Sieger
  herauskommen; danach erscheint das gewohnte Match-Ende-Fenster zum
  Übermitteln. (Kampflos/Aufgabe laufen weiter über „Match beenden".)

## v0.9.150

- **Schnelleres Zählen am Tablet.** Der Punkt zählt jetzt beim Berühren der
  Fläche (statt erst beim Loslassen) – die Zähltafel reagiert spürbar direkter.
  Doppel-Auslösungen (langes Drücken, zwei Finger) sind abgesichert, der
  Doppel-Tap-Schutz bleibt.
- **Ergebnis aus der Turnierleitung eintragen.** Wurde ein Spiel nicht am
  Tablet abgeschlossen (z. B. vergessen oder Verbindungsabbruch), kann die
  Turnierleitung es jetzt selbst finalisieren: in der Spielübersicht auf einem
  belegten Feld „Ergebnis" wählen, Satzstände bestätigen/eintippen – das
  Ergebnis geht nach BTP, das Feld wird freigegeben. Der aktuelle Stand ist
  vorbelegt; jeder Satz muss regulär zu Ende gespielt sein (Kampflos/Aufgabe
  laufen weiter über den Aufgabe-Dialog am Tablet).

## v0.9.149

- **Tablet-Spielzettel: helles Design und größere Schrift (Tilo-Feedback).**
  Die Zähloberfläche ist jetzt hell statt dunkel – so bleibt sie auch bei
  niedriger Display-Helligkeit gut lesbar (schont den Akku, weil niemand mehr
  hochdrehen muss) und ist ohne Lesebrille besser zu erkennen. Satzstand,
  Spielernamen und Bedientexte durchgängig größer; das Spielfeld mit dem
  Aufschläger-Punkt bleibt gut sichtbar. Die Optik orientiert sich am
  erprobten Umpire-Panel (hell, kräftige Team-Farben).
- **Feldnummer prominent, auch vor Spielstart.** Solange dem Tablet kein
  Spiel zugewiesen ist, steht die Feldnummer jetzt groß und zentral auf dem
  Bildschirm – beim Verteilen der Tablets ist damit sofort erkennbar, welches
  Gerät an welchem Feld hängt. Auch im laufenden Spiel ist die Feldnummer in
  der Kopfzeile deutlicher.

## v0.9.148

- **Stabilitäts-Release nach dem Zwei-Hallen-Turnier (Cluster A):** alle fünf
  Befunde aus der Log-Auswertung des Turnier-Wochenendes behoben.
- **BTP-Aussetzer lösen keinen Massen-Reset mehr aus.** Liefert BTP einen
  Abruf lang einen leeren Turnier-Stand (beim Turnier 2× passiert: alle Felder
  freigegeben, Ticker leer), wird er verworfen und erst nach Bestätigung im
  Folge-Abruf übernommen; das Dashboard zeigt eine orangene Warnung.
- **Altes Ergebnis erscheint nicht mehr unter neuem Spiel.** Punktestand und
  Spielzustand tragen jetzt die Match-Kennung — ein nach Funkloch/Schlafmodus
  im alten Spiel hängendes Tablet kann die Anzeige des Felds nicht mehr mit
  dem alten Stand überschreiben (in App **und** Cloud-Relay geprüft).
- **Toter Master blockiert die Cloud-Halle nicht mehr.** Nach einem
  Netzwechsel hielt eine tote Verbindung den Cloud-Zugang bis zu 17 Minuten —
  jetzt wird sie nach 15 Sekunden Stille abgelöst (Relay-seitig bereits aktiv).
- **Liegengebliebene Ergebnisse werden automatisch nachgereicht.** Schlägt das
  Schreiben eines Ergebnisses nach BTP fehl, versucht es die App alle 30 s
  erneut — mit Schutzregeln: manuell nachgetragene Ergebnisse werden nie
  überschrieben, Spieler werden nur binnen 5 Minuten nach Spielende
  ausgecheckt.
- **Betrieb:** Empfehlung „Bildschirm-Schlaf am Tablet aus" (140
  Schlaf-Reconnects an einem Turniertag) und öffentlicher DNS (1.1.1.1) für
  den Turnier-PC in der Doku; Ergebnis-Logzeilen zeigen wieder immer den
  Feldnamen.

## v0.9.147

- **BTP bekommt Feld, Spieldauer und Spielende (Tilo-Feedback 18.07.2026).** Beim
  Tablet-Ergebnis behält das Match jetzt seine **echte CourtID** (vorher `0` → die Feld-Info
  verschwand in BTP; die Freigabe übernimmt allein der Courts-Block), die **`Duration`** wird
  aus dem Aufruf-Zeitstempel in ganzen Minuten berechnet (vorher immer 0), und je Spieler wird
  das **Spielende** gesetzt: `LastTimeOnCourt` (lokale Uhrzeit) + `CheckedIn: false` — Tilos
  Original-Mechanismus, die Spieler sind damit sofort wieder einplanbar.
  Details: [btp_protocol.md](btp_protocol.md).
- **Tablet-Reconnect verliert keine Punkte mehr (Turnier-Befund 18.07.2026).** Zwei Ursachen
  behoben: (1) Jedes Tablet sendet jetzt eine **persistente Geräte-Kennung** — meldet sich
  dasselbe Gerät nach einem Netz-Aussetzer zurück, löst es seine tote Session nahtlos ab statt
  fälschlich „ein anderes Tablet hat übernommen" zu sehen (LAN + Cloud). (2) Eine
  **Stand-Revision** im gespeicherten Spielstand sorgt beim Reconnect für „**neuer gewinnt**":
  Der während des Aussetzers veraltete Server-Stand überbügelt nicht mehr die offline
  weitergezählten Punkte; das Tablet behält seinen Stand und der Liveticker zieht nach.
  Cloud-Tablets brauchen dafür den Relay-Deploy + einmal Seite neu laden.
  Details: [tablet.md](tablet.md), [cloud-relay.md](cloud-relay.md).

## v0.9.146

- **Ferne Halle: Tablets & TVs über die Slave-IP — ohne Extra-Rechner.** Der Cloud-Ansage-Slave
  betreibt jetzt selbst eine **Brücke** auf `:8088`: Tilos Court-Monitor-Pis finden den Slave-PC
  per Subnetz-Scan und werden auf den Court-Monitor des Masters umgeleitet (die separate
  Notbrücke vom Turnier entfällt). Zusätzlich gibt es **`Slave-IP/felder`** als Feld-Auswahlseite
  fürs Tablet — genau wie in der Master-Halle; jedes Feld öffnet die Cloud-Tablet-Seite des
  Masters. Der Slave meldet sich zudem per mDNS als `bts-light.local`. Ergebnisse fließen
  unverändert direkt über die Cloud ins Master-BTP (Weg A). Details: [multi-hall.md](multi-hall.md).

## v0.9.145

- **TV-Anzeige: Spielernamen deutlich größer.** Auf der Einzelfeld-Anzeige (Court-Monitor)
  waren die Namen aus Hallendistanz zu klein (Turnier-Feedback): Nachname jetzt 13 statt
  7 vmin (Doppel 8 statt 5.4), Vorname entsprechend; der laufende Satzstand gibt dafür
  etwas ab (13 statt 15 vmin). Erreicht Cloud-TVs mit dem Relay-Deploy, LAN-Monitore mit
  diesem Release.
- **Ansage nennt jetzt die Klasse: „Herreneinzel A".** Direkt hinter der Disziplin wird das
  Klassen-Kürzel (A, B, C, … / U15 …) mitangesagt — auf Master, Cloud-Slave und bei
  Vorbereitungs-Aufrufen. Es wird aus dem BTP-Event-Namen (auch in der Gruppenphase) bzw.
  dem Draw-Namen („HE A") extrahiert; **Gruppen-Namen werden nie angesagt**. Ohne
  erkennbares Kürzel bleibt die Ansage unverändert.
- **BTP beendet Spiele wieder automatisch (Regression seit v0.9.103).** Tablet-Ergebnisse
  kamen zwar in BTP an, aber das Spiel blieb dort offen — Sieger musste je Match manuell
  gewählt und gespeichert werden (Live-Befund Zwei-Hallen-Turnier 17.07.2026). Ursache:
  v0.9.103 hatte das `Status`-Feld nicht nur aus der Feldzuweisung (dort richtig), sondern
  versehentlich auch aus dem **Ergebnis**-`SENDUPDATE` entfernt. `Status` steht wieder im
  Ergebnis (wie im Original-BTS); zusätzlich werden Ergebnis und Feldfreigabe jetzt in
  **einem** Request geschrieben — der frühere zweite „nackte" Freigabe-Request konnte das
  Ergebnis wieder entwerten. *(Vor dem Release am echten BTP gegenprüfen: Spiel schließt
  automatisch, Feld wird frei, Spieler-Check-in bleibt bei Feldzuweisungen unangetastet.)*

## v0.9.144

- **Tablets & TVs in der fernen Halle (Weg A / Direkt-Cloud).** Ein Zwei-Hallen-Turnier,
  bei dem **beide** Hallen Tablets **und** TVs haben, aber die Turnierleitung/Feldvergabe nur in
  Halle A sitzt, geht jetzt ohne Telefon: Die Geräte der fernen Halle verbinden sich **direkt über
  die Cloud** mit dem Master; die Ergebnisse fließen zurück ins **Master-BTP**. Der Slave-PC sagt
  weiterhin nur an. Auf dem **Dashboard** des Slaves erscheint neu **„Geräte dieser Halle
  anschließen"** — zuerst die **Hallen-Auswahl** (der Cloud-Slave hat kein BTP und bekommt die
  Hallennamen jetzt über die Cloud), danach je Feld ein scannbarer **Tablet-QR** und der
  **Monitor-Link** für den TV. Die gewählte Halle steuert zugleich die Ansage.
- **Warnung „sagt alle Hallen an".** Der **Master** warnt jetzt deutlich auf dem Dashboard, wenn bei
  einem Mehr-Hallen-Turnier keine Ansage-Halle gewählt ist (sonst sagt er auch die Spiele der fernen
  Halle mit an). *(Voraussetzung Rollout: aktualisierter Relay auf badhub — neues `hall`-Feld in der
  Feldliste.)* Architektur-Entscheid + Betriebs-Voraussetzungen: [ADR 0002](adr/0002-ferne-halle-direkt-cloud-geraete.md).

## v0.9.143

- **Master/Slave-Einrichtungshilfe (zwei Hallen über Cloud).** In den Einstellungen führt ein
  Schritt-für-Schritt-Assistent durch die Cloud-Kopplung: Der **Master** zeigt seinen
  **Kopplungs-Code** (mit „Kopieren"); die **ferne Halle** schaltet **„Ansage-Slave-Modus"** ein, trägt
  den Code ein und wählt ihre Halle. Der Slave-Schalter ist **immer in den Einstellungen** verfügbar —
  eine ferne Halle hat kein BTP und kann ein Mehr-Hallen-Turnier nicht selbst erkennen.
- **„Ferne Halle online?" in der Kopfzeile.** Neben dem Internet-Status zeigt der Master jetzt, ob die
  ferne Halle (Cloud-Ansage-Slave) verbunden ist (grün/rot je Halle). Fällt dort kurz das Internet aus,
  springt die Anzeige auf rot und nach dem Reconnect automatisch zurück auf grün.

## v0.9.142

- **Mehr-Hallen über Cloud — Ansage in der fernen Halle (B1a).** Sind die Hallen **nicht im selben
  Netz** (km entfernt, getrennte LTE-Router), kann ein zweiter Rechner als **Cloud-Ansage-Slave** laufen:
  Er holt die Matches **seiner** Halle + Freitext-Ansagen über den Cloud-Relay vom Master (statt aus BTP)
  und sagt sie lokal an. Einrichtung: im **Ansage-Slave-Modus** den **Kopplungs-Code des Masters**
  eintragen (der Code steht beim Master in den Einstellungen). Leer = klassischer LAN-Slave wie bisher.
  *(Voraussetzung: aktualisierter Relay auf badhub.)*

## v0.9.141

- **Geräte-Abdeckung auf dem Dashboard.** Zwei neue Balken zeigen auf einen Blick, ob jedes Feld
  versorgt ist: **Tablets X/Y Felder** und **Monitore (TV) X/Y Felder** (Einzel- + Kombi-Anzeige;
  mit Hinweis „N in Kombi" und „M offline"). Voll = grün, unvollständig = gelb. So sieht man sofort,
  welchem Feld noch ein Tablet oder TV fehlt.

## v0.9.140

- **Manuelle Sprach-Korrektur je Name.** In der Aussprache-Tabelle lässt sich pro Eintrag die
  **Sprache erzwingen** (Auto / Deutsch / Chinesisch / Vietnamesisch / Spanisch / Französisch /
  Polnisch / Türkisch / Malaiisch / Indisch), falls die automatische Erkennung mal danebenliegt.
  „Deutsch" erzwingt den deutschen Default (kein `<lang>`). Vorrang im Azure-Pfad:
  Sprach-Override → kuratiertes IPA → automatische `<lang>`-Erkennung.

## v0.9.139

- **Mehr Sprachen nativ (Azure `<lang>`).** Die Namens-Spracherkennung deckt jetzt neben
  Chinesisch/Vietnamesisch auch **Spanisch, Französisch, Polnisch, Türkisch, Malaiisch und
  indische Namen** ab (kuratierte Namenslisten, ~2.600 Einträge, mitgeliefert). Bei aktiver
  Azure-Stimme wird jeder erkannte Name in seiner Sprache nativ gesprochen
  (`<lang xml:lang="…">`). **Mehrdeutige Namen bleiben deutsch** (kein Raten). Wenig Datenlast,
  kein Netz-Lookup. Reihenfolge weiter: kuratiertes IPA → `<lang>` → deutsch.

## v0.9.138

- **Präzise Aussprache über IPA (Azure).** Das gemeinsame Wörterbuch trägt jetzt zusätzlich IPA-Phoneme.
  Ist die hochwertige Azure-Stimme aktiv, spricht sie Namen über inline `<phoneme alphabet="ipa">` exakt
  aus (z. B. „Wang" → ˈvaŋ) — gespeist aus einem kuratierten Lexikon (Start: ~765 Namen de-DE). Der
  Offline-/Web-Speech-Pfad nutzt weiter die `say`-Lautschrift. Vorrang unverändert: eigene > Community > Basis.

## v0.9.137

- **Gemeinsames Aussprache-Wörterbuch (Community).** bts-light lädt jetzt ein zentrales, von allen
  Nutzern gepflegtes Aussprache-Wörterbuch von badhub (beim Start + alle 3 h) und **cached es offline**
  für den LAN-Hallenbetrieb. So sprechen fremdsprachige Namen über alle Turniere hinweg korrekt, ohne dass
  jeder sie selbst pflegen muss. Priorität: eigene Korrekturen > Community > mitgeliefertes Basis-Wörterbuch.
- **Eigene Korrekturen teilen (opt-in).** Schalter „Meine Korrekturen mit der Community teilen" in den
  Ansage-Einstellungen — beim Speichern werden die eigenen Einträge zur gemeinsamen Datenbank beigetragen.

## v0.9.136

- **Freitext-Gong klar unterscheidbar.** Der Gong für Freitext-/Info-Ansagen ist jetzt ein heller,
  dreitöniger perlender Dreiklang (C-Dur aufsteigend, weicher Triangle-Klang) statt nur derselben zwei
  Töne wie der Spielaufruf in umgekehrter Reihenfolge. Der **Spielaufruf** bleibt der tiefe, zweitönige
  absteigende Gong — beide sind nun auf Anhieb auseinanderzuhalten.

## v0.9.135

- **Verlauf der letzten 10 Ansagen + erneut abspielen.** Auf der Ansagen-Seite werden die zuletzt
  **manuell** ausgelösten Ansagen (Freitext + manuelle Feld-Ansage) protokolliert — jede lässt sich mit
  einem Klick **erneut abspielen**. Automatische Spielaufrufe erscheinen nicht im Verlauf.
- **Gespeicherte Ansage-Blöcke.** Wiederkehrende Ansagen (z. B. „Siegerehrung in 10 Minuten") lassen sich
  per **„Als Block speichern"** ablegen und jederzeit per Knopfdruck ansagen (Halle wählbar, Master →
  Slaves), ins Textfeld laden oder löschen.
- **Azure-Stimme aktiv → Standard-Stimme ausgeblendet.** Ist die hochwertige Azure-Stimme an, ist die
  Standard-Stimmenauswahl deaktiviert (sie hätte keinen Effekt) — der Offline-/Fehler-Fallback greift
  weiterhin automatisch.

## v0.9.134

- **Startseite ist jetzt ein Turnier-Dashboard.** Die Status-Seite zeigt oben den **Turniernamen** und
  Kennzahlen-Kacheln (**Konkurrenzen, Spieler, Spiele, Felder, Laufend, Hallen**) sowie einen
  **Fortschrittsbalken** „Abgeschlossene Spiele X/Y" — Überblick über das ganze Turnier auf einen Blick
  (sobald der Liveticker läuft).
- **Ansage-Halle direkt auf dem Dashboard.** Bei einem Mehr-Hallen-Turnier lässt sich „Dieser PC sagt an:
  alle/nur Halle X" direkt auf der Startseite umstellen — **wird sofort gespeichert**, kein Scrollen ans
  Ende der Einstellungen mehr.
- **Wartung als eigener Menüpunkt.** Update-Prüfung, Logs und Versionsanzeige sind vom Dashboard in den
  neuen Menüpunkt **„Wartung"** (unter Einstellungen) gewandert.

## v0.9.133

- **Ansage-Einstellungen jetzt auf der Seite „Ansagen".** Alle Detail-Einstellungen (Sprache, Stimmen,
  Tempo, Gong, Aussprache-Korrekturen, **Azure**, Halle) sind von den Einstellungen auf die **Ansagen**-
  Seite gewandert (Abschnitt „Ansage-Einstellungen" mit eigenem Speichern). In den **Einstellungen** gibt
  es für Ansagen nur noch den **An/Aus-Schalter**.
- **Eigener Gong für Freitext-Ansagen.** Freitext-Ansagen nutzen jetzt einen **aufsteigenden** Gong
  (statt des absteigenden Spielaufruf-Gongs) — so hört man sofort, dass es **kein Spielaufruf** ist.

## v0.9.132

- **Spielübersicht tabellarisch (BTS-Stil).** Oben die Felder, darunter zwei Tabellen: **Nicht zugewiesene
  Spiele** (per Drag&Drop oder Klick aufs Feld vergeben; mit Spalten #, Spiel = Zeit/Klasse/Runde,
  Spieler, **Halle** – die durch die Disziplin→Halle-Regel vorgegebene Halle wird angezeigt) und
  **Abgeschlossene Spiele** (Feld, #, Spiel, Spieler mit fett markiertem Sieger, Schiedsrichter, Ergebnis
  = Sätze). Neuer Befehl `finished_matches`. Die **Schiedsrichter**-Spalte zeigt vorerst den
  **Tabletbediener** (bei laufenden Feldern; je abgeschlossenem Spiel folgt der echte Schiedsrichter mit
  dem späteren Schiri-Modul).

## v0.9.131

- **Freitext-Ansage.** Auf der Seite „Ansagen" gibt es ein Textfeld: Text eintippen, Halle wählen
  (oder „alle Hallen") → wird angesagt (Gong + Stimme wie eingestellt, Azure falls aktiv). Der **Master**
  legt den Text ab; **Slaves** holen ihn vom Master und sagen ihre Halle an — so kommt eine Freitext-
  Ansage „für Halle B" auch dorthin, ohne Audio über die Leitung (nur der kurze Text).
- **Ansage-Einstellungen gebündelt.** Der Einstellungs-Abschnitt heißt jetzt „Ansagen" und ist EIN
  Modul: ein Schalter aktiviert/deaktiviert alles (auch Freitext); darunter liegen Sprache, Stimmen,
  Tempo, Gong, Halle, Aussprache-Korrekturen **und Azure**.

## v0.9.130

- **Ansage-Slave-Modus (Mehr-Hallen, Phase 2).** Neuer Schalter „Ansage-Slave-Modus": macht aus einem
  zweiten bts-light-Rechner einen reinen **Ansage-Rechner** für die andere Halle. Er liest nur BTP und
  sagt die unter „Sprachansagen" gewählte Halle **selbst** an (eigene Azure-Stimme, kein Audio über die
  Leitung) — **kein** Liveticker-Push, **keine** Auto-Feldvergabe, **kein** Tablet-Server/mDNS/Relay.
  Damit kollidiert er nicht mit dem Master. Es gibt genau **einen Master** (mit der BTP-Steuerung);
  beliebig viele Slaves dürfen mitlaufen, jeder für seine Halle. Voraussetzung: der Slave-Rechner
  erreicht den BTP-Rechner im selben Netz (LAN/WLAN).

## v0.9.129

- **Mehr-Hallen: Disziplinen je Halle (Vergabe-Constraint, Phase 1b).** Neue Einstellung „Disziplinen je
  Halle" (bei ≥2 Hallen): lege fest, in welcher Halle eine Disziplin/Klasse gespielt wird. Spiele dürfen
  dann **nur in ihre Halle** vergeben werden — **manuell wie automatisch** (Hard-Block). Zwei Ebenen:
  „Alle HE" als **Kategorie-Standard**, einzelne Auslosungen (z. B. „HE A") **überschreiben** ihn (z. B.
  HE A/B in Halle 1, HE C/D in Halle 2). Ohne Eintrag: keine Einschränkung. In der Spielübersicht werden
  nicht erlaubte Felder fürs gewählte Spiel ausgegraut; eine Vergabe dorthin wird mit Hinweis abgewiesen.

## v0.9.128

- **Mehr-Hallen: Ansagen je Halle (Phase 1).** Neue Einstellung „Ansagen nur für Halle X" (Sprachansagen).
  Ist sie gesetzt, sagt dieser PC **nur Spiele dieser Halle** an — so hört in einem 2-Hallen-Setup jede
  Halle nur ihre eigenen Ansagen (z. B. zwei eigenständige Steuer-PCs, je Halle einer). Leer = alle Hallen
  (Einzelhallen-Turniere unverändert). Sobald BTP ≥2 Hallen meldet, erscheint auf der Status-Seite eine
  **Infobox**, die direkt zur Einstellung führt. Fundament für das Ansage-Gerät (Slave) in Phase 2/3.

## v0.9.127

- **Vereinslogos auf einheitlichem weißen Chip.** Logos kommen mit sehr unterschiedlichen Hintergründen
  (oft weißes JPG, manchmal transparentes PNG) — als rohe Rechtecke auf dunklem Grund wirkte das unruhig.
  Jetzt sitzt jedes Logo auf einem einheitlichen weißen, abgerundeten, quadratischen Chip
  (`object-fit:contain`) → konsistentes, ruhiges Bild unabhängig von der Quelle.

## v0.9.126

- **Vereinslogos jetzt verbandsübergreifend.** Umgestellt vom verbands-/geogebundenen `clubfinder` auf den
  neuen öffentlichen `GET /api/v1/club-logos` (alle Landesverbände in einem Aufruf). Damit bekommen auch
  **Teilnehmer aus anderen LVs** ihr Logo — wichtig bei überregionalen Turnieren. Kein `t=`-Slug mehr
  nötig (funktioniert, sobald die badhub-URL gesetzt ist).

## v0.9.125

- **Vereinslogos: richtiger (key-freier) Badhub-Endpoint.** Der zuvor genutzte
  `/api/v1/federations/{slug}/clubs` verlangt einen API-Key (→ 401, keine Logos). Umgestellt auf den
  öffentlichen `GET /api/v1/clubfinder?fed={slug}&limit=200`, der Vereinsname + `logo_url` ohne Key
  liefert. Damit erscheinen die Logos jetzt tatsächlich.
- **Vereinslogos größer** dargestellt (≈1.8× der Vereins-Schrift), damit sie gut erkennbar sind.

## v0.9.124

- **Vereinslogos auf dem Sieger-Monitor.** Neben dem Vereinsnamen erscheint jetzt — sofern vorhanden —
  das **Vereinslogo aus Badhub**. Der Turnier-PC holt einmalig die Vereinsliste des Verbands
  (`/api/v1/federations/{slug}/clubs`, Slug aus der `live_url`), matcht den BTP-Vereinsnamen (exakt, mit
  konservativer Locker-Variante ohne Ortszusatz) und liefert das Logo über einen lokalen Endpoint
  `/info/club-logo` aus — funktioniert damit auch auf reinen LAN-TVs ohne eigenes Internet. **Gibt es
  kein Logo** (kein Treffer, Verein ohne Logo, oder offline) → es wird **gar kein Logo** angezeigt, nur
  der Name. Logos werden gecacht; Bild-Abruf ist auf die badhub-Origin beschränkt (SSRF-sicher).

## v0.9.123

- **Sieger-Monitor: Header + Footer wirklich randlos über die volle Breite.** Header- und Footer-Leiste
  bekommen zusätzlich `align-self: stretch` + `width: 100%` + `box-sizing: border-box` — damit spannen
  sie sicher über die gesamte Breite (kein zentrierter Kasten mehr), unabhängig von der Flex-Ausrichtung.

## v0.9.122

- **Einzel-Monitore: Namen einzeilig + Verein größer.** Im Einzel-Modus steht der ganze Name jetzt in
  EINER Zeile (Vorname + Nachname) und wird per `fitSolo()` über die volle Breite gezogen — nutzt den
  Platz maximal. Der Verein ist deutlich größer (5.5vmin) und etwas heller.
- **Footer + Header über die volle Breite.** Layout auf Flex-Spalte umgestellt (wie `overview.html`):
  Header oben, `main` füllt den Rest, Footer unten — alle randlos über die gesamte Breite statt als
  zentrierter Kasten.

## v0.9.121

- **Siegerehrung als eigener Menüpunkt.** Die Disziplin-Steuerung der Siegerehrung ist von „Monitore"
  in einen eigenen Menüpunkt **„Siegerehrung"** (Pokal-Icon) gewandert — übersichtlicher getrennt. Die
  TV-Zuweisung („ganzes Podium" / „nur Platz 1/2/3") bleibt unter „Monitore".
- **Einzel-Monitore nutzen die volle Breite.** Statt fixer `vmin`-Schriftgrößen skaliert `fitSolo()` die
  Namen nach dem Layout dynamisch auf ~94 % der Bildschirmbreite (kurze Namen durch die Höhe begrenzt,
  lange schrumpfen exakt auf die Breite). Damit sind die Namen auf den Einzel-TVs deutlich größer und
  besser lesbar; bei zwei dritten Plätzen wird automatisch passend herunterskaliert. Re-Fit bei
  Fenster-/Bildschirmänderung.

## v0.9.120

- **Sieger-Einzel-TVs: bessere Darstellung + Footer-Fix.** Im Solo-Modus (`?only=1|2|3`) wird die
  Disziplin-Leiste (Footer) nicht mehr vom Inhalt überlappt/halb abgeschnitten — der Einzel-Bereich
  bekommt `overflow:hidden`, sodass der Footer immer voll sichtbar bleibt. Die Medaille ist kleiner
  (14vmin statt 22) und damit weniger top-lastig; dafür sind die Namen größer (Einzel 13vmin, Doppel
  8vmin). **Namen werden im Einzel-Modus ausgeschrieben** (kein Mittelnamen-Kürzen, da ein TV nur einen
  Platz zeigt → viel Platz). Der Sonderfall „zwei dritte Plätze auf einem TV" (`?only=3` ohne Spiel um
  Platz 3) skaliert automatisch kompakter (`multi`-Modus), damit beide Paare samt Footer sicher passen.
- **Footer zeigt Turniername + Disziplin.** Die Disziplin-Leiste hat jetzt etwas mehr Platz (16vh) und
  zwei Zeilen: oben klein/gedämpft der **Turniername**, darunter groß/gelb die **Disziplin** (z. B.
  „MD U17 C"). Gilt für Voll-Podest und Einzel-TVs. Der Turniername kommt aus dem BTP-Snapshot
  (`/info/winners/state` liefert ihn jetzt mit).

## v0.9.119

- **Sieger-Einzel-TVs (ein Platz pro Monitor) auch zweizeilig + größer.** Der Solo-Modus (`?only=1|2|3`,
  drei TVs vor dem Podest) nutzt jetzt dieselbe Vorname-/Nachname-Darstellung wie das Voll-Podest und ist
  deutlich größer (Einzel 12vmin, Doppel 7.5vmin) — optimal lesbar, da ein TV nur einen Platz zeigt.

## v0.9.118

- **Sieger-Monitor: zweizeilige Namen (Vorname / Nachname) + Mittelnamen gekürzt.** Statt eines langen,
  krumm umbrechenden Namens steht jetzt der **Vorname** (kleiner) über dem **Nachnamen** (groß) — das
  erlaubt eine größere, ruhigere Darstellung, gerade bei Doppeln. Mehrere Vornamen werden gekürzt
  („Melina Sabrina" → „Melina S."). Mehrteilige Nachnamen bleiben korrekt (BTP `Firstname`/`Lastname`
  werden dafür getrennt mitgeschickt; z. B. „Nguyen Duc" bleibt zusammen). Doppel etwas kompakter,
  damit die vier Zeilen passen.

## v0.9.117

- **Sieger-Monitor: Podest nutzt die volle Breite + noch größer.** Säulen breiter (31vw statt 26),
  weniger Seitenrand (1.5vw statt 5) und größere Schrift/Medaillen/Podest-Zahlen (Namen 7/5.6/5vmin,
  Zahlen 9vmin) — füllt den Bildschirm und ist aus der Distanz noch besser lesbar.

## v0.9.116

- **Sieger-Monitor: größere Namen.** Auf dem Voll-Podest sind die Spielernamen (und Vereine) jetzt
  deutlich größer (Gold 6vmin, Silber 4.8, Bronze 4.6) — bessere Lesbarkeit aus der Distanz/fürs Publikum.

## v0.9.115

- **Fix Sieger-Monitor: kein Flackern/„ständiger Reload" mehr.** Die Podium-Anzeige (`winners.html`) baute
  bei jedem 2-s-Poll den ganzen Bildschirm neu auf, auch wenn sich nichts geändert hat → sichtbares
  Flackern auf dem TV. Jetzt wird nur noch bei **tatsächlicher Änderung** neu gezeichnet (Signatur-Vergleich).
- **Fix Sieger-Steuerliste: stabile Reihenfolge.** Die Disziplinen kamen aus einer HashMap und wurden nur
  nach `finished_at` sortiert (das BTP nicht liefert → immer leer) → die Liste „wackelte" bei jedem Poll.
  Jetzt deterministisch nach `draw_id` sortiert.

## v0.9.114

- **Sieger-Monitor / Siegerehrung.** Neue Info-Anzeige, die das **Podium (1./2./3.) mit Verein** einer
  ausgespielten Disziplin zeigt — als klassisches Siegerpodest (Silber–Gold–Bronze), Disziplinname groß
  im Footer (gut für Fotos). **Gesteuert aus bts-light** (Seite *Court-Monitore → Siegerehrung*): der
  Operator wählt live, welche Disziplin erscheint — **keine Rotation**. Sieger = Gewinner des K.o.-Finals
  (Gruppen sind nur Qualifikation); ist „Spiel um Platz 3" nicht ausgetragen, werden **beide
  Halbfinal-Verlierer** als 3. Platz gezeigt.
- **Drei-Monitor-Aufbau möglich:** je ein TV vor Platz 1/2/3 (`?only=1|2|3`), oder ganzes Podium auf einem
  Bildschirm. Im Pi-Launcher und in der Geräte-Zuweisung wählbar. Verein wird neu aus BTP gelesen
  (`Player.ClubID` → Vereinsname).
- **Fix:** BTP-Matches mit `Winner=0` („noch kein Sieger") gelten nicht mehr fälschlich als beendet.

## v0.9.113

- **Fix Spieler-Status rot/gelb nach Spielende.** Ein gerade beendetes Spiel ließ beim Belegen eines
  anderen Felds fälschlich freie Spieler als „aktiv" (rot) erscheinen. Behoben und mit Regressions-Tests
  abgesichert.

## v0.9.112

- **Hochwertige Ansage über Azure Neural TTS (opt-in).** Statt der lokalen Stimme kann die ganze Ansage
  von einer **neuronalen Azure-Stimme** gesprochen werden, die asiatische/internationale Namen **nativ**
  ausspricht (SSML-Sprachtag pro Name via `detectNameLang` → zh-CN/vi-VN). Stimme wählbar
  (Seraphina/Florian, mehrsprachig). Einrichtung in *Einstellungen → Ansagen → „Hochwertige Stimme über
  Azure"* (Region + Key + Stimme).
- **Robust:** Key bleibt im Backend (Rust-Command `azure_tts_speak`), Ergebnis wird je Ansage **gecacht**
  (kein Netz/Geld bei Wiederholung), und bei Fehler/offline greift **automatisch die lokale
  Web-Speech-Ansage** als Fallback — nie stumm. Braucht Internet in der Halle.

## v0.9.111

- **Aussprache: regelbasierte Umschrift für chinesische & vietnamesische Namen.** Auch NICHT im
  Wörterbuch gelistete Namen werden jetzt besser gelesen: eine Engine (`src/io/transliterate.ts`)
  schreibt Pinyin (zh→dsch, x→sch, q→tsch, apikales i→i, j/q/x+u→ü …) und Vietnamesisch (tr→tsch,
  th→t, ph→f, kh→ch, nh→nj, Endung -c→k …) in deutsche Lautschrift um. Beispiele: „Zhang Zhixin"→
  „Dschang Dschi-schin", „Xu Yinsong"→„Schü In-ssong", „Pham Thi Hong Thu"→„Fam Ti Hong Tu".
- **Sicher:** greift NUR bei Namen, die per **markantem chinesischem/vietnamesischem Nachnamen** erkannt
  werden (deutsche/andere Namen bleiben unverändert). Reihenfolge je Wort: Wörterbuch/Tabelle → Engine →
  unverändert. Über denselben An/Aus-Schalter steuerbar.
- **Ehrliche Grenze:** Konsonanten sitzen zuverlässig; Vokale/Töne/Dialekt (z. B. südvietnamesisch,
  taiwanesisches Wade-Giles) bleiben Näherung — Feinschliff über die Nutzer-Tabelle (Vorrang).

## v0.9.110

- **Aussprache-Basis-Wörterbuch erweitert (Vornamen + mehr).** Zusätzlich zu den Nachnamen jetzt
  gängige **internationale Vornamen** (vietnamesisch, chinesisch, indisch, türkisch), die eine deutsche
  Stimme falsch liest (z. B. „Duc"→Dück, „Quang"→Kwang, „Can"→Dschan, „Arjun"→Ardschun) + Çoban→Tschoban.
  Vornamen werden ja mitgesprochen (BTP liefert „Vorname Nachname"). Insgesamt nun 130 Einträge.
  Hinweis: Die häufigsten Vornamen in den Ligen sind deutsch (werden korrekt gelesen); fremdsprachige
  Vornamen sind ein Long-Tail — abgedeckt sind die gängigen, Spezialfälle über die Nutzer-Tabelle.

## v0.9.109

- **K.-o.-Runde in der Feld-Ansage (ab Viertelfinale).** Vor der Paarung wird jetzt die Runde
  mitangesagt — **Viertelfinale, Halbfinale, Finale, Spiel um Platz 3** (z. B. „Feld 2. Herrendoppel.
  Halbfinale. … gegen …"). Frühere Runden, Gruppen und das Achtelfinale werden **nicht** angesagt.
  Erkennung aus der BTP-Runde (`RoundName`), robust gegen Schreibweisen (VF/HF/Finale, Voll-Namen,
  de/en). Die rohe Runde wird dafür als `CourtOverview.round_name` durchgereicht.

## v0.9.108

- **Aussprache: mitgeliefertes Basis-Wörterbuch + An/Aus-Schalter.** Häufige internationale Nachnamen
  (abgeleitet aus den häufigsten Namen der Badhub-Spieler-DB; VN/CN/IN/FR/ES/TR/PL) werden jetzt
  **automatisch** korrekt(er) ausgesprochen — ohne Pflege. Eigene Einträge in der Tabelle haben
  **Vorrang**. Neuer Schalter „Aussprache-Korrekturen anwenden" (Default an) schaltet alles ab/an.
- **Robusteres Matching (diakritik-/sonderzeichen-unabhängig).** „Nguyên"/„Nguyen", „Yıldız"/„Yildiz",
  „García"/„Garcia" treffen denselben Eintrag (NFD-Faltung + ı/ø/ł/đ). Der „Häufige Namen laden"-Knopf
  entfällt (das Basis-Wörterbuch wirkt automatisch).
- Ehrlich: Die Lautschrift sind **Näherungen** (keine verifizierte Aussprache-DB) — gut für häufige
  Namen, per ▶-Test und eigener Tabelle nachjustierbar.

## v0.9.107

- **Aussprache-Korrekturen für die Ansage.** Spricht die Stimme einen Namen falsch, lässt sich pro
  **Name oder Namensteil** eine **Ersatz-Schreibweise** hinterlegen (z. B. „Nguyen" → „Nujen",
  „Lefebvre" → „Löfäwr"). Ein Nachname reicht einmal und wirkt für alle Spieler:innen mit diesem Namen.
  Pflege im Setup → *Ansagen* → *Aussprache-Korrekturen*, mit ▶-Test je Zeile und Knopf
  **„Häufige Namen laden"** — Startliste gängiger Nachnamen vieler Herkünfte (vietnamesisch, chinesisch,
  indisch, französisch, spanisch, türkisch, polnisch) mit deutscher Lautschrift. Läuft offline;
  keine zusätzliche Ansage-Sprache, nur korrektere Aussprache.

## v0.9.106

- **Relay-Log persistent + ohne Sonderrechte lesbar.** Der Cloud-Relay schreibt sein Log jetzt
  zusätzlich in eine **täglich rotierende Datei** unter `storage/relay-logs/bts-relay.log.YYYY-MM-DD`
  (Pfad per `RELAY_LOG_DIR` in der systemd-Unit). Der `badhub`-User liest sie direkt per SFTP/SSH —
  kein journalctl-Recht nötig. Loglevel auf INFO begrenzt (kein Verbindungs-Spam).
- **Relay: StateRestore-Diagnose.** Beim (Neu-)Verbinden/Übernehmen eines Tablets protokolliert der
  Relay explizit, ob ein gespeicherter Spielstand wiederhergestellt wurde oder das Feld bei 0:0 startet —
  genau die offene Frage vom 14.06. (Ersatz-Tablet sprang auf 0:0).
- **Tablet crash-fest geloggt.** Unbehandelte JS-Fehler (`window.onerror`) und Promise-Rejections landen
  jetzt im Tablet-Log und werden sofort + beim nächsten Boot hochgeladen (Buffer von 300 auf 500 erhöht).
- **Court-Monitore loggen.** combo/overview/monitor erfassen JS-Fehler + Schlüsselereignisse
  („keine Daten", Deassign, Offline-Wechsel) und schicken sie best-effort an den Turnier-PC
  (`/pi-log` → lokal + Cloud, Datei `mon-<device>.log`). Deckt u. a. die Kombi-„keine Daten"-Klasse ab.

> **Server-Schritt einmalig** (wegen neuer Unit-Env): `sudo cp ops/bts-relay.service /etc/systemd/system/`
> dann `sudo systemctl daemon-reload && sudo systemctl restart bts-relay`.

## v0.9.105

- **Kombi-Anzeige: Satz-Sieger deutlich hinterlegt.** Der gewonnene Satz steht jetzt
  als **grüner Block** statt nur weiß-auf-grau — aus der Ferne sofort als Sieger
  erkennbar (Feld-Wunsch). Gilt für die übereinander- wie die nebeneinander-Variante.
- **Kombi-Anzeige: Pausen-Countdown am betroffenen Feld.** Läuft an einem Feld eine
  Pause, zeigt dessen Band die Restzeit (`Pause`/`Satzpause` + `m:ss`, `Behandlung`
  ohne Countdown) — direkt „an der Seite, wo die Pause ist". Server-zeit-relativ
  gerechnet (die Pi braucht keine synchrone Uhr).
- **Tablet: Aufschläger/Annehmer nach jedem Satz neu (Doppel/Mixed).** Endet ein Satz
  und das Match läuft weiter, fragt das Tablet nach der Satzpause „**Neuer Satz — wer
  schlägt auf?**" — beschränkt auf das Gewinnerteam des letzten Satzes, danach die
  Annehmer-Wahl. Aufschläger/Annehmer können je Satz wechseln; bis zur Bestätigung
  bleibt die Zähltafel gesperrt. Einzel läuft unverändert automatisch weiter.

## v0.9.104

- **Aktive Halle (Tages-Halle) für Mehr-Hallen-Turniere.** Bei Turnieren, bei denen
  an einem Tag nur in EINER Halle gespielt wird (z. B. eine BTP-Datei für zwei Tage),
  musste man bisher jedes Spiel manuell „in Vorbereitung" rufen, damit die Auto-
  Feldvergabe greift. Neu: in den Einstellungen → „Automatische Feldvergabe" trägt man
  die **aktive Halle** ein (BTP-Hallenname) — dann vergibt bts-light automatisch nur auf
  die Felder dieser Halle, **ohne** Aufruf-Pflicht (die Ansage folgt dann automatisch).
  Leer = alle Hallen (Mehr-Hallen wie bisher mit Aufruf). Im Ein-Hallen-Turnier wird der
  Wert ignoriert; ein unbekannter Hallenname wird geloggt und fällt sicher zurück.

## v0.9.103

- **Fix: bts-light setzte BTP-Spieler fälschlich auf „nicht spielbereit" (rot→gelb).**
  Unser `SENDUPDATE` schrieb `Status: 0` in den Match-Knoten — sowohl bei jeder
  Feldzuweisung (Auto + manuell) als auch beim Ergebnis. `Match.Status` ist in BTP
  aber ein **Bitfeld mit den Check-in-Bits der Spieler**; hart auf 0 zu setzen hat
  sie als nicht eingecheckt markiert. Wir schreiben das `Status`-Feld jetzt **gar
  nicht mehr** (BTP behält seinen Stand — wie Tilos BTS). Stabilisiert voraussichtlich
  auch die automatische Ansage/Feldvergabe. *(Bitte am echten BTP gegenprüfen.)*

## v0.9.102

- **Fix: Kombi-/Übersichts-Monitore zeigten zwischendurch „keine Daten".** Ursache
  war ein nicht-atomares Schreiben der Monitor-Zuweisungsdatei: las ein Monitor-Poll
  sie genau während eines Schreibens (z. B. beim Zuweisen), kam unvollständiges JSON →
  leere Zuweisung → der Monitor navigierte auf die leere Einzel-Seite, bis man „Neu
  laden" drückte. Zuweisungen werden jetzt **atomar** geschrieben (temp + rename), und
  die Monitore **entprellen** ein leeres Zuweisungs-Ergebnis (erst nach mehreren Polls).
- **Akku-Anzeige der Tablets zurück (über Fully Kiosk).** Da die Web-Battery-API über
  HTTP nicht verfügbar ist, liest das Tablet den Akku jetzt über das **Fully-Kiosk-JS-
  Interface** (`fully.getBatteryLevel()`/`isPlugged()`), Fallback Web-API. Voraussetzung:
  in Fully Kiosk **„JavaScript Interface aktivieren"**.
- **Pi-HDMI: Bild auch bei gleichzeitigem Einschalten von Pi und TV.** Das Setup setzt
  jetzt `hdmi_force_hotplug=1` — der Pi gibt immer ein HDMI-Signal aus, auch wenn der TV
  beim Booten noch nicht bereit war (vorher half nur ein Pi-Neustart).

## v0.9.101

- **Fix: Spielstand bleibt nach Tablet-Crash/-Tausch erhalten (kein 0:0 mehr).**
  Bisher bekam ein neu oder ersatzweise verbundenes Tablet den gespeicherten
  Spielstand nur über den „Übernehmen"-Pfad — bei einem echten Crash war das Feld
  aber sofort frei, sodass das Ersatz-Tablet ein frisches 0:0 begann (im Feld-Test
  bestätigt: `state_restore` kam nie). Jetzt sendet der Server (LAN **und** Cloud-
  Relay) den gespeicherten Stand auch beim **normalen Verbinden** — das Tablet
  übernimmt ihn, sofern die Match-ID passt, sonst gilt das frisch zugewiesene
  Match. Nach einem übermittelten Ergebnis wird der gespiegelte Stand verworfen
  (kein Wiederaufleben eines beendeten Spiels).
- **Fix: Feld-Ansagen laufen strikt nacheinander.** Wurden zwei Spiele kurz
  hintereinander auf Felder gezogen, startete der Gong der zweiten Ansage, während
  die erste noch sprach. Alle Ansagen (Feld, Vorbereitung, manuell) laufen jetzt
  durch **eine globale Warteschlange** und warten aufs **Sprechende**, bevor die
  nächste (mit Gong) beginnt.

## v0.9.100

- **Auto-Feldvergabe spielt den Zeitplan ab + prüft Spieler-Verfügbarkeit.**
  Die automatische Feldvergabe belegt freie Felder jetzt in der Reihenfolge der
  **BTP-Ansetzung** (`PlannedTime`, von oben nach unten) statt nur nach
  Spielnummer; manuell „in Vorbereitung" gerufene Spiele bleiben Vorrang, ohne
  Ansetzung gilt wie bisher die Spielnummer. Ein Spiel wird **übersprungen**,
  wenn einer seiner Spieler **gerade auf einem anderen Feld spielt** oder noch
  in seiner **Pause** ist – dann rückt das nächste Spiel nach. Spieler-Identität
  über Lizenznummer (Name als Fallback), wirkt auch über Disziplinen hinweg; ein
  Spieler kann nie auf zwei gleichzeitig frei werdende Felder kommen.
- **Pausenzeit aus BTP.** Die Mindest-Pause wird aus **BTP-Setting 1303**
  gelesen (wie der Turniername aus 1001). In den Einstellungen → „Automatische
  Feldvergabe" lässt sich „Pause nach Spielende (Min.)" als **Override** setzen
  (0 = BTP-Wert übernehmen). Die Vorbereitungs-/Kandidatenliste ist konsistent
  ebenfalls nach Ansetzung sortiert.

## v0.9.99

- **Vertikale Kombi: größere Namen + sichtbarer Aufschlag-Punkt.** Namen jetzt
  5.6vh (war 4.8), Flaggen entsprechend größer. Der gelbe Aufschlag-Punkt beim
  aufschlagenden Spieler ist im Vertikal-Modus deutlich größer (3vh) — er war
  schon verdrahtet (gleiche Logik wie Einzelmonitor/horizontale Kombi), nur
  neben den großen Zahlen kaum sichtbar; erscheint, sobald das Tablet die
  Aufschlag-Info meldet.

## v0.9.98

- **Vertikale Kombi: Spielstand als große Zahlen-Spalte.** Statt „21 : 19"
  nebeneinander stehen die Satzzahlen jetzt **untereinander** zwischen den
  Namen — Team 1 oben, Team 2 darunter — und **deutlich größer** (15vh):
  Name/Name · 21 · 18 · Name/Name. Gewinn-/Laufend-Färbung wie gehabt.

## v0.9.97

- **Kombi-Anzeige: Option „Felder nebeneinander" (vertikal).** Neuer Schalter in
  den Court-Monitor-Einstellungen: statt zwei Felder über­einander (horizontale
  Trennung) werden sie **nebeneinander** gezeigt — je Feld ein Hochformat-
  Scoreboard (Team 1 oben, Spielstand als Satz-Paare mittig, Team 2 unten). So
  mappt ein TV zwischen zwei Feldern räumlich auf links/rechts. Technisch hängt
  der Schalter `&dir=v` an die Kombi-URL (`combo.html` rendert das Layout).
  Globaler Schalter (gilt für alle Kombi-Anzeigen).

## v0.9.96

- **Kombi-Anzeige: Namen noch größer** (Feld-Test 2026-06-13): `--name-size`
  jetzt 1 Feld 10vh · 2 Felder 6.5vh · 3 Felder 4.3vh (war 8/5.5/3.8).

## v0.9.95

- **Kombi-Anzeige: Spielernamen größer/lesbar.** Die Namen standen fix auf
  3.2vh und wirkten neben den großen Satz-Zahlen winzig. Sie skalieren jetzt –
  wie die Zahlen – nach Feldzahl (`--name-size`: 1 Feld 8vh · 2 Felder 5.5vh ·
  3 Felder 3.8vh), ohne bei Doppeln/3 Feldern überzulaufen. Zahlen unverändert.

## v0.9.94

- **Felder-Lobby als Tablet-Startseite (`/felder`).** Statt das Tablet fest auf
  `…/court/<id>` zu starten, gibt es jetzt eine Start-Übersicht aller Felder:
  ein Tipp auf ein Feld beginnt das Zählen. Belegte Felder (ein Tablet zählt
  sie schon) sind als „belegt" + Paarung markiert; ein Tipp führt auf die
  bestehende „Feld belegt – übernehmen?"-Abfrage. **Doppelbelegung bleibt
  ausgeschlossen** (serverseitige `CourtOccupied`-Sperre unverändert). Die Lobby
  pollt `/courts` (jetzt inkl. `occupied` + Paarung) alle ~3 s. Empfohlene
  Tablet-Start-URL daher `http://<PC-IP>:8088/felder`.
- **Fix: Identifizieren/Neu-laden funktionierten nach einem bts-light-Neustart
  erst nach mehreren Klicks.** Die Fernbefehl-`id` zählte im RAM hoch und
  startete nach jedem Neustart wieder bei 1, während die Monitore die zuletzt
  gesehene `id` im `localStorage` über den Neustart hinweg behielten → kleinere
  `id` = „schon erledigt". Die `id` ist jetzt **zeitstempel-basiert** (`now_ms`)
  und damit über Neustarts hinweg monoton steigend.
- **Diagnose Akkustand:** Das Tablet loggt jetzt beim Start `battery_env`
  (`getBattery` vorhanden? `secureContext`?). Hintergrund: `navigator.getBattery()`
  braucht in modernem Chromium HTTPS — über HTTP-LAN ist die Akku-Anzeige daher
  oft nicht verfügbar (kein Code-Fehler, Plattform-Einschränkung).

## v0.9.93

- **Fix: „Identifizieren" wirkt jetzt auch in Court-Übersicht und Kombi-
  Anzeige.** Bisher zeigte der gelbe Code-Overlay nur in der Einzelfeld-
  Ansicht (`monitor.html`); in `overview.html`/`combo.html` passierte beim
  Klick auf „Identifizieren" nichts. Ursache: beide pollten zwar bereits
  `/monitor/state` (für den Reassignment-Check), werteten den darin
  enthaltenen `command` aber nicht aus. Jetzt behandeln sie den Fernbefehl
  mit derselben id-basierten Logik wie `monitor.html` (Identifizieren + Neu
  laden) und blenden den Geräte-Code groß auf gelbem Grund ein. Greift,
  sobald der PC aktualisiert ist und die Pis die Seite neu laden.

## v0.9.92

- **Turnierlogo für den badhub-Liveticker.** In den Einstellungen
  (Abschnitt „Liveticker-Ziel") lässt sich ein **Turnierlogo hochladen**
  (PNG/JPG/WEBP/GIF/SVG, max. 2 MB) inkl. optionaler Hintergrundfarbe für
  transparente Logos. bts-light schickt es als Base64 im vollen `tset`-Event
  mit (`tournament_logo`/`_mime`/`_background_color`) — badhubs vorhandenes
  `#live-logo`-Element zeigt es dann oben auf **badhub.de/live** an, genau wie
  beim Original-BTS. **Hintergrund:** BTP liefert kein Logo (verifiziert in
  BTS- und bts-light-Code), deshalb der Upload. Ohne Logo wird nichts gesendet
  (Felder mit `skip_serializing_if`), badhub blendet das Element dann aus.

## v0.9.91

- **Punkt-Cooldown am Zähltablett (Doppel-Eingabe-Schutz).** Nach einem Punkt
  sind die +1-Flächen **3 s gesperrt** (sichtbar gedimmt) — verhindert
  versehentliche Doppel-Taps/Doppelpunkte (Punkte fallen ohnehin nicht im
  Sekundentakt). **Undo** hebt die Sperre sofort auf (Korrektur ohne Warten).
  Dauer als Konstante `SCORE_COOLDOWN_MS` leicht anpassbar.

## v0.9.90

- **Fix: Court-Übersicht je Halle flackerte / ging „offline" (Redirect-Loop).**
  Seit der Per-Halle-Zuweisung (v0.9.82) hat das Monitor-Ziel ein `?halle=…`;
  `overview.html`/`preparation.html` verglichen das Server-Ziel aber naiv gegen
  `location.pathname` (ohne Query) → der Vergleich schlug **immer** an → die
  Seite navigierte im Sekundentakt neu (Flackern), aktualisierte keine
  Ergebnisse und fiel durch das Dauer-Neuladen auf **„offline"**. Jetzt
  Vergleich über Pfad **+ Query** (ohne `device`/`rotate`/`hallSeconds`), wie in
  `ad.html`/`combo.html`. Greift, sobald der PC aktualisiert ist (die Pis laden
  `overview.html` vom PC).

## v0.9.89

- **Pi-Logs einheitlich über den PC (statt direkt in die Cloud).** Pi-Court-
  Monitore posten ihr Log jetzt – wie die Tablets – an den Turnier-PC
  (`/pi-log` im LAN, plain HTTP); der PC legt es lokal ab und leitet es an die
  Cloud weiter. Vorteil: **nur der PC braucht Internet**, weniger LTE-Daten, und
  **kein TLS/keine Pi-Uhr** nötig — der bisherige Direkt-HTTPS-Upload scheiterte
  bei fehlender Pi-RTC (falsche Uhr) still. Pi-Seite: `pi/shared-startbrowser.sh`
  (wirkt erst nach Neu-Flashen der Karten). Doku: `docs/logging.md`.

## v0.9.88

- **Internet-/Uplink-Status in der Kopfzeile.** Neben „BTS-Netzwerk" zeigt
  bts-light jetzt „Internet" (grün) bzw. „Kein Internet" (rot) — ein kurzer
  HEAD auf badhub.de alle 30 s. So sieht man, ob der LTE-/Uplink aktiv ist (=
  Voraussetzung für Cloud-Logs + Liveticker-Push). Der Carriername (z. B.
  Vodafone) ist vom PC aus nicht ermittelbar.

## v0.9.87

- **TV-Launcher bietet auch die Online-Anzeige (badhub.de).** Das Auswahl-Menü
  zeigt jetzt zwei Gruppen: **Lokal** (bts-light) **und Online** (öffentlicher
  badhub-Liveticker je Halle, `…/live?t=…&display=monitor&halle=<Halle>`, etwas
  andere Darstellung). So lässt sich am TV per Fernbedienung auch die
  Online-Ansicht je Halle wählen. Der Link kommt aus dem konfigurierten Verband.

## v0.9.86

- **TV-Launcher — kurze URLs statt langer `?halle=`-Eingabe.** An einem Smart-TV
  reicht jetzt die **kurze** Adresse `bts-light.local:8088` (= Auswahl-Menü, auch
  unter `/tv`): per **Fernbedienung (Pfeiltasten + OK)** „Alle Hallen", je Halle
  ein Button oder „Nächste Spiele" wählen — kein `?halle=` mehr tippen.
  Direkt-Kurzpfade: `…/alle`, `…/h/1`, `…/h/2` (n-te Halle), `…/next`. Die
  bisherige Debug-Landing liegt jetzt unter `/status`.

## v0.9.85

- **Aufgabe: Disziplin-Kaskade jetzt optional (Verletzung abgefragt).** Bisher
  löste **jede** Aufgabe automatisch einen Walkover-Vorschlag für die restlichen
  Spiele der Disziplin aus. Der Match-beenden-Dialog fragt jetzt: **„Aufgabe –
  nur dieses Spiel"** (nur dieses Spiel zählt) oder **„Verletzung – auch
  Folgespiele der Disziplin"** (dann erst der Walkover-Vorschlag für die
  Folgespiele). Durchgeschleift bis BTP (`cascadeWalkover`-Flag,
  abwärtskompatibel). „Spiel abbrechen" in der Behandlungspause beendet nur
  dieses Spiel.

## v0.9.84

- **Court-Übersicht: Hallenname in der Kopfzeile + Unten-Abschnitt behoben.**
  Der Hallenname (bei Rotation mit „1 / N") steht jetzt **hinter „Court-Übersicht"
  in der Kopfzeile** statt in einer eigenen Zeile — spart Platz. Außerdem wurden
  unten Kacheln abgeschnitten: Ursache war eine hartcodierte Kopfzeilenhöhe
  (`calc(100% - 7vh)`); jetzt füllt der Inhalt per Flex exakt den Rest → nichts
  läuft mehr aus dem Bild.
- **Court-Monitore: Online-Link je Halle.** Bei mehreren Hallen gibt es unter
  „Court-Übersicht (Hallen-Display)" jetzt auch je Halle einen **öffentlichen
  Online-Link** (`…/live?…&display=monitor&halle=<Halle>`), zusätzlich zur
  Gesamt-Online-Ansicht und den lokalen Links.

## v0.9.83

- **Status-Seite: „Anzeigen im Browser" erst nach Start + Hallen-Buttons.** Die
  Buttons (Liveticker, Hallen-Monitor, Nächste Spiele) sind jetzt **deaktiviert,
  bis der Liveticker gestartet ist** (vorher konnte man ins Leere klicken, ohne
  BTP-Verbindung). Nach dem Start kennt bts-light die Hallen aus der Turnierdatei
  und blendet bei **mehreren Hallen je Halle einen lokalen Hallen-Monitor-Button**
  ein (öffnet die Court-Übersicht dieser Halle).

## v0.9.82

- **Pi je Halle zuweisen (Court-Übersicht).** Im Zuweisungs-Dropdown eines
  Court-Monitors erscheinen ab 2 Hallen unter „Informationen" automatisch
  „Court-Übersicht – alle Hallen" **und** je Halle „Court-Übersicht – Halle X".
  Der Pi wird dann fest auf `…/info/overview?halle=<Halle>` umgeleitet — kein
  URL-Tippen am Pi. Technisch: `MonitorTarget::InfoOverview` trägt jetzt eine
  optionale Halle (abwärtskompatibel, alte Zuweisungen bleiben gültig).

## v0.9.81

- **Court-Übersicht-Links automatisch in der Court-Monitore-Seite.** Neue
  Sektion „Court-Übersicht (Hallen-Display)": zeigt den **Online-Liveticker**
  (öffentlich, aus dem konfigurierten Verband) und die **lokale Übersicht**.
  Sind **mehrere Hallen** im Turnier, erscheint **automatisch je Halle** ein
  fertiger Link (`…/info/overview?halle=<Halle>`) zum Kopieren auf den jeweiligen
  Hallen-TV. „Öffnen" zeigt die Vorschau am PC (localhost). `open_external`
  erlaubt dafür jetzt zusätzlich lokale `http://`-Links (Loopback/`bts-light.local`).

## v0.9.80

- **Court-Übersicht: Auto-Rotation bei mehreren Hallen.** Erkennt der Monitor
  mehrere Hallen und ist **kein** `?halle=` gesetzt, zeigt er jede Halle
  nacheinander **im Vollbild** (statt alle gestapelt zu quetschen) — Kopf mit
  Hallenname + „1 / N", Intervall via `?hallSeconds=<n>` (Default 12). Mit
  `?halle=<Name>` bleibt ein Monitor fest bei einer Halle (empfohlen bei 12
  Feldern/Halle → ein TV pro Halle, 4×3-Raster). Doku: court-monitor.md.

## v0.9.79

- **Court-Übersicht: Doppel-Darstellung wie der Hallen-Monitor.** Bei Doppeln
  stehen die zwei Partner jetzt **untereinander** (je eigene Flaggen-Spalte,
  volle Namen statt abgeschnitten), Satzstand mittig rechts — vorher quetschten
  sich beide Namen in eine Zeile und wurden abgeschnitten. Zudem **kein
  Unten-Überlauf** mehr: das Kachel-Grid teilt die Höhe strikt (`minmax(0,1fr)`)
  und clippt im Notfall, statt aus dem Bild zu laufen.

## v0.9.78

- **Kopfzeile zeigt „BTS-Netzwerk" statt nur WLAN.** Die Anzeige sagt jetzt, ob
  der PC im **lokalen BTS-Netz** hängt — erkannt am `btsaccess`-WLAN **oder** an
  einer IP im BTS-Subnetz `192.168.16.x` (also **auch am LAN-Kabel**, nicht nur
  WLAN). Grün „BTS-Netzwerk", wenn verbunden; sonst grau „Kein BTS-Netz
  (\<WLAN-Name>)". Hintergrund: das WLAN kann auch ein anderes sein, und Tablets
  laufen ggf. über die Cloud — entscheidend ist das lokale Netz, über das
  LAN-Tablets/Pi-Monitore den PC erreichen.

## v0.9.77

- **Fix: kein aufblitzendes cmd-Fenster mehr.** Die WLAN-Anzeige (v0.9.76)
  startete alle 15 s `netsh` ohne `CREATE_NO_WINDOW` → unter Windows blitzte bei
  jedem Poll kurz ein Konsolenfenster auf, besonders auffällig **ohne** WLAN
  (langsameres `netsh`). Der Aufruf läuft jetzt fensterlos im Hintergrund.

## v0.9.76

- **WLAN-Anzeige in der Kopfzeile.** Neben dem Liveticker-Status zeigt bts-light
  jetzt, mit welchem **WLAN** der Turnier-PC verbunden ist — **grün**, wenn es
  das erwartete Netz `btsaccess` ist, sonst neutral mit Klarname (bzw. „Kein
  WLAN" am LAN-Kabel). So sieht man auf einen Blick, ob der PC im richtigen Netz
  hängt. SSID wird plattformabhängig ausgelesen (Windows: `netsh`), alle 15 s,
  mit Deadline gegen hängende WLAN-Dienste.

## v0.9.75

- **Court-Monitor-Code eindeutig (Pi-„PI00"-Kollision behoben).** Mehrere
  Raspberry-Pi-Monitore zeigten beim „Identifizieren" denselben Kopplungs-Code
  „PI00", weil alle Pi-Seriennummern mit demselben Präfix (`00000000…`)
  beginnen und der Code aus den **ersten** vier Zeichen gebildet wurde. Der Code
  nutzt jetzt die **letzten** vier alphanumerischen Zeichen der Geräte-ID →
  jeder Pi ist eindeutig unterscheidbar. **Kein Re-Flash nötig** — der Code wird
  am PC/Relay berechnet; Update + Relay-Redeploy genügen. (Die Geräte-IDs waren
  schon vorher eindeutig, nur die Anzeige nicht.)

## v0.9.74

- **„Match beenden" ab 0:0 — mit Dialog für Aufgabe oder Kampflos.** Der
  Beenden-Button am Tablet ist jetzt **ab Spielbeginn (0:0)** verfügbar (vorher
  erst ab dem 2. Satz) und bewusst **dezent** gestaltet. Ein Tippen öffnet eine
  zweisprachige Rückfrage („Spiel beenden? · End the match?") mit **Aufgabe
  (Verletzung) · Retirement** und **Kampflos · Walkover**; „Regulär beenden"
  erscheint nur, wenn schon Sätze gespielt wurden. Der Status geht nach BTP
  (`ScoreStatus` 2 = Aufgabe, **1 = Kampflos**, Kampflos ohne Sätze). Sieger wird
  danach im Match-Ende-Overlay gewählt. Aufgabe und Kampflos schließen sich aus.

## v0.9.73

- **Tablet-Diagnoselog wird gesammelt (PC + Cloud).** Tablets schicken ihr Log
  (Verbindung, Match, Punkte, Karten, Reconnects) alle ~5 min an den bts-light-
  Server → liegt beim Turnier-PC unter „Logs öffnen" als
  `tablet-logs/court-N.log` (auch **offline**). Hat der PC Internet, wird es
  zusätzlich an die badhub-Cloud weitergeleitet (`api/tablet_log.php`) → fern
  auswertbar. **5×-Tap-Diagnose** triggert zuverlässiger (ganzer Verbindungs-
  Bereich tippbar statt nur der winzige Punkt). (Cloud-Modus-Tablet: Server-Empfang
  über den Relay folgt noch.)

## v0.9.72

- **Schiri-Modus: Spielende-Ansage lesbar.** Wie bei der Satzpause (v0.9.71)
  verdeckte am Match-Ende die „beendet"-Überlagerung (Sieger + Übermitteln/
  Wieder-öffnen) die Ansage-Leiste. Im Schiri-Modus steht die Spielende-Ansage
  („Spiel. Das Spiel gewinnt … {Satzstände}.") jetzt **direkt auf der beendet-
  Überlagerung**.

## v0.9.71

- **Schiri-Modus: Ansage in der Pause lesbar.** Beim Satzende verdeckten
  Countdown + „Weiterspielen/Korrektur"-Buttons der Pausen-Überlagerung die
  Ansage-Leiste. Im Schiri-Modus steht der Ansagetext (z. B. „Satz. Den ersten
  Satz gewinnt … Bitte die Seiten wechseln.") jetzt **direkt auf der Pausen-
  Überlagerung** – gut lesbar zum Vorlesen.

## v0.9.70

- **Fix: Tablet zeigte nach Reconnect ein bereits entferntes Spiel.** Wurde ein
  Spiel vom Feld genommen, während die Tablet-WebSocket nach langer Inaktivität
  „still" tot war, behielt das Tablet das alte Spiel auch nach dem automatischen
  Reconnect – der Server unterdrückte das `match_cleared`, weil der „noch nichts
  gesendet"-Zustand und „kein Match" beide als `None` galten (Dedup `None==None`).
  Jetzt feuert der erste Push pro Verbindung immer (Sentinel) → leeres Feld
  meldet sofort `match_cleared`. (Nur LAN; Cloud war korrekt.)

## v0.9.69

- **Schiri-Modus am Zähltablett (Deutsch).** Hinter dem PIN aktivierbar
  (⚙ → „Schiri-Modus: an"): eine **immer sichtbare Ansage-Leiste** zeigt den
  vorzulesenden Text (Eröffnung, Stand mit Aufschlägerstand zuerst, „N beide",
  „Aufschlagwechsel …", 11-Pause, Satzende+Seitenwechsel, Satzbeginn, Spielende;
  Satz-/Matchball-Badge). Dazu **Karten/Verwarnungen** je Spieler: Gelb
  (Verwarnung), Rot (Fehler → Gegner bekommt +1), Schwarz (Disqualifikation) –
  mit Ansagetext, **nur lokal** protokolliert (Chips). Reine Anzeige, kein
  Eingriff in die Zähl-Logik. Doku: `docs/umpire-mode.md`. (Für Vereins-/
  Verleih-Turniere; Bundesliga läuft über das Original-BTS.)

## v0.9.68

- **Tablet-Einstellungs-PIN in der Oberfläche setzbar.** Der PIN fürs ⚙-Menü
  am Zähltablett (Feldwechsel ohne QR) lässt sich jetzt direkt in den
  Einstellungen unter **„Tablet-Verbindung"** eingeben (nur Ziffern, Default
  „0000") – kein Bearbeiten der `config.json` mehr nötig.

## v0.9.67

- **Feldwechsel ohne QR jetzt auch im Cloud-Modus.** Das PIN-Menü am Tablet
  (v0.9.66) konnte die Feld-Liste bisher nur im LAN laden. Jetzt pusht der Host
  die vollständige Feld-Liste an den Relay (`HostFrame::Courts`), der sie unter
  `/{ns}/courts` ausliefert – der Feldwechsel funktioniert damit in LAN **und**
  Cloud identisch. (Greift im Cloud-Modus über den Relay-Redeploy.)

## v0.9.66

- **PIN-Einstellungsmenü am Zähltablett – Feldwechsel ohne QR.** Ein Zahnrad ⚙
  im Tablet-Header öffnet (nach PIN) ein Menü: **Feld wechseln** zeigt die
  Feld-Liste (BTP-Feldname inkl. Halle) und schaltet das Tablet auf ein anderes
  Feld um, **ohne einen QR-Code zu scannen**; dazu **Vollbild ein/aus**. PIN in
  `config.json` (`tablet_settings_pin`, Default „0000", nur Ziffern, ohne
  Neustart wirksam) – reiner Bedien-Schutz. Neuer Server-Endpoint `GET /courts`.
  Die echte Kiosk-Sperre (kein Internet, Android-Buttons aus, Exit-PIN) macht ein
  Kiosk-Browser – Anleitung in `docs/tablet-kiosk.md` (Allowlist deckt bts-light
  und Tilos BTS ab). Cloud-Modus: Feldwechsel-Liste noch offen.

## v0.9.65

- **Court-Monitor zeigt nach der Satzpause sofort 0:0.** Nach dem ersten Satz
  klebte der TV am alten Satzstand (z. B. 21:7) und sprang erst beim ersten
  Punkt des neuen Satzes auf 0:0. Ursache: Der LAN-Server ließ den laufenden
  0:0-Satz weg, sobald schon ein Satz gespielt war (gedacht gegen einen
  0:0-„Geistersatz" nach Spielende). Jetzt wird 0:0 nur noch weggelassen, wenn
  die abgeschlossenen Sätze das Match **bereits entscheiden** (echtes Spielende),
  nicht **zwischen** den Sätzen. Gilt für Monitor, Kombi-Anzeige, Übersicht und
  Liveticker; LAN- und Cloud-Pfad identisch. (Der Cloud-Monitor über den Relay
  war nicht betroffen.)

## v0.9.64

- **Monitor-Online-Status flackert nicht mehr.** Der Server stufte einen Monitor
  schon nach 6 s ohne Poll als offline ein – ein kurzer WLAN-Zucker (im Hallen-/
  Verleih-WLAN normal) ließ den Online-Punkt damit hin- und herspringen
  (`MONITOR_ONLINE_WINDOW_MS` 6 s → **20 s**). Ein wirklich totes Gerät fällt
  weiterhin nach 20 s raus.
- **Feldnummer groß auf der Leerlauf-Seite.** Wenn kein Spiel läuft und keine
  Werbung kommt, zeigte der Monitor nur Turniername + „Kein Spiel auf diesem
  Feld". Jetzt steht die **Feldnummer groß** dazwischen – man erkennt sofort,
  welches Feld der Bildschirm zeigt.

## v0.9.63

- **Court-Monitor-Leerlauf: „badhub.de" groß als Werbung.** Die Wortmarke füllt
  jetzt fast die ganze TV-Breite (an der Viewport-Breite skaliert), gut lesbar in
  hellem Weiß; „BTS light" deutlich kleiner darunter, das Federball-Logo etwas
  zurückgenommen. Greift im Cloud-Modus über den Relay-Redeploy.
- **Pi-Kiosk-Launcher stabiler (kein Flackern mehr).** Der gemeinsame
  `pi/shared-startbrowser.sh` beendete bei einem *einzelnen* WLAN-Aussetzer sofort
  den Kiosk (Desktop taucht auf, dann Neustart). Jetzt **Hysterese**: erst nach
  mehreren erfolglosen Runden (≈30 s) beenden, und die gemerkte bts-light-IP wird
  bei kurzen Blips nicht mehr verworfen. Der Kiosk läuft bei Wacklern einfach durch.

## v0.9.62

- **Court-Monitor: Logo & Symbole schrift-unabhängig.** Die Leerlauf-Anzeige
  nutzte das 🏸-Emoji als Logo; auf Raspberry Pi OS (keine Emoji-Schrift) blieb
  das Kästchen leer. Jetzt **Inline-SVG-Federball** → rendert auf Pi, Handy und
  Windows gleich. Ebenso die Emojis 📢 (Aufruf-Chip) und ⏱ (Spieldauer) im
  Monitor entfernt (Klartext genügt). Greift im Cloud-Modus über den Relay-
  Redeploy (monitor.html jetzt in dessen Deploy-Triggern).

## v0.9.61

- **„Offline ausblenden" in der Court-Monitore-Verwaltung.** Ein Umschalter
  blendet offline gemeldete Monitore aus der Liste aus — übrig bleiben nur die
  aktuell laufenden. Reiner Ansichtsfilter: Zuweisungen bleiben erhalten, ein
  wieder pollender Pi taucht automatisch erneut auf. Hilft, wenn sich über den
  Turniertag alte/neu-geflashte Geräte ansammeln.

## v0.9.60

- **„Nochmal aufrufen" je Feld.** In der Spielübersicht hat jedes belegte Feld
  jetzt einen Megafon-Button „Aufrufen", der die Feld-Ansage (Gong + Feld +
  Disziplin + Paarung) erneut abspielt – praktisch, wenn die Spieler nicht kommen.
  Sichtbar, wenn Ansagen aktiviert sind. (Ansage-Logik mit der Ansagen-Seite
  geteilt, eine Quelle.)

## v0.9.59

- **Spielübersicht als Board.** Statt links/rechts jetzt: oben der Pool der
  spielbereiten Spiele (ziehbar), darunter die **Felder als Spalten** mit
  Ampel-Kopf (grün frei / gelb belegt / rot gesperrt), Aufruf-Uhr und
  Freigeben/Sperren je Spalte. Übersichtlicher bei vielen Feldern; bei ≥2 Hallen
  nach Halle gruppiert + Hallen-Filter. Drag&Drop und Klick-Auswahl bleiben.
  Beim Zuweisen wird geprüft, dass das Spiel noch spielbereit ist.

## v0.9.58

- **Mehr-Hallen-Komfort.** Bei Turnieren mit ≥2 Hallen:
  - **Hallen-Filter** („Alle | Halle 1 | Halle 2 …") auf der Tablet- und der
    Court-Monitore-Seite – zeigt nur die gewählte Halle.
  - **Halle je Court-Monitor wählbar** (Dropdown „Halle: automatisch / Halle …"):
    überschreibt die aus dem Feld abgeleitete Halle. So lassen sich auch Geräte
    ohne Feld (Info-/Werbe-/Kombi-Monitore, noch unzugewiesene Pis) einer Halle
    zuordnen. Persistiert in `monitor-halls.json`.
  - **Tablet-Übersicht je Halle** mit Kurz-Zusammenfassung „X/Y Tablets
    verbunden" in der Hallen-Überschrift.
  - Geräte ohne Feld-Halle erscheinen weiterhin sauber gruppiert; ein leerer
    Hallen-Filter zeigt einen Hinweis statt einer leeren Liste.

## v0.9.57

- **Sicherheitsabfrage beim Feld-Freigeben.** „Freigeben" fragt jetzt erst nach
  („Feld wird in BTP zurückgezogen, Halle+Feld am Spiel entfernt; läuft ein
  Spiel, wird der laufende Spielstand verworfen") und muss mit „Freigeben"
  bestätigt werden. Verhindert versehentliches Zurückziehen eines laufenden
  Spiels. Die angezeigten Spiel-Infos kommen aus dem Live-Stand des Felds.

## v0.9.56

- **Automatische Feldvergabe.** Optional (Einstellungen → „Automatische
  Feldvergabe"): bts-light belegt freie, nicht gesperrte Felder automatisch mit
  dem nächsten spielbereiten Spiel und schreibt das nach BTP — sobald ein Feld
  **lange genug frei** ist (einstellbare Wartezeit, verhindert Belegen in der
  kurzen Lücke zwischen Spielen; 0 = sofort).
  - Reihenfolge wie in der Vorbereitung (gerufen zuerst, dann Spielnummer).
  - **Mehr-Hallen-sicher:** Im Mehr-Hallen-Turnier werden nur Spiele verteilt,
    die für die jeweilige Halle „in Vorbereitung" gerufen wurden — kein Risiko,
    ein Spiel in die falsche Halle zu legen.
  - **Keine Doppelvergabe:** ein bereits (auch zyklusübergreifend) vergebenes
    Spiel/Feld wird erst nach BTP-Bestätigung wieder berücksichtigt.

## v0.9.55

- **Aufruf-Timer jetzt auch im Cloud-Modus auf dem Court-Monitor.** Der Aufruf-
  Timer (hochzählende Uhr + 1./2./3.-Aufruf-Chip) erscheint nun auch auf Pis, die
  über den Relay (LTE/Verleih-Set) angebunden sind — gleiche Anzeige wie im LAN.
  Der **1.-Aufruf-Zeitpunkt wird autoritativ vom Host** mitgeschickt (gleiche
  Quelle wie die Spielübersicht), bleibt also über Reconnects stabil und ist je
  Turnier frisch; die Schwellen kommen über die Monitor-Konfiguration mit.

## v0.9.54

- **Aufruf-Timer jetzt auch auf dem Court-Monitor.** Steht ein Spiel auf dem
  Feld, zeigt der TV in der Kopfzeile eine hochzählende Uhr + Aufruf-Chip
  („📢 m:ss · 1. Aufruf → 2. Aufruf → Letzter Aufruf", grün→gelb→rot, pulsierend).
  Rechnet relativ zur Server-Zeit (Pi-Uhr oft nicht synchron). Schwellen wie
  bei der Spielübersicht aus **Einstellungen → Aufruf-Timer**.
- *Gilt zunächst für den LAN-Pfad* (Pi am Hallen-WLAN / `bts-light.local`); im
  Cloud-Modus folgt der Timer separat.

## v0.9.53

- **Zählweise aus BTP übernommen.** bts-light liest jetzt das in BTP eingestellte
  Spielsystem (`ScoringFormats`, je `Stage` zugeordnet, Draw → `StageID` → Stage)
  und gibt es ans Zähltablett weiter — statt fest „3×21". Daraus ergeben sich
  **Satzgewinn, Cap und die Intervall-Pause** korrekt je Format:
  - `3×21` → Satz bis 21, Cap 30, Intervall-Pause bei 11.
  - `3×15 (21)` → Satz bis 15, **Cap 21**, **Intervall-Pause bei 8** (auch der
    Seitenwechsel im Entscheidungssatz).
  - 11er-Sätze (Cap 11/15/13) entsprechend; unbekannte Formate fallen sicher
    auf 3×21 zurück.
- **Diagnose-Log:** die erkannten Zählweisen werden bei Turnier-Wechsel ins Log
  geschrieben (ohne Spielernamen), zur Kontrolle gegen BTP.
- *Bekannte Grenze:* ein abweichender **Entscheidungssatz** (`LastSetType`, z. B.
  Decider zu 11 statt 21) wird noch nicht gesondert ausgewertet — alle Sätze nutzen
  das reguläre Format. Folgt bei Bedarf.

## v0.9.52

- **Aufruf-Timer (1./2./3. Aufruf).** Der Aufruf aufs Feld ist der 1. Aufruf;
  bts-light zeigt je belegtem Feld eine **hochzählende Uhr** und meldet ab den
  eingestellten Minuten den **2.** und **3./letzten** Aufruf als fällig
  (grün → gelb → rot). Schwellen einstellbar in den **Einstellungen → Aufruf-Timer**
  (unter den Ansagen). Anzeige in **Spielübersicht** und **Ansagen**-Seite.
  Der Zeitpunkt wird serverseitig je Feld festgehalten (überlebt
  Seitenwechsel/Neuladen); wechselt das Spiel auf dem Feld, läuft die Uhr neu.
  *Court-Monitor-Anzeige folgt separat (eigener Datenpfad).*

## v0.9.51

- **Neue, durchgängige Navigation.** Statt Dashboard-„Hub" mit Zurück-Button gibt
  es jetzt eine **immer sichtbare Seitenleiste** (Status · Spielübersicht · Tablets ·
  Ansagen · Monitore · Einstellungen) — von jedem Bereich direkt in jeden anderen,
  ohne Zurück. Oben eine **feste Kopfzeile** mit Verband, Live-Status-Punkt und
  Start/Stoppen (von überall erreichbar).
- **Feature-abhängige Menüpunkte.** „Ansagen" und „Monitore" sind immer sichtbar,
  aber **ausgegraut**, solange sie nicht aktiviert sind; ein Klick führt direkt in
  den passenden **Einstellungen**-Abschnitt. Nach dem Aktivieren wird der Punkt
  sofort nutzbar (kein Neustart).
- **Einstellungen als Dauer-Seite.** Der Einrichtungs-Assistent ist jetzt auch
  jederzeit über die Seitenleiste erreichbar (mit kurzer „Gespeichert"-Bestätigung);
  der geführte Assistent erscheint nur noch bei der Erst-Einrichtung.
- **Neu: Ansagen-Seite.** Manuelle Feld-Ansage je laufendem Spiel + Test-Ansage
  (Grundlage für den künftigen Aufruf-Timer / 2.+3. Aufruf).

## v0.9.50

- **Spiele per Drag-and-Drop aufs Feld ziehen.** In der Spielübersicht lassen
  sich Spiele jetzt direkt auf ein freies (grünes) Feld ziehen (Klick-Auswahl
  bleibt als Alternative).
- **„Auf Feld"-Liste.** Bereits zugewiesene Spiele verschwinden nicht mehr aus
  der linken Liste, sondern erscheinen farblich markiert (gelb) mit Feldnummer.
- **Freigeben entfernt Halle+Feld am Match in BTP.** Beim Freigeben wird jetzt
  nicht nur die Court-Verknüpfung gelöst, sondern auch `Match.CourtID` gelöscht
  (`court_id=0`) — Halle und Feld verschwinden so aus den BTP-Match-Eigenschaften.
  Zuweisen setzt `Match.CourtID` zusätzlich konsistent mit (Vorbild Original-BTS).
  Technik: `proto.rs court_assign_request` (Courts- + Matches-Block in einem
  SENDUPDATE, ohne Ergebnis), `match_planning()`-Lookup.

## v0.9.49

- **Feldsteuerung: Spielübersicht + Feldvergabe (schreibt nach BTP).** Neue Seite
  „Spielübersicht" (Dashboard → Button): links die spielbereiten Spiele, rechts
  die Felder als **Ampel** — grün=frei, gelb=belegt, rot=gesperrt. Spiel wählen +
  freies Feld anklicken → **Match auf Feld zuweisen**; belegtes Feld → **freigeben**;
  je Feld ein **Sperren**-Umschalter (gesperrte Felder werden nicht belegt;
  bts-light-seitig, in der Config persistiert).
- **Bidirektional:** Zuweisen schreibt via `SENDUPDATE`-Courts-Block nach BTP
  (Vorbild: Original-BTS); umgekehrt wird eine in BTP gesetzte Zuweisung weiter
  gelesen. Die aktuelle Belegung kommt immer aus dem BTP-Snapshot (eine Wahrheit).
  Voraussetzung: in BTP müssen Netzwerk-Edits aktiv sein.
- Technik: `proto.rs courts_update_request` + `write_courts_to_btp`, Commands
  `assign_court`/`free_court`/`set_court_locked`; `locked_courts` in Config + State.

## v0.9.48

- **Einbettcode nur noch an einer Stelle.** Die „Website-Einbettung"-Karte vom
  Dashboard entfernt — der Einbettcode wird jetzt ausschließlich über die
  „Code"-Buttons je Verband im Setup-Wizard gepflegt (eine Quelle, kein
  Doppel-Pflegen). `EmbedCodeCard` entfällt; Snippet lebt zentral in
  `embedSnippet.ts`.
- **Einheitliche Kartenbreite** im Liveticker-Ziel: alle Preset-Karten füllen
  jetzt die volle Breite (`ChoiceCard` w-full), statt sich an die Textlänge
  anzupassen.

## v0.9.47

- **Einbettcode = kompakte „Jetzt live"-Box (WordPress-sicher).** Der
  Copy-Button liefert jetzt den Einzeiler
  `<script src="https://badhub.de/embed/badge.php" data-key="…"></script>`
  (statt des vollen iFrames) — die kompakte Box erscheint nur bei laufendem
  Turnier und verlinkt zum Liveticker.
- **Einbettcode je Verband im Setup-Wizard.** Hinter jeder LV-Preset-Karte ein
  „Code"-Button, der den fertigen Einbettcode des jeweiligen Verbands kopiert
  (kein Umweg übers Dashboard). Gemeinsamer Helper `embedSnippet.ts`,
  Dashboard-Karte nutzt denselben Snippet.

## v0.9.46

- **5 weitere Landesverbände als Preset.** Der Setup-Wizard bietet neben BVBB
  jetzt auch **BVRP, HBV, BBV, BWBV, NBV** als Ein-Klick-Ziel (eigene
  Liveticker-Adresse + Push-Token je Verband, einheitlicher Karten-Look).
- **Website-Einbettung mit Copy-Button.** Neue Dashboard-Karte
  „Website-Einbettung": zeigt den fertigen iFrame-Code für die Verbands-Website
  (WordPress) passend zum konfigurierten Turnier (`badhub.de/embed/live.php?t=…`,
  mit Auto-Höhe per postMessage) und kopiert ihn per Klick.
- **Hinweis für eigene Turniere.** Im manuellen Setup („Anderes Turnier") eine
  Infobox: für eine eigene Liveticker-Adresse vorab an info@badhub.de wenden.

## v0.9.45

- **Schnellere Selbstheilung nach Netzausfall.** Der Server-Timeout für tote
  Tablet-Verbindungen von 30 s auf **10 s** verkürzt. Da das jetzt kürzer ist
  als der Tablet-Watchdog (15 s), ist das Feld nach einem Router-/WLAN-Ausfall
  serverseitig schon frei, **bevor** sich das Tablet neu meldet – das „Feld
  wird bereits geschiedst"-Overlay erscheint dann gar nicht mehr und das
  Tablet belegt das Feld direkt selbst neu (kein manuelles „Übernehmen"). Auf
  gesunder Verbindung unkritisch: der Protokoll-Ping hält `last_seen` alle
  ~2 s frisch.

## v0.9.44

- **Zähltafelbediener-Hinweis auf dem Tablet-Spielzettel (Teil 2).** Bei der
  Seitenwahl zeigt das Tablet jetzt direkt, wer voraussichtlich die Zähltafel
  bedient: das Verlierer-Team des zuletzt auf diesem Feld beendeten Spiels
  („🧮 Zähltafel / Scoreboard: …"). `MatchBrief` trägt dafür ein neues Feld
  `scorekeeper` (vom Server aus `TabletState::scorekeeper`, LAN + Cloud),
  `#[serde(default)]` für Abwärtskompatibilität. Ergänzt Teil 1 (Übersicht in
  bts-light, v0.9.39). Kein Vorspiel auf dem Feld → kein Hinweis.
- **Pi-Court-Monitore: „German / English"-Übersetzungs-Pille unterdrückt.**
  Der Chromium-Kiosk läuft jetzt mit `--lang=de-DE`/`--accept-lang` und
  `--disable-features=Translate,TranslateUI` – Seite (deutsch) und UI-Sprache
  stimmen überein, sodass Chromium keinen Übersetzen-Hinweis mehr oben rechts
  einblendet. Wirkt nach erneutem `setup-monitor.sh` + Pi-Neustart.

## v0.9.43

- **TV-Anzeige verliert nach einem Netzausfall nicht mehr den Spielstand.**
  Sprang der TV nach einem kurzen Router-/Netzausfall auf 0:0 zurück (obwohl
  das Tablet weiterzählte) und kam nicht wieder, lag das an gleich mehreren
  Schwachstellen im Live-Score-Pfad. Behoben:
  - **Sticky Score:** Liveticker-Push und Felder-Übersicht vertrauten dem
    Tablet-Stand nur bei *offener* WebSocket-Verbindung – ein kurzer
    Aussetzer warf sie auf BTPs 0:0 zurück. Jetzt zählt der zuletzt
    gemeldete Stand für dasselbe Match unabhängig vom Verbindungsstatus
    (wie schon beim Feldmonitor); `verbunden` ist nur noch der Online-Indikator.
  - **Persistenz:** Der laufende Satzstand wird je Feld in `live-scores.json`
    gesichert und beim Start wieder geladen. Ein App-Neustart (Absturz,
    Standby) wirft den TV damit nicht mehr auf 0:0, bis das Tablet zurück ist.
    Atomar geschrieben (Temp-Datei + Rename), Schreiber serialisiert.
  - **Tote Verbindungen freigeben:** Bricht der Router weg, schickt der
    Browser oft kein „Close" – die Verbindung hing serverseitig und hielt das
    Feld „belegt", sodass das zurückkehrende Tablet ausgesperrt blieb. Der
    Server erkennt jetzt stille Verbindungen (Protokoll-Ping; >30 s ohne
    Lebenszeichen) und gibt das Feld frei.
  - **Selbstheilender Reconnect:** Hört das Tablet beim Wiederanmelden „Feld
    belegt", versucht es sich (wenn es das laufende Match hält) automatisch
    alle 4 s neu anzumelden und re-pusht nach erfolgreicher Übernahme sofort
    seinen Stand – ohne manuelles „Übernehmen". Ein echt fremdes Tablet
    behält das Feld; dann entscheidet weiter der Mensch.

## v0.9.42

- **Einzel- und Kombi-Anzeige einheitlich.** Drei Angleichungen:
  - Aufschlag-Punkt steht jetzt auf beiden Ansichten **vor der Flagge**
    (Punkt → Flagge → Name); vorher saß er auf der Einzel-Ansicht hinter
    dem Namen.
  - Flaggen einheitlich groß: feste Box + `object-fit:cover` auch auf der
    Kombi-Anzeige (vorher variable Breite je Seitenverhältnis).
  - Einzel-Ansicht hebt abgeschlossene Sätze jetzt auch **während des
    laufenden Spiels** den Satzsieger hell (weiß) hervor — wie die
    Kombi-Anzeige; vorher erst nach Spielende. Bei Aufgabe weiterhin keine
    Satz-Hervorhebung (letzter Satz unvollständig).

## v0.9.41

- **Einzel-Court-Ansicht: Aufschlag-Punkt spieler-genau im Doppel.** Auf
  dem Einzel-Feldmonitor (`monitor.html`) saß der gelbe Aufschlag-Punkt im
  Doppel/Mixed noch auf Team-Ebene (bei beiden Spielern). Jetzt steht er
  beim **konkret aufschlagenden Spieler** — dieselbe BWF-Logik wie auf der
  Kombi-Anzeige. Nutzt das vom Tablet berechnete `serving:{team,index}`;
  altes Tablet ohne die Info → Punkt beim ersten Spieler des Teams. Einzel
  unverändert.

## v0.9.40

- **Tablet-Auto-Reconnect (Heartbeat).** Das Tablet verbindet sich jetzt
  selbstständig neu, wenn der Server/Router kurz weg war — kein manuelles
  Seite-neu-Laden mehr nötig. Ein Watchdog (alle 5 s) sendet ein Ping und
  erkennt **tote Verbindungen auch dann, wenn der Browser kein `onclose`
  liefert** (Router weg → nur Stille): kam >15 s nichts vom Server, gilt
  die Verbindung als tot und wird neu aufgebaut. Backoff auf max. 5 s
  verkürzt (vorher 30 s). Der Watchdog ist der **einzige** Reconnect-
  Treiber (keine doppelten Sockets mehr).
  - `TabletMsg::Ping` / `ServerMsg::Pong` (relay-proto); LAN-Server
    *(server.rs)* und Cloud-Relay *(relay/main.rs)* antworten je sofort
    mit Pong.
- **Kombi-Anzeige: Feldnummer hervorgehoben.** Die Feldnummer am
  Bandanfang steht jetzt größer und als gelbes Badge (dunkler Text auf
  gelbem Block) — aus der Ferne sofort erkennbar.

## v0.9.39

- **Zähltafelbediener (Teil 1: bts-light-Übersicht).** bts-light merkt
  sich jetzt je Feld den **Verlierer des zuletzt dort beendeten Spiels**
  — das ist der voraussichtliche Zähltafelbediener fürs nächste Spiel.
  In der „Tablet-Spielzettel"-Übersicht steht er beim Feld mit
  Tablet-Symbol. Da BTP beendete Spiele nicht zuverlässig dem Feld
  zugeordnet behält, **trackt der Sync-Loop den Übergang OnCourt→Finished
  selbst** (kein Verlass auf BTP, keine externe DB — In-Memory pro Feld).
  - `TabletState.scorekeeper_by_court` + `SyncEngine.track_scorekeepers`
    (vergleicht zyklisch, welches Spiel ein Feld verlassen hat).
  - `CourtOverview.scorekeeper` (Verlierer-Namen), in TabletPanel angezeigt.
  - Teil 2 (Hinweis direkt auf dem Tablet-Spielzettel bei der Seitenwahl)
    folgt separat.

## v0.9.38

- **Aufschlag-Indikator spieler-genau im Doppel/Mixed.** Der gelbe Punkt
  steht jetzt beim **konkret aufschlagenden Spieler** (nicht mehr nur beim
  Team) und wechselt regelkonform: Bei geradem Punktestand des
  aufschlagenden Teams serviert der Spieler im rechten Aufschlagfeld, bei
  ungeradem der im linken; bei Side-out wechselt das Team. Das Tablet
  berechnet den Aufschläger (es kennt Positionen + Spieler-IDs) und legt
  `serving: {team, index}` in den `court_state`; `CourtOverview` trägt
  `serving_team` + `serving_player`, `combo.html` setzt den Punkt bei der
  richtigen Namens-Zeile. Einzel: Punkt beim einzigen Spieler. Alte
  Tablet-Stände ohne die Info → Team-Level-Fallback.

## v0.9.37

- **Fix: kein „Geistersatz" mehr nach Spielende.** Nach dem Match-Ende
  setzt das Tablet den laufenden Satz auf 0:0 zurück; `handle_score`
  hängte diesen leeren Satz an die Satzliste → in Kombi-/Übersicht-/
  Liveticker-Anzeige erschien ein zusätzlicher leerer Satz. Ein 0:0-Satz
  wird jetzt nicht mehr angehängt, wenn bereits Sätze gespielt sind
  (der allererste 0:0-Satz bleibt).
- **Fix: Monitor synct nach Netzwerk-Unterbrechung wieder.** Fiel der
  bts-light-Rechner kurz offline (Router/WLAN) und die Tablets zählten
  weiter, blieb der Kombi-Monitor nach dem Reconnect auf dem alten
  Stand. Das Tablet pusht jetzt beim Wiederverbinden (`ws.onopen`)
  sofort seinen aktuellen Satzstand + Spielzustand (Aufschlag/Pause) an
  den Server — Monitore + Liveticker holen damit den weitergezählten
  Stand vom Tablet zurück.
- **Kombi-Anzeige: Aufschlag-Indikator.** Vor dem aufschlagenden Team
  steht jetzt ein gelber Punkt (abgeleitet aus dem Tablet-Spielzustand:
  servingSide + teamOnSide). Zeigt auf einen Blick, welches Team
  aufschlägt; wechselt beim Aufschlagwechsel. `CourtOverview` trägt dazu
  ein `serving_team`-Feld (1/2/none).

## v0.9.36

- **Kombi-Anzeige: Ergebnis-Zahlen viel größer + ruhiger.** Die Satz-
  Zahlen skalieren jetzt mit der Feldzahl und nutzen die Bandhöhe aus
  (1 Feld ~30vh, 2 ~19vh, 3 ~13vh) — auf Distanz klar lesbar. Der
  „läuft"-Status (Punkt + Text) ist entfernt (redundant, kostete Platz);
  der laufende Satz wird nur noch farblich (gelb) markiert, **ohne
  Unterstrich**. Frei/Pause/TL/Behandlung bleiben als Status sichtbar.
- **Tablet: Zurück zur Aufstellung bei 0:0.** Wenn nach der Seiten-/
  Aufschlagwahl versehentlich zu schnell getippt wurde, führt der
  ↩-Button bei 0:0 (noch kein Punkt) zurück zur Aufstellung statt ins
  Leere. Das Button-Label wechselt dann zu „↩ Aufstellung ändern".

## v0.9.35

- **Fix: Auto-Update-Versionssprung repariert.** Ab v0.9.32 hatte der
  Versions-Bump (`package.json`/`tauri.conf.json`/`Cargo.toml`) nicht
  gegriffen — alle Builds v0.9.32–v0.9.34 trugen intern noch **0.9.31**.
  Folge: `latest.json` meldete eine neue Versionsnummer (aus dem Tag),
  der Installer war aber intern 0.9.31 → der Windows-Updater installierte
  faktisch wieder 0.9.31 und blieb in einer Update-Schleife. Mit v0.9.35
  stimmen Tag und interne Version wieder überein; das Update greift und
  bringt **alle** Fixes/Features aus v0.9.27–v0.9.35 auf einmal.
- **CI: Releases werden serialisiert** (`concurrency`-Group), damit nie
  zwei Publish-Jobs parallel ins Auto-Update-Verzeichnis schreiben und
  eine inkonsistente `latest.json` hinterlassen.

(Inhaltlich enthält 0.9.35 alle Änderungen seit 0.9.31: finishManually-
Push, Geräteliste sortiert/gruppiert, offline-Geräte entfernen.)

## v0.9.34

- **Offline-Geräte aus der Liste entfernen (X).** Offline-Monitore haben
  jetzt ein **X** zum Entfernen aus der „Court-Monitore"-Liste (vergisst
  den Live-Eintrag + löscht eine eventuelle Zuweisung). **Online-Geräte
  haben kein X** und werden auch server-seitig abgelehnt — sie kämen eh
  beim nächsten Poll zurück und sollen ihre Zuweisung nicht verlieren.
  Neuer Command `forget_monitor_device` (prüft `is_monitor_online`).

## v0.9.33

- **Fix: TV zeigt nach manuellem „Match beenden" den Endstand.**
  `finishManually()` pushte den finalen Stand nicht an Server/TV (wie
  zuvor schon `reopen()` nicht) → der Court-Monitor hing auf dem letzten
  Live-Stand. Ruft jetzt `sendScoreUpdate()` (Code-Review-Finding).
- **Court-Monitore-Übersicht: sortiert, gruppiert, offline unten.** Die
  Geräteliste in „Court-Monitore" ist jetzt aufgeräumt:
  - **Online-Geräte oben, offline darunter** unter einer „offline"-
    Trennlinie (ausgegraut) — keine Bereinigung nötig, störende
    Altgeräte rutschen nach unten.
  - Bei **mehreren Hallen** nach Halle gruppiert (Zwischenüberschrift).
  - Sortierung: **Felder zuerst (Feld 1 oben, dann 2, 3 …), dann
    Kombi-Felder, dann Info-/Werbe-TVs, dann unzugewiesene.**

## v0.9.32

- **Pausen-Countdown auf Tablet und TV synchron.** Das Tablet setzte
  `endsAt` mit seiner eigenen Uhr; der TV rechnet (seit v0.9.29) gegen
  die Server-Uhr → bei abweichenden Geräteuhren liefen die Countdowns
  5–6 s auseinander. Das Tablet holt jetzt per `/health` (neues Feld
  `serverNowMs`) seinen Uhr-Offset zum Server und setzt/zählt die Pause
  in **Server-Zeit** (`serverNow()`). Damit zeigen Tablet und TV
  denselben Wert. Offset wird beim Start und alle 30 s aktualisiert;
  ohne Verbindung Fallback auf die lokale Uhr.
- **Kombi-Anzeige lesbarer.** Die Satz-Zahlen sind deutlich größer
  (7vh, fett) und der laufende Satz stärker hervorgehoben (Glow). Im
  Doppel stehen die beiden Spieler eines Teams jetzt **untereinander**
  (A1 / A2) statt nebeneinander, **mit Flagge** je Spieler.
- **Court-Übersicht (`/info/overview`) zeigt jetzt Spielstände.** Je Feld
  beide Teams mit **Flagge**, Name(n) und **Satzstand** (gewonnene Sätze
  hervorgehoben, laufender Satz gelb) — vorher nur Teams + Status.
- **Court-Übersicht: dynamische Kachelgröße.** Das Feld-Raster passt die
  Spaltenzahl an die Feldanzahl an (1→1, 2→2, 3-4→2, 5-6→3 … bis 4) und
  füllt die Bildschirmhöhe (gleich hohe Zeilen). Bei wenigen Feldern
  (z. B. 4) große, bildschirmfüllende Kacheln statt kleiner Boxen oben.

## v0.9.31

- **Fix: TV übernimmt den Stand nach „Match wieder öffnen".** `reopen()`
  pushte den wiederhergestellten Stand nicht an den Server → der
  Court-Monitor hing auf dem alten beendeten Stand (zeigte z. B. 0:0 im
  laufenden Satz statt 20:17, und die alten Satz-Zahlen). `reopen()` ruft
  jetzt `sendScoreUpdate()` (wie `undo()`), der Server ersetzt die
  Satzliste, der TV zeigt beim nächsten 1-s-Poll den korrigierten Stand.
- **Neu: Korrektur direkt aus der Pause.** Im Pausen-Overlay (11er-/
  Satzpause) gibt es jetzt einen Button „↩ Korrektur — letzter Punkt
  zurück": bricht die Pause ab und nimmt den auslösenden Punkt zurück
  (z. B. wenn der Ball wiederholt werden muss und die Pause zu früh kam).
  Erscheint nur, wenn ein Punkt zum Zurücknehmen vorhanden ist.

## v0.9.30

- **Fix: „Match wieder öffnen" stellt den echten Stand auch nach einem
  Tablet-Reload her.** Die Undo-/Reopen-History wurde bewusst nicht
  persistiert. Endete ein Match automatisch (gewinnender Punkt) und das
  Tablet wurde danach neu geladen / reconnectete, war die History weg —
  `reopen()` konnte den letzten Stand (z. B. 20:1) nicht zurückholen und
  zeigte einen leeren `currentSet` (0:0) als zusätzlichen Satz. Die
  History wird jetzt mit in `localStorage` gesichert (auf 50 Snapshots
  gecappt) und beim Laden wiederhergestellt. „Match wieder öffnen" bringt
  damit den korrekten Stand + die korrekten Seiten zurück, und Korrektur
  per Undo funktioniert auch nach Pause/Reload (vorher war Undo bei
  leerer History gesperrt).

## v0.9.29

- **KRITISCHER Fix: Punkte landen nach „Match wieder öffnen" nicht mehr
  beim falschen Gegner.** `snapshot()`/`restoreSnapshot()` im Tablet-
  Spielzettel speicherten `teamOnSide` (welches Team auf welcher Seite
  steht) nicht. `swapSides()` (Satzende + Mid-Game-Switch bei 11 im
  Decider) flippt diese Zuordnung aber. Beim Undo/Wiederöffnen über eine
  solche Grenze blieb `teamOnSide` auf dem geflippten Stand, während
  `positions`/`currentSet`/`setsCompleted` zurückgesetzt wurden → die
  Team↔Seite-Zuordnung war gespiegelt und getippte Punkte gingen an den
  **falschen Gegner**. Jetzt wird `teamOnSide` (und `intervalDoneThisGame`)
  mit im Snapshot gesichert und korrekt wiederhergestellt. Alte, in
  localStorage liegende Snapshots ohne das Feld bleiben lesbar.
- **Fix: Pausen-Countdown + Match-Uhr auf dem TV stimmen wieder.** Der
  Court-Monitor (Pi) rechnete Pausen-Restzeit und Spieldauer mit seiner
  **eigenen** Uhr (`Date.now()`) gegen ein absolutes `endsAt`/`startedAt`
  vom Tablet. Pi Zero hat keine RTC und oft keine NTP-Synchronisation im
  Turnier-WLAN → die Uhr driftet, der Countdown war z. B. **+1 Minute**
  zu hoch (Tablet 1 min → TV 2 min). `MonitorState` trägt jetzt
  `serverNowMs` (Server-Zeit beim Poll); `monitor.html` rechnet relativ
  dazu statt zur Pi-Uhr. Fallback auf `Date.now()` bei alten Frames.

## v0.9.28

- **Kombi-Monitor Code-Review-Fixes (v0.9.27).**
  - `/combo/state` cappt die Felderzahl jetzt serverseitig auf **3** und
    entfernt **Duplikate** — eine manuell gebaute URL `?courts=1,1,1,…`
    kann das Band-Layout nicht mehr unleserlich machen.
  - `combo.html::setVal` vereinfacht (toter Parameter entfernt) +
    Fallback `0` statt `"undefined"` in der Satz-Zelle bei
    abweichendem Schema.
- **Chromium-Übersetzungsleiste auf den Pi-Monitoren aus.** Der
  Kiosk-Aufruf in `pi/setup-monitor.sh` bekommt
  `--disable-features=Translate --disable-translate` — damit erscheint
  die „German / English / Diese Seite übersetzen?"-Leiste oben rechts
  nicht mehr.

## v0.9.27

- **Kombi-Court-Monitor: bis zu 3 Felder auf einem Bildschirm.** Ein
  großer TV kann jetzt die Live-Spielstände von 2–3 Feldern gleichzeitig
  zeigen — als horizontale Bänder untereinander, je Feld Feldname,
  Disziplin, Status (läuft/Pause/TL/frei), beide Teams (Doppel-tauglich)
  und Satzstand mit hervorgehobenem laufendem Satz. So deckt man mit
  wenigen großen Bildschirmen viele Felder ab statt ein TV pro Feld.
  - Neue `MonitorTarget`-Variante `CourtCombo { court_ids }`
    (Wire-Form `{"kind":"court_combo","court_ids":[1,2,3]}`).
  - Neue Anzeige-Seite `combo.html` + Routen `/combo` und
    `/combo/state?courts=1,2,3` (filtert die Felder-Übersicht auf die
    gewählten CourtIDs, Reihenfolge = Band-Reihenfolge). 1-s-Poll,
    Pivot (`?rotate=`), Heartbeat wie die anderen Info-Seiten.
  - Zuweisung über einen **Kombi-Dialog** im „Court-Monitore"-Bereich:
    Dropdown-Eintrag „Felder wählen…" → Modal mit Feld-Checkboxen
    (2–3, Auswahl-Reihenfolge nummeriert). Aktive Kombi wird im
    Dropdown angezeigt.
  - Cloud-Modus: wie Info/Ad LAN-only (CourtCombo hat keine einzelne
    `court_id`, wird im Relay-Filter ausgeschlossen).

## v0.9.26

- **Schnellere Umstellung weg von Info-/Werbe-Anzeigen.** Ein Pi auf
  einer Info- oder Werbe-Seite (Courtübersicht, In Vorbereitung,
  Werbung) prüfte bisher nur **alle 30 s**, ob seine Zuweisung sich
  geändert hat — beim Umschalten zurück auf ein Feld (oder ein anderes
  Target) dauerte es entsprechend lang. Im LAN ist dieser Check ein
  winziger HTTP-GET; das Intervall ist jetzt auf **1 s** gesenkt
  (`overview.html`, `preparation.html`, `ad.html`) — gleich schnell wie
  `monitor.html`. Damit wirkt **jede** Umstellung im LAN binnen ~1 s,
  egal aus welcher Anzeige heraus.

## v0.9.25

- **Werbebilder mit Anzeigenamen.** In den Einstellungen → Werbebilder
  hat jedes Bild jetzt ein freies Textfeld für seinen Anzeigenamen
  (z. B. „Sommerfest 2026", „Sponsor Hauptbruecke"). Der Name wird in
  einer separaten JSON-Datei (`court-ad-labels.json`) persistiert und
  taucht in der „Werbung"-Sektion des Court-Monitor-Dropdowns statt
  des kryptischen `ad-1234567890.jpg` auf. Bilder ohne Label fallen
  auf den Dateinamen zurück. Beim Löschen eines Bilds wird der
  zugehörige Label-Eintrag mit aufgeräumt.
- **Tauri-Command `list_court_ads` ändert Rückgabetyp** von `Vec<String>`
  auf `Vec<CourtAd>` (`{file, label}`). Frontend nutzt jetzt `CourtAd[]`
  überall. Neuer Command `set_court_ad_label` zum Speichern.
- **MonitorTarget bleibt referenziert über `file`** (nicht Label) — eine
  Umbenennung in der UI bricht keine bestehenden Pi-Zuweisungen.

## v0.9.24

- **Default-Anzeige (Logo) übernimmt das App-Header-Design.** Statt des
  Badhub-Federball-PNGs zeigt der Pi jetzt das **gleiche Icon wie die
  bts-light-App selbst** (Dashboard-Header): Federball-Emoji 🏸 in einem
  dunklen Rounded-Square mit Schatten. Darunter Wordmark „badhub.de",
  darunter klein „BTS light". Dieselbe Atem-Animation wie vorher.
- **`fonts-noto-color-emoji` in `setup-monitor.sh`.** Pi OS Lite hat
  standardmäßig nur Mono-Schriften — ohne diese Font würde das Emoji
  als leeres Kästchen rendern. Wird beim ersten Setup-Lauf
  automatisch mit installiert. Auf Pis, die schon laufen, einmalig
  manuell nachziehen: `sudo apt-get install -y fonts-noto-color-emoji`
  und Chromium reloaden.
- **Unbenutztes Logo-PNG + Route entfernt** (`/assets/badhub-logo.png`,
  `BADHUB_LOGO_PNG`, `src-tauri/assets/badhub-logo.png`) — wurde nur in
  v0.9.23 kurz gebraucht und ist jetzt durch das Emoji-Design abgelöst.

## v0.9.23

- **Default-Anzeige für unzugewiesene Pis: Badhub-Logo Vollbild.**
  Statt der bisherigen Kopplungs-Karte mit großem Code zeigt ein Pi,
  der noch keinem Feld/Info-Target zugewiesen ist, jetzt das
  Badhub-Logo zentriert mit „badhub.de"-Wordmark darunter und einer
  sanften Atem-Animation. Sieht im Verleih-Set wie „läuft" aus, nicht
  wie „eingerichtet aber nichts darauf". Logo (PNG, 4 kB) ist in die
  bts-light-Binary eingebettet, neue Route `/assets/badhub-logo.png`.
- **„Identifizieren" zeigt jetzt den Device-Code Vollbild.** Der bisherige
  Identify-Overlay-Code (gelb, blinkend) bleibt — aber jetzt die einzige
  Stelle, an der der Code groß sichtbar wird. Operator klickt „Identifi-
  zieren" im Tool, der entsprechende Pi blendet seinen Code für 10 s
  (vorher 6 s) ein. Damit ist die Pi→Code-Zuordnung sauber bedienbar
  ohne den Code immer am TV anzuzeigen.

## v0.9.22

- **Online-Status auf Info-Pages korrigiert.** Der Pi auf einer
  Info-Page (Court-Übersicht, In Vorbereitung, Werbung) wurde in der
  „Court-Monitore"-Liste bisher als **offline** angezeigt, obwohl er
  problemlos läuft. Grund: `record_monitor_poll` lief nur in
  `/monitor/state`, das von Info-Pages aber nur alle 30 s gepollt wurde
  (Reassignment-Check) — der Server hat den Pi 24 von 30 s nicht
  gesehen, das Online-Fenster ist aber nur 6 s. Beim Entfernen oder
  Wechseln der Zuweisung dauerte es entsprechend lang, bis der Pi
  wieder als online angezeigt wurde.
- **Fix:** Die Info-State-Endpoints (`/info/ad/state`,
  `/info/preparation/state`, `/health`) akzeptieren jetzt einen
  optionalen `?device=<id>`-Query-Param. Wenn der gesetzt ist, zählt
  jeder dieser Polls als Lebenszeichen — der Pi gilt durchgehend als
  online. `ad.html`, `overview.html`, `preparation.html` schicken die
  Geräte-ID jetzt mit.
- **`ad.html` pollt schneller (5 s statt 60 s).** Neue Werbebilder
  erscheinen damit auch ohne Reboot/Reassignment auf dem Pi — und der
  schnellere Poll trägt direkt zum Online-Heartbeat bei.

## v0.9.21

- **Code-Review-Fixes zum Werbe-Target (v0.9.20).**
  - `read_assignments` parsed v3 jetzt **pro Eintrag** mit
    `serde_json::Value`-Zwischenstufe statt das ganze Map auf einmal.
    Schutz vor Datenverlust bei Downgrade: bisher hätte ein User, der
    eine Werbe-Zuweisung gesetzt hat und dann auf v0.9.18/v0.9.19
    zurückrollt, **alle** Court-Zuweisungen verloren (ein einziger
    unbekannter Eintrag → Map-Parse failed → leere Map). Jetzt: nur die
    unbekannten Einträge fallen weg, bekannte bleiben. Regressionstest
    in `monitor.rs`.
  - `ad.html`: `applyState` hat ein Dirty-Tracking — der 60-s-Pool-Poll
    triggert nicht mehr unnötig Cross-Fade auf das gleiche Bild und
    resettet auch nicht das Rotations-Intervall. Im `single`-Modus
    wird `showImage` nur bei tatsächlichem File-Wechsel gerufen.
  - `ad.html`, `overview.html`, `preparation.html`: bei
    Re-Assignment-Navigation (z. B. Pi wechselt von einem Info-Target
    zu einem anderen) wird der `?rotate=…`-Pivot-Param mitgenommen.
    Bisher ging die Rotations-Einstellung jedesmal verloren.

## v0.9.20

- **Werbe-Target im Court-Monitor-Dropdown.** Pis lassen sich jetzt
  nicht nur Feldern oder Info-Displays zuweisen, sondern auch direkt
  einer Werbe-Anzeige. Im „Court-Monitore"-Dropdown gibt es eine
  dritte Sektion „Werbung" mit zwei Modi:
  - **Rotierend:** alle hinterlegten Werbebilder im Wechsel, Intervall
    aus den Court-Monitor-Einstellungen (`ad_interval_s`).
  - **Einzelbild:** ein bestimmtes Werbebild Vollbild, dauerhaft.
  Wenn keine Werbebilder hinterlegt sind, ist die ganze Sektion
  ausgegraut. Neue Anzeige-Seite `assets/ad.html` mit Cross-Fade-
  Animation; Bilderpool wird alle 60 s frisch geholt, sodass das
  Hochladen neuer Bilder ohne Neustart wirkt.
- **`MonitorTarget` erweitert** um die Varianten `AdRotation` und
  `AdSingle { file }` (Wire-Form
  `{"kind":"ad_rotation"}` und `{"kind":"ad_single","file":"…"}`). Damit
  ist der Enum nicht mehr `Copy` — wo bisher `.copied()` reichte, ist es
  jetzt `.cloned()` (zwei Stellen angepasst, sonst transparent).
  `redirect_path()` liefert für Ad-Targets Pfad+Query
  (z. B. `/info/ad?mode=single&file=…`).
- **Reassignment-robust für Ad-Single.** Wechselt der Operator das
  Einzelbild eines Pis von `a.png` auf `b.png`, vergleicht `ad.html`
  beim 30-s-Poll den vollen Pfad+Query (nicht nur `pathname`) und
  navigiert auf das neue Bild. Kein Reload-Loop, kein Hängenbleiben
  auf dem alten Bild.

## v0.9.19

- **Code-Review-Fixes zur Info-Monitor-Zuweisung (v0.9.18).** Zwei
  Edge-Cases aus dem Review nachgezogen:
  - `read_assignments` migriert die alte v2-Datei jetzt **persistierend**
    nach v3 und schreibt das Ergebnis sofort auf Platte – Folge-Lesungen
    finden direkt v3 statt v2 erneut zu migrieren. Eine vorhandene aber
    **kaputte** v3-Datei (z.B. abgebrochener Schreibvorgang) ergibt
    bewusst eine leere Map statt auf v2 zurückzufallen; sonst hätte
    eine ältere v2 die jüngeren Info-Monitor-Zuweisungen überschrieben.
    Regressionstest in `monitor.rs`.
  - `monitor.html` prüft `redirectTo` **vor** `handleCommand`. Andersrum
    konnte ein anstehender `reload`-/`identify`-Command auf einer Seite
    feuern, die im selben Tick auf eine Info-HTML wegnavigiert –
    daraus resultierte ein Reload statt der Navigation.
- **Pi Zero 2 W: Chromium-Low-RAM-Warnung dauerhaft aus.** `setup-monitor.sh`
  setzt jetzt das `--no-memcheck`-Flag des Pi-OS-Chromium-Wrappers im
  Kiosk-Aufruf. Damit erscheint die "Less than 1 GB of RAM"-Splash auf
  Pi Zero 2 W nicht mehr; auf Geräten ≥ 1 GB ist das Flag ein No-Op.
  Heute live mit zwei Pi-Zero-2-W-Monitoren parallel verifiziert.

## v0.9.18

- **Info-Monitor-Zuweisung direkt aus dem Tool.** Die „Court-Monitore"-
  Seite hat ein erweitertes Dropdown: neben den Feldern (in den
  Mehr-Hallen-`optgroup`s) steht jetzt eine Sektion „Informationen" mit
  „Courtübersicht" und „In Vorbereitung". Wechseln zwischen Feld- und
  Info-Zuweisung passiert ohne SD-Karten-Editieren — der Pi merkt den
  Wechsel beim nächsten `/monitor/state`-Poll und navigiert sich selbst
  auf die richtige Seite. Auch der Rückweg (Info → Feld) klappt
  automatisch: die Info-Pages prüfen alle 30 s gegen `/monitor/state`,
  ob ihre Zuweisung sich geändert hat.
- **Datenmodell `MonitorTarget`** (Court | InfoOverview | InfoPreparation)
  ersetzt die reine CourtID-Zuweisung. Die Datei
  `monitor-assignments-v2.json` wird beim ersten Start nach
  `monitor-assignments-v3.json` migriert (jede CourtID → `Court`-Target);
  manuelles Eingreifen ist nicht nötig.

## v0.9.17

- **Info-Monitore: Court-Übersicht und In Vorbereitung.** Neben dem
  feld-bezogenen Court-Monitor (ein TV je Feld) liefert bts-light jetzt
  zwei Hallen-weite Info-Displays unter eigenen URLs aus —
  offline-fähig, direkt aus dem BTP-Snapshot, ohne Umweg über badhub.de:
  - `…/info/overview` zeigt **alle Felder** mit Status (frei, läuft,
    Behandlung, TL-Ruf), Paarung und Sätzen, bei Mehr-Hallen-Turnieren
    je Halle ein Abschnitt. Ideal für den TL-Tisch oder einen zentralen
    Eingangs-TV.
  - `…/info/preparation` zeigt die **gerufenen und eingeplanten Spiele**
    als Liste mit gold-Pille „In Vorbereitung", Halle und „vor X Min."
    pro Aufruf. Ideal als Meeting-Point-TV je Halle.
  Beide unterstützen `?halle=<Name>` (Hallen-Filter) und
  `?rotate=90|180|270` (Pivot-Monitor, dreht per CSS-Transform — keine
  OS-Anpassung am Pi nötig). Details:
  [docs/court-monitor.md → Info-Monitor](court-monitor.md).
- **`setup-monitor.sh` versteht Pi OS Lite.** Auf Lite installiert das
  Skript jetzt selbst den X-Stack (Xorg + matchbox-WM + Chromium),
  setzt Console-Autologin auf tty1 und richtet `.xinitrc` +
  `.bash_profile`-Hook so ein, dass beim Boot automatisch der Chromium-
  Kiosk startet. Auf Desktop bleibt der bisherige `.config/autostart`-
  Pfad. Non-interaktive Aufrufe (cloud-init, `curl | bash`) werden
  graceful unterstützt.

## v0.9.16

- **Hallen-Ansage für Spiele in Vorbereitung.** Im „In Vorbereitung"-Tab
  gibt es je gerufenem Spiel einen „Ansage"-Knopf: bts-light spielt dann
  eine gesprochene Ansage ab — Gong → „In Vorbereitung." → Disziplin →
  Paarung → „Bitte in *Halle X*." Nutzt die bestehende
  Ansage-Pipeline (Gong + Web Speech), Sprache aus den Ansage-
  Einstellungen oder automatisch (≥ Hälfte international ⇒ Englisch).
  `PreparationCandidate` trägt jetzt Disziplin und Einzel-Spielernamen
  inkl. Nationalitäten — Voraussetzung für die Ansage und Grundlage für
  die Auto-Sprachwahl. Der Knopf ist nur sichtbar, wenn die Ansagen
  aktiviert sind. Details: [docs/preparation.md](preparation.md),
  [docs/announcements.md](announcements.md).
- **Doku-Reorganisation.** Eigene Feature-Dokus für Spiele in Vorbereitung
  (`docs/preparation.md`) und für die Mehr-Hallen-Architektur als
  Gesamterzählung (`docs/multi-hall.md`); Querverweise in der
  `CLAUDE.md`-Datei-Map.

## v0.9.15

- **Court-Monitor: entschiedenes Match klar anzeigen — kein Geister-Satz.**
  Bei einem in zwei Sätzen entschiedenen Best-of-3 zeigte der Monitor noch
  eine leere dritte Satz-Spalte (0:0) als „laufenden Satz", als käme noch
  ein Satz. Jetzt: sobald das Tablet die Entscheidung meldet, rendert der
  Monitor nur die wirklich gespielten Sätze (etwaiger 0:0-Geister-Satz am
  Ende fällt weg), hebt je Satz das Gewinner-Team hell hervor und markiert
  die Sieger-Hälfte mit grünem Akzent und einer 🏆. Bei Aufgabe stammt der
  Sieger aus dem gespiegelten Tablet-Zustand (`retiredWinner`).
- **„In Vorbereitung" als Überschrift im Tablet-Panel.** Die Liste der
  gerufenen Spiele heißt jetzt „In Vorbereitung" statt „Aufgerufen" —
  konsistent zum Tab- und Liveticker-Namen.

## v0.9.14

- **Spiele „in Vorbereitung" aufrufen.** Neuer Tab „In Vorbereitung" im
  Tablet-Spielzettel: Die Turnierleitung wählt eingeplante Spiele aus und
  ruft sie in die Vorbereitung – bei Mehr-Hallen-Turnieren je Halle. Ein
  aufgerufenes Spiel erscheint auf der Aufruf-Anzeige des Livetickers
  (`/live?display=next`) hervorgehoben mit „vor X Min aufgerufen", damit
  die Spieler rechtzeitig in die richtige Halle gehen. Der Aufruf lässt
  sich zurücknehmen; kommt das Spiel aufs Feld, verschwindet er von
  selbst. BTP kennt keinen Vorbereitungs-Zustand – bts-light verwaltet
  ihn selbst, wie die Walkover-Vorschläge.

## v0.9.13

- **LAN und Cloud gleichzeitig.** Die Verbindungsart war bisher ein
  Entweder-oder. Für Zwei-Hallen-Turniere lässt sich jetzt **beides
  zusammen** aktivieren: die Haupthalle (mit bts-light + BTP) bindet ihre
  Tablets und Monitore lokal per LAN an, eine zweite Halle übers
  Cloud-Relay (Internet) — beides für dieselbe Turnier-Instanz. Im
  Einrichtungs-Assistenten sind LAN und Cloud nun zwei einzeln
  schaltbare Kacheln. Bei Doppelbetrieb zeigt der Tablet-Spielzettel je
  Feld beide QR-Codes (LAN und Cloud), die Court-Monitore-Seite beide
  Adressen, und die Geräteliste führt die Geräte beider Hallen zusammen.
  Reine LAN- oder reine Cloud-Turniere verhalten sich unverändert;
  bestehende Konfigurationen laden weiter.

## v0.9.12

- **Spielzettel: Zurück-Button im Setup war riesig.** Der „← Zurück ·
  Back"-Button im Aufstellungs-Assistenten füllte durch eine geerbte
  Flex-Regel die ganze Höhe des Fensters. Jetzt eine normal große
  Schaltfläche.

## v0.9.11

- **Court-Monitor: Spielernamen aus BTP exakt getrennt.** Der Monitor
  bezieht Vor- und Nachnamen jetzt direkt aus BTP, statt den Nachnamen am
  letzten Wort zu raten. Die Broadcast-Anzeige (Vorname klein, Nachname
  groß) stimmt damit auch bei mehrteiligen Nachnamen wie „van der Berg".

## v0.9.10

- **Installer legt die Firewall-Regel automatisch an.** Bei einer
  Neuinstallation richtet das Setup die eingehende Windows-Firewall-Regel
  für den Tablet-Server (Port 8088) selbst ein — die „Zugriff zulassen?"-
  Abfrage beim ersten Start entfällt. Es kommt einmalig eine
  Windows-Sicherheitsabfrage während der Installation. Greift nur bei der
  **interaktiven Installation**, nicht beim stillen Auto-Update — eine
  bestehende Installation bekommt die Regel also erst, wenn der Installer
  einmal von Hand ausgeführt wird.

## v0.9.9

- **Schließen beendet bts-light wirklich.** Das Fenster-Schließen-Kreuz
  beendet die App jetzt sauber, statt sie unsichtbar im Hintergrund
  weiterlaufen zu lassen — kein hängender Prozess mehr im Task-Manager.
  Läuft gerade ein Liveticker, fragt bts-light vorher zur Sicherheit
  nach. Für Hintergrundbetrieb das Fenster wie gewohnt minimieren.

## v0.9.8

- **Liveticker: Halle pro Feld im Push.** Der Liveticker-Push (`tset`)
  überträgt jetzt zu jedem Feld seine Halle — Grundlage für den nach
  Hallen getrennten Liveticker-Monitor auf badhub.de
  (`/live?display=monitor`). Noch keine sichtbare Änderung; die
  badhub-Seite folgt.

## v0.9.7

- **Mehr-Hallen-Unterstützung: Hallen sichtbar (Schritt 4–5/7).** Bei
  Turnieren in mehreren Hallen zeigt der Court-Monitor jetzt „Halle 2 ·
  Feld 6" statt nur des Feldnamens, das Tablet trägt dieselbe Bezeichnung.
  Die Felder-Übersicht, die QR-Code-Liste und die Geräte-Zuweisung im
  Dashboard sind nach Halle gruppiert. Ein-Hallen-Turniere bleiben
  unverändert — kein Hallen-Präfix, keine Gruppierung.

## v0.9.6

- **Mehr-Hallen-Unterstützung: Felder eindeutig per BTP-ID (Schritt 2–3/7).**
  bts-light unterscheidet Spielfelder jetzt über ihre stabile BTP-interne
  ID statt über den Feldnamen — durchgängig in Tablet-Server, Relay und
  Oberfläche. Damit verschmelzen bei Mehr-Hallen-Turnieren „Halle 1 ·
  Feld 1" und „Halle 2 · Feld 1" nicht mehr; alle Felder funktionieren
  unabhängig. Ein-Hallen-Turniere verhalten sich unverändert.
- **Einmalig nach diesem Update:** Die Court-Monitor-Geräte müssen ihren
  Feldern einmal neu zugewiesen werden (die alte Zuordnung hing am
  Feldnamen). Die Geräte erscheinen automatisch wieder in der Geräteliste.
  Tablets, die während des Updates geöffnet bleiben, einmal neu laden.

## v0.9.5

- **Tablet-Spielzettel: zwei Tabs.** Die Seite ist jetzt in „Übersicht"
  (Live-Stand aller Felder mit Tablet-Verbindung und Akku) und „QR-Codes"
  (Adressen zum Einrichten der Tablets) getrennt — übersichtlicher,
  gerade bei vielen Feldern.

## v0.9.4

- **Vorbereitung Mehr-Hallen-Unterstützung (Schritt 1/7).** bts-light liest
  jetzt die Standorte (Hallen) und die Feld-IDs aus BTP aus — Grundlage
  dafür, dass Turniere in mehreren Hallen künftig automatisch nach Halle
  getrennt angezeigt werden. Noch keine sichtbare Änderung; der Fahrplan
  steht in [roadmap.md](roadmap.md).
- **Diagnose-Log: Turnier-Topologie.** Das Log nennt bei jeder Änderung
  „N Hallen, M Felder, K Matches" — hilft bei Einrichtung und Fehlersuche.

## v0.9.3

- **Court-Monitor: Spielernamen im Broadcast-Stil.** Namen erscheinen
  jetzt zweizeilig — Vorname klein darüber, Nachname groß darunter, wie in
  Sport-Übertragungen. Lange Doppel-Namen bleiben dadurch aus der Distanz
  gut lesbar; die frühere Initialen-Kürzung entfällt. Details:
  [court-monitor.md](court-monitor.md).

## v0.9.2

- **Spielzettel: Zurück-Schritt im Match-Setup.** Der Aufstellungs-
  Assistent (Seitenwahl → Aufschlag → Annahme) hat ab Schritt 2 einen
  „← Zurück · Back"-Button. Eine falsch getippte Wahl lässt sich so
  korrigieren, ohne das Match neu zuweisen zu müssen.
- **Spielzettel: zweisprachige Beschriftung (DE/EN).** Titel und Hinweise
  des Setup-Assistenten erscheinen jetzt Deutsch und Englisch – für die
  wachsende Zahl internationaler Spieler:innen.
- Details: [tablet.md](tablet.md).

## v0.9.1

- **Court-Monitor: Spieldauer in der Kopfzeile.** Neben der Feldnummer
  zeigt der Monitor optional die laufende Spieldauer (Minuten, mit
  Stoppuhr-Symbol). Im Setup ein-/abschaltbar; sichtbar, sobald ein
  Tablet das Feld zählt.
- **Court-Monitor: Werbung im Leerlauf abschaltbar.** Neue Option
  „Werbung im Leerlauf anzeigen". Aus → ein freies Feld zeigt eine
  neutrale Leerlauf-Seite statt der Werbebilder.
- **Court-Monitor: lange Namen werden automatisch gekürzt.** Läuft ein
  Name über seine Spalte (häufig bei Doppeln mit langen internationalen
  Namen), kürzt der Monitor die Vornamen auf Initialen
  („Ajay Kumar Mandapati" → „A. K. Mandapati"); der Nachname bleibt voll.
- **Court-Monitor: Layout-Auswahl vorbereitet.** Das Anzeige-Layout ist
  jetzt im Setup wählbar (aktuell „A — Geteilt"); Grundlage für weitere
  Layouts. Abgeschlossene Sätze werden etwas größer dargestellt.
- Details: [court-monitor.md](court-monitor.md).

## v0.9.0

- **Court-Monitor: fester Name `bts-light.local` (mDNS).** Der Turnier-PC
  meldet sich im LAN-Modus unter dem festen Namen `bts-light.local` im
  Netz. Tablets und Court-Monitore erreichen ihn darüber, **ohne seine
  IP-Adresse zu kennen** – es braucht keine feste IP mehr, weder im
  Router noch am Laptop. Die Monitor-Adresse
  `http://bts-light.local:8088/monitor` ist damit in jedem Turnier-WLAN
  dieselbe – die Grundlage für ein Master-Image, das ohne Anpassung auf
  jedem Pi läuft. Details: [court-monitor.md](court-monitor.md).

## v0.8.2

- **Court-Monitor: Satzstand bleibt bei kurzem Tablet-Aussetzer stehen.**
  Schloss man am zählenden Tablet kurz den Browser, sprang der Monitor
  auf 0:0 und zeigte den Stand erst beim Wiederverbinden erneut. Ursache:
  ein erneutes Zuweisen desselben Matches (Tablet-Reconnect) setzte den
  gemerkten Satzstand zurück. Relay und LAN-Server halten jetzt den
  zuletzt bekannten Stand – zurückgesetzt wird nur bei echtem
  Match-Wechsel.
- Cloud-Monitor-Adresse korrigiert (`/bts-relay`-Pfad fehlte), Werbe-
  Upload-Limit am Server angehoben – beides bereits am Relay/Server
  ausgerollt.

## v0.8.1

- **Court-Monitor: stabile Geräte-ID per Pi-Seriennummer.** Der Pi-Kiosk
  übergibt jetzt die Hardware-Seriennummer als Geräte-ID. Damit lässt
  sich eine fertig eingerichtete SD-Karte beliebig auf weitere Pis
  klonen, ohne dass sich Geräte eine ID teilen – die Grundlage für ein
  „Master-Image" zur einfachen Verteilung. Anleitung:
  [pi-setup.md](pi-setup.md).

## v0.8.0

- **TV-Verwaltung für die Court-Monitore.** Monitore sind jetzt generische
  Geräte: Alle Raspberry Pis bekommen *dieselbe* Adresse (`…/monitor`) und
  zeigen beim Start einen Kopplungs-Code. Auf der neuen Seite
  **„Court-Monitore"** im Tool weist die Turnierleitung jedem Gerät ein
  Feld zu (jederzeit umstellbar), sieht den Online-Status und löst per
  Fernbefehl **„Identifizieren"** (Code groß einblenden) und **„Neu laden"**
  aus – in LAN und Cloud. Die feste Adresse `…/court/<Feld>/display`
  bleibt als Direkt-Variante erhalten. Details:
  [court-monitor.md](court-monitor.md).
- **Live-Vorschau der Anzeige-Optionen** im Court-Monitor-Setup –
  Disziplin/Runde/Spielnummer/Pausen-Timer wirken sofort sichtbar.
- Über-Dialog: Mitwirkende korrigiert (Tim Lehr; Philipp Hagemeister als
  „Visionär einer digitalen Turnierausrichtung").

## v0.7.0

- **Court-Monitor – TV-Anzeige am Spielfeld**: Pro Feld eine read-only
  Anzeige (Raspberry Pi, 32"–55"), die zwischen zwei Zuständen umschaltet:
  Werbung im Leerlauf, Match-Ansicht sobald ein Spiel aufs Feld kommt. Die
  Match-Ansicht („A — Geteilt") zeigt Spielernamen mit Landesflaggen, den
  Satzstand, die aufschlagende Mannschaft (eingefärbt) und einen
  Retro-Pausen-Countdown im Klappanzeigen-Stil. Werbebilder werden im Tool
  hochgeladen (ein gemeinsamer Satz für alle Felder); Wechsel-Intervall und
  Anzeige-Optionen sind einstellbar. Funktioniert im LAN- und im
  Cloud-Modus. Details: [court-monitor.md](court-monitor.md).

## v0.6.0

- **Sprachansagen für Feld-Aufrufe**: Wird in BTP ein Spiel auf ein Feld
  gezogen, sagt bts-light es über die PC-Lautsprecher an – Gong, Feld,
  Disziplin (Herren-/Dameneinzel, Herren-/Damendoppel, Mixed) und die
  Paarung. Deutsch, Englisch oder automatisch (Englisch, wenn mindestens
  die Hälfte der Spieler international ist); Stimmen und Tempo einstellbar.
  Details: [announcements.md](announcements.md).

## v0.5.0

- **Kampflose Wertung nach Aufgabe**: Gibt eine Mannschaft während eines
  Spiels auf und hat in derselben Disziplin noch weitere, ungespielte
  Spiele, blendet bts-light ein Fenster ein und schlägt vor, diese
  kampflos (Walkover) für den jeweiligen Gegner zu werten. Die
  Turnierleitung wählt die betroffenen Spiele aus und bestätigt – erst
  dann gehen sie mit `ScoreStatus = 1` nach BTP. Maßgeblich ist nur die
  Disziplin der Aufgabe; spielt ein Doppelpartner in einer anderen
  Disziplin mit anderem Partner, bleibt das unberührt.
- **Heartbeat**: bts-light meldet sich auch im Leerlauf alle 60 s beim
  Liveticker. So erkennt badhub.de ein laufendes Turnier zuverlässig als
  „live" – und kennzeichnet es als beendet, sobald bts-light geschlossen
  wird (kein Heartbeat mehr).
- **Versionsanzeige & Mitwirkende**: Fußzeile mit der installierten
  Version und ein „Über"-Dialog, der die Pioniere der BTS-Community
  würdigt – Philipp Hagemeister (Idee & Begründung), Tobias Lehr, letilo.

## v0.4.6

- **Kopier-Button** für die Tablet-Adressen in der Tablet-Spielzettel-
  Seite – die URL lässt sich jetzt in die Zwischenablage kopieren.
- Dieses Changelog angelegt.

## v0.4.5

- **Tablet-Übernahme mit laufendem Spielstand**: Das aktive Tablet
  spiegelt seinen Spielzustand laufend an den Server. Übernimmt ein
  anderes Gerät den Court, setzt es das laufende Spiel mit aktuellem
  Stand fort – statt bei 0:0 zu beginnen.
- Sieger-Wahl bei Aufgabe als große Buttons (vorher zu kleiner Text).

## v0.4.4

- **Spiel abbrechen / Aufgabe**: In der Behandlungspause beendet
  „Spiel abbrechen" das Match per Aufgabe – Teilstand wird übernommen,
  der Sieger manuell gewählt, das Ergebnis geht mit Status „retired"
  (`ScoreStatus = 2`) nach BTP.

## v0.4.3

- **Spieldauer** als MM:SS-Uhr in der Tablet-Kopfzeile.
- **Verletzungs-Button** (✚): unterbricht das Spiel, meldet es; das Feld
  wird in der bts-light-Felder-Übersicht hervorgehoben.
- **Turnierleitung-rufen-Button** (📣): Popup deutsch/englisch; Meldung
  erscheint app-weit in bts-light mit Feldnummer.
- **Tablet-Übernahme**: ein aktives Tablet pro Court; ein zweites Gerät
  zeigt „Feld wird bereits geschiedst" + Übernehmen.
- Zuvor (Zwischen-Deploys): Einzel-Court-Grafik-Fix (Name nicht doppelt),
  Ergebnis-Übermittlung mit automatischem Wiederholen bis zur Bestätigung.

## v0.4.2

- **Offizielle Pausen** (BWF): 60 s bei 11 Punkten, 120 s zwischen den
  Sätzen, je mit Countdown und „Weiterspielen".
- **Akkustand** der Tablets in der Felder-Übersicht (Android/Chrome).
- Moduswechsel LAN/Cloud greift sofort (Sync-Neustart beim Speichern).

## v0.4.1

- Oberflächen-Politur: Menü-/Button-Icons, Tooltips, modernere Optik.
- Cloud-Hinweis bei „Tablet-Spielzettel" für gesperrte Netze.

## v0.4.0

- **Cloud-Relay**: Tablets erreichen bts-light wahlweise direkt im LAN
  oder über einen Relay auf badhub.de. Der Cloud-Weg nutzt nur
  ausgehende Verbindungen und funktioniert auch hinter gesperrten
  Firmen-Firewalls. Umschaltbar im Setup. Details:
  [cloud-relay.md](cloud-relay.md).

## v0.1 – v0.3

Grundlagen: BTP-Anbindung (TP-Network-Protokoll), Badhub-Liveticker-Push,
Sync-Engine, Setup-Wizard und Dashboard, Auto-Update, digitaler
Tablet-Spielzettel im LAN, Diagnose-Logs, Single-Instance.
