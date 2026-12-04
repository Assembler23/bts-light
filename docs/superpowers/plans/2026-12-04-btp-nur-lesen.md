# BTP nur lesen – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Schalter „BTP nur lesen“: bts-light liest BTP und pusht an badhub, schreibt aber nie nach BTP.

**Architecture:** Neues Feld `AppConfig.btp_nur_lesen`. Der Riegel sitzt in den Schreib-Weichen von `src-tauri/src/quelle/mod.rs` (vor jedem Socket). `schreiben_moeglich`/`nachschub_moeglich` werden falsch, damit die Automatiken in `sync.rs` schweigen statt jeden Takt zu warnen. UI: Haken im SetupWizard, Marke im Dashboard.

**Tech Stack:** Rust (Tauri 2), React 19 + TS.

**Spec:** `docs/features/btp-nur-lesen.md`

## Global Constraints

- Default `false`; altes `config.json` ohne Feld lädt als `false` (`#[serde(default)]`).
- Fehlertext wortgleich: `BTP ist auf „nur lesen“ gestellt – Eingaben im führenden Programm.`
- Bei Quelle badhub/Punktspiel hat der Schalter **keine** Wirkung (nur `QuelleArt::Btp`).
- BTP-Verhalten ohne Schalter byte-gleich.
- Kommentare Deutsch; `cargo test` + `cargo clippy -- -D warnings` + `npm run build` grün.
- Version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json` gemeinsam bumpen (beim Merge festlegen).

## Review Focus

- Alte Nachschub-Datei `btp-retry.json` aus einem früheren Turnier liegt noch auf der Platte → `flush_btp_retries` darf sie im Nur-Lese-Modus nicht abarbeiten (Test in Task 2).
- Gerufenes Spiel (Aufruf am Desktop) → `reconcile_highlights` darf keine gelbe Marke schreiben und nicht jeden Takt warnen (Test in Task 2).
- Tablet sendet Ergebnis → Ablehnung mit dem Text, **kein** Eintrag in der Nachschub-Queue (Test in Task 1 über `write_result_settled` + `nachschub_moeglich`).
- Schalter gesetzt, Quelle badhub → badhub-Schreibwege unverändert (Test in Task 1).
- Slave-Modus + Schalter → nichts kaputt (Slave schreibt ohnehin nicht; keine Extra-Prüfung nötig).

---

### Task 1: Config-Feld + Riegel in den Weichen

**Files:**
- Modify: `src-tauri/src/config.rs` (Feld in `AppConfig` neben `slave_mode`, Default `false`)
- Modify: `src-tauri/src/quelle/mod.rs` (Helfer, Weichen, Tests)
- Modify ggf.: `release/datenformat.json` + `src-tauri/tests/datenformat_abdruck.rs` (falls der Abdruck rot wird)

**Interfaces:**
- Produces: `AppConfig.btp_nur_lesen: bool`; `pub fn quelle::btp_nur_lesen(config: &AppConfig) -> bool` (true nur bei `QuelleArt::Btp && config.btp_nur_lesen`); `pub const quelle::NUR_LESEN_TEXT: &str`.

- [ ] **Step 1: Failing tests in `quelle/mod.rs`**
  - `nur_lesen_schreibt_nie_nach_btp`: Lauscher wie `badhub_mit_lauscher`, aber `quelle: Btp, btp_nur_lesen: true`. Alle fünf Weichen aufrufen → jede `Err(NUR_LESEN_TEXT)` (Highlight ebenfalls `Err`); nach 50 ms `zaehler == 0`; `!tablet.btp_retry_pending(7)`; `!schreiben_moeglich`, `!nachschub_moeglich`; `btp_dienste` bleibt `true` (TP-Upload liest nur).
  - `nur_lesen_wirkt_nicht_bei_badhub`: Quelle Badhub + Schalter → `btp_nur_lesen(&c) == false`, Highlight weiter `Ok(0)`.
  - `alte_config_ohne_feld_liest_false`: JSON ohne `btp_nur_lesen` deserialisieren → `false`.
- [ ] **Step 2:** `cargo test -p bts-light quelle::tests::nur_lesen` → FAIL (Feld fehlt).
- [ ] **Step 3:** Feld + Helfer + Konstante; in jeder der fünf Weichen am Anfang `if btp_nur_lesen(config) { return Err(NUR_LESEN_TEXT.into()); }`; `schreiben_moeglich`/`nachschub_moeglich` im BTP-Arm `!config.btp_nur_lesen`.
- [ ] **Step 4:** Tests + gesamtes `cargo test` (inkl. `datenformat_abdruck`) → PASS; bei rotem Abdruck Abdruck + `rueckwaerts_lesbar_ab` laut Testmeldung eintragen.
- [ ] **Step 5:** Commit `feat(btp): Schalter „BTP nur lesen“ sperrt alle Schreibwege`.

### Task 2: Automatiken in der Sync-Schleife schweigen

**Files:**
- Modify: `src-tauri/src/sync.rs` (`reconcile_highlights` ~840, Aufruf `flush_btp_retries` ~2566)

**Interfaces:**
- Consumes: `quelle::schreiben_moeglich`, `quelle::nachschub_moeglich` aus Task 1.

- [ ] **Step 1: Failing tests** (im bestehenden Testmodul von `sync.rs`):
  - `nur_lesen_schreibt_keine_aufrufmarke`: SyncEngine, Config Btp + Schalter, Lauscher-Port, gerufenes Spiel im Snapshot → `reconcile_highlights` → Lauscher 0 Verbindungen, `highlight_written` unverändert.
  - `nur_lesen_arbeitet_alten_nachschub_nicht_ab`: Retry-Eintrag vorab anlegen, `flush_btp_retries` über den Aufrufpfad → Lauscher 0, Eintrag bleibt liegen.
- [ ] **Step 2:** Tests → FAIL (Highlight versucht Write → Weiche liefert Err, aber Warnung; Flush versucht).
- [ ] **Step 3:** Am Anfang von `reconcile_highlights` `if !crate::quelle::schreiben_moeglich(config) { return; }`; Flush-Aufruf nur bei `nachschub_moeglich(config)`.
- [ ] **Step 4:** `cargo test` → PASS; `cargo clippy --all-targets -- -D warnings` sauber.
- [ ] **Step 5:** Commit `feat(sync): im Nur-Lese-Modus keine Aufrufmarke und kein Nachschub`.

### Task 3: Oberfläche + Doku

**Files:**
- Modify: `src/types.ts` (`btp_nur_lesen?: boolean` in `AppConfig`)
- Modify: `src/pages/SetupWizard.tsx` (State + Haken im BTP-Teil des Abschnitts „grundlagen“, nur bei Quelle BTP sichtbar; in den Speicher-Payload)
- Modify: `src/pages/Dashboard.tsx` (Marke „nur lesen“ neben dem BTP-/Verbindungsstatus, wenn `config.btp_nur_lesen && quelle === "btp"`)
- Modify: `docs/einstellungen.md` (Abschnitt mit `<!-- pruef: "BTP nur lesen" in src/pages/SetupWizard.tsx -->`), `docs/btp_protocol.md` (Schreibwege-Sperre), `docs/oberflaechen.md` (Marke, mit Anker), `docs/roadmap.md`, `docs/changelog.md`, Spec-Status → „freigegeben/umgesetzt“.
- Modify: Versionsdateien (drei).

- [ ] **Step 1:** Haken-Beschriftung **„BTP nur lesen“**, Erklärsatz: „Ein anderes Programm trägt die Ergebnisse in BTP ein. bts-light liest nur und schickt den Stand an den Liveticker – keine Feldvergabe, keine Ergebnisse, keine Farben nach BTP.“
- [ ] **Step 2:** `npm run build` → fehlerfrei; `node scripts/test-handbuch-fakten.mjs` → grün.
- [ ] **Step 3:** Commit `docs+ui: BTP nur lesen im Setup, Dashboard und Handbuch`.
- [ ] **Step 4:** code-reviewer-Subagent über den ganzen Branch; Befunde einarbeiten.
