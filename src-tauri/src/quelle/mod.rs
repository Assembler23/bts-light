//! Turnierquelle: woher bts-light den Turnierstand liest und wohin es
//! schreibt.
//!
//! Drei Quellen: BTP, — seit Paket L2 — ein in badhub organisiertes
//! Turnier, dessen Stand der Turnierkern lokal faltet (badhub
//! `docs/features/bts_light_steuerung.md`, ADR-0084), und ein Punktspiel
//! aus badhub (`punktspiel`, `docs/features/punktspiel.md`). **BTP-Turniere laufen
//! dabei unverändert** — dieses Modul ist die eine Stelle, an der sich die
//! Wege trennen; die Konsumenten fragen nie selbst nach der Quelle.

pub mod badhub;
pub mod btp;
pub mod punktspiel;

use crate::btp::client;
use crate::btp::model::BtpSnapshot;
use crate::btp::proto;
use crate::config::{AppConfig, QuelleArt};
use crate::tablet::state::TabletState;

/// Die Begegnung für die Monitoransicht „Begegnung“ (Spec
/// `punktspiel-monitoransicht`) — nur bei der Quelle Punktspiel. Bei einem
/// Turnier `None`, auch wenn aus einem früheren Punktspiel noch ein Paket
/// im Speicher liegt: Die Ansicht zeigt dann ihren Hinweis.
///
/// Im Hallenspieltag (ADR 0110) je Begegnung eine Sicht, in
/// Positionsreihenfolge; leer = keine Ansicht.
pub fn begegnung_sichten(config: &AppConfig) -> Vec<relay_proto::BegegnungSicht> {
    match config.quelle {
        QuelleArt::Punktspiel => punktspiel::begegnung_sichten(),
        QuelleArt::Badhub | QuelleArt::Btp => Vec::new(),
    }
}

/// Timer des Turniers für die Anzeigen („Spiel nach Zeit“, Kern ab 0.24.0)
/// — nur bei der Quelle badhub. Ein BTP-Turnier (und ein Punktspiel) fragt
/// den Kern-Zustand gar nicht erst: `None`, die Anzeigen bleiben byte-gleich.
pub fn turnier_timer(config: &AppConfig) -> Option<relay_proto::TurnierTimerView> {
    match config.quelle {
        QuelleArt::Badhub => badhub::turnier_timer(),
        QuelleArt::Btp | QuelleArt::Punktspiel => None,
    }
}

/// Liest den aktuellen Turnierstand aus der eingestellten Quelle.
///
/// Für BTP genau der bisherige Abruf (`client::fetch_snapshot` mit Host,
/// Port und Passwort aus `config.btp`), samt Fehlertext.
pub async fn stand(config: &AppConfig) -> Result<BtpSnapshot, String> {
    match config.quelle {
        QuelleArt::Btp => client::fetch_snapshot(
            &config.btp.host,
            config.btp.port,
            config.btp.password.as_deref(),
        )
        .await
        .map_err(|e| e.to_string()),
        QuelleArt::Badhub if config.slave_mode => badhub::slave::stand_vom_master(config).await,
        QuelleArt::Badhub => badhub::stand(config),
        QuelleArt::Punktspiel => punktspiel::stand().await,
    }
}

/// Schlüssel der lokalen Stores: bei BTP `None` (es gilt wie bisher
/// `tournament_name`), bei badhub die Turnier-UUID (Paket L3).
pub fn turnier_schluessel(config: &AppConfig) -> Option<String> {
    match config.quelle {
        QuelleArt::Btp => None,
        QuelleArt::Badhub if config.slave_mode => None,
        QuelleArt::Badhub => badhub::turnier_schluessel(),
        QuelleArt::Punktspiel => punktspiel::turnier_schluessel(),
    }
}

/// Ablehnung jedes Schreibwegs, wenn BTP auf „nur lesen“ steht.
pub const NUR_LESEN_TEXT: &str =
    "BTP ist auf „nur lesen“ gestellt – Eingaben im führenden Programm.";

/// Steht die Quelle BTP auf „nur lesen“ (Spec `btp-nur-lesen`)? Dann führt
/// ein anderes Programm BTP, und kein Schreibweg darf BTP berühren. Bei
/// badhub und Punktspiel ohne Wirkung.
pub fn btp_nur_lesen(config: &AppConfig) -> bool {
    config.quelle == QuelleArt::Btp && config.btp_nur_lesen
}

/// Darf gerade geschrieben werden? Bei BTP immer (wie bisher — ob BTP
/// erreichbar ist, zeigt erst der Schreibversuch); bei badhub nur mit
/// gültiger Lease. Damit schweigen Auto-Vergabe und Schiedsrichter-Abgleich
/// ohne Lease, statt jeden Takt eine Warnung zu schreiben.
pub fn schreiben_moeglich(config: &AppConfig) -> bool {
    match config.quelle {
        // „Nur lesen“: Auto-Vergabe, Schiedsrichter und Aufrufmarke schweigen.
        QuelleArt::Btp => !config.btp_nur_lesen,
        QuelleArt::Badhub => !config.slave_mode && badhub::schreiben_moeglich(),
        QuelleArt::Punktspiel => !config.slave_mode && punktspiel::schreiben_moeglich(),
    }
}

/// Antwort an ein TL-Gerät, wenn ein Schreibweg scheitert: bei BTP wortgleich
/// wie bisher (`BtpError`, „BTP hat abgelehnt: …“), bei badhub die Ablehnung
/// selbst — die Halle soll nicht „BTP“ lesen, wo es kein BTP gibt.
pub fn schreib_ablehnung(config: &AppConfig, fehler: &str) -> relay_proto::TlResponse {
    // „Nur lesen“: BTP hat nichts gesehen — kein „BTP hat abgelehnt“.
    if btp_nur_lesen(config) {
        return relay_proto::TlResponse::err(relay_proto::TlErrorCode::NotAllowed, fehler);
    }
    match config.quelle {
        QuelleArt::Btp => relay_proto::TlResponse::err(
            relay_proto::TlErrorCode::BtpError,
            format!("BTP hat abgelehnt: {fehler}"),
        ),
        // Punktspiel: die Meldung von badhub selbst, wie beim badhub-Turnier.
        QuelleArt::Badhub | QuelleArt::Punktspiel => {
            relay_proto::TlResponse::err(relay_proto::TlErrorCode::KernAbgelehnt, fehler)
        }
    }
}

/// Was beim Start der Übertragung je Quelle läuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuellenStart {
    /// Abgleich mit badhub (Ereignisse, Paket) — nur bei Quelle badhub.
    pub kern_abgleich: bool,
    /// BTP-Nebendienste (TP-Takt, TP-Datei-Suche) — nur bei BTP.
    pub btp_dienste: bool,
}

/// Der eine Abzweig beim Start (`commands::start_sync_kern`): Bei BTP startet
/// nichts Neues (kein Kern, kein Abgleich, kein Zustand), bei badhub wird
/// das gekoppelte Turnier von der Platte geladen. `daten` = App-Datenordner.
pub fn starten(config: &AppConfig, daten: Option<&std::path::Path>) -> QuellenStart {
    match config.quelle {
        QuelleArt::Btp => QuellenStart {
            kern_abgleich: false,
            btp_dienste: true,
        },
        QuelleArt::Badhub => {
            // Auch der Slave lädt sein Paket (Namen, Felder); einen eigenen
            // Abgleich, eine Lease oder eine Outbox hat er nicht — den Stand
            // liest er vom Master (`badhub::slave`).
            let geladen = daten.is_some_and(|d| badhub::starten(config, d));
            QuellenStart {
                kern_abgleich: !config.slave_mode && geladen,
                btp_dienste: false,
            }
        }
        QuelleArt::Punktspiel => {
            // Kein Kern, kein Abgleich: das Paket holt `punktspiel::stand`
            // im Takt der Sync-Schleife selbst.
            if let Some(d) = daten {
                punktspiel::starten(config, d);
            }
            QuellenStart {
                kern_abgleich: false,
                btp_dienste: false,
            }
        }
    }
}

/// Feld sperren oder freigeben (TL-Web `LockCourt`, Setup). Bei Quelle
/// badhub wird daraus der Kernbefehl `feld_sperren` (Kern 0.27.0, badhub
/// ADR-0105) — `Some` mit dem Ergebnis. Bei BTP und Punktspiel `None`: dort
/// bleibt es bei der lokalen Sperrliste, unverändert.
pub fn feld_sperren(
    config: &AppConfig,
    court_id: i64,
    gesperrt: bool,
) -> Option<Result<(), String>> {
    match config.quelle {
        QuelleArt::Badhub => Some(badhub_weiche(config, || {
            badhub::feld_sperren(court_id, gesperrt)
        })),
        QuelleArt::Btp | QuelleArt::Punktspiel => None,
    }
}

/// Bei Quelle badhub: die Sperren des Kerns zum jetzigen Zeitpunkt (von Hand
/// und geplant, `turnierkern::feld_gesperrt`) in die Laufzeit-Sperrliste des
/// Tablets übernehmen — daraus lesen Feldansicht, TL-Plan und Auto-Vergabe.
/// BTP und Punktspiel: nichts (lokale Sperrliste wie bisher).
pub fn sperren_abgleichen(config: &AppConfig, tablet: &TabletState) {
    if config.quelle != QuelleArt::Badhub || config.slave_mode {
        return;
    }
    if let Some(liste) = badhub::gesperrte_felder_jetzt() {
        tablet.set_kern_sperren(liste);
    }
}

/// Nach jedem Zyklus der Sync-Schleife, wenn der neue Stand gesetzt ist. Nur
/// das Punktspiel tut hier etwas (laufenden Punktestand und Punktverlauf an badhub melden, in
/// einer eigenen Aufgabe — der Zyklus wartet nicht); bei BTP und
/// badhub-Turnieren passiert nichts.
pub fn nach_zyklus(config: &AppConfig, tablet: &TabletState, snapshot: &BtpSnapshot) {
    if config.quelle == QuelleArt::Punktspiel && !config.slave_mode {
        punktspiel::punktestand_melden(tablet);
        punktspiel::verlauf_melden(snapshot, tablet);
    }
}

/// Laufen die BTP-eigenen Nebendienste (TP-Datei-Upload, TP-Takt,
/// TP-Datei-Suche)? Nur bei Quelle BTP — für badhub-Turniere gibt es keine
/// TP-Datei (badhub-Spec „Turnierseite und Liveticker“).
pub fn btp_dienste(config: &AppConfig) -> bool {
    config.quelle == QuelleArt::Btp
}

/// Darf ein gescheiterter Ergebnis-Write in die BTP-Nachschub-Queue? Nur bei
/// BTP: Bei badhub scheitert ein Write nie am Netz, nur am Kern oder an der
/// fehlenden Lease — ein Nachschub wiederholte dieselbe Ablehnung.
pub fn nachschub_moeglich(config: &AppConfig) -> bool {
    config.quelle == QuelleArt::Btp && !config.btp_nur_lesen
}

// ── Schreibwege ─────────────────────────────────────────────────────────────
//
// Dünne Weichen statt des früheren Re-Exports: bei BTP derselbe Aufruf wie
// vorher (gleiche Argumente, gleiche Reihenfolge, kein zusätzliches Warten),
// bei badhub kein BTP-Kontakt und keine Nebenwirkung auf BTP-Merker
// (`eigene_writes`, Schreib-Gate, Nachschub), sondern Kernbefehle unter der
// Lease (Paket L3, `badhub::schreiben`). Am Slave schreibt niemand.

/// Fehler eines Schreibwegs am badhub-Slave.
const SLAVE_SCHREIBT_NICHT: &str =
    "Dieser Rechner ist ein Ansage-Slave — Eingaben nur am Turnier-PC.";

fn badhub_weiche<T>(
    config: &AppConfig,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if config.slave_mode {
        return Err(SLAVE_SCHREIBT_NICHT.into());
    }
    f()
}

/// Schreibweg eines Punktspiels: wie [`badhub_weiche`], aber der Aufruf geht
/// per HTTPS an badhub und wartet.
async fn punktspiel_weiche<T>(
    config: &AppConfig,
    f: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    if config.slave_mode {
        return Err(SLAVE_SCHREIBT_NICHT.into());
    }
    f.await
}

pub(crate) async fn write_result_to_btp(
    config: &AppConfig,
    update: &proto::MatchUpdate,
) -> Result<(), String> {
    // Riegel „nur lesen“: vor jedem Socket, auch vor dem LOGIN.
    if btp_nur_lesen(config) {
        return Err(NUR_LESEN_TEXT.into());
    }
    match config.quelle {
        QuelleArt::Btp => btp::write_result_to_btp(config, update).await,
        QuelleArt::Badhub => badhub_weiche(config, || badhub::ergebnis(update)),
        QuelleArt::Punktspiel => punktspiel_weiche(config, punktspiel::ergebnis(update)).await,
    }
}

pub(crate) async fn write_result_settled(
    config: &AppConfig,
    tablet: &TabletState,
    update: &proto::MatchUpdate,
) -> Result<(), String> {
    // Riegel „nur lesen“: vor jedem Socket, auch vor dem LOGIN.
    if btp_nur_lesen(config) {
        return Err(NUR_LESEN_TEXT.into());
    }
    match config.quelle {
        QuelleArt::Btp => btp::write_result_settled(config, tablet, update).await,
        QuelleArt::Badhub => badhub_weiche(config, || badhub::ergebnis(update)),
        QuelleArt::Punktspiel => punktspiel_weiche(config, punktspiel::ergebnis(update)).await,
    }
}

pub(crate) async fn write_courts_to_btp(
    config: &AppConfig,
    courts: &[proto::CourtAssignment],
    match_courts: &[proto::MatchCourt],
) -> Result<(), String> {
    // Riegel „nur lesen“: vor jedem Socket, auch vor dem LOGIN.
    if btp_nur_lesen(config) {
        return Err(NUR_LESEN_TEXT.into());
    }
    match config.quelle {
        QuelleArt::Btp => btp::write_courts_to_btp(config, courts, match_courts).await,
        QuelleArt::Badhub => badhub_weiche(config, || badhub::feld_vergabe(courts)),
        QuelleArt::Punktspiel => punktspiel_weiche(config, punktspiel::feld_vergabe(courts)).await,
    }
}

pub(crate) async fn write_officials_to_btp(
    config: &AppConfig,
    entries: &[proto::MatchCourt],
    zyklus: &BtpSnapshot,
    tablet: &TabletState,
) -> Result<Vec<proto::MatchCourt>, String> {
    // Riegel „nur lesen“: vor jedem Socket, auch vor dem LOGIN.
    if btp_nur_lesen(config) {
        return Err(NUR_LESEN_TEXT.into());
    }
    match config.quelle {
        QuelleArt::Btp => btp::write_officials_to_btp(config, entries, zyklus, tablet).await,
        QuelleArt::Badhub => badhub_weiche(config, || badhub::offizielle(entries)),
        // Ein Punktspiel kennt keine Schiedsrichter-Besetzung in badhub: lokal erledigt.
        QuelleArt::Punktspiel => Ok(entries.to_vec()),
    }
}

pub(crate) async fn write_highlight_to_btp(
    config: &AppConfig,
    entries: &[proto::HighlightEntry],
) -> Result<usize, String> {
    // Riegel „nur lesen“: vor jedem Socket, auch vor dem LOGIN.
    if btp_nur_lesen(config) {
        return Err(NUR_LESEN_TEXT.into());
    }
    match config.quelle {
        QuelleArt::Btp => btp::write_highlight_to_btp(config, entries).await,
        // Zeilenfarbe gibt es nur in BTP; bei Kern-Turnieren gilt der lokale
        // Aufrufzustand — Erfolg ohne Kernbefehl.
        QuelleArt::Badhub | QuelleArt::Punktspiel => Ok(entries.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::btp::proto::MatchUpdate;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Konfiguration mit badhub als Quelle und einer BTP-Adresse, an der ein
    /// Lauscher jede Verbindung zählt.
    async fn badhub_mit_lauscher() -> (AppConfig, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let zaehler = Arc::new(AtomicUsize::new(0));
        let z = zaehler.clone();
        tokio::spawn(async move {
            while let Ok((_s, _)) = listener.accept().await {
                z.fetch_add(1, Ordering::SeqCst);
            }
        });
        let config = AppConfig {
            quelle: QuelleArt::Badhub,
            btp: crate::config::BtpConfig {
                host: "127.0.0.1".into(),
                port,
                password: None,
            },
            ..AppConfig::default()
        };
        (config, zaehler)
    }

    /// BTP und Punktspiel fragen den Kern-Zustand nie: kein Timer, die
    /// Anzeigen bleiben byte-gleich — auch wenn ein badhub-Zustand im Speicher
    /// läge.
    #[test]
    fn turnier_timer_nur_bei_quelle_badhub() {
        for quelle in [QuelleArt::Btp, QuelleArt::Punktspiel] {
            let config = AppConfig {
                quelle,
                ..AppConfig::default()
            };
            assert_eq!(turnier_timer(&config), None);
        }
    }

    fn update(id: i64) -> MatchUpdate {
        MatchUpdate {
            btp_match_id: id,
            draw_id: 1,
            planning_id: 1,
            sets: vec![(21, 10), (21, 10)],
            team1_won: true,
            duration_mins: 20,
            netto_mins: None,
            score_status: 0,
            free_court_id: Some(1),
            player_ids: vec![],
            end_ts_ms: Some(1),
            officials: None,
            shuttles: 0,
        }
    }

    fn leer() -> BtpSnapshot {
        BtpSnapshot {
            tournament_name: String::new(),
            rest_minutes: None,
            matches: vec![],
            courts: vec![],
            locations: vec![],
            court_infos: vec![],
            events: vec![],
            entries: vec![],
            officials: vec![],
        }
    }

    #[tokio::test]
    async fn badhub_schreibt_nie_nach_btp_und_legt_keinen_nachschub_an() {
        let (config, zaehler) = badhub_mit_lauscher().await;
        let tablet = TabletState::default();
        let dir = tempfile::tempdir().unwrap();
        tablet.set_btp_retry_path(dir.path().join("btp-retry.json"));

        // Ohne Lease (hier: ohne geladenes Turnier) lehnt der Kern-Weg ab —
        // ohne BTP zu berühren.
        assert!(write_result_to_btp(&config, &update(7)).await.is_err());
        assert!(write_result_settled(&config, &tablet, &update(7))
            .await
            .is_err());
        let _ = write_courts_to_btp(&config, &[], &[]).await;
        let _ = write_officials_to_btp(&config, &[], &leer(), &tablet).await;
        // Zeilenfarbe gibt es nur in BTP: lokal Erfolg ohne Kernbefehl.
        assert_eq!(write_highlight_to_btp(&config, &[]).await, Ok(0));

        // Keine Verbindung zu BTP, kein Nachschub-Eintrag, keine Datei.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(zaehler.load(Ordering::SeqCst), 0);
        assert!(!tablet.btp_retry_pending(7));
        assert!(!dir.path().join("btp-retry.json").exists());
        assert!(!nachschub_moeglich(&config));
        assert!(!btp_dienste(&config));
    }

    /// „BTP nur lesen“: Kein Schreibweg öffnet einen Socket zu BTP, nichts
    /// landet im Nachschub — der TP-Upload (nur lesend) bleibt erlaubt.
    #[tokio::test]
    async fn nur_lesen_schreibt_nie_nach_btp() {
        let (mut config, zaehler) = badhub_mit_lauscher().await;
        config.quelle = QuelleArt::Btp;
        config.btp_nur_lesen = true;
        let tablet = TabletState::default();
        let dir = tempfile::tempdir().unwrap();
        tablet.set_btp_retry_path(dir.path().join("btp-retry.json"));

        let text = Err(NUR_LESEN_TEXT.to_string());
        assert_eq!(write_result_to_btp(&config, &update(7)).await, text);
        assert_eq!(
            write_result_settled(&config, &tablet, &update(7)).await,
            text
        );
        assert_eq!(write_courts_to_btp(&config, &[], &[]).await, text);
        assert_eq!(
            write_officials_to_btp(&config, &[], &leer(), &tablet)
                .await
                .map(|_| ()),
            text
        );
        assert_eq!(
            write_highlight_to_btp(&config, &[]).await.map(|_| ()),
            text
        );

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(zaehler.load(Ordering::SeqCst), 0);
        assert!(!tablet.btp_retry_pending(7));
        assert!(btp_nur_lesen(&config));
        assert!(!schreiben_moeglich(&config));
        assert!(!nachschub_moeglich(&config));
        assert!(btp_dienste(&config));
    }

    /// Der Schalter gilt nur für BTP: Bei einem badhub-Turnier bleiben die
    /// Kern-Wege unberührt.
    #[tokio::test]
    async fn nur_lesen_wirkt_nicht_bei_badhub() {
        let (mut config, _) = badhub_mit_lauscher().await;
        config.btp_nur_lesen = true;
        assert!(!btp_nur_lesen(&config));
        assert_eq!(write_highlight_to_btp(&config, &[]).await, Ok(0));
    }

    #[test]
    fn alte_config_ohne_nur_lesen_liest_aus() {
        let mut alt = serde_json::to_value(AppConfig::default()).unwrap();
        alt.as_object_mut().unwrap().remove("btp_nur_lesen");
        let config: AppConfig = serde_json::from_value(alt).unwrap();
        assert!(!config.btp_nur_lesen);
        assert!(schreiben_moeglich(&config));
        assert!(nachschub_moeglich(&config));
    }

    #[test]
    fn btp_bleibt_vorgabe_mit_nachschub_und_tp_diensten() {
        // Konfiguration ohne Quellenangabe → BTP, kein Kern-Task.
        let mut alt = serde_json::to_value(AppConfig::default()).unwrap();
        alt.as_object_mut().unwrap().remove("quelle");
        let config: AppConfig = serde_json::from_value(alt).unwrap();
        assert_eq!(config.quelle, QuelleArt::Btp);
        assert!(nachschub_moeglich(&config));
        assert!(btp_dienste(&config));
        let dir = tempfile::tempdir().unwrap();
        let start = starten(&config, Some(dir.path()));
        assert_eq!(
            start,
            QuellenStart {
                kern_abgleich: false,
                btp_dienste: true
            }
        );
        // Und es entsteht nichts unter `turniere/`.
        assert!(!dir.path().join("turniere").exists());
        // Paket L3: kein Kern-Schlüssel, Schreiben wie bisher immer erlaubt,
        // Ablehnungstext wortgleich wie vor L3.
        assert_eq!(turnier_schluessel(&config), None);
        assert!(schreiben_moeglich(&config));
        let r = schreib_ablehnung(&config, "Zeitüberschreitung");
        assert_eq!(r.code, Some(relay_proto::TlErrorCode::BtpError));
        assert_eq!(
            r.error.as_deref(),
            Some("BTP hat abgelehnt: Zeitüberschreitung")
        );
        assert_eq!(r.ablehnung, None);
    }

    #[tokio::test]
    async fn badhub_liest_kein_btp() {
        let (config, zaehler) = badhub_mit_lauscher().await;
        // Der Prozesszustand der Kern-Quelle kann von anderen Tests gesetzt
        // sein; hier zählt nur, dass BTP nicht angesprochen wird.
        let _ = stand(&config).await;
        let slave = AppConfig {
            slave_mode: true,
            ..config.clone()
        };
        // Der Slave liest vom Master (hier: nicht gekoppelt), nie BTP.
        let e = stand(&slave).await.unwrap_err();
        assert!(e.contains("Slave") || e.contains("koppeln"), "{e}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(zaehler.load(Ordering::SeqCst), 0);
    }
}
