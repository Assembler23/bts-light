//! Eingebetteter HTTP+WebSocket-Server für die Schiedsrichter-Tablets
//! (LAN-Modus).
//!
//! bts-light ist damit der zentrale Hub: Tablets laden die Spielzettel-UI,
//! binden sich an einen Court, bekommen das von BTP zugewiesene Match,
//! zählen Punkte (Live-Score → Liveticker) und schreiben am Spielende das
//! Ergebnis via `SENDUPDATE` zurück nach BTP.
//!
//! Im Cloud-Modus läuft dieser Server nicht – stattdessen verbindet sich
//! [`crate::tablet::relay_client`] ausgehend zum Relay. Die Kernlogik
//! ([`ServerCtx`], [`process_result`], [`handle_score`], [`match_brief`])
//! ist `pub(crate)` und wird von beiden Modi geteilt.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};

use relay_proto::{
    device_code, html_escape, path_encode, MatchBrief, PlayerBrief, ResultBody, ResultResponse,
    ServerMsg, SetAb, TabletMsg,
};

use crate::badhub::diff::Update;
use crate::badhub::payload::build_tupdate;
use crate::badhub::push;
use crate::btp::model::{BtpMatch, MatchStatus};
use crate::btp::proto;
use crate::config::{AppConfig, CourtMonitorConfig};
use crate::tablet::assets::{self, Seite};
use crate::tablet::monitor;
use crate::tablet::perf;
use crate::tablet::state::{reconnect_decision, ReconnectDecision, TabletState};

/// Fester Port des Tablet-Servers im Hallen-LAN.
pub const TABLET_PORT: u16 = 8088;

/// Geteilter Kontext der Tablet-Logik – im LAN-Modus von den HTTP-/WS-
/// Handlern genutzt, im Cloud-Modus vom Relay-Client.
pub struct ServerCtx {
    pub tablet: Arc<TabletState>,
    config: AppConfig,
    pub(crate) http: reqwest::Client,
    /// Request-IDs für Liveticker-Pushes. Eigener Zähler – Badhub spiegelt
    /// `rid` nur zurück, dedupliziert nicht; eine Kollision mit dem
    /// Sync-Loop wäre folgenlos.
    rid: AtomicU64,
    /// Verzeichnis der hochgeladenen Court-Monitor-Werbebilder (`court-ads`).
    pub monitor_dir: PathBuf,
    /// Pfad zur `config.json` – der Court-Monitor lädt seine Konfiguration
    /// frisch von dort, damit Änderungen im Tool ohne Neustart greifen.
    config_path: PathBuf,
    /// Pfad zur Monitor-Zuweisungsdatei (Gerät → CourtID). Wird frisch
    /// gelesen, damit Zuweisungen aus dem Tool sofort greifen.
    pub assignments_path: PathBuf,
    /// App-Log-Verzeichnis (wie „Logs öffnen"). Hierhin schreibt der Server die
    /// von den Tablets hochgeladenen Diagnoselogs (Unterordner `tablet-logs`).
    pub log_dir: PathBuf,
    /// Derselbe In-Memory-Konfigurationsstand wie `AppState.config`
    /// (`commands.rs`) — ein einziges, geteiltes `Arc<Mutex<_>>` statt zweier
    /// getrennter Kopien. `ServerCtx::mutate_app_config` (TlAction-
    /// Ausführungen, Panel-Profile, Spec tl-web-panelsystem, ADR 0025) und
    /// `commands::mutate_config` (Tauri-Commands wie `save_config`,
    /// `tl_device_add`) sperren so exakt dasselbe Schloss: Egal welcher der
    /// beiden Wege zuerst dran ist, der zweite sieht garantiert den Stand
    /// des ersten als Ausgangspunkt seines eigenen Lesen-Ändern-Schreiben-
    /// Zyklus — kein Lost-Update mehr zwischen den beiden Schreibpfaden.
    /// (Vorher schrieb `mutate_app_config` direkt an der Platte vorbei am
    /// In-Memory-Stand; ein `save_config` danach überschrieb die Datei mit
    /// dem veralteten In-Memory-Stand und löschte den Platten-Schreibvorgang
    /// wieder kommentarlos.)
    shared_config: Arc<std::sync::Mutex<AppConfig>>,
    /// Warteschlange der Live-Score-Pushes an badhub, je Feld serialisiert
    /// und gebündelt — siehe [`ScorePushQueue`].
    score_push: Arc<ScorePushQueue>,
    /// Die Strecke zu badhub, geteilt mit dem Sync-Zyklus: Ist sie nicht
    /// frei, gehen auch keine Tablet-Punkte hinaus.
    push_tor: crate::badhub::strecke::Tor,
    /// Zwischenstand des Config-Lesens: `(Änderungszeit, Größe, geparst)`.
    ///
    /// `app_config()` läuft auf den heißesten Pfaden — jede TL-Anfrage
    /// prüft damit ihren Zugang, jeder Monitor-Abruf seine Einstellungen —
    /// und las bisher **jedes Mal** `config.json` von der Platte und
    /// parste sie neu. Jetzt entscheidet ein Blick auf Änderungszeit und
    /// Größe: Ist die Datei unverändert, gibt es die gemerkte Fassung.
    /// Die Semantik bleibt exakt dieselbe (jede geschriebene Änderung
    /// wird erkannt, ein unlesbarer Stand meldet weiterhin einen Fehler) —
    /// nur ohne das Lesen und Parsen (Review-Vorschlag 18.08.2026).
    config_cache: std::sync::Mutex<Option<(std::time::SystemTime, u64, Arc<AppConfig>)>>,
    /// Zwischenstand der Werbebild-Liste: `(Änderungszeit des Ordners,
    /// Dateinamen)`. `list_ads` macht ein `read_dir` samt Sortieren —
    /// auf den Monitor-Pfaden lief das bei **jedem** Abruf, bei zwanzig
    /// Anzeigen also achtzigmal je Sekunde. Der Ordner ändert sich nur,
    /// wenn jemand ein Bild hochlädt oder löscht (Review 18.08.2026).
    ads_cache: std::sync::Mutex<Option<(std::time::SystemTime, Vec<String>)>>,
    /// Das dekodierte Turnierlogo, gemerkt an `(Länge, MIME)` der
    /// Base64-Daten: Sonst dekodierte jeder Abruf der Logo-Route die bis
    /// zu 2,7 MB Base64 neu — bei zwanzig Anzeigen regelmäßig.
    logo_cache: std::sync::Mutex<LogoCache>,
    /// Zwischenstand der „Leisten-Sponsor"-Markierungen, gemerkt an
    /// `(Änderungszeit, Größe)` der Datei. Sie wird nur beim Setzen eines
    /// Häkchens im Setup geschrieben, aber von jedem `/info/ad/state`
    /// gelesen und geparst — das ist die Werbe-Seite im 5-Sekunden-Takt
    /// plus die Sponsor-Leiste jeder Anzeige im Minuten-Takt.
    bar_cache: std::sync::Mutex<BarCache>,
    /// Zwischenstand des Werbe-Stils je Bild (Hintergrundfarbe,
    /// Feldbezeichnung), gemerkt am **Inhalt** der Datei. Sie wird beim
    /// Einstellen einmal geschrieben, aber von jedem Monitor-Poll gelesen —
    /// gespart wird das JSON-Parsen. Sich auf die Verzeichnis-Änderungszeit
    /// des `ads_cache` zu verlassen, wäre falsch: Ein Stil-Wechsel fasst kein
    /// Bild an.
    style_cache: std::sync::Mutex<StyleCache>,
    /// Zwischenstand der Stream-Markierungen (Spec `stream-werbung`), am
    /// **Inhalt** der Datei gemerkt: Ein Umhaken zwischen zwei Bildern mit
    /// gleich langem Namen (`ad-<ms>.png`) ist längenerhaltend — derselbe
    /// Grund wie beim Werbe-Stil.
    stream_cache: std::sync::Mutex<StreamCache>,
    /// Zwischenstand der Kombi-Ausrichtung je Gerät, ebenfalls am **Inhalt**
    /// der Datei gemerkt (ADR 0049). Aus demselben Grund wie beim Werbe-Stil:
    /// Zwei Geräte gegenläufig umzustellen ist längenerhaltend und wäre an
    /// `(Änderungszeit, Größe)` nicht zu erkennen — der Zwischenstand
    /// lieferte die alte Ausrichtung dann unbegrenzt weiter.
    combo_dir_cache: std::sync::Mutex<ComboDirCache>,
    /// Zuletzt gebauter TL-Zustand für die Spielfolge-Anzeige samt Bauzeit
    /// (Spec spielfolge-anzeige). Gemeinsam für alle Spielfolge-TVs, damit
    /// der teure `tl::build_state` höchstens alle
    /// [`SPIELFOLGE_CACHE_MS`] läuft — unabhängig von der Zahl der Geräte.
    /// Gebaut wird nur auf Abruf: ohne Spielfolge-TV keine Last.
    spielfolge_cache: std::sync::Mutex<Option<(u64, Arc<crate::tablet::tl::TlState>)>>,
}

/// Lebensdauer des Spielfolge-Caches.
const SPIELFOLGE_CACHE_MS: u64 = 3_000;

/// Das dekodierte Turnierlogo, geschlüsselt nach der Marke seines Inhalts.
type LogoCache = Option<(String, Arc<Vec<u8>>)>;

/// Die „Leisten-Sponsor"-Markierungen, geschlüsselt nach
/// `(Änderungszeit, Größe)` ihrer Datei.
type BarCache = Option<((std::time::SystemTime, u64), Arc<HashSet<String>>)>;

/// Der Werbe-Stil je Bilddatei, geschlüsselt nach dem **Dateiinhalt** — siehe
/// [`ServerCtx::ad_style`], warum hier nicht `(Änderungszeit, Größe)` reicht.
type StyleCache = Option<(String, Arc<HashMap<String, monitor::AdStyle>>)>;

/// Die Stream-Markierungen, geschlüsselt nach dem **Dateiinhalt** — siehe
/// [`ServerCtx::ad_stream`].
type StreamCache = Option<(String, Arc<HashSet<String>>)>;

/// Die Kombi-Ausrichtung je Gerät, geschlüsselt nach dem **Dateiinhalt** —
/// siehe [`ServerCtx::combo_dirs`].
type ComboDirCache = Option<(String, Arc<monitor::ComboDirStore>)>;

/// Die Live-Score-Pushes an badhub, **je Feld serialisiert und
/// gebündelt** — und vor allem: **außerhalb** der Tablet-Verbindung.
///
/// Vorher lief der Push mitten in der WebSocket-Schleife des Tablets, mit
/// 15 s Timeout. Der Server erwartet aber spätestens nach 10 s ein
/// Lebenszeichen desselben Sockets (`STALE_AFTER`) — ein hängendes badhub
/// ließ die Verbindung also auflaufen, der Server schloss sie **und gab
/// das Feld frei**. Bei zwanzig Feldern hätte das alle zugleich getroffen
/// (Analyse 18.08.2026). Der Push gehört deshalb hinter die Verbindung,
/// nicht hinein.
///
/// Trotzdem kein blindes `spawn` je Punkt: Zwei Pushes desselben Felds
/// dürfen sich nicht überholen (badhub zeigte sonst kurzzeitig den
/// älteren Stand). Deshalb ist je Feld immer nur einer unterwegs, und
/// während er läuft, sammelt sich nur der **neueste** Stand an — ein
/// Punkteregen wird so zusätzlich zusammengefasst statt in eine
/// Anfragen-Lawine übersetzt.
#[derive(Default)]
struct ScorePushQueue {
    /// Beides unter EINEM Schloss, damit „nichts mehr da, ich höre auf"
    /// und „ich stelle etwas ein" nicht ineinander rutschen können — sonst
    /// bliebe ein zuletzt eingestellter Stand ungesendet liegen.
    inner: std::sync::Mutex<ScorePushState>,
}

#[derive(Default)]
struct ScorePushState {
    /// Feld → neuester noch nicht gesendeter Stand, mit dem Spiel, zu dem
    /// er gehört.
    pending: HashMap<i64, (i64, crate::badhub::diff::Update)>,
    /// Felder, für die gerade ein Push unterwegs ist.
    busy: std::collections::HashSet<i64>,
}

impl ScorePushQueue {
    /// Stellt einen Stand ein. `true` = für dieses Feld läuft noch kein
    /// Arbeiter, der Aufrufer muss einen starten.
    fn einstellen(
        &self,
        court_id: i64,
        match_id: i64,
        update: crate::badhub::diff::Update,
    ) -> bool {
        let mut g = self.inner.lock().expect("Score-Push-Mutex nicht vergiftet");
        g.pending.insert(court_id, (match_id, update));
        g.busy.insert(court_id)
    }

    /// Der nächste zu sendende Stand eines Felds — oder `None`, wenn
    /// nichts mehr ansteht. Im `None`-Fall meldet sich der Arbeiter
    /// **unter demselben Schloss** ab: Ein Stand, der genau jetzt
    /// eingestellt wird, sieht uns dann nicht mehr als beschäftigt und
    /// startet seinen eigenen Arbeiter — so bleibt kein Stand liegen.
    fn naechster(&self, court_id: i64) -> Option<(i64, crate::badhub::diff::Update)> {
        let mut g = self.inner.lock().expect("Score-Push-Mutex nicht vergiftet");
        match g.pending.remove(&court_id) {
            Some(eintrag) => Some(eintrag),
            None => {
                g.busy.remove(&court_id);
                None
            }
        }
    }
}

impl ServerCtx {
    /// Stellt einen Live-Score zum Senden ein und kehrt **sofort** zurück.
    fn queue_score_push(&self, court_id: i64, match_id: i64, update: crate::badhub::diff::Update) {
        if !self.score_push.einstellen(court_id, match_id, update) {
            // Für dieses Feld läuft schon einer — er nimmt den neuen
            // Stand mit, sobald er fertig ist.
            return;
        }
        let queue = self.score_push.clone();
        let tablet = self.tablet.clone();
        let http = self.http.clone();
        let url = self.config.badhub.url.clone();
        let password = self.config.badhub.password.clone();
        let tor = self.push_tor.clone();
        tokio::spawn(async move {
            while let Some((match_id, update)) = queue.naechster(court_id) {
                // Veraltet-Prüfung DIREKT vor dem Senden (Review-Fund
                // 18.08.2026): Zwischen Einstellen und Senden kann ein
                // hängendes badhub Minuten liegen lassen. In der Zeit kann
                // das Spiel enden und die Turnierleitung das Ergebnis
                // **korrigiert** haben — ein nachträglich eintreffender
                // Live-Stand überschriebe die Korrektur im Liveticker, und
                // der Diff des Sync-Zyklus schickt ein beendetes Match nie
                // wieder mit. Steht das Spiel nicht mehr auf dem Feld oder
                // ist es in BTP finalisiert, wird der Stand verworfen.
                if match_id != 0 {
                    let noch_aktuell =
                        tablet.match_for_court(court_id).map(|m| m.id) == Some(match_id);
                    if !noch_aktuell || tablet.is_match_finalized(court_id, match_id) {
                        tracing::info!(
                            "Live-Score für Match {match_id} verworfen: nicht mehr aktuell \
                             (Spiel beendet oder Feld neu belegt)"
                        );
                        continue;
                    }
                }
                let Some((kanal, body)) = push::update_koerper(&update) else {
                    continue;
                };
                // Ist die Strecke nicht frei (gestört, gedrosselt, angehalten,
                // `tset` abgelehnt), wird der Punkt verworfen statt gesendet:
                // Der nächste Versuch des Sync-Zyklus ist ohnehin ein voller
                // `tset`, der den Stand trägt. Früher ging nach einem
                // abgelehnten Passwort je Punkt eine weitere Anfrage hinaus —
                // und badhub sperrt die IP nach fünf Fehlversuchen.
                let darf = tor
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .beginnen(kanal, std::time::Instant::now());
                if !darf {
                    continue;
                }
                let ausgang = push::sende(&http, &url, &password, kanal, body).await;
                // Die Strecke schreibt die Log-Zeile (eine je Zustandswechsel,
                // nicht eine je Punkt).
                tor.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .melden(kanal, &ausgang, None, std::time::Instant::now());
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tablet: Arc<TabletState>,
        config: AppConfig,
        http: reqwest::Client,
        monitor_dir: PathBuf,
        config_path: PathBuf,
        assignments_path: PathBuf,
        log_dir: PathBuf,
        shared_config: Arc<std::sync::Mutex<AppConfig>>,
    ) -> Self {
        Self {
            tablet,
            config,
            http,
            rid: AtomicU64::new(1),
            monitor_dir,
            config_path,
            assignments_path,
            log_dir,
            shared_config,
            config_cache: std::sync::Mutex::new(None),
            ads_cache: std::sync::Mutex::new(None),
            logo_cache: std::sync::Mutex::new(None),
            bar_cache: std::sync::Mutex::new(None),
            style_cache: std::sync::Mutex::new(None),
            stream_cache: std::sync::Mutex::new(None),
            combo_dir_cache: std::sync::Mutex::new(None),
            spielfolge_cache: std::sync::Mutex::new(None),
            score_push: Arc::new(ScorePushQueue::default()),
            push_tor: crate::badhub::strecke::Strecke::frisch().als_tor(),
        }
    }

    /// Hängt die Punkt-Sendungen an die geteilte Strecke des Sync-Zyklus
    /// (Spec `badhub-push-entkoppeln`, PR 1).
    pub fn mit_push_tor(mut self, tor: crate::badhub::strecke::Tor) -> Self {
        self.push_tor = tor;
        self
    }

    fn next_rid(&self) -> u64 {
        self.rid.fetch_add(1, Ordering::Relaxed)
    }

    /// Lädt die aktuelle Court-Monitor-Konfiguration frisch von der Platte.
    /// Schlägt das Lesen fehl, gelten die Default-Werte.
    pub fn monitor_config(&self) -> CourtMonitorConfig {
        self.app_config_result()
            .map(|c| c.court_monitor)
            .unwrap_or_default()
    }

    /// Gesamte App-Config frisch von der Platte (Default bei Fehler) – für
    /// Aufrufer, die mehrere Felder daraus brauchen, ohne doppelt zu lesen.
    pub fn app_config(&self) -> AppConfig {
        self.app_config_result().unwrap_or_default()
    }

    /// Wie [`Self::app_config`], aber **ohne Kopie** — für die heißen
    /// Pfade.
    ///
    /// `AppConfig` trägt unter anderem das Turnierlogo als Base64-Text
    /// (bis 2,7 MB). Auf den Monitor-Routen wurde es bei jedem Abruf
    /// mitkopiert, teils zweimal — bei zwanzig Anzeigen mit ihrem
    /// 250-ms-Takt ergab das hunderte Megabyte reines Kopieren pro
    /// Sekunde (Analyse 18.08.2026). Wer nur lesen will, nimmt das
    /// `Arc`.
    pub fn app_config_arc(&self) -> Arc<AppConfig> {
        self.app_config_arc_result().unwrap_or_default()
    }

    pub(crate) fn app_config_arc_result(&self) -> Result<Arc<AppConfig>, String> {
        let meta = std::fs::metadata(&self.config_path).map_err(|e| e.to_string())?;
        let stempel = (meta.modified().map_err(|e| e.to_string())?, meta.len());
        {
            let cache = self
                .config_cache
                .lock()
                .expect("Config-Cache nicht vergiftet");
            if let Some((zeit, groesse, config)) = cache.as_ref() {
                if (*zeit, *groesse) == stempel {
                    return Ok(config.clone());
                }
            }
        }
        let config = Arc::new(AppConfig::load_from(&self.config_path).map_err(|e| e.to_string())?);
        *self
            .config_cache
            .lock()
            .expect("Config-Cache nicht vergiftet") = Some((stempel.0, stempel.1, config.clone()));
        Ok(config)
    }

    /// Das dekodierte Turnierlogo — aus dem Zwischenstand, solange die
    /// Marke des Inhalts gleich bleibt (siehe `logo_cache`). `marke` ist
    /// dieselbe, die die Route als `ETag` ausgibt.
    fn logo_bytes(&self, logo: &crate::config::LogoConfig, marke: &str) -> Option<Arc<Vec<u8>>> {
        use base64::Engine;
        let schluessel = marke.to_string();
        {
            let cache = self.logo_cache.lock().expect("Logo-Cache nicht vergiftet");
            if let Some((gemerkt, bytes)) = cache.as_ref() {
                if *gemerkt == schluessel {
                    return Some(bytes.clone());
                }
            }
        }
        let bytes = Arc::new(
            base64::engine::general_purpose::STANDARD
                .decode(logo.data.as_bytes())
                .ok()?,
        );
        *self.logo_cache.lock().expect("Logo-Cache nicht vergiftet") =
            Some((schluessel, bytes.clone()));
        Some(bytes)
    }

    /// Werbebilder des Court-Monitors — aus dem Zwischenstand, solange
    /// sich der Ordner nicht geändert hat (siehe `ads_cache`).
    fn ads(&self) -> Vec<String> {
        let zeit = std::fs::metadata(&self.monitor_dir)
            .and_then(|m| m.modified())
            .ok();
        if let Some(zeit) = zeit {
            {
                let cache = self.ads_cache.lock().expect("Ads-Cache nicht vergiftet");
                if let Some((gemerkt, namen)) = cache.as_ref() {
                    if *gemerkt == zeit {
                        return namen.clone();
                    }
                }
            }
            let namen = monitor::list_ads(&self.monitor_dir);
            // Eine LEERE Liste nicht merken: `list_ads` liefert sie auch
            // dann, wenn das Verzeichnis-Lesen fehlschlug (Virenscanner,
            // kurze Sperre). Gemerkt würde daraus „dieses Turnier hat
            // keine Werbung", bis jemand ein Bild anfasst oder die App neu
            // startet — vorher versuchte es jeder Abruf erneut. Dieselbe
            // Abwägung wie beim Config-Zwischenstand: Fehler merkt man
            // sich nicht (Review-Fund 18.08.2026).
            if !namen.is_empty() {
                *self.ads_cache.lock().expect("Ads-Cache nicht vergiftet") =
                    Some((zeit, namen.clone()));
            }
            return namen;
        }
        // Kein Zeitstempel lesbar (Ordner fehlt): wie bisher direkt lesen.
        monitor::list_ads(&self.monitor_dir)
    }

    /// Die als „Leisten-Sponsor" markierten Dateinamen — aus dem
    /// Zwischenstand, solange die Datei unverändert ist (siehe `bar_cache`).
    /// Fehlt die Datei (Normalfall ohne Sponsoren), bleibt es beim leeren
    /// Ergebnis ohne Zwischenstand.
    fn ad_bar(&self) -> Arc<HashSet<String>> {
        let pfad = self.monitor_dir.join(monitor::AD_BAR_FILE);
        let stempel = std::fs::metadata(&pfad)
            .and_then(|m| Ok((m.modified()?, m.len())))
            .ok();
        let Some(stempel) = stempel else {
            return Arc::new(HashSet::new());
        };
        {
            let cache = self.bar_cache.lock().expect("Bar-Cache nicht vergiftet");
            if let Some((gemerkt, namen)) = cache.as_ref() {
                if *gemerkt == stempel {
                    return namen.clone();
                }
            }
        }
        let namen = Arc::new(monitor::read_ad_bar(&pfad));
        *self.bar_cache.lock().expect("Bar-Cache nicht vergiftet") = Some((stempel, namen.clone()));
        namen
    }

    /// Der Anzeige-Stil je Werbebild — aus dem Zwischenstand, solange der
    /// **Inhalt** der Datei unverändert ist. Fehlt sie (Normalfall), bleibt es
    /// beim leeren Ergebnis: dann gilt für jedes Bild die Vorgabe.
    ///
    /// Anders als bei `ad_bar()` ist der Schlüssel hier der Dateiinhalt und
    /// nicht `(Änderungszeit, Größe)`. Der Grund ist eine Eigenheit genau
    /// dieser Datei: Eine Farbänderung ist **längenerhaltend** (`#rrggbb` →
    /// `#rrggbb`), und Windows-Schreibzeitstempel rücken nur im ~15,6-ms-Takt
    /// vor. Zwei Farbwechsel innerhalb eines Ticks wären am alten Schlüssel
    /// nicht zu unterscheiden gewesen — der Zwischenstand hätte die alte Farbe
    /// dann unbegrenzt weitergereicht (Review 20.08.2026). Die Datei ist ein
    /// paar hundert Byte groß; gespart wird weiterhin das JSON-Parsen, das
    /// Lesen bedient ohnehin der Datei-Cache des Systems.
    fn ad_style(&self) -> Arc<HashMap<String, monitor::AdStyle>> {
        let pfad = self.monitor_dir.join(monitor::AD_STYLE_FILE);
        let Ok(roh) = std::fs::read_to_string(&pfad) else {
            return Arc::new(HashMap::new());
        };
        {
            let cache = self.style_cache.lock().expect("Stil-Cache nicht vergiftet");
            if let Some((gemerkt, stile)) = cache.as_ref() {
                if *gemerkt == roh {
                    return stile.clone();
                }
            }
        }
        let stile = Arc::new(monitor::parse_ad_style(&roh));
        *self.style_cache.lock().expect("Stil-Cache nicht vergiftet") = Some((roh, stile.clone()));
        stile
    }

    /// Die für die Stream-Werbung freigegebenen Dateinamen — aus dem
    /// Zwischenstand, solange der Inhalt der Datei unverändert ist. Fehlt sie
    /// (Normalfall), ist die Menge leer: Ohne Häkchen steht nichts im Stream.
    fn ad_stream(&self) -> Arc<HashSet<String>> {
        let pfad = self.monitor_dir.join(monitor::AD_STREAM_FILE);
        let Ok(roh) = std::fs::read_to_string(&pfad) else {
            return Arc::new(HashSet::new());
        };
        {
            let cache = self
                .stream_cache
                .lock()
                .expect("Stream-Cache nicht vergiftet");
            if let Some((gemerkt, namen)) = cache.as_ref() {
                if *gemerkt == roh {
                    return namen.clone();
                }
            }
        }
        let namen: HashSet<String> = serde_json::from_str::<Vec<String>>(&roh)
            .map(|v| v.into_iter().collect())
            .unwrap_or_default();
        let namen = Arc::new(namen);
        *self
            .stream_cache
            .lock()
            .expect("Stream-Cache nicht vergiftet") = Some((roh, namen.clone()));
        namen
    }

    /// Die Kombi-Ausrichtung je Gerät (ADR 0049), gemerkt am **Inhalt** der
    /// Datei — aus demselben Grund wie bei [`Self::ad_style`]: Zwei Geräte
    /// gegenläufig umzustellen ist längenerhaltend, und Windows-Zeitstempel
    /// rücken nur im ~15,6-ms-Takt vor. Gelesen wird die Datei von jedem
    /// Kombi-Poll (Sekundentakt je Gerät), geschrieben nur beim Einstellen.
    pub(crate) fn combo_dirs(&self) -> Arc<monitor::ComboDirStore> {
        let pfad = self
            .assignments_path
            .with_file_name(monitor::MONITOR_COMBO_DIR_FILE);
        let Ok(roh) = std::fs::read_to_string(&pfad) else {
            return Arc::new(monitor::ComboDirStore::default());
        };
        {
            let cache = self
                .combo_dir_cache
                .lock()
                .expect("Kombi-Cache nicht vergiftet");
            if let Some((gemerkt, store)) = cache.as_ref() {
                if *gemerkt == roh {
                    return store.clone();
                }
            }
        }
        let store = Arc::new(serde_json::from_str(&roh).unwrap_or_default());
        *self
            .combo_dir_cache
            .lock()
            .expect("Kombi-Cache nicht vergiftet") = Some((roh, Arc::clone(&store)));
        store
    }

    /// Wie [`Self::app_config`], aber **mit** dem Lesefehler.
    ///
    /// Für Entscheidungen, bei denen „Datei gerade nicht lesbar" etwas ganz
    /// anderes bedeutet als „so ist es eingestellt": Der Widerruf der
    /// Turnierleitungs-Zugänge etwa. Die Datei wird beim Speichern
    /// abgeschnitten und neu geschrieben — trifft der Abgleich genau dieses
    /// Fenster, ergäbe die Standard-Konfiguration „keine Geräte
    /// zugelassen", und alle Turnierleitungs-Geräte flögen für einen Takt
    /// hinaus.
    pub fn app_config_result(&self) -> Result<AppConfig, String> {
        // Datei-Stempel statt Datei-Inhalt: Ändert sich weder Zeitpunkt
        // noch Größe, ist es dieselbe Datei — dann genügt die gemerkte
        // Fassung. Beides gemeinsam, weil eine Änderung innerhalb
        // derselben Zeitstempel-Auflösung sonst durchrutschen könnte.
        // Der Datei-Stempel entscheidet (siehe `app_config_arc_result`);
        // hier nur die Kopie für Aufrufer, die eine eigene Fassung
        // brauchen.
        self.app_config_arc_result().map(|c| (*c).clone())
    }

    /// Lässt `f` den **geteilten** In-Memory-Stand ändern (`shared_config`,
    /// dasselbe `Arc<Mutex<_>>` wie `AppState.config`) und schreibt das
    /// Ergebnis nach `config.json` — für TlAction-Ausführungen, die
    /// `AppConfig`-Zustand pflegen (Panel-Profile, Spec tl-web-panelsystem,
    /// ADR 0025). `f` darf die Änderung selbst ablehnen (`Err`) — dann
    /// bleiben weder Datei noch In-Memory-Stand angetastet.
    ///
    /// **Kein Lost-Update mehr zwischen den zwei Schreibpfaden:** Der Guard
    /// auf `shared_config` wird über den ganzen Lesen-Ändern-Schreiben-
    /// Zyklus gehalten (nicht nur ums Schreiben) — dasselbe Schloss, das
    /// auch `commands::mutate_config` (Tauri-Commands: `save_config`,
    /// `tl_device_add`, …) hält. Zwei praktisch gleichzeitige Aufrufe (z. B.
    /// zwei Geräte, die im selben Moment ein Profil speichern, ODER ein
    /// Profil-Speichern gleichzeitig mit einer Einstellungsänderung im
    /// Setup-Assistenten) laufen so strikt nacheinander, und jeder sieht als
    /// Ausgangspunkt garantiert den Stand des jeweils anderen — „der letzte
    /// gewinnt" (von der Spec ausdrücklich erlaubt), nie ein stiller
    /// Datenverlust.
    pub(crate) fn mutate_app_config<T>(
        &self,
        f: impl FnOnce(&mut AppConfig) -> Result<T, relay_proto::TlResponse>,
    ) -> Result<T, relay_proto::TlResponse> {
        let mut guard = self
            .shared_config
            .lock()
            .expect("Config-Mutex nicht vergiftet");
        let mut config = guard.clone();
        let result = f(&mut config)?;
        config.save_to(&self.config_path).map_err(|e| {
            relay_proto::TlResponse::err(
                relay_proto::TlErrorCode::NotAllowed,
                format!("Konfiguration nicht schreibbar: {e}"),
            )
        })?;
        // Gemerkte Fassung verwerfen: Der Datei-Stempel ist zwar frisch,
        // aber eine Änderung innerhalb derselben Zeitstempel-Auflösung
        // (gleiche Größe, gleiche Zeit) würde sonst übersehen. Bei einem
        // Schreibvorgang, den wir selbst auslösen, ist das billig zu
        // vermeiden.
        *self
            .config_cache
            .lock()
            .expect("Config-Cache nicht vergiftet") = None;
        *guard = config;
        // Der Antwortcache der Übersicht trägt Werte aus der Konfiguration
        // (Hallen-Farben, Aufruf-Timer) — nach einem Schreibvorgang ist er
        // überholt (Spec monitor-livestand-push, S1).
        //
        // **Zuletzt**, nach dem Verwerfen der gemerkten Fassung: Ein
        // gleichzeitiges `/health` sähe sonst die neue Revision und über
        // `app_config_arc()` noch die alte Konfiguration — und legte deren
        // Hallen-Farben unter der neuen Revision ab (Review-Fund 19.08.2026).
        self.tablet.bump_overview_rev();
        Ok(result)
    }

    /// Lädt die Geräte→Target-Zuweisungen frisch von der Platte. Ein
    /// Target ist entweder eine CourtID (klassischer Court-Monitor) oder
    /// ein Info-Display (`InfoOverview` / `InfoPreparation`).
    pub fn monitor_assignments(&self) -> HashMap<String, relay_proto::MonitorTarget> {
        monitor::read_assignments(&self.assignments_path)
    }
}

/// Baut den Router mit allen Routen — ohne Listener, ohne Takt.
///
/// Eigene Funktion, damit ein **zweiter** Listener (TLS auf 8443, ADR 0047)
/// dieselben Routen bedienen kann, ohne `run` zu duplizieren. Der
/// TL-Erkennungstakt gehört bewusst NICHT hierher: Er läuft genau einmal
/// (siehe `run`) — zwei Takte schrieben beide `notify_tl`.
pub fn router(ctx: Arc<ServerCtx>) -> Router {
    Router::new()
        // TV-Launcher: kurze Root-Adresse landet auf einem Auswahl-Menü
        // (Fernbedienung statt langer ?halle=-URLs). Kurz-Pfade leiten direkt.
        .route("/", get(tv_page))
        .route("/tv", get(tv_page))
        .route("/status", get(index))
        .route("/alle", get(|| async { Redirect::to("/info/overview") }))
        .route("/next", get(|| async { Redirect::to("/info/preparation") }))
        .route("/h/{n}", get(hall_short))
        .route("/court/{id}", get(court_page))
        // Statisches Segment hat Vorrang vor `{id}` (axum/matchit).
        .route("/court/demo", get(demo_court_page))
        .route("/courts", get(courts_list))
        .route("/felder", get(lobby_page))
        .route("/anzeige", get(anzeige_page))
        .route("/court/{id}/display", get(monitor_page))
        .route("/court/{id}/state", get(monitor_state))
        .route("/court/{id}/tafel", get(tafel_page))
        .route("/stream", get(stream_page))
        .route("/stream/werbung", get(stream_werbung_page))
        .route("/monitor", get(monitor_device_page))
        .route("/monitor/state", get(monitor_device_state))
        .route("/qr/{id}", get(qr_svg))
        .route("/flags/{file}", get(flag_route))
        .route("/ads/{file}", get(ad_image))
        .route("/health", get(health))
        // Ablesestand der Perf-Zähler (Spec monitor-livestand-push, S0) —
        // nur hier, nicht am Relay (siehe `debug_perf`).
        .route("/debug/perf", get(debug_perf))
        .route("/info/overview", get(info_overview_page))
        .route("/info/preparation", get(info_preparation_page))
        .route("/info/preparation/state", get(info_preparation_state))
        .route("/info/winners", get(info_winners_page))
        .route("/info/winners/state", get(info_winners_state))
        .route("/info/club-logo", get(info_club_logo))
        .route("/info/logo", get(info_tournament_logo))
        .route("/info/announce/freetext", get(info_announce_freetext))
        .route("/info/announce/jobs", get(info_announce_jobs))
        // Ansage-Seite im Browser (Spec ansage-im-browser): bewusst nur
        // GET — die Seite liest fertige Ansagen und vertont nichts auf
        // Zuruf. Sonst spräche jeder im Hallennetz beliebigen Text auf
        // Azure-Kosten in die Halle.
        // Meetingpoint (Spec meetingpoint-spielbereit, ADR 0074): offen wie
        // die Anzeige-Seiten; jede Meldung prüft `meetingpoint::checkin`.
        .route("/meetingpoint", get(meetingpoint_page))
        .route("/meetingpoint/state", get(meetingpoint_state))
        .route("/meetingpoint/checkin", post(meetingpoint_checkin))
        .route("/ansage", get(ansage_page))
        .route("/ansage/feed", get(ansage_feed))
        .route("/ansage/audio/{id}", get(ansage_audio))
        .route("/info/ad", get(info_ad_page))
        .route("/info/ad/state", get(info_ad_state))
        .route("/info/begegnung", get(info_begegnung_page))
        .route("/info/begegnung/state", get(info_begegnung_state))
        .route("/info/begegnung/{nr}", get(info_begegnung_nr_page))
        .route("/info/begegnungen/{paar}", get(info_spieltag_paar_page))
        .route("/info/spieltag", get(info_spieltag_page))
        .route("/info/spieltag/state", get(info_spieltag_state))
        .route("/info/spielfolge", get(info_spielfolge_page))
        .route("/info/spielfolge/state", get(info_spielfolge_state))
        .route("/combo", get(combo_page))
        .route("/combo/state", get(combo_state))
        // Turnierleitungs-Oberfläche. Ohne freigeschaltetes Feature und
        // gültigen Zugang antworten beide Routen abweisend — die Prüfung
        // sitzt in `tl::authorize` und liest die Konfiguration frisch, damit
        // ein Widerruf ohne Neustart greift.
        // LAN-Ansage-Slave eines badhub-Turniers (Paket L3): Kern-Ereignisse
        // (nur Nummern, keine Namen) gegen die Turnier-UUID. Bei BTP 404.
        .route(
            crate::quelle::badhub::slave::PFAD,
            get(quelle_ereignisse_fuer_slave),
        )
        .route("/tl", get(tl_page))
        .route("/tl/api/state", get(tl_state))
        .route("/tl/api/command", post(tl_command))
        // Punktverlauf on-demand (AK-5): gleicher Pfad wie über den Relay,
        // damit tl.html in beiden Modi identisch abruft.
        .route("/tl/api/timeline/{match_id}", get(tl_timeline))
        // Schiedsrichterzettel (ADR 0039): gleicher Pfad wie über den
        // Relay, damit tl.html in beiden Modi identisch abruft. Mehrere
        // Kennungen mit Komma = Stapeldruck einer Runde.
        .route("/tl/api/scoresheet/{ids}", get(tl_scoresheet))
        .route("/tl/api/officials/{official_id}", get(tl_official_detail))
        // Spielersuche (Spec tl-spielersuche, ADR 0081): POST, damit der
        // Suchbegriff — ein Personenname — nie in einer URL und damit nie in
        // einem Access-Log steht. Kleiner Body-Deckel statt axums 2 MB.
        .route(
            "/tl/api/search",
            post(tl_search).layer(axum::extract::DefaultBodyLimit::max(TL_SEARCH_BODY_MAX)),
        )
        // TL-Push (Spec tl-web-push): Anstoß-Kanal `{"rev":n}` — nie Daten,
        // die holt die Seite über `/tl/api/state`. Auth im ersten Frame
        // (Browser-WebSockets können keine Header setzen, und der Zugang
        // gehört nie in eine URL). Siehe `tl_ws_upgrade`.
        .route("/tl-ws", get(tl_ws_upgrade))
        .route("/result", post(result))
        .route("/tablet-log", post(tablet_log))
        .route("/pi-log", post(pi_log))
        .route("/pi-tv", get(pi_tv))
        .route("/ws", get(ws_upgrade))
        // Court-Monitor-Nudge (A1, ADR 0016): niedrig-latente Anzeige. `court`
        // gesetzt → nur dieses Feld (Court-Monitor), fehlt es → alle Felder
        // (Feld-Übersicht). Siehe `monitor_ws_upgrade`.
        .route("/monitor-ws", get(monitor_ws_upgrade))
        .with_state(ctx)
}

/// Startet den Server auf `0.0.0.0:8088` und bedient ihn, bis der Task
/// abgebrochen wird.
pub async fn run(ctx: Arc<ServerCtx>) -> std::io::Result<()> {
    let ctx_fuer_takt = ctx.clone();
    let app = router(ctx);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", TABLET_PORT)).await?;
    tracing::info!("Tablet-Server lauscht auf http://{}", lan_host());
    // Signal „Port offen": löscht eine frühere Fehlermeldung und misst nach
    // einem Update die Lücke (Spec hotfix-ohne-neustart).
    ctx_fuer_takt.tablet.lan_gebunden(now_ms());
    // TL-Erkennungstakt (Spec tl-web-push): lebt und stirbt mit dem
    // LAN-Server — er versorgt dessen Antwort-Cache und `/tl-ws`-Nudges.
    // Im reinen Cloud-Modus läuft weder Server noch Takt; dort erkennt der
    // Relay-Client Änderungen selbst (TICK) und der Relay nudgt.
    //
    // Der Wächter ist Absicht: Das Stoppen der Übertragung bricht diese
    // Funktion mitten in `axum::serve` ab (`handle.abort()` in
    // `commands.rs`) — ein bloßes `takt.abort()` DANACH liefe nie, und ein
    // fallengelassenes `JoinHandle` beendet in Tokio gar nichts, es löst
    // die Aufgabe nur ab. Jedes Stoppen/Starten hinterließe damit einen
    // weiteren Takt, der bis zum Programmende sekündlich weiterrechnet
    // (Review-Fund 18.08.2026). `Drop` läuft auch beim Abbruch.
    let _takt = TaktWaechter(tokio::spawn(tl_push_takt(ctx_fuer_takt)));
    axum::serve(listener, app).await
}

/// Startet den **zusätzlichen** HTTPS-Server (ADR 0047) und bedient ihn, bis
/// der Task abgebrochen wird.
///
/// Bewusst getrennt von [`run`]:
/// * Der **TL-Erkennungstakt läuft hier nicht.** Er gehört genau einmal in den
///   Prozess (siehe [`run`]) — zwei Takte schrieben beide `notify_tl`.
/// * Der Klartext-Port bleibt unberührt. Scheitert dieser Server (Port belegt,
///   Zertifikat unlesbar), läuft der HTTP-Server weiter; der Aufrufer
///   protokolliert nur.
///
/// `cert_dir` ist das Verzeichnis, in dem Zertifikat und Schlüssel liegen bzw.
/// beim ersten Start erzeugt werden.
pub async fn run_tls(
    ctx: Arc<ServerCtx>,
    port: u16,
    cert_dir: std::path::PathBuf,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    let (cert, key) = super::tls::laden_oder_erzeugen(&cert_dir)?;
    let cfg = super::tls::server_config(cert, key)?;

    // Rückfall **nur** für den Standard-Port: Wer selbst einen Port
    // eingetragen hat, hat sich etwas dabei gedacht — der wird nicht
    // stillschweigend gegen einen anderen getauscht.
    let (listener, aktiv) = match super::tls::TlsListener::binden(port, cfg.clone()).await {
        Ok(l) => (l, port),
        Err(e) if port == crate::config::TLS_PORT_STANDARD => {
            let ersatz = crate::config::TLS_PORT_RUECKFALL;
            tracing::warn!(
                "HTTPS-Port {port} nicht verfügbar ({e}) – weiche auf {ersatz} aus. \
                 Unter Windows hält oft `http.sys` (IIS/WinRM) den Port 443."
            );
            let l = super::tls::TlsListener::binden(ersatz, cfg)
                .await
                .map_err(|e| format!("auch Ausweich-Port {ersatz} nicht verfügbar: {e}"))?;
            (l, ersatz)
        }
        Err(e) => {
            return Err(format!(
                "HTTPS-Port {port} belegt oder nicht verfügbar: {e}"
            ))
        }
    };

    // Den TATSÄCHLICH belegten Port melden, nicht den gewünschten. Die
    // Feld-Übersicht baut daraus ihre Adressen und QR-Codes — nach einem
    // Rückfall zeigten sie sonst auf einen Port, an dem niemand lauscht.
    TLS_PORT_AKTIV.store(aktiv, Ordering::Relaxed);

    tracing::info!(
        "Tablet-Server lauscht zusätzlich auf {}",
        https_basis(&lan_host_tls(aktiv))
    );
    let ergebnis = axum::serve(listener, router(ctx))
        .await
        .map_err(|e| format!("HTTPS-Server beendet: {e}"));
    // Beim Beenden nicht weiter behaupten, der Port sei bedient.
    TLS_PORT_AKTIV.store(0, Ordering::Relaxed);
    ergebnis
}

/// Tatsaechlich belegter HTTPS-Port; `0` = kein TLS aktiv.
///
/// Bewusst prozessweit: Es gibt genau EINEN TLS-Listener. Der gewuenschte
/// Port aus der Config taugt hier nicht — ist 443 belegt, lauscht der Server
/// auf 8443, und jede Adresse aus der Config zeigte auf einen toten Port.
static TLS_PORT_AKTIV: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);

/// Welcher HTTPS-Port wird gerade bedient? `0` = keiner.
pub fn tls_port_aktiv() -> u16 {
    TLS_PORT_AKTIV.load(std::sync::atomic::Ordering::Relaxed)
}

/// Setzt `https://` vor eine Adresse. Eigene Funktion, damit Log und
/// Oberfläche dieselbe Schreibweise verwenden.
fn https_basis(host: &str) -> String {
    format!("https://{host}")
}

/// Beendet den TL-Erkennungstakt, sobald der Server-Task endet — egal ob
/// regulär oder per Abbruch.
struct TaktWaechter(tokio::task::JoinHandle<()>);

impl Drop for TaktWaechter {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Zentraler TL-Erkennungstakt (Spec tl-web-push): baut den Zustand EINMAL
/// pro Sekunde, legt die fertige Antwort in den Cache und nudgt die
/// `/tl-ws`-Zuhörer bei jeder neuen Revision. Ersetzt die frühere
/// Je-Gerät-und-Anfrage-Rechnung (Snapshot-Clone + zwei Serialisierungen
/// pro Poll) durch genau eine pro Takt — und macht Änderungen in unter
/// einer Sekunde sichtbar statt erst beim nächsten 2-s-Poll.
async fn tl_push_takt(ctx: Arc<ServerCtx>) {
    let mut takt = tokio::time::interval(Duration::from_secs(1));
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut letzte_rev = 0u64;
    loop {
        takt.tick().await;
        let now = now_ms();
        // Nur arbeiten, wenn jemand zusieht: kein offener Push-Kanal und
        // seit einer Minute kein Abruf → gar nichts tun. Sonst läse ein
        // Turnier ohne ein einziges TL-Gerät sekündlich die Config von
        // Platte, klonte den BTP-Schnappschuss und serialisierte den
        // vollen Zustand (Review-Fund 18.08.2026). Diese Prüfung ist ein
        // Atomar-Lesen plus ein Blick in eine Liste.
        if !ctx.tablet.tl_interest(now) {
            continue;
        }
        // Config je Takt frisch (wie der Relay-TICK): Ein- und Ausschalten
        // von TL-Web greift ohne Neustart.
        let config = ctx.app_config();
        if !config.tl_web.enabled {
            continue;
        }
        let state = crate::tablet::tl::build_state_with_rev(&ctx.tablet, &config, now);
        let etag = format!("\"{}-{}\"", ctx.tablet.process_tag(), state.rev);
        let rev = state.rev;
        let json = serde_json::to_string(&state).unwrap_or_default();
        ctx.tablet.set_tl_state_cache(rev, etag, json, now);
        if rev != letzte_rev {
            letzte_rev = rev;
            ctx.tablet.notify_tl(rev);
        }
    }
}

/// LAN-Adresse `<ip>:<port>` für Tablet-URLs und QR-Codes.
pub fn lan_host() -> String {
    match local_ip_address::local_ip() {
        Ok(ip) => format!("{ip}:{TABLET_PORT}"),
        Err(_) => format!("localhost:{TABLET_PORT}"),
    }
}

/// Verschlüsselte LAN-Adresse `<ip>:<tls-port>` (ADR 0047).
///
/// Bewusst die **IP**, nicht der mDNS-Name: Chrome unter Android — die
/// Geräteklasse, für die der verschlüsselte Weg überhaupt gebaut wurde, weil
/// nur sie den Akkustand meldet — löst `.local`-Namen vielerorts **nicht**
/// auf. Ein QR-Code auf `bts-light.local` liefe dort ins Leere und das
/// Feature wäre unerreichbar (Review-Fund 25.08.2026).
///
/// Preis: Wechselt die DHCP-Adresse des Turnier-PCs, ist die einmal
/// bestätigte Zertifikatsausnahme erneut fällig. Das Zertifikat trägt den
/// mDNS-Namen weiterhin als SAN — wer eine dauerhafte Einrichtung will, darf
/// `https://bts-light.local:<port>` von Hand eintragen.
pub fn lan_host_tls(tls_port: u16) -> String {
    let host = match local_ip_address::local_ip() {
        Ok(ip) => ip.to_string(),
        Err(_) => "localhost".to_string(),
    };
    mit_port(&host, tls_port)
}

/// Hängt den Port an — **außer** es ist der Standard-Port für https.
///
/// `https://192.168.1.50` ist am Telefon diktierbar, `…:443` wäre nur
/// Ballast: Der Browser nimmt ohnehin 443 an. Genau dafür wurde der Port
/// überhaupt auf 443 gelegt.
fn mit_port(host: &str, port: u16) -> String {
    if port == crate::config::TLS_PORT_STANDARD {
        host.to_string()
    } else {
        format!("{host}:{port}")
    }
}

// ─────────────────────────────── HTTP-Routen ──────────────────────────────

/// TV-Launcher (`/` und `/tv`): Vollbild-Auswahlmenü, per Fernbedienung
/// bedienbar — so muss am Smart-TV nur einmal die kurze Adresse getippt werden
/// statt langer `?halle=`-URLs.
async fn tv_page(State(ctx): State<Arc<ServerCtx>>) -> impl IntoResponse {
    // Konfigurierten badhub-Liveticker einsetzen, damit der Launcher auch die
    // öffentlichen Online-Anzeigen je Halle anbieten kann. Defensiv: nur eine
    // saubere http(s)-URL ohne Zeichen, die das JS-String-Literal aufbrechen
    // könnten (Anführungszeichen/Backslash/Spitzklammern/Whitespace) – sonst
    // leer (keine Online-Kacheln).
    let live = ctx.app_config().badhub.live_url;
    let safe = (live.starts_with("https://") || live.starts_with("http://"))
        && !live
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '\'' | '"' | '\\' | '<' | '>' | '`'));
    let body = assets::aktiv()
        .seite(Seite::Tv)
        .replace("__LIVE_URL__", if safe { &live } else { "" });
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Kurz-Pfad `/h/{n}` → leitet auf die Court-Übersicht der n-ten Halle
/// (1-basiert, Hallen alphabetisch sortiert). Unbekannte Nummer → alle Hallen.
/// Spart das Tippen langer `?halle=`-URLs an der TV-Fernbedienung.
async fn hall_short(State(ctx): State<Arc<ServerCtx>>, Path(n): Path<usize>) -> Redirect {
    let mut halls: Vec<String> = ctx
        .tablet
        .overview()
        .into_iter()
        .map(|c| c.location)
        .filter(|l| !l.is_empty())
        .collect();
    halls.sort();
    halls.dedup();
    match n.checked_sub(1).and_then(|i| halls.get(i)) {
        Some(h) => Redirect::to(&format!("/info/overview?halle={}", path_encode(h))),
        None => Redirect::to("/info/overview"),
    }
}

/// Landing-Page (Debug, `/status`): zeigt die Tablet-Adressen je Court. Die URL
/// trägt die stabile CourtID, der angezeigte Text den Feldnamen.
async fn index(State(ctx): State<Arc<ServerCtx>>) -> Html<String> {
    let host = lan_host();
    let courts = ctx.tablet.courts();
    let mut rows = String::new();
    for c in &courts {
        // Anzeigename inkl. Halle bei Mehr-Hallen-Turnieren ("Halle 2 · 6").
        let label = ctx.tablet.court_display_label(c.id);
        rows.push_str(&format!(
            "<li><b>{}</b> &mdash; <a href=\"/court/{id}\">/court/{id}</a> \
             &middot; <a href=\"/qr/{id}\">QR</a></li>",
            html_escape(&label),
            id = c.id,
        ));
    }
    if courts.is_empty() {
        rows.push_str(
            "<li><i>Noch keine Courts geladen – bts-light muss zuerst mit BTP \
             verbunden sein.</i></li>",
        );
    }
    Html(format!(
        "<!doctype html><meta charset=\"utf-8\"><title>bts-light Tablet-Server</title>\
         <style>body{{font-family:system-ui;max-width:40rem;margin:2rem auto;padding:0 1rem}}\
         code{{background:#f1f5f9;padding:.1em .4em;border-radius:.25rem}}\
         li{{margin:.3rem 0}}</style>\
         <h1>&#127992; bts-light Tablet-Server</h1>\
         <p>LAN-Adresse <code>http://{host}</code></p>\
         <h2>Spielfelder</h2><ul>{rows}</ul>"
    ))
}

/// Bedien-PIN fürs Einstellungs-Menü von Tablet und Anzeige-Hülle: nur
/// ASCII-Ziffern, höchstens acht, leer → „0000". Ziffern sind in einem
/// JS-String-Literal unkritisch, daher kein Escape (html_escape wäre für den
/// JS-Kontext der falsche Escaper).
fn bedien_pin(raw: &str) -> String {
    let pin: String = raw.chars().filter(|c| c.is_ascii_digit()).take(8).collect();
    if pin.is_empty() {
        "0000".to_string()
    } else {
        pin
    }
}

/// Liefert die Tablet-UI für ein Feld (per CourtID; kein Caching – immer
/// frisch). Der Platzhalter `__COURT_ID__` trägt die Identität,
/// `__COURT_LABEL__` den Feldnamen für die Anzeige.
async fn court_page(
    State(ctx): State<Arc<ServerCtx>>,
    Path(court_id): Path<i64>,
) -> impl IntoResponse {
    let label = court_label_for(&ctx, court_id);
    // PIN fürs Einstellungs-Menü (Feldwechsel) – Live-Config.
    let pin = bedien_pin(&ctx.app_config().tablet_settings_pin);
    tracing::info!("Tablet-Seite ausgeliefert für Feld {court_id} ('{label}')");
    // Seite und Marke aus EINEM Schnappschuss (ADR 0099): Ein Tausch
    // mitten im Abruf darf nie eine neue Seite mit alter Marke liefern.
    let body = assets::aktiv().tablet_seite(court_id, &html_escape(&label), &pin);
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Demofeld (`/court/demo`, Spec `tablet-demofeld`): die Tablet-Seite im
/// abgekapselten Übungsmodus. Belegt kein Feld und berührt keinen Zustand
/// des Servers — die Seite öffnet nicht einmal einen WebSocket.
async fn demo_court_page() -> impl IntoResponse {
    // PIN leer wie Relay und Brücke: „Gerät" im Mehr-Menü öffnet im Demofeld
    // ohne PIN, und die echte Bedien-PIN gehört nicht in eine Übungsseite.
    tracing::info!("Demofeld ausgeliefert");
    let body = assets::aktiv().demo_seite();
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Feldliste (CourtID + Anzeige-Label) für den Feldwechsel im PIN-Menü des
/// Tablets – so kann das Tablet ohne QR-Scan auf ein anderes Feld umschalten,
/// und die Felder-Lobby (`/felder`) baut daraus ihre Kacheln.
/// Bewusst ohne Auth (wie die anderen Anzeige-Routen): Nutzung nur im Hallen-LAN.
/// Enthält die Spielernamen der laufenden Partie (`pairing`) – dieselbe Exposition
/// wie Zähltablett und Court-Monitor, die die Namen im LAN ohnehin anzeigen.
async fn courts_list(State(ctx): State<Arc<ServerCtx>>) -> impl IntoResponse {
    // Spielernamen eines Teams kompakt verbinden ("Müller / Schmidt").
    let names = |players: &[crate::btp::model::BtpPlayer]| {
        players
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let items: Vec<serde_json::Value> = ctx
        .tablet
        .courts()
        .into_iter()
        .map(|c| {
            // Belegt = ein Tablet zählt das Feld bereits (Doppelbelegung-Schutz).
            // Paarung/Untertitel für die Felder-Lobby, damit man sieht, was auf
            // dem Feld läuft, bevor man es antippt.
            let m = ctx.tablet.match_for_court(c.id);
            let (pairing, sub) = match &m {
                Some(m) => {
                    let a = names(&m.team1);
                    let b = names(&m.team2);
                    let pairing = if a.is_empty() && b.is_empty() {
                        String::new()
                    } else {
                        format!("{a} — {b}")
                    };
                    let sub = format!("{} {}", m.draw_name, m.round_name)
                        .trim()
                        .to_string();
                    (pairing, sub)
                }
                None => (String::new(), String::new()),
            };
            serde_json::json!({
                "id": c.id,
                "label": ctx.tablet.court_display_label(c.id),
                "occupied": ctx.tablet.court_occupied(c.id),
                "pairing": pairing,
                "sub": sub,
            })
        })
        .collect();
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::Value::Array(items)),
    )
}

/// Felder-Lobby (`/felder`): Start-Seite fürs Zähltablett. Listet alle Felder
/// (Live-Belegung via `/courts`-Poll), Tippen auf ein Feld führt auf
/// `/court/{id}` (zählen bzw. – bei Belegung – die bestehende Übernahme-Abfrage).
/// Rendert `lobby.html` mit der Bedien-PIN — sie schützt den Eintrag
/// „Meetingpoint" (Spec meetingpoint-am-kiosk-tablet; Bedienschutz, keine
/// Sicherheitsgrenze, wie am Zahnrad).
///
/// `checkin_url` ist die badhub-Hallenansicht des Check-Ins; leer, wenn der
/// Check-In nicht eingerichtet ist — dann bleibt die Kachel „Check-In" aus.
/// Eingesetzt als JSON-String (mit `<\/`), damit die Adresse den
/// Skriptblock nie verlassen kann.
fn render_lobby_html(pin: &str, checkin_url: Option<&str>) -> String {
    let url = serde_json::to_string(checkin_url.unwrap_or(""))
        .unwrap_or_else(|_| "\"\"".into())
        .replace("</", "<\\/");
    assets::aktiv()
        .seite(Seite::Lobby)
        .replace("__TABLET_PIN__", pin)
        .replace("\"__CHECKIN_URL__\"", &url)
}

async fn lobby_page(State(ctx): State<Arc<ServerCtx>>) -> impl IntoResponse {
    let cfg = ctx.app_config_arc();
    let pin = bedien_pin(&cfg.tablet_settings_pin);
    let checkin = crate::commands::checkin_hallen_url(&cfg);
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(render_lobby_html(&pin, checkin.as_deref())),
    )
}

/// Rendert `anzeige.html`. `base` endet mit `/` (LAN `/`).
pub(super) fn render_anzeige_html(base: &str, pin: &str) -> String {
    assets::aktiv()
        .seite(Seite::Anzeige)
        .replace("__BASE__", base)
        .replace("__TABLET_PIN__", pin)
}

/// Anzeige-Hülle fürs Tablet (`/anzeige`). Ziel und Feld stehen in der
/// Query und werden ausschließlich clientseitig über die Allowlist gelesen —
/// der Server templatet nur Basis-Pfad und Bedien-PIN.
async fn anzeige_page(State(ctx): State<Arc<ServerCtx>>) -> impl IntoResponse {
    let pin = bedien_pin(&ctx.app_config().tablet_settings_pin);
    let body = render_anzeige_html("/", &pin);
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Fester (verbandsweiter) Token zum Weiterleiten der Tablet-Logs an badhub –
/// derselbe wie Diagnose-/Pi-Log. Nicht geheim (Bedien-Token, nicht-PII-Daten).
const TABLET_LOG_TOKEN: &str = "d896d5c45f1dfe72d324be2da0dcc8031e447809f9a3c1ce";

#[derive(serde::Deserialize)]
struct TabletLogQuery {
    #[serde(default)]
    court: i64,
}

/// Nimmt das Diagnoselog eines Zähltablets entgegen (LAN, ohne Auth wie die
/// anderen Hallen-Routen): legt es lokal unter `<log_dir>/tablet-logs/court-<id>.log`
/// ab (über „Logs öffnen" greifbar) UND leitet es – sofern Internet da ist – an
/// die badhub-Cloud weiter (fire-and-forget, scheitert still ohne Uplink).
async fn tablet_log(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<TabletLogQuery>,
    body: String,
) -> impl IntoResponse {
    if body.len() > 2 * 1024 * 1024 {
        return StatusCode::PAYLOAD_TOO_LARGE;
    }
    let court_id = q.court;
    // 1) Lokal beim Turnier-PC ablegen (auch offline verfügbar).
    let dir = ctx.log_dir.join("tablet-logs");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("court-{court_id}.log")), &body);
    // 2) An die Cloud weiterleiten – Geräte-ID inkl. install_id, damit sich
    //    verschiedene PCs/Turniere nicht gegenseitig überschreiben.
    let install = ctx.app_config().install_id;
    let device_id = if install.is_empty() {
        format!("court-{court_id}")
    } else {
        format!("{install}-court-{court_id}")
    };
    let http = ctx.http.clone();
    tokio::spawn(async move {
        let _ = http
            .post(crate::badhub_host::api_url("tablet_log.php"))
            .bearer_auth(TABLET_LOG_TOKEN)
            .header("X-Device-Id", device_id)
            .header(header::CONTENT_TYPE, "text/plain")
            .timeout(std::time::Duration::from_secs(8))
            .body(body)
            .send()
            .await;
    });
    StatusCode::OK
}

#[derive(serde::Deserialize)]
struct PiLogQuery {
    /// Geräte-ID des Pi-Monitors (= `pi-<CPU-Serial>`), vom Pi-Startskript
    /// mitgeschickt. Bestimmt den Dateinamen + die Cloud-Geräte-ID.
    #[serde(default)]
    device: String,
}

/// Nimmt das Verbindungslog eines Pi-Court-Monitors entgegen (LAN, ohne Auth
/// wie die anderen Hallen-Routen). Einheitlich mit den Tablets: der Pi postet
/// im LAN an den PC (plain HTTP – kein TLS/keine Pi-Uhr nötig), der PC legt es
/// lokal unter `<log_dir>/pi-logs/<device>.log` ab UND leitet es – sofern
/// Internet da ist – an die badhub-Cloud weiter (fire-and-forget).
async fn pi_log(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<PiLogQuery>,
    body: String,
) -> impl IntoResponse {
    if body.len() > 2 * 1024 * 1024 {
        return StatusCode::PAYLOAD_TOO_LARGE;
    }
    // Geräte-ID auf dateinamen-/header-sichere Zeichen reduzieren.
    let id: String = q
        .device
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let id = if id.is_empty() {
        "pi-unbekannt".to_string()
    } else {
        id
    };
    // 1) Lokal beim Turnier-PC ablegen (auch offline verfügbar, „Logs öffnen").
    let dir = ctx.log_dir.join("pi-logs");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("{id}.log")), &body);
    // 2) An die Cloud weiterleiten (gleicher Token + Endpoint wie der frühere
    //    Direkt-Upload der Pis). Bewusst OHNE install_id-Präfix (anders als bei
    //    Tablets): die Pi-Serial ist global eindeutig → ein Cloud-Log je
    //    physischem Pi über alle Turniere (gut für Ferndiagnose desselben Geräts).
    let http = ctx.http.clone();
    tokio::spawn(async move {
        let _ = http
            .post(crate::badhub_host::api_url("pi_log.php"))
            .bearer_auth(TABLET_LOG_TOKEN)
            .header("X-Device-Id", id)
            .header(header::CONTENT_TYPE, "text/plain")
            .timeout(std::time::Duration::from_secs(8))
            .body(body)
            .send()
            .await;
    });
    StatusCode::OK
}

#[derive(serde::Deserialize)]
struct PiTvQuery {
    /// Geräte-ID des Pi-Monitors (= `pi-<CPU-Serial>`), dieselbe wie in der
    /// Monitor-Adresse — so findet die Verwaltungsseite den Fernseher zum Gerät.
    #[serde(default)]
    device: String,
    /// Zustand des Fernsehers, wie `cec-ctl` ihn nennt (`on`, `standby`, …).
    #[serde(default)]
    tv: String,
    /// `1` bei der ersten Abfrage nach dem Hochfahren des Pi.
    #[serde(default)]
    start: String,
}

/// Abfrage des CEC-Dienstes auf dem Pi (alle paar Sekunden, nur LAN, ohne
/// Auth wie die anderen Hallen-Routen): meldet den Zustand des Fernsehers
/// und bekommt den offenen Schaltbefehl als eine Textzeile zurück. Rein aus
/// dem Arbeitsspeicher beantwortet. Siehe `tablet/tv.rs`.
async fn pi_tv(State(ctx): State<Arc<ServerCtx>>, Query(q): Query<PiTvQuery>) -> impl IntoResponse {
    use crate::tablet::tv;
    let id = tv::geraet_bereinigt(&q.device);
    if id.is_empty() {
        return (StatusCode::BAD_REQUEST, String::new());
    }
    let soll = ctx.tablet.tv().melden(
        &id,
        tv::TvZustand::aus_meldung(&q.tv),
        q.start == "1",
        now_ms(),
    );
    (StatusCode::OK, tv::antwort_zeile(soll))
}

/// Löst die CourtID auf ihre Anzeige-Bezeichnung auf. Bei Mehr-Hallen-
/// Turnieren `"{Halle} · {Feld}"` (z. B. „Halle 2 · 6"), sonst nur der
/// Feldname. Leer, wenn die ID kein bekanntes Feld ist (z. B. nach einem
/// Turnierwechsel).
fn court_label_for(ctx: &ServerCtx, court_id: i64) -> String {
    ctx.tablet.court_display_label(court_id)
}

/// QR-Code (SVG), der auf die Tablet-URL des Felds (per CourtID) zeigt.
/// Abfrage der QR-Route: `?tls=1` liefert den Code für den verschlüsselten
/// Weg (ADR 0047) statt für den Klartext-Weg.
#[derive(serde::Deserialize, Default)]
struct QrQuery {
    #[serde(default)]
    tls: Option<String>,
}

async fn qr_svg(Path(court_id): Path<i64>, Query(q): Query<QrQuery>) -> impl IntoResponse {
    let url = if q.tls.as_deref() == Some("1") {
        format!(
            "https://{}/court/{}",
            lan_host_tls(tls_port_aktiv()),
            court_id
        )
    } else {
        format!("http://{}/court/{}", lan_host(), court_id)
    };
    match qrcode::QrCode::new(url.as_bytes()) {
        Ok(code) => {
            let svg = code
                .render::<qrcode::render::svg::Color>()
                .min_dimensions(220, 220)
                .build();
            (
                [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
                svg,
            )
                .into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "QR-Erzeugung fehlgeschlagen",
        )
            .into_response(),
    }
}

/// Optionaler `device`-Query-Param. Wird von den Info-Pages
/// (`overview.html`, `preparation.html`, `ad.html`) mitgegeben, damit
/// der State-Poll als „Lebenszeichen" gezaehlt wird – sonst gilt der
/// Pi auf einer Info-Page als offline, weil `record_monitor_poll`
/// nur in `/monitor/state` aufgerufen wird (Code-Review v0.9.22).
#[derive(serde::Deserialize, Default)]
struct DeviceHeartbeat {
    #[serde(default)]
    device: Option<String>,
    /// `stream` → Stream-Filter für Nation/Verein (feste Feld-Route) bzw.
    /// 503 statt „leer" bei einem Lesefehler (`/info/ad/state`, Spec
    /// `stream-werbung`).
    #[serde(default)]
    zweck: Option<String>,
    /// Was den Abruf ausgelöst hat: `push` (ein Nudge kam) oder `poll`
    /// (Fallback-Takt). **Additiv** angehängt (Spec monitor-livestand-push,
    /// S0) — eine Seite aus einem älteren Stand sendet ihn nicht, und ihr
    /// Abruf zählt dann als `poll`, was er auch ist.
    #[serde(default)]
    src: Option<String>,
    /// Nur dieses eine Feld liefern (Spec monitor-livestand-push, S7).
    ///
    /// **Bewusst `String`, nicht `i64`.** Als Zahl deklariert, beantwortete
    /// axum ein `?court=abc` mit einem 400er — eine andere Antwort als für
    /// ein unbekanntes Feld, und damit ein Fingerzeig darauf, was gültig
    /// ist. So liefert alles Unbrauchbare dieselbe leere Liste.
    #[serde(default)]
    court: Option<String>,
}

/// Markiert das Geraet als „gesehen", falls eine Device-ID im Query
/// kam. Geteilte Hilfsfunktion fuer alle Info-State-Endpoints und
/// `/health`.
fn note_heartbeat(ctx: &ServerCtx, q: &DeviceHeartbeat) {
    if let Some(d) = q.device.as_deref() {
        if !d.is_empty() && d.len() <= 64 {
            // Rueckgabewert (Fernbefehl) ignorieren — Info-Pages
            // verarbeiten Commands ueber den separaten /monitor/state-Poll.
            let _ = ctx.tablet.record_monitor_poll(d);
        }
    }
}

/// Höchstalter des `/health`-Antwortcaches (Spec monitor-livestand-push,
/// S1). Kurz genug, dass eine übersehene Änderungsquelle nur eine
/// Viertelsekunde durchschlägt — und lang genug, dass bei zwanzig Anzeigen
/// im 250-ms-Takt aus rund siebzig Bauten je Sekunde vier werden.
const OVERVIEW_CACHE_TTL_MS: u64 = 250;

/// Status-Schnappschuss für die bts-light-Oberfläche. Optional
/// `?device=<id>` als Lebenszeichen-Markierung von der Info-Page.
async fn health(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceHeartbeat>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    note_heartbeat(&ctx, &q);
    // Ohne Kopie: Diese Route ist der Zustands-Abruf der Feld-Übersicht
    // und der Kombi-Anzeigen — sie kommt im 250-ms-Takt je Gerät und war
    // damit die heißeste verbliebene Stelle, an der die ganze
    // Konfiguration samt Turnierlogo kopiert wurde (Review-Fund
    // 18.08.2026).
    // **Revision zuerst.** Ein Config-Schreibvorgang setzt sie hoch, nachdem
    // er den Config-Zwischenstand verworfen hat. Läse der Handler die
    // Konfiguration vorher und die Revision danach, könnte er den alten
    // Stand unter der neuen Revision ablegen — bis zur Hart-TTL bekämen alle
    // Anzeigen die alten Hallen-Farben, ETag-Halter sogar „nichts Neues".
    // In dieser Reihenfolge kann nur der harmlose Fall auftreten: alte
    // Revision, neue Eingaben — der nächste Abruf baut ohnehin neu
    // (Review-Fund 19.08.2026).
    let rev = ctx.tablet.overview_rev();
    let cfg = ctx.app_config_arc();
    let ct = &cfg.call_timer;
    let jetzt = monitor::now_ms();
    // Über `serde_json` statt von Hand: Die Minuten sind `f64`, und
    // `format!("{}", f64::INFINITY)` schriebe `inf` — kein gültiges JSON,
    // womit die ganze Antwort unlesbar wäre. `serde_json` macht daraus
    // `null`, wie schon vor dem Umbau auf den handgebauten Umschlag
    // (Review-Fund 19.08.2026).
    let call_timer_json = serde_json::json!({
        "enabled": ct.enabled,
        "secondCallMinutes": ct.second_call_minutes,
        "thirdCallMinutes": ct.third_call_minutes,
        // Darf die Anzeige ihren Sicherheits-Poll verlangsamen (Spec
        // monitor-livestand-push, S6)? Reist im selben Umschlag mit und geht
        // deshalb mit in die Marke — sonst bekäme eine Seite nach dem
        // Umlegen des Schalters so lange „nichts Neues", bis sich zufällig
        // ein Feld ändert, und pollte weiter im alten Takt.
        "pushFallbackSlow": cfg.court_monitor.push_fallback_slow,
    })
    .to_string();
    let (mut courts_json, mut etag, mut seqs_json) =
        uebersicht_json(&ctx, &cfg, jetzt, &call_timer_json, rev);

    // Schmaler Abruf je Feld (Spec monitor-livestand-push, S7): Ein fester
    // Court-Monitor zeichnet eine einzige Kachel und holt dafür bisher die
    // ganze Halle. Geschnitten wird aus **demselben** Bau, den der
    // Antwortcache ohnehin hält — sonst nähme S7 zurück, was S1 gebracht hat.
    //
    // Und geschnitten wird **einmal je Cache-Generation**, nicht je Abruf:
    // Der Schnitt ersetzt keinen Neubau, er kommt obendrauf, und er liegt vor
    // der Marken-Prüfung — sonst zahlte selbst die sonst fast kostenlose
    // Bestätigung „nichts Neues" den vollen Parse (Review-Funde 19.08.2026).
    if let Some(wunsch) = q.court.as_deref() {
        // Über die **geparste** Zahl, nicht den Rohtext: `?court=0101` meint
        // dasselbe Feld wie `?court=101`, und über den Rohtext ließen sich
        // beliebig viele Cache-Schlüssel erzeugen.
        let id = wunsch.parse::<i64>().ok();
        let prozess = ctx.tablet.process_tag();
        // Schlüssel ist die **Marke** der vollen Antwort, nicht die Revision:
        // Sie ist ein Inhalts-Hash und deckt damit auch die Hart-TTL des
        // Übersichts-Caches ab. An der Revision allein hinge der Ausschnitt
        // fest, sobald sich die Anzeige ohne Revisions-Erhöhung ändert —
        // `attach_tablet`, `detach_tablet` und `record_battery` tun genau das
        // (Review-Fund 19.08.2026).
        let (feld, zahl, marke) = ctx.tablet.feld_ausschnitt(&etag, id, || {
            alle_feld_ausschnitte(&courts_json, &seqs_json, prozess, &call_timer_json)
        });
        // Eigene Marke: Sie hängt am Inhalt, und der ist hier ein anderer.
        // Mit der Marke der ganzen Liste bekäme ein schmaler Abrufer sonst
        // „nichts Neues" auf einen Stand, den er nie gesehen hat.
        courts_json = feld;
        seqs_json = zahl;
        etag = marke;
    }

    // Timer des Turniers (nur badhub): reist im Umschlag mit, nicht im
    // Cache — er ändert sich ohne neuen Bau. Mit Timer hängt die Marke auch
    // an ihm; ohne bleibt Antwort und Marke byte-gleich wie bisher.
    let timer_umschlag = turnier_timer_umschlag(crate::quelle::turnier_timer(&cfg).as_ref());
    if !timer_umschlag.is_empty() {
        etag = inhalts_marke(
            ctx.tablet.process_tag(),
            &courts_json,
            &format!("{call_timer_json}{timer_umschlag}"),
        );
    }

    // Unveränderter Stand → Bestätigung statt Inhalt. Spart dem
    // Fallback-Poll die ganzen Nutzdaten (Spec monitor-livestand-push, S1);
    // die Anzeige zeigt einfach weiter, was sie hat.
    if marke_bekannt(&headers, &etag) {
        ctx.tablet
            .perf()
            .note_health(perf::Quelle::aus_query(q.src.as_deref()), 0);
        return (
            StatusCode::NOT_MODIFIED,
            [(header::ETAG, etag.as_str())],
            String::new(),
        )
            .into_response();
    }

    // Umschlag je Abruf: `serverNowMs` ist bei jedem Abruf ein anderer und
    // gehört deshalb nicht in den Cache. Von Hand zusammengesetzt statt über
    // `serde_json::json!`, damit die zwischengespeicherte Feld-Liste nicht
    // erst wieder geparst und neu serialisiert werden muss.
    let json = format!(
        // Server-Zeit für den Uhr-Offset des Tablets (Pausen-`endsAt` in
        // Server-Zeit, sonst Drift durch abweichende Geräteuhren, v0.9.32);
        // `callTimer` (camelCase wie im MonitorState), damit die
        // Multifeld-Übersicht „Zeit seit Aufruf" gleich gaten kann (Plan 4).
        // `seqs` (Spec monitor-livestand-push, S4): Ordnungszahl je Feld,
        // CourtID → Zahl. Neben der Feld-Liste statt darin, damit die Marke
        // der Antwort stabil bleibt, solange sich die Anzeige nicht ändert.
        "{{\"ok\":true,\"courts\":{courts_json},\"seqs\":{seqs_json},\
         \"serverNowMs\":{jetzt},\"callTimer\":{call_timer_json}{timer_umschlag}}}"
    );
    ctx.tablet
        .perf()
        .note_health(perf::Quelle::aus_query(q.src.as_deref()), json.len() as u64);
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::ETAG, etag.as_str()),
        ],
        json,
    )
        .into_response()
}

/// Der Timer des Turniers als Zusatz zum Übersichts-Umschlag
/// (`,"turnierTimer":{…}`), leer ohne Timer — gleiche Form wie am Relay.
pub(crate) fn turnier_timer_umschlag(t: Option<&relay_proto::TurnierTimerView>) -> String {
    t.and_then(|t| serde_json::to_string(t).ok())
        .map(|j| format!(",\"turnierTimer\":{j}"))
        .unwrap_or_default()
}

/// Die Feld-Liste als fertiges JSON samt ihrer Marke — aus dem Antwortcache,
/// wenn er zur aktuellen Revision passt und jung genug ist, sonst frisch
/// gebaut (Spec monitor-livestand-push, S1).
///
/// Der Cache ist **Beschleuniger, nicht Wahrheit**: Jeder Zweifel führt zum
/// Direktbau. Zwei Bedingungen müssen stimmen — die Revision (steigt bei
/// Nudge, neuem BTP-Stand und Config-Schreibvorgang) **und** die Hart-TTL.
/// Die TTL ist das Sicherheitsnetz gegen eine Quelle, an die niemand
/// gedacht hat: Schlimmstenfalls ist die Anzeige eine Viertelsekunde alt,
/// statt bis zum nächsten Ereignis falsch zu bleiben.
fn uebersicht_json(
    ctx: &ServerCtx,
    cfg: &AppConfig,
    jetzt: u64,
    call_timer_json: &str,
    rev: u64,
) -> (String, String, String) {
    if let Some(c) = ctx.tablet.overview_cache() {
        if c.rev == rev && jetzt.saturating_sub(c.gebaut_ms) < OVERVIEW_CACHE_TTL_MS {
            return (c.courts_json, c.etag, c.seqs_json);
        }
    }
    // Ordnungszahlen **vor** dem Inhalt lesen (Spec monitor-livestand-push,
    // S4): So ist eine Zahl höchstens älter als der Stand, zu dem sie
    // ausgeliefert wird — und das ist die harmlose Richtung. Umgekehrt
    // merkte sich die Anzeige eine Zahl für einen Stand, den sie nie
    // gesehen hat, und verwürfe den zugehörigen Nudge als „schon bekannt".
    //
    // Sie wandern **neben** die Feld-Liste, nicht hinein: Die Marke ist ein
    // Streuwert über die Liste, und die Zahlen steigen bei jedem Anstoß —
    // auch bei einem ohne sichtbare Folge. Steckten sie darin, wechselte die
    // Marke jedes Mal und die Bestätigung ohne Nutzdaten aus S1 wäre
    // wirkungslos (Review-Fund 19.08.2026).
    let seqs_json =
        serde_json::to_string(&ctx.tablet.monitor_seqs()).unwrap_or_else(|_| "{}".to_string());
    // Hallen-Farben (Spec hallen-farben) für die Multifeld-Übersicht —
    // gleiche kanonische Hallenliste wie Desktop und TL-Web.
    let mut courts = ctx.tablet.overview();
    crate::hall_colors::paint(&mut courts, cfg, &ctx.tablet.hall_names());
    // Nation/Verein nur laut Schalter (ADR 0070). Ein Schalterwechsel ist ein
    // Config-Schreibvorgang und hebt die Revision → kein alter Cache-Stand.
    monitor::anzeige_filtern(&mut courts, &cfg.court_monitor);
    let courts_json = serde_json::to_string(&courts).unwrap_or_else(|_| "[]".to_string());
    // **Die Marke hängt am Inhalt, nicht an der Revision.** Sonst hinge der
    // 304-Pfad an derselben Annahme wie der Cache — nur ohne dessen
    // Sicherheitsnetz: Die Hart-TTL erzwingt zwar einen Neubau, aber bei
    // unveränderter Revision bliebe die Marke gleich, und ein Abrufer mit
    // gemerkter Marke bekäme auf einen geänderten Stand dauerhaft „nichts
    // Neues". Dieselbe Falle wie beim Bild-Caching (Review 18.08.2026).
    //
    // Angenehme Nebenwirkung: Ein Ereignis, das die Anzeige gar nicht
    // verändert (Nudge ohne sichtbare Folge), lässt die Marke stehen — die
    // Anzeige spart sich dann sogar die Nutzdaten.
    //
    // Der Hash läuft nur beim **Neubau**, nicht bei jedem Abruf; gegen die
    // Rechnung, die ihn erzeugt hat, fällt er nicht ins Gewicht.
    // Der Aufruf-Timer gehört in die Marke, obwohl er nicht im Cache steckt:
    // Er reist im Umschlag mit, und die Anzeige übernimmt ihn NUR aus einer
    // vollen Antwort. Ohne ihn bekäme eine Seite nach einer geänderten
    // Schwelle so lange „nichts Neues", bis sich zufällig ein Feld ändert —
    // und rechnete bis dahin mit den alten Minuten (Review-Fund 19.08.2026).
    let etag = inhalts_marke(ctx.tablet.process_tag(), &courts_json, call_timer_json);
    ctx.tablet.set_overview_cache(
        rev,
        etag.clone(),
        courts_json.clone(),
        seqs_json.clone(),
        jetzt,
    );
    (courts_json, etag, seqs_json)
}

/// Schneidet **alle** Ein-Feld-Ausschnitte aus der fertigen Übersicht (Spec
/// monitor-livestand-push, S7): je CourtID die Feld-Liste mit einem Eintrag,
/// die eigene Ordnungszahl und die eigene Marke — alles in derselben Form
/// wie die volle Antwort.
///
/// **Jede unbrauchbare Feldnummer bekommt denselben leeren Ausschnitt:**
/// unbekannte, negative, nicht-numerische, leere. Ein 404 oder 400 für die
/// eine und eine leere Liste für die andere wäre ein Fingerzeig darauf,
/// welche Felder es gibt — am Relay, der im Internet steht, wäre das eine
/// Auskunft über ein fremdes Turnier.
///
/// Die Zusage gilt dem **Wert**, nicht einer kaputten Query: Ein doppeltes
/// `?court=1&court=2` weist schon der Extractor mit 400 ab, bevor irgendein
/// Feld angesehen wird. Das ist kein Leck (die Antwort hängt nur an der Form
/// der Anfrage, nie am Serverzustand) und gilt für `?device=` seit jeher
/// genauso (Sicherheits-Review 19.08.2026).
///
/// Geschnitten wird auf der JSON-Ebene, weil der Antwortcache aus S1 die
/// Liste als fertigen String hält. **Der Schnitt ersetzt keinen Neubau, er
/// kommt obendrauf** — deshalb läuft er nur einmal je Cache-Generation
/// (`TabletState::feld_ausschnitt`) und nicht bei jedem Abruf: Sonst zahlte
/// selbst die sonst fast kostenlose Bestätigung „nichts Neues" den vollen
/// Parse, und ein Gerät im Turnier-WLAN hätte mit wenigen Byte je Anfrage
/// einen billigen Hebel auf die Rechenzeit des Turnier-PCs.
fn alle_feld_ausschnitte(
    courts_json: &str,
    seqs_json: &str,
    prozess: u64,
    call_timer_json: &str,
) -> crate::tablet::state::FeldCache {
    let leer_liste = "[]".to_string();
    let leer = (
        leer_liste.clone(),
        "{}".to_string(),
        inhalts_marke(prozess, &leer_liste, call_timer_json),
    );
    let mut cache = crate::tablet::state::FeldCache {
        leer,
        ..Default::default()
    };
    let Ok(felder) = serde_json::from_str::<Vec<serde_json::Value>>(courts_json) else {
        return cache;
    };
    let zahlen = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(seqs_json)
        .unwrap_or_default();
    for feld in felder {
        let Some(id) = feld.get("court_id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let Ok(liste) = serde_json::to_string(&[feld]) else {
            continue;
        };
        // Nur die eigene Ordnungszahl: Die fremden sagen dem Feld-Monitor
        // nichts und wären am Relay eine Auskunft über die Nachbarhalle.
        let zahl = zahlen
            .get(&id.to_string())
            .map(|v| serde_json::json!({ id.to_string(): v }).to_string())
            .unwrap_or_else(|| "{}".to_string());
        let marke = inhalts_marke(prozess, &liste, call_timer_json);
        cache.felder.insert(id, (liste, zahl, marke));
    }
    cache
}

/// `GET /debug/perf` — der Ablesestand der Perf-Zähler (Spec
/// monitor-livestand-push, S0).
///
/// **Bewusst nur am LAN-Server.** Der Relay steht im Internet; dort hätte
/// eine parameterlose, unauthentifizierte Route, die Lastdaten aller
/// Namespaces zusammenfasst, nichts zu suchen. Im LAN ist sie das
/// Ablesegerät für den Messlauf — und trägt ausschließlich Zahlen
/// (Wächter-Test `debug_perf_enthaelt_keine_personendaten` in `perf.rs`).
async fn debug_perf(State(ctx): State<Arc<ServerCtx>>) -> impl IntoResponse {
    let s = ctx.tablet.perf().snapshot();
    let mut v = serde_json::to_value(s).unwrap_or_else(|_| serde_json::json!({}));
    if let Some(obj) = v.as_object_mut() {
        // Ohne Uhrzeit ist aus zwei Abrufen keine Rate zu bilden.
        obj.insert("serverNowMs".into(), monitor::now_ms().into());
    }
    ([(header::CACHE_CONTROL, "no-store")], Json(v))
}

// ─────────────────────────────── Court-Monitor ────────────────────────────

/// Rendert `monitor.html` mit den Platzhaltern. `base` ist der URL-Präfix
/// für Unter-Ressourcen (`/` im LAN), `mode` ist `fixed` oder `device`.
fn render_monitor_html(mode: &str, base: &str, court_label: &str) -> String {
    assets::aktiv()
        .seite(Seite::Monitor)
        .replace("__MODE__", mode)
        .replace("__BASE__", base)
        .replace("__COURT_LABEL__", &html_escape(court_label))
}

/// Liefert die Court-Monitor-Anzeige fest für ein Feld
/// (`/court/{id}/display`, per CourtID).
async fn monitor_page(
    State(ctx): State<Arc<ServerCtx>>,
    Path(court_id): Path<i64>,
) -> impl IntoResponse {
    let label = court_label_for(&ctx, court_id);
    tracing::info!("Court-Monitor-Seite (fest) ausgeliefert für Feld {court_id} ('{label}')");
    let body = render_monitor_html("fixed", "/", &label);
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Liefert die Court-Monitor-Anzeige im Geräte-Modus (`/monitor`) – das
/// Gerät bekommt sein Feld erst über die Zuweisung im Tool.
async fn monitor_device_page() -> impl IntoResponse {
    let body = render_monitor_html("device", "/", "");
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Rendert `tafel.html` mit den Platzhaltern (wie [`render_monitor_html`]).
pub(super) fn render_tafel_html(mode: &str, base: &str, court_label: &str) -> String {
    assets::aktiv()
        .seite(Seite::Tafel)
        .replace("__MODE__", mode)
        .replace("__BASE__", base)
        .replace("__COURT_LABEL__", &html_escape(court_label))
}

/// Liefert die Zähltafel für ein Feld (`/court/{id}/tafel`, per CourtID).
/// Fester Modus; mit `?device=` läuft dieselbe Seite als zugewiesenes
/// Gerät (die Seite selbst erkennt das nicht am Modus, sondern der
/// Geräte-State leitet sie hierher — siehe `monitor_device_state`).
async fn tafel_page(
    State(ctx): State<Arc<ServerCtx>>,
    Path(court_id): Path<i64>,
    Query(q): Query<TafelQuery>,
) -> impl IntoResponse {
    let label = court_label_for(&ctx, court_id);
    let mode = if q.device.as_deref().is_some_and(|d| !d.is_empty()) {
        "device"
    } else {
        "fixed"
    };
    tracing::info!("Zähltafel ausgeliefert für Feld {court_id} ('{label}', {mode})");
    let body = render_tafel_html(mode, "/", &label);
    ([(header::CACHE_CONTROL, "no-store")], Html(body))
}

/// Rendert `stream.html` (ADR 0069). Nur `__BASE__`; Felder und Optionen
/// liest die Seite selbst aus der Adresse und prüft sie dort.
fn render_stream_html(base: &str) -> String {
    assets::aktiv()
        .seite(Seite::Stream)
        .replace("__BASE__", base)
}

/// Stream-Einblendung für OBS (`/stream?courts=1,2,3`). Kein Gerät, keine
/// Zuweisung — die Seite holt den Feld-Zustand je Feld wie ein fester
/// Monitor.
async fn stream_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(render_stream_html("/")),
    )
}

/// Stream-Werbung für OBS (`/stream/werbung`, ADR 0092). Kein Gerät; die
/// Seite holt `/info/ad/state?zweck=stream` und zeigt die angehakten Bilder.
async fn stream_werbung_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(
            assets::aktiv()
                .seite(Seite::StreamWerbung)
                .replace("__BASE__", "/"),
        ),
    )
}

/// Query der Tafel-Seite: `device` schaltet in den Gerätemodus.
#[derive(serde::Deserialize, Default)]
struct TafelQuery {
    #[serde(default)]
    device: Option<String>,
}

/// Anzeige-Zustand eines fest verdrahteten Feldes (per CourtID), im
/// Sekundentakt gepollt.
async fn monitor_state(
    State(ctx): State<Arc<ServerCtx>>,
    Path(court_id): Path<i64>,
    Query(q): Query<DeviceHeartbeat>,
    headers: axum::http::HeaderMap,
) -> Response {
    let label = court_label_for(&ctx, court_id);
    let court = ctx.tablet.monitor_court(court_id);
    // EIN Config-Zugriff für alles (vorher zwei, jeder mit voller Kopie
    // inklusive Turnierlogo) und die Werbebild-Liste aus dem
    // Zwischenstand statt per Verzeichnis-Lesen (Analyse 18.08.2026).
    let cfg = ctx.app_config_arc();
    // Die Stream-Einblendung fragt mit `?zweck=stream` und bekommt Nation
    // und Verein nach ihren eigenen Schaltern (ADR 0069/0070).
    let stream_cfg;
    let anzeige_cfg = if q.zweck.as_deref() == Some("stream") {
        stream_cfg = cfg.court_monitor.fuer_stream();
        &stream_cfg
    } else {
        &cfg.court_monitor
    };
    let state = monitor::build_monitor_state(
        court_id,
        label,
        hall_color_for(&ctx, &cfg, court_id),
        court,
        anzeige_cfg,
        &cfg.call_timer,
        {
            // EINE Momentaufnahme der Bildliste für beide Hälften: Wird
            // zwischen zwei Abrufen ein Bild hinzugefügt oder gelöscht,
            // hätten `ids` und `stile` verschiedene Längen — und genau die
            // Index-Parallelität ist das Fundament des Stils (ADR 0041).
            let ids = ctx.ads();
            monitor::AdAnzeige {
                stile: monitor::ad_styles_fuer(&ids, &ctx.ad_style()),
                ids,
            }
        },
    );
    let mut state = state;
    state.turnier_timer = crate::quelle::turnier_timer(&cfg);
    // Wie bei `/health` selbst serialisiert, um die Antwortgröße zu kennen
    // (Spec monitor-livestand-push, S0). Derselbe Body geht in die Antwort;
    // die Marke (ohne server_now_ms/seq) entscheidet zwischen 200 und 304.
    let etag = monitor_state_marke(&state);
    let json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    monitor_etag_response(
        &ctx,
        &headers,
        &etag,
        perf::Quelle::aus_query(q.src.as_deref()),
        json,
    )
}

/// Effektive Hallen-Farbe des Felds (Spec hallen-farben) — über die
/// kanonische Turnier-Hallenliste aufgelöst; `None` bei Ein-Hallen-
/// Turnieren oder Feldern ohne Halle.
fn hall_color_for(ctx: &ServerCtx, config: &AppConfig, court_id: i64) -> Option<String> {
    let hall = ctx.tablet.court_hall(court_id);
    if hall.is_empty() {
        return None;
    }
    crate::hall_colors::color_for(config, &ctx.tablet.hall_names(), &hall)
}

/// Query-Parameter der Geräte-Modus-Abfrage: die Geräte-ID.
#[derive(serde::Deserialize)]
struct DeviceQuery {
    device: String,
    /// Wie bei [`DeviceHeartbeat`]: was den Abruf ausgelöst hat (Spec
    /// monitor-livestand-push, S0). Fehlt er, zählt der Abruf als `poll`.
    #[serde(default)]
    src: Option<String>,
}

/// Anzeige-Zustand für ein Monitor-Gerät: löst die Feld-Zuweisung auf,
/// registriert den Poll und hängt einen offenen Fernbefehl an.
async fn monitor_device_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    let device = q.device;
    if device.is_empty() || device.len() > 64 {
        return (StatusCode::BAD_REQUEST, "Ungültige Geräte-ID").into_response();
    }
    let command = ctx.tablet.record_monitor_poll(&device);
    let assignment = ctx.monitor_assignments().get(&device).cloned();
    // Zähltafel (ADR 0055): voller Feld-Stand wie beim Feld-Monitor PLUS
    // Umleitung. `/monitor` springt damit auf die Tafel; die Tafel selbst
    // vergleicht den Pfad, bleibt und liest den Stand aus derselben Antwort.
    let ist_tafel = matches!(
        assignment,
        Some(relay_proto::MonitorTarget::CourtTafel { .. })
    );
    // Darstellung aus der Zuweisung (ADR 0068); Tafel und Nicht-Feld-Ziele
    // liefern hier Standard.
    let stil = assignment
        .as_ref()
        .map(relay_proto::MonitorTarget::stil)
        .unwrap_or_default();
    let mut state = match assignment {
        Some(relay_proto::MonitorTarget::Court { court_id, .. })
        | Some(relay_proto::MonitorTarget::CourtTafel { court_id }) => {
            let label = court_label_for(&ctx, court_id);
            let court_data = ctx.tablet.monitor_court(court_id);
            // Wie in `monitor_state`: eine Config ohne Kopie, Werbebilder
            // aus dem Zwischenstand.
            let cfg = ctx.app_config_arc();
            let mut s = monitor::build_monitor_state(
                court_id,
                label,
                hall_color_for(&ctx, &cfg, court_id),
                court_data,
                &cfg.court_monitor,
                &cfg.call_timer,
                {
                    // Eine Momentaufnahme für beide Hälften — siehe oben.
                    let ids = ctx.ads();
                    monitor::AdAnzeige {
                        stile: monitor::ad_styles_fuer(&ids, &ctx.ad_style()),
                        ids,
                    }
                },
            );
            if ist_tafel {
                s.redirect_to = Some(format!("/court/{court_id}/tafel"));
            }
            s.turnier_timer = crate::quelle::turnier_timer(&cfg);
            s.stil = stil;
            s
        }
        // Nicht-Court-Targets (Info, Ad): der Pi soll auf die passende
        // Anzeige-HTML umleiten. Wir liefern einen minimalen MonitorState
        // mit `redirect_to`; die monitor.html springt darauf. `CourtTafel`
        // liefert formal ebenfalls ein `redirect_path()` (ADR 0055), landet
        // hier aber nie — der Match-Arm oben fängt sie zuerst ab, bewusst:
        // Die Tafel braucht den vollen Feld-Stand, nicht nur die Umleitung.
        Some(ref target) if target.redirect_path().is_some() => {
            let mut s = monitor::unassigned_monitor_state(&device);
            s.unassigned = false;
            // Die Kombi-Ausrichtung hängt **nicht** mehr an der URL (ADR 0049):
            // sie reist im `/combo/state`-Poll mit und schaltet dort nur eine
            // CSS-Klasse um. In der Redirect-URL erzwänge sie bei jedem
            // Wechsel einen vollen Seitenaufbau — und der Vergleich in
            // `combo.html` ist positionsabhängig, hinter `device` stehend
            // löste sie eine Endlos-Umleitung aus.
            s.redirect_to = target.redirect_path();
            s
        }
        // Sollte unerreichbar sein (redirect_path() ist Some für alle
        // Nicht-Court-Varianten), aber strukturiert exhaustiv:
        Some(_) | None => monitor::unassigned_monitor_state(&device),
    };
    state.command = command;
    state.device_code = device_code(&device);
    // Wie `monitor_state` selbst serialisiert, um die Antwortgröße zu
    // kennen (Spec monitor-livestand-push, S0); die Marke entscheidet
    // zwischen 200 und 304 (Etappe ETag, 1e).
    let etag = monitor_state_marke(&state);
    let json = serde_json::to_string(&state).unwrap_or_else(|_| "{}".to_string());
    monitor_etag_response(
        &ctx,
        &headers,
        &etag,
        perf::Quelle::aus_query(q.src.as_deref()),
        json,
    )
}

// ─────────────────────────────── Info-Monitore ────────────────────────────
//
// Read-only Hallen-Displays, kein Bezug zu einem bestimmten Feld. Werden
// per Master-Image oder URL auf einem Pi geöffnet:
//   /info/overview      → Court-Übersicht (Hallen × Felder × aktuelles Spiel)
//   /info/preparation   → Spiele in Vorbereitung (Liste, gerufene zuerst)
// Beide unterstützen URL-Parameter:
//   ?halle=<Name>       → filtert auf eine Halle
//   ?rotate=90|180|270  → Pivot-Monitor um N° drehen (CSS-Transform).

/// Liefert die HTML der Court-Übersicht. Pollt selbst `/health`.
async fn info_overview_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Overview)),
    )
}

/// Liefert die HTML des Vorbereitungs-Monitors. Pollt
/// `/info/preparation/state`.
async fn info_preparation_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Preparation)),
    )
}

/// Sieger-/Podium-Monitor. Pollt `/info/winners/state` für die Disziplin-Podien.
async fn info_winners_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Winners)),
    )
}

/// JSON-Zustand für den Sieger-Monitor: Podien aller ausgespielten Disziplinen.
async fn info_winners_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceHeartbeat>,
) -> impl IntoResponse {
    note_heartbeat(&ctx, &q);
    let results = ctx.tablet.discipline_results();
    // `selected` = vom Operator gewählte Disziplin (Draw-ID). Der Monitor zeigt
    // genau diese (keine Rotation); `null` → Begrüßungsbild.
    let selected = ctx.tablet.winners_selection();
    // Turniername für die Footer-Zeile (über der Disziplin) mitliefern.
    let tournament = ctx.tablet.tournament_name();
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({
            "disciplines": results,
            "selected": selected,
            "tournament": tournament,
        })),
    )
}

#[derive(serde::Deserialize)]
struct ClubLogoQuery {
    /// BTP-Vereinsname (z. B. „BC Tempelhof (Berlin)").
    #[serde(default)]
    name: String,
    /// Vereins-ID in badhub (Monitoransicht „Begegnung“, ADR 0109). Ist sie
    /// angegeben, zählt nur sie.
    #[serde(default)]
    id: Option<String>,
}

/// Gehört die Vereins-ID zu einer der beiden Mannschaften der laufenden
/// Begegnung? Ohne Begegnung ist keine ID erlaubt.
fn vereins_id_erlaubt(id: u32, sichten: &[relay_proto::BegegnungSicht]) -> bool {
    sichten
        .iter()
        .any(|s| s.heim_verein_id == Some(id) || s.gast_verein_id == Some(id))
}

/// Vereins-ID aus der Anfrage: nur eine positive Zahl. Alles andere ist
/// „kein Logo“ — eine ungültige ID fällt nicht auf den Namen zurück.
fn vereins_id(roh: &str) -> Option<u32> {
    roh.trim().parse::<u32>().ok().filter(|n| *n > 0)
}

/// Vereinslogo für den Sieger-Monitor: matcht den Vereinsnamen gegen die
/// Badhub-Vereinsliste und liefert das Bild lokal aus (auch für LAN-TVs ohne
/// eigenes Internet). Kein Treffer / kein Logo → 404 (der Monitor blendet das
/// `<img>` dann per `onerror` weg).
async fn info_club_logo(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<ClubLogoQuery>,
) -> impl IntoResponse {
    let bild = match q.id.as_deref() {
        // Nur die Vereine der laufenden Begegnung: Sonst könnte jedes Gerät
        // im Hallennetz mit erfundenen IDs Abrufe bei badhub auslösen und
        // den Logo-Cache füllen.
        Some(roh) => match vereins_id(roh).filter(|id| {
            vereins_id_erlaubt(
                *id,
                &crate::quelle::begegnung_sichten(&ctx.app_config_arc()),
            )
        }) {
            Some(id) => {
                crate::tablet::club_logos::resolve_id(&ctx.config.badhub, &ctx.http, id).await
            }
            None => None,
        },
        None => crate::tablet::club_logos::resolve(&ctx.config.badhub, &ctx.http, &q.name).await,
    };
    match bild {
        Some((content_type, bytes)) => (
            [
                (header::CONTENT_TYPE, content_type),
                // Logos sind stabil – TVs dürfen sie lange cachen.
                (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
            ],
            bytes,
        )
            .into_response(),
        // Auch den Fehltreffer cachen: Ohne Cache-Header fragt der Browser bei
        // jedem Neuaufbau (Poll alle ~2 s, viele Vereine ohne Logo) erneut an.
        // Kürzer als der Treffer, damit ein später in badhub ergänztes Logo
        // binnen einer Stunde erscheint.
        None => (
            [(header::CACHE_CONTROL, "public, max-age=3600".to_string())],
            StatusCode::NOT_FOUND,
        )
            .into_response(),
    }
}

#[derive(serde::Deserialize)]
struct FreetextQuery {
    #[serde(default)]
    hall: String,
    #[serde(default)]
    since: u64,
}

/// Abfrage der Ansage-Aufträge: wie beim Freitext, dazu `auto`.
#[derive(serde::Deserialize)]
struct AnnounceJobsQuery {
    #[serde(default)]
    hall: String,
    #[serde(default)]
    since: u64,
    /// `1` (oder `true`) = auch die Erst-Ansage `court_assigned` liefern.
    /// Bewusst als Text: Ein unerwarteter Wert soll nicht die ganze Abfrage
    /// mit 400 scheitern lassen, sondern schlicht „ohne" bedeuten.
    #[serde(default)]
    auto: String,
}

impl AnnounceJobsQuery {
    fn mit_auto(&self) -> bool {
        matches!(self.auto.trim(), "1" | "true")
    }
}

/// Freitext-Ansagen für eine Halle (`id > since`). Ein Ansage-Slave pollt das
/// vom Master, um Freitexte seiner Halle (oder „alle") anzusagen.
async fn info_announce_freetext(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<FreetextQuery>,
) -> impl IntoResponse {
    let items = ctx.tablet.freetext_since(&q.hall, q.since);
    ([(header::CACHE_CONTROL, "no-store")], Json(items))
}

/// Ansage-Aufträge der Turnierleitung für eine Halle (`id > since`).
///
/// Derselbe Weg wie beim Freitext, nur mit Struktur statt fertigem Text: Der
/// Aufruf wird erst am Ansage-Gerät zu Worten — mit dessen Stimme, Gong und
/// Namenskorrektur, damit er klingt wie jeder andere Aufruf auch.
///
/// Die Erst-Ansage `court_assigned` (Spec `ansage-im-browser`, E2) nur mit
/// `?auto=1`: Ein LAN-Ansage-Slave fragt ohne und erkennt neue Spiele selbst
/// — sonst hörte seine Halle jeden Aufruf doppelt. Ältere Slaves kennen die
/// Art ohnehin nicht und überspringen sie.
async fn info_announce_jobs(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<AnnounceJobsQuery>,
) -> impl IntoResponse {
    let items = ctx
        .tablet
        .announce_jobs_since(&q.hall, q.since, now_ms(), q.mit_auto());
    ([(header::CACHE_CONTROL, "no-store")], Json(items))
}

/// Rendert `ansage.html`. `base` endet mit `/` (LAN `/`).
fn render_ansage_html(base: &str) -> String {
    assets::aktiv()
        .seite(Seite::Ansage)
        .replace("__BASE__", base)
}

/// Rendert `meetingpoint.html`. `base` endet mit `/` (LAN `/`).
pub(crate) fn render_meetingpoint_html(base: &str) -> String {
    assets::aktiv()
        .seite(Seite::Meetingpoint)
        .replace("__BASE__", base)
}

#[derive(serde::Deserialize)]
struct MeetingpointQuery {
    #[serde(default)]
    halle: String,
}

/// Meetingpoint-Seite. Ausgeschaltet → 404, damit niemand eine tote Seite
/// an den Meetingpoint hängt.
async fn meetingpoint_page(State(ctx): State<Arc<ServerCtx>>) -> axum::response::Response {
    if !ctx.app_config().meetingpoint.enabled {
        return (StatusCode::NOT_FOUND, "Meetingpoint ist ausgeschaltet").into_response();
    }
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(render_meetingpoint_html("/")),
    )
        .into_response()
}

/// Zustand der Meetingpoint-Seite einer Halle — nur Namen und Flags.
async fn meetingpoint_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<MeetingpointQuery>,
) -> axum::response::Response {
    let config = ctx.app_config();
    if !config.meetingpoint.enabled {
        return (StatusCode::NOT_FOUND, "Meetingpoint ist ausgeschaltet").into_response();
    }
    let snap = ctx.tablet.snapshot_clone();
    let view = crate::tablet::meetingpoint::view(
        &ctx.tablet,
        snap.as_ref(),
        &config.meetingpoint,
        &q.halle,
    );
    ([(header::CACHE_CONTROL, "no-store")], Json(view)).into_response()
}

/// Check-in von der Meetingpoint-Seite bzw. dem Zähl-Tablet (`ort=feld`).
async fn meetingpoint_checkin(
    State(ctx): State<Arc<ServerCtx>>,
    Json(body): Json<relay_proto::MpCheckinBody>,
) -> axum::response::Response {
    let config = ctx.app_config();
    if !config.meetingpoint.enabled {
        return (StatusCode::NOT_FOUND, "Meetingpoint ist ausgeschaltet").into_response();
    }
    match crate::tablet::meetingpoint::checkin(
        &ctx.tablet,
        &config.meetingpoint,
        &body,
        crate::tablet::monitor::now_ms(),
    ) {
        Ok(()) => Json(relay_proto::MpCheckinResponse {
            ok: true,
            error: None,
        })
        .into_response(),
        Err(e) => (
            StatusCode::CONFLICT,
            Json(relay_proto::MpCheckinResponse {
                ok: false,
                error: Some(e),
            }),
        )
            .into_response(),
    }
}

/// Ansage-Seite (`/ansage`): Halle wählen, Ton freischalten, zuhören.
async fn ansage_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(render_ansage_html("/")),
    )
}

#[derive(serde::Deserialize)]
struct AnsageQuery {
    #[serde(default)]
    halle: String,
    #[serde(default)]
    since: u64,
    /// `1`, wenn die Seite sprechen kann und der Ton freigeschaltet ist —
    /// nur dann zählt sie als Ansage-Gerät ihrer Halle.
    #[serde(default)]
    hoert: u8,
}

/// Baut den Feed einer Ansage-Seite. Getrennt von der Route, damit die
/// Cloud (Etappe E4) dieselbe Regel nutzt.
///
/// Trägt bewusst **nichts** aus der Azure-Konfiguration außer der Aussage
/// „der PC kann vertonen" (`hostAudio`).
pub fn ansage_feed_bauen(
    tablet: &TabletState,
    cfg: &AppConfig,
    halle: &str,
    since: u64,
    now_ms: u64,
) -> relay_proto::AnsageFeed {
    let grund = if cfg.slave_mode {
        Some("slave")
    } else if !cfg.announce.page_audio {
        Some("schalter_aus")
    } else if !tablet.ansage().vertoner_aktiv(now_ms) {
        Some("renderer_weg")
    } else {
        None
    };
    let az = &cfg.azure_tts;
    let azure = az.vollstaendig();
    // Ohne Azure vertont der PC mit der Windows-Stimme (PR 1b, ADR 0066) —
    // sonst meldete sich eine Seite ohne Gerätestimme (Pi) nie als Zuhörer,
    // und es würde gar nicht erst vertont.
    let host_audio = azure || crate::ansage_ton::seiten_stimme_vorhanden();
    let belegung = tablet.ansage_belegung();
    let eintraege = tablet
        .ansage()
        .eintraege_fuer(halle, since, &belegung, now_ms);
    relay_proto::AnsageFeed {
        aktiv: grund.is_none(),
        host_audio,
        grund: grund.map(str::to_string),
        halls: tablet.ansage_hallen(),
        belegung,
        eintraege,
    }
}

/// Darf eine Seite mit dieser Halle als Zuhörer zählen? Nur mit einer Halle,
/// die es im Turnier gibt — bei nur einer Halle (Liste leer) ohne Wahl. Sonst
/// könnte ein Gerät im Hallennetz mit erfundenen Hallennamen die
/// Zuhörerliste füllen (echte Seiten blieben draußen und stumm) oder ohne
/// Halle für alle Hallen „zuhören" und so Azure-Aufrufe auslösen, die
/// niemand hört (Security-Review E1).
fn praesenz_halle_bekannt(hallen: &[String], halle: &str) -> bool {
    let h = halle.trim();
    if hallen.is_empty() {
        return h.is_empty();
    }
    !h.is_empty() && hallen.iter().any(|k| relay_proto::halle_passt(k, h))
}

/// Feed der Ansage-Seite (`/ansage/feed?halle=&since=&hoert=1`).
async fn ansage_feed(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<AnsageQuery>,
) -> impl IntoResponse {
    let now = now_ms();
    let feed = ansage_feed_bauen(&ctx.tablet, &ctx.app_config_arc(), &q.halle, q.since, now);
    // Präsenz nur, solange der PC auch wirklich Ansagen erzeugt — sonst
    // meldete die Turnierleitungs-Seite „Aufruf erklingt", während die
    // Seite auf nichts wartet.
    if q.hoert == 1 && feed.aktiv && praesenz_halle_bekannt(&feed.halls, &q.halle) {
        ctx.tablet.ansage().seite_hoert(&q.halle, now);
    }
    ([(header::CACHE_CONTROL, "no-store")], Json(feed))
}

/// Audio eines Ansage-Eintrags — nur im RAM, nach 60 s 404.
async fn ansage_audio(State(ctx): State<Arc<ServerCtx>>, Path(id): Path<u64>) -> Response {
    match ctx.tablet.ansage().audio(id, now_ms()) {
        Some((mime, bytes)) => {
            // Nur die beiden Formate, die der Kern selbst erzeugt.
            let mime = if mime == "audio/wav" {
                "audio/wav"
            } else {
                "audio/mpeg"
            };
            (
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                bytes.as_ref().clone(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Liefert die HTML der Werbe-Anzeige. Pollt `/info/ad/state` für die
/// Bilder-Liste; mode/file/device kommen über den Query-String.
async fn info_ad_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Ad)),
    )
}

/// JSON-Zustand für die Werbe-Anzeige: aktuelle Bilder-Liste +
/// Rotations-Intervall. Liest die Bilder aus dem Court-Ad-Verzeichnis
/// (gleicher Pool wie der Court-Monitor) und nutzt
/// `MonitorConfig.ad_interval_s` als Intervall.
async fn info_ad_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceHeartbeat>,
) -> axum::response::Response {
    note_heartbeat(&ctx, &q);
    let ads = ctx.ads();
    // Die als „Leisten-Sponsor" markierten Bilder gesondert ausweisen — die
    // obere Leiste zeigt genau diese (neben dem Turnierlogo), ohne die
    // Vollbild-Rotation (`ads`) anzufassen. Nur existierende Dateien.
    let bar = ctx.ad_bar();
    let bar_ads: Vec<&String> = ads.iter().filter(|f| bar.contains(*f)).collect();
    // Für die Stream-Werbung freigegebene Bilder (Spec `stream-werbung`),
    // gefiltert gegen die vorhandenen Dateien, in Setup-Reihenfolge.
    // `show_ads` gilt hier bewusst nicht: Einzige Schaltstelle ist das Häkchen.
    let stream = ctx.ad_stream();
    if let Some(antwort) = stream_lesefehler(q.zweck.as_deref(), &stream, &ads, &ctx.monitor_dir) {
        return antwort;
    }
    let stream_ads: Vec<&String> = ads.iter().filter(|f| stream.contains(*f)).collect();
    // Config nur EINMAL laden — sowohl Intervall als auch das Logo-Flag
    // daraus. Ohne Kopie: Hier wird nur gelesen, und die Fassung trägt
    // das Base64-Logo mit.
    let config = ctx.app_config_arc();
    let payload = serde_json::json!({
        "ads": ads,
        "barAds": bar_ads,
        "streamAds": stream_ads,
        "hasLogo": !config.tournament_logo.data.is_empty(),
        "intervalS": config.court_monitor.ad_interval_s.max(1),
        // Anzeige-Stil index-parallel zu `ads`. Die reine Werbe-Seite nutzt
        // davon nur die Hintergrundfarbe — eine Feldbezeichnung hat sie
        // nicht, sie hängt an keinem Feld (Spec werbung-hintergrund-und-feld).
        "adStyles": monitor::ad_styles_fuer(&ads, &ctx.ad_style()),
    });
    ([(header::CACHE_CONTROL, "no-store")], Json(payload)).into_response()
}

/// Stream-Abruf (`?zweck=stream`): Die Bildliste ist leer, obwohl ein
/// angehaktes Bild **auf der Platte liegt** — dann schlug das Lesen des
/// Werbe-Verzeichnisses fehl (Virenscanner, kurze Sperre), und die Auswahl
/// ist nicht wirklich leer. Antwort 503, damit die Stream-Seite die zuletzt
/// gezeigten Bilder stehen lässt (ADR 0092).
///
/// Verwaiste Markierungen (Bild im Explorer gelöscht, Datei schon weg)
/// zählen bewusst **nicht**: Sie hielten den Stream sonst für immer bei den
/// alten Sponsoren fest, ohne dass das Setup sie zeigen könnte (Review
/// 12.11.2026). Andere Abrufer (Werbe-Seite, Sponsor-Leiste) bleiben
/// unberührt.
fn stream_lesefehler(
    zweck: Option<&str>,
    stream: &HashSet<String>,
    ads: &[String],
    dir: &std::path::Path,
) -> Option<axum::response::Response> {
    if zweck != Some("stream") || stream.is_empty() || !ads.is_empty() {
        return None;
    }
    if !stream.iter().any(|f| dir.join(f).is_file()) {
        return None;
    }
    Some(
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CACHE_CONTROL, "no-store")],
            Json(serde_json::json!({ "grund": "keine_daten" })),
        )
            .into_response(),
    )
}

/// Liefert das **Turnierlogo** als Bild (für die obere Leiste der
/// Anzeigeseiten). Quelle ist die Host-Konfiguration (`tournament_logo`,
/// base64). Leeres Logo → 404, damit ein `onerror` in der Seite sauber
/// degradiert.
///
/// Caching bewusst asymmetrisch: Ein vorhandenes Logo ist stabil und darf lange
/// gecacht werden (datensparsam auf TVs, die es sonst dauernd neu laden). Der
/// **404** (noch kein Logo) wird nur kurz gecacht, damit ein frisch gesetztes
/// Logo binnen ~1 Min erscheint. Ein *Wechsel* eines bestehenden Logos schlägt
/// entsprechend erst nach dem 200-Cache-Fenster durch — akzeptabel, weil das
/// Logo praktisch einmal je Turnier gesetzt wird.
async fn info_tournament_logo(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    let config = ctx.app_config_arc();
    let logo = &config.tournament_logo;
    if logo.data.is_empty() {
        return (
            [(header::CACHE_CONTROL, "public, max-age=60")],
            StatusCode::NOT_FOUND,
        )
            .into_response();
    }
    // Kennung aus dem Inhalt: Damit kann eine Anzeige nach Ablauf der
    // Cache-Frist mit ~200 Byte bestätigt bekommen, dass ihr Bild noch
    // stimmt, statt megabyteweise dasselbe erneut zu laden — bei zwanzig
    // TVs macht das den Unterschied (Analyse 18.08.2026).
    //
    // Bewusst über den Inhalt und nicht über `(Länge, MIME)`: Diese Marke
    // ist zugleich der Schlüssel des Dekodier-Zwischenstands, und zwei
    // verschiedene Logos gleicher Base64-Länge und gleichen Typs hätten
    // sonst auch **frischen** Anzeigen dauerhaft die alten Bytes geliefert
    // (Review-Fund 18.08.2026). Den Logo-Schreibpfad (`save_config`)
    // erreicht der ServerCtx nicht, es gäbe also kein Netz darunter.
    let etag = bild_marke(logo.data.as_bytes());
    if marke_bekannt(&headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, etag.as_str()),
                (header::CACHE_CONTROL, "public, max-age=300"),
            ],
        )
            .into_response();
    }
    // Dekodiert zwischengespeichert: Ohne das rechnete jeder Abruf die
    // vollen Base64-Daten neu aus.
    match ctx.logo_bytes(logo, &etag) {
        Some(bytes) => {
            let mime = if logo.mime.is_empty() {
                "image/png".to_string()
            } else {
                logo.mime.clone()
            };
            (
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, "public, max-age=300".to_string()),
                    (header::ETAG, etag),
                ],
                // Aus dem geteilten Zwischenstand in den Antwort-Body:
                // eine Kopie statt einer Neu-Dekodierung.
                bytes.as_ref().clone(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Liefert die HTML der Kombi-Anzeige (mehrere Felder als Bänder). Die
/// gewünschten CourtIDs + optionale `device`/`rotate` kommen über den
/// Query-String, die Live-Daten holt die Seite über `/combo/state`.
async fn combo_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Combo)),
    )
}

/// Monitoransicht „Begegnung“ für Punktspiele (Spec
/// punktspiel-monitoransicht): alle Spiele und der Gesamtstand. Fragt
/// `/info/begegnung/state` im Sekundentakt mit Marke.
async fn info_begegnung_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Begegnung)),
    )
}

/// Marke der Begegnungs-Antwort: Streuwert über den Rumpf. Fester Seed →
/// gleicher Inhalt, gleiche Marke.
fn begegnung_marke(rumpf: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    rumpf.hash(&mut hasher);
    format!("\"beg-{}-{:x}\"", rumpf.len(), hasher.finish())
}

/// Rumpf der Stand-Route: die Begegnung mit dem Live-Stand der Tablets.
/// Ist die Quelle kein Punktspiel oder noch kein Paket gelesen, ist die
/// Anzeige inaktiv (`aktiv: false`) — die Seite zeigt dann ihren Hinweis.
/// Dieselbe Form liefert der Relay (`/{ns}/info/begegnung/state`).
fn begegnung_rumpf(ctx: &ServerCtx, position: u8) -> String {
    let sichten = crate::quelle::begegnung_sichten(&ctx.app_config_arc());
    let anzeige = crate::quelle::punktspiel::begegnung_anzeige(
        relay_proto::sicht_an(&sichten, position),
        &ctx.tablet,
    );
    serde_json::to_string(&anzeige).unwrap_or_else(|_| "{}".to_string())
}

/// Rumpf der Spieltag-Route (ADR 0110): alle Begegnungen mit Live-Stand.
/// Dieselbe Form liefert der Relay (`/{ns}/info/spieltag/state`).
fn spieltag_rumpf(ctx: &ServerCtx) -> String {
    let sichten = crate::quelle::begegnung_sichten(&ctx.app_config_arc());
    let anzeige = crate::quelle::punktspiel::spieltag_anzeige(&sichten, &ctx.tablet);
    serde_json::to_string(&anzeige).unwrap_or_else(|_| "{}".to_string())
}

async fn info_begegnung_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceHeartbeat>,
    Query(pos): Query<PositionQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    note_heartbeat(&ctx, &q);
    let rumpf = begegnung_rumpf(&ctx, pos.pos.unwrap_or(1));
    marken_json(&headers, rumpf)
}

/// Position im Hallenspieltag (`?pos=`, Vorgabe 1, ADR 0110).
#[derive(serde::Deserialize, Default)]
struct PositionQuery {
    #[serde(default)]
    pos: Option<u8>,
}

/// Seite einer bestimmten Begegnung (`/info/begegnung/<n>`, ADR 0110):
/// dieselbe Seite wie ohne Nummer, sie liest die Position aus der Adresse.
async fn info_begegnung_nr_page(Path(nr): Path<String>) -> Response {
    if !position_gueltig(&nr) {
        return (StatusCode::NOT_FOUND, "Unbekannte Seite").into_response();
    }
    info_begegnung_page().await.into_response()
}

/// Positionsangabe einer Adresse: 1 bis `MAX_BEGEGNUNGEN`.
fn position_gueltig(text: &str) -> bool {
    text.parse::<u8>()
        .is_ok_and(|p| (1..=relay_proto::MAX_BEGEGNUNGEN as u8).contains(&p))
}

/// Zwei Begegnungen nebeneinander (`/info/begegnungen/<n>,<m>`) und alle
/// kompakt (`/info/spieltag`) — eine Seite, sie wählt die Darstellung nach
/// ihrer Adresse (ADR 0110).
async fn info_spieltag_paar_page(Path(paar): Path<String>) -> Response {
    let teile: Vec<&str> = paar.split(',').collect();
    if teile.is_empty() || teile.len() > 2 || !teile.iter().all(|t| position_gueltig(t)) {
        return (StatusCode::NOT_FOUND, "Unbekannte Seite").into_response();
    }
    info_spieltag_page().await.into_response()
}

async fn info_spieltag_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Spieltag)),
    )
}

async fn info_spieltag_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceHeartbeat>,
    headers: axum::http::HeaderMap,
) -> Response {
    note_heartbeat(&ctx, &q);
    marken_json(&headers, spieltag_rumpf(&ctx))
}

/// JSON-Antwort mit Marke; 304, wenn die Seite den Stand schon hat.
fn marken_json(headers: &axum::http::HeaderMap, rumpf: String) -> Response {
    let etag = begegnung_marke(&rumpf);
    if marke_bekannt(headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::CACHE_CONTROL, "no-store".to_string()),
                (header::ETAG, etag),
            ],
        )
            .into_response();
    }
    (
        [
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::ETAG, etag),
            (header::CONTENT_TYPE, "application/json".to_string()),
        ],
        rumpf,
    )
        .into_response()
}

/// Spielfolge-Anzeige (Spec spielfolge-anzeige): laufende Spiele plus die
/// nächsten N der TL-Warteliste. Pollt `/info/spielfolge/state`.
async fn info_spielfolge_page() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(assets::aktiv().koerper(Seite::Spielfolge)),
    )
}

#[derive(serde::Deserialize, Default)]
struct SpielfolgeQuery {
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    halle: Option<String>,
    #[serde(default)]
    anzahl: Option<String>,
}

/// JSON der Spielfolge-Anzeige. Die Reihenfolge stammt aus demselben
/// `tl::build_state` wie die TL-Warteliste — keine zweite Sortierlogik.
async fn info_spielfolge_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<SpielfolgeQuery>,
) -> impl IntoResponse {
    if let Some(d) = q.device.as_deref() {
        if !d.is_empty() && d.len() <= 64 {
            let _ = ctx.tablet.record_monitor_poll(d);
        }
    }
    let jetzt = monitor::now_ms();
    let cfg = ctx.app_config_arc();
    let tl = {
        // Der Lock bleibt über den Bau gehalten: Fragen zehn TVs zugleich,
        // baut genau einer, die übrigen bekommen sein Ergebnis.
        let mut cache = ctx
            .spielfolge_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match cache.as_ref() {
            Some((gebaut, st)) if jetzt.saturating_sub(*gebaut) < SPIELFOLGE_CACHE_MS => st.clone(),
            _ => {
                let st = Arc::new(crate::tablet::tl::build_state(&ctx.tablet, &cfg, jetzt, 0));
                *cache = Some((jetzt, st.clone()));
                st
            }
        }
    };
    let mut overview = ctx.tablet.overview();
    crate::hall_colors::paint(&mut overview, &cfg, &ctx.tablet.hall_names());
    monitor::anzeige_filtern(&mut overview, &cfg.court_monitor);
    let view = crate::tablet::spielfolge::spielfolge_view(
        &tl,
        &overview,
        &cfg.court_monitor,
        q.halle.as_deref().unwrap_or(""),
        crate::tablet::spielfolge::anzahl_aus(q.anzahl.as_deref()),
        jetzt,
    );
    ([(header::CACHE_CONTROL, "no-store")], Json(view))
}

/// Query der Kombi-Anzeige: `courts=1,2,3` (kommasepariert) plus
/// optionaler `device`-Heartbeat.
#[derive(serde::Deserialize, Default)]
struct ComboQuery {
    #[serde(default)]
    courts: String,
    #[serde(default)]
    device: Option<String>,
}

/// JSON-Zustand für die Kombi-Anzeige: filtert die Felder-Übersicht auf
/// die in `?courts=` genannten CourtIDs und behält deren Reihenfolge.
/// Greift auf denselben `overview()`-Datenstand zurück wie `/health`.
async fn combo_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<ComboQuery>,
) -> impl IntoResponse {
    // Heartbeat (analog Info-Pages, v0.9.22): Poll als Lebenszeichen.
    if let Some(d) = q.device.as_deref() {
        if !d.is_empty() && d.len() <= 64 {
            let _ = ctx.tablet.record_monitor_poll(d);
        }
    }
    // Gewünschte CourtIDs in der angegebenen Reihenfolge parsen.
    // Max. 3 Felder (UI-Cap auch serverseitig spiegeln) und Duplikate
    // entfernen — sonst rendert combo.html bei einer manuell gebauten
    // URL (?courts=1,1,1,…) unleserlich viele/doppelte Bänder
    // (Code-Review v0.9.28 MEDIUM/LOW).
    let mut wanted: Vec<i64> = Vec::new();
    for id in q
        .courts
        .split(',')
        .filter_map(|s| s.trim().parse::<i64>().ok())
    {
        if !wanted.contains(&id) {
            wanted.push(id);
        }
        if wanted.len() >= 3 {
            break;
        }
    }
    let mut overview = ctx.tablet.overview();
    monitor::anzeige_filtern(&mut overview, &ctx.app_config_arc().court_monitor);
    // Je gewünschter ID das passende Feld heraussuchen, Reihenfolge
    // beibehalten (nicht die overview-Reihenfolge). Unbekannte IDs
    // werden übersprungen.
    let courts: Vec<&crate::tablet::state::CourtOverview> = wanted
        .iter()
        .filter_map(|id| overview.iter().find(|c| c.court_id == *id))
        .collect();
    // Ausrichtung je Gerät (ADR 0049). Bewusst `null`, wenn die Seite sich
    // nicht als Gerät zu erkennen gibt: Eine hand-getippte Kiosk-URL ohne
    // `?device=` ist dem Host unbekannt, und ein pauschales `false` kippte
    // ihren Startwert `?dir=v` auf „übereinander".
    let vertical = ctx
        .combo_dirs()
        .ausrichtung_fuer(q.device.as_deref().filter(|d| !d.is_empty()));
    // serverNowMs reicht combo.html die Server-Zeit für den Pausen-Countdown
    // durch (Pi hat evtl. keine synchrone Uhr; endsAt steht in Server-Zeit).
    let mut payload = serde_json::json!({
        "courts": courts,
        "serverNowMs": monitor::now_ms(),
        "vertical": vertical,
    });
    // Timer des Turniers (nur badhub) — ohne Timer fehlt der Schlüssel.
    if let Some(t) = crate::quelle::turnier_timer(&ctx.app_config_arc()) {
        if let (Some(obj), Ok(v)) = (payload.as_object_mut(), serde_json::to_value(t)) {
            obj.insert("turnierTimer".into(), v);
        }
    }
    ([(header::CACHE_CONTROL, "no-store")], Json(payload))
}

/// JSON-Zustand für den Vorbereitungs-Monitor: alle eingeplanten,
/// ruf-baren Spiele (beide Teams stehen fest), gerufene zuerst sortiert.
/// Aufgerufene Spiele tragen `call.hall` + `call.called_at_ms` —
/// derselbe Datenstand, der auch `commands::preparation_candidates`
/// liefert, nur als reines HTTP-JSON statt Tauri-Command.
async fn info_preparation_state(
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<DeviceHeartbeat>,
) -> impl IntoResponse {
    note_heartbeat(&ctx, &q);
    let snapshot = match ctx.tablet.snapshot_clone() {
        Some(s) => s,
        None => {
            return (
                [(header::CACHE_CONTROL, "no-store")],
                Json(serde_json::json!({ "candidates": [] })),
            )
                .into_response();
        }
    };
    let calls = ctx.tablet.preparation_calls();
    let manual_halls = ctx.tablet.manual_halls();
    let auto_halls = ctx.tablet.auto_hall_store().halls();
    // Hallen-Farben (Spec hallen-farben) einmal je Antwort auflösen.
    let hallen_farben =
        crate::hall_colors::effective_hall_colors(&ctx.app_config_arc(), &ctx.tablet.hall_names());

    // Erst nur Ordnungsschlüssel + Halle sammeln (Muster `tl.rs::build_state`,
    // **derselbe** gemeinsame Helfer wie an den übrigen Sortier-Stellen —
    // sonst zeigte diese Liste eine andere Reihenfolge als TL-Web/Desktop).
    let mut ordered: Vec<(
        crate::tablet::assign::ManualOrderSortKey,
        &crate::btp::model::BtpMatch,
        String,
    )> = snapshot
        .matches
        .iter()
        .filter(|m| {
            m.status == MatchStatus::Scheduled && !m.team1.is_empty() && !m.team2.is_empty()
        })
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
                &ctx.config,
                &snapshot,
                m,
                manual_hall,
                called_hall,
                auto_halls.get(&m.id).map(String::as_str),
                calls.iter().position(|c| c.match_id == m.id),
                ctx.tablet.queue_order_store(),
            );
            (key, m, hall)
        })
        .collect();
    ordered.sort_by_key(|(key, _, _)| *key);

    let candidates: Vec<serde_json::Value> = ordered
        .into_iter()
        .map(|(_, m, hall)| {
            let call_info = calls.iter().find(|c| c.match_id == m.id).map(|c| {
                let call_hall = c
                    .location_id
                    .and_then(|lid| {
                        snapshot
                            .locations
                            .iter()
                            .find(|l| l.id == lid)
                            .map(|l| l.name.clone())
                    })
                    .unwrap_or_default();
                (call_hall, c.called_at_ms)
            });
            // Die Farbe gehört zur ANGEZEIGTEN Halle (Review 2026-08-16):
            // preparation.html rendert den Punkt neben `call.hall` — bei
            // einem Aufruf muss dessen Halle die Farbe stellen (wie der
            // Cloud-Weg über build_prepared_list), sonst widersprächen
            // sich LAN- und Cloud-TV, sobald Kaskaden- und Aufruf-Halle
            // auseinanderfallen. Ohne Aufruf gilt die Kaskaden-Halle.
            let anzeige_halle = match &call_info {
                Some((call_hall, _)) if !call_hall.is_empty() => call_hall.clone(),
                _ => hall.clone(),
            };
            let call = call_info.map(|(call_hall, called_at_ms)| {
                serde_json::json!({
                    "hall": call_hall,
                    "called_at_ms": called_at_ms,
                })
            });
            let manual = ctx.tablet.queue_order_store().rank(m.id).is_some();
            serde_json::json!({
                "match_id": m.id,
                "label": format!("{} {}", m.draw_name, m.round_name).trim().to_string(),
                "team1": m.team1.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
                "team2": m.team2.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
                // Setzplatz (ADR 0059); null = ungesetzt.
                "team1_seed": m.team1_seed,
                "team2_seed": m.team2_seed,
                "match_num": m.match_num,
                "planned_time": m.planned_time,
                "draw_id": m.draw_id,
                "call": call,
                "hall": hall,
                "hall_color": crate::hall_colors::farbe_fuer(&hallen_farben, &anzeige_halle),
                "manual": manual,
            })
        })
        .collect();

    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "candidates": candidates })),
    )
        .into_response()
}

/// Liefert eine gebündelte SVG-Länderflagge (`/flags/GER.svg`).
async fn flag_route(Path(file): Path<String>) -> impl IntoResponse {
    match assets::flag_svg(&file) {
        Some(bytes) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Flagge nicht gefunden").into_response(),
    }
}

/// Liefert ein hochgeladenes Werbebild aus dem `court-ads`-Verzeichnis.
///
/// Mit Marke (`ETag`) und kurzer Cache-Frist. Vorher stand hier `no-store`,
/// und weil die Anzeigen ihr Bild alle `ad_interval_s` (Standard 10 s)
/// wechseln, lud jedes Gerät dabei jedes Mal die vollen Bilddaten neu — bei
/// 1 MB rund 360 MB je Stunde und Gerät, im Cloud-Betrieb über die
/// Internetleitung (Analyse 18.08.2026).
///
/// Bewusst **kein** `immutable`: Zwar vergibt `add_court_ad` eindeutige
/// Namen (`ad-<ms>.<endung>`), aber das Verzeichnis liegt offen — wer eine
/// Datei von Hand hineinlegt und später ersetzt, bekäme sonst tagelang das
/// alte Bild. Die Marke aus Größe und Änderungszeit macht den Austausch
/// billig sichtbar, ohne das Bild dafür zu lesen.
async fn ad_image(
    State(ctx): State<Arc<ServerCtx>>,
    Path(file): Path<String>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !monitor::is_safe_image_name(&file) {
        return (StatusCode::NOT_FOUND, "Nicht gefunden").into_response();
    }
    let pfad = ctx.monitor_dir.join(&file);
    let etag = match tokio::fs::metadata(&pfad).await {
        Ok(meta) => {
            // Nanosekunden statt Millisekunden: Eine gleich große
            // Ersetzung innerhalb derselben Millisekunde bliebe sonst
            // unbemerkt (Review-Fund 18.08.2026), und feiner kostet nichts.
            let zeit = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("\"ad-{}-{zeit}\"", meta.len())
        }
        Err(_) => return (StatusCode::NOT_FOUND, "Werbebild nicht gefunden").into_response(),
    };
    if marke_bekannt(&headers, &etag) {
        // Unverändert: ~200 Byte statt des ganzen Bildes, und die Datei
        // muss dafür nicht einmal gelesen werden.
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, etag.as_str()),
                (header::CACHE_CONTROL, AD_CACHE_CONTROL),
            ],
        )
            .into_response();
    }
    match tokio::fs::read(&pfad).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, monitor::image_mime(&file).to_string()),
                (header::CACHE_CONTROL, AD_CACHE_CONTROL.to_string()),
                (header::ETAG, etag),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Werbebild nicht gefunden").into_response(),
    }
}

/// Cache-Frist der Bild-Routen. Fünf Minuten sind lang genug, dass die
/// Rotation der Anzeigen (Sekundentakt) ohne eine einzige Anfrage auskommt,
/// und kurz genug, dass ein ausgetauschtes Bild zeitnah durchschlägt.
const AD_CACHE_CONTROL: &str = "public, max-age=300";

/// Marke der `/health`-Antwort, gebildet über ihren **Inhalt** (Spec
/// monitor-livestand-push, S1). Die Prozess-Kennung kommt hinzu, damit zwei
/// Läufe mit zufällig gleichem Hash nicht verwechselt werden können.
///
/// Beide veränderlichen Teile der Antwort gehen ein: die Feld-Liste **und**
/// der Aufruf-Timer aus der Konfiguration. Nur `serverNowMs` bleibt außen
/// vor — es ändert sich bei jedem Abruf und würde jede Bestätigung
/// verhindern.
fn inhalts_marke(prozess: u64, courts_json: &str, call_timer_json: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    courts_json.hash(&mut hasher);
    call_timer_json.hash(&mut hasher);
    format!(
        "\"ov-{}-{}-{:x}\"",
        prozess,
        courts_json.len(),
        hasher.finish()
    )
}

/// Marke eines Bildes: Länge plus ein Streuwert über den Inhalt. Muss nur
/// innerhalb eines Programmlaufs stabil sein und sich bei anderem Inhalt
/// ändern — beides leistet der Standard-Streuer. Gleiches Format wie im
/// Relay (`bild_marke` dort), damit beide Betriebsarten gleich aussehen.
fn bild_marke(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("\"img-{}-{:x}\"", bytes.len(), hasher.finish())
}

/// Kennt der Abrufer die Marke bereits? Prüft `If-None-Match` so, wie es
/// RFC 9110 vorsieht: eine **Liste** von Marken, `*` als Joker, und der
/// Vergleich ist der schwache (das `W/`-Präfix zählt nicht mit).
///
/// Der naive Gleichheitstest wäre nicht falsch, aber still wirkungslos:
/// Ein Zwischenspeicher auf dem Weg (nginx vor dem Relay) darf eine Marke
/// abschwächen, und dann käme dauerhaft der volle Inhalt zurück statt der
/// Bestätigung (Review-Fund 18.08.2026).
fn marke_bekannt(headers: &axum::http::HeaderMap, etag: &str) -> bool {
    let Some(feld) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let schwach = |m: &str| m.trim().trim_start_matches("W/").to_string();
    let gesucht = schwach(etag);
    feld.split(',')
        .any(|m| m.trim() == "*" || schwach(m) == gesucht)
}

/// Marke eines Monitor-Zustands — LAN, gleiche Vertrags-Semantik wie der
/// Cloud-Pfad (Etappe ETag, 1e): Streuwert über den INHALT ohne die
/// je-nicht-inhaltlichen Felder `server_now_ms` (je Aufruf neu) und `seq`
/// (Transportzähler, steigt auch folgenlos). `DefaultHasher::new()` mit
/// festem Seed → gleicher Inhalt, gleiche Marke, auch über Neustarts.
fn monitor_state_marke(state: &relay_proto::MonitorState) -> String {
    use std::hash::{Hash, Hasher};
    let mut k = state.clone();
    k.server_now_ms = 0;
    k.seq = 0;
    let json = serde_json::to_string(&k).unwrap_or_else(|_| "{}".to_string());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    json.hash(&mut hasher);
    format!("\"mon-{}-{:x}\"", json.len(), hasher.finish())
}

/// Verpackt eine Monitor-State-Antwort: 304 bei bekannter Marke, sonst 200
/// mit dem bereits serialisierten Body. BEIDE Zweige tragen die Marke, damit
/// der Client sie beim nächsten Abruf mitschicken kann. Die Perf-Zählung
/// folgt dem `/health`-Muster: Der 304-Zweig zählt **0** Bytes (es wird
/// nichts gesendet) — genau diese Zähler sind das S0-Messinstrument für den
/// Nutzen des ETag (Review R1).
fn monitor_etag_response(
    ctx: &ServerCtx,
    headers: &axum::http::HeaderMap,
    etag: &str,
    quelle: perf::Quelle,
    json: String,
) -> Response {
    if marke_bekannt(headers, etag) {
        ctx.tablet.perf().note_court_state(quelle, 0);
        return (
            StatusCode::NOT_MODIFIED,
            [(header::CACHE_CONTROL, "no-store"), (header::ETAG, etag)],
        )
            .into_response();
    }
    ctx.tablet
        .perf()
        .note_court_state(quelle, json.len() as u64);
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, "application/json"),
            (header::ETAG, etag),
        ],
        json,
    )
        .into_response()
}

// ─────────────────────────────── Ergebnis → BTP ───────────────────────────

/// Nimmt das Endergebnis vom Tablet entgegen und schreibt es nach BTP.
async fn result(
    State(ctx): State<Arc<ServerCtx>>,
    Json(body): Json<ResultBody>,
) -> Json<ResultResponse> {
    Json(process_result(&ctx, &body).await)
}

/// Liest den Zugang eines Turnierleitungs-Geräts aus dem `Authorization`-
/// Kopf und schlägt das Gerät nach.
///
/// Der Zugang steht bewusst **nur** im Kopf und nie im Pfad: Pfade landen in
/// Zugriffsprotokollen, Kopfzeilen nicht.
fn tl_device(ctx: &ServerCtx, headers: &axum::http::HeaderMap) -> Option<crate::config::TlDevice> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default();
    crate::tablet::tl::authorize(&ctx.app_config_arc(), token)
}

/// Kern-Ereignisse für den LAN-Ansage-Slave eines badhub-Turniers (Paket
/// L3) — nur bei Quelle badhub und mit passender Turnier-UUID im Kopf.
async fn quelle_ereignisse_fuer_slave(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let schluessel = headers
        .get(crate::quelle::badhub::slave::KOPF_SCHLUESSEL)
        .and_then(|v| v.to_str().ok());
    let ab = q.get("ab").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    // Standby (Paket S2): mit `posten=1` zusätzlich die Posten.
    let mit_posten = q.get("posten").is_some_and(|v| v == "1");
    match crate::quelle::badhub::slave::fuer_slave(
        &ctx.app_config_arc(),
        schluessel,
        ab,
        mit_posten,
    ) {
        Ok(m) => ([(header::CACHE_CONTROL, "no-store")], Json(m)).into_response(),
        Err(code) => StatusCode::from_u16(code)
            .unwrap_or(StatusCode::NOT_FOUND)
            .into_response(),
    }
}

/// Die Turnierleitungs-Oberfläche.
///
/// Bewusst **ohne** Zugangsprüfung: Die Seite selbst enthält keine
/// Turnierdaten, sondern holt sie erst über die Schnittstelle — und die
/// prüft. Wer sie ohne Zugang öffnet, sieht nur den Hinweis, wie er einen
/// bekommt. Eine Prüfung hier brächte nichts und würde den Kopplungsablauf
/// (Adresse aufrufen, Zugang aus dem Fragment übernehmen) unmöglich machen.
async fn tl_page() -> impl IntoResponse {
    Html(assets::aktiv().koerper(Seite::Tl))
}

/// Der Anzeige-Zustand für die Turnierleitungs-Oberfläche.
/// Antwort-Header mit dem Panel-Profil des aufrufenden Geräts (Spec
/// tl-web-panelsystem, ADR 0025) — derselbe Name wie `X_TL_ACTIVE_PROFILE`
/// im Relay (`relay/src/main.rs`), damit `tl.html` LAN und Cloud identisch
/// lesen kann. Auf `/tl/api/state` gesetzt, auch bei 304 (Header werden
/// unabhängig vom gecachten Body immer gesendet).
const X_TL_ACTIVE_PROFILE: &str = "x-tl-active-profile";

async fn tl_state(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    let Some(device) = tl_device(&ctx, &headers) else {
        return (StatusCode::UNAUTHORIZED, "Kein gültiger Zugang.").into_response();
    };
    // „Es sieht jemand zu" — hält den Erkennungstakt am Laufen, auch wenn
    // gerade kein Push-Kanal offen ist (Seite im Poll-Fallback).
    ctx.tablet.note_tl_request(now_ms());
    // Antwort-Cache des Erkennungstakts (Spec tl-web-push): Der Takt baut
    // den Zustand einmal zentral pro Sekunde — die Anfragen aller Geräte
    // werden damit zu Cache-Reads statt je Anfrage Snapshot zu klonen und
    // zweimal zu serialisieren. Nur FRISCHE Einträge zählen (3 s: Takt 1 s
    // plus Luft) — ist der Cache kalt oder alt (Takt läuft nicht, z. B.
    // Übertragung gerade gestartet), rechnet der Handler wie eh und je
    // selbst. Der Cache ist Beschleuniger, nicht Wahrheit.
    let (etag, json) = match ctx.tablet.tl_state_cache() {
        Some(cache) if now_ms().saturating_sub(cache.gebaut_ms) <= 3_000 => {
            (cache.etag, cache.json)
        }
        _ => {
            // Dieselbe Revision wie im Cloud-Weg: Ein Gerät im Hallennetz
            // und eines aus dem Internet müssen mit derselben Zahl
            // denselben Stand meinen, sonst träfe die Altersprüfung am
            // Turnier-PC zufällige Entscheidungen.
            let state = crate::tablet::tl::build_state_with_rev(
                &ctx.tablet,
                &ctx.app_config_arc(),
                now_ms(),
            );
            // Die Prozess-Kennung gehört in den ETag: Nach einem Neustart
            // der App beginnt die Revision wieder bei 1, und ein Gerät mit
            // gemerkter Fassung „1" bekäme sonst „unverändert" auf einen
            // völlig anderen Turnierstand.
            let etag = format!("\"{}-{}\"", ctx.tablet.process_tag(), state.rev);
            (etag, serde_json::to_string(&state).unwrap_or_default())
        }
    };
    // Die Seite schickt ihre letzte Fassung mit. Hat sich nichts geändert,
    // spart „unverändert" den ganzen Stand — auf demselben Rechner, der
    // nebenher BTP und die Tablets bedient.
    let unveraendert = marke_bekannt(&headers, &etag);
    let mut response = if unveraendert {
        (StatusCode::NOT_MODIFIED, [(header::ETAG, etag.as_str())]).into_response()
    } else {
        (
            StatusCode::OK,
            [
                (header::ETAG, etag.as_str()),
                (header::CONTENT_TYPE, "application/json"),
            ],
            json,
        )
            .into_response()
    };
    // Frisch bei JEDER Antwort, auch bei 304 — konsistent mit dem
    // Cloud-Pfad (`relay::tl_state_route`). Leer (kein Profil gewählt) ist
    // ein gültiger, erlaubter Wert (Standardprofil); nur ein ungültiger
    // Header-Wert (sollte am gepflegten `profile_id` nie vorkommen) bleibt
    // ohne Header statt die Antwort scheitern zu lassen.
    if let Ok(value) = axum::http::HeaderValue::from_str(&device.profile_id) {
        response.headers_mut().insert(X_TL_ACTIVE_PROFILE, value);
    }
    response
}

/// Punktverlauf eines Matches für die TL-Oberfläche (AK-5) — on-demand,
/// nie Teil des Zustands-Pushes (Mobilfunk-Budget). Gleicher Zugang wie
/// `tl_state`; 404 heißt ehrlich „kein Verlauf" (Papier-Ergebnis).
async fn tl_timeline(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path(match_id): axum::extract::Path<i64>,
) -> impl IntoResponse {
    if tl_device(&ctx, &headers).is_none() {
        return (StatusCode::UNAUTHORIZED, "Kein gültiger Zugang.").into_response();
    }
    match ctx.tablet.timeline_store().timeline_json(match_id) {
        Some(json) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            json,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "Zu diesem Spiel liegt kein Punktverlauf vor.",
        )
            .into_response(),
    }
}

/// Abfrage-Teil des Zettel-Abrufs.
#[derive(serde::Deserialize, Default)]
pub(crate) struct SheetQuery {
    /// `1`, `true` oder `ja` schalten den Vorabzettel ein. Alles andere —
    /// auch Unsinn — bedeutet „wie bisher"; ein Tippfehler im Link darf
    /// keinen Fehler ergeben, sondern das gewohnte Blatt.
    #[serde(default)]
    vorab: Option<String>,
}

impl SheetQuery {
    pub(crate) fn modus(&self) -> crate::tablet::scoresheet::Modus {
        let an = matches!(
            self.vorab.as_deref().map(str::trim),
            Some("1" | "true" | "ja")
        );
        if an {
            crate::tablet::scoresheet::Modus::Vorab
        } else {
            crate::tablet::scoresheet::Modus::Normal
        }
    }
}

/// Schiedsrichterzettel als fertiges HTML (Spec
/// `schiedsrichterzettel-druck`, ADR 0039) — on-demand, nie Teil des
/// Zustands-Pushes: Er trägt Sanktionsdaten.
///
/// `{ids}` ist eine Komma-Liste (Stapeldruck). **Der Deckel greift vor
/// der Arbeit:** Mehr als `MAX_SHEETS_PER_DOC` Kennungen werden
/// abgewiesen, bevor je Kennung etwas zusammengesucht wird.
///
/// `?vorab=1` liefert den **Vorabzettel** für ein noch ausstehendes Spiel
/// (Spec `schiedsrichterzettel-autodruck`). Ohne den Parameter bleibt das
/// Verhalten unverändert — ein Spiel ohne Aufzeichnung ergibt weiterhin
/// 404.
async fn tl_scoresheet(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path(ids): axum::extract::Path<String>,
    axum::extract::Query(q): axum::extract::Query<SheetQuery>,
) -> impl IntoResponse {
    if tl_device(&ctx, &headers).is_none() {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::CACHE_CONTROL, "no-store")],
            "Kein gültiger Zugang.",
        )
            .into_response();
    }
    let Some(match_ids) = parse_sheet_ids(&ids) else {
        return (
            StatusCode::BAD_REQUEST,
            "Ungültige oder zu viele Spiel-Kennungen.",
        )
            .into_response();
    };
    // `no-store` wie am Relay-Gegenstück und wie bei `tl_state`: Der
    // Zettel trägt Namen UND Sanktionsmarker im Klartext. Der eingebettete
    // Server hört auf 0.0.0.0:8088, ist also im ganzen Turnier-WLAN
    // erreichbar — ohne den Header könnte der Platten-Cache eines
    // gemeinsam genutzten Tablets das Dokument über die Gültigkeit des
    // Zugangs hinaus vorhalten.
    let logo = crate::tablet::scoresheet::logo_data_uri(&ctx.app_config_arc().tournament_logo);
    match crate::tablet::scoresheet::html_fuer(&ctx.tablet, logo.as_deref(), q.modus(), &match_ids)
    {
        Some(html) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            html,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            [(header::CACHE_CONTROL, "no-store")],
            "Zu diesem Spiel liegt keine Aufzeichnung vor.",
        )
            .into_response(),
    }
}

/// Komma-Liste von Match-Kennungen aus dem Pfad.
///
/// `None` = abweisen. Der Deckel steht **hier**, vor jeder Arbeit je
/// Kennung — ein Stapel von 10.000 Kennungen soll nicht erst zehntausend
/// Store-Zugriffe kosten, bevor er auffällt.
pub(crate) fn parse_sheet_ids(roh: &str) -> Option<Vec<i64>> {
    let ids: Vec<i64> = roh
        .split(',')
        .map(|s| s.trim().parse::<i64>().ok())
        .collect::<Option<Vec<i64>>>()?;
    if ids.is_empty() || ids.len() > relay_proto::MAX_SHEETS_PER_DOC {
        return None;
    }
    if ids.iter().any(|&id| id <= 0) {
        return None;
    }
    Some(ids)
}

/// Sperrlisten und Einsätze **eines** Schiedsrichters (Spec
/// schiedsrichter-management) — bewusst on-demand und nie Teil des
/// Zustands-Pushes: Sperrlisten kodieren persönliche Beziehungen und
/// gehören nicht in den Stand, den jedes gekoppelte Gerät bekommt.
/// Gleicher Zugang wie `tl_state` (Geräte-Token).
async fn tl_official_detail(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
    axum::extract::Path(official_id): axum::extract::Path<i64>,
) -> impl IntoResponse {
    if tl_device(&ctx, &headers).is_none() {
        return (StatusCode::UNAUTHORIZED, "Kein gültiger Zugang.").into_response();
    }
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        crate::tablet::tl::official_detail_json(&ctx.tablet, official_id),
    )
        .into_response()
}

/// Höchstgröße des Rumpfs einer Suchanfrage (`{"q":…,"candidates":…}`).
const TL_SEARCH_BODY_MAX: usize = 1024;

/// Rumpf einer Suchanfrage.
#[derive(serde::Deserialize)]
struct TlSearchBody {
    #[serde(default)]
    q: String,
    #[serde(default)]
    candidates: bool,
}

/// Spielersuche über den ganzen Turnierbestand (Spec `tl-spielersuche`,
/// ADR 0081). Gleicher Zugang wie `tl_state`. Der Begriff wird nie
/// protokolliert; die Antwort ist nie cachebar.
async fn tl_search(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if tl_device(&ctx, &headers).is_none() {
        return (StatusCode::UNAUTHORIZED, "Kein gültiger Zugang.").into_response();
    }
    if body.len() > TL_SEARCH_BODY_MAX {
        return (StatusCode::PAYLOAD_TOO_LARGE, "Anfrage zu groß.").into_response();
    }
    let Ok(anfrage) = serde_json::from_slice::<TlSearchBody>(&body) else {
        return (StatusCode::BAD_REQUEST, "Ungültige Anfrage.").into_response();
    };
    let cfg = ctx.app_config_arc();
    let tablet = ctx.tablet.clone();
    // Abseits des Async-Takts rechnen — die Suche läuft über alle Spiele.
    let ergebnis = tokio::task::spawn_blocking(move || {
        crate::tablet::suche::search_json_begrenzt(
            &tablet,
            &cfg,
            &anfrage.q,
            anfrage.candidates,
            monitor::now_ms(),
        )
    })
    .await;
    match ergebnis {
        Ok(Ok(json)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            json,
        )
            .into_response(),
        Ok(Err(fehler @ crate::tablet::suche::SuchFehler::Belegt)) => {
            (StatusCode::TOO_MANY_REQUESTS, fehler.text()).into_response()
        }
        Ok(Err(fehler)) => (StatusCode::BAD_REQUEST, fehler.text()).into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "Suche fehlgeschlagen.").into_response(),
    }
}

/// Rumpf eines Kommandos: die Aktion plus die Vorgangskennung, mit der eine
/// Wiederholung als solche erkannt wird.
#[derive(serde::Deserialize)]
struct TlCommandBody {
    /// Fehlt sie, entfällt nur der Schutz gegen Doppelausführung — die
    /// Aktion selbst wird ganz normal bearbeitet und beantwortet. Ohne
    /// `default` liefe ein Rumpf ohne Kennung in eine Verarbeitungsfehler-
    /// Antwort, die kein reguläres Ergebnis wäre und die die Seite nicht
    /// auswerten könnte.
    #[serde(rename = "opId", default)]
    op_id: String,
    /// Der Stand, auf dem die Entscheidung beruhte. Ohne Angabe 0 — dann
    /// fehlt nur die Angabe im Protokoll, geprüft wird ohnehin fachlich.
    #[serde(rename = "viewRev", default)]
    view_rev: u64,
    action: relay_proto::TlAction,
}

/// Eine Aktion eines Turnierleitungs-Geräts.
async fn tl_command(
    State(ctx): State<Arc<ServerCtx>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<TlCommandBody>,
) -> impl IntoResponse {
    let Some(device) = tl_device(&ctx, &headers) else {
        return (StatusCode::UNAUTHORIZED, "Kein gültiger Zugang.").into_response();
    };
    Json(
        crate::tablet::tl::execute(
            &ctx,
            &device,
            &body.op_id,
            now_ms(),
            body.view_rev,
            body.action,
        )
        .await,
    )
    .into_response()
}

/// Validiert ein Endergebnis vom Tablet und schreibt es per `SENDUPDATE`
/// nach BTP. Von beiden Modi genutzt: vom LAN-`/result`-Handler und vom
/// Cloud-Relay-Client. Die Validierung ist zugleich die Sicherheits-
/// Mitigation des Cloud-Modus (Match-ID muss zum Court-Match passen,
/// Satzstand plausibel).
/// Ergebnis von [`derive_result`]: (bereinigte Sätze, `team1_won`,
/// BTP-`ScoreStatus`).
type DerivedResult = (Vec<(i64, i64)>, bool, i64);

/// Ist ein Satz `(a, b)` regulär zu Ende gespielt? Gegen das Zählformat
/// des Matches: erreicht bei `target` (2 Punkte Vorsprung) bzw. spätestens
/// beim `cap` (dort reicht 1 Punkt). Der Tablet-Weg erzwingt das
/// clientseitig; die manuelle Ergebnis-Eingabe der Turnierleitung
/// (`enter_result`) hat keinen solchen Zwang und braucht diese Prüfung,
/// damit ein noch LAUFENDER Satz nicht als gewonnener gewertet wird
/// (Plan-12a2-Review). Sinnvolle Defaults, falls das Format fehlt: 21/30.
pub(crate) fn set_is_complete(a: i64, b: i64, target: i64, cap: i64) -> bool {
    // Die Regel liegt in `relay-proto`, weil auch der Relay sie braucht
    // (Monitoransicht „Begegnung“, ADR 0109) — eine Fassung für beide.
    relay_proto::satz_ist_fertig(a, b, target, cap)
}

/// Ist dieses Spiel nach seinen Sätzen bereits **entschieden**?
///
/// Grundlage der Warnung „Spiel scheint fertig, aber kein Ergebnis" (Spec
/// `tl-warnung-fertiges-spiel`). Bewusst eine reine Funktion neben
/// [`set_is_complete`] und [`sets_fit_format`]: Dieselbe Zählweise, dieselben
/// Randfälle — und so einzeln gegen die Formate testbar, die im Turnierbetrieb
/// vorkommen (3×21/30, 3×15/21, 1×21, 5×11).
///
/// Entschieden heißt: Eine Seite hat die nötige **Satzmehrheit**
/// (`best_of / 2 + 1`) aus regulär zu Ende gespielten Sätzen. Zwei Fallen
/// stecken darin:
///
/// - **Der Geistersatz.** Das Tablet setzt den laufenden Satz beim Match-Ende
///   auf 0:0 und schickt ihn mit (siehe `handle_score`). Ein 0:0 ist kein
///   gespielter Satz und wird übersprungen — sonst gälte die Liste als
///   unvollständig und die Warnung käme nie.
/// - **Der unfertige Satz.** Steht ein angefangener Satz in der Liste (z. B.
///   15:3, 12:15, 8:6), ist das Spiel gerade NICHT entschieden — auch wenn
///   die ersten beiden Sätze eine Mehrheit ergäben. Genau dann läuft es ja
///   noch. Deshalb zählt nur, wer die Mehrheit hat, **bevor** ein unfertiger
///   Satz auftaucht.
///
/// Aufgabe, Kampflos und Disqualifikation sind ausdrücklich **kein** Fall
/// dieser Funktion: Dort bricht das Spiel mitten im Satz ab, und das Ergebnis
/// kommt über einen anderen Weg.
pub(crate) fn spiel_ist_entschieden(
    sets: &[(i64, i64)],
    scoring: &crate::btp::model::ScoringFormat,
) -> bool {
    // Die Regel liegt in `relay-proto` (siehe `set_is_complete`). Dort
    // stehen auch die Begründungen im Einzelnen: Ohne aufgelöste Zählweise
    // gilt nichts als entschieden, der Geistersatz 0:0 wird übersprungen,
    // ein angefangener Satz heißt „es wird gespielt“.
    relay_proto::spiel_entschieden(
        sets,
        scoring.best_of,
        scoring.target_score,
        scoring.cap_score,
    )
}

/// Prüft eine ganze Satzliste gegen die Zählweise des Matches.
///
/// **Eine** Quelle für beide Wege, auf denen ein Ergebnis hereinkommt: das
/// Zähltablett (`process_result`) und die Turnierleitung
/// (`build_manual_result_update`). Vorher hing sie nur am zweiten, weil der
/// Tablet-Weg „ohnehin clientseitig zählt" — für ein von Hand **getipptes**
/// Ergebnis gilt das aber nicht, und aus dem Betrieb kam ein 27:25 in einem
/// Turnier, das bis 15 mit Deckel 21 spielt (R5: geprüft wird am Host).
///
/// Nur für **regulär ausgespielte** Ergebnisse. Bei Aufgabe, Kampflos oder
/// Disqualifikation bricht das Spiel mitten im Satz ab; dann ist genau der
/// unfertige Stand das, was nach BTP gehört.
pub(crate) fn sets_fit_format(sets: &[(i64, i64)], target: i64, cap: i64) -> Result<(), String> {
    if let Some(&(a, b)) = sets
        .iter()
        .find(|&&(a, b)| !set_is_complete(a, b, target, cap))
    {
        return Err(format!(
            "Satz {a}:{b} ist nicht regulär zu Ende gespielt (bis {}, Deckel {}).",
            if target > 0 { target } else { 21 },
            if cap >= target { cap } else { 30 },
        ));
    }
    Ok(())
}

/// Prüft die Satzliste und die Sonderfälle (Kampflos/Aufgabe) und leitet
/// daraus Sieger (`team1_won`) und BTP-`ScoreStatus` ab. **Eine** Quelle
/// der Wahrheit für den Tablet-Ergebnisweg (`process_result`) UND die
/// Ergebnis-Eingabe aus der Turnierleitung (`enter_result`) — R5 gilt so
/// für beide identisch.
///
/// - `walkover` = Kampflos (`ScoreStatus 1`), Sätze werden verworfen.
/// - `retired` = Aufgabe (`ScoreStatus 2`), Sieger explizit.
/// - `disqualified` = Disqualifikation (`ScoreStatus 3`), Sieger (= Gegner)
///   explizit; bereits gespielte Sätze bleiben (kann mitten im Spiel fallen).
/// - sonst: regulär (`0`), Sieger aus der Satzmehrheit.
///
/// Rückgabe: (bereinigte Sätze, team1_won, score_status).
pub(crate) fn derive_result(
    mut sets: Vec<(i64, i64)>,
    walkover: bool,
    retired: bool,
    disqualified: bool,
    winner: Option<i64>,
) -> Result<DerivedResult, String> {
    // Die Sonderfälle schließen sich gegenseitig aus – mehr als einer gesetzt
    // ist ein Fehler (das Status-Mapping würde sonst still einen bevorzugen).
    if [walkover, retired, disqualified]
        .iter()
        .filter(|&&x| x)
        .count()
        > 1
    {
        return Err("Kampflos, Aufgabe und Disqualifikation schließen sich aus.".to_string());
    }
    if sets.len() > 9 {
        return Err("Ungültige Satzanzahl.".to_string());
    }
    if sets
        .iter()
        .any(|&(a, b)| !(0..=99).contains(&a) || !(0..=99).contains(&b))
    {
        return Err("Ungültiger Satzstand.".to_string());
    }
    let result = if walkover {
        sets.clear();
        match winner {
            Some(1) => (true, 1),
            Some(2) => (false, 1),
            _ => return Err("Kampflos ohne gültigen Sieger.".to_string()),
        }
    } else if retired {
        match winner {
            Some(1) => (true, 2),
            Some(2) => (false, 2),
            _ => return Err("Aufgabe ohne gültigen Sieger.".to_string()),
        }
    } else if disqualified {
        // Disqualifikation: der Gegner des Disqualifizierten gewinnt; bereits
        // gespielte Sätze bleiben erhalten (Status 3, kann mitten im Spiel sein).
        match winner {
            Some(1) => (true, 3),
            Some(2) => (false, 3),
            _ => return Err("Disqualifikation ohne gültigen Sieger.".to_string()),
        }
    } else {
        if sets.is_empty() {
            return Err("Ungültige Satzanzahl.".to_string());
        }
        let team1_sets = sets.iter().filter(|(a, b)| a > b).count();
        let team2_sets = sets.iter().filter(|(a, b)| b > a).count();
        if team1_sets == team2_sets {
            return Err("Unentschiedener Satzstand – kein Sieger ermittelbar.".to_string());
        }
        (team1_sets > team2_sets, 0)
    };
    Ok((sets, result.0, result.1))
}

/// Baut aus einem Match + den von der Turnierleitung eingegebenen Sätzen
/// den BTP-`MatchUpdate` für `enter_result` (Plan 12a2) — **rein &
/// testbar**, ohne Netz/State. Prüft: bereits gewertet, unvollständige
/// Paarung, R5 ([`derive_result`]) und Satz-Vollständigkeit
/// ([`set_is_complete`]). Steht das Spiel auf einem Feld (`court_id`), wird
/// es im selben Update freigegeben und die Spieler ausgecheckt;
/// `on_court_since` (Aufruf-Stempel) liefert die Spieldauer.
#[cfg(test)]
pub(crate) fn build_manual_result_update(
    m: &BtpMatch,
    sets: Vec<(i64, i64)>,
    on_court_since: Option<u64>,
    now: u64,
    officials: Option<(i64, i64)>,
) -> Result<proto::MatchUpdate, String> {
    build_manual_result_update_opt(m, sets, on_court_since, now, false, None, officials)
}

/// Wie [`build_manual_result_update`], aber mit ausdrücklicher
/// Überschreib-Erlaubnis.
///
/// Ohne sie bleibt „bereits gewertet" ein Riegel — versehentlich lässt sich
/// so kein Ergebnis ersetzen. Wer überschreiben will, muss es sagen, und der
/// Aufrufer muss vorher geprüft haben, dass es folgenlos möglich ist
/// (`tl::correction_blocker`).
pub(crate) fn build_manual_result_update_opt(
    m: &BtpMatch,
    sets: Vec<(i64, i64)>,
    on_court_since: Option<u64>,
    now: u64,
    overwrite: bool,
    shuttles: Option<u32>,
    officials: Option<(i64, i64)>,
) -> Result<proto::MatchUpdate, String> {
    if m.winner.is_some() && !overwrite {
        return Err("Dieses Spiel ist in BTP bereits gewertet.".to_string());
    }
    if m.team1.is_empty() || m.team2.is_empty() {
        return Err("Die Paarung steht noch nicht fest.".to_string());
    }
    let (sets, team1_won, score_status) = derive_result(sets, false, false, false, None)?;
    sets_fit_format(&sets, m.scoring.target_score, m.scoring.cap_score)?;
    let (free_court_id, player_ids, duration_mins, end_ts_ms) =
        manual_finish_fields(m, on_court_since, now);
    Ok(proto::MatchUpdate {
        btp_match_id: m.id,
        draw_id: m.draw_id,
        planning_id: m.planning_id,
        sets,
        team1_won,
        duration_mins,
        netto_mins: None,
        score_status,
        free_court_id,
        player_ids,
        end_ts_ms,
        officials,
        shuttles: ballzahl_fuer_write(true, shuttles, m.shuttles),
    })
}

/// Nettospielzeit eines Tablet-Ergebnisses in Minuten: vom ersten Punkt bis
/// zum Spielende, höchstens die Bruttozeit (`duration_mins`, 0 = unbekannt →
/// keine Klemme), plausibel wie überall. Kampflos und ohne ersten Punkt:
/// `None`.
pub(crate) fn netto_minuten(
    score_status: i64,
    first_point_ms: Option<u64>,
    end_ms: u64,
    duration_mins: i64,
) -> Option<i64> {
    if score_status == 1 {
        return None;
    }
    let netto = crate::tablet::match_times::plausible_duration_mins(first_point_ms?, end_ms)?;
    Some(if duration_mins > 0 {
        netto.min(duration_mins)
    } else {
        netto
    })
}

/// Die Ballzahl, die ein Ergebnis-Write nach BTP trägt (Spec
/// `tablet-ballzaehler`, ADR 0093).
///
/// Eine gemeldete Zahl gilt nur bei eingeschaltetem Zähler und im erlaubten
/// Bereich ([`relay_proto::MAX_SHUTTLES`]). Sonst trägt der Write den Wert,
/// den BTP schon hat — BTP liest ein fehlendes Element als 0 (Messung
/// 13.11.2026), ein Write ohne die Zahl löschte also eine von Hand
/// eingetragene. Eine zu große Zahl kippt nur die Zahl, nie das Ergebnis.
pub(crate) fn ballzahl_fuer_write(schalter: bool, gemeldet: Option<u32>, in_btp: i64) -> i64 {
    relay_proto::ballzahl_geprueft(gemeldet)
        .filter(|_| schalter)
        .map_or(in_btp, i64::from)
}

/// Feld-Abschlussfelder eines manuell (Turnierleitung) gewerteten Spiels:
/// steht es auf einem Feld, wird es freigegeben (`free_court_id`), die Spieler
/// werden ausgecheckt (`player_ids`) und die Spieldauer aus dem Aufruf-Stempel
/// berechnet. Ohne Feld bleibt alles leer. Geteilt von regulärem Eintrag und
/// Disqualifikation.
fn manual_finish_fields(
    m: &BtpMatch,
    on_court_since: Option<u64>,
    now: u64,
) -> (Option<i64>, Vec<i64>, i64, Option<u64>) {
    // Die Dauer hängt NICHT am Feld (Review 2026-08-16): auch ein bereits
    // freigegebenes Spiel trägt seine gemessene Bruttozeit (der Aufrufer
    // reicht sie aus dem Zeiten-Store herein). Nur Feldfreigabe,
    // Auschecken und Endzeit je Spieler brauchen ein Feld. Unplausible
    // Dauern (über Nacht geparkt) gelten als unbekannt.
    let dur = on_court_since
        .and_then(|since| crate::tablet::match_times::plausible_duration_mins(since, now))
        .unwrap_or(0);
    match m.court_id {
        Some(cid) => {
            let ids: Vec<i64> = m
                .team1
                .iter()
                .chain(m.team2.iter())
                .map(|p| p.id)
                .filter(|&id| id != 0)
                .collect();
            (Some(cid), ids, dur, Some(now))
        }
        None => (None, Vec::new(), dur, None),
    }
}

/// Baut den BTP-`MatchUpdate` für eine **Disqualifikation** aus der
/// Turnierleitung (P3, ScoreStatus 3): `loser_team` (1/2) wird disqualifiziert,
/// der Gegner gewinnt. Bereits gespielte `sets` bleiben erhalten — eine
/// Disqualifikation kann mitten im Spiel fallen, daher **keine**
/// Satz-Vollständigkeitsprüfung. Rein & testbar.
///
/// **Bewusst akzeptiertes Risiko (Change-Gate Punkt 5):** Der Teilstand wird
/// NICHT auf Scoring-Plausibilität geprüft (nur der 0..=99-Bereich + Satzanzahl
/// in `derive_result`). Ein von der Turnierleitung eingetippter Zwischenstand
/// geht so, wie er ist, nach BTP — die Verantwortung dafür liegt bei der
/// Turnierleitung (jede Satz-Regel-Prüfung würde den „mitten im Spiel"-Zweck
/// von P3 verhindern).
pub(crate) fn build_manual_dq_update(
    m: &BtpMatch,
    loser_team: i64,
    sets: Vec<(i64, i64)>,
    on_court_since: Option<u64>,
    now: u64,
    officials: Option<(i64, i64)>,
) -> Result<proto::MatchUpdate, String> {
    if m.winner.is_some() {
        return Err("Dieses Spiel ist in BTP bereits gewertet.".to_string());
    }
    if m.team1.is_empty() || m.team2.is_empty() {
        return Err("Die Paarung steht noch nicht fest.".to_string());
    }
    let winner = match loser_team {
        1 => 2,
        2 => 1,
        _ => return Err("Ungültiges disqualifiziertes Team (1 oder 2).".to_string()),
    };
    let (sets, team1_won, score_status) = derive_result(sets, false, false, true, Some(winner))?;
    let (free_court_id, player_ids, duration_mins, end_ts_ms) =
        manual_finish_fields(m, on_court_since, now);
    Ok(proto::MatchUpdate {
        btp_match_id: m.id,
        draw_id: m.draw_id,
        planning_id: m.planning_id,
        sets,
        team1_won,
        duration_mins,
        netto_mins: None,
        score_status,
        free_court_id,
        player_ids,
        end_ts_ms,
        officials,
        // Eine Disqualifikation trägt nie eine gezählte Zahl.
        shuttles: m.shuttles,
    })
}

/// Zeitfenster, in dem ein Wiederholungs-POST mit **identischem** bereits
/// geschriebenem Ergebnis als Bestätigung (statt Fehler) quittiert wird. 5 min:
/// großzügig über dem Client-Retry-Takt (5 s), deckt auch ein Tablet ab, das
/// nach längerem WLAN-Aussetzer denselben Stand erneut sendet. Ein langes
/// Fenster ist HIER sicher, weil `settled_ok` feldgenau vergleicht — eine echte
/// spätere Korrektur (TL-Reopen, andere Sätze) hat abweichende Felder und wird
/// deshalb NIE quittiert (fällt weiter auf Fehler), unabhängig vom TTL. Zudem
/// überschreibt jeder neue Write den Merker, sodass er stets den letzten Stand
/// trägt.
const RESULT_IDEMPOTENCY_TTL: u64 = 300_000;

/// Ist dieser Ergebnis-POST die **Wiederholung** eines bereits erfolgreich
/// nach BTP geschriebenen, **identischen** Ergebnisses? Nur dann darf
/// `process_result` mit `ok()` statt Fehler quittieren, obwohl das Feld
/// inzwischen geräumt oder neu belegt ist — sonst löschte das Tablet sein
/// `pendingResult` nie und wiederholte endlos (und ein zeitgleicher zweiter
/// POST auf ein noch belegtes Feld löste einen Doppel-Write aus).
///
/// **R5 (korrektheitskritisch — ein zu breites `ok()` = stiller
/// Ergebnisverlust):** Verglichen werden ausschließlich die **entscheidenden
/// Felder** `(sets, team1_won, score_status)` gegen den feldgenauen
/// „zuletzt-geschrieben"-Merker. Ein abweichender Payload (auch eine
/// sieger-gleiche Korrektur mit anderen Sätzen) ist eine veraltete oder falsche
/// Einreichung und liefert `false` → der Aufrufer gibt den originalen Fehler
/// zurück. Bewusst KEIN Snapshot-Sieger-Netz (das nur die Sieger-Seite prüfte
/// und Korrekturen fälschlich abwürgte — Review-BLOCKER).
fn settled_ok(ctx: &ServerCtx, body: &ResultBody, now: u64) -> bool {
    // Eingehendes Ergebnis ableiten — braucht das Match `m` NICHT. Die
    // Format-Prüfung (`sets_fit_format`, R5) ist hier bewusst nicht nötig:
    // Verglichen wird nur gegen den bereits VALIDIERT geschriebenen Stand.
    let raw_sets: Vec<(i64, i64)> = body.sets.iter().map(|s| (s.a, s.b)).collect();
    let Ok((sets, team1_won, score_status)) =
        derive_result(raw_sets, body.walkover, body.retired, false, body.winner)
    else {
        return false; // ungültiger Payload → keine Bestätigung
    };

    // Der „zuletzt-geschrieben"-Merker, gesetzt in `write_result_settled` VOR
    // `clear_court`. Liegt er im TTL und stimmen die drei entscheidenden Felder
    // überein → identischer Retry → quittieren. BEWUSST NUR dieser feldgenaue
    // Vergleich (kein Snapshot-Sieger-Netz): Ein fertig geschriebenes Match trägt
    // im BTP-Snapshot dauerhaft einen Sieger; ein reiner Sieger-Seiten-Vergleich
    // würde eine spätere TL-Ergebniskorrektur (Reopen, gleicher Sieger, ANDERE
    // Sätze) fälschlich als „erledigt" quittieren und still verwerfen
    // (Review-BLOCKER). Der feldgenaue Merker quittiert ausschließlich einen
    // wirklich identischen Wiederholungs-POST — eine Korrektur (abweichende
    // Sätze/Status) fällt weiter auf Fehler. Das großzügige TTL deckt auch ein
    // Tablet ab, das nach längerem Offline denselben Stand erneut sendet.
    ctx.tablet
        .direct_btp_write_since(body.match_id, now.saturating_sub(RESULT_IDEMPOTENCY_TTL))
        .is_some_and(|prev| {
            prev.sets == sets && prev.team1_won == team1_won && prev.score_status == score_status
        })
}

/// Text der Absage „überholt" — steht auch am Tablet.
const UEBERHOLT_TEXT: &str = "Für dieses Spiel steht in BTP schon ein Ergebnis.";

/// Die Absage für ein Ergebnis, dessen Spiel **nicht (mehr) auf dem Feld
/// liegt** (Spec tablet-stand-robust, Regel C; ADR 0085).
///
/// Ist das Spiel in BTP **beendet und hat einen Sieger**, ist das Ergebnis
/// des Tablets überholt: Es wird nie mehr gebraucht, und kein späterer Poll
/// kann das ändern. Das Tablet lässt den Auftrag dann los. In jedem anderen
/// Fall — BTP noch nicht geladen, Spiel ohne Ergebnis vom Feld genommen,
/// Spiel unbekannt — bleibt es bei der wiederholbaren Absage `sonst`: Dort
/// kann der nächste Poll die Lage noch auflösen, und ein Ergebnis darf nicht
/// verloren gehen, nur weil der Turnier-PC gerade wenig weiß.
///
/// R5 bleibt gewahrt: Dies ist kein Annahme-Weg. „Überholt" ist nie `ok`.
fn absage_fuer_altes_spiel(ctx: &ServerCtx, match_id: i64, sonst: &str) -> ResultResponse {
    let beendet = ctx
        .tablet
        .snapshot_match(match_id)
        .is_some_and(|m| m.status == MatchStatus::Finished && m.winner.is_some());
    if beendet {
        tracing::info!("Ergebnis vom Tablet für Match {match_id} ist überholt (BTP hat eines)");
        ResultResponse::ueberholt(UEBERHOLT_TEXT)
    } else {
        ResultResponse::err(sonst)
    }
}

pub(crate) async fn process_result(ctx: &ServerCtx, body: &ResultBody) -> ResultResponse {
    // Zeitquelle wie im ganzen Modul (Unix-ms), einmal für den
    // Idempotenz-Check ermittelt.
    let now = now_ms();
    let Some(m) = ctx.tablet.match_for_court(body.court_id) else {
        // Feld nach erfolgreichem Write geräumt: Bevor das ein Fehler wird,
        // prüfen, ob dies nur die WIEDERHOLUNG des bereits geschriebenen,
        // IDENTISCHEN Ergebnisses ist — dann quittieren (das Tablet löscht sein
        // `pendingResult`, der Retry stoppt). Ein abweichender Payload fällt
        // weiter auf den Fehler durch (R5, veraltete Einreichung).
        return if settled_ok(ctx, body, now) {
            ResultResponse::ok()
        } else {
            // Wiederholbar: Der Grund liegt am Zustand des Turnier-PCs (BTP
            // noch nicht geladen, Feld gerade geräumt), nicht am Ergebnis.
            // Der nächste Poll kann ihn auflösen — ein noch leerer Snapshot
            // darf kein fertiges Ergebnis wegwerfen.
            tracing::warn!(
                "Ergebnis vom Tablet abgelehnt: Feld {} führt kein Match \
                 (Tablet nennt Match {})",
                body.court_id,
                body.match_id
            );
            absage_fuer_altes_spiel(ctx, body.match_id, "Kein Match auf diesem Court.")
        };
    };
    if m.id != body.match_id {
        // Feld inzwischen mit einem anderen Match belegt: dieselbe
        // Idempotenz-Prüfung (identischer Alt-Retry → ok, sonst Fehler).
        return if settled_ok(ctx, body, now) {
            ResultResponse::ok()
        } else {
            // Ebenfalls zustandsabhängig und damit wiederholbar (siehe oben).
            tracing::warn!(
                "Ergebnis vom Tablet abgelehnt: Feld {} führt Match {}, das \
                 Tablet nennt Match {}",
                body.court_id,
                m.id,
                body.match_id
            );
            absage_fuer_altes_spiel(
                ctx,
                body.match_id,
                "Das Match auf dem Court hat inzwischen gewechselt.",
            )
        };
    }

    // „BTP nur lesen“: Ein anderes Programm führt BTP. Dauerhaft absagen,
    // VOR jedem Stempel — das Tablet zeigt den Grund und hört auf zu
    // wiederholen; ein Wiederholen könnte die Absage nie ändern.
    if crate::quelle::btp_nur_lesen(&ctx.config) {
        tracing::info!(
            "Ergebnis vom Tablet abgelehnt (Feld {}, Match {}): BTP nur lesen",
            body.court_id,
            m.id
        );
        return ResultResponse::dauerhaft(crate::quelle::NUR_LESEN_TEXT);
    }

    let raw_sets: Vec<(i64, i64)> = body.sets.iter().map(|s| (s.a, s.b)).collect();
    let (sets, team1_won, score_status) =
        match derive_result(raw_sets, body.walkover, body.retired, false, body.winner) {
            Ok(v) => v,
            Err(e) => {
                // Hängt allein am Payload ⇒ dauerhaft. Ein Tablet, das das
                // hundertmal wiederholt, kommt nie durch; es soll den Grund
                // zeigen, statt „wird wiederholt, bis es ankommt".
                tracing::warn!(
                    "Ergebnis vom Tablet abgelehnt (Feld {}, Match {}): {e}",
                    body.court_id,
                    m.id
                );
                return ResultResponse::dauerhaft(e);
            }
        };
    // Gegen die Zählweise des Matches prüfen — auch hier, nicht nur auf dem
    // Weg der Turnierleitung. Das Tablett zählt zwar selbst korrekt, aber es
    // hat auch eine Eingabe für getippte Endstände, und die kam bisher
    // ungeprüft durch: In einem Turnier bis 15 mit Deckel 21 ließ sich ein
    // 27:25 speichern. Nur bei regulär ausgespielten Ergebnissen — eine
    // Aufgabe bricht den Satz mitten drin ab.
    if score_status == 0 {
        if let Err(e) = sets_fit_format(&sets, m.scoring.target_score, m.scoring.cap_score) {
            // Wie oben: reine Payload-Prüfung, also dauerhaft.
            tracing::warn!(
                "Ergebnis vom Tablet abgelehnt (Feld {}, Match {}): {e} \
                 [Zählweise bis {}, Deckel {}]",
                body.court_id,
                m.id,
                m.scoring.target_score,
                m.scoring.cap_score
            );
            return ResultResponse::dauerhaft(e);
        }
    }
    // Spieldauer = Bruttozeit (Spec `spielzeiten-prognose`, E1): erste
    // Feldzuweisung → Ergebnis-Eingang, in ganzen Minuten wie beim
    // Original-BTS. Quelle ist der persistierte Zeiten-Store (überlebt
    // App-Neustart und Feldwechsel). Eine KORREKTUR rechnet mit dem
    // ursprünglichen Ende (E3-Stempel) statt mit „jetzt" — sonst
    // überschriebe sie eine korrekte Duration mit Stunden. Kampflos (E1)
    // bleibt 0, und jenseits der Plausibilitätsgrenze (über Nacht
    // geparktes Feld) gilt die Dauer als unbekannt.
    // Korrektur-Anker nur bei REGULÄREM Erst-Stempel (Review 2026-08-16,
    // Runde 3): Ein irrtümlicher Backend-/TL-Web-Stempel (regular=false)
    // darf dem echten Tablet-Ergebnis nicht sein altes Ende unterschieben —
    // sonst gingen Duration 0 und eine rückdatierte LastTimeOnCourt nach
    // BTP. Eine Korrektur eines ECHTEN Tablet-Endes rechnet weiter mit dem
    // Original (E3).
    let end_ms = ctx
        .tablet
        .match_times_store()
        .entry(m.id)
        .filter(|e| e.regular)
        .and_then(|e| e.finished_ms)
        .unwrap_or_else(now_ms);
    let duration_mins = if score_status == 1 {
        0
    } else {
        ctx.tablet
            .brutto_start_ms(m.id, Some(body.court_id))
            .and_then(|since| crate::tablet::match_times::plausible_duration_mins(since, end_ms))
            .unwrap_or(0)
    };
    // Nettozeit (badhub, Kern 0.17.0): erster Punkt bis Spielende, wie in der
    // Spielzeiten-Statistik auf die Bruttozeit geklemmt.
    let netto_mins = netto_minuten(
        score_status,
        ctx.tablet
            .match_times_store()
            .entry(m.id)
            .and_then(|e| e.first_point_ms),
        end_ms,
        duration_mins,
    );
    // Spielende stempeln (E3): genau einmal, beim ersten Host-Eingang —
    // eine spätere Korrektur ändert weder Zeit noch Einstufung. Regulär
    // (E11, Messwert für die Prognose) ist nur der ausgespielte Tablet-Weg
    // (ScoreStatus 0, kein Walkover/keine Aufgabe).
    ctx.tablet
        .match_times_store()
        .stamp_finished(m.id, score_status == 0, end_ms);
    // Spieler-BTP-IDs beider Teams — bekommen im selben Request das
    // Spielende (`LastTimeOnCourt` + `CheckedIn: false`).
    let player_ids: Vec<i64> = m
        .team1
        .iter()
        .chain(m.team2.iter())
        .map(|p| p.id)
        .filter(|&id| id != 0)
        .collect();
    let update = proto::MatchUpdate {
        btp_match_id: m.id,
        draw_id: m.draw_id,
        planning_id: m.planning_id,
        sets,
        team1_won,
        duration_mins,
        netto_mins,
        score_status,
        // Ergebnis + Feldfreigabe in EINEM Request: Courts-Block gibt das
        // Feld frei, das Match BEHÄLT seine CourtID (Turnier-Doku „wo
        // wurde gespielt"). Der frühere separate Freigabe-Request mit
        // „nacktem" Match-Knoten konnte das Ergebnis wieder entwerten.
        free_court_id: Some(body.court_id),
        player_ids,
        end_ts_ms: Some(end_ms),
        officials: ctx.tablet.officials_for_result(m.id),
        // Kampflos zählt niemand Bälle; sonst gilt die Zahl des Tablets,
        // wenn der Zähler an ist und sie im Bereich liegt (R5).
        shuttles: ballzahl_fuer_write(
            ctx.app_config_arc().shuttle_counter && score_status != 1,
            body.shuttles,
            m.shuttles,
        ),
    };
    if body.shuttles.is_some_and(|n| n > relay_proto::MAX_SHUTTLES) {
        tracing::warn!(
            "Ballzahl vom Tablet außerhalb des Bereichs verworfen (Match {}, Feld-ID {})",
            m.id,
            body.court_id
        );
    }

    // Log-Label: Das Tablet liefert sein courtLabel nicht auf jedem Pfad
    // (Turnier-Log 19.07.: 7× „Feld 38 ('')") — dann den Feldnamen aus
    // dem Snapshot nachschlagen, damit die Zeile lesbar bleibt.
    let court_label = if body.court_label.is_empty() {
        ctx.tablet
            .court_name_map()
            .remove(&body.court_id)
            .unwrap_or_else(|| "?".to_string())
    } else {
        body.court_label.clone()
    };
    tracing::info!(
        "Ergebnis vom Tablet: Feld {} ('{}'), Match {}, Sätze {:?} – schreibe nach BTP",
        body.court_id,
        court_label,
        m.id,
        update.sets
    );
    // Nachschub-Eintrag löschen und Schreibzeit vermerken erledigt
    // `write_result_settled` — hier bleibt nur, was diesen Weg ausmacht.
    match write_result_settled(&ctx.config, &ctx.tablet, &update).await {
        Ok(()) => {
            ctx.tablet.clear_court(body.court_id);
            // Ab jetzt läuft das Nachzügler-Fenster: Der Abgleich von Verlauf
            // und Zettel reist über den WebSocket und kann hinter diesem
            // Ergebnis ankommen (Spec tablet-stand-robust, Regel D).
            ctx.tablet.merke_beendet(body.court_id, m.id);
            tracing::info!("BTP-Schreiben OK: Match {} (Feld freigegeben)", m.id);
            // Nach einer Aufgabe NUR dann einen Walkover-Vorschlag für die
            // restlichen Spiele der Disziplin hinterlegen, wenn das Tablet das
            // ausdrücklich gewählt hat (echte Verletzung → `cascade_walkover`).
            // Ohne das Flag zählt nur dieses eine Spiel als Aufgabe. Bei einem
            // echten Kampflos (score_status=1) ebenfalls nicht – das ist bereits
            // die finale Wertung dieses Spiels.
            if body.retired && body.cascade_walkover {
                register_walkover_proposal(ctx, &m, team1_won);
            }
            // Punktverlauf abschließen (AK-13): keine weiteren Rallies,
            // Aufgabe gekennzeichnet. Ohne aufgezeichneten Verlauf
            // (Papier, Walkover) entsteht bewusst kein Eintrag.
            ctx.tablet.timeline_store().finalize(m.id, body.retired);
            // Und der Zettel (ADR 0037) — eigener Store, eigener
            // Abschluss, weil ein Match Ereignisse ohne Punktverlauf
            // haben kann.
            ctx.tablet.sheet_store().finalize(m.id, body.retired);
            ResultResponse::ok()
        }
        Err(e) if !crate::quelle::nachschub_moeglich(&ctx.config) => {
            // Quelle badhub (Paket L2): Schreiben folgt mit L3. Klar
            // ablehnen statt einzureihen — ein Nachschub käme nie an. Die
            // Ablehnung ist wiederholbar: Das Tablet behält das Ergebnis.
            tracing::warn!("Ergebnis vom Tablet nicht übernommen (Match {}): {e}", m.id);
            ResultResponse::err(e)
        }
        Err(e) => {
            // Nachschub-Queue (A5): Der Sync-Loop schiebt den Write nach,
            // sobald BTP wieder antwortet. Bezugszeitpunkt = Spielende
            // (steuert das 5-Minuten-Fenster des Spieler-Checkouts beim
            // Nachschub).
            ctx.tablet.queue_btp_retry(update.clone(), end_ms);
            tracing::warn!(
                "BTP-Schreiben fehlgeschlagen (Match {}): {e} — in Nachschub-Queue eingereiht",
                m.id
            );
            // **Eingereiht heißt angenommen.** Die Queue liegt auf der Platte
            // und übersteht auch einen Absturz; das Ergebnis ist damit sicherer
            // aufgehoben als im Tablet. Meldeten wir hier „abgelehnt", bliebe
            // das Tablet an einem Ergebnis kleben, das der Turnier-PC längst
            // verwahrt — genau das Bild vom Feldtest 22.08.2026: Punkte liefen
            // weiter, nur abschließen ging nicht.
            ResultResponse::ok()
        }
    }
}

/// Hinterlegt nach einer Aufgabe einen Walkover-Vorschlag für die
/// restlichen Spiele der aufgebenden Mannschaft – aber nur, wenn es in
/// derselben Disziplin überhaupt noch wertbare Spiele gibt.
fn register_walkover_proposal(ctx: &ServerCtx, m: &BtpMatch, team1_won: bool) {
    // Die aufgebende Mannschaft ist der Verlierer der Begegnung.
    let (entry_id, retired_players) = if team1_won {
        (m.entry2_id, &m.team2)
    } else {
        (m.entry1_id, &m.team1)
    };
    if entry_id == 0 {
        return; // Mannschaft nicht eindeutig auflösbar
    }
    if ctx.tablet.walkover_candidates(entry_id).is_empty() {
        return; // keine weiteren Spiele – kein Vorschlag nötig
    }
    let retired_team = retired_players
        .iter()
        .map(|p| p.name.clone())
        .collect::<Vec<_>>()
        .join(" / ");
    tracing::info!(
        "Aufgabe Entry {entry_id} ({retired_team}, {}) – Walkover-Vorschlag hinterlegt",
        m.draw_name
    );
    ctx.tablet
        .add_walkover_proposal(crate::tablet::state::WalkoverProposal {
            id: entry_id.to_string(),
            entry_id,
            retired_team,
            draw_name: m.draw_name.clone(),
            created_at_ms: now_ms(),
        });
}

/// Aktuelle Unix-Zeit in Millisekunden.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// Schreibwege gehen seit Paket L2 über die Weichen in `crate::quelle` (BTP:
// unverändert `quelle::btp`; badhub: Schreibsperre bis L3). Die alten Namen
// bleiben hier, damit die Aufrufer unverändert bleiben.
pub(crate) use crate::quelle::{
    write_courts_to_btp, write_highlight_to_btp, write_officials_to_btp, write_result_settled,
    write_result_to_btp,
};

// ─────────────────────────────── WebSocket ────────────────────────────────

/// A2 / ADR 0017 (Reconnect-Wahrheit): Ist der Server im OWNERSHIP-Modus? Dann
/// berechnet er die Autorität (Slot-Halter gewinnt) und das Tablet folgt
/// `authoritative`. Im Legacy-Modus (`reconnect_legacy_rev = true`) liefert er
/// `ownership_active = false`, worauf das Tablet die bestehende rev-Logik nutzt
/// — das hält den Laufzeit-Rollback sauber (das Tablet befolgt `authoritative`
/// eben NICHT blind, siehe ADR 0017). Reine Funktion → unit-testbar.
pub(crate) fn ownership_active(config: &AppConfig) -> bool {
    !config.reconnect_legacy_rev
}

/// Baut die Match-Kurzinfo fürs Tablet. BTP liefert das Spielsystem nicht
/// zuverlässig – Standard ist Best-of-3 bis 21 (Badminton-Normalfall).
pub(crate) fn match_brief(
    m: &BtpMatch,
    scorekeeper: Vec<String>,
    scorekeeper_assigned: bool,
    display: &crate::config::DisplayConfig,
    finalized: bool,
    officials: (Vec<String>, Vec<String>),
) -> MatchBrief {
    let team = |players: &[crate::btp::model::BtpPlayer], base: i64| {
        players
            .iter()
            .enumerate()
            .map(|(i, p)| PlayerBrief {
                id: base + i as i64,
                name: p.name.clone(),
                nationality: p.nationality.clone(),
                club: p.club.clone(),
            })
            .collect()
    };
    MatchBrief {
        match_id: m.id,
        team_a: team(&m.team1, 1),
        team_b: team(&m.team2, 11),
        event_label: format!("{} {}", m.draw_name, m.round_name)
            .trim()
            .to_string(),
        best_of_sets: m.scoring.best_of,
        target_score: m.scoring.target_score,
        cap_score: m.scoring.cap_score,
        interval_at: m.scoring.interval_at,
        discipline: m.discipline.as_str().to_string(),
        class_label: m.class_label.clone(),
        match_number: m.match_num,
        scorekeeper,
        scorekeeper_assigned,
        show_club_names: display.show_club_names,
        show_club_logos: display.show_club_logos,
        finalized,
        sr_names: officials.0,
        ar_names: officials.1,
        // Dieser Host deutet `teams_corrected` (ADR 0067) → das Tablet darf
        // „Mannschaften tauschen" anbieten.
        teams_correction: true,
        // Diese drei setzt der Aufrufer aus der Config
        // ([`brief_aus_config`]) — ohne ihn meldet der Brief keine Fähigkeit.
        feld_check: false,
        shuttle_counter: false,
        injury_guide_secs: 0,
        seed_a: m.team1_seed.clone(),
        seed_b: m.team2_seed.clone(),
    }
}

/// Die Config-abhängigen Felder eines Briefs setzen — **eine** Stelle für den
/// LAN-Weg ([`push_match`]) und den Cloud-Weg (`relay_client::push_court`),
/// damit beide dem Tablet dasselbe anbieten (R3).
///
/// Die Richtzeit ist zugleich die Fähigkeitsmeldung „Host kennt die
/// Behandlungs-Darstellung" (ADR 0095) und deshalb immer > 0. Sie gehört
/// bewusst **nicht** zum Cloud-Push-Schlüssel: Eine Änderung im Setup wirkt
/// ab der nächsten Zuweisung, statt ein laufendes Spiel neu zuzuweisen.
pub(crate) fn brief_aus_config(brief: &mut MatchBrief, cfg: &crate::config::AppConfig) {
    brief.feld_check = cfg.meetingpoint.enabled && cfg.meetingpoint.field_check_enabled;
    brief.shuttle_counter = cfg.shuttle_counter;
    brief.injury_guide_secs = cfg.richtzeit_s();
}

async fn ws_upgrade(ws: WebSocketUpgrade, State(ctx): State<Arc<ServerCtx>>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, ctx))
}

/// Query der Monitor-Nudge-WS: optionale CourtID. Fehlt sie, abonniert der
/// Client Nudges ALLER Felder (Feld-Übersicht `overview.html`); ist sie
/// gesetzt, nur die dieses Felds (Court-Monitor `monitor.html`).
#[derive(serde::Deserialize)]
struct MonitorWsQuery {
    court: Option<i64>,
}

/// Upgrade der Court-Monitor-Nudge-WS (A1, ADR 0016). Kein `identify`-
/// Handshake nötig: eine Anzeige liest nur, der Court steht im Query.
async fn monitor_ws_upgrade(
    ws: WebSocketUpgrade,
    State(ctx): State<Arc<ServerCtx>>,
    Query(q): Query<MonitorWsQuery>,
) -> impl IntoResponse {
    let court = q.court;
    ws.on_upgrade(move |socket| monitor_socket(socket, ctx, court))
}

/// Eine Court-Monitor-Nudge-Verbindung (A1, ADR 0016). Der Server schickt
/// hier nur winzige „Feld X geändert, seq N"-Signale; die Anzeige holt den
/// Vollstand daraufhin über ihre bestehende Poll-Route. So bleibt der
/// Poll-Endpunkt die **einzige** Datenquelle (ein Renderpfad, kein Flackern).
///
/// Angestoßen wird alles, was eine Anzeige verändert: Satzstand, Meldungen,
/// Räumung — **und seit v0.9.238 die Match-Zuweisung** (Spec
/// monitor-livestand-push, S3). Letztere ist BTP-Snapshot-getrieben statt
/// ein einzelner State-Aufruf; `set_snapshot` vergleicht dafür die Belegung
/// je Feld mit der des Vorgänger-Stands und weckt nur die Abweichungen.
/// Damit deckt der Poll-Fallback keine Latenz mehr ab, die der Nudge nicht
/// schon einholt.
async fn monitor_socket(mut socket: WebSocket, ctx: Arc<ServerCtx>, court: Option<i64>) {
    // Kanal hier anlegen und das Sende-Ende dem State reichen (wie im Relay),
    // damit wir es am Verbindungsende per `unsubscribe_monitor` gezielt wieder
    // austragen können.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    // Fan-out-Deckel (A1, ADR 0016): über `MAX_MONITOR_SUBS` lehnt der State
    // das Abo ab — die Verbindung sauber schließen, die Anzeige bedient sich
    // dann aus ihrem 250-ms-Poll-Fallback (kein stiller Hänger, kein DoS).
    if !ctx.tablet.subscribe_monitor(court, &tx) {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    // Herzschlag alle 10 s (Spec monitor-livestand-push, S6): ein WS-Ping
    // hält die Leitung wach, ein **sichtbares** Text-Frame `{"hb":…}` sagt
    // der Anzeige, dass ihr Kanal lebt.
    //
    // Beides zusammen, weil der Ping für JavaScript unsichtbar ist: Eine
    // Anzeige konnte bisher „Kanal lebt" nicht von „es passiert gerade
    // nichts" unterscheiden — in einer ruhigen Halle sah ein toter Socket
    // genauso aus wie eine Pause zwischen zwei Ballwechseln. Solange der
    // Fallback-Poll viermal je Sekunde lief, fiel das nicht auf; mit dem
    // langsameren Takt aus dieser Etappe schon.
    let mut ping = tokio::time::interval(Duration::from_millis(relay_proto::MONITOR_HEARTBEAT_MS));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            nudge = rx.recv() => {
                match nudge {
                    Some(json) => {
                        if socket.send(Message::Text(Utf8Bytes::from(json))).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = socket.recv() => {
                // Die Anzeige sendet nichts Fachliches; wir lesen nur, um
                // Close/Fehler (tote Verbindung) zu bemerken.
                match incoming {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
                // Sichtbarer Herzschlag für die Anzeige (S6). Ohne
                // `court`-Feld, damit eine Seite aus einem älteren Stand ihn
                // folgenlos verwirft.
                let hb = relay_proto::monitor_heartbeat_frame(monitor::now_ms());
                if socket.send(Message::Text(Utf8Bytes::from(hb))).await.is_err() {
                    break;
                }
            }
        }
    }
    // Verbindungsende: Abo explizit austragen (nicht nur lazy beim nächsten
    // Nudge) — sonst hielte ein stiller Court tote Sender beliebig lange.
    ctx.tablet.unsubscribe_monitor(court, &tx);
}

/// TL-Push-Kanal (Spec tl-web-push): reine Anstöße `{"rev":n}` an die
/// Turnierleitungs-Seite — die Daten holt sie über `/tl/api/state`
/// (eine Wahrheit für Auth/ETag/Profile-Header, Muster ADR 0016).
async fn tl_ws_upgrade(
    ws: WebSocketUpgrade,
    State(ctx): State<Arc<ServerCtx>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| tl_ws_socket(socket, ctx))
}

/// Erste Nachricht des Clients auf `/tl-ws`: der Zugang.
#[derive(serde::Deserialize)]
struct TlWsAuth {
    #[serde(default)]
    token: String,
}

async fn tl_ws_socket(mut socket: WebSocket, ctx: Arc<ServerCtx>) {
    // In-Band-Auth: Die erste Nachricht muss binnen 10 s `{"token":…}`
    // sein. Vor erfolgreicher Prüfung sendet der Server NICHTS — auch
    // keinen Ablehnungsgrund. Warum in-band: Browser-WebSockets können
    // keine Header setzen, und der Zugang gehört nie in eine URL (Pfade
    // landen in Zugriffsprotokollen — dieselbe Regel wie bei den
    // HTTP-Routen, siehe `tl_device`).
    let erste = tokio::time::timeout(Duration::from_secs(10), socket.recv()).await;
    let token = match erste {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<TlWsAuth>(&text)
            .map(|a| a.token)
            .unwrap_or_default(),
        _ => String::new(),
    };
    if token.is_empty() || crate::tablet::tl::authorize(&ctx.app_config_arc(), &token).is_none() {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    // Fan-out-Deckel wie beim Monitor-Nudge: Über der Grenze sauber
    // schließen, die Seite bedient sich aus ihrem Poll-Fallback.
    if !ctx.tablet.subscribe_tl(&tx) {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    // Den aktuellen Stand sofort melden: Eine Revision, die während des
    // Verbindens durchrutschte, läge sonst bis zum 30-s-Fallback-Poll.
    if let Some(cache) = ctx.tablet.tl_state_cache() {
        let _ = tx.send(format!("{{\"rev\":{}}}", cache.rev));
    }
    let mut ping = tokio::time::interval(Duration::from_secs(15));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            nudge = rx.recv() => {
                match nudge {
                    Some(json) => {
                        if socket.send(Message::Text(Utf8Bytes::from(json))).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            incoming = socket.recv() => {
                // Nach der Auth sendet die Seite nichts Fachliches; wir
                // lesen nur, um Close/Fehler zu bemerken.
                match incoming {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }
    ctx.tablet.unsubscribe_tl(&tx);
}

/// Sendet eine `ServerMsg` über den Tablet-Socket.
async fn send_msg(socket: &mut WebSocket, msg: &ServerMsg) {
    if let Ok(json) = serde_json::to_string(msg) {
        let _ = socket.send(Message::Text(Utf8Bytes::from(json))).await;
    }
}

/// Eine Tablet-Verbindung: empfängt identify/score_update/alert, pusht alle
/// 2 s das aktuell von BTP zugewiesene Match. Pro Court schiedst genau ein
/// Tablet aktiv – ein zweites Gerät kann den Court übernehmen.
async fn handle_socket(mut socket: WebSocket, ctx: Arc<ServerCtx>) {
    // Feld-Identität dieser Verbindung: die CourtID, sobald sich das Tablet
    // per `identify` gebunden hat.
    let mut court: Option<i64> = None;
    // Zuletzt ans Tablet gemeldete (Match-ID, finalized). Sentinel
    // `Some((i64::MIN, false))` = „in dieser Verbindung noch nichts gesendet",
    // damit der ERSTE push_match immer feuert – auch ein `MatchCleared`, wenn
    // das Feld leer ist. Sonst behielte ein nach Inaktivität neu verbundenes
    // Tablet sein altes (längst entferntes) Match, weil `None == None` (kein
    // Match) den Dedup auslöste. `finalized` im Schlüssel, weil der Übergang
    // OnCourt→Finished die matchId nicht ändert, das Tablet aber erreichen muss.
    let mut last_match: Option<(i64, bool, String)> = Some((i64::MIN, false, String::new()));
    // Token der Court-Übernahme: `Some`, wenn dieses Tablet aktiv schiedst.
    let mut my_token: Option<u64> = None;
    let mut superseded = false;
    // Persistente Geräte-Kennung des Tablets (aus identify/take_over) —
    // leer bei alten Tablet-Seiten. Für die Reconnect-Erkennung.
    let mut my_device = String::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(2));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Fernbefehl-Wächter (Spec `tablet-version-abgleich`). Beim Verbinden
    // gesetzt: Diese Seite ist gerade frisch geladen, also auf dem Stand, den
    // der Server ausliefert — ein vorher gegebener Befehl gilt für sie nicht
    // mehr. Je WebSocket, denn „verbunden" heißt hier „Seite frisch geladen".
    let mut reload_wacht = crate::tablet::state::ReloadWacht::beim_verbinden(&ctx.tablet);
    // Hat DIESE Verbindung dem Tablet die offene Rücknahme seines Rufs nach
    // der Turnierleitung schon gesagt? Je WebSocket, damit ein neu
    // verbundenes Tablet sie noch einmal hört — der Ruf lebt am Tablet und
    // käme sonst mit dem nächsten `alert` zurück.
    let mut ruf_ruecknahme_gesagt = false;
    // Zeitpunkt der letzten empfangenen Nachricht (jede Art, inkl. App-Ping
    // und Protokoll-Pong). Bricht der Router weg, liefert der Browser oft
    // KEIN Close – die TCP-Verbindung bleibt serverseitig minutenlang als
    // „offen" hängen und hält das Feld belegt, sodass das zurückkehrende
    // Tablet beim Reconnect „belegt" zu hören bekommt. Erkennt der Server
    // nach STALE_AFTER kein Lebenszeichen mehr, schließt er die Verbindung
    // selbst → das Feld wird frei und kann sofort neu belegt werden.
    let mut last_seen = std::time::Instant::now();
    // 10 s, BEWUSST KÜRZER als der Tablet-Watchdog (15 s): Bricht der Router
    // weg, gibt der Server das Feld schon nach 10 s frei – also bevor das
    // Tablet (frühestens nach 15 s Stille) sich neu meldet. So ist das Feld
    // beim Reconnect bereits frei, das „Feld belegt"-Overlay erscheint gar
    // nicht erst und das Tablet belegt direkt selbst neu. Auf einer gesunden
    // Verbindung trifft der Browser den Protokoll-Ping alle ~2 s mit Pong →
    // last_seen bleibt frisch, 10 s lösen also keinen Fehlschluss aus. Ein
    // seltener Fehlschluss unter Last wäre harmlos: das Tablet verbindet sich
    // sofort neu (Stand ist persistiert und wird re-gepusht).
    const STALE_AFTER: Duration = Duration::from_secs(10);

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                last_seen = std::time::Instant::now();
                match msg {
                    Message::Text(text) => {
                        match serde_json::from_str::<TabletMsg>(text.as_str()) {
                            Ok(TabletMsg::Identify { court_id, device_id, .. }) => {
                                court = Some(court_id);
                                last_match = None;
                                my_device = device_id;
                                // Reconnect-Erkennung: Hält DIESES Gerät das Feld
                                // bereits (tote Vorgänger-Session nach Netz-Abriss),
                                // darf es nahtlos neu claimen — kein „Feld belegt"-
                                // Overlay für das eigene Gerät. Fremde Geräte sehen
                                // weiterhin den Übernehmen-Dialog.
                                let occupied = ctx.tablet.court_occupied(court_id)
                                    && !ctx.tablet.court_held_by_device(court_id, &my_device);
                                if occupied {
                                    tracing::info!("Feld {court_id} belegt – Tablet wartet auf Übernahme");
                                    send_msg(&mut socket, &ServerMsg::CourtOccupied).await;
                                } else {
                                    // A2 / ADR 0017: Den Slot-Halter VOR dem
                                    // Reclaim festhalten — nach `claim_court` sind
                                    // wir selbst der Halter, die Konfliktregel
                                    // braucht aber den Zustand von vorher.
                                    let owner_before = ctx.tablet.court_owner(court_id);
                                    let token = ctx.tablet.claim_court(court_id, &my_device);
                                    my_token = Some(token);
                                    ctx.tablet.attach_tablet(court_id);
                                    tracing::info!("Tablet verbunden für Feld {court_id}");
                                    // Gespeicherten Spielstand auch beim normalen
                                    // Verbinden wiederherstellen (nicht nur bei
                                    // Übernahme): so startet ein neu verbundenes
                                    // ODER Ersatz-Tablet nach einem Crash nicht bei
                                    // 0:0. Das Tablet behält den Stand nur, wenn die
                                    // matchId zum gleich gepushten Match passt
                                    // (tablet.html), sonst überschreibt push_match.
                                    if let Some(state) = ctx.tablet.court_state(court_id) {
                                        // A2 / ADR 0017: Autorität bestimmen. Der
                                        // Legacy-Schalter wird bei JEDER Entscheidung
                                        // frisch aus der config.json gelesen
                                        // (Laufzeit-Rollback). Er steuert AUSSCHLIESSLICH
                                        // `ownership_active`: ist er gesetzt, meldet der
                                        // Server `ownership_active=false` und das Tablet
                                        // nutzt weiter die rev-Logik (statt `authoritative`
                                        // blind zu befolgen — sonst öffnete „Legacy" den
                                        // Reconnect-Bug wieder). `authoritative` selbst ist
                                        // NUR noch die reine Konfliktentscheidung.
                                        let cfg = ctx.app_config();
                                        let ownership = ownership_active(&cfg);
                                        // A2 / ADR 0017, Regel b: Ist das Match des
                                        // Felds in BTP finalisiert (per Hand fertig),
                                        // tritt der Rückkehrer zurück → StandDown
                                        // (überbügelt das Hand-Ergebnis nicht). Der
                                        // Merker wird vom Sync-Loop aus dem BTP-Status
                                        // gesetzt (`recently_finalized`).
                                        let finalized =
                                            ctx.tablet.recently_finalized(court_id).is_some();
                                        let authoritative = matches!(
                                            reconnect_decision(&my_device, owner_before, finalized),
                                            ReconnectDecision::KeepLocal
                                        );
                                        send_msg(
                                            &mut socket,
                                            &ServerMsg::StateRestore {
                                                state,
                                                ownership_active: ownership,
                                                authoritative,
                                                owner_epoch: token,
                                                owner_device: my_device.clone(),
                                            },
                                        )
                                        .await;
                                    }
                                    push_match(court_id, &ctx, &mut socket, &mut last_match).await;
                                }
                            }
                            Ok(TabletMsg::TakeOver { device_id }) => {
                                if let (Some(c), None, false) = (court, my_token, superseded) {
                                    if !device_id.is_empty() {
                                        my_device = device_id;
                                    }
                                    let token = ctx.tablet.claim_court(c, &my_device);
                                    my_token = Some(token);
                                    ctx.tablet.attach_tablet(c);
                                    last_match = None;
                                    tracing::info!("Tablet übernimmt Feld {c}");
                                    if let Some(state) = ctx.tablet.court_state(c) {
                                        // A2 / ADR 0017: Eine BEWUSSTE Übernahme
                                        // adoptiert den laufenden Stand des Felds —
                                        // das übernehmende Gerät hat keine eigene
                                        // „lokale Wahrheit", die es verteidigen
                                        // müsste. Daher authoritative=false
                                        // (adoptieren). Im Legacy-Modus meldet
                                        // `ownership_active=false`, dann ignoriert das
                                        // Tablet `authoritative` und entscheidet per
                                        // rev — Laufzeit-Rollback.
                                        let cfg = ctx.app_config();
                                        send_msg(
                                            &mut socket,
                                            &ServerMsg::StateRestore {
                                                state,
                                                ownership_active: ownership_active(&cfg),
                                                authoritative: false,
                                                owner_epoch: token,
                                                owner_device: my_device.clone(),
                                            },
                                        )
                                        .await;
                                    }
                                    push_match(c, &ctx, &mut socket, &mut last_match).await;
                                }
                            }
                            // Score/Alert/StateSync nur vom AKTUELLEN Halter des
                            // Felds annehmen (is_court_active), nicht von jeder
                            // Session mit irgendeinem Token: Nach einem Reconnect-
                            // Reclaim lebt die abgelöste Session evtl. noch kurz
                            // weiter (Ticker erkennt das erst nach bis zu 2 s) —
                            // ihre nachlaufenden Frames würden sonst den Cache/
                            // Liveticker wieder mit dem ALTEN Stand füllen.
                            Ok(TabletMsg::ScoreUpdate { score_a, score_b, sets_history, match_id, play_started }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    if ctx.tablet.is_court_active(c, t) {
                                        handle_score(c, score_a, score_b, &sets_history, match_id, play_started, &ctx).await;
                                    }
                                }
                            }
                            Ok(TabletMsg::Battery { percent, charging }) => {
                                if let Some(c) = court {
                                    ctx.tablet.record_battery(c, percent, charging);
                                }
                            }
                            Ok(TabletMsg::Alert { injury, official }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    if ctx.tablet.is_court_active(c, t)
                                        && ctx.tablet.record_alert(c, injury, official)
                                    {
                                        // Das Tablet meldet einen Ruf, den die
                                        // Turnierleitung schon zurückgenommen
                                        // hat (es weiß davon noch nichts) —
                                        // gleich sagen statt auf den Takt
                                        // warten.
                                        send_msg(&mut socket, &ServerMsg::OfficialCallCleared)
                                            .await;
                                        ruf_ruecknahme_gesagt = true;
                                    }
                                }
                            }
                            Ok(TabletMsg::StateSync { state }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    if ctx.tablet.is_court_active(c, t) {
                                        // Stale-Filter (A4): State eines ALTEN Matches
                                        // (Tablet hing nach Doze/Reconnect noch im
                                        // vorigen Spiel) nicht in den Cache übernehmen.
                                        let stale = relay_proto::state_sync_match_id(&state)
                                            .zip(ctx.tablet.match_for_court(c))
                                            .is_some_and(|(sm, m)| sm != m.id);
                                        if stale {
                                            tracing::info!(
                                                "State von Feld {c} verworfen: Tablet-State \
                                                 trägt ein anderes Match als das Feld"
                                            );
                                        } else {
                                            ctx.tablet.set_court_state(c, state);
                                        }
                                    }
                                }
                            }
                            Ok(TabletMsg::Ping) => {
                                // Lebenszeichen → sofort Pong zurück, damit das
                                // Tablet eine tote Verbindung erkennen kann.
                                send_msg(
                                    &mut socket,
                                    // Die eigene Version reist im Lebenszeichen mit
                                    // (Spec tablet-version-abgleich) — daran erkennt
                                    // die Seite, dass sie veraltet ist.
                                    &ServerMsg::Pong {
                                        marke: assets::aktiv().marke().to_string(),
                                    },
                                )
                                .await;
                            }
                            // Punktverlauf (ADR 0014): nur vom aktiven Halter
                            // und nur fürs aktuelle Court-Match (HM-03-Filter,
                            // AK-3/AK-11) — sonst könnte ein nach Doze im alten
                            // Spiel hängendes Tablet fremde Verläufe beschreiben.
                            Ok(TabletMsg::Rally { match_id, set, n, winner, score_a, score_b }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    if ctx.tablet.is_court_active(c, t)
                                        && ctx.tablet.match_for_court(c).is_some_and(|m| m.id == match_id)
                                    {
                                        ctx.tablet.timeline_store().apply_rally(
                                            match_id, set, n, &winner, score_a, score_b,
                                        );
                                    }
                                }
                            }
                            Ok(TabletMsg::RallySync { match_id, timeline }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    // Komplette Abgleiche gelten auch noch kurz
                                    // nach dem Spielende (Regel D der Spec
                                    // tablet-stand-robust) — das entscheidet
                                    // `verlauf_sync_annehmen`.
                                    if ctx.tablet.is_court_active(c, t) {
                                        ctx.tablet.verlauf_sync_annehmen(c, match_id, timeline);
                                    }
                                }
                            }
                            // Zettel-Ereignisse (ADR 0037): **derselbe**
                            // Filter wie beim Punktverlauf (S-R4) — nur
                            // vom aktiven Halter, nur fürs aktuelle
                            // Court-Match. Karten sind Sanktionsdaten;
                            // ein im alten Spiel hängendes Tablet darf
                            // sie erst recht nicht fremden Matches
                            // anhängen.
                            Ok(TabletMsg::MatchEvent { match_id, event }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    if ctx.tablet.is_court_active(c, t)
                                        && ctx.tablet.match_for_court(c).is_some_and(|m| m.id == match_id)
                                    {
                                        ctx.tablet.sheet_store().apply_event(match_id, event);
                                    }
                                }
                            }
                            Ok(TabletMsg::MatchEventSync { match_id, events }) => {
                                if let (Some(c), Some(t)) = (court, my_token) {
                                    if ctx.tablet.is_court_active(c, t) {
                                        ctx.tablet.ereignis_sync_annehmen(c, match_id, events);
                                    }
                                }
                            }
                            Err(_) => {}
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            _ = ticker.tick() => {
                // Tote Verbindung (Router weg, kein Close vom Browser) erkennen
                // und schließen, damit das Feld nicht dauerhaft belegt bleibt.
                if last_seen.elapsed() > STALE_AFTER {
                    tracing::info!(
                        "Tablet-Verbindung still seit >{}s – schließe (Feld {court:?})",
                        STALE_AFTER.as_secs()
                    );
                    break;
                }
                // Protokoll-Ping: hält die Leitung wach und lässt auch ältere
                // Tablets (ohne App-Ping) durch ihr Pong als „lebend" gelten;
                // schlägt das Senden fehl, ist die Verbindung tot → Schluss.
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
                // Fernbefehl aus der Turnierleitung? Bewusst **vor** der
                // Zuweisung und ohne Rücksicht auf ein laufendes Spiel: Es ist
                // ein ausdrücklicher Befehl, und der Stand überlebt das
                // Neuladen (localStorage + Server).
                if reload_wacht.faellig(&ctx.tablet) {
                    tracing::info!("Feld {court:?}: Tablet lädt auf Befehl neu");
                    send_msg(
                        &mut socket,
                        &ServerMsg::Reload {
                            marke: assets::aktiv().marke().to_string(),
                        },
                    )
                    .await;
                }
                if let (Some(c), Some(token)) = (court, my_token) {
                    if ctx.tablet.is_court_active(c, token) {
                        // Die Turnierleitung hat den Ruf dieses Felds
                        // zurückgenommen: dem Tablet einmal sagen. Der Merker
                        // fällt, sobald es „kein Ruf" zurückmeldet — bis dahin
                        // bleibt es bei diesem einen Mal je Verbindung.
                        let offen = ctx.tablet.ruf_ruecknahme_offen(c);
                        if offen && !ruf_ruecknahme_gesagt {
                            send_msg(&mut socket, &ServerMsg::OfficialCallCleared).await;
                        }
                        ruf_ruecknahme_gesagt = offen;
                        push_match(c, &ctx, &mut socket, &mut last_match).await;
                    } else {
                        my_token = None;
                        superseded = true;
                        tracing::info!("Tablet für Feld {c} wurde abgelöst");
                        send_msg(&mut socket, &ServerMsg::SessionSuperseded).await;
                    }
                }
            }
        }
    }

    // Aufräumen: nur das noch aktive Tablet gibt das Feld frei.
    if let (Some(c), Some(token)) = (court, my_token) {
        if ctx.tablet.is_court_active(c, token) {
            ctx.tablet.detach_tablet(c);
            ctx.tablet.release_court(c, token);
            tracing::info!("Tablet getrennt für Feld {c}");
        }
    }
}

/// Fingerabdruck der Besetzung für den Push-Schlüssel: Ändert sich
/// Schiedsrichter oder Aufschlagrichter, ändert sich der Schlüssel — nur so
/// erreicht eine Zuweisung mitten im Spiel das Tablet.
pub(crate) fn officials_key(officials: &(Vec<String>, Vec<String>)) -> String {
    format!("{}|{}", officials.0.join("/"), officials.1.join("/"))
}

/// Sendet `match_assigned`/`match_cleared`, sobald sich das Match des
/// Felds (per CourtID) gegenüber dem zuletzt gemeldeten Stand geändert hat.
async fn push_match(
    court_id: i64,
    ctx: &ServerCtx,
    socket: &mut WebSocket,
    last: &mut Option<(i64, bool, String)>,
) {
    // A2 / ADR 0017, Regel b: Ein gerade in BTP finalisiertes Match liefert
    // `match_for_court` nicht mehr (Status Finished ≠ OnCourt), das Tablet trägt
    // aber noch dessen matchId. Solange der kurzlebige Merker steht, schicken
    // wir das finalisierte Match mit `finalized:true` weiter (Rücktritt statt
    // bloßer `MatchCleared`), damit das Tablet das Hand-Ergebnis nicht
    // überbügelt. R2 gewahrt: die Wahrheit bleibt BTP, wir spiegeln nur den
    // Finished-Status.
    let current = ctx.tablet.match_for_court(court_id);
    let (effective, finalized) = match current {
        Some(m) => (Some(m), false),
        None => match ctx.tablet.recently_finalized(court_id) {
            Some(mid) => (ctx.tablet.snapshot_match(mid), true),
            None => (None, false),
        },
    };
    // `finalized` nur echt, wenn wir das Match auch nachreichen können.
    let finalized = finalized && effective.is_some();
    // Zustands-Schlüssel inkl. `finalized` UND Besetzung: Der Übergang
    // OnCourt→Finished ändert die matchId nicht, muss das Tablet aber
    // erreichen — und ebenso wenig ändert sie sich, wenn die Turnierleitung
    // mitten im Spiel einen Schiedsrichter einteilt. Ohne die Besetzung im
    // Schlüssel bliebe das Tablet beim Stand der Zuweisung stehen.
    let key = effective.as_ref().map(|m| {
        (
            m.id,
            finalized,
            officials_key(&ctx.tablet.match_officials(m)),
        )
    });
    if key == *last {
        return;
    }
    *last = key;
    let msg = match &effective {
        Some(m) => {
            tracing::info!(
                "Feld {court_id}: Match {} ans Tablet zugewiesen (finalized={finalized})",
                m.id
            );
            ServerMsg::MatchAssigned {
                // Die Sätze, die der Host selbst kennt (Regel A der Spec
                // tablet-stand-robust). Ein finalisiertes Spiel liegt nicht
                // mehr auf dem Feld → leer.
                host_sets: ctx.tablet.host_sets(
                    court_id,
                    m.id,
                    !ownership_active(&ctx.app_config_arc()),
                ),
                match_brief: {
                    let (sk, ska) = ctx.tablet.scorekeeper_display(court_id);
                    let cfg = ctx.app_config_arc();
                    let mut brief = match_brief(
                        m,
                        sk,
                        ska,
                        &cfg.display,
                        finalized,
                        ctx.tablet.match_officials(m),
                    );
                    brief_aus_config(&mut brief, &cfg);
                    brief
                },
            }
        }
        None => {
            tracing::info!("Feld {court_id}: Match-Zuweisung aufgehoben");
            ServerMsg::MatchCleared
        }
    };
    if let Ok(json) = serde_json::to_string(&msg) {
        let _ = socket.send(Message::Text(Utf8Bytes::from(json))).await;
    }
}

/// Entscheiden die bereits abgeschlossenen Sätze das Match schon? (Ein Team hat
/// die Mehrheit der Best-of-N-Sätze gewonnen.) Damit unterscheiden wir einen
/// 0:0-„Geistersatz" NACH Spielende von einem echten neuen Satz zwischen zwei
/// Sätzen – ohne dafür ein separates `finished`-Signal zu brauchen (das im
/// Cloud-Pfad nicht vorliegt). Funktioniert in LAN- und Cloud-Modus identisch.
fn match_decided(best_of: i64, completed: &[(i64, i64)]) -> bool {
    let need = best_of / 2 + 1;
    let (mut a, mut b) = (0, 0);
    for &(sa, sb) in completed {
        if sa > sb {
            a += 1;
        } else if sb > sa {
            b += 1;
        }
    }
    a >= need || b >= need
}

/// Verarbeitet einen Live-Punktestand vom Tablet: merken + an den
/// Liveticker pushen. Von LAN-Server und Cloud-Relay-Client genutzt.
pub(crate) async fn handle_score(
    court_id: i64,
    score_a: i64,
    score_b: i64,
    history: &[SetAb],
    match_id: i64,
    play_started: bool,
    ctx: &ServerCtx,
) {
    // A2 / ADR 0017, Regel b (Finalisiert-Gate): Ein Score fürs bereits in BTP
    // finalisierte Match dieses Felds wird verworfen — das per Hand eingegebene
    // Ergebnis darf nicht überbügelt werden. Steht VOR dem Match-Lookup, weil
    // ein finalisiertes Match nicht mehr OnCourt ist (`match_for_court` läge
    // `None`) und der Merker die matchId trägt. matchId 0 (alte Tablet-Seite)
    // kann nicht zugeordnet werden → läuft wie bisher weiter. Das Gate ERGÄNZT
    // den Stale-Filter; R5 bleibt (`process_result` validiert weiter).
    if match_id != 0 && ctx.tablet.is_match_finalized(court_id, match_id) {
        tracing::info!(
            "Score von Feld {court_id} verworfen: Match {match_id} ist in BTP finalisiert"
        );
        return;
    }
    let Some(m) = ctx.tablet.match_for_court(court_id) else {
        return;
    };
    // Stale-Filter (A4, Turnier-Befund HM-03): Nennt das Tablet ein
    // Match (≠ 0) und das Feld hat inzwischen ein ANDERES, ist der Score
    // ein Nachzügler des alten Spiels — verwerfen statt den frisch
    // geleerten Stand des neuen Spiels zu überschreiben. matchId 0 =
    // alte Tablet-Seite → Verhalten wie bisher.
    if match_id != 0 && m.id != match_id {
        tracing::info!(
            "Score von Feld {court_id} verworfen: Tablet zählt Match {match_id}, \
             Feld hat Match {}",
            m.id
        );
        return;
    }
    if history.len() > 9 {
        return; // unplausibel viele Sätze – Nachricht verwerfen
    }
    // Vollständige Satzliste: abgeschlossene Sätze + laufender Satz.
    // Den laufenden 0:0-Satz NUR dann weglassen, wenn er ein „Geistersatz"
    // NACH Spielende ist – d. h. die abgeschlossenen Sätze entscheiden das
    // Match bereits (das Tablet setzt currentSet beim Match-Ende auf 0:0).
    // ZWISCHEN den Sätzen (Match noch offen) MUSS der 0:0-Satz erhalten
    // bleiben, sonst klebt der Court-Monitor nach der Satzpause am alten
    // Satzstand, bis der erste Punkt fällt. Erster Satz (history leer): bleibt.
    let mut sets: Vec<(i64, i64)> = history.iter().map(|s| (s.a, s.b)).collect();
    let ghost_after_finish =
        score_a == 0 && score_b == 0 && match_decided(m.scoring.best_of, &sets);
    if !ghost_after_finish {
        sets.push((score_a, score_b));
    }
    ctx.tablet.record_score(court_id, m.id, sets.clone());
    // Nettostart (Spec `spielzeiten-prognose`, E2/ADR 0027): Die Nettozeit
    // beginnt mit dem ersten Aufschlag. Den meldet das Tablet mit
    // `play_started` („Spiel beginnt" getippt, Einspielzeit vorbei); wer
    // den Knopf nicht tippt oder eine alte Tablet-Seite hat, bekommt den
    // ersten beim Host eingehenden Stand > 0 als Ersatz — dann zählt der
    // erste Ballwechsel nicht mit. Host-seitig gestempelt, eine Uhr für
    // LAN, Cloud und Zähltafel. Steht hinter Finalisiert-Gate und
    // Stale-Filter: ein verworfener Score stempelt nicht. Ein Undo zurück
    // auf 0:0 löscht den Stempel bewusst nicht (der Aufschlag ist erfolgt).
    // `match_id != 0`: Legacy-Scores alter Tablet-Seiten passieren beide
    // Gates ungeprüft — ein Nachzügler des Vorspiels dürfte sonst dem
    // neuen Feld-Match den Nettostart stempeln (Review 2026-08-16, F2).
    // Solche Seiten liefern dann eben keinen Netto-Messwert.
    if match_id != 0 && (play_started || sets.iter().any(|&(a, b)| a > 0 || b > 0)) {
        ctx.tablet
            .match_times_store()
            .stamp_first_point(m.id, now_ms());
    }

    let mut live = m;
    live.sets = sets;
    let update = Update::Single(build_tupdate(
        &live,
        ctx.next_rid(),
        ctx.config.tournament_uuid_kanonisch(),
    ));
    // Einstellen statt warten: Der Push läuft hinter der Verbindung, je
    // Feld serialisiert und gebündelt (siehe `ScorePushQueue`). Vorher
    // hing hier die Tablet-WebSocket bis zu 15 s an einem lahmen badhub —
    // und wurde dabei vom eigenen Server als tot geschlossen, samt
    // Freigabe des Felds.
    ctx.queue_score_push(court_id, live.id, update);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ohne Timer bleibt der Übersichts-Umschlag byte-gleich; mit Timer
    /// kommt genau ein Schlüssel `turnierTimer` dazu.
    #[test]
    fn turnier_timer_umschlag_leer_ohne_timer() {
        assert_eq!(turnier_timer_umschlag(None), "");
        let t = relay_proto::TurnierTimerView {
            minutes: 5,
            title: None,
            paused: true,
            ends_at_ms: None,
            rest_s: Some(61),
        };
        assert_eq!(
            turnier_timer_umschlag(Some(&t)),
            r#","turnierTimer":{"minutes":5,"paused":true,"restS":61}"#
        );
    }

    #[test]
    fn netto_minuten_erster_punkt_bis_ende_auf_brutto_geklemmt() {
        let min = 60_000u64;
        // 30 min brutto, erster Punkt 6 min nach dem Aufruf → 24 min netto
        assert_eq!(netto_minuten(0, Some(6 * min), 30 * min, 30), Some(24));
        // erster Punkt vor dem Aufruf-Stempel (Score kam vor dem Sync): auf brutto geklemmt
        assert_eq!(netto_minuten(0, Some(0), 40 * min, 30), Some(30));
        // brutto unbekannt (0): keine Klemme
        assert_eq!(netto_minuten(2, Some(0), 12 * min, 0), Some(12));
        // kampflos oder ohne ersten Punkt: unbekannt
        assert_eq!(netto_minuten(1, Some(0), 5 * min, 5), None);
        assert_eq!(netto_minuten(0, None, 5 * min, 5), None);
    }
    use crate::btp::model::{BtpPlayer, BtpSnapshot, Discipline, MatchResult, ScoringFormat};
    use crate::btp::wire;
    use crate::btp::xml::{self, Node, Value};
    use crate::config::BtpConfig;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // ─────────────────── Adressbildung des HTTPS-Zugangs ───────────────────

    /// Beim Standard-Port darf **kein** `:443` in der Adresse stehen — genau
    /// dafür wurde er gewählt: `https://192.168.1.50` lässt sich diktieren,
    /// `https://192.168.1.50:443` nicht.
    #[test]
    fn standard_port_erscheint_nicht_in_der_adresse() {
        assert_eq!(mit_port("192.168.1.50", 443), "192.168.1.50");
        assert_eq!(mit_port("bts-light.local", 443), "bts-light.local");
    }

    /// Jeder andere Port muss dagegen dranstehen — sonst zeigte die Adresse
    /// nach einem Rückfall auf 8443 ins Leere.
    #[test]
    fn abweichender_port_steht_in_der_adresse() {
        assert_eq!(mit_port("192.168.1.50", 8443), "192.168.1.50:8443");
        assert_eq!(mit_port("192.168.1.50", 9443), "192.168.1.50:9443");
    }

    /// Ohne laufenden TLS-Server meldet der Zustand `0` — die Oberfläche
    /// bietet dann gar keine verschlüsselte Adresse an, statt eine falsche.
    #[test]
    fn ohne_tls_server_ist_der_gemeldete_port_null() {
        assert_eq!(tls_port_aktiv(), 0);
    }

    // ───────────────────────── Test-Helfer (BTP-Ergebnis-Pfad) ──────────────

    /// Antwort-Frame im BTP-Format: Action{ID=REPLY, Result=1, [extra]}.
    fn mock_reply(extra: Vec<Node>) -> Vec<u8> {
        let mut c = vec![Node::string("ID", "REPLY"), Node::integer("Result", 1)];
        c.extend(extra);
        wire::encode_message(&xml::encode(&[Node::group("Action", c)]))
    }

    /// Mock-BTP: LOGIN → Session, SENDUPDATE → aufzeichnen + bestätigen.
    /// Liefert Port und den Aufzeichnungs-Puffer der SENDUPDATE-Requests.
    async fn spawn_mock_btp() -> (u16, Arc<Mutex<Vec<Vec<Node>>>>) {
        let recorded: Arc<Mutex<Vec<Vec<Node>>>> = Arc::new(Mutex::new(Vec::new()));
        let rec = recorded.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut header = [0u8; 4];
                if sock.read_exact(&mut header).await.is_err() {
                    continue;
                }
                let len = i32::from_be_bytes(header) as usize;
                let mut payload = vec![0u8; len];
                if sock.read_exact(&mut payload).await.is_err() {
                    continue;
                }
                let mut full = header.to_vec();
                full.extend_from_slice(&payload);
                let nodes = proto::decode_response(&full).unwrap();
                let action = xml::find(&nodes, "Action").unwrap();
                let id = xml::find(action.children(), "ID")
                    .and_then(Node::value)
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if id == "LOGIN" {
                    sock.write_all(&mock_reply(vec![Node::string("Unicode", "SESSION")]))
                        .await
                        .unwrap();
                } else {
                    rec.lock().unwrap().push(nodes.clone());
                    sock.write_all(&mock_reply(vec![])).await.unwrap();
                }
            }
        });
        (port, recorded)
    }

    fn player(n: &str) -> BtpPlayer {
        BtpPlayer {
            // Stabile Pseudo-PlayerID aus dem Namen — für die
            // Players-Block-Assertions (Spielende je Spieler).
            id: n.bytes().map(|b| b as i64).sum::<i64>().max(1),
            name: n.to_string(),
            first: String::new(),
            last: n.to_string(),
            member_id: None,
            nationality: None,
            club: None,
        }
    }

    /// Match id=42 auf Court 101 (OnCourt), zwei Einzel-Spieler.
    fn match_on_court() -> BtpMatch {
        BtpMatch {
            event_name: String::new(),
            display_order: None,
            highlight: 0,
            shuttles: 0,
            from1: None,
            from2: None,
            id: 42,
            draw_id: 7,
            planning_id: 1001,
            draw_name: "HE".into(),
            discipline: Discipline::MensSingles,
            class_label: String::new(),
            round_name: "G1".into(),
            match_num: Some(1),
            planned_time: None,
            team1: vec![player("A")],
            team2: vec![player("B")],
            entry1_id: 0,
            entry2_id: 0,
            court: Some("1".into()),
            court_id: Some(101),
            location_id: None,
            sets: vec![],
            winner: None,
            result: MatchResult::Normal,
            status: MatchStatus::OnCourt,
            finished_at: None,
            pause_ms: None,
            preparation_call_ts: None,
            preparation_hall: None,
            preparation_call_rank: None,
            official1_id: None,
            official2_id: None,
            scoring: ScoringFormat::default(),
            team1_seed: None,
            team2_seed: None,
        }
    }

    #[test]
    fn match_brief_carries_club_and_display_flags() {
        let mut m = match_on_court();
        m.team1 = vec![BtpPlayer {
            club: Some("SC Musterstadt".into()),
            ..player("A")
        }];
        // Flags eingeschaltet → landen im Brief; der Verein reist am Spieler mit.
        let on = crate::config::DisplayConfig {
            show_club_names: true,
            show_club_logos: true,
        };
        let brief = match_brief(&m, Vec::new(), false, &on, false, (Vec::new(), Vec::new()));
        assert!(brief.show_club_names);
        assert!(brief.show_club_logos);
        assert!(!brief.finalized);
        assert_eq!(brief.team_a[0].club.as_deref(), Some("SC Musterstadt"));
        // Standard (aus) → Flags aus, Verein reist trotzdem mit (Tablet blendet
        // ihn dann nur nicht ein).
        let brief_off = match_brief(
            &m,
            Vec::new(),
            false,
            &crate::config::DisplayConfig::default(),
            false,
            (Vec::new(), Vec::new()),
        );
        assert!(!brief_off.show_club_names);
        assert!(!brief_off.show_club_logos);
        assert_eq!(brief_off.team_a[0].club.as_deref(), Some("SC Musterstadt"));
    }

    /// ServerCtx mit Match 42 auf Court 101; BTP zeigt auf 127.0.0.1:`port`.
    /// Für Ablehnungs-Tests genügt ein toter Port (es kommt nie zum Schreiben).
    /// Wie [`make_ctx`], aber mit einer bestimmten Zählweise am Match — für
    /// die Prüfung getippter Ergebnisse gegen Ziel und Deckel.
    fn make_ctx_scoring(port: u16, scoring: ScoringFormat) -> ServerCtx {
        let mut m = match_on_court();
        m.scoring = scoring;
        make_ctx_with(port, m)
    }

    /// Spec setzplaetze-anzeigen: Die LAN-Vorbereitungsliste trägt den
    /// Setzplatz unter `team1_seed`/`team2_seed` (ungesetzt = null).
    #[tokio::test]
    async fn vorbereitungsliste_traegt_die_setzung() {
        let mut m = match_on_court();
        m.status = MatchStatus::Scheduled;
        m.court = None;
        m.court_id = None;
        m.team2_seed = Some("1".into());
        let ctx = Arc::new(make_ctx_with(1, m));
        let resp = info_preparation_state(State(ctx), Query(DeviceHeartbeat::default()))
            .await
            .into_response();
        let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let c = &v["candidates"][0];
        assert_eq!(c["match_id"], serde_json::json!(42), "Fixture: {v}");
        assert!(c["team1_seed"].is_null());
        assert_eq!(c["team2_seed"], serde_json::json!("1"));
    }

    /// `?auto=1` schaltet die Erst-Ansage zu (Spec `ansage-im-browser`, E2);
    /// ohne den Parameter — so fragt ein LAN-Ansage-Slave — bleibt sie
    /// draußen, und ein unerwarteter Wert lässt die Abfrage nicht scheitern.
    #[test]
    fn announce_jobs_query_auto_nur_bei_1_oder_true() {
        let lies = |q: &str| {
            let uri: axum::http::Uri = format!("/info/announce/jobs{q}").parse().unwrap();
            Query::<AnnounceJobsQuery>::try_from_uri(&uri).unwrap().0
        };
        assert!(!lies("?hall=A&since=5").mit_auto());
        assert!(lies("?hall=A&since=5&auto=1").mit_auto());
        assert!(lies("?auto=true").mit_auto());
        assert!(!lies("?auto=0").mit_auto());
        assert!(!lies("?auto=ja").mit_auto());
        assert_eq!(lies("?hall=Halle%20B&since=7&auto=1").since, 7);
    }

    fn make_ctx(port: u16) -> ServerCtx {
        make_ctx_with(port, match_on_court())
    }

    // ───── Monitoransicht „Begegnung“ (Spec punktspiel-monitoransicht) ─────

    async fn begegnung_stand(
        ctx: &Arc<ServerCtx>,
        headers: axum::http::HeaderMap,
    ) -> (StatusCode, Option<String>, serde_json::Value) {
        let r = info_begegnung_state(
            State(ctx.clone()),
            Query(DeviceHeartbeat::default()),
            Query(PositionQuery::default()),
            headers,
        )
        .await;
        let status = r.status();
        let marke = r
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let bytes = axum::body::to_bytes(r.into_body(), 64 * 1024)
            .await
            .unwrap();
        (
            status,
            marke,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    /// Bei einem Turnier (Quelle BTP) ist die Ansicht inaktiv — die Seite
    /// zeigt ihren Hinweis. Dieselbe Marke ergibt 304.
    #[tokio::test]
    async fn begegnung_state_ist_ohne_punktspiel_inaktiv_und_kennt_die_marke() {
        let ctx = Arc::new(make_ctx(0));
        let (status, marke, j) = begegnung_stand(&ctx, axum::http::HeaderMap::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(j["aktiv"], serde_json::json!(false));
        assert_eq!(j["spiele"], serde_json::json!([]));
        let marke = marke.expect("ETag gesetzt");
        let mut h = axum::http::HeaderMap::new();
        h.insert(header::IF_NONE_MATCH, marke.parse().unwrap());
        let (status, _, _) = begegnung_stand(&ctx, h).await;
        assert_eq!(status, StatusCode::NOT_MODIFIED);
    }

    /// Hallenspieltag (ADR 0110): Stand-Route aller Begegnungen und die
    /// Adressprüfung der Seiten.
    #[tokio::test]
    async fn spieltag_routen_im_lan() {
        let ctx = Arc::new(make_ctx(0));
        let r = info_spieltag_state(
            State(ctx.clone()),
            Query(DeviceHeartbeat::default()),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(r.into_body(), 64 * 1024)
            .await
            .unwrap();
        let j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            j["aktiv"],
            serde_json::json!(false),
            "ohne Punktspiel inaktiv"
        );
        assert_eq!(
            info_begegnung_nr_page(Path("2".into())).await.status(),
            StatusCode::OK
        );
        assert_eq!(
            info_begegnung_nr_page(Path("0".into())).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            info_spieltag_paar_page(Path("1,2".into())).await.status(),
            StatusCode::OK
        );
        assert_eq!(
            info_spieltag_paar_page(Path("1,2,3".into())).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            info_spieltag_paar_page(Path("x".into())).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    /// Die Anzeige aller Begegnungen mischt den Tablet-Stand je Match-ID.
    #[test]
    fn spieltag_anzeige_im_lan_ordnet_den_stand_der_richtigen_begegnung_zu() {
        let ctx = make_ctx(0);
        let sicht = |position: u8, mid: i64| relay_proto::BegegnungSicht {
            position,
            best_of: 3,
            ziel: 21,
            kappe: 30,
            spiele: vec![relay_proto::BegegnungZeile {
                nr: mid,
                status: relay_proto::BegegnungStatus::Laeuft,
                feld: Some(i64::from(position)),
                ..Default::default()
            }],
            ..Default::default()
        };
        let a = crate::quelle::punktspiel::spieltag_anzeige(
            &[sicht(1, 101), sicht(2, 201)],
            &ctx.tablet,
        );
        assert!(a.aktiv);
        assert_eq!(a.begegnungen.len(), 2);
        assert!(!crate::quelle::punktspiel::spieltag_anzeige(&[], &ctx.tablet).aktiv);
    }

    /// Der Live-Stand kommt vom Tablet und wird über die Match-ID zugeordnet;
    /// ein am Tablet entschiedenes Spiel zählt noch nicht.
    #[test]
    fn begegnung_anzeige_mischt_den_tablet_stand() {
        let ctx = make_ctx(0); // Spiel 42 läuft auf Feld 101
        let zeile = |nr: i64| relay_proto::BegegnungZeile {
            nr,
            status: relay_proto::BegegnungStatus::Laeuft,
            saetze: vec![relay_proto::SetAb { a: 1, b: 0 }],
            ..Default::default()
        };
        let sicht = relay_proto::BegegnungSicht {
            best_of: 3,
            ziel: 21,
            kappe: 30,
            // Spiel 7 führt die Sicht als laufend, am Feld liegt es nicht.
            spiele: vec![zeile(42), zeile(7)],
            ..Default::default()
        };
        ctx.tablet.record_score(101, 42, vec![(21, 18), (5, 3)]);
        let a = crate::quelle::punktspiel::begegnung_anzeige(Some(&sicht), &ctx.tablet);
        assert_eq!(a.spiele[0].zustand, relay_proto::BegegnungZustand::Laeuft);
        assert_eq!(a.spiele[0].feld, Some(101));
        assert_eq!(
            a.spiele[0].saetze,
            vec![
                relay_proto::SetAb { a: 21, b: 18 },
                relay_proto::SetAb { a: 5, b: 3 }
            ]
        );
        // Ohne Feld bleibt es bei den Sätzen aus der Sicht.
        assert_eq!(a.spiele[1].saetze, vec![relay_proto::SetAb { a: 1, b: 0 }]);

        ctx.tablet.record_score(101, 42, vec![(21, 18), (21, 3)]);
        let a = crate::quelle::punktspiel::begegnung_anzeige(Some(&sicht), &ctx.tablet);
        assert_eq!(
            a.spiele[0].zustand,
            relay_proto::BegegnungZustand::WirdUebermittelt
        );
        assert_eq!(a.stand, relay_proto::BegegnungStand::default());
        // Ohne Sicht: inaktiv.
        assert!(!crate::quelle::punktspiel::begegnung_anzeige(None, &ctx.tablet).aktiv);
    }

    #[test]
    fn vereins_id_nimmt_nur_positive_zahlen() {
        assert_eq!(vereins_id(" 42 "), Some(42));
        for muell in [
            "",
            "0",
            "-1",
            "abc",
            "4 2",
            "42&name=x",
            "1/../x",
            "99999999999",
            "4.2",
        ] {
            assert_eq!(vereins_id(muell), None, "{muell:?}");
        }
    }

    #[test]
    fn logo_per_id_nur_fuer_die_vereine_der_begegnung() {
        let sicht = relay_proto::BegegnungSicht {
            heim_verein_id: Some(17),
            gast_verein_id: None,
            ..Default::default()
        };
        assert!(vereins_id_erlaubt(17, std::slice::from_ref(&sicht)));
        assert!(!vereins_id_erlaubt(18, std::slice::from_ref(&sicht)));
        // Ohne Begegnung (Turnier, noch kein Paket) ist keine ID erlaubt.
        assert!(!vereins_id_erlaubt(17, &[]));
        // Hallenspieltag: die Vereine aller Begegnungen.
        let zweite = relay_proto::BegegnungSicht {
            gast_verein_id: Some(23),
            ..Default::default()
        };
        assert!(vereins_id_erlaubt(23, &[sicht.clone(), zweite]));
    }

    /// Eine gültige, aber fremde Vereins-ID löst keinen Abruf aus: 404.
    #[tokio::test]
    async fn club_logo_mit_fremder_id_ist_404() {
        let ctx = Arc::new(make_ctx(0));
        let r = info_club_logo(
            State(ctx),
            Query(ClubLogoQuery {
                name: String::new(),
                id: Some("17".into()),
            }),
        )
        .await
        .into_response();
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
    }

    /// Eine ungültige Vereins-ID fällt nicht auf den Namen zurück.
    #[tokio::test]
    async fn club_logo_mit_ungueltiger_id_ist_404() {
        let ctx = Arc::new(make_ctx(0));
        let r = info_club_logo(
            State(ctx),
            Query(ClubLogoQuery {
                name: "TSV Irgendwo".into(),
                id: Some("abc".into()),
            }),
        )
        .await
        .into_response();
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
    }

    fn make_ctx_with(port: u16, m: BtpMatch) -> ServerCtx {
        let tablet = Arc::new(TabletState::default());
        tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![m],
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let config = AppConfig {
            btp: BtpConfig {
                host: "127.0.0.1".into(),
                port,
                password: None,
            },
            // Toter Port statt echtem badhub: Tests, die bis zum
            // Liveticker-Push laufen (handle_score), bleiben hermetisch.
            badhub: crate::config::BadhubConfig {
                url: "http://127.0.0.1:1/".into(),
                password: String::new(),
                live_url: String::new(),
            },
            ..Default::default()
        };
        let tmp = std::env::temp_dir();
        let shared_config = Arc::new(std::sync::Mutex::new(config.clone()));
        ServerCtx::new(
            tablet,
            config,
            reqwest::Client::new(),
            tmp.clone(),
            tmp.join("bts_test_config.json"),
            tmp.join("bts_test_assign.json"),
            tmp,
            shared_config,
        )
    }

    #[test]
    fn monitor_state_for_multi_hall_court_carries_its_hall_color() {
        // Spec hallen-farben: Der LAN-Monitor bekommt die Farbe seines
        // Felds über die kanonische Hallenliste — alphabetisch bekommt
        // „Halle A" Ton 0, „Halle B" (mit Feld 101) Ton 1.
        let ctx = make_ctx(1);
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: Vec::new(),
            courts: vec!["1".into()],
            locations: vec![
                crate::btp::model::BtpLocation {
                    id: 1,
                    name: "Halle A".into(),
                },
                crate::btp::model::BtpLocation {
                    id: 2,
                    name: "Halle B".into(),
                },
            ],
            court_infos: vec![crate::btp::model::BtpCourt {
                id: 101,
                name: "1".into(),
                location_id: Some(2),
                sort_order: 1,
            }],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let cfg = ctx.app_config();
        assert_eq!(
            hall_color_for(&ctx, &cfg, 101).as_deref(),
            Some(crate::hall_colors::HALL_PALETTE[1])
        );
        assert_eq!(hall_color_for(&ctx, &cfg, 999), None, "unbekanntes Feld");
    }

    /// Standard-Ergebnis-Body (Match 42 / Court 101) mit gegebenen Sätzen.
    fn body_with(sets: &[(i64, i64)]) -> ResultBody {
        ResultBody {
            match_id: 42,
            court_id: 101,
            court_label: "1".into(),
            sets: sets.iter().map(|&(a, b)| SetAb { a, b }).collect(),
            retired: false,
            walkover: false,
            winner: None,
            cascade_walkover: false,
            shuttles: None,
        }
    }

    /// Kinder des Match-Knotens aus einem aufgezeichneten SENDUPDATE-Request.
    fn match_fields(req: &[Node]) -> Vec<Node> {
        let upd = xml::find(req, "Update").unwrap();
        let tour = xml::find(upd.children(), "Tournament").unwrap();
        let matches = xml::find(tour.children(), "Matches").unwrap();
        xml::find(matches.children(), "Match")
            .unwrap()
            .children()
            .to_vec()
    }

    fn int(children: &[Node], id: &str) -> Option<i64> {
        xml::find(children, id)
            .and_then(Node::value)
            .and_then(Value::as_int)
    }

    // Die Logik hinter dem 0:0-Geistersatz-Fix: Zwischen den Sätzen ist das
    // Match NICHT entschieden → der laufende 0:0-Satz bleibt erhalten (Monitor
    // zeigt sofort 0:0). Erst wenn die Mehrheit der Sätze gewonnen ist, gilt
    // ─────────────── Geteilte Ergebnis-Ableitung (derive_result) ───────────────

    #[test]
    fn derive_result_regular_winner_from_sets() {
        // 2:0 → Team 1 gewinnt, Status 0, Sätze unverändert.
        let (sets, t1, status) =
            derive_result(vec![(21, 10), (21, 15)], false, false, false, None).unwrap();
        assert_eq!(sets, vec![(21, 10), (21, 15)]);
        assert!(t1);
        assert_eq!(status, 0);
        // Team 2 gewinnt 1:2.
        let (_, t1b, _) = derive_result(
            vec![(21, 10), (15, 21), (18, 21)],
            false,
            false,
            false,
            None,
        )
        .unwrap();
        assert!(!t1b);
    }

    #[test]
    fn derive_result_rejects_drawn_and_empty_and_oversized() {
        assert!(derive_result(vec![(21, 10), (15, 21)], false, false, false, None).is_err()); // 1:1
        assert!(derive_result(vec![], false, false, false, None).is_err()); // kein Satz
        assert!(derive_result(vec![(1, 2); 10], false, false, false, None).is_err()); // >9 Sätze
        assert!(derive_result(vec![(100, 0)], false, false, false, None).is_err());
        // außer 0..=99
    }

    #[test]
    fn derive_result_walkover_clears_sets_and_needs_winner() {
        let (sets, t1, status) = derive_result(vec![(21, 0)], true, false, false, Some(2)).unwrap();
        assert!(sets.is_empty(), "Kampflos verwirft die Sätze");
        assert!(!t1);
        assert_eq!(status, 1);
        assert!(derive_result(vec![], true, false, false, None).is_err()); // ohne Sieger
    }

    #[test]
    fn ein_entschiedenes_spiel_wird_erkannt() {
        // Spec `tl-warnung-fertiges-spiel`: Grundlage der Warnung. Die
        // Zählweisen-Matrix ist der Kern — ein Turnier bis 15 mit Deckel 21
        // hat andere Endstände als 21/30, und die Warnung darf sich in
        // keinem der Formate irren.
        let f = |best_of, target, cap| crate::btp::model::ScoringFormat {
            best_of,
            target_score: target,
            cap_score: cap,
            interval_at: None,
        };
        let klassisch = f(3, 21, 30);

        // Der vom Nutzer genannte Fall: 3:15, 12:15 — Team 2 hat zwei Sätze.
        assert!(spiel_ist_entschieden(&[(3, 15), (12, 15)], &f(3, 15, 21)));
        assert!(spiel_ist_entschieden(&[(21, 10), (21, 15)], &klassisch));
        // Ein Satz zu wenig.
        assert!(!spiel_ist_entschieden(&[(21, 10)], &klassisch));
        // Satzgleichstand — der dritte fehlt.
        assert!(!spiel_ist_entschieden(&[(21, 10), (15, 21)], &klassisch));
        // Dritter Satz entscheidet.
        assert!(spiel_ist_entschieden(
            &[(21, 10), (15, 21), (21, 19)],
            &klassisch
        ));
        // Am Deckel reicht ein Punkt Vorsprung.
        assert!(spiel_ist_entschieden(&[(30, 29), (21, 10)], &klassisch));
    }

    #[test]
    fn ein_laufendes_spiel_gilt_nicht_als_entschieden() {
        let klassisch = crate::btp::model::ScoringFormat {
            best_of: 3,
            target_score: 21,
            cap_score: 30,
            interval_at: None,
        };
        // Leere Liste, frischer Satz, mitten im Satz.
        assert!(!spiel_ist_entschieden(&[], &klassisch));
        assert!(!spiel_ist_entschieden(&[(0, 0)], &klassisch));
        assert!(!spiel_ist_entschieden(&[(11, 8)], &klassisch));
        // **Die wichtigste Zeile:** Zwei fertige Sätze für dieselbe Seite —
        // aber ein dritter läuft. Das kann bei einer Korrektur passieren, und
        // die Warnung dürfte hier NICHT anschlagen, weil offensichtlich
        // weitergespielt wird.
        assert!(!spiel_ist_entschieden(
            &[(21, 10), (21, 15), (8, 6)],
            &klassisch
        ));
        // Ein Satz über dem Deckel ist ungültig, nicht „entschieden".
        assert!(!spiel_ist_entschieden(&[(31, 29), (21, 10)], &klassisch));
    }

    #[test]
    fn der_geistersatz_nach_spielende_stoert_nicht() {
        // Das Tablet setzt den laufenden Satz beim Match-Ende auf 0:0 und
        // schickt ihn mit (siehe `handle_score`). Ohne das Überspringen wäre
        // JEDES fertige Spiel „nicht entschieden" — und die Warnung käme nie.
        let klassisch = crate::btp::model::ScoringFormat {
            best_of: 3,
            target_score: 21,
            cap_score: 30,
            interval_at: None,
        };
        assert!(spiel_ist_entschieden(
            &[(21, 10), (21, 15), (0, 0)],
            &klassisch
        ));
        // Auch ZWISCHEN den Sätzen steht ein 0:0 — dann entscheidet nur, was
        // wirklich gespielt wurde.
        assert!(!spiel_ist_entschieden(&[(21, 10), (0, 0)], &klassisch));
    }

    #[test]
    fn ungewoehnliche_zaehlweisen_rechnen_richtig() {
        // Ein einzelner Gewinnsatz (Trostrunden, Zeitnot) und Best-of-5
        // (11er-Format) — beide kommen in BTP vor, und `best_of / 2 + 1` muss
        // dort ebenso stimmen wie bei 3.
        let einsatz = crate::btp::model::ScoringFormat {
            best_of: 1,
            target_score: 21,
            cap_score: 30,
            interval_at: None,
        };
        assert!(spiel_ist_entschieden(&[(21, 15)], &einsatz));
        assert!(!spiel_ist_entschieden(&[(15, 12)], &einsatz));

        let fuenf = crate::btp::model::ScoringFormat {
            best_of: 5,
            target_score: 11,
            cap_score: 15,
            interval_at: None,
        };
        assert!(!spiel_ist_entschieden(&[(11, 5), (11, 7)], &fuenf));
        assert!(spiel_ist_entschieden(&[(11, 5), (11, 7), (11, 9)], &fuenf));

        // best_of 0 (BTP liefert Unsinn) darf nicht „sofort entschieden"
        // heißen — `max(1)` fängt das ab.
        let kaputt = crate::btp::model::ScoringFormat {
            best_of: 0,
            target_score: 21,
            cap_score: 30,
            interval_at: None,
        };
        assert!(!spiel_ist_entschieden(&[], &kaputt));
        assert!(spiel_ist_entschieden(&[(21, 10)], &kaputt));
    }

    #[test]
    fn set_is_complete_enforces_target_margin_and_cap() {
        // 21er-Format, Deckel 30.
        assert!(set_is_complete(21, 10, 21, 30)); // klar durch
        assert!(set_is_complete(21, 19, 21, 30)); // 2 Punkte Vorsprung
        assert!(!set_is_complete(21, 20, 21, 30)); // nur 1 Vorsprung, nicht am Deckel
        assert!(set_is_complete(30, 29, 21, 30)); // am Deckel reicht 1
        assert!(!set_is_complete(31, 29, 21, 30)); // über dem Deckel → ungültig
        assert!(!set_is_complete(5, 3, 21, 30)); // laufender Satz → nicht fertig
        assert!(!set_is_complete(11, 7, 21, 30)); // 1. Satz läuft → nicht fertig
        assert!(!set_is_complete(20, 18, 21, 30)); // Ziel nicht erreicht
                                                   // 15er-Format, Deckel 21.
        assert!(set_is_complete(15, 5, 15, 21));
        assert!(!set_is_complete(15, 14, 15, 21));
        assert!(set_is_complete(21, 20, 15, 21));
        // Fehlendes Format → Defaults 21/30.
        assert!(set_is_complete(21, 15, 0, 0));
        assert!(!set_is_complete(10, 5, 0, 0));
    }

    #[test]
    fn derive_result_retired_keeps_sets_status_two() {
        let (sets, t1, status) =
            derive_result(vec![(21, 10), (5, 3)], false, true, false, Some(1)).unwrap();
        assert_eq!(sets, vec![(21, 10), (5, 3)]);
        assert!(t1);
        assert_eq!(status, 2);
        assert!(derive_result(vec![(1, 0)], true, true, false, Some(1)).is_err());
        // beides zugleich
    }

    #[test]
    fn derive_result_disqualified_keeps_sets_status_three() {
        // Disqualifikation: bereits gespielte Sätze bleiben, Sieger explizit,
        // ScoreStatus 3. Ohne Sieger → Fehler; mehr als ein Sonderfall → Fehler.
        let (sets, t1, status) =
            derive_result(vec![(21, 10), (11, 8)], false, false, true, Some(2)).unwrap();
        assert_eq!(sets, vec![(21, 10), (11, 8)], "Sätze bleiben erhalten");
        assert!(!t1, "Team 2 gewinnt (Team 1 disqualifiziert)");
        assert_eq!(status, 3);
        assert!(derive_result(vec![], false, false, true, None).is_err());
        assert!(derive_result(vec![(1, 0)], false, true, true, Some(1)).is_err());
        // retired+dq
    }

    // ─────────────── Ballzahl (Spec tablet-ballzaehler) ───────────────

    #[test]
    fn ist_gewertet_kennt_den_frischen_stand_und_den_eigenen_ergebnis_write() {
        use crate::quelle::btp::ist_gewertet;
        // Messung 13.11.2026: Ein Farb- oder Schiedsrichter-Write an ein
        // gewertetes Spiel nimmt ihm in BTP den Sieger. Der Filter vor dem
        // Senden muss beides erkennen: die Wertung, die BTP schon zeigt, und
        // den eigenen Ergebnis-Write, den BTP noch nicht zeigt.
        let stand = |m: BtpMatch| BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![m],
            courts: Vec::new(),
            locations: Vec::new(),
            court_infos: Vec::new(),
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        };
        // Eigene IDs — der Merker ist prozessweit, andere Tests nutzen 42.
        let mut offen = match_on_court();
        offen.id = 990_001;
        assert!(!ist_gewertet(&stand(offen.clone()), 990_001));
        let mut fertig = offen.clone();
        fertig.winner = Some(2);
        assert!(
            ist_gewertet(&stand(fertig), 990_001),
            "BTP zeigt den Sieger"
        );
        assert!(
            !ist_gewertet(&stand(offen.clone()), 990_002),
            "fremdes Spiel"
        );

        // BTP zeigt die Wertung noch nicht, aber wir haben sie eben gesendet.
        crate::btp::eigene_writes::EIGENE.wertung_merken(990_001, crate::tablet::monitor::now_ms());
        assert!(ist_gewertet(&stand(offen), 990_001));
    }

    #[test]
    fn ballzahl_fuer_write_nimmt_die_meldung_nur_im_bereich_und_bei_schalter_an() {
        // R5: gültig → übernommen.
        assert_eq!(ballzahl_fuer_write(true, Some(7), 2), 7);
        assert_eq!(
            ballzahl_fuer_write(true, Some(0), 2),
            0,
            "0 ist eine Angabe"
        );
        assert_eq!(ballzahl_fuer_write(true, Some(99), 2), 99);
        // Zu groß → Zahl verworfen, es bleibt der BTP-Wert (das Ergebnis
        // selbst geht trotzdem raus).
        assert_eq!(ballzahl_fuer_write(true, Some(100), 2), 2);
        // Keine Meldung → BTP-Wert: BTP läse „fehlt" als 0 und löschte eine
        // von Hand eingetragene Zahl (Messung 13.11.2026).
        assert_eq!(ballzahl_fuer_write(true, None, 2), 2);
        // Schalter aus → die Meldung zählt nicht.
        assert_eq!(ballzahl_fuer_write(false, Some(7), 2), 2);
        assert_eq!(ballzahl_fuer_write(false, None, 0), 0);
    }

    #[test]
    fn manuelle_wertung_und_disqualifikation_tragen_die_ballzahl_aus_btp() {
        let mut m = match_on_court();
        m.shuttles = 5;
        let u = build_manual_result_update(&m, vec![(21, 10), (21, 15)], Some(1_000), 61_000, None)
            .unwrap();
        assert_eq!(u.shuttles, 5, "ohne Angabe bleibt der BTP-Wert");
        let u = build_manual_result_update_opt(
            &m,
            vec![(21, 10), (21, 15)],
            Some(1_000),
            61_000,
            false,
            Some(8),
            None,
        )
        .unwrap();
        assert_eq!(u.shuttles, 8);
        let dq = build_manual_dq_update(&m, 1, Vec::new(), Some(1_000), 61_000, None).unwrap();
        assert_eq!(dq.shuttles, 5, "eine Disqualifikation zählt keine Bälle");
    }

    #[test]
    fn match_brief_bietet_den_ballzaehler_nicht_von_selbst_an() {
        // Schalter + Fähigkeit in einem Feld: Der Aufrufer setzt es aus der
        // Config; ohne das bleibt der Zähler am Tablet aus.
        let m = match_on_court();
        let brief = match_brief(
            &m,
            Vec::new(),
            false,
            &crate::config::DisplayConfig::default(),
            false,
            (Vec::new(), Vec::new()),
        );
        assert!(!brief.shuttle_counter);
    }

    /// Ohne den Aufrufer meldet der Brief keine Behandlungs-Fähigkeit —
    /// sonst könnte ein Weg, der [`brief_aus_config`] vergisst, sie still
    /// behaupten.
    #[test]
    fn match_brief_ohne_aufrufer_meldet_keine_faehigkeit() {
        let brief = match_brief(
            &match_on_court(),
            Vec::new(),
            false,
            &crate::config::DisplayConfig::default(),
            false,
            (Vec::new(), Vec::new()),
        );
        assert_eq!(brief.injury_guide_secs, 0);
    }

    #[test]
    fn match_brief_traegt_richtzeit_aus_config() {
        let mut brief = match_brief(
            &match_on_court(),
            Vec::new(),
            false,
            &crate::config::DisplayConfig::default(),
            false,
            (Vec::new(), Vec::new()),
        );
        let mut cfg = crate::config::AppConfig::default();
        brief_aus_config(&mut brief, &cfg);
        assert_eq!(brief.injury_guide_secs, 300, "Standard");
        cfg.injury_guide_seconds = crate::config::RichtzeitS(600);
        brief_aus_config(&mut brief, &cfg);
        assert_eq!(brief.injury_guide_secs, 600);
        // Eine verstellte Config erreicht das Tablet nur geklemmt.
        cfg.injury_guide_seconds = crate::config::RichtzeitS(0);
        brief_aus_config(&mut brief, &cfg);
        assert_eq!(brief.injury_guide_secs, 60);
    }

    // ─────────────── Turnierleitungs-Ergebnis (build_manual_result_update) ───────────────

    #[test]
    fn manual_result_reasserts_the_given_officials() {
        // Live-Befund 14.08.2026: Ohne dieses Feld verlor BTP die
        // Schiedsrichter-Besetzung eines Matches, sobald das Ergebnis
        // eintraf. `build_manual_result_update` muss den übergebenen Wert
        // unverändert in den `MatchUpdate` durchreichen.
        let m = match_on_court();
        let u = build_manual_result_update(
            &m,
            vec![(21, 10), (21, 15)],
            Some(1_000),
            61_000,
            Some((4, 0)),
        )
        .unwrap();
        assert_eq!(u.officials, Some((4, 0)));
    }

    #[test]
    fn manual_result_on_court_frees_field_and_checks_out() {
        // Match 42 auf Feld 101, 2:0 → Feld wird freigegeben, Spieler
        // ausgecheckt (Endzeit gesetzt), Dauer aus dem Aufruf-Stempel.
        let m = match_on_court(); // court_id 101, scoring default (21/30)
        let u = build_manual_result_update(&m, vec![(21, 10), (21, 15)], Some(1_000), 61_000, None)
            .unwrap();
        assert_eq!(u.btp_match_id, 42);
        assert!(u.team1_won);
        assert_eq!(u.score_status, 0);
        assert_eq!(u.free_court_id, Some(101));
        assert_eq!(u.end_ts_ms, Some(61_000));
        assert_eq!(u.duration_mins, 1); // (61000-1000)/60000
        assert!(!u.player_ids.is_empty());
    }

    #[test]
    fn manual_result_not_on_court_has_no_field_or_players() {
        // Spiel ohne Feld (nie zugewiesen): nur das Ergebnis, kein
        // Feld-/Spieler-Block.
        let mut m = match_on_court();
        m.court_id = None;
        m.status = MatchStatus::Scheduled;
        let u =
            build_manual_result_update(&m, vec![(21, 10), (21, 15)], None, 61_000, None).unwrap();
        assert_eq!(u.free_court_id, None);
        assert!(u.player_ids.is_empty());
        assert_eq!(u.end_ts_ms, None);
        assert_eq!(u.duration_mins, 0);
    }

    #[test]
    fn manual_result_rejects_already_decided_and_incomplete() {
        // Bereits gewertet → nie überschreiben.
        let mut done = match_on_court();
        done.winner = Some(1);
        assert!(
            build_manual_result_update(&done, vec![(21, 10), (21, 15)], None, 0, None).is_err()
        );
        // Laufender Satz (5:3) → abgelehnt (nicht regulär zu Ende).
        let m = match_on_court();
        let err =
            build_manual_result_update(&m, vec![(21, 10), (5, 3)], Some(0), 0, None).unwrap_err();
        assert!(
            err.contains("5:3"),
            "Fehler nennt den unfertigen Satz: {err}"
        );
        // Unentschiedener Satzstand (1:1) → kein Sieger.
        assert!(
            build_manual_result_update(&m, vec![(21, 10), (15, 21)], Some(0), 0, None).is_err()
        );
    }

    #[test]
    fn manual_dq_frees_field_keeps_partial_sets() {
        // Disqualifikation (P3): Team 1 disqualifiziert → Team 2 gewinnt,
        // ScoreStatus 3, ein LAUFENDER Satz (5:3) bleibt erhalten (anders als
        // beim regulären Eintrag, der ihn ablehnt), Feld wird freigegeben.
        let m = match_on_court(); // court_id 101
        let u = build_manual_dq_update(&m, 1, vec![(21, 10), (5, 3)], Some(1_000), 61_000, None)
            .unwrap();
        assert_eq!(u.score_status, 3);
        assert!(!u.team1_won, "disqualifiziertes Team 1 verliert");
        assert_eq!(u.sets, vec![(21, 10), (5, 3)], "Teil-Satz bleibt");
        assert_eq!(u.free_court_id, Some(101));
        assert!(!u.player_ids.is_empty());
        assert_eq!(u.duration_mins, 1);
    }

    #[test]
    fn manual_dq_rejects_invalid_team_and_already_decided() {
        let m = match_on_court();
        // Ungültiges Team (nur 1/2 erlaubt).
        assert!(build_manual_dq_update(&m, 3, vec![], None, 0, None).is_err());
        // Bereits gewertet → nie überschreiben.
        let mut done = match_on_court();
        done.winner = Some(2);
        assert!(build_manual_dq_update(&done, 1, vec![], None, 0, None).is_err());
    }

    #[test]
    fn manual_dq_without_court_has_no_field_or_players() {
        // Disqualifikation eines nie zugewiesenen Spiels (kein Feld): nur die
        // Wertung (Status 3), kein Feld-/Spieler-/Endzeit-Block.
        let mut m = match_on_court();
        m.court_id = None;
        m.status = MatchStatus::Scheduled;
        let u = build_manual_dq_update(&m, 2, vec![], None, 61_000, None).unwrap();
        assert_eq!(u.score_status, 3);
        assert!(u.team1_won, "Team 2 disqualifiziert → Team 1 gewinnt");
        assert_eq!(u.free_court_id, None);
        assert!(u.player_ids.is_empty());
        assert_eq!(u.end_ts_ms, None);
        assert_eq!(u.duration_mins, 0);
    }

    // ein 0:0 als Geistersatz nach Spielende und wird weggelassen.
    #[test]
    fn match_decided_best_of_3() {
        assert!(!match_decided(3, &[])); // erster Satz – offen
        assert!(!match_decided(3, &[(21, 7)])); // 1:0 – Satzpause, neuer Satz
        assert!(!match_decided(3, &[(21, 7), (15, 21)])); // 1:1 – Entscheidungssatz
        assert!(match_decided(3, &[(21, 7), (21, 15)])); // 2:0 – entschieden
        assert!(match_decided(3, &[(21, 7), (15, 21), (21, 18)])); // 2:1 – entschieden
    }

    #[test]
    fn score_push_queue_serialises_per_court_and_keeps_only_the_newest() {
        // Der Kern der Warteschlange (Spec-frei, reine Zustandslogik):
        // je Feld genau EIN Arbeiter, und während er läuft, überlebt nur
        // der neueste Stand — ein Punkteregen wird gebündelt statt in
        // eine Anfragen-Lawine übersetzt.
        let q = ScorePushQueue::default();
        let update = |n: i64| {
            crate::badhub::diff::Update::Single(build_tupdate(&match_on_court(), n as u64, None))
        };

        assert!(
            q.einstellen(1, 42, update(1)),
            "erster startet den Arbeiter"
        );
        assert!(
            !q.einstellen(1, 42, update(2)),
            "zweiter reiht sich beim laufenden Arbeiter ein"
        );
        assert!(
            !q.einstellen(1, 42, update(3)),
            "dritter ebenso — er ersetzt nur den wartenden Stand"
        );
        // Ein anderes Feld ist davon unberührt: eigener Arbeiter.
        assert!(q.einstellen(2, 7, update(9)), "Feld 2 hat seinen eigenen");

        // Der Arbeiter bekommt genau EINEN Stand — den zuletzt
        // eingestellten (die dazwischen sind überholt).
        let (match_id, _) = q.naechster(1).expect("ein Stand wartet");
        assert_eq!(match_id, 42);
        assert!(
            q.naechster(1).is_none(),
            "danach ist nichts mehr da — der Arbeiter meldet sich ab"
        );
        // Abgemeldet heißt: Der nächste Aufrufer startet wieder einen.
        assert!(q.einstellen(1, 42, update(4)), "neuer Arbeiter nötig");
    }

    #[test]
    fn match_decided_best_of_1_and_5() {
        assert!(!match_decided(1, &[])); // einziger Satz läuft
        assert!(match_decided(1, &[(21, 15)])); // 1:0 in Bo1 → entschieden
        assert!(!match_decided(5, &[(21, 1), (21, 2)])); // 2:0 in Bo5 – noch offen
        assert!(match_decided(5, &[(21, 1), (21, 2), (21, 3)])); // 3:0 – entschieden
    }

    /// Stale-Filter (A4, Turnier-Befund HM-03): Feld 101 hat Match 42 —
    /// ein Score-Update, das ein ANDERES Match nennt (hängengebliebenes
    /// Tablet nach Doze/Reconnect), wird verworfen, bevor Cache oder
    /// Liveticker angefasst werden. matchId 0 (alte Tablet-Seite) und die
    /// passende matchId laufen weiter durch.
    #[tokio::test]
    async fn handle_score_drops_score_of_foreign_match() {
        let ctx = make_ctx(1); // toter Port — es kommt nie zu BTP/Netz
        ctx.tablet.record_score(101, 42, vec![(10, 8)]);
        // Nachzügler des alten Matches 7 → verworfen (kein Netz-Push, da
        // die Funktion vor dem record_score/Push zurückkehrt).
        handle_score(101, 14, 16, &[], 7, false, &ctx).await;
        assert_eq!(
            ctx.tablet.monitor_court(101).sets,
            vec![(10, 8)],
            "Stand des aktuellen Matches bleibt unangetastet"
        );
    }

    // ── badhub-Strecke (Spec `badhub-push-entkoppeln`, PR 1) ───────────────

    /// Wartet (höchstens 3 s), bis die Attrappe `n` Anfragen gesehen hat.
    async fn warte_auf_anfragen(mock: &crate::badhub::testhilfe::Mock, n: usize) {
        for _ in 0..150 {
            if mock.anzahl() >= n {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("nur {} von {n} Anfragen gesehen", mock.anzahl());
    }

    #[tokio::test]
    async fn score_push_respektiert_das_tor() {
        use crate::badhub::strecke::{Ausgang, Kanal, Strecke};
        use crate::badhub::testhilfe::{self, Antwort};
        let mock = testhilfe::starten(vec![Antwort::ok()]).await;
        let mut ctx = make_ctx(1);
        ctx.config.badhub.url = mock.url.clone();
        let tor = Strecke::frisch().als_tor();
        let ctx = ctx.mit_push_tor(tor.clone());
        let jetzt = std::time::Instant::now();

        // Strecke gestört (ein Transportfehler des Sync-Zyklus): Der Punkt
        // wird verworfen, nicht gesendet.
        tor.lock()
            .unwrap()
            .melden(Kanal::Tset, &Ausgang::default(), None, jetzt);
        handle_score(101, 1, 0, &[], 42, false, &ctx).await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert_eq!(mock.anzahl(), 0);

        // Strecke wieder frei: Der nächste Punkt geht hinaus.
        let ok = Ausgang {
            status: Some(200),
            echte_antwort: true,
            ..Default::default()
        };
        tor.lock().unwrap().melden(Kanal::Tset, &ok, None, jetzt);
        handle_score(101, 2, 0, &[], 42, false, &ctx).await;
        warte_auf_anfragen(&mock, 1).await;
    }

    #[tokio::test]
    async fn score_push_meldet_401_als_halt() {
        use crate::badhub::strecke::{HaltGrund, Lage, Strecke};
        use crate::badhub::testhilfe::{self, Antwort};
        let mock = testhilfe::starten(vec![Antwort::status("401 Unauthorized")]).await;
        let mut ctx = make_ctx(1);
        ctx.config.badhub.url = mock.url.clone();
        let tor = Strecke::frisch().als_tor();
        let ctx = ctx.mit_push_tor(tor.clone());

        handle_score(101, 1, 0, &[], 42, false, &ctx).await;
        warte_auf_anfragen(&mock, 1).await;
        for _ in 0..100 {
            if tor.lock().unwrap().lage() != Lage::Frei {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(
            tor.lock().unwrap().lage(),
            Lage::Angehalten {
                grund: HaltGrund::Passwort
            }
        );
        // Weitere Punkte gehen nicht mehr hinaus — badhub sperrt die IP nach
        // fünf Fehlversuchen.
        for punkt in 2..6 {
            handle_score(101, punkt, 0, &[], 42, false, &ctx).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(mock.anzahl(), 1);
    }

    /// Spec `spielzeiten-prognose` (E2): Der Host stempelt den Nettostart
    /// beim ERSTEN eingehenden Punktestand > 0 — genau einmal; 0:0 und
    /// Folgestände ändern nichts.
    #[tokio::test]
    async fn handle_score_stempelt_den_ersten_punkt_genau_einmal() {
        let ctx = make_ctx(1); // tote Ports — kein BTP, kein badhub
        handle_score(101, 0, 0, &[], 42, false, &ctx).await; // 0:0 stempelt nicht
        assert!(ctx
            .tablet
            .match_times_store()
            .entry(42)
            .is_none_or(|e| e.first_point_ms.is_none()));

        handle_score(101, 1, 0, &[], 42, false, &ctx).await; // erster Punkt
        let first = ctx
            .tablet
            .match_times_store()
            .entry(42)
            .and_then(|e| e.first_point_ms);
        assert!(first.is_some(), "erster Stand > 0 stempelt");

        handle_score(101, 5, 3, &[], 42, false, &ctx).await; // Folgestand
        assert_eq!(
            ctx.tablet
                .match_times_store()
                .entry(42)
                .and_then(|e| e.first_point_ms),
            first,
            "Folgestände ändern den Stempel nicht"
        );
    }

    /// Nettostart beim ersten Aufschlag: Meldet das Tablet „Spiel beginnt"
    /// (`play_started`), stempelt schon der 0:0-Stand — der spätere erste
    /// Punkt verschiebt den Stempel nicht mehr.
    #[tokio::test]
    async fn spiel_beginnt_stempelt_den_nettostart_schon_bei_null_null() {
        let ctx = make_ctx(1);
        handle_score(101, 0, 0, &[], 42, true, &ctx).await;
        let start = ctx
            .tablet
            .match_times_store()
            .entry(42)
            .and_then(|e| e.first_point_ms);
        assert!(start.is_some(), "Spielbeginn stempelt ohne Punkt");

        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        handle_score(101, 1, 0, &[], 42, true, &ctx).await;
        assert_eq!(
            ctx.tablet
                .match_times_store()
                .entry(42)
                .and_then(|e| e.first_point_ms),
            start,
            "der erste Punkt ändert den Nettostart nicht mehr"
        );
    }

    /// Auch der Spielbeginn läuft hinter Stale-Filter und Legacy-Schutz:
    /// ein fremdes Match oder matchId 0 stempelt nichts.
    #[tokio::test]
    async fn ein_verworfener_spielbeginn_stempelt_nicht() {
        let ctx = make_ctx(1);
        handle_score(101, 0, 0, &[], 7, true, &ctx).await;
        handle_score(101, 0, 0, &[], 0, true, &ctx).await;
        assert!(ctx.tablet.match_times_store().entry(42).is_none());
        assert!(ctx.tablet.match_times_store().entry(7).is_none());
    }

    /// Spec `spielzeiten-prognose` (E2): Verworfene Scores (Stale-Filter,
    /// Finalisiert-Gate) stempeln keinen ersten Punkt.
    #[tokio::test]
    async fn ein_verworfener_score_stempelt_keinen_ersten_punkt() {
        let ctx = make_ctx(1);
        // Stale: Tablet zählt Match 7, Feld hat Match 42.
        handle_score(101, 5, 3, &[], 7, false, &ctx).await;
        assert!(ctx.tablet.match_times_store().entry(42).is_none());
        assert!(ctx.tablet.match_times_store().entry(7).is_none());

        // Finalisiert-Gate: Match 42 ist in BTP fertig eingegeben.
        ctx.tablet.mark_finalized(101, 42);
        handle_score(101, 5, 3, &[], 42, false, &ctx).await;
        assert!(ctx.tablet.match_times_store().entry(42).is_none());
    }

    /// Review 2026-08-16 (F2): Eine alte Tablet-Seite sendet matchId 0 und
    /// passiert Finalisiert-Gate und Stale-Filter ungeprüft — so ein
    /// Nachzügler-Score des Vorspiels darf dem NEUEN Feld-Match keinen
    /// Nettostart stempeln (er wäre nie korrigierbar und verfälschte den
    /// Klassen-Median massiv).
    #[tokio::test]
    async fn ein_legacy_score_ohne_match_id_stempelt_keinen_ersten_punkt() {
        let ctx = make_ctx(1);
        handle_score(101, 15, 12, &[], 0, false, &ctx).await;
        assert!(
            ctx.tablet.match_times_store().entry(42).is_none(),
            "matchId 0 ist nicht zuordenbar — kein Stempel"
        );
    }

    /// Spec `spielzeiten-prognose` (E1): Nach einem App-Neustart mitten im
    /// Spiel liefert der persistierte Erst-Stempel die BTP-`Duration` —
    /// wo bisher 0 stand (`on_court_since` lebt nur im RAM).
    #[tokio::test]
    async fn process_result_nimmt_die_dauer_aus_dem_zeiten_store() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        // Neustart-Lage: kein on_court_since, aber der Store kennt die
        // erste Feldzuweisung von vor 10 Minuten.
        ctx.tablet.match_times_store().reconcile(
            &[(42, "A", "HE", "")],
            &std::collections::HashSet::new(),
            now_ms().saturating_sub(600_000),
        );
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        let reqs = recorded.lock().unwrap();
        let fields = match_fields(&reqs[0]);
        assert_eq!(int(&fields, "Duration"), Some(10));
    }

    /// Spec `spielzeiten-prognose` (E3/E11): Der Tablet-Pfad stempelt das
    /// Spielende beim Host-Eingang — regulär nur bei ScoreStatus 0.
    #[tokio::test]
    async fn process_result_stempelt_das_ende_als_regulaer() {
        let (port, _recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        let e = ctx.tablet.match_times_store().entry(42).unwrap();
        assert!(e.finished_ms.is_some());
        assert!(e.regular, "regulär ausgespielt → Messwert");
    }

    /// ADR 0060 (TP-Upload): Jede der vier Write-Funktionen nimmt die
    /// Lesesperre des Schreib-Gates — nach dem Frühausgang für leere Listen,
    /// vor dem ersten BTP-Kontakt. Textprüfung, weil nur `write_result_to_btp`
    /// unten auch dynamisch geprüft wird.
    #[test]
    fn alle_vier_write_funktionen_nehmen_das_schreib_gate() {
        // Die Write-Funktionen liegen seit Paket L1 in `quelle/btp.rs`.
        let quelle = include_str!("../quelle/btp.rs");
        for name in [
            "write_result_to_btp",
            "write_courts_to_btp",
            "write_officials_to_btp",
            "write_highlight_to_btp",
        ] {
            let start = quelle
                .find(&format!("pub(crate) async fn {name}("))
                .unwrap_or_else(|| panic!("{name} nicht gefunden"));
            let koerper = &quelle[start..];
            let gate = koerper
                .find("write_gate::GATE.schreiben().await")
                .unwrap_or(usize::MAX);
            // Erster BTP-Kontakt: ein Request oder das frische Lesen
            // (`write_officials_to_btp` liest vor dem Write, Messung 09.11.2026).
            let btp = koerper
                .find("client::send_request")
                .unwrap_or(usize::MAX)
                .min(koerper.find("client::fetch_snapshot").unwrap_or(usize::MAX));
            assert!(
                gate < btp,
                "{name}: Gate-Zeile fehlt oder steht nach dem ersten BTP-Kontakt"
            );
        }
    }

    /// Messung 09.11.2026: Ohne frisch gelesenen Stand kennt der
    /// Schiedsrichter-Write die aktuelle CourtID nicht — dann geht nichts
    /// raus, und nichts gilt als geschrieben. Der Mock beantwortet
    /// SENDTOURNAMENTINFO ohne Turnierdaten.
    #[tokio::test]
    async fn officials_write_ohne_frischen_stand_sendet_kein_update() {
        let (port, recorded) = spawn_mock_btp().await;
        let mut config = AppConfig::default();
        config.btp.host = "127.0.0.1".into();
        config.btp.port = port;
        let eintrag = proto::MatchCourt {
            match_id: 42,
            draw_id: 7,
            planning_id: 1001,
            court_id: 101,
            officials: Some((1, 2)),
            highlight: None,
            shuttles: 0,
        };
        let zyklus = BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![match_on_court()],
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        };
        let gesendet =
            write_officials_to_btp(&config, &[eintrag], &zyklus, &TabletState::default()).await;
        assert!(
            gesendet.as_ref().map_or(true, |v| v.is_empty()),
            "{gesendet:?}"
        );
        let reqs = recorded.lock().unwrap();
        let ids: Vec<String> = reqs
            .iter()
            .filter_map(|n| {
                let action = xml::find(n, "Action")?;
                xml::find(action.children(), "ID")
                    .and_then(Node::value)
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert!(!ids.iter().any(|i| i == "SENDUPDATE"), "{ids:?}");
    }

    /// Gegenstück für den Farb-Write (Messung 09.11.2026): Ohne frischen
    /// Stand kennt er Feld und Besetzung nicht — ein Write mit 0 nähme sie
    /// einem laufenden Spiel weg. Dann geht nichts raus, und es wird nichts
    /// als gesendet gemeldet (der Mock liefert keine Turnierdaten, das Spiel
    /// ist also „unbekannt").
    #[tokio::test]
    async fn farb_write_ohne_frischen_stand_sendet_kein_update() {
        let (port, recorded) = spawn_mock_btp().await;
        let mut config = AppConfig::default();
        config.btp.host = "127.0.0.1".into();
        config.btp.port = port;
        let eintrag = proto::HighlightEntry {
            match_id: 42,
            draw_id: 7,
            planning_id: 1001,
            highlight: 3,
            shuttles: 0,
            court_id: 101,
            officials: (1, 2),
        };
        let gesendet = write_highlight_to_btp(&config, &[eintrag]).await;
        assert!(
            gesendet.is_err(),
            "nicht lesbar → Fehler, kein Write: {gesendet:?}"
        );
        let reqs = recorded.lock().unwrap();
        let ids: Vec<String> = reqs
            .iter()
            .filter_map(|n| {
                let action = xml::find(n, "Action")?;
                xml::find(action.children(), "ID")
                    .and_then(Node::value)
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert!(!ids.iter().any(|i| i == "SENDUPDATE"), "{ids:?}");
    }

    /// ADR 0060 (TP-Upload): `write_result_to_btp` hält die Lesesperre des
    /// Schreib-Gates — solange die Kopie den Guard hält, erreicht kein
    /// SENDUPDATE den Mock; danach läuft der Write regulär durch, nichts geht
    /// verloren. Nutzt das prozessweite `GATE` (die Write-Funktionen kennen nur
    /// `&AppConfig`): Parallel laufende Tests werden in den 300 ms höchstens
    /// kurz gebremst; `Beschaeftigt` käme nur, wenn ein fremder Test-Write
    /// länger als 10 s die Lesesperre hielte — dann die Frist heben, nicht den
    /// Test streichen.
    #[tokio::test]
    async fn write_result_haelt_das_schreib_gate() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let gate = &crate::btp::write_gate::GATE;
        let kopie = gate
            .fuer_kopie(
                std::time::Duration::ZERO,
                std::time::Duration::from_secs(10),
            )
            .await
            .expect("kein Write hält das Gate");
        let cfg = ctx.config.clone();
        let write = tokio::spawn(async move {
            write_result_to_btp(&cfg, &merker_update(vec![(21, 10), (21, 15)], true, 0)).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(
            recorded.lock().unwrap().is_empty(),
            "Write darf nicht laufen, solange die Kopie den Guard hält"
        );
        drop(kopie);
        write
            .await
            .unwrap()
            .expect("Write läuft nach der Kopie durch");
        assert_eq!(
            recorded.lock().unwrap().len(),
            1,
            "genau ein SENDUPDATE, nichts verloren"
        );
    }

    /// Spec `spielzeiten-prognose` (E3): Eine Ergebniskorrektur überschreibt
    /// den Ende-Stempel nicht; E11: eine Aufgabe zählt nicht als regulär.
    #[tokio::test]
    async fn process_result_ueberschreibt_den_ende_stempel_nicht() {
        let (port, _recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        // Das Ende steht schon (z. B. frühere Wertung) …
        ctx.tablet
            .match_times_store()
            .stamp_finished(42, false, 123);
        // … eine Korrektur mit anderem Ergebnis ändert daran nichts.
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 17)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        let e = ctx.tablet.match_times_store().entry(42).unwrap();
        assert_eq!(e.finished_ms, Some(123));
        assert!(!e.regular, "die Erst-Einstufung bleibt");
    }

    /// Spec `spielzeiten-prognose` (E11): Aufgabe (retired) stempelt das
    /// Ende, zählt aber nicht als regulärer Messwert.
    #[tokio::test]
    async fn process_result_aufgabe_ist_kein_regulaerer_messwert() {
        let (port, _recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let mut body = body_with(&[(21, 10), (5, 2)]);
        body.retired = true;
        body.winner = Some(1);
        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);
        let e = ctx.tablet.match_times_store().entry(42).unwrap();
        assert!(e.finished_ms.is_some());
        assert!(!e.regular, "Aufgabe → kein Messwert für die Statistik");
    }

    /// Review-Befund 2026-08-16: Ein manuelles Ergebnis für ein Spiel, das
    /// nicht (mehr) auf einem Feld steht, muss die Dauer trotzdem tragen —
    /// nur Feldfreigabe, Auschecken und Endzeit hängen am Feld.
    #[test]
    fn ein_manuelles_ergebnis_ohne_feld_traegt_trotzdem_die_dauer() {
        let mut m = match_on_court();
        m.court_id = None;
        m.court = None;
        let u = build_manual_result_update(
            &m,
            vec![(21, 10), (21, 15)],
            Some(1_000),
            1_000 + 40 * 60_000,
            None,
        )
        .unwrap();
        assert_eq!(u.duration_mins, 40);
        assert_eq!(u.free_court_id, None, "kein Feld freizugeben");
        assert_eq!(u.end_ts_ms, None, "kein Spielende je Spieler ohne Feld");
        assert!(u.player_ids.is_empty());
    }

    /// Spec `spielzeiten-prognose` (E1): Auch ein über das TABLET gemeldeter
    /// Walkover sendet `Duration: 0` — kampflos wurde nicht gespielt.
    #[tokio::test]
    async fn process_result_walkover_sendet_dauer_null() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        ctx.tablet.match_times_store().reconcile(
            &[(42, "A", "HE", "")],
            &std::collections::HashSet::new(),
            now_ms().saturating_sub(2_400_000),
        );
        let mut body = body_with(&[]);
        body.walkover = true;
        body.winner = Some(1);
        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);
        let reqs = recorded.lock().unwrap();
        assert_eq!(int(&match_fields(&reqs[0]), "Duration"), Some(0));
    }

    /// Review-Befund 2026-08-16: Eine Korrektur rechnet mit dem
    /// URSPRÜNGLICHEN Ende (E3-Stempel), nicht mit „jetzt" — sonst
    /// überschriebe sie eine korrekte BTP-Duration mit Stunden.
    #[tokio::test]
    async fn eine_korrektur_rechnet_mit_dem_urspruenglichen_ende() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let start = now_ms().saturating_sub(7_200_000); // vor 2 h zugewiesen
        ctx.tablet.match_times_store().reconcile(
            &[(42, "A", "HE", "")],
            &std::collections::HashSet::new(),
            start,
        );
        // Ursprüngliches Ende nach 40 Minuten.
        ctx.tablet
            .match_times_store()
            .stamp_finished(42, true, start + 40 * 60_000);
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 17)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        let reqs = recorded.lock().unwrap();
        assert_eq!(int(&match_fields(&reqs[0]), "Duration"), Some(40));
    }

    /// Review-Befund 2026-08-16 (bestätigt, Runde 3): Eine irrtümliche
    /// NICHT-reguläre Wertung (Backend/TL-Web, z. B. fürs falsche Spiel
    /// während einer Störung) darf dem später eintreffenden ECHTEN
    /// Tablet-Ergebnis nicht ihr altes Ende unterschieben — sonst gingen
    /// `Duration: 0` und eine rückdatierte `LastTimeOnCourt` nach BTP
    /// (Phantom-Mindestpause). Der Tablet-Pfad vertraut deshalb nur einem
    /// REGULÄREN Erst-Stempel als Korrektur-Anker.
    #[tokio::test]
    async fn eine_fremde_backend_wertung_datiert_das_tablet_ende_nicht_zurueck() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let start = now_ms().saturating_sub(40 * 60_000);
        ctx.tablet.match_times_store().reconcile(
            &[(42, "A", "HE", "")],
            &std::collections::HashSet::new(),
            start,
        );
        // Irrtümlicher manueller Stempel, eine Stunde VOR dem Bruttostart.
        ctx.tablet
            .match_times_store()
            .stamp_finished(42, false, start.saturating_sub(3_600_000));
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        let reqs = recorded.lock().unwrap();
        assert_eq!(
            int(&match_fields(&reqs[0]), "Duration"),
            Some(40),
            "Ende = jetzt — der fremde Stempel zählt nicht"
        );
    }

    /// Review-Befund 2026-08-16: Ein über Nacht auf dem Feld „geparktes"
    /// Spiel (Mehrtages-Turnier) darf keine absurde Duration nach BTP
    /// melden — jenseits der Plausibilitätsgrenze gilt „unbekannt" (0).
    #[tokio::test]
    async fn eine_unplausible_dauer_geht_als_unbekannt_nach_btp() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        ctx.tablet.match_times_store().reconcile(
            &[(42, "A", "HE", "")],
            &std::collections::HashSet::new(),
            now_ms().saturating_sub(16 * 3_600_000), // gestern Abend
        );
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        let reqs = recorded.lock().unwrap();
        assert_eq!(int(&match_fields(&reqs[0]), "Duration"), Some(0));
    }

    /// A2 / ADR 0017: `ownership_active` spiegelt exakt den Legacy-Schalter.
    /// Default (`reconnect_legacy_rev = false`) → Ownership aktiv, das Tablet
    /// folgt der server-berechneten Autorität. Legacy an → `ownership_active`
    /// false, das Tablet fällt auf seine rev-Logik zurück (Laufzeit-Rollback).
    #[test]
    fn ownership_active_reflects_legacy_flag() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.reconnect_legacy_rev, "Default: Ownership-Verhalten");
        assert!(ownership_active(&cfg), "Default → Ownership aktiv");
        cfg.reconnect_legacy_rev = true;
        assert!(
            !ownership_active(&cfg),
            "Legacy an → Ownership inaktiv (rev)"
        );
    }

    /// Finalisiert-Gate (A2 / ADR 0017, Regel b): Ist das Match des Felds in
    /// BTP finalisiert (per Hand fertig eingegeben), verwirft `handle_score`
    /// einen nachlaufenden Score fürs selbe Match — das Hand-Ergebnis wird
    /// nicht überbügelt. Ein Score mit fremder/0-matchId bleibt vom Gate
    /// unberührt (greift dort nur der bestehende Stale-Filter).
    #[tokio::test]
    async fn handle_score_drops_score_of_finalized_match() {
        let ctx = make_ctx(1); // toter Port — es kommt nie zu BTP/Netz
        ctx.tablet.record_score(101, 42, vec![(21, 10)]);
        // Match 42 auf Feld 101 ist in BTP finalisiert.
        ctx.tablet.mark_finalized(101, 42);
        // Nachzügler fürs finalisierte Match 42 → verworfen (kein Push, kein
        // Überschreiben des Hand-Ergebnisses).
        handle_score(101, 21, 15, &[], 42, false, &ctx).await;
        assert_eq!(
            ctx.tablet.monitor_court(101).sets,
            vec![(21, 10)],
            "finalisiertes Match: nachlaufender Score verworfen"
        );
    }

    /// Nachschub-Queue (A5): Schlägt der BTP-Write fehl, landet der
    /// komplette MatchUpdate in der Queue — der Sync-Loop reicht ihn nach,
    /// sobald BTP wieder antwortet.
    /// „BTP nur lesen“: Das Tablet bekommt eine DAUERHAFTE Absage mit dem
    /// Grund (kein „wird wiederholt, bis es ankommt“ alle 5 s), nichts landet
    /// im Nachschub, und das Spielende wird nicht gestempelt.
    #[tokio::test]
    async fn process_result_bei_nur_lesen_dauerhaft_abgelehnt() {
        let mut ctx = make_ctx(1);
        ctx.config.btp_nur_lesen = true;
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(!resp.ok);
        assert!(resp.permanent, "Tablet soll aufhören zu wiederholen");
        assert_eq!(resp.error.as_deref(), Some(crate::quelle::NUR_LESEN_TEXT));
        assert!(ctx.tablet.btp_retries().is_empty());
        assert!(ctx
            .tablet
            .match_times_store()
            .entry(42)
            .and_then(|e| e.finished_ms)
            .is_none());
    }

    #[tokio::test]
    async fn process_result_failure_queues_btp_retry() {
        let ctx = make_ctx(1); // Port 1: Verbindung wird sofort abgewiesen
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        // Der Write ist gescheitert, das ERGEBNIS aber angenommen: Es liegt
        // in der (persistenten) Nachschub-Queue, und der Sync-Loop reicht es
        // nach. Dem Tablet „abgelehnt" zu melden, hieße es an etwas kleben zu
        // lassen, das der Turnier-PC längst sicher verwahrt (Feldtest
        // 22.08.2026: Tablets, die ein Spiel nicht abschließen konnten).
        assert!(resp.ok, "eingereiht heißt angenommen");
        assert!(!resp.permanent);
        let q = ctx.tablet.btp_retries();
        assert_eq!(q.len(), 1, "Fehlschlag ist eingereiht");
        assert_eq!(q[0].update.btp_match_id, 42);
        assert_eq!(q[0].update.sets, vec![(21, 10), (21, 15)]);
        assert!(q[0].enqueued_ms > 0, "Bezugszeitpunkt = Spielende gesetzt");
    }

    #[tokio::test]
    async fn process_result_prueft_die_ballzahl_des_tablets() {
        // Spec tablet-ballzaehler, R5. Port 1 weist ab → der fertige
        // MatchUpdate landet in der Nachschub-Queue und ist dort ablesbar.
        // In BTP steht am Spiel schon die Handzahl 2.
        let lauf = |schalter: bool, gemeldet: Option<u32>, walkover: bool| async move {
            let dir = tempfile::tempdir().unwrap();
            let mut m = match_on_court();
            m.shuttles = 2;
            let mut ctx = make_ctx_with(1, m);
            ctx.config_path = dir.path().join("config.json");
            let cfg = AppConfig {
                shuttle_counter: schalter,
                ..AppConfig::default()
            };
            std::fs::write(&ctx.config_path, serde_json::to_string(&cfg).unwrap()).unwrap();
            let mut body = body_with(&[(21, 10), (21, 15)]);
            body.shuttles = gemeldet;
            if walkover {
                body.sets.clear();
                body.walkover = true;
                body.winner = Some(1);
            }
            let resp = process_result(&ctx, &body).await;
            assert!(resp.ok, "das Ergebnis selbst wird immer angenommen");
            ctx.tablet.btp_retries()[0].update.shuttles
        };
        assert_eq!(lauf(true, Some(7), false).await, 7, "gültig → übernommen");
        assert_eq!(lauf(true, Some(0), false).await, 0, "0 ist eine Angabe");
        assert_eq!(lauf(true, Some(100), false).await, 2, "zu groß → BTP-Wert");
        assert_eq!(lauf(true, None, false).await, 2, "altes Tablet → BTP-Wert");
        assert_eq!(lauf(false, Some(7), false).await, 2, "Schalter aus");
        assert_eq!(lauf(true, Some(7), true).await, 2, "kampflos zählt nicht");
    }

    #[tokio::test]
    async fn ein_unmoegliches_ergebnis_wird_dauerhaft_abgelehnt() {
        // Feldtest 22.08.2026: Tablets zählten weiter, konnten aber nicht
        // abschließen — und zeigten dabei „wird automatisch wiederholt, bis
        // es ankommt". Ein Satz, der nicht zur Zählweise passt, wird aber
        // auch beim hundertsten Versuch abgelehnt: Die Ablehnung hängt allein
        // am Payload. Das muss das Tablet erkennen können.
        let ctx = make_ctx(1);
        let resp = process_result(&ctx, &body_with(&[(21, 10), (13, 8)])).await;
        assert!(!resp.ok);
        assert!(
            resp.permanent,
            "unspielbarer Satz ⇒ Wiederholen hilft nie: {:?}",
            resp.error
        );
        assert!(
            ctx.tablet.btp_retries().is_empty(),
            "ein abgelehntes Ergebnis wird nicht eingereiht"
        );
    }

    // ── „Überholt" (Spec tablet-stand-robust, Regel C; AK18–AK21) ──────

    /// Stand: Match 42 ist in BTP beendet (Sieger steht) und liegt nicht
    /// mehr auf Feld 101; dort liegt `auf_dem_feld` (oder nichts).
    fn ctx_beendet(auf_dem_feld: Option<i64>, sieger: Option<u8>) -> ServerCtx {
        let ctx = make_ctx(1);
        let mut alt = match_on_court();
        alt.status = MatchStatus::Finished;
        alt.court = None;
        alt.court_id = None;
        alt.winner = sieger;
        let mut matches = vec![alt];
        if let Some(id) = auf_dem_feld {
            let mut neu = match_on_court();
            neu.id = id;
            matches.push(neu);
        }
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches,
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        ctx
    }

    #[tokio::test]
    async fn process_result_ueberholt_wenn_match_beendet_und_nicht_auf_dem_feld() {
        // AK18: Hand-Ergebnis in BTP, das Feld ist leer oder trägt schon
        // das nächste Spiel — in beiden Fällen ist der alte Auftrag überholt.
        for auf_dem_feld in [None, Some(43)] {
            let ctx = ctx_beendet(auf_dem_feld, Some(1));
            let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
            assert!(resp.superseded, "Feld: {auf_dem_feld:?}, {:?}", resp.error);
            assert_eq!(resp.error.as_deref(), Some(UEBERHOLT_TEXT));
            assert!(ctx.tablet.btp_retries().is_empty(), "nichts eingereiht");
        }
    }

    #[tokio::test]
    async fn process_result_ueberholt_ist_nie_ok() {
        let ctx = ctx_beendet(Some(43), Some(2));
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(resp.superseded);
        assert!(!resp.ok, "kein Annahme-Weg (R5)");
        assert!(!resp.permanent, "und keine Aussage über den Payload");
        // Auch ein unspielbarer Payload fürs alte Spiel ist nur überholt —
        // geprüft wird er gar nicht mehr.
        let resp = process_result(&ctx, &body_with(&[(21, 10), (13, 8)])).await;
        assert!(resp.superseded && !resp.ok && !resp.permanent);
    }

    #[tokio::test]
    async fn process_result_nicht_ueberholt_wenn_match_ohne_ergebnis_vom_feld() {
        // AK19: Das Spiel wurde ohne Ergebnis vom Feld genommen (zurück in
        // die Warteliste) — das Ergebnis des Tablets wird noch gebraucht.
        let ctx = ctx_beendet(Some(43), Some(1));
        let mut snap_matches = vec![match_on_court(), match_on_court()];
        snap_matches[0].status = MatchStatus::Scheduled;
        snap_matches[0].court = None;
        snap_matches[0].court_id = None;
        snap_matches[1].id = 43;
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: snap_matches,
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(!resp.ok && !resp.superseded && !resp.permanent);

        // „Beendet" ohne Sieger (BTP mitten in der Eingabe) reicht nicht.
        let ctx = ctx_beendet(None, None);
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(!resp.ok && !resp.superseded && !resp.permanent);

        // Ein Spiel, das BTP gar nicht kennt, ebenso.
        let ctx = ctx_beendet(None, Some(1));
        let mut fremd = body_with(&[(21, 10), (21, 15)]);
        fremd.match_id = 999;
        let resp = process_result(&ctx, &fremd).await;
        assert!(!resp.ok && !resp.superseded && !resp.permanent);
    }

    #[tokio::test]
    async fn process_result_wiedereroeffnetes_match_nimmt_korrektur_an() {
        // AK21: Liegt das Spiel (wieder) auf dem Feld, greift „überholt"
        // nie — auch wenn BTP noch einen Sieger aus dem ersten Ergebnis
        // führt. Die Korrektur läuft den normalen Weg.
        let (port, _recorded) = spawn_mock_btp().await;
        let mut m = match_on_court();
        m.winner = Some(1);
        let ctx = make_ctx_with(port, m);
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        assert!(!resp.superseded);
    }

    #[tokio::test]
    async fn ein_fehlender_snapshot_bleibt_wiederholbar() {
        // Gegenstück: „Kein Match auf diesem Court" hängt am Zustand des
        // Turnier-PCs, nicht am Ergebnis — beim nächsten BTP-Poll kann es
        // klappen. Das Tablet muss weiter wiederholen, sonst würfe ein noch
        // nicht geladener Snapshot ein fertiges Ergebnis weg.
        let ctx = make_ctx(1);
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: Vec::new(), // BTP noch nicht geladen
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(!resp.ok);
        assert!(
            !resp.permanent,
            "zustandsabhängige Ablehnung bleibt wiederholbar"
        );
        // AK20: … und auch nicht „überholt" — ein leerer Snapshot weiß
        // nichts über das Spiel.
        assert!(!resp.superseded);
    }

    /// Nach einem Ergebnis gibt `process_result` das Feld in BTP frei — seit
    /// dem Regressions-Fix (Turnier 17.07.2026) in EINEM kombinierten
    /// SENDUPDATE zusammen mit dem Ergebnis: Der frühere zweite, „nackte"
    /// Match-Knoten konnte das Ergebnis in BTP wieder entwerten.
    #[tokio::test]
    async fn process_result_frees_court_in_btp() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);

        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(
            resp.ok,
            "Ergebnis sollte erfolgreich sein: {:?}",
            resp.error
        );

        let reqs = recorded.lock().unwrap();
        assert_eq!(reqs.len(), 1, "Ergebnis + Feldfreigabe = EIN SENDUPDATE");

        // Der eine SENDUPDATE trägt beides: Feldfreigabe (Court 101 OHNE
        // MatchID, Match.CourtID=0) UND das vollständige Ergebnis inkl.
        // `Status` (Abschluss-Trigger, Regression v0.9.103).
        let upd = xml::find(&reqs[0], "Update").expect("Update");
        let tour = xml::find(upd.children(), "Tournament").expect("Tournament");
        let courts = xml::find(tour.children(), "Courts").expect("Courts-Block (Feldfreigabe)");
        let court = xml::find(courts.children(), "Court").expect("Court");
        assert_eq!(int(court.children(), "ID"), Some(101));
        assert!(
            xml::find(court.children(), "MatchID").is_none(),
            "frei = Court ohne MatchID"
        );
        let matches = xml::find(tour.children(), "Matches").expect("Matches");
        let mnode = xml::find(matches.children(), "Match").expect("Match");
        // Das Match BEHÄLT seine echte CourtID (Turnier-Doku „wo wurde
        // gespielt", Tilo-Feedback 19.07.) — frei wird nur der Court-Block.
        assert_eq!(int(mnode.children(), "CourtID"), Some(101));
        assert_eq!(int(mnode.children(), "Winner"), Some(1));
        assert_eq!(int(mnode.children(), "Status"), Some(0));
        assert!(
            xml::find(mnode.children(), "Sets").is_some(),
            "Sätze müssen im kombinierten Request stehen"
        );
        // Spielende je Spieler: Players-Block mit LastTimeOnCourt +
        // CheckedIn=false für alle Spieler des Matches.
        let players = xml::find(tour.children(), "Players").expect("Players-Block (Spielende)");
        assert!(!players.children().is_empty());
        for p in players.children() {
            assert!(xml::find(p.children(), "LastTimeOnCourt").is_some());
            assert_eq!(
                xml::find(p.children(), "CheckedIn").and_then(|n| n.value()?.as_bool()),
                Some(false)
            );
        }
    }

    /// Punktverlauf (AK-13): Ein erfolgreiches Ergebnis finalisiert den
    /// aufgezeichneten Verlauf — bei Aufgabe mit Kennzeichnung; danach
    /// nimmt der Store keine Rallies mehr an. Ohne Aufzeichnung (Papier)
    /// entsteht kein Geister-Eintrag.
    #[tokio::test]
    async fn process_result_finalizes_timeline() {
        let (port, _recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        // Verlauf wie vom Tablet gezählt (Match 42 aus body_with).
        assert!(ctx.tablet.timeline_store().apply_rally(42, 1, 1, "A", 1, 0));

        let mut body = body_with(&[(21, 10), (5, 2)]);
        body.retired = true;
        body.winner = Some(1);
        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);

        let tl = ctx.tablet.timeline_store().timeline(42).expect("Verlauf");
        assert!(tl.finished && tl.retired, "finalisiert + Aufgabe markiert");
        assert!(
            !ctx.tablet.timeline_store().apply_rally(42, 1, 2, "B", 1, 1),
            "nach Abschluss keine Rallies mehr"
        );
        // Papier-Spiel ohne Aufzeichnung: finalize legt nichts an.
        assert!(ctx.tablet.timeline_store().timeline(999).is_none());
    }

    /// Der Zettel wird am selben Ergebnisweg abgeschlossen wie der
    /// Punktverlauf — aber mit **eigenem** Store, weil ein Match
    /// Ereignisse ohne Punktverlauf haben kann (Karte vor dem ersten
    /// Ballwechsel, ADR 0037).
    #[tokio::test]
    async fn process_result_finalizes_sheet() {
        let (port, _recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);

        // Nur eine Karte, KEIN Ballwechsel — genau der Fall, den der
        // Punktverlauf nicht abbilden kann.
        let karte = relay_proto::MatchEvent {
            id: "ff01".into(),
            seq: 1,
            set: 1,
            after_n: 0,
            score_a: 0,
            score_b: 0,
            ts_ms: 1_755_600_000_000,
            kind: relay_proto::EventKind::CardYellow,
            team: 1,
            player: 0,
            receiver_team: 0,
            receiver_player: 0,
            phase: relay_proto::Phase::PreMatch,
            retracts: String::new(),
        };
        assert!(ctx.tablet.sheet_store().apply_event(42, karte));
        assert!(ctx.tablet.timeline_store().timeline(42).is_none());

        let mut body = body_with(&[(21, 10), (5, 2)]);
        body.retired = true;
        body.winner = Some(1);
        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);

        let sheet = ctx.tablet.sheet_store().sheet(42).expect("Zettel");
        assert!(sheet.finished && sheet.retired, "finalisiert + Aufgabe");
        assert_eq!(sheet.events.len(), 1, "das Ereignis bleibt erhalten");

        // Papier-Spiel ohne Erfassung: finalize legt nichts an.
        assert!(ctx.tablet.sheet_store().sheet(999).is_none());
    }

    /// Der Zettel darf nirgends zwischengelagert werden: Er trägt Namen
    /// UND Sanktionsmarker, und der eingebettete Server ist im ganzen
    /// Turnier-WLAN erreichbar (Security-Review E5).
    #[tokio::test]
    async fn scoresheet_route_setzt_no_store_und_deckelt_die_kennungen() {
        // Der Deckel steht vor jeder Arbeit je Kennung.
        assert_eq!(parse_sheet_ids("42"), Some(vec![42]));
        let genau: String = (1..=relay_proto::MAX_SHEETS_PER_DOC)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_sheet_ids(&genau).is_some());
        let zu_viele: String = (1..=relay_proto::MAX_SHEETS_PER_DOC + 1)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(
            parse_sheet_ids(&zu_viele).is_none(),
            "41 Kennungen abweisen"
        );
        assert!(parse_sheet_ids("0").is_none());
        assert!(parse_sheet_ids("-1").is_none());
        assert!(parse_sheet_ids("42,abc").is_none());
        assert!(parse_sheet_ids("../../etc").is_none());
        assert!(parse_sheet_ids("").is_none());
    }

    /// Der **Vorabzettel** ist ein eigener Modus, keine Verhaltensänderung
    /// des bestehenden Abrufs: Dasselbe Spiel ohne jede Aufzeichnung
    /// liefert normal weiterhin nichts (→ 404) und vorab ein vollständiges
    /// Blatt (Spec `schiedsrichterzettel-autodruck`, E2).
    #[tokio::test]
    async fn vorabzettel_liefert_ein_blatt_wo_der_normalabruf_404_bleibt() {
        use crate::tablet::scoresheet::{html_fuer, Modus};
        let ctx = make_ctx(1);

        assert!(
            html_fuer(&ctx.tablet, None, Modus::Normal, &[42]).is_none(),
            "ohne Aufzeichnung gibt es keinen Archivzettel"
        );

        let html = html_fuer(&ctx.tablet, None, Modus::Vorab, &[42])
            .expect("der Vorabzettel muss auch ohne Aufzeichnung ein Blatt liefern");
        assert!(html.contains("Schiedsrichter"), "Kopf fehlt");
        assert!(html.contains("Referee"), "Unterschriftszeile fehlt");
        // Genau eine Seite: sechs leere Blöcke, keine Anhangseite.
        assert_eq!(html.matches("<section class=\"blatt").count(), 1);

        // Ein Spiel außerhalb des Snapshots bleibt auch vorab ohne Blatt —
        // die Kopfangaben kämen sonst aus dem Nichts.
        assert!(html_fuer(&ctx.tablet, None, Modus::Vorab, &[999]).is_none());
    }

    /// Die Lesart des Abfrage-Teils: Nur ausdrückliche Zustimmung schaltet
    /// den Vorabzettel ein, ein Tippfehler bedeutet „wie bisher".
    #[test]
    fn vorab_query_ist_streng_aber_gutmuetig() {
        use crate::tablet::scoresheet::Modus;
        let q = |v: Option<&str>| {
            SheetQuery {
                vorab: v.map(str::to_string),
            }
            .modus()
        };
        assert_eq!(q(Some("1")), Modus::Vorab);
        assert_eq!(q(Some("true")), Modus::Vorab);
        assert_eq!(q(Some(" ja ")), Modus::Vorab);
        assert_eq!(q(None), Modus::Normal);
        assert_eq!(q(Some("0")), Modus::Normal);
        assert_eq!(q(Some("vielleicht")), Modus::Normal);
    }

    /// Aufgabe vom Tablet: der EINE kombinierte SENDUPDATE trägt
    /// `ScoreStatus=2` + `Status` + Feldfreigabe (Courts-Block; das Match
    /// behält seine CourtID) — Sonderfall aus dem Turnier-Befund 17.07.2026.
    #[tokio::test]
    async fn process_result_retired_combines_result_and_court_release() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);

        let mut body = body_with(&[(21, 10), (5, 2)]);
        body.retired = true;
        body.winner = Some(1);
        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);

        let reqs = recorded.lock().unwrap();
        assert_eq!(reqs.len(), 1, "auch bei Aufgabe genau EIN SENDUPDATE");
        let m = match_fields(&reqs[0]);
        assert_eq!(int(&m, "Winner"), Some(1));
        assert_eq!(int(&m, "ScoreStatus"), Some(2), "2 = Aufgabe");
        assert_eq!(int(&m, "Status"), Some(0));
        assert_eq!(int(&m, "CourtID"), Some(101), "echte CourtID bleibt");
        let upd = xml::find(&reqs[0], "Update").unwrap();
        let tour = xml::find(upd.children(), "Tournament").unwrap();
        let courts = xml::find(tour.children(), "Courts").expect("Feldfreigabe im selben Request");
        let court = xml::find(courts.children(), "Court").unwrap();
        assert_eq!(int(court.children(), "ID"), Some(101));
    }

    /// Sieger wird aus den Sätzen abgeleitet (Team 2 gewinnt 0:2) und als
    /// `Winner=2`, `ScoreStatus=0`, mit beiden Sätzen nach BTP geschrieben.
    #[tokio::test]
    async fn result_winner_derived_from_sets() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);

        let resp = process_result(&ctx, &body_with(&[(10, 21), (15, 21)])).await;
        assert!(resp.ok, "{:?}", resp.error);

        let reqs = recorded.lock().unwrap();
        let m = match_fields(&reqs[0]);
        assert_eq!(int(&m, "Winner"), Some(2), "Team 2 gewinnt");
        assert_eq!(int(&m, "ScoreStatus"), Some(0), "regulär ausgespielt");
        let sets = xml::find(&m, "Sets").expect("Sets");
        assert_eq!(sets.children().len(), 2, "beide Sätze übertragen");
    }

    /// Ein Satz über dem Deckel wird abgelehnt — auch vom Tablet.
    ///
    /// Aus dem Betrieb gemeldet: In einem Turnier, das bis 15 mit Deckel 21
    /// spielt, ließ sich am Tablet über „Ergebnis eintragen" ein 27:25
    /// speichern. Die Prüfung gab es längst, sie hing aber nur am Weg der
    /// Turnierleitung; der Tablet-Weg verließ sich darauf, dass die Seite
    /// selbst nichts Ungültiges zählen lässt. Für getippte Ergebnisse gilt
    /// das nicht — und ein falscher Satz wandert von hier direkt nach BTP
    /// und in den Liveticker.
    #[tokio::test]
    async fn a_set_beyond_the_cap_is_rejected_from_the_tablet_too() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx_scoring(
            port,
            ScoringFormat {
                best_of: 3,
                target_score: 15,
                cap_score: 21,
                interval_at: Some(8),
            },
        );

        let resp = process_result(&ctx, &body_with(&[(27, 25), (15, 9)])).await;

        assert!(!resp.ok, "27:25 darf bei Deckel 21 nicht durchgehen");
        let text = resp.error.unwrap_or_default();
        assert!(text.contains("27:25"), "der Grund nennt den Satz: {text}");
        assert!(
            recorded.lock().unwrap().is_empty(),
            "nichts darf nach BTP gegangen sein"
        );
    }

    /// Ein regulärer Satz nach demselben Format geht durch — sonst prüfte der
    /// Test oben nur, dass überhaupt etwas abgelehnt wird.
    #[tokio::test]
    async fn a_valid_set_for_the_format_still_passes() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx_scoring(
            port,
            ScoringFormat {
                best_of: 3,
                target_score: 15,
                cap_score: 21,
                interval_at: Some(8),
            },
        );

        // 21:20 ist am Deckel erlaubt (dort genügt ein Punkt Vorsprung).
        let resp = process_result(&ctx, &body_with(&[(15, 9), (21, 20)])).await;

        assert!(resp.ok, "{:?}", resp.error);
        assert_eq!(recorded.lock().unwrap().len(), 1);
    }

    /// Bei einer **Aufgabe** darf der Satz unfertig sein — jemand hört mitten
    /// im Spiel auf, und genau dieser Stand gehört nach BTP.
    #[tokio::test]
    async fn a_retirement_may_carry_an_unfinished_set() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx_scoring(
            port,
            ScoringFormat {
                best_of: 3,
                target_score: 15,
                cap_score: 21,
                interval_at: Some(8),
            },
        );
        let mut body = body_with(&[(15, 9), (3, 5)]);
        body.retired = true;
        body.winner = Some(2);

        let resp = process_result(&ctx, &body).await;

        assert!(resp.ok, "{:?}", resp.error);
        assert_eq!(recorded.lock().unwrap().len(), 1);
    }

    /// Aufgabe (Retired): Sieger explizit, `ScoreStatus=2`.
    #[tokio::test]
    async fn result_retired_sets_score_status_2() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let mut body = body_with(&[(21, 10), (5, 11)]);
        body.retired = true;
        body.winner = Some(1);

        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);

        let reqs = recorded.lock().unwrap();
        let m = match_fields(&reqs[0]);
        assert_eq!(int(&m, "Winner"), Some(1));
        assert_eq!(int(&m, "ScoreStatus"), Some(2), "Aufgabe");
    }

    /// Kampflos (Walkover): `ScoreStatus=1`, Satzliste wird verworfen.
    #[tokio::test]
    async fn result_walkover_clears_sets() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        let mut body = body_with(&[(21, 10), (21, 15)]); // Sätze werden ignoriert
        body.walkover = true;
        body.winner = Some(2);

        let resp = process_result(&ctx, &body).await;
        assert!(resp.ok, "{:?}", resp.error);

        let reqs = recorded.lock().unwrap();
        let m = match_fields(&reqs[0]);
        assert_eq!(int(&m, "Winner"), Some(2));
        assert_eq!(int(&m, "ScoreStatus"), Some(1), "Kampflos");
        let sets = xml::find(&m, "Sets").expect("Sets");
        assert!(sets.children().is_empty(), "Kampflos verwirft Sätze");
    }

    // ── Idempotenz (Hebel B, Teil c): Retry auf geräumtem/gewechseltem Feld ──

    /// Setzt den Snapshot auf genau diese Matches (Feld „1"), sonst leer —
    /// simuliert einen frischen BTP-Poll. Leere Liste = Feld geräumt.
    fn set_matches(ctx: &ServerCtx, matches: Vec<BtpMatch>) {
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches,
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
    }

    /// Ein „zuletzt-geschrieben"-Merker für Match 42 (nur die entscheidenden
    /// Felder zählen für den Idempotenz-Vergleich).
    fn merker_update(
        sets: Vec<(i64, i64)>,
        team1_won: bool,
        score_status: i64,
    ) -> proto::MatchUpdate {
        proto::MatchUpdate {
            btp_match_id: 42,
            draw_id: 7,
            planning_id: 1001,
            sets,
            team1_won,
            duration_mins: 0,
            netto_mins: None,
            score_status,
            free_court_id: Some(101),
            player_ids: vec![],
            end_ts_ms: None,
            officials: None,
            shuttles: 0,
        }
    }

    /// (1) Erfolgreicher Write, Feld danach geräumt, **identischer** Retry →
    /// `ok` (nicht „Kein Match auf diesem Court") → das Tablet löscht sein
    /// pendingResult, der Retry stoppt.
    #[tokio::test]
    async fn idempotent_retry_on_cleared_court_is_acked() {
        let (port, _rec) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        // 1. Erfolgreicher Write (setzt den Merker via write_result_settled).
        assert!(
            process_result(&ctx, &body_with(&[(21, 10), (21, 15)]))
                .await
                .ok
        );
        // BTP-Poll nach dem Write: Feld geräumt (Match nicht mehr OnCourt).
        set_matches(&ctx, vec![]);
        // 2. Identischer Retry → quittiert.
        let retry = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(
            retry.ok,
            "identischer Retry auf geräumtem Feld quittiert: {:?}",
            retry.error
        );
    }

    /// (2) R5: Retry mit **abweichenden** Sätzen auf geräumtem Feld →
    /// **Fehler** (veraltete/falsche Einreichung, keine Falsch-Bestätigung).
    #[tokio::test]
    async fn diverging_retry_on_cleared_court_still_errors() {
        let (port, _rec) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        assert!(
            process_result(&ctx, &body_with(&[(21, 10), (21, 15)]))
                .await
                .ok
        );
        set_matches(&ctx, vec![]); // Feld geräumt, Snapshot ohne Sieger
                                   // Abweichende Sätze (Team 1 gewinnt weiter, aber andere Punkte).
        let resp = process_result(&ctx, &body_with(&[(21, 18), (21, 19)])).await;
        assert!(!resp.ok, "abweichender Payload darf nicht quittiert werden");
    }

    /// (3) Ein **genuin neues** Ergebnis auf einem noch belegten Feld läuft
    /// durch die normale Validierung + Write — die Idempotenz greift dort
    /// NICHT (auch wenn für das Match bereits ein Merker existiert).
    #[tokio::test]
    async fn genuine_new_result_on_occupied_court_writes_through() {
        let (port, recorded) = spawn_mock_btp().await;
        let ctx = make_ctx(port);
        // Vorheriger Write setzt den Merker; das Feld bleibt aber belegt
        // (Snapshot unverändert, Match 42 weiter OnCourt).
        assert!(
            process_result(&ctx, &body_with(&[(21, 10), (21, 15)]))
                .await
                .ok
        );
        // Abweichendes neues Ergebnis auf dem noch belegten Feld → Write.
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 18)])).await;
        assert!(resp.ok, "{:?}", resp.error);
        assert_eq!(
            recorded.lock().unwrap().len(),
            2,
            "beide Ergebnisse gingen als eigener SENDUPDATE nach BTP"
        );
    }

    /// (4) Liegt der Merker **älter** als das TTL, wird ein Retry wieder mit
    /// Fehler beantwortet — eine echte spätere Korrektur soll nicht als „schon
    /// erledigt" abgewürgt werden.
    #[tokio::test]
    async fn expired_marker_no_longer_acks_retry() {
        let ctx = make_ctx(1); // toter Port — es kommt zu keinem Write
        let old = now_ms().saturating_sub(RESULT_IDEMPOTENCY_TTL + 5_000);
        ctx.tablet
            .note_direct_btp_write(merker_update(vec![(21, 10), (21, 15)], true, 0), old);
        set_matches(&ctx, vec![]); // Feld geräumt, kein Sieger im Snapshot
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(!resp.ok, "Merker älter als TTL → Fehler statt ok");
    }

    /// (5) Feld hat gewechselt (`m.id` ≠ `match_id`), der Merker trägt das
    /// identische Alt-Ergebnis → `ok` (der Retry des alten Matches wird
    /// quittiert, auch wenn inzwischen ein anderes Match auf dem Feld steht).
    #[tokio::test]
    async fn identical_old_result_on_switched_court_is_acked() {
        let ctx = make_ctx(1); // toter Port — reine Idempotenz, kein Write
        ctx.tablet
            .note_direct_btp_write(merker_update(vec![(21, 10), (21, 15)], true, 0), now_ms());
        // Feld 101 ist inzwischen mit einem ANDEREN Match (99) belegt.
        let mut other = match_on_court();
        other.id = 99;
        set_matches(&ctx, vec![other]);
        // Retry des alten Match-42-Ergebnisses (body_with adressiert Match 42).
        let resp = process_result(&ctx, &body_with(&[(21, 10), (21, 15)])).await;
        assert!(
            resp.ok,
            "identischer Alt-Retry auf gewechseltem Feld quittiert: {:?}",
            resp.error
        );
    }

    /// (6) Regression zum Review-BLOCKER: Ein fertig geschriebenes Match trägt im
    /// BTP-Snapshot dauerhaft einen Sieger. Ein **abweichendes** (sieger-gleiches)
    /// Ergebnis auf dem geräumten Feld darf NICHT allein wegen der passenden
    /// Sieger-Seite quittiert werden (das wäre ein stiller Verlust einer echten
    /// TL-Korrektur) — ohne feldgenauen Merker liefert `settled_ok` `false`.
    #[tokio::test]
    async fn diverging_result_is_not_acked_by_snapshot_winner() {
        let ctx = make_ctx(1); // toter Port — kein Write, also KEIN Merker
                               // Snapshot: Match 42 ist fertig (Sieger Team 1) und NICHT mehr auf Feld
                               // 101 (geräumt) → match_for_court(101) == None → settled_ok-Pfad.
        let mut finished = match_on_court();
        finished.winner = Some(1);
        finished.status = MatchStatus::Finished;
        finished.court_id = None;
        set_matches(&ctx, vec![finished]);
        // Abweichende Sätze, aber Team 1 gewinnt weiter (Sieger-Seite passt).
        let resp = process_result(&ctx, &body_with(&[(21, 18), (21, 19)])).await;
        assert!(
            !resp.ok,
            "sieger-gleiches, aber abweichendes Ergebnis darf NICHT quittiert werden"
        );
    }

    // ── Ablehnungen: ungültige Ergebnisse werden NICHT nach BTP geschrieben ──
    // (process_result bricht vor jedem Netzwerkzugriff ab; toter Port genügt.)

    async fn rejected(body: ResultBody) -> super::ResultResponse {
        let ctx = make_ctx(1); // Port 1 wird nie kontaktiert
        process_result(&ctx, &body).await
    }

    #[tokio::test]
    async fn rejects_empty_sets_without_walkover_or_retired() {
        assert!(!rejected(body_with(&[])).await.ok);
    }

    #[tokio::test]
    async fn rejects_drawn_sets() {
        // 1:1 → kein Sieger ableitbar.
        assert!(!rejected(body_with(&[(21, 10), (10, 21)])).await.ok);
    }

    #[tokio::test]
    async fn rejects_too_many_sets() {
        let many: Vec<(i64, i64)> = (0..10).map(|_| (21, 0)).collect();
        assert!(!rejected(body_with(&many)).await.ok);
    }

    #[tokio::test]
    async fn rejects_invalid_set_score() {
        assert!(!rejected(body_with(&[(100, 0)])).await.ok);
    }

    #[tokio::test]
    async fn rejects_walkover_without_winner() {
        let mut b = body_with(&[]);
        b.walkover = true; // winner bleibt None
        assert!(!rejected(b).await.ok);
    }

    #[tokio::test]
    async fn rejects_retired_without_winner() {
        let mut b = body_with(&[(21, 10)]);
        b.retired = true; // winner bleibt None
        assert!(!rejected(b).await.ok);
    }

    #[tokio::test]
    async fn rejects_walkover_and_retired_together() {
        let mut b = body_with(&[]);
        b.walkover = true;
        b.retired = true;
        b.winner = Some(1);
        assert!(!rejected(b).await.ok);
    }

    #[tokio::test]
    async fn rejects_when_court_match_changed() {
        let mut b = body_with(&[(21, 10), (21, 12)]);
        b.match_id = 999; // anderes Match als auf dem Court (42)
        assert!(!rejected(b).await.ok);
    }

    #[tokio::test]
    async fn rejects_when_no_match_on_court() {
        let mut b = body_with(&[(21, 10), (21, 12)]);
        b.court_id = 999; // kein Match auf diesem Feld
        assert!(!rejected(b).await.ok);
    }

    // ───────────── Panel-Profile (Spec tl-web-panelsystem, ADR 0025) ────────

    /// `ServerCtx` mit einer `config.json` in einem eigenen Temp-Verzeichnis
    /// (nicht der geteilte `bts_test_config.json`-Pfad von [`make_ctx`], der
    /// bei parallel laufenden Tests kollidieren könnte) und den gegebenen
    /// Turnierleitungs-Geräten. Gibt das `TempDir` mit zurück, damit es nicht
    /// vor Testende gelöscht wird — sowie den geteilten `Arc<Mutex<AppConfig>>`,
    /// denselben, den `ServerCtx::mutate_app_config` benutzt (Lost-Update-
    /// Regressionstest unten braucht Zugriff darauf, um den zweiten,
    /// unabhängigen Schreibpfad — `commands::mutate_config_at` — auf
    /// demselben Schloss nachzustellen).
    fn make_tl_ctx(
        devices: Vec<crate::config::TlDevice>,
    ) -> (
        ServerCtx,
        Arc<std::sync::Mutex<AppConfig>>,
        tempfile::TempDir,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut config = AppConfig::default();
        config.tl_web.enabled = true;
        config.tl_web.devices = devices;
        config.save_to(&config_path).unwrap();

        let tablet = Arc::new(TabletState::default());
        let tmp = std::env::temp_dir();
        let shared_config = Arc::new(std::sync::Mutex::new(config.clone()));
        let ctx = ServerCtx::new(
            tablet,
            config,
            reqwest::Client::new(),
            tmp.clone(),
            config_path,
            dir.path().join("bts_test_assign_tl.json"),
            tmp,
            shared_config.clone(),
        );
        (ctx, shared_config, dir)
    }

    fn bearer_headers(token: &str) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        headers
    }

    fn tl_geraet(token: &str) -> crate::config::TlDevice {
        crate::config::TlDevice {
            id: "dev-s".into(),
            token: token.into(),
            label: "Suche".into(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        }
    }

    async fn status_und_text(r: Response) -> (StatusCode, String) {
        let status = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn tl_search_prueft_zugang_begriff_und_groesse() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_geraet("tok-s")]);
        let ctx = Arc::new(ctx);
        let body = |s: &str| axum::body::Bytes::from(s.to_string());

        let r = tl_search(
            State(ctx.clone()),
            axum::http::HeaderMap::new(),
            body(r#"{"q":"mü"}"#),
        )
        .await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        let r = tl_search(
            State(ctx.clone()),
            bearer_headers("falsch"),
            body(r#"{"q":"mü"}"#),
        )
        .await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

        let r = tl_search(
            State(ctx.clone()),
            bearer_headers("tok-s"),
            body(r#"{"q":"a"}"#),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let gross = format!(r#"{{"q":"{}"}}"#, "x".repeat(2000));
        let r = tl_search(State(ctx.clone()), bearer_headers("tok-s"), body(&gross)).await;
        assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let r = tl_search(
            State(ctx.clone()),
            bearer_headers("tok-s"),
            body(r#"{"q":"müller","candidates":true}"#),
        )
        .await;
        assert_eq!(r.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let (status, text) = status_und_text(r).await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["has_data"], false, "noch kein Turnier geladen");
    }

    #[tokio::test]
    async fn tl_state_lan_sets_active_profile_header_matching_device() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![crate::config::TlDevice {
            id: "dev-a".into(),
            token: "tok-a".into(),
            label: "Tablet A".into(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: "profil-wand".into(),
        }]);
        let response = tl_state(State(Arc::new(ctx)), bearer_headers("tok-a"))
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(X_TL_ACTIVE_PROFILE).unwrap(),
            "profil-wand"
        );
    }

    #[tokio::test]
    async fn tl_state_lan_no_header_leak_across_devices() {
        // Zwei Geräte mit unterschiedlichem Zugang UND unterschiedlichem
        // Profil, in derselben Testreihe abgefragt — jedes bekommt exakt
        // sein eigenes Profil im Header, nie das des anderen.
        let (ctx, _shared, _dir) = make_tl_ctx(vec![
            crate::config::TlDevice {
                id: "dev-a".into(),
                token: "tok-a".into(),
                label: "Tablet A".into(),
                created_at_ms: 1,
                hall: String::new(),
                profile_id: "profil-a".into(),
            },
            crate::config::TlDevice {
                id: "dev-b".into(),
                token: "tok-b".into(),
                label: "Tablet B".into(),
                created_at_ms: 1,
                hall: String::new(),
                profile_id: "profil-b".into(),
            },
        ]);
        let ctx = Arc::new(ctx);

        let response_a = tl_state(State(ctx.clone()), bearer_headers("tok-a"))
            .await
            .into_response();
        assert_eq!(
            response_a.headers().get(X_TL_ACTIVE_PROFILE).unwrap(),
            "profil-a"
        );

        let response_b = tl_state(State(ctx.clone()), bearer_headers("tok-b"))
            .await
            .into_response();
        assert_eq!(
            response_b.headers().get(X_TL_ACTIVE_PROFILE).unwrap(),
            "profil-b",
            "Gerät B darf niemals das Profil von Gerät A bekommen"
        );
    }

    /// Regressionstest für den kritischen Review-Fund am
    /// `AppState.config`/`ServerCtx.shared_config`-Umbau: **echtes**
    /// Temp-Verzeichnis, **echtes** Schreiben auf beiden Wegen — kein reiner
    /// Unit-Test einer isolierten Funktion (das täuschte beim vorherigen
    /// `commands::tests::keep_host_managed_fields_preserves_the_given_current_profiles`
    /// -Test (damals noch `save_config_keeps_live_edited_profiles`) Sicherheit
    /// vor, ohne die reale In-Memory/Platte-Divergenz abzubilden).
    ///
    /// Szenario: (a) ein TL speichert ein Panel-Profil über den Profil-Pfad
    /// (`tl::execute` → `execute_profile_action` → `ServerCtx
    /// ::mutate_app_config`) — genau der Weg, den `tl.html` beim Speichern
    /// eines Profils nimmt. (b) Direkt danach ändert der **bestehende**
    /// Tauri-Command-Schreibpfad (`commands::mutate_config_at`, die reale
    /// Kernlogik hinter `save_config`/`tl_device_add`/…) irgendeine andere
    /// Einstellung — auf demselben geteilten `Arc<Mutex<AppConfig>>`, wie
    /// es beide Wege in der echten App auch tun (`AppState.config` ==
    /// `ServerCtx.shared_config`). (c) Das Profil aus (a) muss danach
    /// sowohl auf der Platte als auch im geteilten In-Memory-Stand noch da
    /// sein — vorher (getrennte Schreibpfade: `mutate_app_config` direkt
    /// auf der Platte, `mutate_config` nur im veralteten In-Memory-Stand)
    /// hätte (b) das Profil aus (a) kommentarlos wieder gelöscht.
    /// Ein Turnier mit `n` Feldern in einer Halle — Grundlage der Sperr-Tests.
    fn snap_mit_feldern(halle: &str, ids: &[i64]) -> crate::btp::model::BtpSnapshot {
        let mut snap = crate::btp::model::BtpSnapshot {
            tournament_name: "Sperrtest".into(),
            rest_minutes: None,
            matches: Vec::new(),
            courts: ids.iter().map(|i| i.to_string()).collect(),
            locations: Vec::new(),
            court_infos: Vec::new(),
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        };
        if !halle.is_empty() {
            snap.locations.push(crate::btp::model::BtpLocation {
                id: 1,
                name: halle.to_string(),
            });
        }
        for id in ids {
            snap.court_infos.push(crate::btp::model::BtpCourt {
                id: *id,
                name: id.to_string(),
                location_id: if halle.is_empty() { None } else { Some(1) },
                sort_order: *id,
            });
        }
        snap
    }

    fn tl_device(id: &str) -> crate::config::TlDevice {
        crate::config::TlDevice {
            id: id.into(),
            token: format!("tok-{id}"),
            label: format!("Tablet {id}"),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        }
    }

    #[tokio::test]
    async fn kernbefehl_nur_vom_kern_zugang_und_der_kern_zugang_nur_kernbefehle() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2]));
        let ctx = Arc::new(ctx);
        let kern = relay_proto::TlAction::KernBefehl {
            befehl: serde_json::json!({"art": "aufruf_zuruecknehmen", "id": "bh-1", "konkurrenz": "HE", "spiel": 1}),
        };
        // Ein normales TL-Gerät darf keinen Kernbefehl senden.
        let r = crate::tablet::tl::execute(&ctx, &tl_device("a"), "op-1", 1, 0, kern.clone()).await;
        assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
        // Der Kern-Zugang darf nichts anderes — auch keinen Fernbefehl.
        let kern_geraet = crate::config::TlDevice {
            id: relay_proto::TL_GERAET_KERN.into(),
            token: "t".into(),
            ..Default::default()
        };
        for a in [
            relay_proto::TlAction::ReloadTablets,
            relay_proto::TlAction::ClearOfficialCall { court_id: 1 },
            relay_proto::TlAction::FreeCourt {
                court_id: 1,
                expect: relay_proto::CourtExpectation::Any,
            },
        ] {
            let r = crate::tablet::tl::execute(&ctx, &kern_geraet, "op-2", 1, 0, a).await;
            assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
        }
        // Bei einem BTP-Turnier gibt es keinen Kern: abgelehnt, nichts geschrieben.
        let r = crate::tablet::tl::execute(&ctx, &kern_geraet, "op-3", 1, 0, kern).await;
        assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
        // Und bei BTP kennt weder die Geräteliste noch der Relay-Spiegel den Kern-Zugang.
        let cfg = ctx.app_config();
        assert!(crate::tablet::tl::device_by_id(&cfg, relay_proto::TL_GERAET_KERN).is_none());
        assert!(crate::tablet::tl::auth_devices(&cfg)
            .iter()
            .all(|d| d.id != relay_proto::TL_GERAET_KERN));

        // Ein von Hand eingetragenes Gerät mit der reservierten Kennung
        // bekommt keinen Zugang — weder im LAN noch beim Relay.
        let (ctx2, _s2, _d2) = make_tl_ctx(vec![crate::config::TlDevice {
            id: relay_proto::TL_GERAET_KERN.into(),
            token: "tok-handarbeit".into(),
            ..tl_device("x")
        }]);
        let cfg2 = ctx2.app_config();
        assert!(crate::tablet::tl::authorize(&cfg2, "tok-handarbeit").is_none());
        assert!(crate::tablet::tl::auth_devices(&cfg2).is_empty());
    }

    #[tokio::test]
    async fn rueckzug_aus_dem_tl_web_nicht_vom_kern_zugang_und_nicht_bei_btp() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2]));
        let ctx = Arc::new(ctx);
        let kern_geraet = crate::config::TlDevice {
            id: relay_proto::TL_GERAET_KERN.into(),
            token: "t".into(),
            ..Default::default()
        };
        for aktion in [
            relay_proto::TlAction::BadhubRueckzug {
                entry_id: 1,
                ergebnisse: relay_proto::TlRueckzugErgebnisse::Behalten,
            },
            relay_proto::TlAction::BadhubRueckzugZuruecknehmen { entry_id: 1 },
        ] {
            // Der Kern-Zugang darf nur Kernbefehle — badhub schickt den
            // Rückzug als `kern_befehl`, nicht als TL-Aktion.
            let r =
                crate::tablet::tl::execute(&ctx, &kern_geraet, "op-1", 1, 0, aktion.clone()).await;
            assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
            assert!(
                r.error.as_deref().unwrap().contains("nur Kernbefehle"),
                "{r:?}"
            );
            // Bei BTP: abgelehnt, nichts geschrieben.
            let r = crate::tablet::tl::execute(&ctx, &tl_device("a"), "op-2", 1, 0, aktion).await;
            assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
            assert!(
                r.error.as_deref().unwrap().contains("badhub-Turnier"),
                "{r:?}"
            );
        }
        // Bei BTP reist keine Meldungsliste im TL-Zustand.
        let state = crate::tablet::tl::build_state(&ctx.tablet, &ctx.app_config(), 3, 0);
        assert!(state.badhub_meldungen.is_none());
        let json = serde_json::to_string(&state).unwrap();
        assert!(!json.contains("badhub_meldungen"));
    }

    #[tokio::test]
    async fn rueckgabe_an_badhub_nicht_vom_kern_zugang_und_nicht_bei_btp() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2]));
        let ctx = Arc::new(ctx);
        let aktion = relay_proto::TlAction::BadhubZurueckgeben;
        // Der Kern-Zugang darf die Steuerung nicht über den Turnier-PC
        // zurückgeben.
        let kern_geraet = crate::config::TlDevice {
            id: relay_proto::TL_GERAET_KERN.into(),
            token: "t".into(),
            ..Default::default()
        };
        let r = crate::tablet::tl::execute(&ctx, &kern_geraet, "op-1", 1, 0, aktion.clone()).await;
        assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
        assert!(
            r.error.as_deref().unwrap().contains("nur Kernbefehle"),
            "{r:?}"
        );
        // Ein TL-Gerät bei einem BTP-Turnier: abgelehnt, kein badhub-Kontakt.
        let r = crate::tablet::tl::execute(&ctx, &tl_device("a"), "op-2", 1, 0, aktion).await;
        assert_eq!(r.code, Some(relay_proto::TlErrorCode::NotAllowed), "{r:?}");
        assert!(
            r.error.as_deref().unwrap().contains("kein badhub-Turnier"),
            "{r:?}"
        );
        // Die Seite erfährt, dass der Turnier-PC die Aktion kennt; den Knopf
        // zeigt sie trotzdem nur mit `badhub_abgleich` (bei BTP nie gesetzt).
        let state = crate::tablet::tl::build_state(&ctx.tablet, &ctx.app_config(), 3, 0);
        assert!(state.can_return_badhub);
        assert!(state.badhub_abgleich.is_none());
    }

    #[tokio::test]
    async fn turnierleitung_nimmt_den_ruf_eines_felds_zurueck() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_device("a"), tl_device("b")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2, 3]));
        ctx.tablet.attach_tablet(2);
        ctx.tablet.record_alert(2, false, true);
        let ctx = Arc::new(ctx);
        let ruf = |ctx: &ServerCtx| {
            ctx.tablet
                .overview()
                .iter()
                .any(|c| c.court_id == 2 && c.official_call)
        };
        assert!(ruf(&ctx));

        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-ruf-1",
            1,
            0,
            relay_proto::TlAction::ClearOfficialCall { court_id: 2 },
        )
        .await;
        assert!(response.ok, "Zurücknehmen soll gelingen: {response:?}");
        assert!(!ruf(&ctx), "der Ruf ist aus dem Zustand");
        assert!(
            ctx.tablet.ruf_ruecknahme_offen(2),
            "und das Tablet muss es noch erfahren"
        );

        // Das zweite Gerät quittiert dasselbe Feld: Erfolg, kein Fehler —
        // die Aktion trägt den Zielzustand. Und ein Feld ohne Ruf (oder eins,
        // das es nicht gibt) hinterlässt keinen Merker.
        for (op, feld) in [("op-ruf-2", 2), ("op-ruf-3", 3), ("op-ruf-4", 99)] {
            let response = crate::tablet::tl::execute(
                &ctx,
                &tl_device("b"),
                op,
                2,
                0,
                relay_proto::TlAction::ClearOfficialCall { court_id: feld },
            )
            .await;
            assert!(response.ok, "Feld {feld}: {response:?}");
        }
        assert!(!ctx.tablet.ruf_ruecknahme_offen(3));
        assert!(!ctx.tablet.ruf_ruecknahme_offen(99));

        // Der Zustand der Turnierleitung sagt der Seite, dass es geht.
        let config = ctx.app_config();
        let state = crate::tablet::tl::build_state(&ctx.tablet, &config, 3, 0);
        assert!(state.can_clear_official_call);
    }

    #[tokio::test]
    async fn sperren_wirkt_sofort_und_landet_in_der_config() {
        // Spec `tl-web-felder-sperren` E3/E4: Die Sperre muss BEIDE Ziele
        // erreichen — den Laufzeit-Zustand, aus dem die Vergabe liest, UND
        // die Datei. Schriebe die Aktion nur die Config (wie `SetHallPrefill`),
        // griffe die Sperre erst nach einem Neustart der Übertragung.
        let (ctx, shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2, 3]));
        let ctx = Arc::new(ctx);

        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-lock-1",
            1,
            0,
            relay_proto::TlAction::LockCourt {
                court_id: 2,
                locked: true,
            },
        )
        .await;
        assert!(response.ok, "Sperren soll gelingen: {response:?}");
        assert!(ctx.tablet.is_court_locked(2), "Laufzeit-Zustand (E3)");
        assert_eq!(
            shared.lock().unwrap().locked_courts,
            vec![2],
            "und die Config (E4)"
        );
        assert_eq!(
            shared.lock().unwrap().locked_courts_tournament,
            "Sperrtest",
            "mit Turnierbezug (ADR 0044)"
        );

        // Freigeben nimmt beides wieder zurück.
        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-unlock-1",
            1,
            0,
            relay_proto::TlAction::LockCourt {
                court_id: 2,
                locked: false,
            },
        )
        .await;
        assert!(response.ok);
        assert!(!ctx.tablet.is_court_locked(2));
        assert!(shared.lock().unwrap().locked_courts.is_empty());
    }

    #[tokio::test]
    async fn die_automatik_pause_landet_in_der_config_und_ueberlebt_den_neustart() {
        // Roadmap 06.09.2026: Die Pause lebte nur im Arbeitsspeicher; nach
        // Neustart/Update lief die Automatik wieder. Jetzt muss sie BEIDE
        // Ziele erreichen — Laufzeit-Zustand (wirkt sofort) und Datei (mit
        // Turnierbezug) —, und ein frischer Zustand, der beim Start aus der
        // Config lädt, muss pausiert sein.
        let (ctx, shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2]));
        let ctx = Arc::new(ctx);

        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-auto-aus",
            1,
            0,
            relay_proto::TlAction::SetAutoAssign { enabled: false },
        )
        .await;
        assert!(response.ok, "Pausieren soll gelingen: {response:?}");
        assert!(ctx.tablet.auto_assign_paused(), "wirkt sofort");
        let cfg = shared.lock().unwrap().clone();
        assert!(cfg.auto_assign_paused, "steht in der Config");
        assert_eq!(cfg.auto_assign_paused_tournament, "Sperrtest");

        // „Neustart": neuer Laufzeit-Zustand, geladen wie in `start_sync`.
        let neu = TabletState::default();
        neu.load_auto_assign_pause(cfg.auto_assign_paused, &cfg.auto_assign_paused_tournament);
        neu.set_snapshot(snap_mit_feldern("", &[1, 2]));
        assert!(neu.auto_assign_paused(), "die Pause überlebt den Neustart");

        // Weiterlaufen lassen nimmt beides zurück.
        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-auto-an",
            1,
            0,
            relay_proto::TlAction::SetAutoAssign { enabled: true },
        )
        .await;
        assert!(response.ok);
        assert!(!ctx.tablet.auto_assign_paused());
        let cfg = shared.lock().unwrap().clone();
        assert!(!cfg.auto_assign_paused);
        assert!(cfg.auto_assign_paused_tournament.is_empty());
    }

    #[tokio::test]
    async fn die_automatik_pause_laesst_sich_ohne_turnier_aufheben() {
        // Review-Fund: Nach einem Neustart ist die Pause wieder da, BTP aber
        // womöglich noch nicht verbunden. Dann muss „Automatik läuft"
        // trotzdem greifen — nicht „Es ist noch kein Turnier geladen".
        let (ctx, shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.load_auto_assign_pause(true, "Sperrtest");
        let ctx = Arc::new(ctx);

        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-auto-an-ohne-snap",
            1,
            0,
            relay_proto::TlAction::SetAutoAssign { enabled: true },
        )
        .await;
        assert!(response.ok, "ohne Snapshot erlaubt: {response:?}");
        assert!(!ctx.tablet.auto_assign_paused());
        assert!(!shared.lock().unwrap().auto_assign_paused);
    }

    #[tokio::test]
    async fn ein_unbekanntes_feld_wird_abgelehnt() {
        // E6: Ohne diese Prüfung nähme der Host jede Zahl an — die Sperrliste
        // trüge Einträge, die in keiner Oberfläche auftauchen und die deshalb
        // niemand wieder loswird.
        let (ctx, shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2]));
        let ctx = Arc::new(ctx);

        let response = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-lock-999",
            1,
            0,
            relay_proto::TlAction::LockCourt {
                court_id: 999,
                locked: true,
            },
        )
        .await;
        assert!(!response.ok, "unbekanntes Feld muss abgelehnt werden");
        assert!(
            shared.lock().unwrap().locked_courts.is_empty(),
            "und nichts verändern"
        );
        assert!(!ctx.tablet.is_court_locked(999));
    }

    #[tokio::test]
    async fn dieselbe_op_id_sperrt_nur_einmal() {
        // E8: Das Tablet wiederholt bei wackliger Leitung. Die Idempotenz
        // liegt im gemeinsamen `remember_result`-Weg — dieser Test hält fest,
        // dass die neue Aktion ihn wirklich benutzt.
        let (ctx, shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1, 2, 3]));
        let ctx = Arc::new(ctx);
        let aktion = relay_proto::TlAction::LockCourt {
            court_id: 3,
            locked: true,
        };

        let erste =
            crate::tablet::tl::execute(&ctx, &tl_device("a"), "op-doppelt", 1, 0, aktion.clone())
                .await;
        assert!(erste.ok);
        // Zwischendurch von Hand freigeben — käme die Wiederholung durch,
        // stünde die Sperre danach wieder.
        ctx.tablet.set_court_locked(3, false);

        let zweite =
            crate::tablet::tl::execute(&ctx, &tl_device("a"), "op-doppelt", 1, 0, aktion).await;
        assert!(zweite.ok, "die Wiederholung wird quittiert");
        assert!(
            !ctx.tablet.is_court_locked(3),
            "aber nicht noch einmal ausgeführt (E8)"
        );
        assert_eq!(shared.lock().unwrap().locked_courts, vec![3]);
    }

    #[tokio::test]
    async fn eine_halle_ohne_offenes_feld_verliert_ihre_auto_zuordnungen() {
        // E11: ADR 0030 bindet die Vergabe an die Halle. Bliebe die Zuordnung
        // stehen, bekämen die dorthin vorverteilten Spiele gar kein Feld mehr,
        // obwohl nebenan welche frei sind — die Halle stünde still, ohne dass
        // jemand den Grund sähe.
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        let mut snap = snap_mit_feldern("Halle A", &[1, 2]);
        snap.locations.push(crate::btp::model::BtpLocation {
            id: 2,
            name: "Halle B".into(),
        });
        snap.court_infos.push(crate::btp::model::BtpCourt {
            id: 3,
            name: "3".into(),
            location_id: Some(2),
            sort_order: 3,
        });
        snap.courts.push("3".into());
        ctx.tablet.set_snapshot(snap);
        // Zwei Spiele sind nach Halle A vorverteilt, eines nach Halle B.
        ctx.tablet.auto_hall_store().insert_many(&[
            (100, "Halle A".to_string()),
            (101, "Halle A".to_string()),
            (200, "Halle B".to_string()),
        ]);
        let ctx = Arc::new(ctx);

        // Feld 1 sperren — Halle A hat noch Feld 2, also passiert nichts.
        let r = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-l1",
            1,
            0,
            relay_proto::TlAction::LockCourt {
                court_id: 1,
                locked: true,
            },
        )
        .await;
        assert!(r.ok);
        assert_eq!(
            ctx.tablet.auto_hall_store().halls().len(),
            3,
            "solange die Halle ein offenes Feld hat, bleibt alles"
        );

        // Jetzt auch Feld 2 — Halle A ist zu.
        let r = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-l2",
            1,
            0,
            relay_proto::TlAction::LockCourt {
                court_id: 2,
                locked: true,
            },
        )
        .await;
        assert!(r.ok);
        let halls = ctx.tablet.auto_hall_store().halls();
        assert_eq!(
            halls.len(),
            1,
            "die Zuordnungen der geschlossenen Halle sind weg"
        );
        assert_eq!(
            halls.get(&200).map(String::as_str),
            Some("Halle B"),
            "die der offenen Halle bleiben unangetastet"
        );
    }

    #[tokio::test]
    async fn ein_ein_hallen_turnier_verliert_beim_sperren_keine_zuordnungen() {
        // Gegenprobe zum vorigen Test: Im Ein-Hallen-Fall trägt kein Feld
        // einen Hallennamen. Ohne den `is_multi_hall`-Vorbehalt wäre die
        // Menge der offenen Hallen leer — und es würde ALLES geräumt.
        let (ctx, _shared, _dir) = make_tl_ctx(vec![tl_device("a")]);
        ctx.tablet.set_snapshot(snap_mit_feldern("", &[1]));
        ctx.tablet
            .auto_hall_store()
            .insert_many(&[(100, "Halle A".to_string())]);
        let ctx = Arc::new(ctx);

        let r = crate::tablet::tl::execute(
            &ctx,
            &tl_device("a"),
            "op-einhalle",
            1,
            0,
            relay_proto::TlAction::LockCourt {
                court_id: 1,
                locked: true,
            },
        )
        .await;
        assert!(r.ok);
        assert_eq!(
            ctx.tablet.auto_hall_store().halls().len(),
            1,
            "im Ein-Hallen-Turnier wird nichts geräumt"
        );
    }

    #[tokio::test]
    async fn profile_save_survives_a_later_settings_save_lost_update_regression() {
        let (ctx, shared, dir) = make_tl_ctx(vec![]);
        let config_path = dir.path().join("config.json");
        let ctx = Arc::new(ctx);
        let device = crate::config::TlDevice {
            id: "dev-a".into(),
            token: "tok-a".into(),
            label: "Tablet A".into(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        };

        // (a) Profil-Pfad: TL legt in tl.html ein Profil an.
        let response = crate::tablet::tl::execute(
            &ctx,
            &device,
            "op-profile-save",
            1,
            0,
            relay_proto::TlAction::ProfileSave {
                profile: relay_proto::TlPanelProfileWire {
                    id: String::new(),
                    name: "Wandmonitor Halle 2".into(),
                    panels: vec![],
                    display: relay_proto::TlDisplaySettingsWire::default(),
                    updated_at_ms: 0, // wird vom Host gestempelt, s. profile_save
                    ..Default::default()
                },
            },
        )
        .await;
        assert!(response.ok, "Profil-Speichern soll gelingen: {response:?}");

        // (b) Bestehender Tauri-Command-Pfad: irgendeine andere Einstellung
        // wird gespeichert — über dieselbe Kernlogik wie `save_config`, auf
        // demselben geteilten Arc<Mutex<AppConfig>>.
        crate::commands::mutate_config_at(&config_path, &shared, |cfg| {
            cfg.badhub.url = "https://geaendert.example".to_string();
            Ok(())
        })
        .expect("Einstellungsänderung soll sich speichern lassen");

        // (c) Das Profil aus (a) ist NICHT verschwunden — weder auf der
        // Platte noch im geteilten In-Memory-Stand.
        let on_disk = AppConfig::load_from(&config_path).expect("config.json lesbar");
        assert_eq!(
            on_disk.tl_web.profiles.len(),
            1,
            "Profil darf durch die spätere Einstellungsänderung nicht verloren gehen"
        );
        assert_eq!(on_disk.tl_web.profiles[0].name, "Wandmonitor Halle 2");
        assert_eq!(
            on_disk.badhub.url, "https://geaendert.example",
            "die spätere Einstellungsänderung selbst muss ebenfalls ankommen"
        );

        let in_memory = shared.lock().expect("Config-Mutex nicht vergiftet");
        assert_eq!(
            in_memory.tl_web.profiles.len(),
            1,
            "auch der geteilte In-Memory-Stand kennt das Profil noch"
        );
    }

    /// Finding 2 (Review): Profil-Aktionen sind turnierunabhängige, reine
    /// Layout-Einstellungen — `execute()` darf sie nicht hinter dem
    /// „kein Turnier geladen"-Gate verstecken (das griff früher VOR der
    /// Profil-Verzweigung). Ein TL, der morgens vor dem ersten BTP-Import
    /// schon einen Wandmonitor einrichten will, muss das können.
    #[tokio::test]
    async fn profile_action_succeeds_without_a_loaded_tournament_snapshot() {
        let (ctx, _shared, _dir) = make_tl_ctx(vec![]);
        // Kein `ctx.tablet.set_snapshot(...)` — `snapshot_clone()` liefert
        // `None`, genau das Szenario „noch kein Turnier geladen".
        assert!(ctx.tablet.snapshot_clone().is_none());
        let ctx = Arc::new(ctx);
        let device = crate::config::TlDevice {
            id: "dev-a".into(),
            token: "tok-a".into(),
            label: "Tablet A".into(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        };

        let response = crate::tablet::tl::execute(
            &ctx,
            &device,
            "op-profile-no-snapshot",
            1,
            0,
            relay_proto::TlAction::ProfileSave {
                profile: relay_proto::TlPanelProfileWire {
                    id: String::new(),
                    name: "Vor dem ersten Import".into(),
                    panels: vec![],
                    display: relay_proto::TlDisplaySettingsWire::default(),
                    updated_at_ms: 0,
                    ..Default::default()
                },
            },
        )
        .await;

        assert!(
            response.ok,
            "Profil-Aktionen dürfen nicht am Snapshot-Gate scheitern: {response:?}"
        );
    }

    // ─────────────────────── Bild-Auslieferung (Cache) ──────────────────────

    /// Kontext mit **eigenem** Werbebild-Verzeichnis. `make_ctx` teilt sich
    /// `temp_dir()` mit allen anderen Tests — für Bild-Tests, die Dateien
    /// anlegen und ändern, wäre das ein Rennen.
    fn make_bild_ctx() -> (Arc<ServerCtx>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let config = AppConfig::default();
        let shared_config = Arc::new(std::sync::Mutex::new(config.clone()));
        let ctx = ServerCtx::new(
            Arc::new(TabletState::default()),
            config,
            reqwest::Client::new(),
            dir.path().to_path_buf(),
            dir.path().join("config.json"),
            dir.path().join("assign.json"),
            dir.path().to_path_buf(),
            shared_config,
        );
        (Arc::new(ctx), dir)
    }

    fn if_none_match(marke: &str) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::IF_NONE_MATCH, marke.parse().unwrap());
        headers
    }

    /// Wartet, bis die Datei-Änderungszeit garantiert weitergesprungen ist.
    /// Windows aktualisiert sie nur im Takt des Systemtimers (~15,6 ms);
    /// zwei gleich große Schreibvorgänge unmittelbar hintereinander wären
    /// sonst nicht auseinanderzuhalten. In der Praxis liegen zwischen zwei
    /// Änderungen Sekunden — im Test müssen wir es erzwingen.
    fn zeit_tickt_weiter() {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    #[tokio::test]
    async fn ein_unveraendertes_werbebild_wird_nur_bestaetigt_statt_geschickt() {
        // Die Anzeigen wechseln ihr Bild alle paar Sekunden. Ohne Marke lud
        // jedes Gerät dabei jedes Mal die vollen Bilddaten neu.
        let (ctx, dir) = make_bild_ctx();
        std::fs::write(dir.path().join("ad-1.png"), b"bilddaten").unwrap();

        let erst = ad_image(
            State(ctx.clone()),
            Path("ad-1.png".to_string()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(erst.status(), StatusCode::OK);
        let marke = erst
            .headers()
            .get(header::ETAG)
            .expect("Werbebilder brauchen eine Marke")
            .to_str()
            .unwrap()
            .to_string();

        let zweit = ad_image(
            State(ctx),
            Path("ad-1.png".to_string()),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(zweit.status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn ein_ausgetauschtes_werbebild_bekommt_eine_neue_marke() {
        // Ein Turnierleiter kann eine Datei auch von Hand ins
        // `court-ads`-Verzeichnis legen und später ersetzen — dann darf die
        // alte Marke nicht mehr passen (deshalb kein `immutable`).
        let (ctx, dir) = make_bild_ctx();
        let pfad = dir.path().join("sponsor.png");
        // Bewusst GLEICH LANG ersetzt: Sonst genügte der Größenanteil der
        // Marke, und der eigentlich tragende Teil — die Änderungszeit —
        // bliebe ungeprüft (Review-Fund 18.08.2026).
        std::fs::write(&pfad, b"alt").unwrap();
        let erst = ad_image(
            State(ctx.clone()),
            Path("sponsor.png".to_string()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let alte_marke = erst
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        zeit_tickt_weiter();
        std::fs::write(&pfad, b"neu").unwrap();
        let zweit = ad_image(
            State(ctx),
            Path("sponsor.png".to_string()),
            if_none_match(&alte_marke),
        )
        .await
        .into_response();
        assert_eq!(
            zweit.status(),
            StatusCode::OK,
            "Ein geändertes Bild muss neu ausgeliefert werden"
        );
    }

    #[test]
    fn der_gemerkte_leisten_marker_folgt_der_datei() {
        // Der Zwischenstand darf eine Änderung nicht verschlucken: Wer im
        // Setup ein Häkchen setzt, will es sofort in der Leiste sehen.
        let (ctx, dir) = make_bild_ctx();
        let pfad = dir.path().join(monitor::AD_BAR_FILE);
        std::fs::write(&pfad, br#"["ad-1.png"]"#).unwrap();
        assert!(ctx.ad_bar().contains("ad-1.png"));

        // Umhaken statt Hinzufügen: Die Datei bleibt **exakt gleich groß**,
        // also trägt allein die Änderungszeit. Der realistische Fall — und
        // der einzige, der den Zwischenstand wirklich prüft.
        zeit_tickt_weiter();
        std::fs::write(&pfad, br#"["ad-2.png"]"#).unwrap();
        let leiste = ctx.ad_bar();
        assert!(
            leiste.contains("ad-2.png") && !leiste.contains("ad-1.png"),
            "Ein umgehaktes Bild muss sofort in der Leiste stehen, das alte weg"
        );
    }

    #[test]
    fn der_gemerkte_stream_marker_folgt_der_datei() {
        // Umhaken bei gleich langem Namen: Der Zwischenstand darf die alte
        // Auswahl nicht festhalten (Schlüssel ist der Inhalt).
        let (ctx, dir) = make_bild_ctx();
        let pfad = dir.path().join(monitor::AD_STREAM_FILE);
        std::fs::write(&pfad, br#"["ad-1.png"]"#).unwrap();
        assert!(ctx.ad_stream().contains("ad-1.png"));
        std::fs::write(&pfad, br#"["ad-2.png"]"#).unwrap();
        let stream = ctx.ad_stream();
        assert!(stream.contains("ad-2.png") && !stream.contains("ad-1.png"));
    }

    /// `/info/ad/state` abrufen; liefert Status und JSON.
    async fn ad_state_abruf(
        ctx: Arc<ServerCtx>,
        zweck: Option<&str>,
    ) -> (StatusCode, serde_json::Value) {
        let q = DeviceHeartbeat {
            zweck: zweck.map(str::to_string),
            ..Default::default()
        };
        let r = info_ad_state(State(ctx), Query(q)).await;
        let status = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn stream_ads_nur_vorhandene_dateien_in_setup_reihenfolge() {
        let (ctx, dir) = make_bild_ctx();
        for name in ["ad-1.png", "ad-2.png", "ad-3.png"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        // ad-9 ist eine Leiche ohne Datei, ad-2 nicht angehakt.
        std::fs::write(
            dir.path().join(monitor::AD_STREAM_FILE),
            br#"["ad-3.png","ad-9.png","ad-1.png"]"#,
        )
        .unwrap();
        let (status, v) = ad_state_abruf(ctx, Some("stream")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["streamAds"], serde_json::json!(["ad-1.png", "ad-3.png"]));
        assert_eq!(v["ads"].as_array().unwrap().len(), 3, "ads unverändert");
    }

    #[tokio::test]
    async fn ad_state_ohne_stream_marken_liefert_leere_stream_liste() {
        let (ctx, dir) = make_bild_ctx();
        std::fs::write(dir.path().join("ad-1.png"), b"x").unwrap();
        let (status, v) = ad_state_abruf(ctx, Some("stream")).await;
        assert_eq!(status, StatusCode::OK, "leere Auswahl ist 200, nicht 503");
        assert_eq!(v["streamAds"], serde_json::json!([]));
    }

    #[test]
    fn stream_lesefehler_nur_wenn_ein_angehaktes_bild_existiert() {
        let dir = tempfile::tempdir().unwrap();
        let marken: HashSet<String> = ["ad-1.png".to_string()].into_iter().collect();
        // Bild liegt da, Liste trotzdem leer → Lesefehler → 503.
        std::fs::write(dir.path().join("ad-1.png"), b"x").unwrap();
        let r = stream_lesefehler(Some("stream"), &marken, &[], dir.path()).unwrap();
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
        // Ohne `zweck` nie.
        assert!(stream_lesefehler(None, &marken, &[], dir.path()).is_none());
        // Bilder vorhanden → kein Lesefehler.
        assert!(
            stream_lesefehler(Some("stream"), &marken, &["ad-1.png".into()], dir.path()).is_none()
        );
    }

    #[tokio::test]
    async fn verwaiste_stream_marken_leeren_den_stream_statt_ihn_festzuhalten() {
        // Markierung zeigt auf ein Bild, das es nicht mehr gibt (im Explorer
        // gelöscht): echte leere Auswahl, 200 — nicht für immer 503.
        let (ctx, dir) = make_bild_ctx();
        std::fs::write(dir.path().join(monitor::AD_STREAM_FILE), br#"["ad-1.png"]"#).unwrap();
        let (status, v) = ad_state_abruf(ctx.clone(), Some("stream")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["streamAds"], serde_json::json!([]));
        let (status, _) = ad_state_abruf(ctx, None).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn stream_ads_unabhaengig_von_show_ads() {
        let (ctx, dir) = make_bild_ctx();
        std::fs::write(dir.path().join("ad-1.png"), b"x").unwrap();
        std::fs::write(dir.path().join(monitor::AD_STREAM_FILE), br#"["ad-1.png"]"#).unwrap();
        ctx.mutate_app_config(|c| {
            c.court_monitor.show_ads = false;
            Ok(())
        })
        .unwrap();
        let (_, v) = ad_state_abruf(ctx, Some("stream")).await;
        assert_eq!(v["streamAds"], serde_json::json!(["ad-1.png"]));
    }

    #[tokio::test]
    async fn ein_ausgetauschtes_turnierlogo_bekommt_eine_neue_marke() {
        // Die Marke hing früher an (Base64-Länge, MIME) und war zugleich
        // der Schlüssel des Dekodier-Zwischenstands: Zwei verschiedene
        // Logos gleicher Länge und gleichen Typs hätten auch frischen
        // Anzeigen dauerhaft das alte Bild geliefert.
        let (ctx, _dir) = make_bild_ctx();
        let setze = |daten: &'static str| {
            ctx.mutate_app_config(|c| {
                c.tournament_logo.data = daten.into();
                c.tournament_logo.mime = "image/png".into();
                Ok(())
            })
            .unwrap();
        };
        setze("aGFsbG8="); // "hallo"
        let erst = info_tournament_logo(State(ctx.clone()), axum::http::HeaderMap::new())
            .await
            .into_response();
        let alte_marke = erst
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        setze("d2VsdGU="); // "welte" — gleich lang, anderer Inhalt
        let zweit = info_tournament_logo(State(ctx.clone()), if_none_match(&alte_marke))
            .await
            .into_response();
        assert_eq!(
            zweit.status(),
            StatusCode::OK,
            "Ein gleich langes, aber anderes Logo muss neu ausgeliefert werden"
        );
        let bytes = axum::body::to_bytes(zweit.into_body(), 4096).await.unwrap();
        assert_eq!(
            &bytes[..],
            b"welte",
            "Der Dekodier-Zwischenstand darf nicht das alte Logo festhalten"
        );
    }

    #[tokio::test]
    async fn eine_marken_liste_und_eine_geschwaechte_marke_werden_erkannt() {
        // RFC 9110: `If-None-Match` darf eine Liste sein, `*` enthalten und
        // schwache Marken (`W/"…"`) tragen. Ein Zwischenspeicher auf dem Weg
        // darf eine Marke abschwächen — ein reiner Gleichheitstest wäre dann
        // still wirkungslos (Review-Fund 18.08.2026).
        let etag = "\"img-5-abc\"";
        assert!(marke_bekannt(&if_none_match(etag), etag));
        assert!(marke_bekannt(
            &if_none_match(&format!("\"img-9-xyz\", {etag}")),
            etag
        ));
        assert!(marke_bekannt(&if_none_match(&format!("W/{etag}")), etag));
        assert!(marke_bekannt(&if_none_match("*"), etag));
        assert!(!marke_bekannt(&if_none_match("\"img-9-xyz\""), etag));
        assert!(!marke_bekannt(&axum::http::HeaderMap::new(), etag));
    }

    #[tokio::test]
    async fn das_turnierlogo_wird_beim_zweiten_abruf_nur_bestaetigt() {
        // Das Logo hängt in der Kopfleiste JEDER Anzeigeseite und wurde
        // bisher bei jedem Neuaufbau vollständig neu übertragen.
        let (ctx, _dir) = make_bild_ctx();
        ctx.mutate_app_config(|c| {
            c.tournament_logo.data = "aGFsbG8=".into(); // "hallo"
            c.tournament_logo.mime = "image/png".into();
            Ok(())
        })
        .unwrap();

        let erst = info_tournament_logo(State(ctx.clone()), axum::http::HeaderMap::new())
            .await
            .into_response();
        assert_eq!(erst.status(), StatusCode::OK);
        let marke = erst
            .headers()
            .get(header::ETAG)
            .expect("Das Logo braucht eine Marke")
            .to_str()
            .unwrap()
            .to_string();

        let zweit = info_tournament_logo(State(ctx), if_none_match(&marke))
            .await
            .into_response();
        assert_eq!(zweit.status(), StatusCode::NOT_MODIFIED);
    }

    // ── Perf-Messung der Anzeige-Strecke (Spec monitor-livestand-push, S0) ──

    /// Query wie ihn eine Anzeige schickt.
    fn takt(src: Option<&str>) -> Query<DeviceHeartbeat> {
        Query(DeviceHeartbeat {
            device: None,
            zweck: None,
            src: src.map(|s| s.to_string()),
            court: None,
        })
    }

    #[tokio::test]
    async fn health_zaehlt_push_und_poll_getrennt_mit_bytes() {
        // Die Trennung ist der Kern der Vorher-Messung: Wie viel Last
        // erzeugt der Nudge-Weg, wie viel der Fallback-Takt?
        let ctx = Arc::new(make_ctx(1));
        let _ = health(
            State(ctx.clone()),
            takt(Some("push")),
            axum::http::HeaderMap::new(),
        )
        .await;
        let _ = health(
            State(ctx.clone()),
            takt(Some("poll")),
            axum::http::HeaderMap::new(),
        )
        .await;
        // Eine Seite aus einem älteren Stand kennt `src` nicht.
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;

        let s = ctx.tablet.perf().snapshot();
        assert_eq!(s.health_push, 1);
        assert_eq!(s.health_poll, 2, "ohne `src` zählt der Abruf als Poll");
        assert!(
            s.health_push_bytes > 0 && s.health_poll_bytes > 0,
            "die Antwortgröße ist die Kennzahl, um die es geht (Bytes/s)"
        );
        assert!(
            s.health_poll_bytes > s.health_push_bytes,
            "zwei Poll-Antworten wiegen mehr als eine Push-Antwort"
        );
    }

    #[tokio::test]
    async fn court_state_zaehlt_seinen_abruf() {
        // Der feste Court-Monitor ist der billige Fall — gezählt wird er
        // trotzdem, sonst fehlte der Vergleich zur teuren Übersicht.
        let ctx = Arc::new(make_ctx(1));
        let _ = monitor_state(
            State(ctx.clone()),
            Path(101),
            takt(Some("push")),
            axum::http::HeaderMap::new(),
        )
        .await;
        let _ = monitor_state(
            State(ctx.clone()),
            Path(101),
            takt(None),
            axum::http::HeaderMap::new(),
        )
        .await;

        let s = ctx.tablet.perf().snapshot();
        assert_eq!(s.court_state_push, 1);
        assert_eq!(s.court_state_poll, 1);
        assert!(s.court_state_push_bytes > 0 && s.court_state_poll_bytes > 0);
    }

    #[tokio::test]
    async fn monitor_state_etag_liefert_marke_und_304() {
        // LAN-Parität zum Cloud-Pfad (Etappe ETag, 1e): Der feste
        // Court-Monitor trägt eine Marke (ohne server_now_ms/seq — zwei
        // Abrufe ohne Änderung liefern dieselbe Marke) und antwortet auf
        // If-None-Match mit 304 ohne Body.
        let ctx = Arc::new(make_ctx(1));
        let r1 = monitor_state(
            State(ctx.clone()),
            Path(101),
            takt(None),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(r1.status(), StatusCode::OK);
        let etag1 = r1
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let bytes1 = axum::body::to_bytes(r1.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(!bytes1.is_empty(), "200 trägt den vollen Body");

        // Gleicher Inhalt, neuer Aufruf (neues server_now_ms) → gleiche Marke.
        let r2 = monitor_state(
            State(ctx.clone()),
            Path(101),
            takt(None),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(r2.status(), StatusCode::OK);
        let etag2 = r2
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let bytes2 = axum::body::to_bytes(r2.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert_eq!(etag2, etag1, "server_now_ms ist aus der Marke ausgenommen");

        // Mit bekannter Marke → 304, kein Body.
        let mut hm = axum::http::HeaderMap::new();
        hm.insert(header::IF_NONE_MATCH, etag1.parse().unwrap());
        let r3 = monitor_state(State(ctx.clone()), Path(101), takt(None), hm).await;
        assert_eq!(
            r3.status(),
            StatusCode::NOT_MODIFIED,
            "bekannte Marke → 304"
        );
        let bytes3 = axum::body::to_bytes(r3.into_body(), 1024 * 1024)
            .await
            .unwrap();
        assert!(bytes3.is_empty(), "304 hat keinen Body");

        // Perf-Zählung folgt dem /health-Muster (Review R1): Der 304 zählt 0
        // Bytes — sonst überschätzte das S0-Messinstrument die Leitungslast
        // und der ETag-Nutzen bliebe in der Messung unsichtbar.
        let s = ctx.tablet.perf().snapshot();
        assert_eq!(s.court_state_poll, 3, "drei Abrufe gezählt");
        assert_eq!(
            s.court_state_poll_bytes,
            (bytes1.len() + bytes2.len()) as u64,
            "nur die zwei 200 zählen ihren Body; der 304 zählt 0"
        );
    }

    // ── Antwortcache für /health (Spec monitor-livestand-push, S1) ─────────

    /// Körper einer Antwort als geparstes JSON.
    async fn koerper(antwort: axum::response::Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(antwort.into_body(), 1024 * 1024)
            .await
            .expect("Antwort lesbar");
        serde_json::from_slice(&bytes).expect("JSON")
    }

    // ── Schmaler Abruf je Feld (Spec monitor-livestand-push, S7) ──────────

    /// Query einer Anzeige mit Feld-Auswahl.
    fn takt_feld(court: &str) -> Query<DeviceHeartbeat> {
        Query(DeviceHeartbeat {
            device: None,
            zweck: None,
            src: Some("poll".to_string()),
            court: Some(court.to_string()),
        })
    }

    /// Testkontext mit ZWEI Feldern — sonst wäre „genau ein Feld" nicht
    /// von „alle Felder" zu unterscheiden.
    fn make_ctx_zwei_felder() -> ServerCtx {
        let ctx = make_ctx(1);
        let mut zweites = match_on_court();
        zweites.id = 43;
        zweites.court = Some("2".into());
        zweites.court_id = Some(102);
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![match_on_court(), zweites],
            courts: vec!["1".into(), "2".into()],
            locations: vec![],
            court_infos: vec![
                crate::btp::model::BtpCourt {
                    id: 101,
                    name: "1".into(),
                    location_id: None,
                    sort_order: 1,
                },
                crate::btp::model::BtpCourt {
                    id: 102,
                    name: "2".into(),
                    location_id: None,
                    sort_order: 2,
                },
            ],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        ctx
    }

    #[tokio::test]
    async fn health_mit_court_liefert_genau_ein_feld() {
        // Der Kern von S7: Ein fester Court-Monitor holt heute die ganze
        // Halle, um eine einzige Kachel zu zeichnen.
        let ctx = Arc::new(make_ctx_zwei_felder());
        let voll = koerper(
            health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
                .await
                .into_response(),
        )
        .await;
        let schmal = koerper(
            health(
                State(ctx.clone()),
                takt_feld("102"),
                axum::http::HeaderMap::new(),
            )
            .await
            .into_response(),
        )
        .await;

        assert_eq!(voll["courts"].as_array().unwrap().len(), 2);
        let felder = schmal["courts"].as_array().unwrap();
        assert_eq!(felder.len(), 1, "genau ein Feld");
        // **Inhaltlich identisch** zum Eintrag in der vollen Antwort — sonst
        // zeigten zwei Anzeigen desselben Felds Verschiedenes.
        let aus_voll = voll["courts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["court_id"] == 102)
            .expect("Feld 102 in der vollen Antwort");
        assert_eq!(&felder[0], aus_voll);
        // Die Ordnungszahl reist mit, aber nur die des angefragten Felds.
        assert!(schmal["seqs"].get("102").is_some(), "eigene Zahl");
        assert!(
            schmal["seqs"].get("101").is_none(),
            "keine fremden Zahlen im schmalen Abruf"
        );
        // Umschlag unverändert, damit dieselbe Seite beide Formen liest.
        assert_eq!(schmal["ok"], serde_json::json!(true));
        assert_eq!(schmal["callTimer"], voll["callTimer"]);
    }

    #[tokio::test]
    async fn health_ohne_court_bleibt_unveraendert() {
        // Verträglichkeit: Die Feld-Übersicht schickt keinen Selektor.
        let ctx = Arc::new(make_ctx_zwei_felder());
        let antwort = koerper(
            health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
                .await
                .into_response(),
        )
        .await;
        assert_eq!(antwort["courts"].as_array().unwrap().len(), 2);
        assert_eq!(antwort["seqs"].as_object().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn ein_unbrauchbarer_court_liefert_eine_leere_liste_ohne_leck() {
        // Kein Existenz-Leck: Die Antwort darf sich nicht danach
        // unterscheiden, ob es das Feld gibt. Sonst könnte jemand am Relay
        // die Feldnummern eines fremden Turniers durchprobieren.
        let ctx = Arc::new(make_ctx_zwei_felder());
        for eingabe in ["999", "-5", "abc", "", "1e3", "9999999999999999999999"] {
            let antwort = health(
                State(ctx.clone()),
                takt_feld(eingabe),
                axum::http::HeaderMap::new(),
            )
            .await
            .into_response();
            assert_eq!(
                antwort.status(),
                StatusCode::OK,
                "Eingabe {eingabe} ist kein Fehler"
            );
            let v = koerper(antwort).await;
            assert_eq!(
                v["courts"],
                serde_json::json!([]),
                "Eingabe {eingabe} liefert eine leere Liste"
            );
            assert_eq!(
                v["seqs"],
                serde_json::json!({}),
                "Eingabe {eingabe} ohne Zahlen"
            );
        }
    }

    #[tokio::test]
    async fn der_schmale_abruf_hat_eine_eigene_marke() {
        // Sonst bekäme ein schmaler Abrufer die Bestätigung „nichts Neues"
        // auf die Marke der ganzen Liste — und umgekehrt hielte ein
        // Übersichts-TV eine Ein-Feld-Marke für seinen Stand.
        let ctx = Arc::new(make_ctx_zwei_felder());
        let voll = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
            .await
            .into_response();
        let m_voll = voll
            .headers()
            .get(header::ETAG)
            .expect("Marke")
            .to_str()
            .unwrap()
            .to_string();
        let schmal = health(
            State(ctx.clone()),
            takt_feld("102"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let m_schmal = schmal
            .headers()
            .get(header::ETAG)
            .expect("Marke")
            .to_str()
            .unwrap()
            .to_string();
        assert_ne!(m_voll, m_schmal, "verschiedener Inhalt, verschiedene Marke");

        // Und die eigene Marke bestätigt auch: unveränderter Stand → 304.
        let wieder = health(
            State(ctx.clone()),
            takt_feld("102"),
            if_none_match(&m_schmal),
        )
        .await
        .into_response();
        assert_eq!(wieder.status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn der_schnitt_laeuft_je_cache_generation_nur_einmal() {
        // Sicherheits-Review-Fund: Der Schnitt ersetzt keinen Neubau, er kam
        // obendrauf — und lag sogar VOR der Marken-Prüfung, sodass auch die
        // bisher fast kostenlose Bestätigung „nichts Neues" die ganze Liste
        // parsen musste. Bei einem Gerät im Turnier-WLAN, das die Route in
        // Schleife ruft, ist das ein deutlich billigerer Hebel als ein
        // normaler Abruf: wenige Byte hin, voller Parse hier.
        //
        // Also einmal je Cache-Generation schneiden, danach nachschlagen.
        let ctx = Arc::new(make_ctx_zwei_felder());
        for _ in 0..5 {
            let _ = health(
                State(ctx.clone()),
                takt_feld("101"),
                axum::http::HeaderMap::new(),
            )
            .await;
        }
        assert_eq!(
            ctx.tablet.perf().snapshot().overview_builds,
            1,
            "ein Bau (S1)"
        );
        assert_eq!(
            ctx.tablet.feld_schnitte(),
            1,
            "fünf Abrufe, ein Schnitt — die übrigen schlagen nach"
        );

        // Ein Anstoß allein schneidet NICHT neu: Er hebt die Revision, aber
        // die Anzeige sieht danach genauso aus, und der Schlüssel ist die
        // Marke — ein Inhalts-Hash. Die Ordnungszahl im Ausschnitt bleibt
        // damit die des Baus, aus dem er stammt. Das ist die harmlose
        // Richtung aus S4 („höchstens älter als der Stand, zu dem sie
        // ausgeliefert wird"): Inhalt und Zahl gehören zusammen, und sobald
        // sich wirklich etwas ändert, kommen beide gemeinsam nach.
        ctx.tablet.notify_monitor(101);
        let _ = health(
            State(ctx.clone()),
            takt_feld("101"),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(
            ctx.tablet.feld_schnitte(),
            1,
            "gleicher Inhalt, kein neuer Schnitt"
        );

        // Ein geänderter Inhalt dagegen schon.
        let mut anders = match_on_court();
        anders.court_id = Some(101);
        anders.sets = vec![(11, 4)];
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![anders],
            courts: vec!["1".into(), "2".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let _ = health(
            State(ctx.clone()),
            takt_feld("101"),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(
            ctx.tablet.feld_schnitte(),
            2,
            "neuer Satzstand = neuer Inhalt = neuer Schnitt"
        );
    }

    #[tokio::test]
    async fn zwei_schmale_abrufe_bauen_den_zustand_nur_einmal() {
        // S7 darf den Antwortcache aus S1 nicht aushebeln: Der schmale
        // Abruf schneidet aus demselben Bau, statt einen eigenen anzustoßen.
        let ctx = Arc::new(make_ctx_zwei_felder());
        let _ = health(
            State(ctx.clone()),
            takt_feld("101"),
            axum::http::HeaderMap::new(),
        )
        .await;
        let _ = health(
            State(ctx.clone()),
            takt_feld("102"),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(
            ctx.tablet.perf().snapshot().overview_builds,
            1,
            "zwei Felder, ein Bau"
        );
    }

    #[tokio::test]
    async fn zwei_abrufe_ohne_aenderung_bauen_den_zustand_nur_einmal() {
        // Der Kern von S1. Gemessen mit dem Zähler aus S0 — die Messung
        // dieser Etappe belegt die nächste.
        let ctx = Arc::new(make_ctx(1));
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        let nach_erstem = ctx.tablet.perf().snapshot().overview_builds;
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        let nach_zweitem = ctx.tablet.perf().snapshot().overview_builds;

        assert_eq!(nach_erstem, 1, "der erste Abruf baut");
        assert_eq!(nach_zweitem, 1, "der zweite bedient sich am Cache");
    }

    #[tokio::test]
    async fn die_cache_antwort_traegt_dieselben_felder_wie_der_direktbau() {
        // Der Cache ist Beschleuniger, nicht Wahrheit: Was er ausliefert,
        // muss Zeichen für Zeichen das sein, was der Direktbau geliefert
        // hätte. (Nur `serverNowMs` im Umschlag ist naturgemäß neu.)
        let ctx = Arc::new(make_ctx(1));
        let kalt = koerper(
            health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
                .await
                .into_response(),
        )
        .await;
        let warm = koerper(
            health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
                .await
                .into_response(),
        )
        .await;
        assert_eq!(kalt["courts"], warm["courts"]);
        assert_eq!(kalt["callTimer"], warm["callTimer"]);
        assert_eq!(kalt["ok"], warm["ok"]);
    }

    #[tokio::test]
    async fn ein_nudge_macht_den_cache_ungueltig() {
        let ctx = Arc::new(make_ctx(1));
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        ctx.tablet.notify_monitor(101);
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        assert_eq!(
            ctx.tablet.perf().snapshot().overview_builds,
            2,
            "nach einem Nudge muss neu gebaut werden"
        );
    }

    #[tokio::test]
    async fn ein_neuer_btp_stand_macht_den_cache_ungueltig() {
        let ctx = Arc::new(make_ctx(1));
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![match_on_court()],
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        assert_eq!(ctx.tablet.perf().snapshot().overview_builds, 2);
    }

    #[tokio::test]
    async fn eine_gemeldete_config_aenderung_macht_den_cache_ungueltig() {
        // Die Hallen-Farben stecken in der Konfiguration und reisen in der
        // Feld-Liste mit — ein Cache, der das überlebt, zeigte alte Farben.
        let ctx = Arc::new(make_ctx(1));
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        ctx.tablet.bump_overview_rev();
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        assert_eq!(ctx.tablet.perf().snapshot().overview_builds, 2);
    }

    #[tokio::test]
    async fn nach_der_hart_ttl_wird_trotzdem_neu_gebaut() {
        // Sicherheitsnetz gegen eine vergessene Invalidierungs-Quelle: Auch
        // ohne jedes Ereignis ist der Cache nach 250 ms abgestanden.
        let ctx = Arc::new(make_ctx(1));
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        let c = ctx.tablet.overview_cache().expect("Cache steht");
        // Denselben Eintrag um 300 ms zurückdatieren — schneller und
        // verlässlicher als 300 ms zu warten.
        ctx.tablet.set_overview_cache(
            c.rev,
            c.etag.clone(),
            c.courts_json.clone(),
            c.seqs_json.clone(),
            c.gebaut_ms.saturating_sub(300),
        );
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;
        assert_eq!(ctx.tablet.perf().snapshot().overview_builds, 2);
    }

    #[tokio::test]
    async fn ein_unveraenderter_stand_wird_mit_304_bestaetigt() {
        let ctx = Arc::new(make_ctx(1));
        // Wie im Marken-Test: ohne `court_infos` wäre die Feld-Liste leer und
        // könnte sich nicht ändern.
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![match_on_court()],
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![crate::btp::model::BtpCourt {
                id: 101,
                name: "Feld 1".into(),
                location_id: None,
                sort_order: 1,
            }],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let erst = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
            .await
            .into_response();
        assert_eq!(erst.status(), StatusCode::OK);
        let marke = erst
            .headers()
            .get(header::ETAG)
            .expect("Antwort trägt eine Marke")
            .to_str()
            .unwrap()
            .to_string();

        let zweit = health(State(ctx.clone()), takt(None), if_none_match(&marke))
            .await
            .into_response();
        assert_eq!(zweit.status(), StatusCode::NOT_MODIFIED);

        // Nach einer **echten** Änderung gilt die alte Marke nicht mehr.
        // Bewusst ein gezählter Punkt und nicht bloß ein Nudge: Die Marke
        // hängt am Inhalt (siehe `die_marke_haengt_am_inhalt_nicht_an_der_revision`).
        ctx.tablet.record_score(101, 42, vec![(5, 3)]);
        let dritt = health(State(ctx.clone()), takt(None), if_none_match(&marke))
            .await
            .into_response();
        assert_eq!(dritt.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn die_marke_haengt_am_inhalt_nicht_an_der_revision() {
        // Wäre die Marke aus der Revision gebildet, hinge der 304-Pfad an
        // derselben Annahme wie der Cache — nur ohne dessen Sicherheitsnetz:
        // Die Hart-TTL erzwingt zwar einen Neubau, aber bei unveränderter
        // Revision bliebe die Marke gleich, und ein Abrufer mit gemerkter
        // Marke bekäme auf einen **geänderten** Stand dauerhaft „nichts
        // Neues". Dieselbe Falle wie beim Bild-Caching (Review 18.08.2026):
        // Eine Marke, die zugleich Cache-Schlüssel ist, muss am Inhalt hängen.
        //
        // Die Gegenprobe hier ist die angenehme Richtung derselben Regel:
        // Ein Ereignis, das die Anzeige gar nicht verändert, darf die Marke
        // nicht wechseln — die Anzeige spart sich dann sogar den Inhalt.
        let ctx = Arc::new(make_ctx(1));
        // Das Fixture von `make_ctx` trägt keine `court_infos` — dann ist die
        // Feld-Liste leer und könnte sich gar nicht ändern. Hier braucht es
        // ein echtes Feld.
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![match_on_court()],
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![crate::btp::model::BtpCourt {
                id: 101,
                name: "Feld 1".into(),
                location_id: None,
                sort_order: 1,
            }],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        let erst = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
            .await
            .into_response();
        let marke = erst
            .headers()
            .get(header::ETAG)
            .expect("Marke")
            .to_str()
            .unwrap()
            .to_string();

        // Revision hochzählen, ohne irgendetwas an der Anzeige zu ändern.
        ctx.tablet.bump_overview_rev();
        let zweit = health(State(ctx.clone()), takt(None), if_none_match(&marke))
            .await
            .into_response();
        assert_eq!(
            zweit.status(),
            StatusCode::NOT_MODIFIED,
            "gleicher Inhalt = gleiche Marke, auch bei neuer Revision"
        );

        // Und andersherum: Ändert sich der Zustand wirklich, wechselt sie.
        ctx.tablet.record_score(101, 42, vec![(5, 3)]);
        let dritt = health(State(ctx.clone()), takt(None), if_none_match(&marke))
            .await
            .into_response();
        assert_eq!(dritt.status(), StatusCode::OK);
    }

    #[test]
    fn die_marke_deckt_auch_den_aufruf_timer_ab() {
        // Der Aufruf-Timer reist im Umschlag mit, steckt aber nicht im
        // Cache. Fehlte er in der Marke, bekäme eine Anzeige nach einer
        // geänderten Schwelle so lange „nichts Neues", bis sich zufällig ein
        // Feld ändert — und rechnete bis dahin mit den alten Minuten. Die
        // Anzeige übernimmt `callTimer` nur aus einer vollen Antwort
        // (Review-Fund 19.08.2026).
        let felder = r#"[{"court_id":1}]"#;
        let timer_an = r#"{"enabled":true,"secondCallMinutes":2.0}"#;
        let timer_aus = r#"{"enabled":false,"secondCallMinutes":2.0}"#;

        assert_eq!(
            inhalts_marke(7, felder, timer_an),
            inhalts_marke(7, felder, timer_an),
            "gleiche Eingaben, gleiche Marke"
        );
        assert_ne!(
            inhalts_marke(7, felder, timer_an),
            inhalts_marke(7, felder, timer_aus),
            "ein geänderter Aufruf-Timer muss die Marke wechseln"
        );
        assert_ne!(
            inhalts_marke(7, felder, timer_an),
            inhalts_marke(7, r#"[{"court_id":2}]"#, timer_an),
            "und eine geänderte Feld-Liste erst recht"
        );
    }

    #[tokio::test]
    async fn auch_der_geraete_monitor_zaehlt_seinen_abruf() {
        // `monitor.html` im Geräte-Modus fragt `/monitor/state` statt
        // `/court/{id}/state`. Ohne diese Zählung fehlte in der Messung
        // genau die Bauform, die im Verleih-Set auf den Pis läuft.
        let ctx = Arc::new(make_ctx(1));
        let q = |src: Option<&str>| {
            Query(DeviceQuery {
                device: "pi-1".to_string(),
                src: src.map(|s| s.to_string()),
            })
        };
        let _ = monitor_device_state(
            State(ctx.clone()),
            q(Some("push")),
            axum::http::HeaderMap::new(),
        )
        .await;
        let _ =
            monitor_device_state(State(ctx.clone()), q(None), axum::http::HeaderMap::new()).await;

        let s = ctx.tablet.perf().snapshot();
        assert_eq!(s.court_state_push, 1);
        assert_eq!(s.court_state_poll, 1);
        assert!(s.court_state_push_bytes > 0 && s.court_state_poll_bytes > 0);
    }

    #[test]
    fn tafel_seite_ersetzt_alle_platzhalter() {
        // Spec zaehltafel-anzeige-huelle: dieselben Platzhalter wie monitor.html.
        let html = render_tafel_html("fixed", "/", "Feld <3>");
        assert!(html.contains(r#"var MODE = "fixed";"#));
        assert!(html.contains(r#"var BASE = "/";"#));
        assert!(html.contains("Feld &lt;3&gt;"), "Label HTML-escaped");
        assert!(
            !html.contains("__MODE__")
                && !html.contains("__BASE__")
                && !html.contains("__COURT_LABEL__")
        );
    }

    #[tokio::test]
    async fn stream_seite_ersetzt_basis_und_wird_nicht_gecacht() {
        // ADR 0069: Die Einblendung bekommt nur `__BASE__`; Felder und
        // Optionen liest sie selbst aus der Adresse.
        let r = stream_page().await.into_response();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        let html = String::from_utf8_lossy(&b);
        assert!(html.contains(r#"var BASE = "/";"#));
        assert!(!html.contains("__BASE__"));
    }

    #[tokio::test]
    async fn stream_werbung_seite_ersetzt_basis_und_wird_nicht_gecacht() {
        let r = stream_werbung_page().await.into_response();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        let html = String::from_utf8_lossy(&b);
        assert!(html.contains(r#"var BASE = "/";"#));
        assert!(!html.contains("__BASE__"));
        assert!(html.contains("info/ad/state?zweck=stream"));
    }

    #[test]
    fn bedien_pin_filtert_ziffern_und_faellt_auf_0000_zurueck() {
        assert_eq!(bedien_pin("12ab34"), "1234");
        assert_eq!(bedien_pin(""), "0000");
        assert_eq!(bedien_pin("abc"), "0000");
        assert_eq!(bedien_pin("1234567890"), "12345678", "max acht Ziffern");
    }

    #[test]
    fn feldwahl_traegt_die_bedien_pin() {
        // Spec meetingpoint-am-kiosk-tablet: Der Eintrag „Meetingpoint" fragt
        // dieselbe PIN ab wie das Zahnrad.
        let html = render_lobby_html("4711", None);
        assert!(html.contains(r#"var PIN = "4711";"#));
        assert!(!html.contains("__TABLET_PIN__"));
    }

    #[test]
    fn feldwahl_traegt_die_checkin_adresse_nur_wenn_eingerichtet() {
        let ohne = render_lobby_html("4711", None);
        assert!(ohne.contains(r#"var CHECKIN_URL = "";"#));
        assert!(!ohne.contains("__CHECKIN_URL__"));

        let url = "https://badhub.de/checkin/0f0e0d0c-0000-4000-8000-000000000001/halle";
        let mit = render_lobby_html("4711", Some(url));
        assert!(mit.contains(&format!(r#"var CHECKIN_URL = "{url}";"#)));

        // Die Adresse kommt aus der Config — sie darf den Skriptblock nie
        // verlassen, auch nicht mit Anführungszeichen oder `</script>`.
        let boese = render_lobby_html("4711", Some("x\"</script><b>"));
        assert!(boese.contains(r#"var CHECKIN_URL = "x\"<\/script><b>";"#));
        assert!(!boese.contains("x\"</script>"));
    }

    #[test]
    fn checkin_adresse_der_feldwahl_folgt_der_einrichtung() {
        let mut cfg = AppConfig::default();
        assert_eq!(crate::commands::checkin_hallen_url(&cfg), None);
        cfg.badhub.url = "https://badhub.de/api/liveticker/push".into();
        cfg.checkin.tournament_uuid = "0F0E0D0C-0000-4000-8000-000000000001".into();
        // Eingetragen, aber ausgeschaltet: keine Kachel.
        assert_eq!(crate::commands::checkin_hallen_url(&cfg), None);
        cfg.checkin.enabled = true;
        assert_eq!(
            crate::commands::checkin_hallen_url(&cfg).as_deref(),
            Some("https://badhub.de/checkin/0F0E0D0C-0000-4000-8000-000000000001/halle"),
        );
    }

    #[tokio::test]
    async fn meetingpoint_zustand_ohne_halle_meldet_an_und_aus() {
        // Vertrag, auf dem die Feldwahl ihren Eintrag ein- und ausblendet:
        // ohne `halle` 404 bei aus, 200 bei an.
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = make_ctx(1);
        ctx.config_path = dir.path().join("config.json");
        let ctx = Arc::new(ctx);
        for (an, erwartet) in [(false, StatusCode::NOT_FOUND), (true, StatusCode::OK)] {
            let mut cfg = AppConfig::default();
            cfg.meetingpoint.enabled = an;
            std::fs::write(&ctx.config_path, serde_json::to_string(&cfg).unwrap()).unwrap();
            // Gleiche Größe + Zeitstempel-Auflösung → Config-Cache leeren.
            ctx.config_cache.lock().unwrap().take();
            let resp = meetingpoint_state(
                State(ctx.clone()),
                Query(MeetingpointQuery {
                    halle: String::new(),
                }),
            )
            .await;
            assert_eq!(resp.status(), erwartet, "enabled={an}");
        }
    }

    #[test]
    fn anzeige_seite_ersetzt_alle_platzhalter() {
        // Spec zaehltafel-anzeige-huelle: dieselben Platzhalter wie Tablet/Monitor.
        let html = render_anzeige_html("/", "4711");
        assert!(html.contains(r#"var BASE = "/";"#));
        assert!(html.contains(r#"var p = "4711";"#));
        assert!(!html.contains("__BASE__") && !html.contains("__TABLET_PIN__"));
    }

    #[tokio::test]
    async fn tafel_zuweisung_liefert_feldstand_und_umleitung() {
        // ADR 0055: Ein Gerät mit Zuweisung „Zähltafel – Feld 101" bekommt den
        // VOLLEN Feld-Stand (die Tafel liest ihn über monitor/state?device=)
        // plus redirectTo, damit /monitor auf die Tafel springt und die
        // Tafel selbst (Pfad passt) bleibt.
        let mut ctx = make_ctx(1);
        let dir = tempfile::tempdir().unwrap();
        ctx.assignments_path = dir.path().join("assign.json");
        let mut map = std::collections::HashMap::new();
        map.insert(
            "pi-t".to_string(),
            relay_proto::MonitorTarget::court_tafel(101),
        );
        monitor::write_assignments(&ctx.assignments_path, &map).unwrap();
        let ctx = Arc::new(ctx);
        let r = monitor_device_state(
            State(ctx),
            Query(DeviceQuery {
                device: "pi-t".to_string(),
                src: None,
            }),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(r.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["courtId"], serde_json::json!(101));
        assert_eq!(v["redirectTo"], serde_json::json!("/court/101/tafel"));
        assert_eq!(v["unassigned"], serde_json::json!(false));
        assert!(v["match"].is_object(), "Feld-Stand reist mit");
    }

    /// Kontext mit einem Spieler, der Nation UND Verein trägt, und einer
    /// eigenen Config-Datei mit den Anzeige-Schaltern (ADR 0070).
    fn ctx_mit_schaltern(dir: &std::path::Path, nation: bool, verein: bool) -> Arc<ServerCtx> {
        let mut m = match_on_court();
        m.team1 = vec![BtpPlayer {
            nationality: Some("GER".into()),
            club: Some("TSV Schalterprobe".into()),
            ..player("Anna")
        }];
        let mut ctx = make_ctx_with(1, m.clone());
        // Mit Feld-Stammdaten — sonst bleibt die Übersicht leer.
        ctx.tablet.set_snapshot(BtpSnapshot {
            tournament_name: "T".into(),
            rest_minutes: None,
            matches: vec![m],
            courts: vec!["1".into()],
            locations: vec![],
            court_infos: vec![crate::btp::model::BtpCourt {
                id: 101,
                name: "1".into(),
                location_id: None,
                sort_order: 1,
            }],
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        });
        ctx.config_path = dir.join("config.json");
        let mut cfg = AppConfig::default();
        // Datenbedarf über die Plätze ausdrücken (ADR 0070).
        cfg.court_monitor.name_davor = if nation {
            crate::config::NamenDavor::Flagge
        } else {
            crate::config::NamenDavor::Ohne
        };
        cfg.court_monitor.name_darunter = if verein {
            crate::config::NamenDarunter::Verein
        } else {
            crate::config::NamenDarunter::Ohne
        };
        std::fs::write(&ctx.config_path, serde_json::to_string(&cfg).unwrap()).unwrap();
        Arc::new(ctx)
    }

    /// Alle Anzeige-Antworten eines Kontexts als Text: `/health`, der schmale
    /// Abruf `/health?court=` (S7) und `/combo/state`.
    async fn anzeige_antworten(ctx: Arc<ServerCtx>) -> Vec<(&'static str, String)> {
        async fn text(r: Response) -> String {
            let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            String::from_utf8_lossy(&b).into_owned()
        }
        let voll = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new())
            .await
            .into_response();
        let schmal = health(
            State(ctx.clone()),
            Query(DeviceHeartbeat {
                device: None,
                zweck: None,
                src: None,
                court: Some("101".into()),
            }),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let combo = combo_state(
            State(ctx.clone()),
            Query(ComboQuery {
                courts: "101".into(),
                device: None,
            }),
        )
        .await
        .into_response();
        vec![
            ("/health", text(voll).await),
            ("/health?court=", text(schmal).await),
            ("/combo/state", text(combo).await),
        ]
    }

    #[tokio::test]
    async fn anzeige_endpunkte_ohne_nation_und_verein_bei_schalter_aus() {
        // Akzeptanzkriterien 9/10 an den Endpunkten, nicht nur an den
        // Bausteinen: Rutscht der Filter je hinter den Cache, wird das rot.
        let dir = tempfile::tempdir().unwrap();
        for (route, body) in anzeige_antworten(ctx_mit_schaltern(dir.path(), false, false)).await {
            assert!(body.contains("Anna"), "{route} trägt das Spiel: {body}");
            assert!(!body.contains("GER"), "{route} ohne Nation: {body}");
            assert!(
                !body.contains("TSV Schalterprobe"),
                "{route} ohne Verein: {body}"
            );
        }
    }

    #[tokio::test]
    async fn stream_folgt_eigenen_schaltern_nicht_den_monitor_plaetzen() {
        async fn text(r: Response) -> String {
            let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            String::from_utf8_lossy(&b).into_owned()
        }
        let abruf = |ctx: Arc<ServerCtx>, zweck: Option<&str>| {
            let zweck = zweck.map(str::to_string);
            async move {
                let q = Query(DeviceHeartbeat {
                    zweck,
                    ..Default::default()
                });
                text(monitor_state(State(ctx), Path(101), q, axum::http::HeaderMap::new()).await)
                    .await
            }
        };
        // Monitor-Plätze ohne Nation und Verein, Stream mit Standard
        // (Flagge an, Verein aus): Der Stream bekommt die Nation trotzdem.
        let dir = tempfile::tempdir().unwrap();
        let ctx = ctx_mit_schaltern(dir.path(), false, false);
        let monitor = abruf(ctx.clone(), None).await;
        assert!(!monitor.contains("GER"), "Monitor ohne Nation: {monitor}");
        let stream = abruf(ctx.clone(), Some("stream")).await;
        assert!(stream.contains("GER"), "Stream mit Flagge: {stream}");
        assert!(
            !stream.contains("TSV Schalterprobe"),
            "Stream ohne Verein: {stream}"
        );
        // Umgekehrt: Monitor zeigt alles, Stream-Schalter aus → Stream ohne.
        let dir2 = tempfile::tempdir().unwrap();
        let ctx2 = ctx_mit_schaltern(dir2.path(), true, true);
        let mut cfg: AppConfig =
            serde_json::from_str(&std::fs::read_to_string(&ctx2.config_path).unwrap()).unwrap();
        cfg.court_monitor.stream_nations = false;
        cfg.court_monitor.stream_clubs = false;
        std::fs::write(&ctx2.config_path, serde_json::to_string(&cfg).unwrap()).unwrap();
        let stream = abruf(ctx2.clone(), Some("stream")).await;
        assert!(!stream.contains("GER"), "Stream-Schalter aus: {stream}");
        assert!(
            !stream.contains("TSV Schalterprobe"),
            "Stream-Schalter aus: {stream}"
        );
        let monitor = abruf(ctx2, None).await;
        assert!(
            monitor.contains("GER") && monitor.contains("TSV Schalterprobe"),
            "{monitor}"
        );
    }

    #[tokio::test]
    async fn anzeige_endpunkte_mit_nation_und_verein_bei_schalter_an() {
        // Gegenprobe: Ohne sie bewiese der Test oben nichts.
        let dir = tempfile::tempdir().unwrap();
        for (route, body) in anzeige_antworten(ctx_mit_schaltern(dir.path(), true, true)).await {
            assert!(body.contains("GER"), "{route} mit Nation: {body}");
            assert!(
                body.contains("TSV Schalterprobe"),
                "{route} mit Verein: {body}"
            );
        }
    }

    #[tokio::test]
    async fn geraete_state_traegt_stil_und_der_wechsel_aendert_die_marke() {
        // ADR 0068: Der Stil reist in-band; ein Wechsel muss als neue Marke
        // ankommen, sonst bekäme der TV nach dem Umstellen nur 304.
        let mut ctx = make_ctx(1);
        let dir = tempfile::tempdir().unwrap();
        ctx.assignments_path = dir.path().join("assign.json");
        let schreibe = |stil| {
            let mut map = std::collections::HashMap::new();
            map.insert(
                "pi-s".to_string(),
                relay_proto::MonitorTarget::court_mit_stil(101, stil),
            );
            map
        };
        monitor::write_assignments(
            &ctx.assignments_path,
            &schreibe(relay_proto::MonitorStil::Riesen),
        )
        .unwrap();
        let ctx = Arc::new(ctx);
        let hole = |ctx: Arc<ServerCtx>| async move {
            let r = monitor_device_state(
                State(ctx),
                Query(DeviceQuery {
                    device: "pi-s".to_string(),
                    src: None,
                }),
                axum::http::HeaderMap::new(),
            )
            .await
            .into_response();
            let etag = r
                .headers()
                .get(header::ETAG)
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            (etag, v)
        };
        let (e1, v1) = hole(ctx.clone()).await;
        assert_eq!(v1["stil"], serde_json::json!("riesen"));
        assert_eq!(v1["courtId"], serde_json::json!(101));
        monitor::write_assignments(
            &ctx.assignments_path,
            &schreibe(relay_proto::MonitorStil::Standard),
        )
        .unwrap();
        let (e2, v2) = hole(ctx.clone()).await;
        assert!(v2.get("stil").is_none(), "Standard wird weggelassen");
        assert_ne!(e1, e2, "Stilwechsel ändert die Marke");
    }

    #[tokio::test]
    async fn debug_perf_liefert_die_zaehler_als_zahlen() {
        // Die Ableseroute der Vorher-Messung: Sie gibt aus, was die Zähler
        // stehen haben — und ausschließlich Zahlen (Wächter in `perf.rs`).
        let ctx = Arc::new(make_ctx(1));
        let _ = health(
            State(ctx.clone()),
            takt(Some("push")),
            axum::http::HeaderMap::new(),
        )
        .await;
        let _ = health(State(ctx.clone()), takt(None), axum::http::HeaderMap::new()).await;

        let antwort = debug_perf(State(ctx.clone())).await.into_response();
        assert_eq!(antwort.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(antwort.into_body(), 64 * 1024)
            .await
            .expect("Antwort lesbar");
        let v: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");

        assert_eq!(v["health_push"], 1);
        assert_eq!(v["health_poll"], 1);
        // Seit S1 bauen zwei aufeinanderfolgende Abrufe nur EINMAL — dieser
        // Test hielt bis dahin `>= 2` fest, und dass er umgeschrieben werden
        // musste, ist der Beleg der Etappe. Die Gegenprobe dazu führt
        // `zwei_abrufe_ohne_aenderung_bauen_den_zustand_nur_einmal`.
        assert_eq!(
            v["overview_builds"].as_u64().unwrap(),
            1,
            "der zweite Abruf bedient sich am Antwortcache: {v}"
        );
        // Die Uhrzeit gehört dazu, sonst ist keine Rate zu bilden.
        assert!(v["serverNowMs"].as_u64().unwrap_or(0) > 0);
    }

    // ─── Ansage-Seite (Spec ansage-im-browser, E1) ───────────────────────

    /// Server mit voll gesetzter Azure-Konfiguration und eingeschalteter
    /// Seiten-Vertonung auf einem freien Port.
    async fn ansage_server() -> (String, Arc<ServerCtx>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.json");
        let mut config = AppConfig::default();
        config.announce.page_audio = true;
        config.azure_tts.enabled = true;
        config.azure_tts.region = "westeurope".into();
        config.azure_tts.key = "geheimer-schluessel".into();
        config.azure_tts.voice = "de-DE-KatjaNeural".into();
        // Auch die Schlüssel der übrigen Dienste dürfen nie in den Feed.
        config.azure_tts.elevenlabs_key = "el-geheim".into();
        config.azure_tts.openai_key = "oa-geheim".into();
        config.azure_tts.gemini_key = "gm-geheim".into();
        config.azure_tts.openrouter_key = "or-geheim".into();
        config.save_to(&config_path).unwrap();
        let tmp = std::env::temp_dir();
        let shared = Arc::new(std::sync::Mutex::new(config.clone()));
        let ctx = Arc::new(ServerCtx::new(
            Arc::new(TabletState::default()),
            config,
            reqwest::Client::new(),
            tmp.clone(),
            config_path,
            dir.path().join("assign.json"),
            tmp,
            shared,
        ));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = router(ctx.clone());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), ctx, dir)
    }

    /// Spec tablet-demofeld: `/court/demo` liefert den Übungsmodus, ein
    /// echtes Feld weiterhin die normale Seite — die statische Route darf
    /// `/court/{id}` nicht verdrängen und umgekehrt.
    #[tokio::test]
    async fn demofeld_route_liefert_uebungsmodus_und_laesst_echte_felder_normal() {
        let (base, _ctx, _dir) = ansage_server().await;
        let demo = reqwest::get(format!("{base}/court/demo")).await.unwrap();
        assert_eq!(demo.status(), 200);
        let demo = demo.text().await.unwrap();
        assert!(demo.contains("const DEMO = '1' === '1';"));
        assert!(demo.contains("Number('0')"));
        assert!(!demo.contains("__TABLET_PIN__"));
        let feld = reqwest::get(format!("{base}/court/5"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(feld.contains("const DEMO = '__DEMO__' === '1';"));
        assert!(feld.contains("Number('5')"));
    }

    fn ansage_entwurf() -> crate::tablet::ansage::AnsageEntwurf {
        crate::tablet::ansage::AnsageEntwurf {
            hall: String::new(),
            art: relay_proto::AnsageArt::Freetext,
            court_id: None,
            match_id: None,
            gong: Some(relay_proto::AnsageGong::Info),
            lang: "de".into(),
            rate: 0.8,
            segmente: vec!["Siegerehrung".into()],
        }
    }

    #[tokio::test]
    async fn der_ansage_feed_traegt_keine_azure_daten() {
        let (base, ctx, _dir) = ansage_server().await;
        ctx.tablet.ansage().vertoner_lebt(now_ms());
        ctx.tablet.ansage().ablegen(
            ansage_entwurf(),
            Some(("audio/mpeg".into(), vec![1, 2, 3])),
            now_ms(),
        );
        let text = reqwest::get(format!("{base}/ansage/feed"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["aktiv"], true, "{text}");
        assert_eq!(v["hostAudio"], true, "{text}");
        assert_eq!(v["eintraege"].as_array().unwrap().len(), 1);
        // Kriterium 8: kein Feld und kein Wert der Azure-Konfiguration.
        let klein = text.to_lowercase();
        for verboten in [
            "azure",
            "region",
            "key",
            "westeurope",
            "geheim",
            "katja",
            "elevenlabs",
            "openai",
            "gemini",
            "openrouter",
        ] {
            assert!(!klein.contains(verboten), "{verboten} in {text}");
        }
    }

    #[tokio::test]
    async fn unter_ansage_gibt_es_nur_get() {
        let (base, _ctx, _dir) = ansage_server().await;
        let client = reqwest::Client::new();
        for pfad in ["/ansage", "/ansage/feed", "/ansage/audio/1"] {
            for methode in [
                reqwest::Method::POST,
                reqwest::Method::PUT,
                reqwest::Method::DELETE,
            ] {
                let r = client
                    .request(methode.clone(), format!("{base}{pfad}"))
                    .body("Freitext auf Azure-Kosten")
                    .send()
                    .await
                    .unwrap();
                assert_eq!(
                    r.status(),
                    reqwest::StatusCode::METHOD_NOT_ALLOWED,
                    "{methode} {pfad}"
                );
            }
        }
        let seite = reqwest::get(format!("{base}/ansage")).await.unwrap();
        assert_eq!(seite.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn ansage_audio_ist_nach_einer_minute_weg() {
        let (base, ctx, _dir) = ansage_server().await;
        let jetzt = now_ms();
        let frisch = ctx.tablet.ansage().ablegen(
            ansage_entwurf(),
            Some(("audio/mpeg".into(), vec![9; 16])),
            jetzt,
        );
        let r = reqwest::get(format!("{base}/ansage/audio/{frisch}"))
            .await
            .unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "audio/mpeg");
        assert_eq!(r.bytes().await.unwrap().len(), 16);

        let alt = ctx.tablet.ansage().ablegen(
            ansage_entwurf(),
            Some(("audio/mpeg".into(), vec![9; 16])),
            jetzt - relay_proto::ANSAGE_TTL_MS - 1,
        );
        let r = reqwest::get(format!("{base}/ansage/audio/{alt}"))
            .await
            .unwrap();
        assert_eq!(r.status(), reqwest::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn eine_seite_zaehlt_nur_als_zuhoerer_wenn_der_pc_ansagen_erzeugt() {
        let (base, ctx, _dir) = ansage_server().await;
        // Vertoner noch nie gesehen → nicht aktiv → keine Präsenz.
        let v: serde_json::Value =
            reqwest::get(format!("{base}/ansage/feed?halle=Halle%20A&hoert=1"))
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
        assert_eq!(v["grund"], "renderer_weg");
        assert!(!ctx.tablet.has_announce_listener("Halle A", now_ms()));

        ctx.tablet.ansage().vertoner_lebt(now_ms());
        // Ohne `hoert=1` (Ton nicht frei, keine Stimme): keine Präsenz.
        reqwest::get(format!("{base}/ansage/feed")).await.unwrap();
        assert!(!ctx.tablet.has_announce_listener("", now_ms()));
        // Turnier mit einer Halle: ein erfundener Hallenname zählt nicht.
        reqwest::get(format!("{base}/ansage/feed?halle=Erfunden&hoert=1"))
            .await
            .unwrap();
        assert!(!ctx.tablet.has_announce_listener("", now_ms()));
        reqwest::get(format!("{base}/ansage/feed?hoert=1"))
            .await
            .unwrap();
        assert!(ctx.tablet.has_announce_listener("", now_ms()));
    }

    #[test]
    fn praesenz_nur_fuer_hallen_die_es_gibt() {
        let zwei = vec!["Halle A".to_string(), "Halle B".to_string()];
        assert!(praesenz_halle_bekannt(&zwei, " halle a "));
        assert!(!praesenz_halle_bekannt(&zwei, "Erfunden 17"));
        assert!(
            !praesenz_halle_bekannt(&zwei, ""),
            "ohne Wahl nicht alle Hallen"
        );
        // Eine Halle: nichts zu wählen, ein Hallenname wäre erfunden.
        assert!(praesenz_halle_bekannt(&[], ""));
        assert!(!praesenz_halle_bekannt(&[], "Halle A"));
    }

    #[test]
    fn der_feed_nennt_den_grund_wenn_er_nicht_aktiv_ist() {
        let tablet = TabletState::default();
        let mut cfg = AppConfig::default();
        assert_eq!(
            ansage_feed_bauen(&tablet, &cfg, "", 0, 1_000)
                .grund
                .as_deref(),
            Some("schalter_aus")
        );
        cfg.announce.page_audio = true;
        cfg.slave_mode = true;
        let f = ansage_feed_bauen(&tablet, &cfg, "", 0, 1_000);
        assert!(!f.aktiv);
        assert_eq!(f.grund.as_deref(), Some("slave"));
        assert_eq!(
            f.host_audio,
            crate::ansage_ton::seiten_stimme_vorhanden(),
            "ohne Azure vertont der PC nur mit einer Windows-Stimme"
        );
    }
}
