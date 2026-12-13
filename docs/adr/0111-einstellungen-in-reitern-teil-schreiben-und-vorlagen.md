# 0111 — Einstellungen in Reitern: Teil-Schreiben, Betriebsteil im Takt, Vorlagen im Kern, Erststart wie bisher

- **Status:** accepted
- **Datum:** 2026-12-13
- **Spec:** [features/einstellungen-entschlacken.md](../features/einstellungen-entschlacken.md)

## Kontext

Alle Einstellungen stehen auf einer Seite (`SetupWizard.tsx`), die beim Speichern die ganze Config
schreibt und die Übertragung neu startet. Die Sync-Schleife arbeitet mit einer Kopie der Config vom
Start (`commands.rs:3999`); nur das Turnierlogo wird je Durchlauf nachgezogen. Ein Neustart setzt die
Merker der SyncEngine zurück. Die Config entsteht im Frontend Feld für Feld (`buildConfig`); fehlende
Felder fallen auf den Rust-Standard. Andere Seiten schreiben mit `saveConfig({...config, x})` und
riskieren, mit einem alten Stand neuere Änderungen zu überschreiben; `keep_host_managed_fields`
schützt nur eine feste Liste.

Verteilt man die Einstellungen auf mehrere Reiter, entstehen vier Fragen: Wie wird gespeichert, wann
wirkt ein Schalter, wo leben Vorlagen, wie wird der Erststart erkannt.

## Entscheidung

1. **Teil-Schreiben über einen typisierten Command.** `config_teile_setzen(teile: Vec<ConfigTeil>) -> AppConfig`
   mit `#[serde(tag = "abschnitt")] enum ConfigTeil` (Modul `config_teile.rs`). Jede Variante **mischt**
   ihren Teil unter der Config-Sperre (`mutate_config_at`) in den Bestand. Die Nebenwirkungen von
   `save_config` (SR-Schalter, Pause-Aufhebung, Testsystem, TP-Takt, Logo-Push) wandern in
   `nach_config_aenderung(state, &alt, &neu)`, das beide Wege aufrufen. Funktions-Reiter starten die
   Übertragung nicht neu; der Knopf unter Einstellungen (nur globale Felder) bleibt „Speichern & neu starten“.
2. **Betriebsteil im Sync-Takt.** `AppConfig::betrieb_uebernehmen` zieht in jedem Durchlauf eine feste
   Liste aus der geteilten Config in die Sync-Kopie: `auto_assign`, `print`, `scorekeeper`, `prediction`,
   `checkin` (ohne GUID), `discipline_hall_rules`, `call_timer`, `tl_web.enabled`. Verbindungsfelder,
   Quelle, Meetingpoint und `hall_prefill` bleiben eingefroren und wirken nach einem Neustart.
3. **Vorlagen im Kern.** `vorlagen.rs` (rein) berechnet Vorschau und Anwendung aus derselben Funktion;
   Commands `vorlage_vorschau` und `vorlage_anwenden` (atomar über `mutate_config_at` +
   `nach_config_aenderung`). Die Regeln (Quelle × Vorlage, Slave, Pflichtangaben wie die
   Check-In-GUID nach `checkin_bereit`) gibt es nur einmal.
4. **Erststart wie bisher.** Das Gate in `App.tsx` (badhub-Passwort, GUID außer am Slave) bleibt;
   neu ist nur, dass bei fehlender GUID der Assistent direkt im Liveticker-Schritt beginnt. Kein neues
   Config-Feld.

## Alternativen

- **Speichern je Reiter mit Neustart** — einfach, aber jedes Speichern setzt die Merker der SyncEngine
  zurück (Feldtest-Bugs 22.08.2026). Verworfen.
- **Teil-Schreiben ohne Betriebsteil-Übernahme, nur Hinweis „wirkt nach Neustart“** — dann wirkt
  „Automatische Feldvergabe aus“ nicht, bis jemand neu startet; die Automatik legt weiter Spiele auf.
  Verworfen.
- **Ein Entwurf über alle Reiter mit einer Speichern-Leiste** — erhält das Ganz-Schreiben samt Neustart
  und zeigt in einem Reiter Ungespeichertes aus anderen. Verworfen.
- **Je Abschnitt ein eigener Command** — rund 15 Commands, Nebenwirkungen in jedem kopiert. Verworfen.
- **Weiter `saveConfig({...config})`** — alte Stände überschreiben neue. Verworfen.
- **Vorlagen in TypeScript** — nicht atomar, GUID-Regel doppelt, kein Rust-Test. Verworfen.
- **Erststart über neues Config-Feld** — Datenformat-Änderung und Migration für bestehende Installationen.
  **Über localStorage** — geht beim Zurücksetzen des WebView verloren. Beide verworfen.

## Konsequenzen

- Schalter in Funktions-Reitern wirken ohne Neustart; Meetingpoint und globale Felder sagen ausdrücklich
  „wirkt nach Neustart der Übertragung“.
- Der Sync-Takt hat einen zweiten Nachzug neben dem Logo; er gilt am Desktop und kopflos gleich.
- Zwei Schreibweisen bestehen nebeneinander, bis die Ansage-Seiten und das Dashboard umgestellt sind
  (Roadmap); `keep_host_managed_fields` bleibt dafür bestehen.
- Das Config-Format ändert sich nicht; ältere Versionen lesen die Config unverändert.
- Anders als das Speichern der ganzen Seite **behält** das Ausschalten der Turnierleitungs-Oberfläche über
  einen Teil die gekoppelten Geräte (wie schon `tl_web_set_enabled`): Eine Vorlage soll keine Zugänge
  vernichten. Beim Wiedereinschalten gelten die alten Zugänge wieder.
- Der Meetingpoint wird nicht nachgezogen; Tablet und TL-Web lesen ihn aber live. Damit beide nie
  auseinanderlaufen, speichert der Meetingpoint-Abschnitt im Reiter Spielbetrieb **mit** Neustart der
  Übertragung (wie der Knopf unter Einstellungen).
