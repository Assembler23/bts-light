# 0112 — Ferne Halle: Träger als Vorgabe, Monitore am Slave-PC zuordnen

- **Status:** accepted
- **Datum:** 2027-01-02
- Ändert [ADR 0048](0048-substrom-adressierung-traeger.md): Vorgabe des Trägers und der
  Punkt „kein schreibender Rückkanal"; ergänzt [ADR 0049](0049-kombi-ausrichtung-eigene-geraete-datei.md)

## Kontext

Turnier am 02.01.2027, zwei Hallen ohne gemeinsames Netz:

1. In der fernen Halle ließ sich an den Kiosk-Tablets kein Feld antippen. Ohne Träger verlinkt die
   Feldwahl des Slave-PCs auf badhub.de; die Kiosk-App lässt nur Adressen des gefundenen PCs zu und
   verwirft den Tipp stumm. Mit `slave_mux.enabled = true` lief die Halle.
2. Monitore der fernen Halle melden sich dort an, zuordnen konnte sie nur der Turnier-PC — jede
   Änderung war ein Anruf in die andere Halle.

## Entscheidung

1. **Der Träger ist die Vorgabe.** Bestehende `config.json` tragen ein nie gewähltes
   `enabled: false`; `load_from` stellt sie einmal um (Merker `vorgabe_uebernommen`). Danach gilt der
   Schalter in den Einstellungen („Geräte dieser Halle über diesen PC verbinden").
2. **Ein schmaler Rückkanal nur für Monitore.** Der Slave-PC schickt `POST /{ns}/monitor/auftrag`
   (zuweisen, identifizieren, neu laden). Der Relay reicht ihn als `RelayFrame::MonitorAuftrag`
   weiter und gibt die Quittung zurück (Muster Meetingpoint-Check-in). **Der Turnier-PC prüft und
   schreibt** — mit demselben Code und in dieselben Dateien wie seine Oberfläche
   (`monitor::zuweisung_setzen`). Relay und Slave halten keinen eigenen Stand.
3. **Grenzen prüft der Turnier-PC:** nur Geräte, die sich gerade über die Cloud melden und nicht in
   seinem eigenen Netz hängen; nur Felder der genannten Halle; nur Anzeigen aus einer Positivliste.
   Der Relay weist fremde Geräte vorher ab und deckelt (4 offen, 5 je Sekunde und Turnier).
4. **Die Kombi-Ausrichtung reist im `MonitorControl` mit** (`comboVertical`). Für einen Turnier-PC
   bis v0.9.498 liest der Relay weiter die Liste `/opt/bts-relay/kombi-nebeneinander.txt`.

## Alternativen

- **Zuweisungen am Relay mischen** (hallenbegrenztes Merge): zwei Wahrheiten, und nach einem
  Relay-Neustart fehlte die eine. Verworfen.
- **TL-Web erweitern:** braucht je Helfer ein gekoppeltes Gerät; der Slave-PC steht schon da.
- **Kiosk-App für badhub.de öffnen:** braucht eine Neuinstallation auf jedem Tablet. Bleibt als
  zweite Absicherung möglich.

## Konsequenzen

- Der Slave-PC ist jetzt überall der einzige Weg seiner Halle und muss durchlaufen.
- Das Update stellt beim ersten Start um. Ein Herkunftswechsel kostet ein noch nicht übertragenes
  Ergebnis — Update also zwischen zwei Turnieren einspielen.
- **Zugang:** Der Kopplungs-Code steckt in jeder Cloud-Adresse eines Tablets oder Monitors. Wer
  einen solchen Link kennt, kann jeden Monitor umstellen oder neu laden, der sich über die Cloud
  meldet, und die Zuordnung durch Dauerfeuer blockieren (der Takt gilt je Turnier). Derselbe Code
  erlaubt schon heute, als Tablet Ergebnisse zu melden — das wiegt schwerer. Die genannte Halle ist
  eine Angabe des Absenders: Sie schützt vor Versehen, nicht vor Vorsatz.
- **Deckel:** Geräte melden sich ohne Anmeldung, Kennungen lassen sich also erfinden. Ab 200
  gespeicherten Geräten legt ein Auftrag der fernen Halle kein neues mehr an — sonst überschritte die
  Steuerung den Deckel des Relays (256) und fiele für alle Cloud-Monitore aus.
- **Mehrere ferne Hallen:** Ein Monitor ohne Feld trägt keine Halle und steht deshalb in der Liste
  jeder fernen Halle. „Identifizieren" zeigt, welcher es ist.
- Verträglich: Ein alter Turnier-PC meldet `fernAuftraege` nicht, der Relay antwortet sofort mit
  „bitte aktualisieren". Ein alter Relay antwortet 404, der Slave-PC erklärt es.
