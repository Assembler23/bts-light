//! Tauri-Commands – die Brücke zwischen der WebView-Oberfläche und dem
//! Rust-Kern. Enthält außerdem die Hintergrund-Polling-Schleife.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use relay_proto::{MonitorCommandKind, MonitorDeviceInfo};

use crate::badhub::push;
use crate::badhub::tp_takt::UploadAusgang;
use crate::btp::client;
use crate::config::{AppConfig, ConnectionMode};
use crate::sync::{SyncEngine, SyncOutcome};
use crate::tablet::state::TabletState;

/// Abstand zwischen zwei Poll-Push-Zyklen.
const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Beendet einen Nebentakt, sobald der Task endet, der ihn gestartet hat —
/// auch beim Abbruch (`Drop` läuft dann ebenfalls). Ein fallengelassenes
/// `JoinHandle` beendet in Tokio nichts, es löst die Aufgabe nur ab; ohne
/// diesen Wächter hinterließe jedes Stoppen/Starten der Übertragung einen
/// weiteren Takt, der bis zum Programmende weiterliefe. Gleiches Muster wie
/// `TaktWaechter` in `tablet/server.rs`.
struct TaktWaechter(tauri::async_runtime::JoinHandle<()>);

impl Drop for TaktWaechter {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Status der Sync-Schleife, wie ihn das Dashboard anzeigt.
#[derive(Clone, Serialize)]
pub struct SyncStatus {
    /// Läuft die Hintergrund-Schleife?
    pub running: bool,
    /// Grobkategorie: `idle` | `ok` | `btp_error` | `push_error`.
    pub kind: String,
    /// Menschenlesbare Meldung.
    pub message: String,
    /// Zeitpunkt des letzten Zyklus (Unix-Millisekunden).
    pub updated_at_ms: u64,
    /// Der letzte Zyklus lief durch und hat seinen Stand beim badhub-Sender
    /// abgeliefert. Dann sagt beim Abruf die Lage des Senders, was in der
    /// Zeile steht (siehe `get_status`) — sonst der Zyklus selbst (BTP-Fehler
    /// hat Vorrang). Nicht fürs Frontend.
    #[serde(skip)]
    pub abgeliefert: bool,
}

impl Default for SyncStatus {
    fn default() -> Self {
        Self {
            running: false,
            kind: "idle".to_string(),
            message: "Nicht verbunden".to_string(),
            updated_at_ms: 0,
            abgeliefert: false,
        }
    }
}

/// Geteilter App-Zustand, von Tauri verwaltet.
#[derive(Default)]
pub struct AppState {
    /// Zuletzt geladene bzw. gespeicherte Konfiguration.
    ///
    /// **Bewusst `Arc<Mutex<_>>`, nicht nur `Mutex<_>`:** Dasselbe Arc wird
    /// 1:1 an `ServerCtx` gereicht (Konstruktion in `start_sync`/`run_sync`)
    /// — LAN-Server, Relay-Client UND alle Tauri-Commands (`save_config`,
    /// `tl_device_add`, … über `mutate_config`) mutieren so denselben
    /// In-Memory-Stand statt zweier getrennter, gegeneinander driftender
    /// Kopien. Vorher schrieb `ServerCtx::mutate_app_config` (Panel-Profile,
    /// ADR 0025) direkt an der Platte vorbei am In-Memory-Stand — ein Lost-
    /// Update, sobald danach `mutate_config`/`save_config` seinen eigenen
    /// (veralteten) In-Memory-Stand komplett zurückschrieb.
    pub config: Arc<Mutex<AppConfig>>,
    /// Aktueller Status der Sync-Schleife.
    pub status: Mutex<SyncStatus>,
    /// Handle der laufenden Polling-Schleife, falls aktiv.
    pub sync_task: Mutex<Option<JoinHandle<()>>>,
    /// Geteilter Zustand zwischen Sync-Loop und Tablet-Server.
    pub tablet: Arc<TabletState>,
    /// Handle des laufenden Tablet-Servers (LAN-Modus), falls aktiv.
    pub tablet_server: Mutex<Option<JoinHandle<()>>>,
    /// Handle des zusätzlichen HTTPS-Servers (ADR 0047), falls aktiv.
    /// Getrennt vom Klartext-Server: Scheitert TLS, läuft jener weiter.
    pub tablet_server_tls: Mutex<Option<JoinHandle<()>>>,
    /// Handle des laufenden Relay-Clients (Cloud-Modus), falls aktiv.
    pub relay_task: Mutex<Option<JoinHandle<()>>>,
    /// Handle des Diagnose-Log-Uploads, falls aktiv.
    pub log_task: Mutex<Option<JoinHandle<()>>>,
    /// Cloud-Slave: vom Master geerbte Azure-TTS-Konfiguration (ADR 0003).
    /// Bewusst nur im Arbeitsspeicher – wird nie in die `config.json`
    /// geschrieben; eine vollständige lokale Azure-Config hat Vorrang.
    pub inherited_azure: Mutex<Option<relay_proto::AzureTtsShare>>,
    /// Laufende mDNS-Bekanntgabe (`bts-light.local`) – LAN-Modus ODER
    /// Slave-Monitor-Brücke.
    pub mdns: Mutex<Option<mdns_sd::ServiceDaemon>>,
    /// Handle des Träger-Tasks der fernen Halle (ADR 0048), falls aktiv.
    pub slave_carrier: Mutex<Option<JoinHandle<()>>>,
    /// Handle der Slave-Monitor-Brücke (`:8088` → Cloud-Monitor des Masters,
    /// nur im `slave_mode`), falls aktiv.
    pub slave_bridge: Mutex<Option<JoinHandle<()>>>,
    /// Phasen des Update-Ablaufs + geladenes Paket (Spec
    /// `update-im-turnierbetrieb`, ADR 0057).
    pub update: crate::update::UpdateManager,
    /// Ergebnis des Wiederanlaufs im Kern, bis das Fenster es abholt.
    pub wiederanlauf: Mutex<Option<WiederanlaufMeldung>>,
    /// Anhaltezeit der Vorversion, bis der LAN-Server die Lücke misst.
    pub wiederanlauf_stop_ms: Mutex<Option<u64>>,
    /// Bereitliegendes Seiten-Paket und die Meldung nach Übernahme oder
    /// Rückweg (Spec `hotfix-ohne-neustart`, ADR 0099).
    pub seiten: crate::seiten_angebot::SeitenAngebot,
    /// Kernwechsel ohne Installer (Spec `hotfix-ohne-neustart`, ADR 0100):
    /// Stand des Vorladens und die Meldung nach einem Wechsel.
    pub kern: crate::kern_tausch::KernTausch,
    /// Der geprüfte Kopf der vorgeladenen Programmdatei — für die erneute
    /// Prüfung unmittelbar vor dem Tausch.
    pub kern_kopf: Mutex<Option<crate::uebergabe::KernKopf>>,
    /// Der gestartete Wächter. Bis zum Prozessende gehalten: Fiele er
    /// vorher weg, hielte der Wächter die App zu früh für beendet.
    pub waechter: Mutex<Option<crate::tausch::LaufenderWaechter>>,
    /// Hat diese Instanz ihre Ankunft nach einem Kernwechsel schon geklärt?
    pub ankunft_geklaert: std::sync::atomic::AtomicBool,
    /// Stand des letzten TP-Datei-Uploads (Spec `tp-datei-upload`). Nur im
    /// Speicher: nicht in der Config, nicht in der `SyncEngine` (die wird bei
    /// jedem Speichern neu gebaut). Geht beim Neustart verloren — der Server
    /// kennt den Stand. `Arc`, weil der Upload-Task ihn fortschreibt.
    pub tp_upload: Arc<Mutex<TpUploadStatus>>,
    /// Was die badhub-Strecke über den Neustart der Übertragung hinweg
    /// behält (Spec `badhub-push-entkoppeln`): Logo-Stempel, „war gestört",
    /// Drossel-Frist. Nur im Speicher — die `SyncEngine` wird bei jedem
    /// Speichern neu gebaut, die App-Laufzeit nicht.
    pub push_merker: Arc<Mutex<crate::badhub::strecke::PushMerker>>,
    /// Was der badhub-Sender zuletzt über die Strecke gemeldet hat — die
    /// zweite Hälfte der Statuszeile (die erste schreibt der Sync-Zyklus).
    ///
    /// Je Start ein NEUER Schlitz (deshalb der äußere Mutex): Ein alter
    /// Sender, der nach dem Speichern der Einstellungen gerade erst endet,
    /// schreibt dann nur noch in seinen eigenen, verwaisten Schlitz — und
    /// nicht „Passwort prüfen" in die Zeile, obwohl das Passwort neu ist.
    pub push_lage: Mutex<crate::badhub::sender::LageSchlitz>,
    /// Das vom Updater-Plugin geprüfte Update — nur damit lässt sich das
    /// Paket über den Plugin-Weg (Installer mit Neustart) einbauen.
    pub update_handle: Mutex<Option<tauri_plugin_updater::Update>>,
    /// Arbeitsspeicher-Cache der Ansage-Seiten (Spec `ansage-elevenlabs` E9):
    /// Audio mit Namen nie auf der Platte, nur kurz im RAM.
    pub seiten_cache: Mutex<crate::tts_verbrauch::SeitenCache>,
    /// Offene Rückfrage der TP-Datei-Automatik (Spec `tp-datei-finden`,
    /// ADR 0097). Hier und nicht in der `SyncEngine`, weil die bei jedem
    /// Speichern neu gebaut wird; nach einem App-Neustart wird neu gefragt.
    pub tp_finden: Arc<Mutex<crate::tp_finden::Merker>>,
    /// Ausfall-Merker der Cloud-Sprachdienste (Spec `ansage-offline-stimme`,
    /// E1, ADR 0105). Hier und nicht in der `SyncEngine`, weil die bei jedem
    /// Speichern neu gebaut wird; ein Ausfall soll das Speichern überstehen.
    pub netzlage: Arc<Mutex<crate::tts_netzlage::Netzlage>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Übersetzt das Ergebnis eines Sync-Zyklus in einen Anzeige-Status.
fn status_from(outcome: &SyncOutcome) -> SyncStatus {
    let (kind, message) = match outcome {
        // Die drei folgenden Ergebnisse liefert nur noch ein Durchgang des
        // Senders (für Tests); in der Statuszeile erscheinen sie nicht mehr —
        // dort steht „Liveticker aktuell".
        SyncOutcome::PushedFull => ("ok", "Verbunden – kompletter Stand gesendet".to_string()),
        SyncOutcome::PushedUpdate => ("ok", "Verbunden – Punktestand aktualisiert".to_string()),
        SyncOutcome::Idle => ("ok", "Verbunden – keine Änderung".to_string()),
        // Der Zyklus wartet nicht mehr auf badhub; ob die Übertragung
        // steht, sagt die Lage des Senders (`status_zeile`).
        SyncOutcome::Abgeliefert => ("ok", "Verbunden – Liveticker aktuell".to_string()),
        SyncOutcome::SlaveActive => ("ok", "Ansage-Slave aktiv – nur Ansagen".to_string()),
        SyncOutcome::BtpError(e) => ("btp_error", format!("BTP nicht erreichbar: {e}")),
        // Quelle badhub (Paket L3): eigener Text, nie „BTP nicht erreichbar“.
        SyncOutcome::QuelleFehler(e) => ("btp_error", format!("badhub-Turnier: {e}")),
        // Bewusst "warn" (orange), nicht "btp_error" (rot): Der Guard
        // heilt sich im Folge-Abruf selbst — für die Turnierleitung ist
        // das kein Ausfall.
        SyncOutcome::SnapshotDiscarded => (
            "warn",
            "BTP lieferte einen leeren Turnier-Stand – verworfen, warte auf Bestätigung"
                .to_string(),
        ),
        // Die Texte der gestörten Strecke sind verbindlich (Spec
        // `badhub-push-entkoppeln`, L8) und stehen wortgleich im Handbuch.
        // Orange, solange es von selbst weitergeht; rot nur, wenn die
        // Turnierleitung handeln muss.
        SyncOutcome::PushGestoert { sekunden } => (
            "warn",
            format!(
                "Internet-Strecke gestört — Halle läuft weiter, nächster Versuch in {sekunden} s"
            ),
        ),
        SyncOutcome::PushGedrosselt { uhrzeit } => (
            "warn",
            format!(
                "badhub hat die Anmeldung vorübergehend gesperrt — nächster Versuch um {uhrzeit}"
            ),
        ),
        SyncOutcome::PushAngehalten { wand: false } => (
            "push_error",
            "Übertragung an badhub angehalten: Passwort prüfen".to_string(),
        ),
        SyncOutcome::PushAngehalten { wand: true } => (
            "push_error",
            "Übertragung an badhub angehalten: Der Server verlangt eine eigene Anmeldung"
                .to_string(),
        ),
        SyncOutcome::PushAusgefallen => (
            "push_error",
            "Übertragung an badhub ausgefallen — bitte stoppen und neu starten".to_string(),
        ),
        SyncOutcome::PushAbgelehnt { status, sekunden } => (
            "warn",
            format!(
                "badhub lehnt den Turnierstand ab (HTTP {status}) — nächster Versuch in {sekunden} s"
            ),
        ),
    };
    SyncStatus {
        running: true,
        kind: kind.to_string(),
        message,
        updated_at_ms: now_ms(),
        abgeliefert: matches!(outcome, SyncOutcome::Abgeliefert),
    }
}

/// Die eine Statuszeile, wenn der Zyklus selbst nichts zu melden hat: der
/// Zustand der badhub-Strecke, gerechnet zum Zeitpunkt des Abrufs — so zählt
/// „nächster Versuch in N s" herunter, obwohl der Sender die Lage nur nach
/// einer Sendung schreibt.
fn status_zeile(
    lage: &crate::badhub::sender::PushLage,
    jetzt: std::time::Instant,
) -> (String, String) {
    use crate::badhub::sender::{sekunden_bis, PushLage};
    let ergebnis = match lage {
        // Noch nichts ausgewertet (gerade gestartet): kein Grund zur Sorge.
        PushLage::Unbekannt | PushLage::Ok => SyncOutcome::Abgeliefert,
        PushLage::Gestoert { naechster } => SyncOutcome::PushGestoert {
            sekunden: sekunden_bis(*naechster, jetzt),
        },
        PushLage::Gedrosselt { uhrzeit } => SyncOutcome::PushGedrosselt {
            uhrzeit: uhrzeit.clone(),
        },
        PushLage::Angehalten { wand } => SyncOutcome::PushAngehalten { wand: *wand },
        PushLage::Ausgefallen => SyncOutcome::PushAusgefallen,
        PushLage::Abgelehnt { status, naechster } => SyncOutcome::PushAbgelehnt {
            status: *status,
            sekunden: sekunden_bis(*naechster, jetzt),
        },
    };
    let s = status_from(&ergebnis);
    (s.kind, s.message)
}

/// Legt die Lage der badhub-Strecke über den gemerkten Status — nur wenn der
/// letzte Zyklus sauber durchlief (ein BTP-Fehler hat Vorrang) und die
/// Übertragung läuft.
fn status_mit_push_lage(
    mut status: SyncStatus,
    lage: &crate::badhub::sender::PushLage,
    jetzt: std::time::Instant,
) -> SyncStatus {
    if status.running && status.abgeliefert {
        (status.kind, status.message) = status_zeile(lage, jetzt);
    }
    status
}

/// Kennung des badhub-Ziels, an die Logo-Stempel und „war gestört" gebunden
/// sind: Adresse, Passwort und Turnier. Das Passwort geht nur als Hash-Marke
/// ein — die Kennung bleibt im Arbeitsspeicher, aber sie soll auch dort
/// nicht das Passwort selbst sein.
fn push_ziel(config: &AppConfig) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    config.badhub.password.hash(&mut h);
    format!(
        "{}|{:x}|{}",
        config.badhub.url,
        h.finish(),
        config.tournament_uuid_kanonisch().unwrap_or_default()
    )
}

/// Schreibt BTP-Fehler des Sync-Zyklus flankengesteuert ins Log: eine Zeile
/// beim Beginn, höchstens alle zehn Minuten eine Erinnerung, eine Zeile bei
/// der Rückkehr — statt einer je 5-s-Zyklus oder (wie bisher) gar keiner.
fn btp_fehler_loggen(flanke: &mut crate::badhub::strecke::Flanke, outcome: &SyncOutcome) {
    use crate::badhub::strecke::FlankenZeile;
    let fehler = match outcome {
        SyncOutcome::BtpError(e) => Some(e.as_str()),
        _ => None,
    };
    let zustand = fehler.map(|_| "BTP nicht erreichbar");
    match flanke.melden(zustand, std::time::Instant::now()) {
        Some(FlankenZeile::Beginn | FlankenZeile::Wechsel) => {
            tracing::warn!("BTP nicht erreichbar: {}", fehler.unwrap_or_default())
        }
        Some(FlankenZeile::Erinnerung { seit, versuche }) => tracing::warn!(
            "BTP weiter nicht erreichbar: seit {} min, {versuche} Versuche ({})",
            seit.as_secs() / 60,
            fehler.unwrap_or_default()
        ),
        Some(FlankenZeile::Ende { dauer, versuche }) => tracing::info!(
            "BTP wieder erreichbar nach {} s und {versuche} Versuchen",
            dauer.as_secs()
        ),
        None => {}
    }
}

/// Woher die Übertragung ihre Verzeichnisse und den geteilten Zustand nimmt.
///
/// Am Desktop ist das die Tauri-App (`AppHandle`). Für den Betrieb ohne
/// Oberfläche (`crate::kopflos`, ein Punktspiel auf dem Server) ist es ein
/// fester Ordner — so startet `start_sync_kern` in beiden Fällen denselben
/// Code, ohne ein Fenster zu brauchen.
pub(crate) trait Ort: Clone + Send + Sync + 'static {
    fn config_dir(&self) -> Result<std::path::PathBuf, String>;
    fn data_dir(&self) -> Result<std::path::PathBuf, String>;
    fn log_dir(&self) -> Result<std::path::PathBuf, String>;
    /// Der prozessweite Zustand (`AppState`).
    fn zustand(&self) -> &AppState;
}

impl Ort for AppHandle {
    fn config_dir(&self) -> Result<std::path::PathBuf, String> {
        self.path().app_config_dir().map_err(|e| e.to_string())
    }
    fn data_dir(&self) -> Result<std::path::PathBuf, String> {
        self.path().app_data_dir().map_err(|e| e.to_string())
    }
    fn log_dir(&self) -> Result<std::path::PathBuf, String> {
        self.path().app_log_dir().map_err(|e| e.to_string())
    }
    fn zustand(&self) -> &AppState {
        self.state::<AppState>().inner()
    }
}

/// Ort für den Betrieb ohne Oberfläche: ein fester Ordner mit `config/`,
/// `daten/` und `logs/`, dazu ein Zustand, der für die Lebensdauer des
/// Prozesses gilt.
#[derive(Clone)]
pub(crate) struct OrtKopflos {
    wurzel: std::path::PathBuf,
    zustand: &'static AppState,
}

impl OrtKopflos {
    pub(crate) fn config_datei(wurzel: &std::path::Path) -> std::path::PathBuf {
        wurzel.join("config").join("config.json")
    }
    pub(crate) fn daten_ordner(wurzel: &std::path::Path) -> std::path::PathBuf {
        wurzel.join("daten")
    }
}

impl Ort for OrtKopflos {
    fn config_dir(&self) -> Result<std::path::PathBuf, String> {
        Ok(self.wurzel.join("config"))
    }
    fn data_dir(&self) -> Result<std::path::PathBuf, String> {
        Ok(Self::daten_ordner(&self.wurzel))
    }
    fn log_dir(&self) -> Result<std::path::PathBuf, String> {
        Ok(self.wurzel.join("logs"))
    }
    fn zustand(&self) -> &AppState {
        self.zustand
    }
}

/// Startet die Übertragung ohne Oberfläche (`crate::kopflos`): derselbe
/// `start_sync_kern` wie am Desktop, nur mit einem festen Ordner statt der
/// Tauri-App. Der Zustand lebt bis zum Prozessende (bewusst nie freigegeben).
pub(crate) fn kopflos_starten(wurzel: &std::path::Path, config: AppConfig) -> Result<(), String> {
    for ordner in ["config", "daten", "logs"] {
        std::fs::create_dir_all(wurzel.join(ordner)).map_err(|e| e.to_string())?;
    }
    let zustand: &'static AppState = Box::leak(Box::new(AppState::default()));
    *zustand.config.lock().expect("Config-Mutex nicht vergiftet") = config;
    let ort = OrtKopflos {
        wurzel: wurzel.to_path_buf(),
        zustand,
    };
    start_sync_kern(&ort, zustand)
}

/// Pfad zur Konfigurationsdatei im App-Config-Verzeichnis des Betriebssystems.
fn config_path(app: &impl Ort) -> std::path::PathBuf {
    app.config_dir()
        .expect("App-Config-Verzeichnis ist verfügbar")
        .join("config.json")
}

/// Verzeichnis der hochgeladenen Court-Monitor-Werbebilder im
/// App-Datenverzeichnis des Betriebssystems.
fn monitor_ad_dir(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join(crate::tablet::monitor::AD_DIR_NAME)
}

/// Pfad zur Datei mit den Werbebild-Labels (Dateiname → Anzeigename).
fn monitor_ad_labels_path(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join(crate::tablet::monitor::AD_LABELS_FILE)
}

/// Pfad zur Datei mit den „Leisten-Sponsor"-Markierungen. Liegt im
/// `court-ads/`-Verzeichnis (wie die Bilder), damit der Tablet-/Monitor-Server
/// sie über sein `monitor_dir` erreicht.
fn monitor_ad_bar_path(app: &AppHandle) -> std::path::PathBuf {
    monitor_ad_dir(app).join(crate::tablet::monitor::AD_BAR_FILE)
}

/// Pfad zur Datei mit den Stream-Markierungen (Spec `stream-werbung`). Wie
/// die Leisten-Markierung im `court-ads/`-Verzeichnis.
fn monitor_ad_stream_path(app: &AppHandle) -> std::path::PathBuf {
    monitor_ad_dir(app).join(crate::tablet::monitor::AD_STREAM_FILE)
}

/// Pfad zur Datei mit dem Anzeige-Stil je Werbebild (Hintergrundfarbe +
/// Feldbezeichnung). Wie die Leisten-Markierung im `court-ads/`-Verzeichnis,
/// damit der Monitor-Server sie über sein `monitor_dir` erreicht.
fn monitor_ad_style_path(app: &AppHandle) -> std::path::PathBuf {
    monitor_ad_dir(app).join(crate::tablet::monitor::AD_STYLE_FILE)
}

/// Pfad zur Datei mit den Monitor-Feld-Zuweisungen (Gerät → Feld).
fn monitor_assignments_path(app: &impl Ort) -> std::path::PathBuf {
    app.config_dir()
        .expect("App-Config-Verzeichnis ist verfügbar")
        .join(crate::tablet::monitor::MONITOR_ASSIGN_FILE)
}

/// Pfad der expliziten Hallen-Zuordnung je Monitor-Gerät.
fn monitor_halls_path(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_config_dir()
        .expect("App-Config-Verzeichnis ist verfügbar")
        .join(crate::tablet::monitor::MONITOR_HALLS_FILE)
}

/// Pfad der Kombi-Ausrichtung je Monitor-Gerät (Spec
/// `kombi-ausrichtung-je-monitor`, ADR 0049).
fn monitor_combo_dir_path(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_config_dir()
        .expect("App-Config-Verzeichnis ist verfügbar")
        .join(crate::tablet::monitor::MONITOR_COMBO_DIR_FILE)
}

/// Holt den alten **globalen** Schalter `combo_vertical` einmalig in die
/// Geräte-Datei (ADR 0049). Läuft beim Start, bevor das Fenster steht — die
/// Datei ist danach der Merker, ein zweiter Start ändert nichts mehr.
pub fn migrate_combo_dir_einmalig(app: &AppHandle) {
    let config = match AppConfig::load_from(&config_path(app)) {
        Ok(c) => c,
        // Ohne lesbare Config gibt es nichts zu übernehmen. Die Datei jetzt
        // anzulegen wäre falsch: Sie würde den Merker setzen, bevor der alte
        // Wert je gelesen wurde.
        Err(e) => {
            tracing::warn!("Kombi-Ausrichtung: Config nicht lesbar ({e}) – Migration verschoben");
            return;
        }
    };
    let assignments = crate::tablet::monitor::read_assignments(&monitor_assignments_path(app));
    let vertical = config.court_monitor.combo_vertical;
    if crate::tablet::monitor::migrate_combo_dirs(
        &monitor_combo_dir_path(app),
        &assignments,
        vertical,
    ) {
        tracing::info!(
            global_vertical = vertical,
            "Kombi-Ausrichtung je Gerät übernommen (einmalige Migration, ADR 0049)"
        );
    }
}

/// Pfad zur Datei mit dem laufenden Live-Satzstand je Feld. Übersteht einen
/// App-Neustart, damit der TV nach einem Absturz/Neustart nicht auf BTPs
/// 0:0 zurückfällt, bis das Tablet wieder verbunden ist.
fn tablet_scores_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("live-scores.json")
}

/// Pfad zur persistenten BTP-Nachschub-Queue (ADR 0018). Übersteht einen
/// App-Neustart, damit ein noch nicht nach BTP geschriebenes Ergebnis nicht
/// verloren geht. Geladen wird die Queue erst beim ersten Snapshot
/// (turnier-gegated), geschrieben bei jedem `queue`/`clear`.
fn tablet_btp_retry_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("btp-retry.json")
}

/// Pfad des Schiedsrichter-Rosters (ADR 0022). Bewusst **außerhalb** der
/// config.json: Sperrlisten sind Personendaten und dürfen nicht ins
/// Identitäts-Bündel wandern; der Stand gilt zudem nur für ein Turnier.
fn tablet_officials_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("officials-state.json")
}

/// Pfad der Auto-Vergabe-Ausnahmeliste (Spec `feldvergabe-ausnahme`, Muster
/// ADR 0022). Bewusst **außerhalb** der config.json: der Stand gilt nur für
/// ein Turnier, wie beim Schiedsrichter-Roster.
fn tablet_exclusions_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("excluded-matches.json")
}

/// Ablage der Vorbereitungs-Aufrufe (Meetingpoint, ADR 0071).
fn tablet_meetingpoint_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("meetingpoint.json")
}

/// Ablage der Wunschfelder — turniergebunden wie die Ausnahmeliste.
fn tablet_wish_courts_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("wish-courts.json")
}

fn tablet_queue_order_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("queue-order.json")
}

/// Pfad des Druck-Gedächtnisses (Spec `schiedsrichterzettel-autodruck`,
/// Muster ADR 0022). Außerhalb der config.json: Der Stand gilt nur für ein
/// Turnier und hat im Config-Export nichts verloren.
fn tablet_print_log_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("gedruckt.json")
}

/// Pfad der Spielzeiten-Messung (Spec `spielzeiten-prognose`, Muster
/// ADR 0022). Bewusst **außerhalb** der config.json: der Stand gilt nur
/// für ein Turnier.
fn tablet_match_times_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("match-times.json")
}

/// Pfad der automatisch vorverteilten Hallen (Spec `hallen-vorverteilung`,
/// ADR 0029). Turniergebunden wie die anderen ADR-0022-Stores.
fn tablet_auto_halls_path(app: &impl Ort) -> std::path::PathBuf {
    app.data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join("auto-halls.json")
}

/// Lädt die gespeicherte Konfiguration (oder Defaults beim ersten Start).
#[tauri::command]
pub fn load_config(app: AppHandle, state: State<'_, AppState>) -> Result<AppConfig, String> {
    // Das Fenster lebt: nach einem Kernwechsel die Ankunft melden.
    kern_ankunft_melden(&app, &state);
    let config = AppConfig::load_from(&config_path(&app)).map_err(|e| e.to_string())?;
    *state.config.lock().expect("Config-Mutex nicht vergiftet") = config.clone();
    Ok(config)
}

/// Übernimmt Felder, die der **Host** verwaltet, aus dem aktuellen Stand —
/// statt sie aus dem Fenster-Stand zu übernehmen.
///
/// Die Einstellungsseite schickt beim Speichern die **ganze** Konfiguration
/// zurück, so wie sie beim Öffnen der Seite aussah. Für Einstellungen, die
/// dort auch bearbeitet werden, ist das richtig. Die Liste der gekoppelten
/// Turnierleitungs-Geräte wächst aber am Host (Kopplung) und wäre sonst auf
/// den Stand von vor dem Öffnen zurückgesetzt — ein gerade gekoppeltes Gerät
/// verlöre seinen Zugang, sobald jemand irgendeine Einstellung speichert.
///
/// Bewusst **nur** die Geräteliste, nicht der Schalter: Wird die Oberfläche
/// abgeschaltet, sollen die Zugänge auch wirklich verschwinden. Rein &
/// testbar.
///
/// Stellt am Ende außerdem die Turnier-GUID-Spiegelung her
/// (`AppConfig::spiegele_turnier_guid`, ADR 0054) — dieser Aufruf ist der
/// **einzige** Schreibpfad neben `load_from`, der den Gleichlauf von
/// Wurzelfeld und `checkin.tournament_uuid` erzwingt.
fn keep_host_managed_fields(mut incoming: AppConfig, current: &AppConfig) -> AppConfig {
    // Turnierlogo aus badhub (badhub::logo_abruf): badhub ist Master — das Setup
    // darf es nicht mit seinem Formularstand überschreiben oder entfernen. Nur die
    // Hintergrundfarbe bleibt lokal einstellbar.
    crate::config_teile::logo_schuetzen(&mut incoming.tournament_logo, &current.tournament_logo);
    // Das gekoppelte badhub-Turnier setzt nur die Kopplung im Kern
    // (`badhub_koppeln`), nie das Formular (Paket L2).
    incoming.badhub_turnier = current.badhub_turnier.clone();
    // ebenso das gekoppelte Punktspiel (`punktspiel_koppeln`)
    incoming.punktspiel = current.punktspiel.clone();
    if incoming.tl_web.enabled {
        incoming.tl_web.devices = current.tl_web.devices.clone();
    } else {
        incoming.tl_web.devices.clear();
    }
    // Der Panel-Profil-Katalog wird ausschließlich über TlAction aus
    // tl.html gepflegt (ADR 0024), nie über den Setup-Assistenten — dessen
    // Speichern darf ihn nicht zurücksetzen. Anders als bei `devices` gibt
    // es hier kein „Ausschalten löscht" (Profile bleiben auch bei
    // abgeschalteter Oberfläche erhalten, sie sind keine Zugänge).
    incoming.tl_web.profiles = current.tl_web.profiles.clone();
    incoming.tl_web.default_profile_id = current.tl_web.default_profile_id.clone();
    // Die Hallen-Anordnung wird auf der Felderübersicht gepflegt, nicht im
    // Assistenten — dessen Speichern darf sie nicht zurücksetzen.
    incoming.hall_layouts = current.hall_layouts.clone();
    // Die Hallen-Vorverteilung wird ausschließlich in TL-Web geschaltet —
    // der Assistent kennt das Feld nicht (serde-Default = aus) und würde
    // sie mit jedem Speichern stumm abschalten.
    incoming.hall_prefill = current.hall_prefill.clone();
    // Die Hallen-Farben werden auf der Felderübersicht gepflegt (Spec
    // hallen-farben) — auch sie kennt der Assistent nicht.
    incoming.hall_colors = current.hall_colors.clone();
    // Der verschlüsselte Zugang (ADR 0047) wird von Hand in der
    // `config.json` geschaltet; der Assistent kennt das Feld nicht und
    // schickte den serde-Default (`enabled: true`, Port 8443) zurück. Wer
    // TLS abgeschaltet oder den Port verlegt hat, hätte es beim nächsten
    // Speichern einer beliebigen Einstellung stumm zurückgesetzt bekommen.
    incoming.tls = current.tls.clone();
    // Dasselbe für die Transport-Bündelung (ADR 0048/0112): Sie schaltet nur
    // der Teil „Global"; ein Speichern der ganzen Config darf sie nicht
    // mitten im Turnier umstellen.
    incoming.slave_mux = current.slave_mux.clone();
    // Gesperrte Felder werden auf der Felderübersicht UND (seit v0.9.258) aus
    // der Turnierleitungs-Oberfläche gesetzt — der Assistent schickt seinen
    // beim Öffnen aufgenommenen Stand zurück und löschte sie damit still.
    // Das war lange ein PC-lokaler Randfall; sobald aus der Halle gesperrt
    // wird, ist es der teuerste Fehlerfall überhaupt: Feld sperren, jemand
    // speichert am PC eine Einstellung, die Sperre ist weg — und die
    // Automatik legt ein Spiel auf das kaputte Feld.
    incoming.locked_courts = current.locked_courts.clone();
    incoming.locked_courts_tournament = current.locked_courts_tournament.clone();
    // Die Pause der automatischen Vergabe wird im TL-Web und mit dem Knopf
    // „Fortsetzen" (`set_auto_assign_paused`) geschaltet, nie im Assistenten —
    // der Assistent kennt das Feld nicht und schickte „nicht pausiert"
    // zurück; jedes Speichern am PC hätte die Pause still aufgehoben.
    //
    // Ausnahme: Wer die Automatik in den Einstellungen AUSschaltet, hebt
    // die Pause mit auf. Ohne TL-Gerät (leer, Zugang widerrufen) ist seit
    // v0.9.326 der Desktop-Knopf „Fortsetzen" der Griff; bis v0.9.322 war
    // es das Stoppen/Starten der Übertragung, das die Pause jetzt überlebt.
    // Beim Wiedereinschalten läuft die Automatik dann sofort.
    if incoming.auto_assign.enabled {
        incoming.auto_assign_paused = current.auto_assign_paused;
        incoming.auto_assign_paused_tournament = current.auto_assign_paused_tournament.clone();
    } else {
        incoming.auto_assign_paused = false;
        incoming.auto_assign_paused_tournament = String::new();
    }
    // Das Ausgabegerät der Ansage (Spec `ansage-ausgabegeraet`, PR 2) wird
    // nur über `ansage_ausgabe_setzen` gesetzt. Setup-Assistent und
    // Ansage-Einstellungen schicken ihren beim Öffnen aufgenommenen Stand
    // zurück — ohne Schutz kippte jedes Speichern die Gerätewahl zurück.
    incoming.announce.output_device = current.announce.output_device.clone();
    incoming.announce.output_device_name = current.announce.output_device_name.clone();
    // TP-Datei-Automatik (ADR 0098): Sie schreibt Pfad, Bindung, Schalter und
    // — nach bestätigter Rückfrage — die Turnier-Kennung außerhalb des Setups
    // und zählt dabei `stand` hoch. Schickt das Formular einen anderen Zähler
    // zurück, hat es diese Änderung nie gesehen: Sein Stand würde die Datei
    // des einen Turniers unter die Kennung des anderen legen. Bei gleichem
    // Zähler gilt die Eingabe des Formulars wie immer.
    crate::config_teile::tp_stand_schuetzen(&mut incoming, current);
    // Turnier-GUID spiegeln (ADR 0054): Liveticker-Push (tset/sched/tupdate)
    // liest das kanonische Wurzelfeld, Check-In-Meldeliste/Anfangszeiten lesen
    // weiterhin `checkin.tournament_uuid`. `load_from` stellt den Gleichlauf
    // nur beim Programmstart her — ohne diesen Aufruf hinge die Invariante
    // „Wurzel == Check-In" nach dem ersten Speichern allein am Frontend, das
    // (noch) in beide Felder denselben kanonischen Wert schreibt.
    incoming.spiegele_turnier_guid();
    incoming
}

/// Speichert die Konfiguration dauerhaft.
#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<(), String> {
    // Lesen, Zusammenführen, Schreiben und Ablegen unter EINER Sperre — wie
    // `mutate_config_at`. Sonst könnte ein Schreibvorgang außerhalb des
    // Setups (TP-Datei-Automatik, TL-Web) zwischen Lesen und Ablegen fallen
    // und ginge mit dem alten Stand dieses Formulars verloren (ADR 0098).
    let (current, config) = {
        let mut guard = state.config.lock().expect("Config-Mutex nicht vergiftet");
        let current = guard.clone();
        let config = keep_host_managed_fields(config, &current);
        config
            .save_to(&config_path(&app))
            .map_err(|e| e.to_string())?;
        *guard = config.clone();
        (current, config)
    };
    nach_config_aenderung(&state, &current, &config);
    Ok(())
}

/// Was nach jeder Änderung der Konfiguration im laufenden Programm
/// nachgezogen werden muss — gemeinsam für das Speichern der ganzen Seite
/// (`save_config`) und das Teil-Schreiben der Reiter (`config_teile_setzen`,
/// ADR 0111). Die Datei ist zu diesem Zeitpunkt schon geschrieben.
fn nach_config_aenderung(state: &State<'_, AppState>, current: &AppConfig, config: &AppConfig) {
    // Automatik in den Einstellungen aus ⇒ die TL-Pause ist aufgehoben
    // (`keep_host_managed_fields`). Auch im Laufzeit-Zustand, damit Datei
    // und Arbeitsspeicher nicht auseinanderlaufen, falls kein Sync-Neustart
    // folgt.
    if !config.auto_assign.enabled {
        state.tablet.load_auto_assign_pause(false, "");
    }
    // Wurde auf das Testsystem (oder zurück) umgestellt, müssen Cloud-Relay
    // und Diagnose-Logs mitziehen – sie haben keinen Config-Zugriff und
    // lesen den Prozess-Schalter. Greift beim nächsten Stoppen/Starten der
    // Übertragung, wie jeder Wechsel der Verbindungsart.
    crate::badhub_host::set_aus_push_url(&config.badhub.url);
    // Haben sich die Logo-BILDDATEN geändert, sie einmalig an den badhub-Check-In
    // schieben (Phase 3 der Sponsor-Leiste) — statt sie alle 60 s im Liveticker-
    // `tset` mitzusenden. Nur `.data` vergleichen: `mime`/`background_color`
    // reisen ohnehin nicht zum Endpunkt, eine reine Farb-Änderung soll die (bis
    // 2 MB) Bilddaten nicht erneut über die Leitung schicken.
    let logo_changed = config.tournament_logo.data != current.tournament_logo.data;
    // Takt-Upload (Spec `tp-takt-upload`): Wiederanlauf nach Halt, Schalter,
    // vorgezogener Termin bei geändertem Minutenwert — alles aus dem Vergleich
    // alt/neu.
    takt_config_gewechselt(&state.tp_upload, current, config);
    // Schiedsrichter-Schalter sofort wirksam machen: Der Sync-Lauf liest
    // seine Konfiguration nur beim Start, deshalb hält der Roster-Speicher
    // die globalen Schalter — sonst bliebe das Häkchen bis zum nächsten
    // Stoppen/Starten der Übertragung wirkungslos.
    state
        .tablet
        .officials_store()
        .set_enabled(config.officials.enabled);
    state
        .tablet
        .officials_store()
        .set_rotation(config.officials.rotation_sr, config.officials.rotation_ar);
    state
        .tablet
        .officials_store()
        .set_rotation_mode(config.officials.rotation_mode);
    // Der Antwortcache der Übersicht trägt Werte aus der Konfiguration
    // (Hallen-Farben, Aufruf-Timer) — nach dem Speichern ist er überholt
    // (Spec monitor-livestand-push, S1).
    state.tablet.bump_overview_rev();
    if logo_changed {
        push_logo_to_badhub(state);
    }
}

/// Schreibt einen oder mehrere Teile der Konfiguration (Spec
/// `einstellungen-entschlacken`, ADR 0111): Jeder Reiter nennt nur seinen
/// Teil, der Kern mischt ihn unter der Config-Sperre in den aktuellen Stand.
/// Die Übertragung startet **nicht** neu — den Betriebsteil holt der
/// Sync-Takt selbst nach ([`AppConfig::betrieb_uebernehmen`]).
#[tauri::command]
pub fn config_teile_setzen(
    app: AppHandle,
    state: State<'_, AppState>,
    teile: Vec<crate::config_teile::ConfigTeil>,
) -> Result<AppConfig, String> {
    let (alt, neu) = {
        let mut guard = state.config.lock().expect("Config-Mutex nicht vergiftet");
        let alt = guard.clone();
        let neu = crate::config_teile::teile_anwenden(&alt, teile)?;
        neu.save_to(&config_path(&app)).map_err(|e| e.to_string())?;
        *guard = neu.clone();
        (alt, neu)
    };
    nach_config_aenderung(&state, &alt, &neu);
    Ok(neu)
}

/// Vorschau einer Vorlage auf den aktuellen Stand (Spec
/// `einstellungen-entschlacken`): alle zehn Schalter alt → neu, Gründe und
/// Hinweise. Ändert nichts.
///
/// `quelle` (optional): Der Einrichtungsassistent zeigt die Vorschau, bevor
/// die gewählte Quelle gespeichert ist — dann rechnet sie mit dieser Quelle
/// und als Haupt-PC.
#[tauri::command]
pub fn vorlage_vorschau(
    state: State<'_, AppState>,
    vorlage: crate::vorlagen::Vorlage,
    quelle: Option<crate::config::QuelleArt>,
) -> Result<crate::vorlagen::Vorschau, String> {
    let mut cfg = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if let Some(q) = quelle {
        cfg.quelle = q;
        cfg.slave_mode = false;
    }
    crate::vorlagen::vorschau(&cfg, vorlage)
}

/// Ergebnis von [`vorlage_anwenden`]: der neue Stand und die Vorschau, die
/// **beim Anwenden** galt — das Frontend entscheidet über den Neustart danach,
/// nicht nach einer womöglich veralteten Vorschau.
#[derive(serde::Serialize)]
pub struct VorlageErgebnis {
    pub config: AppConfig,
    pub vorschau: crate::vorlagen::Vorschau,
}

/// Wendet eine Vorlage an — atomar unter der Config-Sperre, mit denselben
/// Nebenwirkungen wie jedes Speichern (`nach_config_aenderung`). Ein Neustart
/// der Übertragung ist Sache des Frontends (nur nötig, wenn sich der
/// Meetingpoint ändert: `vorschau.braucht_neustart`).
#[tauri::command]
pub fn vorlage_anwenden(
    app: AppHandle,
    state: State<'_, AppState>,
    vorlage: crate::vorlagen::Vorlage,
) -> Result<VorlageErgebnis, String> {
    let (alt, neu, vorschau) = {
        let mut guard = state.config.lock().expect("Config-Mutex nicht vergiftet");
        let alt = guard.clone();
        let (neu, vorschau) = crate::vorlagen::anwenden(&alt, vorlage)?;
        if !vorschau.aendert_etwas {
            return Ok(VorlageErgebnis {
                config: alt,
                vorschau,
            });
        }
        neu.save_to(&config_path(&app)).map_err(|e| e.to_string())?;
        *guard = neu.clone();
        tracing::info!("Vorlage „{}“ angewendet", vorschau.name);
        (alt, neu, vorschau)
    };
    nach_config_aenderung(&state, &alt, &neu);
    Ok(VorlageErgebnis {
        config: neu,
        vorschau,
    })
}

/// Master-Identität exportieren (ADR 0006): die komplette Konfiguration inkl.
/// `install_id` als JSON-Bündel, damit ein neuer Turnier-PC dieselbe Identität
/// (= Relay-Namespace) übernimmt und alle gekoppelten Geräte ohne Neu-Koppeln
/// weiterlaufen. **Passwörter werden bewusst entfernt** (BTP + Badhub) — sie
/// werden am neuen PC neu eingegeben; das Bündel enthält dennoch die
/// `install_id` (= Bearer-Token) und ist wie ein Passwort zu behandeln.
/// Entfernt ALLE Secrets aus einer Config fürs Export-Bündel (ADR 0006):
/// BTP-Passwort, Badhub-Passwort UND den Azure-Subscription-Key. Die
/// `install_id` bleibt — sie ist der Zweck des Umzugs (und selbst ein
/// Bearer-Token, daher ist das Bündel wie ein Passwort zu behandeln). Rein &
/// testbar.
fn identity_bundle(mut cfg: AppConfig) -> AppConfig {
    cfg.btp.password = None;
    cfg.badhub.password = String::new();
    // Azure-Key ist ein echtes Secret (Speech-Ressource) — NIE mitexportieren.
    cfg.azure_tts.key = String::new();
    // Dasselbe für die Schlüssel der übrigen Sprachdienste (Spec
    // `ansage-elevenlabs`, E3).
    cfg.azure_tts.elevenlabs_key = String::new();
    cfg.azure_tts.openai_key = String::new();
    cfg.azure_tts.gemini_key = String::new();
    cfg.azure_tts.openrouter_key = String::new();
    // Turnierleitungs-Geräte wandern NICHT mit (ADR 0012): Sonst bliebe der
    // alte PC über die exportierten Tokens schreibberechtigt, und das Bündel
    // wäre zugleich ein Satz gültiger Zugänge. Die Geräte koppeln sich am
    // neuen PC neu — ein QR-Scan je Gerät. Der Schalter bleibt erhalten.
    //
    // Der Panel-Profil-KATALOG (`tl_web.profiles`) wird bewusst NICHT
    // gestrippt — anders als die Geräte ist er kein Zugang/Secret, sondern
    // reine Layout-Konfiguration, und soll den Umzug überstehen wie
    // `hall_layouts` (ADR 0025). Die GERÄTE-Zuordnung eines Profils
    // (`TlDevice.profile_id`) verschwindet trotzdem vollständig — nicht
    // durch einen eigenen Schritt, sondern automatisch, weil die Zeile
    // darüber die komplette `devices`-Liste leert.
    cfg.tl_web.devices.clear();
    // Das Ausgabegerät der Ansage gehört dem PC (Endpunkt-IDs gibt es nur
    // dort) — am neuen PC wäre es nie vorhanden und zeigte nur ein Banner.
    cfg.announce.output_device.clear();
    cfg.announce.output_device_name.clear();
    // Der Pfad der TP-Datei gilt je PC und enthält den Windows-Benutzernamen
    // (Spec `tp-datei-finden`, AK19). Mit ihm fällt die Bindung; der Schalter
    // der Automatik reist mit — am neuen PC findet sie die Datei selbst.
    cfg.tp_upload.path.clear();
    cfg.tp_upload.tournament_uuid.clear();
    // Die Kopplung an ein badhub-Turnier gilt je Gerät (Token liegt nur auf
    // diesem PC); der neue PC koppelt neu.
    cfg.badhub_turnier = crate::config::BadhubTurnierConfig::default();
    cfg
}

/// Übernimmt die importierte Identität, behält aber die am aktuellen PC bereits
/// gesetzten Secrets (das Bündel enthält keine): BTP-/Badhub-Passwort +
/// Azure-Key. Rein & testbar.
fn apply_imported_identity(mut imported: AppConfig, current: &AppConfig) -> AppConfig {
    // Kopplung gehört dem PC, nicht dem Bündel (siehe `identity_bundle`).
    imported.badhub_turnier = current.badhub_turnier.clone();
    if imported.btp.password.is_none() {
        imported.btp.password = current.btp.password.clone();
    }
    if imported.badhub.password.is_empty() {
        imported.badhub.password = current.badhub.password.clone();
    }
    if imported.azure_tts.key.is_empty() {
        imported.azure_tts.key = current.azure_tts.key.clone();
    }
    if imported.azure_tts.elevenlabs_key.is_empty() {
        imported.azure_tts.elevenlabs_key = current.azure_tts.elevenlabs_key.clone();
    }
    if imported.azure_tts.openai_key.is_empty() {
        imported.azure_tts.openai_key = current.azure_tts.openai_key.clone();
    }
    if imported.azure_tts.gemini_key.is_empty() {
        imported.azure_tts.gemini_key = current.azure_tts.gemini_key.clone();
    }
    if imported.azure_tts.openrouter_key.is_empty() {
        imported.azure_tts.openrouter_key = current.azure_tts.openrouter_key.clone();
    }
    // Turnierleitungs-Geräte kommen nie im Bündel (identity_bundle löscht
    // sie) — die am DIESEM PC gekoppelten müssen deshalb erhalten bleiben.
    // Der übliche Ablauf ist: neuen PC einrichten, Tablets koppeln, dann die
    // Identität des alten holen. Ohne das würde genau dieser Schritt die
    // frisch gekoppelten Geräte wieder aussperren.
    if imported.tl_web.devices.is_empty() {
        imported.tl_web.devices = current.tl_web.devices.clone();
    }
    // Das Ausgabegerät der Ansage gilt je PC: immer das dieses PCs behalten,
    // auch wenn ein (altes oder von Hand gebautes) Bündel eins mitbringt.
    imported.announce.output_device = current.announce.output_device.clone();
    imported.announce.output_device_name = current.announce.output_device_name.clone();
    // Raster-Anordnungen (Task 9/11) fehlen in Bündeln aus einer Version vor
    // deren Einführung — ein leeres Feld heißt dann „unbekannt", nicht „am
    // neuen PC absichtlich gelöscht". Sonst würde ein Identitäts-Import mit
    // altem Bündel die hier schon eingerichteten Raster stillschweigend wegwischen.
    if imported.hall_layouts.is_empty() {
        imported.hall_layouts = current.hall_layouts.clone();
    }
    // Hallen-Farben: derselbe Fall — ein Bündel von vor dem Feature trägt
    // ein leeres Feld, das die hier gewählten Übersteuerungen nicht
    // stillschweigend wegwischen darf.
    if imported.hall_colors.is_empty() {
        imported.hall_colors = current.hall_colors.clone();
    }
    // Derselbe Fall wie bei den Rastern (Task 9/11): Ein Bündel aus einer
    // Version vor diesem Feature — oder eins von einer Installation ohne
    // eingerichtete Profile — trägt ein leeres `profiles`. Das darf die am
    // aktuellen PC schon eingerichteten Profile nicht stillschweigend
    // löschen (ADR 0025). `default_profile_id` folgt mit derselben
    // Bedingung: Er zeigt in den jeweils geltenden Katalog — ihn mit dem
    // Katalog der anderen Quelle zu mischen ergäbe eine Kennung, die im
    // übernommenen Katalog gar nicht existiert.
    if imported.tl_web.profiles.is_empty() {
        imported.tl_web.profiles = current.tl_web.profiles.clone();
        imported.tl_web.default_profile_id = current.tl_web.default_profile_id.clone();
    }
    // TP-Datei (Spec `tp-datei-finden`, AK19): Pfad, Bindung, Schalter und
    // Schreibzähler dieses PCs bleiben — auch gegen ein altes Bündel, das
    // noch einen Pfad vom anderen PC mitbringt.
    imported.tp_upload.path = current.tp_upload.path.clone();
    imported.tp_upload.tournament_uuid = current.tp_upload.tournament_uuid.clone();
    imported.tp_upload.finden_automatisch = current.tp_upload.finden_automatisch;
    imported.tp_upload.stand = current.tp_upload.stand;
    // Turnier-GUID auf Wurzel- und Check-In-Feld angleichen (ADR 0054): Ein
    // Bündel aus einer Version vor der Spiegelung, oder eines, das nur über
    // `checkin.tournament_uuid` gesetzt wurde, würde sonst ohne
    // `load_from`-Umweg (der Import schreibt sofort in Speicher + Datei)
    // dauerhaft mit auseinanderlaufenden Feldern enden.
    imported.spiegele_turnier_guid();
    imported
}

#[tauri::command]
pub fn export_identity(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if cfg.install_id.trim().is_empty() {
        return Err("Diese Installation hat noch keine Identität (install_id).".to_string());
    }
    serde_json::to_string_pretty(&identity_bundle(cfg)).map_err(|e| e.to_string())
}

/// Master-Identität importieren (ADR 0006): übernimmt `install_id` + alle
/// Einstellungen aus einem Export-Bündel. Die am aktuellen PC bereits
/// gesetzten Passwörter (BTP/Badhub) bleiben erhalten (das Bündel enthält
/// keine). Überschreibt die lokale Identität — Aufrufer bestätigt vorher, und
/// es darf nur EIN Master gleichzeitig laufen (R4).
#[tauri::command]
pub fn import_identity(
    app: AppHandle,
    state: State<'_, AppState>,
    bundle: String,
) -> Result<AppConfig, String> {
    let imported: AppConfig =
        serde_json::from_str(&bundle).map_err(|_| "Ungültige Identitäts-Datei.".to_string())?;
    // install_id ist Relay-Namespace + Log-Kennung → gegen dasselbe Format
    // prüfen wie beim Kopplungs-Code (Hex+Bindestrich, 8–64), damit eine
    // manuell verfälschte Datei keine kaputte Kennung in URLs/Header schleust.
    if !crate::tablet::relay_client::valid_relay_namespace(imported.install_id.trim()) {
        return Err("Die Datei enthält keine gültige Identität (install_id).".to_string());
    }
    // Passwörter des aktuellen PCs behalten — das Bündel enthält keine.
    let current = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    let imported = apply_imported_identity(imported, &current);
    imported
        .save_to(&config_path(&app))
        .map_err(|e| e.to_string())?;
    // Das Bündel bringt seine eigene Push-URL mit – stammt es von einem
    // Test-PC (oder geht es auf einen), müssen Relay und Diagnose-Logs
    // sofort mitziehen. Ohne diese Zeile gälte bis zum nächsten App-Start
    // genau der Zwiespalt, den `badhub_host` verhindern soll: Liveticker auf
    // dem einen, Tablets und QR-Codes auf dem anderen System.
    crate::badhub_host::set_aus_push_url(&imported.badhub.url);
    *state.config.lock().expect("Config-Mutex nicht vergiftet") = imported.clone();
    // Der Hinweis gilt für Tablets, Monitore und ferne Hallen — die hängen
    // an der install_id. Turnierleitungs-Geräte hängen dagegen an eigenen
    // Tokens, die das Bündel bewusst nicht enthält (ADR 0012); am neuen PC
    // gekoppelte bleiben, vom alten PC übernommene gibt es nicht.
    tracing::info!(
        "Master-Identität importiert (install_id übernommen) — Tablets, Monitore und ferne Hallen bleiben verbunden; Turnierleitungs-Geräte des alten PCs müssen neu gekoppelt werden"
    );
    Ok(imported)
}

/// Pfad zum Offline-Cache des geteilten Aussprache-Wörterbuchs. Liegt im
/// App-Config-Verzeichnis neben der config.json.
fn pronunciations_cache_path(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_config_dir()
        .expect("App-Config-Verzeichnis ist verfügbar")
        .join("pronunciations_cache.json")
}

/// Ein Eintrag des geteilten Aussprache-Wörterbuchs (= `NameOverride`).
/// `ipa` ist optional (nur für den Azure-`<phoneme>`-Pfad); fehlt es in der
/// API-Antwort, bleibt es `None` und wird beim Senden weggelassen.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct SharedPronunciation {
    pub name: String,
    #[serde(default)]
    pub say: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipa: Option<String>,
}

#[derive(serde::Deserialize)]
struct PronunciationsResp {
    #[serde(default)]
    entries: Vec<SharedPronunciation>,
}

/// Basis-Origin (`https://badhub.de`) aus der konfigurierten Badhub-URL.
pub(crate) fn badhub_origin(url: &str) -> Option<String> {
    let base = reqwest::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())?;
    if base == "null" {
        None
    } else {
        Some(base)
    }
}

/// Lädt das geteilte Aussprache-Wörterbuch von Badhub (öffentlicher GET).
/// Erfolgreiche Antworten werden lokal gecached; bei fehlendem Internet wird
/// der Cache geliefert, damit die Ansage auch im reinen LAN-Hallenbetrieb
/// korrekt spricht. Liefert nie einen Fehler – schlimmstenfalls eine leere Liste.
#[tauri::command]
pub async fn fetch_pronunciations(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<SharedPronunciation>, String> {
    // Basis-URL aus der Config ziehen (Guard vor dem await wieder freigeben).
    let base = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        badhub_origin(&cfg.badhub.url)
    };
    let cache = pronunciations_cache_path(&app);

    if let Some(base) = base {
        let url = format!("{base}/api/v1/pronunciations");
        let fetched: Option<Vec<SharedPronunciation>> = async {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .ok()?;
            let resp = client.get(&url).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let body: PronunciationsResp = resp.json().await.ok()?;
            Some(body.entries)
        }
        .await;

        if let Some(entries) = fetched {
            // Cache schreiben (best effort – Fehler hier sind unkritisch).
            if let Ok(json) = serde_json::to_string(&entries) {
                if let Some(dir) = cache.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&cache, json);
            }
            return Ok(entries);
        }
    }

    // Offline/Fehler → zuletzt gecachte Liste (oder leer).
    match std::fs::read_to_string(&cache) {
        Ok(s) => Ok(serde_json::from_str(&s).unwrap_or_default()),
        Err(_) => Ok(Vec::new()),
    }
}

/// Teilt lokale Aussprache-Korrekturen mit der Community-DB (POST, opt-in).
/// Wird vom Frontend nur aufgerufen, wenn `share_corrections` aktiv ist.
#[tauri::command]
pub async fn share_pronunciations(
    state: State<'_, AppState>,
    entries: Vec<SharedPronunciation>,
) -> Result<usize, String> {
    if entries.is_empty() {
        return Ok(0);
    }
    let (base, install_id) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (badhub_origin(&cfg.badhub.url), cfg.install_id.clone())
    };
    let Some(base) = base else {
        return Err("Badhub-URL ungültig".to_string());
    };
    let url = format!("{base}/api/v1/pronunciations");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let body = serde_json::json!({ "entries": entries, "install_id": install_id });
    let resp = client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    Ok(entries.len())
}

// ── Hallen-Check-In: Sicht der Turnierleitung (Schnitt C) ────────────────────
//
// Der Abruf läuft über diese Commands und **nicht** per `fetch()` aus React
// gegen badhub (Architekturregel R1). Das ist hier keine Formalie: das
// Liveticker-Passwort bleibt damit im Backend und taucht in keinem
// WebView-Request auf.

/// Zieht die Zugangsdaten des Check-Ins aus der Config.
///
/// `None` heißt „nicht eingerichtet" — kein Häkchen, keine Turnier-GUID oder
/// eine unbrauchbare badhub-URL. Der Aufrufer liefert dann `Unsupported`, und
/// die Oberfläche blendet den Bereich aus (AK-A6, C4).
fn checkin_zugang(cfg: &AppConfig) -> Option<(String, String, String)> {
    if !cfg.checkin_bereit() {
        return None;
    }
    let base = badhub_origin(&cfg.badhub.url)?;
    Some((base, cfg.badhub.password.clone(), cfg.checkin_guid()))
}

/// Adresse der badhub-Hallenansicht des Check-Ins (`…/checkin/<GUID>/halle`)
/// — `None`, solange der Check-In nicht eingerichtet ist. Für die Kachel
/// „Check-In" in der Feldwahl (`/felder`).
pub(crate) fn checkin_hallen_url(cfg: &AppConfig) -> Option<String> {
    let (base, _, uuid) = checkin_zugang(cfg)?;
    Some(crate::badhub::checkin_state::hall_url(&base, &uuid))
}

/// Der Check-In-Stand für die Turnierleitungs-Sicht (AK-C1, C5).
///
/// **Liefert nie `Err`** — auch nicht ohne Internet und nicht gegen ein
/// badhub, das den Kanal noch nicht kennt. Beides kommt als
/// [`Availability`](crate::badhub::checkin_state::Availability) zurück, damit
/// die Seite einen verständlichen Hinweis zeigen kann statt einer
/// Fehlermeldung (AK-C3, C4).
///
/// Bewusst **ohne** lokalen Zwischenspeicher: badhub speichert, bts-light
/// zeigt an (AK-C13).
#[tauri::command]
pub async fn checkin_state(
    state: State<'_, AppState>,
) -> Result<crate::badhub::checkin_state::CheckinView, String> {
    use crate::badhub::checkin_state::{fetch_state, Availability, CheckinView};

    let zugang = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        checkin_zugang(&cfg)
    };

    let Some((base, password, uuid)) = zugang else {
        return Ok(CheckinView::unavailable(
            Availability::Unsupported,
            "Der Hallen-Check-In ist für dieses Turnier nicht eingerichtet.",
        ));
    };

    let mut view = fetch_state(&checkin_client(), &base, &password, &uuid).await;
    // Setzplätze aus dem BTP-Stand ergänzen (Spec setzplaetze-anzeigen).
    if let Some(snap) = state.tablet.snapshot_clone() {
        crate::badhub::checkin_state::setzungen_eintragen(&mut view, &snap.entries);
    }
    // Links zur öffentlichen Seite und zum QR-Aushang: aus der Config
    // gebaut, sobald der Check-In eingerichtet ist — auch bei „offline",
    // denn die Adresse selbst gilt unabhängig von der Erreichbarkeit.
    view.public_url = crate::badhub::checkin_state::public_url(&base, &uuid);
    view.poster_url = crate::badhub::checkin_state::poster_url(&base, &uuid);
    view.hall_url = crate::badhub::checkin_state::hall_url(&base, &uuid);
    view.schedule_url = crate::badhub::checkin_state::schedule_url(&base, &uuid);
    Ok(view)
}

/// Einen Spieler von Hand setzen, zurücksetzen oder entsperren (AK-C2).
///
/// `action`: `check_in` · `reset` · `unlock`. Das Zurücksetzen sperrt den
/// Selbst-Check-In — entschieden wird das in badhub, nicht hier.
#[tauri::command]
pub async fn checkin_set_player(
    state: State<'_, AppState>,
    event_id: i64,
    player_id: i64,
    action: String,
) -> Result<(), String> {
    let zugang = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        if cfg.slave_mode {
            // Genau ein Master schreibt (Mehr-Hallen-Regel D7). Ein Slave
            // zeigt den Stand an, greift aber nicht ein.
            return Err("Diese Instanz läuft als Slave und kann den Check-In nur anzeigen.".into());
        }
        checkin_zugang(&cfg)
    };
    let Some((base, password, uuid)) = zugang else {
        return Err("Der Hallen-Check-In ist für dieses Turnier nicht eingerichtet.".into());
    };

    crate::badhub::checkin_state::set_player(
        &checkin_client(),
        &base,
        &password,
        &uuid,
        event_id,
        player_id,
        &action,
    )
    .await
}

/// Anfangszeit und Anmeldeschluss einer Klasse ändern (AK-C12).
///
/// Der Wert landet sofort in badhub; bts-light hält **keine** eigene Kopie
/// (AK-C13). Ohne Verbindung wird der Versuch abgelehnt statt
/// zwischengespeichert (AK-C14).
#[tauri::command]
pub async fn checkin_set_times(
    state: State<'_, AppState>,
    event_id: i64,
    starts_at: Option<String>,
    closes_at: Option<String>,
) -> Result<(), String> {
    let zugang = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        if cfg.slave_mode {
            return Err("Diese Instanz läuft als Slave und kann den Check-In nur anzeigen.".into());
        }
        checkin_zugang(&cfg)
    };
    let Some((base, password, uuid)) = zugang else {
        return Err("Der Hallen-Check-In ist für dieses Turnier nicht eingerichtet.".into());
    };

    crate::badhub::checkin_state::set_times(
        &checkin_client(),
        &base,
        &password,
        &uuid,
        event_id,
        starts_at.as_deref(),
        closes_at.as_deref(),
    )
    .await
}

/// Baut den Ansagetext für eine Klasse (AK-C6 bis C8).
///
/// `kind`: `deadline` („Noch N Minuten bis Anmeldeschluss …") oder `missing`
/// (die fehlenden Spieler). `Ok(None)` heißt „es gibt nichts anzusagen" —
/// niemand fehlt oder der Anmeldeschluss ist vorbei.
///
/// **Der Stand wird dafür frisch geholt**, nicht aus der Anzeige übernommen:
/// zwischen dem letzten Poll und dem Klick können 15 Sekunden liegen, und eine
/// Ansage, die einen bereits Eingecheckten ausruft, schickt jemanden umsonst
/// zur Turnierleitung.
///
/// Gesprochen wird ausschließlich nach diesem Aufruf, also nach einem Klick
/// (AK-C10) — die App sagt nie von selbst etwas an.
#[tauri::command]
pub async fn checkin_announcement(
    state: State<'_, AppState>,
    event_id: i64,
    kind: String,
) -> Result<Option<String>, String> {
    use crate::badhub::checkin_state::{deadline_text, fetch_state, missing_text};

    let (zugang, max_names) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (checkin_zugang(&cfg), cfg.checkin.missing_names_max)
    };
    let Some((base, password, uuid)) = zugang else {
        return Err("Der Hallen-Check-In ist für dieses Turnier nicht eingerichtet.".into());
    };

    let view = fetch_state(&checkin_client(), &base, &password, &uuid).await;
    let Some(klasse) = view.classes.iter().find(|k| k.event_id == event_id) else {
        return Err("Diese Spielklasse steht nicht mehr in der Meldeliste.".into());
    };

    match kind.as_str() {
        "deadline" => Ok(deadline_text(klasse, chrono::Local::now().naive_local())),
        "missing" => Ok(missing_text(klasse, max_names)),
        _ => Err("Unbekannte Ansage.".into()),
    }
}

/// Frischer Client je Aufruf — wie bei [`fetch_pronunciations`]. Der Poll-Takt
/// der Check-In-Sicht liegt bei Sekunden, nicht Millisekunden; ein
/// vorgehaltener Client im `AppState` wäre hier Zustand ohne Gegenwert.
fn checkin_client() -> reqwest::Client {
    crate::badhub::checkin_state::build_client()
}

/// Koppelt diesen PC an ein badhub-Turnier (Quelle badhub, Paket L2): Code
/// einlösen, Turnierpaket laden und ablegen, Turnier in der Konfiguration
/// vermerken. Die Quelle selbst stellt erst das Speichern im Assistenten um.
///
/// Die API-Basis folgt der Push-Adresse (Testsystem-Schalter); der Code
/// und die Antwort landen nie im Log.
#[tauri::command]
pub async fn badhub_koppeln(
    app: AppHandle,
    state: State<'_, AppState>,
    code: String,
    geraet_name: String,
) -> Result<crate::quelle::badhub::Kopplung, String> {
    let (push_url, install_id) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (cfg.badhub.url.clone(), cfg.install_id.clone())
    };
    if install_id.trim().is_empty() {
        return Err("Die Installations-ID fehlt — bitte die Einrichtung einmal speichern.".into());
    }
    let basis = crate::quelle::badhub::api_basis(&push_url)?;
    let daten = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let kopplung =
        crate::quelle::badhub::koppeln(&basis, &daten, &code, &install_id, &geraet_name).await?;
    let turnier = kopplung.turnier.clone();
    mutate_config(&app, &state, move |cfg| {
        cfg.badhub_turnier = turnier;
        Ok(())
    })?;
    Ok(kopplung)
}

/// Koppelt diesen PC mit einem Punktspiel aus badhub (Live-Scoring für
/// Punktspiele): Code einlösen, Gerätetoken verschlüsselt ablegen, Kopplung in
/// die Konfiguration schreiben. Die Quelle selbst stellt das Setup um.
#[tauri::command]
pub async fn punktspiel_koppeln(
    app: AppHandle,
    state: State<'_, AppState>,
    code: String,
    geraet_name: String,
) -> Result<crate::quelle::punktspiel::Kopplung, String> {
    let (push_url, install_id) = {
        let cfg = state.config.lock().expect("config lock");
        (cfg.badhub.url.clone(), cfg.install_id.clone())
    };
    if install_id.trim().is_empty() {
        return Err("Die Installations-ID fehlt — bitte die Einrichtung einmal speichern.".into());
    }
    let basis = crate::quelle::punktspiel::api_basis(&push_url)?;
    let daten = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let kopplung =
        crate::quelle::punktspiel::koppeln(&basis, &daten, &code, &install_id, &geraet_name)
            .await?;
    let punktspiel = kopplung.punktspiel.clone();
    mutate_config(&app, &state, move |cfg| {
        cfg.punktspiel = punktspiel;
        Ok(())
    })?;
    Ok(kopplung)
}

/// Das gekoppelte Punktspiel, falls eines gekoppelt ist.
#[tauri::command]
pub fn punktspiel_info(state: State<'_, AppState>) -> Option<crate::config::PunktspielConfig> {
    let cfg = state.config.lock().expect("config lock");
    cfg.punktspiel.gekoppelt().then(|| cfg.punktspiel.clone())
}

/// Die Begegnungen des laufenden Punktspiels bzw. Hallenspieltags (Position
/// und Name) — für die Monitor-Ziele „Begegnung n“ und „zwei Begegnungen“
/// (ADR 0110). Leer, wenn die Quelle kein Punktspiel ist.
#[tauri::command]
pub fn punktspiel_begegnungen(
    state: State<'_, AppState>,
) -> Vec<crate::quelle::punktspiel::BegegnungKurz> {
    let punktspiel =
        state.config.lock().expect("config lock").quelle == crate::config::QuelleArt::Punktspiel;
    if punktspiel {
        crate::quelle::punktspiel::begegnungen_kurz()
    } else {
        Vec::new()
    }
}

/// Gekoppeltes badhub-Turnier (für den Einrichtungsassistenten); `None`, wenn
/// keins gekoppelt ist.
#[tauri::command]
pub fn badhub_turnier_info(
    state: State<'_, AppState>,
) -> Option<crate::config::BadhubTurnierConfig> {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    cfg.badhub_turnier
        .gekoppelt()
        .then(|| cfg.badhub_turnier.clone())
}

/// Abgleich mit badhub (Paket L3) für das Hauptfenster: „badhub: aktuell“ /
/// „N Ereignisse warten …“, Lease-Zustand, welche Knöpfe gehen. `None` bei
/// BTP oder ohne geladenes badhub-Turnier.
#[tauri::command]
pub fn badhub_abgleich(state: State<'_, AppState>) -> Option<crate::quelle::badhub::Abgleich> {
    let badhub = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        cfg.quelle == crate::config::QuelleArt::Badhub && !cfg.slave_mode
    };
    badhub.then(crate::quelle::badhub::abgleich_lage).flatten()
}

/// „Turnier beenden / Steuerung an badhub zurückgeben“ (Paket L3): nur mit
/// leerer Outbox; danach wird der Personenauszug gelöscht.
#[tauri::command]
pub async fn badhub_turnier_beenden() -> Result<String, String> {
    crate::quelle::badhub::turnier_beenden().await
}

/// „Steuerung wieder übernehmen“ nach Rückgabe oder Rückholung (Paket L3).
#[tauri::command]
pub async fn badhub_steuerung_uebernehmen() -> Result<String, String> {
    crate::quelle::badhub::steuerung_uebernehmen().await
}

/// Slave-Schlüssel des Turnier-PCs (Anzeigeform) für LAN-Ansage-Slaves eines
/// badhub-Turniers; `None` bei BTP oder ohne geladenes Turnier.
#[tauri::command]
pub fn badhub_slave_schluessel(state: State<'_, AppState>) -> Option<String> {
    let badhub = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        cfg.quelle == crate::config::QuelleArt::Badhub && !cfg.slave_mode
    };
    badhub
        .then(crate::quelle::badhub::slave_schluessel_anzeige)
        .flatten()
}

/// Lage des Standby (Paket S2) für das Hauptfenster eines badhub-Slaves;
/// `None` bei BTP, am Hauptrechner oder ohne geladenes Turnier.
#[tauri::command]
pub fn badhub_standby_lage(
    state: State<'_, AppState>,
) -> Option<crate::quelle::badhub::standby::StandbyLage> {
    let slave = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        cfg.quelle == crate::config::QuelleArt::Badhub && cfg.slave_mode
    };
    slave.then(crate::quelle::badhub::standby_lage).flatten()
}

/// Notfall-Sicherung (`notfall-<uuid>.btsk`) einlesen (Paket S2). Der Pfad
/// kommt aus dem Dateidialog; gelesen wird nur diese eine Datei.
#[tauri::command]
pub fn badhub_sicherung_einlesen(
    state: State<'_, AppState>,
    pfad: String,
) -> Result<String, String> {
    {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        if cfg.quelle != crate::config::QuelleArt::Badhub {
            return Err("Dieser PC ist nicht mit einem badhub-Turnier gekoppelt.".into());
        }
    }
    crate::quelle::badhub::sicherung_einlesen(std::path::Path::new(pfad.trim()))
}

/// „Hauptrechner ausgefallen – Turnier übernehmen“ (Paket S2, nur am
/// Desktop): Spiegel → Protokoll, Lease unter der bisherigen Epoche, dann
/// läuft dieser PC als Turnier-PC (kein Slave mehr) — die Übertragung
/// startet neu, Tablet-Server, TL-Web und Auto-Vergabe wie beim
/// Hauptrechner.
#[tauri::command]
pub fn badhub_standby_uebernehmen(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        if cfg.quelle != crate::config::QuelleArt::Badhub || !cfg.slave_mode {
            return Err("Übernehmen geht nur an einem Standby-PC eines badhub-Turniers.".into());
        }
    }
    // Schon übernommen (z. B. ein früherer Versuch scheiterte erst beim
    // Speichern der Einstellungen)? Dann nur noch auf den Master-Betrieb
    // umstellen — ein zweiter Klick soll das zu Ende bringen.
    let text = if crate::quelle::badhub::haelt_lease() {
        "Turnier war schon übernommen — dieser PC läuft jetzt als Turnier-PC.".to_string()
    } else {
        crate::quelle::badhub::standby_uebernehmen()?
    };
    let lief = state
        .sync_task
        .lock()
        .expect("Task-Mutex nicht vergiftet")
        .is_some();
    let weiter = |e: String| {
        format!(
            "Das Turnier ist übernommen, aber {e} — bitte noch einmal „Hauptrechner ausgefallen – \
             Turnier übernehmen“ drücken oder im Assistenten „Ansage-Slave“ ausschalten."
        )
    };
    mutate_config(&app, &state, |cfg| {
        cfg.slave_mode = false;
        Ok(())
    })
    .map_err(|e| {
        weiter(format!(
            "die Einstellungen ließen sich nicht speichern ({e})"
        ))
    })?;
    if lief {
        stop_sync_kern(&state);
        start_sync_kern(&app, &state)
            .map_err(|e| weiter(format!("die Übertragung startete nicht neu ({e})")))?;
    }
    Ok(text)
}

/// Slave-Schlüssel am Ansage-Slave eintragen (vom Turnier-PC abgelesen).
#[tauri::command]
pub fn badhub_slave_schluessel_setzen(
    app: AppHandle,
    state: State<'_, AppState>,
    schluessel: String,
) -> Result<(), String> {
    let uuid = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        cfg.badhub_turnier.uuid.clone()
    };
    if uuid.trim().is_empty() {
        return Err("Erst diesen PC mit einem Kopplungscode koppeln.".into());
    }
    let daten = app.path().app_data_dir().map_err(|e| e.to_string())?;
    crate::quelle::badhub::slave_schluessel_setzen(&daten, &uuid, &schluessel)
}

/// Testet die Verbindung zu BTP und liefert bei Erfolg den Turniernamen.
#[tauri::command]
pub async fn test_btp(host: String, port: u16, password: Option<String>) -> Result<String, String> {
    let snapshot = client::fetch_snapshot(&host, port, password.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    Ok(snapshot.tournament_name)
}

/// Vertont eine Ansage über den gewählten Cloud-Dienst und liefert das Audio
/// als Base64. Zugang und Stimme kommen aus der gespeicherten Konfiguration
/// oder – am Cloud-Slave – aus der vom Master geerbten Config (ADR 0003);
/// beides bleibt im Backend. Ergebnis wird je SSML auf Platte gecacht.
///
/// Seit E1 der Spec `ansage-offline-stimme` (ADR 0105): Die ganze Vertonung
/// läuft unter der harten Frist; scheitert sie an der Leitung, sperrt ein
/// Merker den Dienst, bis eine Hintergrundprüfung ihn wieder erreicht. Eine
/// vollständig gecachte Ansage spielt trotzdem. Fehler → `Err` mit einem Text
/// ohne Adresse und ohne Antwort des Dienstes; das Frontend spricht dann mit
/// der Ersatzstimme.
#[tauri::command]
pub async fn azure_tts_speak(
    app: AppHandle,
    state: State<'_, AppState>,
    ssml: String,
) -> Result<String, String> {
    use base64::Engine;
    let cfg = AppConfig::load_from(&config_path(&app)).map_err(|e| e.to_string())?;
    let inherited = state
        .inherited_azure
        .lock()
        .expect("inherited_azure-Mutex nicht vergiftet")
        .clone();
    let Some((ziel, teilen)) = effective_tts_mit_teilen(&cfg.azure_tts, inherited.as_ref()) else {
        return Err("Cloud-Stimme nicht konfiguriert".to_string());
    };
    let app_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let cache_dir = app_dir.join("tts-cache");
    let (erg, pruefer) = vertonen_mit_netzlage(
        &ziel,
        &state.netzlage,
        Auftrag {
            ssml: &ssml,
            teilen,
            cache: TeileCache::Platte(&cache_dir),
            weg: "pc",
            app_dir: Some(&app_dir),
        },
    )
    .await;
    if pruefer {
        netzlage_pruefer_starten(state.netzlage.clone());
    }
    let e = erg.map_err(|f| f.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(e.bytes))
}

/// Wo die Teile einer geteilten Ansage zwischengespeichert werden: auf Platte
/// (PC-Ansage) oder im Arbeitsspeicher (Ansage-Seiten, E9).
#[derive(Clone, Copy)]
enum TeileCache<'a> {
    Platte(&'a std::path::Path),
    Ram(&'a Mutex<crate::tts_verbrauch::SeitenCache>),
}

/// Ergebnis einer geteilten Vertonung.
struct TeileErgebnis {
    wav: Vec<u8>,
    /// Zeichen der neu vertonten Teile (für den Zähler, E8).
    zeichen_neu: u64,
    /// Alle Teile kamen aus einem Cache.
    alle_aus_cache: bool,
}

/// Scheitern einer geteilten Vertonung: der schwerste Teil-Fehler, und was
/// bis dahin schon bezahlt wurde.
#[derive(Debug)]
struct TeileFehler {
    fehler: crate::tts_text::netz::TtsFehler,
    zeichen_neu: u64,
}

/// Höchstens so viele Teile gleichzeitig beim Anbieter (Ratenbremse).
const TEILE_GLEICHZEITIG: usize = 3;

/// Was eine Vertonung braucht — im Betrieb ein [`TtsZiel`], im Test eine
/// Attrappe ohne Netz.
trait Stimme: Sync {
    /// Vertont übers Netz (der Dienst schaut selbst zuerst in den
    /// Plattencache, wenn `dir` gesetzt ist).
    fn vertone(
        &self,
        ssml: &str,
        dir: Option<&std::path::Path>,
        format: crate::tts_text::Format,
    ) -> impl std::future::Future<Output = Result<Vertont, crate::tts_text::netz::TtsFehler>> + Send;
    /// Nur der Blick in den Plattencache, ohne Netz.
    fn aus_plattencache(
        &self,
        ssml: &str,
        dir: &std::path::Path,
        format: crate::tts_text::Format,
    ) -> Option<Vertont>;
    /// Schlüssel im Arbeitsspeicher-Cache der Ansage-Seiten.
    fn ram_schluessel(&self, ssml: &str) -> String;
    /// Host des Dienstes = Schlüssel des Ausfall-Merkers.
    fn host(&self) -> String;
    /// Config-Wert (Zähler, Log).
    fn dienst(&self) -> &'static str;
    /// Anzeigename für Fehlertexte.
    fn name(&self) -> &'static str;
    /// Harte Frist um die ganze Vertonung (ADR 0105).
    fn harte_frist(&self) -> std::time::Duration {
        crate::tts_netzlage::HARTE_FRIST
    }
}

/// Gemeinsamer Rahmen einer Vertonung: Cache, Merker-Stand beim Start und
/// die eine Frist für alle Anfragen.
#[derive(Clone, Copy)]
struct Lauf<'a> {
    cache: TeileCache<'a>,
    gesperrt: bool,
    frist: tokio::time::Instant,
}

/// Wartet höchstens bis zur gemeinsamen Frist.
async fn unter_frist<S: Stimme>(
    stimme: &S,
    frist: tokio::time::Instant,
    f: impl std::future::Future<Output = Result<Vertont, crate::tts_text::netz::TtsFehler>>,
) -> Result<Vertont, crate::tts_text::netz::TtsFehler> {
    tokio::time::timeout_at(frist, f)
        .await
        .unwrap_or_else(|_| Err(crate::tts_text::netz::TtsFehler::frist(stimme.name())))
}

/// Vertont und wiederholt **einmal sofort**, wenn schon der Verbindungsaufbau
/// scheiterte: In einem wackligen Hallennetz gelingt der nächste Aufbau meist
/// (ADR 0105, Nachtrag 02.01.2027). Andere Fehler werden nicht wiederholt — ab
/// der stehenden Verbindung kann der Anbieter die Anfrage schon berechnet
/// haben. Die harte Frist des Aufrufers umschließt beide Versuche.
async fn mit_zweitem_aufbau<S: Stimme>(
    stimme: &S,
    ssml: &str,
    dir: Option<&std::path::Path>,
    format: crate::tts_text::Format,
) -> Result<Vertont, crate::tts_text::netz::TtsFehler> {
    match stimme.vertone(ssml, dir, format).await {
        Err(f) if f.kennwort == "verbindung" => {
            tracing::info!(
                dienst = stimme.dienst(),
                "Cloud-Stimme: Verbindungsaufbau gescheitert, zweiter Versuch"
            );
            stimme.vertone(ssml, dir, format).await
        }
        erg => erg,
    }
}

/// Ein Teil: bei gesetztem Merker nur aus dem Plattencache (Arbeitsspeicher-
/// Treffer hat [`teile_zusammenbauen`] schon vorher eingesammelt), sonst
/// übers Netz unter der Frist.
async fn teil_holen<'a, S: Stimme>(
    stimme: &'a S,
    teil: &'a str,
    dir: Option<&'a std::path::Path>,
    gesperrt: bool,
    frist: tokio::time::Instant,
) -> Result<Vertont, crate::tts_text::netz::TtsFehler> {
    use crate::tts_text::Format;
    if gesperrt {
        return dir
            .and_then(|d| stimme.aus_plattencache(teil, d, Format::Wav24))
            .ok_or_else(|| crate::tts_text::netz::TtsFehler::gesperrt(stimme.name()));
    }
    unter_frist(
        stimme,
        frist,
        mit_zweitem_aufbau(stimme, teil, dir, Format::Wav24),
    )
    .await
}

/// Vertont eine geteilte Ansage (Spec `ansage-in-teilen`): jeder Teil als WAV
/// über den Cache, fehlende parallel, dann zusammengesetzt.
async fn in_teilen_vertonen<S: Stimme>(
    stimme: &S,
    teile: &[String],
    lauf: &Lauf<'_>,
) -> Result<TeileErgebnis, TeileFehler> {
    let ram_schluessel: Vec<String> = teile
        .iter()
        .map(|t| stimme.ram_schluessel(&format!("teil-wav24|{t}")))
        .collect();
    let (gesperrt, frist) = (lauf.gesperrt, lauf.frist);
    teile_zusammenbauen(teile, &ram_schluessel, lauf.cache, |teil, dir| {
        teil_holen(stimme, teil, dir, gesperrt, frist)
    })
    .await
}

/// Rang einer Fehlerklasse: Der schwerste Teil-Fehler entscheidet über den
/// Merker und den Ganz-Versuch.
fn klassen_rang(k: crate::tts_text::netz::Klasse) -> u8 {
    use crate::tts_text::netz::Klasse;
    match k {
        Klasse::Netz => 3,
        Klasse::Drossel | Klasse::Zugang => 2,
        Klasse::Inhalt => 1,
    }
}

/// Kern von [`in_teilen_vertonen`] ohne Netz: `vertone(teil, plattencache)`
/// liefert das Audio eines Teils; testbar mit einer Attrappe.
async fn teile_zusammenbauen<'a, F, Fut>(
    teile: &'a [String],
    ram_schluessel: &[String],
    cache: TeileCache<'a>,
    vertone: F,
) -> Result<TeileErgebnis, TeileFehler>
where
    F: Fn(&'a str, Option<&'a std::path::Path>) -> Fut,
    Fut: std::future::Future<Output = Result<Vertont, crate::tts_text::netz::TtsFehler>>,
{
    let mut audio: Vec<Option<Vec<u8>>> = vec![None; teile.len()];
    let mut aus_cache = vec![false; teile.len()];
    if let TeileCache::Ram(c) = &cache {
        let mut c = c.lock().expect("seiten_cache-Mutex nicht vergiftet");
        for (i, k) in ram_schluessel.iter().enumerate() {
            if let Some((_, bytes)) = c.holen(k, now_ms()) {
                audio[i] = Some(bytes);
                aus_cache[i] = true;
            }
        }
    }
    let dir = match &cache {
        TeileCache::Platte(d) => Some(*d),
        TeileCache::Ram(_) => None,
    };
    // Gleiche Teile (zweimal derselbe Name) nur einmal anfragen.
    let mut fehlend: Vec<usize> = Vec::new();
    for i in (0..teile.len()).filter(|i| audio[*i].is_none()) {
        if !fehlend.iter().any(|&j| teile[j] == teile[i]) {
            fehlend.push(i);
        }
    }
    use futures_util::StreamExt;
    // Futures vorab als Vec: eine Closure im Stream-Typ bricht die
    // `Send`-Prüfung der Tauri-Commands (höherrangige Lebensdauer).
    let anfragen: Vec<Fut> = fehlend
        .iter()
        .copied()
        .map(|i| vertone(teile[i].as_str(), dir))
        .collect();
    let ergebnisse: Vec<Result<Vertont, crate::tts_text::netz::TtsFehler>> =
        futures_util::stream::iter(anfragen)
            .buffered(TEILE_GLEICHZEITIG)
            .collect()
            .await;
    let mut zeichen_neu = 0;
    let mut fehler: Option<crate::tts_text::netz::TtsFehler> = None;
    for (&i, erg) in fehlend.iter().zip(ergebnisse) {
        let v = match erg {
            Ok(v) => v,
            Err(e) => {
                let e = e.mit_vorsatz(&format!("Teil {}", i + 1));
                if fehler
                    .as_ref()
                    .is_none_or(|f| klassen_rang(e.klasse) > klassen_rang(f.klasse))
                {
                    fehler = Some(e);
                }
                continue;
            }
        };
        if !v.aus_cache {
            zeichen_neu += ansage_zeichen(&teile[i]);
        }
        if let TeileCache::Ram(c) = &cache {
            c.lock()
                .expect("seiten_cache-Mutex nicht vergiftet")
                .ablegen(
                    ram_schluessel[i].clone(),
                    "audio/wav".to_string(),
                    v.bytes.clone(),
                    now_ms(),
                );
        }
        let gleiche: Vec<usize> = (0..teile.len())
            .filter(|&j| audio[j].is_none() && teile[j] == teile[i])
            .collect();
        for j in gleiche {
            audio[j] = Some(v.bytes.clone());
            aus_cache[j] = v.aus_cache;
        }
    }
    // „Nie mischen": fehlt ein Teil, scheitert die ganze geteilte Ansage —
    // die schon bezahlten Teile bleiben gecacht und gebucht.
    if let Some(fehler) = fehler {
        return Err(TeileFehler {
            fehler,
            zeichen_neu,
        });
    }
    let alle_aus_cache = aus_cache.iter().all(|c| *c);
    let wavs: Vec<Vec<u8>> = audio.into_iter().flatten().collect();
    let wav = crate::tts_teile::zusammensetzen(&wavs).map_err(|meldung| TeileFehler {
        fehler: crate::tts_text::netz::TtsFehler::inhalt(meldung),
        zeichen_neu,
    })?;
    Ok(TeileErgebnis {
        wav,
        zeichen_neu,
        alle_aus_cache,
    })
}

/// Eine Buchung für den Zeichenzähler: (Zeichen, aus dem Cache).
type Buchung = (u64, bool);

/// Ergebnis einer Ansage-Vertonung.
struct KernErgebnis {
    mime: String,
    bytes: Vec<u8>,
    /// Ganz ohne Netz entstanden.
    aus_cache: bool,
}

/// Ablauf einer Ansage (Spec `ansage-offline-stimme`, „Ablauf einer Ansage",
/// PC-Weg und Seiten-Weg gleich): erst die Teile, dann die ganze Ansage aus
/// dem Cache — auch bei gesetztem Merker —, dann nur bei einem Inhalt-Fehler
/// und freiem Dienst die ganze Ansage übers Netz. Alles unter einer Frist.
async fn ansage_vertonen_kern<S: Stimme>(
    stimme: &S,
    ssml: &str,
    teile: Option<&[String]>,
    lauf: Lauf<'_>,
    buchungen: &mut Vec<Buchung>,
) -> Result<KernErgebnis, crate::tts_text::netz::TtsFehler> {
    use crate::tts_text::netz::{Klasse, TtsFehler};
    use crate::tts_text::Format;
    let mut teil_fehler = None;
    if let Some(teile) = teile {
        match in_teilen_vertonen(stimme, teile, &lauf).await {
            Ok(e) => {
                buchungen.push((e.zeichen_neu, e.alle_aus_cache));
                return Ok(KernErgebnis {
                    mime: "audio/wav".to_string(),
                    bytes: e.wav,
                    aus_cache: e.alle_aus_cache,
                });
            }
            Err(e) => {
                if e.zeichen_neu > 0 {
                    buchungen.push((e.zeichen_neu, false));
                }
                if !lauf.gesperrt {
                    tracing::warn!(
                        dienst = stimme.dienst(),
                        kennwort = e.fehler.kennwort,
                        "Cloud-Stimme: Ansage in Teilen gescheitert"
                    );
                }
                teil_fehler = Some(e.fehler);
            }
        }
    }
    let ram_schluessel = stimme.ram_schluessel(ssml);
    let treffer = match lauf.cache {
        TeileCache::Platte(d) => stimme
            .aus_plattencache(ssml, d, Format::Mp3)
            .map(|v| (v.mime.to_string(), v.bytes)),
        TeileCache::Ram(c) => {
            let mut c = c.lock().expect("seiten_cache-Mutex nicht vergiftet");
            c.holen(&ram_schluessel, now_ms())
        }
    };
    if let Some((mime, bytes)) = treffer {
        buchungen.push((0, true));
        return Ok(KernErgebnis {
            mime,
            bytes,
            aus_cache: true,
        });
    }
    // Ein Ganz-Versuch lohnt nur, wenn die Teile am Inhalt scheiterten —
    // nach „Netz" würde er nur ein zweites Mal warten (K2).
    if let Some(f) = teil_fehler {
        if f.klasse != Klasse::Inhalt {
            return Err(f);
        }
    }
    if lauf.gesperrt {
        return Err(TtsFehler::gesperrt(stimme.name()));
    }
    let dir = match lauf.cache {
        TeileCache::Platte(d) => Some(d),
        TeileCache::Ram(_) => None,
    };
    let v = unter_frist(
        stimme,
        lauf.frist,
        mit_zweitem_aufbau(stimme, ssml, dir, Format::Mp3),
    )
    .await?;
    buchungen.push((
        if v.aus_cache { 0 } else { ansage_zeichen(ssml) },
        v.aus_cache,
    ));
    if let TeileCache::Ram(c) = lauf.cache {
        c.lock()
            .expect("seiten_cache-Mutex nicht vergiftet")
            .ablegen(
                ram_schluessel,
                v.mime.to_string(),
                v.bytes.clone(),
                now_ms(),
            );
    }
    Ok(KernErgebnis {
        mime: v.mime.to_string(),
        bytes: v.bytes,
        aus_cache: v.aus_cache,
    })
}

/// Eine Ansage, die vertont werden soll.
struct Auftrag<'a> {
    ssml: &'a str,
    teilen: bool,
    cache: TeileCache<'a>,
    /// „pc" oder „seite" — nur fürs Log.
    weg: &'static str,
    /// Ohne Verzeichnis wird nicht gebucht (Tests).
    app_dir: Option<&'a std::path::Path>,
}

/// Vertonung mit Ausfall-Merker, Buchung und Logzeile. Liefert zusätzlich, ob
/// der Aufrufer den Hintergrund-Prüfer starten muss.
async fn vertonen_mit_netzlage<S: Stimme>(
    stimme: &S,
    netzlage: &Mutex<crate::tts_netzlage::Netzlage>,
    auftrag: Auftrag<'_>,
) -> (Result<KernErgebnis, crate::tts_text::netz::TtsFehler>, bool) {
    use crate::tts_text::netz::Klasse;
    let start = std::time::Instant::now();
    let host = stimme.host();
    let gesperrt = {
        let lage = netzlage.lock().expect("netzlage-Mutex nicht vergiftet");
        lage.gestoert(&host, now_ms())
    };
    let teile = if auftrag.teilen {
        crate::tts_teile::teile_aus_ssml(auftrag.ssml)
    } else {
        None
    };
    let lauf = Lauf {
        cache: auftrag.cache,
        gesperrt,
        frist: tokio::time::Instant::now() + stimme.harte_frist(),
    };
    let mut buchungen = Vec::new();
    let erg =
        ansage_vertonen_kern(stimme, auftrag.ssml, teile.as_deref(), lauf, &mut buchungen).await;
    if let Some(dir) = auftrag.app_dir {
        for &(zeichen, aus_cache) in &buchungen {
            verbrauch_buchen_zeichen(dir, stimme.dienst(), zeichen, aus_cache);
        }
    }
    // Nur ein frischer Netz-Fehler setzt den Merker; die Sperre selbst
    // verlängert ihn nicht (sonst liefe er nie ab).
    let mut pruefer = false;
    if let Err(f) = &erg {
        if !gesperrt && f.klasse == Klasse::Netz {
            let mut lage = netzlage.lock().expect("netzlage-Mutex nicht vergiftet");
            pruefer = lage.netz_fehler(&host, now_ms());
        }
    }
    let zeichen_neu: u64 = buchungen.iter().filter(|b| !b.1).map(|b| b.0).sum();
    let ausgang = match &erg {
        Ok(e) if e.aus_cache => "cache",
        Ok(_) => "gelungen",
        Err(f) => f.kennwort,
    };
    // Nie der Ansagetext — nur Zahlen und feste Wörter.
    tracing::info!(
        dienst = stimme.dienst(),
        weg = auftrag.weg,
        dauer_ms = start.elapsed().as_millis() as u64,
        zeichen = ansage_zeichen(auftrag.ssml),
        zeichen_neu,
        ausgang,
        klasse = erg.as_ref().err().map(|f| f.klasse.wort()).unwrap_or("-"),
        "Cloud-Stimme: Vertonung"
    );
    (erg, pruefer)
}

/// Startet den Hintergrund-Prüfer des Ausfall-Merkers. Er läuft nur, solange
/// ein Dienst gesperrt ist, und unabhängig von der Übertragung (überlebt
/// also das Speichern der Einstellungen, K8).
fn netzlage_pruefer_starten(lage: Arc<Mutex<crate::tts_netzlage::Netzlage>>) {
    tracing::info!("Cloud-Stimme: Dienst gesperrt, Hintergrundprüfung startet");
    tauri::async_runtime::spawn(crate::tts_netzlage::pruefer_lauf(
        lage,
        now_ms,
        |host| async move { crate::tts_netzlage::host_erreichbar(&host).await },
    ));
}

/// Ergebnis einer Vertonung.
struct Vertont {
    mime: &'static str,
    bytes: Vec<u8>,
    /// `true` = kam aus dem Plattencache, beim Anbieter fiel nichts an.
    aus_cache: bool,
}

/// Zeichen, die eine Ansage beim Anbieter kostet — der gesprochene Text ohne
/// SSML-Tags. Näherung: Azure zählt so, ElevenLabs v2 zusätzlich seine
/// Pausen-Tags, OpenAI/Gemini rechnen in Token bzw. Audiosekunden.
fn ansage_zeichen(ssml: &str) -> u64 {
    crate::tts_text::ssml_zu_text(ssml, crate::tts_text::Pausen::Satzzeichen)
        .text
        .chars()
        .count() as u64
}

/// Bucht eine Vertonung in den Zeichenzähler (`tts-zeichen.json`, E8) und
/// schreibt bei neuer Vertonung eine Logzeile — nur Zahlen, nie Text.
fn verbrauch_buchen(app_dir: &std::path::Path, ziel: &TtsZiel, ssml: &str, aus_cache: bool) {
    let zeichen = if aus_cache { 0 } else { ansage_zeichen(ssml) };
    verbrauch_buchen_zeichen(app_dir, ziel.dienst_wert(), zeichen, aus_cache);
}

/// Wie [`verbrauch_buchen`], mit schon gezählten Zeichen (geteilte Ansage:
/// nur die neu vertonten Teile, T7).
fn verbrauch_buchen_zeichen(
    app_dir: &std::path::Path,
    dienst: &str,
    zeichen: u64,
    aus_cache: bool,
) {
    let tag = crate::tts_verbrauch::heute();
    let p = crate::tts_verbrauch::buchen_in_datei(
        &app_dir.join(crate::tts_verbrauch::VERBRAUCH_DATEI),
        &tag,
        dienst,
        zeichen,
        aus_cache,
    );
    if !aus_cache {
        tracing::info!(
            dienst,
            zeichen,
            tag_zeichen = p.zeichen,
            tag_ansagen = p.neu,
            "Cloud-Stimme: Zeichen verbraucht"
        );
    }
}

/// Zeichenzähler der letzten 14 Tage für die Ansagen-Seite (E8).
#[tauri::command]
pub fn tts_verbrauch(app: AppHandle) -> Result<Vec<crate::tts_verbrauch::VerbrauchZeile>, String> {
    let app_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(
        crate::tts_verbrauch::laden(&app_dir.join(crate::tts_verbrauch::VERBRAUCH_DATEI))
            .zeilen(14),
    )
}

/// Wohin eine Ansage zur Vertonung geht (Spec `ansage-elevenlabs`). Der
/// Command heißt aus Kompatibilität weiter `azure_tts_speak`; das SSML ist
/// für alle Dienste dasselbe, die übrigen bekommen es umgewandelt.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TtsZiel {
    Azure {
        region: String,
        key: String,
    },
    ElevenLabs {
        key: String,
        voice: String,
        modell: &'static str,
    },
    OpenAi {
        key: String,
        voice: String,
        modell: &'static str,
    },
    Gemini {
        key: String,
        voice: String,
        modell: &'static str,
    },
    /// Über OpenRouter (Spec `ansage-openrouter`); `modell` z. B.
    /// `elevenlabs/eleven-v3`, `voice` passend zur Modell-Familie.
    OpenRouter {
        key: String,
        voice: String,
        modell: &'static str,
    },
}

impl TtsZiel {
    /// Vertont das SSML zu (MIME-Typ, Audio); mit `cache_dir` über den
    /// Plattencache, ohne (Ansage-Seiten) nur im Speicher.
    async fn vertonen(
        &self,
        ssml: &str,
        cache_dir: Option<&std::path::Path>,
    ) -> Result<Vertont, crate::tts_text::netz::TtsFehler> {
        self.vertonen_fmt(ssml, cache_dir, crate::tts_text::Format::Mp3)
            .await
    }

    /// Wie [`Self::vertonen`], im gewünschten Format (WAV für Teile).
    async fn vertonen_fmt(
        &self,
        ssml: &str,
        cache_dir: Option<&std::path::Path>,
        format: crate::tts_text::Format,
    ) -> Result<Vertont, crate::tts_text::netz::TtsFehler> {
        use crate::tts_text::Format;
        let mp3_oder_wav = match format {
            Format::Mp3 => "audio/mpeg",
            Format::Wav24 => "audio/wav",
        };
        let (mime, (bytes, aus_cache)) = match self {
            Self::Azure { region, key } => (
                mp3_oder_wav,
                match cache_dir {
                    Some(dir) => {
                        crate::azure_tts::synthesize(region, key, ssml, dir, format).await?
                    }
                    None => (
                        crate::azure_tts::synthesize_ohne_cache(region, key, ssml, format).await?,
                        false,
                    ),
                },
            ),
            Self::ElevenLabs { key, voice, modell } => (
                mp3_oder_wav,
                crate::elevenlabs_tts::vertonen(key, voice, modell, ssml, cache_dir, format)
                    .await?,
            ),
            Self::OpenAi { key, voice, modell } => (
                crate::openai_tts::mime_fuer(modell, format),
                crate::openai_tts::vertonen(key, voice, modell, ssml, cache_dir, format).await?,
            ),
            Self::Gemini { key, voice, modell } => (
                "audio/wav",
                crate::gemini_tts::vertonen(key, voice, modell, ssml, cache_dir, format).await?,
            ),
            Self::OpenRouter { key, voice, modell } => (
                crate::openrouter_tts::mime_fuer(modell, format),
                crate::openrouter_tts::vertonen(key, voice, modell, ssml, cache_dir, format)
                    .await?,
            ),
        };
        Ok(Vertont {
            mime,
            bytes,
            aus_cache,
        })
    }

    /// Config-Wert des Dienstes (`"elevenlabs_v3"` …) für Zähler und Cache.
    fn dienst_wert(&self) -> &'static str {
        use crate::config::{dienst_wert, DienstArt};
        dienst_wert(match self {
            Self::Azure { .. } => DienstArt::Azure,
            Self::ElevenLabs { modell, .. } => DienstArt::ElevenLabs(modell),
            Self::OpenAi { modell, .. } => DienstArt::OpenAi(modell),
            Self::Gemini { modell, .. } => DienstArt::Gemini(modell),
            Self::OpenRouter { modell, .. } => DienstArt::OpenRouter(modell),
        })
    }

    /// Schlüssel des Seiten-Caches: Dienst, Stimme und SSML (Tempo und bei
    /// Azure die Stimme stecken im SSML). **Nie** der API-Schlüssel.
    fn seiten_cache_schluessel(&self, ssml: &str) -> String {
        let stimme = match self {
            Self::Azure { .. } => "",
            Self::ElevenLabs { voice, .. }
            | Self::OpenAi { voice, .. }
            | Self::Gemini { voice, .. }
            | Self::OpenRouter { voice, .. } => voice,
        };
        crate::azure_tts::cache_name(&format!("{}|{stimme}|{ssml}", self.dienst_wert()))
    }
}

impl Stimme for TtsZiel {
    fn vertone(
        &self,
        ssml: &str,
        dir: Option<&std::path::Path>,
        format: crate::tts_text::Format,
    ) -> impl std::future::Future<Output = Result<Vertont, crate::tts_text::netz::TtsFehler>> + Send
    {
        self.vertonen_fmt(ssml, dir, format)
    }

    fn aus_plattencache(
        &self,
        ssml: &str,
        dir: &std::path::Path,
        format: crate::tts_text::Format,
    ) -> Option<Vertont> {
        use crate::tts_text::Format;
        let mp3_oder_wav = match format {
            Format::Mp3 => "audio/mpeg",
            Format::Wav24 => "audio/wav",
        };
        let (mime, bytes) = match self {
            Self::Azure { .. } => (
                mp3_oder_wav,
                crate::azure_tts::aus_cache(ssml, dir, format)?,
            ),
            Self::ElevenLabs { voice, modell, .. } => (
                mp3_oder_wav,
                crate::elevenlabs_tts::aus_cache(voice, modell, ssml, dir, format)?,
            ),
            Self::OpenAi { voice, modell, .. } => (
                crate::openai_tts::mime_fuer(modell, format),
                crate::openai_tts::aus_cache(voice, modell, ssml, dir, format)?,
            ),
            Self::Gemini { voice, modell, .. } => (
                "audio/wav",
                crate::gemini_tts::aus_cache(voice, modell, ssml, dir)?,
            ),
            Self::OpenRouter { voice, modell, .. } => (
                crate::openrouter_tts::mime_fuer(modell, format),
                crate::openrouter_tts::aus_cache(voice, modell, ssml, dir, format)?,
            ),
        };
        Some(Vertont {
            mime,
            bytes,
            aus_cache: true,
        })
    }

    fn ram_schluessel(&self, ssml: &str) -> String {
        self.seiten_cache_schluessel(ssml)
    }

    fn host(&self) -> String {
        match self {
            Self::Azure { region, .. } => crate::azure_tts::host(region),
            Self::ElevenLabs { .. } => crate::elevenlabs_tts::HOST.to_string(),
            Self::OpenAi { .. } => crate::openai_tts::HOST.to_string(),
            Self::Gemini { .. } => crate::gemini_tts::HOST.to_string(),
            Self::OpenRouter { .. } => crate::openrouter_tts::HOST.to_string(),
        }
    }

    fn dienst(&self) -> &'static str {
        self.dienst_wert()
    }

    fn harte_frist(&self) -> std::time::Duration {
        match self {
            // OpenRouter: ein Umweg mehr, und für Gemini-Modelle gilt dort
            // dieselbe lange Rechenzeit — lieber messen als abschneiden.
            Self::Gemini { .. } | Self::OpenRouter { .. } => crate::tts_netzlage::GEMINI_FRIST,
            // Realtime: WebSocket-Aufbau plus ganze Antwort, ggf. zweiter
            // Versuch (`openai_realtime::ZWEITER_VERSUCH_BIS`).
            Self::OpenAi { modell, .. } if crate::openai_tts::ist_realtime(modell) => {
                crate::tts_netzlage::GEMINI_FRIST
            }
            _ => crate::tts_netzlage::HARTE_FRIST,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Azure { .. } => "Azure",
            Self::ElevenLabs { .. } => "ElevenLabs",
            Self::OpenAi { .. } => "OpenAI",
            Self::Gemini { .. } => "Gemini",
            Self::OpenRouter { .. } => "OpenRouter",
        }
    }
}

/// Stimme oder die Voreinstellung, wenn leer.
fn stimme_oder(voice: &str, standard: &str) -> String {
    if voice.trim().is_empty() {
        standard.to_string()
    } else {
        voice.trim().to_string()
    }
}

/// Ziel aus Dienst + den Zugangsdaten des jeweiligen Anbieters; `None`, wenn
/// der Schlüssel des GEWÄHLTEN Dienstes fehlt. Gemeinsam für eigene und
/// geerbte Config.
fn tts_ziel(
    dienst: &str,
    azure: (&str, &str),
    elevenlabs: (&str, &str),
    openai: (&str, &str),
    gemini: (&str, &str),
    openrouter: (&str, &std::collections::BTreeMap<String, String>),
) -> Option<TtsZiel> {
    use crate::config::{
        dienst_art, openrouter_familie, openrouter_standard_stimme, DienstArt,
        ELEVENLABS_STANDARD_STIMME, GEMINI_STANDARD_STIMME, OPENAI_STANDARD_STIMME,
    };
    let da = |k: &str| (!k.trim().is_empty()).then(|| k.trim().to_string());
    match dienst_art(dienst) {
        DienstArt::Azure => {
            let (region, key) = azure;
            Some(TtsZiel::Azure {
                region: da(region)?,
                key: da(key)?,
            })
        }
        DienstArt::ElevenLabs(modell) => Some(TtsZiel::ElevenLabs {
            key: da(elevenlabs.0)?,
            voice: stimme_oder(elevenlabs.1, ELEVENLABS_STANDARD_STIMME),
            modell,
        }),
        DienstArt::OpenAi(modell) => Some(TtsZiel::OpenAi {
            key: da(openai.0)?,
            voice: stimme_oder(openai.1, OPENAI_STANDARD_STIMME),
            modell,
        }),
        DienstArt::Gemini(modell) => Some(TtsZiel::Gemini {
            key: da(gemini.0)?,
            voice: stimme_oder(gemini.1, GEMINI_STANDARD_STIMME),
            modell,
        }),
        DienstArt::OpenRouter(modell) => {
            let familie = openrouter_familie(modell);
            // Eine ungültige Stimme (z. B. aus der Share eines Masters) fällt
            // auf die Voreinstellung der Familie zurück.
            let gewaehlt = openrouter
                .1
                .get(familie)
                .map(|v| v.trim())
                .filter(|v| crate::openrouter_tts::stimme_gueltig(v))
                .unwrap_or("");
            Some(TtsZiel::OpenRouter {
                key: da(openrouter.0)?,
                voice: stimme_oder(gewaehlt, openrouter_standard_stimme(familie)),
                modell,
            })
        }
    }
}

/// Ziel aus der eigenen Config — nur, wenn der GEWÄHLTE Dienst vollständig ist.
fn tts_ziel_lokal(az: &crate::config::AzureTtsConfig) -> Option<TtsZiel> {
    if !az.enabled {
        return None;
    }
    tts_ziel(
        &az.dienst,
        (&az.region, &az.key),
        (&az.elevenlabs_key, &az.elevenlabs_voice),
        (&az.openai_key, &az.openai_voice),
        (&az.gemini_key, &az.gemini_voice),
        (&az.openrouter_key, &az.openrouter_voices),
    )
}

/// Ziel aus der vom Master geerbten Config. Ein alter Master schickt kein
/// `dienst` → Azure.
fn tts_ziel_geerbt(a: &relay_proto::AzureTtsShare) -> Option<TtsZiel> {
    tts_ziel(
        &a.dienst,
        (&a.region, &a.key),
        (&a.elevenlabs_key, &a.elevenlabs_voice),
        (&a.openai_key, &a.openai_voice),
        (&a.gemini_key, &a.gemini_voice),
        (&a.openrouter_key, &a.openrouter_voices),
    )
}

/// Ergebnis von „Dienste prüfen" je Sprachdienst.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DienstPruefung {
    pub dienst: String,
    /// `true` = Probe-Ansage kam als Audio zurück.
    pub ok: bool,
    /// `false` = kein Schlüssel gespeichert, nicht geprüft.
    pub eingerichtet: bool,
    /// Klartext für die Turnierleitung (Einordnung + gekürzte Rohmeldung).
    pub meldung: String,
    pub dauer_ms: u64,
}

/// Fehlermeldung eines Dienstes → verständlicher Grund. Rein & testbar.
fn pruef_fehler_einordnen(roh: &str) -> String {
    let r = roh.to_lowercase();
    // Reihenfolge zählt: ElevenLabs meldet leeres Guthaben als 401 mit
    // `quota_exceeded`, Google einen falschen Schlüssel als 400.
    let grund = if r.contains("http 402")
        || r.contains("quota")
        || r.contains("credits")
        || r.contains("insufficient")
    {
        "Kontingent oder Guthaben aufgebraucht"
    } else if r.contains("http 401")
        || r.contains("http 403")
        || r.contains("api key not valid")
        || r.contains("api_key_invalid")
    {
        "Schlüssel ungültig, abgelaufen oder ohne Berechtigung"
    } else if r.contains("http 429") {
        "Zu viele Anfragen oder Kontingent aufgebraucht"
    } else if r.contains("http 404") || (r.contains("http 400") && r.contains("model")) {
        "Modell oder Stimme beim Dienst unbekannt"
    } else if r.contains("anfrage:") || r.contains("-request:") {
        "Keine Verbindung zum Dienst"
    } else if r.contains("http 5") {
        "Störung beim Dienst"
    } else {
        "Fehler"
    };
    let kurz: String = roh.chars().take(160).collect();
    format!("{grund} ({kurz})")
}

/// „Dienste prüfen": schickt an jeden Dienst, dessen Schlüssel gespeichert
/// ist, eine winzige Probe („Test.", ohne Cache — sonst prüfte man nur die
/// Platte) und meldet je Dienst, ob er funktioniert. Kostet wenige Zeichen je
/// Dienst. Nur die eigene Config, nie geerbte Schlüssel.
#[tauri::command]
pub async fn tts_dienste_pruefen(app: AppHandle) -> Result<Vec<DienstPruefung>, String> {
    let cfg = AppConfig::load_from(&config_path(&app)).map_err(|e| e.to_string())?;
    const PROBE: &str = r#"<speak version="1.0" xmlns="http://www.w3.org/2001/10/synthesis" xml:lang="de-DE"><voice name="VOICE">Test.</voice></speak>"#;
    let mut out = Vec::new();
    for dienst in crate::config::DIENSTE {
        let mut az = cfg.azure_tts.clone();
        az.enabled = true;
        az.dienst = (*dienst).to_string();
        let Some(ziel) = tts_ziel_lokal(&az) else {
            out.push(DienstPruefung {
                dienst: (*dienst).to_string(),
                ok: false,
                eingerichtet: false,
                meldung: "Kein Schlüssel gespeichert".to_string(),
                dauer_ms: 0,
            });
            continue;
        };
        let probe = PROBE.replace("VOICE", &xml_attr(&az.voice));
        let start = now_ms();
        let erg = ziel.vertonen(&probe, None).await;
        let dauer_ms = now_ms().saturating_sub(start);
        if erg.is_ok() {
            if let Ok(dir) = app.path().app_data_dir() {
                verbrauch_buchen(&dir, &ziel, &probe, false);
            }
        }
        out.push(match erg {
            Ok(_) => DienstPruefung {
                dienst: (*dienst).to_string(),
                ok: true,
                eingerichtet: true,
                meldung: "Funktioniert".to_string(),
                dauer_ms,
            },
            Err(e) => {
                tracing::warn!("Dienste prüfen: {dienst} gescheitert: {e}");
                DienstPruefung {
                    dienst: (*dienst).to_string(),
                    ok: false,
                    eingerichtet: true,
                    meldung: pruef_fehler_einordnen(&e.meldung),
                    dauer_ms,
                }
            }
        });
    }
    Ok(out)
}

/// Sprachmodelle, die OpenRouter gerade anbietet (Spec `ansage-openrouter`,
/// O10). `None`, wenn die Liste nicht abrufbar ist — dann graut die Auswahl
/// nichts aus, statt im Offline-Fall alles zu sperren.
#[tauri::command]
pub async fn openrouter_modelle() -> Option<Vec<String>> {
    match crate::openrouter_tts::verfuegbare_modelle().await {
        Ok(liste) => Some(liste),
        Err(e) => {
            tracing::info!("OpenRouter-Modellliste nicht abrufbar: {e}");
            None
        }
    }
}

/// Attributwert für XML escapen (Stimmenname in der Probe).
fn xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Vorrangregel (ADR 0003): vollständige lokale Config gewinnt, sonst die vom
/// Master geerbte. `None`, wenn keine von beiden nutzbar ist.
#[cfg(test)]
fn effective_tts(
    local: &crate::config::AzureTtsConfig,
    inherited: Option<&relay_proto::AzureTtsShare>,
) -> Option<TtsZiel> {
    effective_tts_mit_teilen(local, inherited).map(|(z, _)| z)
}

/// Wie [`effective_tts`], dazu der Schalter „Ansage in Teilen" aus derselben
/// Quelle wie das Ziel (lokal oder vom Master geerbt, T8).
fn effective_tts_mit_teilen(
    local: &crate::config::AzureTtsConfig,
    inherited: Option<&relay_proto::AzureTtsShare>,
) -> Option<(TtsZiel, bool)> {
    tts_ziel_lokal(local)
        .map(|z| (z, local.teile))
        .or_else(|| inherited.and_then(|a| tts_ziel_geerbt(a).map(|z| (z, a.teile))))
}

/// Was vor dem Start der Übertragung stimmen muss. Reine Funktion, damit die
/// Regeln testbar sind — `start_sync` selbst hängt an Tauri.
///
/// Ein Ansage-Slave pusht nie nach badhub und braucht nichts davon. Sonst:
/// Badhub-Passwort, im Cloud-Modus die Installations-ID, und seit ADR 0054
/// die turnier.de-GUID — ohne sie könnte badhub das Turnier nicht von einem
/// parallel laufenden desselben Verbands unterscheiden.
pub(crate) fn pruefe_startbedingungen(config: &crate::config::AppConfig) -> Result<(), String> {
    // Ein Punktspiel läuft nur am Turnier-PC: ein Ansage-Slave hätte kein
    // Token und meldete jeden Takt „kein Punktspiel geladen“.
    if config.slave_mode && config.quelle == crate::config::QuelleArt::Punktspiel {
        return Err(
            "Ein Punktspiel lässt sich nicht im Ansage-Slave-Modus zählen — im Setup den Slave-Modus ausschalten oder eine andere Turnierquelle wählen."
                .to_string(),
        );
    }
    if config.slave_mode {
        return Ok(());
    }
    if config.quelle == crate::config::QuelleArt::Badhub && !config.badhub_turnier.gekoppelt() {
        return Err(
            "Kein badhub-Turnier gekoppelt — im Setup unter „Quelle“ den Kopplungscode eingeben."
                .to_string(),
        );
    }
    if config.quelle == crate::config::QuelleArt::Punktspiel && !config.punktspiel.gekoppelt() {
        return Err(
            "Kein Punktspiel gekoppelt — im Setup unter „Quelle“ den Kopplungscode eingeben."
                .to_string(),
        );
    }
    if config.badhub.password.is_empty() && !config.liveticker_aus {
        return Err("Es ist kein Badhub-Passwort konfiguriert.".to_string());
    }
    if config.connection_mode.cloud_enabled() && config.install_id.is_empty() {
        return Err("Für den Cloud-Modus fehlt die Installations-ID.".to_string());
    }
    if config.tournament_uuid_kanonisch().is_none() {
        return Err(
            "Die Turnier-Kennung von turnier.de fehlt — im Setup unter „1 · Liveticker-Ziel“ \
             die Adresse deines Turniers einfügen."
                .to_string(),
        );
    }
    Ok(())
}

// ── TP-Datei an badhub (Spec `tp-datei-upload`, L1) ─────────────────────────

/// Stand des letzten Uploads fürs Dashboard. `laeuft` sperrt den zweiten
/// Klick; `ergebnis` ist der fertige Text (Spec-Tabelle „Antwort → Status“).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct TpUploadStatus {
    pub laeuft: bool,
    /// Unix-ms des Abschlusses (für „zuletzt hh:mm“ im Dashboard).
    pub zeitpunkt_ms: Option<u64>,
    /// Rohgröße der gesendeten Datei.
    pub groesse: Option<u64>,
    pub ergebnis: Option<String>,
    /// Wer `ergebnis` zuletzt geschrieben hat (Stufe 2: Knopf oder Takt).
    pub quelle: Option<Quelle>,
    /// Zustand des Takt-Uploads (Spec `tp-takt-upload`, ADR 0061): Termin,
    /// letzte Prüfung und Halt reisen ans Dashboard; Merker und Zähler nicht.
    #[serde(flatten)]
    pub takt: crate::badhub::tp_takt::TaktZustand,
}

/// Auslöser eines Uploads.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quelle {
    Knopf,
    Takt,
}

/// Alles, was der Upload-Task aus der Config braucht — einmal geprüft, dann
/// losgelöst von der Config, die sich währenddessen ändern darf.
pub(crate) struct UploadVorgaben {
    pub pfad: std::path::PathBuf,
    /// Kanonische GUID.
    pub guid: String,
    /// Verbandskürzel aus der Liveticker-URL.
    pub kuerzel: String,
    pub tp_upload_url: String,
    pub password: String,
}

/// Von Hand, damit das Passwort nie in einer Panic- oder Log-Ausgabe landet.
impl std::fmt::Debug for UploadVorgaben {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadVorgaben")
            .field("pfad", &self.pfad)
            .field("guid", &self.guid)
            .field("kuerzel", &self.kuerzel)
            .field("tp_upload_url", &self.tp_upload_url)
            .field("password", &"***")
            .finish()
    }
}

/// Zeitkonstanten des Upload-Tasks; Tests reichen kurze Werte herein.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UploadTakt {
    pub ruhe: Duration,
    pub max_wartezeit: Duration,
    pub leseabstand: Duration,
    pub status_abstand: Duration,
    pub status_max: Duration,
}

impl UploadTakt {
    pub(crate) const BETRIEB: UploadTakt = UploadTakt {
        ruhe: crate::btp::write_gate::RUHE,
        max_wartezeit: crate::btp::write_gate::MAX_WARTEZEIT,
        leseabstand: crate::badhub::tp_upload::LESEABSTAND,
        status_abstand: crate::badhub::tp_upload::STATUS_ABSTAND,
        status_max: crate::badhub::tp_upload::STATUS_MAX,
    };
}

pub(crate) const TEXT_BTP_BESCHAEFTIGT: &str =
    "BTP ist gerade beschäftigt, bitte gleich noch einmal";

/// Was vor einem Upload stimmen muss. Reine Funktion wie `pruefe_startbedingungen`;
/// jede Verletzung hat ihren eigenen Text mit Verweis auf den Setup-Abschnitt.
/// Reihenfolge: Slave → Passwort → GUID → Datei → Kürzel.
pub(crate) fn pruefe_upload_bedingungen(config: &AppConfig) -> Result<UploadVorgaben, String> {
    const SETUP_TP: &str = "Setup, Abschnitt „TP-Datei (Turnierdatenbank)“";
    if config.slave_mode {
        // Setup und Dashboard blenden Abschnitt und Knopf im Slave-Modus aus (AK 3);
        // der Text erreicht nur einen direkten Command-Aufruf.
        return Err(
            "Nur der Master lädt die TP-Datei hoch — diese Instanz läuft als Slave.".to_string(),
        );
    }
    if !crate::quelle::btp_dienste(config) {
        // Quelle badhub (Paket L2): Das Turnier liegt schon in badhub, eine
        // TP-Datei gibt es nicht (badhub-Spec „Turnierseite und Liveticker“).
        return Err(
            "Dieses Turnier kommt aus badhub — eine TP-Datei wird nicht hochgeladen.".to_string(),
        );
    }
    if config.badhub.password.is_empty() {
        return Err(
            "Es ist kein Badhub-Passwort konfiguriert (Setup, „3 · Badhub-Zugang“).".to_string(),
        );
    }
    let guid = config.tournament_uuid_kanonisch().ok_or_else(|| {
        "Die Turnier-Kennung von turnier.de fehlt — im Setup unter „1 · Liveticker-Ziel“ \
         die Adresse deines Turniers einfügen."
            .to_string()
    })?;
    let pfad = match config.tp_datei_fuer_turnier() {
        Some(p) => p,
        None if config.tp_upload.path.trim().is_empty() => {
            return Err(format!("Keine TP-Datei gewählt ({SETUP_TP})."));
        }
        None => {
            return Err(format!(
                "Datei neu wählen — die Turnier-GUID hat sich seit der Dateiwahl geändert ({SETUP_TP})."
            ));
        }
    };
    let kuerzel =
        crate::aushang::kuerzel_aus_live_url(&config.badhub.live_url).ok_or_else(|| {
            "Die Liveticker-Adresse enthält kein Verbandskürzel — „1 · Liveticker-Ziel“ prüfen \
         (z. B. https://badhub.de/live?t=bvbb)."
                .to_string()
        })?;
    Ok(UploadVorgaben {
        pfad,
        guid,
        kuerzel,
        tp_upload_url: crate::badhub::tp_upload::tp_upload_url(&config.badhub.url),
        password: config.badhub.password.clone(),
    })
}

/// Merker ohne Invarianten: ein vergifteter Mutex (Panic im Upload-Task) darf
/// weder den 5-s-Poll des Dashboards noch den nächsten Klick in einen
/// Command-Panic laufen lassen — der Wert ist auch dann brauchbar.
fn tp_status_lock(status: &Mutex<TpUploadStatus>) -> std::sync::MutexGuard<'_, TpUploadStatus> {
    status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Merker auf „läuft“ setzen — oder den aktuellen Stand zurückgeben, wenn
/// schon ein Upload läuft (zweiter Klick ist ein No-op).
pub(crate) fn upload_starten(
    status: &Mutex<TpUploadStatus>,
) -> Result<TpUploadStatus, Box<TpUploadStatus>> {
    let mut s = tp_status_lock(status);
    if s.laeuft {
        // Geboxt: Der Status trägt seit Stufe 2 den Takt-Zustand (Clippy result_large_err).
        return Err(Box::new(s.clone()));
    }
    s.laeuft = true;
    s.ergebnis = None;
    Ok(s.clone())
}

/// Sicherheitsnetz: Bricht der Upload-Task ab (Panic, Runtime-Ende), bevor er
/// den Merker regulär schreibt, gibt der Drop den Knopf wieder frei — sonst
/// bliebe `laeuft` bis zum App-Neustart stehen. Der reguläre Pfad schreibt
/// vorher `laeuft = false`, dann greift der Guard nicht mehr.
struct LaeuftZurueck(Arc<Mutex<TpUploadStatus>>);

impl Drop for LaeuftZurueck {
    fn drop(&mut self) {
        let mut s = tp_status_lock(&self.0);
        if s.laeuft {
            s.laeuft = false;
            s.ergebnis
                .get_or_insert_with(|| "Upload abgebrochen (interner Fehler)".to_string());
        }
    }
}

fn lese_fehler_text(e: &crate::badhub::tp_upload::LeseFehler) -> String {
    use crate::badhub::tp_upload::LeseFehler;
    match e {
        LeseFehler::Unruhig => "Datei ändert sich gerade, bitte gleich noch einmal".to_string(),
        LeseFehler::KeineTpDatei => {
            "Die gewählte Datei ist keine TP-Datei — im Setup neu wählen".to_string()
        }
        LeseFehler::ZuGross => "TP-Datei ist größer als 32 MB — Upload nicht möglich".to_string(),
        LeseFehler::NichtLesbar { basisname } => {
            format!("TP-Datei nicht gefunden: {basisname} — im Setup neu wählen")
        }
    }
}

/// Knopf-Text, wenn die Datei zu einem anderen Turnier gehört (Handbuch-Anker).
fn guid_fremd_text(name: &str, datei: &str, eingestellt: &str) -> String {
    use crate::badhub::tp_guid::kurz;
    format!(
        "„{name}“ gehört zu Turnier {}, eingestellt ist {} — Kennung unter „1 · Liveticker-Ziel“ prüfen oder andere Datei wählen",
        kurz(datei),
        kurz(eingestellt)
    )
}

/// Der eigentliche Upload, als freie Funktion ohne Tauri: Gate → stabil lesen
/// (Guard danach sofort weg, erst dann senden) → Antwort → bei 202 steht
/// „angenommen, wird verarbeitet“ im Merker (AK 4), dann wird der Status
/// gepollt → Merker schreiben → eine Log-Zeile (Name, Größen, Dauer, Code;
/// nie Inhalt, nie Header-Werte; die Server-Meldung ist bereinigt). Läuft im
/// Rust-Task von `tp_upload_now` oder des Takt-Schritts.
///
/// Liefert den strukturierten [`UploadAusgang`] (Stufe 2): der Knopf braucht
/// nur den Text im Merker, der Takt ordnet den Ausgang ein. Die Texte sind
/// gegenüber Stufe 1 unverändert (Handbuch-Anker).
pub(crate) async fn fuehre_upload_aus(
    vorgaben: UploadVorgaben,
    status: Arc<Mutex<TpUploadStatus>>,
    gate: &crate::btp::write_gate::WriteGate,
    client: &reqwest::Client,
    takt: UploadTakt,
    quelle: Quelle,
) -> (UploadAusgang, String) {
    use crate::badhub::tp_upload as tpu;
    let _sicherheitsnetz = LaeuftZurueck(status.clone());
    let start = std::time::Instant::now();
    let name = tpu::basisname(&vorgaben.pfad);
    let mut groesse: Option<u64> = None;
    let mut log_zusatz = String::new();

    let (text, ausgang) = match gate.fuer_kopie(takt.ruhe, takt.max_wartezeit).await {
        Err(crate::btp::write_gate::GateFehler::Beschaeftigt) => (
            TEXT_BTP_BESCHAEFTIGT.to_string(),
            UploadAusgang::Beschaeftigt,
        ),
        Ok(guard) => {
            let gelesen = tpu::lese_stabil(&vorgaben.pfad, takt.leseabstand).await;
            drop(guard); // Writes dürfen weiter, bevor das Netz dran ist
                         // Gehört die Datei zu einem anderen Turnier, geht nichts übers Netz.
            let fremd = gelesen
                .as_ref()
                .ok()
                .and_then(|b| crate::badhub::tp_guid::fremde_guid(b, &vorgaben.guid));
            match (gelesen, fremd) {
                (Err(e), _) => (lese_fehler_text(&e), UploadAusgang::Lesefehler(e)),
                (Ok(bytes), Some(datei)) => {
                    groesse = Some(bytes.len() as u64);
                    (
                        guid_fremd_text(&name, &datei, &vorgaben.guid),
                        UploadAusgang::GuidFremd { datei },
                    )
                }
                (Ok(bytes), None) => {
                    groesse = Some(bytes.len() as u64);
                    let sha = tpu::sha256(&bytes);
                    let file_name = tpu::x_file_name(&vorgaben.pfad);
                    let ziel = tpu::UploadZiel {
                        tp_upload_url: &vorgaben.tp_upload_url,
                        password: &vorgaben.password,
                        guid: &vorgaben.guid,
                        kuerzel: &vorgaben.kuerzel,
                        file_name: &file_name,
                    };
                    let gesendet = tpu::sende(client, &ziel, &bytes).await;
                    drop(bytes);
                    log_zusatz = format!(
                        ", gzip {} B, HTTP {}",
                        gesendet.gzip_bytes,
                        gesendet
                            .http_status
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "-".to_string())
                    );
                    match gesendet.antwort {
                        tpu::UploadAntwort::Angenommen { .. } => {
                            // Zwischenstand sichtbar machen, solange gepollt wird (AK 4).
                            tp_status_lock(&status).ergebnis =
                                Some(tpu::antwort_text(&gesendet.antwort));
                            match status_pollen(client, &vorgaben, takt).await {
                                Some(st) => (
                                    tpu::ergebnis_text(&st),
                                    UploadAusgang::Verarbeitet { status: st, sha },
                                ),
                                None => (
                                    tpu::TEXT_VERARBEITUNG_DAUERT.to_string(),
                                    UploadAusgang::DauertNoch { sha },
                                ),
                            }
                        }
                        andere => (
                            tpu::antwort_text(&andere),
                            UploadAusgang::Antwort {
                                antwort: andere,
                                sha,
                            },
                        ),
                    }
                }
            }
        }
    };

    let dauer_ms = start.elapsed().as_millis();
    let roh = groesse.map(|g| format!(", roh {g} B")).unwrap_or_default();
    let wer = match quelle {
        Quelle::Knopf => "Knopf",
        Quelle::Takt => "Takt",
    };
    tracing::info!("TP-Upload ({wer}) „{name}“{roh}{log_zusatz}, {dauer_ms} ms → {text}");
    let mut s = tp_status_lock(&status);
    s.laeuft = false;
    s.zeitpunkt_ms = Some(now_ms());
    s.groesse = groesse;
    s.ergebnis = Some(text.clone());
    s.quelle = Some(quelle);
    // Text auch zurückgeben: der Takt-Schritt braucht ihn für die Einordnung
    // und darf ihn nicht aus dem geteilten Merker lesen (ein Knopf-Klick
    // dazwischen setzt `ergebnis = None`).
    (ausgang, text)
}

/// Nach 202: alle `status_abstand` den Status holen, bis `result` da ist oder
/// die Frist `status_max` verstrichen ist — dann `None` („dauert noch“), der
/// Knopf wird wieder frei. Der erste Poll kommt erst nach einem Abstand: der
/// Worker läuft per Timer, sofort gibt es praktisch nie ein `result`.
async fn status_pollen(
    client: &reqwest::Client,
    vorgaben: &UploadVorgaben,
    takt: UploadTakt,
) -> Option<crate::badhub::tp_upload::StatusAntwort> {
    use crate::badhub::tp_upload as tpu;
    let url = tpu::status_url(&vorgaben.tp_upload_url, &vorgaben.guid);
    let frist = std::time::Instant::now() + takt.status_max;
    loop {
        let rest = frist.saturating_duration_since(std::time::Instant::now());
        if rest.is_zero() {
            return None;
        }
        tokio::time::sleep(takt.status_abstand.min(rest)).await;
        let rest = frist.saturating_duration_since(std::time::Instant::now());
        // Der Poll selbst darf die Frist nicht um den Client-Timeout überziehen.
        let antwort = tokio::time::timeout(
            rest.max(Duration::from_millis(50)),
            tpu::status_abfragen(client, &url, &vorgaben.password),
        )
        .await;
        if let Ok(Some(s)) = antwort {
            if s.result.is_some() {
                return Some(s);
            }
        }
    }
}

/// Nachlauf des Knopfs (Stufe 2): Hat der Server die Bytes gesehen, hebt das
/// einen Halt der Automatik auf und setzt den Merker — der Takt schickt
/// dieselben Bytes nicht gleich noch einmal.
pub(crate) fn knopf_nachlauf(
    ausgang: &UploadAusgang,
    status: &Mutex<TpUploadStatus>,
    pfad: &std::path::Path,
    guid: &str,
) {
    if let crate::badhub::tp_takt::Einordnung::Gesendet { sha, nachholen } =
        crate::badhub::tp_takt::einordnen(ausgang, "")
    {
        let mut s = tp_status_lock(status);
        s.takt.knopf_gesendet(pfad, guid, sha, nachholen);
        // Auch der Knopf zählt für den Mindestabstand der Ereignisse (ADR 0062).
        s.takt.letzter_upload_ms = Some(now_ms());
    }
}

/// Ein Schritt des Takt-Uploads (Spec `tp-takt-upload`, „Takt-Schritt“).
/// Frei von Tauri: Config über den geteilten Mutex, Zustand im Status-Merker,
/// Uhr als Parameter. `gate` ist `'static`, weil der Upload als eigener Task
/// läuft (ein Abbruch des Takt-Tasks beim Speichern lässt ihn zu Ende laufen).
pub(crate) async fn tp_takt_schritt(
    config: &Mutex<AppConfig>,
    status: &Arc<Mutex<TpUploadStatus>>,
    gate: &'static crate::btp::write_gate::WriteGate,
    client: &reqwest::Client,
    takt: UploadTakt,
    jetzt_ms: u64,
) {
    use crate::badhub::tp_takt as tk;
    use crate::badhub::tp_upload as tpu;

    let cfg = config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    // 1 Schalter / Slave
    let Some(dauer) = cfg.tp_upload.takt().filter(|_| !cfg.slave_mode) else {
        tp_status_lock(status).takt.ausschalten();
        return;
    };
    // 2 Halt: nichts lesen, nichts senden
    {
        let mut s = tp_status_lock(status);
        if s.takt.angehalten.is_some() {
            s.takt.naechster_ms = Some(jetzt_ms + dauer.as_millis() as u64);
            return;
        }
    }
    // 3 Vorbedingungen
    let vorgaben = match pruefe_upload_bedingungen(&cfg) {
        Ok(v) => v,
        Err(text) => {
            tracing::info!("TP-Takt angehalten: {text}");
            tp_status_lock(status).takt.halt(text, jetzt_ms, dauer);
            return;
        }
    };
    let pfad = vorgaben.pfad.clone();
    let guid = vorgaben.guid.clone();
    // 3a Status nachholen (nach „dauert noch“)
    let nachholen = {
        let mut s = tp_status_lock(status);
        std::mem::take(&mut s.takt.nachholen)
    };
    if nachholen {
        let url = tpu::status_url(&vorgaben.tp_upload_url, &vorgaben.guid);
        if let Some(st) = tpu::status_abfragen(client, &url, &vorgaben.password).await {
            if st.result.is_some() {
                let text = tpu::ergebnis_text(&st);
                let mut s = tp_status_lock(status);
                if tk::status_fatal(&st) {
                    tracing::info!("TP-Takt angehalten: {text}");
                    s.takt.halt(text, jetzt_ms, dauer);
                    return;
                }
                s.ergebnis = Some(text);
                s.quelle = Some(Quelle::Takt);
            }
        }
    }
    // 4 Schnell-Lesung ohne Gate
    let bytes = match tpu::lesen(&pfad).await {
        Ok(b) => b,
        Err(e) => {
            let text = lese_fehler_text(&e);
            let ausgang = UploadAusgang::Lesefehler(e);
            let eo = tk::einordnen(&ausgang, &text);
            let mut s = tp_status_lock(status);
            let art = s.takt.anwenden(eo, jetzt_ms, dauer, &pfad, &guid);
            takt_text_setzen(&mut s, art, &ausgang, &text);
            return;
        }
    };
    let sha = tpu::sha256(&bytes);
    drop(bytes);
    // 5 unverändert → nur Stempel
    {
        let mut s = tp_status_lock(status);
        if s.takt
            .merker
            .as_ref()
            .is_some_and(|m| m.passt(&pfad, &guid, &sha))
        {
            s.takt.unveraendert(jetzt_ms, dauer);
            return;
        }
    }
    // 6 Knopf läuft?
    if upload_starten(status).is_err() {
        tp_status_lock(status).takt.knopf_laeuft(jetzt_ms);
        return;
    }
    // 7 Upload als eigener Task. Die Termine danach rechnen ab dem **Ende**
    // des Uploads — er kann Minuten dauern, und `Retry-After` zählt ab der
    // Antwort, nicht ab Schrittbeginn (Review M2/S2).
    let start = std::time::Instant::now();
    let st = status.clone();
    let cl = client.clone();
    let handle = tokio::spawn(async move {
        fuehre_upload_aus(vorgaben, st, gate, &cl, takt, Quelle::Takt).await
    });
    let ergebnis = handle.await;
    let jetzt_ms = jetzt_ms + start.elapsed().as_millis() as u64;
    let Ok((ausgang, knopf_text)) = ergebnis else {
        // Panic im Upload-Task: `LaeuftZurueck` hat den Merker schon
        // geschrieben. Als Nachversuch werten, sonst stünde der Termin in der
        // Vergangenheit und der nächste Tick liefe sofort wieder los (M1/S3).
        tracing::warn!("TP-Takt: Upload-Task abgebrochen (Panic)");
        tp_status_lock(status).takt.anwenden(
            tk::Einordnung::Nachversuch { retry_after: None },
            jetzt_ms,
            dauer,
            &pfad,
            &guid,
        );
        return;
    };
    // 8 Einordnung
    let mut s = tp_status_lock(status);
    let eo = tk::einordnen(&ausgang, &knopf_text);
    let art = s.takt.anwenden(eo, jetzt_ms, dauer, &pfad, &guid);
    takt_text_setzen(&mut s, art, &ausgang, &knopf_text);
}

/// Text und Log-Zeile je Terminart; bei „Gesendet“ bleibt der Knopf-Text.
fn takt_text_setzen(
    s: &mut TpUploadStatus,
    art: crate::badhub::tp_takt::Terminart,
    ausgang: &UploadAusgang,
    knopf_text: &str,
) {
    use crate::badhub::tp_takt::{grund_kurz, text_termin, Terminart};
    let termin = s.takt.naechster_ms.unwrap_or(0);
    let grund = grund_kurz(ausgang);
    s.quelle = Some(Quelle::Takt);
    match art {
        Terminart::Nachversuch => s.ergebnis = Some(text_termin(&grund, termin, false)),
        Terminart::Pause => {
            tracing::info!("TP-Takt pausiert: {grund}");
            s.ergebnis = Some(text_termin(&grund, termin, false));
        }
        Terminart::Halt => {
            tracing::info!("TP-Takt angehalten: {knopf_text}");
            s.ergebnis = Some(knopf_text.to_string());
        }
        // Regulärer Termin nach ausgeschöpften Nachversuchen: Grund + „nächste Prüfung“.
        Terminart::Regulaer if !grund.is_empty() => {
            s.ergebnis = Some(text_termin(&grund, termin, true))
        }
        Terminart::Regulaer => {}
    }
}

/// Ist die Automatik laut aktueller Config aktiv (Schalter an, kein Slave)?
fn tp_takt_an(config: &Mutex<AppConfig>) -> bool {
    let c = config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    c.tp_upload.takt().is_some() && !c.slave_mode
}

/// Startregel der Schleife (Spec Lebenszyklus 2): ein bestehender Termin
/// bleibt, ein fehlender oder zu naher wird auf +60 s gehoben — `starten`
/// trägt den `max`; ohne Schalter gibt es keinen Termin. Rein, für den Test.
pub(crate) fn tp_takt_start(an: bool, status: &Mutex<TpUploadStatus>, jetzt_ms: u64) {
    let mut s = tp_status_lock(status);
    if an {
        s.takt.starten(jetzt_ms);
    } else {
        s.takt.ausschalten();
    }
}

/// Abstand des Logo-Abrufs von badhub (badhub ist Master, `badhub::logo_abruf`).
const LOGO_ABRUF_TAKT: Duration = Duration::from_secs(600);
/// Erster Abruf kurz nach dem Start der Übertragung.
const LOGO_ABRUF_START: Duration = Duration::from_secs(20);

/// Logo-Abruf (läuft im Sync-Task unter `TaktWaechter`, nur am Master): fragt
/// badhub alle zehn Minuten nach dem Turnierlogo. Fehler werden nur geloggt —
/// das Logo ist Beiwerk und darf die Übertragung nie stören.
pub(crate) async fn logo_abruf_schleife(
    config: Arc<Mutex<AppConfig>>,
    config_path: std::path::PathBuf,
) {
    tokio::time::sleep(LOGO_ABRUF_START).await;
    let client = crate::badhub::logo_abruf::build_client();
    let mut takt = tokio::time::interval(LOGO_ABRUF_TAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        takt.tick().await;
        if let Err(e) = logo_abruf_schritt(&config, &config_path, &client).await {
            tracing::info!("Turnierlogo von badhub: {e}");
        }
    }
}

/// Ein Abruf: fragen, entscheiden, ggf. laden und in die Config schreiben.
pub(crate) async fn logo_abruf_schritt(
    config: &Arc<Mutex<AppConfig>>,
    config_path: &std::path::Path,
    client: &reqwest::Client,
) -> Result<(), String> {
    use crate::badhub::logo_abruf::{self, Schritt};
    let (live_url, password, uuid, lokal) = {
        let c = config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            c.badhub.url.clone(),
            c.badhub.password.clone(),
            c.tournament_uuid_kanonisch(),
            c.tournament_logo.clone(),
        )
    };
    if password.is_empty() {
        return Ok(());
    }
    let url = logo_abruf::abruf_url(&live_url, uuid.as_deref());
    let Some(antwort) = logo_abruf::abrufen(client, &url, &password)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(()); // keine verwertbare Antwort: nichts ändern
    };
    // Gilt die Entscheidung noch? Zwischen Abruf und Schreiben kann im Setup
    // gespeichert oder das Turnier gewechselt worden sein.
    let gilt_noch =
        |c: &AppConfig| c.badhub.url == live_url && c.tournament_uuid_kanonisch() == uuid;
    match logo_abruf::entscheiden(&lokal, &antwort) {
        Schritt::Nichts => Ok(()),
        Schritt::Uebernehmen { url: bild_url, md5 } => {
            if !logo_abruf::gleicher_host(&live_url, &bild_url) {
                return Err(format!(
                    "Logo-Adresse auf fremdem Host oder Schema verworfen: {bild_url}"
                ));
            }
            let (bytes, mime) = logo_abruf::bild_laden(client, &bild_url).await?;
            use base64::Engine;
            let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
            mutate_config_at(config_path, config, |c| {
                if !gilt_noch(c) {
                    return Err("Einstellungen haben sich inzwischen geändert".to_string());
                }
                let l = &mut c.tournament_logo;
                if !l.von_badhub {
                    // Eigenes Logo aufheben, bis badhub seins wieder entfernt
                    l.eigen_data = std::mem::take(&mut l.data);
                    l.eigen_mime = std::mem::take(&mut l.mime);
                }
                l.data = data;
                l.mime = mime.to_string();
                l.von_badhub = true;
                l.badhub_md5 = md5;
                Ok(())
            })?;
            tracing::info!(
                "Turnierlogo aus badhub übernommen ({mime}, {} Bytes)",
                bytes.len()
            );
            Ok(())
        }
        Schritt::Entfernen => {
            mutate_config_at(config_path, config, |c| {
                if !gilt_noch(c) || !c.tournament_logo.von_badhub {
                    return Err("Einstellungen haben sich inzwischen geändert".to_string());
                }
                let l = &mut c.tournament_logo;
                l.data = std::mem::take(&mut l.eigen_data);
                l.mime = std::mem::take(&mut l.eigen_mime);
                l.von_badhub = false;
                l.badhub_md5.clear();
                Ok(())
            })?;
            tracing::info!("Turnierlogo in badhub entfernt — bts-light nutzt wieder das eigene (falls vorhanden)");
            Ok(())
        }
    }
}

/// Takt-Task (läuft im Sync-Task unter `TaktWaechter`): prüft alle
/// `PRUEFTAKT`, ob der Termin fällig ist. Beim Start bleibt ein Termin aus dem
/// vorigen Lauf stehen (Speichern = Stopp + Start), ein fehlender oder zu
/// naher wird auf +60 s gesetzt; ist der Schalter aus, gibt es keinen Termin.
/// Der Schritt läuft als eigener Task: Ein Panic darin beendet nicht still
/// die Automatik (Review N4), sondern wird geloggt und als Nachversuch gewertet.
pub(crate) async fn tp_takt_schleife(
    config: Arc<Mutex<AppConfig>>,
    status: Arc<Mutex<TpUploadStatus>>,
) {
    use crate::badhub::tp_takt::PRUEFTAKT;
    let client = crate::badhub::tp_upload::build_client();
    let mut takt = tokio::time::interval(PRUEFTAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tp_takt_start(tp_takt_an(&config), &status, now_ms());
    loop {
        takt.tick().await;
        let jetzt = now_ms();
        let an = tp_takt_an(&config);
        let faellig = {
            let mut s = tp_status_lock(&status);
            if an && s.takt.naechster_ms.is_none() {
                // Schalter ohne Neustart eingeschaltet (z. B. über `mutate_config`).
                s.takt.starten(jetzt);
            } else if !an {
                s.takt.ausschalten();
            }
            an && s.takt.faellig(jetzt)
        };
        if !faellig {
            continue;
        }
        let (c, st, cl) = (config.clone(), status.clone(), client.clone());
        let lauf = tokio::spawn(async move {
            tp_takt_schritt(
                &c,
                &st,
                &crate::btp::write_gate::GATE,
                &cl,
                UploadTakt::BETRIEB,
                jetzt,
            )
            .await
        });
        if lauf.await.is_err() {
            tracing::warn!("TP-Takt: Schritt abgebrochen (Panic), nächster Versuch in 90 s");
            tp_status_lock(&status).takt.knopf_laeuft(jetzt);
        }
    }
}

/// Urteil über einen im Dialog gewählten Pfad (Setup-Abschnitt „TP-Datei“).
/// Liest die Datei ganz (Turnier-GUID), deshalb abseits des UI-Threads.
#[tauri::command]
pub async fn tp_file_check(path: String) -> crate::badhub::tp_upload::TpFileInfo {
    let pfad = std::path::PathBuf::from(path.trim());
    tokio::task::spawn_blocking(move || crate::badhub::tp_upload::tp_file_check(&pfad))
        .await
        .unwrap_or(crate::badhub::tp_upload::TpFileInfo::NichtGefunden)
}

/// Meldet dem Takt-Upload einen Config-Wechsel (Wiederanlauf nach Halt,
/// Schalter, vorgezogener Termin) — aus dem Vergleich alt/neu. Gemeinsam für
/// `save_config` und die TP-Datei-Automatik, die außerhalb des Setups schreibt.
fn takt_config_gewechselt(status: &Mutex<TpUploadStatus>, alt: &AppConfig, neu: &AppConfig) {
    let wechsel = crate::badhub::tp_takt::bewerte_config(alt, neu);
    tp_status_lock(status)
        .takt
        .config_gewechselt(wechsel, now_ms());
}

/// Takt der TP-Datei-Automatik (Spec `tp-datei-finden`).
pub(crate) const TP_FINDEN_TAKT: Duration = Duration::from_secs(60);

fn tp_finden_lock(
    merker: &Mutex<crate::tp_finden::Merker>,
) -> std::sync::MutexGuard<'_, crate::tp_finden::Merker> {
    merker
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Schreibt einen still übernommenen Pfad (gleiche Kennung) in die Config —
/// der Schreibpfad der Automatik außerhalb des Setups (ADR 0098). Zählt
/// `stand` hoch, damit ein offenes Setup-Formular den Wechsel nicht mit
/// seinem alten Stand überschreibt, und meldet ihn dem Takt-Upload: Ein Halt
/// „Datei nicht gefunden" löst sich so von selbst. Kein Neustart der
/// Übertragung — der Upload liest die Config live.
///
/// Die Entscheidung fiel auf einem Schnappschuss, danach wurde gesucht und
/// gelesen (Sekunden). **In der Sperre** wird deshalb noch einmal geprüft,
/// dass sie noch gilt: Automatik an, eingetragene Kennung = `bindung`,
/// Schreibzähler unverändert (`stand_erwartet`). Sonst `Err` — wer inzwischen
/// im Setup gespeichert hat, behält seine Wahl; der nächste Takt entscheidet neu.
pub(crate) fn tp_pfad_uebernehmen(
    config_path: &std::path::Path,
    config: &Arc<Mutex<AppConfig>>,
    status: &Mutex<TpUploadStatus>,
    pfad: &str,
    bindung: &str,
    stand_erwartet: u64,
) -> Result<AppConfig, String> {
    let mut alt = None;
    let neu = mutate_config_at(config_path, config, |c| {
        let gilt = c.tp_upload.finden_automatisch
            && c.tp_upload.stand == stand_erwartet
            && c.tournament_uuid_kanonisch().as_deref() == Some(bindung);
        if !gilt {
            return Err("Einstellungen haben sich inzwischen geändert".to_string());
        }
        alt = Some(c.clone());
        c.tp_upload.path = pfad.to_string();
        c.tp_upload.tournament_uuid = bindung.to_string();
        c.tp_upload.stand = c.tp_upload.stand.wrapping_add(1);
        Ok(())
    })?;
    if let Some(alt) = alt {
        takt_config_gewechselt(status, &alt, &neu);
    }
    Ok(neu)
}

/// Ein Durchgang der TP-Datei-Automatik: suchen, entscheiden, gegebenenfalls
/// still übernehmen oder die Rückfrage stellen (Spec `tp-datei-finden`,
/// ADR 0097). Läuft im 60-s-Takt der Übertragung und einmal beim App-Start.
///
/// `host` und Slave-Modus kommen aus der **gespeicherten** Config, nie vom
/// Frontend. Die Datei wird nur ganz gelesen, wenn BTP eine andere offen hat
/// als die gebundene und dazu noch keine Frage offen ist — nicht jede Minute.
pub(crate) async fn tp_finden_lauf(
    config: &Arc<Mutex<AppConfig>>,
    config_path: &std::path::Path,
    merker: &Arc<Mutex<crate::tp_finden::Merker>>,
    status: &Arc<Mutex<TpUploadStatus>>,
) {
    use crate::tp_finden::TpSuche;
    let cfg = config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if !cfg.tp_upload.finden_automatisch || cfg.slave_mode {
        tp_finden_lock(merker).frage = None;
        return;
    }
    // Während eines Uploads setzt der Takt aus; der nächste holt es nach.
    if tp_status_lock(status).laeuft {
        return;
    }
    let (host, slave) = (cfg.btp.host.clone(), cfg.slave_mode);
    let mut suche =
        tokio::task::spawn_blocking(move || crate::tp_finden::suche_ohne_kennung(&host, slave))
            .await
            .unwrap_or(TpSuche::Haenger);
    if let TpSuche::Gefunden { pfad, name, .. } = &suche {
        let gebunden = cfg
            .tp_datei_fuer_turnier()
            .is_some_and(|p| crate::tp_finden::gleicher_pfad(&p.to_string_lossy(), pfad));
        if gebunden {
            // BTP zeigt die gebundene Datei: Eine offene Frage hat sich erledigt.
            tp_finden_lock(merker).frage = None;
            return;
        }
        let eingetragen = cfg.tournament_uuid_kanonisch().unwrap_or_default();
        if tp_finden_lock(merker).fragt_schon(pfad, &eingetragen) {
            return;
        }
        if tp_finden_lock(merker).kuerzlich_abgelehnt(pfad) {
            return;
        }
        if !eingetragen.is_empty() {
            // Andere Datei als gebunden: jetzt — und nur jetzt — die Kennung lesen.
            let (p, n) = (std::path::PathBuf::from(pfad), name.clone());
            let info =
                tokio::task::spawn_blocking(move || crate::badhub::tp_upload::tp_file_check(&p))
                    .await
                    .unwrap_or(crate::badhub::tp_upload::TpFileInfo::NichtGefunden);
            suche = if matches!(info, crate::badhub::tp_upload::TpFileInfo::Erkannt { .. }) {
                TpSuche::Gefunden {
                    pfad: pfad.clone(),
                    name: n,
                    info,
                }
            } else {
                // Gesperrt, defekt oder zu groß: merken, nicht jede Minute neu lesen.
                tp_finden_lock(merker).abgelehnt = Some((pfad.clone(), 0));
                TpSuche::Vorpruefung { name: n, info }
            };
        }
    }
    // Entschieden wird gegen die Config von JETZT, nicht gegen den
    // Schnappschuss vom Anfang: Inzwischen kann eine Rückfrage beantwortet
    // oder im Setup gespeichert worden sein — sonst käme eine gerade
    // beantwortete Frage noch einmal zurück.
    let frisch = config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let (uebernahme, frage_neu) = {
        let mut m = tp_finden_lock(merker);
        let vorher = m.frage.clone();
        let u = crate::tp_finden::schritt(&frisch, &suche, &mut m);
        (u, m.frage.is_some() && m.frage != vorher)
    };
    if frage_neu {
        tracing::info!(
            "TP-Datei-Automatik: Rückfrage gestellt ({})",
            suche.log_text()
        );
    }
    {
        // Eine Warnzeile beim ersten Hänger, nicht jede Minute.
        let mut m = tp_finden_lock(merker);
        let haengt = matches!(suche, TpSuche::Haenger);
        if haengt && !m.haenger_gemeldet {
            tracing::warn!("TP-Datei-Automatik: {}", suche.log_text());
        }
        m.haenger_gemeldet = haengt;
    }
    if let Some((pfad, bindung)) = uebernahme {
        let stand = frisch.tp_upload.stand;
        let vorher =
            crate::badhub::tp_upload::basisname(std::path::Path::new(frisch.tp_upload.path.trim()));
        match tp_pfad_uebernehmen(config_path, config, status, &pfad, &bindung, stand) {
            Ok(_) => {
                let name = match &suche {
                    TpSuche::Gefunden { name, .. } => name.clone(),
                    _ => String::new(),
                };
                // Nur Dateinamen, nie Pfade (Windows-Benutzername im Log).
                tracing::info!("TP-Datei-Automatik: übernommen, „{vorher}“ → „{name}“");
                // Sichtbar machen — aber nur einen echten Wechsel, nicht die
                // erste Bindung einer bisher leeren Auswahl.
                if !frisch.tp_upload.path.trim().is_empty() {
                    tp_finden_lock(merker).gewechselt = Some(name);
                }
            }
            // Ohne den Fehlertext: Er kann den Config-Pfad enthalten.
            Err(_) => tracing::info!(
                "TP-Datei-Automatik: nicht übernommen (Einstellungen inzwischen geändert oder Speichern gescheitert)"
            ),
        }
    }
}

/// Takt-Task der TP-Datei-Automatik (läuft im Sync-Task unter
/// `TaktWaechter`, nur am Master): erster Durchgang sofort — das ist der
/// „Start der Übertragung" —, danach alle [`TP_FINDEN_TAKT`].
pub(crate) async fn tp_finden_schleife(
    config: Arc<Mutex<AppConfig>>,
    config_path: std::path::PathBuf,
    merker: Arc<Mutex<crate::tp_finden::Merker>>,
    status: Arc<Mutex<TpUploadStatus>>,
) {
    let mut takt = tokio::time::interval(TP_FINDEN_TAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        takt.tick().await;
        tp_finden_lauf(&config, &config_path, &merker, &status).await;
    }
}

/// Die offene Rückfrage, wie das Banner sie zeigt.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TpFrageSicht {
    pub name: String,
    /// Kennung aus der Datei; `None` = die Datei nennt keine.
    pub datei_guid: Option<String>,
    pub eingetragen: String,
    /// Läuft die Übertragung? Dann startet ein Ja sie neu.
    pub laeuft: bool,
}

/// Stand der TP-Datei-Automatik fürs Frontend. `stand` ist der Schreibzähler
/// der Config: Weicht er von dem ab, den die Oberfläche kennt, lädt sie die
/// Config neu (die Automatik hat außerhalb des Setups geschrieben).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TpFindenStatus {
    pub frage: Option<TpFrageSicht>,
    /// Dateiname einer still übernommenen Datei, bis der Hinweis weggeklickt ist.
    pub gewechselt: Option<String>,
    pub stand: u64,
}

fn tp_finden_sicht(state: &AppState) -> TpFindenStatus {
    let laeuft = state
        .status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .running;
    let (frage, gewechselt) = {
        let m = tp_finden_lock(&state.tp_finden);
        let frage = m.frage.as_ref().map(|f| TpFrageSicht {
            name: f.name.clone(),
            datei_guid: f.datei_guid.clone(),
            eingetragen: f.eingetragen.clone(),
            laeuft,
        });
        (frage, m.gewechselt.clone())
    };
    let stand = state
        .config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .tp_upload
        .stand;
    TpFindenStatus {
        frage,
        gewechselt,
        stand,
    }
}

/// Der Hinweis „TP-Datei gewechselt" wurde weggeklickt.
#[tauri::command]
pub fn tp_finden_hinweis_weg(state: State<'_, AppState>) {
    tp_finden_lock(&state.tp_finden).gewechselt = None;
}

/// Banner-Poll: offene Rückfrage und Schreibzähler.
#[tauri::command]
pub fn tp_finden_status(state: State<'_, AppState>) -> TpFindenStatus {
    tp_finden_sicht(&state)
}

/// Ein Durchgang der Automatik sofort — die Oberfläche ruft das einmal beim
/// App-Start, nachdem die Config geladen ist (der Takt läuft erst mit der
/// Übertragung). So fällt ein neues Turnier schon vor „Starten" auf.
#[tauri::command]
pub async fn tp_finden_pruefen(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TpFindenStatus, String> {
    let (config, merker, status) = (
        state.config.clone(),
        state.tp_finden.clone(),
        state.tp_upload.clone(),
    );
    tp_finden_lauf(&config, &config_path(&app), &merker, &status).await;
    Ok(tp_finden_sicht(&state))
}

/// Antwort auf [`tp_finden_antwort`]: der neue Stand der Config und ob die
/// Oberfläche die Übertragung neu starten muss (Kennung gewechselt, während
/// sie lief — der Sync liest seine Config nur beim Start).
#[derive(Debug, Clone, Serialize)]
pub struct TpFindenAntwort {
    pub config: AppConfig,
    pub neustart: bool,
}

/// Wendet die Antwort auf eine Rückfrage an (reine Config-Änderung, testbar).
/// Ja: Pfad binden; nennt die Datei eine Kennung, wird sie zur Turnier-Kennung
/// — sonst bleibt die eingetragene. Nein: nur die Automatik ausschalten.
fn tp_antwort_anwenden(cfg: &mut AppConfig, frage: &crate::tp_finden::Frage, ja: bool) {
    if ja {
        cfg.tp_upload.path = frage.pfad.clone();
        match &frage.datei_guid {
            Some(guid) => {
                cfg.tournament_uuid = guid.clone();
                cfg.spiegele_turnier_guid();
                cfg.tp_upload.tournament_uuid = guid.clone();
            }
            None => {
                cfg.tp_upload.tournament_uuid = cfg.tournament_uuid_kanonisch().unwrap_or_default();
            }
        }
    } else {
        cfg.tp_upload.finden_automatisch = false;
    }
    cfg.tp_upload.stand = cfg.tp_upload.stand.wrapping_add(1);
}

/// Antwort des Turnierleiters auf die Rückfrage der Automatik (ADR 0097).
/// Vor dem Ja wird die Datei noch einmal gelesen: Nennt sie inzwischen eine
/// andere Kennung als in der Frage stand, wird nichts übernommen.
#[tauri::command]
pub async fn tp_finden_antwort(
    app: AppHandle,
    state: State<'_, AppState>,
    ja: bool,
) -> Result<TpFindenAntwort, String> {
    let frage = tp_finden_lock(&state.tp_finden).frage.take();
    let Some(frage) = frage else {
        // Schon beantwortet oder zurückgezogen: nichts zu tun.
        let config = state
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        return Ok(TpFindenAntwort {
            config,
            neustart: false,
        });
    };
    if ja {
        let pfad = std::path::PathBuf::from(&frage.pfad);
        let info =
            tokio::task::spawn_blocking(move || crate::badhub::tp_upload::tp_file_check(&pfad))
                .await
                .unwrap_or(crate::badhub::tp_upload::TpFileInfo::NichtGefunden);
        let crate::badhub::tp_upload::TpFileInfo::Erkannt { guid, .. } = info else {
            // Vielleicht nur kurz gesperrt: Die Frage bleibt, ein zweiter
            // Klick kann es noch einmal versuchen.
            let text = format!(
                "„{}“ ist gerade nicht lesbar — nichts übernommen.",
                frage.name
            );
            tp_finden_lock(&state.tp_finden).frage = Some(frage);
            return Err(text);
        };
        if guid != frage.datei_guid {
            // Die Frage stimmt nicht mehr; der nächste Durchgang stellt die richtige.
            return Err(format!(
                "„{}“ hat sich seit der Rückfrage geändert — nichts übernommen.",
                frage.name
            ));
        }
    }
    let mut alt = None;
    let config = mutate_config(&app, &state, |c| {
        // In der Sperre: Die Frage galt der Kennung, die beim Stellen
        // eingetragen war. Hat sie jemand inzwischen im Setup geändert, darf
        // ein Ja sie nicht überschreiben.
        if ja && c.tournament_uuid_kanonisch().as_deref() != Some(frage.eingetragen.as_str()) {
            return Err(
                "Die Turnier-Kennung wurde inzwischen geändert — nichts übernommen.".to_string(),
            );
        }
        alt = Some(c.clone());
        tp_antwort_anwenden(c, &frage, ja);
        Ok(())
    })?;
    let alt = alt.expect("Closure lief durch");
    takt_config_gewechselt(&state.tp_upload, &alt, &config);
    let laeuft = state
        .status
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .running;
    let neustart = laeuft && alt.tournament_uuid_kanonisch() != config.tournament_uuid_kanonisch();
    tracing::info!(
        "TP-Datei-Automatik: Rückfrage beantwortet ({}), Neustart: {neustart}",
        if ja { "Ja" } else { "Nein" }
    );
    Ok(TpFindenAntwort { config, neustart })
}

/// Sucht die in BTP geöffnete Turnierdatei über die Datei-Handles von
/// `btp.exe` (Spec `tp-datei-finden`, ADR 0096). `host` und `slave` kommen
/// aus dem Setup-Formular — dort gilt die Eingabe, nicht der gespeicherte
/// Stand. Die Suche blockiert und liest den Fund einmal ganz, deshalb abseits
/// des UI-Threads. Ins Log geht nur die Art und der Dateiname, nie der Pfad.
#[tauri::command]
pub async fn tp_datei_finden(host: String, slave: bool) -> crate::tp_finden::TpSuche {
    let suche = tokio::task::spawn_blocking(move || crate::tp_finden::suche(&host, slave))
        .await
        .unwrap_or(crate::tp_finden::TpSuche::Haenger);
    tracing::info!("TP-Datei-Suche: {}", suche.log_text());
    suche
}

/// Knopf „TP-Datei an badhub senden“: Vorbedingungen synchron (Verletzung →
/// `Err` mit Text, kein Status), sonst Upload im eigenen Rust-Task und sofort
/// „läuft“ zurück. Zweiter Klick während `laeuft` ist ein No-op (R1: alle
/// Netzzugriffe im Rust-Kern, das Dashboard pollt nur `tp_upload_status`).
#[tauri::command]
pub fn tp_upload_now(state: State<'_, AppState>) -> Result<TpUploadStatus, String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    let vorgaben = pruefe_upload_bedingungen(&config)?;
    let status = state.tp_upload.clone();
    let stand = match upload_starten(&status) {
        Ok(gestartet) => gestartet,
        Err(laeuft_schon) => return Ok(*laeuft_schon),
    };
    tauri::async_runtime::spawn(async move {
        let client = crate::badhub::tp_upload::build_client();
        let pfad = vorgaben.pfad.clone();
        let guid = vorgaben.guid.clone();
        let (ausgang, _) = fuehre_upload_aus(
            vorgaben,
            status.clone(),
            &crate::btp::write_gate::GATE,
            &client,
            UploadTakt::BETRIEB,
            Quelle::Knopf,
        )
        .await;
        knopf_nachlauf(&ausgang, &status, &pfad, &guid);
    });
    Ok(stand)
}

/// Aktueller Stand des Uploads (Dashboard pollt alle 5 s, solange `laeuft`).
#[tauri::command]
pub fn tp_upload_status(state: State<'_, AppState>) -> TpUploadStatus {
    tp_status_lock(&state.tp_upload).clone()
}

/// Startet die Hintergrund-Polling-Schleife (BTP → Badhub, alle 5 s).
/// Meldung für die Leiste, wenn der Tablet-Server nicht läuft.
fn lan_fehler_text(e: &std::io::Error) -> String {
    let grund = if e.kind() == std::io::ErrorKind::AddrInUse {
        "der Port ist belegt – läuft bts-light doppelt oder nutzt ihn ein anderes Programm?"
            .to_string()
    } else {
        e.to_string()
    };
    format!(
        "Der Tablet-Server konnte Port {} nicht öffnen ({grund})",
        crate::tablet::server::TABLET_PORT
    )
}

/// Was der Wiederanlauf nach einem Update tun soll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WiederanlaufPlan {
    /// Kein frischer Marker einer laufenden Übertragung.
    Nichts,
    /// Übertragung starten; `stop_ms` ist der Anfang der Lücke.
    Starten { stop_ms: u64 },
    /// Die Übertragung lief, kann aber nicht starten — mit dem Grund, den
    /// die Turnierleitung zu sehen bekommt.
    Abgelehnt { grund: String },
}

/// Entscheidet rein aus Marker und Konfiguration (testbar ohne App).
pub(crate) fn wiederanlauf_plan(
    marker: Option<&crate::update::ResumeMarker>,
    config: Result<&AppConfig, String>,
) -> WiederanlaufPlan {
    let Some(marker) = marker else {
        return WiederanlaufPlan::Nichts;
    };
    let config = match config {
        Ok(c) => c,
        Err(e) => {
            return WiederanlaufPlan::Abgelehnt {
                grund: format!("Die Einstellungen ließen sich nicht lesen ({e})."),
            }
        }
    };
    match pruefe_startbedingungen(config) {
        Ok(()) => WiederanlaufPlan::Starten {
            stop_ms: marker.written_ms,
        },
        Err(grund) => WiederanlaufPlan::Abgelehnt { grund },
    }
}

/// Was das Fenster nach dem Start über den Wiederanlauf erfährt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WiederanlaufMeldung {
    /// Die Übertragung wurde vom Kern gestartet.
    pub gestartet: bool,
    /// Sie lief vor dem Update, konnte aber nicht starten — warum.
    pub fehler: Option<String>,
}

/// Wiederanlauf nach einem Update, **im Kern**: Lief die Übertragung, als
/// die Vorversion anhielt, startet sie hier von selbst — in `.setup()`, ohne
/// auf das Fenster zu warten. Das verkürzt die Unterbrechung und ist die
/// Voraussetzung dafür, sie zu messen (Spec hotfix-ohne-neustart, E7).
///
/// Der Marker wird in jedem Fall verbraucht. Das Ergebnis holt das Fenster
/// über [`take_wiederanlauf`] ab.
pub fn wiederanlauf_im_kern(app: &AppHandle) {
    let marker = crate::update::take_resume_marker(&update_resume_pfad(app), now_ms());
    if marker.is_none() {
        return;
    }
    let state = app.state::<AppState>();
    let geladen = AppConfig::load_from(&config_path(app)).map_err(|e| e.to_string());
    let meldung = match wiederanlauf_plan(marker.as_ref(), geladen.as_ref().map_err(Clone::clone)) {
        WiederanlaufPlan::Nichts => return,
        WiederanlaufPlan::Abgelehnt { grund } => {
            tracing::warn!("Wiederanlauf nach Update nicht möglich: {grund}");
            WiederanlaufMeldung {
                gestartet: false,
                fehler: Some(grund),
            }
        }
        WiederanlaufPlan::Starten { stop_ms } => {
            let config = geladen.expect("Plan Starten setzt eine lesbare Konfiguration voraus");
            *state.config.lock().expect("Config-Mutex nicht vergiftet") = config;
            *state
                .wiederanlauf_stop_ms
                .lock()
                .expect("Wiederanlauf-Mutex nicht vergiftet") = Some(stop_ms);
            let ergebnis = start_sync_kern(app, &state);
            // Die Anhaltezeit gehört nur zu DIESEM Start. Hat der LAN-Server
            // sie nicht abgeholt (kein LAN, Start gescheitert), muss sie weg
            // — sonst mäße ein späterer Start von Hand eine „Lücke" von
            // Minuten oder Stunden.
            state
                .wiederanlauf_stop_ms
                .lock()
                .expect("Wiederanlauf-Mutex nicht vergiftet")
                .take();
            match ergebnis {
                Ok(()) => {
                    tracing::info!(
                        "Wiederanlauf nach Update: Übertragung vom Kern gestartet, {} ms nach dem Anhalten der Vorversion",
                        crate::update::luecke_ms(stop_ms, now_ms())
                    );
                    WiederanlaufMeldung {
                        gestartet: true,
                        fehler: None,
                    }
                }
                Err(grund) => {
                    tracing::warn!("Wiederanlauf nach Update gescheitert: {grund}");
                    WiederanlaufMeldung {
                        gestartet: false,
                        fehler: Some(grund),
                    }
                }
            }
        }
    };
    *state
        .wiederanlauf
        .lock()
        .expect("Wiederanlauf-Mutex nicht vergiftet") = Some(meldung);
}

/// Holt das Ergebnis des Wiederanlaufs ab — einmal; danach ist es leer.
#[tauri::command]
pub fn take_wiederanlauf(state: State<'_, AppState>) -> WiederanlaufMeldung {
    state
        .wiederanlauf
        .lock()
        .expect("Wiederanlauf-Mutex nicht vergiftet")
        .take()
        .unwrap_or_default()
}

#[tauri::command]
pub fn start_sync(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    start_sync_kern(&app, &state)
}

/// Der Start der Übertragung ohne Tauri-`State` — derselbe Weg für den Knopf
/// im Fenster und für den Wiederanlauf nach einem Update, der schon in
/// `.setup()` läuft, bevor das Fenster etwas geladen hat (Spec
/// hotfix-ohne-neustart, E7).
pub(crate) fn start_sync_kern<O: Ort>(app: &O, state: &AppState) -> Result<(), String> {
    let mut slot = state.sync_task.lock().expect("Task-Mutex nicht vergiftet");
    if slot.is_some() {
        return Ok(()); // läuft bereits
    }

    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    pruefe_startbedingungen(&config)?;

    // Die von Hand gesetzten Spielorte liegen neben der Konfiguration und
    // überleben so einen Neustart des Turnier-PCs. Ohne das wäre die Arbeit
    // eines ganzen Vormittags nach einem Absturz verloren — für
    // Vorbereitungs-Aufrufe wäre das verschmerzbar, für den Spielort nicht.
    if let Ok(dir) = app.config_dir() {
        state
            .tablet
            .use_manual_hall_file(&dir.join("spielorte.json"));
    }

    // Vor dem Move von `config` in den Tablet-Kontext merken.
    let upload_logs = config.upload_logs;
    let install_id = config.install_id.clone();
    let master_namespace = config.master_namespace.trim().to_string();
    // Halle des Slaves — filtert die Feld-Auswahlseite der Brücke.
    let announce_hall = config.announce.announce_hall.clone();
    let mode = config.connection_mode;
    // Zusätzlicher HTTPS-Port (ADR 0047) — vor dem Verschieben der Config
    // festhalten, wie `mode` und `slave_mode` auch.
    let tls_enabled = config.tls.enabled;
    let tls_port = config.tls.port;
    // Ansage-Slave: kein Tablet-Server/mDNS/Relay (nur BTP lesen + ansagen) –
    // sonst Kollision mit dem Master (doppeltes bts-light.local, Liveticker).
    // Transport-Buendelung der fernen Halle (ADR 0048) — Opt-in.
    let slave_mux_enabled = config.slave_mux.enabled;
    let slave_mode = config.slave_mode;

    let tablet = state.tablet.clone();

    // Live-Stände vom letzten Lauf wiederherstellen, BEVOR der erste Sync
    // läuft – sonst pusht run_once kurzzeitig BTPs 0:0. Danach jede
    // Score-Änderung dauerhaft sichern.
    let scores_path = tablet_scores_path(app);
    if let Some(parent) = scores_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    tablet.load_scores(&scores_path);
    tablet.set_scores_path(scores_path);
    // Persistente BTP-Nachschub-Queue (ADR 0018): Pfad VOR dem ersten Sync
    // setzen (gleiches Verzeichnis wie die Live-Stände, oben schon angelegt).
    // Geladen wird die Queue erst beim ersten Snapshot — dann liegt der
    // Turnier-Guard (`tournament_name`) vor.
    tablet.set_btp_retry_path(tablet_btp_retry_path(app));
    // Schiedsrichter-Roster (ADR 0022): Pfad jetzt, das Turnier kommt mit dem
    // ersten Snapshot — passt der Datei-Kopf nicht, wird der Stand verworfen.
    tablet
        .officials_store()
        .set_path(tablet_officials_path(app));
    tablet
        .officials_store()
        .set_enabled(config.officials.enabled);
    tablet
        .officials_store()
        .set_rotation(config.officials.rotation_sr, config.officials.rotation_ar);
    tablet
        .officials_store()
        .set_rotation_mode(config.officials.rotation_mode);
    // Ausnahmeliste der automatischen Feldvergabe (Spec
    // `feldvergabe-ausnahme`, Muster ADR 0022): Pfad jetzt, das Turnier
    // kommt mit dem ersten Snapshot.
    tablet.set_auto_assign_exclusions_path(tablet_exclusions_path(app));
    tablet.set_wish_courts_path(tablet_wish_courts_path(app));
    // Vorbereitungs-Aufrufe überleben Neustart und Update (ADR 0071).
    tablet.set_meetingpoint_path(tablet_meetingpoint_path(app));
    tablet.set_queue_order_path(tablet_queue_order_path(app));
    // Druck-Gedächtnis des Autodrucks (Spec
    // `schiedsrichterzettel-autodruck`): ebenso Pfad jetzt, Turnier
    // später. Ohne ihn druckte ein App-Neustart alle laufenden Spiele nach.
    tablet.set_print_log_path(tablet_print_log_path(app));
    // Spielzeiten-Messung (Spec `spielzeiten-prognose`, Muster ADR 0022):
    // Pfad jetzt, das Turnier kommt mit dem ersten Snapshot.
    tablet.set_match_times_path(tablet_match_times_path(app));
    // Auto-Hallen (Spec `hallen-vorverteilung`, ADR 0029): ebenso.
    tablet.set_auto_halls_path(tablet_auto_halls_path(app));
    // Punktverlauf: dauerhafte Ablage je Turnier (ADR 0015). Verzeichnis
    // jetzt, das Turnier kommt mit dem ersten Snapshot; die GUID aus der
    // Check-In-Config wandert als badhub-Brücke in den Datei-Kopf.
    // Nur am MASTER (Spec, E8). Der Slave bekommt gar keine Aufzeichnung:
    // In der fernen Halle läuft kein LAN-Tablet-Server, und die Geräte
    // hängen direkt am Master-Relay (`slave_bridge.rs`) — beide
    // Schreibpfade (`tablet::server`, `relay_client`) werden dort schon
    // gar nicht erst gestartet. Ein Verzeichnis erzeugte deshalb nur
    // leere Dateien und den falschen Eindruck, es gäbe dort einen
    // Bestand. Der Punktverlauf setzte seines bisher unbedingt; das war
    // im Slave-Betrieb totes Gepäck, kein Unterschied im Verhalten —
    // beide sind jetzt gleich behandelt (verifiziert im Review zu E8).
    if !config.slave_mode {
        if let Ok(dir) = app.data_dir() {
            tablet.timeline_store().set_dir(dir.join("punktverlauf"));
            // Zettel-Ereignisse: eigenes Verzeichnis neben dem Punktverlauf
            // (ADR 0037) — getrennte Datei, getrennte Deckel, getrennte Route.
            tablet.sheet_store().set_dir(dir.join("zettel"));
        }
    }
    // Wirksame GUID (bei Quelle badhub die aus der Kopplung).
    let guid = config.checkin_guid();
    tablet.timeline_store().set_guid(&guid);
    tablet.sheet_store().set_guid(&guid);
    // Gesperrte Felder aus der Config in den Laufzeit-State übernehmen.
    tablet.set_locked_courts(config.locked_courts.iter().copied());
    // Pause der automatischen Vergabe samt Turnierbezug aus der Config
    // übernehmen (Roadmap 06.09.2026). Bis v0.9.322 wurde sie hier gelöst —
    // damit lief die Automatik nach Neustart, Update UND jedem Speichern der
    // Einstellungen (Sync-Neustart) wieder. Der Griff ohne TL-Gerät ist jetzt
    // das Ausschalten der Automatik in den Einstellungen
    // (`keep_host_managed_fields`); ein anderes Turnier lässt die Pause beim
    // ersten Snapshot verfallen (`bind_auto_assign_pause`).
    tablet.load_auto_assign_pause(
        config.auto_assign_paused,
        &config.auto_assign_paused_tournament,
    );

    // Turnierquelle (Paket L2): die eine Stelle, an der sich BTP- und
    // badhub-Turniere trennen. Bei BTP startet hier nichts Neues.
    let quellen_start = crate::quelle::starten(&config, app.data_dir().ok().as_deref());
    // Relay-Namespace für die Lease eines badhub-Turniers: Über ihn leitet
    // badhub seine Eingaben an diesen PC — nur mit Cloud-Weg.
    let notfall_ordner = config.badhub_notfall_ordner.trim().to_string();
    let kern_relay_ns = (!config.slave_mode && config.connection_mode.cloud_enabled())
        .then(|| config.install_id.trim().to_string())
        .filter(|ns| !ns.is_empty());

    // Poll-Push-Schleife BTP → Badhub.
    let app_handle = app.clone();
    let mut sync_config = config.clone();
    let sync_tablet = tablet.clone();
    // Die Strecke zu badhub entsteht je Start neu — ein Halt (abgelehntes
    // Passwort) endet damit beim Speichern der Einstellungen. Geteilt
    // zwischen Sync-Zyklus und den Punkt-Arbeitern der Tablets.
    // Ohne Liveticker (`liveticker_aus`, Punktspiel ohne Oberfläche): ein
    // geschlossenes Tor — kein Kanal sendet, niemand probiert ein Passwort.
    let liveticker_aus = config.liveticker_aus;
    let push_tor = if liveticker_aus {
        crate::badhub::strecke::Strecke::geschlossen().als_tor()
    } else {
        crate::badhub::strecke::Strecke::neu(
            state.push_merker.clone(),
            &config.badhub.url,
            &push_ziel(&config),
            std::time::Instant::now(),
        )
        .als_tor()
    };
    let sync_tor = push_tor.clone();
    // Postfach des badhub-Senders: Der Zyklus legt seinen Stand ab und läuft
    // weiter; der Sender (unten, unter einem Wächter) holt ihn. Am Slave
    // gibt es beides nicht — dort pusht niemand.
    let postfach = (!slave_mode && !liveticker_aus).then(crate::badhub::sender::Griff::neu);
    let push_lage = crate::badhub::sender::LageSchlitz::default();
    *state
        .push_lage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = push_lage.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let mut engine = match &postfach {
            Some(p) => SyncEngine::mit_postfach(p.clone()),
            None => SyncEngine::new(),
        };
        // Der Sender endet mit dieser Schleife (Stoppen, Speichern) — eine
        // laufende Anfrage wird dabei verworfen. Sonst sendete nach dem
        // Speichern ein alter Sender mit dem alten Passwort weiter.
        let _sender = postfach.map(|postfach| {
            TaktWaechter(tauri::async_runtime::spawn(crate::badhub::sender::lauf(
                crate::badhub::sender::SenderTeile {
                    postfach,
                    teil: crate::sync::PushTeil::mit_tor(sync_tor),
                    config: sync_config.clone(),
                    geteilt: Some(app_handle.zustand().config.clone()),
                    transport: Arc::new(push::build_client()),
                    tablet: sync_tablet.clone(),
                    lage: push_lage,
                },
            )))
        });
        // BTP-Fehler flankengesteuert ins Diagnose-Log: bisher standen sie
        // nur in der Statuszeile und waren nach dem Turnier nicht mehr
        // nachzuvollziehen.
        let mut btp_flanke = crate::badhub::strecke::Flanke::default();
        // Check-In-Lese-Weg fürs TL-Panel „Anfangszeiten": als eigener,
        // je Zyklus gespawnter Tick statt Teil von `run_once` — er drosselt
        // sich selbst auf höchstens minütlich, hängt nicht hinter den
        // BTP-Frühausstiegen und kann den Liveticker-Takt nicht strecken
        // (Review 17.08.2026; Details an `sync::CheckinLese`).
        let checkin_lese =
            std::sync::Arc::new(std::sync::Mutex::new(crate::sync::CheckinLese::neu()));
        // Sekundentakt für den Live-Stand (Spec monitor-livestand-push, S2)
        // als **eigener** Task, nicht als Teil dieser Schleife: Hängt BTP
        // oder badhub in seinen Zeitüberschreitungen, steht `run_once`
        // zwanzig Sekunden und länger — die Tablets zählen derweil weiter,
        // und der Verlust bei einem Absturz wäre um ein Vielfaches größer
        // als die zugesagte eine Sekunde (Review-Fund 19.08.2026).
        //
        // `spawn_blocking` für den Schreibvorgang selbst (gemessene 20 ms),
        // damit er keinen Async-Worker belegt. Der Wächter beendet den Takt
        // zusammen mit dieser Schleife — auch beim Abbruch (Muster
        // `TaktWaechter` in `tablet/server.rs`).
        let flush_tablet = sync_tablet.clone();
        let _flush_takt = TaktWaechter(tauri::async_runtime::spawn(async move {
            let mut takt = tokio::time::interval(Duration::from_secs(1));
            takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                takt.tick().await;
                let tab = flush_tablet.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || tab.flush_scores()).await;
            }
        }));
        // Takt-Upload der TP-Datei (Spec `tp-takt-upload`, ADR 0061): nur
        // solange der Liveticker läuft, deshalb hier und unter demselben
        // Wächter. Liest die Config über das geteilte `Arc` (Schalter wirkt
        // sofort), der Zustand lebt im Status-Merker von `AppState`. Nur am
        // Master — der Slave hat weder Datei noch Upload.
        // Abgleich mit badhub (nur Quelle badhub, Paket L2): Ereignisse alle
        // 5 s, Paket alle 60 s; endet mit dieser Schleife.
        let _kern_abgleich = quellen_start.kern_abgleich.then(|| {
            TaktWaechter(tauri::async_runtime::spawn(
                crate::quelle::badhub::abgleich_schleife(kern_relay_ns.clone()),
            ))
        });
        // Outbox (Paket L3): lädt die eigenen Ereignisse zu badhub hoch —
        // eigener Task, nur bei Quelle badhub am Master.
        let _kern_outbox = quellen_start.kern_abgleich.then(|| {
            TaktWaechter(tauri::async_runtime::spawn(
                crate::quelle::badhub::outbox_schleife(),
            ))
        });
        // Notfall-Sicherung (Paket S2): nur am Hauptrechner eines
        // badhub-Turniers und nur mit eingestelltem Ordner.
        let _kern_notfall =
            (quellen_start.kern_abgleich && !notfall_ordner.is_empty()).then(|| {
                TaktWaechter(tauri::async_runtime::spawn(
                    crate::quelle::badhub::notfall_schleife(std::path::PathBuf::from(
                        notfall_ordner.clone(),
                    )),
                ))
            });
        let _tp_takt = (!slave_mode && quellen_start.btp_dienste).then(|| {
            let st = app_handle.zustand();
            let cfg = st.config.clone();
            let status = st.tp_upload.clone();
            TaktWaechter(tauri::async_runtime::spawn(tp_takt_schleife(cfg, status)))
        });
        // Turnierlogo von badhub (badhub ist Master): nur am Master, solange die
        // Übertragung läuft — das Passwort ist die Anmeldung.
        let _logo_abruf = (!slave_mode && !liveticker_aus).then(|| {
            let st = app_handle.zustand();
            TaktWaechter(tauri::async_runtime::spawn(logo_abruf_schleife(
                st.config.clone(),
                config_path(&app_handle),
            )))
        });
        // TP-Datei-Automatik (Spec `tp-datei-finden`): sucht beim Start der
        // Übertragung und danach im 60-s-Takt die in BTP geöffnete Datei.
        // Nur am Master; ob sie arbeitet, liest sie je Takt aus der Config.
        let _tp_finden = (!slave_mode && quellen_start.btp_dienste).then(|| {
            let st = app_handle.zustand();
            TaktWaechter(tauri::async_runtime::spawn(tp_finden_schleife(
                st.config.clone(),
                config_path(&app_handle),
                st.tp_finden.clone(),
                st.tp_upload.clone(),
            )))
        });
        loop {
            // Betriebsteil aus der GETEILTEN Config (ADR 0111): Die Reiter
            // speichern ohne Neustart — „Feldvergabe aus“ soll ab diesem
            // Durchlauf wirken, nicht erst nach Stoppen/Starten.
            {
                let st = app_handle.zustand();
                let geteilt = st
                    .config
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                sync_config.betrieb_uebernehmen(&geteilt);
            }
            {
                let lese = checkin_lese.clone();
                let cfg = sync_config.clone();
                let tab = sync_tablet.clone();
                tauri::async_runtime::spawn(async move {
                    crate::sync::checkin_lese_tick(&lese, &cfg, &tab).await;
                });
            }
            // Turnierlogo aus der GETEILTEN Config: der Logo-Abruf von badhub schreibt
            // dort hinein, der nächste tset soll es tragen (Review 19.11.2026).
            {
                let st = app_handle.zustand();
                let neu = st
                    .config
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .tournament_logo
                    .clone();
                if neu != sync_config.tournament_logo {
                    sync_config.tournament_logo = neu;
                }
            }
            let outcome = engine.run_once(&sync_config, &sync_tablet).await;
            // Ereignis-Auslöser des TP-Uploads (ADR 0062): Auslosung oder
            // Paarung erkannt → Takt-Termin vorziehen. Schalter und Drossel
            // aus der GETEILTEN Config (nicht der Wertkopie `sync_config`):
            // Abschalten im Setup wirkt so ab dem nächsten Abruf.
            let app_state = app_handle.zustand();
            // Vergifteter Mutex: weiterlesen statt den ganzen Sync-Loop
            // (Liveticker-Push) für einen optionalen Auslöser abzureißen.
            let abstand = app_state
                .config
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .tp_upload
                .ereignis_abstand();
            let ereignis = engine.tp_ereignis_nehmen();
            if let (Some(grund), Some(abstand)) = (ereignis, abstand) {
                let jetzt = now_ms();
                let mut tp = tp_status_lock(&app_state.tp_upload);
                if tp.takt.ereignis(jetzt, grund, abstand) {
                    tracing::info!(
                        "TP-Takt: {grund} erkannt — Prüfung vorgezogen auf {}",
                        crate::badhub::tp_takt::uhrzeit_aus_ms(
                            tp.takt.naechster_ms.unwrap_or(jetzt)
                        )
                    );
                }
            }
            btp_fehler_loggen(&mut btp_flanke, &outcome);
            let mut status = status_from(&outcome);
            status.running = true;
            *app_handle
                .zustand()
                .status
                .lock()
                .expect("Status-Mutex nicht vergiftet") = status;
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    });
    *slot = Some(handle);
    drop(slot); // sync_task-Lock freigeben, bevor tablet_server gelockt wird

    // Geteilter Tablet-Kontext – je nach Modus betreibt ihn der
    // eingebettete Server (LAN) oder der Relay-Client (Cloud).
    let monitor_dir = monitor_ad_dir(app);
    let _ = std::fs::create_dir_all(&monitor_dir);
    let cfg_path = config_path(app);
    let assignments_path = monitor_assignments_path(app);
    let log_dir = app
        .log_dir()
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let ctx = Arc::new(
        crate::tablet::server::ServerCtx::new(
            tablet,
            config,
            push::build_client(),
            monitor_dir,
            cfg_path,
            assignments_path,
            log_dir,
            // Dasselbe Arc wie `AppState.config` — siehe Feld-Kommentar dort:
            // `ServerCtx::mutate_app_config` (Panel-Profile) und `mutate_config`
            // (Tauri-Commands) mutieren so einen einzigen In-Memory-Stand statt
            // zweier gegeneinander driftender Kopien.
            state.config.clone(),
        )
        .mit_push_tor(push_tor),
    );
    // LAN und Cloud sind unabhängig voneinander schaltbar – im
    // Doppelmodus (`LanAndCloud`) laufen beide Wege für dieselbe
    // Turnierinstanz parallel. `lan_enabled()`/`cloud_enabled()` liefern
    // für die reinen Modi exakt dieselbe Wahl wie zuvor das `match`.
    if !slave_mode && mode.lan_enabled() {
        let mut server_slot = state
            .tablet_server
            .lock()
            .expect("Tablet-Server-Mutex nicht vergiftet");
        if server_slot.is_none() {
            let ctx = ctx.clone();
            let tablet_fuer_lage = state.tablet.clone();
            // Nach einem Update misst das Binden die Lücke seit dem
            // Anhalten der Vorversion.
            let stop_ms = state
                .wiederanlauf_stop_ms
                .lock()
                .expect("Wiederanlauf-Mutex nicht vergiftet")
                .take();
            let lauf = tablet_fuer_lage.lan_start(stop_ms);
            *server_slot = Some(tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::tablet::server::run(ctx).await {
                    tracing::error!("Tablet-Server beendet: {e}");
                    // Nicht nur ins Log: Ohne diesen Server erreichen die
                    // Geräte im Hallennetz den PC nicht, und die
                    // Turnierleitung sähe davon sonst nichts.
                    tablet_fuer_lage.lan_fehler(lauf, &lan_fehler_text(&e));
                }
            }));
        }
        drop(server_slot);
        // Zusätzlicher HTTPS-Port (ADR 0047). Bewusst ein eigener Task:
        // Der Klartext-Port 8088 bleibt offen, und ein Scheitern hier —
        // Port belegt, Zertifikat unlesbar — darf den Turnierbetrieb nicht
        // anrühren. Deshalb nur protokollieren, nicht hochreichen.
        // Gleicher Port wie der Klartext-Server? Dann NICHT starten. Sonst
        // gewönne das Rennen ums Binden zufällig einer der beiden — und
        // gewönne der TLS-Server, wäre der Port weg, auf dem die
        // Court-Monitor-Pis ihren Subnetz-Scan fahren (`:8088/health`). Im
        // Log stünde nur „Tablet-Server beendet".
        if tls_enabled && tls_port == crate::tablet::server::TABLET_PORT {
            tracing::warn!(
                "HTTPS-Port {tls_port} ist zugleich der Klartext-Port – \
                 verschlüsselter Zugang bleibt aus. Bitte `tls.port` ändern."
            );
        } else if tls_enabled {
            let mut tls_slot = state
                .tablet_server_tls
                .lock()
                .expect("TLS-Server-Mutex nicht vergiftet");
            if tls_slot.is_none() {
                let ctx = ctx.clone();
                let port = tls_port;
                let cert_dir = config_path(app)
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_default();
                *tls_slot = Some(tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::tablet::server::run_tls(ctx, port, cert_dir).await {
                        tracing::error!("HTTPS-Server nicht gestartet ({e}) – HTTP läuft weiter");
                    }
                }));
            }
        }
        // mDNS-Bekanntgabe (`bts-light.local`) – damit Tablets und
        // Monitore den PC ohne feste IP finden. Fehler ist unkritisch.
        let mut mdns_slot = state.mdns.lock().expect("mDNS-Mutex nicht vergiftet");
        if mdns_slot.is_none() {
            match crate::tablet::mdns::advertise() {
                Ok(daemon) => *mdns_slot = Some(daemon),
                Err(e) => tracing::warn!("mDNS-Bekanntgabe fehlgeschlagen: {e}"),
            }
        }
    }
    if !slave_mode && mode.cloud_enabled() {
        let mut relay_slot = state
            .relay_task
            .lock()
            .expect("Relay-Task-Mutex nicht vergiftet");
        if relay_slot.is_none() {
            let ctx = ctx.clone();
            *relay_slot = Some(tauri::async_runtime::spawn(
                crate::tablet::relay_client::run(ctx, install_id.clone()),
            ));
        }
    }
    // Cloud-Ansage-Slave: zusätzlich die Monitor-Brücke auf `:8088` starten,
    // damit Tilos Court-Monitor-Pis der fernen Halle den Slave per
    // Subnetz-Scan finden und auf den Cloud-Monitor des Masters umgeleitet
    // werden (kein Extra-Rechner nötig). Nur bei gültigem Master-Namespace.
    // mDNS (`bts-light.local`) für neue-Image-Pis kommt oben drauf. Setzt
    // getrennte Broadcast-Domains von Slave und Master voraus (Zwei-Hallen-
    // Standard: eigene Netze) — sonst konkurrierten zwei `bts-light.local`.
    if slave_mode && crate::tablet::relay_client::valid_relay_namespace(&master_namespace) {
        let mut bridge_slot = state
            .slave_bridge
            .lock()
            .expect("Slave-Brücke-Mutex nicht vergiftet");
        if bridge_slot.is_none() {
            let ns = master_namespace.clone();
            let hall = announce_hall.clone();
            // Träger nur bei ausdrücklichem Opt-in (ADR 0048). Ohne ihn
            // bleibt die Brücke der reine Weiterleiter wie bisher — und
            // selbst mit ihm weicht jede Route auf die Weiterleitung aus,
            // solange er nicht bereit ist.
            let traeger = if slave_mux_enabled {
                let (griff, schleife) = crate::tablet::carrier::starten(ns.clone());
                *state
                    .slave_carrier
                    .lock()
                    .expect("Träger-Mutex nicht vergiftet") =
                    Some(tauri::async_runtime::spawn(schleife));
                Some(griff)
            } else {
                None
            };
            *bridge_slot = Some(tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::tablet::slave_bridge::run(ns, hall, traeger).await {
                    tracing::error!("Slave-Brücke beendet: {e}");
                }
            }));
        }
        drop(bridge_slot);
        let mut mdns_slot = state.mdns.lock().expect("mDNS-Mutex nicht vergiftet");
        if mdns_slot.is_none() {
            match crate::tablet::mdns::advertise() {
                Ok(daemon) => *mdns_slot = Some(daemon),
                Err(e) => tracing::warn!("mDNS (Slave-Brücke) fehlgeschlagen: {e}"),
            }
        }
    }

    // Optionaler Diagnose-Log-Upload (nur wenn vom Nutzer aktiviert).
    if upload_logs {
        let mut log_slot = state
            .log_task
            .lock()
            .expect("Log-Task-Mutex nicht vergiftet");
        if log_slot.is_none() {
            if let Ok(log_dir) = app.log_dir() {
                *log_slot = Some(tauri::async_runtime::spawn(crate::log_upload::upload_loop(
                    push::build_client(),
                    log_dir,
                    install_id,
                )));
            }
        }
    }

    *state.status.lock().expect("Status-Mutex nicht vergiftet") = SyncStatus {
        running: true,
        kind: "idle".to_string(),
        message: "Verbindung wird aufgebaut …".to_string(),
        updated_at_ms: now_ms(),
        abgeliefert: false,
    };
    Ok(())
}

/// Sichert den aufgelaufenen Live-Stand sofort (Spec
/// monitor-livestand-push, S2).
///
/// Für die Oberfläche gedacht, wenn sie den Prozess auf einem Weg beendet,
/// der nicht durch `stop_sync` oder das Fenster-Ereignis läuft — heute der
/// Neustart nach einem Auto-Update. Ohne diesen Aufruf gingen dort bis zu
/// eine Sekunde Spielstand verloren, die vorher schon sicher gewesen wäre.
#[tauri::command]
pub fn flush_live_scores(state: State<'_, AppState>) {
    state.tablet.flush_scores();
}

// ─────────────────────── Update im Turnierbetrieb ───────────────────────
//
// Spec `docs/features/update-im-turnierbetrieb.md`, ADR 0057. Der Ablauf
// lebt im Rust-Kern statt im WebView (R1): Prüfen, Laden, Einbauen und der
// Wiederanlauf-Marker greifen auf denselben Zustand zu wie der Schließpfad
// in `lib.rs`. Die Tauri-freie Logik steht in `update.rs`.

/// Pfad des Wiederanlauf-Markers im App-Datenverzeichnis.
fn update_resume_pfad(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_data_dir()
        .expect("App-Datenverzeichnis ist verfügbar")
        .join(crate::update::RESUME_FILE)
}

/// Felder, auf denen gerade ein Spiel steht — die Entscheidungsgrundlage im
/// Update-Banner („jetzt" oder „beim Beenden").
fn belegte_felder(state: &AppState) -> usize {
    state
        .tablet
        .overview()
        .iter()
        .filter(|c| c.match_id != 0)
        .count()
}

/// Prüft auf ein Update und lädt es sofort im Hintergrund. Kehrt sofort
/// zurück; das Frontend liest den Fortschritt über [`update_info`]. Ein
/// zweiter Aufruf während Prüfen/Laden/Einbauen ist ein No-op; liegt
/// dieselbe Version schon bereit, wird sie nicht erneut geladen.
#[tauri::command]
pub fn update_check(app: AppHandle, state: State<'_, AppState>) {
    use crate::update::Phase;
    // Prüfen + Umschalten atomar (Review 06.09.2026): Auto-Check beim Start
    // und Klick auf der Wartungsseite laufen sonst beide los und laden zweimal.
    // Unabhängig vom Kern-Update: ein Seiten-Paket für genau diese Version.
    // Eigener Lauf, damit ein hängender Updater es nicht aufhält.
    seiten_pruefen(&app, &state);
    let Some(bereit) = state.update.begin_check() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        use tauri_plugin_updater::UpdaterExt;
        let st = app.state::<AppState>();
        let geprueft = match app.updater() {
            Ok(u) => u.check().await.map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        let update = match geprueft {
            Ok(Some(u)) => u,
            Ok(None) => {
                if bereit.is_some() {
                    // Das Manifest bietet die Version nicht mehr an
                    // (zurückgezogen): Paket und Vormerkung räumen, statt
                    // ein Update einzubauen, das es offiziell nicht gibt.
                    tracing::info!("Bereitliegendes Update wurde vom Manifest zurückgezogen");
                    st.update.paket_verwerfen();
                    *st.update_handle
                        .lock()
                        .expect("Update-Mutex nicht vergiftet") = None;
                }
                st.kern.verwerfen();
                st.update.set_phase(Phase::Current);
                return;
            }
            Err(e) => {
                tracing::info!("Update-Prüfung fehlgeschlagen: {e}");
                // Offline ist in der Halle der Normalfall — ein schon
                // geladenes Paket bleibt bereit, samt Vormerkung.
                st.update.set_phase(match bereit {
                    Some((version, notes)) => Phase::Ready { version, notes },
                    None => Phase::Error(e),
                });
                return;
            }
        };
        if st.kern.ist_zurueckgenommen(&update.version) {
            // Auf Wunsch zurückgenommen: weder laden noch anbieten — auch
            // nicht über den Installer. Eine neuere Version kommt wieder.
            tracing::info!(
                "Update v{} wurde zurückgenommen und wird nicht erneut angeboten",
                update.version
            );
            if bereit.is_some() {
                st.update.paket_verwerfen();
                *st.update_handle
                    .lock()
                    .expect("Update-Mutex nicht vergiftet") = None;
            }
            st.kern.verwerfen();
            st.update.set_phase(Phase::Current);
            return;
        }
        if bereit.as_ref().map(|(v, _)| v.as_str()) == Some(update.version.as_str()) {
            // Paket liegt schon da — nur die Phase zurückdrehen.
            st.update.set_phase(Phase::Ready {
                version: update.version.clone(),
                notes: update.body.clone(),
            });
            kern_vorladen(&app, &update.version);
            return;
        }
        st.update.set_phase(Phase::Downloading {
            version: update.version.clone(),
            notes: update.body.clone(),
        });
        tracing::info!("Update v{} gefunden, lade im Hintergrund", update.version);
        match update.download(|_, _| {}, || {}).await {
            Ok(bytes) => {
                tracing::info!(
                    "Update v{} geladen ({} KB), wartet auf den Einbau",
                    update.version,
                    bytes.len() / 1024
                );
                *st.update_handle
                    .lock()
                    .expect("Update-Mutex nicht vergiftet") = Some(update.clone());
                st.update
                    .paket_bereit(update.version.clone(), update.body.clone(), bytes);
                // Zusätzlich die nackte Programmdatei für den Wechsel ohne
                // Installer. Scheitert das, bleibt der Installer-Weg.
                kern_vorladen(&app, &update.version);
            }
            Err(e) => {
                tracing::warn!(
                    "Update v{} konnte nicht geladen werden: {e}",
                    update.version
                );
                st.update.set_phase(Phase::Error(e.to_string()));
            }
        }
    });
}

/// Aktueller Stand des Update-Ablaufs fürs Banner.
#[tauri::command]
pub fn update_info(app: AppHandle, state: State<'_, AppState>) -> crate::update::UpdateInfo {
    kern_ankunft_melden(&app, &state);
    let running = state.status.lock().map(|s| s.running).unwrap_or(false);
    let (reichweite, verbund) = seiten_reichweite(&state);
    state.update.info(
        belegte_felder(&state),
        running,
        state.seiten.info(reichweite, verbund),
        state.kern.info(),
    )
}

/// Reichweite eines Seiten-Tauschs und ob dieser PC Teil eines Verbunds ist
/// — aus der Konfiguration gelesen, ohne sie zu kopieren (`update_info`
/// läuft im Sekundentakt).
fn seiten_reichweite(state: &AppState) -> (crate::seiten_angebot::Reichweite, bool) {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    (
        crate::seiten_angebot::reichweite(
            cfg.connection_mode,
            crate::seiten_angebot::ist_slave_traeger(&cfg),
        ),
        cfg.slave_mode,
    )
}

/// Sucht nur nach einem Seiten-Paket — der regelmäßige Hintergrund-Takt.
/// Bewusst ohne die Update-Prüfung des Kerns: Die würde ein bereitliegendes
/// Update für die Dauer der Prüfung aus dem Banner nehmen.
#[tauri::command]
pub fn seiten_suchen(app: AppHandle, state: State<'_, AppState>) {
    seiten_pruefen(&app, &state);
}

/// Die Ablage der Seiten-Pakete im App-Datenverzeichnis.
fn seiten_ablage(app: &AppHandle) -> Result<crate::seiten_paket::Ablage, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("App-Datenverzeichnis fehlt ({e})"))?;
    Ok(crate::seiten_paket::Ablage::neu(
        dir.join(crate::seiten_paket::ORDNER),
    ))
}

/// Stößt die Suche nach einem Seiten-Paket an (Hintergrund, still bei
/// Netzfehlern). Lädt höchstens vor — übernommen wird nur per Klick.
fn seiten_pruefen(app: &AppHandle, state: &AppState) {
    let (reichweite, _) = seiten_reichweite(state);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(schluessel) = crate::signatur::updater_schluessel() else {
            return;
        };
        let gesperrt = seiten_ablage(&app)
            .map(|a| a.gesperrt(env!("CARGO_PKG_VERSION")))
            .unwrap_or_default();
        let st = app.state::<AppState>();
        crate::seiten_angebot::pruefen_und_laden(&st.seiten, reichweite, gesperrt, schluessel)
            .await;
    });
}

/// „Jetzt übernehmen": macht das bereitliegende Seiten-Paket zum aktiven
/// Stand. Keine Verbindung reißt ab; Tablets laden über den vorhandenen
/// Versionsabgleich neu, sobald kein Spiel läuft.
///
/// Die Datei-Arbeit (Prüfen, Schreiben, fsync) läuft auf einem
/// Arbeits-Thread — sonst stünde für diese Zeit das Fenster.
#[tauri::command]
pub async fn seiten_uebernehmen(app: AppHandle) -> Result<(), String> {
    seiten_aktion(app, |angebot, ablage, schluessel| {
        angebot.uebernehmen(ablage, env!("CARGO_PKG_VERSION"), schluessel)
    })
    .await
}

/// „Zurück zum vorigen Stand": nimmt das aktive Seiten-Paket zurück und
/// sperrt seine Folge.
#[tauri::command]
pub async fn seiten_zurueck(app: AppHandle) -> Result<(), String> {
    seiten_aktion(app, |angebot, ablage, schluessel| {
        angebot.zurueck(ablage, env!("CARGO_PKG_VERSION"), schluessel)
    })
    .await
}

/// Gemeinsamer Rahmen der beiden Seiten-Aktionen.
async fn seiten_aktion(
    app: AppHandle,
    aktion: impl FnOnce(
            &crate::seiten_angebot::SeitenAngebot,
            &crate::seiten_paket::Ablage,
            &crate::signatur::Schluessel,
        ) -> Result<u32, String>
        + Send
        + 'static,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let schluessel = crate::signatur::updater_schluessel().map_err(|e| e.to_string())?;
        let ablage = seiten_ablage(&app)?;
        let state = app.state::<AppState>();
        aktion(&state.seiten, &ablage, schluessel).map(|_| ())
    })
    .await
    .map_err(|e| format!("Die Seiten wurden nicht geändert ({e})."))?
}

/// Schließt die einmalige Meldung im Update-Banner („Seiten aktualisiert",
/// „zurückgenommen").
#[tauri::command]
pub fn update_meldung_weg(app: AppHandle, state: State<'_, AppState>, welche: String) {
    // Getrennt: Seiten- und Kern-Zeile können beide eine Meldung zeigen, und
    // „Schließen" an der einen darf die andere nicht mit wegräumen.
    match welche.as_str() {
        "seiten" => state.seiten.meldung_weg(),
        "kern" => {
            state.kern.meldung_weg();
            // Auch in der Datei merken — sonst käme die Meldung nach jedem
            // Programmstart wieder.
            if let Ok(daten) = app.path().app_data_dir() {
                crate::tausch::meldung_gesehen(&daten);
            }
        }
        _ => {}
    }
}

/// Lädt die Programmdatei für den Kernwechsel vor: Kopf und exe laden und
/// prüfen, daneben ablegen, Probelauf. Im Hintergrund; ändert nichts am
/// laufenden Betrieb. Erst danach bietet das Banner „Jetzt wechseln" an.
fn kern_vorladen(app: &AppHandle, version: &str) {
    use crate::kern_tausch::Hindernis;
    let st = app.state::<AppState>();
    if !st.kern.beginne(version) {
        return;
    }
    let app = app.clone();
    let version = version.to_string();
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let eigene = env!("CARGO_PKG_VERSION");
        let ergebnis: Result<(crate::uebergabe::KernKopf, bool), Hindernis> = async {
            let pfade = crate::kern_tausch::eigene_pfade().map_err(Hindernis::Dauerhaft)?;
            // Zuerst das Billige: Kann hier überhaupt getauscht werden?
            // Sonst werden 30 MB für nichts geladen.
            crate::tausch::tausch_moeglich(&pfade, cfg!(windows))
                .map_err(|e| Hindernis::Dauerhaft(e.to_string()))?;
            let schluessel = crate::signatur::updater_schluessel()
                .map_err(|e| Hindernis::Dauerhaft(e.to_string()))?;
            let geladen = crate::kern_tausch::laden(&version, eigene, schluessel).await?;
            let kopf = geladen.kopf.clone();
            tauri::async_runtime::spawn_blocking(move || {
                crate::kern_tausch::vorbereiten(&pfade, &geladen, cfg!(windows))
            })
            .await
            .map_err(|e| Hindernis::Dauerhaft(e.to_string()))?
            .map_err(Hindernis::Dauerhaft)?;
            let rueckweg = crate::uebergabe::rueckweg_erlaubt(kopf.rueckwaerts_lesbar_ab, eigene);
            Ok((kopf, rueckweg))
        }
        .await;
        match ergebnis {
            Ok((kopf, rueckweg)) => {
                // Erst der Stand, dann der Kopf: Kam das Ergebnis zu spät
                // (Update zurückgezogen, neuere Version), bleibt der Kopf
                // der gültigen Version stehen.
                if st.kern.bereit(&version, rueckweg) {
                    *st.kern_kopf.lock().expect("Kern-Mutex nicht vergiftet") = Some(kopf);
                    tracing::info!(
                        "Kernwechsel auf v{version} vorbereitet (Probelauf bestanden, Rückweg {})",
                        if rueckweg {
                            "möglich"
                        } else {
                            "nicht möglich"
                        }
                    );
                }
            }
            Err(hindernis) => st.kern.nicht_moeglich(&version, hindernis),
        }
    });
}

/// „Jetzt wechseln": tauscht die Programmdatei, hält die Übertragung an,
/// startet den Wächter und beendet die App. Die neue Version startet der
/// Wächter; läuft sie nicht an, stellt er diese wieder her.
///
/// Reihenfolge (ADR 0100): **erst tauschen, dann anhalten.** Das Umbenennen
/// kann unter Schutzsoftware sekundenlang blockieren und soll keine Lücke
/// kosten. Scheitert es, wurde nichts angehalten.
#[tauri::command]
pub async fn kern_wechseln(app: AppHandle) -> Result<(), String> {
    let handle = app.clone();
    let ergebnis = tauri::async_runtime::spawn_blocking(move || kern_wechseln_lauf(&handle))
        .await
        .map_err(|e| WechselFehler::NachTausch(e.to_string()));
    match ergebnis.and_then(|e| e) {
        Ok(()) => {
            // Die App endet; der Wächter übernimmt.
            app.exit(0);
            Ok(())
        }
        Err(fehler) => {
            let st = app.state::<AppState>();
            let grund = match fehler {
                // Ein zweiter Klick, während der erste Wechsel läuft: nichts
                // anfassen — vor allem den laufenden Stand nicht.
                WechselFehler::NichtBereit => {
                    return Err("Es liegt keine neue Programmdatei bereit.".to_string())
                }
                WechselFehler::Abgelehnt(grund) => return Err(grund),
                WechselFehler::VorTausch(grund) => {
                    st.kern.wechsel_nicht_begonnen();
                    grund
                }
                WechselFehler::NachTausch(grund) => {
                    st.kern.wechsel_gescheitert(grund.clone());
                    grund
                }
            };
            tracing::warn!("Kernwechsel abgebrochen: {grund}");
            Err(format!("Der Wechsel wurde nicht ausgeführt ({grund})."))
        }
    }
}

/// Antwort der Installer-Commands, solange ein Wechsel ohne Installer läuft.
const WECHSEL_LAEUFT: &str = "Gerade läuft der Wechsel auf die neue Version.";

/// Läuft gerade ein Kernwechsel? Dann wartet auch das Schließen des
/// Fensters (siehe `lib.rs` `beenden`).
pub fn kern_wechselt(app: &AppHandle) -> bool {
    app.state::<AppState>().kern.wechselt()
}

/// Gegenstück zur Sperre in `update_install_now`: Hat der Installer-Weg
/// schon begonnen, beginnt kein Tausch mehr. Beide Seiten setzen erst ihren
/// eigenen Stand und sehen dann nach dem anderen — so merkt es bei
/// gleichzeitigen Klicks mindestens eine.
fn installer_laeuft_nicht(state: &AppState) -> Result<(), String> {
    match state.update.phase() {
        crate::update::Phase::Installing { .. } => {
            Err("das Update wird gerade über das Installationsprogramm eingebaut".to_string())
        }
        _ => Ok(()),
    }
}

/// Wo der Wechsel scheiterte — danach richtet sich, was vom Angebot bleibt.
#[derive(Debug)]
enum WechselFehler {
    /// Es lag nichts bereit (oder ein Wechsel läuft schon).
    NichtBereit,
    /// Der Rückweg wurde gar nicht erst begonnen — mit dem Grund für die
    /// Turnierleitung.
    Abgelehnt(String),
    /// Vor dem Tausch: nichts verändert, das Angebot bleibt.
    VorTausch(String),
    /// Nach dem Tausch: zurückgenommen; es bleibt beim Installer-Weg.
    NachTausch(String),
}

fn kern_wechseln_lauf(app: &AppHandle) -> Result<(), WechselFehler> {
    use crate::tausch;
    let state = app.state::<AppState>();
    let version = state
        .kern
        .nimm_fuer_wechsel()
        .ok_or(WechselFehler::NichtBereit)?;
    // Ab hier ist der Installer-Weg gesperrt (`kern.wechselt()`): „Jetzt neu
    // starten", „Beim Beenden einbauen" und das Schließen des Fensters
    // warten, bis der Wechsel durch oder gescheitert ist. Zwei Wege zugleich
    // hinterließen Dateien in unbestimmtem Zustand.
    let vor = WechselFehler::VorTausch;
    installer_laeuft_nicht(&state).map_err(vor)?;
    let kopf = state
        .kern_kopf
        .lock()
        .expect("Kern-Mutex nicht vergiftet")
        .clone()
        .ok_or_else(|| vor("der Kopf der neuen Programmdatei fehlt".into()))?;
    if kopf.version.to_string() != version {
        return Err(vor(format!(
            "der Kopf gehört zu v{}, gewechselt werden soll auf v{version}",
            kopf.version
        )));
    }
    let pfade = crate::kern_tausch::eigene_pfade().map_err(vor)?;
    let daten = app
        .path()
        .app_data_dir()
        .map_err(|e| vor(format!("App-Datenverzeichnis fehlt ({e})")))?;
    let eigene = env!("CARGO_PKG_VERSION");

    // Zwischen Vorladen und Klick können Stunden liegen: Ist es noch die
    // geprüfte Datei?
    crate::kern_tausch::neu_passt_noch(&pfade, &kopf).map_err(vor)?;

    // 1. Tauschen — bei laufender Übertragung. Die App läuft aus der
    //    umbenannten Datei weiter.
    tausch::tauschen(&pfade).map_err(|e| match e {
        // Nichts verändert oder schon zurückgenommen.
        tausch::TauschFehler::Beiseitelegen(_)
        | tausch::TauschFehler::Einsetzen { zurueck: true, .. } => vor(e.to_string()),
        tausch::TauschFehler::Einsetzen { zurueck: false, .. } => {
            WechselFehler::NachTausch(e.to_string())
        }
    })?;
    tracing::info!("Kernwechsel auf v{version}: Programmdatei getauscht");

    // Die eben beiseitegelegte Datei ist ab jetzt die Vorversion — eintragen,
    // damit die neue Version einen Rückweg anbieten kann. Noch vor der Lücke.
    let rw_alt = crate::rueckweg::lesen(&daten);
    match std::fs::read(&pfade.vorher) {
        Ok(bytes) => {
            let mut rw = rw_alt.clone();
            rw.merke(&version, eigene, &crate::rueckweg::sha256_hex(&bytes));
            if let Err(e) = crate::rueckweg::schreiben(&daten, &rw) {
                tracing::warn!("Rückweg nicht eingetragen ({e}) – nach dem Wechsel gibt es keinen");
            }
        }
        Err(e) => tracing::warn!("Vorversion nicht lesbar ({e}) – kein Rückweg nach dem Wechsel"),
    }

    match uebergabe_einleiten(app, &state, &pfade, daten.clone(), &version) {
        Ok(()) => Ok(()),
        Err((mut grund, running)) => {
            // Ohne Wächter kein Wechsel: zurücktauschen und weiter übertragen.
            match tausch::zurueckfallen(&pfade) {
                // Die beiseitegelegte Datei ist die geprüfte neue, kein
                // Defekt — sie muss nicht liegen bleiben.
                Ok(()) => {
                    let _ = std::fs::remove_file(&pfade.defekt);
                }
                Err(z) => {
                    grund =
                        format!("{grund}; die alte Programmdatei ließ sich nicht zurücklegen ({z})")
                }
            }
            let _ = crate::rueckweg::schreiben(&daten, &rw_alt);
            uebertragung_wieder_starten(app, &state, running, &mut grund);
            Err(WechselFehler::NachTausch(grund))
        }
    }
}

/// Der Schluss jeder Übergabe, nachdem die Programmdateien getauscht sind:
/// Marker schreiben, Übertragung anhalten, Wächter aus `vorher` starten.
/// Danach endet die App.
///
/// Startet der Wächter nicht, ist der Marker wieder weg; zurück kommen der
/// Grund und ob die Übertragung lief — das Zurücktauschen ist Sache des
/// Aufrufers.
fn uebergabe_einleiten(
    app: &AppHandle,
    state: &AppState,
    pfade: &crate::tausch::Pfade,
    daten: std::path::PathBuf,
    nach: &str,
) -> Result<(), (String, bool)> {
    use crate::tausch;
    let eigene = env!("CARGO_PKG_VERSION");
    // Marker: Lief die Übertragung, nimmt die andere Version sie wieder auf.
    let running = state.status.lock().map(|s| s.running).unwrap_or(false);
    let marker_pfad = update_resume_pfad(app);
    if let Err(e) = crate::update::write_resume(
        &marker_pfad,
        &crate::update::ResumeMarker {
            running,
            written_ms: now_ms(),
            from_version: eigene.to_string(),
        },
    ) {
        // Nicht fatal: Dann startet die Turnierleitung die Übertragung selbst.
        tracing::warn!("Wiederanlauf-Marker nicht geschrieben: {e}");
    }

    // Übertragung anhalten — die Lücke beginnt.
    state.tablet.flush_scores();
    stop_sync_kern(state);

    // Wächter aus der Programmdatei starten, die eben noch aktiv war.
    let args = tausch::WaechterArgs {
        daten,
        von: eigene.to_string(),
        nach: nach.to_string(),
        frist: tausch::ANKUNFT_FRIST_START,
        eltern_pid: Some(std::process::id()),
        kind_args: Vec::new(),
        rueckfall_args: Vec::new(),
    };
    match tausch::waechter_starten(&pfade.vorher, &args) {
        Ok(waechter) => {
            tracing::info!(
                "Kernwechsel auf v{nach}: Wächter gestartet (Prozess {}), App endet",
                waechter.pid()
            );
            *state
                .waechter
                .lock()
                .expect("Wächter-Mutex nicht vergiftet") = Some(waechter);
            Ok(())
        }
        Err(e) => {
            crate::update::remove_resume(&marker_pfad);
            Err((
                format!("der Wächter ließ sich nicht starten ({e})"),
                running,
            ))
        }
    }
}

fn uebertragung_wieder_starten(
    app: &AppHandle,
    state: &AppState,
    running: bool,
    grund: &mut String,
) {
    if running {
        if let Err(start) = start_sync_kern(app, state) {
            *grund = format!("{grund}; die Übertragung ließ sich nicht wieder starten ({start})");
        }
    }
}

/// So lange darf der Probelauf der Vorversion vor einem Rückweg dauern. Sie
/// ist auf diesem Rechner schon gelaufen — länger heißt: Sie startet nicht.
const RUECKWEG_PROBE_FRIST: std::time::Duration = std::time::Duration::from_secs(30);

/// „Zurück zu vY": Die Vorversion wird wieder aktiv, die laufende wird
/// zurückgenommen und nicht erneut angeboten. Derselbe Ablauf wie der
/// Wechsel, mit vertauschten Rollen — einschließlich Wächter: Läuft die
/// Vorversion nicht an, läuft danach wieder diese.
#[tauri::command]
pub async fn kern_zurueck(app: AppHandle) -> Result<(), String> {
    let handle = app.clone();
    let ergebnis = tauri::async_runtime::spawn_blocking(move || kern_zurueck_lauf(&handle))
        .await
        .map_err(|e| WechselFehler::NachTausch(e.to_string()));
    match ergebnis.and_then(|e| e) {
        Ok(()) => {
            app.exit(0);
            Ok(())
        }
        Err(fehler) => {
            let st = app.state::<AppState>();
            let grund = match fehler {
                WechselFehler::Abgelehnt(grund) => return Err(grund),
                WechselFehler::NichtBereit => {
                    return Err("Es liegt keine vorige Version bereit.".to_string())
                }
                WechselFehler::VorTausch(grund) => {
                    st.kern.rueckweg_nicht_begonnen();
                    grund
                }
                WechselFehler::NachTausch(grund) => {
                    st.kern.rueckweg_gescheitert();
                    grund
                }
            };
            tracing::warn!("Rückweg abgebrochen: {grund}");
            Err(format!("Der Rückweg wurde nicht ausgeführt ({grund})."))
        }
    }
}

fn kern_zurueck_lauf(app: &AppHandle) -> Result<(), WechselFehler> {
    use crate::{rueckweg, tausch};
    let state = app.state::<AppState>();
    let version = state
        .kern
        .nimm_fuer_rueckweg()
        .map_err(|g| WechselFehler::Abgelehnt(g.to_string()))?;
    // Ab hier ist der Installer-Weg gesperrt, wie beim Wechsel.
    let vor = WechselFehler::VorTausch;
    installer_laeuft_nicht(&state).map_err(vor)?;
    let pfade = crate::kern_tausch::eigene_pfade().map_err(vor)?;
    let daten = app
        .path()
        .app_data_dir()
        .map_err(|e| vor(format!("App-Datenverzeichnis fehlt ({e})")))?;
    let eigene = env!("CARGO_PKG_VERSION");

    // Seit dem Start kann sich alles geändert haben: neu urteilen, die Datei
    // gegen ihre Prüfsumme halten und sie zur Probe starten.
    let rw_alt = rueckweg::lesen(&daten);
    let urteil = rueckweg::urteil(
        &rw_alt,
        eigene,
        rueckweg::eigene_grenze(),
        pfade.vorher.is_file(),
    );
    if urteil
        != (rueckweg::Urteil::Erlaubt {
            version: version.clone(),
        })
    {
        return Err(vor("die vorige Version steht nicht mehr bereit".into()));
    }
    rueckweg::vorher_passt(&pfade, &rw_alt).map_err(vor)?;
    tausch::probelauf_mit(
        &pfade.vorher,
        &[tausch::ARG_SELBSTTEST],
        RUECKWEG_PROBE_FRIST,
    )
    .map_err(|e| {
        vor(format!(
            "die vorige Version ließ sich nicht zur Probe starten ({e})"
        ))
    })?;
    // Die laufende Datei wird gleich die neue „vorher".
    let eigene_sha = std::fs::read(&pfade.aktiv)
        .ok()
        .map(|b| rueckweg::sha256_hex(&b));

    // 1. Tauschen — bei laufender Übertragung.
    tausch::zurueckwechseln(&pfade).map_err(|e| match e {
        tausch::TauschFehler::Beiseitelegen(_)
        | tausch::TauschFehler::Einsetzen { zurueck: true, .. } => vor(e.to_string()),
        tausch::TauschFehler::Einsetzen { zurueck: false, .. } => {
            WechselFehler::NachTausch(e.to_string())
        }
    })?;
    tracing::info!("Rückweg auf v{version}: Programmdatei getauscht");

    // 2. Eintragen: v{version} läuft, daneben liegt diese Version. Gesperrt
    //    wird sie erst, wenn die Vorversion angekommen ist
    //    (`rueckweg_auffrischen`) — läuft die nicht an, läuft diese wieder
    //    und darf dann nicht gesperrt sein.
    let mut rw = rw_alt.clone();
    match &eigene_sha {
        Some(sha) => rw.merke(&version, eigene, sha),
        None => rw.ohne_vorher(),
    }
    if let Err(e) = rueckweg::schreiben(&daten, &rw) {
        tracing::warn!("Rückweg nicht eingetragen ({e})");
    }

    // 3.–4. Anhalten und Wächter.
    match uebergabe_einleiten(app, &state, &pfade, daten.clone(), &version) {
        Ok(()) => Ok(()),
        Err((mut grund, running)) => {
            // Zurück auf den Stand vor dem Klick: diese Version wieder
            // aktiv, die Vorversion wieder daneben, der Eintrag wie vorher.
            match tausch::zurueckfallen(&pfade) {
                Ok(()) => {
                    if let Err(e) = std::fs::rename(&pfade.defekt, &pfade.vorher) {
                        tracing::warn!("Vorversion nicht zurückgelegt ({e})");
                    }
                }
                Err(z) => {
                    grund = format!("{grund}; die Programmdatei ließ sich nicht zurücklegen ({z})")
                }
            }
            let _ = rueckweg::schreiben(&daten, &rw_alt);
            uebertragung_wieder_starten(app, &state, running, &mut grund);
            Err(WechselFehler::NachTausch(grund))
        }
    }
}

/// Liest `rueckweg.json` und sagt dem Banner, ob eine Vorversion bereitliegt
/// und was zurückgenommen ist.
fn rueckweg_auffrischen(app: &AppHandle) {
    use crate::rueckweg;
    let Ok(daten) = app.path().app_data_dir() else {
        return;
    };
    let eigene = env!("CARGO_PKG_VERSION");
    // Kam diese Version über einen Rückweg an, wird die zurückgenommene
    // jetzt gesperrt.
    let zurueckgenommene =
        crate::kern_tausch::ruecknahme_aus(crate::tausch::zustand_lesen(&daten).as_ref(), eigene);
    let rw = rueckweg::sperren_pflegen(&daten, eigene, zurueckgenommene.as_deref());
    let vorher_da = crate::kern_tausch::eigene_pfade().is_ok_and(|p| p.vorher.is_file());
    // Nur wo auch getauscht werden kann — sonst ließe sich der Knopf
    // drücken, aber nichts passierte.
    let urteil = if cfg!(windows) {
        rueckweg::urteil(&rw, eigene, rueckweg::eigene_grenze(), vorher_da)
    } else {
        rueckweg::Urteil::Keiner
    };
    app.state::<AppState>()
        .kern
        .rueckweg_setzen(urteil, rw.gesperrt);
}

/// Vor einem Installer-Lauf die laufende Programmdatei als Vorversion
/// sichern (Spec E8). Scheitert das, läuft das Update trotzdem — nur ohne
/// Rückweg.
fn vorversion_sichern(app: &AppHandle, nach: &str) {
    let eigene = env!("CARGO_PKG_VERSION");
    let Ok(daten) = app.path().app_data_dir() else {
        return;
    };
    let Ok(pfade) = crate::kern_tausch::eigene_pfade() else {
        return;
    };
    if crate::tausch::tausch_moeglich(&pfade, cfg!(windows)).is_err() {
        return;
    }
    match crate::rueckweg::vor_installer_sichern(&pfade, &daten, eigene, nach) {
        Ok(()) => tracing::info!("Vorversion v{eigene} für den Rückweg gesichert"),
        Err(e) => tracing::warn!("Vorversion nicht gesichert – nach dem Update kein Rückweg: {e}"),
    }
}

/// Meldet nach einem Kernwechsel die Ankunft dieser Version — der Wächter
/// wartet darauf. Aufgerufen aus den Commands, die das Fenster gleich nach
/// dem Laden und danach im Takt ruft (`load_config`, `update_info`,
/// `get_status`): Dann ist der Start durch **und** das Fenster lebt. Bewusst
/// mehrere Stellen — `get_status` allein läuft im Einrichtungs-Assistenten
/// nicht, und ohne Meldung rollte der Wächter eine gesunde Version zurück.
///
/// Solange eine Übergabe zu dieser Version offen ist, wird jeder Aufruf
/// erneut versucht (die Datei kann kurz gesperrt sein); danach nie wieder.
fn kern_ankunft_melden(app: &AppHandle, state: &AppState) {
    use crate::kern_tausch::Ankunft;
    use std::sync::atomic::Ordering;
    if state.ankunft_geklaert.load(Ordering::Relaxed) {
        return;
    }
    let Ok(daten) = app.path().app_data_dir() else {
        state.ankunft_geklaert.store(true, Ordering::Relaxed);
        return;
    };
    let eigene = env!("CARGO_PKG_VERSION");
    match crate::kern_tausch::ankunft_versuchen(&daten, eigene, now_ms()) {
        Ankunft::NichtsOffen => state.ankunft_geklaert.store(true, Ordering::Relaxed),
        // Datei gerade gesperrt: der nächste Aufruf versucht es wieder.
        Ankunft::SpaeterNochmal => {}
        Ankunft::Gemeldet => {
            tracing::info!("Kernwechsel: Ankunft von v{eigene} gemeldet");
            state.ankunft_geklaert.store(true, Ordering::Relaxed);
            // Die Meldung „läuft jetzt mit …" fürs Banner.
            state
                .kern
                .start(crate::tausch::zustand_lesen(&daten).as_ref(), eigene);
            // Nach einem Rückweg: die zurückgenommene Version sperren.
            rueckweg_auffrischen(app);
        }
    }
}

/// Beim Programmstart: Was sagt die letzte Übergabe über diese Version?
/// (Zurückgefallen → Meldung und Sperre; die Ankunft selbst meldet
/// [`kern_ankunft_melden`].)
pub fn kern_start(app: &AppHandle) {
    let Ok(daten) = app.path().app_data_dir() else {
        return;
    };
    let eigene = env!("CARGO_PKG_VERSION");
    app.state::<AppState>()
        .kern
        .start(crate::tausch::zustand_lesen(&daten).as_ref(), eigene);
    // Aufräumen, bevor das Fenster nach Updates fragt: Das Vorladen legt
    // gleich wieder eine Datei unter demselben Namen ab.
    if let Ok(pfade) = crate::kern_tausch::eigene_pfade() {
        for zeile in crate::rueckweg::aufraeumen(&pfade, &daten, eigene, &std::env::temp_dir()) {
            tracing::info!("Aufräumen beim Start: {zeile}");
        }
    }
    rueckweg_auffrischen(app);
}

/// Baut das geladene Update jetzt ein: Live-Stand sichern, Wiederanlauf-
/// Marker schreiben, Installer über das Plugin starten (der Prozess endet
/// darin; der Installer startet die neue Version). Scheitert der Start,
/// verschwindet der Marker wieder.
#[tauri::command]
pub async fn update_install_now(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    use crate::update::{Phase, ResumeMarker};
    // Nie zwei Wege zugleich: Läuft der Wechsel ohne Installer, darf der
    // Installer dieselbe Programmdatei nicht auch noch anfassen.
    if state.kern.wechselt() {
        return Err(WECHSEL_LAEUFT.to_string());
    }
    let notes = match state.update.phase() {
        Phase::Ready { notes, .. } => notes,
        _ => None,
    };
    let paket = state.update.paket().ok_or("Kein Update geladen.")?;
    let handle = state
        .update_handle
        .lock()
        .expect("Update-Mutex nicht vergiftet")
        .clone()
        .ok_or("Kein Update geladen.")?;
    state.update.set_phase(Phase::Installing {
        version: paket.version.clone(),
    });
    // Hat inzwischen ein Wechsel oder Rückweg begonnen (zweiter Klick an
    // anderer Stelle), tritt der Installer zurück.
    if state.kern.wechselt() {
        state.update.set_phase(Phase::Ready {
            version: paket.version.clone(),
            notes,
        });
        return Err(WECHSEL_LAEUFT.to_string());
    }
    // Die laufende Programmdatei als Vorversion sichern — noch bei laufender
    // Übertragung.
    {
        let (handle, nach) = (app.clone(), paket.version.clone());
        let _ =
            tauri::async_runtime::spawn_blocking(move || vorversion_sichern(&handle, &nach)).await;
    }
    state.tablet.flush_scores();
    let running = state.status.lock().map(|s| s.running).unwrap_or(false);
    let marker_pfad = update_resume_pfad(&app);
    let marker = ResumeMarker {
        running,
        written_ms: now_ms(),
        from_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    if let Err(e) = crate::update::write_resume(&marker_pfad, &marker) {
        // Nicht fatal: dann muss die Turnierleitung eben selbst starten.
        tracing::warn!("Wiederanlauf-Marker nicht geschrieben: {e}");
    }
    tracing::info!(
        "Update auf v{} wird eingebaut (Übertragung lief: {running})",
        paket.version
    );
    // Gelingt der Start, kehrt `install` nie zurück (`std::process::exit`).
    // Beachte: Das Plugin ignoriert den Rückgabewert von `ShellExecuteW` —
    // blockt ein Virenscanner den Installer, ist die App trotzdem weg; der
    // Marker bleibt frisch, und der nächste Handstart setzt die Übertragung
    // fort (Spec, „Offen").
    if let Err(e) = handle.install(&paket.bytes) {
        crate::update::remove_resume(&marker_pfad);
        // Das Paket ist weiterhin gültig — zurück auf „bereit", nicht in
        // einen Fehlerzustand, der einen zweiten 10-MB-Download erzwänge.
        // Den Fehlertext zeigt das Frontend aus der abgelehnten Antwort.
        state.update.set_phase(Phase::Ready {
            version: paket.version.clone(),
            notes,
        });
        return Err(format!("Update konnte nicht gestartet werden: {e}"));
    }
    Ok(())
}

/// Einbau beim Beenden vormerken (oder die Vormerkung lösen). Nur mit
/// bereitliegendem Paket.
#[tauri::command]
pub fn update_set_install_on_exit(state: State<'_, AppState>, an: bool) -> Result<(), String> {
    if an && state.kern.wechselt() {
        return Err(WECHSEL_LAEUFT.to_string());
    }
    if state.update.set_install_on_exit(an) {
        Ok(())
    } else {
        Err("Kein Update geladen.".to_string())
    }
}

/// Schließpfad: Ist der Einbau beim Beenden vorgemerkt, legt das den
/// Installer ab und startet ihn stumm (ohne Neustart der App). Fehler
/// werden nur geloggt — das Beenden darf daran nicht scheitern.
///
/// Die Bytes stammen aus `Update::download()` des Plugins und sind dort
/// bereits gegen den eingebauten Public Key signaturgeprüft (siehe
/// `update::installer_ablegen`) — der stille Pfad umgeht die Prüfung nicht.
pub fn update_beim_beenden(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.kern.wechselt() {
        return;
    }
    let Some(paket) = state.update.paket_fuer_beenden() else {
        return;
    };
    vorversion_sichern(app, &paket.version);
    let dir = std::env::temp_dir();
    match crate::update::installer_ablegen(&dir, &paket.version, &paket.bytes)
        .and_then(|pfad| crate::update::installer_stumm_starten(&pfad))
    {
        Ok(()) => tracing::info!(
            "Update v{} wird beim Beenden still eingebaut",
            paket.version
        ),
        Err(e) => tracing::warn!("Stiller Einbau von v{} gescheitert: {e}", paket.version),
    }
}

/// Stoppt die Hintergrund-Polling-Schleife und den Tablet-Server.
#[tauri::command]
pub fn stop_sync(state: State<'_, AppState>) {
    stop_sync_kern(&state);
}

/// Das Anhalten der Übertragung ohne Tauri-`State` — auch für den
/// Kernwechsel, der es von einem Arbeits-Thread aus ruft.
pub(crate) fn stop_sync_kern(state: &AppState) {
    // Notfall-Sicherung beim Anhalten (Paket S2): einmal sofort, falls sich
    // seit der letzten etwas geändert hat. Nur badhub am Hauptrechner.
    // Ordner kopieren und die Sperre lösen, bevor geschrieben wird: Ein
    // hängendes Netzlaufwerk darf nicht jeden `config.lock()` aufhalten.
    let notfall = {
        let cfg = state
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let ordner = cfg.badhub_notfall_ordner.trim().to_string();
        (cfg.quelle == crate::config::QuelleArt::Badhub && !cfg.slave_mode && !ordner.is_empty())
            .then_some(ordner)
    };
    if let Some(ordner) = notfall {
        crate::quelle::badhub::notfall_sichern(std::path::Path::new(&ordner), true);
    }
    if let Some(handle) = state
        .sync_task
        .lock()
        .expect("Task-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(handle) = state
        .tablet_server
        .lock()
        .expect("Tablet-Server-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(handle) = state
        .tablet_server_tls
        .lock()
        .expect("TLS-Server-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(handle) = state
        .relay_task
        .lock()
        .expect("Relay-Task-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(handle) = state
        .log_task
        .lock()
        .expect("Log-Task-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(handle) = state
        .slave_carrier
        .lock()
        .expect("Träger-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(handle) = state
        .slave_bridge
        .lock()
        .expect("Slave-Brücke-Mutex nicht vergiftet")
        .take()
    {
        handle.abort();
    }
    if let Some(daemon) = state
        .mdns
        .lock()
        .expect("mDNS-Mutex nicht vergiftet")
        .take()
    {
        let _ = daemon.shutdown();
    }
    // Den aufgelaufenen Live-Stand sichern (Spec monitor-livestand-push, S2)
    // — **zuletzt**, nachdem Sync-Task und Tablet-Server abgebrochen sind.
    // Davor bliebe ein Fenster: Ein Punkt, der noch durch den Handler läuft
    // (`abort()` greift erst am nächsten Await-Punkt), würde nur vormerken,
    // und danach schreibt niemand mehr (Review-Fund 19.08.2026). Synchron,
    // damit dieser Aufruf erst zurückkehrt, wenn die Datei steht.
    state.tablet.flush_scores();
    state.tablet.lan_gestoppt();
    *state.status.lock().expect("Status-Mutex nicht vergiftet") = SyncStatus::default();
    // Auch die Lage des (eben beendeten) Senders: Sonst stünde nach dem
    // nächsten Start kurz die Störung von vorhin in der Zeile.
    *state
        .push_lage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        crate::badhub::sender::LageSchlitz::default();
}

/// Ein Werbebild mit optionalem Anzeige-Label. `label` ist leer, wenn
/// der Operator dem Bild noch keinen Namen gegeben hat – die UI
/// rendert dann den Dateinamen als Fallback.
#[derive(Serialize)]
pub struct CourtAd {
    pub file: String,
    pub label: String,
    /// `true`, wenn das Bild zusätzlich klein in der oberen Leiste der
    /// Anzeigeseiten (neben dem Turnierlogo) erscheinen soll.
    pub in_bar: bool,
    /// `true`, wenn das Bild in der Stream-Werbung (OBS) erscheinen darf.
    pub in_stream: bool,
    /// Hintergrundfarbe `#rrggbb` des Leerlauf-Vollbilds hinter diesem Bild
    /// (Spec `werbung-hintergrund-und-feld`). Vorgabe: Schwarz.
    pub bg: String,
    /// Feldbezeichnung über der Werbung zeigen?
    pub show_court: bool,
}

/// Ein Feld des Cloud-Ansage-Zustands in die Form für den Slave bringen.
///
/// Rein und ohne `State`, damit prüfbar bleibt, **was** die ferne Halle zu
/// hören bekommt — der Weg dorthin ist lang (Host → Relay → Slave) und die
/// Namen fallen unterwegs leicht unter den Tisch.
fn brief_namen(v: &[relay_proto::PlayerBrief]) -> Vec<String> {
    v.iter().map(|p| p.name.clone()).collect()
}

fn brief_nationen(v: &[relay_proto::PlayerBrief]) -> Vec<String> {
    v.iter()
        .map(|p| p.nationality.clone().unwrap_or_default())
        .collect()
}

fn cloud_announce_court(c: relay_proto::AnnounceCourt) -> Option<CloudAnnounceCourt> {
    let m = c.match_brief?;
    // Anzeige-Label ist bei Mehr-Hallen "{Halle} · {Feld}" – fürs Ansagen nur
    // den Feldteil verwenden.
    let court = c.label.rsplit(" · ").next().unwrap_or(&c.label).to_string();
    Some(CloudAnnounceCourt {
        court_id: c.court_id,
        court,
        discipline: m.discipline.clone(),
        class_label: m.class_label.clone(),
        team1: brief_namen(&m.team_a),
        team2: brief_namen(&m.team_b),
        team1_nationalities: brief_nationen(&m.team_a),
        team2_nationalities: brief_nationen(&m.team_b),
        match_id: m.match_id,
        scorekeeper: m.scorekeeper.clone(),
        scorekeeper_assigned: m.scorekeeper_assigned,
        // Schiedsrichter und Aufschlagrichter reisen im `MatchBrief` längst
        // mit (der Host füllt sie in `match_brief`, der Relay reicht sie
        // unverändert durch) — hier fielen sie bisher heraus, und deshalb
        // konnte die ferne Halle sie nicht ansagen.
        sr: m.sr_names.clone(),
        ar: m.ar_names.clone(),
    })
}

/// Server-Adresse + Felder-Übersicht für die Tablet-Seite der Oberfläche.
#[derive(Serialize)]
pub struct TabletInfo {
    /// LAN-Adresse `<ip>:<port>` des Tablet-Servers – gesetzt, sobald der
    /// LAN-Pfad aktiv ist (`Lan` oder `LanAndCloud`), sonst leer.
    pub server_host: String,
    /// Verschlüsselte LAN-Adresse `<ip>:<tls-port>` (ADR 0047) – gesetzt,
    /// sobald LAN **und** TLS aktiv sind, sonst leer.
    ///
    /// Bewusst die **IP** und nicht der mDNS-Name: Chrome unter Android löst
    /// `.local` vielerorts nicht auf — und das sind genau die Geräte, für die
    /// der verschlüsselte Weg gebaut wurde (nur sie melden ihren Akkustand).
    #[serde(default)]
    pub server_host_tls: String,
    /// Verbindungsart: `"lan"`, `"cloud"` oder `"lan+cloud"`.
    pub mode: String,
    /// Öffentliche Relay-Basis-URL (`https://<badhub-host>/bts-relay/<install_id>`;
    /// der Host folgt dem gewählten System, siehe `crate::badhub_host`)
    /// – gesetzt, sobald der Cloud-Pfad aktiv ist (`Cloud` oder
    /// `LanAndCloud`), sonst leer.
    pub relay_base: String,
    /// Ist der LAN-Pfad aktiv? Im Doppelmodus zeigt die Oberfläche LAN- und
    /// Cloud-Adresse parallel.
    pub lan_enabled: bool,
    /// Ist der Cloud-Pfad aktiv?
    pub cloud_enabled: bool,
    /// Alle Courts mit aktuellem Match, Live-Stand und Tablet-Status.
    pub courts: Vec<crate::tablet::state::CourtOverview>,
    /// Hinweis zur Cloud-Verbindung fürs Dashboard — gesetzt, wenn der
    /// Relay diesen PC seit über 30 s abweist, weil ein anderer PC dasselbe
    /// Turnier hält (Spec relay-haerten, PR 9).
    pub cloud_hinweis: Option<String>,
    /// Hinweis zum LAN-Server — gesetzt, wenn der Tablet-Port sich nicht
    /// öffnen ließ, obwohl die Übertragung läuft.
    pub lan_hinweis: Option<String>,
}

/// Liefert Verbindungsart, Tablet-Adressen-Basis und die Felder-Übersicht.
#[tauri::command]
pub fn tablet_overview(state: State<'_, AppState>) -> TabletInfo {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    let lan_enabled = config.connection_mode.lan_enabled();
    let cloud_enabled = config.connection_mode.cloud_enabled();
    // LAN- und Cloud-Adresse werden unabhängig befüllt: im Doppelmodus
    // sind beide gesetzt, im reinen Modus genau eine – wie bisher.
    let server_host = if lan_enabled {
        crate::tablet::server::lan_host()
    } else {
        String::new()
    };
    // Den TATSÄCHLICH belegten Port nehmen, nicht den gewünschten: Ist 443
    // besetzt, lauscht der Server auf 8443, und ein QR-Code aus der Config
    // zeigte auf einen toten Port. `0` heißt „TLS läuft (noch) nicht".
    let tls_port_aktiv = crate::tablet::server::tls_port_aktiv();
    let server_host_tls = if lan_enabled && config.tls.enabled && tls_port_aktiv != 0 {
        crate::tablet::server::lan_host_tls(tls_port_aktiv)
    } else {
        String::new()
    };
    let relay_base = if cloud_enabled {
        format!(
            "{}/{}",
            crate::badhub_host::relay_https(),
            config.install_id
        )
    } else {
        String::new()
    };
    let mode = match config.connection_mode {
        ConnectionMode::Lan => "lan",
        ConnectionMode::Cloud => "cloud",
        ConnectionMode::LanAndCloud => "lan+cloud",
    }
    .to_string();
    let mut courts = state.tablet.overview();
    // Hallen-Farben hier statt in `overview_from` — dort fehlt die Config.
    crate::hall_colors::paint(&mut courts, &config, &state.tablet.hall_names());
    TabletInfo {
        server_host,
        server_host_tls,
        mode,
        relay_base,
        lan_enabled,
        cloud_enabled,
        courts,
        cloud_hinweis: cloud_enabled
            .then(|| state.tablet.cloud_hinweis())
            .flatten()
            .map(str::to_string),
        lan_hinweis: state.tablet.lan_hinweis(),
    }
}

/// Liefert den aktuellen Sync-Status für das Dashboard.
#[tauri::command]
pub fn get_status(app: AppHandle, state: State<'_, AppState>) -> SyncStatus {
    kern_ankunft_melden(&app, &state);
    let status = state
        .status
        .lock()
        .expect("Status-Mutex nicht vergiftet")
        .clone();
    let schlitz = state
        .push_lage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let lage = schlitz
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    status_mit_push_lage(status, &lage, std::time::Instant::now())
}

/// Erwartetes lokales BTS-Netz (Verleih-Set): WLAN `btsaccess` bzw. Subnetz
/// `192.168.16.0/24`. Über dieses Netz erreichen LAN-Tablets und Pi-Monitore
/// den PC – Tablets im Cloud-Modus sind davon unabhängig.
const EXPECTED_SSID: &str = "btsaccess";
const BTS_SUBNET: [u8; 3] = [192, 168, 16];

/// Lokaler Netzwerk-Status des Turnier-PCs für die Kopfzeile.
#[derive(Clone, Serialize)]
pub struct WifiStatus {
    /// Hängt der PC im lokalen BTS-Netz? Wahr, wenn er im `btsaccess`-WLAN ist
    /// ODER eine lokale IPv4 im BTS-Subnetz hat (deckt das LAN-Kabel ab, wo es
    /// keine SSID gibt).
    pub bts_network: bool,
    /// Verbundenes WLAN (zur Anzeige); `None` = kein WLAN (z. B. LAN-Kabel oder
    /// fehlendes WLAN-Tool).
    pub ssid: Option<String>,
}

/// Liefert den lokalen Netzwerk-Status, damit man in der Kopfzeile auf einen
/// Blick sieht, ob der PC im **BTS-Netzwerk** hängt (über das LAN-Tablets/Pis
/// ihn erreichen). Erkennt sowohl das `btsaccess`-WLAN als auch das BTS-Subnetz
/// am LAN-Kabel.
#[tauri::command]
pub fn wifi_status() -> WifiStatus {
    // current_ssid() startet ein externes Tool (netsh/networksetup/iwgetid).
    // Hängt der WLAN-Dienst (gestörter Adapter), könnte output() unbegrenzt
    // blockieren. Deadline drum herum, damit weder ein Tauri-Worker dauerhaft
    // hängt noch die Kopfzeile auf eine Antwort wartet.
    let ssid = ssid_with_timeout(Duration::from_secs(3));
    let on_bts_ssid = ssid
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case(EXPECTED_SSID))
        .unwrap_or(false);
    WifiStatus {
        bts_network: on_bts_ssid || on_bts_subnet(),
        ssid,
    }
}

/// Hat der PC eine lokale IPv4 im BTS-Subnetz (`192.168.16.0/24`)? Prüft alle
/// Schnittstellen, also auch das LAN-Kabel – kein Prozess-Start, schnell.
fn on_bts_subnet() -> bool {
    let Ok(ifaces) = local_ip_address::list_afinet_netifas() else {
        return false;
    };
    ifaces.iter().any(|(_, ip)| match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == BTS_SUBNET[0] && o[1] == BTS_SUBNET[1] && o[2] == BTS_SUBNET[2]
        }
        _ => false,
    })
}

/// Internet-/Uplink-Status für die Kopfzeile.
#[derive(Clone, Serialize)]
pub struct InternetStatus {
    /// Ist die badhub-Cloud erreichbar? = Internet/LTE-Uplink aktiv und zugleich
    /// Voraussetzung für Cloud-Logs + Liveticker-Push.
    pub online: bool,
}

/// Kurzer HEAD auf badhub.de: hat der PC Internet (LTE-Uplink aktiv)? Jede
/// HTTP-Antwort – auch 4xx/Cloudflare-Challenge – zählt als „online"; nur ein
/// Verbindungs-/Timeout-Fehler ist „offline". 5-s-Deadline, damit die Kopfzeile
/// nicht hängt. Carrier-Name (z. B. Vodafone) ist vom PC aus nicht ermittelbar.
#[tauri::command]
pub async fn internet_status() -> InternetStatus {
    let online = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(c) => c
            .head(format!("{}/", crate::badhub_host::basis()))
            .send()
            .await
            .is_ok(),
        Err(_) => false,
    };
    InternetStatus { online }
}

/// Ruft `current_ssid()` in einem eigenen Thread auf und gibt nach `timeout`
/// auf (dann `None`). Ein wirklich hängendes Tool blockiert so höchstens den
/// abgekoppelten Hilfsthread, nicht den Command.
fn ssid_with_timeout(timeout: Duration) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(current_ssid());
    });
    rx.recv_timeout(timeout).ok().flatten()
}

/// Parst die SSID aus der Ausgabe von `netsh wlan show interfaces`. Robust
/// gegen Lokalisierung (das Feld „SSID" bleibt in jeder Sprache so) und gegen
/// die `BSSID`-Zeile: der Schlüssel muss exakt „SSID" sein. Eigene Funktion,
/// damit das Parsing unit-testbar ist.
#[cfg(any(target_os = "windows", test))]
fn parse_netsh_ssid(text: &str) -> Option<String> {
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("SSID") {
            let v = value.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn current_ssid() -> Option<String> {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: sonst blitzt bei JEDEM 15-s-Poll kurz ein cmd-Fenster
    // auf (eine aus der GUI-App gestartete Konsolenanwendung bekommt sonst ein
    // eigenes Konsolenfenster). 0x0800_0000 = CREATE_NO_WINDOW.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("netsh")
        .args(["wlan", "show", "interfaces"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    parse_netsh_ssid(&String::from_utf8_lossy(&out.stdout))
}

/// macOS (nur für die Entwicklung): SSID über `networksetup`.
#[cfg(target_os = "macos")]
fn current_ssid() -> Option<String> {
    let out = std::process::Command::new("networksetup")
        .args(["-getairportnetwork", "en0"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // Erfolg: "Current Wi-Fi Network: <ssid>"; sonst "… not associated …".
    // strip_prefix statt split_once(':'), damit SSIDs mit ':' nicht abgeschnitten
    // werden (der feste Präfix selbst enthält keinen Doppelpunkt).
    let v = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("Current Wi-Fi Network:"))?
        .trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_string())
    }
}

/// Linux (nur für die Entwicklung): SSID über `iwgetid`.
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn current_ssid() -> Option<String> {
    let out = std::process::Command::new("iwgetid")
        .arg("-r")
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Öffnet die öffentliche Live-Seite im Standard-Browser.
///
/// `display` wählt die Ansicht: `None` = Liveticker, `Some("monitor")` =
/// Hallen-Monitor, `Some("next")` = Aufruf-Anzeige.
#[tauri::command]
pub fn open_live_view(
    app: AppHandle,
    state: State<'_, AppState>,
    display: Option<String>,
) -> Result<(), String> {
    let (live_url, guid) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (cfg.badhub.live_url.clone(), cfg.tournament_uuid_kanonisch())
    };
    if live_url.trim().is_empty() {
        return Err("Für dieses Turnier ist keine Live-Seite hinterlegt.".to_string());
    }
    // Erst die GUID (Direktlink aufs Turnier, ADR 0054), dann die Ansicht.
    let mit_guid = crate::aushang::link_mit_guid(&live_url, guid.as_deref());
    let url = match display {
        Some(view) => format!("{mit_guid}&display={view}"),
        None => mit_guid,
    };
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|e| e.to_string())
}

/// Öffnet eine URL im Standardbrowser – für die Mitwirkenden-Links im
/// Über-Dialog und die Court-Übersicht-Vorschau. Erlaubt nur:
/// - saubere `https://`-URLs (externe Links, z. B. badhub-Liveticker), oder
/// - die eigene **lokale** Übersicht per `http://` auf Loopback bzw. den
///   mDNS-Namen `bts-light.local` (Vorschau am Turnier-PC).
/// Kein anderes Schema und keine Steuerzeichen/Leerzeichen → es wird kein
/// präparierter String an die OS-Shell durchgereicht.
/// - seit v0.9.304 auch den **eigenen LAN-Tablet-Server** per `http://` auf
///   genau `lan_host` (`<ip>:8088`, siehe `tablet::server::lan_host`) — die
///   Tablet-Adresse je Feld ist im Spielzettel-Panel ein Link.
#[tauri::command]
pub fn open_external(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
) -> Result<(), String> {
    // Nur den Schalter unter dem Lock lesen — `lan_host()` fragt die
    // Netzwerkschnittstellen ab und gehört nicht unter den Config-Mutex.
    let lan_an = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .connection_mode
        .lan_enabled();
    let lan_host = lan_an.then(crate::tablet::server::lan_host);
    if !open_url_erlaubt(&url, lan_host.as_deref()) {
        return Err("Nur https- oder lokale bts-light-Links sind erlaubt.".to_string());
    }
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|e| e.to_string())
}

/// Regel des Öffners, frei von Tauri: saubere `https://`, `http://` auf
/// Loopback/mDNS-Name **mit reinem Port**, oder `http://` auf genau den
/// eigenen LAN-Server (`lan_host` = `<ip>:<port>`). Der Host ist alles bis
/// zum ersten `/`; verglichen wird auf Gleichheit, nie auf Präfix — sonst
/// schickten `localhost:8088@evil.example` oder `…:8088.evil.de` den Browser
/// auf einen fremden Host.
fn open_url_erlaubt(url: &str, lan_host: Option<&str>) -> bool {
    if url.contains(|c: char| c.is_control() || c == ' ') {
        return false;
    }
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    let loopback = host.rsplit_once(':').is_some_and(|(name, port)| {
        matches!(name, "localhost" | "127.0.0.1" | "bts-light.local")
            && !port.is_empty()
            && port.bytes().all(|b| b.is_ascii_digit())
    });
    loopback || lan_host.is_some_and(|lan| !lan.is_empty() && host == lan)
}

#[cfg(test)]
mod open_url_tests {
    use super::open_url_erlaubt;

    #[test]
    fn https_und_loopback_wie_bisher() {
        assert!(open_url_erlaubt("https://badhub.de/live?t=bvbb", None));
        assert!(open_url_erlaubt(
            "http://localhost:8088/info/overview",
            None
        ));
        assert!(open_url_erlaubt("http://127.0.0.1:8088/monitor", None));
        assert!(open_url_erlaubt(
            "http://bts-light.local:8088/monitor",
            None
        ));
        assert!(!open_url_erlaubt("http://example.com/", None));
        assert!(!open_url_erlaubt("file:///C:/Windows", None));
        assert!(!open_url_erlaubt("https://badhub.de/live?t=bv bb", None));
        assert!(!open_url_erlaubt("https://badhub.de/\u{1}", None));
    }

    #[test]
    fn eigener_lan_server_nur_mit_genau_diesem_host() {
        let lan = Some("192.168.1.50:8088");
        assert!(open_url_erlaubt("http://192.168.1.50:8088/court/3", lan));
        assert!(open_url_erlaubt("http://192.168.1.50:8088", lan));
        assert!(!open_url_erlaubt(
            "http://192.168.1.50:8088.evil.de/court/3",
            lan
        ));
        assert!(!open_url_erlaubt("http://192.168.1.50:8089/court/3", lan));
        assert!(!open_url_erlaubt("http://192.168.1.51:8088/court/3", lan));
        // Ohne LAN-Server (Cloud-Modus) bleibt http auf fremde Hosts zu.
        assert!(!open_url_erlaubt("http://192.168.1.50:8088/court/3", None));
    }

    #[test]
    fn loopback_nur_mit_reinem_port_keine_userinfo_oder_suffix_tricks() {
        // `host` ist alles bis zum ersten `/` — Benutzerinfo (`@`) oder ein
        // angehängter Domain-Rest dürfen den Browser nicht auf einen fremden
        // Host schicken.
        assert!(!open_url_erlaubt(
            "http://localhost:8088@evil.example/x",
            None
        ));
        assert!(!open_url_erlaubt("http://127.0.0.1:8088.evil.de/", None));
        assert!(!open_url_erlaubt("http://bts-light.local:8088:x/", None));
        assert!(!open_url_erlaubt("http://localhost/", None));
        assert!(!open_url_erlaubt("http://localhost:/", None));
        assert!(open_url_erlaubt("http://localhost:8088", None));
        // Dasselbe für den LAN-Host: Gleichheit, keine Präfixe.
        let lan = Some("192.168.1.50:8088");
        assert!(!open_url_erlaubt(
            "http://192.168.1.50:8088@evil.example/",
            lan
        ));
    }
}

// ───────────────────────────── Walkover nach Aufgabe ──────────────────────

/// Ein Walkover-Vorschlag samt der aktuell noch offenen Kandidaten-Spiele.
#[derive(Serialize)]
pub struct WalkoverProposalView {
    pub id: String,
    pub retired_team: String,
    pub draw_name: String,
    pub created_at_ms: u64,
    pub candidates: Vec<crate::tablet::state::WalkoverCandidate>,
}

/// Liefert die offenen Walkover-Vorschläge. Vorschläge, deren Spiele
/// inzwischen alle gewertet wurden, werden dabei aufgeräumt.
#[tauri::command]
pub fn walkover_proposals(state: State<'_, AppState>) -> Vec<WalkoverProposalView> {
    let mut views = Vec::new();
    for p in state.tablet.walkover_proposals() {
        let candidates = state.tablet.walkover_candidates(p.entry_id);
        if candidates.is_empty() {
            state.tablet.remove_walkover_proposal(&p.id);
            continue;
        }
        views.push(WalkoverProposalView {
            id: p.id,
            retired_team: p.retired_team,
            draw_name: p.draw_name,
            created_at_ms: p.created_at_ms,
            candidates,
        });
    }
    views
}

/// Verwirft einen Walkover-Vorschlag, ohne ihn umzusetzen.
#[tauri::command]
pub fn dismiss_walkover(state: State<'_, AppState>, proposal_id: String) {
    state.tablet.remove_walkover_proposal(&proposal_id);
}

/// Ergebnis einer Walkover-Bestätigung.
#[derive(Serialize)]
pub struct WalkoverResult {
    /// Anzahl erfolgreich nach BTP geschriebener kampfloser Wertungen.
    pub written: i64,
    /// Fehlermeldungen der nicht geschriebenen Spiele.
    pub errors: Vec<String>,
}

/// Schreibt für die ausgewählten Spiele einen kampflosen Sieg (Walkover)
/// nach BTP: die aufgebende Mannschaft verliert, der Gegner gewinnt
/// (`ScoreStatus = 1`, keine Sätze). Der Vorschlag wird nur entfernt, wenn
/// alle Spiele geschrieben wurden – sonst bleibt er für einen erneuten
/// Versuch stehen (bereits gewertete Spiele fallen von selbst heraus).
#[tauri::command]
pub async fn confirm_walkover(
    state: State<'_, AppState>,
    proposal_id: String,
    match_ids: Vec<i64>,
) -> Result<WalkoverResult, String> {
    // Ohne Auswahl nichts tun – insbesondere den Vorschlag nicht entfernen.
    if match_ids.is_empty() {
        return Ok(WalkoverResult {
            written: 0,
            errors: Vec::new(),
        });
    }
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    // Ansage-Slave schreibt nie nach BTP (Wertungen nur am Master).
    if config.slave_mode {
        return Err("Ansage-Slave-Modus: Wertungen nur am Master-PC.".to_string());
    }
    let tablet = state.tablet.clone();

    let proposal = tablet
        .walkover_proposals()
        .into_iter()
        .find(|p| p.id == proposal_id)
        .ok_or("Der Walkover-Vorschlag ist nicht mehr vorhanden.")?;
    let candidates = tablet.walkover_candidates(proposal.entry_id);

    let mut written = 0i64;
    let mut errors = Vec::new();
    for cand in candidates
        .iter()
        .filter(|c| match_ids.contains(&c.match_id))
    {
        let update = crate::btp::proto::MatchUpdate {
            btp_match_id: cand.match_id,
            draw_id: cand.draw_id,
            planning_id: cand.planning_id,
            sets: Vec::new(),
            // Sieger ist die jeweils NICHT aufgebende Mannschaft.
            team1_won: !cand.retired_is_team1,
            // Bewusst 0 (Spec `spielzeiten-prognose`, E1): kampflos wurde
            // nicht gespielt — hier keine Dauer aus dem Zeiten-Store füllen.
            duration_mins: 0,
            netto_mins: None,
            score_status: 1, // 1 = Walkover
            // Kampflose Spiele stehen auf keinem Feld → nichts freizugeben,
            // niemand war auf dem Feld → keine Spieler-/Endzeit-Updates.
            free_court_id: None,
            player_ids: Vec::new(),
            end_ts_ms: None,
            officials: tablet.officials_for_result(cand.match_id),
            // Kampflos trägt nie eine gezählte Zahl — nur, was BTP schon hat.
            shuttles: cand.shuttles,
        };
        match crate::tablet::server::write_result_settled(&config, &tablet, &update).await {
            Ok(()) => {
                written += 1;
                // Beide Stores abschließen — bis heute tat das AUSSCHLIESSLICH
                // dieser Weg nicht, während `enter_result`, `disqualify_match`
                // und `process_result` es längst tun. Ein Spiel, das per
                // Walkover gewertet wurde, nachdem es angezählt worden war,
                // behielt so `finished = false`: Der Punktverlauf-Graph konnte
                // seinen Abweichungs-Hinweis nie zeigen, und auf dem Zettel
                // stand keine Ergebnisart. Ohne Aufzeichnung sind beide Aufrufe
                // ein No-op, es entsteht also kein Geister-Eintrag.
                tablet.timeline_store().finalize(cand.match_id, false);
                tablet.sheet_store().finalize(cand.match_id, false);
            }
            Err(e) if !crate::quelle::nachschub_moeglich(&config) => {
                // badhub: Ablehnung des Kerns, kein Nachschub (Paket L3).
                errors.push(format!("{}: {e}", cand.round_name));
            }
            Err(e) => {
                // Nachschub-Queue (A5): Der Sync-Loop reicht den Walkover
                // nach, sobald BTP wieder antwortet.
                tablet.queue_btp_retry(update.clone(), now_ms());
                errors.push(format!(
                    "{}: {e} (wird automatisch nachgereicht)",
                    cand.round_name
                ));
            }
        }
    }
    if errors.is_empty() {
        tablet.remove_walkover_proposal(&proposal_id);
    }
    Ok(WalkoverResult { written, errors })
}

#[cfg(test)]
mod walkover_finalize_tests {

    /// `confirm_walkover` schloss bis 08/2026 als EINZIGER Ergebnisweg
    /// weder Punktverlauf noch Zettel ab. Ein angezähltes Spiel, das
    /// danach per Walkover gewertet wurde, behielt `finished = false`:
    /// Der Graph konnte seinen Abweichungs-Hinweis nie zeigen, und auf
    /// dem Zettel stand keine Ergebnisart.
    ///
    /// Der Test prüft die Wirkung der Stores direkt — der Weg selbst
    /// braucht BTP und ist hier nicht aufrufbar.
    #[test]
    fn beide_stores_schliessen_ohne_aufzeichnung_nichts_an() {
        let tablet = crate::tablet::state::TabletState::default();
        // Ohne Aufzeichnung ist finalize ein No-op — es entsteht KEIN
        // Geister-Eintrag, weder hier noch beim Punktverlauf.
        tablet.timeline_store().finalize(42, false);
        tablet.sheet_store().finalize(42, false);
        assert!(tablet.timeline_store().timeline(42).is_none());
        assert!(tablet.sheet_store().sheet(42).is_none());

        // Mit Aufzeichnung schließen beide ab.
        assert!(tablet.timeline_store().apply_rally(42, 1, 1, "A", 1, 0));
        let karte = relay_proto::MatchEvent {
            id: "ff01".into(),
            seq: 1,
            set: 1,
            after_n: 1,
            score_a: 1,
            score_b: 0,
            ts_ms: 1,
            kind: relay_proto::EventKind::CardYellow,
            team: 0,
            player: 0,
            receiver_team: 1,
            receiver_player: 0,
            phase: relay_proto::Phase::Play,
            retracts: String::new(),
        };
        assert!(tablet.sheet_store().apply_event(42, karte));
        tablet.timeline_store().finalize(42, false);
        tablet.sheet_store().finalize(42, false);
        assert!(tablet.timeline_store().timeline(42).unwrap().finished);
        assert!(tablet.sheet_store().sheet(42).unwrap().finished);
    }
}

/// Die Ballzahl, die die Turnierleitung in der Desktop-App angibt: bei
/// ausgeschaltetem Zähler zählt sie nicht, über dem Deckel ist sie ein
/// Tippfehler, den die Oberfläche zeigen soll (wie im TL-Web).
fn ballzahl_der_turnierleitung(
    schalter: bool,
    shuttles: Option<u32>,
) -> Result<Option<u32>, String> {
    if !schalter {
        return Ok(None);
    }
    match shuttles {
        Some(n) if n > relay_proto::MAX_SHUTTLES => Err(format!(
            "Die Ballzahl muss zwischen 0 und {} liegen.",
            relay_proto::MAX_SHUTTLES
        )),
        andere => Ok(andere),
    }
}

#[cfg(test)]
mod ballzahl_tests {
    use super::ballzahl_der_turnierleitung as zahl;

    #[test]
    fn die_desktop_wertung_nimmt_die_ballzahl_nur_bei_schalter_und_im_bereich() {
        assert_eq!(zahl(true, Some(7)), Ok(Some(7)));
        assert_eq!(zahl(true, Some(0)), Ok(Some(0)), "0 ist eine Angabe");
        assert_eq!(zahl(true, None), Ok(None), "keine Angabe → BTP-Wert bleibt");
        assert!(zahl(true, Some(100)).is_err(), "Tippfehler wird gemeldet");
        // Schalter aus: Die Angabe zählt nicht — auch eine unsinnige nicht.
        assert_eq!(zahl(false, Some(7)), Ok(None));
        assert_eq!(zahl(false, Some(100)), Ok(None));
    }
}

/// Ergebnis eines Spiels aus der **Turnierleitung** eintragen (Plan 12,
/// Backend-Finalisierung, Tilo 20.07.: „ein Spiel aus dem Backend beenden,
/// wenn das Finalisieren vergessen wurde oder z. B. durch einen
/// Verbindungsabbruch nicht klappte"). Deckt Spiele ab, deren Ergebnis
/// über kein Tablet kam.
///
/// Reguläres Satz-Ergebnis; Kampflos/Aufgabe laufen weiter über den
/// Walkover-Flow. Dieselbe R5-Validierung wie der Tablet-Weg
/// (`derive_result`). Steht das Spiel noch auf einem Feld, wird es im
/// selben Request freigegeben und die Spieler ausgecheckt.
#[tauri::command]
pub async fn enter_result(
    state: State<'_, AppState>,
    match_id: i64,
    sets: Vec<(i64, i64)>,
    // Verbrauchte Bälle (Spec `tablet-ballzaehler`); `None` = keine Angabe,
    // dann bleibt der Wert in BTP.
    shuttles: Option<u32>,
) -> Result<(), String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if config.slave_mode {
        return Err("Ansage-Slave-Modus: Wertungen nur am Master-PC.".to_string());
    }
    let shuttles = ballzahl_der_turnierleitung(config.shuttle_counter, shuttles)?;
    let tablet = state.tablet.clone();
    let snapshot = tablet
        .snapshot_clone()
        .ok_or("Noch kein Turnier geladen.")?;
    let m = snapshot
        .matches
        .iter()
        .find(|m| m.id == match_id)
        .ok_or("Spiel nicht gefunden.")?;
    // Kernlogik (Guards, R5-Validierung, Satz-Vollständigkeit,
    // MatchUpdate-Bau) ist rein & getestet in server::build_manual_result_update.
    // Annahme: der zuletzt gepollte Snapshot ist aktuell genug — dieselbe
    // Poll-Staleness-Grundlage wie assign_court/free_court/confirm_walkover
    // (R2); der `winner.is_some()`-Guard deckt den bereits-gewertet-Fall ab.
    let end_ms = now_ms();
    // Bruttostart aus dem Zeiten-Store (Spec `spielzeiten-prognose`, E1):
    // neustartfest; on_court_since bleibt Fallback. Damit sendet auch die
    // Backend-Wertung eine echte Duration statt 0. Als Ende zählt bei
    // einer Korrektur der ursprüngliche E3-Stempel, nicht „jetzt".
    let on_court_since = tablet.brutto_start_ms(m.id, m.court_id);
    let btp_end_ms = tablet.result_end_ms(m.id, end_ms);
    let officials = tablet.officials_for_result(m.id);
    let update = crate::tablet::server::build_manual_result_update_opt(
        m,
        sets,
        on_court_since,
        btp_end_ms,
        false,
        shuttles,
        officials,
    )?;
    let mid = update.btp_match_id;
    let free_court_id = update.free_court_id;
    // Spielende stempeln (E3): auch die Backend-Wertung hält den
    // Eingangszeitpunkt fest — aber als NICHT-regulär (E11): tablet-lose
    // Ergebnisse liefern keinen Messwert für die Prognose-Statistik.
    tablet
        .match_times_store()
        .stamp_finished(mid, false, end_ms);
    match crate::tablet::server::write_result_settled(&config, &tablet, &update).await {
        Ok(()) => {
            if let Some(cid) = free_court_id {
                tablet.clear_court(cid);
            }
            // Punktverlauf abschließen (Spec punktverlauf-graph): auch die
            // TL-Wertung beendet ein evtl. tablet-gezähltes Spiel — sonst
            // bliebe `finished=false` und der Abweichungs-Hinweis (AK-8)
            // könnte nie erscheinen. Ohne Aufzeichnung ein No-op.
            tablet.timeline_store().finalize(mid, false);
            // Der Zettel ebenso — sein Fuß nennt die Ergebnisart.
            tablet.sheet_store().finalize(mid, false);
            tracing::info!("Turnierleitung: Ergebnis für Match {mid} nach BTP geschrieben");
            Ok(())
        }
        Err(e) if !crate::quelle::nachschub_moeglich(&config) => Err(e),
        Err(e) => {
            // Nachschub-Queue (A5): der Sync-Loop reicht es nach.
            tablet.queue_btp_retry(update, end_ms);
            Err(format!("{e} (wird automatisch nachgereicht)"))
        }
    }
}

/// Disqualifikation aus der Turnierleitung (P3, ScoreStatus 3): das Team
/// `loser_team` (1 oder 2) wird disqualifiziert, der Gegner gewinnt. Bereits
/// gespielte `sets` bleiben erhalten (eine Disqualifikation kann mitten im
/// Spiel fallen — keine Satz-Vollständigkeitsprüfung). Gleicher BTP-Schreibweg
/// wie `enter_result` (write_result_to_btp + Nachschub-Queue bei Fehler).
#[tauri::command]
pub async fn disqualify_match(
    state: State<'_, AppState>,
    match_id: i64,
    loser_team: i64,
    sets: Vec<(i64, i64)>,
) -> Result<(), String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if config.slave_mode {
        return Err("Ansage-Slave-Modus: Wertungen nur am Master-PC.".to_string());
    }
    let tablet = state.tablet.clone();
    let snapshot = tablet
        .snapshot_clone()
        .ok_or("Noch kein Turnier geladen.")?;
    let m = snapshot
        .matches
        .iter()
        .find(|m| m.id == match_id)
        .ok_or("Spiel nicht gefunden.")?;
    let end_ms = now_ms();
    // Bruttostart/Ende aus dem Zeiten-Store (Spec `spielzeiten-prognose`,
    // E1/E3) — wie bei `enter_result`.
    let on_court_since = tablet.brutto_start_ms(m.id, m.court_id);
    let btp_end_ms = tablet.result_end_ms(m.id, end_ms);
    let officials = tablet.officials_for_result(m.id);
    let update = crate::tablet::server::build_manual_dq_update(
        m,
        loser_team,
        sets,
        on_court_since,
        btp_end_ms,
        officials,
    )?;
    let mid = update.btp_match_id;
    let free_court_id = update.free_court_id;
    // Spielende stempeln (E3/E11): Eingangszeitpunkt festhalten, aber eine
    // Disqualifikation ist kein regulärer Messwert.
    tablet
        .match_times_store()
        .stamp_finished(mid, false, end_ms);
    match crate::tablet::server::write_result_settled(&config, &tablet, &update).await {
        Ok(()) => {
            if let Some(cid) = free_court_id {
                tablet.clear_court(cid);
            }
            // Punktverlauf abschließen — DQ ist ein Sonderausgang mitten
            // im Satz (AK-13); ohne Aufzeichnung ein No-op.
            tablet.timeline_store().finalize(mid, true);
            tablet.sheet_store().finalize(mid, true);
            tracing::info!("Turnierleitung: Disqualifikation für Match {mid} nach BTP geschrieben");
            Ok(())
        }
        Err(e) if !crate::quelle::nachschub_moeglich(&config) => Err(e),
        Err(e) => {
            tablet.queue_btp_retry(update, end_ms);
            Err(format!("{e} (wird automatisch nachgereicht)"))
        }
    }
}

// ───────────────────────────── Feldvergabe (BTP-Write) ────────────────────

/// Weist ein Match einem Feld zu – schreibt die Zuweisung nach BTP
/// (`SENDUPDATE`-Courts-Block). Bidirektional: beim nächsten Poll liest
/// bts-light das Match als OnCourt auf diesem Feld zurück, und BTP zeigt es
/// ebenfalls. Wird auch genutzt, um das Feld umzubelegen.
#[tauri::command]
pub async fn assign_court(
    state: State<'_, AppState>,
    match_id: i64,
    court_id: i64,
) -> Result<(), String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    // Ansage-Slave schreibt nie nach BTP (nur der Master vergibt Felder).
    if config.slave_mode {
        return Err("Ansage-Slave-Modus: Feldvergabe nur am Master-PC.".to_string());
    }
    // Disziplin/Klasse→Halle-Regel: manuelle Vergabe in eine nicht erlaubte
    // Halle hart verhindern (Hard-Block, gleiche Regel wie die Auto-Vergabe).
    if let Some(snap) = state.tablet.snapshot_clone() {
        if let Some(m) = snap.matches.iter().find(|m| m.id == match_id) {
            let court_hall = snap.court_location_name(court_id);
            if !config.hall_allows_match(
                m.discipline.as_str(),
                &m.event_name,
                &m.draw_name,
                &court_hall,
            ) {
                let what = if m.draw_name.trim().is_empty() {
                    m.discipline.as_str().to_string()
                } else {
                    m.draw_name.trim().to_string()
                };
                let allowed = config
                    .allowed_hall_for(m.discipline.as_str(), &m.event_name, &m.draw_name)
                    .unwrap_or("");
                let here = court_hall.trim();
                return Err(format!(
                    "„{what}“ darf nur in Halle „{allowed}“ vergeben werden — dieses Feld liegt in „{}“.",
                    if here.is_empty() { "—" } else { here }
                ));
            }
        }
    }
    // Court→Match verknüpfen UND die Feldzuordnung am Match selbst setzen
    // (Halle+Feld erscheinen so konsistent in den BTP-Match-Eigenschaften).
    let match_courts = match state.tablet.match_planning(match_id) {
        Some((draw_id, planning_id)) => vec![crate::btp::proto::MatchCourt {
            match_id,
            draw_id,
            planning_id,
            court_id,
            // Beim Ruf aufs Feld wandert die Besetzung mit (ADR 0021) —
            // ein Request statt zwei.
            officials: state.tablet.snapshot_match(match_id).map(|m| {
                // Rotations-Zuteilung einer Rolle, die das Feld nicht will,
                // vorher lösen (ADR 0080).
                state
                    .tablet
                    .officials_store()
                    .rotation_loesen_am_feld(&m, court_id);
                state.tablet.officials_fuer_feld_write(&m)
            }),
            highlight: None,
            shuttles: state
                .tablet
                .snapshot_match(match_id)
                .map_or(0, |m| m.shuttles),
        }],
        None => Vec::new(),
    };
    crate::tablet::server::write_courts_to_btp(
        &config,
        &[crate::btp::proto::CourtAssignment {
            court_id,
            match_id: Some(match_id),
        }],
        &match_courts,
    )
    .await?;
    // Wie Auto-Vergabe und TL-Web den Anspruch vermerken, bis BTP die
    // Zuweisung bestätigt: Sonst sähe der Schiedsrichter-Abgleich im
    // nächsten Lauf noch ein Spiel ohne Feld und schriebe `CourtID 0`
    // hinterher (v0.9.349). Erst NACH dem Write, damit die Desktop-Vergabe
    // nicht an einer TL-Web-Vormerkung scheitert — sie war nie gesperrt.
    state.tablet.try_reserve_court(court_id, match_id, now_ms());
    Ok(())
}

/// Gibt ein Feld frei – löst die Court-Verknüpfung (`Court` ohne `MatchID`)
/// UND löscht die Feldzuordnung am Match selbst (`Match.CourtID = 0`), damit
/// Halle + Feld auch aus den BTP-Match-Eigenschaften verschwinden.
#[tauri::command]
pub async fn free_court(state: State<'_, AppState>, court_id: i64) -> Result<(), String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    // Ansage-Slave schreibt nie nach BTP.
    if config.slave_mode {
        return Err("Ansage-Slave-Modus: Feldvergabe nur am Master-PC.".to_string());
    }
    // Das aktuell auf dem Feld stehende Match auflösen, um dessen CourtID zu löschen.
    // Ein schon gewertetes Spiel bekommt keinen Match-Knoten: Ein Match-Write
    // ohne Ergebnis-Felder nimmt ihm in BTP den Sieger (Messung 13.11.2026).
    // Das Feld räumt der Courts-Block allein.
    let match_courts = match state
        .tablet
        .match_for_court(court_id)
        .filter(|m| m.winner.is_none())
    {
        Some(m) => vec![crate::btp::proto::MatchCourt {
            match_id: m.id,
            draw_id: m.draw_id,
            planning_id: m.planning_id,
            court_id: 0, // 0 = Feldzuordnung am Match löschen
            // Beim Freigeben die Besetzung behalten: Das Spiel ist nicht zu
            // Ende, es wird nur vom Feld genommen. Behalten heißt
            // mitschreiben — ein fehlendes Element löscht sie in BTP.
            officials: Some(state.tablet.officials_fuer_feld_write(&m)),
            highlight: None,
            shuttles: m.shuttles,
        }],
        None => Vec::new(),
    };
    crate::tablet::server::write_courts_to_btp(
        &config,
        &[crate::btp::proto::CourtAssignment {
            court_id,
            match_id: None,
        }],
        &match_courts,
    )
    .await
}

/// Feld sperren/entsperren (bts-light-seitig). Persistiert die Sperrliste in
/// die Config, damit sie einen Neustart übersteht. BTP wird NICHT geschrieben –
/// gesperrte Felder werden nur nicht (auto-)belegt und im UI rot markiert.
#[tauri::command]
pub fn set_court_locked(
    app: AppHandle,
    state: State<'_, AppState>,
    court_id: i64,
    locked: bool,
) -> Result<(), String> {
    // badhub-Turnier: Kernbefehl `feld_sperren` statt Config (Kern 0.27.0).
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if let Some(r) = crate::quelle::feld_sperren(&config, court_id, locked) {
        r?;
        if let Some(liste) = crate::quelle::badhub::gesperrte_felder_jetzt() {
            state.tablet.set_kern_sperren(liste);
        }
        return Ok(());
    }
    state.tablet.set_court_locked(court_id, locked);
    // Über den geschützten Zyklus (`mutate_config`), nicht mit einem eigenen
    // Klon-und-später-schreiben: Seit die Sperre auch aus der
    // Turnierleitungs-Oberfläche kommt (Spec `tl-web-felder-sperren`), gibt es
    // mehrere Schreiber auf dieselbe Datei. Der frühere Weg gab den Mutex vor
    // der Datei-I/O frei — genau das Lost-Update-Fenster, das
    // `mutate_config_at` bewusst schließt.
    let courts = state.tablet.locked_courts();
    let tournament = state
        .tablet
        .snapshot_clone()
        .map(|s| s.tournament_name)
        .unwrap_or_default();
    mutate_config(&app, &state, |cfg| {
        cfg.locked_courts = courts;
        // Turnierbezug mitschreiben (ADR 0044); ohne geladenes Turnier den
        // bestehenden Wert stehen lassen, statt ihn zu leeren.
        if !tournament.trim().is_empty() {
            cfg.locked_courts_tournament = tournament;
        }
        Ok(())
    })?;
    Ok(())
}

// ───────────────────────────── Spiele in Vorbereitung ─────────────────────

/// Daten zu einem bereits ausgesprochenen „in Vorbereitung"-Aufruf.
#[derive(Serialize)]
pub struct PreparationCallInfo {
    /// LocationID der Halle, für die gerufen wurde; `null` bei einem
    /// hallenunabhängigen Aufruf (Ein-Hallen-Turnier).
    pub location_id: Option<i64>,
    /// Aufgelöster Hallenname; leer, wenn ohne Halle gerufen wurde.
    pub hall: String,
    /// Zeitpunkt des Aufrufs (Unix-Millisekunden).
    pub called_at_ms: u64,
}

/// Ein eingeplantes Spiel, das „in Vorbereitung" gerufen werden kann –
/// für die Frontend-Liste auf dem „In Vorbereitung"-Tab.
#[derive(Serialize)]
pub struct PreparationCandidate {
    /// BTP-Match-ID.
    pub match_id: i64,
    /// Anzeigename, z. B. "HE G1".
    pub label: String,
    /// Disziplin als snake_case-Schlüssel (`mens_singles`, `mixed`, …;
    /// leer = unbekannt) – das Frontend lokalisiert für die Ansage selbst.
    pub discipline: String,
    /// Name der Auslosung/Klasse (BTP `draw_name`, z. B. „HE A") – für die
    /// Disziplin/Klasse→Halle-Regel (welche Felder erlaubt sind).
    pub draw_name: String,
    /// Klassen-Kürzel („A", „B", …) für die Ansage „Herreneinzel A"
    /// (leer = keins erkennbar; aus Event-/Draw-Name extrahiert).
    pub class_label: String,
    /// Runden-/Spielbezeichnung (z. B. „G1", „Finale") für die Tabellenanzeige.
    pub round_name: String,
    /// Angesetzte Spielzeit (BTP `PlannedTime`) als `YYYYMMDDHHMM`; `null` ohne.
    pub planned_time: Option<i64>,
    /// Spieler-Namen Team 1 (1 bei Einzel, 2 bei Doppel).
    pub team1: Vec<String>,
    /// Spieler-Namen Team 2.
    pub team2: Vec<String>,
    /// Nationalitäten Team 1, parallel zu `team1` (leerer String, wenn
    /// unbekannt) – Grundlage der automatischen DE/EN-Sprachwahl.
    pub team1_nationalities: Vec<String>,
    /// Nationalitäten Team 2, parallel zu `team2`.
    pub team2_nationalities: Vec<String>,
    /// Spielnummer (BTP `MatchNr`), falls vergeben.
    pub match_num: Option<i64>,
    /// Aufruf-Daten, falls das Match bereits gerufen wurde; sonst `null`.
    pub call: Option<PreparationCallInfo>,
    /// Von der automatischen Feldvergabe ausgenommen (Spec
    /// `feldvergabe-ausnahme`)? Manuelles Zuweisen bleibt davon unberührt.
    pub excluded: bool,
    /// In welche Halle das Spiel gehört (leer = unbekannt) — Grundlage der
    /// Hallen-Abschnitte in der Vorbereitungs-Liste (Spec
    /// `spielliste-manuelle-reihenfolge`).
    pub hall: String,
    /// Halle aus „Disziplinen je Halle" (leer = keine Regel), nach derselben
    /// Vorrangfolge wie die Vergabe (`AppConfig::allowed_hall_for`). Nur sie
    /// bindet auch die Vergabe von Hand; die Felderübersicht prüft damit vorab,
    /// statt die Regeln im Frontend nachzubauen.
    pub rule_hall: String,
    /// Steht dieses Spiel gerade im manuellen Präfix seiner Halle?
    pub manual: bool,
    /// Meetingpoint-Stand (Spec `meetingpoint-spielbereit`) — nur an
    /// gerufenen Spielen und bei eingeschaltetem Meetingpoint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meetingpoint: Option<relay_proto::TlMeetingpoint>,
    /// Schiedsrichter und Aufschlagrichter eines **gerufenen** Spiels
    /// (Sicht „Hand vor BTP", ADR 0080) — Marke in der Liste und Namen für
    /// den Knopf „Ansage". Leer an nicht gerufenen Spielen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sr: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ar: Vec<String>,
}

/// Rückgabe von [`preparation_candidates`]: die Kandidaten-Spiele und die
/// Hallen des Turniers (für das hallenweise Aufrufen im Frontend).
#[derive(Serialize)]
pub struct PreparationView {
    /// Eingeplante, ruf-bare Spiele – gerufene zuerst (in Aufruf-Reihenfolge,
    /// ADR 0077), dann in der Reihenfolge der Spielliste.
    pub candidates: Vec<PreparationCandidate>,
    /// Hallen des Turniers (BTP `Locations`). Ab zwei Einträgen blendet das
    /// Frontend die Hallen-Auswahl ein.
    pub locations: Vec<PreparationLocation>,
    /// Zusatz am Ende jeder Vorbereitungs-Ansage („Bitte zum Meetingpoint
    /// gehen."), nur bei eingeschaltetem Meetingpoint. Reist hier mit, weil
    /// jede Vorbereitungs-Ansage diese Sicht ohnehin liest — so spricht das
    /// Ansage-Gerät den Text des Turnier-PCs.
    pub meetingpoint_ansage: Option<crate::config::MpAnsageZusatz>,
    /// Dürfen die Gerufenen hier umsortiert werden (Spec
    /// `meetingpoint-reihenfolge`)? Nicht am Ansage-Slave — die Vergabe läuft
    /// am Master.
    pub can_reorder_called: bool,
}

/// Eine Halle des Turniers für die Frontend-Auswahl.
#[derive(Serialize)]
pub struct PreparationLocation {
    pub id: i64,
    pub name: String,
}

/// Liefert die ruf-baren Spiele und die Hallen des Turniers. Kandidaten
/// sind alle eingeplanten Matches mit zwei feststehenden Mannschaften;
/// bereits gerufene stehen vorn, danach nach Spielnummer (ohne Nummer
/// zuletzt). Reiner Lesepfad – nicht mehr ruf-bare Matches erscheinen
/// einfach nicht in der Liste, ihre Aufrufe räumt der Sync-Lauf
/// (`apply_preparation_calls` in `run_once`) auf.
/// Meetingpoint: einen Platz einer gerufenen Partie von Hand ein- oder
/// auschecken (Korrektur am Turnier-PC, Spec `meetingpoint-spielbereit`).
#[tauri::command]
pub fn meetingpoint_set(
    state: State<'_, AppState>,
    match_id: i64,
    platz: relay_proto::MpPlatz,
    present: bool,
) -> Result<(), String> {
    let cfg = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    crate::tablet::meetingpoint::checkin_tl(
        &state.tablet,
        &cfg.meetingpoint,
        match_id,
        platz,
        present,
        crate::tablet::monitor::now_ms(),
    )
}

#[tauri::command]
pub fn preparation_candidates(state: State<'_, AppState>) -> PreparationView {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    preparation_candidates_for(&state.tablet, &cfg)
}

/// Kernlogik von [`preparation_candidates`] ohne den Tauri-`State`-Wrapper —
/// direkt testbar und Grundlage des Cross-Site-Regressionstests
/// (`tests/queue_order_consistency.rs`, ADR 0023): ein Vergleich gegen
/// `tl.rs::build_state` und `badhub/payload.rs::build_tset` für dieselben
/// Testdaten. `pub`, damit der Integrationstest sie erreicht.
pub fn preparation_candidates_for(
    tablet: &crate::tablet::state::TabletState,
    cfg: &AppConfig,
) -> PreparationView {
    let Some(snapshot) = tablet.snapshot_clone() else {
        return PreparationView {
            candidates: Vec::new(),
            locations: Vec::new(),
            meetingpoint_ansage: cfg.meetingpoint.ansage_zusatz(),
            can_reorder_called: !cfg.slave_mode,
        };
    };
    let calls = tablet.preparation_calls();
    let manual_halls = tablet.manual_halls();
    let auto_halls = tablet.auto_hall_store().halls();
    let mp_stand: std::collections::HashMap<i64, relay_proto::TlMeetingpoint> =
        if cfg.meetingpoint.enabled {
            crate::tablet::meetingpoint::bewertungen(tablet, &snapshot, &cfg.meetingpoint)
                .iter()
                .map(|(c, sr, b)| {
                    (
                        c.match_id,
                        crate::tablet::meetingpoint::tl_meetingpoint(c, sr, b),
                    )
                })
                .collect()
        } else {
            std::collections::HashMap::new()
        };

    // Erst nur Ordnungsschlüssel + Halle sammeln (Muster `tl.rs::build_state`)
    // — **derselbe** gemeinsame Helfer wie an den anderen vier Sortier-
    // Stellen, sonst zeigte diese Liste eine andere Reihenfolge als TL-Web.
    let mut ordered: Vec<(
        crate::tablet::assign::ManualOrderSortKey,
        &crate::btp::model::BtpMatch,
        String,
    )> = snapshot
        .matches
        .iter()
        .filter(|m| m.status == crate::btp::model::MatchStatus::Scheduled)
        // Nur echte Paarungen – beide Mannschaften müssen feststehen.
        .filter(|m| !m.team1.is_empty() && !m.team2.is_empty())
        .map(|m| {
            let call = calls.iter().find(|c| c.match_id == m.id);
            let manual_hall = manual_halls.get(&m.id).map(String::as_str);
            let called_hall = call.and_then(|c| c.location_id).and_then(|lid| {
                snapshot
                    .locations
                    .iter()
                    .find(|l| l.id == lid)
                    .map(|l| l.name.as_str())
            });
            let (hall, _, key) = crate::tablet::assign::resolve_and_sort_key(
                cfg,
                &snapshot,
                m,
                manual_hall,
                called_hall,
                auto_halls.get(&m.id).map(String::as_str),
                calls.iter().position(|c| c.match_id == m.id),
                tablet.queue_order_store(),
            );
            (key, m, hall)
        })
        .collect();
    ordered.sort_by_key(|(key, _, _)| *key);

    let candidates: Vec<PreparationCandidate> = ordered
        .into_iter()
        .map(|(_, m, hall)| {
            let call = calls.iter().find(|c| c.match_id == m.id).map(|c| {
                let call_hall = c.location_id.and_then(|lid| {
                    snapshot
                        .locations
                        .iter()
                        .find(|l| l.id == lid)
                        .map(|l| l.name.clone())
                });
                PreparationCallInfo {
                    location_id: c.location_id,
                    hall: call_hall.unwrap_or_default(),
                    called_at_ms: c.called_at_ms,
                }
            });
            let manual = tablet.queue_order_store().rank(m.id).is_some();
            let (sr, ar) = if call.is_some() {
                crate::tablet::meetingpoint::besetzung_namen(tablet, &snapshot, m.id)
            } else {
                (Vec::new(), Vec::new())
            };
            PreparationCandidate {
                match_id: m.id,
                label: format!("{} {}", m.draw_name, m.round_name)
                    .trim()
                    .to_string(),
                discipline: m.discipline.as_str().to_string(),
                draw_name: m.draw_name.clone(),
                class_label: m.class_label.clone(),
                round_name: m.round_name.clone(),
                planned_time: m.planned_time,
                team1: m.team1.iter().map(|p| p.name.clone()).collect(),
                team2: m.team2.iter().map(|p| p.name.clone()).collect(),
                team1_nationalities: m
                    .team1
                    .iter()
                    .map(|p| p.nationality.clone().unwrap_or_default())
                    .collect(),
                team2_nationalities: m
                    .team2
                    .iter()
                    .map(|p| p.nationality.clone().unwrap_or_default())
                    .collect(),
                match_num: m.match_num,
                call,
                meetingpoint: mp_stand.get(&m.id).cloned(),
                excluded: tablet.auto_assign_excluded(m.id),
                hall,
                rule_hall: cfg
                    .allowed_hall_for(m.discipline.as_str(), &m.event_name, &m.draw_name)
                    .map(|h| crate::tablet::assign::canonical_hall(&snapshot, h))
                    .unwrap_or_default(),
                manual,
                sr,
                ar,
            }
        })
        .collect();

    let locations = snapshot
        .locations
        .iter()
        .map(|l| PreparationLocation {
            id: l.id,
            name: l.name.clone(),
        })
        .collect();

    PreparationView {
        candidates,
        locations,
        meetingpoint_ansage: cfg.meetingpoint.ansage_zusatz(),
        can_reorder_called: !cfg.slave_mode,
    }
}

/// Eine Auslosung/Klasse des Turniers für die Disziplin/Klasse→Halle-Einstellung.
#[derive(Serialize)]
pub struct DrawInfo {
    /// Disziplin als snake_case-Schlüssel (`mens_singles` …) = Kategorie.
    pub discipline: String,
    /// Konkurrenz (BTP-Event, z. B. „HD-A"); leer, wenn unbekannt.
    pub event_name: String,
    /// Name der Auslosung/Klasse (BTP `draw_name`, z. B. „HE A").
    pub draw_name: String,
}

/// Liefert die im Turnier vorkommenden Auslosungen (Disziplin + `draw_name`),
/// dedupliziert – Grundlage der Disziplin/Klasse→Halle-Einstellung im Frontend.
#[tauri::command]
pub fn tournament_draws(state: State<'_, AppState>) -> Vec<DrawInfo> {
    let Some(snapshot) = state.tablet.snapshot_clone() else {
        return Vec::new();
    };
    let mut seen: std::collections::HashSet<(String, String, String)> =
        std::collections::HashSet::new();
    let mut out: Vec<DrawInfo> = Vec::new();
    for m in &snapshot.matches {
        let disc = m.discipline.as_str().to_string();
        let event = m.event_name.trim().to_string();
        let draw = m.draw_name.trim().to_string();
        if seen.insert((disc.clone(), event.clone(), draw.clone())) {
            out.push(DrawInfo {
                discipline: disc,
                event_name: event,
                draw_name: draw,
            });
        }
    }
    // Stabil nach Disziplin, Konkurrenz, Auslosung sortieren.
    out.sort_by(|a, b| {
        a.discipline
            .cmp(&b.discipline)
            .then(a.event_name.cmp(&b.event_name))
            .then(a.draw_name.cmp(&b.draw_name))
    });
    out
}

/// Turnier-Kennzahlen fürs Dashboard (Startseite). Aus dem aktuellen
/// BTP-Snapshot abgeleitet; `None`, solange noch kein Snapshot vorliegt
/// (Liveticker nicht gestartet bzw. erste Antwort steht noch aus).
#[derive(Serialize)]
pub struct TournamentStats {
    /// Turniername (BTP-Setting 1001).
    pub tournament_name: String,
    /// Anzahl Konkurrenzen = eindeutige Auslosungen (Disziplin + `draw_name`).
    pub n_disciplines: usize,
    /// Anzahl eindeutiger Spieler (über alle Paarungen, nach Name dedupliziert).
    pub n_players: usize,
    /// Spiele gesamt.
    pub matches_total: usize,
    /// Abgeschlossene Spiele (Sieger steht fest).
    pub matches_finished: usize,
    /// Laufende Spiele (einem Feld zugewiesen, noch ohne Sieger).
    pub matches_running: usize,
    /// Anzahl Felder (alle Courts des Turniers).
    pub n_courts: usize,
    /// Hallen-Namen (BTP `Locations`), alphabetisch.
    pub halls: Vec<String>,
}

/// Liefert die Turnier-Kennzahlen fürs Dashboard aus dem aktuellen Snapshot.
#[tauri::command]
pub fn tournament_stats(state: State<'_, AppState>) -> Option<TournamentStats> {
    let snapshot = state.tablet.snapshot_clone()?;
    let mut draws: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut players: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut finished = 0usize;
    let mut running = 0usize;
    for m in &snapshot.matches {
        draws.insert((
            m.discipline.as_str().to_string(),
            m.draw_name.trim().to_string(),
        ));
        for p in m.team1.iter().chain(m.team2.iter()) {
            let name = p.name.trim();
            if !name.is_empty() {
                players.insert(name.to_string());
            }
        }
        if m.winner.is_some() {
            finished += 1;
        } else if m.court_id.is_some() {
            running += 1;
        }
    }
    let mut halls: Vec<String> = snapshot
        .locations
        .iter()
        .map(|l| l.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    halls.sort_by_key(|a| a.to_lowercase());
    halls.dedup();
    Some(TournamentStats {
        tournament_name: snapshot.tournament_name.clone(),
        n_disciplines: draws.len(),
        n_players: players.len(),
        matches_total: snapshot.matches.len(),
        matches_finished: finished,
        matches_running: running,
        // court_infos = Felder mit echter CourtID (strukturiert); courts wäre
        // die Namensliste – beide zählen dieselben physischen Felder.
        n_courts: snapshot.court_infos.len(),
        halls,
    })
}

/// Eine Zeile der „Abgeschlossene Spiele"-Tabelle (Spielübersicht).
#[derive(Serialize)]
pub struct FinishedMatchRow {
    pub match_id: i64,
    /// Auslosung/Klasse (z. B. „HE A").
    pub draw_name: String,
    /// Runde (z. B. „Finale", „G1").
    pub round_name: String,
    pub match_num: Option<i64>,
    /// Angesetzte Spielzeit (`YYYYMMDDHHMM`), `null` ohne Ansetzung.
    pub planned_time: Option<i64>,
    pub team1: Vec<String>,
    pub team2: Vec<String>,
    /// Sieger-Team (1 oder 2).
    pub winner: u8,
    /// Satz-Ergebnisse als (Team1, Team2)-Paare, z. B. [[15,9],[11,15],[14,16]].
    pub sets: Vec<(i64, i64)>,
    /// Art der Entscheidung: `normal` · `walkover` · `retired` · `disqualified`.
    pub result: String,
    /// Feldname, auf dem gespielt wurde (leer, falls nicht zugewiesen).
    pub court: String,
    /// Halle (BTP-Location-Name; leer bei Ein-Hallen-Turnieren).
    pub location: String,
    /// Zeitpunkt der Beendigung (Unix-ms) – für die Sortierung (neueste zuerst).
    pub finished_at: Option<u64>,
    /// Gibt es einen Punktverlauf zum Anzeigen (Spec punktverlauf-graph)?
    /// Papier-Ergebnisse haben keinen — die Tabelle bietet den Graph-Klick
    /// dann gar nicht erst an.
    pub has_timeline: bool,
}

/// Schiedsrichterzettel als fertiges HTML (Spec
/// `schiedsrichterzettel-druck`, ADR 0039).
///
/// S-R1: Der Desktop holt ihn **ausschließlich** hierüber — kein `fetch`
/// aus React auf `127.0.0.1:8088`, das bräche zusätzlich den
/// Cloud-Only-Betrieb. Mehrere Kennungen ergeben einen Stapeldruck.
/// `None` = zu keinem der Spiele liegt eine Aufzeichnung vor.
#[tauri::command]
pub fn match_scoresheet_html(
    state: State<'_, AppState>,
    match_ids: Vec<i64>,
    vorab: Option<bool>,
) -> Option<String> {
    let config = state.config.lock().ok()?.clone();
    let logo = crate::tablet::scoresheet::logo_data_uri(&config.tournament_logo);
    let modus = if vorab.unwrap_or(false) {
        crate::tablet::scoresheet::Modus::Vorab
    } else {
        crate::tablet::scoresheet::Modus::Normal
    };
    crate::tablet::scoresheet::html_fuer(&state.tablet, logo.as_deref(), modus, &match_ids)
}

/// Aushang mit den beiden QR-Codes als fertiges HTML (`docs/aushang.md`).
///
/// Wie beim Schiedsrichterzettel baut der Kern das Dokument und das
/// Frontend zeigt/druckt es (S-R1, ADR 0039). Turniername und Logo kommen
/// aus dem laufenden Turnier bzw. den Einstellungen, beide Adressen aus der
/// öffentlichen Live-Seite.
///
/// Der Fehlerfall ist absichtlich sprechend statt `None`: Fehlt die
/// Live-Seite, kann die Turnierleitung das selbst nachtragen — dafür muss
/// sie den Grund lesen können.
#[tauri::command]
pub fn aushang_html(state: State<'_, AppState>) -> Result<String, String> {
    let config = state
        .config
        .lock()
        .map_err(|_| "Die Einstellungen sind gerade belegt.".to_string())?
        .clone();
    let logo = crate::tablet::scoresheet::logo_data_uri(&config.tournament_logo);
    let turnier = state
        .tablet
        .snapshot_clone()
        .map(|s| s.tournament_name)
        .unwrap_or_default();
    let eingetragen = config.badhub.live_url.trim();
    let guid = config.tournament_uuid_kanonisch();
    let daten = crate::aushang::daten_aus(&config.badhub.live_url, &turnier, logo, guid.as_deref())
        .ok_or_else(|| {
            // „Leer" und „steht da, taugt aber nicht" brauchen verschiedene
            // Hinweise: Sonst sucht die Turnierleitung nach einem Feld, das
            // ausgefüllt vor ihr steht.
            if eingetragen.is_empty() {
                "Für den Aushang fehlt die Live-Seite. Trage sie in den Einstellungen unter \
                 „1 · Liveticker-Ziel“ → „Live-Seite (URL)“ ein, z. B. \
                 https://badhub.de/live?t=bvbb."
                    .to_string()
            } else {
                format!(
                    "Die eingetragene Live-Seite lässt sich nicht auswerten: „{}“. Erwartet wird \
                     eine vollständige Adresse mit https:// und Verbandskürzel, z. B. \
                     https://badhub.de/live?t=bvbb. Zu ändern in den Einstellungen unter \
                     „1 · Liveticker-Ziel“.",
                    // Gekürzt: Die Meldung soll ins Fenster passen, nicht die
                    // ganze Fehleingabe spiegeln.
                    eingetragen.chars().take(60).collect::<String>()
                )
            }
        })?;
    crate::aushang::render_html(&daten)
}

/// Die im System eingerichteten Drucker — für die Auswahl in den
/// Einstellungen (Spec `schiedsrichterzettel-autodruck`, ADR 0042).
///
/// Der leere Eintrag („Windows-Standarddrucker") steht **nicht** in dieser
/// Liste; die Oberfläche bietet ihn als eigene Zeile an. So bleibt die
/// Bedeutung eindeutig: leerer Name in der Konfiguration = Standarddrucker,
/// auch wenn sich der später ändert.
#[tauri::command]
pub fn printer_list() -> Vec<String> {
    crate::print::drucker_liste()
}

/// Zettel **still** an den eingestellten Drucker geben — ohne Dialog.
///
/// Das ist derselbe Weg, den der Autodruck später von selbst geht; hier
/// ist er von Hand auslösbar, damit sich Drucker und Seitenbild prüfen
/// lassen, bevor sich jemand im Turnier darauf verlässt.
///
/// Läuft in einer eigenen Aufgabe: Der Spooler kann Sekunden brauchen, und
/// solange darf die Oberfläche nicht stehen.
#[tauri::command]
pub async fn print_scoresheet(
    state: State<'_, AppState>,
    match_ids: Vec<i64>,
    vorab: Option<bool>,
) -> Result<(), String> {
    let (logo, drucker) = {
        let config = state.config.lock().map_err(|_| "Konfiguration gesperrt")?;
        (
            crate::tablet::scoresheet::logo_data_uri(&config.tournament_logo),
            config.print.printer_name.clone(),
        )
    };
    let modus = if vorab.unwrap_or(false) {
        crate::tablet::scoresheet::Modus::Vorab
    } else {
        crate::tablet::scoresheet::Modus::Normal
    };
    let seiten =
        crate::tablet::scoresheet::seiten_fuer(&state.tablet, logo.as_deref(), modus, &match_ids)
            .ok_or_else(|| "Zu diesen Spielen gibt es kein Blatt.".to_string())?;
    let titel = format!("Schiedsrichterzettel ({} Blatt)", seiten.len());
    tokio::task::spawn_blocking(move || crate::print::drucke(&seiten, &titel, &drucker))
        .await
        .map_err(|e| format!("Druckauftrag abgebrochen: {e}"))?
        .map_err(|e| e.to_string())
}

/// Offene Warnung des Zettel-Autodrucks (Spec
/// `schiedsrichterzettel-autodruck`, E5) — `None` = alles in Ordnung.
///
/// Ein Drucker, der schweigt, darf nicht stumm scheitern: Sonst wartet die
/// Turnierleitung auf Zettel, die nie kommen. Das Dashboard fragt im
/// laufenden Takt mit.
#[tauri::command]
pub fn print_warning(state: State<'_, AppState>) -> Option<String> {
    state.tablet.print_warning()
}

/// Warnung wegklicken.
#[tauri::command]
pub fn clear_print_warning(state: State<'_, AppState>) {
    state.tablet.clear_print_warning();
}

/// Zustand der automatischen Feldvergabe für den Desktop-Hinweis
/// „Automatik pausiert".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct AutoAssignStatus {
    /// Automatik in den Einstellungen eingeschaltet.
    pub enabled: bool,
    /// Pausiert (aus dem TL-Web) — nur `true`, wenn sie auch eingeschaltet
    /// ist: Eine ausgeschaltete Automatik hat nichts fortzusetzen.
    pub paused: bool,
}

/// Kernlogik von [`auto_assign_status`], ohne Tauri-Anbindung testbar.
fn auto_assign_status_aus(cfg: &AppConfig, tablet: &TabletState) -> AutoAssignStatus {
    let enabled = cfg.auto_assign.enabled;
    AutoAssignStatus {
        enabled,
        paused: enabled && tablet.auto_assign_paused(),
    }
}

/// Ist die automatische Feldvergabe eingeschaltet und gerade pausiert?
/// Die Desktop-Oberfläche fragt im Takt mit — bis v0.9.325 sah man die im
/// TL-Web gesetzte Pause am PC gar nicht.
#[tauri::command]
pub fn auto_assign_status(state: State<'_, AppState>) -> AutoAssignStatus {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    auto_assign_status_aus(&cfg, &state.tablet)
}

/// Pausiert die automatische Feldvergabe oder setzt sie fort — derselbe
/// dauerhafte Weg wie die TL-Aktion `SetAutoAssign`
/// ([`TabletState::persist_auto_assign_pause`]: Turnierbezug, erst Datei,
/// dann Arbeitsspeicher). Damit lässt sich eine Pause auch ohne TL-Gerät
/// aufheben.
#[tauri::command]
pub fn set_auto_assign_paused(
    app: AppHandle,
    state: State<'_, AppState>,
    paused: bool,
) -> Result<(), String> {
    state.tablet.persist_auto_assign_pause(paused, |anwenden| {
        mutate_config(&app, &state, |cfg| {
            anwenden(cfg);
            Ok(())
        })
        .map(|_| ())
    })
}

/// Punktverlauf eines Matches (Spec punktverlauf-graph, R1: der Browser
/// spricht nie selbst mit dem Store). `None` = kein Verlauf aufgezeichnet
/// (Papier-Ergebnis oder Spiel vor Einführung).
#[tauri::command]
pub fn match_timeline(
    state: State<'_, AppState>,
    match_id: i64,
) -> Option<relay_proto::MatchTimeline> {
    state.tablet.timeline_store().timeline(match_id)
}

/// Abgeschlossene Spiele (mit Sieger) für die Spielübersicht-Tabelle, neueste
/// zuerst. Reiner Lesepfad aus dem aktuellen Snapshot.
#[tauri::command]
pub fn finished_matches(state: State<'_, AppState>) -> Vec<FinishedMatchRow> {
    use crate::btp::model::{MatchResult, MatchStatus};
    let Some(snapshot) = state.tablet.snapshot_clone() else {
        return Vec::new();
    };
    let mut rows: Vec<FinishedMatchRow> = snapshot
        .matches
        .iter()
        .filter(|m| m.status == MatchStatus::Finished && m.winner.is_some())
        .map(|m| FinishedMatchRow {
            match_id: m.id,
            draw_name: m.draw_name.clone(),
            round_name: m.round_name.clone(),
            match_num: m.match_num,
            planned_time: m.planned_time,
            team1: m.team1.iter().map(|p| p.name.clone()).collect(),
            team2: m.team2.iter().map(|p| p.name.clone()).collect(),
            winner: m.winner.unwrap_or(0),
            sets: m.sets.clone(),
            result: match m.result {
                MatchResult::Normal => "normal",
                MatchResult::Walkover => "walkover",
                MatchResult::Retired => "retired",
                MatchResult::Disqualified => "disqualified",
            }
            .to_string(),
            court: m.court.clone().unwrap_or_default(),
            location: m
                .court_id
                .map(|cid| snapshot.court_location_name(cid))
                .unwrap_or_default(),
            finished_at: m.finished_at,
            has_timeline: state.tablet.timeline_store().has_timeline(m.id),
        })
        .collect();
    // Neueste zuerst. `Option::cmp` würde `None` bei absteigender Sortierung
    // nach OBEN ziehen (z. B. Walkover ohne Zeitstempel) — daher mit
    // `unwrap_or(0)` explizit ans Ende statt an den Anfang.
    rows.sort_by(|a, b| {
        b.finished_at
            .unwrap_or(0)
            .cmp(&a.finished_at.unwrap_or(0))
            .then(b.match_num.unwrap_or(0).cmp(&a.match_num.unwrap_or(0)))
            .then(b.match_id.cmp(&a.match_id))
    });
    rows
}

// ─── Ansage-Seite im Browser (Spec `ansage-im-browser`, E1) ──────────────

/// Höchstzahl Sprech-Abschnitte eines Eintrags und deren Länge — die
/// Oberfläche baut selten mehr als ein Dutzend kurze Abschnitte.
const MAX_ANSAGE_SEGMENTE: usize = 32;
const MAX_ANSAGE_SEGMENT_LEN: usize = 1000;
/// Obergrenze des SSML einer Ansage (Namen, IPA, Stimme).
const MAX_ANSAGE_SSML_LEN: usize = 16 * 1024;

/// Erzeugt dieser Rechner Ansagen für Seiten? Schalter an und kein Slave
/// (ein Slave hat ohnehin keinen Tablet-Server).
fn ansage_seiten_an(cfg: &AppConfig) -> bool {
    cfg.announce.page_audio && !cfg.slave_mode
}

/// Vertoner (Desktop-Oberfläche): beansprucht die TL-Aufträge und Freitexte,
/// die noch keiner bekommen hat und deren Halle gerade eine Seite hört. Der
/// Abruf ist zugleich das Lebenszeichen des Vertoners — zählt aber **nicht**
/// als Ansage-Gerät.
#[tauri::command]
pub fn ansage_offene_quellen(state: State<'_, AppState>) -> crate::tablet::ansage::OffeneQuellen {
    let an = ansage_seiten_an(&state.config.lock().expect("Config-Mutex nicht vergiftet"));
    if !an {
        return Default::default();
    }
    let now = now_ms();
    state.tablet.ansage().vertoner_lebt(now);
    state.tablet.ansage_quellen_beanspruchen(now)
}

/// Eine fertig gebaute Ansage, die die Oberfläche zum Vertonen übergibt.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnsageAuftrag {
    pub art: relay_proto::AnsageArt,
    #[serde(default)]
    pub hall: String,
    #[serde(default)]
    pub court_id: Option<i64>,
    #[serde(default)]
    pub match_id: Option<i64>,
    #[serde(default)]
    pub gong: Option<relay_proto::AnsageGong>,
    pub lang: String,
    pub rate: f32,
    #[serde(default)]
    pub segmente: Vec<String>,
    /// Azure-SSML; fehlt, wenn Azure aus ist.
    #[serde(default)]
    pub ssml: Option<String>,
}

/// Kappt Sprech-Abschnitte auf die gemeinsamen Grenzen (Länge je
/// Abschnitt, Anzahl) und wirft leere weg — geteilt von den Ansage-Seiten
/// (`ansage_entwurf_aus`) und der Windows-Stimme im Kern
/// (`ansage_stimme_spielen`).
fn ansage_segmente_kappen(segmente: Vec<String>) -> Vec<String> {
    segmente
        .into_iter()
        .map(|s| {
            s.trim()
                .chars()
                .take(MAX_ANSAGE_SEGMENT_LEN)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .take(MAX_ANSAGE_SEGMENTE)
        .collect()
}

/// Prüft und kappt einen Auftrag. `None` = verwerfen.
type AnsageEntwurfMitSsml = (crate::tablet::ansage::AnsageEntwurf, Option<String>);

fn ansage_entwurf_aus(a: AnsageAuftrag) -> Option<AnsageEntwurfMitSsml> {
    if matches!(a.art, relay_proto::AnsageArt::Unbekannt) {
        return None;
    }
    let segmente = ansage_segmente_kappen(a.segmente);
    if segmente.is_empty() {
        return None;
    }
    let lang = if a.lang == "en" { "en" } else { "de" }.to_string();
    // Dieselben Grenzen wie `clampRate` im Frontend.
    let rate = if a.rate.is_finite() {
        a.rate.clamp(0.5, 1.5)
    } else {
        0.8
    };
    let ssml = a
        .ssml
        .filter(|s| !s.trim().is_empty() && s.len() <= MAX_ANSAGE_SSML_LEN);
    Some((
        crate::tablet::ansage::AnsageEntwurf {
            hall: a.hall,
            art: a.art,
            court_id: a.court_id,
            match_id: a.match_id,
            gong: a.gong,
            lang,
            rate,
            segmente,
        },
        ssml,
    ))
}

/// Vertont eine Ansage für die Seiten und legt sie ab. Liefert die Nummer
/// des Eintrags oder `None`, wenn nichts abgelegt wurde (Schalter aus, Slave,
/// niemand hört in der Halle zu, leerer Text).
///
/// **Ohne Zuhörer kein Azure-Aufruf** (Kriterium 7). Scheitert Azure, geht
/// der Eintrag ohne Audio raus — die Seite spricht dann die Segmente.
#[tauri::command]
pub async fn ansage_vertonen(
    app: AppHandle,
    state: State<'_, AppState>,
    auftrag: AnsageAuftrag,
) -> Result<Option<u64>, String> {
    let cfg = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if !ansage_seiten_an(&cfg) {
        return Ok(None);
    }
    let Some((entwurf, ssml)) = ansage_entwurf_aus(auftrag) else {
        return Ok(None);
    };
    if !state.tablet.ansage().hat_seite(&entwurf.hall, now_ms()) {
        return Ok(None);
    }
    // Nur die eigene Config: Der Vertoner läuft nie am Slave, geerbte
    // Zugangsdaten spielen hier keine Rolle.
    let audio = match (ssml, tts_ziel_lokal(&cfg.azure_tts)) {
        (Some(ssml), Some(ziel)) => {
            seiten_cloud_audio(&app, &state, &ziel, &ssml, cfg.azure_tts.teile).await
        }
        _ => None,
    };
    // Ohne Azure (oder wenn Azure scheitert) die Windows-Stimme des PCs
    // (OneCore, ADR 0066) — sonst sprächen die Seiten mit der Stimme des
    // Geräts, und ein Pi hat oft gar keine. Reihenfolge Azure → OneCore →
    // nur Text (E3-Kriterien 24–26).
    let audio = match audio {
        Some(a) => Some(a),
        None => seiten_windows_stimme(&entwurf, &cfg.announce).await,
    };
    Ok(Some(state.tablet.ansage().ablegen(
        entwurf,
        audio,
        now_ms(),
    )))
}

/// Cloud-Audio einer Seiten-Ansage: erst aus dem Arbeitsspeicher-Cache (E9),
/// sonst neu vertont **ohne** Plattencache (Audio mit Namen nie auf die
/// Platte, Spec `ansage-im-browser` Kriterium 10). Beides wird gezählt (E8).
async fn seiten_cloud_audio(
    app: &AppHandle,
    state: &State<'_, AppState>,
    ziel: &TtsZiel,
    ssml: &str,
    teilen: bool,
) -> Option<(String, Vec<u8>)> {
    let app_dir = app.path().app_data_dir().ok();
    // Spec `ansage-in-teilen`: Teile nur im Arbeitsspeicher (T5, Kriterium 5).
    let (erg, pruefer) = vertonen_mit_netzlage(
        ziel,
        &state.netzlage,
        Auftrag {
            ssml,
            teilen,
            cache: TeileCache::Ram(&state.seiten_cache),
            weg: "seite",
            app_dir: app_dir.as_deref(),
        },
    )
    .await;
    if pruefer {
        netzlage_pruefer_starten(state.netzlage.clone());
    }
    match erg {
        Ok(e) => Some((e.mime, e.bytes)),
        Err(f) => {
            tracing::warn!(
                kennwort = f.kennwort,
                "Ansage-Seite: Cloud-Vertonung gescheitert, Eintrag ohne Audio: {f}"
            );
            None
        }
    }
}

/// Gespeicherte Stimme für die Sprache der Ansage (`voice_de`/`voice_en`).
fn seiten_stimme(lang: &str, announce: &crate::config::AnnounceConfig) -> String {
    if lang == "en" {
        announce.voice_en.clone()
    } else {
        announce.voice_de.clone()
    }
}

/// Vertont eine Seiten-Ansage mit der Windows-Stimme als WAV. `None`, wenn
/// es keine Stimme der Sprache gibt, unter Linux oder bei einem Fehler —
/// die Seite zeigt dann nur den Text bzw. spricht selbst.
async fn seiten_windows_stimme(
    entwurf: &crate::tablet::ansage::AnsageEntwurf,
    announce: &crate::config::AnnounceConfig,
) -> Option<(String, Vec<u8>)> {
    let ergebnis = crate::ansage_ton::stimme_pcm(
        entwurf.segmente.clone(),
        entwurf.lang.clone(),
        seiten_stimme(&entwurf.lang, announce),
        f64::from(entwurf.rate),
    )
    .await;
    match ergebnis {
        Ok((samples, rate)) => Some((
            "audio/wav".to_string(),
            crate::ansage_ton::pcm::wav_schreiben(&samples, rate),
        )),
        Err(crate::ansage_ton::TonFehler::NichtUnterstuetzt) => None,
        Err(e) => {
            tracing::warn!(
                fehler = e.code(),
                "Ansage-Seite: Windows-Stimme gescheitert, Eintrag ohne Audio"
            );
            None
        }
    }
}

// ─── Ansage-Ton aus dem Kern (Spec `ansage-ausgabegeraet`, ADR 0065/0066) ──

/// Größter Raw-IPC-Body für `ansage_pcm_spielen`: 60 s Mono-PCM16 bei
/// 48 kHz sind 5,5 MiB; 8 MiB lassen Luft und deckeln einen Missbrauch.
const MAX_ANSAGE_PCM_BYTES: usize = 8 * 1024 * 1024;
/// Erlaubte Abtastraten des WebViews (Gong 48 kHz, Azure 24 kHz).
const ANSAGE_PCM_RATEN: std::ops::RangeInclusive<u32> = 8000..=96000;

/// Prüft die Kopfzeilen und die Länge eines PCM-Auftrags, bevor ein Byte
/// angefasst wird (Spec, Kriterium 13). Rein, damit testbar.
fn pcm_auftrag_pruefen(
    rate_header: Option<&str>,
    art_header: Option<&str>,
    len: usize,
) -> Result<(u32, crate::ansage_ton::Art), crate::ansage_ton::TonFehler> {
    use crate::ansage_ton::{pcm, Art, TonFehler};
    let rate: u32 = rate_header
        .and_then(|r| r.trim().parse().ok())
        .ok_or_else(|| TonFehler::Ungueltig("x-rate fehlt oder ist keine Zahl".to_string()))?;
    if !ANSAGE_PCM_RATEN.contains(&rate) {
        return Err(TonFehler::Ungueltig(format!(
            "x-rate {rate} außerhalb 8000–96000"
        )));
    }
    let art = match art_header.map(str::trim) {
        None | Some("") | Some("sprache") => Art::Sprache,
        Some("gong") => Art::Gong,
        Some(_) => return Err(TonFehler::Ungueltig("x-art unbekannt".to_string())),
    };
    if len == 0 {
        return Err(TonFehler::Ungueltig("leerer Body".to_string()));
    }
    if len > MAX_ANSAGE_PCM_BYTES {
        return Err(TonFehler::Ungueltig("Body größer als 8 MiB".to_string()));
    }
    if !len.is_multiple_of(2) {
        return Err(TonFehler::Ungueltig(
            "PCM16 braucht eine gerade Byte-Zahl".to_string(),
        ));
    }
    pcm::dauer_pruefen(len / 2, rate, pcm::MAX_SEKUNDEN)?;
    Ok((rate, art))
}

/// Spielt ein Stück Mono-PCM16 (little-endian) über den Kern und kehrt nach
/// dessen Ende zurück. Body als **Raw-IPC** (`Uint8Array`), Kopfzeilen
/// `x-rate` (Hz) und `x-art` (`gong` | `sprache`, Standard sprache).
/// Fehler als `"<code>: <Text>"` (Codes: `TonFehler::code`).
#[tauri::command]
pub async fn ansage_pcm_spielen(
    request: tauri::ipc::Request<'_>,
    state: State<'_, AppState>,
) -> Result<crate::ansage_ton::Abspielbericht, String> {
    use crate::ansage_ton::{self as ton, TonFehler};
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(
            TonFehler::Ungueltig("Body muss Raw-IPC (Uint8Array) sein".to_string()).fuer_frontend(),
        );
    };
    let kopf = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let (rate, art) = pcm_auftrag_pruefen(
        kopf("x-rate").as_deref(),
        kopf("x-art").as_deref(),
        bytes.len(),
    )
    .map_err(|e| e.fuer_frontend())?;
    let samples = ton::pcm::pcm16_aus_le_bytes(bytes).map_err(|e| e.fuer_frontend())?;
    let gewaehlt = gewaehltes_ausgabegeraet(&state);
    ton::spielen(samples, rate, art, gewaehlt)
        .await
        .map_err(|e| e.fuer_frontend())
}

/// Die gewählte Geräte-ID (`announce.output_device`), leer → `None`
/// (Windows-Standard). Rein, damit testbar.
fn ausgabegeraet_aus(announce: &crate::config::AnnounceConfig) -> Option<String> {
    let id = announce.output_device.trim();
    (!id.is_empty()).then(|| id.to_string())
}

fn gewaehltes_ausgabegeraet(state: &State<'_, AppState>) -> Option<String> {
    ausgabegeraet_aus(
        &state
            .config
            .lock()
            .expect("Config-Mutex nicht vergiftet")
            .announce,
    )
}

/// Spricht eine Ansage mit der Windows-Stimme (OneCore) über den Kern:
/// synthetisiert je Abschnitt, 300 ms Fuge, spielt alles als **ein** Stück.
/// `voice` ist die gespeicherte Wahl (Chromium-`voiceURI` oder WinRT-Name,
/// leer = Standardstimme der Sprache), `lang` „de"/„en".
#[tauri::command]
pub async fn ansage_stimme_spielen(
    state: State<'_, AppState>,
    segmente: Vec<String>,
    lang: String,
    voice: String,
    rate: f64,
) -> Result<crate::ansage_ton::Abspielbericht, String> {
    let gewaehlt = gewaehltes_ausgabegeraet(&state);
    let (abschnitte, zeichen) = (
        segmente.len(),
        segmente.iter().map(|s| s.chars().count()).sum::<usize>(),
    );
    let start = std::time::Instant::now();
    let erg = stimme_spielen_auf(segmente, lang, voice, rate, gewaehlt).await;
    // Nie der Ansagetext — nur Zahlen und feste Wörter. Damit lässt sich
    // nachsehen, ob die Ersatzstimme zu Ende gesprochen hat.
    tracing::info!(
        abschnitte,
        zeichen,
        dauer_ms = start.elapsed().as_millis() as u64,
        ausgang = match &erg {
            Ok(b) if b.abgebrochen => "abgebrochen",
            Ok(_) => "gespielt",
            Err(_) => "gescheitert",
        },
        neu_geoeffnet = erg.as_ref().map(|b| b.neu_geoeffnet).unwrap_or(0),
        "Ansage-Ton: Windows-Stimme"
    );
    erg
}

/// Kern von [`ansage_stimme_spielen`] ohne `State` — testbar.
async fn stimme_spielen_auf(
    segmente: Vec<String>,
    lang: String,
    voice: String,
    rate: f64,
    gewaehlt: Option<String>,
) -> Result<crate::ansage_ton::Abspielbericht, String> {
    use crate::ansage_ton::{self as ton, TonFehler};
    let segmente = ansage_segmente_kappen(segmente);
    if segmente.is_empty() {
        return Err(TonFehler::Ungueltig("keine Sprech-Abschnitte".to_string()).fuer_frontend());
    }
    let lang = if lang == "en" { "en" } else { "de" }.to_string();
    ton::stimme_spielen(segmente, lang, voice, rate, gewaehlt)
        .await
        .map_err(|e| e.fuer_frontend())
}

/// Bricht die laufende Ansage im Kern ab; wartende Stücke verfallen.
/// `hart` (Frist im Frontend abgelaufen) gibt zusätzlich den Audio-Thread
/// auf, damit ein hängender Treiberaufruf nicht alle folgenden Ansagen
/// verzögert.
#[tauri::command]
pub fn ansage_abbrechen(hart: Option<bool>) {
    if hart == Some(true) {
        crate::ansage_ton::abbrechen_hart();
    } else {
        crate::ansage_ton::abbrechen();
    }
}

/// Anzeige „Ausgabe: <Gerät>" bzw. „<Gerät> nicht verfügbar – Ansage läuft
/// über Windows-Standard (<Standard>)" auf der Seite Ansagen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AusgabeInfo {
    /// Läuft der Ton über den Kern? Unter Linux nicht.
    pub unterstuetzt: bool,
    /// Name des aktuellen Windows-Standardgeräts — nur für die Anzeige,
    /// nie fürs Log. `None`: kein Ausgabegerät aktiv (oder nicht
    /// unterstützt).
    pub standard: Option<String>,
    /// Gespeicherter Name des gewählten Geräts (`output_device_name`), nur
    /// wenn eins gewählt ist. `None` = Windows-Standard.
    pub gewaehlt: Option<String>,
    /// `true`, wenn nichts gewählt ist oder das gewählte Gerät gerade aktiv
    /// ist; `false` → Banner „nicht verfügbar".
    pub verfuegbar: bool,
}

#[tauri::command]
pub async fn ansage_ausgabe(state: State<'_, AppState>) -> Result<AusgabeInfo, String> {
    use crate::ansage_ton::{self as ton, TonFehler};
    // Konfiguration vor dem ersten `await` kopieren — die Sperre darf nicht
    // über die Geräteabfrage gehalten werden.
    let (gewaehlt_id, gewaehlt_name) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (
            ausgabegeraet_aus(&cfg.announce),
            cfg.announce.output_device_name.clone(),
        )
    };
    let gewaehlt = gewaehlt_id.as_ref().map(|_| gewaehlt_name);
    match ton::standard_geraet_name().await {
        // Scheitert nur der Name des Standardgeräts, bleibt die Auswahl
        // trotzdem bedienbar (Review PR 2) — sonst ließe sich eine fehlende
        // Box nicht mehr auf den Windows-Standard zurückstellen.
        ergebnis @ (Ok(_) | Err(TonFehler::Intern(_))) => {
            let standard = ergebnis.unwrap_or(None);
            let verfuegbar = match &gewaehlt_id {
                None => true,
                Some(id) => ton::geraet_verfuegbar(id).await,
            };
            Ok(AusgabeInfo {
                unterstuetzt: true,
                standard,
                gewaehlt,
                verfuegbar,
            })
        }
        // Ohne Kern-Ausgabe (Linux) gibt es keine Gerätewahl, die fehlen
        // könnte — kein Banner.
        Err(TonFehler::NichtUnterstuetzt) => Ok(AusgabeInfo {
            unterstuetzt: false,
            standard: None,
            gewaehlt,
            verfuegbar: true,
        }),
        Err(e) => Err(e.fuer_frontend()),
    }
}

/// Die aktiven Ausgabegeräte für die Auswahl „Ansage über". Namen nur für
/// die Anzeige, nie fürs Log.
#[tauri::command]
pub async fn ansage_geraete() -> Result<Vec<crate::ansage_ton::GeraetInfo>, String> {
    crate::ansage_ton::geraete()
        .await
        .map_err(|e| e.fuer_frontend())
}

/// Längste gespeicherte Geräte-ID. Windows-Endpunkt-IDs sind rund 55
/// Zeichen lang; der Deckel hält nur Unsinn aus der Konfiguration fern.
const MAX_AUSGABE_ID_LEN: usize = 512;
/// Längster gespeicherter Gerätename (nur Anzeige).
const MAX_AUSGABE_NAME_LEN: usize = 200;

/// Prüft und säubert die Gerätewahl für [`ansage_ausgabe_setzen`]. Leere
/// `id` = Windows-Standard (dann wird auch der Name geleert). Sonst muss die
/// ID mit `wasapi:` beginnen, ≤ 512 Zeichen lang und frei von Steuerzeichen
/// sein; der Name wird getrimmt, von Steuerzeichen befreit und darf danach
/// höchstens 200 Zeichen lang sein. Rein, damit testbar.
fn ausgabe_wahl_pruefen(id: &str, name: &str) -> Result<(String, String), String> {
    let ungueltig =
        |grund: &str| crate::ansage_ton::TonFehler::Ungueltig(grund.to_string()).fuer_frontend();
    let id = id.trim();
    if id.is_empty() {
        return Ok((String::new(), String::new()));
    }
    if !id.starts_with("wasapi:") {
        return Err(ungueltig("Geräte-ID muss mit „wasapi:“ beginnen"));
    }
    if id.chars().count() > MAX_AUSGABE_ID_LEN {
        return Err(ungueltig("Geräte-ID länger als 512 Zeichen"));
    }
    if id.chars().any(char::is_control) {
        return Err(ungueltig("Geräte-ID enthält Steuerzeichen"));
    }
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    if name.chars().count() > MAX_AUSGABE_NAME_LEN {
        return Err(ungueltig("Gerätename länger als 200 Zeichen"));
    }
    Ok((id.to_string(), name.to_string()))
}

/// Wählt das Ausgabegerät der Ansage (leere `id` = Windows-Standard). Eigener
/// Command statt `save_config`: Das Feld gilt je PC und ist dort über
/// `keep_host_managed_fields` gegen alte Formularstände geschützt. Liefert
/// den neuen Stand (Muster `set_hall_color`).
#[tauri::command]
pub fn ansage_ausgabe_setzen(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<AppConfig, String> {
    let (id, name) = ausgabe_wahl_pruefen(&id, &name)?;
    mutate_config(&app, &state, move |cfg| {
        cfg.announce.output_device = id;
        cfg.announce.output_device_name = name;
        Ok(())
    })
}

/// Die installierten Windows-Stimmen (Name, Sprache) für die Einstellungen.
#[tauri::command]
pub async fn ansage_stimmen() -> Result<Vec<crate::ansage_ton::StimmeInfo>, String> {
    crate::ansage_ton::stimmen()
        .await
        .map_err(|e| e.fuer_frontend())
}

/// Zuhörer der Ansage-Seiten für die Einstellungen.
#[derive(Debug, Clone, Serialize)]
pub struct AnsageHoerer {
    /// Hallen, in denen gerade eine Seite zuhört.
    pub hallen: Vec<String>,
    /// Hallen, in denen zusätzlich ein klassisches Ansage-Gerät spricht —
    /// jeder Aufruf klänge dort doppelt (Kriterium 12).
    pub doppelbetrieb: Vec<String>,
}

#[tauri::command]
pub fn ansage_hoerer(state: State<'_, AppState>) -> AnsageHoerer {
    let now = now_ms();
    AnsageHoerer {
        hallen: state.tablet.ansage().seiten_hallen(now),
        doppelbetrieb: state.tablet.ansage_doppelbetrieb(now),
    }
}

/// Link einer Ansage-Seite samt QR-Code.
#[derive(Debug, Clone, Serialize)]
pub struct AnsageLink {
    /// Leer = Turnier mit nur einer Halle.
    pub hall: String,
    pub url: String,
    /// Verschlüsselte Adresse (Bildschirm bleibt an, ADR 0047), leer ohne TLS.
    pub url_tls: String,
    pub qr_svg: String,
}

/// Links je Halle für die Ansage-Einstellungen. Leer ohne LAN — die Cloud
/// kommt erst mit Etappe E4.
#[tauri::command]
pub fn ansage_link(state: State<'_, AppState>) -> Vec<AnsageLink> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if !config.connection_mode.lan_enabled() || config.slave_mode {
        return Vec::new();
    }
    let host = crate::tablet::server::lan_host();
    let tls_port = crate::tablet::server::tls_port_aktiv();
    let host_tls = if config.tls.enabled && tls_port != 0 {
        crate::tablet::server::lan_host_tls(tls_port)
    } else {
        String::new()
    };
    let mut hallen = state.tablet.ansage_hallen();
    if hallen.is_empty() {
        hallen.push(String::new());
    }
    hallen
        .into_iter()
        .map(|hall| {
            let query = if hall.is_empty() {
                String::new()
            } else {
                format!("?halle={}", relay_proto::path_encode(&hall))
            };
            let url = format!("http://{host}/ansage{query}");
            let url_tls = if host_tls.is_empty() {
                String::new()
            } else {
                format!("https://{host_tls}/ansage{query}")
            };
            // Der QR zeigt die verschlüsselte Adresse, wenn es sie gibt:
            // Nur dort hält die Seite den Bildschirm an.
            let qr_svg = crate::aushang::qr_svg(if url_tls.is_empty() { &url } else { &url_tls })
                .unwrap_or_default();
            AnsageLink {
                hall,
                url,
                url_tls,
                qr_svg,
            }
        })
        .collect()
}

/// Eine Adresse der Meetingpoint-Seite samt QR-Code.
#[derive(Debug, Clone, Serialize)]
pub struct MeetingpointLink {
    /// Leer = Turnier mit nur einer Halle (die Seite braucht dann keine).
    pub hall: String,
    /// `lan`, `lan-tls` oder `cloud`.
    pub kind: String,
    pub url: String,
    pub qr_svg: String,
}

/// Adressen der Meetingpoint-Seite je Halle und Verbindungsweg, damit die
/// Turnierleitung sie nicht selbst zusammenbauen muss (Spec
/// `meetingpoint-spielbereit`). Leer, solange der Meetingpoint aus ist —
/// dann antwortet die Seite ohnehin mit „nicht gefunden" — und am Slave
/// (die Links gehören an den Turnier-PC).
#[tauri::command]
pub fn meetingpoint_links(state: State<'_, AppState>) -> Vec<MeetingpointLink> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    if !config.meetingpoint.enabled || config.slave_mode {
        return Vec::new();
    }
    let mut basen: Vec<(&str, String)> = Vec::new();
    if config.connection_mode.lan_enabled() {
        basen.push((
            "lan",
            format!("http://{}", crate::tablet::server::lan_host()),
        ));
        let tls_port = crate::tablet::server::tls_port_aktiv();
        if config.tls.enabled && tls_port != 0 {
            basen.push((
                "lan-tls",
                format!("https://{}", crate::tablet::server::lan_host_tls(tls_port)),
            ));
        }
    }
    if config.connection_mode.cloud_enabled() && !config.install_id.trim().is_empty() {
        basen.push((
            "cloud",
            format!(
                "{}/{}",
                crate::badhub_host::relay_https(),
                config.install_id
            ),
        ));
    }
    let mut hallen = state.tablet.ansage_hallen();
    if hallen.is_empty() {
        hallen.push(String::new());
    }
    let mut out = Vec::new();
    for hall in &hallen {
        let query = if hall.is_empty() {
            String::new()
        } else {
            format!("?halle={}", relay_proto::path_encode(hall))
        };
        for (kind, basis) in &basen {
            let url = format!("{basis}/meetingpoint{query}");
            out.push(MeetingpointLink {
                hall: hall.clone(),
                kind: (*kind).to_string(),
                qr_svg: crate::aushang::qr_svg(&url).unwrap_or_default(),
                url,
            });
        }
    }
    out
}

/// Master: eine Freitext-Ansage ablegen. `hall` = Ziel-Halle (BTP-Location-Name;
/// leer = alle Hallen). Master + Slaves pollen sie über `pending_freetext`.
#[tauri::command]
pub fn publish_freetext(state: State<'_, AppState>, hall: String, text: String) -> u64 {
    state
        .tablet
        .publish_freetext(hall.trim().to_string(), text.trim().to_string())
}

/// Neue Freitext-Ansagen (`id > since`) für die eigene Halle. Im Slave-Modus
/// vom Master (BTP-Rechner, `:8088`) geholt, sonst aus dem lokalen Stand.
#[tauri::command]
pub async fn pending_freetext(
    state: State<'_, AppState>,
    since: u64,
) -> Result<Vec<crate::tablet::state::FreetextItem>, String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    let hall = config.announce.announce_hall.clone();
    if config.slave_mode {
        // Cloud-Ansage-Slave: Freitexte kommen ausschließlich über
        // `cloud_announce_state` (CloudAnnounceSlave). Den LAN-Poll hier dann
        // bewusst NICHT fahren — sonst sagte beides denselben Text an.
        if !config.master_namespace.trim().is_empty() {
            return Ok(Vec::new());
        }
        // Vom Master holen – gleiches Netz vorausgesetzt (BTP-Host = Master-PC).
        // URL über `reqwest::Url` bauen (das `query`-Feature ist nicht aktiv).
        let mut url = reqwest::Url::parse(&format!(
            "http://{}:8088/info/announce/freetext",
            config.btp.host
        ))
        .map_err(|e| e.to_string())?;
        url.query_pairs_mut()
            .append_pair("hall", &hall)
            .append_pair("since", &since.to_string());
        // Kurzer Timeout für den LAN-Poll (alle 3 s): der Master antwortet im
        // LAN sofort oder gar nicht — der 15-s-Internet-Timeout von build_client
        // würde bei hängender Verbindung Anfragen stauen.
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .connect_timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| push::build_client());
        let resp = match client.get(url).send().await {
            Ok(r) if r.status().is_success() => r,
            // Master (noch) nicht erreichbar → leer, der Poller versucht es erneut.
            _ => return Ok(Vec::new()),
        };
        resp.json::<Vec<crate::tablet::state::FreetextItem>>()
            .await
            .map_err(|e| e.to_string())
    } else {
        Ok(state.tablet.freetext_since(&hall, since))
    }
}

/// Meldet, welche Aufruf-Stufe die Desktop-Übersicht gerade **angesagt hat**.
///
/// Bewusst meldend und nicht hochzählend: Die Oberfläche weiß genau, was sie
/// gesprochen hat (ihr erster Druck ist der schlichte Aufruf ohne
/// Stufenwort). Ließe sie stattdessen hochzählen, liefe die gemeinsame
/// Zählung ihr um eins voraus — die Turnierleitungs-Seite zeigte „2. Aufruf
/// erfolgt" nach dem ersten und verlöre nach dem zweiten ihren Aufruf-Knopf.
#[tauri::command]
pub fn note_court_call(state: State<'_, AppState>, court_id: i64, match_id: i64, stage: u8) -> u8 {
    state.tablet.reached_court_call(court_id, match_id, stage)
}

/// Neue Ansage-Aufträge (`id > since`) für die eigene Halle.
///
/// Derselbe Weg wie beim Freitext: Im LAN-Slave-Betrieb vom Master geholt,
/// sonst aus dem lokalen Stand. Wer hier abholt, gilt dem Turnier-PC als
/// Ansage-Gerät seiner Halle — daran erkennt die Turnierleitung, ob ihr
/// Aufruf überhaupt irgendwo erklingen kann.
#[tauri::command]
pub async fn pending_announce_jobs(
    state: State<'_, AppState>,
    since: u64,
) -> Result<Vec<crate::tablet::state::AnnounceJob>, String> {
    let config = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    let hall = config.announce.announce_hall.clone();
    if config.slave_mode {
        // Cloud-Ansage-Slave: Seine Aufträge kommen mit dem Relay-Stand
        // (`cloud_announce_state`, Spec `ansage-ferne-halle`) und werden in
        // `CloudAnnounceSlave` gesprochen — hier gibt es für ihn nichts.
        if !config.master_namespace.trim().is_empty() {
            return Ok(Vec::new());
        }
        let mut url = reqwest::Url::parse(&format!(
            "http://{}:8088/info/announce/jobs",
            config.btp.host
        ))
        .map_err(|e| e.to_string())?;
        url.query_pairs_mut()
            .append_pair("hall", &hall)
            .append_pair("since", &since.to_string());
        // Kurzer Timeout wie beim Freitext-Poll: Der Master antwortet im LAN
        // sofort oder gar nicht.
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .connect_timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| push::build_client());
        let resp = match client.get(url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => return Ok(Vec::new()),
        };
        // Bewusst als Text lesen und tolerant auswerten: Ein Master mit
        // neuerem Stand kann eine Ansageart erteilen, die dieser Slave noch
        // nicht kennt. Typisiertes Lesen der ganzen Liste scheiterte daran
        // komplett — die zweite Halle bliebe eine Minute stumm, auch für
        // normale Aufrufe (siehe `announce_jobs_aus_json`).
        let text = resp.text().await.map_err(|e| e.to_string())?;
        Ok(crate::tablet::state::announce_jobs_aus_json(&text))
    } else {
        // Die Desktop-App am Master spricht auch die Erst-Ansage aus dem
        // Kern (`court_assigned`, Spec `ansage-im-browser` E2). Der
        // LAN-Slave-Zweig oben fragt bewusst ohne `auto=1`: Er erkennt neue
        // Spiele selbst und sagte sonst doppelt an.
        Ok(state
            .tablet
            .announce_jobs_since(&hall, since, now_ms(), true))
    }
}

/// Ein Feld im Cloud-Ansage-Status (frontend-freundlich, wie `CourtOverview`
/// fürs Ansagen): Feldname + aktuelle Paarung.
#[derive(serde::Serialize)]
pub struct CloudAnnounceCourt {
    pub court_id: i64,
    pub court: String,
    pub discipline: String,
    /// Klassen-Kürzel („A", „B", …) für „Herreneinzel A" (leer = keins).
    pub class_label: String,
    pub team1: Vec<String>,
    pub team2: Vec<String>,
    pub team1_nationalities: Vec<String>,
    pub team2_nationalities: Vec<String>,
    pub match_id: i64,
    /// Zähltafelbediener + ob er einem Aufruf zugewiesen ist (sonst ist es
    /// der pro-Feld-Hinweis). Ob der Slave ihn ansagt, entscheidet seit
    /// ADR 0040 der Schalter `announce.announce_scorekeeper`, nicht mehr die
    /// Herkunft des Namens; `scorekeeper_assigned` bleibt für die Anzeige.
    pub scorekeeper: Vec<String>,
    pub scorekeeper_assigned: bool,
    /// Schiedsrichter des laufenden Spiels — damit die ferne Halle sie
    /// mitansagen kann (Spec schiedsrichter-management Nr. 8).
    pub sr: Vec<String>,
    /// Aufschlagrichter, gleiche Herkunft.
    pub ar: Vec<String>,
}

#[derive(serde::Serialize)]
pub struct CloudFreetext {
    pub id: u64,
    pub hall: String,
    pub text: String,
}

/// Ein aufgerufenes Spiel für die Slave-Spielübersicht + den Nachruf am Slave
/// (Cluster C Stufe 2), frontend-freundlich wie `PreparationCandidate`.
#[derive(serde::Serialize)]
pub struct CloudPrepared {
    pub match_id: i64,
    pub hall: String,
    pub discipline: String,
    pub class_label: String,
    pub round_name: String,
    pub team1: Vec<String>,
    pub team2: Vec<String>,
    pub team1_nationalities: Vec<String>,
    pub team2_nationalities: Vec<String>,
    pub called_at_ms: u64,
}

/// Ein Ansage-Auftrag für den Cloud-Slave (Spec `ansage-ferne-halle`): der
/// Auftrag wie am Turnier-PC, dazu der Meetingpoint-Satz, den nur der
/// Turnier-PC kennt.
#[derive(serde::Serialize)]
pub struct CloudAnnounceJob {
    #[serde(flatten)]
    pub job: crate::tablet::state::AnnounceJob,
    /// Gleiche Form wie `PreparationView.meetingpoint_ansage`.
    pub meetingpoint_ansage: Option<relay_proto::MpAnsageWire>,
}

/// Aufträge vom Relay in die Form des Turnier-PCs zurückführen. Ein Auftrag,
/// den dieser Stand nicht versteht (neuere Ansageart, veränderter Rumpf),
/// wird **einzeln** übersprungen — wie im Hallennetz
/// (`announce_jobs_aus_json`): An einem einzigen Eintrag darf nicht die ganze
/// Charge scheitern.
fn cloud_jobs(jobs: Vec<relay_proto::AnsageAuftragWire>, now_ms: u64) -> Vec<CloudAnnounceJob> {
    use crate::tablet::state::{AnnounceJob, AnnounceJobKind};
    let gesamt = jobs.len();
    let out: Vec<CloudAnnounceJob> = jobs
        .into_iter()
        .filter_map(|w| {
            let mut obj = w.rumpf;
            obj.insert("id".into(), w.id.into());
            obj.insert("hall".into(), w.hall.into());
            obj.insert(
                "createdAtMs".into(),
                now_ms.saturating_sub(w.alter_ms).into(),
            );
            let job: AnnounceJob = serde_json::from_value(serde_json::Value::Object(obj)).ok()?;
            (job.kind != AnnounceJobKind::Unknown).then_some(CloudAnnounceJob {
                job,
                meetingpoint_ansage: w.meetingpoint_ansage,
            })
        })
        .collect();
    if out.len() < gesamt {
        tracing::info!(
            "{} von {gesamt} Ansage-Aufträgen aus der Cloud übersprungen (unbekannt oder unlesbar) \
             — vermutlich ein Turnier-PC mit neuerem Stand",
            gesamt - out.len()
        );
    }
    out
}

#[derive(serde::Serialize)]
pub struct CloudAnnounce {
    pub courts: Vec<CloudAnnounceCourt>,
    pub freetext: Vec<CloudFreetext>,
    /// Aufgerufene Spiele der eigenen Halle (Slave-Spielübersicht + Nachruf,
    /// Cluster C Stufe 2). Leer bei altem Relay/Master oder ohne Aufrufe.
    pub prepared: Vec<CloudPrepared>,
    /// Ansage-Aufträge der Halle (Spec `ansage-ferne-halle`); leer ohne
    /// `jobs_since` oder bei altem Relay.
    pub jobs: Vec<CloudAnnounceJob>,
    /// Stimme der vom Master geerbten Azure-Config (ADR 0003), `None` ohne
    /// Vererbung. Bewusst nur die Stimme: der Key bleibt im Backend.
    pub azure_voice: Option<String>,
    /// Vom Master geerbte Stimme je Disziplin (Disziplin-Kürzel → Stimme).
    /// Leer ohne Vererbung/ohne Zuordnung → der Slave nutzt die Standard-Stimme.
    pub azure_discipline_voices: std::collections::HashMap<String, String>,
    /// Vom Master geerbter Sprachdienst (`"azure"`, `"elevenlabs_v2"`, …),
    /// `None` ohne Vererbung. Das Frontend wählt danach die Namens-Korrekturen
    /// (Spec `ansage-elevenlabs`, E2). Kein Secret.
    pub azure_dienst: Option<String>,
}

/// Cloud-Ansage-Slave (B1a): holt aus dem Cloud-Relay des Masters die Matches
/// der eigenen Halle (für die Auto-Feld-Ansage) + neue Freitext-Ansagen. Leer,
/// wenn nicht als Cloud-Slave konfiguriert (kein `slave_mode`/`master_namespace`).
#[tauri::command]
pub async fn cloud_announce_state(
    state: State<'_, AppState>,
    since: u64,
    jobs_since: Option<u64>,
    ansage: Option<bool>,
) -> Result<CloudAnnounce, String> {
    let (ns, hall, slave_id, ansage_an) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        if !cfg.slave_mode || cfg.master_namespace.trim().is_empty() {
            return Ok(CloudAnnounce {
                courts: Vec::new(),
                freetext: Vec::new(),
                prepared: Vec::new(),
                jobs: Vec::new(),
                azure_voice: None,
                azure_discipline_voices: std::collections::HashMap::new(),
                azure_dienst: None,
            });
        }
        (
            cfg.master_namespace.clone(),
            cfg.announce.announce_hall.clone(),
            cfg.install_id.clone(),
            cfg.announce.enabled,
        )
    };
    let fetched = crate::tablet::relay_client::fetch_announce_state(
        &ns,
        &hall,
        since,
        &slave_id,
        jobs_since,
        // Nur wer hier wirklich spricht, zählt am Master als
        // Ansage-Gerät: Schalter der Oberfläche UND gespeicherte Config.
        ansage.unwrap_or(false) && ansage_an,
    )
    .await;
    // Geerbte Azure-Config nur bei erfolgreichem Poll übernehmen – ein
    // Netz-Aussetzer soll die Vererbung nicht verwerfen (ADR 0003). Ein
    // erfolgreicher Poll ist dagegen autoritativ, auch wenn er `None`
    // liefert (Azure am Master deaktiviert).
    // Geerbte Stimme UND Disziplin-Stimmen aus derselben Master-Config ableiten,
    // damit die ferne Halle exakt dieselbe Zuordnung nutzt wie der Master.
    let geerbt = {
        let mut guard = state
            .inherited_azure
            .lock()
            .expect("inherited_azure-Mutex nicht vergiftet");
        if let Some(st) = &fetched {
            *guard = st.azure_tts.clone();
        }
        guard.clone()
    };
    let azure_voice = geerbt.as_ref().map(|a| a.voice.clone());
    let azure_discipline_voices = geerbt
        .as_ref()
        .map(|a| a.discipline_voices.clone())
        .unwrap_or_default();
    let azure_dienst = geerbt.as_ref().map(|a| {
        if a.dienst.is_empty() {
            "azure".to_string()
        } else {
            a.dienst.clone()
        }
    });
    let st = fetched.unwrap_or_default();

    let courts = st
        .courts
        .into_iter()
        .filter_map(cloud_announce_court)
        .collect();
    let freetext = st
        .freetext
        .into_iter()
        .map(|f| CloudFreetext {
            id: f.id,
            hall: f.hall,
            text: f.text,
        })
        .collect();
    let prepared = st
        .prepared
        .into_iter()
        .map(|p| CloudPrepared {
            match_id: p.match_id,
            hall: p.hall,
            discipline: p.discipline,
            class_label: p.class_label,
            round_name: p.round_name,
            team1: brief_namen(&p.team_a),
            team2: brief_namen(&p.team_b),
            team1_nationalities: brief_nationen(&p.team_a),
            team2_nationalities: brief_nationen(&p.team_b),
            called_at_ms: p.called_at_ms,
        })
        .collect();
    let jobs = cloud_jobs(st.jobs, now_ms());
    Ok(CloudAnnounce {
        courts,
        freetext,
        prepared,
        jobs,
        azure_voice,
        azure_discipline_voices,
        azure_dienst,
    })
}

/// Master: bekannte Cloud-Ansage-Slaves (ferne Hallen) samt Online-Status, für
/// die Kopfzeilen-Anzeige. Leer, wenn dieser PC kein Cloud-Master ist.
#[tauri::command]
pub async fn cloud_slaves(
    state: State<'_, AppState>,
) -> Result<Vec<relay_proto::SlaveInfo>, String> {
    let ns = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        // Nur ein Cloud-Master (nicht Slave) hat ferne Hallen zu zeigen.
        if cfg.slave_mode || !cfg.connection_mode.cloud_enabled() {
            return Ok(Vec::new());
        }
        cfg.install_id.clone()
    };
    Ok(crate::tablet::relay_client::fetch_slaves(&ns).await)
}

/// Master: kurzlebigen 8-stelligen Telefon-Kopplungscode beim Relay
/// anfordern (ADR 0004) — zum Durchsagen an die ferne Halle. 1 Stunde
/// gültig; ein neuer Code ersetzt den alten.
#[tauri::command]
pub async fn pairing_code(state: State<'_, AppState>) -> Result<relay_proto::PairingCode, String> {
    let ns = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        cfg.install_id.clone()
    };
    crate::tablet::relay_client::request_pairing_code(&ns).await
}

/// Slave: 8-stelligen Telefon-Kopplungscode gegen den vollen
/// Master-Kopplungs-Code einlösen (ADR 0004). Liefert den Namespace, den
/// das Frontend als `master_namespace` speichert.
#[tauri::command]
pub async fn resolve_pairing_code(code: String) -> Result<String, String> {
    crate::tablet::relay_client::resolve_pairing_code(code.trim()).await
}

// ───────────────── Turnierleitungs-Geräte (TL-Web) ─────────────────

/// Ein gekoppeltes Turnierleitungs-Gerät, **ohne** seinen Zugang.
///
/// Der Zugang verlässt die Konfiguration nur einmal: im QR-Code beim
/// Koppeln. Danach gibt es keinen Weg mehr, ihn anzuzeigen — auch nicht für
/// den Turnierleiter. Wer sein Gerät verliert, koppelt neu; das ist der
/// kürzere Weg als ein Zugang, der in jeder Geräteliste steht.
#[derive(Serialize)]
pub struct TlDeviceInfo {
    pub id: String,
    pub label: String,
    pub hall: String,
    pub created_at_ms: u64,
}

/// Die Geräteliste für die Oberfläche.
#[derive(Serialize)]
pub struct TlWebInfo {
    pub enabled: bool,
    pub devices: Vec<TlDeviceInfo>,
    /// Wie viele Kopplungen die Liste fassen kann.
    pub max_devices: usize,
    /// Wie viele Geräte die Seite **gleichzeitig** offen haben können. Die
    /// spürbare Grenze — und eine ganz andere als die Listenlänge: Alte
    /// Kopplungen zählen in der Liste mit, blockieren aber keinen Platz.
    pub max_online: usize,
}

#[tauri::command]
pub fn tl_web_info(state: State<'_, AppState>) -> TlWebInfo {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    TlWebInfo {
        enabled: cfg.tl_web.enabled,
        devices: cfg
            .tl_web
            .devices
            .iter()
            .map(|d| TlDeviceInfo {
                id: d.id.clone(),
                label: d.label.clone(),
                hall: d.hall.clone(),
                created_at_ms: d.created_at_ms,
            })
            .collect(),
        max_devices: relay_proto::MAX_TL_DEVICES_MIRRORED,
        max_online: relay_proto::MAX_TL_DEVICES_ONLINE,
    }
}

/// Ein Weg, auf dem ein Gerät die Oberfläche erreicht.
#[derive(Serialize)]
pub struct TlEntrance {
    /// Was dransteht („Im Hallennetz" / „Über das Internet").
    pub label: String,
    /// Die vollständige Adresse **mit Zugang im Fragment**. Das Fragment
    /// schickt kein Browser an einen Server — der Zugang steht damit weder
    /// im Zugriffsprotokoll des Relays noch in dem eines Zwischenservers.
    pub url: String,
    /// Derselbe Inhalt als QR-Code (SVG). Wird **hier** erzeugt, nicht über
    /// eine Bild-Route: Ein Zugang, der als Adressbestandteil an einen
    /// Server ginge, stünde in dessen Protokoll.
    pub qr_svg: String,
}

/// Was ein frisch gekoppeltes Gerät zum Anmelden braucht.
#[derive(Serialize)]
pub struct TlPairing {
    pub id: String,
    /// **Alle** Wege, auf denen dieses Gerät hereinkommt. Im
    /// LAN-und-Cloud-Betrieb sind es zwei — und beide werden gebraucht: Der
    /// Sinn dieser Betriebsart ist, dass die Halle weiterläuft, wenn die
    /// Internetverbindung ausfällt. Stünde nur die Cloud-Adresse im QR,
    /// stünde das Gerät bei einem Ausfall vor einer Seite, die es nicht mehr
    /// laden kann — und der Zugang ist nur dieses eine Mal zu sehen.
    pub entrances: Vec<TlEntrance>,
}

/// Koppelt ein neues Turnierleitungs-Gerät und liefert Adresse + QR-Code.
///
/// `token` und `id` erzeugt die Oberfläche mit `crypto.randomUUID()` —
/// derselbe Weg wie bei der `install_id`.
#[tauri::command]
pub fn tl_device_add(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    token: String,
    label: String,
    hall: String,
) -> Result<(TlPairing, AppConfig), String> {
    let device = crate::config::TlDevice {
        id: id.trim().to_string(),
        token: token.trim().to_string(),
        label: label.trim().chars().take(60).collect(),
        created_at_ms: now_ms(),
        hall: hall.trim().to_string(),
        // Neu gekoppelte Geräte starten ohne Profilbindung — sie zeigen das
        // turnierweite Standardprofil, bis eine Turnierleitung eines wählt
        // (Spec tl-web-panelsystem).
        profile_id: String::new(),
    };
    let neu = device.clone();
    let cfg = mutate_config(&app, &state, move |cfg| {
        cfg.tl_web.add_device(neu)?;
        // Ein Gerät zu koppeln heißt, die Oberfläche zu wollen.
        cfg.tl_web.enabled = true;
        Ok(())
    })?;
    Ok((
        TlPairing {
            id: device.id,
            entrances: tl_entrances(&cfg, &device.token)?,
        },
        cfg,
    ))
}

/// Entzieht einem Gerät den Zugang.
#[tauri::command]
pub fn tl_device_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<AppConfig, String> {
    mutate_config(&app, &state, move |cfg| {
        if cfg.tl_web.remove_device(id.trim()) {
            Ok(())
        } else {
            Err("Dieses Gerät ist nicht (mehr) gekoppelt.".to_string())
        }
    })
}

/// Schaltet die Turnierleitungs-Oberfläche an oder ab.
///
/// Abschalten **behält** die Geräte: Ein versehentlicher Klick soll nicht
/// bedeuten, dass alle Tablets neu gescannt werden müssen. Wirksam ist der
/// Schalter trotzdem sofort — ohne ihn erreicht keine Anfrage etwas, und im
/// Cloud-Betrieb pusht der Turnier-PC eine leere Liste.
#[tauri::command]
pub fn tl_web_set_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<AppConfig, String> {
    mutate_config(&app, &state, move |cfg| {
        cfg.tl_web.enabled = enabled;
        Ok(())
    })
}

/// Öffnet die Turnierleitungs-Oberfläche im Browser **dieses** PCs — mit
/// einem Klick, ohne Koppeln (Knopf in der Kopfzeile und in der
/// Spielübersicht).
///
/// Beim ersten Mal legt der Command den Zugang „Dieser PC" an und schaltet
/// die Oberfläche ein; danach öffnet er nur noch. Zurück kommt die neue
/// Konfiguration **nur**, wenn gespeichert wurde — die Oberfläche hält eine
/// eigene Kopie und muss sie dann übernehmen (siehe [`mutate_config`]).
///
/// Die fertige Adresse baut der Kern selbst, übergibt sie direkt dem
/// Betriebssystem und schreibt sie in kein Protokoll. Ein Geheimnis vor der
/// eigenen Oberfläche ist der Zugang damit **nicht**: Die Konfiguration samt
/// Gerätezugängen kennt das WebView ohnehin (wie bei `tl_device_add`), und
/// der Browser sieht die Adresse beim Start wie jeden Koppel-Link.
#[tauri::command]
pub async fn tl_web_open_local(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<AppConfig>, String> {
    use crate::tl_lokal;

    // Der Server (und im Cloud-Betrieb die Verbindung zum Relay) laufen nur
    // mit der Übertragung. Ohne sie öffnete der Browser eine Fehlerseite.
    let laeuft = state
        .status
        .lock()
        .expect("Status-Mutex nicht vergiftet")
        .running;
    if !laeuft {
        return Err(
            "Die Übertragung läuft nicht. Bitte zuerst oben rechts „Starten\" drücken – \
             die Turnierleitungs-Oberfläche gibt es nur, solange bts-light läuft."
                .to_string(),
        );
    }

    let (weg, bereit) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (
            tl_lokal::weg(&cfg)?,
            tl_lokal::bereit(&cfg).map(str::to_string),
        )
    };

    let (zugang, gespeichert) = match bereit {
        Some(z) => (z, None),
        None => {
            let frisch = tl_lokal::zufalls_zugang()?;
            let jetzt = now_ms();
            // `sicherstellen` noch einmal unter der Sperre: Zwischen dem
            // Blick oben und hier kann ein zweiter Klick den Zugang schon
            // angelegt haben — dann bleibt dessen Zugang, `frisch` verfällt.
            let cfg = mutate_config(&app, &state, move |cfg| {
                tl_lokal::sicherstellen(cfg, &frisch, jetzt).map(|_| ())
            })?;
            let z = tl_lokal::bereit(&cfg)
                .map(str::to_string)
                .ok_or_else(|| "Zugang für diesen PC ließ sich nicht anlegen.".to_string())?;
            (z, Some(cfg))
        }
    };

    // Im reinen Cloud-Betrieb erfährt der Relay erst mit dem nächsten Takt
    // von einem neuen Zugang. Ohne die kurze Pause begrüßte die Seite den
    // ersten Klick mit „Zugang gilt nicht mehr".
    let warten = tl_lokal::wartezeit(weg, gespeichert.is_some());
    if !warten.is_zero() {
        tokio::time::sleep(warten).await;
    }

    let url = tl_lokal::adresse(weg, &zugang, &crate::badhub_host::relay_https());
    // Dieselbe Regel wie für jeden anderen Link, den die App öffnet — auch
    // wenn die Adresse hier aus eigener Hand stammt.
    if !open_url_erlaubt(&url, None) {
        return Err("Die Adresse der Turnierleitungs-Oberfläche ist ungültig.".to_string());
    }
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|_| "Der Browser ließ sich nicht öffnen.".to_string())?;
    Ok(gespeichert)
}

/// Legt die Raster-Anordnung einer Halle fest (oder ersetzt sie).
///
/// Validierung + Normalisierung (Trimmen, Groß-/Kleinschreibung-unabhängiger
/// Ersatz) steckt testbar in `AppConfig::upsert_hall_layout` — der Command
/// ist nur der dünne `mutate_config`-Wrapper.
#[tauri::command]
pub fn set_hall_layout(
    app: AppHandle,
    state: State<'_, AppState>,
    layout: crate::config::HallLayoutConfig,
) -> Result<AppConfig, String> {
    mutate_config(&app, &state, move |cfg| cfg.upsert_hall_layout(layout))
}

/// Entfernt die Anordnung einer Halle — zurück zur Fließ-Darstellung.
#[tauri::command]
pub fn remove_hall_layout(
    app: AppHandle,
    state: State<'_, AppState>,
    hall: String,
) -> Result<AppConfig, String> {
    mutate_config(&app, &state, move |cfg| {
        cfg.remove_hall_layout(&hall);
        Ok(())
    })
}

/// Übersteuert die Farbe einer Halle (Spec hallen-farben). Validierung
/// (Palettenzwang, Trim, case-insensitiver Ersatz) steckt testbar in
/// `AppConfig::upsert_hall_color` — der Command ist nur der dünne Wrapper.
#[tauri::command]
pub fn set_hall_color(
    app: AppHandle,
    state: State<'_, AppState>,
    hall: String,
    color: String,
) -> Result<AppConfig, String> {
    mutate_config(&app, &state, move |cfg| {
        cfg.upsert_hall_color(&hall, &color)
    })
}

/// Entfernt die Farb-Übersteuerung einer Halle — zurück zur Auto-Palette.
#[tauri::command]
pub fn remove_hall_color(
    app: AppHandle,
    state: State<'_, AppState>,
    hall: String,
) -> Result<AppConfig, String> {
    mutate_config(&app, &state, move |cfg| {
        cfg.remove_hall_color(&hall);
        Ok(())
    })
}

/// Palette + effektive Farbe je Halle für den Picker der Felderübersicht.
/// Die Hallenliste ist die kanonische des Turniers (`hall_names`) — dieselbe
/// Quelle wie `paint` und TL-Web (eine Wahrheit, R1; Review 2026-08-16).
#[tauri::command]
pub fn hall_colors_view(state: State<'_, AppState>) -> crate::hall_colors::HallColorsView {
    let cfg = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .clone();
    crate::hall_colors::view(&cfg, &state.tablet.hall_names())
}

/// Ändert die Konfiguration **unter durchgehend gehaltener Sperre** und
/// liefert den neuen Stand.
///
/// Lesen, Ändern und Schreiben in einem Zug: Wer zwischendurch loslässt,
/// überschreibt eine Änderung, die in genau diesem Fenster gespeichert
/// wurde — bei Zugängen hieße das, eine frische Kopplung verschwindet
/// wieder.
///
/// Den neuen Stand zurückzugeben ist kein Luxus: Die Oberfläche hält eine
/// eigene Kopie der Konfiguration. Bliebe die veraltet, schickte der nächste
/// Speichervorgang aus den Einstellungen den alten `tl_web`-Stand zurück —
/// und `keep_host_managed_fields` löschte alle Kopplungen, deren Zugänge
/// niemand wiederherstellen kann.
fn mutate_config<F>(
    app: &AppHandle,
    state: &State<'_, AppState>,
    aendern: F,
) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) -> Result<(), String>,
{
    let ergebnis = mutate_config_at(&config_path(app), &state.config, aendern);
    // Der Antwortcache der Übersicht trägt Werte aus der Konfiguration
    // (Hallen-Farben, Aufruf-Timer) — nach einem Schreibvorgang ist er
    // überholt (Spec monitor-livestand-push, S1). Auch bei einem Fehlschlag
    // gemeldet: Dann ist im Zweifel schon geschrieben worden.
    state.tablet.bump_overview_rev();
    ergebnis
}

/// Kernlogik von [`mutate_config`], ohne `AppHandle`/`State` — dieselbe
/// Sperre (`shared`), derselbe Lesen-Ändern-Schreiben-Zyklus, nur ohne die
/// Tauri-Anbindung. Existiert, damit Tests aus anderen Modulen (namentlich
/// `tablet::server`) den **echten** Tauri-Command-Schreibpfad gegen den
/// echten `ServerCtx::mutate_app_config`-Schreibpfad testen können, statt
/// beide Male dieselbe Logik ein zweites Mal nachzubauen — genau das
/// Lost-Update-Regressionsszenario (kritischer Review-Fund, s. Feld-
/// Kommentar `AppState.config`).
pub(crate) fn mutate_config_at<F>(
    config_path: &std::path::Path,
    shared: &Arc<Mutex<AppConfig>>,
    aendern: F,
) -> Result<AppConfig, String>
where
    F: FnOnce(&mut AppConfig) -> Result<(), String>,
{
    let mut guard = shared.lock().expect("Config-Mutex nicht vergiftet");
    let mut cfg = guard.clone();
    aendern(&mut cfg)?;
    cfg.save_to(config_path).map_err(|e| e.to_string())?;
    *guard = cfg.clone();
    Ok(cfg)
}

/// Alle Wege, auf denen ein Gerät die Oberfläche erreicht.
///
/// Im Cloud-Betrieb ohne Namespace in der Adresse (der wäre die
/// `install_id` und damit zugleich der Zugang der Zähltablets); im
/// Hallennetz der eingebettete Server. Läuft **beides**, gibt es beide
/// Wege — und das ist wichtig: Der Sinn dieser Betriebsart ist, dass die
/// Halle weiterläuft, wenn die Internetverbindung ausfällt.
fn tl_entrances(cfg: &AppConfig, token: &str) -> Result<Vec<TlEntrance>, String> {
    let mut wege = Vec::new();
    if cfg.connection_mode.lan_enabled() {
        wege.push((
            "Im Hallennetz",
            format!("http://{}/tl#t={token}", crate::tablet::server::lan_host()),
        ));
    }
    if cfg.connection_mode.cloud_enabled() {
        wege.push((
            "Über das Internet",
            format!("{}/tl#t={token}", crate::badhub_host::relay_https()),
        ));
    }
    wege.into_iter()
        .map(|(label, url)| {
            let qr_svg = qr_code_svg(&url)?;
            Ok(TlEntrance {
                label: label.to_string(),
                url,
                qr_svg,
            })
        })
        .collect()
}

/// QR-Code als SVG — lokal erzeugt, damit der Zugang den Rechner nicht
/// verlässt.
fn qr_code_svg(text: &str) -> Result<String, String> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(260, 260)
        .build())
}

/// Geräte-Anschluss der fernen Halle (Slave): Relay-Basis des Masters +
/// die Felder **dieser** Halle, damit die Slave-Oberfläche je Feld den
/// Tablet-QR (`<relay_base>/qr/<id>`) und den Monitor-Link
/// (`<relay_base>/court/<id>/display`) zeigen kann. Leer, wenn dieser PC kein
/// Cloud-Slave ist (`slave_mode` + `master_namespace`).
#[derive(Serialize)]
pub struct SlaveDeviceInfo {
    /// Relay-Basis des Master-Namespace
    /// (`https://<badhub-host>/bts-relay/<master_ns>`).
    pub relay_base: String,
    /// Alle im Turnier erkannten Hallennamen (aus der Relay-Feldliste) —
    /// Optionen für die Hallen-Auswahl auf dem Slave. Der Cloud-Slave hat kein
    /// BTP und kann die Hallennamen nur hierüber verlässlich anbieten. Die
    /// gewählte Halle selbst liest das Frontend aus der Config (`announce_hall`).
    pub all_halls: Vec<String>,
    /// Felder der eigenen Halle: `id`, `label` (Anzeige), `hall`. Bei noch nicht
    /// gewählter Halle alle Felder (dann greift die Hallen-Auswahl davor).
    pub courts: Vec<relay_proto::CourtBrief>,
}

#[tauri::command]
pub async fn slave_devices(state: State<'_, AppState>) -> Result<SlaveDeviceInfo, String> {
    let (ns, hall) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        let ns = cfg.master_namespace.trim().to_string();
        // Kein Slave / kein Code – oder ein syntaktisch ungültiger, vom Nutzer
        // eingegebener Code: leeren Zustand liefern statt eine URL aus
        // ungeprüftem Input zu bauen (der Code fließt in relay_base + QR-/
        // Monitor-Links; `.`/`/` würden Pfad-Confusion erlauben).
        if !cfg.slave_mode || !crate::tablet::relay_client::valid_relay_namespace(&ns) {
            return Ok(SlaveDeviceInfo {
                relay_base: String::new(),
                all_halls: Vec::new(),
                courts: Vec::new(),
            });
        }
        (ns, cfg.announce.announce_hall.clone())
    };
    let all = crate::tablet::relay_client::fetch_courts(&ns).await;
    // Hallen-Optionen aus der VOLLEN Feldliste (vor dem Filter) — damit die
    // Auswahl auf dem Slave alle Hallen zeigt, auch die noch nicht gewählte.
    let all_halls = relay_proto::distinct_halls(&all);
    // Auf die eigene Halle filtern (gleiche Logik wie die hallengefilterte
    // Ansage: leere Slave-Halle oder leere Feld-Halle = kein Filter).
    let courts: Vec<relay_proto::CourtBrief> = all
        .into_iter()
        .filter(|c| hall.is_empty() || c.hall.is_empty() || c.hall == hall)
        .collect();
    let relay_base = format!("{}/{ns}", crate::badhub_host::relay_https());
    Ok(SlaveDeviceInfo {
        relay_base,
        all_halls,
        courts,
    })
}

/// Kopplungs-Code und Halle eines Cloud-Slaves — sonst ein lesbarer Fehler.
fn slave_kopplung(state: &State<'_, AppState>) -> Result<(String, String), String> {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    let ns = cfg.master_namespace.trim().to_string();
    if !cfg.slave_mode || !crate::tablet::relay_client::valid_relay_namespace(&ns) {
        return Err("Dieser PC ist nicht als Slave mit dem Turnier-PC gekoppelt.".to_string());
    }
    Ok((ns, cfg.announce.announce_hall.trim().to_string()))
}

/// Slave: die Monitore, die sich über die Cloud melden (ADR 0112).
#[tauri::command]
pub async fn slave_monitore(state: State<'_, AppState>) -> Result<Vec<MonitorDeviceInfo>, String> {
    let (ns, _) = slave_kopplung(&state)?;
    crate::tablet::monitor_auftrag::geraete_holen(&ns).await
}

/// Slave: einen Monitor zuweisen oder fernbedienen. Der Turnier-PC prüft und
/// schreibt; hier kommt nur sein Urteil zurück (ADR 0112).
#[tauri::command]
pub async fn slave_monitor_auftrag(
    state: State<'_, AppState>,
    device_id: String,
    auftrag: relay_proto::MonitorAuftrag,
) -> Result<(), String> {
    let (ns, halle) = slave_kopplung(&state)?;
    let body = relay_proto::MonitorAuftragBody {
        device: device_id,
        halle,
        auftrag,
    };
    crate::tablet::monitor_auftrag::senden(&ns, &body).await
}

/// Ruft die ausgewählten Spiele „in Vorbereitung". `location_id` bindet den
/// Aufruf an eine Halle (oder `None` bei einem hallenunabhängigen Aufruf).
#[tauri::command]
pub fn call_preparation(state: State<'_, AppState>, match_ids: Vec<i64>, location_id: Option<i64>) {
    // Eintragen, Auto-Halle räumen (E3) und jeden neuen Aufruf ansagen —
    // derselbe Weg wie im TL-Web. Am Slave nur eintragen: Ansage-Aufträge
    // legt allein der Turnier-PC ab.
    let slave = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .slave_mode;
    crate::tablet::meetingpoint::hand_aufruf(
        &state.tablet,
        &match_ids,
        location_id,
        now_ms(),
        !slave,
    );
}

/// Nimmt den „in Vorbereitung"-Aufruf eines Spiels zurück.
#[tauri::command]
pub fn retract_preparation(state: State<'_, AppState>, match_id: i64) {
    state.tablet.remove_preparation_call(match_id);
}

// ───────────────── Zähltafelbediener-Warteschlange (ADR 0007, Phase 1) ─────

/// Aktuelle Zähltafelbediener-Warteschlange (FIFO) für die Warteliste-Anzeige.
#[tauri::command]
pub fn scorekeeper_queue(
    state: State<'_, AppState>,
) -> Vec<crate::tablet::state::ScorekeeperEntry> {
    state.tablet.scorekeeper_queue()
}

/// Einen Wartenden aus der Schlange entfernen (manuelle Pflege).
#[tauri::command]
pub fn remove_scorekeeper(state: State<'_, AppState>, key: String) {
    state.tablet.remove_scorekeeper(&key);
}

/// Einen Wartenden an den Anfang ziehen (als Nächsten dran).
#[tauri::command]
pub fn advance_scorekeeper(state: State<'_, AppState>, key: String) {
    state.tablet.advance_scorekeeper(&key);
}

/// Manuell einen Zähltafelbediener hinzufügen (nicht aus einem Spielende).
#[tauri::command]
pub fn add_scorekeeper(state: State<'_, AppState>, names: Vec<String>) {
    state.tablet.add_scorekeeper_manual(names, now_ms());
}

// ──────────────── Schiedsrichter (Spec schiedsrichter-management) ─────────

/// Ein Official für die Bedienoberfläche: BTP-Stammdaten plus die in
/// BTS Light gepflegten Zusatzdaten. Die **Inhalte** der Sperrlisten sind
/// bewusst nicht dabei (nur ihre Anzahl) — sie kommen auf gezielte Anfrage
/// über [`official_blocklists`], damit sie nicht in jeder Listen-Abfrage
/// mitreisen.
#[derive(Serialize)]
pub struct OfficialView {
    pub id: i64,
    /// Anzeigename „Vorname Nachname" aus BTP.
    pub name: String,
    /// Position in der Rotationsreihenfolge (0-basiert).
    pub position: usize,
    pub paused: bool,
    /// In BTS Light gepflegter Stammverein (BTP liefert keinen).
    pub club: String,
    /// Anzahl gesperrter Vereine + Spieler (nur die Zahl).
    pub blocked_count: usize,
    /// Feld-ID, auf der er gerade Dienst tut, plus Rolle — sonst `None`.
    pub on_duty_court_id: Option<i64>,
    pub on_duty_role: Option<String>,
    /// Zahl der bisherigen Einsätze (aus den beendeten Spielen abgeleitet).
    pub appearances: usize,
    /// Für ein wartendes Spiel eingeteilt (ADR 0078)? Die Liste zeigt dann
    /// „reserviert Sp. N" bzw. ohne Spielnummer „reserviert" (AK 16).
    pub reserved: bool,
    /// Spielnummer der Reservierung, bei mehreren die kleinste.
    pub reserved_match_num: Option<i64>,
    /// Was die Person übernehmen darf (ADR 0079): „beides", „sr", „ar".
    pub role: String,
    /// Position in der AR-Liste (Modus A; sonst wie `position`).
    pub position_ar: usize,
    /// Vorschau: welchen Dienst die Automatik dieser Person als Nächstes
    /// gäbe („sr"/„ar") und in welcher Runde (0 = nächste Besetzung).
    /// `None` = keine Vorschau (pausiert, im Dienst, reserviert, Rolle passt
    /// zu keinem rotierten Dienst, Rotation aus).
    pub next_role: Option<String>,
    pub next_rank: Option<u32>,
}

/// Ein abgeleiteter Einsatz für das Detail-Overlay.
#[derive(Serialize)]
pub struct AppearanceView {
    pub match_id: i64,
    /// „sr" oder „ar".
    pub role: String,
    /// Spielbezeichnung, z. B. „HE VF".
    pub match_name: String,
    /// Feldname, falls BTP das Feld noch führt.
    pub court: String,
    /// Endezeit in Unix-ms.
    pub finished_at: Option<u64>,
}

/// Die Sperrlisten eines Officials (Personendaten — nur auf Anfrage),
/// zusammen mit den Auswahllisten für die Pflege.
#[derive(Serialize)]
pub struct BlocklistView {
    pub clubs: Vec<String>,
    pub players: Vec<i64>,
    /// Alle Spieler des Turniers zur Auswahl (statt PlayerID-Tipperei).
    pub pick_players: Vec<crate::tablet::officials::PickPlayer>,
    /// Alle Vereine des Turniers zur Auswahl.
    pub pick_clubs: Vec<String>,
}

/// Feldweise Schalter für die Bedienoberfläche.
#[derive(Serialize)]
pub struct CourtSwitchesView {
    pub court_id: i64,
    pub court: String,
    pub sr: bool,
    pub ar: bool,
    pub operator: bool,
}

/// Läuft dieses Turnier mit Schiedsrichtern? Schreibende Officials-Commands
/// beginnen damit — sonst landeten Zusatzdaten (darunter Sperrlisten, also
/// Personendaten) in der Turnierdatei eines Turniers ohne Schiedsrichter.
fn officials_an(state: &State<'_, AppState>) -> Result<(), String> {
    if state.tablet.officials_store().enabled() {
        return Ok(());
    }
    Err("Dieses Turnier läuft ohne Schiedsrichter.".to_string())
}

/// „sr"/„ar" in die Rolle übersetzen; alles andere ist ein Bedienfehler.
fn parse_role(role: &str) -> Result<crate::tablet::officials::OfficialRole, String> {
    match role {
        "sr" => Ok(crate::tablet::officials::OfficialRole::Sr),
        "ar" => Ok(crate::tablet::officials::OfficialRole::Ar),
        _ => Err(format!("unbekannte Rolle: {role}")),
    }
}

/// Einsatzrolle als Draht-Text (ADR 0079).
fn rolle_str(r: crate::tablet::officials::Einsatzrolle) -> &'static str {
    use crate::tablet::officials::Einsatzrolle as E;
    match r {
        E::Beides => "beides",
        E::NurSr => "sr",
        E::NurAr => "ar",
    }
}

fn parse_rolle(r: &str) -> Result<crate::tablet::officials::Einsatzrolle, String> {
    use crate::tablet::officials::Einsatzrolle as E;
    match r {
        "beides" => Ok(E::Beides),
        "sr" => Ok(E::NurSr),
        "ar" => Ok(E::NurAr),
        _ => Err(format!("unbekannte Einsatzrolle: {r}")),
    }
}

fn role_str(role: crate::tablet::officials::OfficialRole) -> String {
    match role {
        crate::tablet::officials::OfficialRole::Sr => "sr".to_string(),
        crate::tablet::officials::OfficialRole::Ar => "ar".to_string(),
    }
}

/// Beendete Spiele des Snapshots in der Form, die die Einsatz-Ableitung
/// braucht.
fn officials_finished_input(
    snap: &crate::btp::model::BtpSnapshot,
) -> Vec<crate::tablet::officials::FinishedMatch> {
    snap.matches
        .iter()
        .filter(|m| m.status == crate::btp::model::MatchStatus::Finished)
        .map(crate::tablet::officials::FinishedMatch::aus_btp)
        .collect()
}

/// Die Schiedsrichterliste des Turniers in Rotationsreihenfolge, angereichert
/// um Zusatzdaten, Dienst und Einsatz-Zähler. Leer, wenn BTP keine Officials
/// führt oder ohne Schiedsrichter gespielt wird.
#[tauri::command]
pub fn officials_roster(state: State<'_, AppState>) -> Vec<OfficialView> {
    let store = state.tablet.officials_store();
    let Some(snap) = state.tablet.snapshot_clone() else {
        return Vec::new();
    };
    let einsaetze = store.appearances(&officials_finished_input(&snap));
    // Wer tut gerade wo Dienst? Aus den laufenden Spielen.
    let mut dienst: std::collections::HashMap<i64, (i64, String)> =
        std::collections::HashMap::new();
    for m in snap
        .matches
        .iter()
        .filter(|m| m.status == crate::btp::model::MatchStatus::OnCourt)
    {
        let w = store.effective(m.id, m.official1_id, m.official2_id);
        let Some(court_id) = m.court_id else { continue };
        if let Some(id) = w.sr {
            dienst.insert(id, (court_id, "sr".to_string()));
        }
        if let Some(id) = w.ar {
            dienst.insert(id, (court_id, "ar".to_string()));
        }
    }
    // Reservierungen wartender Spiele — dieselbe Quelle wie Rotation und
    // TL-Web, damit beide Oberflächen dieselbe Marke zeigen.
    let belegung = crate::tablet::officials::Belegung::aus(
        store,
        &snap,
        crate::tablet::tl::heutiges_datum(now_ms()),
    );
    let reihenfolge = store.order();
    let reihenfolge_ar = store.order_ar();
    let vorschau = store.prognose_aus(&snap, &belegung);
    let mut out: Vec<OfficialView> = snap
        .officials
        .iter()
        .map(|o| {
            let extra = store.extra(o.id);
            let position = reihenfolge
                .iter()
                .position(|id| *id == o.id)
                .unwrap_or(usize::MAX);
            OfficialView {
                id: o.id,
                name: o.display_name(),
                position,
                paused: extra.paused,
                club: extra.club,
                blocked_count: extra.blocked_clubs.len() + extra.blocked_players.len(),
                on_duty_court_id: dienst.get(&o.id).map(|(c, _)| *c),
                on_duty_role: dienst.get(&o.id).map(|(_, r)| r.clone()),
                appearances: einsaetze.get(&o.id).map(Vec::len).unwrap_or(0),
                reserved: !belegung.reserviert_fuer(o.id).is_empty(),
                reserved_match_num: belegung.reserviert_spielnummer(o.id, &snap),
                role: rolle_str(extra.role).to_string(),
                position_ar: reihenfolge_ar
                    .iter()
                    .position(|id| *id == o.id)
                    .unwrap_or(usize::MAX),
                next_role: vorschau.get(&o.id).map(|(r, _)| role_str(*r)),
                next_rank: vorschau.get(&o.id).map(|(_, n)| *n),
            }
        })
        .collect();
    // In Rotationsreihenfolge ausliefern — das ist die Reihenfolge, in der
    // die Turnierleitung sie zugeteilt bekommt.
    out.sort_by_key(|v| (v.position, v.id));
    out
}

/// Einen Official einem Spiel zuweisen. Gibt die Konflikt-Kategorie zurück,
/// falls einer besteht: Die Zuweisung wird **trotzdem ausgeführt** (Spec
/// Nr. 2) — die Turnierleitung entscheidet, nicht die App.
#[tauri::command]
pub fn official_assign(
    state: State<'_, AppState>,
    match_id: i64,
    role: String,
    official_id: i64,
) -> Result<Option<String>, String> {
    officials_an(&state)?;
    let role = parse_role(&role)?;
    let store = state.tablet.officials_store();
    // Dieselbe Prüfung wie im TL-Web (AK 4): bei Ablehnung nichts speichern.
    crate::tablet::officials::pruefe_einteilung(
        store,
        state.tablet.snapshot_clone().as_ref(),
        match_id,
        role,
        Some(official_id),
    )?;
    store.assign(match_id, role, official_id);
    let konflikt = state.tablet.snapshot_clone().and_then(|snap| {
        let m = snap.matches.iter().find(|m| m.id == match_id)?;
        let spieler: Vec<crate::btp::model::BtpPlayer> =
            m.team1.iter().chain(m.team2.iter()).cloned().collect();
        crate::tablet::officials::official_conflict(&store.extra(official_id), &spieler)
            .map(|k| k.label().to_string())
    });
    // Rolle gegen Dienst: nur Warnung, ausgeführt wird trotzdem (ADR 0079).
    let rolle = match role {
        crate::tablet::officials::OfficialRole::Sr => store.rollen_warnung(Some(official_id), None),
        crate::tablet::officials::OfficialRole::Ar => store.rollen_warnung(None, Some(official_id)),
    };
    let teile: Vec<String> = konflikt.into_iter().chain(rolle).collect();
    Ok((!teile.is_empty()).then(|| teile.join(" · ")))
}

/// Eine Zuweisung lösen.
#[tauri::command]
pub fn official_clear(
    state: State<'_, AppState>,
    match_id: i64,
    role: String,
) -> Result<(), String> {
    officials_an(&state)?;
    let role = parse_role(&role)?;
    let store = state.tablet.officials_store();
    crate::tablet::officials::pruefe_einteilung(
        store,
        state.tablet.snapshot_clone().as_ref(),
        match_id,
        role,
        None,
    )?;
    store.clear_assignment(match_id, role);
    Ok(())
}

/// Einen Official pausieren oder wieder aktivieren (Pause, kommt später,
/// geht früher). Seine Position in der Reihenfolge bleibt.
#[tauri::command]
pub fn official_pause(
    state: State<'_, AppState>,
    official_id: i64,
    paused: bool,
) -> Result<(), String> {
    officials_an(&state)?;
    state
        .tablet
        .officials_store()
        .set_paused(official_id, paused);
    Ok(())
}

/// Ein Spiel von der automatischen Feldvergabe ausnehmen oder die Ausnahme
/// zurücknehmen (Spec `feldvergabe-ausnahme`). Derselbe Speicher wie der
/// TL-Web-Weg (`TlAction::ExcludeFromAutoAssign`) — beide Wege mutieren
/// `TabletState::set_auto_assign_excluded`, keine BTP-Rückschreibung.
/// Unabhängig vom Schiedsrichter-Betrieb, deshalb ohne `officials_an`-Gate.
#[tauri::command]
pub fn auto_assign_exclude(
    state: State<'_, AppState>,
    match_id: i64,
    excluded: bool,
) -> Result<(), String> {
    state.tablet.set_auto_assign_excluded(match_id, excluded);
    Ok(())
}

/// Ein noch nicht gerufenes Spiel in der manuellen Präfix-Reihenfolge
/// seiner Halle vor ein anderes ziehen (Spec
/// `spielliste-manuelle-reihenfolge`, ADR 0023). Derselbe Einstiegspunkt
/// wie der TL-Web-Weg (`TlAction::QueueReorder`) —
/// `TabletState::queue_reorder` leitet die Halle selbst aus dem Match ab.
#[tauri::command]
pub fn queue_reorder(
    state: State<'_, AppState>,
    match_id: i64,
    before_match_id: Option<i64>,
) -> Result<(), String> {
    let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
    state.tablet.queue_reorder(&cfg, match_id, before_match_id);
    Ok(())
}

/// Ein **gerufenes** Spiel in der Aufruf-Reihenfolge verschieben (Spec
/// `meetingpoint-reihenfolge`, ADR 0077) — derselbe Store-Weg wie
/// `TlAction::CalledReorder`. Am Ansage-Slave abgelehnt: Die Vergabe läuft
/// am Master, ein Zug hier hätte keine Wirkung.
#[tauri::command]
pub fn called_reorder(
    state: State<'_, AppState>,
    match_id: i64,
    before_match_id: Option<i64>,
) -> Result<(), String> {
    let slave = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .slave_mode;
    if slave {
        return Err("Am Ansage-Slave wirkungslos — bitte am Turnier-PC umsortieren.".into());
    }
    state
        .tablet
        .meetingpoint_store()
        .verschiebe(match_id, before_match_id)
        .map(|_| ())
        .map_err(|f| f.text().to_string())
}

/// Die manuelle Spielreihenfolge **aller** Hallen auf einmal verwerfen
/// (globaler Reset-Knopf, Spec `spielliste-manuelle-reihenfolge`).
#[tauri::command]
pub fn queue_order_reset(state: State<'_, AppState>) -> Result<(), String> {
    state.tablet.queue_order_reset();
    Ok(())
}

/// Einen Official in der Reihenfolge vor einen anderen ziehen
/// (`before_official_id` weggelassen ⇒ ans Ende).
#[tauri::command]
pub fn official_reorder(
    state: State<'_, AppState>,
    official_id: i64,
    before_official_id: Option<i64>,
    list: Option<String>,
) -> Result<(), String> {
    officials_an(&state)?;
    // „ar" = AR-Liste (Modus A, ADR 0079); sonst die Hauptliste.
    let liste = match list.as_deref() {
        Some("ar") => crate::tablet::officials::Reihenfolge::Ar,
        _ => crate::tablet::officials::Reihenfolge::Haupt,
    };
    state
        .tablet
        .officials_store()
        .reorder_in(liste, official_id, before_official_id);
    Ok(())
}

/// Rolle eines Officials setzen: „beides", „sr" (nur Schiedsrichter) oder
/// „ar" (nur Aufschlagrichter), ADR 0079. Die Automatik setzt niemanden
/// gegen seine Rolle ein; von Hand bleibt es möglich (mit Warnung).
#[tauri::command]
pub fn official_set_role(
    state: State<'_, AppState>,
    official_id: i64,
    role: String,
) -> Result<(), String> {
    officials_an(&state)?;
    let rolle = parse_rolle(&role)?;
    state.tablet.officials_store().set_role(official_id, rolle);
    Ok(())
}

/// Stammverein pflegen (BTP liefert am Official keinen — Messung 13.08.2026).
#[tauri::command]
pub fn official_set_club(
    state: State<'_, AppState>,
    official_id: i64,
    club: String,
) -> Result<(), String> {
    officials_an(&state)?;
    state.tablet.officials_store().set_club(official_id, &club);
    Ok(())
}

/// Die Sperrlisten eines Officials — **nur auf gezielte Anfrage**, damit
/// diese Personendaten nicht in jeder Roster-Abfrage mitreisen.
#[tauri::command]
pub fn official_blocklists(state: State<'_, AppState>, official_id: i64) -> BlocklistView {
    let extra = state.tablet.officials_store().extra(official_id);
    // Die Auswahllisten kommen mit derselben Antwort: Der Dialog wird
    // bewusst geöffnet, ein zweiter Rundlauf brächte nichts.
    let (pick_players, pick_clubs) = state
        .tablet
        .snapshot_clone()
        .map(|snap| crate::tablet::officials::pick_lists(&snap.entries))
        .unwrap_or_default();
    BlocklistView {
        clubs: extra.blocked_clubs,
        players: extra.blocked_players,
        pick_players,
        pick_clubs,
    }
}

/// Sperrlisten setzen (ersetzt beide Listen).
#[tauri::command]
pub fn official_set_blocklists(
    state: State<'_, AppState>,
    official_id: i64,
    clubs: Vec<String>,
    players: Vec<i64>,
) -> Result<(), String> {
    officials_an(&state)?;
    state
        .tablet
        .officials_store()
        .set_blocklists(official_id, clubs, players);
    Ok(())
}

/// Die Einsätze eines Officials im Detail (Spiel, Rolle, Feld, Endezeit) —
/// abgeleitet aus den beendeten Spielen, ohne eigene Historien-Datenhaltung.
#[tauri::command]
pub fn official_appearances(state: State<'_, AppState>, official_id: i64) -> Vec<AppearanceView> {
    let Some(snap) = state.tablet.snapshot_clone() else {
        return Vec::new();
    };
    let store = state.tablet.officials_store();
    let alle = store.appearances(&officials_finished_input(&snap));
    alle.get(&official_id)
        .map(|liste| {
            liste
                .iter()
                .map(|a| {
                    let m = snap.matches.iter().find(|m| m.id == a.match_id);
                    AppearanceView {
                        match_id: a.match_id,
                        role: role_str(a.role),
                        match_name: m
                            .map(|m| {
                                format!("{} {}", m.draw_name, m.round_name)
                                    .trim()
                                    .to_string()
                            })
                            .unwrap_or_default(),
                        court: a
                            .court_id
                            .and_then(|c| snap.court_infos.iter().find(|ci| ci.id == c))
                            .map(|ci| ci.name.clone())
                            .unwrap_or_default(),
                        finished_at: a.finished_at,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Die feldweisen Schalter aller Felder (Default: alles aktiv).
#[tauri::command]
pub fn officials_court_switches(state: State<'_, AppState>) -> Vec<CourtSwitchesView> {
    let store = state.tablet.officials_store();
    let Some(snap) = state.tablet.snapshot_clone() else {
        return Vec::new();
    };
    snap.court_infos
        .iter()
        .map(|c| {
            let s = store.court_switches(c.id);
            CourtSwitchesView {
                court_id: c.id,
                court: c.name.clone(),
                sr: s.sr,
                ar: s.ar,
                operator: s.operator,
            }
        })
        .collect()
}

/// Feldweise Schalter setzen.
#[tauri::command]
pub fn officials_set_court_switches(
    state: State<'_, AppState>,
    court_id: i64,
    sr: bool,
    ar: bool,
    operator: bool,
) -> Result<(), String> {
    officials_an(&state)?;
    state.tablet.officials_store().set_court_switches(
        court_id,
        crate::tablet::officials::CourtSwitches { sr, ar, operator },
    );
    // Der Bediener-Schalter ändert, wer in der Übersicht steht (und damit
    // angesagt wird) — gecachte Übersichten verwerfen.
    state.tablet.bump_overview_rev();
    Ok(())
}

// ───────────────────────────── Siegerehrung ───────────────────────────────

/// Podien der ausgespielten Disziplinen + aktuell gewählte Disziplin – für
/// die Steuerung der Siegerehrung in der Monitor-Verwaltung.
#[derive(Serialize)]
pub struct WinnersView {
    pub disciplines: Vec<crate::tablet::winners::DisciplineResult>,
    /// Draw-ID der aktuell auf dem Sieger-Monitor gezeigten Disziplin (oder
    /// `None`, wenn nichts gewählt ist).
    pub selected: Option<i64>,
}

/// Liefert alle ausgespielten Disziplinen (mit Podium) und die aktuell für die
/// Siegerehrung gewählte Disziplin.
#[tauri::command]
pub fn winners_overview(state: State<'_, AppState>) -> WinnersView {
    WinnersView {
        disciplines: state.tablet.discipline_results(),
        selected: state.tablet.winners_selection(),
    }
}

/// Wählt die auf dem Sieger-Monitor gezeigte Disziplin (`None` = nichts/
/// Begrüßungsbild). Steuert die Siegerehrung — bewusst nicht rotierend.
#[tauri::command]
pub fn set_winners_selection(state: State<'_, AppState>, draw_id: Option<i64>) {
    state.tablet.set_winners_selection(draw_id);
}

// ───────────────────────────── Court-Monitor-Werbung ──────────────────────

/// Obergrenze für ein einzelnes Werbebild (8 MB).
const MAX_AD_BYTES: u64 = 8 * 1024 * 1024;

/// Übernimmt ein im Datei-Dialog gewähltes Werbebild in das
/// `court-ads`-Verzeichnis. `path` ist der absolute Pfad der Quelldatei;
/// der Zielname wird mit Zeitstempel selbst vergeben (kein Pfad-Traversal
/// über den Originalnamen). Liefert den vergebenen Dateinamen zurück.
#[tauri::command]
pub fn add_court_ad(app: AppHandle, path: String) -> Result<String, String> {
    let src = std::path::PathBuf::from(&path);
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| ["jpg", "jpeg", "png", "webp", "gif"].contains(&e.as_str()))
        .ok_or("Nur Bilddateien (JPG, PNG, WEBP, GIF) sind erlaubt.")?;
    let meta = std::fs::metadata(&src).map_err(|e| format!("Datei nicht lesbar: {e}"))?;
    if !meta.is_file() {
        return Err("Die Auswahl ist keine Datei.".to_string());
    }
    if meta.len() > MAX_AD_BYTES {
        return Err("Das Bild ist größer als 8 MB.".to_string());
    }
    let dir = monitor_ad_dir(&app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Verzeichnis fehlt: {e}"))?;
    let name = format!("ad-{}.{ext}", now_ms());
    std::fs::copy(&src, dir.join(&name)).map_err(|e| format!("Kopieren fehlgeschlagen: {e}"))?;
    tracing::info!("Court-Monitor: Werbebild '{name}' hinzugefügt");
    Ok(name)
}

/// Maximale Logo-Größe. Ein Logo ist klein; 2 MB sind großzügig und halten
/// den Liveticker-Payload (Base64 wandert in JEDEN vollen `tset`) schlank.
const MAX_LOGO_BYTES: u64 = 2 * 1024 * 1024;

/// Base64-Bilddaten + MIME einer gewählten Logo-Datei.
#[derive(Serialize)]
pub struct LogoData {
    pub data: String,
    pub mime: String,
}

/// Liest eine vom Operator gewählte Bilddatei und liefert sie Base64-kodiert
/// samt MIME zurück. Das Frontend legt das Ergebnis in `config.tournament_logo`
/// ab (per `save_config`); von dort schickt es der Sync im `tset`-Event an
/// badhub, wo `#live-logo` es anzeigt. BTP liefert kein Logo – daher Upload.
#[tauri::command]
pub fn read_tournament_logo(path: String) -> Result<LogoData, String> {
    let src = std::path::PathBuf::from(&path);
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| ["jpg", "jpeg", "png", "webp", "gif", "svg"].contains(&e.as_str()))
        .ok_or("Nur Bilddateien (PNG, JPG, WEBP, GIF, SVG) sind erlaubt.")?;
    let meta = std::fs::metadata(&src).map_err(|e| format!("Datei nicht lesbar: {e}"))?;
    if !meta.is_file() {
        return Err("Die Auswahl ist keine Datei.".to_string());
    }
    // Erst lesen, dann die tatsächlich gelesene Größe prüfen (kein TOCTOU-
    // Fenster zwischen metadata() und read()).
    let bytes = std::fs::read(&src).map_err(|e| format!("Datei nicht lesbar: {e}"))?;
    if bytes.len() as u64 > MAX_LOGO_BYTES {
        return Err("Das Logo ist größer als 2 MB.".to_string());
    }
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    tracing::info!("Turnierlogo geladen ({} B, {mime})", bytes.len());
    Ok(LogoData {
        data,
        mime: mime.to_string(),
    })
}

/// Entfernt ein Werbebild aus dem `court-ads`-Verzeichnis. Räumt ein
/// eventuell hinterlegtes Label automatisch mit auf, damit die
/// Labels-Datei nicht über die Zeit mit Karteileichen wächst.
#[tauri::command]
pub fn remove_court_ad(app: AppHandle, file: String) -> Result<(), String> {
    if !crate::tablet::monitor::is_safe_image_name(&file) {
        return Err("Ungültiger Dateiname.".to_string());
    }
    // Ist die Datei schon weg (im Explorer gelöscht), trotzdem weiter
    // aufräumen — sonst blieben Label, Leisten- und Stream-Markierung als
    // Leichen stehen, die das Setup nicht mehr anzeigen kann.
    match std::fs::remove_file(monitor_ad_dir(&app).join(&file)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Löschen fehlgeschlagen: {e}")),
    }
    let labels_path = monitor_ad_labels_path(&app);
    let mut labels = crate::tablet::monitor::read_ad_labels(&labels_path);
    if labels.remove(&file).is_some() {
        let _ = crate::tablet::monitor::write_ad_labels(&labels_path, &labels);
    }
    // Auch die „Leisten-Sponsor"-Markierung mit aufräumen — sonst zeigte die
    // Leiste ein 404-Bild für eine gelöschte Datei.
    let bar_path = monitor_ad_bar_path(&app);
    let mut bar = crate::tablet::monitor::read_ad_bar(&bar_path);
    if bar.remove(&file) {
        let _ = crate::tablet::monitor::write_ad_bar(&bar_path, &bar);
    }
    // Die Stream-Markierung ebenso. Wichtig über die Ordnung hinaus: Der
    // Stream-Abruf wertet „Markierung da, aber keine Bilder" als Lesefehler
    // (503) — eine Leiche hielte sonst nach dem Löschen des letzten Bildes die
    // alten Sponsoren im Stream fest.
    if let Err(e) = stream_markierung_setzen(&monitor_ad_stream_path(&app), &file, false) {
        tracing::warn!("Court-Monitor: Stream-Markierung für '{file}' nicht geräumt: {e}");
    }
    // Und den Anzeige-Stil (Hintergrundfarbe, Feldbezeichnung) — aus demselben
    // Grund wie Label und Leisten-Markierung: keine Karteileichen.
    let style_path = monitor_ad_style_path(&app);
    let mut styles = crate::tablet::monitor::read_ad_style(&style_path);
    if styles.remove(&file).is_some() {
        let _ = crate::tablet::monitor::write_ad_style(&style_path, &styles);
    }
    tracing::info!("Court-Monitor: Werbebild '{file}' entfernt");
    Ok(())
}

/// Listet die aktuell hinterlegten Werbebilder mit ihrem optionalen
/// Anzeigenamen. Eintraege ohne hinterlegtes Label tragen ein leeres
/// `label` – die UI faellt dann auf den Dateinamen zurueck.
#[tauri::command]
pub fn list_court_ads(app: AppHandle) -> Vec<CourtAd> {
    let files = crate::tablet::monitor::list_ads(&monitor_ad_dir(&app));
    let labels = crate::tablet::monitor::read_ad_labels(&monitor_ad_labels_path(&app));
    let bar = crate::tablet::monitor::read_ad_bar(&monitor_ad_bar_path(&app));
    let stream = crate::tablet::monitor::read_ad_stream(&monitor_ad_stream_path(&app));
    let styles = crate::tablet::monitor::read_ad_style(&monitor_ad_style_path(&app));
    files
        .into_iter()
        .map(|file| {
            let stil = styles.get(&file).cloned().unwrap_or_default();
            CourtAd {
                label: labels.get(&file).cloned().unwrap_or_default(),
                in_bar: bar.contains(&file),
                in_stream: stream.contains(&file),
                bg: stil.bg,
                show_court: stil.show_court,
                file,
            }
        })
        .collect()
}

/// Obergrenze der an den badhub-Check-In gesendeten Leisten-Sponsoren.
/// Spiegelt badhubs `checkin_sponsor_max()` (4) — mehr legt badhub ohnehin
/// nicht ab.
const MAX_BRANDING_SPONSORS: usize = 4;

/// Sammelt die als „Leiste" markierten Werbebilder als roh-Base64-Strings
/// (alphabetisch, auf [`MAX_BRANDING_SPONSORS`] gedeckelt). Genau die Form, die
/// der badhub-Endpunkt erwartet (`{"sponsors":[…]}`). Unlesbare Dateien fallen
/// still weg.
fn collect_bar_sponsors_b64(ad_dir: &std::path::Path, bar_path: &std::path::Path) -> Vec<String> {
    use base64::Engine;
    let bar = crate::tablet::monitor::read_ad_bar(bar_path);
    crate::tablet::monitor::list_ads(ad_dir)
        .into_iter()
        .filter(|name| bar.contains(name))
        .take(MAX_BRANDING_SPONSORS)
        .filter_map(|name| std::fs::read(ad_dir.join(&name)).ok())
        .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes))
        .collect()
}

/// Feuer-und-vergiss-Push einer Branding-Nachricht (Sponsoren und/oder Logo) an
/// den badhub-Check-In (Phase 3 der Sponsor-Leiste). `label` erscheint nur im
/// Log. **Additiv**: Fehler (inkl. „badhub kennt den Endpunkt noch nicht" =
/// 404/400) werden nur geloggt und stören das Speichern nicht. Läuft
/// asynchron, damit das synchrone Command sofort zurückkehrt. Der Aufrufer hat
/// bereits geprüft, dass ein Badhub-Passwort gesetzt ist.
fn spawn_branding_push(
    live_url: String,
    password: String,
    msg: crate::badhub::payload::CheckinBrandingMessage,
    label: &'static str,
) {
    let url = crate::badhub::push::checkin_branding_url(&live_url);
    tauri::async_runtime::spawn(async move {
        let client = crate::badhub::push::build_client();
        match crate::badhub::push::push_checkin_branding(&client, &url, &password, &msg).await {
            Ok(()) => tracing::debug!("{label} an badhub-Check-In gesendet"),
            // badhub kennt den Endpunkt noch nicht (ältere Version) — kein Fehler.
            Err(crate::badhub::push::PushError::Status(404))
            | Err(crate::badhub::push::PushError::Status(400)) => tracing::info!(
                "badhub kennt den Check-In-Branding-Endpunkt noch nicht — {label} nicht gesendet"
            ),
            Err(e) => tracing::warn!("{label} konnte nicht an badhub gesendet werden: {e}"),
        }
    });
}

/// Schiebt die aktuellen Leisten-Sponsoren an den badhub-Check-In. Ohne
/// konfiguriertes Badhub-Passwort passiert nichts. Sendet **nur** das
/// `sponsors`-Feld — das Logo bleibt badhub-seitig unberührt.
fn push_bar_sponsors_to_badhub(app: &AppHandle, state: &State<'_, AppState>) {
    let (live_url, password, tournament_uuid) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (
            cfg.badhub.url.clone(),
            cfg.badhub.password.clone(),
            cfg.tournament_uuid_kanonisch(),
        )
    };
    // Kein Liveticker konfiguriert → kein Turnier, an das wir senden könnten.
    if password.is_empty() {
        return;
    }
    let sponsors = collect_bar_sponsors_b64(&monitor_ad_dir(app), &monitor_ad_bar_path(app));
    spawn_branding_push(
        live_url,
        password,
        crate::badhub::payload::CheckinBrandingMessage {
            sponsors: Some(sponsors),
            logo: None,
            tournament_uuid,
        },
        "Leisten-Sponsoren",
    );
}

/// Schiebt das Turnierlogo an den badhub-Check-In (Phase 3): einmalig beim
/// Speichern, wenn sich das Logo geändert hat — statt es alle 60 s im
/// Liveticker-`tset` mitzuschicken. Sendet **nur** das `logo`-Feld (leerer
/// String = badhub löscht das Logo); die Sponsoren bleiben unberührt. Ohne
/// Badhub-Passwort ein No-op.
fn push_logo_to_badhub(state: &State<'_, AppState>) {
    let (live_url, password, logo, tournament_uuid) = {
        let cfg = state.config.lock().expect("Config-Mutex nicht vergiftet");
        (
            cfg.badhub.url.clone(),
            cfg.badhub.password.clone(),
            cfg.tournament_logo.data.clone(),
            cfg.tournament_uuid_kanonisch(),
        )
    };
    if password.is_empty() {
        return;
    }
    spawn_branding_push(
        live_url,
        password,
        crate::badhub::payload::CheckinBrandingMessage {
            sponsors: None,
            logo: Some(logo),
            tournament_uuid,
        },
        "Turnierlogo",
    );
}

/// Markiert ein Werbebild als „auch klein in der Leiste zeigen" (`in_bar=true`)
/// oder entfernt die Markierung. Die Leiste (neben dem Turnierlogo) zeigt genau
/// die markierten Bilder — in der Regel 1–2 Sponsoren. Nach dem Speichern
/// werden die Sponsoren zusätzlich an den badhub-Check-In geschoben (Phase 3,
/// additiv/feuer-und-vergiss).
#[tauri::command]
pub fn set_court_ad_bar(
    app: AppHandle,
    state: State<'_, AppState>,
    file: String,
    in_bar: bool,
) -> Result<(), String> {
    if !crate::tablet::monitor::is_safe_image_name(&file) {
        return Err("Ungültiger Dateiname.".to_string());
    }
    let bar_path = monitor_ad_bar_path(&app);
    let mut bar = crate::tablet::monitor::read_ad_bar(&bar_path);
    if in_bar {
        bar.insert(file);
    } else {
        bar.remove(&file);
    }
    crate::tablet::monitor::write_ad_bar(&bar_path, &bar)
        .map_err(|e| format!("Leisten-Markierung speichern fehlgeschlagen: {e}"))?;
    push_bar_sponsors_to_badhub(&app, &state);
    Ok(())
}

/// Gibt ein Werbebild für die Stream-Werbung (OBS-Ebene `/stream/werbung`)
/// frei oder nimmt es heraus (Spec `stream-werbung`, ADR 0092).
///
/// Anders als [`set_court_ad_bar`] **kein** badhub-Push: Die Auswahl betrifft
/// nur die Stream-Ebene dieser Installation. In die Cloud kommt sie über den
/// Fingerabdruck des Monitor-Uploads (`relay_client::ad_abdruck_zeile`).
#[tauri::command]
pub fn set_court_ad_stream(app: AppHandle, file: String, in_stream: bool) -> Result<(), String> {
    stream_markierung_setzen(&monitor_ad_stream_path(&app), &file, in_stream)
        .map_err(|e| format!("Stream-Markierung speichern fehlgeschlagen: {e}"))
}

/// Kern von [`set_court_ad_stream`], ohne `AppHandle` prüfbar. Schreibt nur,
/// wenn sich die Menge ändert — `remove_court_ad` ruft das für jedes Bild,
/// auch für nie markierte.
fn stream_markierung_setzen(
    path: &std::path::Path,
    file: &str,
    in_stream: bool,
) -> Result<(), String> {
    if !crate::tablet::monitor::is_safe_image_name(file) {
        return Err("Ungültiger Dateiname.".to_string());
    }
    let mut menge = crate::tablet::monitor::read_ad_stream(path);
    let geaendert = if in_stream {
        menge.insert(file.to_string())
    } else {
        menge.remove(file)
    };
    if geaendert {
        crate::tablet::monitor::write_ad_stream(path, &menge).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Setzt den Anzeige-Stil eines Werbebilds für das Leerlauf-Vollbild:
/// Hintergrundfarbe und ob die Feldbezeichnung mit erscheint (Spec
/// `werbung-hintergrund-und-feld`).
///
/// Anders als [`set_court_ad_bar`] löst das **keinen** badhub-Push aus: Der
/// Stil betrifft nur die Anzeigeseiten dieser Installation, nicht das
/// Check-In-Branding.
#[tauri::command]
pub fn set_court_ad_style(
    app: AppHandle,
    file: String,
    bg: String,
    show_court: bool,
) -> Result<(), String> {
    if !crate::tablet::monitor::is_safe_image_name(&file) {
        return Err("Ungültiger Dateiname.".to_string());
    }
    // Strikt `#rrggbb` in Kleinbuchstaben — derselbe Wächter wie bei den
    // Hallen-Farben. Der Wert landet in einem `style`-Attribut; alles andere
    // wäre eine Einschleusstelle.
    let bg = bg.trim().to_ascii_lowercase();
    if !crate::hall_colors::ist_hex_farbe(&bg) {
        return Err("Farbe muss die Form #rrggbb haben.".to_string());
    }
    let style_path = monitor_ad_style_path(&app);
    let mut styles = crate::tablet::monitor::read_ad_style(&style_path);
    styles.insert(file, crate::tablet::monitor::AdStyle { bg, show_court });
    crate::tablet::monitor::write_ad_style(&style_path, &styles)
        .map_err(|e| format!("Werbe-Stil speichern fehlgeschlagen: {e}"))?;
    Ok(())
}

/// Setzt oder löscht das Anzeige-Label eines Werbebilds. Ein leerer
/// `label`-String entfernt den Eintrag aus der Labels-Datei.
#[tauri::command]
pub fn set_court_ad_label(app: AppHandle, file: String, label: String) -> Result<(), String> {
    if !crate::tablet::monitor::is_safe_image_name(&file) {
        return Err("Ungültiger Dateiname.".to_string());
    }
    // Label-Länge begrenzen — die UI rendert das in einem Dropdown,
    // ueberlanger Text wuerde nur stoeren. 80 Zeichen sind reichlich.
    let label = label.trim();
    if label.chars().count() > 80 {
        return Err("Anzeigename ist zu lang (max. 80 Zeichen).".to_string());
    }
    let labels_path = monitor_ad_labels_path(&app);
    let mut labels = crate::tablet::monitor::read_ad_labels(&labels_path);
    if label.is_empty() {
        labels.remove(&file);
    } else {
        labels.insert(file.clone(), label.to_string());
    }
    crate::tablet::monitor::write_ad_labels(&labels_path, &labels)
        .map_err(|e| format!("Labels speichern fehlgeschlagen: {e}"))
}

// ───────────────────────────── Court-Monitor-Geräte ───────────────────────

/// Die Kombi-Ausrichtung je Gerät für die Verwaltungsseite (ADR 0049):
/// `devices` trägt die gesetzten Ausrichtungen, `last` die zuletzt gewählte
/// als Vorbelegung für ein neues Kombi-Gerät.
///
/// Bewusst ein eigener Command und **kein** Feld an `MonitorDeviceInfo`: Das
/// ist ein Relay-Typ, die Kombi-Anzeige aber reiner LAN-Betrieb — und `last`
/// hätte an einem Pro-Gerät-Struct ohnehin keinen Platz.
#[tauri::command]
pub fn monitor_combo_dirs(app: AppHandle) -> crate::tablet::monitor::ComboDirStore {
    crate::tablet::monitor::read_combo_dirs(&monitor_combo_dir_path(&app))
}

/// Liefert die Court-Monitor-Geräte für die Verwaltungsseite. Im LAN-Modus
/// lokal aus Zuweisungen + Live-Pollzeiten gebaut, im Cloud-Modus die vom
/// Relay gemeldete Liste, im Doppelmodus beide vereint.
#[tauri::command]
pub fn monitor_devices(app: AppHandle, state: State<'_, AppState>) -> Vec<MonitorDeviceInfo> {
    let mode = state
        .config
        .lock()
        .expect("Config-Mutex nicht vergiftet")
        .connection_mode;
    // LAN-Liste: lokal aus Feld-Zuweisungen + Live-Pollzeiten.
    let lan_devices = || {
        let assignments = crate::tablet::monitor::read_assignments(&monitor_assignments_path(&app));
        let court_names = state.tablet.court_name_map();
        let seen = state.tablet.monitor_live_seen();
        relay_proto::build_device_list(&assignments, &court_names, &seen, now_ms())
    };
    let mut devices = match mode {
        ConnectionMode::Cloud => state.tablet.relay_monitor_devices(),
        ConnectionMode::Lan => lan_devices(),
        // Doppelmodus: LAN- und Cloud-Liste vereinen (Dedup über die
        // Geräte-ID, Online-Status der Quellen ge-ODER-t).
        ConnectionMode::LanAndCloud => {
            relay_proto::merge_device_lists(&lan_devices(), &state.tablet.relay_monitor_devices())
        }
    };
    // Explizite Halle je Gerät anhängen (host-seitig persistiert) – greift in
    // ALLEN Modi, auch Cloud (der Relay kennt die Hallen-Zuordnung nicht).
    let halls = crate::tablet::monitor::read_halls(&monitor_halls_path(&app));
    if !halls.is_empty() {
        for d in &mut devices {
            d.hall = halls.get(&d.id).cloned();
        }
    }
    devices
}

/// Legt für ein Monitor-Gerät explizit eine Halle (Hallenname) fest oder hebt
/// die Zuordnung auf (`None`). Damit lassen sich auch Geräte ohne Feld
/// (unzugewiesen, Info/Werbung/Kombi) bei Mehr-Hallen-Turnieren einer Halle
/// zuordnen und gruppieren.
#[tauri::command]
pub fn set_monitor_hall(
    app: AppHandle,
    device_id: String,
    hall: Option<String>,
) -> Result<(), String> {
    if device_id.is_empty() || device_id.len() > 64 {
        return Err("Ungültige Geräte-ID.".to_string());
    }
    if hall.as_deref().is_some_and(|h| h.len() > 128) {
        return Err("Hallenname zu lang.".to_string());
    }
    let path = monitor_halls_path(&app);
    let mut map = crate::tablet::monitor::read_halls(&path);
    match hall.map(|h| h.trim().to_string()).filter(|h| !h.is_empty()) {
        Some(h) => {
            map.insert(device_id, h);
        }
        None => {
            map.remove(&device_id);
        }
    }
    crate::tablet::monitor::write_halls(&path, &map).map_err(|e| e.to_string())
}

/// Weist ein Monitor-Gerät einem Target zu (Feld oder Info-Anzeige).
/// `target = None` hebt die Zuweisung auf (das Gerät zeigt dann wieder
/// die Kopplungs-Seite).
///
/// Frontend ruft so auf:
/// - Feld: `{ kind: "court", court_id: 5 }`
/// - Info-Übersicht: `{ kind: "info_overview" }`
/// - Info-Vorbereitung: `{ kind: "info_preparation" }`
/// - Aufheben: `null`
#[tauri::command]
pub fn assign_monitor(
    app: AppHandle,
    device_id: String,
    target: Option<relay_proto::MonitorTarget>,
    combo_vertical: Option<bool>,
) -> Result<(), String> {
    if device_id.is_empty() || device_id.len() > 64 {
        return Err("Ungültige Geräte-ID.".to_string());
    }
    crate::tablet::monitor::zuweisung_setzen(
        &monitor_assignments_path(&app),
        &device_id,
        target,
        combo_vertical,
    )
    .map_err(|e| e.to_string())
}

/// Entfernt ein **offline** Monitor-Gerät aus der Liste: vergisst den
/// Live-Eintrag und löscht eine eventuelle Zuweisung. Online-Geräte
/// werden abgelehnt (sie würden ohnehin beim nächsten Poll
/// zurückkommen, und ein versehentliches Entfernen soll ihre Zuweisung
/// nicht verlieren).
#[tauri::command]
pub fn forget_monitor_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
) -> Result<(), String> {
    if device_id.is_empty() || device_id.len() > 64 {
        return Err("Ungültige Geräte-ID.".to_string());
    }
    let now = crate::tablet::monitor::now_ms();
    if state.tablet.is_monitor_online(&device_id, now) {
        return Err("Online-Geräte können nicht entfernt werden.".to_string());
    }
    // Live-Eintrag vergessen.
    state.tablet.forget_monitor(&device_id);
    let _sperre = crate::tablet::monitor::geraete_dateien_sperren();
    // Zuweisung (falls vorhanden) aus der v3-Datei entfernen.
    let path = monitor_assignments_path(&app);
    let mut map = crate::tablet::monitor::read_assignments(&path);
    if map.remove(&device_id).is_some() {
        crate::tablet::monitor::write_assignments(&path, &map).map_err(|e| e.to_string())?;
    }
    // Ebenso eine explizite Hallen-Zuordnung entfernen, sonst sammeln sich
    // über viele Turniere verwaiste Einträge in der Hallen-Datei an.
    let halls_path = monitor_halls_path(&app);
    let mut halls = crate::tablet::monitor::read_halls(&halls_path);
    if halls.remove(&device_id).is_some() {
        crate::tablet::monitor::write_halls(&halls_path, &halls).map_err(|e| e.to_string())?;
    }
    // Und die Kombi-Ausrichtung (ADR 0049) — aus demselben Grund: sonst
    // taucht sie bei einer wiederverwendeten Geräte-ID überraschend wieder auf.
    let dir_path = monitor_combo_dir_path(&app);
    let mut dirs = crate::tablet::monitor::read_combo_dirs(&dir_path);
    if dirs.devices.remove(&device_id).is_some() {
        crate::tablet::monitor::write_combo_dirs(&dir_path, &dirs).map_err(|e| e.to_string())?;
    }
    tracing::info!("Court-Monitor: Gerät '{device_id}' aus der Liste entfernt");
    Ok(())
}

/// Schickt einem Monitor-Gerät einen Fernbefehl: `kind` ist `"reload"`
/// (Seite neu laden) oder `"identify"` (Feldnummer groß einblenden).
#[tauri::command]
pub fn monitor_command(
    state: State<'_, AppState>,
    device_id: String,
    kind: String,
) -> Result<(), String> {
    let cmd = match kind.as_str() {
        "reload" => MonitorCommandKind::Reload,
        "identify" => MonitorCommandKind::Identify,
        _ => return Err("Unbekannter Befehl.".to_string()),
    };
    state.tablet.set_monitor_command(&device_id, cmd);
    Ok(())
}

/// Fernseher an den Pi-Monitoren, deren Pi sich gerade meldet: Geräte-ID →
/// Zustand und zuletzt gegebener Befehl. Leer, solange kein Pi mit
/// CEC-Abfrage im Netz ist (ältere SD-Karten, Cloud-Monitore).
#[tauri::command]
pub fn monitor_tv_status(
    state: State<'_, AppState>,
) -> std::collections::HashMap<String, crate::tablet::tv::TvSicht> {
    state.tablet.tv().sicht(now_ms())
}

/// Schaltet die Fernseher der genannten Monitor-Geräte an oder aus. Der Pi
/// holt den Befehl bei seiner nächsten Abfrage ab (wenige Sekunden).
/// Liefert, wie viele Geräte den Befehl bekommen haben.
#[tauri::command]
pub fn monitor_tv_set(state: State<'_, AppState>, device_ids: Vec<String>, on: bool) -> usize {
    use crate::tablet::tv::TvSoll;
    let soll = if on { TvSoll::An } else { TvSoll::Aus };
    state.tablet.tv().setzen(&device_ids, soll, now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn einsatzrolle_hin_und_zurueck_und_unbekannt_abgelehnt() {
        use crate::tablet::officials::Einsatzrolle as E;
        for (r, t) in [(E::Beides, "beides"), (E::NurSr, "sr"), (E::NurAr, "ar")] {
            assert_eq!(rolle_str(r), t);
            assert_eq!(parse_rolle(t), Ok(r));
        }
        assert!(parse_rolle("chef").is_err());
    }

    // ─── Ansage-Ton aus dem Kern (Spec `ansage-ausgabegeraet`) ───────────

    #[test]
    fn seiten_stimme_folgt_der_sprache_der_ansage() {
        // PR 1b: Die Seiten-Ansage nimmt die gespeicherte Stimme ihrer
        // Sprache, nie die der anderen.
        let a = crate::config::AnnounceConfig {
            voice_de: "Microsoft Katja".to_string(),
            voice_en: "Microsoft Zira".to_string(),
            ..Default::default()
        };
        assert_eq!(seiten_stimme("de", &a), "Microsoft Katja");
        assert_eq!(seiten_stimme("en", &a), "Microsoft Zira");
        // Unbekannte Sprache → Deutsch (wie `ansage_stimme_spielen`).
        assert_eq!(seiten_stimme("fr", &a), "Microsoft Katja");
    }

    #[test]
    fn pcm_auftrag_gueltig_mit_art() {
        use crate::ansage_ton::Art;
        assert_eq!(
            pcm_auftrag_pruefen(Some("24000"), None, 4800).unwrap(),
            (24000, Art::Sprache)
        );
        assert_eq!(
            pcm_auftrag_pruefen(Some("48000"), Some("gong"), 2).unwrap(),
            (48000, Art::Gong)
        );
        assert_eq!(
            pcm_auftrag_pruefen(Some(" 8000 "), Some("sprache"), 2).unwrap(),
            (8000, Art::Sprache)
        );
        assert_eq!(
            pcm_auftrag_pruefen(Some("96000"), Some(""), 2).unwrap().0,
            96000
        );
    }

    #[test]
    fn pcm_auftrag_rate_ausserhalb_oder_fehlend_wird_abgelehnt() {
        for rate in [
            None,
            Some(""),
            Some("abc"),
            Some("7999"),
            Some("96001"),
            Some("-1"),
        ] {
            let e = pcm_auftrag_pruefen(rate, None, 2).unwrap_err();
            assert_eq!(e.code(), "ungueltig", "{rate:?}");
        }
    }

    #[test]
    fn pcm_auftrag_unbekannte_art_wird_abgelehnt() {
        assert_eq!(
            pcm_auftrag_pruefen(Some("24000"), Some("musik"), 2)
                .unwrap_err()
                .code(),
            "ungueltig"
        );
    }

    #[test]
    fn pcm_auftrag_laenge_deckel_und_gerade() {
        // Leer, ungerade, über 8 MiB.
        assert!(pcm_auftrag_pruefen(Some("24000"), None, 0).is_err());
        assert!(pcm_auftrag_pruefen(Some("24000"), None, 4801).is_err());
        assert!(pcm_auftrag_pruefen(Some("96000"), None, 8 * 1024 * 1024).is_ok());
        assert!(pcm_auftrag_pruefen(Some("96000"), None, 8 * 1024 * 1024 + 2).is_err());
        // 60-s-Deckel: bei 24 kHz sind 60 s genau 2 880 000 Bytes.
        assert!(pcm_auftrag_pruefen(Some("24000"), None, 2_880_000).is_ok());
        assert!(pcm_auftrag_pruefen(Some("24000"), None, 2_880_002).is_err());
    }

    #[test]
    fn ansage_segmente_werden_gekappt_und_leere_entfernt() {
        let lang = "x".repeat(MAX_ANSAGE_SEGMENT_LEN + 50);
        let aus = ansage_segmente_kappen(vec!["  Feld 1  ".to_string(), "   ".to_string(), lang]);
        assert_eq!(aus.len(), 2);
        assert_eq!(aus[0], "Feld 1");
        assert_eq!(aus[1].chars().count(), MAX_ANSAGE_SEGMENT_LEN);
        let viele = vec!["a".to_string(); MAX_ANSAGE_SEGMENTE + 5];
        assert_eq!(ansage_segmente_kappen(viele).len(), MAX_ANSAGE_SEGMENTE);
    }

    #[test]
    fn ausgabe_info_ist_camel_case() {
        let j = serde_json::to_value(AusgabeInfo {
            unterstuetzt: true,
            standard: Some("Lautsprecher".to_string()),
            gewaehlt: Some("USB-Box".to_string()),
            verfuegbar: false,
        })
        .unwrap();
        assert_eq!(
            j,
            serde_json::json!({
                "unterstuetzt": true,
                "standard": "Lautsprecher",
                "gewaehlt": "USB-Box",
                "verfuegbar": false
            })
        );
    }

    #[tokio::test]
    async fn ansage_stimme_spielen_ohne_text_ist_ungueltig() {
        let e = stimme_spielen_auf(
            vec!["  ".to_string()],
            "de".into(),
            String::new(),
            0.8,
            None,
        )
        .await
        .unwrap_err();
        assert!(e.starts_with("ungueltig:"), "{e}");
    }

    const BOX_ID: &str = "wasapi:{0.0.0.00000000}.{16f9a587-0000-4000-8000-000000000001}";

    fn mit_ausgabegeraet(id: &str, name: &str) -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.announce.output_device = id.to_string();
        cfg.announce.output_device_name = name.to_string();
        cfg
    }

    #[test]
    fn ausgabegeraet_leer_heisst_windows_standard() {
        let mut a = crate::config::AnnounceConfig::default();
        assert_eq!(ausgabegeraet_aus(&a), None);
        a.output_device = "   ".to_string();
        assert_eq!(ausgabegeraet_aus(&a), None);
        a.output_device = format!(" {BOX_ID} ");
        assert_eq!(ausgabegeraet_aus(&a).as_deref(), Some(BOX_ID));
    }

    #[test]
    fn ausgabe_wahl_leer_ist_standard_und_leert_den_namen() {
        assert_eq!(
            ausgabe_wahl_pruefen("", "USB-Box").unwrap(),
            (String::new(), String::new())
        );
        assert_eq!(
            ausgabe_wahl_pruefen("   ", "").unwrap(),
            (String::new(), String::new())
        );
    }

    #[test]
    fn ausgabe_wahl_gueltig_wird_gesaeubert() {
        let (id, name) =
            ausgabe_wahl_pruefen(&format!("  {BOX_ID} "), "  USB\u{7}-Box\n ").unwrap();
        assert_eq!(id, BOX_ID);
        assert_eq!(name, "USB-Box");
        // Genau an den Grenzen noch gültig.
        let lang_id = format!("wasapi:{}", "x".repeat(MAX_AUSGABE_ID_LEN - 7));
        let lang_name = "ä".repeat(MAX_AUSGABE_NAME_LEN);
        let (id, name) = ausgabe_wahl_pruefen(&lang_id, &lang_name).unwrap();
        assert_eq!(id.chars().count(), MAX_AUSGABE_ID_LEN);
        assert_eq!(name.chars().count(), MAX_AUSGABE_NAME_LEN);
    }

    #[test]
    fn ausgabe_wahl_ungueltig_wird_abgelehnt() {
        let faelle = [
            ("alsa:hw:0,0".to_string(), "x".to_string()),
            ("{0.0.0.00000000}.{abc}".to_string(), "x".to_string()),
            (
                format!("wasapi:{}", "x".repeat(MAX_AUSGABE_ID_LEN - 6)),
                "x".to_string(),
            ),
            ("wasapi:{a}\u{0}{b}".to_string(), "x".to_string()),
            (BOX_ID.to_string(), "n".repeat(MAX_AUSGABE_NAME_LEN + 1)),
        ];
        for (id, name) in faelle {
            let e = ausgabe_wahl_pruefen(&id, &name).unwrap_err();
            assert!(e.starts_with("ungueltig:"), "{e}");
        }
    }

    // ── TP-Datei-Automatik: Schreibpfad außerhalb des Setups (ADR 0098) ──

    const TP_A: &str = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA";
    const TP_B: &str = "9AA7FE89-0000-4000-8000-000000000001";

    fn mit_tp(kennung: &str, pfad: &str, stand: u64) -> AppConfig {
        let mut cfg = AppConfig {
            tournament_uuid: kennung.to_string(),
            ..Default::default()
        };
        cfg.checkin.tournament_uuid = kennung.to_string();
        cfg.tp_upload.path = pfad.to_string();
        cfg.tp_upload.tournament_uuid = kennung.to_string();
        cfg.tp_upload.stand = stand;
        cfg
    }

    #[test]
    fn keep_host_managed_fields_schuetzt_badhub_logo() {
        // badhub ist Master: ein übernommenes Logo überlebt das Speichern im Setup (auch
        // „Entfernen“ dort), nur die Hintergrundfarbe kommt aus dem Formular.
        let mut current = AppConfig::default();
        current.tournament_logo.data = "QkFESFVC".into();
        current.tournament_logo.mime = "image/png".into();
        current.tournament_logo.von_badhub = true;
        current.tournament_logo.badhub_md5 = "abc".into();
        let mut from_ui = AppConfig::default();
        from_ui.tournament_logo.background_color = "#000000".into();
        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.tournament_logo.data, "QkFESFVC");
        assert!(merged.tournament_logo.von_badhub);
        assert_eq!(merged.tournament_logo.badhub_md5, "abc");
        assert_eq!(merged.tournament_logo.background_color, "#000000");
        // Ohne badhub-Logo kann sich das Formular nicht selbst zum badhub-Logo erklären
        let mut eigenes = AppConfig::default();
        eigenes.tournament_logo.data = "RUlHRU4=".into();
        eigenes.tournament_logo.von_badhub = true;
        eigenes.tournament_logo.badhub_md5 = "x".into();
        let merged = keep_host_managed_fields(eigenes, &AppConfig::default());
        assert_eq!(merged.tournament_logo.data, "RUlHRU4=");
        assert!(!merged.tournament_logo.von_badhub);
        assert!(merged.tournament_logo.badhub_md5.is_empty());
    }

    #[test]
    fn keep_host_managed_fields_schuetzt_tp_bei_veraltetem_stand() {
        // AK18: Die Automatik hat Pfad und (nach bestätigter Rückfrage) die
        // Kennung gewechselt, während das Setup offen war. Dessen Formular
        // trägt noch den alten Zähler — und darf nichts davon zurückdrehen.
        let mut current = mit_tp(TP_B, r"D:\neu\b.TP", 3);
        current.tp_upload.finden_automatisch = false;
        let mut from_ui = mit_tp(TP_A, r"C:\alt\a.TP", 2);
        from_ui.tp_upload.auto_minutes = 30;
        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.tp_upload.path, r"D:\neu\b.TP");
        assert_eq!(merged.tp_upload.tournament_uuid, TP_B);
        assert!(!merged.tp_upload.finden_automatisch);
        assert_eq!(merged.tp_upload.stand, 3);
        assert_eq!(merged.tournament_uuid, TP_B);
        assert_eq!(merged.checkin.tournament_uuid, TP_B);
        // Was die Automatik nicht anfasst, kommt weiter aus dem Formular.
        assert_eq!(merged.tp_upload.auto_minutes, 30);
    }

    #[test]
    fn keep_host_managed_fields_laesst_setup_aenderung_bei_gleichem_stand() {
        let current = mit_tp(TP_A, r"C:\alt\a.TP", 2);
        let mut from_ui = mit_tp(TP_B, r"D:\hand\b.TP", 2);
        from_ui.tp_upload.finden_automatisch = false;
        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.tp_upload.path, r"D:\hand\b.TP");
        assert_eq!(merged.tp_upload.tournament_uuid, TP_B);
        assert!(!merged.tp_upload.finden_automatisch);
        assert_eq!(merged.tournament_uuid, TP_B);
    }

    #[test]
    fn identity_bundle_leert_tp_pfad() {
        // AK19: Der Pfad gilt je PC und enthält den Windows-Benutzernamen.
        let bundle = identity_bundle(mit_tp(TP_A, r"C:\Users\x\a.TP", 4));
        assert!(bundle.tp_upload.path.is_empty());
        assert!(bundle.tp_upload.tournament_uuid.is_empty());
        assert_eq!(bundle.tournament_uuid, TP_A, "die Kennung reist mit");
        assert!(bundle.tp_upload.finden_automatisch);
    }

    #[test]
    fn apply_imported_identity_behaelt_tp_pfad_dieses_pcs() {
        let mut current = mit_tp(TP_A, r"C:\hier\a.TP", 5);
        current.tp_upload.finden_automatisch = false;
        // Auch ein altes Bündel, das noch einen Pfad mitbringt, setzt sich nicht durch.
        let merged = apply_imported_identity(mit_tp(TP_A, r"E:\dort\a.TP", 1), &current);
        assert_eq!(merged.tp_upload.path, r"C:\hier\a.TP");
        assert_eq!(merged.tp_upload.tournament_uuid, TP_A);
        assert!(!merged.tp_upload.finden_automatisch);
        assert_eq!(merged.tp_upload.stand, 5);
    }

    #[test]
    fn pfadwechsel_loest_takt_wiederanlauf() {
        // AK13: Der Takt-Upload hielt an („Datei nicht gefunden"); die
        // Automatik bindet den neuen Pfad — der Halt löst sich, der Zähler
        // steigt, und Config-Datei und Arbeitsspeicher stimmen überein.
        let dir = tempfile::tempdir().unwrap();
        let datei = dir.path().join("config.json");
        let shared = Arc::new(Mutex::new(mit_tp(TP_A, r"C:\alt\a.TP", 0)));
        let status = Mutex::new(TpUploadStatus::default());
        status.lock().unwrap().takt.angehalten = Some("Datei nicht gefunden".into());

        let neu = tp_pfad_uebernehmen(&datei, &shared, &status, r"D:\neu\a.TP", TP_A, 0).unwrap();
        assert_eq!(neu.tp_upload.path, r"D:\neu\a.TP");
        assert_eq!(neu.tp_upload.stand, 1);
        assert_eq!(neu.tournament_uuid, TP_A, "die Kennung bleibt");
        assert_eq!(shared.lock().unwrap().tp_upload.path, r"D:\neu\a.TP");
        let gelesen = AppConfig::load_from(&datei).expect("Datei geschrieben");
        assert_eq!(gelesen.tp_upload.path, r"D:\neu\a.TP");
        assert!(status.lock().unwrap().takt.angehalten.is_none());
    }

    #[test]
    fn stille_uebernahme_prueft_in_der_sperre_ob_sie_noch_gilt() {
        // Zwischen Entscheidung und Schreiben wurde im Setup gespeichert:
        // Dann behält der Turnierleiter seine Wahl, nichts wird geschrieben.
        let dir = tempfile::tempdir().unwrap();
        let datei = dir.path().join("config.json");
        let status = Mutex::new(TpUploadStatus::default());
        let pruefe = |aendern: fn(&mut AppConfig)| {
            let mut cfg = mit_tp(TP_A, r"C:\alt\a.TP", 4);
            aendern(&mut cfg);
            let shared = Arc::new(Mutex::new(cfg.clone()));
            let r = tp_pfad_uebernehmen(&datei, &shared, &status, r"D:\neu\a.TP", TP_A, 4);
            assert!(r.is_err());
            assert_eq!(*shared.lock().unwrap(), cfg, "Config unverändert");
        };
        pruefe(|c| c.tp_upload.finden_automatisch = false); // Automatik ausgeschaltet
        pruefe(|c| c.tournament_uuid = TP_B.to_string()); // andere Kennung gespeichert
        pruefe(|c| c.tp_upload.stand = 5); // inzwischen anderswo geschrieben
        assert!(!datei.exists(), "nichts auf die Platte");
    }

    #[test]
    fn antwort_ja_uebernimmt_datei_und_kennung() {
        let mut cfg = mit_tp(TP_A, r"C:\alt\a.TP", 1);
        let frage = crate::tp_finden::Frage {
            pfad: r"D:\neu\b.TP".into(),
            name: "b.TP".into(),
            datei_guid: Some(TP_B.into()),
            eingetragen: TP_A.into(),
        };
        tp_antwort_anwenden(&mut cfg, &frage, true);
        assert_eq!(cfg.tp_upload.path, r"D:\neu\b.TP");
        assert_eq!(cfg.tp_upload.tournament_uuid, TP_B);
        assert_eq!(cfg.tournament_uuid, TP_B);
        assert_eq!(cfg.checkin.tournament_uuid, TP_B, "Check-In zieht mit");
        assert_eq!(cfg.tp_upload.stand, 2);
        assert!(cfg.tp_datei_fuer_turnier().is_some());
    }

    #[test]
    fn antwort_ja_ohne_kennung_bindet_nur_den_pfad() {
        let mut cfg = mit_tp(TP_A, "", 0);
        let frage = crate::tp_finden::Frage {
            pfad: r"D:\neu\ohne.TP".into(),
            name: "ohne.TP".into(),
            datei_guid: None,
            eingetragen: TP_A.into(),
        };
        tp_antwort_anwenden(&mut cfg, &frage, true);
        assert_eq!(cfg.tp_upload.path, r"D:\neu\ohne.TP");
        assert_eq!(cfg.tournament_uuid, TP_A, "die Kennung bleibt");
        assert!(cfg.tp_datei_fuer_turnier().is_some());
    }

    #[test]
    fn antwort_nein_schaltet_nur_die_automatik_aus() {
        let mut cfg = mit_tp(TP_A, r"C:\alt\a.TP", 1);
        let frage = crate::tp_finden::Frage {
            pfad: r"D:\neu\b.TP".into(),
            name: "b.TP".into(),
            datei_guid: Some(TP_B.into()),
            eingetragen: TP_A.into(),
        };
        tp_antwort_anwenden(&mut cfg, &frage, false);
        assert!(!cfg.tp_upload.finden_automatisch);
        assert_eq!(cfg.tp_upload.path, r"C:\alt\a.TP");
        assert_eq!(cfg.tournament_uuid, TP_A);
        assert_eq!(
            cfg.tp_upload.stand, 2,
            "auch das Nein zählt als Schreibvorgang"
        );
    }

    #[test]
    fn keep_host_managed_fields_preserves_the_output_device() {
        // Spec `ansage-ausgabegeraet`, Kriterium 20: Setup-Assistent und
        // Ansage-Einstellungen schicken ihren alten Stand zurück — das darf
        // die Gerätewahl weder löschen noch auf einen alten Wert setzen.
        let current = mit_ausgabegeraet(BOX_ID, "USB-Box");

        let mut from_ui = AppConfig::default();
        from_ui.announce.rate = 1.1;
        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.announce.rate, 1.1, "Einstellung wird übernommen");
        assert_eq!(merged.announce.output_device, BOX_ID);
        assert_eq!(merged.announce.output_device_name, "USB-Box");

        // Auch ein veralteter, anderer Wert aus dem Formular setzt sich nicht
        // durch — und „Standard" am PC bleibt Standard.
        let alt = mit_ausgabegeraet("wasapi:{alt}", "Alte Box");
        let merged = keep_host_managed_fields(alt, &AppConfig::default());
        assert!(merged.announce.output_device.is_empty());
        assert!(merged.announce.output_device_name.is_empty());
    }

    #[test]
    fn identity_bundle_strips_the_output_device() {
        // Kriterium 21: Die Gerätewahl gilt je PC und reist nicht mit.
        let bundle = identity_bundle(mit_ausgabegeraet(BOX_ID, "USB-Box"));
        assert!(bundle.announce.output_device.is_empty());
        assert!(bundle.announce.output_device_name.is_empty());
    }

    #[test]
    fn apply_imported_identity_keeps_the_output_device_of_this_pc() {
        // Kriterium 21: Import behält die Wahl des Ziel-PCs — auch wenn das
        // Bündel (alt oder von Hand gebaut) eine eigene mitbringt, und auch
        // wenn hier „Standard" gilt.
        let current = mit_ausgabegeraet(BOX_ID, "USB-Box");
        let merged = apply_imported_identity(AppConfig::default(), &current);
        assert_eq!(merged.announce.output_device, BOX_ID);
        assert_eq!(merged.announce.output_device_name, "USB-Box");

        let fremd = mit_ausgabegeraet("wasapi:{fremd}", "Fremde Box");
        let merged = apply_imported_identity(fremd.clone(), &current);
        assert_eq!(merged.announce.output_device, BOX_ID);
        assert_eq!(merged.announce.output_device_name, "USB-Box");

        let merged = apply_imported_identity(fremd, &AppConfig::default());
        assert!(merged.announce.output_device.is_empty());
        assert!(merged.announce.output_device_name.is_empty());
    }

    #[test]
    fn ansage_slave_erbt_keine_geraetewahl() {
        // Kriterium 22: Ein Ansage-Slave erbt vom Master nur die Azure-Daten
        // (`AzureTtsShare`, ADR 0003) — nichts aus `announce`. Strukturell
        // festgehalten: Taucht im geteilten Typ je ein Geräte-Feld auf,
        // schlägt dieser Test an.
        let j = serde_json::to_value(share("k", "westeurope")).unwrap();
        let mut felder: Vec<&str> = j.as_object().unwrap().keys().map(String::as_str).collect();
        felder.sort_unstable();
        // Seit Spec `ansage-elevenlabs` erbt er zusätzlich Dienstwahl und
        // ElevenLabs-Zugang — das sind Ansage-, keine Geräte-Felder.
        assert_eq!(
            felder,
            [
                "dienst",
                "discipline_voices",
                "elevenlabs_key",
                "elevenlabs_voice",
                "gemini_key",
                "gemini_voice",
                "key",
                "openai_key",
                "openai_voice",
                "openrouter_key",
                "openrouter_voices",
                "region",
                "teile",
                "voice"
            ]
        );
    }

    fn local_az(enabled: bool, key: &str, region: &str) -> crate::config::AzureTtsConfig {
        crate::config::AzureTtsConfig {
            enabled,
            region: region.into(),
            key: key.into(),
            voice: "lokal-stimme".into(),
            discipline_voices: std::collections::HashMap::new(),
            ..Default::default()
        }
    }

    fn share(key: &str, region: &str) -> relay_proto::AzureTtsShare {
        relay_proto::AzureTtsShare {
            region: region.into(),
            key: key.into(),
            voice: "master-stimme".into(),
            discipline_voices: std::collections::HashMap::new(),
            ..Default::default()
        }
    }

    /// AppConfig mit gesetzter install_id + Secrets (Struct-Update, damit
    /// clippy nicht über Feld-Zuweisung nach Default::default() meckert).
    fn cfg_id(
        install_id: &str,
        btp_pw: Option<&str>,
        badhub_pw: &str,
        azure_key: &str,
    ) -> AppConfig {
        AppConfig {
            install_id: install_id.into(),
            btp: crate::config::BtpConfig {
                password: btp_pw.map(Into::into),
                ..Default::default()
            },
            badhub: crate::config::BadhubConfig {
                password: badhub_pw.into(),
                ..Default::default()
            },
            azure_tts: crate::config::AzureTtsConfig {
                key: azure_key.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn identity_bundle_strips_all_secrets_keeps_install_id() {
        // ADR 0006: Export-Bündel trägt die install_id, aber KEINE Secrets
        // (BTP-/Badhub-Passwort, Azure-Key).
        let bundle = identity_bundle(cfg_id(
            "inst-xyz",
            Some("btp-geheim"),
            "badhub-geheim",
            "azure-geheim",
        ));
        assert_eq!(bundle.install_id, "inst-xyz");
        assert_eq!(bundle.btp.password, None);
        assert!(bundle.badhub.password.is_empty());
        assert!(bundle.azure_tts.key.is_empty(), "Azure-Key darf nie raus");
    }

    #[test]
    fn elevenlabs_schluessel_geht_nie_ins_buendel_und_bleibt_beim_import() {
        let mut cfg = AppConfig::default();
        cfg.azure_tts.elevenlabs_key = "el-geheim".into();
        cfg.azure_tts.openai_key = "oa-geheim".into();
        cfg.azure_tts.gemini_key = "gm-geheim".into();
        cfg.azure_tts.openrouter_key = "or-geheim".into();
        cfg.azure_tts.dienst = "elevenlabs_v2".into();
        let bundle = identity_bundle(cfg.clone());
        assert!(bundle.azure_tts.elevenlabs_key.is_empty());
        assert!(bundle.azure_tts.openai_key.is_empty());
        assert!(bundle.azure_tts.gemini_key.is_empty());
        assert!(bundle.azure_tts.openrouter_key.is_empty());
        assert_eq!(
            bundle.azure_tts.dienst, "elevenlabs_v2",
            "Wahl ist kein Secret"
        );
        let merged = apply_imported_identity(bundle, &cfg);
        assert_eq!(merged.azure_tts.elevenlabs_key, "el-geheim");
        assert_eq!(merged.azure_tts.openai_key, "oa-geheim");
        assert_eq!(merged.azure_tts.gemini_key, "gm-geheim");
        assert_eq!(merged.azure_tts.openrouter_key, "or-geheim");
    }

    #[test]
    fn saving_settings_does_not_revert_the_paired_device_list() {
        // Die Einstellungsseite schickt IHREN Stand der ganzen Config
        // zurück — aufgenommen, als die Seite geöffnet wurde. Die
        // Geräteliste wächst aber am Host (Kopplung). Ohne Schutz würde
        // folgender Ablauf das frisch gekoppelte Gerät wieder aussperren:
        // Einstellungen öffnen → Tablet koppeln → in den Einstellungen
        // irgendetwas speichern.
        let mut current = AppConfig::default();
        current.tl_web.enabled = true;
        current.tl_web.devices.push(crate::config::TlDevice {
            id: "dev-frisch".to_string(),
            token: "tok-frisch".to_string(),
            label: "gerade gekoppelt".to_string(),
            created_at_ms: 2,
            hall: String::new(),
            profile_id: String::new(),
        });

        // Der Stand aus dem Fenster kennt das Gerät noch nicht.
        let mut from_ui = AppConfig::default();
        from_ui.tl_web.enabled = true;
        from_ui.badhub.url = "geändert".to_string();

        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.badhub.url, "geändert", "Einstellung wird übernommen");
        assert_eq!(
            merged.tl_web.devices.len(),
            1,
            "das inzwischen gekoppelte Gerät bleibt"
        );
        assert_eq!(merged.tl_web.devices[0].token, "tok-frisch");
    }

    #[test]
    fn the_wizard_cannot_wipe_the_hall_layouts() {
        // Die Hallen-Anordnung wird auf der Felderübersicht gepflegt, nicht
        // im Assistenten — dessen Speichern darf sie nicht zurücksetzen
        // (dieselbe Falle wie bei der Geräteliste oben).
        let mut current = AppConfig::default();
        current.hall_layouts.push(crate::config::HallLayoutConfig {
            hall: "H1".into(),
            columns: 2,
            origin: crate::config::LayoutOrigin::BottomLeft,
            serpentine: false,
            vertical: true,
        });
        let incoming = AppConfig::default(); // Wizard-Stand ohne Layouts
        let ergebnis = keep_host_managed_fields(incoming, &current);
        assert_eq!(ergebnis.hall_layouts, current.hall_layouts);
    }

    #[test]
    fn the_wizard_cannot_wipe_the_hall_colors() {
        // Die Hallen-Farben werden auf der Felderübersicht gepflegt, nicht im
        // Assistenten — dessen Speichern darf die Übersteuerungen nicht
        // zurücksetzen (dieselbe Falle wie bei hall_layouts).
        let mut current = AppConfig::default();
        current
            .upsert_hall_color("Nord", crate::hall_colors::HALL_PALETTE[2])
            .unwrap();
        let incoming = AppConfig::default(); // Wizard-Stand ohne Farben
        let ergebnis = keep_host_managed_fields(incoming, &current);
        assert_eq!(ergebnis.hall_colors, current.hall_colors);
    }

    #[test]
    fn apply_imported_identity_keeps_hall_colors_when_bundle_has_none() {
        // Ein Identitäts-Bündel aus einer Version vor den Hallen-Farben trägt
        // ein leeres Feld — das heißt „unbekannt", nicht „absichtlich
        // gelöscht" (dasselbe Muster wie hall_layouts).
        let mut current = AppConfig::default();
        current
            .upsert_hall_color("Nord", crate::hall_colors::HALL_PALETTE[5])
            .unwrap();
        let bundle = AppConfig::default();
        let ergebnis = apply_imported_identity(bundle, &current);
        assert_eq!(ergebnis.hall_colors, current.hall_colors);
    }

    #[test]
    fn the_wizard_cannot_wipe_the_hall_prefill() {
        // Die Hallen-Vorverteilung wird ausschließlich in TL-Web geschaltet
        // (Spec hallen-vorverteilung E-TLW) — der Assistent kennt das Feld
        // nicht und schickt beim Speichern den serde-Default (aus, 0).
        // Ohne Schutz wäre jedes Wizard-Speichern ein stilles Abschalten.
        let mut current = AppConfig::default();
        current.hall_prefill.enabled = true;
        current.hall_prefill.window = 7;
        let incoming = AppConfig::default(); // Wizard-Stand ohne hall_prefill
        let ergebnis = keep_host_managed_fields(incoming, &current);
        assert!(ergebnis.hall_prefill.enabled);
        assert_eq!(ergebnis.hall_prefill.window, 7);
    }

    #[test]
    fn turning_the_feature_off_still_clears_the_devices() {
        // Gegenprobe: Der Schutz darf keine Einbahnstraße sein. Schaltet
        // die Turnierleitung die Oberfläche aus, sollen die Zugänge auch
        // wirklich verschwinden.
        let mut current = AppConfig::default();
        current.tl_web.enabled = true;
        current.tl_web.devices.push(crate::config::TlDevice {
            id: "dev".to_string(),
            token: "tok".to_string(),
            label: "l".to_string(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        });

        let from_ui = AppConfig::default(); // tl_web aus
        let merged = keep_host_managed_fields(from_ui, &current);
        assert!(!merged.tl_web.enabled);
        assert!(
            merged.tl_web.devices.is_empty(),
            "Ausschalten entzieht die Zugänge"
        );
    }

    #[test]
    fn identity_bundle_strips_tl_device_tokens() {
        // ADR 0012: Ein Identitäts-Umzug nimmt die Turnierleitungs-Geräte
        // NICHT mit. Sonst bliebe der alte PC über die exportierten Tokens
        // schreibberechtigt, und ein weitergegebenes Bündel wäre zugleich
        // ein Satz gültiger Zugänge. Die Geräte koppeln sich am neuen PC
        // neu — ein QR-Scan je Gerät.
        let mut cfg = cfg_id("inst-xyz", None, "", "");
        cfg.tl_web.enabled = true;
        cfg.tl_web.devices.push(crate::config::TlDevice {
            id: "dev-1".to_string(),
            token: "tok-geheim".to_string(),
            label: "Tablet TL".to_string(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        });

        let bundle = identity_bundle(cfg);
        assert!(
            bundle.tl_web.devices.is_empty(),
            "TL-Gerätetokens dürfen nie exportiert werden"
        );
        // Der Schalter selbst darf mitwandern — er ist kein Geheimnis, und
        // der neue PC soll die Oberfläche nicht erst wieder suchen müssen.
        assert!(bundle.tl_web.enabled);
        // Und die Identität bleibt, das ist der Zweck des Umzugs.
        assert_eq!(bundle.install_id, "inst-xyz");
    }

    #[test]
    fn apply_imported_identity_keeps_locally_paired_tl_devices() {
        // Das Bündel trägt nie Geräte (identity_bundle löscht sie). Ohne
        // Rückgabe des lokalen Stands würde ein Import die am NEUEN PC
        // bereits gekoppelten Geräte löschen — der typische Ablauf ist ja:
        // neuen PC einrichten, Tablets koppeln, dann die Identität holen.
        // Dieselbe Regel wie bei den Passwörtern.
        let mut current = cfg_id("inst-alt", None, "", "");
        current.tl_web.enabled = true;
        current.tl_web.devices.push(crate::config::TlDevice {
            id: "dev-lokal".to_string(),
            token: "tok-lokal".to_string(),
            label: "Tablet TL".to_string(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        });
        let imported = cfg_id("inst-neu", None, "", "");

        let merged = apply_imported_identity(imported, &current);
        assert_eq!(merged.install_id, "inst-neu", "Identität wird übernommen");
        assert_eq!(
            merged.tl_web.devices.len(),
            1,
            "lokal gekoppelte Geräte bleiben"
        );
        assert_eq!(merged.tl_web.devices[0].token, "tok-lokal");
    }

    #[test]
    fn apply_imported_identity_keeps_current_secrets() {
        // Import übernimmt die Identität, behält aber die lokal gesetzten
        // Secrets (Bündel enthält keine).
        let current = cfg_id(
            "inst-alt",
            Some("aktuell-btp"),
            "aktuell-badhub",
            "aktuell-azure",
        );
        let imported = cfg_id("inst-neu", None, "", "");
        let merged = apply_imported_identity(imported, &current);
        assert_eq!(merged.install_id, "inst-neu");
        assert_eq!(merged.btp.password.as_deref(), Some("aktuell-btp"));
        assert_eq!(merged.badhub.password, "aktuell-badhub");
        assert_eq!(merged.azure_tts.key, "aktuell-azure");
    }

    #[test]
    fn apply_imported_identity_mirrors_tournament_guid_to_root() {
        // I2: Ein Bündel, dessen Turnier-GUID nur im alten Check-In-Feld
        // steht (z. B. exportiert vor ADR 0054, oder von Hand editiert),
        // muss nach dem Import auch am Wurzelfeld ankommen — sonst prüft
        // `pruefe_startbedingungen` (liest nur die Wurzel) fälschlich als
        // fehlend, obwohl die GUID im Bündel steht.
        let current = cfg_id("inst-alt", None, "", "");
        let mut imported = cfg_id("inst-neu", None, "", "");
        imported.checkin.tournament_uuid = "0ea5fd86-a64f-4445-a8de-bae3dbf762ba".to_string();
        let merged = apply_imported_identity(imported, &current);
        assert_eq!(
            merged.tournament_uuid.to_uppercase(),
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"
        );
        assert_eq!(merged.tournament_uuid, merged.checkin.tournament_uuid);
    }

    #[test]
    fn apply_imported_identity_keeps_hall_layouts_when_bundle_has_none() {
        // Bündel aus einer Version vor Task 9/11 (oder eins ohne Raster
        // eingerichtet) trägt ein leeres `hall_layouts` — das darf die am
        // aktuellen PC eingerichteten Raster NICHT stillschweigend löschen.
        let mut current = cfg_id("inst-alt", None, "", "");
        current.hall_layouts.push(crate::config::HallLayoutConfig {
            hall: "Halle A".to_string(),
            columns: 3,
            origin: crate::config::LayoutOrigin::BottomLeft,
            serpentine: false,
            vertical: false,
        });
        let imported = cfg_id("inst-neu", None, "", "");

        let merged = apply_imported_identity(imported, &current);
        assert_eq!(merged.install_id, "inst-neu", "Identität wird übernommen");
        assert_eq!(
            merged.hall_layouts.len(),
            1,
            "lokal eingerichtete Raster bleiben, wenn das Bündel keine trägt"
        );
        assert_eq!(merged.hall_layouts[0].hall, "Halle A");
    }

    #[test]
    fn apply_imported_identity_takes_bundle_hall_layouts_when_present() {
        // Trägt das Bündel eigene Raster, gelten die (echter Umzug einer
        // Installation, die das Raster schon eingerichtet hatte) — nicht die
        // am neuen PC ggf. schon vorhandenen.
        let mut current = cfg_id("inst-alt", None, "", "");
        current.hall_layouts.push(crate::config::HallLayoutConfig {
            hall: "Halle Alt".to_string(),
            columns: 2,
            origin: crate::config::LayoutOrigin::TopRight,
            serpentine: true,
            vertical: true,
        });
        let mut imported = cfg_id("inst-neu", None, "", "");
        imported.hall_layouts.push(crate::config::HallLayoutConfig {
            hall: "Halle Neu".to_string(),
            columns: 4,
            origin: crate::config::LayoutOrigin::BottomLeft,
            serpentine: false,
            vertical: false,
        });

        let merged = apply_imported_identity(imported, &current);
        assert_eq!(
            merged.hall_layouts.len(),
            1,
            "das importierte Raster gilt, nicht das lokale"
        );
        assert_eq!(merged.hall_layouts[0].hall, "Halle Neu");
    }

    /// Minimales Panel-Profil für Identitäts-/Persistenz-Tests (Spec
    /// tl-web-panelsystem).
    fn profile(id: &str) -> crate::config::TlPanelProfile {
        crate::config::TlPanelProfile {
            id: id.to_string(),
            name: format!("Profil {id}"),
            panels: Vec::new(),
            display: crate::config::TlDisplaySettings::default(),
            updated_at_ms: 1,
            ..Default::default()
        }
    }

    #[test]
    fn identity_bundle_strips_tl_device_profile_ids() {
        // Regressionsschutz: identity_bundle löscht die komplette
        // devices-Liste (ADR 0012) — das nimmt jede darin gespeicherte
        // profile_id automatisch mit, ohne dass ein eigener Schritt nötig
        // wäre. Dieser Test verankert genau diese implizite Garantie.
        let mut cfg = cfg_id("inst-xyz", None, "", "");
        cfg.tl_web.enabled = true;
        cfg.tl_web.profiles.push(profile("profil-a"));
        cfg.tl_web.devices.push(crate::config::TlDevice {
            id: "dev-1".to_string(),
            token: "tok-geheim".to_string(),
            label: "Tablet TL".to_string(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: "profil-a".to_string(),
        });

        let bundle = identity_bundle(cfg);
        assert!(
            bundle.tl_web.devices.is_empty(),
            "mit den Geräten verschwindet auch jede profile_id"
        );
    }

    #[test]
    fn identity_bundle_keeps_profile_catalog() {
        // Anders als die Geräte-Tokens ist der Profil-KATALOG kein
        // Zugang/Secret — er wandert beim Identitäts-Umzug mit (ADR 0025),
        // wie `hall_layouts`.
        let mut cfg = cfg_id("inst-xyz", None, "", "");
        cfg.tl_web.profiles.push(profile("profil-a"));
        cfg.tl_web.default_profile_id = "profil-a".to_string();

        let bundle = identity_bundle(cfg);
        assert_eq!(bundle.tl_web.profiles.len(), 1, "Katalog bleibt erhalten");
        assert_eq!(bundle.tl_web.profiles[0].id, "profil-a");
        assert_eq!(bundle.tl_web.default_profile_id, "profil-a");
    }

    #[test]
    fn apply_imported_identity_keeps_profiles_when_bundle_has_none() {
        // Bündel aus einer Version vor diesem Feature (oder eins ohne
        // eingerichtete Profile) trägt ein leeres `profiles` — das darf die
        // am aktuellen PC eingerichteten Profile NICHT stillschweigend
        // löschen (Muster hall_layouts, ADR 0025).
        let mut current = cfg_id("inst-alt", None, "", "");
        current.tl_web.profiles.push(profile("profil-lokal"));
        current.tl_web.default_profile_id = "profil-lokal".to_string();
        let imported = cfg_id("inst-neu", None, "", "");

        let merged = apply_imported_identity(imported, &current);
        assert_eq!(merged.install_id, "inst-neu", "Identität wird übernommen");
        assert_eq!(
            merged.tl_web.profiles.len(),
            1,
            "lokal eingerichtete Profile bleiben, wenn das Bündel keine trägt"
        );
        assert_eq!(merged.tl_web.profiles[0].id, "profil-lokal");
        assert_eq!(merged.tl_web.default_profile_id, "profil-lokal");
    }

    #[test]
    fn apply_imported_identity_takes_bundle_profiles_when_present() {
        // Trägt das Bündel eigene Profile, gelten die (echter Umzug einer
        // Installation, die den Katalog schon eingerichtet hatte) — nicht
        // die am neuen PC ggf. schon vorhandenen. `default_profile_id`
        // folgt demselben Katalog, sonst zeigte er womöglich auf eine
        // Kennung, die im übernommenen Katalog gar nicht existiert.
        let mut current = cfg_id("inst-alt", None, "", "");
        current.tl_web.profiles.push(profile("profil-alt"));
        current.tl_web.default_profile_id = "profil-alt".to_string();
        let mut imported = cfg_id("inst-neu", None, "", "");
        imported.tl_web.profiles.push(profile("profil-neu"));
        imported.tl_web.default_profile_id = "profil-neu".to_string();

        let merged = apply_imported_identity(imported, &current);
        assert_eq!(
            merged.tl_web.profiles.len(),
            1,
            "der importierte Katalog gilt, nicht der lokale"
        );
        assert_eq!(merged.tl_web.profiles[0].id, "profil-neu");
        assert_eq!(merged.tl_web.default_profile_id, "profil-neu");
    }

    #[test]
    fn keep_host_managed_fields_preserves_the_tls_settings() {
        // ADR 0047: `tls` wird von Hand in der `config.json` geschaltet, der
        // Setup-Assistent kennt das Feld nicht. Ohne Schutz schickte er den
        // serde-Default zurück (`enabled: true`, Port 8443) — wer TLS
        // abgeschaltet oder den Port verlegt hat, bekäme das beim nächsten
        // Speichern einer beliebigen Einstellung stumm zurückgesetzt.
        // Dieselbe Falle wie zuvor bei `hall_prefill` und `hall_colors`.
        let current = AppConfig {
            tls: crate::config::TlsConfig {
                enabled: false,
                port: 9443,
            },
            ..Default::default()
        };

        let mut from_ui = AppConfig::default();
        from_ui.badhub.url = "geändert".to_string();

        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.badhub.url, "geändert", "Einstellung wird übernommen");
        assert!(
            !merged.tls.enabled,
            "abgeschaltetes TLS darf nicht stumm wieder angehen"
        );
        assert_eq!(merged.tls.port, 9443, "und der verlegte Port bleibt liegen");
    }

    #[test]
    fn keep_host_managed_fields_preserves_the_slave_mux() {
        // Der Schalter reist nur im Teil „Global" (`config_teile`). Wer die
        // ganze Config speichert, kennt ihn nicht und schickte die Vorgabe —
        // mitten im Turnier wechselten die Geräte der fernen Halle ihre
        // Adresse, und unbestätigte Ergebnisse gingen verloren.
        let current = AppConfig {
            slave_mux: crate::config::SlaveMuxConfig {
                enabled: false,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut from_ui = AppConfig::default();
        from_ui.badhub.url = "geändert".to_string();

        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.badhub.url, "geändert", "Einstellung wird übernommen");
        assert!(
            !merged.slave_mux.enabled,
            "eine bewusst ausgeschaltete Bündelung darf nicht stumm angehen"
        );
    }

    #[test]
    fn keep_host_managed_fields_preserves_the_locked_courts() {
        // Spec `tl-web-felder-sperren`, E5 — und zugleich ein offener Bug aus
        // der Roadmap: Der Setup-Assistent schickt den beim Öffnen
        // aufgenommenen Stand zurück (`SetupWizard.tsx`), und
        // `keep_host_managed_fields` schützte die Sperrliste NICHT — anders
        // als `tl_web.devices`, `hall_layouts`, `hall_prefill` und
        // `hall_colors`.
        //
        // Bisher fiel das kaum auf, weil nur am PC gesperrt wurde. Sobald die
        // Turnierleitung aus der Halle sperrt, wird daraus der teuerste
        // Fehlerfall überhaupt: Feld sperren, jemand speichert am PC eine
        // Einstellung, die Sperre ist still weg — und die Automatik legt ein
        // Spiel auf das kaputte Feld.
        let current = AppConfig {
            locked_courts: vec![3, 7],
            locked_courts_tournament: "Köpi-Cup 2026".to_string(),
            ..Default::default()
        };

        // Der Stand aus dem Fenster kennt die Sperre nicht (sie entstand
        // danach, am Tablet).
        let mut from_ui = AppConfig::default();
        from_ui.badhub.url = "geändert".to_string();

        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.badhub.url, "geändert", "Einstellung wird übernommen");
        assert_eq!(
            merged.locked_courts,
            vec![3, 7],
            "die inzwischen gesetzte Sperre bleibt"
        );
        assert_eq!(
            merged.locked_courts_tournament, "Köpi-Cup 2026",
            "und ihr Turnierbezug ebenso — sonst gälte sie als „unbekannt“ \
             und überlebte den nächsten Turnierwechsel"
        );
    }

    #[test]
    fn auto_assign_status_meldet_die_pause_nur_bei_eingeschalteter_automatik() {
        // Der Desktop-Hinweis „Automatik pausiert" mit „Fortsetzen" darf nur
        // erscheinen, wenn es etwas fortzusetzen gibt.
        let tablet = TabletState::default();
        let mut cfg = AppConfig::default();
        cfg.auto_assign.enabled = true;
        assert_eq!(
            auto_assign_status_aus(&cfg, &tablet),
            AutoAssignStatus {
                enabled: true,
                paused: false
            }
        );
        tablet.load_auto_assign_pause(true, "Köpi-Cup");
        assert_eq!(
            auto_assign_status_aus(&cfg, &tablet),
            AutoAssignStatus {
                enabled: true,
                paused: true
            }
        );
        cfg.auto_assign.enabled = false;
        assert_eq!(
            auto_assign_status_aus(&cfg, &tablet),
            AutoAssignStatus {
                enabled: false,
                paused: false
            },
            "ausgeschaltet ⇒ kein Hinweis, auch wenn noch eine Pause gemerkt ist"
        );
    }

    #[test]
    fn fortsetzen_am_pc_geht_den_gesperrten_schreibpfad_und_hebt_die_pause_auf() {
        // Desktop-Knopf „Fortsetzen": dieselbe Funktion wie die TL-Aktion,
        // über `mutate_config_at` — Datei und Arbeitsspeicher stimmen danach.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let shared = Arc::new(Mutex::new(AppConfig {
            auto_assign_paused: true,
            auto_assign_paused_tournament: "Köpi-Cup".to_string(),
            ..AppConfig::default()
        }));
        let tablet = TabletState::default();
        tablet.load_auto_assign_pause(true, "Köpi-Cup");
        tablet
            .persist_auto_assign_pause(false, |anwenden| {
                mutate_config_at(&path, &shared, |cfg| {
                    anwenden(cfg);
                    Ok(())
                })
                .map(|_| ())
            })
            .unwrap();
        assert!(!tablet.auto_assign_paused());
        let gespeichert = AppConfig::load_from(&path).unwrap();
        assert!(!gespeichert.auto_assign_paused);
        assert!(gespeichert.auto_assign_paused_tournament.is_empty());
        assert!(!shared.lock().unwrap().auto_assign_paused);
    }

    /// Regression (Roadmap 06.09.2026, Spec hotfix-ohne-neustart G7): Die im
    /// TL-Web gesetzte Pause der Feldvergabe überlebt den Prozesswechsel bei
    /// einem Update. Zwei „Prozesse" — getrennte `TabletState`, verbunden nur
    /// über die Datei — und der Weg, den `start_sync_kern` geht.
    #[test]
    fn pause_der_automatik_ueberlebt_den_wiederanlauf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");

        // Alte Version: Die Turnierleitung pausiert die Automatik.
        {
            let shared = Arc::new(Mutex::new(AppConfig::default()));
            let tablet = TabletState::default();
            tablet
                .persist_auto_assign_pause(true, |anwenden| {
                    mutate_config_at(&path, &shared, |cfg| {
                        anwenden(cfg);
                        Ok(())
                    })
                    .map(|_| ())
                })
                .unwrap();
            assert!(tablet.auto_assign_paused());
        }

        // Neue Version: Konfiguration von der Platte, frischer Zustand.
        let geladen = AppConfig::load_from(&path).unwrap();
        assert!(geladen.auto_assign_paused, "die Pause steht in der Datei");
        let tablet = TabletState::default();
        assert!(!tablet.auto_assign_paused());
        tablet.load_auto_assign_pause(
            geladen.auto_assign_paused,
            &geladen.auto_assign_paused_tournament,
        );
        assert!(tablet.auto_assign_paused());
        // Der erste Snapshot desselben Turniers hebt sie nicht auf.
        tablet.bind_auto_assign_pause(&geladen.auto_assign_paused_tournament);
        assert!(
            tablet.auto_assign_paused(),
            "nach dem Wiederanlauf vergibt die Automatik weiter keine Felder"
        );
    }

    fn frischer_marker() -> crate::update::ResumeMarker {
        crate::update::ResumeMarker {
            running: true,
            written_ms: 5_000,
            from_version: "0.9.0".into(),
        }
    }

    fn startbare_config() -> AppConfig {
        let mut cfg = AppConfig {
            connection_mode: crate::config::ConnectionMode::Lan,
            tournament_uuid: "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".into(),
            ..AppConfig::default()
        };
        cfg.badhub.password = "geheim".into();
        cfg
    }

    #[test]
    fn kern_wiederanlauf_startet_bei_frischem_marker() {
        let cfg = startbare_config();
        assert_eq!(pruefe_startbedingungen(&cfg), Ok(()));
        assert_eq!(
            wiederanlauf_plan(Some(&frischer_marker()), Ok(&cfg)),
            WiederanlaufPlan::Starten { stop_ms: 5_000 },
            "der Schreibzeitpunkt des Markers ist der Anfang der Lücke"
        );
        // Ohne Marker (kein Update, Übertragung lief nicht, Marker zu alt —
        // das entscheidet `take_resume_marker`) passiert nichts.
        assert_eq!(wiederanlauf_plan(None, Ok(&cfg)), WiederanlaufPlan::Nichts);
        assert_eq!(
            wiederanlauf_plan(None, Err("egal".into())),
            WiederanlaufPlan::Nichts
        );
    }

    #[test]
    fn kein_wiederanlauf_ohne_startbedingungen_und_grund_wird_gemeldet() {
        let marker = frischer_marker();
        // Passwort fehlt: nicht starten, aber sagen warum — sonst wartete
        // die Turnierleitung auf eine Übertragung, die nie kommt.
        let mut ohne_passwort = startbare_config();
        ohne_passwort.badhub.password.clear();
        assert_eq!(
            wiederanlauf_plan(Some(&marker), Ok(&ohne_passwort)),
            WiederanlaufPlan::Abgelehnt {
                grund: "Es ist kein Badhub-Passwort konfiguriert.".into()
            }
        );
        let mut ohne_kennung = startbare_config();
        ohne_kennung.tournament_uuid.clear();
        ohne_kennung.checkin.tournament_uuid.clear();
        assert!(matches!(
            wiederanlauf_plan(Some(&marker), Ok(&ohne_kennung)),
            WiederanlaufPlan::Abgelehnt { grund } if grund.contains("Turnier-Kennung")
        ));
        // Konfiguration unlesbar.
        assert!(matches!(
            wiederanlauf_plan(Some(&marker), Err("kaputt".into())),
            WiederanlaufPlan::Abgelehnt { grund } if grund.contains("kaputt")
        ));
    }

    #[test]
    fn lan_fehler_text_nennt_port_und_ursache() {
        let belegt = std::io::Error::from(std::io::ErrorKind::AddrInUse);
        let text = lan_fehler_text(&belegt);
        assert!(text.contains("8088"), "{text}");
        assert!(text.contains("belegt"), "{text}");
        let anderer = std::io::Error::other("irgendwas");
        assert!(lan_fehler_text(&anderer).contains("irgendwas"));
    }

    #[test]
    fn keep_host_managed_fields_preserves_the_auto_assign_pause() {
        // Roadmap 06.09.2026: Die Pause wird im TL-Web gesetzt; der
        // Assistent kennt das Feld nicht und schickt „nicht pausiert". Ohne
        // Schutz höbe jedes Speichern am PC die Pause still auf — und danach
        // startet `saveAndStart` die Übertragung neu, die sie aus der Datei
        // lädt.
        let mut current = AppConfig {
            auto_assign_paused: true,
            auto_assign_paused_tournament: "Köpi-Cup 2026".to_string(),
            ..Default::default()
        };
        current.auto_assign.enabled = true;

        let mut from_ui = AppConfig::default();
        from_ui.auto_assign.enabled = true;
        from_ui.badhub.url = "geändert".to_string();

        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.badhub.url, "geändert");
        assert!(merged.auto_assign_paused, "die Pause bleibt");
        assert_eq!(merged.auto_assign_paused_tournament, "Köpi-Cup 2026");
    }

    #[test]
    fn switching_the_automatic_assignment_off_in_the_settings_lifts_the_pause() {
        // Der Griff ohne TL-Gerät: Automatik in den Einstellungen aus (und
        // wieder an) — sonst bliebe eine Pause, deren Gerät weg ist, bis zum
        // Turnierwechsel stehen.
        let mut current = AppConfig {
            auto_assign_paused: true,
            auto_assign_paused_tournament: "Köpi-Cup 2026".to_string(),
            ..Default::default()
        };
        current.auto_assign.enabled = true;

        let mut from_ui = AppConfig::default();
        from_ui.auto_assign.enabled = false;

        let merged = keep_host_managed_fields(from_ui, &current);
        assert!(!merged.auto_assign_paused);
        assert!(merged.auto_assign_paused_tournament.is_empty());

        // Wieder einschalten: keine Pause mehr, die Automatik läuft.
        let mut wieder_an = AppConfig::default();
        wieder_an.auto_assign.enabled = true;
        let merged = keep_host_managed_fields(wieder_an, &merged);
        assert!(!merged.auto_assign_paused);
    }

    #[test]
    fn keep_host_managed_fields_spiegelt_die_turnier_guid_beim_speichern() {
        // Review-Fund (Fix-Runde 1, ADR 0054): `load_from` stellt den
        // Gleichlauf von Wurzelfeld und `checkin.tournament_uuid` nur beim
        // Programmstart her. `save_config` ruft `keep_host_managed_fields`
        // vor jedem Schreiben — genau hier muss die Spiegelung ebenfalls
        // greifen, sonst hinge die Invariante nach dem ersten Speichern
        // allein am Frontend.
        //
        // Fall 1: Wurzel klein/mit Klammern, Check-In leer → Wurzel gewinnt
        // und wird kanonisiert, der Check-In-Block übernimmt sie gespiegelt.
        let von_ui = AppConfig {
            tournament_uuid: "{0ea5fd86-a64f-4445-a8de-bae3dbf762ba}".to_string(),
            ..AppConfig::default()
        };
        let ergebnis = keep_host_managed_fields(von_ui, &AppConfig::default());
        assert_eq!(
            ergebnis.tournament_uuid,
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"
        );
        assert_eq!(
            ergebnis.checkin.tournament_uuid,
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"
        );

        // Fall 2: Wurzel leer, Check-In gültig gesetzt → die Migration aus
        // `load_from` greift auch hier, die Wurzel wird nachgefüllt.
        let mut von_ui2 = AppConfig::default();
        von_ui2.checkin.tournament_uuid = "11111111-2222-3333-4444-555555555555".to_string();
        let ergebnis2 = keep_host_managed_fields(von_ui2, &AppConfig::default());
        assert_eq!(
            ergebnis2.tournament_uuid,
            "11111111-2222-3333-4444-555555555555"
        );
        assert_eq!(
            ergebnis2.checkin.tournament_uuid,
            "11111111-2222-3333-4444-555555555555"
        );
    }

    #[test]
    fn keep_host_managed_fields_preserves_the_given_current_profiles() {
        // Muster `saving_settings_does_not_revert_the_paired_device_list`:
        // Die Einstellungsseite schickt IHREN (beim Öffnen aufgenommenen)
        // Stand zurück; der Profil-Katalog wächst aber währenddessen über
        // tl.html (ADR 0024/0025) — `keep_host_managed_fields` muss das
        // `current` übergebene `tl_web.profiles` unangetastet in den
        // gemergten Stand übernehmen.
        //
        // **Testet NUR diese Merge-Funktion isoliert** — mit einem von Hand
        // gebauten `current`. Das prüft NICHT, ob `current` (in der echten
        // App: `state.config.lock()`) zum Zeitpunkt des Aufrufs auch
        // tatsächlich das gerade in tl.html gespeicherte Profil kennt — das
        // war der eigentliche kritische Review-Fund: Vorher lief
        // `ServerCtx::mutate_app_config` (TL-Profil-Speichern) komplett
        // ohne den `AppState.config`-In-Memory-Stand zu berühren, sodass
        // `current` hier in der Praxis veraltet gewesen wäre — dieser Test
        // hätte den Fehler NICHT gefunden. Der echte End-zu-Ende-
        // Regressionstest für dieses Szenario (beide Schreibpfade über
        // denselben `Arc<Mutex<AppConfig>>`, echtes Temp-Verzeichnis, echtes
        // Schreiben) liegt in `tablet::server::tests
        // ::profile_save_survives_a_later_settings_save_lost_update_regression`.
        let mut current = AppConfig::default();
        current.tl_web.profiles.push(profile("frisch-angelegt"));
        current.tl_web.default_profile_id = "frisch-angelegt".to_string();

        // Der Stand aus dem Fenster kennt das Profil noch nicht.
        let mut from_ui = AppConfig::default();
        from_ui.badhub.url = "geändert".to_string();

        let merged = keep_host_managed_fields(from_ui, &current);
        assert_eq!(merged.badhub.url, "geändert", "Einstellung wird übernommen");
        assert_eq!(
            merged.tl_web.profiles.len(),
            1,
            "das inzwischen angelegte Profil bleibt"
        );
        assert_eq!(merged.tl_web.profiles[0].id, "frisch-angelegt");
        assert_eq!(merged.tl_web.default_profile_id, "frisch-angelegt");
    }

    #[test]
    fn export_bundle_json_roundtrips_install_id() {
        let json = serde_json::to_string(&identity_bundle(cfg_id(
            "inst-roundtrip",
            Some("x"),
            "",
            "",
        )))
        .unwrap();
        let parsed: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.install_id, "inst-roundtrip");
        assert_eq!(parsed.btp.password, None);
    }

    #[test]
    fn ein_ansage_auftrag_wird_gekappt_und_unbekanntes_verworfen() {
        let auftrag = |art, segmente: Vec<&str>| AnsageAuftrag {
            art,
            hall: "Halle A".into(),
            court_id: None,
            match_id: None,
            gong: None,
            lang: "fr".into(),
            rate: 9.0,
            segmente: segmente.into_iter().map(String::from).collect(),
            ssml: Some("x".repeat(MAX_ANSAGE_SSML_LEN + 1)),
        };
        let (e, ssml) = ansage_entwurf_aus(auftrag(
            relay_proto::AnsageArt::Freetext,
            vec!["  Hallo  ", ""],
        ))
        .unwrap();
        assert_eq!(e.segmente, ["Hallo"]);
        assert_eq!(e.lang, "de", "nur de/en");
        assert_eq!(e.rate, 1.5, "Rate wie clampRate");
        assert!(ssml.is_none(), "überlanges SSML geht nicht an Azure");
        assert!(ansage_entwurf_aus(auftrag(relay_proto::AnsageArt::Freetext, vec![" "])).is_none());
        assert!(
            ansage_entwurf_aus(auftrag(relay_proto::AnsageArt::Unbekannt, vec!["Hallo"])).is_none()
        );
    }

    fn azure(region: &str, key: &str) -> Option<TtsZiel> {
        Some(TtsZiel::Azure {
            region: region.into(),
            key: key.into(),
        })
    }

    #[test]
    fn effective_tts_prefers_complete_local_config() {
        // Vollständige lokale Config gewinnt gegen die geerbte (ADR 0003).
        let got = effective_tts(
            &local_az(true, "lokal", "germanywestcentral"),
            Some(&share("geerbt", "westeurope")),
        );
        assert_eq!(got, azure("germanywestcentral", "lokal"));
    }

    #[test]
    fn effective_tts_falls_back_to_inherited_when_local_incomplete() {
        // Genau der Turnier-Bug: Schalter an, Key fehlt → geerbte Config zieht.
        let got = effective_tts(
            &local_az(true, "", "westeurope"),
            Some(&share("geerbt", "westeurope")),
        );
        assert_eq!(got, azure("westeurope", "geerbt"));
        // Auch bei lokal komplett aus.
        let got = effective_tts(
            &local_az(false, "", ""),
            Some(&share("geerbt", "westeurope")),
        );
        assert_eq!(got, azure("westeurope", "geerbt"));
    }

    #[test]
    fn effective_tts_none_without_usable_config() {
        assert_eq!(effective_tts(&local_az(true, "", ""), None), None);
        // Unvollständig geerbte Config (defensiv) zählt nicht.
        assert_eq!(
            effective_tts(&local_az(false, "", ""), Some(&share("", "westeurope"))),
            None
        );
    }

    #[test]
    fn elevenlabs_lokal_braucht_nur_den_eigenen_schluessel() {
        // Spec `ansage-elevenlabs`: Wer ElevenLabs wählt, braucht kein Azure.
        let mut az = local_az(true, "", "");
        az.dienst = "elevenlabs_v3".into();
        az.elevenlabs_key = "el".into();
        az.elevenlabs_voice = String::new();
        assert_eq!(
            effective_tts(&az, Some(&share("geerbt", "westeurope"))),
            Some(TtsZiel::ElevenLabs {
                key: "el".into(),
                voice: crate::config::ELEVENLABS_STANDARD_STIMME.into(),
                modell: "eleven_v3",
            })
        );
        // Gewählt, aber ohne Schlüssel → NICHT still auf das lokale Azure,
        // sondern Vorrangregel: geerbte Config.
        let mut az = local_az(true, "lokal", "westeurope");
        az.dienst = "elevenlabs_v2".into();
        assert_eq!(
            effective_tts(&az, Some(&share("geerbt", "westeurope"))),
            azure("westeurope", "geerbt")
        );
        assert_eq!(effective_tts(&az, None), None);
        // Schalter aus gilt auch für ElevenLabs.
        az.elevenlabs_key = "el".into();
        az.enabled = false;
        assert_eq!(effective_tts(&az, None), None);
    }

    #[test]
    fn seiten_cache_schluessel_trennt_dienst_und_stimme_ohne_api_schluessel() {
        let el = |voice: &str, modell: &'static str| TtsZiel::ElevenLabs {
            key: "geheim-el".into(),
            voice: voice.into(),
            modell,
        };
        let ssml = "<speak>Feld 3</speak>";
        let a = el("v1", "eleven_v3").seiten_cache_schluessel(ssml);
        assert_eq!(a, el("v1", "eleven_v3").seiten_cache_schluessel(ssml));
        assert_ne!(a, el("v2", "eleven_v3").seiten_cache_schluessel(ssml));
        assert_ne!(
            a,
            el("v1", "eleven_flash_v2_5").seiten_cache_schluessel(ssml)
        );
        assert_ne!(
            a,
            el("v1", "eleven_v3").seiten_cache_schluessel("<speak>Feld 4</speak>")
        );
        // Anderer API-Schlüssel, sonst gleich → derselbe Eintrag; der
        // Schlüssel fließt also nicht ein (und steht nicht im Cache-Namen).
        let anders = TtsZiel::ElevenLabs {
            key: "anderer".into(),
            voice: "v1".into(),
            modell: "eleven_v3",
        };
        assert_eq!(a, anders.seiten_cache_schluessel(ssml));
        assert!(!a.contains("geheim"));
        assert_eq!(el("v1", "eleven_v3").dienst_wert(), "elevenlabs_v3");
        let az = TtsZiel::Azure {
            region: "we".into(),
            key: "k".into(),
        };
        assert_eq!(az.dienst_wert(), "azure");
    }

    #[test]
    fn ansage_zeichen_zaehlt_nur_gesprochenen_text() {
        let ssml = r#"<speak version="1.0" xml:lang="de-DE"><voice name="de-DE-X"><prosody rate="-10%">Feld 3</prosody><break time="350ms"/>Anna &amp; Bo</voice></speak>"#;
        let text = crate::tts_text::ssml_zu_text(ssml, crate::tts_text::Pausen::Satzzeichen).text;
        assert_eq!(ansage_zeichen(ssml), text.chars().count() as u64);
        assert!(ansage_zeichen(ssml) < 25, "Tags dürfen nicht mitzählen");
    }

    #[test]
    fn pruef_fehler_werden_verstaendlich() {
        assert!(
            pruef_fehler_einordnen("ElevenLabs HTTP 401 Unauthorized: x")
                .starts_with("Schlüssel ungültig")
        );
        assert!(
            pruef_fehler_einordnen(r#"ElevenLabs HTTP 401: {"status":"quota_exceeded"}"#)
                .starts_with("Kontingent"),
            "ElevenLabs meldet leeres Guthaben als 401"
        );
        assert!(pruef_fehler_einordnen(
            "Gemini HTTP 400 Bad Request: API key not valid. Please pass a valid API key."
        )
        .starts_with("Schlüssel ungültig"));
        assert!(
            pruef_fehler_einordnen("Azure-TTS-Request: connection refused")
                .starts_with("Keine Verbindung")
        );
        assert!(
            pruef_fehler_einordnen("OpenAI HTTP 429 Too Many Requests: insufficient_quota")
                .starts_with("Kontingent")
        );
        assert!(
            pruef_fehler_einordnen("Gemini HTTP 429 Too Many Requests: rate")
                .starts_with("Zu viele")
        );
        assert!(
            pruef_fehler_einordnen("Gemini HTTP 404 Not Found: models/x").starts_with("Modell")
        );
        assert!(pruef_fehler_einordnen("OpenAI-Anfrage: dns error").starts_with("Keine Verbindung"));
        assert!(pruef_fehler_einordnen("Azure-TTS HTTP 503: x").starts_with("Störung"));
    }

    #[test]
    fn elevenlabs_wird_geerbt_und_alter_master_bleibt_azure() {
        let mut s = share("", "");
        s.dienst = "elevenlabs_v2".into();
        s.elevenlabs_key = "el".into();
        s.elevenlabs_voice = "Stimme1".into();
        assert_eq!(
            effective_tts(&local_az(false, "", ""), Some(&s)),
            Some(TtsZiel::ElevenLabs {
                key: "el".into(),
                voice: "Stimme1".into(),
                modell: "eleven_multilingual_v2",
            })
        );
        // Alter Master: kein `dienst` → Azure, wie bisher.
        assert_eq!(
            effective_tts(&local_az(false, "", ""), Some(&share("k", "we"))),
            azure("we", "k")
        );
        // OpenAI und Gemini mit Standardstimme.
        let mut az = local_az(true, "", "");
        az.dienst = "openai".into();
        az.openai_key = "oa".into();
        az.openai_voice = String::new();
        assert_eq!(
            effective_tts(&az, None),
            Some(TtsZiel::OpenAi {
                key: "oa".into(),
                voice: crate::config::OPENAI_STANDARD_STIMME.into(),
                modell: "gpt-4o-mini-tts",
            })
        );
        let mut s = share("", "");
        s.dienst = "gemini_38_flash".into();
        s.gemini_key = "gm".into();
        assert_eq!(
            effective_tts(&local_az(false, "", ""), Some(&s)),
            Some(TtsZiel::Gemini {
                key: "gm".into(),
                voice: crate::config::GEMINI_STANDARD_STIMME.into(),
                modell: "gemini-3.8-flash-tts",
            })
        );
        // OpenRouter: Stimme je Familie, sonst die Standardstimme der Familie.
        let mut az = local_az(true, "", "");
        az.dienst = "openrouter_gemini_38_lite".into();
        az.openrouter_key = "or".into();
        az.openrouter_voices
            .insert("elevenlabs".into(), "george".into());
        assert_eq!(
            effective_tts(&az, None),
            Some(TtsZiel::OpenRouter {
                key: "or".into(),
                voice: "Kore".into(),
                modell: "google/gemini-3.8-flash-lite-tts",
            })
        );
        az.dienst = "openrouter_eleven_v3".into();
        assert_eq!(
            effective_tts(&az, None),
            Some(TtsZiel::OpenRouter {
                key: "or".into(),
                voice: "george".into(),
                modell: "elevenlabs/eleven-v3",
            })
        );
        // Ungültige Stimme → Voreinstellung der Familie.
        az.openrouter_voices
            .insert("elevenlabs".into(), "\"} x".into());
        assert!(matches!(
            effective_tts(&az, None),
            Some(TtsZiel::OpenRouter { voice, .. }) if voice == "sarah"
        ));
        // Geerbt vom Master.
        let mut s = share("", "");
        s.dienst = "openrouter_mai_voice".into();
        s.openrouter_key = "or".into();
        assert_eq!(
            effective_tts(&local_az(false, "", ""), Some(&s)),
            Some(TtsZiel::OpenRouter {
                key: "or".into(),
                voice: "de-DE-Mia:MAI-Voice-2.1".into(),
                modell: "microsoft/mai-voice-2.1",
            })
        );
        // OpenRouter gewählt, aber nur direkte Schlüssel → keine Cloud-Stimme.
        let mut az = local_az(true, "k", "we");
        az.dienst = "openrouter_eleven_v2".into();
        az.elevenlabs_key = "el".into();
        assert_eq!(effective_tts(&az, None), None);
        // Unbekannter Dienst einer neueren Version → Azure statt Absturz.
        let mut az = local_az(true, "k", "we");
        az.dienst = "zukunft_v9".into();
        assert_eq!(effective_tts(&az, None), azure("we", "k"));
    }

    #[test]
    fn parse_netsh_ssid_reads_ssid_not_bssid() {
        // Gekürzte, typische netsh-Ausgabe (englisches Windows).
        let text = "\
    Name                   : WLAN
    State                  : connected
    SSID                   : btsaccess
    BSSID                  : 00:11:22:33:44:55
    Signal                 : 92%";
        assert_eq!(parse_netsh_ssid(text), Some("btsaccess".to_string()));
    }

    #[test]
    fn parse_netsh_ssid_handles_german_locale_and_spaces() {
        // Deutsches Windows: „Status" statt „State"; das Feld „SSID" bleibt.
        let text = "\
    Name                   : WLAN
    Status                 : Verbunden
    SSID                   : BTS Access 5G
    BSSID                  : aa:bb:cc:dd:ee:ff";
        assert_eq!(parse_netsh_ssid(text), Some("BTS Access 5G".to_string()));
    }

    #[test]
    fn parse_netsh_ssid_none_when_disconnected() {
        // Kein verbundenes Interface → keine (nicht-leere) SSID-Zeile.
        let text = "    Name                   : WLAN\n    State                  : disconnected";
        assert_eq!(parse_netsh_ssid(text), None);
    }

    #[test]
    fn parse_netsh_ssid_does_not_match_bssid_alone() {
        // Nur eine BSSID-Zeile (MAC) → das ist KEINE SSID. Guard gegen die
        // dokumentierte BSSID/SSID-Verwechslung.
        let text = "    BSSID                  : 00:11:22:33:44:55";
        assert_eq!(parse_netsh_ssid(text), None);
    }

    #[test]
    fn parse_netsh_ssid_skips_empty_value() {
        // Leerer SSID-Wert (Übergangszustand) zählt nicht als verbunden.
        let text = "    SSID                   : \n    BSSID                  : 00:11:22:33:44:55";
        assert_eq!(parse_netsh_ssid(text), None);
    }

    #[test]
    fn die_ferne_halle_bekommt_auch_die_besetzung() {
        // Schiedsrichter, Aufschlagrichter und Bedienung reisen im
        // `MatchBrief` bis zum Slave — sie fielen aber bei der Umwandlung
        // heraus, sodass die ferne Halle sie nicht ansagen konnte
        // (Nutzer-Befund 20.08.2026).
        let brief = relay_proto::MatchBrief {
            match_id: 42,
            team_a: vec![relay_proto::PlayerBrief {
                id: 1,
                name: "A. Spieler".into(),
                nationality: Some("GER".into()),
                club: None,
            }],
            team_b: vec![relay_proto::PlayerBrief {
                id: 2,
                name: "B. Gegner".into(),
                nationality: None,
                club: None,
            }],
            discipline: "mens_singles".into(),
            class_label: "A".into(),
            scorekeeper: vec!["C. Bediener".into()],
            scorekeeper_assigned: true,
            sr_names: vec!["S. Richter".into()],
            ar_names: vec!["A. Aufschlag".into()],
            teams_correction: true,
            feld_check: false,
            shuttle_counter: false,
            injury_guide_secs: 0,
            event_label: "Herreneinzel A Viertelfinale".into(),
            best_of_sets: 3,
            target_score: 21,
            cap_score: 30,
            interval_at: Some(11),
            match_number: Some(42),
            show_club_names: false,
            show_club_logos: false,
            finalized: false,
            seed_a: None,
            seed_b: None,
        };
        let court = cloud_announce_court(relay_proto::AnnounceCourt {
            court_id: 7,
            // Mehr-Hallen-Label: Nur der Feldteil gehört in die Ansage.
            label: "Halle Süd · Feld 3".into(),
            match_brief: Some(brief),
        })
        .expect("Feld mit Spiel ergibt einen Eintrag");

        assert_eq!(court.court, "Feld 3");
        assert_eq!(court.sr, vec!["S. Richter".to_string()]);
        assert_eq!(court.ar, vec!["A. Aufschlag".to_string()]);
        assert_eq!(court.scorekeeper, vec!["C. Bediener".to_string()]);
        assert_eq!(court.team1_nationalities, vec!["GER".to_string()]);
        // Ohne Nationalität ein leerer Eintrag — die Sprachwahl zählt
        // Einträge, keine Optionen.
        assert_eq!(court.team2_nationalities, vec![String::new()]);

        // Ein leeres Feld ergibt gar keinen Eintrag.
        assert!(cloud_announce_court(relay_proto::AnnounceCourt {
            court_id: 8,
            label: "Feld 4".into(),
            match_brief: None,
        })
        .is_none());
    }

    #[test]
    fn parse_netsh_ssid_preserves_colon_in_name() {
        // Doppelpunkt im Netznamen bleibt erhalten (Split nur am ersten ':').
        let text = "    SSID                   : Halle:2 5G";
        assert_eq!(parse_netsh_ssid(text), Some("Halle:2 5G".to_string()));
    }

    #[test]
    fn bar_sponsors_are_collected_marked_only_sorted_and_capped() {
        use base64::Engine;
        let dir = tempfile::tempdir().unwrap();
        let ad_dir = dir.path();
        // Fünf Bilder mit unterschiedlichem Inhalt; nur die markierten zählen.
        for name in ["a.png", "b.png", "c.png", "d.png", "e.png"] {
            std::fs::write(ad_dir.join(name), name.as_bytes()).unwrap();
        }
        // Ein Nicht-Bild wird von list_ads ohnehin gefiltert (Sicherheitsnetz).
        std::fs::write(ad_dir.join("court-ad-bar.json"), b"[]").unwrap();
        let bar_path = ad_dir.join("court-ad-bar.json");
        // Markiere 5 (mehr als der Deckel) — erwartet: a..d (alphabetisch, 4).
        let marked: std::collections::HashSet<String> =
            ["e.png", "d.png", "c.png", "b.png", "a.png"]
                .iter()
                .map(|s| s.to_string())
                .collect();
        crate::tablet::monitor::write_ad_bar(&bar_path, &marked).unwrap();

        let got = collect_bar_sponsors_b64(ad_dir, &bar_path);
        assert_eq!(got.len(), MAX_BRANDING_SPONSORS, "auf 4 gedeckelt");
        let expect: Vec<String> = ["a.png", "b.png", "c.png", "d.png"]
            .iter()
            .map(|n| base64::engine::general_purpose::STANDARD.encode(n.as_bytes()))
            .collect();
        assert_eq!(got, expect, "alphabetisch, roh-Base64 des Dateiinhalts");

        // Ohne Markierungen → leer (nichts zu senden).
        let empty: std::collections::HashSet<String> = std::collections::HashSet::new();
        crate::tablet::monitor::write_ad_bar(&bar_path, &empty).unwrap();
        assert!(collect_bar_sponsors_b64(ad_dir, &bar_path).is_empty());
    }

    #[test]
    fn stream_markierung_wird_gesetzt_und_beim_loeschen_mitgeraeumt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::tablet::monitor::AD_STREAM_FILE);
        stream_markierung_setzen(&path, "ad-1.png", true).unwrap();
        stream_markierung_setzen(&path, "ad-2.png", true).unwrap();
        let menge = crate::tablet::monitor::read_ad_stream(&path);
        assert!(menge.contains("ad-1.png") && menge.contains("ad-2.png"));
        // So ruft remove_court_ad: herausnehmen.
        stream_markierung_setzen(&path, "ad-1.png", false).unwrap();
        let menge = crate::tablet::monitor::read_ad_stream(&path);
        assert!(!menge.contains("ad-1.png"));
        assert!(menge.contains("ad-2.png"));
        // Ein nie markiertes Bild herauszunehmen legt keine Datei an.
        let leer = dir.path().join("andere.json");
        stream_markierung_setzen(&leer, "ad-9.png", false).unwrap();
        assert!(!leer.exists());
    }

    #[test]
    fn set_court_ad_stream_lehnt_unsichere_namen_ab() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::tablet::monitor::AD_STREAM_FILE);
        for name in ["../x.png", "a/b.png", "ad.json", ""] {
            assert!(
                stream_markierung_setzen(&path, name, true).is_err(),
                "{name}"
            );
        }
        assert!(!path.exists(), "nichts geschrieben");
    }
}

#[cfg(test)]
mod startbedingungen_tests {
    use super::pruefe_startbedingungen;
    use crate::config::{AppConfig, ConnectionMode};

    fn basis() -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.badhub.password = "pw".to_string();
        cfg.install_id = "inst".to_string();
        cfg.connection_mode = ConnectionMode::Lan;
        cfg.tournament_uuid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string();
        cfg
    }

    #[test]
    fn vollstaendige_config_darf_starten() {
        assert_eq!(pruefe_startbedingungen(&basis()), Ok(()));
    }

    #[test]
    fn ohne_guid_kein_start() {
        let mut cfg = basis();
        cfg.tournament_uuid = String::new();
        let err = pruefe_startbedingungen(&cfg).unwrap_err();
        assert!(err.contains("Turnier-Kennung"), "{err}");
        assert!(err.contains("1 · Liveticker-Ziel"), "{err}");
    }

    #[test]
    fn kaputte_guid_kein_start() {
        let mut cfg = basis();
        cfg.tournament_uuid = "0EA5FD86-A64F".to_string();
        assert!(pruefe_startbedingungen(&cfg).is_err());
    }

    #[test]
    fn slave_braucht_keine_guid_und_kein_passwort() {
        let cfg = AppConfig {
            slave_mode: true,
            ..AppConfig::default()
        };
        assert_eq!(pruefe_startbedingungen(&cfg), Ok(()));
    }

    #[test]
    fn passwort_fehlt_wird_vor_der_guid_gemeldet() {
        // Reihenfolge wie bisher: erst der Badhub-Zugang, dann alles Weitere —
        // wer kein Passwort hat, soll nicht zuerst nach der GUID suchen.
        let mut cfg = basis();
        cfg.badhub.password = String::new();
        cfg.tournament_uuid = String::new();
        assert!(pruefe_startbedingungen(&cfg)
            .unwrap_err()
            .contains("Badhub-Passwort"));
    }
}

/// TP-Datei an badhub (Spec `tp-datei-upload`, L1): Vorbedingungen, Merker
/// und der Upload-Task gegen einen HTTP-Mock, der POST (202) und GET-Status
/// nacheinander bedient.
#[cfg(test)]
mod tp_upload_tests {
    use super::*;
    use crate::badhub::tp_upload::{JET_KOPF, TEXT_VERARBEITUNG_DAUERT};
    use crate::btp::write_gate::WriteGate;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn tp_datei(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bts-light-tp-cmd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        let mut inhalt = JET_KOPF.to_vec();
        inhalt.extend_from_slice(&[9u8; 4096]);
        std::fs::write(&p, inhalt).unwrap();
        p
    }

    fn basis(pfad: &std::path::Path) -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.badhub.password = "pw".to_string();
        cfg.badhub.url = "https://badhub.de/api/live_update.php".to_string();
        cfg.badhub.live_url = "https://badhub.de/live?t=bvbb".to_string();
        cfg.tournament_uuid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string();
        cfg.tp_upload.path = pfad.display().to_string();
        cfg.tp_upload.tournament_uuid = cfg.tournament_uuid.clone();
        cfg
    }

    #[test]
    fn pruefe_upload_bedingungen_alle_sechs_verletzungen_und_ok() {
        let pfad = tp_datei("ok.tp");
        let v = pruefe_upload_bedingungen(&basis(&pfad)).unwrap();
        assert_eq!(v.pfad, pfad);
        assert_eq!(v.guid, "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA");
        assert_eq!(v.kuerzel, "bvbb");
        assert_eq!(v.tp_upload_url, "https://badhub.de/api/tp-upload");
        assert_eq!(v.password, "pw");

        let mut cfg = basis(&pfad);
        cfg.slave_mode = true;
        assert!(pruefe_upload_bedingungen(&cfg)
            .unwrap_err()
            .contains("Master"));

        let mut cfg = basis(&pfad);
        cfg.badhub.password.clear();
        assert!(pruefe_upload_bedingungen(&cfg)
            .unwrap_err()
            .contains("3 · Badhub-Zugang"));

        let mut cfg = basis(&pfad);
        cfg.tournament_uuid.clear();
        assert!(pruefe_upload_bedingungen(&cfg)
            .unwrap_err()
            .contains("1 · Liveticker-Ziel"));

        let mut cfg = basis(&pfad);
        cfg.tp_upload.path.clear();
        let e = pruefe_upload_bedingungen(&cfg).unwrap_err();
        assert!(
            e.contains("Keine TP-Datei gewählt") && e.contains("TP-Datei (Turnierdatenbank)"),
            "{e}"
        );

        let mut cfg = basis(&pfad);
        cfg.tp_upload.tournament_uuid = "9AA7FE89-0000-4000-8000-000000000001".to_string();
        let e = pruefe_upload_bedingungen(&cfg).unwrap_err();
        assert!(e.contains("Datei neu wählen"), "{e}");

        let mut cfg = basis(&pfad);
        cfg.badhub.live_url = "https://badhub.de/".to_string();
        let e = pruefe_upload_bedingungen(&cfg).unwrap_err();
        assert!(
            e.contains("Verbandskürzel") && e.contains("1 · Liveticker-Ziel"),
            "{e}"
        );
    }

    #[test]
    fn upload_starten_sperrt_den_zweiten_klick() {
        let status = Mutex::new(TpUploadStatus::default());
        let erster = upload_starten(&status).expect("frei");
        assert!(erster.laeuft && erster.ergebnis.is_none());
        let zweiter = upload_starten(&status).expect_err("läuft schon");
        assert!(zweiter.laeuft);
        status.lock().unwrap().laeuft = false;
        assert!(upload_starten(&status).is_ok());
    }

    /// HTTP-Mock für den Upload-Task: POST → 202, GET → Status-JSON; zählt die Anfragen.
    async fn mock(status_json: &'static str) -> (String, Arc<AtomicUsize>) {
        mock_mit(
            "202 Accepted",
            "",
            r#"{"status":"accepted","job":"abc"}"#,
            status_json,
        )
        .await
    }

    /// Wie `mock`, aber mit frei wählbarer POST-Antwort (Statuszeile, Zusatzkopf
    /// wie `Retry-After: 7`, Körper) — 409 für den Halt-Test, 503 für den Nachversuch.
    async fn mock_mit(
        post_status: &'static str,
        post_kopf: &'static str,
        post_body: &'static str,
        status_json: &'static str,
    ) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let zaehler = Arc::new(AtomicUsize::new(0));
        let z = zaehler.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let kopf = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                        let laenge = kopf
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if buf.len() >= pos + 4 + laenge {
                            break;
                        }
                    }
                }
                z.fetch_add(1, Ordering::SeqCst);
                let (status_line, kopf, body) = if buf.starts_with(b"POST") {
                    (post_status, post_kopf, post_body)
                } else {
                    ("200 OK", "", status_json)
                };
                let zusatz = if kopf.is_empty() {
                    String::new()
                } else {
                    format!("{kopf}\r\n")
                };
                let response = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\n{zusatz}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(response.as_bytes()).await;
            }
        });
        (format!("http://{addr}/api/tp-upload"), zaehler)
    }

    fn takt_schnell() -> UploadTakt {
        UploadTakt {
            ruhe: Duration::from_millis(5),
            max_wartezeit: Duration::from_millis(500),
            leseabstand: Duration::from_millis(5),
            status_abstand: Duration::from_millis(20),
            status_max: Duration::from_millis(150),
        }
    }

    fn vorgaben(pfad: std::path::PathBuf, url: &str) -> UploadVorgaben {
        UploadVorgaben {
            pfad,
            guid: "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string(),
            kuerzel: "bvbb".to_string(),
            tp_upload_url: url.to_string(),
            password: "pw".to_string(),
        }
    }

    #[tokio::test]
    async fn upload_task_202_dann_status_ok_schreibt_text_und_setzt_laeuft_zurueck() {
        let (url, zaehler) = mock(
            r#"{"received_at":"x","processed_at":"y","result":"ok","matches":7,"message":null}"#,
        )
        .await;
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        upload_starten(&status).unwrap();
        let gate = WriteGate::new();
        fuehre_upload_aus(
            vorgaben(tp_datei("task-ok.tp"), &url),
            status.clone(),
            &gate,
            &crate::badhub::tp_upload::build_client(),
            takt_schnell(),
            Quelle::Knopf,
        )
        .await;
        let s = status.lock().unwrap().clone();
        assert!(!s.laeuft);
        assert_eq!(s.ergebnis.as_deref(), Some("übernommen, 7 Spiele"));
        assert_eq!(s.groesse, Some(JET_KOPF.len() as u64 + 4096));
        assert!(s.zeitpunkt_ms.unwrap() > 0);
        assert_eq!(
            zaehler.load(Ordering::SeqCst),
            2,
            "ein POST, ein Status-GET"
        );
    }

    /// TP-Datei mit `Settings.LinkCode` im Dateibild (komprimierter Jet-Unicode).
    fn tp_datei_mit_guid(name: &str, guid: &str) -> std::path::PathBuf {
        let p = tp_datei(name);
        let mut inhalt = std::fs::read(&p).unwrap();
        inhalt.extend_from_slice(b"\xff\xfeLinkCode\xff\xfe");
        inhalt.extend_from_slice(guid.as_bytes());
        inhalt.extend_from_slice(&[7u8; 64]);
        std::fs::write(&p, inhalt).unwrap();
        p
    }

    #[tokio::test]
    async fn upload_task_fremde_guid_in_der_datei_sendet_nicht() {
        let (url, zaehler) = mock(
            r#"{"received_at":"x","processed_at":"y","result":"ok","matches":7,"message":null}"#,
        )
        .await;
        let pfad = tp_datei_mit_guid("fremd.tp", "99f55fab-e301-41a2-a165-1d162cb84fc1");
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        upload_starten(&status).unwrap();
        let gate = WriteGate::new();
        let (ausgang, text) = fuehre_upload_aus(
            vorgaben(pfad, &url),
            status.clone(),
            &gate,
            &crate::badhub::tp_upload::build_client(),
            takt_schnell(),
            Quelle::Knopf,
        )
        .await;
        assert_eq!(
            ausgang,
            UploadAusgang::GuidFremd {
                datei: "99F55FAB-E301-41A2-A165-1D162CB84FC1".to_string()
            }
        );
        // Beide Kennungen gekürzt und der Dateiname — wie die Server-Meldung.
        assert!(
            text.contains("fremd.tp") && text.contains("99F55FAB") && text.contains("0EA5FD86"),
            "{text}"
        );
        assert!(!text.contains("E301-41A2"), "gekürzt: {text}");
        assert_eq!(zaehler.load(Ordering::SeqCst), 0, "kein Netzzugriff");
        let s = status.lock().unwrap().clone();
        assert!(!s.laeuft);
        assert_eq!(s.ergebnis.as_deref(), Some(text.as_str()));
    }

    #[tokio::test]
    async fn upload_task_passende_guid_in_der_datei_sendet() {
        let (url, zaehler) = mock(
            r#"{"received_at":"x","processed_at":"y","result":"ok","matches":7,"message":null}"#,
        )
        .await;
        let pfad = tp_datei_mit_guid("passt.tp", "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA");
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        upload_starten(&status).unwrap();
        let gate = WriteGate::new();
        fuehre_upload_aus(
            vorgaben(pfad, &url),
            status.clone(),
            &gate,
            &crate::badhub::tp_upload::build_client(),
            takt_schnell(),
            Quelle::Knopf,
        )
        .await;
        assert_eq!(
            status.lock().unwrap().ergebnis.as_deref(),
            Some("übernommen, 7 Spiele")
        );
        assert_eq!(zaehler.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn upload_task_202_ohne_result_endet_nach_der_frist() {
        let (url, zaehler) = mock(r#"{"received_at":"x","processed_at":null,"result":null,"matches":null,"message":null}"#).await;
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        upload_starten(&status).unwrap();
        let gate = WriteGate::new();
        fuehre_upload_aus(
            vorgaben(tp_datei("task-dauert.tp"), &url),
            status.clone(),
            &gate,
            &crate::badhub::tp_upload::build_client(),
            takt_schnell(),
            Quelle::Knopf,
        )
        .await;
        let s = status.lock().unwrap().clone();
        assert!(!s.laeuft, "Knopf wird wieder frei");
        assert_eq!(s.ergebnis.as_deref(), Some(TEXT_VERARBEITUNG_DAUERT));
        assert!(zaehler.load(Ordering::SeqCst) >= 3, "mehrfach gepollt");
    }

    #[tokio::test]
    async fn upload_task_gate_beschaeftigt_und_datei_weg() {
        let gate = Arc::new(WriteGate::new());
        let g = gate.clone();
        // Ein Write hält die Lesesperre länger als die Wartezeit des Tests.
        let _write = tokio::spawn(async move {
            let _s = g.schreiben().await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        tokio::task::yield_now().await;
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let takt = UploadTakt {
            max_wartezeit: Duration::from_millis(100),
            ..takt_schnell()
        };
        fuehre_upload_aus(
            vorgaben(tp_datei("task-busy.tp"), "http://127.0.0.1:1/api/tp-upload"),
            status.clone(),
            &gate,
            &crate::badhub::tp_upload::build_client(),
            takt,
            Quelle::Knopf,
        )
        .await;
        assert_eq!(
            status.lock().unwrap().ergebnis.as_deref(),
            Some(TEXT_BTP_BESCHAEFTIGT)
        );

        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let weg = std::env::temp_dir()
            .join("bts-light-gibt-es-nicht")
            .join("weg.tp");
        fuehre_upload_aus(
            vorgaben(weg, "http://127.0.0.1:1/api/tp-upload"),
            status.clone(),
            &WriteGate::new(),
            &crate::badhub::tp_upload::build_client(),
            takt_schnell(),
            Quelle::Knopf,
        )
        .await;
        let s = status.lock().unwrap().clone();
        assert_eq!(
            s.ergebnis.as_deref(),
            Some("TP-Datei nicht gefunden: weg.tp — im Setup neu wählen")
        );
        assert_eq!(s.groesse, None);
    }

    // ── Takt-Schritt (Spec tp-takt-upload, AK 2, 3, 7, 8, 8a, 8b, 9, 10, 11) ──

    const J: u64 = 1_000_000;
    const T15_MS: u64 = 15 * 60_000;

    fn leak_gate() -> &'static WriteGate {
        Box::leak(Box::new(WriteGate::new()))
    }

    /// Config mit Automatik an; `badhub.url` so, dass `tp_upload_url` auf den Mock zeigt.
    fn takt_config(pfad: &std::path::Path, mock_url: &str) -> Arc<Mutex<AppConfig>> {
        let mut cfg = basis(pfad);
        cfg.badhub.url = mock_url.replace("tp-upload", "live_update.php");
        cfg.tp_upload.auto_enabled = true;
        cfg.tp_upload.auto_minutes = 15;
        Arc::new(Mutex::new(cfg))
    }

    fn datei_sha(pfad: &std::path::Path) -> [u8; 32] {
        crate::badhub::tp_upload::sha256(&std::fs::read(pfad).unwrap())
    }

    const OK_JSON: &str =
        r#"{"received_at":"x","processed_at":"y","result":"ok","matches":7,"message":null}"#;

    #[tokio::test]
    async fn takt_schritt_unveraendert_sendet_nicht_und_stempelt() {
        let (url, zaehler) = mock(OK_JSON).await;
        let pfad = tp_datei("takt-unv.tp");
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        status.lock().unwrap().takt.knopf_gesendet(
            &pfad,
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA",
            datei_sha(&pfad),
            false,
        );
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(zaehler.load(Ordering::SeqCst), 0, "kein Request (AK 2)");
        assert_eq!(s.takt.geprueft_ms, Some(J));
        assert_eq!(s.takt.naechster_ms, Some(J + T15_MS));
        assert!(s.ergebnis.is_none() && !s.laeuft);
    }

    #[tokio::test]
    async fn takt_schritt_geaendert_sendet_einmal_setzt_merker_und_danach_ruhe() {
        let (url, zaehler) = mock(OK_JSON).await;
        let pfad = tp_datei("takt-neu.tp");
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(
            zaehler.load(Ordering::SeqCst),
            2,
            "ein POST, ein Status-GET (AK 3)"
        );
        assert_eq!(s.quelle, Some(Quelle::Takt));
        assert_eq!(s.ergebnis.as_deref(), Some("übernommen, 7 Spiele"));
        assert!(s.takt.merker.as_ref().unwrap().passt(
            &pfad,
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA",
            &datei_sha(&pfad)
        ));
        let n = s.takt.naechster_ms.unwrap();
        assert!(
            (J + T15_MS..J + T15_MS + 5_000).contains(&n),
            "Termin ab Upload-Ende: {n}"
        );
        assert!(!s.laeuft);
        // Zweiter Schritt: dieselben Bytes → nichts.
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 1).await;
        assert_eq!(zaehler.load(Ordering::SeqCst), 2);
        assert_eq!(status.lock().unwrap().takt.geprueft_ms, Some(J + 1));
    }

    #[tokio::test]
    async fn takt_schritt_409_haelt_an_knopf_und_wiederanlauf_loesen() {
        let (url, zaehler) = mock_mit(
            "409 Conflict",
            "",
            r#"{"status":"error","message":"final"}"#,
            "{}",
        )
        .await;
        let pfad = tp_datei("takt-409.tp");
        let guid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA";
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        {
            let s = status.lock().unwrap();
            assert_eq!(zaehler.load(Ordering::SeqCst), 1);
            assert_eq!(
                s.takt.angehalten.as_deref(),
                Some("Turnier bereits endgültig importiert"),
                "AK 7"
            );
            assert_eq!(
                s.ergebnis.as_deref(),
                Some("Turnier bereits endgültig importiert")
            );
            assert!(s.takt.merker.is_none(), "409 setzt keinen Merker");
        }
        // Angehalten: zweiter Schritt liest und sendet nicht.
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 5).await;
        assert_eq!(zaehler.load(Ordering::SeqCst), 1);
        assert_eq!(
            status.lock().unwrap().takt.naechster_ms,
            Some(J + 5 + T15_MS)
        );
        // Knopf-Erfolg hebt den Halt auf und merkt die Bytes (AK 9) …
        knopf_nachlauf(
            &UploadAusgang::DauertNoch {
                sha: datei_sha(&pfad),
            },
            &status,
            &pfad,
            guid,
        );
        assert!(status.lock().unwrap().takt.angehalten.is_none());
        assert!(
            status.lock().unwrap().takt.nachholen,
            "Knopf „dauert noch“ → Takt holt den Status nach"
        );
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 9).await;
        assert_eq!(
            zaehler.load(Ordering::SeqCst),
            2,
            "… ein Status-GET (nachholen), aber kein zweiter Upload derselben Bytes"
        );
        assert!(!status.lock().unwrap().takt.nachholen);
        // … ein Wiederanlauf (Speichern mit geänderter GUID, AK 8) löscht den Merker → sendet wieder.
        status.lock().unwrap().takt.wiederanlauf(J + 10);
        assert_eq!(
            status.lock().unwrap().takt.naechster_ms,
            Some(J + 10 + 60_000)
        );
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 20).await;
        assert_eq!(
            zaehler.load(Ordering::SeqCst),
            3,
            "neuer POST nach Wiederanlauf"
        );
    }

    #[tokio::test]
    async fn takt_schritt_knopf_laeuft_schalter_aus_slave_und_vorbedingung() {
        let (url, zaehler) = mock(OK_JSON).await;
        let pfad = tp_datei("takt-knopf.tp");
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        // Knopf läuft: kein Upload, +90 s, kein Zähler (AK 10).
        status.lock().unwrap().laeuft = true;
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        {
            let s = status.lock().unwrap();
            assert_eq!(zaehler.load(Ordering::SeqCst), 0);
            assert_eq!(s.takt.naechster_ms, Some(J + 90_000));
            assert_eq!(s.takt.nachversuche, 0);
        }
        status.lock().unwrap().laeuft = false;
        // Schalter aus → kein Termin (AK 11).
        cfg.lock().unwrap().tp_upload.auto_enabled = false;
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        assert_eq!(status.lock().unwrap().takt.naechster_ms, None);
        // Slave-Modus → wie aus.
        {
            let mut c = cfg.lock().unwrap();
            c.tp_upload.auto_enabled = true;
            c.slave_mode = true;
        }
        status.lock().unwrap().takt.starten(J);
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        assert_eq!(status.lock().unwrap().takt.naechster_ms, None);
        // Vorbedingung verletzt (Datei entfernt) → Halt mit dem Setup-Text.
        {
            let mut c = cfg.lock().unwrap();
            c.slave_mode = false;
            c.tp_upload.path.clear();
        }
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        let s = status.lock().unwrap().clone();
        assert!(
            s.takt
                .angehalten
                .as_deref()
                .unwrap()
                .contains("Keine TP-Datei gewählt"),
            "{:?}",
            s.takt.angehalten
        );
        assert_eq!(zaehler.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn takt_schritt_nicht_lesbar_zweimal_nachversuch_dann_halt() {
        let weg = std::env::temp_dir()
            .join("bts-light-gibt-es-nicht")
            .join("takt-weg.tp");
        let cfg = takt_config(&weg, "http://127.0.0.1:1/api/tp-upload");
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        for i in 1..=2u64 {
            tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + i).await;
            let s = status.lock().unwrap().clone();
            assert!(s.takt.angehalten.is_none(), "Versuch {i}");
            assert_eq!(s.takt.naechster_ms, Some(J + i + 90_000));
            let t = s.ergebnis.unwrap();
            assert!(
                t.starts_with("Datei nicht lesbar: takt-weg.tp — nächster Versuch "),
                "{t}"
            );
            assert!(!t.contains("bitte gleich"), "{t}");
        }
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 3).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(
            s.takt.angehalten.as_deref(),
            Some("TP-Datei nicht gefunden: takt-weg.tp — im Setup neu wählen"),
            "AK 8a"
        );
    }

    #[tokio::test]
    async fn takt_schritt_holt_status_nach_und_haelt_bei_guid_mismatch() {
        let (url, zaehler) = mock(
            r#"{"received_at":"x","processed_at":"y","result":"guid_mismatch","matches":null,"message":"Kennung passt nicht"}"#,
        )
        .await;
        let pfad = tp_datei("takt-nachholen.tp");
        let guid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA";
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        {
            let mut s = status.lock().unwrap();
            s.takt.knopf_gesendet(&pfad, guid, datei_sha(&pfad), false);
            s.takt.nachholen = true;
        }
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(
            zaehler.load(Ordering::SeqCst),
            1,
            "genau ein Status-GET (AK 8b)"
        );
        assert_eq!(s.takt.angehalten.as_deref(), Some("Kennung passt nicht"));
        assert!(!s.takt.nachholen);
    }

    #[tokio::test]
    async fn takt_schritt_503_mit_retry_after_nachversuch_und_text() {
        let (url, zaehler) = mock_mit("503 Service Unavailable", "Retry-After: 7", "", "{}").await;
        let pfad = tp_datei("takt-503.tp");
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(zaehler.load(Ordering::SeqCst), 1);
        let n = s.takt.naechster_ms.unwrap();
        assert!((J + 7_000..J + 12_000).contains(&n), "Retry-After 7 s: {n}");
        assert_eq!(s.takt.nachversuche, 1);
        assert!(s.takt.merker.is_none(), "503 kennt die Bytes nicht");
        let t = s.ergebnis.unwrap();
        assert!(
            t.starts_with("badhub bittet um Geduld — nächster Versuch "),
            "{t}"
        );
    }

    #[tokio::test]
    async fn takt_schritt_beschaeftigt_zweimal_dann_regulaer_mit_pruefung_text() {
        let gate = leak_gate();
        // Ein Write hält die Lesesperre länger als die Wartezeit des Tests.
        let _write = tokio::spawn(async move {
            let _s = gate.schreiben().await;
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        tokio::task::yield_now().await;
        let pfad = tp_datei("takt-busy.tp");
        let cfg = takt_config(&pfad, "http://127.0.0.1:1/api/tp-upload");
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        let takt = UploadTakt {
            max_wartezeit: Duration::from_millis(50),
            ..takt_schnell()
        };
        for i in 1..=2u64 {
            tp_takt_schritt(&cfg, &status, gate, &client, takt, J + i).await;
            let s = status.lock().unwrap().clone();
            let n = s.takt.naechster_ms.unwrap();
            assert!(
                (J + i + 90_000..J + i + 95_000).contains(&n),
                "Nachversuch {i}: {n}"
            );
            let t = s.ergebnis.unwrap();
            assert!(t.starts_with("BTP beschäftigt — nächster Versuch "), "{t}");
            assert!(!s.laeuft);
        }
        tp_takt_schritt(&cfg, &status, gate, &client, takt, J + 3).await;
        let s = status.lock().unwrap().clone();
        let n = s.takt.naechster_ms.unwrap();
        assert!((J + 3 + T15_MS..J + 3 + T15_MS + 5_000).contains(&n), "{n}");
        let t = s.ergebnis.unwrap();
        assert!(t.starts_with("BTP beschäftigt — nächste Prüfung "), "{t}");
        assert!(s.takt.angehalten.is_none());
    }

    #[tokio::test]
    async fn knopf_pfad_setzt_merker_und_takt_sendet_dieselben_bytes_nicht() {
        let (url, zaehler) = mock(OK_JSON).await;
        let pfad = tp_datei("takt-knopfpfad.tp");
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        // Knopf wie in `tp_upload_now`, nur ohne Tauri.
        let vorgaben = pruefe_upload_bedingungen(&cfg.lock().unwrap()).unwrap();
        let (p, g) = (vorgaben.pfad.clone(), vorgaben.guid.clone());
        upload_starten(&status).unwrap();
        let (ausgang, text) = fuehre_upload_aus(
            vorgaben,
            status.clone(),
            leak_gate(),
            &client,
            takt_schnell(),
            Quelle::Knopf,
        )
        .await;
        assert_eq!(text, "übernommen, 7 Spiele");
        knopf_nachlauf(&ausgang, &status, &p, &g);
        assert_eq!(zaehler.load(Ordering::SeqCst), 2);
        assert_eq!(status.lock().unwrap().quelle, Some(Quelle::Knopf));
        // Takt: Bytes bekannt → kein Request (AK 9).
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        assert_eq!(zaehler.load(Ordering::SeqCst), 2);
        assert_eq!(status.lock().unwrap().takt.geprueft_ms, Some(J));
    }

    #[tokio::test]
    async fn takt_schritt_dauert_noch_dann_status_nachgeholt_ok() {
        let (url_a, zaehler_a) = mock(
            r#"{"received_at":"x","processed_at":null,"result":null,"matches":null,"message":null}"#,
        )
        .await;
        let (url_b, zaehler_b) = mock(OK_JSON).await;
        let pfad = tp_datei("takt-dauert.tp");
        let cfg = takt_config(&pfad, &url_a);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        {
            let s = status.lock().unwrap();
            assert!(
                zaehler_a.load(Ordering::SeqCst) >= 3,
                "POST + mehrere Polls"
            );
            assert!(s.takt.nachholen, "Marke „Status nachholen“");
            assert!(s.takt.merker.is_some());
            assert_eq!(s.ergebnis.as_deref(), Some(TEXT_VERARBEITUNG_DAUERT));
        }
        // Zweiter Schritt gegen den Server, der jetzt `ok` liefert: genau ein GET,
        // Text übernommen, kein erneuter Upload (AK 8b).
        cfg.lock().unwrap().badhub.url = url_b.replace("tp-upload", "live_update.php");
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 1).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(zaehler_b.load(Ordering::SeqCst), 1);
        assert_eq!(s.ergebnis.as_deref(), Some("übernommen, 7 Spiele"));
        assert_eq!(s.quelle, Some(Quelle::Takt));
        assert!(!s.takt.nachholen && s.takt.angehalten.is_none());
    }

    #[tokio::test]
    async fn takt_schritt_parse_error_ist_weich() {
        let (url, zaehler) = mock(
            r#"{"received_at":"x","processed_at":"y","result":"parse_error","matches":null,"message":"Datei nicht lesbar (Extraktor)"}"#,
        )
        .await;
        let pfad = tp_datei("takt-parse.tp");
        let cfg = takt_config(&pfad, &url);
        let status = Arc::new(Mutex::new(TpUploadStatus::default()));
        let client = crate::badhub::tp_upload::build_client();
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J).await;
        let s = status.lock().unwrap().clone();
        assert_eq!(zaehler.load(Ordering::SeqCst), 2);
        assert!(s.takt.angehalten.is_none(), "kein Halt");
        assert!(s.takt.merker.is_some(), "Bytes bekannt");
        assert_eq!(
            s.ergebnis.as_deref(),
            Some("Datei nicht lesbar (Extraktor)")
        );
        tp_takt_schritt(&cfg, &status, leak_gate(), &client, takt_schnell(), J + 1).await;
        assert_eq!(
            zaehler.load(Ordering::SeqCst),
            2,
            "dieselben Bytes nicht erneut"
        );
    }

    #[test]
    fn takt_start_regel_und_flatten_ans_frontend() {
        // Startregel (AK 12, Spec Lebenszyklus 2).
        let status = Mutex::new(TpUploadStatus::default());
        tp_takt_start(true, &status, J);
        assert_eq!(status.lock().unwrap().takt.naechster_ms, Some(J + 60_000));
        status.lock().unwrap().takt.naechster_ms = Some(J + 10_000);
        tp_takt_start(true, &status, J);
        assert_eq!(
            status.lock().unwrap().takt.naechster_ms,
            Some(J + 60_000),
            "zu nah → +60 s"
        );
        status.lock().unwrap().takt.naechster_ms = Some(J + 600_000);
        tp_takt_start(true, &status, J);
        assert_eq!(
            status.lock().unwrap().takt.naechster_ms,
            Some(J + 600_000),
            "bleibt"
        );
        tp_takt_start(false, &status, J);
        assert_eq!(status.lock().unwrap().takt.naechster_ms, None);
        // Flatten: Takt-Felder oben, Merker nie (Frontend-Vertrag `types.ts`).
        let v = serde_json::to_value(TpUploadStatus::default()).unwrap();
        for k in [
            "laeuft",
            "ergebnis",
            "quelle",
            "naechster_ms",
            "geprueft_ms",
            "angehalten",
        ] {
            assert!(v.get(k).is_some(), "Schlüssel {k}");
        }
        assert!(v.get("takt").is_none() && v.get("merker").is_none());
    }
}

/// Spec `ansage-in-teilen`: Teile-Kern mit Zähler-Mock statt Netz.
#[cfg(test)]
mod teile_tests {
    use super::*;

    fn teil_wav(n: usize) -> Vec<u8> {
        let roh: Vec<u8> = (0..n)
            .flat_map(|i| (((i % 50) as i16 - 25) * 400).to_le_bytes())
            .collect();
        crate::tts_teile::wav_aus_pcm16(&roh, 24_000)
    }

    fn ssml_teil(text: &str) -> String {
        format!("<speak><voice name=\"v\">{text}</voice></speak>")
    }

    /// Vertont zwei Ansagen über den RAM-Weg und merkt sich jede Anfrage.
    #[tokio::test]
    async fn teile_zweite_ansage_fragt_nur_die_neuen_namen_an() {
        let cache = Mutex::new(crate::tts_verbrauch::SeitenCache::default());
        let anfragen: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
        let ansage = |namen1: &str, namen2: &str| -> Vec<String> {
            [
                "Feld 3.",
                "Herrendoppel.",
                "Viertelfinale.",
                namen1,
                "gegen",
                namen2,
            ]
            .iter()
            .map(|t| ssml_teil(t))
            .collect()
        };
        let lauf = |teile: Vec<String>| {
            let cache = &cache;
            let anfragen = &anfragen;
            async move {
                let schluessel: Vec<String> = teile.iter().map(|t| format!("k|{t}")).collect();
                teile_zusammenbauen(&teile, &schluessel, TeileCache::Ram(cache), |teil, dir| {
                    // Kriterium 5: der RAM-Weg reicht nie ein Plattenverzeichnis durch.
                    anfragen
                        .lock()
                        .unwrap()
                        .push((teil.to_string(), dir.is_some()));
                    async move {
                        Ok(Vertont {
                            mime: "audio/wav",
                            bytes: teil_wav(2_400),
                            aus_cache: false,
                        })
                    }
                })
                .await
                .unwrap()
            }
        };

        let erste = ansage("Anna Muster und Ben Beispiel", "Cem Test und Dana Probe");
        let e1 = lauf(erste.clone()).await;
        assert_eq!(anfragen.lock().unwrap().len(), 6);
        assert!(!e1.alle_aus_cache);
        // Kriterium 6: es zählen genau die neu vertonten Teile.
        let summe: u64 = erste.iter().map(|t| ansage_zeichen(t)).sum();
        assert_eq!(e1.zeichen_neu, summe);
        assert!(crate::tts_teile::pcm_aus_wav(&e1.wav).is_some());

        anfragen.lock().unwrap().clear();
        let zweite = ansage("Eva Neu und Finn Neu", "Gina Neu und Hans Neu");
        let e2 = lauf(zweite.clone()).await;
        let a = anfragen.lock().unwrap().clone();
        // Kriterium 2: nur die beiden Namen-Teile gehen an den Anbieter.
        assert_eq!(
            a.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>(),
            vec![zweite[3].clone(), zweite[5].clone()]
        );
        assert!(a.iter().all(|(_, platte)| !platte));
        assert_eq!(
            e2.zeichen_neu,
            ansage_zeichen(&zweite[3]) + ansage_zeichen(&zweite[5])
        );

        anfragen.lock().unwrap().clear();
        let e3 = lauf(zweite).await;
        assert!(anfragen.lock().unwrap().is_empty());
        assert!(e3.alle_aus_cache);
        assert_eq!(e3.zeichen_neu, 0);
    }

    #[tokio::test]
    async fn teile_scheitert_ganz_wenn_ein_teil_scheitert() {
        let dir = std::env::temp_dir();
        let teile: Vec<String> = ["Feld 1.", "kaputt"].iter().map(|t| ssml_teil(t)).collect();
        let schluessel: Vec<String> = teile.iter().map(|t| format!("k|{t}")).collect();
        let erg = teile_zusammenbauen(&teile, &schluessel, TeileCache::Platte(&dir), |teil, d| {
            assert!(d.is_some(), "PC-Weg nutzt den Plattencache");
            let kaputt = teil.contains("kaputt");
            async move {
                if kaputt {
                    Err(crate::tts_text::netz::TtsFehler::inhalt("Anbieter 500"))
                } else {
                    Ok(Vertont {
                        mime: "audio/wav",
                        bytes: teil_wav(2_400),
                        aus_cache: true,
                    })
                }
            }
        })
        .await;
        let fehler = erg.err().expect("halbe Ansage darf nicht entstehen");
        assert!(
            fehler.fehler.meldung.contains("Teil 2"),
            "{}",
            fehler.fehler.meldung
        );
    }

    #[tokio::test]
    async fn teile_aus_dem_plattencache_kosten_nichts() {
        let dir = std::env::temp_dir();
        let teile: Vec<String> = ["Feld 1.", "Neu"].iter().map(|t| ssml_teil(t)).collect();
        let schluessel: Vec<String> = teile.iter().map(|t| format!("k|{t}")).collect();
        let e = teile_zusammenbauen(&teile, &schluessel, TeileCache::Platte(&dir), |teil, _| {
            let neu = teil.contains("Neu");
            async move {
                Ok(Vertont {
                    mime: "audio/wav",
                    bytes: teil_wav(2_400),
                    aus_cache: !neu,
                })
            }
        })
        .await
        .unwrap();
        assert!(!e.alle_aus_cache);
        assert_eq!(e.zeichen_neu, ansage_zeichen(&teile[1]));
    }

    #[tokio::test]
    async fn teile_gleiche_teile_nur_einmal_und_hoechstens_drei_gleichzeitig() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cache = Mutex::new(crate::tts_verbrauch::SeitenCache::default());
        let teile: Vec<String> = ["Feld 3.", "A", "B", "C", "D", "E", "Feld 3."]
            .iter()
            .map(|t| ssml_teil(t))
            .collect();
        let schluessel: Vec<String> = teile.iter().map(|t| format!("k|{t}")).collect();
        let anfragen = AtomicUsize::new(0);
        let laufend = AtomicUsize::new(0);
        let spitze = AtomicUsize::new(0);
        let e = teile_zusammenbauen(&teile, &schluessel, TeileCache::Ram(&cache), |_, _| {
            anfragen.fetch_add(1, Ordering::SeqCst);
            let (laufend, spitze) = (&laufend, &spitze);
            async move {
                let jetzt = laufend.fetch_add(1, Ordering::SeqCst) + 1;
                spitze.fetch_max(jetzt, Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                laufend.fetch_sub(1, Ordering::SeqCst);
                Ok(Vertont {
                    mime: "audio/wav",
                    bytes: teil_wav(2_400),
                    aus_cache: false,
                })
            }
        })
        .await
        .unwrap();
        // „Feld 3." vorn und hinten: eine Anfrage, einmal gezählt.
        assert_eq!(anfragen.load(Ordering::SeqCst), 6);
        let einmal: u64 = teile[..6].iter().map(|t| ansage_zeichen(t)).sum();
        assert_eq!(e.zeichen_neu, einmal);
        assert!(spitze.load(Ordering::SeqCst) <= TEILE_GLEICHZEITIG);
        // Beide Vorkommen klingen im Ergebnis mit: sieben Teile, sechs Pausen.
        let (pcm, _) = crate::tts_teile::pcm_aus_wav(&e.wav).unwrap();
        let (eins, _) = crate::tts_teile::pcm_aus_wav(&teil_wav(2_400)).unwrap();
        let teil = crate::tts_teile::randstille_kuerzen(&eins, 24_000).len();
        assert_eq!(pcm.len(), 7 * teil + 6 * 24_000 * 350 / 1000);
    }

    #[tokio::test]
    async fn teile_fehler_bucht_und_cacht_die_schon_bezahlten_teile() {
        let cache = Mutex::new(crate::tts_verbrauch::SeitenCache::default());
        let teile: Vec<String> = ["kaputt", "Feld 1.", "Halbfinale."]
            .iter()
            .map(|t| ssml_teil(t))
            .collect();
        let schluessel: Vec<String> = teile.iter().map(|t| format!("k|{t}")).collect();
        let fehler = teile_zusammenbauen(&teile, &schluessel, TeileCache::Ram(&cache), |t, _| {
            let kaputt = t.contains("kaputt");
            async move {
                if kaputt {
                    Err(crate::tts_text::netz::TtsFehler::inhalt("429"))
                } else {
                    Ok(Vertont {
                        mime: "audio/wav",
                        bytes: teil_wav(2_400),
                        aus_cache: false,
                    })
                }
            }
        })
        .await
        .err()
        .unwrap();
        assert!(
            fehler.fehler.meldung.contains("Teil 1"),
            "{}",
            fehler.fehler.meldung
        );
        assert_eq!(
            fehler.zeichen_neu,
            ansage_zeichen(&teile[1]) + ansage_zeichen(&teile[2])
        );
        // Auch die Teile hinter dem gescheiterten liegen im Cache.
        let mut c = cache.lock().unwrap();
        assert!(c.holen(&schluessel[1], now_ms()).is_some());
        assert!(c.holen(&schluessel[2], now_ms()).is_some());
    }

    // Spec `badhub-push-entkoppeln`, L8: Diese Texte sind verbindlich und
    // stehen wortgleich im Handbuch (`docs/oberflaechen.md`).
    #[test]
    fn status_texte_fuer_gestoert_gedrosselt_angehalten() {
        let zeile = |o: SyncOutcome| {
            let s = status_from(&o);
            (s.kind, s.message)
        };
        assert_eq!(
            zeile(SyncOutcome::PushGestoert { sekunden: 20 }),
            (
                "warn".to_string(),
                "Internet-Strecke gestört — Halle läuft weiter, nächster Versuch in 20 s"
                    .to_string()
            )
        );
        assert_eq!(
            zeile(SyncOutcome::PushGedrosselt {
                uhrzeit: "14:35".into()
            }),
            (
                "warn".to_string(),
                "badhub hat die Anmeldung vorübergehend gesperrt — nächster Versuch um 14:35"
                    .to_string()
            )
        );
        assert_eq!(
            zeile(SyncOutcome::PushAngehalten { wand: false }),
            (
                "push_error".to_string(),
                "Übertragung an badhub angehalten: Passwort prüfen".to_string()
            )
        );
        assert_eq!(
            zeile(SyncOutcome::PushAngehalten { wand: true }),
            (
                "push_error".to_string(),
                "Übertragung an badhub angehalten: Der Server verlangt eine eigene Anmeldung"
                    .to_string()
            )
        );
        assert_eq!(
            zeile(SyncOutcome::PushAbgelehnt {
                status: 413,
                sekunden: 60
            }),
            (
                "warn".to_string(),
                "badhub lehnt den Turnierstand ab (HTTP 413) — nächster Versuch in 60 s"
                    .to_string()
            )
        );
    }

    #[test]
    fn push_ziel_traegt_das_passwort_nicht_im_klartext() {
        let mut cfg = AppConfig::default();
        cfg.badhub.url = "https://badhub.de/api/live_update.php".into();
        cfg.badhub.password = "geheim-1234".into();
        let a = push_ziel(&cfg);
        assert!(!a.contains("geheim"), "{a}");
        // Ein anderes Passwort ist ein anderes Ziel.
        cfg.badhub.password = "anders".into();
        assert_ne!(a, push_ziel(&cfg));
    }

    // ── Spec `badhub-push-entkoppeln`, PR 2a: eine Statuszeile aus zwei Quellen ──

    fn laufend(outcome: &SyncOutcome) -> SyncStatus {
        let mut s = status_from(outcome);
        s.running = true;
        s
    }

    #[test]
    fn btp_fehler_hat_vorrang_vor_der_push_lage() {
        use crate::badhub::sender::PushLage;
        let jetzt = std::time::Instant::now();
        let halt = PushLage::Angehalten { wand: false };
        // BTP weg UND badhub angehalten: die Zeile nennt BTP.
        let s = status_mit_push_lage(
            laufend(&SyncOutcome::BtpError("Zeitüberschreitung".into())),
            &halt,
            jetzt,
        );
        assert_eq!(s.kind, "btp_error");
        // Auch der verworfene leere Snapshot und der Slave bleiben stehen.
        let s = status_mit_push_lage(laufend(&SyncOutcome::SnapshotDiscarded), &halt, jetzt);
        assert_eq!(s.kind, "warn");
        assert!(s.message.contains("leeren Turnier-Stand"));
        let s = status_mit_push_lage(laufend(&SyncOutcome::SlaveActive), &halt, jetzt);
        assert!(s.message.contains("Ansage-Slave"));
        // Läuft der Zyklus sauber, spricht die Lage des Senders.
        let s = status_mit_push_lage(laufend(&SyncOutcome::Abgeliefert), &halt, jetzt);
        assert_eq!(s.kind, "push_error");
        assert_eq!(
            s.message,
            "Übertragung an badhub angehalten: Passwort prüfen"
        );
        // Ein ausgefallener Sender wird rot gemeldet — nie „aktuell".
        let s = status_mit_push_lage(
            laufend(&SyncOutcome::Abgeliefert),
            &PushLage::Ausgefallen,
            jetzt,
        );
        assert_eq!(
            (s.kind.as_str(), s.message.as_str()),
            (
                "push_error",
                "Übertragung an badhub ausgefallen — bitte stoppen und neu starten"
            )
        );
        // Drossel und Ablehnung kommen ebenfalls über die Lage.
        let s = status_mit_push_lage(
            laufend(&SyncOutcome::Abgeliefert),
            &PushLage::Gedrosselt {
                uhrzeit: "14:35".into(),
            },
            jetzt,
        );
        assert!(
            s.message.ends_with("nächster Versuch um 14:35"),
            "{}",
            s.message
        );
        let s = status_mit_push_lage(
            laufend(&SyncOutcome::Abgeliefert),
            &PushLage::Abgelehnt {
                status: 400,
                naechster: jetzt + Duration::from_secs(60),
            },
            jetzt,
        );
        assert_eq!(
            s.message,
            "badhub lehnt den Turnierstand ab (HTTP 400) — nächster Versuch in 60 s"
        );
        // Und im Gutfall (oder bevor der Sender etwas weiß) der Ok-Text.
        for lage in [PushLage::Ok, PushLage::Unbekannt] {
            let s = status_mit_push_lage(laufend(&SyncOutcome::Abgeliefert), &lage, jetzt);
            assert_eq!(
                (s.kind.as_str(), s.message.as_str()),
                ("ok", "Verbunden – Liveticker aktuell")
            );
        }
    }

    #[test]
    fn countdown_rechnet_zum_abrufzeitpunkt() {
        use crate::badhub::sender::PushLage;
        let jetzt = std::time::Instant::now();
        let lage = PushLage::Gestoert {
            naechster: jetzt + Duration::from_secs(40),
        };
        let zeile = |spaeter: u64| {
            status_mit_push_lage(
                laufend(&SyncOutcome::Abgeliefert),
                &lage,
                jetzt + Duration::from_secs(spaeter),
            )
            .message
        };
        assert!(
            zeile(0).ends_with("nächster Versuch in 40 s"),
            "{}",
            zeile(0)
        );
        assert!(
            zeile(14).ends_with("nächster Versuch in 26 s"),
            "{}",
            zeile(14)
        );
        // Nach Ablauf steht nie „in 0 s" da — der Sender probiert mit dem
        // nächsten Zyklus.
        assert!(
            zeile(55).ends_with("nächster Versuch in 1 s"),
            "{}",
            zeile(55)
        );
    }

    #[test]
    fn gestoppte_uebertragung_zeigt_keine_push_lage() {
        use crate::badhub::sender::PushLage;
        // Nach dem Stoppen ist `running` falsch — eine alte Störung darf
        // nicht in der Zeile stehen bleiben.
        let s = status_mit_push_lage(
            SyncStatus::default(),
            &PushLage::Angehalten { wand: false },
            std::time::Instant::now(),
        );
        assert_eq!(s.message, "Nicht verbunden");
    }
}

/// Spec `ansage-offline-stimme`, E1: Ablauf einer Ansage mit Ausfall-Merker,
/// mit einer Attrappe statt Netz.
#[cfg(test)]
mod ausfall_tests {
    use super::*;
    use crate::tts_netzlage::{Netzlage, HARTE_FRIST, HOECHSTDAUER_MS};
    use crate::tts_text::netz::{Klasse, TtsFehler};
    use crate::tts_text::Format;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const HOST: &str = "a.example";

    fn wav() -> Vec<u8> {
        let roh: Vec<u8> = (0..2_400)
            .flat_map(|i| (((i % 50) as i16 - 25) * 400).to_le_bytes())
            .collect();
        crate::tts_teile::wav_aus_pcm16(&roh, 24_000)
    }

    /// Zwei Teile: „Feld 1." und der Name.
    fn ansage(name: &str) -> String {
        format!(
            "<speak><voice name=\"v\">Feld 1.{}{name}</voice></speak>",
            crate::tts_teile::BLOCK_PAUSE
        )
    }

    enum Antwort {
        Wav,
        Fehler(TtsFehler),
        Haengt,
    }

    type Antworter = Box<dyn Fn(&str, Format) -> Antwort + Send + Sync>;

    struct Attrappe {
        antwort: Antworter,
        aufrufe: AtomicUsize,
        /// SSML-Texte, die schon im Plattencache liegen.
        platte: Vec<String>,
        host: &'static str,
        frist: std::time::Duration,
    }

    impl Attrappe {
        fn neu(antwort: impl Fn(&str, Format) -> Antwort + Send + Sync + 'static) -> Self {
            Self {
                antwort: Box::new(antwort),
                aufrufe: AtomicUsize::new(0),
                platte: Vec::new(),
                host: HOST,
                frist: HARTE_FRIST,
            }
        }
        fn aufrufe(&self) -> usize {
            self.aufrufe.load(Ordering::SeqCst)
        }
    }

    impl Stimme for Attrappe {
        fn vertone(
            &self,
            ssml: &str,
            _dir: Option<&std::path::Path>,
            format: Format,
        ) -> impl std::future::Future<Output = Result<Vertont, TtsFehler>> + Send {
            self.aufrufe.fetch_add(1, Ordering::SeqCst);
            let a = (self.antwort)(ssml, format);
            async move {
                match a {
                    Antwort::Wav => Ok(Vertont {
                        mime: "audio/wav",
                        bytes: wav(),
                        aus_cache: false,
                    }),
                    Antwort::Fehler(f) => Err(f),
                    Antwort::Haengt => std::future::pending().await,
                }
            }
        }
        fn aus_plattencache(
            &self,
            ssml: &str,
            _dir: &std::path::Path,
            _format: Format,
        ) -> Option<Vertont> {
            self.platte.iter().any(|s| s == ssml).then(|| Vertont {
                mime: "audio/wav",
                bytes: wav(),
                aus_cache: true,
            })
        }
        fn ram_schluessel(&self, ssml: &str) -> String {
            format!("ram|{ssml}")
        }
        fn host(&self) -> String {
            self.host.to_string()
        }
        fn dienst(&self) -> &'static str {
            "test"
        }
        fn name(&self) -> &'static str {
            "Test"
        }
        fn harte_frist(&self) -> std::time::Duration {
            self.frist
        }
    }

    fn platte_auftrag<'a>(ssml: &'a str, teilen: bool, dir: &'a std::path::Path) -> Auftrag<'a> {
        Auftrag {
            ssml,
            teilen,
            cache: TeileCache::Platte(dir),
            weg: "pc",
            app_dir: None,
        }
    }

    fn ram_auftrag<'a>(
        ssml: &'a str,
        teilen: bool,
        cache: &'a Mutex<crate::tts_verbrauch::SeitenCache>,
    ) -> Auftrag<'a> {
        Auftrag {
            ssml,
            teilen,
            cache: TeileCache::Ram(cache),
            weg: "seite",
            app_dir: None,
        }
    }

    /// K1: Eine schweigende Gegenstelle endet nach der harten Frist als
    /// „Netz" und setzt den Merker — PC-Weg und Seiten-Weg, mit und ohne Teile.
    #[tokio::test(start_paused = true)]
    async fn k1_haengender_dienst_endet_nach_der_harten_frist() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        for teilen in [true, false] {
            for ram in [false, true] {
                let stimme = Attrappe::neu(|_, _| Antwort::Haengt);
                let lage = Mutex::new(Netzlage::default());
                let cache = Mutex::new(crate::tts_verbrauch::SeitenCache::default());
                let auftrag = if ram {
                    ram_auftrag(&ssml, teilen, &cache)
                } else {
                    platte_auftrag(&ssml, teilen, &dir)
                };
                let start = tokio::time::Instant::now();
                let (erg, pruefer) = vertonen_mit_netzlage(&stimme, &lage, auftrag).await;
                let f = erg.err().expect("hängender Dienst darf nicht gelingen");
                assert_eq!((f.klasse, f.kennwort), (Klasse::Netz, "frist"));
                assert_eq!(start.elapsed(), HARTE_FRIST, "teilen={teilen} ram={ram}");
                assert!(pruefer);
                assert!(lage.lock().unwrap().gestoert(HOST, now_ms()));
                // K2: nach „Netz" kein Ganz-Versuch.
                assert_eq!(stimme.aufrufe(), if teilen { 2 } else { 1 });
            }
        }
    }

    /// Gemini bekommt eine längere Frist; die Vertonung wartet genau so
    /// lange und nicht die allgemeine Frist.
    #[tokio::test(start_paused = true)]
    async fn eigene_frist_des_dienstes_gilt() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        let mut stimme = Attrappe::neu(|_, _| Antwort::Haengt);
        stimme.frist = crate::tts_netzlage::GEMINI_FRIST;
        let lage = Mutex::new(Netzlage::default());
        let start = tokio::time::Instant::now();
        let (erg, _) =
            vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, true, &dir)).await;
        assert_eq!(erg.err().map(|f| f.kennwort), Some("frist"));
        assert_eq!(start.elapsed(), crate::tts_netzlage::GEMINI_FRIST);
    }

    /// Nur Gemini hat die lange Frist; die anderen Dienste bleiben bei der
    /// allgemeinen.
    #[test]
    fn nur_gemini_hat_die_lange_frist() {
        let k = || String::from("k");
        let v = || String::from("v");
        let gemini = TtsZiel::Gemini {
            key: k(),
            voice: v(),
            modell: "m",
        };
        assert_eq!(gemini.harte_frist(), crate::tts_netzlage::GEMINI_FRIST);
        for z in [
            TtsZiel::Azure {
                region: "westeurope".into(),
                key: k(),
            },
            TtsZiel::ElevenLabs {
                key: k(),
                voice: v(),
                modell: "m",
            },
            TtsZiel::OpenAi {
                key: k(),
                voice: v(),
                modell: "m",
            },
        ] {
            assert_eq!(z.harte_frist(), HARTE_FRIST);
        }
    }

    fn aufbau_fehler() -> TtsFehler {
        let mut f = TtsFehler::inhalt("Test: keine Verbindung");
        f.klasse = Klasse::Netz;
        f.kennwort = "verbindung";
        f
    }

    /// Turnier 02.01.2027: Ein einzelner gescheiterter Verbindungsaufbau wird
    /// sofort wiederholt. Gelingt der zweite, spricht die Cloud-Stimme und der
    /// Dienst wird nicht gesperrt.
    #[tokio::test]
    async fn gescheiterter_aufbau_wird_einmal_wiederholt() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        for teilen in [true, false] {
            let erster = std::sync::atomic::AtomicBool::new(true);
            let stimme = Attrappe::neu(move |_, _| {
                if erster.swap(false, Ordering::SeqCst) {
                    Antwort::Fehler(aufbau_fehler())
                } else {
                    Antwort::Wav
                }
            });
            let lage = Mutex::new(Netzlage::default());
            let (erg, pruefer) =
                vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, teilen, &dir)).await;
            assert!(erg.is_ok(), "teilen={teilen}");
            assert!(!pruefer);
            assert!(!lage.lock().unwrap().gestoert(HOST, now_ms()));
            assert_eq!(stimme.aufrufe(), if teilen { 3 } else { 2 });
        }
    }

    /// Scheitert auch der zweite Aufbau, ist der Dienst gesperrt. Andere
    /// Netz-Fehler werden nicht wiederholt (die Anfrage kann schon kosten).
    #[tokio::test]
    async fn zweiter_gescheiterter_aufbau_sperrt_andere_fehler_nicht_wiederholt() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        for (fehler, aufrufe) in [
            (aufbau_fehler(), 2),
            (TtsFehler::aus_status("Test", 503, ""), 1),
        ] {
            let stimme = Attrappe::neu(move |_, _| Antwort::Fehler(fehler.clone()));
            let lage = Mutex::new(Netzlage::default());
            let (erg, pruefer) =
                vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, false, &dir)).await;
            assert!(erg.is_err());
            assert!(pruefer);
            assert!(lage.lock().unwrap().gestoert(HOST, now_ms()));
            assert_eq!(stimme.aufrufe(), aufrufe);
        }
    }

    /// Beide Aufbauten passen in die harte Frist und lassen Zeit zum Vertonen
    /// (längste Vertonung im Turnier 02.01.2027: 3,9 s samt Aufbau).
    #[test]
    fn harte_frist_traegt_zwei_aufbauten() {
        let rest = HARTE_FRIST - crate::tts_text::netz::VERBINDUNGSFRIST * 2;
        assert!(rest >= std::time::Duration::from_secs(2));
    }

    /// K2: Nach einem Inhalt-Fehler der Teile kommt der Ganz-Versuch, nach
    /// einem Netz-Fehler nicht.
    #[tokio::test]
    async fn k2_ganz_versuch_nur_nach_inhalt() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        let stimme = Attrappe::neu(|_, f| match f {
            Format::Wav24 => Antwort::Fehler(TtsFehler::inhalt("kaputt")),
            Format::Mp3 => Antwort::Wav,
        });
        let lage = Mutex::new(Netzlage::default());
        let (erg, _) =
            vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, true, &dir)).await;
        assert!(erg.is_ok());
        assert_eq!(stimme.aufrufe(), 3);

        let stimme = Attrappe::neu(|t, f| match (f, t.contains("Name")) {
            (Format::Wav24, true) => Antwort::Fehler(TtsFehler::aus_status("Test", 503, "")),
            (Format::Wav24, false) => Antwort::Wav,
            (Format::Mp3, _) => Antwort::Wav,
        });
        let (erg, pruefer) =
            vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, true, &dir)).await;
        assert_eq!(erg.err().map(|f| f.klasse), Some(Klasse::Netz));
        assert_eq!(stimme.aufrufe(), 2, "kein Ganz-Versuch nach Netz");
        assert!(pruefer);
    }

    /// K3: Bei gesetztem Merker fragt eine nicht gecachte Ansage gar nicht an,
    /// und die Sperre verlängert den Merker nicht.
    #[tokio::test]
    async fn k3_gesperrter_dienst_wird_nicht_angefragt() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        let lage = Mutex::new(Netzlage::default());
        let fast_abgelaufen = now_ms() - (HOECHSTDAUER_MS - 60_000);
        lage.lock().unwrap().netz_fehler(HOST, fast_abgelaufen);
        for teilen in [true, false] {
            let stimme = Attrappe::neu(|_, _| Antwort::Wav);
            let cache = Mutex::new(crate::tts_verbrauch::SeitenCache::default());
            for auftrag in [
                platte_auftrag(&ssml, teilen, &dir),
                ram_auftrag(&ssml, teilen, &cache),
            ] {
                let (erg, pruefer) = vertonen_mit_netzlage(&stimme, &lage, auftrag).await;
                assert_eq!(erg.err().map(|f| f.kennwort), Some("gesperrt"));
                assert!(!pruefer);
            }
            assert_eq!(stimme.aufrufe(), 0);
        }
        assert!(!lage.lock().unwrap().gestoert(HOST, now_ms() + 61_000));
    }

    /// K4: Eine vollständig gecachte Ansage spielt trotz Merker.
    #[tokio::test]
    async fn k4_gecachte_ansage_spielt_trotz_merker() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        let lage = Mutex::new(Netzlage::default());
        lage.lock().unwrap().netz_fehler(HOST, now_ms());

        // PC-Weg: alle Teile auf Platte.
        let mut stimme = Attrappe::neu(|_, _| Antwort::Wav);
        stimme.platte = crate::tts_teile::teile_aus_ssml(&ssml).unwrap();
        let (erg, _) =
            vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, true, &dir)).await;
        assert!(erg.unwrap().aus_cache);
        // PC-Weg ohne Teile: die ganze Ansage auf Platte.
        stimme.platte = vec![ssml.clone()];
        let (erg, _) =
            vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, false, &dir)).await;
        assert!(erg.unwrap().aus_cache);
        // Seiten-Weg: die ganze Ansage im Arbeitsspeicher, auch beim Teilen.
        let cache = Mutex::new(crate::tts_verbrauch::SeitenCache::default());
        cache.lock().unwrap().ablegen(
            stimme.ram_schluessel(&ssml),
            "audio/mpeg".to_string(),
            vec![1, 2, 3],
            now_ms(),
        );
        let (erg, _) =
            vertonen_mit_netzlage(&stimme, &lage, ram_auftrag(&ssml, true, &cache)).await;
        let e = erg.unwrap();
        assert_eq!((e.mime.as_str(), e.bytes), ("audio/mpeg", vec![1, 2, 3]));
        assert_eq!(stimme.aufrufe(), 0);
    }

    /// K5: Drossel, Zugang und Inhalt setzen den Merker nicht.
    #[tokio::test]
    async fn k5_nur_netz_setzt_den_merker() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        for code in [429u16, 401, 403, 400] {
            let stimme =
                Attrappe::neu(move |_, _| Antwort::Fehler(TtsFehler::aus_status("Test", code, "")));
            let lage = Mutex::new(Netzlage::default());
            let (erg, pruefer) =
                vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, true, &dir)).await;
            assert!(erg.is_err());
            assert!(!pruefer, "{code}");
            assert!(!lage.lock().unwrap().gestoert(HOST, now_ms()), "{code}");
        }
    }

    /// K9: Ein gesperrter Dienst sperrt einen anderen nicht.
    #[tokio::test]
    async fn k9_merker_eines_dienstes_sperrt_keinen_anderen() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        let lage = Mutex::new(Netzlage::default());
        lage.lock().unwrap().netz_fehler(HOST, now_ms());
        let mut stimme = Attrappe::neu(|_, _| Antwort::Wav);
        stimme.host = "b.example";
        let (erg, _) =
            vertonen_mit_netzlage(&stimme, &lage, platte_auftrag(&ssml, true, &dir)).await;
        assert!(!erg.unwrap().aus_cache);
        assert_eq!(stimme.aufrufe(), 2);
    }

    /// Schon bezahlte Teile werden auch bei abgelaufener Frist gebucht.
    #[tokio::test(start_paused = true)]
    async fn bezahlte_teile_werden_bei_frist_gebucht() {
        let dir = std::env::temp_dir();
        let ssml = ansage("Name");
        let teile = crate::tts_teile::teile_aus_ssml(&ssml).unwrap();
        let stimme = Attrappe::neu(|t, _| {
            if t.contains("Name") {
                Antwort::Haengt
            } else {
                Antwort::Wav
            }
        });
        let lauf = Lauf {
            cache: TeileCache::Platte(&dir),
            gesperrt: false,
            frist: tokio::time::Instant::now() + HARTE_FRIST,
        };
        let mut buchungen = Vec::new();
        let erg = ansage_vertonen_kern(&stimme, &ssml, Some(&teile), lauf, &mut buchungen).await;
        assert_eq!(erg.err().map(|f| f.kennwort), Some("frist"));
        assert_eq!(buchungen, vec![(ansage_zeichen(&teile[0]), false)]);
    }
}

#[cfg(test)]
mod ansage_ferne_halle_tests {
    use super::cloud_jobs;
    use crate::tablet::relay_client::auftrag_wire;
    use crate::tablet::state::{AnnounceJob, AnnounceJobKind};

    fn job(id: u64, hall: &str, kind: AnnounceJobKind) -> AnnounceJob {
        AnnounceJob {
            id,
            hall: hall.into(),
            created_at_ms: 100_000,
            kind,
        }
    }

    #[test]
    fn auftrag_kommt_beim_slave_an_wie_er_abging() {
        // Hin (Turnier-PC → Draht) und zurück (Draht → Slave) ohne Verlust:
        // Ansageart, Felder, Halle; die Zeit folgt dem Alter.
        let mp = crate::config::MpAnsageZusatz {
            de: "Bitte zum Meetingpoint gehen.".into(),
            en: "Please proceed.".into(),
        };
        let jobs = [
            job(
                1,
                "Halle 2",
                AnnounceJobKind::CourtCall {
                    court_id: 7,
                    match_id: 9,
                    stage: 3,
                    side: relay_proto::PrepCallSide::Team2,
                },
            ),
            job(
                2,
                "Halle 2",
                AnnounceJobKind::MeetingpointCall {
                    match_id: 5,
                    sr: vec!["Meier".into()],
                    ar: vec![],
                },
            ),
        ];
        let wire: Vec<_> = jobs
            .iter()
            .map(|j| auftrag_wire(j, 101_500, Some(&mp)).unwrap())
            .collect();
        assert_eq!(wire[0].alter_ms, 1_500);
        // Der Meetingpoint-Satz hängt nur an Vorbereitungs-Aufträgen.
        assert!(wire[0].meetingpoint_ansage.is_none());
        assert_eq!(
            wire[1].meetingpoint_ansage.as_ref().map(|m| m.de.as_str()),
            Some("Bitte zum Meetingpoint gehen.")
        );
        // Über den Draht (JSON), wie es das Relay durchreicht.
        let ueber_draht: Vec<relay_proto::AnsageAuftragWire> =
            serde_json::from_str(&serde_json::to_string(&wire).unwrap()).unwrap();
        let an = cloud_jobs(ueber_draht, 200_000);
        assert_eq!(an.len(), 2);
        assert_eq!(an[0].job.kind, jobs[0].kind);
        assert_eq!(an[0].job.hall, "Halle 2");
        assert_eq!(an[0].job.created_at_ms, 198_500);
        assert_eq!(an[1].job.kind, jobs[1].kind);
        // Das Frontend liest dieselben Feldnamen wie im Hallennetz.
        let v = serde_json::to_value(&an[0]).unwrap();
        assert_eq!(v["kind"], "court_call");
        assert_eq!(v["courtId"], 7);
        assert_eq!(v["side"], "team2");
        assert_eq!(v["id"], 1);
    }

    #[test]
    fn unbekannter_auftrag_kostet_nicht_die_ganze_charge() {
        let roh = r#"[
            {"id":1,"hall":"B","kind":"aus_der_zukunft","x":1},
            {"id":2,"hall":"B","kind":"court_call","courtId":"kaputt"},
            {"id":3,"hall":"B","kind":"start_play","courtId":4,"matchId":8}
        ]"#;
        let w: Vec<relay_proto::AnsageAuftragWire> = serde_json::from_str(roh).unwrap();
        let an = cloud_jobs(w, 1_000);
        assert_eq!(an.len(), 1);
        assert_eq!(an[0].job.id, 3);
    }
}
