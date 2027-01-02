//! bts-relay – Cloud-Relay für den digitalen Tablet-Spielzettel.
//!
//! Auf IT-verwalteten Turnier-PCs blockiert die Windows-Firewall eingehende
//! Verbindungen; manche Hallen-WLANs isolieren die Geräte. Dann erreichen
//! die Tablets bts-light nicht direkt. Dieser Relay löst das: bts-light
//! **und** die Tablets verbinden sich nur noch *nach außen* zu badhub.de –
//! eine ausgehende Verbindung lässt jede Firma-IT durch.
//!
//! Der Relay ist ein reiner Broker ohne Persistenz. Jede bts-light-
//! Installation hat über ihre `install_id` einen eigenen **Namespace** –
//! Turniere kollidieren nicht. Pro Namespace gibt es genau einen „Host"
//! (bts-light) und beliebig viele Tablets, je an einen Court gebunden.
//!
//! Läuft als systemd-Dienst auf dem Hetzner-Server hinter nginx
//! (`https://badhub.de/bts-relay/` → `127.0.0.1:8090`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use include_dir::{include_dir, Dir};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, Mutex};

use relay_proto::{
    device_code, html_escape, path_encode, CourtBrief, HostFrame, MatchBrief, MonitorConfig,
    MonitorControl, MonitorDeviceInfo, MonitorMatch, MonitorPlayer, MonitorState, MonitorUpload,
    PlayerBrief, RelayFrame, ResultBody, ResultResponse, ServerMsg, SetAb, TabletMsg, TlAction,
    TlErrorCode, TlResponse,
};

/// Die Tablet-Spielzettel-UI – dieselbe Datei wie in der bts-light-App.
const TABLET_HTML: &str = include_str!("../../src-tauri/assets/tablet.html");

/// Fingerabdruck der ausgelieferten Tablet-Seite (Spec
/// `tablet-version-abgleich`) — **einmal** berechnet.
///
/// Sonst würden bei jedem Lebenszeichen jedes Tablets die vollen ~210 KB
/// `tablet.html` gehasht; bei zwanzig Geräten im Sekundentakt ist das
/// messbare Arbeit für ein Ergebnis, das sich zur Laufzeit nie ändert
/// (Review-Fund 24.08.2026).
///
/// Über das **unersetzte** `TABLET_HTML`: Sonst trüge jedes Feld eine eigene
/// Marke (der Platzhalter ist Teil des Textes) und keine passte zur anderen.
fn seiten_marke() -> &'static str {
    static MARKE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    MARKE.get_or_init(|| relay_proto::seiten_marke(TABLET_HTML))
}

/// Die Turnierleitungs-Oberfläche – dieselbe Datei wie in der bts-light-App.
/// Eine Quelle für LAN und Cloud: Was im Hallennetz erprobt wurde, ist
/// unterwegs dieselbe Seite.
const TL_HTML: &str = include_str!("../../src-tauri/assets/tl.html");
/// Meetingpoint-Seite (Spec `meetingpoint-spielbereit`).
const MEETINGPOINT_HTML: &str = include_str!("../../src-tauri/assets/meetingpoint.html");

/// Die Court-Monitor-Anzeige – dieselbe Datei wie in der bts-light-App.
const MONITOR_HTML: &str = include_str!("../../src-tauri/assets/monitor.html");
/// Die Zähltafel – dieselbe Datei wie in der bts-light-App (Spec
/// zaehltafel-anzeige-huelle). Platzhalter wie `monitor.html`.
const TAFEL_HTML: &str = include_str!("../../src-tauri/assets/tafel.html");
/// Die Stream-Einblendung für OBS (ADR 0069) — dieselbe Datei wie im LAN.
const STREAM_HTML: &str = include_str!("../../src-tauri/assets/stream.html");
/// Stream-Werbung (ADR 0092): dieselbe Datei wie im LAN.
const STREAM_WERBUNG_HTML: &str = include_str!("../../src-tauri/assets/stream-werbung.html");

/// Der „In Vorbereitung"-Info-Monitor – dieselbe Datei wie im LAN. Leitet
/// seinen Basis-Pfad aus der eigenen URL ab, läuft also unter `/{ns}/…` ohne
/// Templating.
const PREPARATION_HTML: &str = include_str!("../../src-tauri/assets/preparation.html");
/// Monitoransicht „Begegnung“ für Punktspiele (Spec punktspiel-monitoransicht).
const BEGEGNUNG_HTML: &str = include_str!("../../src-tauri/assets/begegnung.html");
/// Zwei Begegnungen nebeneinander und alle kompakt (Hallenspieltag, ADR 0110).
const SPIELTAG_HTML: &str = include_str!("../../src-tauri/assets/spieltag.html");

/// Die Vollbild-Werbe-Anzeige (Rotation) – dieselbe Datei wie im LAN. Leitet
/// ihren Basis-Pfad aus der eigenen URL ab, läuft also unter `/{ns}/info/ad`.
const AD_HTML: &str = include_str!("../../src-tauri/assets/ad.html");

/// Die Court-Übersicht (alle Felder × aktuelles Spiel) – dieselbe Datei wie im
/// LAN. Leitet ihren Basis-Pfad aus der eigenen URL ab und holt ihre Daten über
/// `<BASE>health`; läuft also unter `/{ns}/info/overview` gegen `/{ns}/health`.
const OVERVIEW_HTML: &str = include_str!("../../src-tauri/assets/overview.html");

/// Die Kombi-Anzeige (bis zu drei Felder als Bänder) – dieselbe Datei wie im
/// LAN. Im Cloud-Modus liegt sie unter `/{ns}/info/combo` statt `/combo`: Die
/// Slave-Brücke der fernen Halle reicht `/info/*` durch, `/combo` nicht — so
/// geht die Kombi dort auch mit einem älteren bts-light am Slave-PC.
const COMBO_HTML: &str = include_str!("../../src-tauri/assets/combo.html");

/// Die Anzeige-Hülle fürs Tablet – dieselbe Datei wie in der bts-light-App
/// (Spec zaehltafel-anzeige-huelle). Platzhalter wie Tablet/Monitor.
const ANZEIGE_HTML: &str = include_str!("../../src-tauri/assets/anzeige.html");

/// Gebündelte SVG-Länderflaggen (IOC-Code → `<code>.svg`), ausgeliefert
/// unter `/{ns}/flags/{file}`.
static FLAGS: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../src-tauri/assets/flags");

/// Obergrenze gleichzeitiger Werbebilder je Namespace.
const MAX_ADS: usize = 24;

/// Obergrenze der Gesamtgröße aller Werbebilder eines Namespace (12 MB).
const MAX_ADS_TOTAL: usize = 12 * 1024 * 1024;

/// Obergrenze fürs Turnierlogo (2 MB) – dasselbe Maß, das die bts-light-App
/// beim Setzen des Logos erzwingt. Ein eigener, knapper Cap statt des vollen
/// Ad-Budgets: das Logo ist naturgemäß klein und soll die Speicherobergrenze
/// je Namespace nicht verdoppeln.
const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;

/// Body-Limit der Werbe-Upload-Route – Base64 bläht die Rohdaten ~+33 % auf.
const MONITOR_UPLOAD_LIMIT: usize = 20 * 1024 * 1024;

/// Obergrenze gleichzeitiger Tablets je Namespace (einfacher Missbrauchs-
/// Schutz – ein reales Turnier hat höchstens ~30 Felder).
const MAX_TABLETS_PER_NS: usize = 64;

/// Höchstzahl verschiedener Felder (CourtIDs), für die ein Namespace
/// überhaupt Einträge führt — über alle Feld-Karten zusammen. Der Deckel
/// hängt bewusst NICHT an der Feldliste des Hosts: Die ist nach einem
/// Relay-Neustart leer, und ein Host (oder wer sich dafür ausgibt) könnte
/// sonst mit immer neuen CourtIDs beliebig viele Einträge anlegen. Das
/// größte bekannte Turnier hat 26 Felder.
const MAX_FELD_SCHLUESSEL_JE_NS: usize = 128;

// ── Deckel (Spec relay-haerten, PR 4; ADR 0090) ─────────────────────────
//
// Zwei Arten: FACHLICHE Deckel verwerfen oder kürzen und melden einmal —
// die Verbindung bleibt. TRANSPORT-Deckel sind reiner Speicherschutz am
// WebSocket und trennen; sie liegen weit über allem, was ein echtes Gerät
// sendet.

/// Höchstzahl Sätze in einem Punktestand (abgeschlossene Sätze).
const MAX_SAETZE: usize = 10;
/// Größte Spiel-Beschreibung (`MatchBrief`), serialisiert. Ein echter Brief
/// mit Doppel, Schiedsrichtern und Zähltafelbediener bleibt unter 2 KiB
/// (Test `echter_brief_bleibt_weit_unter_dem_deckel`).
const MAX_BRIEF_LEN: usize = 16 * 1024;
/// Längster Feldname bzw. Hallenname vom Host, in Zeichen.
const MAX_FELD_TEXT: usize = 128;
/// Längste Hallenfarbe (`#rrggbb`).
const MAX_FARBE: usize = 16;
/// Größter Sprachdienst-Block (`AzureTtsShare`), serialisiert.
const MAX_AZURE_LEN: usize = 8 * 1024;
/// Höchstzahl aufgerufener Spiele in der Liste.
const MAX_PREPARED: usize = 200;
/// Größte Liste der aufgerufenen Spiele, serialisiert.
const MAX_PREPARED_LEN: usize = 256 * 1024;
/// Längste Kennung, längster Zugang und längstes Profil eines TL-Geräts.
const MAX_TL_TEXT: usize = 256;
/// Monitor-Steuerung: Einträge je Karte und Länge einer Geräte-Kennung.
const MAX_CONTROL_EINTRAEGE: usize = 256;
const MAX_CONTROL_SCHLUESSEL: usize = 64;
/// Längster Turniername im Monitor-Upload.
const MAX_TURNIERNAME: usize = 256;

/// Transport-Deckel der Tablet-Verbindung. Der größte fachlich zulässige
/// Frame ist ein Zustand von 64 KiB; selbst der Zustand einer alten
/// Format-1-Seite (bis 590 KB) bleibt darunter und wird fachlich verworfen
/// statt die Verbindung zu kosten.
const WS_MAX_TABLET: usize = 1024 * 1024;
/// Monitor- und TL-Verbindung: Die Seiten senden nichts bzw. einen
/// Zugangs-Frame.
const WS_MAX_ANZEIGE: usize = 64 * 1024;
/// Träger der fernen Halle: Ein 590-KB-Zustand einer alten Seite wird im
/// Umschlag zweimal escaped und landet bei rund 1 MiB — mit 1 MiB würde die
/// ferne Halle bei jedem Punkt getrennt.
const WS_MAX_TRAEGER: usize = 4 * 1024 * 1024;
/// Host: Der Relay verwirft einen zu großen Zettel erst NACH dem Empfang.
/// Der Deckel muss also über dem größten fachlich zulässigen Frame samt
/// JSON-Escaping (bis zum Doppelten) liegen — sonst würfe ein Sammeldruck
/// den Turnier-PC ab.
const WS_MAX_HOST: usize = 2 * MAX_SCORESHEET_HTML_LEN + 64 * 1024;

const _: () = assert!(WS_MAX_HOST >= 2 * MAX_SCORESHEET_HTML_LEN);
const _: () = assert!(WS_MAX_TABLET > 8 * MAX_STATE_LEN);
const _: () = assert!(WS_MAX_TRAEGER > 4 * relay_proto::MAX_CARRIER_PAYLOAD_LEN);
const _: () = assert!(WS_MAX_ANZEIGE >= 16 * 1024);

/// Mengen-Takt je Tablet-Sitzung, kleine Frames (Punkt, Ballwechsel, Akku,
/// Ruf, Einzel-Ereignis): Die Seite sperrt 0,7 s je Punkt, je Punkt gehen
/// etwa vier Frames — höchstens rund sechs je Sekunde.
const TAKT_SCHWUNG: f64 = 60.0;
const TAKT_JE_SEKUNDE: f64 = 20.0;
/// Mengen-Takt der kompletten Abgleiche — je ein eigener Eimer für
/// `rally_sync` und `match_event_sync`. Weit großzügiger als die vier der
/// Spec, und das mit Absicht: Jedes „zurück" am Tablet schickt BEIDE
/// Abgleiche, ohne Punkt-Sperre (nur 250 ms Entprellung), und es gibt 50
/// Rücknahme-Schritte. Ein verworfener `rally_sync` wird nie wiederholt —
/// der Host behielte zurückgenommene Ballwechsel im Punktverlauf. 30 auf
/// einmal plus 2 je Sekunde tragen alle 50 Schritte in schnellster Folge;
/// die Nutzlast ist je Frame auf wenige KiB gedeckelt.
const TAKT_SYNC_SCHWUNG: f64 = 30.0;
const TAKT_SYNC_JE_SEKUNDE: f64 = 2.0;
/// Mengen-Takt des gespiegelten Zustands (`state_sync`). Die Seite spiegelt
/// je Punkt und je „zurück" einmal — auch hier tragen 30 + 3 je Sekunde eine
/// volle Rücknahme-Serie. Ohne Takt ließe sich mit 64-KiB-Zuständen im
/// Dauerfeuer das eine Schloss aller Turniere belegen (jeder wird geparst
/// und verglichen).
const TAKT_ZUSTAND_SCHWUNG: f64 = 30.0;
const TAKT_ZUSTAND_JE_SEKUNDE: f64 = 3.0;

/// Eimer-Verfahren als reiner Zustand: `schwung` Einheiten auf einmal,
/// danach wächst das Kontingent mit `je_sekunde` nach.
#[derive(Debug, Clone, Copy)]
struct Eimer {
    stand: f64,
    seit: std::time::Instant,
}

impl Eimer {
    fn voll(schwung: f64, jetzt: std::time::Instant) -> Self {
        Self {
            stand: schwung,
            seit: jetzt,
        }
    }

    /// Nimmt eine Einheit, falls eine da ist.
    fn nimm(&mut self, schwung: f64, je_sekunde: f64, jetzt: std::time::Instant) -> bool {
        let gewachsen = jetzt.saturating_duration_since(self.seit).as_secs_f64() * je_sekunde;
        self.stand = (self.stand + gewachsen).min(schwung);
        self.seit = jetzt;
        if self.stand >= 1.0 {
            self.stand -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Kürzt einen Text auf `max` Zeichen (an einer Zeichengrenze).
fn kuerze(text: &mut String, max: usize) {
    if text.chars().count() > max {
        *text = text.chars().take(max).collect();
    }
}

/// Wendet die fachlichen Deckel auf ein Host-Frame an: kürzt, leert oder
/// verwirft (`None`). Der zweite Wert ist ein Hinweis fürs Log — der
/// Aufrufer meldet jeden nur einmal je Host-Sitzung.
fn host_frame_deckeln(frame: HostFrame) -> (Option<HostFrame>, Option<&'static str>) {
    let groesse = |v: &dyn Fn() -> serde_json::Result<Vec<u8>>| v().map_or(usize::MAX, |b| b.len());
    match frame {
        HostFrame::MatchAssigned {
            court_id,
            mut court_label,
            mut hall,
            match_brief,
            on_court_since_ms,
            mut host_sets,
        } => {
            if groesse(&|| serde_json::to_vec(&match_brief)) > MAX_BRIEF_LEN {
                return (
                    None,
                    Some("Spiel-Beschreibung über 16 KiB — Zuweisung verworfen"),
                );
            }
            kuerze(&mut court_label, MAX_FELD_TEXT);
            kuerze(&mut hall, MAX_FELD_TEXT);
            let mut hinweis = None;
            if host_sets.len() > MAX_SAETZE {
                // Ohne Host-Sätze steigt ein Ersatz-Tablet eben bei 0:0 ein
                // — besser als die Zuweisung zu verlieren.
                host_sets.clear();
                hinweis = Some("mehr als zehn Host-Sätze — ohne Sätze durchgereicht");
            }
            (
                Some(HostFrame::MatchAssigned {
                    court_id,
                    court_label,
                    hall,
                    match_brief,
                    on_court_since_ms,
                    host_sets,
                }),
                hinweis,
            )
        }
        HostFrame::MatchCleared {
            court_id,
            mut court_label,
            mut hall,
        } => {
            // Das Räumen wirkt immer; nur die Texte werden gekürzt.
            kuerze(&mut court_label, MAX_FELD_TEXT);
            kuerze(&mut hall, MAX_FELD_TEXT);
            (
                Some(HostFrame::MatchCleared {
                    court_id,
                    court_label,
                    hall,
                }),
                None,
            )
        }
        HostFrame::Courts {
            mut courts,
            mut azure_tts,
            reconnect_legacy_rev,
        } => {
            for c in &mut courts {
                kuerze(&mut c.label, MAX_FELD_TEXT);
                kuerze(&mut c.hall, MAX_FELD_TEXT);
                if let Some(farbe) = &mut c.hall_color {
                    kuerze(farbe, MAX_FARBE);
                }
            }
            let mut hinweis = None;
            if azure_tts
                .as_ref()
                .is_some_and(|a| groesse(&|| serde_json::to_vec(a)) > MAX_AZURE_LEN)
            {
                azure_tts = None;
                hinweis = Some("Sprachdienst-Block über 8 KiB — nicht übernommen");
            }
            (
                Some(HostFrame::Courts {
                    courts,
                    azure_tts,
                    reconnect_legacy_rev,
                }),
                hinweis,
            )
        }
        HostFrame::Prepared { mut prepared } => {
            let mut hinweis = None;
            // Erst die Zahl kappen (wie bisher im Arm), dann messen — sonst
            // serialisierte ein überlanger Push unnötig viel unter dem Schloss.
            prepared.truncate(MAX_PREPARED);
            if groesse(&|| serde_json::to_vec(&prepared)) > MAX_PREPARED_LEN {
                // Ehrliche Fehlanzeige statt einer abgeschnittenen Liste
                // (wie beim TL-Zustand).
                prepared.clear();
                hinweis = Some("Liste der aufgerufenen Spiele über 256 KiB — geleert");
            }
            (Some(HostFrame::Prepared { prepared }), hinweis)
        }
        HostFrame::TlAuth { mut devices } => {
            // Nur den einzelnen Eintrag auslassen bzw. kürzen — NICHT die
            // ganze Liste verwerfen: Sonst bliebe die alte Zugangsliste
            // gültig, und ein Widerruf im selben Push griffe nicht. Ein
            // Zugang über 256 Zeichen kann ohnehin nie passen.
            let vorher = devices.len();
            devices.retain(|d| d.token.chars().count() <= MAX_TL_TEXT);
            for d in &mut devices {
                kuerze(&mut d.id, MAX_TL_TEXT);
                kuerze(&mut d.profile_id, MAX_TL_TEXT);
            }
            let hinweis = (devices.len() != vorher)
                .then_some("TL-Zugang über 256 Zeichen — dieser Eintrag ausgelassen");
            (Some(HostFrame::TlAuth { devices }), hinweis)
        }
        HostFrame::Begegnung { sicht, mut sichten } => {
            // Der Relay vertraut dem Host nicht: Texte kürzen, Listen kappen.
            // Passt eine Sicht danach nicht unter die Obergrenze, fällt sie
            // weg — ehrliche Fehlanzeige statt einer halben Begegnung.
            let mut hinweis = None;
            let sicht = sicht.and_then(|mut s| {
                s.deckeln();
                if s.passt() {
                    Some(s)
                } else {
                    hinweis = Some("Begegnung über 16 KiB — verworfen");
                    None
                }
            });
            // Hallenspieltag (ADR 0110): höchstens vier Sichten, jede gedeckelt.
            if relay_proto::sichten_deckeln(&mut sichten) {
                hinweis = Some("Begegnungen des Spieltags gekappt oder über 16 KiB — verworfen");
            }
            (Some(HostFrame::Begegnung { sicht, sichten }), hinweis)
        }
        HostFrame::TurnierTimer {
            mut timer,
            host_now_ms,
        } => {
            if let Some(t) = timer.as_mut() {
                t.deckeln();
            }
            (Some(HostFrame::TurnierTimer { timer, host_now_ms }), None)
        }
        andere => (Some(andere), None),
    }
}

/// Längste Geräte-Kennung eines Tablets, die der Relay sich merkt. Die
/// Seite schickt eine UUID; alles darüber ist kein Tablet.
const MAX_GERAETE_KENNUNG: usize = 128;

/// WebSocket-Ping-Intervall – hält Verbindungen über NAT/LB offen.
const HEARTBEAT: Duration = Duration::from_secs(30);

/// Ping-Intervall der HOST-Verbindung – bewusst enger als [`HEARTBEAT`],
/// damit `host_last_seen` (Pong-Stempel) höchstens ~5 s alt ist und die
/// Stale-Erkennung schnell und sicher entscheiden kann.
///
/// **Kopplung (nicht ohne Abstimmung erhöhen):** Der Host-Client
/// (`src-tauri/.../relay_client.rs`, `RELAY_READ_IDLE = 15 s`, Hebel D /
/// ADR 0020) verlässt sich darauf, dass dieser Ping ≤ 5 s bleibt — er
/// erkennt eine half-open Verbindung an ausbleibendem Empfang und pingt
/// selbst nicht. Wird `HOST_PING` größer, muss `RELAY_READ_IDLE` mitziehen.
const HOST_PING: Duration = Duration::from_secs(5);

/// Nach so viel Empfangs-Stille gilt eine Host-Verbindung als tot
/// (= 3 verpasste Pongs bei [`HOST_PING`]): Die Verbindung beendet sich
/// selbst, und ein neu verbindender Host darf den Slot übernehmen.
/// Ein LEBENDIGER Host antwortet binnen ~5 s auf Pings — die Übernahme
/// kann also nie einen gesunden Host verdrängen (R4 bleibt gewahrt).
const HOST_STALE: Duration = Duration::from_secs(15);

/// Ping-Intervall der TABLET-Verbindung — bewusst enger als [`HEARTBEAT`]
/// (die geteilte 30-s-Konstante bleibt `monitor_conn` vorbehalten). Der
/// Relay pingt jedes Tablet aktiv; der Browser auto-pongt auf **Protokoll-
/// Ebene**, immun gegen die JS-Timer-Drosselung backgroundeter mobiler
/// Seiten. So fällt ein totes Tablet schnell auf, ohne ein lebendes zu
/// verdrängen (Hebel D / ADR 0020).
const TABLET_PING: Duration = Duration::from_secs(5);

/// Nach so viel Empfangs-Stille gilt eine Tablet-Verbindung als tot
/// (= 3 verpasste Pongs bei [`TABLET_PING`]): Die Verbindung beendet sich
/// selbst und gibt den Relay-Slot frei (in ~15 s statt bei ~30 s+). Ein
/// LEBENDIGES Tablet pongt binnen ~5 s — ein gesundes Feld wird also nie
/// gedroppt; ein 5–10-s-WLAN-Hänger (< 15 s) ebenso wenig.
const TABLET_STALE: Duration = Duration::from_secs(15);

/// Reine Stale-Entscheidung: liegt der letzte Empfang mindestens `threshold`
/// zurück? Ausgelagert, damit die Grenz-Semantik (`>=`) ohne Laufzeit/Clock
/// prüfbar ist. `tokio::time::Instant`, damit `tokio::time::pause()` in Tests
/// greift (wie im ganzen Zombie-/Stale-Pfad).
fn is_stale(last: tokio::time::Instant, now: tokio::time::Instant, threshold: Duration) -> bool {
    now.duration_since(last) >= threshold
}

/// Wie lange der Relay auf die `ResultAck` von bts-light wartet. 8 s (nicht mehr
/// 20 s, Hebel B / ADR 0018): Der Client puffert das Ergebnis ohnehin und retryt
/// (idempotent seit dem `process_result`-Idempotenz-Zweig) — ein kürzeres
/// Warten gibt den `pending`-Slot (Cap `MAX_PENDING_PER_NS`) bei zäher Leitung
/// schneller frei, statt ihn 20 s je Versuch zu binden.
const RESULT_TIMEOUT: Duration = Duration::from_secs(8);

/// Obergrenze gleichzeitiger Namespaces (Speicher-Schutz – jede echte
/// Installation ist ein Namespace, real also höchstens ein paar Hundert).
const MAX_NAMESPACES: usize = 2000;

/// Obergrenze offener Ergebnis-Übermittlungen je Namespace.
const MAX_PENDING_PER_NS: usize = 16;

/// Höchstgröße eines durchgereichten Zettel-Dokuments.
///
/// Ein Zettel ist HTML, kein JSON-Verlauf — er wiegt ein Vielfaches. Der
/// Deckel rechnet großzügig mit dem Stapel-Deckel und einem festen
/// Rahmen; alles darüber wird zur ehrlichen Fehlanzeige statt zum
/// Speicherfresser, wie bei `MAX_TIMELINE_LEN`.
const MAX_SCORESHEET_HTML_LEN: usize = relay_proto::MAX_SHEETS_PER_DOC * 128 * 1024 + 64 * 1024;

/// Maximale Größe eines gespiegelten Spielzustands (Schutz gegen Missbrauch)
/// — dieselbe Konstante wie am Turnier-PC.
const MAX_STATE_LEN: usize = relay_proto::MAX_STATE_LEN;

// ── Begrenzte Kanäle (Spec relay-haerten, PR 5; ADR 0090) ───────────────
//
// Bis v0.9.385 waren alle Kanäle unbegrenzt: Nahm ein Empfänger nicht ab
// (träge Leitung, hängendes Gerät, ein Host, der gerade auf BTP wartet),
// wuchs sein Kanal ohne Grenze — im Speicher des Relays, der alle Turniere
// trägt. Jetzt hat jeder Kanal eine feste Größe. Ist er voll, wird der
// EMPFÄNGER getrennt (er verbindet neu und bekommt den frischen Stand);
// nichts wird still verworfen, während die Verbindung weiterläuft.

/// Kanal zum Turnier-PC. Eine Halle mit 20 Feldern erzeugt im üblichen
/// Betrieb 3–4 Nachrichten je Sekunde; ein Turnier-PC, der nichts mehr
/// sendet, wird ohnehin nach `HOST_STALE` (15 s) getrennt. Das letzte
/// Viertel bleibt den Nachrichten vorbehalten, die kein Tablet auslösen
/// kann (siehe [`Tx::send_nachrangig`]).
const KANAL_HOST: usize = 1024;
/// Kanal zu einem Tablet bzw. einem Substrom des Trägers.
const KANAL_TABLET: usize = 64;
/// Kanal zu einem Monitor oder einer Turnierleitungs-Seite (nur Anstöße).
const KANAL_ANZEIGE: usize = 32;
/// Sammelkanal eines Trägers (alle Substrome einer fernen Halle).
const KANAL_TRAEGER: usize = 1024;

/// Body-Deckel der Ergebnis-Route. Ein echtes Ergebnis ist wenige hundert
/// Bytes groß; ohne Deckel galt der Standard von 2 MiB — je Nachricht im
/// Kanal des Turnier-PCs.
const RESULT_BODY_MAX: usize = 16 * 1024;

// ── Host-Verlust auf den Anzeigen (Spec relay-haerten, PR 7; ADR 0088) ──
//
// Bis v0.9.387 zeigte eine Anzeige ohne Turnier-PC entweder den
// eingefrorenen Stand (solange ein Tablet den Namespace hielt) oder eine
// leere Leerlauf-Seite — beides sah aus wie „alles in Ordnung". Jetzt
// gilt: 20 s lang den letzten Stand halten (ein Wackler bleibt
// unsichtbar), danach ehrlich 503.

/// So lange zeigen die Anzeigen nach dem Verlust des Turnier-PCs noch den
/// letzten Stand — und so lange nach dem Start des Relays gilt ein
/// fehlender Namespace als „kommt gleich wieder".
const HOST_KARENZ_MS: u64 = 20_000;

/// So lange hält der Relay die Daten eines Turniers ohne Turnier-PC (Spec
/// relay-haerten, PR 8; ADR 0089). Lang genug für jede Störung eines
/// Turniertags (Neustart des PCs, Router-Ausfall, Mittagspause mit
/// zugeklapptem Laptop) — danach liegen keine Namen, Bilder und Listen
/// eines beendeten Turniers mehr im Speicher.
const DATEN_FRIST_MS: u64 = 60 * 60 * 1000;

/// Ein Brief ohne Personen: nur die Spielkennung und „beendet". Bleibt nach
/// dem Leeren an einem Feld stehen, an dem noch ein Tablet hängt — ohne
/// Eintrag verwürfe der Stale-Filter jeden weiteren Punkt des Tablets, und
/// bei der Rückkehr des Turnier-PCs gälte „anderes Spiel" (Stand auf 0:0).
fn anonymer_brief(match_id: i64, finalized: bool) -> MatchBrief {
    serde_json::from_value(serde_json::json!({
        "matchId": match_id,
        "teamA": [],
        "teamB": [],
        "eventLabel": "",
        "bestOfSets": 0,
        "targetScore": 0,
        "finalized": finalized,
    }))
    .expect("anonymer Brief ist lesbar")
}

/// Takt des Aufräum-Tasks ([`fegen`]).
const FEGEN_TAKT: Duration = Duration::from_secs(5);

/// Close-Code für einen zweiten Turnier-PC am selben Namespace.
const CLOSE_HOST_BELEGT: u16 = 4409;
/// Close-Code am Namespace-Limit.
const CLOSE_VOLL: u16 = 4429;

/// Was eine Stand-Route gerade antworten darf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lage {
    /// Turnier-PC verbunden — oder erst so kurz weg, dass der gehaltene
    /// Stand noch gilt.
    Offen,
    /// Kein Turnier-PC: 503.
    Gesperrt,
    /// Der Relay läuft erst seit Sekunden und kennt den Namespace (noch)
    /// nicht: Wer eine Marke mitbringt, bekommt „unverändert" — die Seite
    /// hat ihren Stand noch, der Relay nach dem Neustart nicht.
    StartKarenz,
}

/// Die Lage eines Namespace — reine Funktion von Zustand und Uhr.
fn anzeige_lage(namespace: Option<&Namespace>, jetzt: u64, start_ms: u64) -> Lage {
    match namespace {
        Some(n) if n.host.is_some() => Lage::Offen,
        Some(n) if !n.karenz_abgelaufen(jetzt) => Lage::Offen,
        Some(_) => Lage::Gesperrt,
        None if jetzt.saturating_sub(start_ms) < HOST_KARENZ_MS => Lage::StartKarenz,
        None => Lage::Gesperrt,
    }
}

/// Die Antwort „kein Turnier-PC". Der Grund steht im RUMPF, nicht in einem
/// Kopf: Die Slave-Brücke der fernen Halle reicht eigene Köpfe nicht durch.
fn host_weg_antwort() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::RETRY_AFTER, "2"),
            (header::CONTENT_TYPE, "application/json"),
        ],
        r#"{"grund":"host_weg"}"#,
    )
        .into_response()
}

/// Entscheidet für eine Stand-Route, ob sie gesperrt antwortet. Muss unter
/// dem Schloss und VOR Cache-Blick, Bau und Markenvergleich stehen:
/// Gesperrt gibt es weder 304 noch Cache-Treffer.
fn sperre(lage: Lage, headers: &axum::http::HeaderMap) -> Option<Response> {
    match lage {
        Lage::Offen => None,
        Lage::Gesperrt => Some(host_weg_antwort()),
        Lage::StartKarenz if headers.contains_key(header::IF_NONE_MATCH) => Some(
            (
                StatusCode::NOT_MODIFIED,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response(),
        ),
        Lage::StartKarenz => Some(host_weg_antwort()),
    }
}

/// Stößt jede Monitor-Verbindung des Namespace einmal an (Karenz-Ende und
/// Rückkehr des Turnier-PCs): Die Anzeigen holen sofort ab und sehen die
/// neue Lage, statt auf ihren Sicherheitsabruf zu warten.
fn alle_monitore_anstossen(namespace: &mut Namespace) {
    let mut felder: Vec<i64> = namespace
        .monitor_subs
        .keys()
        .chain(namespace.monitor_seq.keys())
        .copied()
        .collect();
    felder.sort_unstable();
    felder.dedup();
    if felder.is_empty() && !namespace.monitor_subs_all.is_empty() {
        felder.push(0);
    }
    for feld in felder {
        notify_monitor(namespace, feld);
    }
}

/// Der Aufräum-Lauf: meldet das Karenz-Ende einmal an die Anzeigen und
/// entfernt Namespaces, die niemand mehr braucht. Läuft alle
/// [`FEGEN_TAKT`] aus `main`.
async fn fegen(broker: &Broker, jetzt: u64) {
    let mut map = broker.namespaces.lock().await;
    let mut leer = Vec::new();
    for (ns, namespace) in map.iter_mut() {
        if namespace.host.is_some() {
            continue;
        }
        if namespace.karenz_abgelaufen(jetzt) && !namespace.karenz_gemeldet {
            namespace.karenz_gemeldet = true;
            alle_monitore_anstossen(namespace);
        }
        if namespace.daten_frist_abgelaufen(jetzt) && !namespace.geleert {
            namespace.leeren();
            tracing::info!(
                "Namespace '{kennung}': seit 60 min ohne Turnier-PC — Turnierdaten geleert",
                kennung = kurz(ns)
            );
        }
        if namespace.is_empty_um(jetzt) {
            leer.push(ns.clone());
        }
    }
    for ns in leer {
        namespace_aufraeumen_um(&mut map, &ns, jetzt);
    }
}

/// Warum eine Nachricht nicht in den Kanal ging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KanalFehler {
    /// Der Empfänger nimmt nicht schnell genug ab.
    Voll,
    /// Der Empfänger ist weg.
    Zu,
}

/// Überlauf-Merkmal eines Kanals, geteilt zwischen Sender und Empfänger.
#[derive(Default)]
struct Ueberlauf {
    gesetzt: std::sync::atomic::AtomicBool,
    wecker: tokio::sync::Notify,
    /// „Kanal knapp" schon gemeldet (siehe [`Tx::send_nachrangig`]).
    knapp_gemeldet: std::sync::atomic::AtomicBool,
}

/// Sende-Ende eines begrenzten Kanals. `send` wartet nie: Ist der Kanal
/// voll, setzt es das Überlauf-Merkmal — die Verbindungsschleife des
/// Empfängers sieht es ([`UeberlaufWache::warten`]) und beendet sich.
#[derive(Clone)]
struct Tx {
    sender: mpsc::Sender<Message>,
    ueberlauf: Arc<Ueberlauf>,
}

impl Tx {
    fn send(&self, msg: Message) -> Result<(), KanalFehler> {
        match self.sender.try_send(msg) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(KanalFehler::Zu),
            Err(mpsc::error::TrySendError::Full(_)) => {
                use std::sync::atomic::Ordering;
                if !self.ueberlauf.gesetzt.swap(true, Ordering::SeqCst) {
                    // `notify_one` merkt sich das Signal, falls gerade
                    // niemand wartet.
                    self.ueberlauf.wecker.notify_one();
                }
                Err(KanalFehler::Voll)
            }
        }
    }

    /// Sendet eine NACHRANGIGE Nachricht: Sie darf das letzte Viertel des
    /// Kanals nicht belegen und löst nie eine Trennung aus. Ist der Kanal
    /// so weit gefüllt, wird sie verworfen (einmal gemeldet).
    ///
    /// Dafür da: alles, was ein Tablet in den Kanal des Turnier-PCs legt.
    /// Wer die Turnier-Kennung hat, kann beliebig viele Tablet-Frames
    /// erzeugen. Dürften sie den Kanal füllen, ließe sich der Turnier-PC
    /// gezielt trennen — und sein Platz danach besetzen (`host-ws` hat
    /// keine Anmeldung). Die Lücke heilt: Punkt und Zustand durch den
    /// nächsten Frame, der Verlauf durch den kompletten Abgleich, die
    /// Anmeldung eines Tablets beim Wiederverbinden des Turnier-PCs.
    fn send_nachrangig(&self, msg: Message) -> Result<(), KanalFehler> {
        if self.sender.capacity() <= self.sender.max_capacity() / 4 {
            use std::sync::atomic::Ordering;
            if !self.ueberlauf.knapp_gemeldet.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    "Kanal knapp – nachrangige Nachrichten an den Turnier-PC werden verworfen"
                );
            }
            return Err(KanalFehler::Voll);
        }
        self.send(msg)
    }

    /// Gehören beide Enden zum selben Kanal? Darüber unterscheidet der
    /// Relay Geräte (Halter eines Felds, Host eines Namespace).
    fn same_channel(&self, other: &Tx) -> bool {
        self.sender.same_channel(&other.sender)
    }
}

/// Wartet darauf, dass der Kanal einmal voll war.
struct UeberlaufWache(Arc<Ueberlauf>);

impl UeberlaufWache {
    async fn warten(&self) {
        loop {
            if self.0.gesetzt.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            self.0.wecker.notified().await;
        }
    }
}

/// Legt einen begrenzten Kanal an.
fn kanal(groesse: usize) -> (Tx, mpsc::Receiver<Message>, UeberlaufWache) {
    let (sender, rx) = mpsc::channel(groesse);
    let ueberlauf = Arc::new(Ueberlauf::default());
    (
        Tx {
            sender,
            ueberlauf: ueberlauf.clone(),
        },
        rx,
        UeberlaufWache(ueberlauf),
    )
}

/// Kanal für Tests: groß genug, dass er nie überläuft; ohne Wache.
#[cfg(test)]
fn kanal_test() -> (Tx, mpsc::Receiver<Message>) {
    let (tx, rx, _wache) = kanal(8192);
    (tx, rx)
}

/// Gesamt-Budget für Werbe- und Logo-Bytes ALLER Turniere (Spec
/// relay-haerten, PR 6; ADR 0090). Je Turnier gilt weiter `MAX_ADS_TOTAL`;
/// ohne Gesamtgrenze ließen sich mit erfundenen Turnieren beliebig viele
/// Bilder im Speicher des Relays ablegen.
const BILDER_BUDGET: usize = 256 * 1024 * 1024;

/// So viele Bilder-Uploads verarbeitet der Relay gleichzeitig. Jeder hält
/// vorübergehend rund 50 MiB (Rumpf, geparste Texte, dekodierte Bilder);
/// ohne Grenze ließe sich der Dienst mit parallelen Uploads über seine
/// Speicher-Obergrenze treiben. Ein Turnier-PC lädt selten hoch (beim
/// Verbinden und bei Änderungen) — zwei Plätze reichen.
const UPLOADS_GLEICHZEITIG: usize = 2;

/// Längster Text eines Schalters der Monitor-Konfiguration (`layout`,
/// Plätze vor/unter dem Namen) und einer Farbe im Bild-Stil. Echte Werte
/// sind Schlüsselwörter und `#rrggbb`.
const MAX_CONFIG_TEXT: usize = 32;

/// Ein gebuchter Anteil am Bilder-Budget. Gibt ihn beim Verwerfen von selbst
/// zurück — so sinkt der Zähler auf jedem Weg, auf dem ein Bild verschwindet
/// (Ersetzen, Aufräumen eines Turniers), ohne dass eine Stelle daran denken
/// muss.
struct Buchung {
    zaehler: Arc<std::sync::atomic::AtomicUsize>,
    bytes: usize,
}

impl Buchung {
    /// Bucht `bytes`, wenn das Budget reicht.
    fn versuchen(
        zaehler: &Arc<std::sync::atomic::AtomicUsize>,
        bytes: usize,
        grenze: usize,
    ) -> Option<Self> {
        use std::sync::atomic::Ordering;
        let mut jetzt = zaehler.load(Ordering::SeqCst);
        loop {
            let neu = jetzt.checked_add(bytes).filter(|neu| *neu <= grenze)?;
            match zaehler.compare_exchange(jetzt, neu, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => break,
                Err(stand) => jetzt = stand,
            }
        }
        Some(Self {
            zaehler: zaehler.clone(),
            bytes,
        })
    }
}

impl Drop for Buchung {
    fn drop(&mut self) {
        self.zaehler
            .fetch_sub(self.bytes, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Ein hochgeladenes Werbebild im Speicher (Content-Type + Rohbytes).
struct AdImage {
    /// Anteil am Gesamt-Budget; `None` nur, solange das Bild noch nicht
    /// im Turnier abgelegt ist.
    buchung: Option<Buchung>,
    content_type: String,
    bytes: Vec<u8>,
    /// `true`, wenn das Bild zusätzlich klein in der oberen Leiste erscheinen
    /// soll (Sponsor-Leiste). Bestimmt, welche Indizes `/{ns}/info/ad/state`
    /// als `barAds` ausweist.
    in_bar: bool,
    /// `true`, wenn das Bild in der Stream-Werbung (OBS) erscheinen darf
    /// (Spec `stream-werbung`, ADR 0092). Bestimmt `streamAds`.
    in_stream: bool,
    /// Anzeige-Stil im Leerlauf-Vollbild (Hintergrundfarbe, Kontrastschrift,
    /// Feldbezeichnung — Spec `werbung-hintergrund-und-feld`). Der Relay
    /// **rechnet hier nichts**, er reicht durch, was der Host geschickt hat:
    /// Die Kontrastfarbe hat genau eine Quelle (ADR 0041).
    style: relay_proto::AdStyleWire,
    /// Marke für den Browser-Cache, aus dem Bildinhalt abgeleitet. Beim
    /// Hochladen einmal berechnet — die Anzeigen bekommen damit ein
    /// unverändertes Bild mit ~200 Byte bestätigt, statt es erneut über die
    /// Internetleitung zu ziehen. Bewusst inhaltsbezogen und nicht an den
    /// Upload gebunden: Ein Reconnect des Hosts lädt dieselben Bilder erneut
    /// hoch, darf aber nicht sämtliche Caches entwerten.
    etag: String,
}

/// Marke eines Bildes: Länge plus ein Streuwert über den Inhalt. Muss nur
/// innerhalb eines Relay-Laufs stabil sein und sich bei anderem Inhalt
/// ändern — beides leistet der Standard-Streuer.
fn bild_marke(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("\"img-{}-{:x}\"", bytes.len(), hasher.finish())
}

/// Kennt der Abrufer die Marke schon? Prüft `If-None-Match` nach RFC 9110:
/// eine **Liste** von Marken, `*` als Joker, schwacher Vergleich (das
/// `W/`-Präfix zählt nicht mit). Gerade hier wichtig: Vor dem Relay steht
/// nginx, und ein Zwischenspeicher darf eine Marke abschwächen — ein
/// naiver Gleichheitstest wäre dann still wirkungslos.
fn marke_passt(headers: &axum::http::HeaderMap, etag: &str) -> bool {
    let Some(feld) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    // Ohne Allokation je Kandidat: `/{ns}/health` ist die meistbefragte Route,
    // und ein 8-kB-`If-None-Match` (nginx-Vorgabe) enthält Tausende Einträge
    // (Sicherheits-Review 19.08.2026).
    fn schwach(m: &str) -> &str {
        m.trim().trim_start_matches("W/")
    }
    let gesucht = schwach(etag);
    feld.split(',')
        .any(|m| m.trim() == "*" || schwach(m) == gesucht)
}

/// Marke eines Monitor-Zustands: Streuwert über den INHALT, ohne die
/// je-nicht-inhaltlichen Felder. `server_now_ms` ist je Aufruf neu
/// (now_ms()) und `seq` steigt je `notify_monitor`, auch bei folgenlosen
/// Anstößen (:2490) — nähmen wir sie in die Marke, wechselte sie bei jedem
/// Nudge und 304 käme nie. Genau deshalb klammert der Übersichts-ETag die
/// Ordnungszahlen aus (`uebersicht_marke`, Begründung :1808-1813). Muster
/// wie `bild_marke`: `DefaultHasher::new()` mit festem Seed → gleicher
/// Inhalt, gleiche Marke, auch über einen Prozess-Neustart hinweg (U-det).
fn monitor_state_marke(state: &MonitorState) -> String {
    use std::hash::{Hash, Hasher};
    // Am Klon neutralisieren, nicht am Original: Body (`Json(state)`) und
    // Marke entstehen so aus DEMSELBEN fertigen Zustand — kein
    // Divergenz-Pfad (A4). Der einzige Unterschied zwischen beidem ist die
    // bewusste Neutralisierung der beiden ausgeschlossenen Felder.
    let mut k = state.clone();
    k.server_now_ms = 0;
    k.seq = 0;
    let json = serde_json::to_string(&k).unwrap_or_else(|_| "{}".to_string());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    json.hash(&mut hasher);
    format!("\"mon-{}-{:x}\"", json.len(), hasher.finish())
}

/// Antwort auf `GET /{ns}/monitor/state`: 304, wenn der Abrufer die Marke
/// schon kennt (`If-None-Match`), sonst 200 mit dem vollen Zustand. BEIDE
/// Zweige tragen die Marke als `ETag`-Kopf, damit der Client sie beim
/// nächsten Abruf mitschicken kann. Das Lebenszeichen `monitor_seen`
/// registriert der Aufrufer VOR diesem Punkt — auch im 304-Zweig bleibt das
/// Gerät online (U-seen).
fn monitor_state_response(headers: &axum::http::HeaderMap, state: MonitorState) -> Response {
    let etag = monitor_state_marke(&state);
    if marke_passt(headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::ETAG, etag.as_str()),
            ],
        )
            .into_response();
    }
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::ETAG, etag.as_str()),
        ],
        Json(state),
    )
        .into_response()
}

/// Cache-Frist der Werbebilder in der Cloud — **kürzer** als im LAN
/// (dort fünf Minuten).
///
/// Grund ist die Adressierung: Im Hallennetz bindet der Dateiname die
/// Adresse an genau ein Bild, in der Cloud ist die Adresse der Listen-
/// Index (`/{ns}/ads/0`). Löscht die Turnierleitung ein Werbebild, rücken
/// alle folgenden Indizes auf — und eine Anzeige zeigte dann bis zum
/// Ablauf der Frist nicht bloß ein altes, sondern ein **falsches** Motiv.
/// Bei Sponsoren ist das etwas anderes als „veraltet" (Review-Fund
/// 18.08.2026). Eine Minute bringt bei zehn Sekunden Motivwechsel
/// weiterhin den ganz überwiegenden Teil der Ersparnis.
const AD_CACHE_CONTROL: &str = "public, max-age=60";

/// Cache-Frist des Turnierlogos. Es hat eine feste Adresse je Namespace,
/// kann also so lange gecacht werden wie im LAN.
const LOGO_CACHE_CONTROL: &str = "public, max-age=300";

/// Court-Monitor-Datensatz eines Namespace: Anzeige-Konfiguration und
/// Werbebilder, vom bts-light-Host hochgeladen.
struct MonitorBundle {
    config: MonitorConfig,
    tournament_name: String,
    ads: Vec<AdImage>,
    /// Aufruf-Timer-Schwellen (vom Host hochgeladen) für die Monitor-Anzeige.
    call_timer: relay_proto::CallTimerView,
    /// Turnierlogo für die Sponsor-Leiste (Content-Type + Rohbytes), falls der
    /// Host eins hochgeladen hat. `None` = kein Logo.
    logo: Option<AdImage>,
}

/// Die fertig gerechnete Feld-Übersicht eines Namespace (Spec
/// monitor-livestand-push, S9).
///
/// Ohne ihn sparte die Bestätigung aus S8 nur Bytes: Der Projektionsbau lief
/// auch für sie — je Abruf einmal durch alle Felder, mit Klon jedes
/// Spielernamens, unter dem **globalen** Schloss über alle Namespaces. Wer
/// eine Namespace-UUID kennt (jeder Helfer, jede weitergereichte
/// Monitor-Adresse), konnte damit die Rechenzeit des Relays binden und traf
/// jedes andere Turnier auf derselben Instanz mit (Sicherheits-Review
/// 19.08.2026).
///
/// **Beschleuniger, nicht Wahrheit:** Jeder Zweifel führt zum Direktbau. Zwei
/// Bedingungen müssen stimmen — die Revision (steigt bei jedem Anstoß, jeder
/// neuen Feldliste und jedem Monitor-Datensatz) **und** die Hart-Frist als
/// Netz gegen eine Quelle, an die niemand gedacht hat.
struct OverviewCache {
    rev: u64,
    gebaut_ms: u64,
    courts_json: String,
    seqs_json: String,
    ct_text: String,
    etag: String,
}

/// Wie lange ein Eintrag höchstens gilt, auch wenn niemand eine Änderung
/// gemeldet hat. Kurz genug, dass eine übersehene Quelle nach einer
/// Viertelsekunde durchschlägt — und lang genug, dass aus zwanzig Anzeigen im
/// 250-ms-Takt vier Bauten je Sekunde werden statt achtzig. Gleicher Wert wie
/// im Hallennetz.
const OVERVIEW_CACHE_TTL_MS: u64 = 250;

/// Ein Namespace: ein bts-light-Host und seine Tablets.
struct Namespace {
    /// Sende-Ende zur Host-WebSocket (bts-light), falls verbunden.
    host: Option<Tx>,
    /// Zeitpunkt (Unix-ms) des letzten Lebenszeichens der Host-Verbindung
    /// (Frame oder Pong). Grundlage der Zombie-Host-Ablösung: ein neuer
    /// Host darf einen seit [`HOST_STALE`] stummen alten ersetzen
    /// (Turnier-Befund 19.07.: tote TCP-Verbindung nach Netzwechsel hielt
    /// den Slot 17 Minuten — der Master war so lange ausgesperrt).
    host_last_seen: u64,
    /// Seit wann dieser Namespace ohne Turnier-PC ist (Unix-ms); `None`,
    /// solange einer verbunden ist. Beim Freigeben des Slots auf das LETZTE
    /// LEBENSZEICHEN gesetzt — ein stumm gestorbener Host ist so rund 20 s
    /// nach seinem letzten Lebenszeichen gesperrt, nicht nach 15 + 20 s. Ein
    /// von einem Tablet angelegter Namespace beginnt mit „weg seit jetzt".
    host_weg_seit: Option<u64>,
    /// Das Karenz-Ende ist den Anzeigen schon gemeldet ([`fegen`]).
    karenz_gemeldet: bool,
    /// Die Turnierdaten sind nach [`DATEN_FRIST_MS`] ohne Turnier-PC
    /// geleert ([`Namespace::leeren`]).
    geleert: bool,
    /// CourtID → Sende-Ende zur Tablet-WebSocket.
    tablets: HashMap<i64, Tx>,
    /// CourtID → Geräte-Kennung des aktiven Tablets (leer bei alten
    /// Tablet-Seiten). Reconnect-Erkennung: dasselbe Gerät darf seine
    /// eigene, tote Session nahtlos ablösen (kein „Feld belegt").
    tablet_devices: HashMap<i64, String>,
    /// CourtID → zuletzt gespiegelter Spielzustand (JSON) des aktiven
    /// Tablets – wird einem übernehmenden Gerät übergeben.
    court_state: HashMap<i64, String>,
    /// Derselbe Stand ohne `history`/`rallyLog`/`events` — die Fassung für
    /// Monitore (wie am Turnier-PC, `relay_proto::schlanker_anzeige_stand`).
    /// Einmal beim Eingang gerechnet statt bei jedem Abruf. Vorher ging der
    /// volle Stand samt Undo-Verlauf und Karten-Ereignissen an jeden
    /// Cloud-Monitor (Spec tablet-stand-robust, ADR 0084).
    display_court_state: HashMap<i64, String>,
    /// CourtID → Match, für das ein zu großer Zustand schon gemeldet wurde
    /// (eine Warnung je Feld und Spiel, nicht je Punkt).
    state_deckel_gemeldet: HashMap<i64, i64>,
    /// CourtID → aktuelles Match (für die Court-Monitor-Anzeige).
    court_matches: HashMap<i64, MatchBrief>,
    /// CourtID → Satzstand in Team-Koordinaten (für die Monitor-Anzeige).
    court_scores: HashMap<i64, Vec<SetAb>>,
    /// CourtID → Zeitpunkt (Unix-ms), seit dem das aktuelle Spiel auf dem Feld
    /// steht (1. Aufruf). Wird beim ersten `MatchAssigned` eines neuen Matches
    /// gestempelt – Grundlage der Aufruf-Uhr am Cloud-Monitor.
    court_on_court_since: HashMap<i64, u64>,
    /// CourtID → (Match-ID, Zeitpunkt) des Spiels, das zuletzt von diesem
    /// Feld gegangen ist. Für [`VOR_MATCH_FENSTER`] reicht der Relay einen
    /// **kompletten** Abgleich von Punktverlauf und Zettel-Ereignissen für
    /// dieses Spiel noch an den Host durch (Spec tablet-stand-robust,
    /// Regel D) — ob er ihn annimmt, entscheidet der Host. Nur die Match-ID,
    /// kein Inhalt.
    vor_match: HashMap<i64, (i64, std::time::Instant)>,
    /// CourtID → wann zuletzt ein Zustand des **Cloud-Tablets** angenommen
    /// wurde. Grundlage von Riegel 2 ([`RIEGEL2_FENSTER`]): Nur ein eben
    /// noch spiegelndes Tablet schützt seinen Zustand vor dem Host-Spiegel.
    tablet_state_seit: HashMap<i64, std::time::Instant>,
    /// CourtID → Eimer für das Weiterreichen von Zuständen an den Host
    /// ([`host_weitergabe_erlaubt`]).
    state_weitergabe: HashMap<i64, Eimer>,
    /// CourtID → Feldname (Anzeige) – vom Host mit jedem `MatchAssigned`/
    /// `MatchCleared`-Frame mitgeliefert, für die Monitor-Anzeige.
    court_labels: HashMap<i64, String>,
    /// CourtID → Hallenname (BTP-Location) – für die hallengefilterte
    /// Cloud-Ansage der fernen Halle (B1a).
    court_hall: HashMap<i64, String>,
    /// Freitext-Ansagen (Master → Slave), dedupliziert nach id, Cap 50.
    freetext: Vec<relay_proto::FreetextItem>,
    /// Ansage-Aufträge (Master → Slave, Spec `ansage-ferne-halle`) samt
    /// Erteilungszeit nach **Relay-Uhr**; dedupliziert nach id, Deckel
    /// [`relay_proto::MAX_ANSAGE_AUFTRAEGE`], Verfall nach einer Minute.
    ansage_auftraege: Vec<(relay_proto::AnsageAuftragWire, u64)>,
    /// Cloud-Ansage-Slaves: id → (Halle, letzter Poll Unix-ms, spricht er
    /// Aufträge?). Für die „ferne Halle online?"-Anzeige am Master und seit
    /// Spec `ansage-ferne-halle` für dessen Zuhörer-Prüfung.
    slaves: HashMap<String, (String, u64, bool)>,
    /// Vollständige Feld-Liste (vom Host via `HostFrame::Courts` gepusht) für
    /// das Cloud-Feldwechsel-Menü des Tablets (`/{ns}/courts`).
    courts: Vec<CourtBrief>,
    /// Wurde die Überschreitung des Feld-Deckels in dieser Host-Sitzung
    /// schon gemeldet?
    feld_deckel_gemeldet: bool,
    /// Welche Deckel-Hinweise in dieser Host-Sitzung schon im Log stehen.
    host_deckel_gemeldet: std::collections::HashSet<&'static str>,
    /// Aufgerufene (in Vorbereitung gerufene) Spiele der fernen Hallen – für
    /// die Slave-Spielübersicht + den Nachruf am Slave (Cluster C Stufe 2).
    /// Vom Host via `HostFrame::Prepared` gepusht; ersetzt jeweils die Liste.
    prepared: Vec<relay_proto::PreparedMatch>,
    /// Begegnungen eines Punktspiels bzw. Hallenspieltags für die
    /// Monitoransichten „Begegnung“ (ADR 0109) und „Spieltag“ (ADR 0110).
    /// Vom Host bei Änderung gepusht; leer = kein Punktspiel. Positivliste
    /// ohne Personenschlüssel, höchstens vier.
    begegnungen: Vec<relay_proto::BegegnungSicht>,
    /// Timer des Turniers („Spiel nach Zeit“, badhub-Turniere) für die
    /// Cloud-Anzeigen — schon auf die Uhr des Relays umgerechnet. Vom Host
    /// per `HostFrame::TurnierTimer` bei Änderung gepusht; jede neue
    /// Host-Verbindung beginnt ohne. `None` = kein Timer (BTP-Turniere immer).
    turnier_timer: Option<relay_proto::TurnierTimerView>,
    /// Meetingpoint-Stand aller Hallen (Spec `meetingpoint-spielbereit`),
    /// vom Host bei Änderung gepusht; je Seite auf die Halle zugeschnitten.
    meetingpoint: relay_proto::MeetingpointView,
    /// Azure-TTS-Konfiguration des Masters für die Vererbung an Cloud-Ansage-
    /// Slaves (ADR 0003). Kommt mit jedem `HostFrame::Courts`-Push; `None`
    /// überschreibt bewusst — Azure am Master aus = Vererbung endet. Enthält
    /// den Subscription-Key → niemals loggen.
    azure_tts: Option<relay_proto::AzureTtsShare>,
    /// Court-Monitor-Konfiguration + Werbebilder, falls hochgeladen.
    monitor: Option<MonitorBundle>,
    /// Geräte-Steuerung (Feld-Zuweisungen + Fernbefehle), vom Host gepusht.
    monitor_control: MonitorControl,
    /// Geräte-ID → Zeitpunkt des letzten Monitor-Polls (Unix-ms) – für den
    /// Online-Status in der „Court-Monitore"-Seite des Tools.
    monitor_seen: HashMap<String, u64>,
    /// Offene Ergebnis-Übermittlungen: `req_id` → wartender HTTP-Handler.
    pending: HashMap<u64, oneshot::Sender<ResultResponse>>,
    /// Offene Meetingpoint-Check-ins (Teilmenge von `pending`): eigener,
    /// kleinerer Deckel, damit Check-ins nie die Plätze der Ergebnisse
    /// belegen (Security-Review M2).
    mp_offen: HashSet<u64>,
    /// Drossel der Meetingpoint-Check-ins: (Sekunde, Anzahl darin).
    mp_takt: (u64, u32),
    /// Dasselbe für Monitor-Aufträge der fernen Halle (ADR 0112) — getrennt,
    /// damit sie sich mit den Check-ins nicht die Plätze nehmen.
    monitor_auftrag_offen: HashSet<u64>,
    monitor_auftrag_takt: (u64, u32),
    /// Fortlaufende Request-ID für Ergebnis-Übermittlungen.
    next_req: u64,
    /// Zugänge der Turnierleitungs-Geräte, vom Turnier-PC gespiegelt
    /// (`HostFrame::TlAuth`): Zugang → Kennung des Geräts. Der Relay stellt
    /// **keine** aus und merkt sich nichts über das Turnier hinaus: Was der
    /// Host nicht mehr nennt, gilt nicht mehr. Das ist der Widerruf (ADR 0012).
    /// Die Kennung reist mit jedem Kommando zurück, damit das Protokoll des
    /// Turnier-PCs benennen kann, wer gehandelt hat.
    tl_tokens: HashMap<String, String>,
    /// Panel-Profil je Zugang (Spec tl-web-panelsystem, ADR 0025): Zugang →
    /// `profile_id`, parallel zu `tl_tokens`, mit demselben Lebenszyklus —
    /// wird bei jedem `HostFrame::TlAuth` NEU aufgebaut (nicht ergänzt), so
    /// dass ein Widerruf auch diese Zuordnung mit aufräumt. Grundlage des
    /// `X-Tl-Active-Profile`-Antwort-Headers auf `/tl/api/state`. Lebt
    /// strikt innerhalb DIESES `Namespace` — ein Zugang aus Namespace A darf
    /// niemals einen Wert aus Namespace B liefern (Sicherheitsgrenze,
    /// `security-reviewer`-Pflicht laut Spec).
    tl_token_profile: HashMap<String, String>,
    /// Zuletzt gepushter Anzeige-Zustand: `(Revision, JSON)`. **Opak** — der
    /// Relay liest ihn nie, er legt ihn ab und liefert ihn aus. So bleibt
    /// jede Turnierlogik im Host (R5).
    tl_state: Option<(u64, String)>,
    /// Offene TL-Kommandos: `req_id` → wartender HTTP-Handler.
    tl_pending: HashMap<u64, oneshot::Sender<TlResponse>>,
    /// Offene Punktverlauf-Abrufe: `req_id` → wartender HTTP-Handler,
    /// Antwort `(found, json)` — der Relay hält keine Verläufe vor (AK-5),
    /// er reicht nur durch.
    timeline_pending: HashMap<u64, oneshot::Sender<(bool, String)>>,
    /// Wartende Zettel-Abrufe (ADR 0039) — eigene Karte neben dem
    /// Punktverlauf, damit ein Zettel-Abruf keinen Verlaufs-Abruf
    /// verdrängt und umgekehrt.
    sheet_pending: HashMap<u64, oneshot::Sender<(bool, String)>>,
    /// Offene Schiedsrichter-Detailabrufe (Sperrlisten, Einsätze):
    /// `req_id` → wartender HTTP-Handler. Wie beim Punktverlauf reicht der
    /// Relay nur durch — diese Personendaten hält er **nie** vor.
    official_pending: HashMap<u64, oneshot::Sender<String>>,
    /// Offene Spielersuchen (Spec `tl-spielersuche`, ADR 0081): eigene
    /// Map, damit eine Suchflut keinen Zettel- oder Verlaufsabruf
    /// verdrängt. Der Relay reicht Begriff und Treffer nur durch und hält
    /// beides **nie** vor.
    search_pending: HashMap<u64, oneshot::Sender<String>>,
    /// Belegte Geräteplätze: Zugang → letzter Zugriff (Unix-ms). Begrenzt,
    /// damit nicht Dutzende Browser denselben Turnier-PC abfragen.
    tl_devices: HashMap<String, u64>,
    /// Zählt jede neue Host-Verbindung. Teil des ETags, weil die Revision
    /// beim Neustart des Turnier-PCs wieder klein beginnt.
    tl_gen: u64,
    /// Court-Monitor-Nudge-Abonnenten (A1, ADR 0016): CourtID → Sende-Enden
    /// der Monitor-WS-Verbindungen, die **genau dieses Feld** beobachten (ein
    /// Court-Monitor). Bei einer Änderung des Felds bekommt jeder Eintrag ein
    /// winziges „Feld geändert, seq N"-Signal; die Anzeige holt daraufhin den
    /// Vollstand über ihre bestehende Poll-Route. Namespace-lokal — ein Nudge
    /// verlässt seinen Namespace nie.
    monitor_subs: HashMap<i64, Vec<Tx>>,
    /// Nudge-Abonnenten **ohne** Feld-Filter: die Feld-Übersicht
    /// (`overview.html`) will Signale ALLER Felder dieses Namespace.
    monitor_subs_all: Vec<Tx>,
    /// Pro-Court monoton steigende Nudge-Sequenz (Client verwirft Veraltetes).
    monitor_seq: HashMap<i64, u64>,
    /// Anzeige-Revision der Feld-Übersicht (Spec monitor-livestand-push, S9).
    /// Steigt bei **jeder** Änderung, die die Übersicht sichtbar macht; der
    /// Antwortcache darunter gilt nur, solange sie steht.
    overview_rev: u64,
    /// Die fertig gerechnete Übersicht dieses Namespace — siehe
    /// [`OverviewCache`].
    overview_cache: Option<OverviewCache>,
    /// Wie oft die Übersicht wirklich gebaut wurde. Nur Messung: Die Tests
    /// halten damit fest, dass zwanzig Anzeigen einen Bau kosten und nicht
    /// zwanzig.
    overview_builds: u64,
    /// TL-Push-Abonnenten (`/tl-ws`, Spec tl-web-push): Sende-Enden der
    /// Turnierleitungs-Seiten, die auf einen Anstoß warten. Bekommen bei
    /// jeder neuen TL-Revision `{"rev":n}` — nie Daten, die holt die Seite
    /// über ihre bestehende `GET /tl/api/state` (eine Wahrheit für
    /// Auth/ETag/Kürzung, Muster ADR 0016). Namespace-lokal wie die
    /// Monitor-Abos.
    tl_subs: Vec<Tx>,
    /// A2 / ADR 0017 (Reconnect-Wahrheit): der Legacy-rev-Schalter des Hosts,
    /// vom Host über `HostFrame::Courts` durchgereicht. `false` (Default) =
    /// Ownership aktiv → der Relay meldet `ownership_active=true` im
    /// `StateRestore` und das Tablet folgt der Autorität. `true` = Legacy →
    /// `ownership_active=false`, das Tablet nutzt seine rev-Logik. So greift
    /// der Laufzeit-Rollback AUCH im Cloud-Modus.
    reconnect_legacy_rev: bool,
}

/// Der winzige Monitor-Nudge (A1, ADR 0016): „Feld `court` hat sich geändert,
/// Sequenz `seq`". Trägt bewusst KEINE Score-Daten — die Anzeige holt den
/// Vollstand über ihre bestehende Poll-Route (eine Datenquelle, kein
/// Flackern). Identisches Drahtformat wie am LAN-Server.
#[derive(Serialize)]
struct MonitorNudge {
    court: i64,
    seq: u64,
}

/// Obergrenze der Monitor-Nudge-Abonnenten je Namespace (Fan-out-/DoS-
/// Schutz, analog `MAX_MONITOR_DEVICES`). Ein reales Turnier hat je Feld
/// wenige TVs; darüber hinausgehende Verbindungen fallen still auf ihren
/// Poll-Fallback zurück (kein Regress).
const MAX_MONITOR_SUBS: usize = 256;

/// Obergrenze der Feld-Liste je Namespace. Das größte je gefahrene Turnier
/// hatte 26 Felder; 512 ist reichlich Luft und begrenzt zugleich, wie groß
/// die Übersicht — und damit ihr Zwischenspeicher (S9) — werden kann.
const MAX_COURTS_PER_NS: usize = 512;

/// Obergrenze der TL-Push-Abonnenten je Namespace (Spec tl-web-push):
/// das Doppelte des 8-Geräte-Caps — Reserve für Reconnect-Überlappung,
/// aber kein offenes Scheunentor. Darüber bleibt die Verbindung still und
/// die Seite bedient sich aus ihrem Poll-Fallback. Derselbe Wert wie am
/// LAN-Server (`MAX_TL_PUSH_SUBS`).
const MAX_TL_SUBS: usize = 16;

impl Namespace {
    /// Legt einen Ansage-Auftrag des Turnier-PCs ab (Spec
    /// `ansage-ferne-halle`). Die Erteilungszeit rechnet das Relay aus dem
    /// mitgeschickten Alter mit der **eigenen** Uhr — so verfällt ein Auftrag
    /// auch bei falsch gehender Host-Uhr nach genau einer Minute. Zu große
    /// Aufträge und Doppelte verwirft es; liefert, ob abgelegt wurde.
    fn ansage_auftrag_ablegen(
        &mut self,
        mut job: relay_proto::AnsageAuftragWire,
        now: u64,
    ) -> bool {
        kuerze(&mut job.hall, MAX_FELD_TEXT);
        if job.groesse() > relay_proto::MAX_ANSAGE_AUFTRAG_LEN {
            return false;
        }
        let ttl = relay_proto::ANSAGE_AUFTRAG_TTL_MS;
        self.ansage_auftraege
            .retain(|(_, erteilt)| erteilt.saturating_add(ttl) > now);
        if job.alter_ms >= ttl || self.ansage_auftraege.iter().any(|(j, _)| j.id == job.id) {
            return false;
        }
        let erteilt = now.saturating_sub(job.alter_ms);
        self.ansage_auftraege.push((job, erteilt));
        let len = self.ansage_auftraege.len();
        if len > relay_proto::MAX_ANSAGE_AUFTRAEGE {
            self.ansage_auftraege
                .drain(0..len - relay_proto::MAX_ANSAGE_AUFTRAEGE);
        }
        true
    }

    /// Noch nicht verfallene Aufträge mit `id > since` für die Halle `hall`
    /// (leer = alle; dieselbe Regel wie am Turnier-PC, `halle_passt`). Das
    /// Alter steht beim Ausliefern frisch im Auftrag.
    fn ansage_auftraege_fuer(
        &self,
        hall: &str,
        since: u64,
        now: u64,
    ) -> Vec<relay_proto::AnsageAuftragWire> {
        let ttl = relay_proto::ANSAGE_AUFTRAG_TTL_MS;
        self.ansage_auftraege
            .iter()
            .filter(|(j, erteilt)| {
                j.id > since
                    && erteilt.saturating_add(ttl) > now
                    && relay_proto::halle_passt(&j.hall, hall)
            })
            .map(|(j, erteilt)| {
                let mut j = j.clone();
                j.alter_ms = now.saturating_sub(*erteilt);
                j
            })
            .collect()
    }

    /// Legt den Tablet-Stand eines Felds in beiden Fassungen ab: voll (für
    /// ein übernehmendes Tablet) und schlank (für Monitore).
    fn set_court_state(&mut self, court_id: i64, state: String) {
        self.display_court_state
            .insert(court_id, relay_proto::schlanker_anzeige_stand(&state));
        self.court_state.insert(court_id, state);
    }

    /// Kennt der HOST dieses Feld (Feldliste, Zuweisung oder Name)? Nur für
    /// solche Felder bleibt der gesicherte Stand über den Abgang des
    /// Tablets hinaus liegen — er gehört dem Ersatzgerät.
    fn feld_host_bekannt(&self, court_id: i64) -> bool {
        // Feldname und Halle setzt nur der Host (`MatchAssigned`,
        // `MatchCleared`).
        self.court_matches.contains_key(&court_id)
            || self.court_labels.contains_key(&court_id)
            || self.court_hall.contains_key(&court_id)
            || self.courts.iter().any(|c| c.id == court_id)
    }

    /// Verwirft Feldnamen und Hallen von Feldern, die der Host nicht mehr
    /// führt: nicht in der neuen Feldliste, ohne Spiel und ohne Tablet.
    /// Beide Karten wuchsen sonst nur — bleibt ein Turnier-PC über mehrere
    /// Turniere verbunden, zählten ihre Altlasten auf den Feld-Deckel, bis
    /// er ein NEUES Feld still verwürfe.
    fn feld_altlasten_raeumen(&mut self) {
        let bleibt: std::collections::HashSet<i64> = self
            .courts
            .iter()
            .map(|c| c.id)
            .chain(self.court_matches.keys().copied())
            .chain(self.tablets.keys().copied())
            .collect();
        self.court_labels.retain(|c, _| bleibt.contains(c));
        self.court_hall.retain(|c, _| bleibt.contains(c));
        self.court_on_court_since.retain(|c, _| bleibt.contains(c));
    }

    /// Führt der Namespace schon irgendeinen Eintrag für dieses Feld?
    fn feld_gefuehrt(&self, court_id: i64) -> bool {
        self.feld_host_bekannt(court_id)
            || self.tablets.contains_key(&court_id)
            || self.court_state.contains_key(&court_id)
            || self.court_scores.contains_key(&court_id)
            || self.court_hall.contains_key(&court_id)
            || self.court_on_court_since.contains_key(&court_id)
            || self.vor_match.contains_key(&court_id)
            || self.monitor_seq.contains_key(&court_id)
    }

    /// Zahl der verschiedenen Felder über alle Feld-Karten.
    fn feld_schluessel_anzahl(&self) -> usize {
        let mut alle: std::collections::HashSet<i64> = self.courts.iter().map(|c| c.id).collect();
        alle.extend(self.court_matches.keys());
        alle.extend(self.court_labels.keys());
        alle.extend(self.tablets.keys());
        alle.extend(self.court_state.keys());
        alle.extend(self.court_scores.keys());
        alle.extend(self.court_hall.keys());
        alle.extend(self.court_on_court_since.keys());
        alle.extend(self.vor_match.keys());
        alle.extend(self.monitor_seq.keys());
        alle.len()
    }

    /// Darf für dieses Feld ein Eintrag entstehen? Ein schon geführtes Feld
    /// immer; ein neues nur unter dem Deckel
    /// [`MAX_FELD_SCHLUESSEL_JE_NS`]. Die Überschreitung wird einmal je
    /// Host-Sitzung gemeldet (das Merkmal fällt mit dem Host-Wechsel).
    fn feld_erlaubt(&mut self, ns: &str, court_id: i64) -> bool {
        if self.feld_gefuehrt(court_id) || self.feld_schluessel_anzahl() < MAX_FELD_SCHLUESSEL_JE_NS
        {
            return true;
        }
        if !self.feld_deckel_gemeldet {
            self.feld_deckel_gemeldet = true;
            tracing::warn!(
                "Namespace '{kennung}': mehr als {MAX_FELD_SCHLUESSEL_JE_NS} verschiedene Felder — Feld {court_id} und weitere werden verworfen", kennung = kurz(ns));
        }
        false
    }

    /// Räumt, was ein Tablet für ein Feld hinterlassen hat, das der Host
    /// gar nicht kennt. Ohne das wüchse der Namespace mit jeder CourtID, die
    /// sich ein Tablet ausdenkt (ein Tablet hält ihn, weitere wechseln die
    /// Feldnummern durch). Für host-bekannte Felder bleibt alles liegen.
    fn feld_raeumen_wenn_unbekannt(&mut self, court_id: i64) {
        if self.feld_host_bekannt(court_id) {
            return;
        }
        self.clear_court_state(court_id);
        self.court_scores.remove(&court_id);
        self.court_hall.remove(&court_id);
        self.court_on_court_since.remove(&court_id);
        self.vor_match.remove(&court_id);
        self.monitor_seq.remove(&court_id);
    }

    /// Räumt beide Fassungen (Match-Wechsel, Feld geleert).
    fn clear_court_state(&mut self, court_id: i64) {
        self.court_state.remove(&court_id);
        self.display_court_state.remove(&court_id);
    }

    /// Die Fassung für Monitore. Der Rückfall auf den vollen Stand deckt
    /// nur Tests, die `court_state` direkt füllen — auch dann geht nie mehr
    /// als die schlanke Fassung hinaus.
    fn anzeige_stand(&self, court_id: i64) -> Option<String> {
        self.display_court_state
            .get(&court_id)
            .cloned()
            .or_else(|| {
                self.court_state
                    .get(&court_id)
                    .map(|s| relay_proto::schlanker_anzeige_stand(s))
            })
    }

    /// Meldet einen verworfenen, zu großen Zustand — **einmal je Feld und
    /// Spiel**, nur mit Feld, Match und Länge, nie mit Inhalt.
    ///
    /// Gibt zurück, ob gemeldet wurde.
    fn melde_state_ueber_deckel(
        &mut self,
        ns: &str,
        court_id: i64,
        len: usize,
        quelle: &str,
    ) -> bool {
        let match_id = self.court_matches.get(&court_id).map_or(0, |m| m.match_id);
        let erstmals = self.state_deckel_gemeldet.insert(court_id, match_id) != Some(match_id);
        if erstmals {
            tracing::warn!(
                "Tablet-Stand von Feld {court_id} verworfen ({quelle}): {len} Bytes \
                 (Grenze {MAX_STATE_LEN}), Match {match_id}, Namespace '{kennung}' — \
                 der vorige Stand bleibt",
                kennung = kurz(ns)
            );
        }
        erstmals
    }

    fn new() -> Self {
        Self {
            host: None,
            host_last_seen: 0,
            host_weg_seit: Some(now_ms()),
            karenz_gemeldet: false,
            geleert: false,
            tablets: HashMap::new(),
            tablet_devices: HashMap::new(),
            court_state: HashMap::new(),
            display_court_state: HashMap::new(),
            state_deckel_gemeldet: HashMap::new(),
            court_matches: HashMap::new(),
            court_scores: HashMap::new(),
            court_on_court_since: HashMap::new(),
            vor_match: HashMap::new(),
            tablet_state_seit: HashMap::new(),
            state_weitergabe: HashMap::new(),
            court_labels: HashMap::new(),
            court_hall: HashMap::new(),
            prepared: Vec::new(),
            begegnungen: Vec::new(),
            turnier_timer: None,
            meetingpoint: relay_proto::MeetingpointView::default(),
            freetext: Vec::new(),
            ansage_auftraege: Vec::new(),
            slaves: HashMap::new(),
            courts: Vec::new(),
            feld_deckel_gemeldet: false,
            host_deckel_gemeldet: std::collections::HashSet::new(),
            azure_tts: None,
            monitor: None,
            monitor_control: MonitorControl::default(),
            monitor_seen: HashMap::new(),
            pending: HashMap::new(),
            mp_offen: HashSet::new(),
            mp_takt: (0, 0),
            monitor_auftrag_offen: HashSet::new(),
            monitor_auftrag_takt: (0, 0),
            next_req: 1,
            tl_tokens: HashMap::new(),
            tl_token_profile: HashMap::new(),
            tl_state: None,
            tl_pending: HashMap::new(),
            timeline_pending: HashMap::new(),
            sheet_pending: HashMap::new(),
            official_pending: HashMap::new(),
            search_pending: HashMap::new(),
            tl_devices: HashMap::new(),
            tl_gen: 0,
            monitor_subs: HashMap::new(),
            monitor_subs_all: Vec::new(),
            monitor_seq: HashMap::new(),
            overview_rev: 0,
            overview_cache: None,
            overview_builds: 0,
            tl_subs: Vec::new(),
            reconnect_legacy_rev: false,
        }
    }

    /// Meldet, dass sich die Feld-Übersicht geändert hat (Spec
    /// monitor-livestand-push, S9) — der Antwortcache wird dadurch ungültig.
    ///
    /// **Immer erst schreiben, dann melden.** Umgekehrt läse ein Abruf im
    /// Fenster dazwischen die neue Revision, baute aus dem alten Zustand und
    /// legte ihn darunter ab; bis zur Hart-Frist bekämen dann alle Anzeigen
    /// den überholten Stand. Dieselbe Falle wie im Hallennetz, wo sie ein
    /// Review gefunden hat.
    fn bump_overview_rev(&mut self) {
        self.overview_rev = self.overview_rev.wrapping_add(1);
    }

    /// Leer = kann aus der Namespace-Tabelle entfernt werden. Der
    /// Court-Monitor-Datensatz (`monitor`) zählt hier bewusst NICHT mit:
    /// ohne Host gibt es nichts anzuzeigen, und der Host lädt ihn nach
    /// einem Reconnect binnen 30 s erneut hoch. Ihn zu behalten würde nur
    /// Speicher belegen, falls ein Host endgültig weg ist.
    /// TL-Push-Zuhörer zählen mit: Sonst räumte ein kurzer Host-Abriss
    /// den Namespace weg, während eine TL-Seite noch daran hängt — ihr
    /// Sende-Ende läge dann in der verworfenen Fassung, der Kanal bliebe
    /// technisch offen und bekäme nie wieder einen Anstoß, während die
    /// Seite sich für „live" hielte (Review-Fund 18.08.2026).
    ///
    /// **Monitor-Abonnenten zählen bewusst NICHT mit** — anders als die
    /// TL-Zuhörer. Ein Relay ohne Host hat den Anzeigen nichts mehr zu
    /// sagen; bliebe der Namespace ihretwegen stehen, bekämen sie weiter
    /// eine 200er-Antwort mit dem eingefrorenen Stand von vorhin, statt in
    /// die Offline-Blende zu fallen (Review-Fund 19.08.2026). Damit sie
    /// dabei nicht **still** verwaisen, verabschiedet
    /// [`namespace_aufraeumen`] sie mit einem Close.
    ///
    /// **Solange die Karenz läuft, ist der Namespace nicht leer** (PR 7):
    /// Sonst gäbe es im LAN+Cloud-Betrieb ohne Cloud-Tablets nichts, was
    /// 20 s weitergezeigt werden könnte. Das Entfernen übernimmt [`fegen`].
    fn is_empty_um(&self, jetzt: u64) -> bool {
        self.host.is_none()
            && self.tablets.is_empty()
            && self.pending.is_empty()
            && self.tl_subs.is_empty()
            // Die Karenz hält nur Namespaces, die je einen Turnier-PC hatten.
            // Einer, den bloß ein Tablet angelegt hat, verschwindet mit ihm —
            // sonst ließe sich mit kurzen Verbindungen zu erfundenen
            // Kennungen das Namespace-Limit füllen, ohne eine Verbindung
            // offen zu halten (Code-Review).
            //
            // Seit PR 8 bleibt so ein Namespace die ganze Daten-Frist stehen:
            // Die Anzeigen sehen 503 und kennen ihre Zuweisung weiter; kehrt
            // der Turnier-PC zurück, ist alles noch da.
            && (self.host_last_seen == 0 || self.daten_frist_abgelaufen(jetzt))
    }

    /// Ist der Turnier-PC schon länger als die Daten-Frist weg?
    fn daten_frist_abgelaufen(&self, jetzt: u64) -> bool {
        self.host_weg_seit
            .is_some_and(|seit| jetzt.saturating_sub(seit) >= DATEN_FRIST_MS)
    }

    /// Leert die Turnierdaten (nach [`DATEN_FRIST_MS`] ohne Turnier-PC).
    /// Was ein noch verbundenes Tablet zum Weiterzählen braucht, bleibt:
    /// sein Stand, seine Sätze und ein Brief ohne Personen.
    fn leeren(&mut self) {
        let mit_tablet: HashSet<i64> = self.tablets.keys().copied().collect();
        self.court_matches = std::mem::take(&mut self.court_matches)
            .into_iter()
            .filter(|(feld, _)| mit_tablet.contains(feld))
            .map(|(feld, b)| (feld, anonymer_brief(b.match_id, b.finalized)))
            .collect();
        self.court_scores.retain(|f, _| mit_tablet.contains(f));
        self.court_state.retain(|f, _| mit_tablet.contains(f));
        self.display_court_state
            .retain(|f, _| mit_tablet.contains(f));
        self.state_deckel_gemeldet
            .retain(|f, _| mit_tablet.contains(f));
        self.monitor_seq.retain(|f, _| mit_tablet.contains(f));
        self.court_on_court_since.clear();
        self.vor_match.clear();
        self.court_labels.clear();
        self.court_hall.clear();
        self.courts.clear();
        self.prepared.clear();
        self.begegnungen.clear();
        self.turnier_timer = None;
        self.freetext.clear();
        self.ansage_auftraege.clear();
        self.meetingpoint = relay_proto::MeetingpointView::default();
        // Bilder und Logo geben dabei ihren Anteil am Bilder-Budget zurück.
        self.monitor = None;
        self.monitor_control = MonitorControl::default();
        self.monitor_seen.clear();
        self.slaves.clear();
        self.azure_tts = None;
        self.overview_cache = None;
        self.bump_overview_rev();
        self.geleert = true;
    }

    /// Ist der Turnier-PC schon länger als die Karenz weg?
    fn karenz_abgelaufen(&self, jetzt: u64) -> bool {
        self.host_weg_seit
            .is_some_and(|seit| jetzt.saturating_sub(seit) >= HOST_KARENZ_MS)
    }
}

/// Geteilter Broker-Zustand aller Handler.
#[derive(Clone)]
struct Broker {
    namespaces: Arc<Mutex<HashMap<String, Namespace>>>,
    /// Telefon-Kopplungscodes (ADR 0004): Code → (Namespace, Ablauf Unix-ms).
    /// Nur im RAM; ein Relay-Neustart macht offene Codes ungültig.
    pairings: Arc<Mutex<HashMap<String, PairingEntry>>>,
    /// Fehlversuchs-Zähler fürs Einlösen (globales Sliding Window gegen
    /// Durchprobieren): (Fensterbeginn Unix-ms, Fehlversuche im Fenster).
    pair_fails: Arc<Mutex<(u64, u32)>>,
    /// Wegweiser der Turnierleitungs-Zugänge: Zugang → Namespace.
    ///
    /// Nötig, weil die TL-Adressen **keinen** Namespace tragen: Der ist die
    /// `install_id` und damit zugleich der Zugang der Zähltablets
    /// (`/{ns}/ws`). Stünde sie in der Adresse, die jeder Helfer auf dem
    /// Bildschirm hat, könnte sich damit jeder als Tablet ausgeben (ADR 0012).
    /// Der Zugang findet sein Turnier deshalb selbst.
    tl_index: Arc<Mutex<HashMap<String, String>>>,
    /// Bytes aller Werbe- und Logo-Bilder im Speicher (siehe [`Buchung`]).
    bilder_bytes: Arc<std::sync::atomic::AtomicUsize>,
    /// Grenze dazu — [`BILDER_BUDGET`]; Tests setzen sie klein.
    bilder_budget: usize,
    /// Plätze für gleichzeitige Bilder-Uploads ([`UPLOADS_GLEICHZEITIG`]).
    upload_plaetze: Arc<tokio::sync::Semaphore>,
    /// Start des Prozesses (Unix-ms) — für die Start-Karenz ([`Lage`]).
    start_ms: u64,
    /// Öffentliche Basis-URL für QR-Codes, z. B. `https://badhub.de/bts-relay`.
    public_base: String,
}

/// Ein ausgestellter Telefon-Kopplungscode (ADR 0004).
struct PairingEntry {
    namespace: String,
    expires_ms: u64,
}

/// Gültigkeit eines Telefon-Kopplungscodes (Nutzerwunsch 19.07.2026:
/// 1 Stunde statt 15 Minuten — bequemer beim Turnier-Aufbau).
const PAIRING_TTL_MS: u64 = 60 * 60 * 1000;
/// Fehlversuchs-Fenster + -Limit fürs Einlösen (danach 429). Großzügig für
/// vertippte Menschen, viel zu knapp für 10⁸ Kombinationen.
const PAIR_FAIL_WINDOW_MS: u64 = 60_000;
const PAIR_FAIL_LIMIT: u32 = 100;

impl Broker {
    fn new(public_base: String) -> Self {
        Self {
            namespaces: Arc::new(Mutex::new(HashMap::new())),
            pairings: Arc::new(Mutex::new(HashMap::new())),
            pair_fails: Arc::new(Mutex::new((0, 0))),
            tl_index: Arc::new(Mutex::new(HashMap::new())),
            bilder_bytes: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            bilder_budget: BILDER_BUDGET,
            upload_plaetze: Arc::new(tokio::sync::Semaphore::new(UPLOADS_GLEICHZEITIG)),
            start_ms: now_ms(),
            public_base,
        }
    }
}

/// Erzeugt einen 8-stelligen Zahlen-Code (führende Nullen möglich) aus
/// OS-Zufall. Modulo-Bias bei u64 → 10⁸ ist vernachlässigbar (~10⁻¹¹).
fn gen_pairing_code() -> Result<String, String> {
    let mut buf = [0u8; 8];
    getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
    Ok(format!("{:08}", u64::from_le_bytes(buf) % 100_000_000))
}

/// Sieht `code` wie ein Telefon-Kopplungscode aus (genau 8 Ziffern)?
fn valid_pairing_code(code: &str) -> bool {
    code.len() == 8 && code.bytes().all(|b| b.is_ascii_digit())
}

/// Serialisiert einen Wert zu einem WebSocket-Text-Frame.
fn text<T: Serialize>(value: &T) -> Message {
    Message::Text(Utf8Bytes::from(
        serde_json::to_string(value).unwrap_or_default(),
    ))
}

/// Prüft, ob `ns` wie eine kanonische UUID aussieht (Form `8-4-4-4-12`,
/// nur Hex und Bindestriche). Die `install_id` ist immer eine
/// `crypto.randomUUID()` – frei erfundene oder überlange Namespaces
/// werden so abgewiesen, bevor sie Speicher belegen.
/// Die Kennung fürs Log: nur die ersten 8 Zeichen. Die volle Kennung ist
/// der Zugang der Tablets und Monitore — sie gehört nicht in eine Datei,
/// die 30 Tage liegt. Zum Wiederfinden reicht der Anfang (siehe
/// `docs/logging.md`).
fn kurz(ns: &str) -> &str {
    ns.get(..8).unwrap_or(ns)
}

fn valid_namespace(ns: &str) -> bool {
    let bytes = ns.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, &b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Richtet das Logging ein. Ist `RELAY_LOG_DIR` gesetzt, schreibt der Relay
/// ZUSÄTZLICH zu stdout (journald) in eine **täglich rotierende Datei**
/// `bts-relay.log.YYYY-MM-DD` in diesem Verzeichnis — auf dem Hetzner-Server
/// nach `storage/relay-logs/`, das der `badhub`-User direkt lesen darf (kein
/// journalctl-Recht nötig). Ohne die Env-Var bleibt es bei stdout-only (lokal/
/// `cargo run`). Der zurückgegebene Guard muss für die Programmlaufzeit leben
/// (sonst flusht der non-blocking Writer nicht).
fn init_tracing() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::filter::LevelFilter;
    use tracing_subscriber::prelude::*;
    // INFO-Default: unsere Diagnose-Zeilen (info!) bleiben, der TRACE-/DEBUG-
    // Verbindungsspam von axum/hyper wird gefiltert → lesbare, kompakte Datei.
    let level = LevelFilter::INFO;
    let stdout_layer = tracing_subscriber::fmt::layer().with_ansi(false);
    let datei = std::env::var("RELAY_LOG_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .and_then(|dir| {
            // Scheitert das Anlegen (falsche Rechte/Quota), warnen wir nach
            // stdout/journald — sonst bliebe die erwartete Datei stumm leer.
            if let Err(e) = std::fs::create_dir_all(&dir) {
                eprintln!("WARN: RELAY_LOG_DIR '{dir}' nicht anlegbar: {e} — nur stdout");
            }
            match log_datei(&dir) {
                Ok(datei) => Some(datei),
                Err(e) => {
                    eprintln!("WARN: Relay-Logdatei in '{dir}' nicht anlegbar: {e} — nur stdout");
                    None
                }
            }
        });
    match datei {
        Some(datei) => {
            let (non_blocking, guard) = tracing_appender::non_blocking(datei);
            let file_layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(non_blocking);
            tracing_subscriber::registry()
                .with(level)
                .with(stdout_layer)
                .with(file_layer)
                .init();
            Some(guard)
        }
        None => {
            tracing_subscriber::registry()
                .with(level)
                .with(stdout_layer)
                .init();
            None
        }
    }
}

/// So viele Tagesdateien des Relay-Logs bleiben liegen.
const LOG_DATEIEN_MAX: usize = 30;

/// Die täglich rotierende Logdatei `bts-relay.log.YYYY-MM-DD` — mit Verfall:
/// Ältere als die jüngsten [`LOG_DATEIEN_MAX`] löscht der Appender selbst.
/// Vorher wuchs das Verzeichnis ohne Grenze.
fn log_datei(
    dir: &str,
) -> Result<tracing_appender::rolling::RollingFileAppender, tracing_appender::rolling::InitError> {
    tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("bts-relay.log")
        .max_log_files(LOG_DATEIEN_MAX)
        .build(dir)
}

/// Alle Routen des Relays. Aus `main` herausgelöst, damit Tests den
/// echten Router über einen echten WebSocket fahren können (Transport-
/// Deckel wirken erst dort).
fn router(broker: Broker, tl_an: bool) -> Router {
    let app = Router::new()
        .route("/health", get(health))
        .route("/{ns}/court/{id}", get(court_page))
        // Demofeld (Spec tablet-demofeld); statisches Segment vor `{id}`.
        .route("/{ns}/court/demo", get(demo_court_page))
        .route("/{ns}/courts", get(courts_list))
        .route("/{ns}/anzeige", get(anzeige_page))
        .route("/{ns}/court/{id}/display", get(monitor_page))
        .route("/{ns}/court/{id}/state", get(monitor_state))
        .route("/{ns}/court/{id}/tafel", get(tafel_page))
        .route("/{ns}/stream", get(stream_page))
        .route("/{ns}/stream/werbung", get(stream_werbung_page))
        .route("/{ns}/monitor", get(monitor_device_page))
        .route("/{ns}/monitor/state", get(monitor_device_state))
        .route("/{ns}/monitor/control", post(monitor_control_upload))
        .route("/{ns}/monitor-devices", get(monitor_devices_list))
        // Monitor-Auftrag der fernen Halle (ADR 0112): Zuweisung und
        // Fernbefehl, vom Turnier-PC geprüft und quittiert.
        .route(
            "/{ns}/monitor/auftrag",
            post(monitor_auftrag).layer(DefaultBodyLimit::max(MP_CHECKIN_LIMIT)),
        )
        .route("/{ns}/info/announce/state", get(announce_state))
        .route("/{ns}/info/ad/state", get(ad_bar_state))
        .route("/{ns}/info/logo", get(tournament_logo))
        .route("/{ns}/info/club-logo", get(club_logo))
        // Meetingpoint (Spec meetingpoint-spielbereit, ADR 0074): offen wie
        // die Anzeige-Seiten; jede Meldung prüft der Host.
        .route("/{ns}/meetingpoint", get(meetingpoint_page))
        .route("/{ns}/meetingpoint/state", get(meetingpoint_state))
        .route(
            "/{ns}/meetingpoint/checkin",
            post(meetingpoint_checkin).layer(DefaultBodyLimit::max(MP_CHECKIN_LIMIT)),
        )
        .route("/{ns}/info/begegnung", get(begegnung_page))
        .route("/{ns}/info/begegnung/state", get(begegnung_state))
        .route("/{ns}/info/begegnung/{nr}", get(begegnung_nr_page))
        .route("/{ns}/info/begegnungen/{paar}", get(spieltag_paar_page))
        .route("/{ns}/info/spieltag", get(spieltag_page))
        .route("/{ns}/info/spieltag/state", get(spieltag_state))
        .route("/{ns}/info/preparation", get(preparation_page))
        .route("/{ns}/info/preparation/state", get(preparation_state))
        .route("/{ns}/info/ad", get(ad_page))
        .route("/{ns}/info/overview", get(overview_page))
        .route("/{ns}/info/combo", get(combo_page))
        .route("/{ns}/info/combo/state", get(combo_state))
        .route("/{ns}/health", get(overview_health))
        .route("/{ns}/pairing-code", post(pairing_code_create))
        .route("/pair/{code}", get(pairing_resolve))
        .route("/{ns}/slaves", get(slaves_list))
        .route("/{ns}/qr/{id}", get(qr_svg))
        .route("/{ns}/flags/{file}", get(flag_route))
        .route("/{ns}/ads/{idx}", get(ad_image))
        .route(
            "/{ns}/monitor",
            post(monitor_upload_route).layer(DefaultBodyLimit::max(MONITOR_UPLOAD_LIMIT)),
        )
        .route("/{ns}/ws", get(tablet_ws))
        // Court-Monitor-Nudge (A1, ADR 0016): niedrig-latente Anzeige über die
        // Cloud. `court` gesetzt → nur dieses Feld, fehlt es → alle Felder.
        .route("/{ns}/monitor-ws", get(monitor_ws))
        // Trägerverbindung der fernen Halle (ADR 0048): EINE WebSocket, hinter
        // der N lokale Geräte als Substrome hängen. Eigene Rolle NEBEN dem
        // Host-Slot — sie beansprucht ihn nie, R4 („genau ein Host je
        // Namespace") bleibt unberührt.
        .route("/{ns}/carrier-ws", get(carrier_ws))
        .route("/{ns}/host-ws", get(host_ws))
        .route(
            "/{ns}/result",
            post(result).layer(DefaultBodyLimit::max(RESULT_BODY_MAX)),
        );

    // Not-Aus für die Turnierleitungs-Oberfläche: `BTS_RELAY_TL=off` lässt
    // die Routen gar nicht erst entstehen. Der Relay ist ein **globales**
    // Binary für alle Installationen; träte im neuen Schreibweg ein Fehler
    // auf, muss er sich ohne Rebuild und ohne Rückbau der übrigen Dienste
    // abschalten lassen — mitten im Turnierbetrieb anderer.
    // **Ohne Namespace in der Adresse**: Der wäre die `install_id` und damit
    // zugleich der Zugang der Zähltablets. Der Zugang des Geräts findet sein
    // Turnier über den Wegweiser selbst (ADR 0012).
    let app = if tl_an {
        app.route("/tl", get(tl_page))
            .route("/tl/api/state", get(tl_state_route))
            .route(
                "/tl/api/command",
                post(tl_command_route).layer(DefaultBodyLimit::max(TL_COMMAND_BODY_MAX)),
            )
            // Punktverlauf on-demand (Spec punktverlauf-graph, AK-5) —
            // gleicher Pfad wie am LAN-Server, damit tl.html in beiden
            // Modi identisch abruft.
            .route("/tl/api/timeline/{match_id}", get(tl_timeline_route))
            .route("/tl/api/scoresheet/{ids}", get(tl_scoresheet_route))
            .route(
                "/tl/api/officials/{official_id}",
                get(tl_official_detail_route),
            )
            // Spielersuche (Spec tl-spielersuche): POST, damit der
            // Suchbegriff — ein Personenname — nie im nginx-Access-Log
            // steht.
            .route(
                "/tl/api/search",
                post(tl_search_route).layer(DefaultBodyLimit::max(TL_SEARCH_BODY_MAX)),
            )
            // TL-Push (Spec tl-web-push): Anstoß-Kanal `{"rev":n}`, damit
            // die Seite nicht mehr alle zwei Sekunden fragen muss. Ohne
            // Namespace in der Adresse wie die übrigen TL-Routen; der
            // Zugang kommt im ERSTEN FRAME (WebSockets tragen keine
            // Header, und in die URL gehört er nie).
            .route("/tl-ws", get(tl_ws_route))
            // Flaggen für die TL-Seite: Sie hängt ohne Namespace unter
            // `/tl` und findet ihre Flaggen deshalb unter `/flags/…` —
            // Begründung am Handler.
            .route("/flags/{file}", get(flag_route_global))
    } else {
        tracing::warn!("Turnierleitungs-Oberfläche per BTS_RELAY_TL=off abgeschaltet");
        app
    };
    app.with_state(broker)
}

#[tokio::main]
async fn main() {
    // Guard bis Programmende halten → der Datei-Writer flusht zuverlässig.
    let _log_guard = init_tracing();

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8090);
    let public_base =
        std::env::var("PUBLIC_BASE").unwrap_or_else(|_| "https://badhub.de/bts-relay".to_string());

    let broker = Broker::new(public_base.clone());

    let tl_an = tl_enabled(std::env::var("BTS_RELAY_TL").ok().as_deref());
    // Aufräum-Task: Karenz-Ende melden, verwaiste Namespaces entfernen.
    {
        let broker = broker.clone();
        tokio::spawn(async move {
            let mut takt = tokio::time::interval(FEGEN_TAKT);
            takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                takt.tick().await;
                fegen(&broker, now_ms()).await;
            }
        });
    }
    let app = router(broker, tl_an);

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("bts-relay konnte den Port nicht binden");
    tracing::info!("bts-relay lauscht auf 127.0.0.1:{port} (öffentlich: {public_base})");
    axum::serve(listener, app)
        .await
        .expect("bts-relay-Server beendet");
}

// ─────────────────────────────── HTTP-Routen ──────────────────────────────

/// Status-Schnappschuss.
async fn health(State(broker): State<Broker>) -> Json<serde_json::Value> {
    let map = broker.namespaces.lock().await;
    Json(serde_json::json!({
        "ok": true,
        "namespaces": map.len(),
        "tablets": map.values().map(|n| n.tablets.len()).sum::<usize>(),
        // Prüfpunkt vor jedem Merge: Läuft gerade ein Turnier über die Cloud?
        "hosts": map.values().filter(|n| n.host.is_some()).count(),
    }))
}

/// Demofeld (`/{ns}/court/demo`, Spec `tablet-demofeld`): die Tablet-Seite
/// im abgekapselten Übungsmodus. Berührt den Namespace nicht — die Seite
/// öffnet keinen WebSocket und sendet nichts. PIN leer wie bei `court_page`.
async fn demo_court_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let body = relay_proto::demo_tablet_seite(TABLET_HTML, "", seiten_marke());
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Liefert die Tablet-UI für ein Feld (per CourtID; kein Caching – immer
/// frisch). Der Feldname für die Anzeige stammt – falls bekannt – aus dem
/// Namespace; sonst bleibt er leer und wird vom ersten Server-Frame
/// nachgeliefert.
async fn court_page(
    State(broker): State<Broker>,
    Path((ns, court_id)): Path<(String, i64)>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    tracing::info!("Tablet-Seite ausgeliefert für Feld {court_id}");
    let label = {
        let map = broker.namespaces.lock().await;
        map.get(&ns)
            .and_then(|n| n.court_labels.get(&court_id).cloned())
            .unwrap_or_default()
    };
    let body = TABLET_HTML
        .replace("__COURT_ID__", &court_id.to_string())
        .replace("__COURT_LABEL__", &html_escape(&label))
        // Der Relay kennt den Host-PIN nicht → leer lassen; tablet.html fällt
        // dann defensiv auf „0000" zurück. Die Feldwechsel-Liste liefert
        // `/{ns}/courts` (vom Host gepusht).
        .replace("__TABLET_PIN__", "")
        // Wie beim Host: über das unersetzte `TABLET_HTML` — beide Wege
        // liefern dieselbe Seite und müssen dieselbe Marke nennen.
        .replace("__SEITEN_MARKE__", seiten_marke());
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Feld-Liste fürs Feldwechsel-PIN-Menü des Tablets (Cloud-Modus). Liefert die
/// vom Host via `HostFrame::Courts` gepushte Liste; leer, solange kein Push kam.
async fn courts_list(State(broker): State<Broker>, Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    // Liste **innerhalb** des Locks bauen, damit `tablets` mitgelesen wird —
    // ein Klon von `n.courts` allein kennt die Belegung nicht.
    let items: Vec<serde_json::Value> = {
        let map = broker.namespaces.lock().await;
        map.get(&ns)
            .map(|n| {
                n.courts
                    .iter()
                    // `occupied` = ein Tablet hält den Feld-Slot (Spec
                    // zaehltafel-anzeige-huelle: Belegt-Warnung der Hülle).
                    .map(|c| {
                        serde_json::json!({ "id": c.id, "label": c.label, "hall": c.hall, "occupied": n.tablets.contains_key(&c.id) })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::Value::Array(items)),
    )
        .into_response()
}

/// QR-Code (SVG), der auf die öffentliche Tablet-URL des Felds (per
/// CourtID) zeigt.
async fn qr_svg(
    State(broker): State<Broker>,
    Path((ns, court_id)): Path<(String, i64)>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let url = format!(
        "{}/{}/court/{}",
        broker.public_base,
        path_encode(&ns),
        court_id
    );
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

// ─────────────────────────────── Court-Monitor ────────────────────────────

/// Obergrenze gepollter Monitor-Geräte je Namespace (Missbrauchs-Schutz).
const MAX_MONITOR_DEVICES: usize = 128;

/// Aktuelle Unix-Zeit in Millisekunden.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Baut den URL-Basis-Pfad für `monitor.html`: der **Pfad-Teil** der
/// öffentlichen Relay-Basis plus der Namespace, z. B. `/bts-relay/<ns>/`.
/// Wichtig: der Relay läuft hinter nginx unter `/bts-relay/` – ohne
/// diesen Präfix zeigen die absoluten Asset-/State-URLs ins Leere.
fn monitor_base(public_base: &str, ns: &str) -> String {
    let after = public_base
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(public_base);
    let path = after.find('/').map(|i| &after[i..]).unwrap_or("");
    format!("{}/{}/", path.trim_end_matches('/'), ns)
}

/// Rendert `monitor.html` mit den Platzhaltern. `base` ist der
/// absolute URL-Basis-Pfad ([`monitor_base`]) – so lösen sich Flaggen,
/// Werbung und State-Abfrage korrekt auf.
fn render_monitor_html(mode: &str, base: &str, court_label: &str) -> String {
    MONITOR_HTML
        .replace("__MODE__", mode)
        .replace("__BASE__", base)
        .replace("__COURT_LABEL__", &html_escape(court_label))
}

/// Liefert die Court-Monitor-Anzeige fest für ein Feld
/// (`/court/{id}/display`, per CourtID).
async fn monitor_page(
    State(broker): State<Broker>,
    Path((ns, court_id)): Path<(String, i64)>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let label = {
        let map = broker.namespaces.lock().await;
        map.get(&ns)
            .and_then(|n| n.court_labels.get(&court_id).cloned())
            .unwrap_or_default()
    };
    let body = render_monitor_html("fixed", &monitor_base(&broker.public_base, &ns), &label);
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Liefert die Court-Monitor-Anzeige im Geräte-Modus (`/{ns}/monitor`).
async fn monitor_device_page(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let body = render_monitor_html("device", &monitor_base(&broker.public_base, &ns), "");
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Rendert `tafel.html` mit den Platzhaltern (wie [`render_monitor_html`]).
fn render_tafel_html(mode: &str, base: &str, court_label: &str) -> String {
    TAFEL_HTML
        .replace("__MODE__", mode)
        .replace("__BASE__", base)
        .replace("__COURT_LABEL__", &html_escape(court_label))
}

/// Liefert die Stream-Einblendung (`/{ns}/stream?courts=…`, ADR 0069).
/// Die Adresse enthält den Namespace — bewusst akzeptiert, das Handbuch
/// sagt: nur ans eigene Stream-Team weitergeben.
async fn stream_page(State(broker): State<Broker>, Path(ns): Path<String>) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let body = STREAM_HTML.replace("__BASE__", &monitor_base(&broker.public_base, &ns));
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Liefert die Stream-Werbung (`/{ns}/stream/werbung`, ADR 0092). Wie bei
/// der Score-Leiste enthält die Adresse den Namespace.
async fn stream_werbung_page(State(broker): State<Broker>, Path(ns): Path<String>) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let body = STREAM_WERBUNG_HTML.replace("__BASE__", &monitor_base(&broker.public_base, &ns));
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Query der Tafel-Seite: `device` schaltet in den Gerätemodus.
#[derive(serde::Deserialize, Default)]
struct TafelQuery {
    #[serde(default)]
    device: Option<String>,
}

/// Liefert die Zähltafel (`/{ns}/court/{id}/tafel`). Ohne Host ist das
/// Label leer — die Seite fällt dann auf „Feld <CourtID>" zurück.
async fn tafel_page(
    State(broker): State<Broker>,
    Path((ns, court_id)): Path<(String, i64)>,
    axum::extract::Query(q): axum::extract::Query<TafelQuery>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let label = {
        let map = broker.namespaces.lock().await;
        map.get(&ns)
            .and_then(|n| n.court_labels.get(&court_id).cloned())
            .unwrap_or_default()
    };
    let mode = if q.device.as_deref().is_some_and(|d| !d.is_empty()) {
        "device"
    } else {
        "fixed"
    };
    let body = render_tafel_html(mode, &monitor_base(&broker.public_base, &ns), &label);
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Rendert `anzeige.html`. Der Relay kennt die Bedien-PIN des Hosts nicht →
/// leer, die Seite fällt auf „0000" zurück (wie beim Tablet).
fn render_anzeige_html(base: &str) -> String {
    ANZEIGE_HTML
        .replace("__BASE__", base)
        .replace("__TABLET_PIN__", "")
}

/// Anzeige-Hülle fürs Tablet (`/{ns}/anzeige`).
async fn anzeige_page(State(broker): State<Broker>, Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let body = render_anzeige_html(&monitor_base(&broker.public_base, &ns));
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Anzeige-Zustand eines fest verdrahteten Feldes (per CourtID), im
/// Sekundentakt gepollt.
/// Query der festen Feld-Route: `zweck=stream` wählt den Stream-Filter.
#[derive(serde::Deserialize, Default)]
struct ZweckQuery {
    #[serde(default)]
    zweck: Option<String>,
}

async fn monitor_state(
    State(broker): State<Broker>,
    Path((ns, court_id)): Path<(String, i64)>,
    Query(q): Query<ZweckQuery>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let stream = q.zweck.as_deref() == Some("stream");
    let state = {
        let map = broker.namespaces.lock().await;
        if let Some(antwort) = sperre(
            anzeige_lage(map.get(&ns), now_ms(), broker.start_ms),
            &headers,
        ) {
            return antwort;
        }
        match map.get(&ns) {
            Some(namespace) if stream => build_stream_state(namespace, court_id),
            Some(namespace) => build_monitor_state(namespace, court_id),
            // Nach `sperre` nicht mehr erreichbar (fehlender Namespace ist
            // gesperrt oder in der Start-Karenz).
            None => empty_monitor_state(court_id, String::new()),
        }
    };
    // Marke + 304 wie die Gerätestrecke (ADR 0069): Die Stream-Einblendung
    // und feste Monitore fragen hier im Viertelsekundentakt.
    monitor_state_response(&headers, state)
}

/// Query-Parameter der Geräte-Modus-Abfrage: die Geräte-ID.
#[derive(serde::Deserialize)]
struct DeviceQuery {
    device: String,
}

/// Anzeige-Zustand für ein Monitor-Gerät: löst die Feld-Zuweisung auf,
/// registriert den Poll und hängt einen offenen Fernbefehl an.
async fn monitor_device_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<DeviceQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    if q.device.is_empty() || q.device.len() > 64 {
        return (StatusCode::BAD_REQUEST, "Ungültige Geräte-ID").into_response();
    }
    let mut map = broker.namespaces.lock().await;
    let lage = anzeige_lage(map.get(&ns), now_ms(), broker.start_ms);
    let Some(namespace) = map.get_mut(&ns) else {
        // Der Relay kennt dieses Turnier nicht — also auch keine Zuweisung.
        // In der Start-Karenz gilt „kommt gleich wieder" (304 mit Marke);
        // danach sieht jedes Gerät die Kopplungs-Seite mit dem Hinweis.
        if lage == Lage::StartKarenz {
            return sperre(lage, &headers).unwrap_or_else(host_weg_antwort);
        }
        let mut state = unassigned_state(&q.device);
        state.host_offline = true;
        return monitor_state_response(&headers, state);
    };
    // Poll registrieren. Bei erreichter Obergrenze das am längsten nicht
    // gesehene Gerät verdrängen – so sperrt der Missbrauchs-Schutz keine
    // echten Geräte nach Geräte-Wechseln dauerhaft aus.
    if !namespace.monitor_seen.contains_key(&q.device)
        && namespace.monitor_seen.len() >= MAX_MONITOR_DEVICES
    {
        if let Some(oldest) = namespace
            .monitor_seen
            .iter()
            .min_by_key(|(_, &ts)| ts)
            .map(|(id, _)| id.clone())
        {
            namespace.monitor_seen.remove(&oldest);
        }
    }
    namespace.monitor_seen.insert(q.device.clone(), now_ms());
    let command = namespace.monitor_control.commands.get(&q.device).copied();
    // Volles Ziel bevorzugen; ein noch nicht aktualisierter Host liefert nur
    // `assignments` (CourtID) — die als Court-Ziel nachbilden.
    let target = namespace
        .monitor_control
        .targets
        .get(&q.device)
        .cloned()
        .or_else(|| {
            namespace
                .monitor_control
                .assignments
                .get(&q.device)
                .map(|&id| relay_proto::MonitorTarget::court(id))
        });
    // Kein Turnier-PC (nach der Karenz): Ein zugewiesenes Gerät bekommt 503,
    // ein unzugewiesenes behält die Kopplungs-Seite — mit Hinweis. Das
    // Lebenszeichen des Geräts ist oben schon gestempelt.
    if lage == Lage::Gesperrt {
        if target.is_some() {
            return host_weg_antwort();
        }
        let mut state = unassigned_state(&q.device);
        state.host_offline = true;
        state.command = command;
        return monitor_state_response(&headers, state);
    }
    let ist_tafel = matches!(target, Some(relay_proto::MonitorTarget::CourtTafel { .. }));
    // Darstellung aus der Zuweisung (ADR 0068) — Tafel und Nicht-Feld-Ziele
    // liefern Standard, ein unbekannter Stil ebenso.
    let stil = target
        .as_ref()
        .map(relay_proto::MonitorTarget::stil)
        .unwrap_or_default();
    let mut state = match target {
        Some(relay_proto::MonitorTarget::Court { court_id, .. })
        | Some(relay_proto::MonitorTarget::CourtTafel { court_id }) => {
            let mut s = build_monitor_state(namespace, court_id);
            // Zähltafel (ADR 0055): Feld-Stand + Umleitung auf die Tafel-Seite,
            // die der Relay seit dieser Version ausliefert.
            if ist_tafel {
                s.redirect_to = Some(format!("/court/{court_id}/tafel"));
            }
            s.stil = stil;
            s
        }
        // Nur auf Ziele umleiten, die der Relay auch WIRKLICH ausliefert —
        // Court-Übersicht, „In Vorbereitung", „Werbung" (Rotation) und die
        // Kombi (eigener Arm, eigener Pfad). Die
        // Zähltafel wird ebenfalls serviert — sie läuft aber über den
        // Court-Arm, weil sie den Feld-Stand braucht. Würden wir pauschal
        // `redirect_path()` nehmen, landete ein Sieger-Monitor (oder
        // Werbe-Einzelbild, das dateinamenbasiert ist und der Relay per Index
        // nicht auflöst) im Cloud auf einer 404-Seite ohne JS und damit ohne
        // Selbstheilung (schlimmer als die Kopplungs-Seite, die weiterpollt).
        Some(
            t @ (relay_proto::MonitorTarget::InfoPreparation
            | relay_proto::MonitorTarget::InfoBegegnung
            | relay_proto::MonitorTarget::InfoBegegnungNr { .. }
            | relay_proto::MonitorTarget::InfoBegegnungen { .. }
            | relay_proto::MonitorTarget::InfoSpieltag
            | relay_proto::MonitorTarget::AdRotation
            | relay_proto::MonitorTarget::InfoOverview { .. }),
        ) => {
            let mut s = unassigned_state(&q.device);
            s.unassigned = false;
            s.redirect_to = t.redirect_path();
            s
        }
        // Kombi: dieselbe Seite wie im LAN, aber unter `/info/combo`
        // (Begründung an `COMBO_HTML`).
        Some(t @ relay_proto::MonitorTarget::CourtCombo { .. }) => {
            let mut s = unassigned_state(&q.device);
            s.unassigned = false;
            s.redirect_to = t.redirect_path().map(|p| format!("/info{p}"));
            s
        }
        Some(_) | None => unassigned_state(&q.device),
    };
    state.command = command;
    state.device_code = device_code(&q.device);
    monitor_state_response(&headers, state)
}

/// Nimmt die Geräte-Steuerdaten (Feld-Zuweisungen + Fernbefehle) vom
/// bts-light-Host entgegen. Nur erlaubt, solange der Host verbunden ist.
///
/// Wie alle Namespace-Routen bewusst ohne eigenes Auth-Token: der
/// 128-Bit-UUID-Namespace ist das Zugangsmerkmal. Worst Case ist ein
/// erzwungenes „Neu laden"/„Identifizieren" eines bekannten Turniers –
/// die Befehle sind ein geschlossenes Enum, kein Code.
async fn monitor_control_upload(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Json(control): Json<MonitorControl>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace");
    }
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(&ns) else {
        return (StatusCode::NOT_FOUND, "bts-light ist nicht verbunden.");
    };
    // Wie beim Bilder-Upload: Steuerung nur von einem Turnier mit
    // verbundenem Turnier-PC.
    if namespace.host.is_none() {
        return (StatusCode::CONFLICT, "bts-light ist nicht verbunden.");
    }
    // Fachlicher Deckel: 128 Geräte sind die Obergrenze der Geräteliste —
    // 256 Einträge je Karte und 64 Zeichen je Kennung sind reichlich. Erst
    // NACH der Namespace-Prüfung: Die Warnung soll sich nicht für erfundene
    // Namespaces auslösen lassen.
    let schluessel_ok = |k: &String| k.chars().count() <= MAX_CONTROL_SCHLUESSEL;
    if control.assignments.len() > MAX_CONTROL_EINTRAEGE
        || control.targets.len() > MAX_CONTROL_EINTRAEGE
        || control.commands.len() > MAX_CONTROL_EINTRAEGE
        || control.combo_vertical.len() > MAX_CONTROL_EINTRAEGE
        || !control.assignments.keys().all(schluessel_ok)
        || !control.targets.keys().all(schluessel_ok)
        || !control.commands.keys().all(schluessel_ok)
        || !control.combo_vertical.keys().all(schluessel_ok)
    {
        tracing::warn!(
            "Namespace '{kennung}': Monitor-Steuerung über dem Deckel — abgelehnt",
            kennung = kurz(&ns)
        );
        return (StatusCode::PAYLOAD_TOO_LARGE, "Monitor-Steuerung zu groß.");
    }
    namespace.monitor_control = control;
    (StatusCode::OK, "ok")
}

/// Liefert dem bts-light-Host die Liste der gemeldeten Monitor-Geräte.
async fn monitor_devices_list(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let map = broker.namespaces.lock().await;
    let devices: Vec<MonitorDeviceInfo> = match map.get(&ns) {
        Some(n) => {
            // Volle Ziele bevorzugen (Court, Info, Werbung, Kombi), damit die
            // Geräteliste im Tool das echte Ziel zeigt. Ein alter Host ohne
            // `targets` liefert nur `assignments` (CourtID) → als Court-Ziel
            // nachbilden, für die übrigen Geräte greift der `targets`-Eintrag.
            let mut assignments: std::collections::HashMap<String, relay_proto::MonitorTarget> = n
                .monitor_control
                .assignments
                .iter()
                .map(|(k, &v)| (k.clone(), relay_proto::MonitorTarget::court(v)))
                .collect();
            for (k, t) in &n.monitor_control.targets {
                assignments.insert(k.clone(), t.clone());
            }
            let mut liste = relay_proto::build_device_list(
                &assignments,
                &n.court_labels,
                &n.monitor_seen,
                now_ms(),
            );
            for d in &mut liste {
                d.combo_vertical = n.monitor_control.combo_vertical.get(&d.id).copied();
            }
            liste
        }
        None => Vec::new(),
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(devices)).into_response()
}

/// Query für den Ansage-Status der fernen Halle.
#[derive(serde::Deserialize)]
struct AnnounceStateQuery {
    #[serde(default)]
    hall: String,
    #[serde(default)]
    since: u64,
    /// Optionale Slave-ID – wenn gesetzt, registriert der Poll die Präsenz des
    /// Slaves (für die „ferne Halle online?"-Anzeige am Master).
    #[serde(default)]
    slave: String,
    /// Cursor der Ansage-Aufträge (Spec `ansage-ferne-halle`). Fehlt er
    /// (älterer Slave), gibt es keine Aufträge.
    #[serde(default)]
    jobs_since: Option<u64>,
    /// `1` = dieser Slave spricht Aufträge (Ansagen eingeschaltet) und zählt
    /// am Master als Ansage-Gerät seiner Halle.
    #[serde(default)]
    ansage: u8,
}

/// Liefert dem Cloud-Ansage-Slave die hallengefilterten Court-Matches (für die
/// Auto-Feld-Ansage) + neue Freitext-Ansagen (`id > since`). Leerer `hall` =
/// keine Hallen-Einschränkung. Registriert nebenbei die Slave-Präsenz.
async fn announce_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<AnnounceStateQuery>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let mut map = broker.namespaces.lock().await;
    let state = match map.get_mut(&ns) {
        Some(n) => {
            // Präsenz des Slaves merken (rein informativ; Cap gegen Wildwuchs).
            if !q.slave.is_empty() {
                let id: String = q.slave.chars().take(64).collect();
                let hall: String = q.hall.chars().take(128).collect();
                let now = now_ms();
                // Veraltete Slaves (> 60 s ungesehen) entfernen → Slots werden
                // frei, der Cap blockiert keine echten Slaves nach Altlasten.
                n.slaves
                    .retain(|_, (_, last, _)| now.saturating_sub(*last) < 60_000);
                if n.slaves.len() < 64 || n.slaves.contains_key(&id) {
                    n.slaves.insert(id, (hall, now, q.ansage == 1));
                }
            }
            // Ohne Turnier-PC SOFORT 503, ohne Karenz: Ein 200 ohne
            // Sprachdienst-Schlüssel läse der Ansage-Slave als „der
            // Turnier-PC hat den Dienst abgeschaltet" und verwürfe seine
            // geerbte Stimme; einen Fehler übergeht er.
            if n.host.is_none() {
                return host_weg_antwort();
            }
            let courts: Vec<relay_proto::AnnounceCourt> = n
                .court_matches
                .iter()
                .filter(|(cid, _)| {
                    // Dieselbe Hallenregel wie bei den Ansage-Aufträgen
                    // (`halle_passt`): Sonst zählte ein Slave mit „halle 2"
                    // als Zuhörer, bekäme die Aufträge, fände aber die Felder
                    // nicht und schwiege (Review 27.12.2026).
                    let h = n.court_hall.get(cid).map(String::as_str).unwrap_or("");
                    relay_proto::halle_passt(h, &q.hall)
                })
                .map(|(cid, m)| relay_proto::AnnounceCourt {
                    court_id: *cid,
                    label: n.court_labels.get(cid).cloned().unwrap_or_default(),
                    match_brief: Some(m.clone()),
                })
                .collect();
            let freetext: Vec<relay_proto::FreetextItem> = n
                .freetext
                .iter()
                .filter(|f| {
                    f.id > q.since && (f.hall.is_empty() || q.hall.is_empty() || f.hall == q.hall)
                })
                .cloned()
                .collect();
            // Aufgerufene Spiele der Halle (Slave-Spielübersicht + Nachruf,
            // Cluster C Stufe 2) — gleiche Hallenfilter-Regel wie bei courts.
            let prepared: Vec<relay_proto::PreparedMatch> = n
                .prepared
                .iter()
                .filter(|p| relay_proto::halle_passt(&p.hall, &q.hall))
                .cloned()
                .collect();
            // Ansage-Aufträge nur für Slaves, die danach fragen (ab Spec
            // `ansage-ferne-halle`) — ein älterer Slave kennt das Feld nicht.
            let jobs = q
                .jobs_since
                .map(|since| n.ansage_auftraege_fuer(&q.hall, since, now_ms()))
                .unwrap_or_default();
            relay_proto::AnnounceState {
                courts,
                freetext,
                prepared,
                jobs,
                // Geerbte Azure-Config (ADR 0003) — gleiche Vertrauensstufe
                // wie der übrige Namespace-Inhalt (Bearer = install_id).
                azure_tts: n.azure_tts.clone(),
            }
        }
        None => return host_weg_antwort(),
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(state)).into_response()
}

/// Stellt einen kurzlebigen Telefon-Kopplungscode für den Namespace aus
/// (ADR 0004). Nur für Namespaces mit **verbundenem Host** — sonst könnte
/// jeder beliebige (noch unbenutzte) Namespaces mit Codes belegen. Genau
/// ein aktiver Code je Namespace: ein neuer ersetzt den alten.
async fn pairing_code_create(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let host_connected = broker
        .namespaces
        .lock()
        .await
        .get(&ns)
        .is_some_and(|n| n.host.is_some());
    if !host_connected {
        return (
            StatusCode::CONFLICT,
            "Kein verbundener Host für diesen Namespace",
        )
            .into_response();
    }
    let now = now_ms();
    let mut pairings = broker.pairings.lock().await;
    // Abgelaufene Codes und den bisherigen Code dieses Namespace räumen.
    pairings.retain(|_, e| e.expires_ms > now && e.namespace != ns);
    let code = loop {
        match gen_pairing_code() {
            Ok(c) if !pairings.contains_key(&c) => break c,
            Ok(_) => continue, // Kollision (praktisch nie) → neu würfeln
            Err(e) => {
                tracing::warn!("Pairing-Code-Erzeugung fehlgeschlagen: {e}");
                return (StatusCode::INTERNAL_SERVER_ERROR, "Zufall nicht verfügbar")
                    .into_response();
            }
        }
    };
    pairings.insert(
        code.clone(),
        PairingEntry {
            namespace: ns,
            expires_ms: now + PAIRING_TTL_MS,
        },
    );
    Json(relay_proto::PairingCode {
        code,
        expires_in_s: PAIRING_TTL_MS / 1000,
    })
    .into_response()
}

/// Löst einen Telefon-Kopplungscode zum vollen Namespace auf (ADR 0004).
/// Fehlversuchs-Limit VOR dem Lookup: Ist das Fenster ausgeschöpft, wird
/// auch ein zufällig richtiger Code nicht mehr beantwortet (429) — sonst
/// wäre das Limit fürs Durchprobieren wirkungslos.
async fn pairing_resolve(
    State(broker): State<Broker>,
    Path(code): Path<String>,
) -> impl IntoResponse {
    if !valid_pairing_code(&code) {
        return (StatusCode::NOT_FOUND, "Ungültiger Code").into_response();
    }
    let now = now_ms();
    {
        // JEDEN Versuch atomar in EINEM Lock zählen (auch erfolgreiche):
        // Prüfen und Erhöhen getrennt wäre ein TOCTOU-Fenster, in dem
        // parallele Requests das Limit überschießen (Review-Befund).
        // Legitime Kopplungen liegen um Größenordnungen unter dem Limit.
        let mut fails = broker.pair_fails.lock().await;
        if now.saturating_sub(fails.0) > PAIR_FAIL_WINDOW_MS {
            *fails = (now, 0);
        }
        fails.1 += 1;
        if fails.1 > PAIR_FAIL_LIMIT {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Fehlversuche – kurz warten",
            )
                .into_response();
        }
    }
    {
        let mut pairings = broker.pairings.lock().await;
        pairings.retain(|_, e| e.expires_ms > now);
        if let Some(e) = pairings.get(&code) {
            return Json(relay_proto::PairingResolved {
                namespace: e.namespace.clone(),
            })
            .into_response();
        }
    }
    (StatusCode::NOT_FOUND, "Code unbekannt oder abgelaufen").into_response()
}

/// Slaves gelten als online, wenn ihr letzter Poll < 12 s her ist (4 verpasste
/// 3-s-Polls Toleranz).
const SLAVE_ONLINE_MS: u64 = 12_000;

/// Liefert dem Master die bekannten Cloud-Ansage-Slaves seines Namespaces samt
/// Online-Status – für die „ferne Halle online?"-Anzeige in der Kopfzeile.
async fn slaves_list(State(broker): State<Broker>, Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let now = now_ms();
    let map = broker.namespaces.lock().await;
    let slaves: Vec<relay_proto::SlaveInfo> = match map.get(&ns) {
        Some(n) => n
            .slaves
            .iter()
            .map(|(id, (hall, last, ansage))| relay_proto::SlaveInfo {
                id: id.clone(),
                hall: hall.clone(),
                online: now.saturating_sub(*last) < SLAVE_ONLINE_MS,
                last_seen_ms: *last,
                ansage: *ansage,
            })
            .collect(),
        None => Vec::new(),
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(slaves)).into_response()
}

/// Leerer Monitor-Zustand (kein Match, keine Werbung) – Leerlauf-Anzeige.
fn empty_monitor_state(court_id: i64, court_label: String) -> MonitorState {
    MonitorState {
        court_id,
        court_label,
        hall_color: None,
        // Leerlauf ohne Namespace-Kontext: keine Ordnung bekannt (Spec
        // monitor-livestand-push, S4). Die Anzeige behandelt 0 wie vor der
        // Etappe.
        seq: 0,
        tournament_name: String::new(),
        match_info: None,
        court_state: None,
        config: MonitorConfig::default(),
        ads: Vec::new(),
        ad_styles: Vec::new(),
        command: None,
        device_code: String::new(),
        unassigned: false,
        host_offline: false,
        redirect_to: None,
        server_now_ms: now_ms(),
        // Aufruf-Timer am Monitor: im Cloud-Pfad noch nicht durchgereicht
        // (Host→Relay-Push fehlt) → Default (aus). LAN-Pfad zeigt ihn bereits.
        on_court_since_ms: None,
        call_timer: relay_proto::CallTimerView::default(),
        stil: relay_proto::MonitorStil::Standard,
        turnier_timer: None,
    }
}

/// Zustand für ein noch keinem Feld zugewiesenes Gerät (Kopplungs-Seite).
fn unassigned_state(device_id: &str) -> MonitorState {
    MonitorState {
        unassigned: true,
        host_offline: false,
        device_code: device_code(device_id),
        ..empty_monitor_state(0, String::new())
    }
}

/// Baut den Monitor-Anzeige-Zustand aus dem gespeicherten Namespace-Stand
/// (für ein Feld per CourtID).
fn build_monitor_state(namespace: &Namespace, court_id: i64) -> MonitorState {
    // Ohne Host-Upload gilt der Default: Nation an, Verein aus (ADR 0070).
    let config = namespace
        .monitor
        .as_ref()
        .map(|m| m.config.clone())
        .unwrap_or_default();
    build_monitor_state_mit(namespace, court_id, config)
}

/// Derselbe Zustand für die Stream-Einblendung (`?zweck=stream`): Nation und
/// Verein folgen den eigenen Stream-Schaltern statt den Monitor-Plätzen.
fn build_stream_state(namespace: &Namespace, court_id: i64) -> MonitorState {
    let mut config = namespace
        .monitor
        .as_ref()
        .map(|m| m.config.clone())
        .unwrap_or_default();
    config.show_nations = config.stream_nations;
    config.show_clubs = config.stream_clubs;
    build_monitor_state_mit(namespace, court_id, config)
}

fn build_monitor_state_mit(
    namespace: &Namespace,
    court_id: i64,
    config: relay_proto::MonitorConfig,
) -> MonitorState {
    let monitor = namespace.monitor.as_ref();
    let match_info = namespace
        .court_matches
        .get(&court_id)
        .map(|mb| MonitorMatch {
            match_id: mb.match_id,
            discipline: mb.discipline.clone(),
            class_label: mb.class_label.clone(),
            event_label: mb.event_label.clone(),
            match_number: mb.match_number,
            team1: mb
                .team_a
                .iter()
                .map(|p| monitor_player(p, &config))
                .collect(),
            team2: mb
                .team_b
                .iter()
                .map(|p| monitor_player(p, &config))
                .collect(),
            sets: namespace
                .court_scores
                .get(&court_id)
                .cloned()
                .unwrap_or_default(),
            team1_seed: mb.seed_a.clone(),
            team2_seed: mb.seed_b.clone(),
        });
    MonitorState {
        court_id,
        // Ordnung für die Anzeige (Spec monitor-livestand-push, S4) —
        // dieselbe Zahl, die der Nudge dieses Felds trägt. **Prozesslokal:**
        // Der Relay zählt eigenständig, seine Zahlen sind mit denen des
        // Hosts nicht vergleichbar (ADR 0035). Das ist unkritisch, weil eine
        // Anzeige immer nur mit einer der beiden Gegenstellen spricht.
        seq: namespace.monitor_seq.get(&court_id).copied().unwrap_or(0),
        court_label: namespace
            .court_labels
            .get(&court_id)
            .cloned()
            .unwrap_or_default(),
        // Hallen-Farbe aus der gepushten Feld-Liste (Spec hallen-farben) —
        // alte Hosts liefern das Feld nicht, dann bleibt es farblos.
        hall_color: namespace
            .courts
            .iter()
            .find(|c| c.id == court_id)
            .and_then(|c| c.hall_color.clone()),
        tournament_name: monitor
            .map(|m| m.tournament_name.clone())
            .unwrap_or_default(),
        match_info,
        court_state: namespace.anzeige_stand(court_id),
        config,
        ads: monitor
            .map(|m| (0..m.ads.len()).map(|i| i.to_string()).collect())
            .unwrap_or_default(),
        // Index-parallel zu `ads` — dieselbe Reihenfolge, dieselbe Länge.
        ad_styles: monitor
            .map(|m| m.ads.iter().map(|a| a.style.clone()).collect())
            .unwrap_or_default(),
        command: None,
        device_code: String::new(),
        unassigned: false,
        host_offline: false,
        redirect_to: None,
        server_now_ms: now_ms(),
        // 1.-Aufruf-Zeitpunkt (relay-seitig gestempelt) + Aufruf-Timer-Schwellen
        // aus dem Host-Upload → der Cloud-Monitor zeigt dieselbe Aufruf-Uhr.
        on_court_since_ms: namespace.court_on_court_since.get(&court_id).copied(),
        call_timer: monitor.map(|m| m.call_timer.clone()).unwrap_or_default(),
        // Den Stil setzt nur der Geräte-Arm (ADR 0068).
        stil: relay_proto::MonitorStil::Standard,
        turnier_timer: namespace.turnier_timer.clone(),
    }
}

/// Ein Spieler für die Anzeige. Nation und Verein werden **hier** nach den
/// Schaltern des Hosts gefiltert (ADR 0070): Der Verein liegt im
/// `PlayerBrief` ungefiltert vor (die Tablets brauchen ihn), eine Anzeige
/// bekommt ihn nur bei eingeschaltetem Schalter.
fn monitor_player(p: &PlayerBrief, config: &relay_proto::MonitorConfig) -> MonitorPlayer {
    MonitorPlayer {
        name: p.name.clone(),
        // `PlayerBrief` führt nur den kombinierten Namen – Vor-/Nachname
        // bleiben leer, der Court-Monitor zerlegt dann `name` selbst.
        given: String::new(),
        family: String::new(),
        nationality: if config.show_nations {
            p.nationality.clone()
        } else {
            None
        },
        club: if config.show_clubs {
            p.club.clone().filter(|c| !c.trim().is_empty())
        } else {
            None
        },
    }
}

/// Schlägt eine gebündelte Flaggen-Datei nach.
///
/// Pure Funktion, von **beiden** Flaggen-Routen genutzt (mit und ohne
/// Namespace). Der Dateiname kommt aus dem Anfrage-Pfad und darf das
/// Bündel nie verlassen — deshalb die Traversal-Abwehr hier, nicht in den
/// Routen.
fn flag_lookup(file: &str) -> Option<&'static [u8]> {
    if file.is_empty() || file.contains(['/', '\\']) || file.contains("..") {
        return None;
    }
    FLAGS.get_file(file).map(|f| f.contents())
}

/// Antwortform der Flaggen-Routen aus dem Nachschlage-Ergebnis.
fn flag_response(inhalt: Option<&'static [u8]>) -> axum::response::Response {
    match inhalt {
        Some(svg) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            svg,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Flagge nicht gefunden").into_response(),
    }
}

/// Liefert eine gebündelte SVG-Länderflagge (`/{ns}/flags/GER.svg`).
async fn flag_route(Path((ns, file)): Path<(String, String)>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    flag_response(flag_lookup(&file))
}

/// Liefert eine Länderflagge **ohne** Namespace (`/flags/GER.svg`).
///
/// Für die Turnierleitungs-Seite: Sie läuft bewusst ohne Namespace in der
/// Adresse (ADR 0012) und leitet die Flaggen-Basis aus ihrem eigenen Pfad
/// ab — `/bts-relay/tl` → `/bts-relay/flags/`. Ohne diese Route lief dort
/// jede Flagge in ein 404, die Seite zeigte nur Kürzel, und der
/// `onerror`-Tausch ließ die Listen bei jedem Poll-Neuaufbau sichtbar
/// springen. Die Flaggen sind statische Länder-SVGs ohne Turnierbezug —
/// ein Namespace hätte hier nichts abzusichern.
async fn flag_route_global(Path(file): Path<String>) -> impl IntoResponse {
    flag_response(flag_lookup(&file))
}

/// Liefert ein hochgeladenes Werbebild eines Namespace (per Index).
///
/// Mit Marke und Cache-Frist ([`AD_CACHE_CONTROL`]). Vorher stand hier
/// `no-store`: Weil die Anzeigen ihr Bild im Sekundentakt wechseln, zog
/// jeder TV dabei jedes Mal das ganze Bild erneut über die Internetleitung
/// (Analyse 18.08.2026).
async fn ad_image(
    State(broker): State<Broker>,
    Path((ns, idx)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let Ok(i) = idx.parse::<usize>() else {
        return (StatusCode::NOT_FOUND, "Nicht gefunden").into_response();
    };
    // Die Bytes werden unter dem Lock herauskopiert — ein mehrere MB
    // großes memcpy am globalen Namespace-Mutex. Kennt der Abrufer die
    // Marke schon, bleibt genau das aus, und der Lock ist nach einem
    // String-Vergleich wieder frei.
    let ad = {
        let map = broker.namespaces.lock().await;
        let Some(ad) = map
            .get(&ns)
            .and_then(|n| n.monitor.as_ref())
            .and_then(|m| m.ads.get(i))
        else {
            return (StatusCode::NOT_FOUND, "Werbebild nicht gefunden").into_response();
        };
        let bytes = (!marke_passt(&headers, &ad.etag)).then(|| ad.bytes.clone());
        (ad.content_type.clone(), ad.etag.clone(), bytes)
    };
    bild_antwort(ad.0, ad.1, ad.2, AD_CACHE_CONTROL)
}

/// Baut die Antwort einer Bild-Route: `304` ohne Bytes, sonst das Bild —
/// beides mit Marke und Cache-Frist.
fn bild_antwort(
    content_type: String,
    etag: String,
    bytes: Option<Vec<u8>>,
    cache_control: &'static str,
) -> axum::response::Response {
    match bytes {
        Some(bytes) => (
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, cache_control.to_string()),
                (header::ETAG, etag),
            ],
            bytes,
        )
            .into_response(),
        None => (
            StatusCode::NOT_MODIFIED,
            [
                (header::CACHE_CONTROL, cache_control.to_string()),
                (header::ETAG, etag),
            ],
        )
            .into_response(),
    }
}

/// Größte Länge eines Vereinsnamens in der Logo-Weiterleitung (Zeichen).
const CLUB_LOGO_NAME_MAX: usize = 120;

#[derive(Debug, Deserialize)]
struct ClubLogoQuery {
    #[serde(default)]
    name: String,
    /// Vereins-ID in badhub (ADR 0109). Ist sie angegeben, zählt nur sie.
    #[serde(default)]
    id: Option<String>,
}

/// Wohin `/{ns}/info/club-logo?name=…` weiterleitet — `None` bei leerem Namen.
///
/// **Relativ** auf den badhub-Resolver (badhub #402): Der Relay läuft unter
/// derselben Herkunft wie badhub (`/bts-relay/` hinter nginx), also landet
/// die Anfrage am Resolver desselben Systems — im Testsystem am Testsystem.
/// Fester Pfad, der Name nur als kodierter Query-Wert → kein offener Redirect.
fn club_logo_ziel(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(CLUB_LOGO_NAME_MAX).collect();
    if name.is_empty() {
        return None;
    }
    Some(format!(
        "/api/v1/club-logo?name={}",
        relay_proto::url_encode(&name)
    ))
}

/// Wohin `/{ns}/info/club-logo?id=…` weiterleitet (ADR 0109) — `None`, wenn
/// die ID keine positive Zahl ist. Die ID wird als Zahl gelesen und neu
/// geschrieben: Aus der Anfrage gelangt kein Zeichen in die Zieladresse.
fn club_logo_ziel_id(id: &str) -> Option<String> {
    let n: u32 = id.trim().parse().ok()?;
    (n > 0).then(|| format!("/api/v1/club-logo?id={n}"))
}

/// Vereinslogo für die Anzeigen (ADR 0070): dieselbe Adresse wie im LAN
/// (`info/club-logo?name=` bzw. `?id=`), damit die Seiten LAN und Cloud
/// nicht unterscheiden müssen.
async fn club_logo(Path(ns): Path<String>, Query(q): Query<ClubLogoQuery>) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    // Eine angegebene, aber ungültige ID fällt NICHT auf den Namen zurück.
    let ziel = match q.id.as_deref() {
        Some(id) => club_logo_ziel_id(id),
        None => club_logo_ziel(&q.name),
    };
    match ziel {
        Some(ziel) => (
            StatusCode::FOUND,
            [
                (header::LOCATION, ziel),
                (header::CACHE_CONTROL, "public, max-age=3600".to_string()),
            ],
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "Kein Verein").into_response(),
    }
}

/// Liefert das hochgeladene **Turnierlogo** eines Namespace (Sponsor-Leiste im
/// Cloud-Modus). Kein Logo → 404, damit die Seite per `onerror` sauber
/// degradiert. Gegenstück zum LAN-`/info/logo`; die Cloud-Anzeigeseiten rufen
/// beide über denselben relativen Pfad ab.
async fn tournament_logo(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let logo = {
        let map = broker.namespaces.lock().await;
        map.get(&ns)
            .and_then(|n| n.monitor.as_ref())
            .and_then(|m| m.logo.as_ref())
            .map(|l| {
                let bytes = (!marke_passt(&headers, &l.etag)).then(|| l.bytes.clone());
                (l.content_type.clone(), l.etag.clone(), bytes)
            })
    };
    match logo {
        // Das Logo hängt in der Kopfleiste jeder Anzeigeseite — mit Marke
        // bestätigt der Relay es nach Ablauf der Frist mit ~200 Byte.
        Some((content_type, etag, bytes)) => {
            bild_antwort(content_type, etag, bytes, LOGO_CACHE_CONTROL)
        }
        None => (
            [(header::CACHE_CONTROL, "public, max-age=60".to_string())],
            StatusCode::NOT_FOUND,
        )
            .into_response(),
    }
}

/// Zustand für die Sponsor-Leiste der Cloud-Anzeigeseiten: welche Werbebild-
/// **Indizes** in die Leiste gehören (`barAds`) und ob ein Logo vorliegt
/// (`hasLogo`). Gegenstück zum LAN-`/info/ad/state` (dort Dateinamen, hier
/// Indizes – genau wie `MonitorState.ads`). `intervalS` für die Vollständigkeit.
async fn ad_bar_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<ZweckQuery>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    // Die Stream-Werbung fragt mit `?zweck=stream` (ADR 0092): Für sie heißt
    // „200 mit leerer Liste" *Ebene leeren*. Weiß der Relay nichts — nach
    // einem Neustart (jeder Merge deployt!), nach der Daten-Frist oder
    // solange der Turnier-PC fehlt —, darf er deshalb nicht „leer" sagen,
    // sondern 503: Die Seite lässt dann die zuletzt gezeigten Sponsoren
    // stehen. Alle anderen Abrufer (Werbe-Seite, Sponsor-Leiste) bekommen
    // unverändert 200.
    let fuer_stream = q.zweck.as_deref() == Some("stream");
    let (ads, bar_ads, stream_ads, stream_ver, has_logo, interval_s, ad_styles) = {
        let map = broker.namespaces.lock().await;
        if fuer_stream {
            if let Some(antwort) = sperre(
                anzeige_lage(map.get(&ns), now_ms(), broker.start_ms),
                &headers,
            ) {
                return antwort;
            }
        }
        let n = map.get(&ns);
        match n.and_then(|n| n.monitor.as_ref()) {
            // Ohne Host und ohne Bilder: Das Budget hat die Bilder eines
            // verwaisten Turniers freigegeben (`hostlose_bilder_freigeben`),
            // auch noch innerhalb der Karenz. Für den Stream ist das „keine
            // Daten", nicht „keine Auswahl".
            Some(m) if fuer_stream && n.is_some_and(|n| n.host.is_none()) && m.ads.is_empty() => {
                return keine_daten_antwort();
            }
            Some(m) => {
                // Cloud adressiert die Werbebilder per Index (`/{ns}/ads/0`);
                // `ads` ist die volle Rotationsliste (für ad.html), `barAds`
                // nur die als „in Leiste" markierten (für die Sponsor-Leiste),
                // `streamAds` die für den Stream freigegebenen.
                let all: Vec<String> = (0..m.ads.len()).map(|i| i.to_string()).collect();
                let indizes = |f: fn(&AdImage) -> bool| -> Vec<String> {
                    m.ads
                        .iter()
                        .enumerate()
                        .filter(|(_, a)| f(a))
                        .map(|(i, _)| i.to_string())
                        .collect()
                };
                let bar = indizes(|a| a.in_bar);
                let stream = indizes(|a| a.in_stream);
                // Inhaltsmarke je Stream-Bild als Cache-Brecher: Rücken nach
                // einem Löschen die Indizes nach, bekäme OBS sonst bis zu
                // `max-age` lang das falsche Motiv aus dem Cache.
                let ver: Vec<String> = m
                    .ads
                    .iter()
                    .filter(|a| a.in_stream)
                    .map(|a| a.etag.trim_matches('"').to_string())
                    .collect();
                // Anzeige-Stil index-parallel zu `ads` — der Relay reicht
                // durch, was der Host geschickt hat (ADR 0041).
                let stile: Vec<relay_proto::AdStyleWire> =
                    m.ads.iter().map(|a| a.style.clone()).collect();
                (
                    all,
                    bar,
                    stream,
                    ver,
                    m.logo.is_some(),
                    m.config.ad_interval_s.max(1),
                    stile,
                )
            }
            None if fuer_stream => return keine_daten_antwort(),
            None => (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                false,
                1,
                Vec::new(),
            ),
        }
    };
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({
            "ads": ads,
            "barAds": bar_ads,
            "streamAds": stream_ads,
            "streamVer": stream_ver,
            "hasLogo": has_logo,
            "intervalS": interval_s,
            "adStyles": ad_styles,
        })),
    )
        .into_response()
}

/// „Der Relay kennt die Werbebilder (noch) nicht" — für die Stream-Werbung,
/// die daraufhin die zuletzt gezeigten Bilder stehen lässt (ADR 0092). Der
/// Grund steht im Rumpf wie bei [`host_weg_antwort`].
fn keine_daten_antwort() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::RETRY_AFTER, "20"),
            (header::CONTENT_TYPE, "application/json"),
        ],
        r#"{"grund":"keine_daten"}"#,
    )
        .into_response()
}

/// Die Vollbild-Werbe-Anzeige (Rotation) im Cloud-Modus (HTML). Dieselbe Datei
/// wie im LAN; sie leitet ihren Basis-Pfad aus der eigenen URL ab, läuft also
/// unter `/{ns}/info/ad`.
async fn ad_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(AD_HTML)).into_response()
}

/// Die Court-Übersicht im Cloud-Modus (HTML). Dieselbe Datei wie im LAN; sie
/// holt ihre Daten über `<BASE>health`, hier `/{ns}/health`.
async fn overview_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(OVERVIEW_HTML)).into_response()
}

/// Die Kombi-Anzeige im Cloud-Modus (HTML). Dieselbe Datei wie im LAN; sie
/// holt ihre Daten unter `<eigener Pfad>/state`.
async fn combo_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(COMBO_HTML)).into_response()
}

/// Query der Kombi-Anzeige: `courts=1,2,3`.
#[derive(serde::Deserialize)]
struct ComboQuery {
    #[serde(default)]
    courts: String,
    #[serde(default)]
    device: Option<String>,
}

/// Rückfall für einen Turnier-PC bis v0.9.498, der die Kombi-Ausrichtung noch
/// nicht mitschickt: eine Geräte-ID je Zeile = Felder nebeneinander. Kann mit
/// dem letzten solchen Turnier-PC entfallen.
const KOMBI_NEBENEINANDER_DATEI: &str = "/opt/bts-relay/kombi-nebeneinander.txt";

/// Ausrichtung einer Kombi: das Wort des Turnier-PCs; die Liste nur, wenn er
/// zu alt ist, um eines zu schicken.
fn kombi_ausrichtung(control: &MonitorControl, geraet: Option<&str>, liste: &str) -> Option<bool> {
    let geraet = geraet.filter(|g| !g.is_empty())?;
    control.combo_vertical.get(geraet).copied().or_else(|| {
        (!control.fern_auftraege && liste.lines().any(|z| z.trim() == geraet)).then_some(true)
    })
}

/// Höchstens so viele Felder zeigt eine Kombi-Anzeige (wie am LAN-Server).
const MAX_KOMBI_FELDER: usize = 3;

/// Aufschlag aus dem Tablet-Zustand: Team 1/2 und — falls bekannt — der
/// Spieler im Team. Dieselbe Ableitung wie `TabletState::overview` im LAN.
fn aufschlag_aus_stand(v: &serde_json::Value) -> Option<(u8, Option<u64>)> {
    if let Some(s) = v.get("serving").filter(|s| !s.is_null()) {
        let team = if s.get("team")?.as_str()? == "a" {
            1
        } else {
            2
        };
        return Some((team, s.get("index").and_then(|i| i.as_u64())));
    }
    let seite = v.get("servingSide")?.as_str()?;
    let team_a = v.get("teamOnSide")?.get("a")?.as_str()?;
    Some((if seite == team_a { 1 } else { 2 }, None))
}

/// Ein Feld in der Form, die `combo.html` liest (wie `CourtOverview` im LAN).
/// Baut auf dem Stand des Einzelfeld-Monitors auf, damit Namen, Flaggen-
/// Schalter und Satzstand nicht auseinanderlaufen. `None` = Feld unbekannt.
fn kombi_feld(namespace: &Namespace, court_id: i64) -> Option<serde_json::Value> {
    let feld = namespace.courts.iter().find(|c| c.id == court_id)?;
    let s = build_monitor_state(namespace, court_id);
    let stand: Option<serde_json::Value> = s
        .court_state
        .as_deref()
        .and_then(|cs| serde_json::from_str(cs).ok());
    let aufschlag = stand.as_ref().and_then(aufschlag_aus_stand);
    let pause = stand
        .as_ref()
        .and_then(|v| v.get("pause"))
        .filter(|p| !p.is_null());
    let m = s.match_info.as_ref();
    let namen = |t: &[MonitorPlayer]| t.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    let nationen = |t: &[MonitorPlayer]| {
        t.iter()
            .map(|p| p.nationality.clone().unwrap_or_default())
            .collect::<Vec<_>>()
    };
    Some(serde_json::json!({
        "court_id": court_id,
        "court": feld.label,
        "match_id": m.map(|m| m.match_id).unwrap_or(0),
        "match_name": m.map(|m| m.event_label.clone()).unwrap_or_default(),
        "team1": m.map(|m| namen(&m.team1)).unwrap_or_default(),
        "team2": m.map(|m| namen(&m.team2)).unwrap_or_default(),
        "team1_nationalities": m.map(|m| nationen(&m.team1)).unwrap_or_default(),
        "team2_nationalities": m.map(|m| nationen(&m.team2)).unwrap_or_default(),
        "team1_seed": m.and_then(|m| m.team1_seed.clone()),
        "team2_seed": m.and_then(|m| m.team2_seed.clone()),
        "sets": m.map(|m| m.sets.clone()).unwrap_or_default(),
        "serving_team": aufschlag.map(|(t, _)| t),
        "serving_player": aufschlag.and_then(|(_, p)| p),
        "pause": pause,
    }))
}

/// Datenquelle der Kombi-Anzeige im Cloud-Modus: die in `?courts=` genannten
/// Felder in dieser Reihenfolge, ohne Doppelte, höchstens drei. Unbekannte
/// Felder fehlen. `vertical` schickt der Turnier-PC je Gerät mit
/// (ADR 0049); sonst `null` — dann bleibt die Seite bei ihrem Startwert.
async fn combo_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<ComboQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let mut ids: Vec<i64> = Vec::new();
    for id in q.courts.split(',').filter_map(|s| s.trim().parse().ok()) {
        if !ids.contains(&id) {
            ids.push(id);
        }
        if ids.len() >= MAX_KOMBI_FELDER {
            break;
        }
    }
    // Vor dem Schloss: Ein Dateizugriff darf die anderen nicht aufhalten.
    let liste = std::fs::read_to_string(KOMBI_NEBENEINANDER_DATEI).unwrap_or_default();
    let map = broker.namespaces.lock().await;
    let jetzt = now_ms();
    if let Some(antwort) = sperre(anzeige_lage(map.get(&ns), jetzt, broker.start_ms), &headers) {
        return antwort;
    }
    let namespace = map.get(&ns);
    let felder: Vec<serde_json::Value> = namespace
        .map(|n| ids.iter().filter_map(|&id| kombi_feld(n, id)).collect())
        .unwrap_or_default();
    let vertical =
        namespace.and_then(|n| kombi_ausrichtung(&n.monitor_control, q.device.as_deref(), &liste));
    let mut rumpf = serde_json::json!({
        "courts": felder,
        "serverNowMs": jetzt,
        "vertical": vertical,
    });
    if let Some(t) = namespace.and_then(|n| n.turnier_timer.as_ref()) {
        rumpf["turnierTimer"] = serde_json::json!(t);
    }
    drop(map);
    ([(header::CACHE_CONTROL, "no-store")], Json(rumpf)).into_response()
}

/// Query der Cloud-Übersicht: optional ein einzelnes Feld (Spec
/// monitor-livestand-push, S7).
///
/// **Als `String` deklariert, nicht als Zahl.** Sonst beantwortete axum ein
/// `?court=abc` mit 400 — eine andere Antwort als für ein unbekanntes Feld,
/// und damit am Relay ein Fingerzeig darauf, was gültig ist.
#[derive(serde::Deserialize)]
struct OverviewQuery {
    #[serde(default)]
    court: Option<String>,
}

/// Datenquelle der Cloud-Court-Übersicht (`overview.html` pollt `<BASE>health`).
/// Baut je Feld die Anzeige-Form aus dem, was der Host schon zum Relay pusht:
/// Feldliste (`courts`), aktuelles Match (`court_matches`), Satzstand
/// (`court_scores`), 1.-Aufruf-Zeit (`court_on_court_since`) und die
/// Aufruf-Timer-Schwellen. Aufschlag/Verletzung/Turnierleitungs-Ruf stehen im
/// Cloud (noch) nicht zur Verfügung — sie werden konservativ weggelassen; die
/// Seite degradiert sauber (kein Aufschlag-Highlight, keine Badges), der Kern
/// (Feld × Spiel × Satzstand × Aufruf-Uhr) ist vollständig.
async fn overview_health(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<OverviewQuery>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    // Schmaler Abruf je Feld (Spec monitor-livestand-push, S7). Der Selektor
    // wird **vor** dem Namespace-Zugriff aufgelöst und wirkt nur auf die
    // Liste dieses einen Namespace — er kann also nie über dessen Grenze
    // greifen. Nicht-numerische Eingaben führen zu `None`, und `None` ist
    // hier gleichbedeutend mit „kein Feld gefunden": Alles Unbrauchbare gibt
    // dieselbe leere Liste wie eine unbekannte Nummer, sonst ließe sich am
    // Antwortverhalten ablesen, welche Felder es gibt.
    let wunsch: Option<Option<i64>> = q.court.as_deref().map(|s| s.parse::<i64>().ok());
    // Zwischenspeicher der Übersicht (Spec monitor-livestand-push, S9): Trifft
    // er, ist der ganze Projektionsbau unten überflüssig — samt des globalen
    // Schlosses, das er hält. Nur für die **volle** Antwort; der schmale Abruf
    // filtert ohnehin schon vor dem Bau auf ein Feld.
    let mut aus_cache: Option<(String, String, String, String)> = None;
    // Die Revision, aus der wirklich gebaut wurde. `None` heißt: Es gab beim
    // Bau keinen Namespace — dann darf die leere Projektion später auch nicht
    // unter einer inzwischen frischen Revision festgenagelt werden.
    let mut rev_beim_bau: Option<u64> = None;
    // Wann der Zustand **gelesen** wurde. Genau dieser Zeitpunkt gehört später
    // in den Eintrag — nicht der des Ablegens: Sonst gälte er
    // `250 ms + Bauzeit + Wartezeit am zweiten Schloss` lang, und beides
    // wächst mit derselben Last, unter der die Frist gebraucht wird
    // (Review-Fund 20.08.2026, dieselbe Überlegung wie beim Lesen der Uhr).
    let mut gelesen_ms = 0u64;
    // Timer des Turniers (badhub): reist im Umschlag, nicht im Cache — er
    // ändert sich ohne neuen Projektionsbau. Leer ohne Timer.
    let mut timer_umschlag = String::new();
    let (courts, call_timer, seqs, push_fallback_slow) = {
        let mut map = broker.namespaces.lock().await;
        // **Die Uhr erst hinter dem Schloss lesen.** Davor gelesen, fehlte der
        // Frist genau die Wartezeit an der Warteschlange: Wer 300 ms auf das
        // Schloss gewartet hat, hielte einen 500 ms alten Eintrag für frisch —
        // und der Fehler wächst mit der Last, also ausgerechnet dort, wo die
        // Frist gebraucht wird (Sicherheits-Review 20.08.2026).
        let jetzt = now_ms();
        // Die Lage VOR Cache-Blick, Bau und Markenvergleich: Gesperrt gibt
        // es weder 304 noch Cache-Treffer.
        if let Some(antwort) = sperre(anzeige_lage(map.get(&ns), jetzt, broker.start_ms), &headers)
        {
            return antwort;
        }
        if let Some(t) = map.get(&ns).and_then(|n| n.turnier_timer.as_ref()) {
            timer_umschlag = turnier_timer_umschlag(t);
        }
        if wunsch.is_none() {
            if let Some(n) = map.get(&ns) {
                if let Some(c) = &n.overview_cache {
                    if c.rev == n.overview_rev
                        && jetzt.saturating_sub(c.gebaut_ms) < OVERVIEW_CACHE_TTL_MS
                    {
                        aus_cache = Some((
                            c.courts_json.clone(),
                            c.seqs_json.clone(),
                            c.ct_text.clone(),
                            c.etag.clone(),
                        ));
                    }
                }
            }
        }
        if aus_cache.is_some() {
            // Nichts zu rechnen — die Werte unten kommen aus dem Eintrag.
            (
                Vec::new(),
                relay_proto::CallTimerView::default(),
                std::collections::HashMap::new(),
                false,
            )
        } else {
            match map.get_mut(&ns) {
                Some(n) => {
                    // Ordnungszahlen je Feld (Spec monitor-livestand-push, S4).
                    // **Vor** der Feld-Liste gelesen, damit eine Zahl höchstens
                    // älter ist als der Stand, zu dem sie ausgeliefert wird — die
                    // harmlose Richtung. Und **neben** der Liste ausgeliefert,
                    // nicht darin: In der LAN-Antwort hängt die Marke an der
                    // Liste, und steigende Zahlen darin machten die Bestätigung
                    // ohne Nutzdaten wirkungslos. Beide Betriebsarten liefern
                    // deshalb dieselbe Form (Review-Fund 19.08.2026).
                    //
                    // Beim schmalen Abruf (S7) bleibt nur die Zahl des
                    // angefragten Felds übrig: Die der Nachbarfelder sagen einem
                    // Feld-Monitor nichts und wären hier eine Auskunft über die
                    // übrige Halle.
                    //
                    // **Und nur, wenn es das Feld auch wirklich gibt.**
                    // `monitor_seq` und `courts` sind zwei unabhängige Quellen:
                    // Die Zahlen entstehen aus Anstößen und werden nie
                    // aufgeräumt, die Feldliste ersetzt der Host komplett. Für
                    // eine CourtID, die nur noch in `monitor_seq` steht — ein
                    // Nudge vor der ersten Feldliste, oder ein Turnierwechsel im
                    // selben Namespace — käme sonst eine leere Feld-Liste mit
                    // gefüllter Zahlen-Karte zurück, und die wäre der Beweis,
                    // dass es dieses Feld einmal gab (Review-Fund 19.08.2026).
                    let bekannt: std::collections::HashSet<i64> =
                        n.courts.iter().map(|c| c.id).collect();
                    let seqs: std::collections::HashMap<String, u64> = n
                        .monitor_seq
                        .iter()
                        .filter(|(id, _)| bekannt.contains(id))
                        .filter(|(id, _)| wunsch.is_none_or(|w| w == Some(**id)))
                        .map(|(id, s)| (id.to_string(), *s))
                        .collect();
                    let names = |team: &[relay_proto::PlayerBrief]| {
                        team.iter().map(|p| p.name.clone()).collect::<Vec<_>>()
                    };
                    // Nationalitäten parallel zu den Namen (leerer String = unbekannt)
                    // — die Länderflaggen der Übersicht. Nur laut Schalter des
                    // Hosts (ADR 0070; ohne Upload: an). Ist die Liste leer,
                    // blendet overview.html die Flagge stumm aus.
                    let nationen_an = n.monitor.as_ref().is_none_or(|m| m.config.show_nations);
                    let nats = |team: &[relay_proto::PlayerBrief]| {
                        if !nationen_an {
                            return Vec::new();
                        }
                        team.iter()
                            .map(|p| p.nationality.clone().unwrap_or_default())
                            .collect::<Vec<_>>()
                    };
                    let courts: Vec<serde_json::Value> = n
                    .courts
                    .iter()
                    // Schmaler Abruf (S7): höchstens das eine Feld.
                    .filter(|c| wunsch.is_none_or(|w| w == Some(c.id)))
                    .map(|c| {
                        let m = n.court_matches.get(&c.id);
                        // Satzstand als `Vec<SetAb>` → JSON `[{"a":…,"b":…}]`. Die
                        // LAN-`/health` liefert `[[a,b]]`; overview.html `setVal()`
                        // akzeptiert beide Formen, daher unkritisch.
                        let sets = n.court_scores.get(&c.id).cloned().unwrap_or_default();
                        serde_json::json!({
                            "court_id": c.id,
                            "court": c.label,
                            "location": c.hall,
                            // Hallen-Farbe (Spec hallen-farben): gleicher
                            // JSON-Schlüssel wie die LAN-/health-Antwort
                            // (CourtOverview.hall_color) — overview.html
                            // liest beide Wege identisch.
                            "hall_color": c.hall_color,
                            "match_id": m.map(|m| m.match_id).unwrap_or(0),
                            "match_name": m.map(|m| m.event_label.clone()).unwrap_or_default(),
                            "team1": m.map(|m| names(&m.team_a)).unwrap_or_default(),
                            "team2": m.map(|m| names(&m.team_b)).unwrap_or_default(),
                            "team1_nationalities": m.map(|m| nats(&m.team_a)).unwrap_or_default(),
                            "team2_nationalities": m.map(|m| nats(&m.team_b)).unwrap_or_default(),
                            // Setzplatz (ADR 0059): gleicher Schlüssel wie
                            // CourtOverview im LAN; null = ungesetzt.
                            "team1_seed": m.and_then(|m| m.seed_a.clone()),
                            "team2_seed": m.and_then(|m| m.seed_b.clone()),
                            "sets": sets,
                            "on_court_since_ms": n.court_on_court_since.get(&c.id).copied(),
                            // Aufschlag/Verletzung/TL-Ruf hält der Relay nicht → im
                            // Cloud konservativ weggelassen (kein Highlight/Badge).
                            "serving_team": serde_json::Value::Null,
                            "injury": false,
                            "official_call": false,
                        })
                    })
                    .collect();
                    let ct = n
                        .monitor
                        .as_ref()
                        .map(|mo| mo.call_timer.clone())
                        .unwrap_or_default();
                    // Fallback-Schalter aus der hochgeladenen Anzeige-Konfiguration
                    // (Spec monitor-livestand-push, S6).
                    let slow = n
                        .monitor
                        .as_ref()
                        .map(|mo| mo.config.push_fallback_slow)
                        .unwrap_or(false);
                    rev_beim_bau = Some(n.overview_rev);
                    gelesen_ms = jetzt;
                    // Jeder Bau zählt — auch der schmale, der durch dieselbe
                    // Schleife geht. Hier, wo das Schloss ohnehin gehalten
                    // wird: Ein zweites Nehmen nur für einen Zähler träfe
                    // ausgerechnet die Feld-Monitore, für die S7 gebaut wurde.
                    n.overview_builds = n.overview_builds.saturating_add(1);
                    (courts, ct, seqs, slow)
                }
                None => (
                    Vec::new(),
                    relay_proto::CallTimerView::default(),
                    std::collections::HashMap::new(),
                    false,
                ),
            }
        }
    };
    // Der Schalter reist im `callTimer`-Umschlag mit — genau wie in der
    // LAN-Antwort, damit `overview.html` in beiden Betriebsarten an derselben
    // Stelle nachsieht.
    // Bestätigung „nichts Neues" (Spec monitor-livestand-push, S8). Die Marke
    // hängt am **ausgelieferten Inhalt** — Feld-Liste plus Umschlag-Teile, die
    // die Anzeige übernimmt. Bewusst NICHT an den Ordnungszahlen: Sie steigen
    // bei jedem Anstoß, auch bei einem ohne sichtbare Folge, und die Marke
    // wechselte dann jedes Mal. Dieselbe Überlegung wie im LAN, wo `seqs`
    // deshalb neben der Feld-Liste steht und nicht darin.
    //
    // Gemessen am 19.08.2026: 0,61 MB/s gegen 0,01 MB/s im LAN, bei identischem
    // Bild.
    //
    // **Die Bestätigung war zunächst nur auf der Leitung billig, nicht auf der
    // CPU** — der Projektionsbau oben lief auch für sie, samt globalem Schloss
    // über alle Namespaces (Sicherheits-Review 19.08.2026). Seit S9 fängt der
    // Zwischenspeicher oben das ab; hier bleibt nur noch der Miss-Fall.
    let (courts_json, seqs_json, ct_text, etag) = match aus_cache {
        Some(fertig) => fertig,
        None => {
            // Erst hier zusammenbauen: Bei einem Treffer wäre das eine
            // überflüssige Allokation auf genau dem Pfad, den S9 entlasten soll.
            let mut call_timer_json =
                serde_json::to_value(&call_timer).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(obj) = call_timer_json.as_object_mut() {
                obj.insert(
                    "pushFallbackSlow".to_string(),
                    serde_json::Value::Bool(push_fallback_slow),
                );
            }
            let courts_json = serde_json::to_string(&courts).unwrap_or_else(|_| "[]".to_string());
            let seqs_json = serde_json::to_string(&seqs).unwrap_or_else(|_| "{}".to_string());
            let ct_text = call_timer_json.to_string();
            let etag = uebersicht_marke(&courts_json, &ct_text);
            // Ablegen **nur**, solange die Revision noch dieselbe ist, aus der
            // gebaut wurde.
            //
            // Zwischen Bau und Ablage ist das Schloss frei — genau dafür wurde
            // die teure Serialisierung herausgezogen. In diesem Fenster kann
            // ein gezählter Punkt eintreffen: Er schreibt seinen Stand, hebt
            // die Revision und weckt alle Anzeigen. Stempelten wir hier blind
            // die **aktuelle** Revision auf unseren Vor-Punkt-Stand, holten
            // die geweckten Anzeigen genau ihn — und bekämen wegen der
            // inhaltsgleichen Marke sogar „nichts Neues". Der Punkt fehlte
            // dann nicht eine Viertelsekunde, sondern bis zum nächsten Anstoß
            // (Review-Fund 20.08.2026).
            //
            // Lieber ein überflüssiger Bau als ein Eintrag, der einen
            // überholten Stand festhält.
            if wunsch.is_none() {
                let mut map = broker.namespaces.lock().await;
                if let Some(n) = map.get_mut(&ns) {
                    if darf_ablegen(rev_beim_bau, n.overview_rev) {
                        n.overview_cache = Some(OverviewCache {
                            rev: n.overview_rev,
                            gebaut_ms: gelesen_ms,
                            courts_json: courts_json.clone(),
                            seqs_json: seqs_json.clone(),
                            ct_text: ct_text.clone(),
                            etag: etag.clone(),
                        });
                    }
                }
            }
            (courts_json, seqs_json, ct_text, etag)
        }
    };
    // Mit Timer hängt die Marke auch an ihm; ohne bleibt sie wie bisher.
    let etag = if timer_umschlag.is_empty() {
        etag
    } else {
        uebersicht_marke(&courts_json, &format!("{ct_text}{timer_umschlag}"))
    };
    if marke_passt(&headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::ETAG, etag.as_str()),
            ],
        )
            .into_response();
    }
    // Von Hand zusammengesetzt statt über `json!`, damit die eben
    // serialisierte Feld-Liste nicht erneut durch `serde_json` läuft.
    let rumpf = format!(
        "{{\"courts\":{courts_json},\"seqs\":{seqs_json},\"serverNowMs\":{},\"callTimer\":{ct_text}{timer_umschlag}}}",
        now_ms()
    );
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, "application/json"),
            (header::ETAG, etag.as_str()),
        ],
        rumpf,
    )
        .into_response()
}

/// Der Timer des Turniers als Zusatz zum Übersichts-Umschlag
/// (`,"turnierTimer":{…}`) — gleiche Form wie im LAN.
/// Zwei Stände des Turnier-Timers gelten als gleich, wenn sie sich nur im Ende
/// um weniger als [`TIMER_TOLERANZ_MS`] unterscheiden (Umrechnung auf die
/// Relay-Uhr je Frame, siehe `HostFrame::TurnierTimer`).
fn timer_gleich(
    a: Option<&relay_proto::TurnierTimerView>,
    b: Option<&relay_proto::TurnierTimerView>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            let ende = match (a.ends_at_ms, b.ends_at_ms) {
                (None, None) => true,
                (Some(x), Some(y)) => x.abs_diff(y) < TIMER_TOLERANZ_MS,
                _ => false,
            };
            ende && a.minutes == b.minutes
                && a.title == b.title
                && a.paused == b.paused
                && a.rest_s == b.rest_s
        }
        _ => false,
    }
}

/// Toleranz für das umgerechnete Ende des Turnier-Timers.
const TIMER_TOLERANZ_MS: u64 = 1_000;

fn turnier_timer_umschlag(t: &relay_proto::TurnierTimerView) -> String {
    serde_json::to_string(t)
        .map(|j| format!(",\"turnierTimer\":{j}"))
        .unwrap_or_default()
}

/// Darf ein frisch gebauter Stand abgelegt werden (Spec
/// monitor-livestand-push, S9)?
///
/// **Nur, wenn die Revision seit dem Lesen still stand.** Zwischen Bau und
/// Ablage ist das Schloss frei — genau dafür wurde die teure Serialisierung
/// herausgezogen. Trifft dort ein gezählter Punkt ein, wäre der gebaute Stand
/// schon überholt; ihn dann unter der **neuen** Revision abzulegen, hieße:
/// Die vom Anstoß geweckten Anzeigen holen sofort und bekommen genau den
/// Vor-Punkt-Stand — wegen der inhaltsgleichen Marke sogar als „nichts Neues".
/// Der Punkt fehlte nicht eine Viertelsekunde, sondern bis zum nächsten
/// Anstoß.
///
/// `None` heißt „beim Bau gab es den Namespace nicht" — dann darf die leere
/// Projektion erst recht nicht unter einer inzwischen frischen Revision
/// festgenagelt werden.
///
/// Eigene Funktion, weil die Entscheidung im Handler nicht prüfbar war: Der
/// erste Wächter-Test blieb auch gegen die kaputte Fassung grün (Review-Fund
/// 20.08.2026).
fn darf_ablegen(rev_beim_bau: Option<u64>, jetzt_rev: u64) -> bool {
    rev_beim_bau == Some(jetzt_rev)
}

/// Marke der Cloud-Übersicht (Spec monitor-livestand-push, S8) — Länge plus
/// Streuwert über das, was die Anzeige tatsächlich übernimmt.
///
/// Anders als `inhalts_marke` am Turnier-PC ist sie **nicht** mit einer
/// Prozess-Kennung gesalzen: Der Streuer arbeitet mit festen Schlüsseln, gleicher
/// Inhalt ergibt also auch nach einem Relay-Neustart dieselbe Marke. Das ist
/// gewollt — gleicher Inhalt, gleiche Marke — und spart den Anzeigen nach einem
/// Deploy den ersten vollen Rumpf. Gleiches Muster wie `bild_marke`.
fn uebersicht_marke(courts_json: &str, call_timer_json: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    courts_json.hash(&mut hasher);
    call_timer_json.hash(&mut hasher);
    format!("\"ov-{}-{:x}\"", courts_json.len(), hasher.finish())
}

/// Der „In Vorbereitung"-Info-Monitor im Cloud-Modus (HTML). Dieselbe Datei wie
/// im LAN; sie leitet ihren Basis-Pfad aus der eigenen URL ab, läuft also unter
/// `/{ns}/info/preparation` ohne Templating.
/// Größter Check-in-Body (ein Platz, eine Halle) — großzügig, aber klein.
const MP_CHECKIN_LIMIT: usize = 2 * 1024;
/// Höchstens so viele Check-ins je Namespace gleichzeitig unterwegs.
const MAX_MP_PENDING_PER_NS: usize = 4;
/// Höchstens so viele Check-ins je Namespace und Sekunde.
const MAX_MP_CHECKINS_PER_SEC: u32 = 10;
/// Deckel für die Teile eines gepushten Meetingpoint-Stands.
const MAX_MP_HALLEN: usize = 32;
const MAX_MP_PLAETZE: usize = 6;
const MAX_MP_TEXT: usize = 128;

#[derive(serde::Deserialize, Default)]
struct MpQuery {
    #[serde(default)]
    halle: String,
}

/// Meetingpoint-Seite (`/{ns}/meetingpoint?halle=…`).
async fn meetingpoint_page(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let body = MEETINGPOINT_HTML.replace("__BASE__", &monitor_base(&broker.public_base, &ns));
    ([(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}

/// Meetingpoint-Stand einer Halle aus dem gepushten Gesamtstand. Nur Namen
/// und Flags — der Host schickt nichts anderes.
async fn meetingpoint_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<MpQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let view = {
        let map = broker.namespaces.lock().await;
        if let Some(antwort) = sperre(
            anzeige_lage(map.get(&ns), now_ms(), broker.start_ms),
            &headers,
        ) {
            return antwort;
        }
        map.get(&ns).map(|n| n.meetingpoint.fuer_halle(&q.halle))
    };
    match view {
        Some(v) if v.enabled => ([(header::CACHE_CONTROL, "no-store")], Json(v)).into_response(),
        _ => (StatusCode::NOT_FOUND, "Meetingpoint ist aus").into_response(),
    }
}

/// Monitor-Aufträge: gleichzeitig offene je Namespace und neue je Sekunde.
const MAX_MONITOR_AUFTRAEGE_OFFEN: usize = 4;
const MAX_MONITOR_AUFTRAEGE_PRO_SEK: u32 = 5;

/// Monitor-Auftrag der fernen Halle (ADR 0112): an den Turnier-PC reichen und
/// sein Urteil zurückgeben (Muster [`meetingpoint_checkin`]). Der Relay
/// ändert selbst nichts — die Zuweisung kommt erst mit dem nächsten
/// `monitor/control` des Turnier-PCs zurück.
///
/// Angesprochen werden nur Geräte, die sich **hier** gemeldet haben. Monitore
/// im Hallennetz des Turnier-PCs bleiben damit außer Reichweite.
async fn monitor_auftrag(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Json(body): Json<relay_proto::MonitorAuftragBody>,
) -> Response {
    let fehler = |code: StatusCode, text: &str| {
        (
            code,
            Json(relay_proto::MpCheckinResponse {
                ok: false,
                error: Some(text.to_string()),
            }),
        )
            .into_response()
    };
    if !valid_namespace(&ns) {
        return fehler(StatusCode::NOT_FOUND, "Unbekannter Namespace.");
    }
    let (ack_tx, ack_rx) = oneshot::channel();
    let req_id;
    {
        let mut map = broker.namespaces.lock().await;
        let Some((namespace, host)) = map
            .get_mut(&ns)
            .and_then(|n| n.host.clone().map(|h| (n, h)))
        else {
            return fehler(
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist gerade nicht verbunden.",
            );
        };
        if !namespace.monitor_control.fern_auftraege {
            return fehler(
                StatusCode::CONFLICT,
                "Der Turnier-PC unterstützt das noch nicht – bitte bts-light dort aktualisieren.",
            );
        }
        let gesehen = namespace.monitor_seen.get(&body.device).copied();
        if gesehen
            .is_none_or(|t| now_ms().saturating_sub(t) > relay_proto::MONITOR_ONLINE_WINDOW_MS)
        {
            return fehler(
                StatusCode::CONFLICT,
                "Dieser Monitor meldet sich gerade nicht über die Cloud.",
            );
        }
        let sekunde = now_ms() / 1000;
        if namespace.monitor_auftrag_takt.0 != sekunde {
            namespace.monitor_auftrag_takt = (sekunde, 0);
        }
        if namespace.monitor_auftrag_takt.1 >= MAX_MONITOR_AUFTRAEGE_PRO_SEK
            || namespace.monitor_auftrag_offen.len() >= MAX_MONITOR_AUFTRAEGE_OFFEN
            || namespace.pending.len() >= MAX_PENDING_PER_NS
        {
            return fehler(
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Änderungen auf einmal – bitte kurz warten.",
            );
        }
        namespace.monitor_auftrag_takt.1 += 1;
        req_id = namespace.next_req;
        namespace.next_req += 1;
        let frame = RelayFrame::MonitorAuftrag { req_id, body };
        if host.send(text(&frame)).is_err() {
            return fehler(
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist gerade nicht erreichbar.",
            );
        }
        namespace.pending.insert(req_id, ack_tx);
        namespace.monitor_auftrag_offen.insert(req_id);
    }
    // In einem eigenen Task: Bricht der Slave-PC die Anfrage ab, endet dieser
    // Handler sofort. Der Platz muss trotzdem frei werden — sonst sperrten
    // vier Abbrüche die Zuordnung bis zum Neustart.
    let warten = tokio::spawn(async move {
        let antwort = tokio::time::timeout(RESULT_TIMEOUT, ack_rx).await;
        if let Some(namespace) = broker.namespaces.lock().await.get_mut(&ns) {
            namespace.monitor_auftrag_offen.remove(&req_id);
            namespace.pending.remove(&req_id);
        }
        antwort.ok().and_then(Result::ok)
    });
    match warten.await {
        Ok(Some(r)) => (
            if r.ok {
                StatusCode::OK
            } else {
                StatusCode::CONFLICT
            },
            Json(relay_proto::MpCheckinResponse {
                ok: r.ok,
                error: r.error,
            }),
        )
            .into_response(),
        _ => fehler(
            StatusCode::GATEWAY_TIMEOUT,
            "Der Turnier-PC hat nicht geantwortet – bitte noch einmal versuchen.",
        ),
    }
}

/// Check-in über die Cloud: an den Host weiterreichen und sein Urteil
/// zurückgeben (Muster `result`, gedeckelt über `MAX_PENDING_PER_NS`).
async fn meetingpoint_checkin(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Json(body): Json<relay_proto::MpCheckinBody>,
) -> impl IntoResponse {
    let fehler = |code: StatusCode, text: &str| {
        (
            code,
            Json(relay_proto::MpCheckinResponse {
                ok: false,
                error: Some(text.to_string()),
            }),
        )
            .into_response()
    };
    if !valid_namespace(&ns) {
        return fehler(StatusCode::NOT_FOUND, "Unbekannter Namespace.");
    }
    let (ack_tx, ack_rx) = oneshot::channel();
    let req_id;
    {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return fehler(
                StatusCode::SERVICE_UNAVAILABLE,
                "bts-light ist nicht mit dem Relay verbunden.",
            );
        };
        let Some(host) = namespace.host.clone() else {
            return fehler(
                StatusCode::SERVICE_UNAVAILABLE,
                "bts-light ist nicht mit dem Relay verbunden.",
            );
        };
        let sekunde = now_ms() / 1000;
        if namespace.mp_takt.0 != sekunde {
            namespace.mp_takt = (sekunde, 0);
        }
        if namespace.mp_takt.1 >= MAX_MP_CHECKINS_PER_SEC
            || namespace.mp_offen.len() >= MAX_MP_PENDING_PER_NS
            || namespace.pending.len() >= MAX_PENDING_PER_NS
        {
            return fehler(
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Meldungen – bitte kurz warten.",
            );
        }
        namespace.mp_takt.1 += 1;
        req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.pending.insert(req_id, ack_tx);
        namespace.mp_offen.insert(req_id);
        let frame = RelayFrame::MeetingpointCheckin { req_id, body };
        if host.send(text(&frame)).is_err() {
            namespace.pending.remove(&req_id);
            namespace.mp_offen.remove(&req_id);
            return fehler(
                StatusCode::SERVICE_UNAVAILABLE,
                "bts-light ist nicht erreichbar.",
            );
        }
    }
    let antwort = tokio::time::timeout(RESULT_TIMEOUT, ack_rx).await;
    {
        let mut map = broker.namespaces.lock().await;
        if let Some(namespace) = map.get_mut(&ns) {
            namespace.mp_offen.remove(&req_id);
        }
    }
    match antwort {
        Ok(Ok(resp)) => {
            let code = if resp.ok {
                StatusCode::OK
            } else {
                StatusCode::CONFLICT
            };
            (
                code,
                Json(relay_proto::MpCheckinResponse {
                    ok: resp.ok,
                    error: resp.error,
                }),
            )
                .into_response()
        }
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(&ns) {
                namespace.pending.remove(&req_id);
            }
            fehler(
                StatusCode::GATEWAY_TIMEOUT,
                "Zeitüberschreitung – bts-light hat nicht geantwortet.",
            )
        }
    }
}

async fn begegnung_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(BEGEGNUNG_HTML)).into_response()
}

/// Die Anzeige der Begegnung aus dem Stand eines Namespace: die Sicht des
/// Hosts, dazu der Live-Stand der Felder.
///
/// Zuordnung über die **Match-ID am Feld** (Spielnummer = Match-ID), nicht
/// über die Feldnummer in der Sicht: Liegt auf dem Feld schon ein anderes
/// Spiel, darf dessen Stand nicht in die alte Zeile rutschen. Ohne Stand am
/// Feld bleibt die Zeile bei den Sätzen aus der Sicht.
fn begegnung_anzeige_von(n: &Namespace, position: u8) -> relay_proto::BegegnungAnzeige {
    // Ohne Sicht nichts nachschlagen — die Route wird im Sekundentakt gefragt.
    let Some(sicht) = relay_proto::sicht_an(&n.begegnungen, position) else {
        return relay_proto::BegegnungAnzeige::default();
    };
    let live = live_von(n);
    relay_proto::begegnung_anzeige(Some(sicht), live)
}

/// Live-Stand je Match-ID aus den Feldern des Namespace. Einmal umkehren
/// statt je Spiel alle Felder abzusuchen; tragen zwei Felder dieselbe
/// Match-ID, gilt das kleinere Feld.
fn live_von(n: &Namespace) -> impl Fn(i64) -> Option<relay_proto::BegegnungLive> + '_ {
    let mut feld_von: HashMap<i64, i64> = HashMap::with_capacity(n.court_matches.len());
    for (feld, brief) in &n.court_matches {
        feld_von
            .entry(brief.match_id)
            .and_modify(|f| *f = (*f).min(*feld))
            .or_insert(*feld);
    }
    move |nr| {
        let feld = *feld_von.get(&nr)?;
        let saetze = n.court_scores.get(&feld)?.clone();
        Some(relay_proto::BegegnungLive {
            feld: Some(feld),
            saetze,
        })
    }
}

/// Anzeige aller Begegnungen eines Hallenspieltags (ADR 0110).
fn spieltag_anzeige_von(n: &Namespace) -> relay_proto::SpieltagAnzeige {
    if n.begegnungen.is_empty() {
        return relay_proto::SpieltagAnzeige::default();
    }
    relay_proto::spieltag_anzeige(&n.begegnungen, live_von(n))
}

/// Seite einer bestimmten Begegnung (`/{ns}/info/begegnung/<n>`): dieselbe
/// Seite wie ohne Nummer, sie liest die Position aus ihrer Adresse.
async fn begegnung_nr_page(Path((ns, nr)): Path<(String, String)>) -> impl IntoResponse {
    if !valid_namespace(&ns) || !position_gueltig(&nr) {
        return (StatusCode::NOT_FOUND, "Unbekannte Seite").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(BEGEGNUNG_HTML)).into_response()
}

/// Positionsangabe einer Adresse: 1 bis `MAX_BEGEGNUNGEN`.
fn position_gueltig(text: &str) -> bool {
    text.parse::<u8>()
        .is_ok_and(|p| (1..=relay_proto::MAX_BEGEGNUNGEN as u8).contains(&p))
}

/// Zwei Begegnungen nebeneinander (`/{ns}/info/begegnungen/<n>,<m>`).
async fn spieltag_paar_page(Path((ns, paar)): Path<(String, String)>) -> impl IntoResponse {
    let teile: Vec<&str> = paar.split(',').collect();
    if !valid_namespace(&ns)
        || teile.is_empty()
        || teile.len() > 2
        || !teile.iter().all(|t| position_gueltig(t))
    {
        return (StatusCode::NOT_FOUND, "Unbekannte Seite").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(SPIELTAG_HTML)).into_response()
}

/// Alle Begegnungen kompakt (`/{ns}/info/spieltag`).
async fn spieltag_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(SPIELTAG_HTML)).into_response()
}

/// Stand aller Begegnungen — dieselbe Form wie im LAN (`/info/spieltag/state`).
async fn spieltag_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let anzeige = {
        let map = broker.namespaces.lock().await;
        if let Some(antwort) = sperre(
            anzeige_lage(map.get(&ns), now_ms(), broker.start_ms),
            &headers,
        ) {
            return antwort;
        }
        map.get(&ns).map(spieltag_anzeige_von).unwrap_or_default()
    };
    let rumpf = serde_json::to_string(&anzeige).unwrap_or_else(|_| "{}".to_string());
    marken_antwort(&headers, rumpf)
}

/// Antwort mit Marke (ETag) und 304, wenn die Seite den Stand schon hat.
fn marken_antwort(headers: &axum::http::HeaderMap, rumpf: String) -> Response {
    let etag = begegnung_marke(&rumpf);
    if marke_passt(headers, &etag) {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::ETAG, etag.as_str()),
            ],
        )
            .into_response();
    }
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::ETAG, etag.as_str()),
            (header::CONTENT_TYPE, "application/json"),
        ],
        rumpf,
    )
        .into_response()
}

/// Query der Begegnungs-Stand-Route: `pos` = Position im Hallenspieltag
/// (Vorgabe 1). Andere Angaben (`device`) überliest sie.
#[derive(serde::Deserialize, Default)]
struct BegegnungQuery {
    #[serde(default)]
    pos: Option<u8>,
}

/// Marke der Begegnungs-Antwort (Muster [`bild_marke`]).
fn begegnung_marke(rumpf: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    rumpf.hash(&mut hasher);
    format!("\"beg-{}-{:x}\"", rumpf.len(), hasher.finish())
}

/// Stand der Monitoransicht „Begegnung“ — dieselbe Form wie im LAN
/// (`/info/begegnung/state`). Ohne Sicht vom Host: `aktiv: false`.
async fn begegnung_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<BegegnungQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let anzeige = {
        let map = broker.namespaces.lock().await;
        if let Some(antwort) = sperre(
            anzeige_lage(map.get(&ns), now_ms(), broker.start_ms),
            &headers,
        ) {
            return antwort;
        }
        let position = q.pos.unwrap_or(1);
        map.get(&ns)
            .map(|n| begegnung_anzeige_von(n, position))
            .unwrap_or_default()
    };
    let rumpf = serde_json::to_string(&anzeige).unwrap_or_else(|_| "{}".to_string());
    marken_antwort(&headers, rumpf)
}

async fn preparation_page(Path(ns): Path<String>) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    (
        [(header::CACHE_CONTROL, "no-store")],
        Html(PREPARATION_HTML),
    )
        .into_response()
}

/// Zustand des Vorbereitungs-Monitors: die vom Host gepushten aufgerufenen
/// Spiele (`prepared`) in der Kandidaten-Form, die `preparation.html` erwartet.
/// Alle Einträge sind aufgerufen (`call` gesetzt) — der Cloud-Monitor zeigt
/// damit genau die „In Vorbereitung"-Liste (ohne die reinen Zeitplan-Einträge,
/// die nur der LAN-Server aus dem vollen BTP-Snapshot kennt).
async fn preparation_state(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace").into_response();
    }
    let candidates: Vec<serde_json::Value> = {
        let map = broker.namespaces.lock().await;
        if let Some(antwort) = sperre(
            anzeige_lage(map.get(&ns), now_ms(), broker.start_ms),
            &headers,
        ) {
            return antwort;
        }
        map.get(&ns)
            .map(|n| {
                n.prepared
                    .iter()
                    .map(|pm| {
                        // PreparedMatch trägt kein `draw_name` → Label aus Klasse
                        // + Runde (kosmetisch; die Namen sind der Kern).
                        let label = format!("{} {}", pm.class_label, pm.round_name)
                            .trim()
                            .to_string();
                        serde_json::json!({
                            "match_num": pm.match_number,
                            "label": label,
                            "team1": pm.team_a.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
                            "team2": pm.team_b.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
                            "team1_seed": pm.seed_a,
                            "team2_seed": pm.seed_b,
                            "call": { "hall": pm.hall, "called_at_ms": pm.called_at_ms },
                            // Hallen-Farbe (Spec hallen-farben): gleicher
                            // Schlüssel wie die LAN-Antwort.
                            "hall_color": pm.hall_color,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "candidates": candidates })),
    )
        .into_response()
}

/// Nimmt den Court-Monitor-Datensatz (Konfiguration + Werbebilder) vom
/// bts-light-Host entgegen. Nur erlaubt, solange der Host verbunden ist –
/// das verhindert das Anlegen von Namespaces ohne Host.
///
/// Bewusst ohne eigenes Auth-Token: Wer den 128-Bit-UUID-Namespace kennt,
/// darf hochladen – dasselbe Vertrauensmodell wie für die übrigen
/// Namespace-Routen. Worst Case ist das Überschreiben der Werbebilder
/// eines bekannten Turniers; kein Code, keine Ergebnis-Schreibrechte.
async fn monitor_upload_route(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    request: axum::extract::Request,
) -> (StatusCode, &'static str) {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace");
    }
    // Bilder-Tor, erste Stufe — VOR dem Lesen des Rumpfs: Ohne verbundenen
    // Turnier-PC nimmt der Relay keine 20 MiB entgegen.
    {
        let map = broker.namespaces.lock().await;
        if map.get(&ns).is_none_or(|n| n.host.is_none()) {
            return (StatusCode::CONFLICT, "bts-light ist nicht verbunden.");
        }
    }
    // Höchstens zwei Uploads gleichzeitig — der Platz gilt, bis der Upload
    // verarbeitet ist.
    let Ok(_platz) = broker.upload_plaetze.clone().try_acquire_owned() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Der Relay ist beschäftigt – bitte erneut senden.",
        );
    };
    let Ok(rumpf) = axum::body::to_bytes(request.into_body(), MONITOR_UPLOAD_LIMIT).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, "Upload zu groß.");
    };
    let Ok(upload) = serde_json::from_slice::<MonitorUpload>(&rumpf) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "Upload nicht lesbar.");
    };
    drop(rumpf);
    monitor_upload(State(broker), Path(ns), Json(upload)).await
}

async fn monitor_upload(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Json(mut upload): Json<MonitorUpload>,
) -> (StatusCode, &'static str) {
    if !valid_namespace(&ns) {
        return (StatusCode::NOT_FOUND, "Unbekannter Namespace");
    }
    // Texte der Konfiguration deckeln: Sie zählen nicht ins Bilder-Budget
    // und gelten auch bei geschlossenem Tor.
    kuerze(&mut upload.config.layout, MAX_CONFIG_TEXT);
    kuerze(&mut upload.config.name_davor, MAX_CONFIG_TEXT);
    kuerze(&mut upload.config.name_darunter, MAX_CONFIG_TEXT);
    for ad in upload.ads.iter_mut() {
        kuerze(&mut ad.style.bg, MAX_CONFIG_TEXT);
        kuerze(&mut ad.style.fg, MAX_CONFIG_TEXT);
    }
    let mut ads = Vec::new();
    let mut total = 0usize;
    for ad in upload.ads.into_iter().take(MAX_ADS) {
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(ad.data.as_bytes()) else {
            continue;
        };
        total += bytes.len();
        if total > MAX_ADS_TOTAL {
            break;
        }
        ads.push(AdImage {
            buchung: None,
            content_type: sanitize_content_type(&ad.content_type),
            etag: bild_marke(&bytes),
            bytes,
            in_bar: ad.in_bar,
            in_stream: ad.in_stream,
            style: ad.style,
        });
    }
    // Turnierlogo (falls mitgeschickt) – MIME wie bei den Ads gewhitelistet,
    // Größe gegen den eigenen knappen `MAX_LOGO_BYTES`-Cap; ein kaputtes Base64
    // oder ein zu großes Logo verwirft nur das Logo, nicht den Upload.
    let mut logo = upload.logo.and_then(|l| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(l.data.as_bytes())
            .ok()?;
        if bytes.is_empty() || bytes.len() > MAX_LOGO_BYTES {
            return None;
        }
        Some(AdImage {
            buchung: None,
            content_type: sanitize_content_type(&l.content_type),
            etag: bild_marke(&bytes),
            bytes,
            in_bar: false,
            in_stream: false,
            // Das Turnierlogo ist kein Werbebild im Leerlauf-Vollbild — es
            // hat keinen Stil und bekommt auch keinen.
            style: relay_proto::AdStyleWire::default(),
        })
    });
    let mut map = broker.namespaces.lock().await;
    // Wird das Budget knapp, weichen zuerst die Bilder von Turnieren OHNE
    // Turnier-PC (am längsten verwaist zuerst). Sie blieben sonst die ganze
    // Daten-Frist gebucht — auch die eines erfundenen Turniers, das nur kurz
    // verbunden war. Ihr Turnier-PC lädt beim Wiederverbinden neu hoch.
    let neu_bytes: usize = ads.iter().chain(logo.iter()).map(|b| b.bytes.len()).sum();
    hostlose_bilder_freigeben(&mut map, &broker, neu_bytes);
    let Some(namespace) = map.get_mut(&ns) else {
        return (StatusCode::NOT_FOUND, "bts-light ist nicht verbunden.");
    };
    if namespace.host.is_none() {
        return (StatusCode::CONFLICT, "bts-light ist nicht verbunden.");
    }
    let (alte_ads, altes_logo) = namespace
        .monitor
        .take()
        .map(|m| (m.ads, m.logo))
        .unwrap_or_default();
    let mut antwort = (StatusCode::OK, "ok");
    {
        // Gesamt-Budget. Passen die neuen Bilder hinein, sobald die alten
        // dieses Turniers losgelassen sind (Ersetzen kostet nichts doppelt)?
        // Wenn nicht, BLEIBEN die alten: Ein laufendes Turnier soll seine
        // Werbung nicht verlieren, weil andere das Budget belegt haben.
        use std::sync::atomic::Ordering;
        let groesse = |b: &AdImage| b.bytes.len();
        let alt: usize = alte_ads.iter().chain(altes_logo.iter()).map(groesse).sum();
        let neu: usize = ads.iter().chain(logo.iter()).map(groesse).sum();
        let belegt_ohne_alt = broker
            .bilder_bytes
            .load(Ordering::SeqCst)
            .saturating_sub(alt);
        let mut gebucht = belegt_ohne_alt.saturating_add(neu) <= broker.bilder_budget;
        if gebucht {
            drop((alte_ads, altes_logo));
            // Ganz oder gar nicht — ein halber Bildersatz verschöbe die
            // Indizes der Sponsor-Leiste. (Scheitert es hier doch noch, hat
            // ein paralleler Upload den Platz genommen.)
            for bild in ads.iter_mut().chain(logo.iter_mut()) {
                match Buchung::versuchen(
                    &broker.bilder_bytes,
                    bild.bytes.len(),
                    broker.bilder_budget,
                ) {
                    Some(b) => bild.buchung = Some(b),
                    None => {
                        gebucht = false;
                        break;
                    }
                }
            }
            if !gebucht {
                ads.clear();
                logo = None;
            }
        } else {
            ads = alte_ads;
            logo = altes_logo;
        }
        if !gebucht {
            tracing::warn!(
                "Namespace '{kennung}': Bilder-Budget des Relays erschöpft — neue Bilder verworfen",
                kennung = kurz(&ns)
            );
            antwort = (
                StatusCode::INSUFFICIENT_STORAGE,
                "Der Relay nimmt gerade keine Bilder an.",
            );
        }
    }
    namespace.monitor = Some(MonitorBundle {
        config: upload.config,
        tournament_name: {
            let mut name = upload.tournament_name;
            kuerze(&mut name, MAX_TURNIERNAME);
            name
        },
        ads,
        call_timer: upload.call_timer,
        logo,
    });
    // Aufruf-Timer und Fallback-Schalter reisen im Umschlag der Übersicht mit
    // und gehen in ihre Marke ein — dieser Weg stößt aber nicht an (Spec S9).
    namespace.bump_overview_rev();
    tracing::info!(
        "Namespace '{kennung}': Court-Monitor-Datensatz aktualisiert",
        kennung = kurz(&ns)
    );
    antwort
}

/// Gibt Bilder hostloser Namespaces frei, bis `neu_bytes` ins Budget passen
/// (oder keine mehr da sind). Am längsten ohne Turnier-PC zuerst.
fn hostlose_bilder_freigeben(
    map: &mut HashMap<String, Namespace>,
    broker: &Broker,
    neu_bytes: usize,
) {
    use std::sync::atomic::Ordering;
    let passt = || {
        broker
            .bilder_bytes
            .load(Ordering::SeqCst)
            .saturating_add(neu_bytes)
            <= broker.bilder_budget
    };
    if passt() {
        return;
    }
    let mut verwaist: Vec<(u64, String)> = map
        .iter()
        .filter(|(_, n)| {
            n.host.is_none()
                && n.monitor
                    .as_ref()
                    .is_some_and(|m| !m.ads.is_empty() || m.logo.is_some())
        })
        .map(|(ns, n)| (n.host_weg_seit.unwrap_or(0), ns.clone()))
        .collect();
    verwaist.sort();
    for (_, ns) in verwaist {
        if passt() {
            break;
        }
        if let Some(m) = map.get_mut(&ns).and_then(|n| n.monitor.as_mut()) {
            m.ads.clear();
            m.logo = None;
            tracing::info!(
                "Namespace '{kennung}': Bilder freigegeben (Budget knapp, kein Turnier-PC)",
                kennung = kurz(&ns)
            );
        }
    }
}

/// Lässt nur die erwarteten Bild-MIME-Typen durch (der Header kommt vom
/// Host und landet ungeprüft im Content-Type der Auslieferung).
fn sanitize_content_type(ct: &str) -> String {
    match ct {
        "image/png" | "image/webp" | "image/gif" | "image/jpeg" => ct.to_string(),
        _ => "image/jpeg".to_string(),
    }
}

/// Nimmt das Endergebnis vom Tablet entgegen, leitet es an den Host weiter
/// und wartet auf dessen `ResultAck` (BTP-Schreiben passiert lokal bei
/// bts-light).
async fn result(
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Json(mut body): Json<ResultBody>,
) -> Json<ResultResponse> {
    if !valid_namespace(&ns) {
        return Json(ResultResponse::err("Unbekannter Namespace."));
    }
    // Wie am WebSocket: höchstens zehn Sätze, Feldname gekürzt.
    if body.sets.len() > MAX_SAETZE {
        return Json(ResultResponse::err("Ungültiges Ergebnis."));
    }
    kuerze(&mut body.court_label, MAX_FELD_TEXT);
    let (ack_tx, ack_rx) = oneshot::channel();
    let req_id;
    {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return Json(ResultResponse::err(
                "bts-light ist nicht mit dem Relay verbunden.",
            ));
        };
        let Some(host) = namespace.host.clone() else {
            return Json(ResultResponse::err(
                "bts-light ist nicht mit dem Relay verbunden.",
            ));
        };
        // Schutz gegen geflutete Ergebnis-Übermittlungen: jede hält bis zu
        // RESULT_TIMEOUT lang einen pending-Eintrag offen.
        if namespace.pending.len() >= MAX_PENDING_PER_NS {
            return Json(ResultResponse::err(
                "Zu viele offene Übermittlungen – bitte kurz warten.",
            ));
        }
        req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.pending.insert(req_id, ack_tx);
        let frame = RelayFrame::Result {
            req_id,
            court_id: body.court_id,
            court_label: body.court_label.clone(),
            match_id: body.match_id,
            sets: body.sets.clone(),
            retired: body.retired,
            walkover: body.walkover,
            winner: body.winner,
            cascade_walkover: body.cascade_walkover,
            // Deckel schon hier: Ein Wert außerhalb des Bereichs reist gar
            // nicht erst zum Host; das Ergebnis selbst geht weiter.
            shuttles: relay_proto::ballzahl_geprueft(body.shuttles),
        };
        if host.send(text(&frame)).is_err() {
            namespace.pending.remove(&req_id);
            return Json(ResultResponse::err("bts-light ist nicht erreichbar."));
        }
    }
    match tokio::time::timeout(RESULT_TIMEOUT, ack_rx).await {
        Ok(Ok(resp)) => Json(resp),
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(&ns) {
                namespace.pending.remove(&req_id);
            }
            Json(ResultResponse::err(
                "Zeitüberschreitung – bts-light hat nicht geantwortet.",
            ))
        }
    }
}

// ─────────────────────────────── Tablet-WS ────────────────────────────────

async fn tablet_ws(
    ws: WebSocketUpgrade,
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ws.max_message_size(WS_MAX_TABLET)
        .max_frame_size(WS_MAX_TABLET)
        .on_upgrade(move |socket| tablet_conn(socket, broker, ns))
        .into_response()
}

/// Fachlicher Zustand **einer** Tablet-Sitzung — ohne jeden Transport.
///
/// Herausgelöst aus [`tablet_conn`], damit dieselbe Logik zweimal getragen
/// werden kann: von einer eigenen WebSocket (heute) und künftig von einem
/// Substrom einer gebündelten Trägerverbindung der fernen Halle
/// ([ADR 0048](../../docs/adr/0048-substrom-adressierung-traeger.md)).
///
/// **Der Sende-Kanal `tx` bleibt je Sitzung ein eigener.** Daran hängt die
/// gesamte Halter-Buchführung des Relays: `is_holder`, `detach_tablet` und
/// `release_host_slot` unterscheiden Geräte über `Tx::same_channel()`.
/// Teilten sich zwei Sitzungen einen Kanal, autorisierte jede die Felder der
/// anderen — R4 („ein aktives Tablet je Court") fiele still.
struct TabletSitzung {
    ns: String,
    /// Feld-Identität dieser Sitzung: die CourtID, sobald `identify` kam.
    ///
    /// **Ein Feld je Sitzung.** Ein Feldwechsel ist immer ein Neuladen der
    /// Seite mit neuer Verbindung. Ob die Sitzung das Feld gerade *hält*,
    /// steht nicht hier, sondern allein in `Namespace.tablets`
    /// ([`is_holder`]) — ein eigener Merker in der Sitzung lief davon weg:
    /// Wurde das Tablet verdrängt, blieb er wahr, ein späteres „Übernehmen"
    /// wurde still verworfen und die Seite zählte ins Leere.
    court: Option<i64>,
    /// Wurde ein `identify` für ein ANDERES Feld schon gemeldet?
    fremdes_feld_gemeldet: bool,
    /// Mengen-Takt der kleinen Frames und der kompletten Abgleiche.
    takt: Eimer,
    takt_verlauf: Eimer,
    takt_zettel: Eimer,
    takt_zustand: Eimer,
    /// Wurde das Überschreiten des Takts bzw. des Satz-Deckels in dieser
    /// Sitzung schon gemeldet?
    takt_gemeldet: bool,
    saetze_gemeldet: bool,
    /// Persistente Geräte-Kennung (aus identify/take_over) — leer bei
    /// alten Tablet-Seiten. Für die Reconnect-Erkennung je Feld.
    my_device: String,
}

/// Was der Transport nach einem Frame tun soll.
#[derive(Debug, PartialEq, Eq)]
enum SitzungsSchritt {
    /// Weitermachen.
    Weiter,
    /// Verbindung bzw. Substrom schließen (Deckel erreicht).
    Schliessen,
}

impl TabletSitzung {
    fn neu(ns: String) -> Self {
        Self {
            ns,
            court: None,
            fremdes_feld_gemeldet: false,
            takt: Eimer::voll(TAKT_SCHWUNG, std::time::Instant::now()),
            takt_verlauf: Eimer::voll(TAKT_SYNC_SCHWUNG, std::time::Instant::now()),
            takt_zettel: Eimer::voll(TAKT_SYNC_SCHWUNG, std::time::Instant::now()),
            takt_zustand: Eimer::voll(TAKT_ZUSTAND_SCHWUNG, std::time::Instant::now()),
            takt_gemeldet: false,
            saetze_gemeldet: false,
            my_device: String::new(),
        }
    }

    /// Verarbeitet **einen** Fachframe (JSON-Text vom Tablet).
    ///
    /// Unlesbare Frames werden still verworfen — wie bisher.
    async fn verarbeite(&mut self, broker: &Broker, roh: &str, tx: &Tx) -> SitzungsSchritt {
        let ns = self.ns.clone();
        let geparst = serde_json::from_str::<TabletMsg>(roh);
        if let Ok(msg) = &geparst {
            if !self.takt_erlaubt(msg, std::time::Instant::now()) {
                return SitzungsSchritt::Weiter;
            }
        }
        match geparst {
            Ok(TabletMsg::Identify {
                court_id,
                device_id,
                ..
            }) => {
                match self.court {
                    // Anderes Feld auf derselben Verbindung: verwerfen. Sonst
                    // belegte jedes weitere `identify` ein Feld mehr, beim
                    // Trennen würde nur das letzte gelöst — die übrigen
                    // blieben als tote Slots stehen und hielten den
                    // Namespace bis zum Relay-Neustart am Leben.
                    Some(bisher) if bisher != court_id => {
                        if !self.fremdes_feld_gemeldet {
                            self.fremdes_feld_gemeldet = true;
                            tracing::warn!(
                                "Tablet an Feld {bisher} (Namespace '{kennung}') meldet sich für Feld {court_id} an — verworfen, ein Feld je Verbindung", kennung = kurz(&ns));
                        }
                        return SitzungsSchritt::Weiter;
                    }
                    // Dasselbe Feld, und die Sitzung hält es schon: nichts
                    // tun. Die Seite wiederholt `identify`, solange sie kein
                    // Spiel bekommt — der Relay verdrängte dabei bisher die
                    // eigene Sitzung (`SessionSuperseded` an sich selbst).
                    Some(_) if haelt_feld(broker, &ns, court_id, tx).await => {
                        return SitzungsSchritt::Weiter;
                    }
                    _ => {}
                }
                self.my_device = kuerze_kennung(device_id);
                match attach_tablet(broker, &ns, court_id, &self.my_device, tx).await {
                    AttachResult::Active => {
                        tracing::info!(
                            "Tablet verbunden: Namespace '{kennung}', Feld {court_id}",
                            kennung = kurz(&ns)
                        );
                        self.court = Some(court_id);
                    }
                    AttachResult::Occupied => {
                        tracing::info!("Feld {court_id} belegt – Tablet wartet auf Übernahme");
                        let _ = tx.send(text(&ServerMsg::CourtOccupied));
                        self.court = Some(court_id);
                    }
                    AttachResult::Rejected => return SitzungsSchritt::Schliessen,
                }
            }
            Ok(TabletMsg::TakeOver { device_id }) => {
                // Übernehmen darf, wer ein Feld hat und es gerade NICHT hält —
                // auch ein Tablet, das selbst verdrängt wurde (Rück-Übernahme).
                if let Some(c) = self.court {
                    if !haelt_feld(broker, &ns, c, tx).await {
                        if !device_id.is_empty() {
                            self.my_device = kuerze_kennung(device_id);
                        }
                        if take_over_court(broker, &ns, c, &self.my_device, tx).await {
                            tracing::info!(
                                "Tablet übernimmt Feld {c} (Namespace '{kennung}')",
                                kennung = kurz(&ns)
                            );
                        } else {
                            // Abgewiesen (ein Deckel greift): Die Seite hielte
                            // sich sonst für den Halter und zählte ins Leere.
                            // Schließen wie bei einer abgewiesenen Anmeldung —
                            // das Tablet zeigt die getrennte Verbindung.
                            return SitzungsSchritt::Schliessen;
                        }
                    }
                }
            }
            Ok(TabletMsg::ScoreUpdate {
                score_a,
                score_b,
                sets_history,
                match_id,
                play_started,
            }) => {
                // Kein Badmintonspiel hat mehr als zehn Sätze; die Liste wird
                // gespeichert und an den Host gereicht.
                if sets_history.len() > MAX_SAETZE {
                    if !self.saetze_gemeldet {
                        self.saetze_gemeldet = true;
                        tracing::warn!(
                            "Tablet (Namespace '{kennung}') meldet {} Sätze — verworfen",
                            sets_history.len(),
                            kennung = kurz(&ns)
                        );
                    }
                    return SitzungsSchritt::Weiter;
                }
                if let Some(c) = self.court {
                    forward_score(
                        broker,
                        &ns,
                        c,
                        score_a,
                        score_b,
                        sets_history,
                        match_id,
                        play_started,
                        tx,
                    )
                    .await;
                }
            }
            // Punktverlauf (ADR 0014): 1:1 an den Host durchreichen —
            // Briefträger, nur Halter-, Stale- und Größen-Prüfung, keine
            // Deutung.
            Ok(TabletMsg::Rally {
                match_id,
                set,
                n,
                winner,
                score_a,
                score_b,
            }) => {
                if let Some(c) = self.court {
                    forward_rally(
                        broker, &ns, c, match_id, set, n, winner, score_a, score_b, tx,
                    )
                    .await;
                }
            }
            Ok(TabletMsg::RallySync { match_id, timeline }) => {
                if let Some(c) = self.court {
                    forward_rally_sync(broker, &ns, c, match_id, timeline, tx).await;
                }
            }
            Ok(TabletMsg::Battery { percent, charging }) => {
                if let Some(c) = self.court {
                    forward_battery(broker, &ns, c, percent, charging, tx).await;
                }
            }
            Ok(TabletMsg::Alert { injury, official }) => {
                if let Some(c) = self.court {
                    forward_alert(broker, &ns, c, injury, official, tx).await;
                }
            }
            Ok(TabletMsg::StateSync { state }) => {
                if let Some(c) = self.court {
                    store_court_state(broker, &ns, c, state, tx).await;
                }
            }
            Ok(TabletMsg::Ping) => {
                // Lebenszeichen des Tablets über die Cloud → sofort Pong
                // zurück, ohne bts-light zu behelligen. Der Relay nennt die
                // Version, mit der ER ausgeliefert wurde — die Seite stammt
                // aus derselben Binärdatei.
                let _ = tx.send(text(&ServerMsg::Pong {
                    marke: seiten_marke().to_string(),
                }));
            }
            // Zettel-Ereignisse (ADR 0037): 1:1 an den Host, wie der
            // Punktverlauf — Briefträger, nur Halter-, Stale- und
            // Größen-Prüfung, keine Deutung und keine Vorhaltung.
            Ok(TabletMsg::MatchEvent { match_id, event }) => {
                if let Some(c) = self.court {
                    forward_match_event(broker, &ns, c, match_id, event, tx).await;
                }
            }
            Ok(TabletMsg::MatchEventSync { match_id, events }) => {
                if let Some(c) = self.court {
                    forward_match_event_sync(broker, &ns, c, match_id, events, tx).await;
                }
            }
            Err(_) => {}
        }
        SitzungsSchritt::Weiter
    }

    /// Mengen-Takt: Passt dieser Frame noch ins Kontingent der Sitzung?
    /// `identify`, `take_over` und `ping` zählen nicht.
    fn takt_erlaubt(&mut self, msg: &TabletMsg, jetzt: std::time::Instant) -> bool {
        let erlaubt = match msg {
            TabletMsg::ScoreUpdate { .. }
            | TabletMsg::Rally { .. }
            | TabletMsg::Battery { .. }
            | TabletMsg::Alert { .. }
            | TabletMsg::MatchEvent { .. } => self.takt.nimm(TAKT_SCHWUNG, TAKT_JE_SEKUNDE, jetzt),
            TabletMsg::RallySync { .. } => {
                self.takt_verlauf
                    .nimm(TAKT_SYNC_SCHWUNG, TAKT_SYNC_JE_SEKUNDE, jetzt)
            }
            TabletMsg::MatchEventSync { .. } => {
                self.takt_zettel
                    .nimm(TAKT_SYNC_SCHWUNG, TAKT_SYNC_JE_SEKUNDE, jetzt)
            }
            TabletMsg::StateSync { .. } => {
                self.takt_zustand
                    .nimm(TAKT_ZUSTAND_SCHWUNG, TAKT_ZUSTAND_JE_SEKUNDE, jetzt)
            }
            _ => true,
        };
        if !erlaubt && !self.takt_gemeldet {
            self.takt_gemeldet = true;
            tracing::warn!(
                "Tablet (Namespace '{}', Feld {:?}) sendet schneller als jedes Zähl-Tablet — Frames werden verworfen",
                kurz(&self.ns),
                self.court
            );
        }
        erlaubt
    }

    /// Gibt den Court-Slot frei, wenn diese Sitzung ihn hielt.
    ///
    /// **Nur der Halter räumt ab** — `detach_tablet` prüft über
    /// `same_channel`, dass der Eintrag wirklich dieser Sitzung gehört.
    async fn abraeumen(&self, broker: &Broker, tx: &Tx) {
        if let Some(c) = self.court {
            if detach_tablet(broker, &self.ns, c, tx).await {
                tracing::info!("Tablet getrennt: Namespace '{}', Feld {c}", kurz(&self.ns));
            }
        }
    }
}

/// Eine Tablet-Verbindung: meldet sich für ein Feld (per CourtID) an,
/// leitet Score-Updates an den Host weiter, empfängt Match-Zuweisungen.
///
/// Diese Funktion ist der **Transport**; das Fachliche steht in
/// [`TabletSitzung`].
async fn tablet_conn(mut socket: WebSocket, broker: Broker, ns: String) {
    let (tx, mut rx, voll) = kanal(KANAL_TABLET);
    let mut sitzung = TabletSitzung::neu(ns.clone());
    // Enger Ping-Takt + Empfangs-Stale wie bei `host_conn`: Der Relay pingt
    // aktiv, der Browser auto-pongt auf Protokoll-Ebene. Bleibt jedes
    // Lebenszeichen (Frame/Pong) länger als TABLET_STALE aus, beendet sich
    // die Verbindung selbst und gibt den Court-Slot frei (Hebel D).
    let mut ping = tokio::time::interval(TABLET_PING);
    let mut last_incoming = tokio::time::Instant::now();

    loop {
        tokio::select! {
            // Kanal voll: Der Empfänger nimmt nicht schnell genug ab. Trennen
            // statt unbegrenzt zu puffern — er verbindet neu und bekommt den
            // frischen Stand.
            _ = voll.warten() => {
                tracing::warn!("Kanal voll – Tablet (Namespace '{kennung}') wird getrennt", kennung = kurz(&ns));
                break;
            }
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                // VOR dem inneren `match` stempeln: gilt für Text/Pong/Close/
                // alle — ein `Message::Pong` (fällt in `_ => {}`) frischt den
                // Stempel damit ebenso auf, ganz ohne eigenen Pong-Arm.
                last_incoming = tokio::time::Instant::now();
                match msg {
                    Message::Text(t) => {
                        // Ergebnis erst binden, dann pruefen: Clippy schlaegt
                        // sonst vor, die Bedingung als match-Guard zu fuehren
                        // (collapsible_match) — ein Guard mit `.await` und
                        // Seiteneffekt waere hier deutlich schwerer zu lesen
                        // als eine Zeile mehr.
                        let schritt = sitzung.verarbeite(&broker, t.as_str(), &tx).await;
                        if schritt == SitzungsSchritt::Schliessen {
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(m) => { if socket.send(m).await.is_err() { break } }
                    None => break,
                }
            }
            _ = ping.tick() => {
                if is_stale(last_incoming, tokio::time::Instant::now(), TABLET_STALE) {
                    tracing::warn!(
                        "Tablet (Namespace '{kennung}') seit {}s stumm – Verbindung als tot verworfen",
                        last_incoming.elapsed().as_secs(), kennung = kurz(&ns));
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break }
            }
        }
    }

    sitzung.abraeumen(&broker, &tx).await;
}

// ──────────── Trägerverbindung der fernen Halle (ADR 0048) ────────────────

/// Ein Substrom hinter der Trägerverbindung.
struct Substrom {
    /// **Eigener** Sende-Kanal. Der Kern der ganzen Konstruktion: Weil jeder
    /// Substrom seinen eigenen `Tx` hat, arbeiten `is_holder`,
    /// `detach_tablet`, `unsubscribe_monitor` und alle Deckel unverändert
    /// weiter — `Tx::same_channel()` unterscheidet die Geräte weiterhin
    /// korrekt, obwohl sie sich eine WebSocket teilen.
    tx: Tx,
    /// Fachzustand, falls es ein Tablet ist.
    sitzung: Option<TabletSitzung>,
    /// Abonniertes Feld, falls es eine Anzeige ist (`None` = alle Felder).
    monitor_court: Option<i64>,
    /// Ist dieser Substrom eine Anzeige? Dann braucht er den sichtbaren
    /// Herzschlag, den `monitor_conn` an seinem eigenen Socket sendet.
    ist_monitor: bool,
    /// Letztes Lebenszeichen **dieses** Substroms.
    ///
    /// Rückfallebene zur Slot-Freigabe: Zuständig ist der Slave
    /// (`streamClose`), weil er die echte Verbindung zum Gerät hält. Versagt
    /// er, hielte ein totes Tablet seinen Court sonst so lange, wie der
    /// Träger lebt — und ein Ersatzgerät bekäme nur `CourtOccupied`.
    letztes_lebenszeichen: tokio::time::Instant,
    /// Der Fan-in-Task, der die Antworten dieses Substroms auf den Träger
    /// schaufelt.
    pumpe: tokio::task::JoinHandle<()>,
}

async fn carrier_ws(
    ws: WebSocketUpgrade,
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ws.max_message_size(WS_MAX_TRAEGER)
        .max_frame_size(WS_MAX_TRAEGER)
        .on_upgrade(move |socket| carrier_conn(socket, broker, ns))
        .into_response()
}

/// Die Trägerverbindung: nimmt Substrom-Frames entgegen, legt je Substrom
/// einen eigenen Kanal an und ruft damit die **unveränderte** Sitzungslogik.
///
/// Bündelt zurück über einen Fan-in-Task je Substrom, der dessen Antworten in
/// `CarrierServerMsg::Frame` verpackt auf den Träger schiebt.
async fn carrier_conn(mut socket: WebSocket, broker: Broker, ns: String) {
    use relay_proto::{CarrierMsg, CarrierServerMsg, StreamKind};

    // Sammelkanal: alles, was auf den Träger hinausgeht.
    let (aus_tx, mut aus_rx, voll) = kanal(KANAL_TRAEGER);
    // Meldekanal der Fan-in-Tasks: Ein Substrom, dessen Kanal geschlossen
    // wurde, muss hier gemeldet werden. Wichtig für `namespace_aufraeumen`,
    // das den Anzeigen ein `Close` schickt, damit sie sich neu verbinden —
    // ohne diese Meldung bliebe der Substrom mit totem Abo bestehen.
    let (tot_tx, mut tot_rx) = mpsc::unbounded_channel::<u32>();
    let mut stroeme: std::collections::HashMap<u32, Substrom> = std::collections::HashMap::new();
    let mut begruesst = false;

    // Ping/Stale wie bei `host_conn` — der Träger ist eine Dauerverbindung.
    let mut ping = tokio::time::interval(HOST_PING);
    let mut last_incoming = tokio::time::Instant::now();
    // Eigener, kürzerer Takt für den sichtbaren Herzschlag der Anzeigen:
    // `overview.html`/`monitor.html` werten aus, ob binnen
    // MONITOR_HEARTBEAT_STALE_MS ein Server-Frame kam, und schalten sonst auf
    // den langsamen Poll zurück. Auf einem ruhigen Feld entsteht minutenlang
    // kein Nudge — ohne diesen Takt flatterte jede Anzeige hinter dem Träger.
    let mut herzschlag =
        tokio::time::interval(Duration::from_millis(relay_proto::MONITOR_HEARTBEAT_MS));
    herzschlag.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            // Kanal voll: Der Empfänger nimmt nicht schnell genug ab. Trennen
            // statt unbegrenzt zu puffern — er verbindet neu und bekommt den
            // frischen Stand.
            _ = voll.warten() => {
                tracing::warn!("Kanal voll – Träger (Namespace '{kennung}') wird getrennt", kennung = kurz(&ns));
                break;
            }
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                last_incoming = tokio::time::Instant::now();
                let Message::Text(roh) = msg else {
                    if matches!(msg, Message::Close(_)) { break }
                    continue;
                };
                let Ok(frame) = serde_json::from_str::<CarrierMsg>(roh.as_str()) else { continue };

                match frame {
                    CarrierMsg::Hello { proto } => {
                        if proto != relay_proto::CARRIER_PROTO_VERSION {
                            // Sauber ablehnen statt schweigen: Der Slave fällt
                            // dann auf die heutigen Weiterleitungen zurück,
                            // statt die Halle blind zu lassen.
                            tracing::warn!("Träger (Namespace '{kennung}') mit Fassung {proto} abgelehnt", kennung = kurz(&ns));
                            let _ = socket
                                .send(text(&CarrierServerMsg::Unsupported { proto }))
                                .await;
                            break;
                        }
                        begruesst = true;
                        tracing::info!("Träger verbunden: Namespace '{kennung}', Fassung {proto}", kennung = kurz(&ns));
                        let _ = socket.send(text(&CarrierServerMsg::Ready { proto })).await;
                    }
                    // Alles Weitere erst nach der Begrüßung — aber NICHT
                    // stillschweigend: Ein Slave, der seinen eigenen
                    // Handschlag überholt, wartete sonst ewig auf einen
                    // Substrom, den es nie gab. Mit dem `streamClose` kann er
                    // es erneut versuchen.
                    CarrierMsg::StreamOpen { stream, .. } if !begruesst => {
                        let _ = socket.send(text(&CarrierServerMsg::StreamClose { stream })).await;
                        continue;
                    }
                    _ if !begruesst => continue,

                    CarrierMsg::StreamOpen { stream, kind, court } => {
                        if stroeme.contains_key(&stream) { continue }
                        if stroeme.len() >= relay_proto::MAX_STREAMS_PER_CARRIER {
                            tracing::warn!("Träger (Namespace '{kennung}') am Substrom-Limit – {stream} abgewiesen", kennung = kurz(&ns));
                            let _ = aus_tx.send(text(&CarrierServerMsg::StreamClose { stream }));
                            continue;
                        }
                        // Eigener Kanal je Substrom (siehe `Substrom::tx`).
                        let (sub_tx, mut sub_rx, sub_voll) = kanal(KANAL_TABLET);
                        let hinaus = aus_tx.clone();
                        let melde_tot = tot_tx.clone();
                        let pumpe = tokio::spawn(async move {
                            loop {
                                let m = tokio::select! {
                                    // Kanal dieses Geräts voll: Substrom
                                    // schließen, wie bei einem direkten
                                    // Gerät die Verbindung.
                                    _ = sub_voll.warten() => {
                                        tracing::warn!("Kanal voll – Substrom {stream} des Trägers wird geschlossen");
                                        let _ = melde_tot.send(stream);
                                        break;
                                    }
                                    m = sub_rx.recv() => m,
                                };
                                let Some(m) = m else { break };
                                match m {
                                    Message::Text(t) => {
                                        let verpackt = CarrierServerMsg::Frame {
                                            stream,
                                            payload: t.to_string(),
                                        };
                                        if hinaus.send(text(&verpackt)).is_err() { break }
                                    }
                                    // `namespace_aufraeumen` verabschiedet die
                                    // Anzeigen mit einem `Close`, damit sie
                                    // sich neu verbinden, sobald der Host
                                    // zurück ist. Verschluckt man es, bliebe
                                    // dieser Substrom mit totem Abo stehen und
                                    // bekäme nie wieder einen Anstoß.
                                    Message::Close(_) => {
                                        let _ = melde_tot.send(stream);
                                        break;
                                    }
                                    // Ping/Pong des Substroms endet hier — der
                                    // Träger hat seinen eigenen Takt.
                                    _ => {}
                                }
                            }
                        });
                        let (sitzung, monitor_court, ist_monitor) = match kind {
                            StreamKind::Tablet => (Some(TabletSitzung::neu(ns.clone())), None, false),
                            StreamKind::Monitor => {
                                if !subscribe_monitor(&broker, &ns, court, &sub_tx).await {
                                    let _ = aus_tx.send(text(&CarrierServerMsg::StreamClose { stream }));
                                    pumpe.abort();
                                    continue;
                                }
                                (None, court, true)
                            }
                        };
                        stroeme.insert(stream, Substrom {
                            tx: sub_tx,
                            sitzung,
                            monitor_court,
                            ist_monitor,
                            letztes_lebenszeichen: tokio::time::Instant::now(),
                            pumpe,
                        });
                    }

                    CarrierMsg::Frame { stream, payload } => {
                        if payload.len() > relay_proto::MAX_CARRIER_PAYLOAD_LEN { continue }
                        let Some(s) = stroeme.get_mut(&stream) else { continue };
                        s.letztes_lebenszeichen = tokio::time::Instant::now();
                        // Anzeigen senden nichts Fachliches — wie am eigenen
                        // Socket auch.
                        let Some(sitzung) = s.sitzung.as_mut() else { continue };
                        if sitzung.verarbeite(&broker, &payload, &s.tx).await
                            == SitzungsSchritt::Schliessen
                        {
                            let _ = aus_tx.send(text(&CarrierServerMsg::StreamClose { stream }));
                            if let Some(s) = stroeme.remove(&stream) {
                                schliesse_substrom(&broker, &ns, s).await;
                            }
                        }
                    }

                    CarrierMsg::StreamClose { stream } => {
                        if let Some(s) = stroeme.remove(&stream) {
                            schliesse_substrom(&broker, &ns, s).await;
                        }
                    }
                }
            }
            outgoing = aus_rx.recv() => {
                match outgoing {
                    Some(m) => { if socket.send(m).await.is_err() { break } }
                    None => break,
                }
            }
            // Ein Substrom-Kanal wurde geschlossen (z. B. durch
            // `namespace_aufraeumen`) — Abo abräumen und dem Slave sagen,
            // dass er das Gerät neu anmelden muss.
            tot = tot_rx.recv() => {
                let Some(stream) = tot else { continue };
                if let Some(s) = stroeme.remove(&stream) {
                    schliesse_substrom(&broker, &ns, s).await;
                    let _ = aus_tx.send(text(&CarrierServerMsg::StreamClose { stream }));
                }
            }
            _ = herzschlag.tick() => {
                // Sichtbarer Herzschlag je Anzeige-Substrom, wie ihn
                // `monitor_conn` an seinem eigenen Socket sendet. Ohne ihn
                // hielte die Anzeige den Push-Kanal für tot und fiele auf den
                // langsamen Poll zurück.
                let hb = relay_proto::monitor_heartbeat_frame(now_ms());
                for (stream, s) in stroeme.iter() {
                    if s.ist_monitor {
                        let verpackt = CarrierServerMsg::Frame {
                            stream: *stream,
                            payload: hb.clone(),
                        };
                        let _ = aus_tx.send(text(&verpackt));
                    }
                }
            }
            _ = ping.tick() => {
                if is_stale(last_incoming, tokio::time::Instant::now(), HOST_STALE) {
                    tracing::warn!(
                        "Träger (Namespace '{kennung}') seit {}s stumm – Verbindung als tot verworfen",
                        last_incoming.elapsed().as_secs(), kennung = kurz(&ns));
                    break;
                }
                // Rückfallebene je Substrom: Zuständig für die Slot-Freigabe
                // ist der Slave, weil er die echte Verbindung zum Gerät hält.
                // Versagt er, hielte ein totes Tablet seinen Court, solange
                // der Träger lebt — ein Ersatzgerät bekäme dann nur
                // `CourtOccupied`. Anzeigen bleiben ausgenommen: Sie senden
                // nichts, ihr Fehlen fällt niemandem zur Last.
                let jetzt = tokio::time::Instant::now();
                let tote: Vec<u32> = stroeme
                    .iter()
                    .filter(|(_, s)| {
                        !s.ist_monitor && is_stale(s.letztes_lebenszeichen, jetzt, TABLET_STALE)
                    })
                    .map(|(stream, _)| *stream)
                    .collect();
                for stream in tote {
                    tracing::warn!(
                        "Substrom {stream} (Namespace '{kennung}') stumm – Court-Slot freigegeben", kennung = kurz(&ns));
                    if let Some(s) = stroeme.remove(&stream) {
                        schliesse_substrom(&broker, &ns, s).await;
                        let _ = aus_tx.send(text(&CarrierServerMsg::StreamClose { stream }));
                    }
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break }
            }
        }
    }

    // Der Träger ist weg: JEDEN Substrom abräumen. Sonst hielten tote Tablets
    // ihre Court-Slots, bis der Namespace verfällt.
    let anzahl = stroeme.len();
    for (_, s) in stroeme.drain() {
        schliesse_substrom(&broker, &ns, s).await;
    }
    if anzahl > 0 {
        tracing::info!(
            "Träger getrennt: Namespace '{kennung}', {anzahl} Substrom(e) abgeräumt",
            kennung = kurz(&ns)
        );
    }
    // Kein eigenes `namespace_aufraeumen` nötig: `detach_tablet` und
    // `unsubscribe_monitor` rufen es bereits, und ein Träger ohne Substrome
    // hat nie einen Namespace angelegt.
}

/// Räumt einen einzelnen Substrom ab — Court-Slot bzw. Nudge-Abo freigeben,
/// Fan-in-Task beenden.
async fn schliesse_substrom(broker: &Broker, ns: &str, s: Substrom) {
    if let Some(sitzung) = s.sitzung.as_ref() {
        sitzung.abraeumen(broker, &s.tx).await;
    } else {
        unsubscribe_monitor(broker, ns, s.monitor_court, &s.tx).await;
    }
    s.pumpe.abort();
}

// ─────────────────────── Court-Monitor-Nudge (A1) ─────────────────────────

/// Query der Monitor-Nudge-WS: optionale CourtID. Fehlt sie, abonniert der
/// Client Nudges ALLER Felder (Feld-Übersicht `overview.html`); ist sie
/// gesetzt, nur die dieses Felds (Court-Monitor `monitor.html`).
#[derive(serde::Deserialize)]
struct MonitorWsQuery {
    court: Option<i64>,
}

/// Upgrade der Court-Monitor-Nudge-WS (A1, ADR 0016). `valid_namespace`-Guard
/// wie die übrigen Namespace-Routen; kein `identify`-Handshake nötig (die
/// Anzeige liest nur, der Court steht im Query).
async fn monitor_ws(
    ws: WebSocketUpgrade,
    State(broker): State<Broker>,
    Path(ns): Path<String>,
    Query(q): Query<MonitorWsQuery>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let court = q.court;
    ws.max_message_size(WS_MAX_ANZEIGE)
        .max_frame_size(WS_MAX_ANZEIGE)
        .on_upgrade(move |socket| monitor_conn(socket, broker, ns, court))
        .into_response()
}

/// Eine Court-Monitor-Nudge-Verbindung (A1, ADR 0016). Analog zum LAN-Server:
/// nur winzige „Feld X geändert, seq N"-Signale; die Anzeige holt den
/// Vollstand über ihre bestehende Poll-Route (eine Datenquelle, kein
/// Flackern). Der Sender liegt ausschließlich im eigenen Namespace →
/// Namespace-Isolation strikt.
///
/// Angestoßen wird der Satzstand (`forward_score`) **und seit v0.9.238 die
/// Match-Zuweisung samt Räumung** (Spec monitor-livestand-push, S3): Die
/// Arme `MatchAssigned`/`MatchCleared` wecken das betroffene Feld, nachdem
/// der Zwischenstand steht — aber nur bei einem echten Wechsel, damit ein
/// Tablet-Reconnect die Anzeigen nicht ohne Anlass holen lässt.
async fn monitor_conn(mut socket: WebSocket, broker: Broker, ns: String, court: Option<i64>) {
    let (tx, mut rx, voll) = kanal(KANAL_ANZEIGE);
    // Nicht eingetragen (kein Host / Deckel erreicht) → Verbindung sofort
    // schließen, wie es der LAN-Server tut. Offen gehalten, würde sie durch
    // den Herzschlag als gesund gelten, ohne je einen Anstoß zu bekommen.
    if !subscribe_monitor(&broker, &ns, court, &tx).await {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    // Kürzerer Takt als bei den übrigen WS-Verbindungen (Spec
    // monitor-livestand-push, S6): Hier hängt nicht nur die Leitung daran,
    // sondern die Anzeige entscheidet an diesem Herzschlag, ob ihr
    // Push-Kanal lebt — und schaltet sonst auf den schnellen Poll zurück.
    let mut ping = tokio::time::interval(Duration::from_millis(relay_proto::MONITOR_HEARTBEAT_MS));
    // Verpasste Ticks nicht nachholen: Eine Verbindung, die lange im
    // `socket.send` geparkt war, schickte sonst beim Freiwerden alle
    // ausgefallenen Herzschläge am Stück — ausgerechnet an den langsamsten
    // Client. Gleiches Verhalten wie im LAN-Server.
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            // Kanal voll: Der Empfänger nimmt nicht schnell genug ab. Trennen
            // statt unbegrenzt zu puffern — er verbindet neu und bekommt den
            // frischen Stand.
            _ = voll.warten() => {
                tracing::warn!("Kanal voll – Monitor (Namespace '{kennung}') wird getrennt", kennung = kurz(&ns));
                break;
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(m) => { if socket.send(m).await.is_err() { break } }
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
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break }
                // Sichtbarer Herzschlag für die Anzeige (S6) — ohne
                // `court`-Feld, damit eine Seite aus einem älteren Stand ihn
                // folgenlos verwirft.
                let hb = relay_proto::monitor_heartbeat_frame(now_ms());
                if socket.send(Message::Text(hb.into())).await.is_err() { break }
            }
        }
    }
    unsubscribe_monitor(&broker, &ns, court, &tx).await;
}

/// Räumt einen Namespace weg, an dem nichts mehr hängt — und verabschiedet
/// dabei die Anzeigen, die noch daran hingen.
///
/// Ohne das Close blieben ihre Sende-Enden **still** in der verworfenen
/// Fassung liegen: Die Leitung wäre technisch offen, bekäme aber nie wieder
/// einen Anstoß, während der verbindungslokale Herzschlag sie für gesund
/// erklärt (Sicherheits-Review zu Spec monitor-livestand-push, S6). Vor S6
/// fiel so eine Anzeige mangels Anstößen von selbst auf den schnellen Poll
/// zurück, der Fehler blieb also folgenlos.
///
/// Das Close bringt sie über ihren Reconnect-Wächter zurück, sobald der Host
/// wieder da ist; bis dahin pollt sie und zeigt die Offline-Blende.
fn namespace_aufraeumen(map: &mut HashMap<String, Namespace>, ns: &str) {
    namespace_aufraeumen_um(map, ns, now_ms());
}

fn namespace_aufraeumen_um(map: &mut HashMap<String, Namespace>, ns: &str, jetzt: u64) {
    let Some(namespace) = map.get(ns) else {
        return;
    };
    if !namespace.is_empty_um(jetzt) {
        return;
    }
    let tschuess = Message::Close(None);
    for tx in namespace
        .monitor_subs
        .values()
        .flatten()
        .chain(namespace.monitor_subs_all.iter())
    {
        let _ = tx.send(tschuess.clone());
    }
    map.remove(ns);
}

/// Trägt eine Monitor-Verbindung als Nudge-Abonnent ein (A1). Legt den
/// Namespace **nicht** an, falls er fehlt: Ohne Host gibt es nichts zu
/// melden, und ein von Zuschauer-TVs erzeugter Namespace hätte keinen
/// Aufräum-Pfad.
///
/// **Liefert `false`, wenn nicht eingetragen wurde** (kein Namespace oder
/// Fan-out-Deckel erreicht) — der Aufrufer schließt die Verbindung dann.
/// Vorher blieb sie still offen, weil die Anzeige ohne echten Anstoß ohnehin
/// auf den schnellen Poll zurückfiel. Seit S6 (Spec monitor-livestand-push)
/// gilt das nicht mehr: Der Herzschlag entsteht **verbindungslokal** und
/// bescheinigt der Anzeige Gesundheit, auch wenn hier nie jemand eingetragen
/// wurde. Ein TV, das vor dem Turnier-PC hochfährt, hinge sonst den ganzen
/// Tag an einer Leitung ohne Anstöße (Sicherheits-Review 19.08.2026).
async fn subscribe_monitor(broker: &Broker, ns: &str, court: Option<i64>, tx: &Tx) -> bool {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(ns) else {
        return false;
    };
    // Fan-out-Deckel: über der Grenze nicht eintragen. Schützt Speicher +
    // Broadcast-Kosten je Namespace.
    let total = namespace.monitor_subs.values().map(Vec::len).sum::<usize>()
        + namespace.monitor_subs_all.len();
    if total >= MAX_MONITOR_SUBS {
        return false;
    }
    match court {
        Some(c) => namespace
            .monitor_subs
            .entry(c)
            .or_default()
            .push(tx.clone()),
        None => namespace.monitor_subs_all.push(tx.clone()),
    }
    true
}

/// Trägt eine Monitor-Verbindung wieder aus (Verbindungsende). Vergleicht per
/// `same_channel`, damit nur der eigene Sender verschwindet.
async fn unsubscribe_monitor(broker: &Broker, ns: &str, court: Option<i64>, tx: &Tx) {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(ns) else {
        return;
    };
    match court {
        Some(c) => {
            if let Some(list) = namespace.monitor_subs.get_mut(&c) {
                list.retain(|t| !t.same_channel(tx));
                if list.is_empty() {
                    namespace.monitor_subs.remove(&c);
                }
            }
        }
        None => namespace.monitor_subs_all.retain(|t| !t.same_channel(tx)),
    }
    namespace_aufraeumen(&mut map, ns);
}

/// Weckt die Monitor-Abonnenten eines Felds (A1, ADR 0016): erhöht die
/// pro-Court-Sequenz und schickt den winzigen Nudge an die Abonnenten GENAU
/// dieses Felds UND an die „alle Felder"-Abonnenten (Feld-Übersicht). Tote
/// Sender (Anzeige weg) werden ausgesiebt. Namespace-lokal — der Aufrufer
/// hält bereits den Namespace, ein Nudge verlässt ihn nie.
fn notify_monitor(namespace: &mut Namespace, court_id: i64) {
    let seq = {
        // Erstbelegung mit der Uhrzeit statt mit 0 (Spec
        // monitor-livestand-push, S4; gleich wie im Host): Die Zahl bleibt so
        // über Relay-Neustarts monoton. Sonst begänne sie nach einem Deploy
        // wieder klein, und eine Anzeige mit gemerktem `seq` verwürfe jeden
        // neuen Stand als veraltet, bis der Zähler den alten Wert überholt
        // hätte.
        let s = namespace.monitor_seq.entry(court_id).or_insert_with(now_ms);
        *s += 1;
        *s
    };
    // Ein Anstoß heißt: Die Übersicht sieht anders aus (Spec S9).
    namespace.bump_overview_rev();
    let nudge = text(&MonitorNudge {
        court: court_id,
        seq,
    });
    if let Some(list) = namespace.monitor_subs.get_mut(&court_id) {
        list.retain(|t| t.send(nudge.clone()).is_ok());
        if list.is_empty() {
            namespace.monitor_subs.remove(&court_id);
        }
    }
    namespace
        .monitor_subs_all
        .retain(|t| t.send(nudge.clone()).is_ok());
}

/// Erste Nachricht des Clients auf `/tl-ws`: der Zugang.
#[derive(Deserialize)]
struct TlWsAuth {
    #[serde(default)]
    token: String,
}

/// TL-Push-Kanal (Spec tl-web-push). Der Zugang kommt im ersten Frame
/// (`{"token":…}`) statt im Kopf oder Pfad: WebSockets aus dem Browser
/// tragen keine Header, und ein Zugang im Pfad landete in
/// nginx-Zugriffsprotokollen. Vor erfolgreicher Prüfung sendet der Relay
/// nichts — auch keinen Grund.
async fn tl_ws_route(ws: WebSocketUpgrade, State(broker): State<Broker>) -> impl IntoResponse {
    ws.max_message_size(WS_MAX_ANZEIGE)
        .max_frame_size(WS_MAX_ANZEIGE)
        .on_upgrade(move |socket| tl_ws_conn(socket, broker))
}

/// Wie viele Verbindungen gerade auf ihren Zugangs-Frame warten. Der
/// Relay steht im Internet: Ohne Deckel könnte jeder beliebig viele
/// Verbindungen öffnen und je einen Task samt Socket binden, ohne je
/// einen Zugang zu zeigen (Review-Fund 18.08.2026). Die Grenze ist
/// bewusst großzügig — sie soll Missbrauch bremsen, nicht ein Turnier
/// beim gleichzeitigen Neuladen aller Geräte behindern.
static TL_WS_VORAUTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_TL_WS_VORAUTH: usize = 64;

/// Zählt eine wartende Vor-Auth-Verbindung und gibt den Platz beim
/// Verlassen des Gültigkeitsbereichs sicher wieder frei — auch bei
/// vorzeitigem `return`.
struct VorAuthPlatz;

impl Drop for VorAuthPlatz {
    fn drop(&mut self) {
        TL_WS_VORAUTH.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

async fn tl_ws_conn(mut socket: WebSocket, broker: Broker) {
    if TL_WS_VORAUTH.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= MAX_TL_WS_VORAUTH {
        TL_WS_VORAUTH.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    let platz = VorAuthPlatz;
    // Fünf Sekunden reichen für einen Frame, den der Client unmittelbar
    // nach `open` sendet — je kürzer, desto weniger lässt sich hier
    // festhalten.
    let erste = tokio::time::timeout(Duration::from_secs(5), socket.recv()).await;
    let token = match erste {
        Ok(Some(Ok(Message::Text(text)))) => {
            // Wie im HTTP-Pfad auf 256 Zeichen gekappt (`bearer`).
            let roh: String = text.chars().take(4096).collect();
            serde_json::from_str::<TlWsAuth>(&roh)
                .map(|a| a.token.chars().take(256).collect::<String>())
                .unwrap_or_default()
        }
        _ => String::new(),
    };
    // Zugang prüfen wie die HTTP-Routen: Ein unbekannter oder ein Zugang
    // ohne verbundenen Host bekommt keinen Kanal. Der Unterschied
    // „Host weg" vs. „unbekannt" spielt hier keine Rolle — beide Male
    // bleibt die Seite bei ihrem Poll, der die Lage sauber meldet
    // (503 vs. 401).
    let ns = match tl_access_state(&broker, &token).await {
        TlAccess::Ok { ns, .. } => ns,
        _ => {
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
    };
    // Ab hier ist der Zugang geprüft — der Vor-Auth-Platz wird frei.
    drop(platz);
    let (tx, mut rx, voll) = kanal(KANAL_ANZEIGE);
    // Abo eintragen; über dem Deckel bleibt die Verbindung ungenutzt und
    // die Seite bedient sich aus ihrem Poll-Fallback.
    {
        let mut map = broker.namespaces.lock().await;
        // Kein `await`, solange die Broker-Sperre steht: Ein Client, der
        // sein Empfangsfenster zuhält, blockierte damit ALLE Turniere auf
        // diesem Relay (Review-Fund 18.08.2026) — deshalb erst die Sperre
        // fallen lassen, dann schließen.
        let Some(namespace) = map.get_mut(&ns) else {
            drop(map);
            let _ = socket.send(Message::Close(None)).await;
            return;
        };
        if namespace.tl_subs.len() >= MAX_TL_SUBS {
            drop(map);
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
        namespace.tl_subs.push(tx.clone());
        // Aktuellen Stand sofort melden: Eine Revision, die während des
        // Verbindens durchrutschte, läge sonst bis zum Fallback-Poll.
        if let Some((rev, _)) = namespace.tl_state.as_ref() {
            let _ = tx.send(Message::Text(format!("{{\"rev\":{rev}}}").into()));
        }
    }
    let mut ping = tokio::time::interval(HEARTBEAT);
    loop {
        tokio::select! {
            // Kanal voll: Der Empfänger nimmt nicht schnell genug ab. Trennen
            // statt unbegrenzt zu puffern — er verbindet neu und bekommt den
            // frischen Stand.
            _ = voll.warten() => {
                tracing::warn!("Kanal voll – Turnierleitungs-Seite wird getrennt");
                break;
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(m) => { if socket.send(m).await.is_err() { break } }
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
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break }
            }
        }
    }
    // Verbindungsende: Abo austragen (per `same_channel`, nur das eigene).
    let mut map = broker.namespaces.lock().await;
    if let Some(namespace) = map.get_mut(&ns) {
        namespace.tl_subs.retain(|t| !t.same_channel(&tx));
        namespace_aufraeumen(&mut map, &ns);
    }
}

/// Weckt die TL-Push-Abonnenten eines Turniers (Spec tl-web-push):
/// `{"rev":n}` — nur die Nummer, nie Daten. Tote Sender werden
/// ausgesiebt. Namespace-lokal wie [`notify_monitor`]; der Aufrufer hält
/// den Namespace bereits.
fn notify_tl(namespace: &mut Namespace, rev: u64) {
    let nudge = Message::Text(format!("{{\"rev\":{rev}}}").into());
    namespace.tl_subs.retain(|t| t.send(nudge.clone()).is_ok());
}

/// Ergebnis eines Tablet-Verbindungsversuchs an einem Feld.
enum AttachResult {
    /// Das Tablet schiedst dieses Feld nun aktiv.
    Active,
    /// Das Feld ist belegt – das Tablet bleibt passiv (Übernahme möglich).
    Occupied,
    /// Abgewiesen, weil ein Limit erreicht ist.
    Rejected,
}

/// Liefert den bekannten Feldnamen (Anzeige) eines Felds im Namespace –
/// leer, solange der Host noch kein Frame für dieses Feld geschickt hat.
fn label_of(namespace: &Namespace, court_id: i64) -> String {
    namespace
        .court_labels
        .get(&court_id)
        .cloned()
        .unwrap_or_default()
}

/// Cloud-Pendant zur reinen `reconnect_decision` (state.rs, A2 / ADR 0017):
/// bestimmt, ob ein (re)verbindendes Tablet der AUTORITÄTS-Halter ist und
/// seinen lokalen Stand durchsetzen darf (`true`) oder den mitgeschickten
/// `state` adoptiert (`false`). Der Relay kennt den Slot-Halter über
/// `tablet_devices`.
///
/// `owner_device` = aktuell eingetragener Halter VOR diesem (Re-)Attach
/// (`None` = Feld frei). `owner_scored` = hat dieser Halter seit seiner
/// Übernahme gezählt.
///
/// Regeln identisch zu `reconnect_decision`:
/// - `finalized` → `false` (Hand-Ergebnis nicht überbügeln).
/// - Feld frei ODER Halter == Rückkehrer → `true` (Reclaimer ist die Wahrheit).
/// - Fremder Halter UND `owner_scored` → `false` (legitimer Übernehmer gewinnt).
/// - Fremder Halter OHNE Score → `true` (Rückkehrer gewinnt deterministisch).
///
/// KONSERVATIV (Cloud-Besonderheit): Der Relay hat KEIN per-Claim-Flag wie der
/// Host. Er leitet `owner_scored` aus `court_scores` ab (liegt ein nicht-leerer
/// Live-Stand am Feld, gilt der Halter als „hat gezählt"). Im Zweifel wird
/// `owner_scored = true` gewählt — dann tritt der Rückkehrer zurück und ein
/// legitimer Übernehmer wird NIE überschrieben (das Ziel der Konfliktregel;
/// der bewusste stille Verlierer ist der Rückkehrer, nicht der Übernehmer).
fn relay_reconnect_authoritative(
    returning_device: &str,
    owner_device: Option<&str>,
    owner_scored: bool,
    finalized: bool,
) -> bool {
    // Regel b (A2 / ADR 0017): `finalized` reist vom Host im MatchBrief zum
    // Relay (BTP-Wahrheit, in `court_matches` gespeichert); ist das Match
    // finalisiert, überbügelt kein zurückkehrendes Tablet das Hand-Ergebnis.
    if finalized {
        return false;
    }
    match owner_device {
        None => true,
        Some(dev) if dev == returning_device => true,
        Some(_) if owner_scored => false,
        Some(_) => true,
    }
}

/// Versucht, ein Tablet als aktiv schiedsendes Gerät an einem Feld (per
/// CourtID) zu registrieren. Ist das Feld schon belegt, bleibt das Tablet
/// passiv.
async fn attach_tablet(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    device_id: &str,
    tx: &Tx,
) -> AttachResult {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = namespace_holen_oder_anlegen(&mut map, ns) else {
        tracing::warn!(
            "Namespace-Limit erreicht – Tablet für '{kennung}' abgewiesen",
            kennung = kurz(ns)
        );
        return AttachResult::Rejected;
    };
    if !namespace.feld_erlaubt(ns, court_id) {
        // Kein Eintrag entstanden — ein eben angelegter leerer Namespace
        // darf nicht stehen bleiben.
        namespace_aufraeumen(&mut map, ns);
        return AttachResult::Rejected;
    }
    if namespace.tablets.contains_key(&court_id) {
        // Reconnect-Erkennung: Meldet sich DASSELBE Gerät erneut (tote
        // Vorgänger-Session nach Netz-Abriss), löst es seine alte Session
        // nahtlos ab — kein „Feld belegt"-Overlay fürs eigene Gerät.
        // Leere Kennungen (alte Tablet-Seiten) zählen nie als „dasselbe".
        let same_device = !device_id.is_empty()
            && namespace.tablet_devices.get(&court_id).map(String::as_str) == Some(device_id);
        if !same_device {
            return AttachResult::Occupied;
        }
        if let Some(old) = namespace.tablets.remove(&court_id) {
            let _ = old.send(text(&ServerMsg::SessionSuperseded));
        }
        tracing::info!(
            "Feld {court_id} (Namespace '{kennung}'): Reconnect desselben Geräts",
            kennung = kurz(ns)
        );
    }
    if namespace.tablets.len() >= MAX_TABLETS_PER_NS {
        tracing::warn!(
            "Namespace '{kennung}' am Tablet-Limit – Feld {court_id} abgewiesen",
            kennung = kurz(ns)
        );
        return AttachResult::Rejected;
    }
    // A2 / ADR 0017: Den Slot-Halter VOR dem Überschreiben festhalten — die
    // Konfliktregel braucht den Zustand von vorher (nach dem `insert` sind wir
    // selbst der Halter). `owner_scored` konservativ aus `court_scores`.
    let prev_owner_device = namespace.tablet_devices.get(&court_id).cloned();
    let owner_scored = namespace
        .court_scores
        .get(&court_id)
        .is_some_and(|s| !s.is_empty());
    // A2 / ADR 0017, Regel b: Der Host reicht `finalized` im MatchBrief mit
    // (BTP-Wahrheit); der Relay hat es im zuletzt zugewiesenen Match des Felds
    // (`court_matches`). Ist das Match finalisiert, tritt der Rückkehrer
    // zurück → authoritative=false (Hand-Ergebnis nicht überbügeln).
    let finalized = namespace
        .court_matches
        .get(&court_id)
        .is_some_and(|m| m.finalized);
    // A2 / ADR 0017: Ownership-Modus? Der Host reicht den Legacy-Schalter über
    // `HostFrame::Courts` durch. Im Legacy-Modus meldet der Relay
    // `ownership_active=false`, worauf das Tablet seine rev-Logik nutzt
    // (Laufzeit-Rollback auch im Cloud-Modus).
    let ownership = !namespace.reconnect_legacy_rev;
    namespace.tablets.insert(court_id, tx.clone());
    namespace
        .tablet_devices
        .insert(court_id, device_id.to_string());
    // Laufenden Spielstand auch beim NORMALEN Verbinden wiederherstellen
    // (Crash/Ersatz-Tablet) – nicht nur bei Übernahme. Das Tablet behält ihn
    // nur, wenn die matchId zum gleich gepushten Match passt, sonst überschreibt
    // der Host das Feld (kein Wiederaufleben eines alten Stands).
    //
    // Diagnose (14.06.-Vorfall: Ersatz-Tablet sprang auf 0:0): explizit
    // protokollieren, ob beim (Neu-)Verbinden ein gespeicherter Stand
    // wiederhergestellt wurde oder das Feld ohne Stand startet.
    if let Some(state) = namespace.court_state.get(&court_id) {
        let len = state.len();
        // A2 / ADR 0017: Autorität nach dem Slot-Halter bestimmen. „Feld frei"
        // und „dasselbe Gerät reclaimt" ergeben authoritative=true. Erreichbar
        // ist hier aber AUCH der fremde Halter: ist dessen Tablet-Session tot
        // (`tablets`-Eintrag weg), `tablet_devices` nennt ihn aber noch, kommt
        // ein ANDERES Gerät bis hierher — dann liefert `relay_reconnect_
        // authoritative` korrekt authoritative=false (adoptieren, nicht
        // überschreiben). Genau das ist der wichtige Cloud-Reconnect-Pfad.
        // Der Relay führt keine Epoch → owner_epoch=0. `ownership_active`
        // spiegelt den durchgereichten Legacy-Schalter.
        let authoritative = relay_reconnect_authoritative(
            device_id,
            prev_owner_device.as_deref(),
            owner_scored,
            finalized,
        );
        let _ = tx.send(text(&ServerMsg::StateRestore {
            state: state.clone(),
            ownership_active: ownership,
            authoritative,
            owner_epoch: 0,
            owner_device: device_id.to_string(),
        }));
        tracing::info!(
            "Feld {court_id} (Namespace '{kennung}'): StateRestore gesendet ({len} Bytes)",
            kennung = kurz(ns)
        );
    } else {
        tracing::info!(
            "Feld {court_id} (Namespace '{kennung}'): kein gespeicherter Stand – Tablet startet bei 0:0", kennung = kurz(ns));
    }
    let court_label = label_of(namespace, court_id);
    if let Some(host) = &namespace.host {
        let _ = host.send_nachrangig(text(&RelayFrame::TabletConnected {
            court_id,
            court_label,
        }));
    }
    AttachResult::Active
}

/// Übernimmt ein belegtes Feld für ein bisher passives Tablet – das
/// zuvor aktive Tablet wird mit `SessionSuperseded` gesperrt.
///
/// `false`, wenn die Übernahme nicht stattfand (Namespace-, Tablet- oder
/// Feld-Deckel). Bisher legte sie den Namespace ohne jede Prüfung an.
async fn take_over_court(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    device_id: &str,
    tx: &Tx,
) -> bool {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = namespace_holen_oder_anlegen(&mut map, ns) else {
        tracing::warn!(
            "Namespace-Limit erreicht – Übernahme für '{kennung}' abgewiesen",
            kennung = kurz(ns)
        );
        return false;
    };
    let neu_belegt = !namespace.tablets.contains_key(&court_id);
    if !namespace.feld_erlaubt(ns, court_id)
        || (neu_belegt && namespace.tablets.len() >= MAX_TABLETS_PER_NS)
    {
        namespace_aufraeumen(&mut map, ns);
        return false;
    }
    if let Some(old) = namespace.tablets.insert(court_id, tx.clone()) {
        let _ = old.send(text(&ServerMsg::SessionSuperseded));
    }
    namespace
        .tablet_devices
        .insert(court_id, device_id.to_string());
    // A2 / ADR 0017: Ownership-Modus? (Legacy-Schalter des Hosts, durchgereicht
    // über `HostFrame::Courts`.) Im Legacy-Modus meldet der Relay
    // `ownership_active=false`, worauf das Tablet seine rev-Logik nutzt.
    let ownership = !namespace.reconnect_legacy_rev;
    // Laufenden Spielstand an das übernehmende Tablet übergeben.
    if let Some(state) = namespace.court_state.get(&court_id) {
        let len = state.len();
        // A2 / ADR 0017: Eine BEWUSSTE Übernahme adoptiert den laufenden Stand
        // des Felds — das übernehmende Gerät hat keine eigene „lokale Wahrheit".
        // Daher authoritative=false (adoptieren); konservativ, damit ein
        // frisch übernehmendes Tablet den Live-Stand nie überschreibt.
        let _ = tx.send(text(&ServerMsg::StateRestore {
            state: state.clone(),
            ownership_active: ownership,
            authoritative: false,
            owner_epoch: 0,
            owner_device: device_id.to_string(),
        }));
        tracing::info!(
            "Feld {court_id} (Namespace '{kennung}'): Übernahme – StateRestore gesendet ({len} Bytes)", kennung = kurz(ns));
    } else {
        tracing::info!(
            "Feld {court_id} (Namespace '{kennung}'): Übernahme ohne gespeicherten Stand",
            kennung = kurz(ns)
        );
    }
    let court_label = label_of(namespace, court_id);
    if let Some(host) = &namespace.host {
        let _ = host.send_nachrangig(text(&RelayFrame::TabletConnected {
            court_id,
            court_label,
        }));
    }
    true
}

/// Ist `tx` noch das am Feld eingetragene (aktive) Tablet? Nach einem
/// Reconnect-Reclaim lebt die abgelöste Session evtl. noch kurz weiter —
/// ihre nachlaufenden Frames dürfen Cache und Host nicht mehr mit dem
/// ALTEN Stand füttern (sonst kehrt genau der überbügelte Stand zurück,
/// den die Reconnect-Logik verhindert).
fn is_holder(namespace: &Namespace, court_id: i64, tx: &Tx) -> bool {
    namespace
        .tablets
        .get(&court_id)
        .map(|t| t.same_channel(tx))
        .unwrap_or(false)
}

/// Speichert den gespiegelten Spielzustand des aktiven Tablets am Feld.
async fn store_court_state(broker: &Broker, ns: &str, court_id: i64, state: String, tx: &Tx) {
    let mut map = broker.namespaces.lock().await;
    if let Some(namespace) = map.get_mut(ns) {
        if !is_holder(namespace, court_id, tx) {
            return;
        }
        // Zu groß: verwerfen — aber nicht mehr still (Spec tablet-stand-
        // robust). Erst NACH der Halter-Prüfung, damit ein Fremder ohne Feld
        // keine Logzeilen erzeugen kann.
        if state.len() > MAX_STATE_LEN {
            namespace.melde_state_ueber_deckel(ns, court_id, state.len(), "Tablet");
            return;
        }
        // Stale-Filter (A4): Ein State des ALTEN Matches darf den beim
        // Match-Wechsel geleerten Cache nicht wieder befüllen — sonst
        // bekäme ein übernehmendes Gerät das falsche Spiel.
        if let Some(state_match) = relay_proto::state_sync_match_id(&state) {
            if !match_id_matches_court(namespace, court_id, state_match) {
                tracing::info!(
                    "State von Feld {court_id} verworfen: Tablet-State trägt Match \
                     {state_match}, Feld hat ein anderes (Namespace '{kennung}')",
                    kennung = kurz(ns)
                );
                return;
            }
        }
        // Bei echter Änderung anstoßen (Review-Fund 20.08.2026). Dieser
        // Zustand trägt Aufschlag, Pause und Behandlung; er steht **nicht** in
        // der `/health`-Übersicht, aber im `MonitorState` des festen
        // Feld-Monitors. Bisher stieß er gar nicht an und erschien nur, wenn
        // zufällig ein Score-Frame hinterherkam — nach einem Reconnect etwa.
        // Genau diesen Zufalls-Träger nimmt die Entprellung von
        // `forward_score` weg, also holt der Zustand seinen Anstoß jetzt
        // selbst. Eine begonnene Pause erscheint damit sofort statt erst beim
        // nächsten Sicherheits-Abruf, der im Push-Betrieb bewusst langsam ist.
        let neu = namespace.court_state.get(&court_id) != Some(&state);
        // Über Kreuz (Spec tablet-stand-robust, Regel A; ADR 0083): Der Host
        // bekommt jeden angenommenen Zustand eines Cloud-Tablets. Sonst
        // kennte ihn nur der Relay — ein LAN-Tablet, das dieses Feld
        // übernimmt, begänne ohne Undo und Verlauf, und ein Relay-Neustart
        // löschte die einzige Kopie. Nur bei echter Änderung; ohne Host
        // entfällt es (er holt nichts nach — dafür gibt es die Host-Sätze).
        // Gebremst (`host_weitergabe_erlaubt`): Fällt ein Zustand der Bremse
        // zum Opfer, bringt ihn der nächste Punkt nach — der Host hält bis
        // dahin den vorigen.
        if neu && namespace.host.is_some() && host_weitergabe_erlaubt(namespace, court_id) {
            let match_id = namespace
                .court_matches
                .get(&court_id)
                .map_or(0, |m| m.match_id);
            if let Some(host) = namespace.host.as_ref() {
                let _ = host.send_nachrangig(text(&RelayFrame::StateSync {
                    court_id,
                    match_id,
                    state: state.clone(),
                }));
            }
        }
        namespace
            .tablet_state_seit
            .insert(court_id, std::time::Instant::now());
        namespace.set_court_state(court_id, state);
        if neu {
            notify_monitor(namespace, court_id);
        }
    }
}

/// Entfernt das Tablet wieder – nur, wenn der eingetragene Sender noch
/// unserer ist (ein Reconnect auf dasselbe Feld darf nichts wegräumen).
///
/// Liefert, ob diese Sitzung das Feld hielt (und also etwas gelöst wurde).
async fn detach_tablet(broker: &Broker, ns: &str, court_id: i64, tx: &Tx) -> bool {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(ns) else {
        return false;
    };
    let still_ours = namespace
        .tablets
        .get(&court_id)
        .map(|t| t.same_channel(tx))
        .unwrap_or(false);
    if still_ours {
        namespace.tablets.remove(&court_id);
        namespace.tablet_devices.remove(&court_id);
        // Der Merker „zu großer Stand schon gemeldet" gilt der Sitzung
        // dieses Tablets — sonst sammelte er über Reconnects mit immer neuen
        // Feld-Kennungen Einträge an (Sicherheits-Review 11.11.2026).
        namespace.state_deckel_gemeldet.remove(&court_id);
        namespace.tablet_state_seit.remove(&court_id);
        namespace.state_weitergabe.remove(&court_id);
        // Stand, Sätze und Zähler eines Felds, das der Host nicht kennt,
        // gehen mit dem Tablet. Für host-bekannte Felder bleibt alles
        // liegen: Der gesicherte Stand ist genau das, was ein Ersatzgerät
        // nach dem Ausfall dieses Tablets bekommt.
        namespace.feld_raeumen_wenn_unbekannt(court_id);
        let court_label = label_of(namespace, court_id);
        if let Some(host) = &namespace.host {
            let _ = host.send_nachrangig(text(&RelayFrame::TabletDisconnected {
                court_id,
                court_label,
            }));
        }
    }
    namespace_aufraeumen(&mut map, ns);
    still_ours
}

/// Hält die Verbindung `tx` dieses Feld gerade?
async fn haelt_feld(broker: &Broker, ns: &str, court_id: i64, tx: &Tx) -> bool {
    let map = broker.namespaces.lock().await;
    map.get(ns).is_some_and(|n| is_holder(n, court_id, tx))
}

/// Holt den Namespace oder legt ihn an — nie über [`MAX_NAMESPACES`] hinaus.
fn namespace_holen_oder_anlegen<'a>(
    map: &'a mut HashMap<String, Namespace>,
    ns: &str,
) -> Option<&'a mut Namespace> {
    if !map.contains_key(ns) && map.len() >= MAX_NAMESPACES {
        return None;
    }
    Some(map.entry(ns.to_string()).or_insert_with(Namespace::new))
}

/// Kürzt die Geräte-Kennung eines Tablets auf [`MAX_GERAETE_KENNUNG`]
/// Zeichen (an einer Zeichengrenze).
fn kuerze_kennung(kennung: String) -> String {
    if kennung.chars().count() <= MAX_GERAETE_KENNUNG {
        return kennung;
    }
    kennung.chars().take(MAX_GERAETE_KENNUNG).collect()
}

/// Passt die vom Tablet gemeldete Match-ID zum aktuellen Court-Match?
/// `match_id == 0` (alte Tablet-Seite ohne das Feld) → kein Filter,
/// Verhalten wie vor dem Feature. Nennt das Tablet ein Match, wird
/// verworfen, wenn der Relay fürs Feld ein ANDERES kennt — **oder gar
/// keins**: Nach `MatchCleared` (Feld frei) ist ein Frame mit Match-ID
/// per Definition ein Nachzügler des alten Spiels und darf den gerade
/// geleerten Cache nicht wieder befüllen (A4-Review-Befund). Gefahrlos,
/// weil `MatchAssigned` den Cache füllt, BEVOR das Tablet die Zuweisung
/// sieht — ein legitimes neues Match ist hier immer schon bekannt.
/// Riegel 2 (Spec tablet-stand-robust, „über Kreuz"): So lange nach dem
/// letzten Zustand eines Cloud-Tablets überschreibt der Spiegel des Hosts
/// ihn nicht. Bewusst **zeitlich begrenzt** statt „solange das Tablet
/// angemeldet ist": Ein Cloud-Tablet, das nur noch verbunden herumliegt,
/// während ein LAN-Tablet das Feld übernommen hat, fröre sonst den Zustand
/// im Relay ein — Cloud-Monitore zeigten dann dauerhaft den alten Aufschlag
/// (Review-Fund 11.11.2026). Das Echo des Hosts kommt binnen Sekunden; ein
/// Spiegel nach dieser Frist ist ein neuer Zustand aus dem Hallennetz.
const RIEGEL2_FENSTER: Duration = Duration::from_secs(15);

/// Wie viele Zustände je Feld der Relay in einem Schwung an den Host
/// weiterreicht, und wie schnell das Kontingent nachwächst. Ein Zähl-Tablet
/// spiegelt einmal je Punkt (gesperrt für 0,7 s) — es kommt nie an die
/// Grenze. Ein Gerät, das Zustände im Dauerfeuer schickt, belastete vorher
/// nur den Relay; ohne Bremse träfe jedes davon mit bis zu 64 KiB den
/// Turnier-PC (Sicherheits-Review 11.11.2026).
const STATE_WEITERGABE_SCHWUNG: f64 = 6.0;
const STATE_WEITERGABE_JE_SEKUNDE: f64 = 2.0;

/// Darf jetzt ein Zustand dieses Felds an den Host? Eimer-Verfahren je Feld;
/// verbraucht bei „ja" eine Einheit.
fn host_weitergabe_erlaubt(namespace: &mut Namespace, court_id: i64) -> bool {
    let jetzt = std::time::Instant::now();
    namespace
        .state_weitergabe
        .entry(court_id)
        .or_insert_with(|| Eimer::voll(STATE_WEITERGABE_SCHWUNG, jetzt))
        .nimm(STATE_WEITERGABE_SCHWUNG, STATE_WEITERGABE_JE_SEKUNDE, jetzt)
}

/// Wie lange der Relay einen kompletten Abgleich für das Spiel durchreicht,
/// das gerade vom Feld gegangen ist. Gleich lang wie das Fenster des Hosts
/// (`NACHZUEGLER_FENSTER` in `tablet/state.rs`) — der Host prüft selbst
/// noch einmal, der Relay bleibt Briefträger.
const VOR_MATCH_FENSTER: Duration = Duration::from_secs(120);

/// Darf ein **kompletter** Abgleich (`rally_sync`, `match_event_sync`) für
/// `match_id` an den Host? Ja fürs Spiel auf dem Feld — und für das Spiel,
/// das eben erst von diesem Feld gegangen ist: Der Abgleich reist über den
/// WebSocket, das Ergebnis über HTTP, und nach einem Abriss kommt der
/// Abgleich oft erst an, wenn der Host das Feld schon geräumt hat.
/// Einzelne Ballwechsel und Einzel-Ereignisse fragen hier **nicht**.
fn sync_darf_durch(namespace: &Namespace, court_id: i64, match_id: i64) -> bool {
    if match_id_matches_court(namespace, court_id, match_id) {
        return true;
    }
    matches!(
        namespace.vor_match.get(&court_id),
        Some((mid, seit)) if *mid == match_id && seit.elapsed() < VOR_MATCH_FENSTER
    )
}

fn match_id_matches_court(namespace: &Namespace, court_id: i64, match_id: i64) -> bool {
    if match_id == 0 {
        return true;
    }
    match namespace.court_matches.get(&court_id) {
        Some(current) => current.match_id == match_id,
        None => false,
    }
}

/// Leitet einen Live-Score von einem Tablet an den Host weiter und merkt
/// ihn zugleich für die Court-Monitor-Anzeige.
#[allow(clippy::too_many_arguments)]
async fn forward_score(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    score_a: i64,
    score_b: i64,
    sets_history: Vec<SetAb>,
    match_id: i64,
    play_started: bool,
    tx: &Tx,
) {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(ns) else {
        return;
    };
    if !is_holder(namespace, court_id, tx) {
        return;
    }
    // Stale-Filter (Turnier-Befund HM-03): Ein nach Doze/Reconnect noch
    // im ALTEN Spiel hängendes Tablet darf den beim Match-Wechsel frisch
    // geleerten Score-Cache nicht wieder mit dem alten Stand befüllen.
    if !match_id_matches_court(namespace, court_id, match_id) {
        tracing::info!(
            "Score von Feld {court_id} verworfen: Tablet zählt Match {match_id}, \
             Feld hat ein anderes (Namespace '{kennung}')",
            kennung = kurz(ns)
        );
        return;
    }
    // Vollständige Satzliste (abgeschlossene Sätze + laufender Satz) für
    // die Court-Monitor-Anzeige merken.
    let mut sets = sets_history.clone();
    sets.push(SetAb {
        a: score_a,
        b: score_b,
    });
    // Nur bei echter Änderung anstoßen. Ein Tablet, das denselben Stand erneut
    // meldet — nach einem Reconnect, oder weil es seinen Zustand periodisch
    // spiegelt —, weckte sonst alle Anzeigen der Halle und verwarf ihren
    // Zwischenspeicher, ohne dass sich ein einziges Zeichen geändert hätte.
    // Damit ließe sich der Gewinn aus S9 gezielt aushebeln (Sicherheits-Review
    // 20.08.2026). Die Arme `MatchAssigned`/`MatchCleared` prüfen aus demselben
    // Grund längst auf einen sichtbaren Wechsel.
    let neu = namespace.court_scores.get(&court_id) != Some(&sets);
    namespace.court_scores.insert(court_id, sets);
    // Niedrig-latente Anzeige (A1, ADR 0016): Court-Monitor + Feld-Übersicht
    // dieses Namespace sofort anstoßen, statt auf ihren nächsten Poll zu
    // warten. Muss NACH dem Cache-Insert stehen, damit der ausgelöste
    // Poll-`fetch` bereits den neuen Stand sieht.
    if neu {
        notify_monitor(namespace, court_id);
    }
    let court_label = label_of(namespace, court_id);
    if let Some(host) = &namespace.host {
        let _ = host.send_nachrangig(text(&RelayFrame::ScoreUpdate {
            court_id,
            court_label,
            score_a,
            score_b,
            sets_history,
            match_id,
            play_started,
        }));
    }
}

/// Leitet den Akkustand eines Tablets an den Host weiter.
async fn forward_battery(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    percent: i64,
    charging: bool,
    tx: &Tx,
) {
    let map = broker.namespaces.lock().await;
    if let Some(namespace) = map.get(ns) {
        // Nur der Halter: Ein wartendes oder verdrängtes Tablet meldete sonst
        // seinen Akku als den des zählenden Geräts.
        if !is_holder(namespace, court_id, tx) {
            return;
        }
        let court_label = label_of(namespace, court_id);
        if let Some(host) = namespace.host.as_ref() {
            let _ = host.send_nachrangig(text(&RelayFrame::Battery {
                court_id,
                court_label,
                percent,
                charging,
            }));
        }
    }
}

/// Leitet den Meldungs-Zustand eines Felds an den Host weiter.
/// Einen Ballwechsel an den Host durchreichen (Punktverlauf, ADR 0014).
/// Halter- und Stale-Prüfung wie beim Score; interpretiert wird beim Host.
#[allow(clippy::too_many_arguments)]
async fn forward_rally(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    match_id: i64,
    set: i64,
    n: i64,
    winner: String,
    score_a: i64,
    score_b: i64,
    tx: &Tx,
) {
    // Der Gewinner ist ein einzelnes 'A'/'B' — alles Längere ist kein
    // legitimes Tablet und wird gar nicht erst transportiert.
    if winner.len() > 1 {
        return;
    }
    let map = broker.namespaces.lock().await;
    let Some(namespace) = map.get(ns) else {
        return;
    };
    if !is_holder(namespace, court_id, tx) {
        return;
    }
    if !match_id_matches_court(namespace, court_id, match_id) {
        return;
    }
    if let Some(host) = namespace.host.as_ref() {
        let _ = host.send_nachrangig(text(&RelayFrame::Rally {
            court_id,
            match_id,
            set,
            n,
            winner,
            score_a,
            score_b,
        }));
    }
}

/// Ein Zettel-Ereignis an den Host durchreichen (ADR 0037).
///
/// Der Relay bleibt Briefträger — er prüft Gültigkeit, Halter, Stale und
/// Größe, deutet aber nichts. Karten sind Sanktionsdaten; sie werden hier
/// **nicht** vorgehalten und **nicht** geloggt.
async fn forward_match_event(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    match_id: i64,
    event: relay_proto::MatchEvent,
    tx: &Tx,
) {
    if !event.is_valid() {
        return;
    }
    let map = broker.namespaces.lock().await;
    let Some(namespace) = map.get(ns) else {
        return;
    };
    if !is_holder(namespace, court_id, tx) {
        return;
    }
    if !match_id_matches_court(namespace, court_id, match_id) {
        return;
    }
    if let Some(host) = namespace.host.as_ref() {
        let _ = host.send_nachrangig(text(&RelayFrame::MatchEvent {
            court_id,
            match_id,
            event,
        }));
    }
}

/// Einen kompletten Ereignis-Abgleich an den Host durchreichen (ADR 0038).
///
/// Deckel wie beim Verlaufs-Resync, nur mit den **eigenen** Konstanten des
/// Zettels (`MAX_EVENTS_PER_MATCH` über `match_events_valid`,
/// `MAX_SHEET_LEN`): Ein Ereignis-Schwall darf den Punktverlauf nicht
/// verdrängen, deshalb teilen sich die beiden Ströme keinen Deckel
/// (ADR 0037). Ein überlanger Abgleich wird verworfen statt gekürzt.
async fn forward_match_event_sync(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    match_id: i64,
    events: Vec<relay_proto::MatchEvent>,
    tx: &Tx,
) {
    if !relay_proto::match_events_valid(&events) {
        return;
    }
    if serde_json::to_string(&events)
        .map(|json| json.len() > relay_proto::MAX_SHEET_LEN)
        .unwrap_or(true)
    {
        return;
    }
    let map = broker.namespaces.lock().await;
    let Some(namespace) = map.get(ns) else {
        return;
    };
    if !is_holder(namespace, court_id, tx) {
        return;
    }
    if !sync_darf_durch(namespace, court_id, match_id) {
        return;
    }
    if let Some(host) = namespace.host.as_ref() {
        let _ = host.send_nachrangig(text(&RelayFrame::MatchEventSync {
            court_id,
            match_id,
            events,
        }));
    }
}

/// Einen Verlaufs-Resync an den Host durchreichen. Der Relay prüft nur die
/// geteilten Deckel (`MatchTimeline::is_valid`, `MAX_TIMELINE_LEN`) — ein
/// überlanger Sync wird verworfen statt gespeichert (Cloud-DoS-Riegel).
async fn forward_rally_sync(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    match_id: i64,
    timeline: relay_proto::MatchTimeline,
    tx: &Tx,
) {
    if !timeline.is_valid() {
        return;
    }
    if serde_json::to_string(&timeline)
        .map(|json| json.len() > relay_proto::MAX_TIMELINE_LEN)
        .unwrap_or(true)
    {
        return;
    }
    let map = broker.namespaces.lock().await;
    let Some(namespace) = map.get(ns) else {
        return;
    };
    if !is_holder(namespace, court_id, tx) {
        return;
    }
    if !sync_darf_durch(namespace, court_id, match_id) {
        return;
    }
    if let Some(host) = namespace.host.as_ref() {
        let _ = host.send_nachrangig(text(&RelayFrame::RallySync {
            court_id,
            match_id,
            timeline,
        }));
    }
}

async fn forward_alert(
    broker: &Broker,
    ns: &str,
    court_id: i64,
    injury: bool,
    official: bool,
    tx: &Tx,
) {
    let map = broker.namespaces.lock().await;
    let Some(namespace) = map.get(ns) else {
        return;
    };
    if !is_holder(namespace, court_id, tx) {
        return;
    }
    let court_label = label_of(namespace, court_id);
    if let Some(host) = namespace.host.as_ref() {
        let _ = host.send_nachrangig(text(&RelayFrame::Alert {
            court_id,
            court_label,
            injury,
            official,
        }));
    }
}

// ─────────────────────────────── Host-WS ──────────────────────────────────

async fn host_ws(
    ws: WebSocketUpgrade,
    State(broker): State<Broker>,
    Path(ns): Path<String>,
) -> impl IntoResponse {
    if !valid_namespace(&ns) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ws.max_message_size(WS_MAX_HOST)
        .max_frame_size(WS_MAX_HOST)
        .on_upgrade(move |socket| host_conn(socket, broker, ns))
        .into_response()
}

/// Ergebnis eines Host-Registrierungsversuchs ([`try_claim_host`]).
enum HostClaim {
    /// Slot übernommen; `true`, wenn dabei eine stumme alte Verbindung
    /// verdrängt wurde.
    Accepted { superseded: bool },
    /// Ein lebendiger Host hält den Slot — Verbindung abweisen.
    Refused,
}

/// Versucht, den Host-Slot eines Namespace zu übernehmen. Genau ein Host
/// ist erlaubt; ein LEBENDIGER Inhaber wird nie verdrängt (R4 — kein
/// fremder Host übernimmt die Kontrolle). Ist der Inhaber aber seit
/// [`HOST_STALE`] stumm (kein Frame, kein Pong), gilt er als tote
/// TCP-Leiche und der neue Host ersetzt ihn (Zombie-Host-Ablösung —
/// Turnier-Befund 19.07.: 333× „Zweiter Host abgewiesen" in 17 Minuten,
/// weil die tote alte Verbindung den Slot hielt).
fn try_claim_host(namespace: &mut Namespace, tx: &Tx, now: u64) -> HostClaim {
    let stale = namespace.host.is_some()
        && now.saturating_sub(namespace.host_last_seen) >= HOST_STALE.as_millis() as u64;
    match (&namespace.host, stale) {
        (Some(_), false) => HostClaim::Refused,
        (old, _) => {
            let superseded = old.is_some();
            namespace.host = Some(tx.clone());
            // Neue Host-Sitzung: Der Feld-Deckel darf wieder einmal melden.
            namespace.feld_deckel_gemeldet = false;
            namespace.host_deckel_gemeldet.clear();
            // Der Timer gehört zur Host-Sitzung: Ein neuer Host meldet ihn,
            // falls er einen hat. Ein alter Host (oder ein BTP-Turnier) meldet
            // nie einen — ein Rest vom vorigen Turnier bliebe sonst stehen.
            if namespace.turnier_timer.take().is_some() {
                namespace.bump_overview_rev();
            }
            namespace.host_last_seen = now;
            // Der Turnier-PC ist (wieder) da. Hatten die Anzeigen schon die
            // Sperre gesehen, einmal anstoßen — sie holen sofort den Stand.
            namespace.host_weg_seit = None;
            namespace.geleert = false;
            if std::mem::take(&mut namespace.karenz_gemeldet) {
                alle_monitore_anstossen(namespace);
            }
            // Neue Host-Verbindung = neue Generation. Sie steckt im ETag des
            // Anzeige-Zustands, weil die Revision beim Neustart des
            // Turnier-PCs wieder klein beginnt: Ein Gerät mit gemerkter
            // Fassung „1" bekäme sonst „unverändert" auf einen völlig
            // anderen Turnierstand und arbeitete auf einem Plan von vorhin.
            namespace.tl_gen = namespace.tl_gen.wrapping_add(1);
            HostClaim::Accepted { superseded }
        }
    }
}

/// Die Host-Verbindung (bts-light) eines Namespace. Genau eine ist erlaubt;
/// eine zweite wird abgewiesen — außer der bisherige Host ist nachweislich
/// stumm ([`try_claim_host`]), dann ersetzt ihn die neue Verbindung.
async fn host_conn(mut socket: WebSocket, broker: Broker, ns: String) {
    let (tx, mut rx, voll) = kanal(KANAL_HOST);

    {
        let mut map = broker.namespaces.lock().await;
        // Tabelle voll: Gehaltene Daten dürfen nie einen neuen Turnier-PC
        // aussperren — der am längsten hostlose Namespace ohne Tablet weicht.
        if !map.contains_key(&ns) && map.len() >= MAX_NAMESPACES {
            verdraenge_hostlosen(&mut map);
        }
        if !map.contains_key(&ns) && map.len() >= MAX_NAMESPACES {
            tracing::warn!(
                "Namespace-Limit erreicht – Host für '{kennung}' abgewiesen",
                kennung = kurz(&ns)
            );
            let _ = socket.send(close_mit_grund(CLOSE_VOLL, "voll")).await;
            return;
        }
        let namespace = map.entry(ns.clone()).or_insert_with(Namespace::new);
        match try_claim_host(namespace, &tx, now_ms()) {
            HostClaim::Refused => {
                tracing::warn!(
                    "Zweiter Host für Namespace '{kennung}' abgewiesen",
                    kennung = kurz(&ns)
                );
                // Mit Grund: Der abgewiesene Turnier-PC kann seinem Bediener
                // sagen, dass ein anderer PC dasselbe Turnier hält.
                let _ = socket
                    .send(close_mit_grund(CLOSE_HOST_BELEGT, "host_belegt"))
                    .await;
                return;
            }
            HostClaim::Accepted { superseded } => {
                if superseded {
                    tracing::warn!(
                        "Stummen alten Host für Namespace '{kennung}' ersetzt (Zombie-Ablösung)",
                        kennung = kurz(&ns)
                    );
                }
            }
        }
        // Schon verbundene Tablets nachmelden, damit der Host ihre Matches
        // sofort pusht.
        let connected: Vec<i64> = namespace.tablets.keys().copied().collect();
        for court_id in connected {
            let court_label = label_of(namespace, court_id);
            let _ = tx.send(text(&RelayFrame::TabletConnected {
                court_id,
                court_label,
            }));
        }
    }
    tracing::info!(
        "Host verbunden für Namespace '{kennung}'",
        kennung = kurz(&ns)
    );

    // Enger Ping-Takt + Stale-Abbruch: Eine tote TCP-Verbindung fällt beim
    // `send` u. U. minutenlang nicht auf (Kernel puffert) — deshalb zählt
    // hier die EMPFANGS-Seite: bleibt jedes Lebenszeichen (Frame/Pong)
    // länger als HOST_STALE aus, beendet sich die Verbindung selbst und
    // gibt den Slot frei.
    let mut ping = tokio::time::interval(HOST_PING);
    let mut last_incoming = tokio::time::Instant::now();
    loop {
        tokio::select! {
            // Kanal voll: Der Empfänger nimmt nicht schnell genug ab. Trennen
            // statt unbegrenzt zu puffern — er verbindet neu und bekommt den
            // frischen Stand.
            _ = voll.warten() => {
                tracing::warn!("Kanal voll – Turnier-PC (Namespace '{kennung}') wird getrennt", kennung = kurz(&ns));
                break;
            }
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                last_incoming = tokio::time::Instant::now();
                match msg {
                    Message::Text(t) => {
                        if let Ok(frame) = serde_json::from_str::<HostFrame>(t.as_str()) {
                            if !handle_host_frame(&broker, &ns, frame, &tx).await {
                                // Wir sind nicht mehr der eingetragene Host
                                // (wiedererwachte Alt-Verbindung nach einer
                                // Ablösung) → sauber beenden; bts-light
                                // verbindet sich neu und sieht die Lage.
                                tracing::warn!(
                                    "Abgelöste Host-Verbindung für '{kennung}' meldet sich zurück – getrennt", kennung = kurz(&ns));
                                break;
                            }
                        }
                    }
                    Message::Pong(_) => {
                        // Pong-Stempel für die Zombie-Erkennung festhalten —
                        // aber nur, solange wir der eingetragene Host sind
                        // (eine abgelöste Verbindung darf den Stempel des
                        // neuen Hosts nicht verfälschen).
                        let mut map = broker.namespaces.lock().await;
                        if let Some(namespace) = map.get_mut(&ns) {
                            if namespace.host.as_ref().is_some_and(|h| h.same_channel(&tx)) {
                                namespace.host_last_seen = now_ms();
                            }
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(m) => { if socket.send(m).await.is_err() { break } }
                    None => break,
                }
            }
            _ = ping.tick() => {
                if last_incoming.elapsed() >= HOST_STALE {
                    tracing::warn!(
                        "Host für Namespace '{kennung}' seit {}s stumm – Verbindung als tot verworfen",
                        last_incoming.elapsed().as_secs(), kennung = kurz(&ns));
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break }
            }
        }
    }

    // Aufräumen: Host-Slot freigeben (nur wenn noch unserer), offene
    // Ergebnis-Übermittlungen mit Fehler beantworten.
    {
        let mut map = broker.namespaces.lock().await;
        if let Some(namespace) = map.get_mut(&ns) {
            // Nur aufräumen, wenn WIR der eingetragene Host waren: Eine per
            // Zombie-Ablösung verdrängte Alt-Verbindung darf dem neuen Host
            // nicht die Zugänge unter den Füßen wegziehen.
            if release_host_slot(namespace, &tx) {
                forget_tl_access(namespace);
                // Den Wegweiser **hier** mitnehmen, unter derselben Sperre.
                // Aufgeschoben liefe es in ein Rennen: Ein bereits neu
                // verbundener Turnier-PC hätte seine frischen Zugänge schon
                // eingetragen, und das nachlaufende Aufräumen risse sie
                // wieder heraus. (Sperrreihenfolge: namespaces → tl_index.)
                broker.tl_index.lock().await.retain(|_, n| n != &ns);
            }
            for (_, pending) in namespace.pending.drain() {
                let _ = pending.send(ResultResponse::err("Verbindung zu bts-light verloren."));
            }
            namespace_aufraeumen(&mut map, &ns);
        }
    }
    tracing::info!(
        "Host getrennt für Namespace '{kennung}'",
        kennung = kurz(&ns)
    );
}

/// Entfernt den am längsten hostlosen Namespace, an dem kein Tablet und
/// kein offenes Ergebnis hängt. Seine Monitor- und TL-Verbindungen werden
/// verabschiedet. Liefert `false`, wenn es keinen gibt.
fn verdraenge_hostlosen(map: &mut HashMap<String, Namespace>) -> bool {
    let Some(ns) = map
        .iter()
        .filter(|(_, n)| n.host.is_none() && n.tablets.is_empty() && n.pending.is_empty())
        .min_by_key(|(_, n)| n.host_weg_seit.unwrap_or(0))
        .map(|(ns, _)| ns.clone())
    else {
        return false;
    };
    if let Some(n) = map.remove(&ns) {
        let tschuess = Message::Close(None);
        for tx in n
            .monitor_subs
            .values()
            .flatten()
            .chain(n.monitor_subs_all.iter())
            .chain(n.tl_subs.iter())
        {
            let _ = tx.send(tschuess.clone());
        }
        tracing::warn!(
            "Namespace-Limit erreicht – hostlosen Namespace '{kennung}' verdrängt",
            kennung = kurz(&ns)
        );
    }
    true
}

/// Ein Close-Frame mit Code und Grund (4000er-Bereich: anwendungseigen).
fn close_mit_grund(code: u16, grund: &'static str) -> Message {
    Message::Close(Some(axum::extract::ws::CloseFrame {
        code,
        reason: grund.into(),
    }))
}

/// Gibt den Host-Slot frei — aber nur, wenn `tx` noch der eingetragene
/// Host ist. Eine per Zombie-Ablösung verdrängte Alt-Verbindung, die
/// später stirbt, darf den Slot des NEUEN Hosts nicht abräumen. Liefert
/// `true`, wenn der Slot tatsächlich freigegeben wurde.
fn release_host_slot(namespace: &mut Namespace, tx: &Tx) -> bool {
    if namespace
        .host
        .as_ref()
        .map(|h| h.same_channel(tx))
        .unwrap_or(false)
    {
        namespace.host = None;
        // Die Uhr läuft ab dem letzten Lebenszeichen, nicht ab jetzt.
        namespace.host_weg_seit = Some(namespace.host_last_seen);
        namespace.karenz_gemeldet = false;
        // Der Zugang zum Sprachdienst gehört dem Turnier-PC — ohne ihn hat
        // er im Speicher des Relays nichts zu suchen (die Ansage-Route
        // sperrt ohnehin sofort).
        namespace.azure_tts = None;
        // Die Turnierleitungs-Seiten verabschieden: Sie fallen auf ihren
        // Poll und sehen 503. Ein vergessener TL-Tab hält so auch den
        // Namespace nicht mehr am Leben.
        for tl in namespace.tl_subs.drain(..) {
            let _ = tl.send(Message::Close(None));
        }
        return true;
    }
    false
}

// ──────────────────── Turnierleitungs-Oberfläche (TL-Web) ─────────────────
//
// Der Relay ist hier **Briefträger, nicht Schiedsrichter**. Er kennt weder
// Spiele noch Felder; er prüft den Zugang, reicht das Kommando an den
// Turnier-PC durch und trägt dessen Antwort zurück. Jede fachliche
// Entscheidung — darf dieses Spiel auf dieses Feld? — fällt dort (R5). Das
// ist zugleich die Sicherheits-Mitigation: Ein Fehler hier kann keine
// Wertung erfinden, weil hier nichts entschieden wird.

/// Höchstzahl gleichzeitig bedienter Turnierleitungs-Geräte je Turnier.
///
/// Ein Turnier hat eine Handvoll Helfer. Die Grenze schützt den Turnier-PC
/// davor, von Dutzenden offenen Browsern abgefragt zu werden.
const MAX_TL_DEVICES: usize = relay_proto::MAX_TL_DEVICES_ONLINE;

/// Nach dieser Stille gilt ein Geräteplatz als frei. Wer nur den Tab
/// geschlossen hat, soll seinen Platz nicht bis zum Turnierende blockieren.
const TL_DEVICE_TTL_MS: u64 = 60_000;

/// Höchstzahl der Zugänge, die ein Turnier-PC spiegeln darf.
///
/// Großzügig gegenüber [`MAX_TL_DEVICES`] (Geräte kommen und gehen, alte
/// Kopplungen bleiben in der Liste), aber weit unter dem, was den Speicher
/// gefährdet. Wird sie überschritten, verwirft der Relay das **ganze** Frame:
/// Ein gekappter Widerruf wäre schlimmer als gar keiner.
///
/// **Geteilt mit dem Host** (`relay_proto`), damit er vorher weiß, wo Schluss
/// ist — sonst hielte er ein verworfenes Frame für zugestellt.
const MAX_TL_TOKENS: usize = relay_proto::MAX_TL_DEVICES_MIRRORED;

/// Wie lange eine Anfrage auf die Quittung des Turnier-PCs wartet.
const TL_TIMEOUT: Duration = Duration::from_secs(20);

/// Antwort-Header mit dem Panel-Profil des aufrufenden Geräts (Spec
/// tl-web-panelsystem, ADR 0025). Auf `/tl/api/state` gesetzt, auch bei 304
/// — Header werden unabhängig vom gecachten Body immer gesendet.
const X_TL_ACTIVE_PROFILE: &str = "x-tl-active-profile";

// **Sperrreihenfolge:** Wird beides gebraucht, zuerst `namespaces`, dann
// `tl_index` — nie umgekehrt. Die Handler lesen den Wegweiser deshalb in
// einem eigenen Block, dessen Sperre fällt, bevor sie den Namespace greifen.

/// Was der Relay über einen Zugang sagen kann.
#[derive(Debug, PartialEq, Eq)]
enum TlAccess {
    /// Turnier gefunden, Turnier-PC verbunden, Zugang eingetragen.
    Ok { ns: String, device_id: String },
    /// Der Turnier-PC ist nicht verbunden. **Keine Aussage über den Zugang**
    /// — ohne ihn weiß der Relay nicht, wer zugelassen ist.
    HostOffline,
    /// Der Turnier-PC ist da und kennt diesen Zugang nicht.
    Unknown,
}

/// Was gilt für diesen Zugang gerade?
///
/// Die Unterscheidung ist der Kern: „Der Turnier-PC ist kurz weg" darf **nie**
/// wie „dein Zugang wurde entzogen" aussehen. Sonst würfe jedes Gerät bei
/// jedem Netzwackler seinen Zugang weg und müsste mitten im Turnier neu
/// gekoppelt werden — vom Turnier-PC aus, quer durch die Halle.
async fn tl_access_state(broker: &Broker, token: &str) -> TlAccess {
    // Der Zugang, den bts-light für badhub ausstellt (Paket L3), darf
    // ausschließlich Kernbefehle senden — keinen Turnierstand lesen, keinen
    // Punktverlauf, keine Suche, keinen Push-Kanal. Für alle lesenden Routen
    // ist er deshalb schlicht unbekannt.
    match tl_access_roh(broker, token).await {
        TlAccess::Ok { device_id, .. } if device_id == relay_proto::TL_GERAET_KERN => {
            TlAccess::Unknown
        }
        andere => andere,
    }
}

/// [`tl_access_state`] ohne die Sperre des Kern-Zugangs — nur für die
/// Kommando-Route, die die Aktion selbst prüft.
async fn tl_access_roh(broker: &Broker, token: &str) -> TlAccess {
    if token.is_empty() {
        return TlAccess::HostOffline;
    }
    // Sperrreihenfolge: Der Wegweiser wird gelesen und wieder freigegeben,
    // bevor der Namespace gegriffen wird.
    let Some(ns) = broker.tl_index.lock().await.get(token).cloned() else {
        // Kein Wegweiser-Eintrag: Entweder ist der Turnier-PC weg (dann sind
        // seine Zugänge verfallen) oder der Zugang war nie einer. Der Relay
        // kann beides nicht unterscheiden — und im Zweifel ist die
        // zurückhaltende Auskunft auch die sicherere.
        return TlAccess::HostOffline;
    };
    let map = broker.namespaces.lock().await;
    let Some(namespace) = map.get(&ns) else {
        return TlAccess::HostOffline;
    };
    if namespace.host.is_none() {
        return TlAccess::HostOffline;
    }
    match tl_device_in(namespace, token) {
        Some(device_id) => TlAccess::Ok { ns, device_id },
        None => TlAccess::Unknown,
    }
}

/// Zu welchem Turnier gehört dieser Zugang? (nur für Tests)
#[cfg(test)]
async fn tl_namespace_of(broker: &Broker, token: &str) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    broker.tl_index.lock().await.get(token).cloned()
}

/// Entfernt alle Wegweiser-Einträge eines Turniers (nur für Tests — im
/// Betrieb geschieht das unter derselben Sperre wie das Aufräumen selbst).
#[cfg(test)]
async fn forget_tl_index(broker: &Broker, ns: &str) {
    broker.tl_index.lock().await.retain(|_, n| n != ns);
}

/// Gehört dieser Zugang zu diesem Turnier?
///
/// Die zweite Hürde: Auch wenn der Wegweiser stimmt, muss der Zugang im
/// Turnier selbst eingetragen sein. Ein Zugang, den der eine Turnier-PC
/// ausgestellt hat, ist im Turnier nebenan nichts wert.
#[cfg(test)]
async fn tl_lookup(broker: &Broker, ns: &str, token: &str) -> bool {
    tl_device_id(broker, ns, token).await.is_some()
}

#[cfg(test)]
async fn tl_device_id(broker: &Broker, ns: &str, token: &str) -> Option<String> {
    let map = broker.namespaces.lock().await;
    tl_device_in(map.get(ns)?, token)
}

/// Die Kennung des Geräts hinter diesem Zugang — `None`, wenn er in diesem
/// Turnier nicht eingetragen ist.
///
/// Arbeitet auf dem bereits gesperrten Namespace, damit die Handler und die
/// Tests **dieselbe** Prüfung benutzen: Eine zweite, inline abgeschriebene
/// Fassung im Handler wäre genau die, die niemand testet.
fn tl_device_in(namespace: &Namespace, token: &str) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    namespace.tl_tokens.get(token).cloned()
}

/// Vergisst alle Zugänge und den Anzeige-Zustand eines Turniers.
///
/// Beim Verschwinden des Turnier-PCs: Ohne ihn gibt es nichts zu bedienen,
/// und die Zugänge über das Turnier hinaus gültig zu halten wäre auf einem
/// Relay, der viele Turniere sieht, die falsche Vorgabe.
fn forget_tl_access(namespace: &mut Namespace) {
    namespace.tl_tokens.clear();
    namespace.tl_state = None;
    namespace.tl_devices.clear();
    for (_, pending) in namespace.tl_pending.drain() {
        let _ = pending.send(TlResponse::err(
            TlErrorCode::HostOffline,
            "Die Verbindung zum Turnier-PC ist abgerissen.",
        ));
    }
    // Wartende Punktverlauf-Abrufe ebenso auflösen — sonst hingen ihre
    // HTTP-Handler bis zum Timeout an einem toten Host. Die Sender werden
    // FALLENGELASSEN statt mit `found:false` beantwortet: `false` hieße
    // in der Route „kein Verlauf" (404) — ein Host-Abriss ist aber ein
    // 503, sonst kippte ein offenes Overlay beim Reconnect kurz auf
    // „Zu diesem Spiel liegt kein Punktverlauf vor" (Review 2026-08-11).
    namespace.timeline_pending.clear();
    // Der Zettel-Abruf ebenso: Nach der Host-Trennung wartet niemand
    // mehr auf eine Antwort, die nie kommt.
    namespace.sheet_pending.clear();
    // Dito: fallen lassen statt leer beantworten — sonst zeigte eine offene
    // Pflege-Ansicht beim Reconnect kurz leere Sperrlisten und überschriebe
    // sie beim Speichern.
    namespace.official_pending.clear();
    namespace.search_pending.clear();
}

/// Der abgelegte Anzeige-Zustand (Revision + JSON), falls einer da ist.
#[cfg(test)]
async fn tl_stored_state(broker: &Broker, ns: &str) -> Option<(u64, String)> {
    let map = broker.namespaces.lock().await;
    map.get(ns).and_then(|n| n.tl_state.clone())
}

/// Beansprucht einen Geräteplatz. `false` = das Turnier ist voll.
///
/// Ein bereits belegter Platz wird nur aufgefrischt. Stille Plätze verfallen
/// nach [`TL_DEVICE_TTL_MS`].
fn claim_tl_slot(namespace: &mut Namespace, token: &str, now: u64) -> bool {
    namespace
        .tl_devices
        .retain(|_, seen| *seen + TL_DEVICE_TTL_MS > now);
    if !namespace.tl_devices.contains_key(token) && namespace.tl_devices.len() >= MAX_TL_DEVICES {
        return false;
    }
    namespace.tl_devices.insert(token.to_string(), now);
    true
}

/// Reicht ein Kommando an den Turnier-PC durch und wartet auf seine Antwort.
///
/// Dasselbe erprobte Muster wie bei der Ergebnismeldung vom Tablet: eine
/// laufende Nummer, ein wartender Kanal, ein Zeitablauf. Der Relay entscheidet
/// nichts — er trägt nur.
async fn tl_forward(
    broker: &Broker,
    ns: &str,
    device_id: String,
    op_id: String,
    view_rev: u64,
    action: TlAction,
) -> TlResponse {
    let (ack_tx, ack_rx) = oneshot::channel();
    let req_id;
    {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(ns) else {
            return TlResponse::err(
                TlErrorCode::HostOffline,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            );
        };
        let Some(host) = namespace.host.clone() else {
            return TlResponse::err(
                TlErrorCode::HostOffline,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            );
        };
        // Wie bei den Ergebnissen: Jede offene Anfrage hält bis zum Zeitablauf
        // einen Platz. Ohne Grenze könnte ein einzelnes Gerät den Namespace
        // mit wartenden Anfragen füllen.
        if namespace.tl_pending.len() >= MAX_PENDING_PER_NS {
            return TlResponse::err(
                TlErrorCode::HostOffline,
                "Zu viele offene Anfragen — bitte kurz warten.",
            );
        }
        req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.tl_pending.insert(req_id, ack_tx);
        let frame = RelayFrame::TlCommand {
            req_id,
            device_id,
            op_id,
            view_rev,
            action,
        };
        if host.send(text(&frame)).is_err() {
            namespace.tl_pending.remove(&req_id);
            return TlResponse::err(
                TlErrorCode::HostOffline,
                "Der Turnier-PC ist nicht erreichbar.",
            );
        }
    }
    match tokio::time::timeout(TL_TIMEOUT, ack_rx).await {
        Ok(Ok(resp)) => resp,
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(ns) {
                namespace.tl_pending.remove(&req_id);
            }
            TlResponse::err(
                TlErrorCode::HostOffline,
                "Der Turnier-PC hat nicht geantwortet — bitte den Stand prüfen.",
            )
        }
    }
}

/// Soll die Turnierleitungs-Oberfläche bedient werden?
///
/// Genau ein Wort schaltet ab: `off`. Der Relay ist ein globales Binary —
/// der Not-Aus muss im Notfall sicher greifen, aber ein Tippfehler in der
/// Umgebung darf nicht stillschweigend die halbe Turnierleitung lahmlegen.
/// Im Zweifel bleibt die Oberfläche an; abschalten ist eine bewusste Tat.
fn tl_enabled(env_value: Option<&str>) -> bool {
    !env_value.is_some_and(|v| v.trim().eq_ignore_ascii_case("off"))
}

/// Die Turnierleitungs-Seite. **Ohne Zugangsprüfung** — genau wie die
/// Tablet-Seite: Ausgeliefert wird nur eine leere Hülle, die ihren Zugang
/// erst aus dem Adress-Fragment liest. Alles Verwertbare kommt über
/// `/tl/api/state`, und das ist geschützt.
async fn tl_page() -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-store")], Html(TL_HTML))
}

/// Liest den Zugang aus dem `Authorization: Bearer`-Kopf.
fn bearer(headers: &axum::http::HeaderMap) -> String {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| t.trim().chars().take(256).collect())
        .unwrap_or_default()
}

/// Der Anzeige-Zustand für ein Turnierleitungs-Gerät.
///
/// Der Relay liefert nur aus, was der Turnier-PC zuletzt gepusht hat — er
/// baut nichts und ergänzt nichts. Fehlt der Stand, ist das **kein** leeres
/// Turnier, sondern „nicht verbunden": Ein leerer Stand sähe aus wie „alle
/// Felder frei" und lüde dazu ein, alles neu zu vergeben.
async fn tl_state_route(
    State(broker): State<Broker>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    let token = bearer(&headers);
    let now = now_ms();
    // Der Zugang findet sein Turnier selbst.
    let ns = match tl_access_state(&broker, &token).await {
        TlAccess::Ok { ns, .. } => ns,
        // **Nicht 401**: Ohne Turnier-PC weiß der Relay nichts über den
        // Zugang. Ein 401 hier hieße für die Seite „entzogen" — und ein
        // Netzwackler kostete jedes Gerät seine Kopplung.
        TlAccess::HostOffline => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response()
        }
        TlAccess::Unknown => return (StatusCode::UNAUTHORIZED, "Kein Zugang").into_response(),
    };
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(&ns) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Der Turnier-PC ist nicht mit dem Relay verbunden.",
        )
            .into_response();
    };
    if !claim_tl_slot(namespace, &token, now) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "Zu viele Turnierleitungs-Geräte in diesem Turnier.",
        )
            .into_response();
    }
    let Some((rev, json)) = namespace.tl_state.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CACHE_CONTROL, "no-store")],
            "Der Turnier-PC hat noch keinen Stand geliefert.",
        )
            .into_response();
    };
    // Panel-Profil dieses Zugangs (Spec tl-web-panelsystem, ADR 0025) — aus
    // der Namespace-lokalen Map, NIE aus einer anderen Quelle. Fehlt der
    // Zugang darin (z. B. ein Host ohne dieses Feature), gibt es unten
    // keinen Header — kein Raten auf ein Standardprofil, das entscheidet
    // die Seite selbst.
    let active_profile = namespace.tl_token_profile.get(&token).cloned();
    // Generation **und** Revision als ETag: Ein Gerät, das denselben Stand
    // schon hat, bekommt 304 und spart die Übertragung — bei einer Seite, die
    // alle zwei Sekunden fragt, ist das der Unterschied zwischen sparsam und
    // lästig. Die Generation muss mit hinein, weil die Revision beim Neustart
    // des Turnier-PCs wieder klein beginnt.
    let etag = format!("\"{}-{rev}\"", namespace.tl_gen);
    // Dieselbe RFC-konforme Prüfung wie auf den Bild-Routen — und hier
    // besonders wichtig: Vor genau dieser Route steht nginx, und gzippt es
    // die Antwort, schwächt es die Marke ab (`W/`). Ein reiner
    // Gleichheitstest hätte der Turnierleitungs-Seite dann bei **jedem**
    // Takt den vollen Zustand geschickt statt der Bestätigung — und LAN und
    // Cloud verhielten sich für dieselbe Seite unterschiedlich
    // (Review-Fund 18.08.2026).
    let unveraendert = marke_passt(&headers, &etag);
    let mut response = if unveraendert {
        (
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, etag.as_str()),
                (header::CACHE_CONTROL, "no-store"),
            ],
        )
            .into_response()
    } else {
        (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::ETAG, etag.as_str()),
                (header::CACHE_CONTROL, "no-store"),
            ],
            json,
        )
            .into_response()
    };
    // Frisch bei JEDER Antwort gesetzt, auch bei 304: Header werden
    // unabhängig vom gecachten Body immer gesendet, der große Body bleibt
    // cachebar (ADR 0025). Ein leerer Wert ist erlaubt (Standardprofil) —
    // nur ein wirklich fehlender Eintrag liefert gar keinen Header.
    if let Some(profile_id) = active_profile {
        if let Ok(value) = axum::http::HeaderValue::from_str(&profile_id) {
            response.headers_mut().insert(X_TL_ACTIVE_PROFILE, value);
        }
    }
    response
}

/// Punktverlauf eines Matches für ein Turnierleitungs-Gerät — **on-demand**
/// durchgereicht (Spec punktverlauf-graph, AK-5): Anfrage per
/// Abfrage-Teil des Zettel-Abrufs. Der Relay deutet den Wert nicht, er
/// reicht ihn durch — dieselbe Lesart wie am eingebetteten Server:
/// `1`/`true`/`ja` schalten den Vorabzettel ein, alles andere bedeutet
/// „wie bisher".
#[derive(serde::Deserialize, Default)]
struct SheetQuery {
    #[serde(default)]
    vorab: Option<String>,
}

impl SheetQuery {
    fn vorab(&self) -> bool {
        matches!(
            self.vorab.as_deref().map(str::trim),
            Some("1" | "true" | "ja")
        )
    }
}

/// Schiedsrichterzettel eines oder mehrerer Spiele (ADR 0039) —
/// **on-demand** durchgereicht wie der Punktverlauf: Anfrage per
/// `ScoresheetRequest` an den Turnier-PC, Antwort (`ScoresheetData`)
/// zurück an den wartenden Abruf.
///
/// Der Relay hält **keine** Zettel vor. Beim Punktverlauf ist das eine
/// Frage des Mobilfunk-Budgets, hier zusätzlich eine des Datenschutzes:
/// Ein Zettel trägt Namen **und** Sanktionsdaten. Nach einer Trennung des
/// Hosts gibt es deshalb 503 und kein zwischengespeichertes Dokument.
///
/// `{ids}` ist eine Komma-Liste; der Deckel `MAX_SHEETS_PER_DOC` greift
/// **vor** jeder weiteren Arbeit.
///
/// `?vorab=1` reicht der Relay als Flagge im Frame durch (Spec
/// `schiedsrichterzettel-autodruck`) — welches Blatt daraus wird,
/// entscheidet allein der Host.
async fn tl_scoresheet_route(
    State(broker): State<Broker>,
    headers: axum::http::HeaderMap,
    Path(ids): Path<String>,
    axum::extract::Query(q): axum::extract::Query<SheetQuery>,
) -> axum::response::Response {
    let vorab = q.vorab();
    let token = bearer(&headers);
    let now = now_ms();
    let Some(match_ids) = parse_sheet_ids(&ids) else {
        return (
            StatusCode::BAD_REQUEST,
            "Ungültige oder zu viele Spiel-Kennungen.",
        )
            .into_response();
    };
    let ns = match tl_access_state(&broker, &token).await {
        TlAccess::Ok { ns, .. } => ns,
        // Nicht 401 (siehe tl_state_route): ohne Turnier-PC weiß der Relay
        // nichts über den Zugang.
        TlAccess::HostOffline => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response()
        }
        TlAccess::Unknown => return (StatusCode::UNAUTHORIZED, "Kein Zugang").into_response(),
    };
    let (ack_rx, req_id) = {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if !claim_tl_slot(namespace, &token, now) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Turnierleitungs-Geräte in diesem Turnier.",
            )
                .into_response();
        }
        let Some(host) = namespace.host.clone() else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if namespace.sheet_pending.len() >= MAX_PENDING_PER_NS {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele offene Anfragen — bitte kurz warten.",
            )
                .into_response();
        }
        let (ack_tx, ack_rx) = oneshot::channel();
        let req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.sheet_pending.insert(req_id, ack_tx);
        if host
            .send(text(&RelayFrame::ScoresheetRequest {
                req_id,
                match_ids,
                vorab,
            }))
            .is_err()
        {
            namespace.sheet_pending.remove(&req_id);
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht erreichbar.",
            )
                .into_response();
        }
        (ack_rx, req_id)
    };
    match tokio::time::timeout(TL_TIMEOUT, ack_rx).await {
        Ok(Ok((true, html))) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            html,
        )
            .into_response(),
        Ok(Ok((false, _))) => (
            StatusCode::NOT_FOUND,
            "Zu diesem Spiel liegt keine Aufzeichnung vor.",
        )
            .into_response(),
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(&ns) {
                namespace.sheet_pending.remove(&req_id);
            }
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC hat nicht geantwortet — seine Version kennt \
                 den Schiedsrichterzettel möglicherweise noch nicht.",
            )
                .into_response()
        }
    }
}

/// Komma-Liste von Match-Kennungen; `None` = abweisen. Der Deckel steht
/// vor jeder weiteren Arbeit.
fn parse_sheet_ids(roh: &str) -> Option<Vec<i64>> {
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

/// `TimelineRequest` an den Turnier-PC, Antwort (`TimelineData`) zurück an
/// den wartenden Abruf. Der Relay hält keine Verläufe vor — Briefträger,
/// nicht Speicher; genau deshalb bleibt das Mobilfunk-Budget unberührt.
/// Ohne Namespace in der Adresse, wie alle TL-Routen (ADR 0012).
async fn tl_timeline_route(
    State(broker): State<Broker>,
    headers: axum::http::HeaderMap,
    Path(match_id): Path<i64>,
) -> axum::response::Response {
    let token = bearer(&headers);
    let now = now_ms();
    let ns = match tl_access_state(&broker, &token).await {
        TlAccess::Ok { ns, .. } => ns,
        // Nicht 401 (siehe tl_state_route): ohne Turnier-PC weiß der Relay
        // nichts über den Zugang.
        TlAccess::HostOffline => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response()
        }
        TlAccess::Unknown => return (StatusCode::UNAUTHORIZED, "Kein Zugang").into_response(),
    };
    let (ack_rx, req_id) = {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if !claim_tl_slot(namespace, &token, now) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Turnierleitungs-Geräte in diesem Turnier.",
            )
                .into_response();
        }
        let Some(host) = namespace.host.clone() else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        // Platz-Limit wie bei den Kommandos: Ein einzelnes Gerät darf den
        // Namespace nicht mit wartenden Anfragen füllen.
        if namespace.timeline_pending.len() >= MAX_PENDING_PER_NS {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele offene Anfragen — bitte kurz warten.",
            )
                .into_response();
        }
        let (ack_tx, ack_rx) = oneshot::channel();
        let req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.timeline_pending.insert(req_id, ack_tx);
        if host
            .send(text(&RelayFrame::TimelineRequest { req_id, match_id }))
            .is_err()
        {
            namespace.timeline_pending.remove(&req_id);
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht erreichbar.",
            )
                .into_response();
        }
        (ack_rx, req_id)
    };
    match tokio::time::timeout(TL_TIMEOUT, ack_rx).await {
        Ok(Ok((true, json))) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            json,
        )
            .into_response(),
        Ok(Ok((false, _))) => (
            StatusCode::NOT_FOUND,
            "Zu diesem Spiel liegt kein Punktverlauf vor.",
        )
            .into_response(),
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(&ns) {
                namespace.timeline_pending.remove(&req_id);
            }
            // Auch der Versions-Schiefstand landet hier: Ein älterer
            // Turnier-PC kennt den Frame nicht und antwortet nie.
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC hat nicht geantwortet — seine Version kennt \
                 den Punktverlauf möglicherweise noch nicht.",
            )
                .into_response()
        }
    }
}

/// Höchstgröße des Rumpfs einer Suchanfrage.
const TL_SEARCH_BODY_MAX: usize = 1024;

/// Obergrenze eines TL-Kommandos (Security-Review L3: `KernBefehl` trägt
/// rohes JSON). Die größte bestehende Aktion ist `ProfileSave`; selbst ein
/// Profil mit 64 Panels und langen Namen bleibt weit darunter
/// (`tl_kommando_grenze_traegt_jede_bestehende_aktion`). Ein Kernbefehl ist
/// am Turnier-PC zusätzlich begrenzt: 4 KiB im Spielbetrieb, 96 KiB für
/// Planung und Meldungen aus badhub (ein ganzer Zeitplan in `zeiten_setzen`).
const TL_COMMAND_BODY_MAX: usize = 128 * 1024;

/// Rumpf einer Suchanfrage.
#[derive(serde::Deserialize)]
struct TlSearchBody {
    #[serde(default)]
    q: String,
    #[serde(default)]
    candidates: bool,
}

/// Grobe Vorprüfung des Suchbegriffs — die genaue (nach der Faltung) macht
/// der Turnier-PC. Hier geht es nur darum, offensichtlich Ungültiges gar
/// nicht erst durchzureichen.
fn suchbegriff_ok(q: &str) -> bool {
    // Trennzeichen wie der Turnier-PC beim Falten als Leerraum zählen —
    // sonst ginge „a-b-c-d-e-f-g" als ein Wort durch und käme vom Host als
    // Fehler zurück (Security-Review 09.11.2026).
    let trenner = |c: char| c.is_whitespace() || matches!(c, '-' | ',' | '\'' | '.' | '/' | '’');
    let zeichen = q.chars().filter(|c| !trenner(*c)).count();
    q.chars().count() <= relay_proto::TL_SEARCH_MAX_LEN
        && zeichen >= relay_proto::TL_SEARCH_MIN_LEN
        && q.split(trenner).filter(|w| !w.is_empty()).count() <= relay_proto::TL_SEARCH_MAX_WORDS
}

/// Erkennt eine Fehler-Antwort des Hosts (`{"error":"invalid"|"busy"}`).
/// Nur kurze Antworten werden geprüft — Treffer-JSON bleibt opak.
fn such_fehler(json: &str) -> Option<StatusCode> {
    if json.len() > 64 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    match v.get("error")?.as_str()? {
        relay_proto::TL_SEARCH_ERR_BUSY => Some(StatusCode::TOO_MANY_REQUESTS),
        _ => Some(StatusCode::BAD_REQUEST),
    }
}

/// Spielersuche (Spec `tl-spielersuche`, ADR 0081) — Muster
/// [`tl_official_detail_route`]. Der Relay reicht Begriff und Treffer nur
/// durch, protokolliert den Begriff nie und hält die Antwort nicht vor.
async fn tl_search_route(
    State(broker): State<Broker>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    let token = bearer(&headers);
    let now = now_ms();
    let ns = match tl_access_state(&broker, &token).await {
        TlAccess::Ok { ns, .. } => ns,
        TlAccess::HostOffline => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response()
        }
        TlAccess::Unknown => return (StatusCode::UNAUTHORIZED, "Kein Zugang").into_response(),
    };
    if body.len() > TL_SEARCH_BODY_MAX {
        return (StatusCode::PAYLOAD_TOO_LARGE, "Anfrage zu groß.").into_response();
    }
    let Ok(anfrage) = serde_json::from_slice::<TlSearchBody>(&body) else {
        return (StatusCode::BAD_REQUEST, "Ungültige Anfrage.").into_response();
    };
    if !suchbegriff_ok(&anfrage.q) {
        return (StatusCode::BAD_REQUEST, "Bitte 2 bis 64 Zeichen eingeben.").into_response();
    }
    let (ack_rx, req_id) = {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if !claim_tl_slot(namespace, &token, now) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Turnierleitungs-Geräte in diesem Turnier.",
            )
                .into_response();
        }
        let Some(host) = namespace.host.clone() else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if namespace.search_pending.len() >= MAX_PENDING_PER_NS {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele offene Anfragen — bitte kurz warten.",
            )
                .into_response();
        }
        let (ack_tx, ack_rx) = oneshot::channel();
        let req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.search_pending.insert(req_id, ack_tx);
        if host
            .send(text(&RelayFrame::TlSearchRequest {
                req_id,
                query: anfrage.q,
                candidates: anfrage.candidates,
            }))
            .is_err()
        {
            namespace.search_pending.remove(&req_id);
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht erreichbar.",
            )
                .into_response();
        }
        (ack_rx, req_id)
    };
    match tokio::time::timeout(TL_TIMEOUT, ack_rx).await {
        Ok(Ok(json)) if !json.is_empty() => match such_fehler(&json) {
            Some(status) => {
                let text = if status == StatusCode::TOO_MANY_REQUESTS {
                    "Zu viele Suchen gleichzeitig — bitte kurz warten."
                } else {
                    "Bitte anders suchen."
                };
                (status, text).into_response()
            }
            None => (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                json,
            )
                .into_response(),
        },
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(&ns) {
                namespace.search_pending.remove(&req_id);
            }
            // Auch der Versions-Schiefstand landet hier — die Seite fragt
            // aber nur, wenn der Turnier-PC `can_search` meldet.
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC hat nicht geantwortet.",
            )
                .into_response()
        }
    }
}

/// Sperrlisten und Einsätze eines Schiedsrichters — Muster
/// [`tl_timeline_route`]. Der Relay reicht die Anfrage an den Turnier-PC
/// durch und die Antwort unverändert zurück; diese Personendaten liegen
/// nie im gespiegelten Zustand.
async fn tl_official_detail_route(
    State(broker): State<Broker>,
    headers: axum::http::HeaderMap,
    Path(official_id): Path<i64>,
) -> axum::response::Response {
    let token = bearer(&headers);
    let now = now_ms();
    let ns = match tl_access_state(&broker, &token).await {
        TlAccess::Ok { ns, .. } => ns,
        TlAccess::HostOffline => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response()
        }
        TlAccess::Unknown => return (StatusCode::UNAUTHORIZED, "Kein Zugang").into_response(),
    };
    let (ack_rx, req_id) = {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if !claim_tl_slot(namespace, &token, now) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Turnierleitungs-Geräte in diesem Turnier.",
            )
                .into_response();
        }
        let Some(host) = namespace.host.clone() else {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht mit dem Relay verbunden.",
            )
                .into_response();
        };
        if namespace.official_pending.len() >= MAX_PENDING_PER_NS {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele offene Anfragen — bitte kurz warten.",
            )
                .into_response();
        }
        let (ack_tx, ack_rx) = oneshot::channel();
        let req_id = namespace.next_req;
        namespace.next_req += 1;
        namespace.official_pending.insert(req_id, ack_tx);
        if host
            .send(text(&RelayFrame::OfficialDetailRequest {
                req_id,
                official_id,
            }))
            .is_err()
        {
            namespace.official_pending.remove(&req_id);
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC ist nicht erreichbar.",
            )
                .into_response();
        }
        (ack_rx, req_id)
    };
    match tokio::time::timeout(TL_TIMEOUT, ack_rx).await {
        Ok(Ok(json)) if !json.is_empty() => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            json,
        )
            .into_response(),
        _ => {
            let mut map = broker.namespaces.lock().await;
            if let Some(namespace) = map.get_mut(&ns) {
                namespace.official_pending.remove(&req_id);
            }
            // Auch der Versions-Schiefstand landet hier: Ein älterer
            // Turnier-PC kennt den Frame nicht und antwortet nie.
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Der Turnier-PC hat nicht geantwortet — seine Version kennt \
                 das Schiedsrichter-Modul möglicherweise noch nicht.",
            )
                .into_response()
        }
    }
}

/// Rumpf eines TL-Kommandos, wie ihn die Seite schickt.
#[derive(serde::Deserialize)]
struct TlCommandBody {
    #[serde(rename = "opId", default)]
    op_id: String,
    #[serde(rename = "viewRev", default)]
    view_rev: u64,
    action: TlAction,
}

/// Ein Kommando eines Turnierleitungs-Geräts.
///
/// Der Relay prüft den Zugang und reicht durch. Ob die Aktion zulässig ist,
/// entscheidet allein der Turnier-PC (R5) — er ist der Einzige, der den
/// Turnierstand kennt.
async fn tl_command_route(
    State(broker): State<Broker>,
    headers: axum::http::HeaderMap,
    Json(body): Json<TlCommandBody>,
) -> impl IntoResponse {
    let token = bearer(&headers);
    let now = now_ms();
    // Die Kennung des Geräts kommt vom Turnier-PC und reist zu ihm zurück —
    // sein Protokoll soll benennen können, wer gehandelt hat. Der Zugang
    // selbst bleibt hier; in Protokollen hat er nichts verloren.
    let (ns, device_id) = match tl_access_roh(&broker, &token).await {
        TlAccess::Ok { ns, device_id } => (ns, device_id),
        TlAccess::HostOffline => {
            return (
                StatusCode::OK,
                [(header::CACHE_CONTROL, "no-store")],
                Json(TlResponse::err(
                    TlErrorCode::HostOffline,
                    "Der Turnier-PC ist nicht mit dem Relay verbunden.",
                )),
            )
                .into_response()
        }
        TlAccess::Unknown => return (StatusCode::UNAUTHORIZED, "Kein Zugang").into_response(),
    };
    // Kernbefehle (Paket L3) nur vom Kern-Zugang, und der nur Kernbefehle.
    // Der Turnier-PC prüft dasselbe noch einmal; hier fällt es schon vor
    // dem Weiterleiten auf und belegt keinen Platz beim Host.
    if !kern_zugang_passt(&device_id, &body.action) {
        return (
            StatusCode::FORBIDDEN,
            [(header::CACHE_CONTROL, "no-store")],
            Json(TlResponse::err(
                TlErrorCode::NotAllowed,
                "Dieser Zugang darf diese Aktion nicht ausführen.",
            )),
        )
            .into_response();
    }
    {
        let mut map = broker.namespaces.lock().await;
        let Some(namespace) = map.get_mut(&ns) else {
            return (
                StatusCode::OK,
                [(header::CACHE_CONTROL, "no-store")],
                Json(TlResponse::err(
                    TlErrorCode::HostOffline,
                    "Der Turnier-PC ist nicht mit dem Relay verbunden.",
                )),
            )
                .into_response();
        };
        // Der Kern-Zugang (badhub) belegt keinen der Geräteplätze: Er ist
        // kein Browser der Turnierleitung und darf sie nicht verdrängen.
        if device_id != relay_proto::TL_GERAET_KERN && !claim_tl_slot(namespace, &token, now) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "Zu viele Turnierleitungs-Geräte in diesem Turnier.",
            )
                .into_response();
        }
    }
    let op_id: String = body.op_id.chars().take(128).collect();
    let antwort = tl_forward(&broker, &ns, device_id, op_id, body.view_rev, body.action).await;
    (
        StatusCode::OK,
        [(header::CACHE_CONTROL, "no-store")],
        Json(antwort),
    )
        .into_response()
}

/// Passen Zugang und Aktion zusammen? Der Kern-Zugang (`TL_GERAET_KERN`)
/// darf nur `KernBefehl`, jeder andere Zugang alles außer `KernBefehl`.
fn kern_zugang_passt(device_id: &str, action: &TlAction) -> bool {
    let ist_kern_zugang = device_id == relay_proto::TL_GERAET_KERN;
    let ist_kern_befehl = matches!(action, TlAction::KernBefehl { .. });
    ist_kern_zugang == ist_kern_befehl
}

/// Verarbeitet ein Frame vom Host: an das passende Tablet weiterleiten bzw.
/// eine wartende Ergebnis-Übermittlung abschließen.
///
/// `sender` ist das Sende-Ende der aufrufenden Host-Verbindung: Frames
/// werden nur verarbeitet, wenn sie vom AKTUELL eingetragenen Host
/// stammen — eine per Zombie-Ablösung verdrängte Alt-Verbindung, die
/// wieder erwacht, darf den Zustand nicht mehr verändern. Liefert
/// `false`, wenn der Sender nicht (mehr) der eingetragene Host ist.
async fn handle_host_frame(broker: &Broker, ns: &str, frame: HostFrame, sender: &Tx) -> bool {
    let mut map = broker.namespaces.lock().await;
    let Some(namespace) = map.get_mut(ns) else {
        return false;
    };
    if !namespace
        .host
        .as_ref()
        .is_some_and(|h| h.same_channel(sender))
    {
        return false;
    }
    // Jedes Host-Frame ist ein Lebenszeichen für die Zombie-Erkennung.
    namespace.host_last_seen = now_ms();
    // Fachliche Deckel: kürzen, leeren oder verwerfen — die Verbindung
    // bleibt, jeder Hinweis steht einmal je Host-Sitzung im Log.
    let (frame, hinweis) = host_frame_deckeln(frame);
    if let Some(hinweis) = hinweis {
        if namespace.host_deckel_gemeldet.insert(hinweis) {
            tracing::warn!(
                "Namespace '{kennung}': Host-Frame über dem Deckel — {hinweis}",
                kennung = kurz(ns)
            );
        }
    }
    let Some(frame) = frame else {
        return true;
    };
    // Feld-Deckel: Ein Frame, das ein NEUES Feld anlegen würde, wird über
    // dem Deckel verworfen (und einmal gemeldet) — die Verbindung bleibt.
    let feld = match &frame {
        HostFrame::MatchAssigned { court_id, .. }
        | HostFrame::MatchCleared { court_id, .. }
        | HostFrame::ScoreUpdate { court_id, .. } => Some(*court_id),
        _ => None,
    };
    if let Some(court_id) = feld {
        if !namespace.feld_erlaubt(ns, court_id) {
            return true;
        }
    }
    match frame {
        HostFrame::MatchAssigned {
            court_id,
            court_label,
            hall,
            match_brief,
            on_court_since_ms,
            host_sets,
        } => {
            // Anzeige-Stand vor der Übernahme merken (Spec
            // monitor-livestand-push, S3): Der Nudge unten hängt daran, ob
            // sich für die Anzeigen wirklich etwas ändert.
            let vorher_brief = namespace.court_matches.get(&court_id).cloned();
            let vorher_label = namespace.court_labels.get(&court_id).cloned();
            let vorher_hall = namespace.court_hall.get(&court_id).cloned();
            // Der 1.-Aufruf-Zeitpunkt steht als `on_court_since_ms` in der
            // Übersicht und speist dort die Aufruf-Uhr — er gehört also in den
            // Vergleich (Review-Fund 20.08.2026). Ein erneutes `MatchAssigned`
            // mit korrigiertem Stempel ließ die Uhr sonst bis zur Hart-Frist
            // auf dem alten Wert stehen.
            let vorher_since = namespace.court_on_court_since.get(&court_id).copied();
            // Feldname (Anzeige) merken – der Monitor liest ihn.
            if !court_label.is_empty() {
                namespace.court_labels.insert(court_id, court_label);
            }
            // Halle des Felds merken – für die hallengefilterte Cloud-Ansage.
            namespace.court_hall.insert(court_id, hall);
            // Satzstand/Spielzustand nur bei einem ECHTEN Match-Wechsel
            // zurücksetzen. Ein erneutes `MatchAssigned` fürs selbe Match
            // (z. B. nach einem kurzen Tablet-Reconnect) darf den Monitor
            // nicht auf 0:0 zurückwerfen.
            // Geht hier ein anderes Spiel vom Feld, bekommt es das
            // Nachzügler-Fenster (Regel D der Spec tablet-stand-robust).
            if let Some(alt) = vorher_brief
                .as_ref()
                .filter(|b| b.match_id != match_brief.match_id)
            {
                namespace
                    .vor_match
                    .insert(court_id, (alt.match_id, std::time::Instant::now()));
            }
            let same_match = namespace
                .court_matches
                .get(&court_id)
                .map(|m| m.match_id == match_brief.match_id)
                .unwrap_or(false);
            if !same_match {
                namespace.court_scores.remove(&court_id);
                namespace.clear_court_state(court_id);
            }
            // 1.-Aufruf-Zeitpunkt: den autoritativen Host-Stempel übernehmen
            // (gleicher Wert auch bei Reconnect, frisch je Turnier → kein
            // veralteter Stand). Fehlt er (älterer Host), Eintrag entfernen.
            match on_court_since_ms {
                Some(ts) => {
                    namespace.court_on_court_since.insert(court_id, ts);
                }
                None => {
                    namespace.court_on_court_since.remove(&court_id);
                }
            }
            namespace
                .court_matches
                .insert(court_id, match_brief.clone());
            // Ändert sich für die Anzeigen etwas? Verglichen wird der
            // **ganze** Anzeige-Stand, nicht nur die Match-ID: Der Host
            // schickt `MatchAssigned` fürs selbe Match erneut, wenn sich die
            // Schiedsrichter-Besetzung oder das Finalisiert-Kennzeichen
            // geändert hat (`push_court` in `relay_client.rs`) — genau diese
            // Frames hätte ein `match_id`-Vergleich verworfen, und die
            // Änderung wäre auf den Cloud-Monitoren erst mit dem
            // Fallback-Poll erschienen (Review-Fund 19.08.2026).
            //
            // `same_match` bleibt davon unberührt: Es steuert das Räumen des
            // Satzstands und darf **nur** bei einem echten Match-Wechsel
            // greifen — sonst löschte eine Schiedsrichter-Zuteilung mitten im
            // Spiel den Stand.
            let anzeige_wechsel = vorher_brief.as_ref() != Some(&match_brief)
                || vorher_label.as_deref()
                    != namespace.court_labels.get(&court_id).map(|s| s.as_str())
                || vorher_hall.as_deref()
                    != namespace.court_hall.get(&court_id).map(|s| s.as_str())
                || vorher_since != namespace.court_on_court_since.get(&court_id).copied();
            if let Some(t) = namespace.tablets.get(&court_id) {
                // `host_sets` nur durchreichen (Spec tablet-stand-robust,
                // Regel A): Sie gelten für diesen Augenblick. Der Relay
                // behält sie nicht — in `court_matches` liegt nur der Brief.
                let _ = t.send(text(&ServerMsg::MatchAssigned {
                    match_brief,
                    host_sets,
                }));
            }
            // Anzeigen anstoßen (Spec monitor-livestand-push, S3) — schließt
            // das TODO(A1) an `monitor_conn`. **Nach** dem Eintrag in
            // `court_matches`: Die geweckte Anzeige holt sofort, und sie darf
            // nicht den Stand von vor der Zuweisung bekommen.
            if anzeige_wechsel {
                notify_monitor(namespace, court_id);
            }
        }
        HostFrame::ReloadTablets => {
            // Fernbefehl aus der Turnierleitung (Spec
            // `tablet-version-abgleich`). Die Marke kommt aus **unserer**
            // eingebetteten Seite: Die Cloud-Tablets haben sie von hier
            // geladen, nicht vom Turnier-PC — und beide Binärdateien tragen
            // verschiedene Stände.
            let msg = text(&ServerMsg::Reload {
                marke: seiten_marke().to_string(),
            });
            for tx in namespace.tablets.values() {
                let _ = tx.send(msg.clone());
            }
            tracing::info!(
                "Fernbefehl: {} Tablet(s) laden neu",
                namespace.tablets.len()
            );
        }
        HostFrame::OfficialCallCleared { court_id } => {
            // Die Turnierleitung hat den Ruf dieses Felds zurückgenommen.
            // Reiner Briefträger: Der Ruf lebt am Tablet, der Relay hält ihn
            // nicht vor — es gibt hier also nichts zu räumen. Ohne
            // verbundenes Tablet verfällt der Hinweis; der Turnier-PC sagt
            // es erneut, sobald das Tablet seinen Ruf wieder meldet.
            if let Some(t) = namespace.tablets.get(&court_id) {
                let _ = t.send(text(&ServerMsg::OfficialCallCleared));
            }
        }
        HostFrame::MatchCleared {
            court_id,
            court_label,
            hall,
        } => {
            if !court_label.is_empty() {
                namespace.court_labels.insert(court_id, court_label);
            }
            namespace.court_hall.insert(court_id, hall);
            let geraeumt = namespace.court_matches.remove(&court_id);
            // Das geräumte Spiel bekommt das Nachzügler-Fenster (Regel D).
            if let Some(alt) = geraeumt.as_ref() {
                namespace
                    .vor_match
                    .insert(court_id, (alt.match_id, std::time::Instant::now()));
            }
            let war_belegt = geraeumt.is_some();
            namespace.court_scores.remove(&court_id);
            namespace.clear_court_state(court_id);
            namespace.court_on_court_since.remove(&court_id);
            if let Some(t) = namespace.tablets.get(&court_id) {
                let _ = t.send(text(&ServerMsg::MatchCleared));
            }
            // Anzeigen anstoßen (Spec monitor-livestand-push, S3), nachdem
            // der Zwischenstand geräumt ist. Nur wenn das Feld überhaupt
            // belegt war — eine wiederholte Räumung ändert nichts.
            if war_belegt {
                notify_monitor(namespace, court_id);
            }
        }
        HostFrame::ScoreUpdate {
            court_id,
            match_id,
            sets,
            state,
        } => {
            // Satzstand-Spiegel des Hosts (Turnier-Befund 13.08.2026): Im
            // LAN(+Cloud)-Betrieb zählen die Tablets am Relay vorbei — nur
            // dieser Spiegel hält Cloud-Monitor/-Übersicht auf Stand. Der
            // Host ist autoritativ (kein Holder-Check wie beim Tablet-Weg),
            // aber der Stale-Schutz bleibt: Ein Nachzügler eines Matches,
            // das nicht (mehr) auf dem Feld liegt, wird verworfen — die
            // Frame-Reihenfolge Host→Relay ist FIFO, ein Widerspruch heißt
            // also „altes Spiel".
            if sets.len() > 10 || !match_id_matches_court(namespace, court_id, match_id) {
                return true;
            }
            // Ein LEERER Spiegel überschreibt keinen vorhandenen Stand: Ein
            // frisch ersetzter Turnier-PC (ohne `live-scores.json`) meldet
            // fürs laufende Match leere Sätze — der Live-Stand des zählenden
            // Cloud-Tablets darf dadurch nicht auf 0:0 zurückfallen.
            if !sets.is_empty() || !namespace.court_scores.contains_key(&court_id) {
                namespace.court_scores.insert(court_id, sets);
            }
            // Tablet-Spielzustand (Aufschlag, Pause) opak übernehmen — mit
            // derselben Größengrenze UND derselben Prüfung der EINGEBETTETEN
            // Match-ID wie beim direkten Tablet-`state_sync`
            // (`store_court_state`): Der Host-Cache wird bei einem reinen
            // BTP-Court-Move nicht sofort geleert und könnte sonst den State
            // des alten Spiels unter der neuen Match-ID einschleusen.
            if let Some(state) = state {
                let embedded_ok =
                    relay_proto::state_sync_match_id(&state).is_none_or(|m| m == match_id);
                // Ein Stand des ALTEN Spiels fällt wie bisher still weg —
                // gemeldet wird nur, was zum Feld-Match gehört und zu groß ist.
                if embedded_ok && state.len() > MAX_STATE_LEN {
                    namespace.melde_state_ueber_deckel(ns, court_id, state.len(), "Host-Spiegel");
                } else if embedded_ok
                    && namespace.tablets.contains_key(&court_id)
                    && namespace
                        .tablet_state_seit
                        .get(&court_id)
                        .is_some_and(|seit| seit.elapsed() < RIEGEL2_FENSTER)
                {
                    // Riegel 2 (Spec tablet-stand-robust, „über Kreuz"): Hat
                    // das Cloud-Tablet dieses Felds EBEN NOCH selbst
                    // gespiegelt, ist sein Zustand der aktuelle — der
                    // Spiegel des Hosts ist dann höchstens dessen Echo und
                    // darf ihn nicht zurückdrehen. Siehe `RIEGEL2_FENSTER`.
                } else if embedded_ok {
                    namespace.set_court_state(court_id, state);
                }
            }
            notify_monitor(namespace, court_id);
        }
        HostFrame::Freetext { id, hall, text } => {
            // Längen hart begrenzen (Schutz vor RAM-Aufblähung durch
            // pathologische Frames; char-genau, kein Byte-Slice-Panic).
            let text: String = text.chars().take(1000).collect();
            let hall: String = hall.chars().take(128).collect();
            // Neue Freitext-Ansage zwischenspeichern (dedup nach id, Cap 50) –
            // der Cloud-Ansage-Slave holt sie über /info/announce/state.
            if !namespace.freetext.iter().any(|f| f.id == id) {
                namespace
                    .freetext
                    .push(relay_proto::FreetextItem { id, hall, text });
                let len = namespace.freetext.len();
                if len > 50 {
                    namespace.freetext.drain(0..len - 50);
                }
            }
        }
        HostFrame::AnnounceJob { job } => {
            // Ansage-Auftrag für die ferne Halle (Spec `ansage-ferne-halle`).
            let id = job.id;
            if !namespace.ansage_auftrag_ablegen(job, now_ms()) {
                tracing::debug!("Ansage-Auftrag {id} verworfen (doppelt, zu alt oder zu groß)");
            }
        }
        HostFrame::ResultAck {
            req_id,
            ok,
            error,
            permanent,
            superseded,
        } => {
            if let Some(pending) = namespace.pending.remove(&req_id) {
                // Unverändert durchreichen: Der Relay urteilt nicht über
                // Ergebnisse (R5 liegt beim Host), er trägt nur dessen Urteil
                // weiter — samt der Frage, ob Wiederholen etwas bringt.
                let _ = pending.send(ResultResponse {
                    ok,
                    error,
                    permanent,
                    superseded,
                });
            }
        }
        HostFrame::Courts {
            courts,
            azure_tts,
            reconnect_legacy_rev,
        } => {
            // Vollständige Feld-Liste für das Cloud-Feldwechsel-Menü merken.
            // Leere Liste NICHT übernehmen: der Host schickt sie nur, um die
            // Azure-Vererbung zu transportieren, solange BTP noch kein
            // Turnier geladen hat — sie darf eine gültige Liste nicht wischen.
            if !courts.is_empty() {
                // Gedeckelt wie die Vorbereitungs-Liste daneben: Seit S9 hält
                // der Relay eine zweite, JSON-aufgeblähte Kopie der Feldliste
                // im Zwischenspeicher, die ein einziger Abruf entstehen lässt.
                // Ein bösartiger Host könnte damit Speicher binden
                // (Sicherheits-Review 20.08.2026). Kein echtes Turnier kommt
                // auch nur in die Nähe.
                let mut courts = courts;
                // `MAX_COURTS_PER_NS` (512) ist bewusst weiter als der
                // Feld-Deckel (128): Die Liste ist ein Menü, kein Zustand je
                // Feld. Felder der Liste gelten immer als geführt.
                courts.truncate(MAX_COURTS_PER_NS);
                namespace.courts = courts;
                namespace.feld_altlasten_raeumen();
                // Neue Feldliste = neue Übersicht; auch dieser Weg stößt nicht
                // an (Spec S9). Nach dem Schreiben gemeldet, nie davor.
                namespace.bump_overview_rev();
            }
            // Azure-Vererbung: jeder Push ist autoritativ, auch `None`
            // (Azure am Master deaktiviert → geerbte Config verfällt).
            namespace.azure_tts = azure_tts;
            // A2 / ADR 0017: Legacy-rev-Schalter des Hosts übernehmen (jeder
            // Push autoritativ) — steuert `ownership_active` beim nächsten
            // Reconnect. Ältere Hosts senden `false` per `#[serde(default)]`
            // (Ownership aktiv, sicherer Default).
            namespace.reconnect_legacy_rev = reconnect_legacy_rev;
        }
        HostFrame::Meetingpoint { mut view } => {
            // Jeder Push ersetzt den Stand (Muster `Prepared`), gedeckelt —
            // auch Hallen, Plätze und Texte (Security-Review M4).
            let kurz = |t: &mut String| {
                if t.chars().count() > MAX_MP_TEXT {
                    *t = t.chars().take(MAX_MP_TEXT).collect();
                }
            };
            view.partien.truncate(relay_proto::MAX_MP_PARTIEN);
            view.hallen.truncate(MAX_MP_HALLEN);
            view.hallen.iter_mut().for_each(kurz);
            kurz(&mut view.halle);
            for p in view.partien.iter_mut() {
                p.plaetze.truncate(MAX_MP_PLAETZE);
                kurz(&mut p.halle);
                kurz(&mut p.label);
                p.plaetze.iter_mut().for_each(|pl| kurz(&mut pl.name));
                if let Some(ar) = p.ar.as_mut() {
                    kurz(ar);
                }
                if let Some(feld) = p.aufgerufen_feld.as_mut() {
                    kurz(feld);
                }
            }
            namespace.meetingpoint = view;
        }
        HostFrame::MeetingpointAck { req_id, ok, error }
        | HostFrame::MonitorAuftragAck { req_id, ok, error } => {
            // Urteil des Hosts unverändert weiterreichen (R5 liegt dort).
            if let Some(pending) = namespace.pending.remove(&req_id) {
                let _ = pending.send(ResultResponse {
                    ok,
                    error,
                    permanent: false,
                    superseded: false,
                });
            }
        }
        HostFrame::Begegnung { sicht, sichten } => {
            // Schon gedeckelt (`host_frame_deckeln`). Jeder Push ersetzt den
            // Stand. Kein Anstoß über `/monitor-ws`: Die Seite fragt im
            // Sekundentakt mit Marke, und die Abonnenten „alle Felder“
            // (Übersicht, Kombi) zeigen die Begegnung nicht.
            // Ein Host vor dem Hallenspieltag schickt nur `sicht`.
            namespace.begegnungen = if sichten.is_empty() {
                sicht.into_iter().collect()
            } else {
                sichten
            };
        }
        HostFrame::TurnierTimer { timer, host_now_ms } => {
            // Schon gedeckelt. Das Ende auf die Uhr des Relays umrechnen —
            // dagegen zählen die Cloud-Anzeigen (`serverNowMs`). Einmal beim
            // Eingang, damit der Wert bis zum nächsten Push stabil bleibt
            // (Zustands-Marke der Monitore).
            let timer = timer.map(|t| t.auf_empfaengeruhr(host_now_ms, now_ms()));
            // Die Umrechnung trifft dasselbe Ende nur bis auf die Laufzeit des
            // Frames (und die Auflösung der Uhr, unter Windows ~16 ms): ein
            // erneut gesendeter, unveränderter Timer darf die Anzeigen nicht
            // wecken.
            if !timer_gleich(namespace.turnier_timer.as_ref(), timer.as_ref()) {
                namespace.turnier_timer = timer;
                // Übersicht neu bauen und alle Anzeigen sofort holen lassen —
                // der Timer gilt für alle Felder zugleich.
                namespace.bump_overview_rev();
                alle_monitore_anstossen(namespace);
            }
        }
        HostFrame::Prepared { mut prepared } => {
            // Aufgerufene Spiele der fernen Hallen für die Slave-Spielübersicht
            // + den Nachruf merken (Cluster C Stufe 2). Jeder Push ersetzt die
            // Liste vollständig — ein leerer Push (kein Aufruf offen) leert sie
            // bewusst. Cap gegen pathologische Frames.
            prepared.truncate(MAX_PREPARED);
            namespace.prepared = prepared;
        }
        // TL-Web (Turnierleitungs-Oberfläche): Die Wire-Typen stehen, der
        // Relay wertet sie aber noch nicht aus — Token-Map, Routen und
        // Weiterleitung kommen in einem eigenen Schritt
        // (docs/features/turnierleitung-web.md, ADR 0012/0012). Bis dahin
        // bewusst folgenlos verworfen, damit ein Host, der schon pusht, die
        // Verbindung nicht verliert. Absichtlich einzeln aufgeführt statt
        // per Auffang-Arm: So zwingt der Compiler beim Ausbau dazu, jede
        // Variante anzufassen.
        //
        // **Beim Ausbau zwingend:** `TlAck` muss die wartende Anfrage
        // auflösen (Muster `ResultAck`). Bleibt dieser Arm stehen, verpufft
        // auch die Absage, die der Host bereits sendet
        // (src-tauri/src/tablet/relay_client.rs) — jedes Gerät liefe dann
        // in den Zeitablauf statt eine Klartext-Meldung zu sehen.
        HostFrame::TlAuth { devices } => {
            // Zu viele: das ganze Frame verwerfen. Kappen wäre schlimmer —
            // dann gälte ein Teil der Geräte weiter und ein anderer nicht,
            // und der Widerruf wäre nur noch halb wirksam. Ohne diese Grenze
            // könnte ein fehlerhafter (oder feindlicher) Host mit einer
            // Millionenliste den Relay-Prozess in den Speichertod treiben —
            // und mit ihm die Tablets, Monitore und den Ergebnisweg **aller**
            // gleichzeitig laufenden Turniere.
            if devices.len() > MAX_TL_TOKENS {
                tracing::warn!(
                    "TlAuth für '{kennung}' verworfen: {} Geräte (Grenze {MAX_TL_TOKENS})",
                    devices.len(),
                    kennung = kurz(ns)
                );
                return true;
            }
            // **Ersetzen, nicht ergänzen**: Das ist der Widerruf. Ein
            // abhandengekommenes Tablet verliert seinen Zugang, sobald der
            // Turnier-PC ihn nicht mehr nennt — ergänzten wir hier, bliebe er
            // bis zum Turnierende gültig. Dieselbe Ersetzen-Regel gilt für
            // die Profil-Zuordnung (`tl_token_profile`, ADR 0025): Ein
            // widerrufener Zugang darf keinen Profil-Eintrag zurücklassen.
            namespace.tl_token_profile = devices
                .iter()
                .filter(|d| !d.token.is_empty())
                .map(|d| (d.token.clone(), d.profile_id.clone()))
                .collect();
            namespace.tl_tokens = devices
                .into_iter()
                .filter(|d| !d.token.is_empty())
                .map(|d| (d.token, d.id))
                .collect();
            // Plätze von Geräten aufgeben, deren Zugang eben widerrufen wurde.
            namespace
                .tl_devices
                .retain(|t, _| namespace.tl_tokens.contains_key(t));
            // Den Wegweiser mitziehen — sonst zeigte ein widerrufener Zugang
            // weiter auf sein Turnier, und nur die zweite Prüfung hielte ihn
            // auf. (Sperrreihenfolge: namespaces ist gehalten, tl_index folgt.)
            let mut index = broker.tl_index.lock().await;
            index.retain(|_, n| n != ns);
            for token in namespace.tl_tokens.keys() {
                // Einen fremden Eintrag **nicht** überschreiben: Sonst könnte
                // ein zweiter Namespace, der denselben Zugang nennt, ein
                // fremdes Gerät zu sich umleiten — es bekäme den Stand eines
                // fremden Turniers samt Spielernamen. Zufällige Zugänge
                // kollidieren praktisch nie; ein Riegel ohne Riegel ist
                // trotzdem keiner.
                match index.get(token) {
                    Some(vorhanden) if vorhanden != ns => {
                        tracing::warn!(
                            "TL-Zugang von '{kennung}' kollidiert mit '{anderes}' — ignoriert",
                            kennung = kurz(ns),
                            anderes = kurz(vorhanden)
                        );
                    }
                    _ => {
                        index.insert(token.clone(), ns.to_string());
                    }
                }
            }
        }
        HostFrame::TlState { rev, json } => {
            // Neue Revision → TL-Push-Abonnenten anstoßen (Spec
            // tl-web-push). VOR der Größenprüfung gemerkt, aber erst nach
            // dem Ablegen gesendet: Ein Nudge auf einen verworfenen Stand
            // schickte die Seiten nur in ein 503 statt in einen Abruf.
            let neue_rev = namespace.tl_state.as_ref().map(|(r, _)| *r) != Some(rev);
            if json.len() > relay_proto::MAX_TL_STATE_LEN {
                // Zu groß: nicht ablegen — der Relay trägt viele Turniere,
                // und ein Zustand, der aus dem Ruder läuft, darf sie nicht
                // mitnehmen. **Und den alten mit wegwerfen:** Bliebe er
                // liegen, bekäme jedes Gerät weiter 304 auf einen längst
                // eingefrorenen Feldplan und läse dazu „aktuell". Eine
                // ehrliche Fehlanzeige ist besser als ein falscher Plan, auf
                // den jemand ein Spiel setzt.
                tracing::warn!(
                    "TL-Zustand für '{kennung}' verworfen: {} Bytes (Grenze {MAX_STATE_LEN}) \
                     — die Oberfläche meldet sich als nicht verbunden",
                    json.len(),
                    kennung = kurz(ns)
                );
                namespace.tl_state = None;
            } else {
                namespace.tl_state = Some((rev, json));
                if neue_rev {
                    notify_tl(namespace, rev);
                }
            }
        }
        HostFrame::TlAck { req_id, response } => {
            if let Some(pending) = namespace.tl_pending.remove(&req_id) {
                let _ = pending.send(response);
            }
        }
        HostFrame::TlSearchResult { req_id, json } => {
            if let Some(pending) = namespace.search_pending.remove(&req_id) {
                // Eigener Deckel — der Host kürzt selbst darunter; was
                // trotzdem größer ist, wird zur ehrlichen Fehlanzeige.
                let _ = pending.send(if json.len() > relay_proto::MAX_TL_SEARCH_LEN {
                    String::new()
                } else {
                    json
                });
            }
        }
        HostFrame::OfficialDetail { req_id, json } => {
            if let Some(pending) = namespace.official_pending.remove(&req_id) {
                // Größen-Deckel wie beim Verlauf: Eine überlange Antwort
                // wird zur ehrlichen Fehlanzeige statt zum Speicherfresser.
                let _ = pending.send(if json.len() > relay_proto::MAX_TIMELINE_LEN {
                    String::new()
                } else {
                    json
                });
            }
        }
        // Größen-Deckel gilt auch hier: ein überlanger Verlauf wird zur
        // ehrlichen Fehlanzeige statt zum Speicherfresser.
        HostFrame::TimelineData {
            req_id,
            found,
            json,
        } => {
            if let Some(pending) = namespace.timeline_pending.remove(&req_id) {
                let zu_gross = json.len() > relay_proto::MAX_TIMELINE_LEN;
                let _ = pending.send(if zu_gross {
                    (false, String::new())
                } else {
                    (found, json)
                });
            }
        }
        // Zettel-Antwort (ADR 0039), Geschwister der TimelineData-Antwort
        // darüber. Eigener Größen-Deckel: Ein Zettel ist HTML und damit
        // deutlich größer als ein Verlauf — MAX_SHEET_LEN je Match, mal
        // der Stapel-Deckel, plus Rahmen.
        HostFrame::ScoresheetData {
            req_id,
            found,
            html,
        } => {
            if let Some(pending) = namespace.sheet_pending.remove(&req_id) {
                let zu_gross = html.len() > MAX_SCORESHEET_HTML_LEN;
                let _ = pending.send(if zu_gross {
                    (false, String::new())
                } else {
                    (found, html)
                });
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use relay_proto::{CourtExpectation, MatchBrief, PlayerBrief};

    #[test]
    fn pairing_code_is_eight_digits_and_random() {
        // Format: genau 8 Ziffern, führende Nullen erlaubt.
        let a = gen_pairing_code().unwrap();
        assert!(
            valid_pairing_code(&a),
            "Code nicht 8-stellig numerisch: {a}"
        );
        // Zwei Züge kollidieren praktisch nie – schützt vor einem
        // versehentlich konstanten Generator (z. B. vergessener Zufall).
        let b = gen_pairing_code().unwrap();
        let c = gen_pairing_code().unwrap();
        assert!(a != b || b != c, "Generator liefert konstant {a}");
    }

    #[test]
    fn valid_pairing_code_rejects_non_digits_and_wrong_length() {
        assert!(valid_pairing_code("00000000"));
        assert!(valid_pairing_code("12345678"));
        assert!(!valid_pairing_code("1234567"));
        assert!(!valid_pairing_code("123456789"));
        assert!(!valid_pairing_code("12a45678"));
        assert!(!valid_pairing_code("a1b2c3d4-e5f6-7890-abcd-ef1234567890"));
        assert!(!valid_pairing_code(""));
    }

    #[test]
    fn flag_lookup_liefert_svg_und_wehrt_traversal_ab() {
        // Regulärer Abruf: die gebündelten Länder-SVGs sind auffindbar.
        assert!(flag_lookup("GER.svg").is_some());
        // Unbekanntes Kürzel: kein Treffer, kein Fehler.
        assert!(flag_lookup("XXX.svg").is_none());
        assert!(flag_lookup("").is_none());
        // Pfad-Spielereien laufen ins Leere — die Datei kommt aus dem
        // Anfrage-Pfad und darf das Bündel nie verlassen.
        assert!(flag_lookup("../Cargo.toml").is_none());
        assert!(flag_lookup("a/GER.svg").is_none());
        assert!(flag_lookup("a\\GER.svg").is_none());
    }

    #[test]
    fn valid_namespace_accepts_uuid_rejects_garbage() {
        assert!(valid_namespace("a1b2c3d4-e5f6-7890-abcd-ef1234567890"));
        assert!(!valid_namespace(""));
        assert!(!valid_namespace("not-a-uuid"));
        // 32 Hex ohne Bindestriche – falsche Form.
        assert!(!valid_namespace("a1b2c3d4e5f67890abcdef1234567890abcd"));
        assert!(!valid_namespace("../../../etc/passwd"));
    }

    #[test]
    fn monitor_base_keeps_the_mount_path() {
        // Der Relay läuft hinter nginx unter /bts-relay/ – der Präfix muss
        // im Basis-Pfad erhalten bleiben, sonst zeigen die State-/Asset-
        // URLs des Monitors ins Leere.
        assert_eq!(
            monitor_base("https://badhub.de/bts-relay", "ns1"),
            "/bts-relay/ns1/"
        );
        assert_eq!(
            monitor_base("https://badhub.de/bts-relay/", "ns1"),
            "/bts-relay/ns1/"
        );
        // Relay direkt auf der Domain-Wurzel.
        assert_eq!(monitor_base("https://relay.example.com", "ns1"), "/ns1/");
    }

    #[test]
    fn tafel_html_traegt_den_relay_praefix() {
        let html = render_tafel_html(
            "device",
            &monitor_base("https://badhub.de/bts-relay", "ns1"),
            "",
        );
        assert!(html.contains(r#"var BASE = "/bts-relay/ns1/";"#));
        assert!(html.contains(r#"var MODE = "device";"#));
        assert!(!html.contains("__COURT_LABEL__"));
    }

    #[test]
    fn anzeige_html_traegt_relay_praefix_und_leere_pin() {
        let html = render_anzeige_html(&monitor_base("https://badhub.de/bts-relay", "ns1"));
        assert!(html.contains(r#"var BASE = "/bts-relay/ns1/";"#));
        assert!(
            html.contains(r#"var p = "";"#),
            "Relay kennt die PIN nicht → Client fällt auf 0000"
        );
        assert!(!html.contains("__BASE__") && !html.contains("__TABLET_PIN__"));
    }

    #[tokio::test]
    async fn feldliste_nennt_belegte_felder() {
        // Spec zaehltafel-anzeige-huelle: „Zum Zählen wechseln" warnt vor einem
        // belegten Feld — auch im Cloud-Pfad braucht die Liste dafür `occupied`.
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        let (tab, _trx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(NS).unwrap();
            n.courts = vec![
                relay_proto::CourtBrief {
                    id: 7,
                    label: "Feld 7".into(),
                    hall: String::new(),
                    hall_color: None,
                },
                relay_proto::CourtBrief {
                    id: 8,
                    label: "Feld 8".into(),
                    hall: String::new(),
                    hall_color: None,
                },
            ];
            n.tablets.insert(7, tab);
        }
        let r = courts_list(State(broker.clone()), Path(NS.into()))
            .await
            .into_response();
        assert_eq!(r.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(r.into_body(), 8192).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v[0]["id"], serde_json::json!(7));
        assert_eq!(v[0]["occupied"], serde_json::json!(true));
        assert_eq!(v[1]["occupied"], serde_json::json!(false));
    }

    fn brief(id: i64) -> MatchBrief {
        MatchBrief {
            match_id: id,
            team_a: vec![PlayerBrief {
                id: 1,
                name: "Anna".into(),
                nationality: Some("GER".into()),
                club: None,
            }],
            team_b: vec![PlayerBrief {
                id: 11,
                name: "Ben".into(),
                nationality: None,
                club: None,
            }],
            event_label: "HE G1".into(),
            best_of_sets: 3,
            target_score: 21,
            cap_score: 30,
            interval_at: Some(11),
            discipline: "mens_singles".into(),
            class_label: String::new(),
            match_number: Some(14),
            scorekeeper: Vec::new(),
            scorekeeper_assigned: false,
            show_club_names: false,
            show_club_logos: false,
            finalized: false,
            sr_names: Vec::new(),
            ar_names: Vec::new(),
            teams_correction: false,
            feld_check: false,
            shuttle_counter: false,
            injury_guide_secs: 0,
            seed_a: None,
            seed_b: None,
        }
    }

    /// Registriert `tx` als Host des Namespace (wie eine frisch
    /// angenommene Host-Verbindung).
    async fn register_host(broker: &Broker, ns: &str, tx: &Tx) {
        let mut map = broker.namespaces.lock().await;
        let namespace = map.entry(ns.into()).or_insert_with(Namespace::new);
        namespace.host = Some(tx.clone());
        namespace.host_last_seen = now_ms();
        namespace.host_weg_seit = None;
    }

    /// Legt einen Namespace mit registriertem Host und einem Tablet (an
    /// Feld `court_id`) an; liefert Tablet-Empfangsende + Host-Sender.
    async fn broker_with_tablet(court_id: i64) -> (Broker, mpsc::Receiver<Message>, Tx) {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (tx, rx) = kanal_test();
        let (host_tx, _host_rx) = kanal_test();
        let mut map = broker.namespaces.lock().await;
        let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
        ns.tablets.insert(court_id, tx);
        ns.host = Some(host_tx.clone());
        ns.host_last_seen = now_ms();
        drop(map);
        (broker, rx, host_tx)
    }

    // ───────────── Tablet-Sitzung ohne Transport (ADR 0048) ─────────────
    //
    // Erst durch das Herauslösen aus `tablet_conn` prüfbar: Vorher steckte
    // diese Logik in einer Funktion, die eine echte WebSocket verlangte, und
    // war deshalb von keinem einzigen Test berührt.

    /// Namespace, der `valid_namespace` genügt (kanonische UUID-Form).
    fn test_ns() -> String {
        "00000000-0000-4000-8000-000000000001".to_string()
    }

    /// Belegt ein Feld über die Sitzung und gibt es beim Abräumen wieder frei.
    #[tokio::test]
    async fn sitzung_belegt_feld_und_gibt_es_beim_abraeumen_frei() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        let mut sitzung = TabletSitzung::neu(ns.clone());

        let identify =
            r#"{"type":"identify","courtId":7,"courtLabel":"Feld 7","deviceId":"geraet-a"}"#;
        assert_eq!(
            sitzung.verarbeite(&broker, identify, &tx).await,
            SitzungsSchritt::Weiter
        );

        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).expect("Namespace angelegt");
            assert!(n.tablets.contains_key(&7), "Feld muss belegt sein");
            assert_eq!(
                n.tablet_devices.get(&7).map(String::as_str),
                Some("geraet-a")
            );
        }

        sitzung.abraeumen(&broker, &tx).await;

        let map = broker.namespaces.lock().await;
        assert!(
            map.get(&ns).map(|n| n.tablets.is_empty()).unwrap_or(true),
            "nach dem Abräumen darf kein Tablet-Eintrag bleiben"
        );
    }

    /// Die Geräte-Kennung muss **unverfälscht** ankommen: `attach_tablet`
    /// entscheidet über sie, ob ein Reconnect dasselbe Gerät ist (ADR 0017).
    /// Ein Träger, der sie unterwegs ersetzte, brächte die
    /// Reconnect-Ownership auf eine falsche Grundlage.
    #[tokio::test]
    async fn sitzung_reicht_die_geraete_kennung_unveraendert_durch() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        let mut sitzung = TabletSitzung::neu(ns.clone());

        let identify =
            r#"{"type":"identify","courtId":3,"courtLabel":"Feld 3","deviceId":"tablet-XYZ-123"}"#;
        sitzung.verarbeite(&broker, identify, &tx).await;

        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).expect("Namespace");
        assert_eq!(
            n.tablet_devices.get(&3).map(String::as_str),
            Some("tablet-XYZ-123"),
            "die Kennung des Endgeräts darf unterwegs nicht ersetzt werden"
        );
    }

    /// Zwei Sitzungen mit **eigenen** Kanälen dürfen einander nicht
    /// autorisieren. Das ist die Invariante, die der geplante Träger tragen
    /// muss: Teilten sich Substrome einen Kanal, gälte jeder als Halter
    /// jedes Felds — und ein Ergebnis liefe ins fremde Feld, ohne dass ein
    /// bestehender Test rot würde.
    #[tokio::test]
    async fn zwei_sitzungen_autorisieren_nur_ihr_eigenes_feld() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, _rx_b) = kanal_test();

        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(
            &broker,
            r#"{"type":"identify","courtId":1,"courtLabel":"F1","deviceId":"a"}"#,
            &tx_a,
        )
        .await;
        b.verarbeite(
            &broker,
            r#"{"type":"identify","courtId":2,"courtLabel":"F2","deviceId":"b"}"#,
            &tx_b,
        )
        .await;

        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).expect("Namespace");
        assert!(is_holder(n, 1, &tx_a), "A hält sein eigenes Feld");
        assert!(is_holder(n, 2, &tx_b), "B hält sein eigenes Feld");
        assert!(!is_holder(n, 2, &tx_a), "A darf Feld 2 NICHT autorisieren");
        assert!(!is_holder(n, 1, &tx_b), "B darf Feld 1 NICHT autorisieren");
    }

    /// Ein belegtes Feld weist die zweite Sitzung ab, statt sie zu verdrängen
    /// — sie wartet auf „Übernehmen" (R4).
    #[tokio::test]
    async fn belegtes_feld_laesst_die_zweite_sitzung_warten() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, mut rx_b) = kanal_test();

        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        let ident_a = r#"{"type":"identify","courtId":5,"courtLabel":"F5","deviceId":"a"}"#;
        let ident_b = r#"{"type":"identify","courtId":5,"courtLabel":"F5","deviceId":"b"}"#;
        a.verarbeite(&broker, ident_a, &tx_a).await;
        b.verarbeite(&broker, ident_b, &tx_b).await;

        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).expect("Namespace");
            assert!(is_holder(n, 5, &tx_a), "die erste Sitzung schiedst");
            assert!(!is_holder(n, 5, &tx_b), "die zweite wartet");
        }
        let antwort = rx_b.recv().await.expect("CourtOccupied erwartet");
        match antwort {
            Message::Text(t) => assert!(
                t.as_str().contains("court_occupied") || t.as_str().contains("courtOccupied"),
                "unerwartete Antwort an die wartende Sitzung: {t}"
            ),
            anderes => panic!("unerwarteter Frame: {anderes:?}"),
        }
    }

    // ───── Tote Slots, Halterschaft, Feld-Schlüssel (Spec relay-haerten, PR 3) ─────

    fn ident(feld: i64, geraet: &str) -> String {
        format!(
            r#"{{"type":"identify","courtId":{feld},"courtLabel":"F{feld}","deviceId":"{geraet}"}}"#
        )
    }

    /// Alle bisher angekommenen Text-Frames eines Kanals.
    fn texte(rx: &mut mpsc::Receiver<Message>) -> Vec<String> {
        let mut aus = Vec::new();
        while let Ok(m) = rx.try_recv() {
            if let Message::Text(t) = m {
                aus.push(t.to_string());
            }
        }
        aus
    }

    async fn haelt(broker: &Broker, ns: &str, feld: i64, tx: &Tx) -> bool {
        haelt_feld(broker, ns, feld, tx).await
    }

    #[tokio::test]
    async fn zweites_identify_fuer_anderes_feld_wird_verworfen() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        s.verarbeite(&broker, &ident(1, "a"), &tx).await;
        assert_eq!(
            s.verarbeite(&broker, &ident(2, "a"), &tx).await,
            SitzungsSchritt::Weiter,
            "die Verbindung bleibt"
        );
        assert_eq!(s.court, Some(1));
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).expect("Namespace");
        assert_eq!(n.tablets.keys().copied().collect::<Vec<_>>(), vec![1]);
        assert!(!n.tablet_devices.contains_key(&2));
    }

    #[tokio::test]
    async fn namespace_ist_nach_feldwechsel_und_trennen_weg() {
        // Früher belegte jedes weitere `identify` ein Feld mehr, beim Trennen
        // wurde nur das letzte gelöst — der Namespace blieb bis zum
        // Relay-Neustart stehen.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        for feld in [1, 2, 3, 4] {
            s.verarbeite(&broker, &ident(feld, "a"), &tx).await;
        }
        s.abraeumen(&broker, &tx).await;
        // (Nach der Karenz — bis dahin bleibt der Namespace stehen.)
        fegen(&broker, now_ms() + HOST_KARENZ_MS).await;
        assert!(
            !broker.namespaces.lock().await.contains_key(&ns),
            "kein toter Slot hält den Namespace"
        );
    }

    #[tokio::test]
    async fn identify_des_halters_ist_folgenlos() {
        // Die Seite wiederholt `identify`, solange sie kein Spiel bekommt.
        // Früher verdrängte der Relay dabei die EIGENE Sitzung.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let (tx, mut rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        s.verarbeite(&broker, &ident(5, "a"), &tx).await;
        assert_eq!(texte(&mut host_rx).len(), 1, "ein TabletConnected");
        texte(&mut rx);

        for _ in 0..3 {
            s.verarbeite(&broker, &ident(5, "a"), &tx).await;
        }
        assert!(
            texte(&mut rx).is_empty(),
            "kein SessionSuperseded an sich selbst, kein zweites StateRestore"
        );
        assert!(
            texte(&mut host_rx).is_empty(),
            "kein zweites TabletConnected"
        );
        assert!(haelt(&broker, &ns, 5, &tx).await);
    }

    #[tokio::test]
    async fn belegt_retry_greift_nach_freigabe() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, mut rx_b) = kanal_test();
        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(&broker, &ident(5, "a"), &tx_a).await;
        b.verarbeite(&broker, &ident(5, "b"), &tx_b).await;
        assert!(texte(&mut rx_b).iter().any(|t| t.contains("occupied")));
        assert!(!haelt(&broker, &ns, 5, &tx_b).await);

        // A geht; Bs nächster Versuch (der 4-s-Retry der Seite) bekommt das Feld.
        a.abraeumen(&broker, &tx_a).await;
        b.verarbeite(&broker, &ident(5, "b"), &tx_b).await;
        assert!(haelt(&broker, &ns, 5, &tx_b).await);
    }

    #[tokio::test]
    async fn uebernahme_hin_und_zurueck() {
        // A zählt, B übernimmt, A übernimmt zurück. Früher wurde As
        // Rück-Übernahme still verworfen — die Seite zählte weiter, der
        // Relay warf ihre Punkte weg.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let (tx_a, mut rx_a) = kanal_test();
        let (tx_b, mut rx_b) = kanal_test();
        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(&broker, &ident(5, "a"), &tx_a).await;
        b.verarbeite(&broker, &ident(5, "b"), &tx_b).await;

        let uebernehmen = |geraet: &str| format!(r#"{{"type":"take_over","deviceId":"{geraet}"}}"#);
        b.verarbeite(&broker, &uebernehmen("b"), &tx_b).await;
        assert!(haelt(&broker, &ns, 5, &tx_b).await);
        assert!(texte(&mut rx_a).iter().any(|t| t.contains("superseded")));

        a.verarbeite(&broker, &uebernehmen("a"), &tx_a).await;
        assert!(haelt(&broker, &ns, 5, &tx_a).await, "A hält wieder");
        assert!(texte(&mut rx_b).iter().any(|t| t.contains("superseded")));

        // As Punkt erreicht den Host, Bs nicht mehr.
        texte(&mut host_rx);
        let punkt = r#"{"type":"score_update","scoreA":3,"scoreB":1}"#;
        b.verarbeite(&broker, punkt, &tx_b).await;
        assert!(texte(&mut host_rx).is_empty(), "B ist verdrängt");
        a.verarbeite(&broker, punkt, &tx_a).await;
        assert!(
            texte(&mut host_rx)
                .iter()
                .any(|t| t.contains("score_update")),
            "As Punkte kommen an"
        );
        // Wer das Feld hält, kann nicht noch einmal „übernehmen".
        a.verarbeite(&broker, &uebernehmen("a"), &tx_a).await;
        assert!(texte(&mut rx_a).is_empty(), "keine Selbst-Verdrängung");
    }

    #[tokio::test]
    async fn akku_nur_vom_halter() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, _rx_b) = kanal_test();
        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(&broker, &ident(5, "a"), &tx_a).await;
        b.verarbeite(&broker, &ident(5, "b"), &tx_b).await;
        texte(&mut host_rx);

        let akku = r#"{"type":"battery","percent":12,"charging":false}"#;
        b.verarbeite(&broker, akku, &tx_b).await;
        assert!(
            texte(&mut host_rx).is_empty(),
            "das wartende Tablet zählt nicht"
        );
        a.verarbeite(&broker, akku, &tx_a).await;
        assert!(texte(&mut host_rx).iter().any(|t| t.contains("battery")));
    }

    #[tokio::test]
    async fn host_unbekanntes_feld_wird_beim_abgang_geraeumt() {
        // Zwei Tablets ohne Host: eines hält den Namespace, das andere
        // hinterlässt für sein (dem Host unbekanntes) Feld Stand und Sätze.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, _rx_b) = kanal_test();
        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(&broker, &ident(1, "a"), &tx_a).await;
        b.verarbeite(&broker, &ident(77, "b"), &tx_b).await;
        b.verarbeite(
            &broker,
            r#"{"type":"score_update","scoreA":3,"scoreB":1}"#,
            &tx_b,
        )
        .await;
        b.verarbeite(
            &broker,
            r#"{"type":"state_sync","state":"{\"x\":1}"}"#,
            &tx_b,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).expect("Namespace");
            assert!(n.court_scores.contains_key(&77) && n.court_state.contains_key(&77));
        }

        b.abraeumen(&broker, &tx_b).await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).expect("A hält den Namespace");
        assert!(!n.feld_gefuehrt(77), "nichts bleibt für Feld 77");
        assert_eq!(n.feld_schluessel_anzahl(), 1);
    }

    #[tokio::test]
    async fn host_bekanntes_feld_behaelt_den_stand() {
        // Der gesicherte Stand ist genau das, was ein Ersatzgerät nach dem
        // Ausfall des Tablets bekommt — er darf beim Abgang NICHT gehen.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::MatchAssigned {
                court_id: 5,
                court_label: "Feld 5".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host_tx,
        )
        .await;
        let (tx, _rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        s.verarbeite(&broker, &ident(5, "a"), &tx).await;
        s.verarbeite(
            &broker,
            r#"{"type":"state_sync","state":"{\"match\":{\"id\":7}}"}"#,
            &tx,
        )
        .await;
        s.abraeumen(&broker, &tx).await;

        // Ein Ersatzgerät bekommt den Stand.
        let (tx_neu, mut rx_neu) = kanal_test();
        let mut ersatz = TabletSitzung::neu(ns.clone());
        ersatz
            .verarbeite(&broker, &ident(5, "ersatz"), &tx_neu)
            .await;
        assert!(
            texte(&mut rx_neu)
                .iter()
                .any(|t| t.contains("state_restore")),
            "StateRestore für das Ersatzgerät"
        );
    }

    #[tokio::test]
    async fn feld_schluessel_deckel_gilt_ohne_feldliste() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let zuweisen = async |feld: i64, spiel: i64| {
            handle_host_frame(
                &broker,
                &ns,
                HostFrame::MatchAssigned {
                    court_id: feld,
                    court_label: format!("F{feld}"),
                    hall: String::new(),
                    match_brief: brief(spiel),
                    on_court_since_ms: None,
                    host_sets: Vec::new(),
                },
                &host_tx,
            )
            .await
        };
        for feld in 1..=MAX_FELD_SCHLUESSEL_JE_NS as i64 {
            assert!(zuweisen(feld, feld).await);
        }
        // Das 129. Feld wird verworfen — die Verbindung bleibt (`true`).
        assert!(zuweisen(9999, 1).await, "der Host wird nicht getrennt");
        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).unwrap();
            assert_eq!(n.court_matches.len(), MAX_FELD_SCHLUESSEL_JE_NS);
            assert!(!n.feld_gefuehrt(9999));
            assert!(n.feld_deckel_gemeldet);
        }
        // Ein schon geführtes Feld nimmt weiter Änderungen an.
        assert!(zuweisen(3, 4242).await);
        let map = broker.namespaces.lock().await;
        assert_eq!(map.get(&ns).unwrap().court_matches[&3].match_id, 4242);
        // Auch ein Tablet legt über dem Deckel kein neues Feld an.
        drop(map);
        let (tx, _rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        assert_eq!(
            s.verarbeite(&broker, &ident(8888, "a"), &tx).await,
            SitzungsSchritt::Schliessen
        );
    }

    #[tokio::test]
    async fn uebernahme_legt_keinen_namespace_ueber_dem_limit_an() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        {
            let mut map = broker.namespaces.lock().await;
            for i in 0..MAX_NAMESPACES {
                map.insert(format!("voll-{i}"), Namespace::new());
            }
        }
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        // Eine Sitzung, die ihr Feld kennt, deren Namespace es aber nicht
        // (mehr) gibt.
        let mut s = TabletSitzung::neu(ns.clone());
        s.court = Some(1);
        s.verarbeite(&broker, r#"{"type":"take_over","deviceId":"a"}"#, &tx)
            .await;
        let map = broker.namespaces.lock().await;
        assert_eq!(map.len(), MAX_NAMESPACES);
        assert!(!map.contains_key(&ns));
    }

    #[tokio::test]
    async fn verdraengtes_tablet_zaehlt_nicht_mehr() {
        // Ohne den Sitzungs-Merker `active` hängt alles an `is_holder`: Ein
        // verdrängtes Tablet, das einfach weiterzählt, erreicht den Host
        // mit keinem Frame.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, _rx_b) = kanal_test();
        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(&broker, &ident(5, "a"), &tx_a).await;
        b.verarbeite(&broker, &ident(5, "b"), &tx_b).await;
        b.verarbeite(&broker, r#"{"type":"take_over","deviceId":"b"}"#, &tx_b)
            .await;
        texte(&mut host_rx);
        for frame in [
            r#"{"type":"score_update","scoreA":3,"scoreB":1}"#,
            r#"{"type":"state_sync","state":"{}"}"#,
            r#"{"type":"battery","percent":50,"charging":true}"#,
            r#"{"type":"alert","injury":true,"official":false}"#,
        ] {
            a.verarbeite(&broker, frame, &tx_a).await;
        }
        assert!(texte(&mut host_rx).is_empty());
        let map = broker.namespaces.lock().await;
        assert!(!map.get(&ns).unwrap().court_state.contains_key(&5));
    }

    #[tokio::test]
    async fn uebernahme_an_inzwischen_freiem_feld() {
        // A zählte, B wartete; A ist gegangen. Bs „Übernehmen" bekommt das
        // freie Feld samt gesichertem Stand.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::MatchAssigned {
                court_id: 5,
                court_label: "Feld 5".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host_tx,
        )
        .await;
        let (tx_a, _rx_a) = kanal_test();
        let (tx_b, mut rx_b) = kanal_test();
        let mut a = TabletSitzung::neu(ns.clone());
        let mut b = TabletSitzung::neu(ns.clone());
        a.verarbeite(&broker, &ident(5, "a"), &tx_a).await;
        a.verarbeite(
            &broker,
            r#"{"type":"state_sync","state":"{\"match\":{\"id\":7}}"}"#,
            &tx_a,
        )
        .await;
        b.verarbeite(&broker, &ident(5, "b"), &tx_b).await;
        a.abraeumen(&broker, &tx_a).await;
        texte(&mut rx_b);
        texte(&mut host_rx);

        assert_eq!(
            b.verarbeite(&broker, r#"{"type":"take_over","deviceId":"b"}"#, &tx_b)
                .await,
            SitzungsSchritt::Weiter
        );
        assert!(haelt(&broker, &ns, 5, &tx_b).await);
        assert!(texte(&mut rx_b).iter().any(|t| t.contains("state_restore")));
        assert!(texte(&mut host_rx)
            .iter()
            .any(|t| t.contains("tablet_connected")));
    }

    #[tokio::test]
    async fn abgewiesene_uebernahme_schliesst_die_verbindung() {
        // Greift bei der Übernahme ein Deckel (hier: das Tablet-Limit),
        // darf die Seite nicht glauben, sie zähle — die Verbindung endet.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        let (fremd, _fremd_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.entry(ns.clone()).or_insert_with(Namespace::new);
            for feld in 0..MAX_TABLETS_PER_NS as i64 {
                n.tablets.insert(1000 + feld, fremd.clone());
            }
        }
        let mut s = TabletSitzung::neu(ns.clone());
        s.court = Some(5);
        assert_eq!(
            s.verarbeite(&broker, r#"{"type":"take_over","deviceId":"a"}"#, &tx)
                .await,
            SitzungsSchritt::Schliessen
        );
        assert!(!haelt(&broker, &ns, 5, &tx).await);
    }

    #[tokio::test]
    async fn neue_feldliste_raeumt_alte_feldnamen() {
        // Ein Turnier-PC bleibt über mehrere Turniere verbunden: Die Namen
        // und Hallen der alten Felder dürfen nicht auf den Deckel zählen.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        for feld in 1..=100 {
            handle_host_frame(
                &broker,
                &ns,
                HostFrame::MatchCleared {
                    court_id: feld,
                    court_label: format!("alt {feld}"),
                    hall: "Halle".into(),
                },
                &host_tx,
            )
            .await;
        }
        let liste = |ids: std::ops::RangeInclusive<i64>| HostFrame::Courts {
            courts: ids
                .map(|id| relay_proto::CourtBrief {
                    id,
                    label: format!("neu {id}"),
                    hall: String::new(),
                    hall_color: None,
                })
                .collect(),
            azure_tts: None,
            reconnect_legacy_rev: false,
        };
        handle_host_frame(&broker, &ns, liste(201..=220), &host_tx).await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).unwrap();
        assert!(n.court_labels.is_empty() && n.court_hall.is_empty());
        assert_eq!(n.feld_schluessel_anzahl(), 20);
    }

    // ───────── Deckel und Mengen-Takt (Spec relay-haerten, PR 4) ─────────

    fn zuweisung(feld: i64, label: &str, host_sets: usize) -> HostFrame {
        HostFrame::MatchAssigned {
            court_id: feld,
            court_label: label.to_string(),
            hall: "H".repeat(500),
            match_brief: brief(7),
            on_court_since_ms: None,
            host_sets: vec![SetAb { a: 21, b: 19 }; host_sets],
        }
    }

    #[tokio::test]
    async fn elf_saetze_werden_verworfen_verbindung_bleibt() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let (tx, _rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        s.verarbeite(&broker, &ident(5, "a"), &tx).await;
        texte(&mut host_rx);

        let saetze = |n: usize| {
            let liste = vec![r#"{"a":21,"b":19}"#; n].join(",");
            format!(r#"{{"type":"score_update","scoreA":1,"scoreB":0,"setsHistory":[{liste}]}}"#)
        };
        assert_eq!(
            s.verarbeite(&broker, &saetze(11), &tx).await,
            SitzungsSchritt::Weiter,
            "die Verbindung bleibt"
        );
        assert!(
            texte(&mut host_rx).is_empty(),
            "elf Sätze gehen nicht weiter"
        );
        assert!(s.saetze_gemeldet);
        // Zehn Sätze sind in Ordnung.
        s.verarbeite(&broker, &saetze(10), &tx).await;
        assert!(texte(&mut host_rx)
            .iter()
            .any(|t| t.contains("score_update")));
    }

    #[test]
    fn zu_grosser_brief_wird_einmal_gemeldet() {
        let mut gross = brief(7);
        gross.team_a[0].name = "x".repeat(MAX_BRIEF_LEN);
        let (frame, hinweis) = host_frame_deckeln(HostFrame::MatchAssigned {
            court_id: 1,
            court_label: "1".into(),
            hall: String::new(),
            match_brief: gross,
            on_court_since_ms: None,
            host_sets: Vec::new(),
        });
        assert!(frame.is_none(), "die Zuweisung wird verworfen");
        let hinweis = hinweis.expect("Hinweis fürs Log");
        // „Einmal": derselbe Hinweis landet nur einmal in der Merkliste.
        let mut gemeldet = std::collections::HashSet::new();
        assert!(gemeldet.insert(hinweis));
        assert!(!gemeldet.insert(hinweis));
    }

    #[test]
    fn echter_brief_bleibt_weit_unter_dem_deckel() {
        // Messung für den Brief-Deckel: ein Doppel mit langen Namen, Verein,
        // Schiedsrichter und Aufschlagrichter.
        let mut b = brief(7);
        let vorlage = b.team_a[0].clone();
        let spieler = |n: i64| {
            let mut p = vorlage.clone();
            p.id = n;
            p.name = "Maximilian-Alexander von Hohenzollern-Sigmaringen".into();
            p
        };
        b.team_a = vec![spieler(1), spieler(2)];
        b.team_b = vec![spieler(3), spieler(4)];
        b.sr_names = vec!["Schiedsrichterin Mit Langem Namen".into()];
        b.ar_names = vec!["Aufschlagrichter Mit Langem Namen".into()];
        let laenge = serde_json::to_vec(&b).unwrap().len();
        assert!(laenge < 2 * 1024, "{laenge} Bytes");
        assert!(laenge * 8 < MAX_BRIEF_LEN, "achtfache Reserve");
    }

    #[test]
    fn lange_labels_werden_gekuerzt() {
        let (frame, hinweis) = host_frame_deckeln(zuweisung(1, &"ä".repeat(999), 0));
        assert!(hinweis.is_none(), "Kürzen ist keine Meldung wert");
        let Some(HostFrame::MatchAssigned {
            court_label, hall, ..
        }) = frame
        else {
            panic!("die Zuweisung bleibt");
        };
        assert_eq!(court_label.chars().count(), MAX_FELD_TEXT);
        assert_eq!(hall.chars().count(), MAX_FELD_TEXT);

        // `MatchCleared`: Das Räumen wirkt immer, nur der Text wird kürzer.
        let (frame, _) = host_frame_deckeln(HostFrame::MatchCleared {
            court_id: 1,
            court_label: "x".repeat(999),
            hall: "y".repeat(999),
        });
        assert!(matches!(
            frame,
            Some(HostFrame::MatchCleared { court_label, .. }) if court_label.len() == MAX_FELD_TEXT
        ));

        // Feldliste: Name, Halle, Farbe.
        let (frame, _) = host_frame_deckeln(HostFrame::Courts {
            courts: vec![relay_proto::CourtBrief {
                id: 1,
                label: "l".repeat(999),
                hall: "h".repeat(999),
                hall_color: Some("f".repeat(999)),
            }],
            azure_tts: None,
            reconnect_legacy_rev: false,
        });
        let Some(HostFrame::Courts { courts, .. }) = frame else {
            panic!("die Feldliste bleibt");
        };
        assert_eq!(courts[0].label.len(), MAX_FELD_TEXT);
        assert_eq!(courts[0].hall_color.as_ref().unwrap().len(), MAX_FARBE);
    }

    #[test]
    fn zu_viele_host_saetze_gehen_leer_durch() {
        let (frame, hinweis) = host_frame_deckeln(zuweisung(1, "1", 11));
        assert!(hinweis.is_some());
        assert!(matches!(
            frame,
            Some(HostFrame::MatchAssigned { host_sets, .. }) if host_sets.is_empty()
        ));
        let (frame, hinweis) = host_frame_deckeln(zuweisung(1, "1", 10));
        assert!(hinweis.is_none());
        assert!(matches!(
            frame,
            Some(HostFrame::MatchAssigned { host_sets, .. }) if host_sets.len() == 10
        ));
    }

    /// Ein aufgerufenes Spiel, über den Draht gebaut (so sieht es der Relay).
    fn aufruf(match_id: i64, name: &str) -> relay_proto::PreparedMatch {
        let mut b = serde_json::to_value(brief(match_id)).unwrap();
        b["teamA"][0]["name"] = serde_json::Value::String(name.to_string());
        let team = b["teamA"].clone();
        serde_json::from_value(serde_json::json!({
            "matchId": match_id, "hall": "Halle", "discipline": "mens_singles",
            "classLabel": "A", "roundName": "G1", "teamA": team, "teamB": b["teamB"],
            "match_id": match_id, "class_label": "A", "round_name": "G1",
            "team_a": b["teamA"], "team_b": b["teamB"],
        }))
        .expect("PreparedMatch")
    }

    #[test]
    fn prepared_ueber_deckel_leert_die_liste() {
        // Knapp darunter bleibt die Liste, wie sie ist.
        let klein: Vec<_> = (0..50).map(|i| aufruf(i, "Anna Weber")).collect();
        let (frame, hinweis) = host_frame_deckeln(HostFrame::Prepared {
            prepared: klein.clone(),
        });
        assert!(hinweis.is_none());
        assert!(matches!(frame, Some(HostFrame::Prepared { prepared }) if prepared == klein));

        // Eine Liste, die aus dem Ruder läuft, wird zur ehrlichen
        // Fehlanzeige — nicht zu einer still abgeschnittenen Liste.
        let riesig: Vec<_> = (0..100).map(|i| aufruf(i, &"x".repeat(4096))).collect();
        assert!(serde_json::to_vec(&riesig).unwrap().len() > MAX_PREPARED_LEN);
        let (frame, hinweis) = host_frame_deckeln(HostFrame::Prepared { prepared: riesig });
        assert!(hinweis.is_some());
        assert!(matches!(frame, Some(HostFrame::Prepared { prepared }) if prepared.is_empty()));

        // Mehr als 200 kleine Einträge werden nur gekappt, nicht geleert.
        let viele: Vec<_> = (0..300).map(|i| aufruf(i, "Anna Weber")).collect();
        let (frame, hinweis) = host_frame_deckeln(HostFrame::Prepared { prepared: viele });
        assert!(hinweis.is_none());
        assert!(
            matches!(frame, Some(HostFrame::Prepared { prepared }) if prepared.len() == MAX_PREPARED)
        );
    }

    #[test]
    fn ueberlanger_tl_zugang_kostet_nicht_den_widerruf() {
        // Ein Push nennt Gerät 1 (in Ordnung) und Gerät 2 mit überlangem
        // Zugang; Gerät 3 fehlt (widerrufen). Die Liste wird übernommen —
        // ohne Gerät 2. Würde sie verworfen, bliebe Gerät 3 zugelassen.
        let geraet = |id: &str, token: String| relay_proto::TlAuthDevice {
            id: id.into(),
            token,
            profile_id: "p".repeat(999),
        };
        let (frame, hinweis) = host_frame_deckeln(HostFrame::TlAuth {
            devices: vec![
                geraet("tl-1", "gut".into()),
                geraet("tl-2", "t".repeat(MAX_TL_TEXT + 1)),
            ],
        });
        assert!(hinweis.is_some());
        let Some(HostFrame::TlAuth { devices }) = frame else {
            panic!("die Zugangsliste wird übernommen");
        };
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "tl-1");
        assert_eq!(devices[0].profile_id.len(), MAX_TL_TEXT, "Profil gekürzt");
    }

    #[test]
    fn eimer_laesst_schwung_durch_und_bremst_dann() {
        let jetzt = std::time::Instant::now();
        let mut e = Eimer::voll(TAKT_SCHWUNG, jetzt);
        let durch = (0..200)
            .filter(|_| e.nimm(TAKT_SCHWUNG, TAKT_JE_SEKUNDE, jetzt))
            .count();
        assert_eq!(durch, TAKT_SCHWUNG as usize, "der Schwung, dann Schluss");
        // Nach einer Sekunde ist das Kontingent um 20 nachgewachsen.
        let spaeter = jetzt + Duration::from_secs(1);
        let durch = (0..200)
            .filter(|_| e.nimm(TAKT_SCHWUNG, TAKT_JE_SEKUNDE, spaeter))
            .count();
        assert_eq!(durch, TAKT_JE_SEKUNDE as usize);
        // Es wächst nie über den Schwung hinaus.
        let viel_spaeter = jetzt + Duration::from_secs(3600);
        let durch = (0..200)
            .filter(|_| e.nimm(TAKT_SCHWUNG, TAKT_JE_SEKUNDE, viel_spaeter))
            .count();
        assert_eq!(durch, TAKT_SCHWUNG as usize);
    }

    #[test]
    fn zaehlendes_tablet_kommt_nie_an_den_takt() {
        // Schnellstes echtes Zählen: ein Punkt alle 0,7 s, je Punkt vier
        // kleine Frames — eine Stunde lang.
        let mut s = TabletSitzung::neu(test_ns());
        let punkt: TabletMsg =
            serde_json::from_str(r#"{"type":"score_update","scoreA":1,"scoreB":0}"#).unwrap();
        let mut jetzt = std::time::Instant::now();
        for _ in 0..5000 {
            for _ in 0..4 {
                assert!(s.takt_erlaubt(&punkt, jetzt));
            }
            jetzt += Duration::from_millis(700);
        }
        assert!(!s.takt_gemeldet);
    }

    fn abgleiche() -> (TabletMsg, TabletMsg, TabletMsg) {
        (
            serde_json::from_str(r#"{"type":"rally_sync","matchId":7,"timeline":{"sets":[]}}"#)
                .unwrap(),
            serde_json::from_str(r#"{"type":"match_event_sync","matchId":7,"events":[]}"#).unwrap(),
            serde_json::from_str(r#"{"type":"state_sync","state":"{}"}"#).unwrap(),
        )
    }

    #[test]
    fn voll_sync_nach_abriss_passt_in_den_takt() {
        // Wiederverbinden schickt die kompletten Abgleiche gleich dreimal
        // (beim Öffnen, bei der Zuweisung, bei der Übernahme des Stands) —
        // und am Spielende noch einmal dreimal.
        let mut s = TabletSitzung::neu(test_ns());
        let (verlauf, zettel, zustand) = abgleiche();
        let mut jetzt = std::time::Instant::now();
        for _ in 0..6 {
            assert!(s.takt_erlaubt(&verlauf, jetzt));
            assert!(s.takt_erlaubt(&zettel, jetzt));
            assert!(s.takt_erlaubt(&zustand, jetzt));
            jetzt += Duration::from_millis(300);
        }
        assert!(!s.takt_gemeldet);
        // `identify` und `ping` zählen nicht mit.
        let ping: TabletMsg = serde_json::from_str(r#"{"type":"ping"}"#).unwrap();
        assert!((0..1000).all(|_| s.takt_erlaubt(&ping, jetzt)));
    }

    #[test]
    fn fuenfzig_ruecknahmen_in_schnellster_folge_kommen_durch() {
        // Jedes „zurück" schickt Punktverlauf-, Zettel-Abgleich und Zustand,
        // ohne Punkt-Sperre (250 ms Entprellung), und es gibt 50 Schritte.
        // Fiele einer der Bremse zum Opfer, behielte der Host zurückgenommene
        // Ballwechsel — ein verworfener Abgleich wird nie wiederholt. Und das
        // auch direkt nach einem Wiederverbinden (drei Abgleich-Paare vorab).
        let mut s = TabletSitzung::neu(test_ns());
        let (verlauf, zettel, zustand) = abgleiche();
        let mut jetzt = std::time::Instant::now();
        for _ in 0..3 {
            assert!(s.takt_erlaubt(&verlauf, jetzt) && s.takt_erlaubt(&zettel, jetzt));
        }
        for schritt in 1..=50 {
            jetzt += Duration::from_millis(250);
            assert!(
                s.takt_erlaubt(&verlauf, jetzt),
                "Verlauf, Schritt {schritt}"
            );
            assert!(s.takt_erlaubt(&zettel, jetzt), "Zettel, Schritt {schritt}");
            assert!(
                s.takt_erlaubt(&zustand, jetzt),
                "Zustand, Schritt {schritt}"
            );
        }
        assert!(!s.takt_gemeldet);
    }

    #[test]
    fn dauerfeuer_wird_gebremst() {
        let mut s = TabletSitzung::neu(test_ns());
        let (verlauf, zettel, zustand) = abgleiche();
        let jetzt = std::time::Instant::now();
        for (name, frame, schwung) in [
            ("Verlauf", &verlauf, TAKT_SYNC_SCHWUNG),
            ("Zettel", &zettel, TAKT_SYNC_SCHWUNG),
            ("Zustand", &zustand, TAKT_ZUSTAND_SCHWUNG),
        ] {
            let durch = (0..1000).filter(|_| s.takt_erlaubt(frame, jetzt)).count();
            assert_eq!(durch, schwung as usize, "{name}");
        }
        assert!(s.takt_gemeldet);
    }

    #[test]
    fn transport_deckel_liegen_ueber_fachlichen() {
        // Tablet: der größte fachlich zulässige Frame (Zustand am Deckel)
        // passt mit Abstand — auch als JSON-Zeichenkette escaped.
        let zustand = "\"".repeat(MAX_STATE_LEN);
        let frame = serde_json::json!({ "type": "state_sync", "state": zustand }).to_string();
        assert!(frame.len() < WS_MAX_TABLET);
        // Auch der Zustand einer alten Format-1-Seite (590 KB) trennt nicht.
        let alt = serde_json::json!({ "type": "state_sync", "state": "x".repeat(590 * 1024) })
            .to_string();
        assert!(alt.len() < WS_MAX_TABLET);
        // Träger: derselbe alte Zustand, im Umschlag noch einmal escaped.
        let umschlag = serde_json::json!({
            "type": "frame", "stream": 1,
            "payload": serde_json::json!({ "type": "state_sync", "state": "\"".repeat(590 * 1024) }).to_string()
        })
        .to_string();
        assert!(umschlag.len() < WS_MAX_TRAEGER, "{}", umschlag.len());
        // Host: der größte Zettel, ungünstig escaped.
        let zettel = text(&HostFrame::ScoresheetData {
            req_id: u64::MAX,
            found: true,
            html: "\"".repeat(MAX_SCORESHEET_HTML_LEN),
        });
        let Message::Text(t) = zettel else {
            panic!("Text-Frame erwartet")
        };
        assert!(t.len() <= WS_MAX_HOST, "{}", t.len());
    }

    #[tokio::test]
    async fn monitor_steuerung_ueber_dem_deckel_wird_abgelehnt() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let mut gross = MonitorControl::default();
        for i in 0..=MAX_CONTROL_EINTRAEGE {
            gross.assignments.insert(format!("g{i}"), 1);
        }
        let antwort = monitor_control_upload(State(broker.clone()), Path(ns.clone()), Json(gross))
            .await
            .into_response();
        assert_eq!(antwort.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let mut lang = MonitorControl::default();
        lang.assignments
            .insert("k".repeat(MAX_CONTROL_SCHLUESSEL + 1), 1);
        let antwort = monitor_control_upload(State(broker.clone()), Path(ns.clone()), Json(lang))
            .await
            .into_response();
        assert_eq!(antwort.status(), StatusCode::PAYLOAD_TOO_LARGE);

        let mut gut = MonitorControl::default();
        gut.assignments.insert("geraet-1".into(), 1);
        let antwort = monitor_control_upload(State(broker), Path(ns), Json(gut))
            .await
            .into_response();
        assert_eq!(antwort.status(), StatusCode::OK);
    }

    // ───── Host-Verlust auf den Anzeigen (Spec relay-haerten, PR 7) ─────

    /// Legt ein Turnier an: Turnier-PC verbunden, Feld 5 mit Spiel,
    /// Meetingpoint an, Gerät „tv-1" auf Feld 5.
    async fn turnier_mit_stand(broker: &Broker, ns: &str) -> (Tx, mpsc::Receiver<Message>) {
        let (host_tx, host_rx) = kanal_test();
        register_host(broker, ns, &host_tx).await;
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(ns).unwrap();
        n.court_labels.insert(5, "Feld 5".into());
        n.meetingpoint.enabled = true;
        n.monitor_control
            .targets
            .insert("tv-1".into(), relay_proto::MonitorTarget::court(5));
        drop(map);
        (host_tx, host_rx)
    }

    /// Der Turnier-PC ist seit `ms` Millisekunden weg.
    async fn host_weg_seit(broker: &Broker, ns: &str, ms: u64) {
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(ns).unwrap();
        n.host = None;
        n.host_weg_seit = Some(now_ms() - ms);
    }

    /// Ruft die sechs Stand-Routen ab; liefert je Route Status und Rumpf.
    async fn stand_routen(
        broker: &Broker,
        ns: &str,
        headers: axum::http::HeaderMap,
    ) -> Vec<(&'static str, StatusCode, String, axum::http::HeaderMap)> {
        let mut aus = Vec::new();
        let antworten: Vec<(&'static str, Response)> = vec![
            (
                "court/state",
                monitor_state(
                    State(broker.clone()),
                    Path((ns.to_string(), 5)),
                    Query(ZweckQuery { zweck: None }),
                    headers.clone(),
                )
                .await
                .into_response(),
            ),
            (
                "monitor/state",
                monitor_device_state(
                    State(broker.clone()),
                    Path(ns.to_string()),
                    Query(DeviceQuery {
                        device: "tv-1".into(),
                    }),
                    headers.clone(),
                )
                .await,
            ),
            (
                "health",
                overview_health(
                    State(broker.clone()),
                    Path(ns.to_string()),
                    leer_query(),
                    headers.clone(),
                )
                .await
                .into_response(),
            ),
            (
                "info/combo/state",
                combo_state(
                    State(broker.clone()),
                    Path(ns.to_string()),
                    Query(ComboQuery {
                        courts: "5".into(),
                        device: None,
                    }),
                    headers.clone(),
                )
                .await,
            ),
            (
                "preparation/state",
                preparation_state(State(broker.clone()), Path(ns.to_string()), headers.clone())
                    .await,
            ),
            (
                "meetingpoint/state",
                meetingpoint_state(
                    State(broker.clone()),
                    Path(ns.to_string()),
                    Query(MpQuery {
                        halle: String::new(),
                    }),
                    headers.clone(),
                )
                .await,
            ),
        ];
        for (name, r) in antworten {
            let status = r.status();
            let kopf = r.headers().clone();
            let rumpf = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            aus.push((
                name,
                status,
                String::from_utf8_lossy(&rumpf).into_owned(),
                kopf,
            ));
        }
        aus
    }

    fn ist_host_weg(status: StatusCode, rumpf: &str, kopf: &axum::http::HeaderMap) -> bool {
        status == StatusCode::SERVICE_UNAVAILABLE
            && rumpf == r#"{"grund":"host_weg"}"#
            && kopf.get(header::CACHE_CONTROL).unwrap() == "no-store"
            && kopf.get(header::RETRY_AFTER).unwrap() == "2"
            && kopf.get(header::ETAG).is_none()
    }

    #[tokio::test]
    async fn namespace_nur_vom_tablet_verschwindet_sofort() {
        // Die Karenz hält nur Namespaces, die je einen Turnier-PC hatten.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (tx, _rx) = kanal_test();
        let mut s = TabletSitzung::neu(ns.clone());
        s.verarbeite(&broker, &ident(1, "a"), &tx).await;
        assert!(broker.namespaces.lock().await.contains_key(&ns));
        s.abraeumen(&broker, &tx).await;
        assert!(
            !broker.namespaces.lock().await.contains_key(&ns),
            "ohne je einen Turnier-PC gibt es nichts weiterzuzeigen"
        );
    }

    #[test]
    fn anzeige_lage_grenzen() {
        let start = 1_000_000;
        let mut n = Namespace::new();
        let (tx, _rx) = kanal_test();
        // Turnier-PC verbunden.
        n.host = Some(tx);
        n.host_weg_seit = None;
        assert_eq!(anzeige_lage(Some(&n), start + 999_999, start), Lage::Offen);
        // Weg: bis knapp unter 20 s offen, ab 20 s gesperrt.
        n.host = None;
        n.host_weg_seit = Some(start);
        assert_eq!(anzeige_lage(Some(&n), start, start), Lage::Offen);
        assert_eq!(
            anzeige_lage(Some(&n), start + HOST_KARENZ_MS - 1, start),
            Lage::Offen
        );
        assert_eq!(
            anzeige_lage(Some(&n), start + HOST_KARENZ_MS, start),
            Lage::Gesperrt
        );
        // Namespace fehlt: Start-Karenz, danach gesperrt.
        assert_eq!(
            anzeige_lage(None, start + HOST_KARENZ_MS - 1, start),
            Lage::StartKarenz
        );
        assert_eq!(
            anzeige_lage(None, start + HOST_KARENZ_MS, start),
            Lage::Gesperrt
        );
    }

    #[tokio::test]
    async fn host_weg_zeigt_karenz_lang_200_dann_503() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        // Ein Tablet hält den Namespace über die Karenz hinaus.
        let (tablet, _trx) = kanal_test();
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .tablets
            .insert(5, tablet);

        for (name, status, ..) in stand_routen(&broker, &ns, Default::default()).await {
            assert_eq!(status, StatusCode::OK, "{name} mit Turnier-PC");
        }
        // Weg, noch in der Karenz: der letzte Stand.
        host_weg_seit(&broker, &ns, HOST_KARENZ_MS - 2_000).await;
        for (name, status, rumpf, _) in stand_routen(&broker, &ns, Default::default()).await {
            assert_eq!(status, StatusCode::OK, "{name} in der Karenz");
            if name == "court/state" {
                assert!(
                    rumpf.contains("\"courtLabel\":\"Feld 5\""),
                    "der gehaltene Stand: {rumpf}"
                );
            }
        }
        // Nach der Karenz: 503 mit Grund.
        host_weg_seit(&broker, &ns, HOST_KARENZ_MS + 1).await;
        for (name, status, rumpf, kopf) in stand_routen(&broker, &ns, Default::default()).await {
            assert!(
                ist_host_weg(status, &rumpf, &kopf),
                "{name}: {status} {rumpf}"
            );
        }
        // Auch die Stream-Fassung der Feld-Route.
        let r = monitor_state(
            State(broker.clone()),
            Path((ns.clone(), 5)),
            Query(ZweckQuery {
                zweck: Some("stream".into()),
            }),
            Default::default(),
        )
        .await
        .into_response();
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn gesperrt_schlaegt_cache_und_304() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        // Cache wärmen und Marken einsammeln.
        let mut marken = Vec::new();
        for (name, status, _, kopf) in stand_routen(&broker, &ns, Default::default()).await {
            assert_eq!(status, StatusCode::OK, "{name}");
            marken.push(kopf.get(header::ETAG).cloned());
        }
        host_weg_seit(&broker, &ns, HOST_KARENZ_MS + 1).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .tablets
            .insert(5, kanal_test().0);
        // Mit jeder der Marken: trotzdem 503, nie 304.
        for marke in marken.into_iter().flatten() {
            let mut h = axum::http::HeaderMap::new();
            h.insert(header::IF_NONE_MATCH, marke);
            for (name, status, rumpf, kopf) in stand_routen(&broker, &ns, h.clone()).await {
                assert!(ist_host_weg(status, &rumpf, &kopf), "{name}: {status}");
            }
        }
    }

    #[tokio::test]
    async fn stummer_host_zaehlt_ab_letztem_lebenszeichen() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = turnier_mit_stand(&broker, &ns).await;
        let letztes = now_ms() - 15_000;
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(&ns).unwrap();
        // Der Turnier-PC ist vor 15 s verstummt; jetzt erst fällt die
        // Verbindung (Stale-Wächter).
        n.host_last_seen = letztes;
        assert!(release_host_slot(n, &host_tx));
        assert_eq!(n.host_weg_seit, Some(letztes));
        // 5 s später ist gesperrt — nicht erst nach 15 + 20 s.
        assert_eq!(
            anzeige_lage(Some(n), now_ms() + 5_000, broker.start_ms),
            Lage::Gesperrt
        );
    }

    #[tokio::test]
    async fn namespace_ueberlebt_host_abgang_ohne_tablets() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = turnier_mit_stand(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
            namespace_aufraeumen(&mut map, &ns);
            assert!(map.contains_key(&ns), "in der Karenz bleibt der Namespace");
        }
        // In der Karenz: der letzte Stand.
        let r = stand_routen(&broker, &ns, Default::default()).await;
        assert_eq!(r[0].1, StatusCode::OK);
        assert!(r[0].2.contains("\"courtLabel\":\"Feld 5\""));
        // Der Aufräum-Lauf lässt ihn stehen — auch nach der Karenz (die
        // Anzeigen sehen dann 503 und kennen ihre Zuweisung weiter) — und
        // entfernt ihn erst nach der Daten-Frist.
        fegen(&broker, now_ms()).await;
        assert!(broker.namespaces.lock().await.contains_key(&ns));
        fegen(&broker, now_ms() + HOST_KARENZ_MS).await;
        assert!(broker.namespaces.lock().await.contains_key(&ns));
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        assert!(!broker.namespaces.lock().await.contains_key(&ns));
    }

    #[tokio::test]
    async fn fehlender_namespace_ist_gesperrt() {
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        broker.start_ms = 0;
        let ns = test_ns();
        for (name, status, rumpf, kopf) in stand_routen(&broker, &ns, Default::default()).await {
            if name == "monitor/state" {
                // Ohne Namespace kennt der Relay keine Zuweisung:
                // Kopplungs-Seite mit Hinweis.
                assert_eq!(status, StatusCode::OK);
                assert!(rumpf.contains("\"hostOffline\":true"), "{rumpf}");
            } else {
                assert!(ist_host_weg(status, &rumpf, &kopf), "{name}: {status}");
            }
        }
        assert!(broker.namespaces.lock().await.is_empty(), "nichts angelegt");
    }

    #[tokio::test]
    async fn start_karenz_bestaetigt_mit_marke() {
        // Frisch gestarteter Relay, der Turnier-PC ist noch nicht zurück.
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let mut mit_marke = axum::http::HeaderMap::new();
        mit_marke.insert(header::IF_NONE_MATCH, "\"alt\"".parse().unwrap());
        for (name, status, ..) in stand_routen(&broker, &ns, mit_marke.clone()).await {
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{name} mit Marke");
        }
        for (name, status, rumpf, kopf) in stand_routen(&broker, &ns, Default::default()).await {
            assert!(ist_host_weg(status, &rumpf, &kopf), "{name} ohne Marke");
        }
        // Nach der Start-Karenz hilft die Marke nicht mehr.
        broker.start_ms = now_ms() - HOST_KARENZ_MS;
        for (name, status, ..) in stand_routen(&broker, &ns, mit_marke).await {
            if name != "monitor/state" {
                assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{name}");
            }
        }
    }

    #[tokio::test]
    async fn unzugewiesenes_geraet_behaelt_kopplungsseite() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        let (s, _, body) = hole_monitor(&broker, &ns, "neu", &[]).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(body["unassigned"], serde_json::json!(true));
        assert!(
            body.get("hostOffline").is_none(),
            "mit Turnier-PC kein Hinweis"
        );

        host_weg_seit(&broker, &ns, HOST_KARENZ_MS + 1).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .tablets
            .insert(5, kanal_test().0);
        // Unzugewiesen: Kopplungs-Seite mit Hinweis.
        let (s, _, body) = hole_monitor(&broker, &ns, "neu", &[]).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(body["unassigned"], serde_json::json!(true));
        assert_eq!(body["hostOffline"], serde_json::json!(true));
        // Zugewiesen: 503 — und das Lebenszeichen ist trotzdem gestempelt.
        let (s, ..) = hole_monitor(&broker, &ns, "tv-1", &[]).await;
        assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
        assert!(broker
            .namespaces
            .lock()
            .await
            .get(&ns)
            .unwrap()
            .monitor_seen
            .contains_key("tv-1"));
    }

    #[tokio::test]
    async fn ansage_route_sperrt_sofort() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let abruf = || async {
            announce_state(
                State(broker.clone()),
                Path(ns.clone()),
                Query(AnnounceStateQuery {
                    hall: String::new(),
                    since: 0,
                    slave: "s1".into(),
                    jobs_since: None,
                    ansage: 0,
                }),
            )
            .await
            .into_response()
            .status()
        };
        // Start-Karenz gilt hier nicht: ohne Namespace sofort 503.
        assert_eq!(abruf().await, StatusCode::SERVICE_UNAVAILABLE);
        let _host = turnier_mit_stand(&broker, &ns).await;
        assert_eq!(abruf().await, StatusCode::OK);
        // Turnier-PC gerade erst weg (in der Karenz): trotzdem sofort 503.
        host_weg_seit(&broker, &ns, 0).await;
        assert_eq!(abruf().await, StatusCode::SERVICE_UNAVAILABLE);
    }

    // ───────────── Ansage-Aufträge in die ferne Halle ─────────────

    fn auftrag(id: u64, hall: &str, alter_ms: u64) -> relay_proto::AnsageAuftragWire {
        serde_json::from_value(serde_json::json!({
            "id": id, "hall": hall, "alterMs": alter_ms,
            "kind": "court_call", "courtId": 7, "matchId": 9, "stage": 2, "side": "both"
        }))
        .unwrap()
    }

    #[test]
    fn ansage_auftraege_filtern_nach_halle_und_cursor() {
        let mut n = Namespace::new();
        let now = 1_000_000;
        assert!(n.ansage_auftrag_ablegen(auftrag(1, "Halle 2", 0), now));
        assert!(n.ansage_auftrag_ablegen(auftrag(2, "Halle 1", 0), now));
        assert!(n.ansage_auftrag_ablegen(auftrag(3, "", 0), now));
        let ids =
            |v: Vec<relay_proto::AnsageAuftragWire>| v.iter().map(|j| j.id).collect::<Vec<_>>();
        // Groß-/Kleinschreibung und Rand zählen nicht (`halle_passt`).
        assert_eq!(ids(n.ansage_auftraege_fuer(" halle 2", 0, now)), vec![1, 3]);
        assert_eq!(ids(n.ansage_auftraege_fuer("Halle 2", 1, now)), vec![3]);
        // Ohne eigene Halle hört ein Gerät alles.
        assert_eq!(ids(n.ansage_auftraege_fuer("", 0, now)), vec![1, 2, 3]);
        // Doppelt abgelegt wird nicht.
        assert!(!n.ansage_auftrag_ablegen(auftrag(1, "Halle 2", 0), now));
    }

    #[test]
    fn ansage_auftrag_verfaellt_nach_relay_uhr() {
        let mut n = Namespace::new();
        let now = 5_000_000;
        // 50 s alt angekommen → noch 10 s gültig, egal was die Host-Uhr sagt.
        assert!(n.ansage_auftrag_ablegen(auftrag(1, "A", 50_000), now));
        let frisch = n.ansage_auftraege_fuer("A", 0, now + 9_000);
        assert_eq!(frisch.len(), 1);
        assert_eq!(frisch[0].alter_ms, 59_000);
        assert!(n.ansage_auftraege_fuer("A", 0, now + 10_000).is_empty());
        // Schon beim Eintreffen verfallen: gar nicht erst ablegen.
        assert!(!n.ansage_auftrag_ablegen(auftrag(2, "A", 60_000), now));
    }

    #[test]
    fn ansage_auftraege_sind_gedeckelt() {
        let mut n = Namespace::new();
        let now = 9_000_000;
        for id in 1..=(relay_proto::MAX_ANSAGE_AUFTRAEGE as u64 + 10) {
            n.ansage_auftrag_ablegen(auftrag(id, "A", 0), now);
        }
        let alle = n.ansage_auftraege_fuer("A", 0, now);
        assert_eq!(alle.len(), relay_proto::MAX_ANSAGE_AUFTRAEGE);
        // Die ältesten fliegen.
        assert_eq!(alle[0].id, 11);
        // Ein übergroßer Auftrag wird verworfen.
        let mut gross = auftrag(999, "A", 0);
        gross.rumpf.insert(
            "fuell".into(),
            serde_json::Value::String("x".repeat(relay_proto::MAX_ANSAGE_AUFTRAG_LEN)),
        );
        assert!(!n.ansage_auftrag_ablegen(gross, now));
        // Eine überlange Halle wird gekappt, nicht verworfen.
        assert!(n.ansage_auftrag_ablegen(auftrag(1000, &"H".repeat(500), 0), now));
    }

    #[tokio::test]
    async fn ansage_route_liefert_auftraege_nur_auf_nachfrage() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .ansage_auftrag_ablegen(auftrag(4, "Halle 2", 0), now_ms());
        let abruf = |jobs_since: Option<u64>, ansage: u8| {
            let broker = broker.clone();
            let ns = ns.clone();
            async move {
                let r = announce_state(
                    State(broker),
                    Path(ns),
                    Query(AnnounceStateQuery {
                        hall: "Halle 2".into(),
                        since: 0,
                        slave: "s1".into(),
                        jobs_since,
                        ansage,
                    }),
                )
                .await
                .into_response();
                let b = axum::body::to_bytes(r.into_body(), usize::MAX)
                    .await
                    .unwrap();
                serde_json::from_slice::<relay_proto::AnnounceState>(&b).unwrap()
            }
        };
        // Ein älterer Slave (ohne Cursor) bekommt keine Aufträge.
        assert!(abruf(None, 0).await.jobs.is_empty());
        let st = abruf(Some(0), 1).await;
        assert_eq!(st.jobs.len(), 1);
        assert_eq!(st.jobs[0].art(), "court_call");
        // Die Slave-Liste führt, dass er Aufträge spricht.
        let r = slaves_list(State(broker.clone()), Path(ns.clone()))
            .await
            .into_response();
        let b = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let slaves: Vec<relay_proto::SlaveInfo> = serde_json::from_slice(&b).unwrap();
        assert_eq!(slaves.len(), 1);
        assert!(slaves[0].ansage && slaves[0].online);
        // Ansagen am Slave aus → zählt nicht mehr als Ansage-Gerät.
        abruf(Some(4), 0).await;
        let r = slaves_list(State(broker.clone()), Path(ns.clone()))
            .await
            .into_response();
        let b = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let slaves: Vec<relay_proto::SlaveInfo> = serde_json::from_slice(&b).unwrap();
        assert!(!slaves[0].ansage);
    }

    #[tokio::test]
    async fn feldliste_bleibt_abrufbar() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        host_weg_seit(&broker, &ns, HOST_KARENZ_MS + 1).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .tablets
            .insert(5, kanal_test().0);
        // Das Tablet braucht die Feldliste für den Feldwechsel.
        let r = courts_list(State(broker.clone()), Path(ns.clone()))
            .await
            .into_response();
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn karenz_ende_stoesst_alle_abos_an() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        let (tx_all, mut rx_all) = kanal_test();
        let (tx_feld, mut rx_feld) = kanal_test();
        assert!(subscribe_monitor(&broker, &ns, None, &tx_all).await);
        assert!(subscribe_monitor(&broker, &ns, Some(5), &tx_feld).await);
        host_weg_seit(&broker, &ns, 1_000).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .tablets
            .insert(5, kanal_test().0);

        // In der Karenz: nichts.
        fegen(&broker, now_ms()).await;
        assert!(texte(&mut rx_all).is_empty() && texte(&mut rx_feld).is_empty());
        // Am Karenz-Ende: genau einmal.
        let spaeter = now_ms() + HOST_KARENZ_MS;
        fegen(&broker, spaeter).await;
        assert!(!texte(&mut rx_all).is_empty());
        assert_eq!(texte(&mut rx_feld).len(), 1);
        fegen(&broker, spaeter + 5_000).await;
        assert!(texte(&mut rx_all).is_empty() && texte(&mut rx_feld).is_empty());
    }

    #[tokio::test]
    async fn rueckkehr_stoesst_an() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let _host = turnier_mit_stand(&broker, &ns).await;
        let (tx_feld, mut rx_feld) = kanal_test();
        assert!(subscribe_monitor(&broker, &ns, Some(5), &tx_feld).await);
        host_weg_seit(&broker, &ns, 1_000).await;
        let (neu_tx, _neu_rx) = kanal_test();

        // Rückkehr IN der Karenz: Keine Anzeige hat je 503 gesehen — kein Anstoß.
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            assert!(matches!(
                try_claim_host(n, &neu_tx, now_ms()),
                HostClaim::Accepted { .. }
            ));
            assert_eq!(n.host_weg_seit, None);
        }
        assert!(texte(&mut rx_feld).is_empty());

        // Rückkehr NACH dem gemeldeten Karenz-Ende: einmal anstoßen.
        host_weg_seit(&broker, &ns, 1_000).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .tablets
            .insert(5, kanal_test().0);
        fegen(&broker, now_ms() + HOST_KARENZ_MS).await;
        texte(&mut rx_feld);
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            assert!(matches!(
                try_claim_host(n, &neu_tx, now_ms()),
                HostClaim::Accepted { .. }
            ));
        }
        assert_eq!(texte(&mut rx_feld).len(), 1);
    }

    #[tokio::test]
    async fn tl_abos_werden_beim_abgang_geschlossen() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = turnier_mit_stand(&broker, &ns).await;
        let (tl_tx, mut tl_rx) = kanal_test();
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(&ns).unwrap();
        n.tl_subs.push(tl_tx);
        assert!(release_host_slot(n, &host_tx));
        assert!(n.tl_subs.is_empty());
        assert!(matches!(tl_rx.try_recv(), Ok(Message::Close(_))));
        // Eine verdrängte Alt-Verbindung schließt nichts.
        let (fremd, _f) = kanal_test();
        assert!(!release_host_slot(n, &fremd));
    }

    #[tokio::test]
    async fn zweiter_host_bekommt_close_grund() {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message as Ws;
        let (broker, basis) = relay_starten().await;
        let ns = test_ns();
        let (_erster, _) = tokio_tungstenite::connect_async(format!("{basis}/{ns}/host-ws"))
            .await
            .expect("erster Host");
        // Warten, bis der erste eingetragen ist.
        for _ in 0..200 {
            if broker
                .namespaces
                .lock()
                .await
                .get(&ns)
                .is_some_and(|n| n.host.is_some())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let (mut zweiter, _) = tokio_tungstenite::connect_async(format!("{basis}/{ns}/host-ws"))
            .await
            .expect("zweiter Host verbindet");
        let grund = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match zweiter.next().await {
                    Some(Ok(Ws::Close(Some(f)))) => {
                        break Some((u16::from(f.code), f.reason.to_string()))
                    }
                    Some(Ok(_)) => {}
                    _ => break None,
                }
            }
        })
        .await
        .expect("Close kam");
        assert_eq!(grund, Some((CLOSE_HOST_BELEGT, "host_belegt".to_string())));
        // /health nennt die Zahl der Turnier-PCs.
        let h = health(State(broker.clone())).await.0;
        assert_eq!(h["hosts"], serde_json::json!(1));
    }

    // ───────────── Daten-Verfall (Spec relay-haerten, PR 8) ─────────────

    /// Ein Turnier mit allem, was der Relay je hält: zwei Felder mit Spiel,
    /// Stand und Zustand (Feld 5 mit Tablet, Feld 6 ohne), Listen, Bilder.
    async fn volles_turnier(broker: &Broker, ns: &str) -> (Tx, Tx) {
        let (host_tx, _host_rx) = turnier_mit_stand(broker, ns).await;
        let (tablet_tx, _trx) = kanal_test();
        monitor_upload(
            State(broker.clone()),
            Path(ns.to_string()),
            Json(bild_upload(&[b"bild"], Some(b"logo"))),
        )
        .await;
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(ns).unwrap();
        n.tablets.insert(5, tablet_tx.clone());
        for feld in [5, 6] {
            n.court_matches.insert(feld, brief(100 + feld));
            n.court_scores
                .insert(feld, vec![relay_proto::SetAb { a: 11, b: 7 }]);
            n.court_state.insert(feld, "{\"rev\":3}".into());
            n.monitor_seq.insert(feld, 9);
            n.court_labels.insert(feld, format!("Feld {feld}"));
            n.court_hall.insert(feld, "Halle A".into());
        }
        n.courts.push(relay_proto::CourtBrief {
            id: 5,
            label: "Feld 5".into(),
            hall: "Halle A".into(),
            hall_color: None,
        });
        n.freetext.push(relay_proto::FreetextItem {
            id: 1,
            text: "Bitte Herrn Mustermann zur Turnierleitung".into(),
            hall: String::new(),
        });
        n.slaves
            .insert("s1".into(), ("Halle B".into(), now_ms(), true));
        n.ansage_auftraege.push((
            serde_json::from_str(r#"{"id":1,"hall":"Halle B","kind":"court_call"}"#).unwrap(),
            now_ms(),
        ));
        n.monitor_seen.insert("tv-1".into(), now_ms());
        n.azure_tts = Some(
            serde_json::from_value(serde_json::json!({
                "key": "geheim", "region": "westeurope", "voice": "de-DE-KatjaNeural"
            }))
            .unwrap(),
        );
        drop(map);
        (host_tx, tablet_tx)
    }

    #[test]
    fn anonymer_brief_traegt_keine_person() {
        let b = anonymer_brief(42, true);
        assert_eq!((b.match_id, b.finalized), (42, true));
        assert!(b.team_a.is_empty() && b.team_b.is_empty());
        assert!(b.sr_names.is_empty() && b.scorekeeper.is_empty());
        assert!(b.event_label.is_empty() && b.class_label.is_empty());
    }

    #[tokio::test]
    async fn sprachschluessel_ist_sofort_weg() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _t) = volles_turnier(&broker, &ns).await;
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(&ns).unwrap();
        assert!(n.azure_tts.is_some());
        assert!(release_host_slot(n, &host_tx));
        assert!(
            n.azure_tts.is_none(),
            "mit dem Abgang, nicht erst nach 60 min"
        );
        // Alles andere ist noch da.
        assert!(!n.prepared.is_empty() || n.monitor.is_some());
    }

    #[tokio::test]
    async fn nach_sechzig_minuten_sind_turnierdaten_weg() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _t) = volles_turnier(&broker, &ns).await;
        assert!(gebucht(&broker) > 0);
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        // Kurz vor Ablauf: nichts geleert.
        fegen(&broker, now_ms() + DATEN_FRIST_MS - 60_000).await;
        assert!(broker
            .namespaces
            .lock()
            .await
            .get(&ns)
            .unwrap()
            .monitor
            .is_some());
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).expect("das Tablet hält den Namespace");
        assert!(n.geleert);
        assert!(n.monitor.is_none() && n.courts.is_empty() && n.freetext.is_empty());
        assert!(n.court_labels.is_empty() && n.court_hall.is_empty());
        assert!(n.slaves.is_empty() && n.monitor_seen.is_empty());
        assert!(n.ansage_auftraege.is_empty());
        assert!(n.monitor_control.targets.is_empty());
        assert!(!n.meetingpoint.enabled && n.prepared.is_empty());
        // Feld ohne Tablet: alles weg.
        assert!(!n.court_matches.contains_key(&6));
        assert!(!n.court_scores.contains_key(&6) && !n.court_state.contains_key(&6));
        // Die Bilder haben ihren Anteil am Budget zurückgegeben.
        assert_eq!(gebucht(&broker), 0);
        // Was bleibt, gehört dem Feld mit Tablet: sein gespiegelter Zustand
        // (der die Namen SEINES Spiels enthalten kann — er bleibt, solange
        // das Tablet am Feld hängt) und ein Brief ohne Personen.
        assert_eq!(n.court_matches.len(), 1);
        assert_eq!(n.court_state.len(), 1);
        assert!(n
            .court_matches
            .values()
            .all(|b| b.team_a.is_empty() && b.team_b.is_empty() && b.sr_names.is_empty()));
    }

    #[tokio::test]
    async fn knappes_budget_gibt_bilder_hostloser_turniere_frei() {
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        broker.bilder_budget = 10;
        let (alt, neu) = (test_ns(), "b1b2c3d4-e5f6-7890-abcd-ef1234567890");
        let (alt_host, _a) = kanal_test();
        register_host(&broker, &alt, &alt_host).await;
        let lade = |ns: &str, bild: &'static [u8]| {
            let (broker, ns) = (broker.clone(), ns.to_string());
            async move {
                monitor_upload(State(broker), Path(ns), Json(bild_upload(&[bild], None)))
                    .await
                    .0
            }
        };
        assert_eq!(lade(&alt, b"12345678").await, StatusCode::OK);
        let (neu_host, _n) = kanal_test();
        register_host(&broker, neu, &neu_host).await;
        // Solange das alte Turnier seinen Turnier-PC hat, behält es seine
        // Bilder — das neue bekommt 507.
        assert_eq!(lade(neu, b"abcdef").await, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(bilder_von(&broker, &alt).await.0, 1);
        // Ist der alte Turnier-PC weg, weichen seine Bilder dem neuen Turnier.
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&alt).unwrap(), &alt_host));
        }
        assert_eq!(lade(neu, b"abcdef").await, StatusCode::OK);
        assert_eq!(bilder_von(&broker, &alt).await.0, 0);
        assert_eq!(bilder_von(&broker, neu).await.0, 1);
        assert_eq!(gebucht(&broker), 6);
    }

    #[tokio::test]
    async fn rueckkehr_mit_anderem_spiel_raeumt_den_alten_stand() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _t) = volles_turnier(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        let (neu_tx, _neu_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            try_claim_host(map.get_mut(&ns).unwrap(), &neu_tx, now_ms());
        }
        // Am Feld steht inzwischen ein anderes Spiel: Der Stand des Stummels
        // gehört nicht dazu.
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::MatchAssigned {
                court_id: 5,
                court_label: "Feld 5".into(),
                hall: String::new(),
                match_brief: brief(777),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &neu_tx,
        )
        .await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).unwrap();
        assert!(!n.court_scores.contains_key(&5), "alter Stand geräumt");
        assert_eq!(n.court_matches.get(&5), Some(&brief(777)));
    }

    #[tokio::test]
    async fn feld_mit_tablet_behaelt_stand_und_stummel() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _t) = volles_turnier(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).unwrap();
        assert_eq!(n.court_scores.get(&5).map(Vec::len), Some(1));
        assert_eq!(
            n.court_state.get(&5).map(String::as_str),
            Some("{\"rev\":3}")
        );
        let stummel = n.court_matches.get(&5).expect("Brief ohne Personen");
        assert_eq!(stummel, &anonymer_brief(105, false));
    }

    #[tokio::test]
    async fn tablet_zaehlt_nach_dem_leeren_weiter() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, tablet_tx) = volles_turnier(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        // Der nächste Punkt des Tablets (es nennt sein Spiel) wird angenommen
        // — ohne den Stummel verwürfe ihn der Stale-Filter.
        forward_score(&broker, &ns, 5, 12, 7, Vec::new(), 105, false, &tablet_tx).await;
        let map = broker.namespaces.lock().await;
        assert_eq!(
            map.get(&ns).unwrap().court_scores.get(&5),
            Some(&vec![relay_proto::SetAb { a: 12, b: 7 }])
        );
    }

    #[tokio::test]
    async fn rueckkehr_nach_leeren_raeumt_stand_nicht() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _t) = volles_turnier(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        // Der Turnier-PC kommt zurück und weist dasselbe Spiel wieder zu.
        let (neu_tx, _neu_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            assert!(matches!(
                try_claim_host(n, &neu_tx, now_ms()),
                HostClaim::Accepted { .. }
            ));
            assert!(!n.geleert);
        }
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::MatchAssigned {
                court_id: 5,
                court_label: "Feld 5".into(),
                hall: String::new(),
                match_brief: brief(105),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &neu_tx,
        )
        .await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).unwrap();
        assert_eq!(n.court_scores.get(&5).map(Vec::len), Some(1), "kein 0:0");
        assert!(n.court_state.contains_key(&5));
        // Und der Brief trägt wieder die Namen.
        assert_eq!(n.court_matches.get(&5), Some(&brief(105)));
    }

    #[tokio::test]
    async fn namespace_verschwindet_wenn_letztes_tablet_geht() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, tablet_tx) = volles_turnier(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        let spaeter = now_ms() + DATEN_FRIST_MS;
        fegen(&broker, spaeter).await;
        assert!(broker.namespaces.lock().await.contains_key(&ns));
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            n.tablets.retain(|_, t| !t.same_channel(&tablet_tx));
        }
        fegen(&broker, spaeter).await;
        assert!(!broker.namespaces.lock().await.contains_key(&ns));
    }

    #[tokio::test]
    async fn voller_relay_verdraengt_den_aeltesten_hostlosen() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host_tx, _host_rx) = kanal_test();
        let (tablet_tx, _trx) = kanal_test();
        let mut map = broker.namespaces.lock().await;
        let neu = |host: bool, tablet: bool, weg: u64| {
            let mut n = Namespace::new();
            n.host_last_seen = 1;
            if host {
                n.host = Some(host_tx.clone());
                n.host_weg_seit = None;
            } else {
                n.host_weg_seit = Some(weg);
            }
            if tablet {
                n.tablets.insert(1, tablet_tx.clone());
            }
            n
        };
        map.insert("mit-host".into(), neu(true, false, 0));
        map.insert("mit-tablet".into(), neu(false, true, 10));
        map.insert("juenger".into(), neu(false, false, 500));
        map.insert("aeltester".into(), neu(false, false, 100));
        // Der am längsten hostlose ohne Tablet weicht — nie einer mit
        // Turnier-PC oder Tablet, auch wenn er länger verwaist ist.
        assert!(verdraenge_hostlosen(&mut map));
        assert!(!map.contains_key("aeltester"));
        assert!(verdraenge_hostlosen(&mut map));
        assert!(!map.contains_key("juenger"));
        // Keiner mehr übrig → der neue Turnier-PC wird abgewiesen.
        assert!(!verdraenge_hostlosen(&mut map));
        assert!(map.contains_key("mit-host") && map.contains_key("mit-tablet"));
    }

    #[tokio::test]
    async fn rueckkehr_vor_ablauf_bricht_verfall_ab() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _t) = volles_turnier(&broker, &ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            assert!(release_host_slot(map.get_mut(&ns).unwrap(), &host_tx));
        }
        fegen(&broker, now_ms() + DATEN_FRIST_MS - 60_000).await;
        let (neu_tx, _neu_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            assert!(matches!(
                try_claim_host(n, &neu_tx, now_ms()),
                HostClaim::Accepted { .. }
            ));
        }
        // Mit Turnier-PC verfällt nichts — auch viel später nicht.
        fegen(&broker, now_ms() + 10 * DATEN_FRIST_MS).await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).unwrap();
        assert!(!n.geleert && n.monitor.is_some() && !n.courts.is_empty());
        assert_eq!(n.court_matches.get(&6), Some(&brief(106)));
    }

    // ─────── Bilder-Tor, Budget, Log (Spec relay-haerten, PR 6) ───────

    fn bild_upload(bilder: &[&[u8]], logo: Option<&[u8]>) -> relay_proto::MonitorUpload {
        use base64::Engine;
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        relay_proto::MonitorUpload {
            config: relay_proto::MonitorConfig::default(),
            tournament_name: "Test-Cup".into(),
            ads: bilder
                .iter()
                .map(|b| relay_proto::AdUpload {
                    content_type: "image/png".into(),
                    data: b64(b),
                    in_bar: false,
                    in_stream: false,
                    style: relay_proto::AdStyleWire::default(),
                })
                .collect(),
            call_timer: relay_proto::CallTimerView::default(),
            logo: logo.map(|b| relay_proto::LogoUpload {
                content_type: "image/png".into(),
                data: b64(b),
            }),
        }
    }

    async fn bilder_von(broker: &Broker, ns: &str) -> (usize, bool, String) {
        let map = broker.namespaces.lock().await;
        let m = map.get(ns).and_then(|n| n.monitor.as_ref());
        (
            m.map_or(0, |m| m.ads.len()),
            m.is_some_and(|m| m.logo.is_some()),
            m.map_or(String::new(), |m| m.tournament_name.clone()),
        )
    }

    fn gebucht(broker: &Broker) -> usize {
        broker
            .bilder_bytes
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Spec tablet-demofeld: Der Router baut mit der statischen Demo-Route
    /// neben `/{ns}/court/{id}` (sonst panickte der Start), und die Seite
    /// kommt im Übungsmodus, ohne einen Namespace anzulegen.
    #[tokio::test]
    async fn demofeld_seite_im_uebungsmodus_ohne_namespace_anzulegen() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let _ = router(broker.clone(), true);
        let antwort = demo_court_page(Path(test_ns())).await.into_response();
        assert_eq!(antwort.status(), StatusCode::OK);
        let rumpf = axum::body::to_bytes(antwort.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8(rumpf.to_vec()).unwrap();
        assert!(text.contains("const DEMO = '1' === '1';"));
        assert!(broker.namespaces.lock().await.is_empty());
        let falsch = demo_court_page(Path("../x".into())).await.into_response();
        assert_eq!(falsch.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn upload_ohne_host_wird_vor_dem_rumpf_abgewiesen() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        // Rumpf, der sich merkt, ob jemand ihn gelesen hat.
        let rumpf_fuer = |gelesen: Arc<AtomicBool>| {
            let json = serde_json::to_vec(&bild_upload(&[b"bild"], None)).unwrap();
            axum::body::Body::from_stream(futures_util::stream::once(async move {
                gelesen.store(true, Ordering::SeqCst);
                Ok::<_, std::io::Error>(json)
            }))
        };
        let anfrage = |rumpf| {
            axum::extract::Request::builder()
                .method("POST")
                .body(rumpf)
                .unwrap()
        };

        // Kein Namespace, kein Host: 409, der Rumpf bleibt ungelesen.
        let gelesen = Arc::new(AtomicBool::new(false));
        let (status, _) = monitor_upload_route(
            State(broker.clone()),
            Path(ns.clone()),
            anfrage(rumpf_fuer(gelesen.clone())),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(!gelesen.load(Ordering::SeqCst), "Rumpf wurde gelesen");
        assert!(broker.namespaces.lock().await.is_empty(), "nichts angelegt");

        // Mit Host geht derselbe Upload durch.
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let gelesen = Arc::new(AtomicBool::new(false));
        let (status, _) = monitor_upload_route(
            State(broker.clone()),
            Path(ns.clone()),
            anfrage(rumpf_fuer(gelesen.clone())),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(gelesen.load(Ordering::SeqCst));
        assert_eq!(bilder_von(&broker, &ns).await.0, 1);
    }

    #[tokio::test]
    async fn gesamt_budget_weist_bilder_ab() {
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        broker.bilder_budget = 10;
        let ns = test_ns();
        let anderes = "b1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        register_host(&broker, anderes, &host_tx).await;

        let (status, _) = monitor_upload(
            State(broker.clone()),
            Path(ns.clone()),
            Json(bild_upload(&[b"12345678"], None)),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(gebucht(&broker), 8);

        // Das zweite Turnier passt nicht mehr hinein: 507, Bilder verworfen,
        // die Konfiguration gilt.
        let (status, _) = monitor_upload(
            State(broker.clone()),
            Path(anderes.to_string()),
            Json(bild_upload(&[b"abc"], Some(b"logo"))),
        )
        .await;
        assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(
            bilder_von(&broker, anderes).await,
            (0, false, "Test-Cup".to_string())
        );
        // Alles oder nichts: Die halbe Buchung ist zurückgegeben.
        assert_eq!(gebucht(&broker), 8);

        // Ein laufendes Turnier behält bei 507 seine bisherigen Bilder.
        let (status, _) = monitor_upload(
            State(broker.clone()),
            Path(ns.clone()),
            Json(bild_upload(&[b"zu-gross-fuer-das-budget"], None)),
        )
        .await;
        assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(bilder_von(&broker, &ns).await.0, 1);
        assert_eq!(gebucht(&broker), 8);
    }

    #[tokio::test]
    async fn hoechstens_zwei_uploads_gleichzeitig() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let anfrage = || {
            axum::extract::Request::builder()
                .method("POST")
                .body(axum::body::Body::from(
                    serde_json::to_vec(&bild_upload(&[b"bild"], None)).unwrap(),
                ))
                .unwrap()
        };
        // Zwei Uploads laufen gerade.
        let a = broker.upload_plaetze.clone().try_acquire_owned().unwrap();
        let _b = broker.upload_plaetze.clone().try_acquire_owned().unwrap();
        let (status, _) =
            monitor_upload_route(State(broker.clone()), Path(ns.clone()), anfrage()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        // Ist einer fertig, geht der nächste durch — und gibt seinen Platz
        // danach wieder frei.
        drop(a);
        let (status, _) =
            monitor_upload_route(State(broker.clone()), Path(ns.clone()), anfrage()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(broker.upload_plaetze.available_permits(), 1);
    }

    #[tokio::test]
    async fn texte_der_konfiguration_sind_gedeckelt() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let mut upload = bild_upload(&[b"bild"], None);
        upload.config.layout = "x".repeat(100_000);
        upload.ads[0].style.bg = "y".repeat(100_000);
        monitor_upload(State(broker.clone()), Path(ns.clone()), Json(upload)).await;
        let map = broker.namespaces.lock().await;
        let m = map.get(&ns).unwrap().monitor.as_ref().unwrap();
        assert_eq!(m.config.layout.chars().count(), MAX_CONFIG_TEXT);
        assert_eq!(m.ads[0].style.bg.chars().count(), MAX_CONFIG_TEXT);
    }

    #[tokio::test]
    async fn budget_sinkt_beim_ersetzen_und_entfernen() {
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        broker.bilder_budget = 10;
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let lade = |bilder: Vec<&'static [u8]>| {
            let (broker, ns) = (broker.clone(), ns.clone());
            async move {
                monitor_upload(State(broker), Path(ns), Json(bild_upload(&bilder, None)))
                    .await
                    .0
            }
        };
        assert_eq!(lade(vec![b"12345678"]).await, StatusCode::OK);
        assert_eq!(gebucht(&broker), 8);
        // Ersetzen: Die alten 8 Bytes zählen nicht mehr mit — sonst passten
        // die neuen 9 nicht ins Budget von 10.
        assert_eq!(lade(vec![b"123456789"]).await, StatusCode::OK);
        assert_eq!(gebucht(&broker), 9);
        // Entfernen (Upload ohne Bilder).
        assert_eq!(lade(vec![]).await, StatusCode::OK);
        assert_eq!(gebucht(&broker), 0);
        // Verschwindet das Turnier, sinkt der Zähler ebenfalls.
        assert_eq!(lade(vec![b"1234"]).await, StatusCode::OK);
        assert_eq!(gebucht(&broker), 4);
        broker.namespaces.lock().await.remove(&ns);
        assert_eq!(gebucht(&broker), 0);
    }

    #[tokio::test]
    async fn monitor_steuerung_ohne_host_wird_abgewiesen() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        broker.namespaces.lock().await.get_mut(&ns).unwrap().host = None;
        let antwort =
            monitor_control_upload(State(broker), Path(ns), Json(MonitorControl::default()))
                .await
                .into_response();
        assert_eq!(antwort.status(), StatusCode::CONFLICT);
    }

    #[test]
    fn kennung_im_log_hat_acht_zeichen() {
        assert_eq!(kurz("a1b2c3d4-e5f6-7890-abcd-ef1234567890"), "a1b2c3d4");
        assert_eq!(kurz("kurz"), "kurz");
        // Wächter: Keine Log-Zeile schreibt die volle Kennung. (Die Nadel ist
        // zusammengesetzt, damit dieser Test sich nicht selbst findet.)
        let nadel = ["'{", "ns}'"].concat();
        let quelle = include_str!("main.rs");
        assert!(
            !quelle.contains(&nadel),
            "Im Quelltext steht wieder die volle Kennung — `kurz(..)` verwenden"
        );
        // Dasselbe für die Schreibweise mit Platzhalter: Auf jede Log-Zeile
        // mit „Namespace '{}'" muss ein `kurz(` folgen.
        let platzhalter = ["Namespace '{", "}'"].concat();
        for (stelle, _) in quelle.match_indices(&platzhalter) {
            let danach: String = quelle[stelle..].chars().take(200).collect();
            assert!(danach.contains("kurz("), "volle Kennung im Log: {danach}");
        }
    }

    #[test]
    fn logdatei_laesst_sich_mit_verfall_anlegen() {
        let dir = std::env::temp_dir().join(format!("bts-relay-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(log_datei(dir.to_str().unwrap()).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(LOG_DATEIEN_MAX, 30);
    }

    // ───────────── Begrenzte Kanäle (Spec relay-haerten, PR 5) ─────────────

    #[tokio::test]
    async fn ueberlauf_wird_einmal_gemeldet() {
        let (tx, mut rx, wache) = kanal(3);
        for _ in 0..3 {
            assert_eq!(tx.send(Message::Text("a".into())), Ok(()));
        }
        // Voll: Die Nachricht geht NICHT in den Kanal, das Merkmal steht.
        for _ in 0..10 {
            assert_eq!(tx.send(Message::Text("b".into())), Err(KanalFehler::Voll));
        }
        // Die Wache meldet — auch wenn sie erst jetzt gefragt wird, und auch
        // ein zweites Mal (das Merkmal bleibt stehen).
        tokio::time::timeout(Duration::from_secs(1), wache.warten())
            .await
            .expect("Überlauf gemeldet");
        tokio::time::timeout(Duration::from_secs(1), wache.warten())
            .await
            .expect("bleibt gemeldet");
        // Im Kanal liegen genau die drei ersten Nachrichten.
        let mut gelesen = 0;
        while rx.try_recv().is_ok() {
            gelesen += 1;
        }
        assert_eq!(gelesen, 3);
        // Ein geschlossener Kanal ist etwas anderes als ein voller.
        drop(rx);
        assert_eq!(tx.send(Message::Text("c".into())), Err(KanalFehler::Zu));
    }

    #[tokio::test]
    async fn ohne_ueberlauf_wartet_die_wache() {
        let (tx, _rx, wache) = kanal(8);
        tx.send(Message::Text("a".into())).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(50), wache.warten())
                .await
                .is_err(),
            "kein Überlauf, kein Signal"
        );
    }

    #[test]
    fn same_channel_unterscheidet_weiter() {
        // Die Halter- und Host-Prüfung hängt daran.
        let (a, _ra) = kanal_test();
        let (b, _rb) = kanal_test();
        assert!(a.same_channel(&a.clone()));
        assert!(!a.same_channel(&b));
    }

    #[tokio::test]
    async fn neuanmeldung_meldet_das_tablet_wieder_beim_host() {
        // Der Weg, auf dem ein getrenntes Tablet seine Zuweisung zurückbekommt
        // (der Überlauf selbst: `voller_kanal_trennt_den_empfaenger`): Es
        // meldet sich neu an. Der Relay schickt dem Host `tablet_connected` — der schiebt
        // die Zuweisung nach. So geht ein `MatchAssigned` nicht verloren.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        let (tx_alt, _rx_alt) = kanal_test();
        let mut alt = TabletSitzung::neu(ns.clone());
        alt.verarbeite(&broker, &ident(5, "geraet"), &tx_alt).await;
        alt.abraeumen(&broker, &tx_alt).await;
        texte(&mut host_rx);

        let (tx_neu, _rx_neu) = kanal_test();
        let mut neu = TabletSitzung::neu(ns.clone());
        neu.verarbeite(&broker, &ident(5, "geraet"), &tx_neu).await;
        assert!(texte(&mut host_rx)
            .iter()
            .any(|t| t.contains("tablet_connected")));
    }

    #[tokio::test]
    async fn tablet_frames_koennen_den_host_nicht_trennen() {
        // Wer die Turnier-Kennung hat, kann beliebig viele Tablet-Frames
        // erzeugen. Sie füllen den Kanal des Turnier-PCs höchstens zu drei
        // Vierteln und lösen nie den Überlauf aus.
        let (tx, mut rx, wache) = kanal(16);
        let mut angenommen = 0;
        for _ in 0..100 {
            if tx.send_nachrangig(Message::Text("p".into())).is_ok() {
                angenommen += 1;
            }
        }
        assert_eq!(angenommen, 12, "ein Viertel bleibt frei");
        assert!(
            tokio::time::timeout(Duration::from_millis(50), wache.warten())
                .await
                .is_err(),
            "kein Überlauf → der Turnier-PC bleibt verbunden"
        );
        // Was kein Tablet auslösen kann (Ergebnis, Befehl der Turnierleitung),
        // hat die Reserve.
        for _ in 0..4 {
            assert_eq!(tx.send(Message::Text("ergebnis".into())), Ok(()));
        }
        // Nimmt der Turnier-PC wieder ab, gehen auch Tablet-Frames wieder.
        while rx.try_recv().is_ok() {}
        assert_eq!(tx.send_nachrangig(Message::Text("p".into())), Ok(()));
    }

    #[tokio::test]
    async fn punkte_im_dauerfeuer_lassen_den_host_verbunden() {
        // Dasselbe über den echten Weg: Ein Tablet zählt, der Turnier-PC
        // nimmt nichts ab.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, _host_rx, wache) = kanal(KANAL_HOST);
        register_host(&broker, &ns, &host_tx).await;
        let (tx, _rx) = kanal_test();
        let mut sitzung = TabletSitzung::neu(ns.clone());
        sitzung.verarbeite(&broker, &ident(5, "a"), &tx).await;
        for i in 0..(KANAL_HOST * 2) {
            // Am Mengen-Takt vorbei: Hier geht es um den Kanal.
            forward_score(
                &broker,
                &ns,
                5,
                (i % 20) as i64,
                0,
                Vec::new(),
                0,
                false,
                &tx,
            )
            .await;
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(50), wache.warten())
                .await
                .is_err()
        );
        assert!(host_tx.sender.capacity() >= KANAL_HOST / 4);
        // Nicht leer bestanden: Die Punkte kamen im Kanal an, bis zur Reserve.
        assert_eq!(host_tx.sender.capacity(), KANAL_HOST / 4);
    }

    #[tokio::test]
    async fn ergebnis_mit_zu_vielen_saetzen_wird_abgelehnt() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host_tx, mut host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;
        texte(&mut host_rx);
        let body: ResultBody = serde_json::from_value(serde_json::json!({
            "matchId": 1, "courtId": 5,
            "sets": (0..11).map(|_| serde_json::json!({"a": 21, "b": 3})).collect::<Vec<_>>(),
        }))
        .unwrap();
        let antwort = result(State(broker.clone()), Path(ns.clone()), Json(body)).await;
        assert!(!antwort.0.ok);
        assert!(
            texte(&mut host_rx).is_empty(),
            "nichts ging an den Turnier-PC"
        );
    }

    #[tokio::test]
    async fn ergebnis_reicht_die_ballzahl_durch_und_deckelt_sie() {
        // Spec tablet-ballzaehler: Der Relay baut den `Result`-Frame Feld für
        // Feld — ohne diese Durchleitung fiele die Zahl still weg. Ein Wert
        // über dem Deckel reist nicht mit, das Ergebnis schon.
        for (gemeldet, erwartet) in [
            (serde_json::json!(7), Some(7)),
            (serde_json::json!(0), Some(0)),
            (serde_json::json!(100), None),
            (serde_json::Value::Null, None),
        ] {
            let broker = Broker::new("https://example.test/bts-relay".into());
            let ns = test_ns();
            let (host_tx, mut host_rx) = kanal_test();
            register_host(&broker, &ns, &host_tx).await;
            texte(&mut host_rx);
            let body: ResultBody = serde_json::from_value(serde_json::json!({
                "matchId": 1, "courtId": 5,
                "sets": [{"a": 21, "b": 3}, {"a": 21, "b": 9}],
                "shuttles": gemeldet,
            }))
            .unwrap();
            let (b, n) = (broker.clone(), ns.clone());
            // Die Route wartet auf die Quittung des Turnier-PCs; hier zählt
            // nur, was bei ihm ankommt.
            let lauf = tokio::spawn(async move { result(State(b), Path(n), Json(body)).await });
            let mut angekommen = None;
            for _ in 0..50 {
                tokio::time::sleep(Duration::from_millis(10)).await;
                angekommen = texte(&mut host_rx)
                    .iter()
                    .filter_map(|t| serde_json::from_str::<RelayFrame>(t).ok())
                    .find_map(|f| match f {
                        RelayFrame::Result {
                            match_id, shuttles, ..
                        } => Some((match_id, shuttles)),
                        _ => None,
                    });
                if angekommen.is_some() {
                    break;
                }
            }
            lauf.abort();
            assert_eq!(angekommen, Some((1, erwartet)), "gemeldet: {gemeldet}");
        }
    }

    #[tokio::test]
    async fn voller_kanal_trennt_den_empfaenger() {
        // Echter WebSocket: Ein Tablet ist verbunden. Der Relay hat mehr für
        // es, als sein Kanal fasst — die Verbindung wird getrennt (und nicht
        // endlos gepuffert).
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message as Ws;
        let (broker, basis) = relay_starten().await;
        let ns = test_ns();
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{basis}/{ns}/ws"))
            .await
            .expect("verbunden");
        ws.send(Ws::Text(ident(5, "a").into())).await.unwrap();
        // Warten, bis der Relay das Tablet eingetragen hat.
        let tablet_tx = loop {
            if let Some(tx) = broker
                .namespaces
                .lock()
                .await
                .get(&ns)
                .and_then(|n| n.tablets.get(&5).cloned())
            {
                break tx;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        // Ohne dazwischen abzugeben (der Test läuft auf einem Thread): mehr
        // Nachrichten, als der Kanal fasst.
        let mut voll = 0;
        for _ in 0..(KANAL_TABLET + 10) {
            if tablet_tx.send(Message::Text("{}".into())) == Err(KanalFehler::Voll) {
                voll += 1;
            }
        }
        assert!(voll >= 10, "der Kanal ist begrenzt: {voll}");
        let getrennt = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match ws.next().await {
                    None | Some(Err(_)) | Some(Ok(Ws::Close(_))) => break,
                    Some(Ok(_)) => {}
                }
            }
        })
        .await;
        assert!(getrennt.is_ok(), "der Empfänger wurde nicht getrennt");
        // Und der normale Aufräumweg lief: Das Feld ist wieder frei.
        for _ in 0..200 {
            let frei = broker
                .namespaces
                .lock()
                .await
                .get(&ns)
                .is_none_or(|n| !n.tablets.contains_key(&5));
            if frei {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("das Feld wurde nicht freigegeben");
    }

    // ── Mit echtem WebSocket: Transport-Deckel wirken erst am Upgrade ──

    /// Startet den echten Router auf einem freien Port.
    async fn relay_starten() -> (Broker, String) {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = listener.local_addr().unwrap();
        let app = router(broker.clone(), true);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (broker, format!("ws://{adresse}"))
    }

    #[tokio::test]
    async fn nachricht_ueber_transportdeckel_trennt() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message as Ws;
        let (_broker, basis) = relay_starten().await;
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{basis}/{}/ws", test_ns()))
            .await
            .expect("verbunden");
        // Über dem Deckel: reiner Speicherschutz, die Verbindung endet.
        let _ = ws
            .send(Ws::Text("x".repeat(WS_MAX_TABLET + 1024).into()))
            .await;
        let ende = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match ws.next().await {
                    None | Some(Err(_)) | Some(Ok(Ws::Close(_))) => break,
                    Some(Ok(_)) => {}
                }
            }
        })
        .await;
        assert!(ende.is_ok(), "die Verbindung wurde nicht getrennt");
    }

    #[tokio::test]
    async fn zustand_ueber_64k_trennt_nicht() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message as Ws;
        let (broker, basis) = relay_starten().await;
        let ns = test_ns();
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{basis}/{ns}/ws"))
            .await
            .expect("verbunden");
        ws.send(Ws::Text(ident(5, "a").into())).await.unwrap();
        // Ein Zustand über dem FACHLICHEN Deckel (64 KiB), wie ihn eine alte
        // Format-1-Seite schickt: verworfen, aber die Verbindung bleibt.
        let zustand = serde_json::json!({ "type": "state_sync", "state": "x".repeat(590 * 1024) })
            .to_string();
        ws.send(Ws::Text(zustand.into())).await.unwrap();
        ws.send(Ws::Text(r#"{"type":"ping"}"#.into()))
            .await
            .unwrap();
        let pong = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match ws.next().await {
                    Some(Ok(Ws::Text(t))) if t.contains("pong") => break true,
                    Some(Ok(_)) => {}
                    _ => break false,
                }
            }
        })
        .await;
        assert_eq!(pong, Ok(true), "die Verbindung lebt und antwortet");
        let map = broker.namespaces.lock().await;
        assert!(
            !map.get(&ns).unwrap().court_state.contains_key(&5),
            "der zu große Zustand wurde nicht gespeichert"
        );
    }

    #[test]
    fn geraete_kennung_wird_gekuerzt() {
        assert_eq!(kuerze_kennung("kurz".into()), "kurz");
        let lang = "ä".repeat(500);
        assert_eq!(kuerze_kennung(lang).chars().count(), MAX_GERAETE_KENNUNG);
    }

    /// **Die tragende Invariante des Trägers** (ADR 0048): N Substrome
    /// hinter EINER Trägerverbindung verhalten sich wie N eigenständige
    /// Tablets — weil jeder seinen eigenen Kanal bekommt.
    ///
    /// Hätte der Träger stattdessen einen gemeinsamen Kanal für alle
    /// Substrome, wäre `is_holder` für jedes Feld wahr, und ein Ergebnis von
    /// Gerät A liefe in das Feld von Gerät B — ohne dass ein bestehender
    /// Test rot würde.
    #[tokio::test]
    async fn substrome_eines_traegers_bleiben_getrennte_halter() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();

        // Drei Geräte einer Halle, wie sie hinter einem Träger hingen.
        let mut kanaele = Vec::new();
        let mut sitzungen = Vec::new();
        for (i, feld) in [11i64, 12, 13].iter().enumerate() {
            let (tx, rx) = kanal_test();
            let mut s = TabletSitzung::neu(ns.clone());
            let ident = format!(
                r#"{{"type":"identify","courtId":{feld},"courtLabel":"F{feld}","deviceId":"geraet-{i}"}}"#
            );
            s.verarbeite(&broker, &ident, &tx).await;
            sitzungen.push(s);
            kanaele.push((tx, rx));
        }

        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).expect("Namespace");
            assert_eq!(n.tablets.len(), 3, "drei Felder trotz einer Trägerleitung");
            // Jeder Substrom hält GENAU sein Feld.
            for (i, feld) in [11i64, 12, 13].iter().enumerate() {
                for (j, anderes) in [11i64, 12, 13].iter().enumerate() {
                    let erwartet = i == j;
                    assert_eq!(
                        is_holder(n, *anderes, &kanaele[i].0),
                        erwartet,
                        "Substrom {i} (Feld {feld}) und Feld {anderes}"
                    );
                }
            }
        }

        // Ein einzelner Substrom geht weg — die anderen bleiben stehen.
        sitzungen[1].abraeumen(&broker, &kanaele[1].0).await;
        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).expect("Namespace");
            assert_eq!(n.tablets.len(), 2, "nur der eine Substrom ist weg");
            assert!(n.tablets.contains_key(&11));
            assert!(!n.tablets.contains_key(&12));
            assert!(n.tablets.contains_key(&13));
        }

        // Träger-Abriss: alle übrigen abräumen.
        sitzungen[0].abraeumen(&broker, &kanaele[0].0).await;
        sitzungen[2].abraeumen(&broker, &kanaele[2].0).await;
        let map = broker.namespaces.lock().await;
        assert!(
            map.get(&ns).map(|n| n.tablets.is_empty()).unwrap_or(true),
            "nach dem Träger-Abriss darf kein Court-Slot gehalten bleiben"
        );
    }

    /// Unlesbare Frames werden still verworfen — wie vor dem Herauslösen.
    #[tokio::test]
    async fn kaputter_frame_beendet_die_sitzung_nicht() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (tx, _rx) = kanal_test();
        let mut sitzung = TabletSitzung::neu(test_ns());
        assert_eq!(
            sitzung.verarbeite(&broker, "{kein json", &tx).await,
            SitzungsSchritt::Weiter
        );
        assert!(sitzung.court.is_none());
    }

    // ───────────── Court-Monitor-Nudge (A1, ADR 0016) ─────────────

    /// Liest `court`/`seq` aus einem Nudge-Text-Frame.
    fn nudge_of(m: Message) -> (i64, u64) {
        let Message::Text(t) = m else {
            panic!("kein Text-Frame");
        };
        let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap();
        (v["court"].as_i64().unwrap(), v["seq"].as_u64().unwrap())
    }

    #[test]
    fn monitor_nudge_routes_to_court_and_all_but_not_other_courts() {
        // Broker-Routing: `notify_monitor(5)` weckt GENAU die Court-5-Anzeige
        // und die „alle Felder"-Übersicht — Feld 3 bleibt still.
        let mut ns = Namespace::new();
        let (tx5, mut rx5) = kanal_test();
        let (tx3, mut rx3) = kanal_test();
        let (tx_all, mut rx_all) = kanal_test();
        ns.monitor_subs.entry(5).or_default().push(tx5);
        ns.monitor_subs.entry(3).or_default().push(tx3);
        ns.monitor_subs_all.push(tx_all);

        notify_monitor(&mut ns, 5);

        // Seit S4 startet die Sequenz bei der Uhrzeit (neustart-fest), nicht
        // bei 1 — geprüft wird deshalb nur, dass sie gesetzt ist.
        let (court, seq) = nudge_of(rx5.try_recv().unwrap());
        assert_eq!(court, 5);
        assert!(seq > 0);
        assert_eq!(nudge_of(rx_all.try_recv().unwrap()).0, 5);
        assert!(rx3.try_recv().is_err(), "Feld 3 bleibt unberührt");
    }

    #[test]
    fn monitor_seq_is_monotonic_per_court() {
        // `seq` steigt je Feld streng monoton und zählt getrennt je Feld.
        //
        // Seit S4 (Spec monitor-livestand-push) beginnt die Zählung bei der
        // Uhrzeit statt bei 1, damit sie über Relay-Neustarts monoton bleibt.
        // Geprüft wird deshalb der Abstand, nicht der absolute Wert.
        let mut ns = Namespace::new();
        let (tx1, mut rx1) = kanal_test();
        let (tx2, mut rx2) = kanal_test();
        ns.monitor_subs.entry(1).or_default().push(tx1);
        ns.monitor_subs.entry(2).or_default().push(tx2);

        notify_monitor(&mut ns, 1);
        notify_monitor(&mut ns, 1);
        notify_monitor(&mut ns, 2);

        let erst = nudge_of(rx1.try_recv().unwrap()).1;
        let zweit = nudge_of(rx1.try_recv().unwrap()).1;
        assert_eq!(zweit, erst + 1, "je Anstoß genau eins weiter");
        let feld2 = nudge_of(rx2.try_recv().unwrap()).1;
        assert!(feld2 > 0);

        // Getrennte Zählung: Ein weiterer Anstoß auf Feld 1 lässt den Wert
        // von Feld 2 unberührt. Bewusst SO geprüft und nicht über
        // `feld2 != zweit`: Beide Zähler starten bei der Uhrzeit, und zwei
        // Felder können dieselbe Zahl erreichen, wenn ihre Seeds eine
        // Millisekunde auseinanderliegen — erlaubt, weil die Zahlen je Feld
        // gelten, machte den Test aber zufällig rot (CI-Fund 19.08.2026).
        notify_monitor(&mut ns, 1);
        assert_eq!(
            ns.monitor_seq.get(&2).copied().unwrap_or(0),
            feld2,
            "Feld 1 rührt die Zählung von Feld 2 nicht an"
        );
    }

    #[test]
    fn tl_nudge_reaches_all_subscribers_and_prunes_dead_ones() {
        // TL-Push (Spec tl-web-push): Der Anstoß trägt NUR die Revision —
        // nie Turnierdaten; die holt die Seite über ihre Poll-Route. Tote
        // Abonnenten (Tab zu) siebt der nächste Nudge aus.
        let mut ns = Namespace::new();
        let (tx1, mut rx1) = kanal_test();
        let (tx2, rx2) = kanal_test();
        ns.tl_subs.push(tx1);
        ns.tl_subs.push(tx2);
        drop(rx2);

        notify_tl(&mut ns, 42);

        match rx1.try_recv().unwrap() {
            Message::Text(t) => assert_eq!(t.as_str(), "{\"rev\":42}"),
            andere => panic!("unerwartete Nachricht: {andere:?}"),
        }
        assert_eq!(ns.tl_subs.len(), 1, "toter Abonnent ausgesiebt");
    }

    #[test]
    fn tl_state_frame_nudges_only_on_a_new_revision() {
        // Der Host pusht alle zwei Sekunden; ein unveränderter Stand darf
        // die Geräte NICHT zu einem Abruf schicken (sonst wäre der Push
        // nur ein zweiter Poll-Auslöser).
        let mut ns = Namespace::new();
        let (tx, mut rx) = kanal_test();
        ns.tl_subs.push(tx);

        // Erste Ablage: neue Revision → Nudge.
        ns.tl_state = Some((7, "{}".into()));
        notify_tl(&mut ns, 7);
        assert!(rx.try_recv().is_ok());

        // Gleiche Revision noch einmal: Der Aufrufer erkennt das an
        // `tl_state` und nudgt gar nicht erst.
        let neue_rev = ns.tl_state.as_ref().map(|(r, _)| *r) != Some(7);
        assert!(!neue_rev, "gleiche Revision ist keine Änderung");
        assert!(rx.try_recv().is_err(), "kein zweiter Nudge");
    }

    #[test]
    fn dead_monitor_subscriber_is_pruned_on_next_nudge() {
        // Fällt die Anzeige weg (Rx fallengelassen), siebt der nächste Nudge
        // den toten Sender aus und entfernt die leere Feld-Liste.
        let mut ns = Namespace::new();
        let (tx, rx) = kanal_test();
        ns.monitor_subs.entry(4).or_default().push(tx);
        drop(rx);

        notify_monitor(&mut ns, 4);

        assert!(
            !ns.monitor_subs.contains_key(&4),
            "toter Abonnent ausgesiebt"
        );
    }

    #[tokio::test]
    async fn monitor_nudge_stays_within_its_namespace() {
        // Namespace-Isolation: Ein Nudge in ns-a erreicht KEINEN Abonnenten
        // in ns-b — die Trennung der Turniere ist strikt.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (h_a, _ra) = kanal_test();
        let (h_b, _rb) = kanal_test();
        register_host(&broker, "ns-a", &h_a).await;
        register_host(&broker, "ns-b", &h_b).await;
        let (tx_a, mut rx_a) = kanal_test();
        let (tx_b, mut rx_b) = kanal_test();
        subscribe_monitor(&broker, "ns-a", Some(5), &tx_a).await;
        subscribe_monitor(&broker, "ns-b", Some(5), &tx_b).await;

        {
            let mut map = broker.namespaces.lock().await;
            notify_monitor(map.get_mut("ns-a").unwrap(), 5);
        }

        assert!(rx_a.try_recv().is_ok(), "ns-a wird geweckt");
        assert!(
            rx_b.try_recv().is_err(),
            "ns-b bleibt still (Namespace-Isolation)"
        );
    }

    #[tokio::test]
    async fn monitor_subscribe_and_unsubscribe_lifecycle() {
        // Der Abonnent wird eingetragen und beim Verbindungsende wieder
        // ausgetragen; der Namespace bleibt, solange der Host verbunden ist.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (h, _rh) = kanal_test();
        register_host(&broker, "ns1", &h).await;
        let (tx, _rx) = kanal_test();

        subscribe_monitor(&broker, "ns1", Some(9), &tx).await;
        {
            let map = broker.namespaces.lock().await;
            assert_eq!(
                map.get("ns1").unwrap().monitor_subs.get(&9).map(Vec::len),
                Some(1)
            );
        }

        unsubscribe_monitor(&broker, "ns1", Some(9), &tx).await;
        {
            let map = broker.namespaces.lock().await;
            assert!(!map.get("ns1").unwrap().monitor_subs.contains_key(&9));
        }
    }

    #[tokio::test]
    async fn monitor_fanout_cap_rejects_the_over_limit_subscription() {
        // Fan-out-Deckel (N5): Bis exakt `MAX_MONITOR_SUBS` werden Abos
        // eingetragen; das (N+1)-te wird abgelehnt (Zuschauer-DoS-Schutz).
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (h, _rh) = kanal_test();
        register_host(&broker, "ns1", &h).await;
        for _ in 0..MAX_MONITOR_SUBS {
            let (tx, _rx) = kanal_test();
            subscribe_monitor(&broker, "ns1", Some(1), &tx).await;
        }
        {
            let map = broker.namespaces.lock().await;
            let total: usize = map
                .get("ns1")
                .unwrap()
                .monitor_subs
                .values()
                .map(Vec::len)
                .sum();
            assert_eq!(total, MAX_MONITOR_SUBS, "genau der Deckel ist eingetragen");
        }
        // Das (N+1)-te Abo wird abgelehnt — der Gesamtstand bleibt am Deckel.
        let (tx_over, _rx_over) = kanal_test();
        subscribe_monitor(&broker, "ns1", Some(1), &tx_over).await;
        {
            let map = broker.namespaces.lock().await;
            let total: usize = map
                .get("ns1")
                .unwrap()
                .monitor_subs
                .values()
                .map(Vec::len)
                .sum();
            assert_eq!(total, MAX_MONITOR_SUBS, "über dem Deckel kein weiteres Abo");
        }
    }

    #[tokio::test]
    async fn monitor_subscribe_without_host_does_not_create_a_namespace() {
        // Ohne Host wird KEIN Namespace angelegt (kein Zuschauer-TV soll durch
        // bloßes Verbinden Speicher belegen — es gäbe keinen Aufräum-Pfad).
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (tx, _rx) = kanal_test();
        subscribe_monitor(&broker, "ns-ghost", None, &tx).await;
        assert!(broker.namespaces.lock().await.get("ns-ghost").is_none());
    }

    #[tokio::test]
    async fn ein_nicht_eingetragener_monitor_erfaehrt_die_absage() {
        // Sicherheits-Review-Fund zu S6 (Spec monitor-livestand-push): Bis
        // dahin blieb ein nicht eingetragener Socket **still offen** — und
        // das ging gut, weil die Anzeige ohne echten Anstoß ohnehin auf den
        // schnellen Poll zurückfiel. Seit S6 hält der Herzschlag, der
        // verbindungslokal entsteht, sie für gesund: Ein TV, das vor dem
        // Turnier-PC hochfährt, hinge den ganzen Tag an einer Leitung, über
        // die nie ein Anstoß kommt.
        //
        // Deshalb muss der Aufrufer die Absage erfahren und die Verbindung
        // schließen — der Reconnect-Wächter der Anzeige verbindet dann mit
        // Backoff neu, so wie es der LAN-Server längst tut.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (tx, _rx) = kanal_test();

        // Kein Namespace (Host noch nicht da).
        assert!(
            !subscribe_monitor(&broker, "ns-ghost", None, &tx).await,
            "ohne Host keine Zusage"
        );

        // Und über dem Fan-out-Deckel ebenso.
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, "ns-voll", &host_tx).await;
        let mut halter = Vec::new();
        for _ in 0..MAX_MONITOR_SUBS {
            let (t, r) = kanal_test();
            assert!(subscribe_monitor(&broker, "ns-voll", Some(1), &t).await);
            halter.push((t, r));
        }
        let (tx_over, _rx_over) = kanal_test();
        assert!(
            !subscribe_monitor(&broker, "ns-voll", Some(1), &tx_over).await,
            "über dem Deckel keine Zusage"
        );
    }

    #[tokio::test]
    async fn ein_verwaister_monitor_wird_verabschiedet() {
        // Zweiter Sicherheits-Review-Fund zu S6: Fällt der letzte Host weg,
        // verschwindet der Namespace — und die Sende-Enden hängender
        // Anzeigen lagen bisher **still** in der verworfenen Fassung. Die
        // Leitung blieb technisch offen und bekam nie wieder einen Anstoß,
        // während der verbindungslokale Herzschlag sie für gesund erklärte.
        //
        // Der Namespace darf trotzdem nicht bleiben: Ein Relay ohne Host hat
        // nichts zu melden, und eine Anzeige, die weiter 200 mit dem alten
        // Stand bekäme, zeigte beliebig lange ein Spiel von vorhin, statt in
        // die Offline-Blende zu fallen (Review-Fund 19.08.2026). Also
        // aufräumen **und** verabschieden — das Close bringt die Anzeige über
        // ihren Reconnect-Wächter zurück, sobald der Host wieder da ist.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, "ns1", &host_tx).await;
        let (tx_all, mut rx_all) = kanal_test();
        let (tx_feld, mut rx_feld) = kanal_test();
        assert!(subscribe_monitor(&broker, "ns1", None, &tx_all).await);
        assert!(subscribe_monitor(&broker, "ns1", Some(3), &tx_feld).await);

        // Host fällt weg.
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut("ns1").expect("Namespace da");
            n.host = None;
            // … und zwar länger als die Karenz (PR 7 der Spec relay-haerten:
            // 20 s lang bleibt der Namespace mit dem letzten Stand stehen).
            n.host_weg_seit = Some(0);
            namespace_aufraeumen(&mut map, "ns1");
        }

        assert!(
            broker.namespaces.lock().await.get("ns1").is_none(),
            "ohne Host bleibt nichts stehen — die Anzeige soll offline gehen"
        );
        assert!(
            matches!(rx_all.try_recv(), Ok(Message::Close(_))),
            "die Übersicht wird verabschiedet"
        );
        assert!(
            matches!(rx_feld.try_recv(), Ok(Message::Close(_))),
            "der feste Feld-Monitor auch"
        );
    }

    #[tokio::test]
    async fn ein_lebender_namespace_bleibt_beim_aufraeumen_unberuehrt() {
        // Gegenprobe: Solange ein Host da ist, wird nichts verabschiedet —
        // sonst risse jeder Tablet-Abgang die Anzeigen einer ganzen Halle
        // aus der Leitung.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host_tx, _host_rx) = kanal_test();
        register_host(&broker, "ns1", &host_tx).await;
        let (tx, mut rx) = kanal_test();
        assert!(subscribe_monitor(&broker, "ns1", None, &tx).await);

        {
            let mut map = broker.namespaces.lock().await;
            namespace_aufraeumen(&mut map, "ns1");
        }

        assert!(broker.namespaces.lock().await.get("ns1").is_some());
        assert!(rx.try_recv().is_err(), "kein Close bei lebendem Host");
    }

    // ───────────────── Turnierleitungs-Oberfläche (TL-Web) ─────────────────
    //
    // Der Relay ist hier **Briefträger, nicht Schiedsrichter**: Er kennt
    // weder Spiele noch Felder, prüft nur den Zugang und reicht durch. Jede
    // fachliche Entscheidung fällt am Turnier-PC (R5). Getestet wird deshalb
    // genau das, was der Relay verspricht: Wer darf durch, wer nicht, und
    // kommt die Antwort zurück.

    /// Namespace mit Host und einem eingetragenen Zugang.
    async fn broker_with_tl_device(token: &str) -> (Broker, mpsc::Receiver<Message>, Tx) {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host_tx, host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx.clone());
            ns.host_last_seen = now_ms();
            ns.tl_tokens
                .insert(token.to_string(), "tl-test".to_string());
        }
        // Wie im Betrieb: Der Wegweiser wird mit derselben Bewegung gepflegt.
        broker
            .tl_index
            .lock()
            .await
            .insert(token.to_string(), "ns1".to_string());
        (broker, host_rx, host_tx)
    }

    #[test]
    fn the_emergency_switch_takes_only_an_explicit_off() {
        // Der Relay ist ein globales Binary. Der Not-Aus muss im Notfall
        // sicher greifen — aber ein Tippfehler in der Umgebung darf die
        // Turnierleitung nicht stillschweigend abschalten. Deshalb zählt
        // genau ein Wort, und im Zweifel bleibt die Oberfläche an.
        assert!(!tl_enabled(Some("off")));
        assert!(!tl_enabled(Some("OFF")));
        assert!(tl_enabled(None), "ohne Angabe an");
        assert!(tl_enabled(Some("on")));
        assert!(tl_enabled(Some("")), "leer ist keine Abschaltung");
        assert!(tl_enabled(Some("0")), "kein Rätselraten über 0/1");
    }

    #[tokio::test]
    async fn a_short_host_outage_does_not_look_like_a_revoked_access() {
        // Der schwerste Fehler, den dieser Weg haben kann: Ein Wackler in
        // der Verbindung des Turnier-PCs sieht aus wie ein Widerruf, alle
        // Geräte werfen ihren Zugang weg und müssen mitten im Turnier neu
        // gekoppelt werden. Ohne Turnier-PC kann der Relay über einen Zugang
        // GAR NICHTS sagen — also sagt er „nicht verbunden", nicht „kein
        // Zugang".
        let (broker, _rx, host) = broker_with_tl_device("token").await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            release_host_slot(ns, &host);
            forget_tl_access(ns);
        }
        assert_eq!(
            tl_access_state(&broker, "token").await,
            TlAccess::HostOffline,
            "der Turnier-PC ist weg — mehr weiß der Relay nicht"
        );
        // Über einen Zugang, den er nicht kennt, sagt der Relay ebenfalls
        // nichts: Er kann „nie ausgestellt" nicht von „widerrufen" oder
        // „Turnier vorbei" unterscheiden — und wer Zugänge durchprobiert,
        // soll aus der Antwort nichts lernen.
        let (broker2, _rx2, _host2) = broker_with_tl_device("echt").await;
        assert_eq!(
            tl_access_state(&broker2, "erfunden").await,
            TlAccess::HostOffline
        );
        assert!(matches!(
            tl_access_state(&broker2, "echt").await,
            TlAccess::Ok { .. }
        ));
    }

    #[tokio::test]
    async fn a_token_finds_its_own_tournament_without_naming_it() {
        // Die Adresse der Turnierleitungs-Seite trägt **keinen** Namespace:
        // Der ist die `install_id`, und die ist zugleich der Zugang der
        // Zähltablets (`/{ns}/ws`). Stünde sie in der URL, die jeder Helfer
        // auf dem Bildschirm hat, könnte sich damit jeder als Tablet
        // ausgeben. Also findet der Zugang sein Turnier selbst.
        let (broker, _rx, host) = broker_with_tl_device("token-a").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-1".to_string(),
                    token: "token-a".to_string(),
                    ..Default::default()
                }],
            },
            &host,
        )
        .await;
        assert_eq!(
            tl_namespace_of(&broker, "token-a").await.as_deref(),
            Some("ns1")
        );
        assert!(tl_namespace_of(&broker, "unbekannt").await.is_none());
        assert!(tl_namespace_of(&broker, "").await.is_none());
    }

    #[tokio::test]
    async fn a_revoked_token_no_longer_finds_any_tournament() {
        // Der Widerruf muss auch den Wegweiser mitnehmen — sonst zeigte der
        // Zugang weiter auf sein Turnier und nur die zweite Prüfung hielte
        // ihn auf.
        let (broker, _rx, host) = broker_with_tl_device("alt").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-1".to_string(),
                    token: "alt".to_string(),
                    ..Default::default()
                }],
            },
            &host,
        )
        .await;
        assert!(tl_namespace_of(&broker, "alt").await.is_some());

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-2".to_string(),
                    token: "neu".to_string(),
                    ..Default::default()
                }],
            },
            &host,
        )
        .await;
        assert!(
            tl_namespace_of(&broker, "alt").await.is_none(),
            "widerrufen"
        );
        assert_eq!(
            tl_namespace_of(&broker, "neu").await.as_deref(),
            Some("ns1")
        );

        // Und mit dem Turnier-PC verschwindet auch der Wegweiser.
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            release_host_slot(ns, &host);
            forget_tl_access(ns);
        }
        forget_tl_index(&broker, "ns1").await;
        assert!(tl_namespace_of(&broker, "neu").await.is_none());
    }

    #[tokio::test]
    async fn only_a_registered_device_may_command_a_tournament() {
        // Der Zugang ist die einzige Hürde vor einem Schreibweg, der aus dem
        // Internet erreichbar ist. Ein unbekannter Zugang darf den Host nicht
        // einmal erreichen — sonst wäre der Turnier-PC dem offenen Netz
        // ausgesetzt und müsste jede Anfrage selbst abwehren.
        let (broker, mut host_rx, _host) = broker_with_tl_device("gutes-token").await;

        let abgewiesen = tl_lookup(&broker, "ns1", "falsches-token").await;
        assert!(!abgewiesen, "fremder Zugang");
        assert!(
            host_rx.try_recv().is_err(),
            "und der Turnier-PC hat davon nie erfahren"
        );
        assert!(tl_lookup(&broker, "ns1", "gutes-token").await);
    }

    #[tokio::test]
    async fn a_token_from_one_tournament_never_reaches_another() {
        // Zwei Turniere laufen gleichzeitig auf demselben Relay. Der Zugang
        // des einen darf im anderen nichts bewirken — sonst könnte eine
        // fremde Turnierleitung Felder umräumen.
        let (broker, _rx, _host) = broker_with_tl_device("token-a").await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns2 = map.entry("ns2".into()).or_insert_with(Namespace::new);
            let (tx, _rx) = kanal_test();
            ns2.host = Some(tx);
            ns2.tl_tokens
                .insert("token-b".to_string(), "tl-b".to_string());
        }
        assert!(!tl_lookup(&broker, "ns1", "token-b").await);
        assert!(!tl_lookup(&broker, "ns2", "token-a").await);
        assert!(tl_lookup(&broker, "ns2", "token-b").await);
    }

    #[tokio::test]
    async fn revoking_a_device_takes_effect_with_the_next_push() {
        // Der Widerruf ist die einzige Handhabe, wenn ein Tablet abhanden
        // kommt. Deshalb **ersetzt** der Push die Menge, statt sie zu
        // ergänzen: Was der Turnier-PC nicht mehr nennt, gilt nicht mehr.
        let (broker, _rx, host) = broker_with_tl_device("altes-token").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-neu".to_string(),
                    token: "neues-token".to_string(),
                    ..Default::default()
                }],
            },
            &host,
        )
        .await;
        assert!(
            !tl_lookup(&broker, "ns1", "altes-token").await,
            "widerrufen"
        );
        assert!(tl_lookup(&broker, "ns1", "neues-token").await);
    }

    // ───────────── Panel-Profile (Spec tl-web-panelsystem, ADR 0025) ────────

    #[tokio::test]
    async fn tl_auth_push_mirrors_profile_id() {
        // Der Host spiegelt die Profil-Zuordnung mit demselben Push wie die
        // Zugänge — Grundlage des `X-Tl-Active-Profile`-Headers.
        let (broker, _rx, host) = broker_with_tl_device("token-a").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-1".to_string(),
                    token: "token-a".to_string(),
                    profile_id: "profil-wand".to_string(),
                }],
            },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        let ns = map.get("ns1").unwrap();
        assert_eq!(
            ns.tl_token_profile.get("token-a").map(String::as_str),
            Some("profil-wand")
        );
    }

    #[tokio::test]
    async fn tl_auth_replace_clears_stale_profile_entries() {
        // Ein neuer TlAuth-Push OHNE ein zuvor bekanntes Token räumt dessen
        // Profil-Eintrag mit auf — dieselbe „Ersetzen, nicht ergänzen"-Regel
        // wie bei `tl_tokens` (Widerruf, siehe
        // `revoking_a_device_takes_effect_with_the_next_push` oben).
        let (broker, _rx, host) = broker_with_tl_device("altes-token").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-1".to_string(),
                    token: "altes-token".to_string(),
                    profile_id: "profil-alt".to_string(),
                }],
            },
            &host,
        )
        .await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-2".to_string(),
                    token: "neues-token".to_string(),
                    profile_id: "profil-neu".to_string(),
                }],
            },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        let ns = map.get("ns1").unwrap();
        assert!(
            !ns.tl_token_profile.contains_key("altes-token"),
            "widerrufener Zugang darf keinen Profil-Eintrag zurücklassen"
        );
        assert_eq!(
            ns.tl_token_profile.get("neues-token").map(String::as_str),
            Some("profil-neu")
        );
    }

    #[tokio::test]
    async fn tl_state_route_sets_active_profile_header_on_200() {
        let (broker, _rx, host) = broker_with_tl_device("token-a").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-1".to_string(),
                    token: "token-a".to_string(),
                    profile_id: "profil-wand".to_string(),
                }],
            },
            &host,
        )
        .await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 1,
                json: r#"{"rev":1}"#.to_string(),
            },
            &host,
        )
        .await;

        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token-a".parse().unwrap());
        let response = tl_state_route(State(broker.clone()), headers)
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(X_TL_ACTIVE_PROFILE).unwrap(),
            "profil-wand"
        );
    }

    #[tokio::test]
    async fn tl_state_route_sets_active_profile_header_on_304() {
        let (broker, _rx, host) = broker_with_tl_device("token-a").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-1".to_string(),
                    token: "token-a".to_string(),
                    profile_id: "profil-wand".to_string(),
                }],
            },
            &host,
        )
        .await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 1,
                json: r#"{"rev":1}"#.to_string(),
            },
            &host,
        )
        .await;

        // Erst 200 holen, um den echten ETag zu kennen ...
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token-a".parse().unwrap());
        let first = tl_state_route(State(broker.clone()), headers.clone())
            .await
            .into_response();
        let etag = first.headers().get(header::ETAG).unwrap().clone();

        // ... dann mit If-None-Match erneut anfragen: 304, aber der Header
        // bleibt (Header werden unabhängig vom gecachten Body immer
        // gesendet, ADR 0025).
        headers.insert(header::IF_NONE_MATCH, etag);
        let second = tl_state_route(State(broker.clone()), headers)
            .await
            .into_response();
        assert_eq!(second.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(
            second.headers().get(X_TL_ACTIVE_PROFILE).unwrap(),
            "profil-wand"
        );
    }

    #[tokio::test]
    async fn unknown_token_gets_no_profile_header() {
        // Kein Eintrag in `tl_token_profile` (z. B. ein Host, der dieses
        // Feature noch nicht kennt, oder ein Gerät ohne Profilwahl) → gar
        // kein Header. Das Frontend entscheidet clientseitig, was
        // „Standard" bedeutet — der Relay rät nichts.
        let (broker, _rx, host) = broker_with_tl_device("token-a").await;
        // `broker_with_tl_device` trägt den Zugang direkt in `tl_tokens`
        // ein, OHNE über `HostFrame::TlAuth` zu laufen — `tl_token_profile`
        // bleibt also bewusst leer.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 1,
                json: r#"{"rev":1}"#.to_string(),
            },
            &host,
        )
        .await;

        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token-a".parse().unwrap());
        let response = tl_state_route(State(broker.clone()), headers)
            .await
            .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.headers().get(X_TL_ACTIVE_PROFILE).is_none(),
            "kein Eintrag in der Map → kein Header, kein geratener Fallback"
        );
    }

    #[tokio::test]
    async fn the_tournament_pc_going_away_takes_the_access_with_it() {
        // Ohne Turnier-PC gibt es nichts zu bedienen. Die Zugänge dann
        // liegenzulassen hieße, sie über das Turnier hinaus gültig zu halten
        // — auf einem Relay, der viele Turniere sieht.
        let (broker, _rx, host) = broker_with_tl_device("token").await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            release_host_slot(ns, &host);
            forget_tl_access(ns);
        }
        assert!(!tl_lookup(&broker, "ns1", "token").await);
    }

    #[tokio::test]
    async fn an_absurd_device_list_is_refused_whole() {
        // Der Relay trägt alle Turniere zugleich. Eine Millionenliste würde
        // ihn in den Speichertod treiben und Tablets, Monitore und den
        // Ergebnisweg aller anderen mitreißen. Gekappt wird nicht: Ein halb
        // wirksamer Widerruf ist schlimmer als ein verworfenes Frame.
        let (broker, _rx, host) = broker_with_tl_device("gut").await;
        let zu_viele: Vec<relay_proto::TlAuthDevice> = (0..MAX_TL_TOKENS + 1)
            .map(|i| relay_proto::TlAuthDevice {
                id: format!("tl-{i}"),
                token: format!("t-{i}"),
                ..Default::default()
            })
            .collect();
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth { devices: zu_viele },
            &host,
        )
        .await;

        assert!(
            tl_lookup(&broker, "ns1", "gut").await,
            "der alte Stand bleibt"
        );
        assert!(!tl_lookup(&broker, "ns1", "t-0").await, "nichts übernommen");
    }

    #[tokio::test]
    async fn an_oversized_state_also_drops_the_one_before_it() {
        // Bliebe der alte Stand liegen, bekäme jedes Gerät weiter „unverändert"
        // auf einen eingefrorenen Feldplan — und läse dazu „aktuell". Dann
        // setzt jemand ein Spiel auf ein Feld, das seit zehn Minuten belegt
        // ist. Eine ehrliche Fehlanzeige ist besser als ein falscher Plan.
        let (broker, _rx, host) = broker_with_tl_device("token").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 5,
                json: r#"{"rev":5}"#.to_string(),
            },
            &host,
        )
        .await;
        assert!(tl_stored_state(&broker, "ns1").await.is_some());

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 6,
                json: "x".repeat(MAX_STATE_LEN + 1),
            },
            &host,
        )
        .await;
        assert!(
            tl_stored_state(&broker, "ns1").await.is_none(),
            "auch der alte Stand ist weg"
        );
    }

    #[tokio::test]
    async fn the_state_is_served_unchanged_and_its_revision_stays_put() {
        // Der Relay legt den Anzeige-Zustand nur ab — er versteht ihn nicht.
        // Die Revision kommt vom Turnier-PC und ändert sich nur bei echter
        // Änderung; daran erkennt ein Gerät, ob es neu zeichnen muss.
        let (broker, _rx, host) = broker_with_tl_device("token").await;
        let json = r#"{"rev":7,"courts":[]}"#;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 7,
                json: json.to_string(),
            },
            &host,
        )
        .await;
        let (rev, gespeichert) = tl_stored_state(&broker, "ns1").await.expect("Zustand da");
        assert_eq!(rev, 7);
        assert_eq!(gespeichert, json, "unverändert durchgereicht");

        // Derselbe Stand erneut gepusht: Die Revision bleibt, was sie war.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 7,
                json: json.to_string(),
            },
            &host,
        )
        .await;
        assert_eq!(tl_stored_state(&broker, "ns1").await.unwrap().0, 7);
    }

    #[tokio::test]
    async fn an_oversized_state_is_dropped_instead_of_filling_the_relay() {
        // Der Relay trägt viele Turniere. Ein Zustand, der aus dem Ruder
        // läuft, darf ihn nicht mitnehmen — dann fiele auch der
        // Tablet-Spielzettel aller anderen aus.
        let (broker, _rx, host) = broker_with_tl_device("token").await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 1,
                json: "x".repeat(MAX_STATE_LEN + 1),
            },
            &host,
        )
        .await;
        assert!(
            tl_stored_state(&broker, "ns1").await.is_none(),
            "zu groß: gar nicht erst abgelegt"
        );
    }

    #[tokio::test]
    async fn the_command_carries_the_device_name_not_its_access() {
        // Der Turnier-PC protokolliert, wer was ausgelöst hat. Dafür braucht
        // er die Kennung des Geräts — der Zugang selbst darf nirgends
        // auftauchen, auch nicht in Teilen. Deshalb reist die Kennung mit dem
        // Zugang mit, statt aus ihm abgeleitet zu werden.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host_tx, mut host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx.clone());
            ns.host_last_seen = now_ms();
        }
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAuth {
                devices: vec![relay_proto::TlAuthDevice {
                    id: "tl-3f2a".to_string(),
                    token: "geheim".to_string(),
                    ..Default::default()
                }],
            },
            &host_tx,
        )
        .await;
        assert_eq!(
            tl_device_id(&broker, "ns1", "geheim").await.as_deref(),
            Some("tl-3f2a")
        );
        assert!(tl_device_id(&broker, "ns1", "falsch").await.is_none());

        // Und im weitergeleiteten Kommando steht genau diese Kennung.
        let broker2 = broker.clone();
        tokio::spawn(async move {
            tl_forward(
                &broker2,
                "ns1",
                "tl-3f2a".to_string(),
                "op".to_string(),
                1,
                TlAction::SetAutoAssign { enabled: false },
            )
            .await
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("kein Kommando")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text erwartet")
        };
        assert!(
            t.as_str().contains("tl-3f2a"),
            "die Kennung fehlt: {}",
            t.as_str()
        );
        assert!(
            !t.as_str().contains("geheim"),
            "der Zugang darf nie mitreisen: {}",
            t.as_str()
        );
    }

    // ── Kern-Zugang für badhub (Paket L3) ──────────────────────────────

    /// Namespace mit Host und zwei Zugängen: einem normalen TL-Gerät und
    /// dem Kern-Zugang, den bts-light für badhub ausstellt.
    async fn broker_mit_kern_zugang() -> (Broker, mpsc::Receiver<Message>, Tx) {
        let (broker, rx, host) = broker_with_tl_device("token-tl").await;
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut("ns1").unwrap().tl_tokens.insert(
                "token-kern".to_string(),
                relay_proto::TL_GERAET_KERN.to_string(),
            );
        }
        broker
            .tl_index
            .lock()
            .await
            .insert("token-kern".to_string(), "ns1".to_string());
        (broker, rx, host)
    }

    fn bearer_kopf(token: &str) -> axum::http::HeaderMap {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        h
    }

    fn kern_aktion() -> TlAction {
        TlAction::KernBefehl {
            befehl: serde_json::json!({"art": "aufruf_zuruecknehmen", "id": "bh-1", "konkurrenz": "HE", "spiel": 1}),
        }
    }

    #[test]
    fn tl_kommando_grenze_traegt_jede_bestehende_aktion() {
        // Größte bestehende Aktion: ein Profil mit vielen Panels und langen Namen.
        let profil = relay_proto::TlPanelProfileWire {
            id: "p".repeat(64),
            name: "Ä".repeat(100),
            panels: (0..64)
                .map(|i| relay_proto::TlPanelSettingWire {
                    key: format!("panel-mit-langem-namen-{i:03}"),
                    visible: true,
                    height_fr: 1.25,
                    collapsed: false,
                    column: 2,
                })
                .collect(),
            column_widths: vec![1.0, 2.0, 3.0],
            ..Default::default()
        };
        let body = serde_json::json!({
            "opId": "o".repeat(128),
            "viewRev": u64::MAX,
            "action": TlAction::ProfileSave { profile: profil },
        });
        let len = serde_json::to_vec(&body).unwrap().len();
        assert!(len * 2 < TL_COMMAND_BODY_MAX, "{len} Byte");
    }

    #[tokio::test]
    async fn der_kern_zugang_belegt_keinen_geraeteplatz() {
        let (broker, mut host_rx, _host) = broker_mit_kern_zugang().await;
        {
            // Alle Plätze von anderen Geräten belegt.
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            for i in 0..MAX_TL_DEVICES {
                ns.tl_devices.insert(format!("anderer-{i}"), now_ms());
            }
        }
        let b = broker.clone();
        let auftrag = tokio::spawn(async move {
            tl_command_route(
                State(b),
                bearer_kopf("token-kern"),
                Json(TlCommandBody {
                    op_id: "bh-1".into(),
                    view_rev: 0,
                    action: kern_aktion(),
                }),
            )
            .await
            .into_response()
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("Kernbefehl kam trotz voller Plätze nicht an");
        assert!(msg.is_some());
        auftrag.abort();
    }

    #[test]
    fn kern_zugang_und_kernbefehl_gehoeren_zusammen() {
        assert!(kern_zugang_passt(
            relay_proto::TL_GERAET_KERN,
            &kern_aktion()
        ));
        assert!(!kern_zugang_passt(
            relay_proto::TL_GERAET_KERN,
            &TlAction::SetAutoAssign { enabled: false }
        ));
        assert!(!kern_zugang_passt("tl-1", &kern_aktion()));
        assert!(kern_zugang_passt(
            "tl-1",
            &TlAction::SetAutoAssign { enabled: false }
        ));
    }

    #[tokio::test]
    async fn der_kern_zugang_liest_keinen_turnierstand() {
        let (broker, _rx, host) = broker_mit_kern_zugang().await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlState {
                rev: 1,
                json: r#"{"rev":1}"#.to_string(),
            },
            &host,
        )
        .await;
        // Das normale Gerät liest, der Kern-Zugang ist für Leserouten unbekannt.
        let ok = tl_state_route(State(broker.clone()), bearer_kopf("token-tl"))
            .await
            .into_response();
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(
            tl_access_state(&broker, "token-kern").await,
            TlAccess::Unknown
        );
        let nein = tl_state_route(State(broker.clone()), bearer_kopf("token-kern"))
            .await
            .into_response();
        assert_ne!(nein.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn der_kern_zugang_darf_nur_kernbefehle_und_kein_anderer_zugang_kernbefehle() {
        let (broker, mut host_rx, _host) = broker_mit_kern_zugang().await;
        for (token, action) in [
            ("token-kern", TlAction::SetAutoAssign { enabled: false }),
            ("token-tl", kern_aktion()),
        ] {
            let antwort = tl_command_route(
                State(broker.clone()),
                bearer_kopf(token),
                Json(TlCommandBody {
                    op_id: "op".into(),
                    view_rev: 0,
                    action,
                }),
            )
            .await
            .into_response();
            assert_eq!(antwort.status(), StatusCode::FORBIDDEN, "{token}");
        }
        // Nichts davon erreicht den Turnier-PC.
        assert!(host_rx.try_recv().is_err());

        // Der Kernbefehl des Kern-Zugangs geht unverändert durch.
        let b = broker.clone();
        let auftrag = tokio::spawn(async move {
            tl_command_route(
                State(b),
                bearer_kopf("token-kern"),
                Json(TlCommandBody {
                    op_id: "bh-1".into(),
                    view_rev: 0,
                    action: kern_aktion(),
                }),
            )
            .await
            .into_response()
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("kein Kommando")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text erwartet")
        };
        let frame: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        let RelayFrame::TlCommand {
            device_id, action, ..
        } = frame
        else {
            panic!("TlCommand erwartet");
        };
        assert_eq!(device_id, relay_proto::TL_GERAET_KERN);
        assert_eq!(action, kern_aktion());
        auftrag.abort();
    }

    #[test]
    fn der_rueckzug_aus_dem_tl_web_kommt_nur_von_tl_geraeten_durch() {
        // badhub schickt einen Rückzug als Kernbefehl; die TL-Aktion bleibt
        // den Geräten der Halle vorbehalten.
        let rueckzug = TlAction::BadhubRueckzug {
            entry_id: 7,
            ergebnisse: relay_proto::TlRueckzugErgebnisse::Behalten,
        };
        let zurueck = TlAction::BadhubRueckzugZuruecknehmen { entry_id: 7 };
        for a in [&rueckzug, &zurueck] {
            assert!(!kern_zugang_passt(relay_proto::TL_GERAET_KERN, a));
            assert!(kern_zugang_passt("tl-1", a));
        }
    }

    #[tokio::test]
    async fn die_rueckgabe_an_badhub_kommt_nur_von_tl_geraeten_durch() {
        // Der Kern-Zugang darf die Steuerung nicht über den Turnier-PC
        // zurückgeben — badhub holt sie über seine eigene Oberfläche.
        assert!(!kern_zugang_passt(
            relay_proto::TL_GERAET_KERN,
            &TlAction::BadhubZurueckgeben
        ));
        assert!(kern_zugang_passt("tl-1", &TlAction::BadhubZurueckgeben));

        let (broker, mut host_rx, _host) = broker_mit_kern_zugang().await;
        let nein = tl_command_route(
            State(broker.clone()),
            bearer_kopf("token-kern"),
            Json(TlCommandBody {
                op_id: "op".into(),
                view_rev: 0,
                action: TlAction::BadhubZurueckgeben,
            }),
        )
        .await
        .into_response();
        assert_eq!(nein.status(), StatusCode::FORBIDDEN);
        assert!(host_rx.try_recv().is_err());

        // Vom TL-Gerät reicht der Relay die Aktion unverändert durch —
        // geprüft wird am Turnier-PC.
        let b = broker.clone();
        let auftrag = tokio::spawn(async move {
            tl_command_route(
                State(b),
                bearer_kopf("token-tl"),
                Json(TlCommandBody {
                    op_id: "badhub-zurueck-1".into(),
                    view_rev: 0,
                    action: TlAction::BadhubZurueckgeben,
                }),
            )
            .await
            .into_response()
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("kein Kommando")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text erwartet")
        };
        let frame: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        let RelayFrame::TlCommand { action, .. } = frame else {
            panic!("TlCommand erwartet");
        };
        assert_eq!(action, TlAction::BadhubZurueckgeben);
        auftrag.abort();
    }

    #[tokio::test]
    async fn a_command_reaches_the_host_and_its_answer_comes_back() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;
        let broker2 = broker.clone();

        // Die Anfrage wartet auf die Quittung — wie bei der Ergebnismeldung.
        let warten = tokio::spawn(async move {
            tl_forward(
                &broker2,
                "ns1",
                "dev-1".to_string(),
                "op-1".to_string(),
                12,
                TlAction::FreeCourt {
                    court_id: 3,
                    expect: CourtExpectation::Any,
                },
            )
            .await
        });

        // Der Host bekommt das Kommando mitsamt Kennungen.
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("kein Kommando beim Host")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let frame: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        let RelayFrame::TlCommand {
            req_id,
            device_id,
            op_id,
            view_rev,
            ..
        } = frame
        else {
            panic!("TlCommand erwartet")
        };
        assert_eq!(device_id, "dev-1");
        assert_eq!(op_id, "op-1", "der Doppelschutz muss mitreisen");
        assert_eq!(view_rev, 12);

        // Und seine Antwort löst die wartende Anfrage.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlAck {
                req_id,
                response: TlResponse::ok(13),
            },
            &host,
        )
        .await;
        let antwort = warten.await.unwrap();
        assert!(antwort.ok);
        assert_eq!(antwort.state_rev, 13);
    }

    #[tokio::test]
    async fn timeline_request_reaches_host_and_answer_reaches_caller() {
        // Punktverlauf on-demand (AK-5): gleiche Mechanik wie das
        // TL-Kommando — Anfrage zum Host, Antwort zurück, nichts im Relay.
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;
        let broker2 = broker.clone();

        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let warten =
            tokio::spawn(async move { tl_timeline_route(State(broker2), headers, Path(42)).await });

        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let frame: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        let RelayFrame::TimelineRequest { req_id, match_id } = frame else {
            panic!("TimelineRequest erwartet, war: {frame:?}")
        };
        assert_eq!(match_id, 42);

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TimelineData {
                req_id,
                found: true,
                json: r#"{"sets":[]}"#.to_string(),
            },
            &host,
        )
        .await;
        let antwort = warten.await.unwrap();
        assert_eq!(antwort.status(), StatusCode::OK);
        let body = axum::body::to_bytes(antwort.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert_eq!(&body[..], br#"{"sets":[]}"#);
    }

    /// Upload mit drei Bildern; Index 0 und 2 sind für den Stream angehakt.
    async fn stream_upload(broker: &Broker, ns: &str) {
        let b64 = |s: &[u8]| base64::engine::general_purpose::STANDARD.encode(s);
        let bild = |daten: &[u8], in_stream: bool| relay_proto::AdUpload {
            content_type: "image/png".into(),
            data: b64(daten),
            in_bar: false,
            in_stream,
            style: relay_proto::AdStyleWire::default(),
        };
        let upload = relay_proto::MonitorUpload {
            config: relay_proto::MonitorConfig::default(),
            tournament_name: "Test-Cup".into(),
            ads: vec![
                bild(b"stream-a", true),
                bild(b"nur-halle", false),
                bild(b"stream-c", true),
            ],
            call_timer: relay_proto::CallTimerView::default(),
            logo: None,
        };
        let r = monitor_upload(State(broker.clone()), Path(ns.into()), axum::Json(upload))
            .await
            .into_response();
        assert_eq!(r.status(), StatusCode::OK);
    }

    /// `/{ns}/info/ad/state` mit oder ohne `zweck=stream`.
    async fn ad_state_abruf(
        broker: &Broker,
        ns: &str,
        stream: bool,
    ) -> (StatusCode, serde_json::Value) {
        let q = ZweckQuery {
            zweck: stream.then(|| "stream".to_string()),
        };
        let r = ad_bar_state(
            State(broker.clone()),
            Path(ns.into()),
            Query(q),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let status = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    #[tokio::test]
    async fn monitor_upload_exposes_stream_ads_und_version() {
        const NS: &str = "c1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        stream_upload(&broker, NS).await;
        let (status, v) = ad_state_abruf(&broker, NS, true).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["streamAds"], serde_json::json!(["0", "2"]));
        let ver = v["streamVer"].as_array().unwrap();
        assert_eq!(ver.len(), 2, "streamVer parallel zu streamAds");
        for marke in ver {
            let m = marke.as_str().unwrap();
            assert!(
                !m.is_empty() && !m.contains('"'),
                "Marke ohne Anführungszeichen: {m}"
            );
        }
        assert_ne!(ver[0], ver[1], "verschiedene Bilder, verschiedene Marken");
        assert_eq!(v["ads"].as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn stream_ad_state_503_ohne_upload() {
        const NS: &str = "c2b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        // Host verbunden, aber noch nichts hochgeladen.
        let (status, v) = ad_state_abruf(&broker, NS, true).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(v["grund"], "keine_daten");
    }

    #[tokio::test]
    async fn stream_ad_state_503_nach_relay_neustart() {
        // Frischer Relay: Der Namespace ist unbekannt (Start-Karenz).
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (status, _) =
            ad_state_abruf(&broker, "c3b2c3d4-e5f6-7890-abcd-ef1234567890", true).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn stream_ad_state_503_wenn_host_weg() {
        const NS: &str = "c4b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        stream_upload(&broker, NS).await;
        host_weg_seit(&broker, NS, HOST_KARENZ_MS + 1).await;
        let (status, v) = ad_state_abruf(&broker, NS, true).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(v["grund"], "host_weg");
    }

    #[tokio::test]
    async fn stream_ad_state_503_wenn_bilder_freigegeben_ohne_host() {
        const NS: &str = "c5b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        stream_upload(&broker, NS).await;
        // Noch in der Karenz, aber das Budget hat die Bilder freigegeben.
        host_weg_seit(&broker, NS, 1_000).await;
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut(NS)
                .unwrap()
                .monitor
                .as_mut()
                .unwrap()
                .ads
                .clear();
        }
        let (status, v) = ad_state_abruf(&broker, NS, true).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(v["grund"], "keine_daten");
    }

    #[tokio::test]
    async fn ad_state_ohne_zweck_bleibt_200_leer() {
        // Werbe-Seite und Sponsor-Leiste merken nichts vom Stream-Verhalten.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (status, v) =
            ad_state_abruf(&broker, "c6b2c3d4-e5f6-7890-abcd-ef1234567890", false).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["ads"], serde_json::json!([]));
        assert_eq!(v["streamAds"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn monitor_upload_exposes_bar_ads_and_logo() {
        use base64::Engine;
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        const NS2: &str = "b1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let b64 = |s: &[u8]| base64::engine::general_purpose::STANDARD.encode(s);
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;

        let upload = relay_proto::MonitorUpload {
            config: relay_proto::MonitorConfig::default(),
            tournament_name: "Test-Cup".into(),
            ads: vec![
                // Index 0 in der Leiste, Index 1 nur Vollbild-Rotation.
                relay_proto::AdUpload {
                    content_type: "image/png".into(),
                    data: b64(b"bar-bild"),
                    in_bar: true,
                    in_stream: false,
                    style: relay_proto::AdStyleWire::default(),
                },
                relay_proto::AdUpload {
                    content_type: "image/jpeg".into(),
                    data: b64(b"voll-bild"),
                    in_bar: false,
                    in_stream: false,
                    style: relay_proto::AdStyleWire::default(),
                },
            ],
            call_timer: relay_proto::CallTimerView::default(),
            logo: Some(relay_proto::LogoUpload {
                content_type: "image/png".into(),
                data: b64(b"logo-bytes"),
            }),
        };
        let resp = monitor_upload(State(broker.clone()), Path(NS.into()), axum::Json(upload))
            .await
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);

        // /{ns}/info/ad/state: nur der in_bar-Index, hasLogo true.
        let state = ad_bar_state(
            State(broker.clone()),
            Path(NS.into()),
            Query(ZweckQuery::default()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(state.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(state.into_body(), 4096).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["barAds"], serde_json::json!(["0"]));
        // `ads` = volle Rotationsliste (beide Indizes), für ad.html im Cloud.
        assert_eq!(json["ads"], serde_json::json!(["0", "1"]));
        assert_eq!(json["hasLogo"], serde_json::json!(true));

        // /{ns}/info/logo: liefert die Logo-Bytes.
        let logo = tournament_logo(
            State(broker.clone()),
            Path(NS.into()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(logo.status(), StatusCode::OK);
        let logo_marke = logo
            .headers()
            .get(header::ETAG)
            .expect("Das Logo braucht eine Marke")
            .to_str()
            .unwrap()
            .to_string();
        let logo_bytes = axum::body::to_bytes(logo.into_body(), 4096).await.unwrap();
        assert_eq!(&logo_bytes[..], b"logo-bytes");

        // Zweiter Abruf mit derselben Marke → nur Bestätigung, keine Bytes.
        let logo_wieder = tournament_logo(
            State(broker.clone()),
            Path(NS.into()),
            if_none_match(&logo_marke),
        )
        .await
        .into_response();
        assert_eq!(logo_wieder.status(), StatusCode::NOT_MODIFIED);

        // Unbekannter Namespace ohne Logo → 404 (sauberer onerror-Rückfall).
        let miss = tournament_logo(
            State(broker.clone()),
            Path(NS2.into()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(miss.status(), StatusCode::NOT_FOUND);
    }

    fn if_none_match(marke: &str) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::IF_NONE_MATCH, marke.parse().unwrap());
        headers
    }

    #[tokio::test]
    async fn ein_unveraendertes_werbebild_wird_ueber_die_cloud_nur_bestaetigt() {
        // Über die Internetleitung wiegt das schwerer als im LAN: Die
        // Anzeigen wechseln ihr Bild im Sekundentakt, und ohne Marke kam
        // jedes Mal das ganze Bild neu.
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let b64 = |s: &[u8]| base64::engine::general_purpose::STANDARD.encode(s);
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;

        let hochladen = |daten: &'static [u8]| {
            let broker = broker.clone();
            async move {
                let upload = relay_proto::MonitorUpload {
                    config: relay_proto::MonitorConfig::default(),
                    tournament_name: "Test-Cup".into(),
                    ads: vec![relay_proto::AdUpload {
                        content_type: "image/png".into(),
                        data: b64(daten),
                        in_bar: false,
                        in_stream: false,
                        style: relay_proto::AdStyleWire::default(),
                    }],
                    call_timer: relay_proto::CallTimerView::default(),
                    logo: None,
                };
                monitor_upload(State(broker), Path(NS.into()), axum::Json(upload)).await;
            }
        };
        hochladen(b"bild-eins").await;

        let erst = ad_image(
            State(broker.clone()),
            Path((NS.into(), "0".into())),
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
            State(broker.clone()),
            Path((NS.into(), "0".into())),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(zweit.status(), StatusCode::NOT_MODIFIED);

        // Ein neues Bild unter demselben Index muss die Marke wechseln —
        // sonst bliebe der alte Sponsor auf allen Anzeigen stehen.
        hochladen(b"bild-zwei, ein anderes").await;
        let danach = ad_image(
            State(broker),
            Path((NS.into(), "0".into())),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(danach.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn derselbe_upload_behaelt_seine_marke() {
        // Der Host lädt sein Monitor-Bündel bei jedem Verbindungsaufbau neu
        // hoch. Wären die Marken an den Upload gebunden statt an den Inhalt,
        // entwertete jeder WLAN-Wackler sämtliche Bild-Caches.
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let b64 = |s: &[u8]| base64::engine::general_purpose::STANDARD.encode(s);
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;

        let upload = || relay_proto::MonitorUpload {
            config: relay_proto::MonitorConfig::default(),
            tournament_name: "Test-Cup".into(),
            ads: vec![relay_proto::AdUpload {
                content_type: "image/png".into(),
                data: b64(b"unveraendertes-bild"),
                in_bar: false,
                in_stream: false,
                style: relay_proto::AdStyleWire::default(),
            }],
            call_timer: relay_proto::CallTimerView::default(),
            logo: None,
        };
        monitor_upload(State(broker.clone()), Path(NS.into()), axum::Json(upload())).await;
        let erst = ad_image(
            State(broker.clone()),
            Path((NS.into(), "0".into())),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let marke = erst
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        monitor_upload(State(broker.clone()), Path(NS.into()), axum::Json(upload())).await;
        let danach = ad_image(
            State(broker),
            Path((NS.into(), "0".into())),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(danach.status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn cloud_monitor_redirects_non_court_targets() {
        // Regression: Cloud-Monitore mit einem Info-/Werbe-Ziel bekamen früher
        // keinen Redirect (nur CourtID reiste) → blieben „unzugewiesen" (Logo).
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;

        let mut targets = std::collections::HashMap::new();
        targets.insert(
            "pi-prep".to_string(),
            relay_proto::MonitorTarget::InfoPreparation,
        );
        targets.insert("pi-court".to_string(), relay_proto::MonitorTarget::court(5));
        // Werbung (Rotation) wird ebenfalls serviert → leitet um.
        targets.insert("pi-ad".to_string(), relay_proto::MonitorTarget::AdRotation);
        // Court-Übersicht wird jetzt ebenfalls serviert → leitet um.
        targets.insert(
            "pi-overview".to_string(),
            relay_proto::MonitorTarget::InfoOverview { hall: None },
        );
        // Siegerehrung: (noch) nicht servierte Sicht → darf NICHT umleiten (sonst
        // 404-Sackgasse) → bleibt „unzugewiesen", pollt weiter, heilt sich.
        targets.insert(
            "pi-winners".to_string(),
            relay_proto::MonitorTarget::InfoWinners { rank: None },
        );
        // Spielfolge (nur LAN): Upload muss angenommen werden, das Gerät
        // bleibt im Cloud aber „unzugewiesen" (Spec spielfolge-anzeige).
        targets.insert(
            "pi-spielfolge".to_string(),
            relay_proto::MonitorTarget::InfoSpielfolge {
                hall: None,
                anordnung: Some("liste".into()),
                anzahl: Some(19),
            },
        );
        // Zähltafel (ADR 0055): voller Feld-Stand + Umleitung auf die Tafel.
        targets.insert(
            "pi-tafel".to_string(),
            relay_proto::MonitorTarget::court_tafel(5),
        );
        targets.insert(
            "pi-kombi".to_string(),
            relay_proto::MonitorTarget::CourtCombo {
                court_ids: vec![5, 7],
            },
        );
        let control = relay_proto::MonitorControl {
            assignments: std::collections::HashMap::new(),
            targets,
            ..Default::default()
        };
        let up =
            monitor_control_upload(State(broker.clone()), Path(NS.into()), axum::Json(control))
                .await
                .into_response();
        assert_eq!(up.status(), StatusCode::OK);

        // Info-Ziel → Redirect gesetzt, nicht mehr „unassigned".
        let read_state = |dev: &str| {
            let b = broker.clone();
            let d = dev.to_string();
            async move {
                let r = monitor_device_state(
                    State(b),
                    Path(NS.into()),
                    axum::extract::Query(DeviceQuery { device: d }),
                    axum::http::HeaderMap::new(),
                )
                .await
                .into_response();
                let bytes = axum::body::to_bytes(r.into_body(), 8192).await.unwrap();
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()
            }
        };
        let prep = read_state("pi-prep").await;
        assert_eq!(prep["redirectTo"], serde_json::json!("/info/preparation"));
        assert_eq!(prep["unassigned"], serde_json::json!(false));

        // Werbe-Rotation → Redirect auf die Werbe-Seite.
        let ad = read_state("pi-ad").await;
        assert_eq!(
            ad["redirectTo"],
            serde_json::json!("/info/ad?mode=rotation")
        );
        assert_eq!(ad["unassigned"], serde_json::json!(false));

        // Court-Ziel → kein Redirect, courtId gesetzt.
        let court = read_state("pi-court").await;
        assert_eq!(court["courtId"], serde_json::json!(5));
        assert!(court["redirectTo"].is_null());

        // Court-Übersicht → Redirect auf die Übersichts-Seite.
        let ov = read_state("pi-overview").await;
        assert_eq!(ov["redirectTo"], serde_json::json!("/info/overview"));
        assert_eq!(ov["unassigned"], serde_json::json!(false));

        // Noch nicht serviertes Ziel (Siegerehrung) → KEIN Redirect, unassigned
        // (Selbstheilung), statt 404-Sackgasse.
        let win = read_state("pi-winners").await;
        assert!(win["redirectTo"].is_null());
        assert_eq!(win["unassigned"], serde_json::json!(true));

        let sf = read_state("pi-spielfolge").await;
        assert!(sf["redirectTo"].is_null());
        assert_eq!(sf["unassigned"], serde_json::json!(true));

        // Kombi → unter `/info/`, damit die Slave-Brücke sie durchreicht.
        let kombi = read_state("pi-kombi").await;
        assert_eq!(
            kombi["redirectTo"],
            serde_json::json!("/info/combo?courts=5,7")
        );
        assert_eq!(kombi["unassigned"], serde_json::json!(false));

        let tafel = read_state("pi-tafel").await;
        assert_eq!(tafel["redirectTo"], serde_json::json!("/court/5/tafel"));
        assert_eq!(tafel["courtId"], serde_json::json!(5));
        assert_eq!(tafel["unassigned"], serde_json::json!(false));
    }

    // ── ETag/304-Pfad des Monitor-States (Etappe ETag, U5/U6/U-seq/U10/U-seen/U-det) ──

    /// Broker mit Host, Court 101, Match, Monitor-Bundle und Ziel-Zuweisung für
    /// ein Gerät auf Court 101 — Grundlage der ETag-Tests.
    async fn broker_mit_monitor_ziel(ns: &str, device: &str) -> Broker {
        let (broker, _host, _rx) = broker_mit_uebersicht(ns).await;
        let mut control = relay_proto::MonitorControl::default();
        control
            .targets
            .insert(device.to_string(), relay_proto::MonitorTarget::court(101));
        let up =
            monitor_control_upload(State(broker.clone()), Path(ns.into()), axum::Json(control))
                .await
                .into_response();
        assert_eq!(up.status(), StatusCode::OK);
        broker
    }

    /// Ruft den Monitor-State-Handler; gibt Status, ETag und Body zurück.
    /// Leerer Body (304) liefert `Value::Null`.
    async fn hole_monitor(
        broker: &Broker,
        ns: &str,
        device: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Option<String>, serde_json::Value) {
        let mut hm = axum::http::HeaderMap::new();
        for (k, v) in headers {
            let name = axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap();
            let value = axum::http::HeaderValue::from_str(v).unwrap();
            hm.insert(name, value);
        }
        let r = monitor_device_state(
            State(broker.clone()),
            Path(ns.into()),
            axum::extract::Query(DeviceQuery {
                device: device.into(),
            }),
            hm,
        )
        .await;
        let etag = r
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let status = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), 8192).await.unwrap();
        let body = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or(serde_json::Value::Null)
        };
        (status, etag, body)
    }

    #[tokio::test]
    async fn monitor_etag_zwei_abrufe_ohne_aenderung_geben_gleiche_marke_und_304() {
        // U5: Der Kern der Ersparnis. Zwei Abrufe ohne State-Änderung liefern
        // dieselbe Marke — trotz neuem `serverNowMs` je Aufruf (ausgeschlossen)
        // — und ein `If-None-Match` mit der bekannten Marke gibt 304.
        const NS: &str = "c0000000-0000-0000-0000-000000000005";
        let broker = broker_mit_monitor_ziel(NS, "pi-court").await;
        let (s1, e1, _) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        assert_eq!(s1, StatusCode::OK);
        let e1 = e1.expect("200-Antwort trägt ETag");
        let (s2, e2, _) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        assert_eq!(s2, StatusCode::OK);
        assert_eq!(
            e2.as_deref(),
            Some(e1.as_str()),
            "gleicher Inhalt → gleiche Marke"
        );
        let (s3, e3, body) =
            hole_monitor(&broker, NS, "pi-court", &[("If-None-Match", e1.as_str())]).await;
        assert_eq!(s3, StatusCode::NOT_MODIFIED, "bekannte Marke → 304");
        assert_eq!(e3.as_deref(), Some(e1.as_str()), "304 trägt dieselbe Marke");
        assert_eq!(body, serde_json::Value::Null, "304 hat keinen Body");
    }

    #[tokio::test]
    async fn monitor_etag_anstehender_befehl_aendert_die_marke() {
        // U6: command steht bewusst IM Hash — ein neuer Fernbefehl muss die
        // Marke wechseln, sonst käme er nie am Gerät an.
        const NS: &str = "c0000000-0000-0000-0000-000000000006";
        let broker = broker_mit_monitor_ziel(NS, "pi-court").await;
        let (_, e1, _) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        let e1 = e1.unwrap();
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut(NS).unwrap().monitor_control.commands.insert(
                "pi-court".into(),
                relay_proto::MonitorCommand {
                    id: 1,
                    kind: relay_proto::MonitorCommandKind::Reload,
                },
            );
        }
        let (s2, e2, _) =
            hole_monitor(&broker, NS, "pi-court", &[("If-None-Match", e1.as_str())]).await;
        assert_eq!(
            s2,
            StatusCode::OK,
            "neuer Befehl → neue Marke → 200 trotz If-None-Match"
        );
        assert_ne!(e2.as_deref(), Some(e1.as_str()), "Befehl ändert die Marke");
    }

    #[tokio::test]
    async fn monitor_etag_seq_bump_ohne_inhalt_aendert_die_marke_nicht() {
        // U-seq (C1-Guard): Die Marke kennt `seq` nicht. Ein folgenloser
        // Nudge (notify_monitor erhöht monitor_seq, ohne dass sich Inhalt
        // ändert — der Host spiegelt seinen Zustand periodisch, :4415) darf
        // keinen 200 erzwingen.
        const NS: &str = "c0000000-0000-0000-0000-000000000007";
        let broker = broker_mit_monitor_ziel(NS, "pi-court").await;
        let (_, e1, _) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        let e1 = e1.unwrap();
        {
            let mut map = broker.namespaces.lock().await;
            notify_monitor(map.get_mut(NS).unwrap(), 101);
        }
        let (s2, e2, body) =
            hole_monitor(&broker, NS, "pi-court", &[("If-None-Match", e1.as_str())]).await;
        assert_eq!(
            s2,
            StatusCode::NOT_MODIFIED,
            "seq-Bump ohne Inhaltsänderung → 304"
        );
        assert_eq!(e2.as_deref(), Some(e1.as_str()));
        assert_eq!(body, serde_json::Value::Null);
        // Die frische `seq` steht trotzdem im 200-Body (Transportzähler für
        // die Anzeige) — nur die Marke ignoriert sie.
        let (_, _, body_200) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        assert!(
            body_200["seq"].as_u64().unwrap_or(0) > 0,
            "seq ist im 200-Body sichtbar"
        );
    }

    #[tokio::test]
    async fn monitor_etag_ohne_host_liefert_marke_und_304() {
        // U10: Der Host-down-Early-Return durchläuft DENSELBEN ETag/304-Punkt.
        // Seit PR 7 der Spec relay-haerten ist das die Kopplungs-Seite mit
        // dem Hinweis `hostOffline` (der Relay kennt ohne Namespace keine
        // Zuweisung) — nach der Start-Karenz.
        const NS: &str = "c0000000-0000-0000-0000-000000000010";
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        broker.start_ms = 0;
        let (s1, e1, body) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        assert_eq!(s1, StatusCode::OK);
        let e1 = e1.expect("Host-down-Antwort trägt ETag");
        assert_eq!(body["courtId"], serde_json::json!(0));
        assert_eq!(body["unassigned"], serde_json::json!(true));
        assert_eq!(body["hostOffline"], serde_json::json!(true));
        let (s2, e2, _) =
            hole_monitor(&broker, NS, "pi-court", &[("If-None-Match", e1.as_str())]).await;
        assert_eq!(
            s2,
            StatusCode::NOT_MODIFIED,
            "Host-down-Pfad antwortet auf If-None-Match mit 304"
        );
        assert_eq!(e2.as_deref(), Some(e1.as_str()));
    }

    #[tokio::test]
    async fn monitor_etag_304_aktualisiert_das_lebenszeichen() {
        // U-seen: `monitor_seen.insert` läuft VOR dem 304-Check — ein
        // cachetreuer Monitor (nur noch 304) muss im
        // MONITOR_ONLINE_WINDOW_MS-Fenster sichtbar bleiben, sonst gilt er
        // offline und sein Feld wird fremdvergeben.
        const NS: &str = "c0000000-0000-0000-0000-000000000011";
        let broker = broker_mit_monitor_ziel(NS, "pi-court").await;
        let (_, e1, _) = hole_monitor(&broker, NS, "pi-court", &[]).await;
        let e1 = e1.unwrap();
        {
            let map = broker.namespaces.lock().await;
            assert!(
                map.get(NS).unwrap().monitor_seen.contains_key("pi-court"),
                "erster Abruf registriert das Gerät"
            );
        }
        let (s2, _, _) =
            hole_monitor(&broker, NS, "pi-court", &[("If-None-Match", e1.as_str())]).await;
        assert_eq!(s2, StatusCode::NOT_MODIFIED);
        {
            let map = broker.namespaces.lock().await;
            let nachher = map.get(NS).unwrap().monitor_seen["pi-court"];
            assert!(
                now_ms().saturating_sub(nachher) < relay_proto::MONITOR_ONLINE_WINDOW_MS,
                "304-Zweig hält das Lebenszeichen frisch (letzter Eintrag vor {nachher}, jetzt {})",
                now_ms()
            );
        }
    }

    #[tokio::test]
    async fn monitor_marke_ist_deterministisch_ueber_aufrufe() {
        // U-det: DefaultHasher::new() hat einen FESTEN Seed (anders als die
        // Zufalls-Streuung der HashMap-Defaults) — gleicher Inhalt ergibt also
        // auch über einen Prozess-Neustart hinweg dieselbe Marke. Der Zustand
        // unterscheidet sich nur in `server_now_ms` (je Aufruf neu) — und genau
        // das Feld darf die Marke NICHT ändern.
        let a = empty_monitor_state(0, String::new());
        let mut b = empty_monitor_state(0, String::new());
        b.server_now_ms = a.server_now_ms.saturating_add(1);
        assert_eq!(
            monitor_state_marke(&a),
            monitor_state_marke(&b),
            "server_now_ms ist aus der Marke ausgenommen"
        );
        // Echter Inhalt ändert die Marke — sonst wäre 304 die Regel statt
        // Ausnahme und echte Änderungen gingen verloren.
        let mut c = a.clone();
        c.court_label = "anders".to_string();
        assert_ne!(
            monitor_state_marke(&a),
            monitor_state_marke(&c),
            "Inhalt ändert die Marke"
        );
    }

    #[tokio::test]
    async fn cloud_overview_health_lists_courts_with_match_and_score() {
        // Die Cloud-Court-Übersicht (`overview.html`) pollt `/{ns}/health`; der
        // Relay baut daraus je Feld die Anzeige-Form aus dem, was der Host schon
        // pusht (Feldliste, Match, Satzstand, 1.-Aufruf-Zeit).
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![
                relay_proto::CourtBrief {
                    id: 101,
                    label: "1".into(),
                    hall: "Halle 1".into(),
                    hall_color: Some("#f59e0b".into()),
                },
                // Feld ohne Match → leere Anzeige, aber gelistet.
                relay_proto::CourtBrief {
                    id: 102,
                    label: "2".into(),
                    hall: "Halle 1".into(),
                    hall_color: None,
                },
            ];
            // Setzplatz nur an Seite A (Spec setzplaetze-anzeigen).
            ns.court_matches.insert(
                101,
                MatchBrief {
                    seed_a: Some("3/4".into()),
                    ..brief(7)
                },
            );
            ns.court_scores.insert(101, vec![SetAb { a: 21, b: 15 }]);
            ns.court_on_court_since.insert(101, 1000);
            // Ordnungszahl des Felds (Spec monitor-livestand-push, S4) — die
            // Cloud-Antwort muss sie unter demselben Schlüssel tragen wie die
            // LAN-Antwort, sonst könnte `overview.html` Push und Abruf im
            // Cloud-Betrieb nicht zueinander ordnen.
            ns.monitor_seq.insert(101, 1_787_000_000_042);
            ns.monitor = Some(MonitorBundle {
                // Schalter gesetzt (Spec monitor-livestand-push, S6): Die
                // Cloud-Übersicht muss ihn genauso erfahren wie die
                // LAN-Übersicht, sonst bliebe die Entlastung ausgerechnet
                // dort aus, wo die Anzeigen über fremde Netze hängen.
                config: MonitorConfig {
                    push_fallback_slow: true,
                    ..Default::default()
                },
                tournament_name: String::new(),
                ads: Vec::new(),
                call_timer: relay_proto::CallTimerView {
                    enabled: true,
                    second_call_minutes: 2.0,
                    third_call_minutes: 5.0,
                },
                logo: None,
            });
        }
        register_host(&broker, NS, &host).await;

        let resp = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 8192).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

        let courts = v["courts"].as_array().unwrap();
        assert_eq!(courts.len(), 2);
        // Feld mit Match: Kernfelder vollständig.
        let c0 = &courts[0];
        assert_eq!(c0["court_id"], serde_json::json!(101));
        assert_eq!(c0["court"], serde_json::json!("1"));
        assert_eq!(c0["location"], serde_json::json!("Halle 1"));
        // Hallen-Farbe (Spec hallen-farben): reist aus der Host-Feldliste
        // durch — gleicher Schlüssel wie die LAN-/health-Antwort.
        assert_eq!(c0["hall_color"], serde_json::json!("#f59e0b"));
        assert_eq!(c0["match_id"], serde_json::json!(7));
        assert_eq!(c0["team1"], serde_json::json!(["Anna"]));
        // Länderflaggen: Nationalitäten parallel zu den Namen (aus PlayerBrief).
        assert_eq!(c0["team1_nationalities"], serde_json::json!(["GER"]));
        // Setzplatz unter demselben Schlüssel wie die LAN-Antwort; die
        // ungesetzte Seite ist null (die Anzeige zeigt dann keine Marke).
        assert_eq!(c0["team1_seed"], serde_json::json!("3/4"));
        assert!(c0["team2_seed"].is_null());
        // Und im Monitor-Zustand des Court-Monitors.
        {
            let map = broker.namespaces.lock().await;
            let state = build_monitor_state(map.get(NS).unwrap(), 101);
            let mi = state.match_info.expect("Match am Feld");
            assert_eq!(mi.team1_seed.as_deref(), Some("3/4"));
            assert_eq!(mi.team2_seed, None);
        }
        assert_eq!(c0["sets"][0]["a"], serde_json::json!(21));
        assert_eq!(c0["on_court_since_ms"], serde_json::json!(1000));
        // Die Ordnungszahl steht NEBEN der Feld-Liste, nicht darin (Spec
        // monitor-livestand-push, S4): In der LAN-Antwort hängt die Marke an
        // der Liste, und steigende Zahlen darin machten die Bestätigung ohne
        // Nutzdaten wirkungslos. Beide Betriebsarten liefern dieselbe Form.
        assert!(c0.get("seq").is_none(), "nicht im Feld-Objekt");
        assert_eq!(v["seqs"]["101"], serde_json::json!(1_787_000_000_042u64));
        assert!(
            v["seqs"].get("102").is_none(),
            "nie geweckt = kein Eintrag; die Anzeige liest das als 0"
        );
        // Im Cloud (noch) nicht verfügbar → konservativ weggelassen.
        assert!(c0["serving_team"].is_null());
        assert_eq!(c0["injury"], serde_json::json!(false));
        // Feld ohne Match: gelistet, aber leer.
        let c1 = &courts[1];
        assert_eq!(c1["court_id"], serde_json::json!(102));
        assert_eq!(c1["match_id"], serde_json::json!(0));
        assert!(c1["on_court_since_ms"].is_null());
        assert!(
            c1["hall_color"].is_null(),
            "alter Host ohne Farbe → farblos"
        );
        // Aufruf-Timer in camelCase, wie die LAN-`/health` ihn liefert.
        assert_eq!(v["callTimer"]["enabled"], serde_json::json!(true));
        assert_eq!(v["callTimer"]["secondCallMinutes"], serde_json::json!(2.0));
        // Und im selben Umschlag der Fallback-Schalter (S6) — die
        // Cloud-Übersicht liest ihn an derselben Stelle wie die LAN-Übersicht.
        assert_eq!(
            v["callTimer"]["pushFallbackSlow"],
            serde_json::json!(true),
            "Schalter erreicht auch die Cloud-Übersicht"
        );

        // Unbekannter Namespace → 404, kein Datenleck.
        let miss = overview_health(
            State(broker.clone()),
            Path("nope".into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(miss.status(), StatusCode::NOT_FOUND);
    }

    /// Query ohne Feld-Auswahl (Spec monitor-livestand-push, S7).
    fn leer_query() -> Query<OverviewQuery> {
        Query(OverviewQuery { court: None })
    }

    /// Query mit Feld-Auswahl.
    fn feld_query(court: &str) -> Query<OverviewQuery> {
        Query(OverviewQuery {
            court: Some(court.to_string()),
        })
    }

    #[tokio::test]
    async fn cloud_health_mit_court_liefert_genau_ein_feld() {
        // Spec monitor-livestand-push, S7 — dieselbe Zusage wie im LAN,
        // damit ein Court-Monitor in beiden Betriebsarten gleich arbeitet.
        const NS: &str = "11111111-1111-1111-1111-111111111111";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![
                relay_proto::CourtBrief {
                    id: 101,
                    label: "1".into(),
                    hall: "Halle 1".into(),
                    hall_color: None,
                },
                relay_proto::CourtBrief {
                    id: 102,
                    label: "2".into(),
                    hall: "Halle 1".into(),
                    hall_color: None,
                },
            ];
            ns.monitor_seq.insert(101, 5);
            ns.monitor_seq.insert(102, 7);
        }
        register_host(&broker, NS, &host).await;

        let voll = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let v: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(voll.into_body(), 8192).await.unwrap())
                .unwrap();
        assert_eq!(v["courts"].as_array().unwrap().len(), 2);

        let schmal = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            feld_query("102"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(schmal.status(), StatusCode::OK);
        let s: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(schmal.into_body(), 8192)
                .await
                .unwrap(),
        )
        .unwrap();
        let felder = s["courts"].as_array().unwrap();
        assert_eq!(felder.len(), 1);
        assert_eq!(felder[0]["court_id"], serde_json::json!(102));
        // Inhaltlich identisch zum Eintrag in der vollen Antwort.
        let aus_voll = v["courts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["court_id"] == 102)
            .unwrap();
        assert_eq!(&felder[0], aus_voll);
        // Nur die eigene Ordnungszahl — die der Nachbarfelder geht den
        // Feld-Monitor nichts an.
        assert_eq!(s["seqs"]["102"], serde_json::json!(7));
        assert!(s["seqs"].get("101").is_none());
        // Umschlag unverändert.
        assert_eq!(s["callTimer"], v["callTimer"]);
    }

    #[tokio::test]
    async fn cloud_health_mit_unbrauchbarem_court_leakt_nichts() {
        // Am Relay ist `?court=` erstmals ein von außen gesteuerter Selektor
        // auf einer Route, die jeder mit der Namespace-UUID erreicht. Alles
        // Unbrauchbare muss deshalb dieselbe Antwort geben wie ein
        // unbekanntes Feld — sonst ließen sich Feldnummern durchprobieren.
        const NS: &str = "22222222-2222-2222-2222-222222222222";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "1".into(),
                hall: String::new(),
                hall_color: None,
            }];
            ns.monitor_seq.insert(101, 3);
        }
        register_host(&broker, NS, &host).await;

        for eingabe in ["999", "-5", "abc", "", "1e3"] {
            let r = overview_health(
                State(broker.clone()),
                Path(NS.into()),
                feld_query(eingabe),
                axum::http::HeaderMap::new(),
            )
            .await
            .into_response();
            assert_eq!(r.status(), StatusCode::OK, "Eingabe {eingabe}");
            let v: serde_json::Value =
                serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 8192).await.unwrap())
                    .unwrap();
            assert_eq!(v["courts"], serde_json::json!([]), "Eingabe {eingabe}");
            assert_eq!(v["seqs"], serde_json::json!({}), "Eingabe {eingabe}");
        }
    }

    #[tokio::test]
    async fn die_cloud_uebersicht_bestaetigt_unveraenderten_stand() {
        // Spec monitor-livestand-push, S8. Der Befund der Nachmessung vom
        // 19.08.2026: Im LAN sind 99 % der Antworten eine leere Bestätigung,
        // in der Cloud **null** — 0,61 gegen 0,01 MB/s bei identischem Bild.
        // S1 war ausdrücklich nur für den Turnier-PC spezifiziert, und im
        // Cloud-Betrieb (den viele Turniere wegen der Firmen-Firewalls
        // fahren) blieb die größte Einsparung der Reihe damit ungenutzt.
        const NS: &str = "66666666-6666-6666-6666-666666666666";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "1".into(),
                hall: String::new(),
                hall_color: None,
            }];
            ns.court_matches.insert(101, brief(7));
            ns.monitor_seq.insert(101, 4);
        }
        register_host(&broker, NS, &host).await;

        let erst = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(erst.status(), StatusCode::OK);
        let marke = erst
            .headers()
            .get(header::ETAG)
            .expect("Marke")
            .to_str()
            .unwrap()
            .to_string();

        // Unveränderter Stand → leere Bestätigung.
        let zweit = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(zweit.status(), StatusCode::NOT_MODIFIED);
        let leer = axum::body::to_bytes(zweit.into_body(), 8192).await.unwrap();
        assert!(leer.is_empty(), "die Bestätigung trägt keine Nutzdaten");

        // Geänderter Satzstand → wieder voller Rumpf, andere Marke.
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut(NS).unwrap();
            ns.court_scores.insert(101, vec![SetAb { a: 11, b: 3 }]);
            // Wie in Produktion: Ein neuer Satzstand kommt über
            // `forward_score`, und das stößt an — womit seit S9 auch die
            // Revision steigt und der Zwischenspeicher verfällt.
            notify_monitor(ns, 101);
        }
        let dritt = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(dritt.status(), StatusCode::OK, "neuer Stand kommt durch");
        assert_ne!(
            dritt.headers().get(header::ETAG).unwrap().to_str().unwrap(),
            marke
        );
    }

    #[tokio::test]
    async fn ein_anstoss_ohne_sichtbare_folge_laesst_die_marke_stehen() {
        // Die Marke hängt am **ausgelieferten Inhalt**, nicht an der
        // Ordnungszahl. Sonst wechselte sie bei jedem Anstoß — auch bei
        // einem ohne sichtbare Folge — und die Bestätigung wäre wirkungslos.
        // Dieselbe Überlegung wie im LAN, wo `seqs` bewusst neben der Liste
        // steht und nicht in die Marke eingeht.
        const NS: &str = "77777777-7777-7777-7777-777777777777";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "1".into(),
                hall: String::new(),
                hall_color: None,
            }];
            ns.monitor_seq.insert(101, 1);
        }
        register_host(&broker, NS, &host).await;

        let erst = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let marke = erst
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut(NS).unwrap().monitor_seq.insert(101, 99);
        }
        let zweit = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(
            zweit.status(),
            StatusCode::NOT_MODIFIED,
            "nur die Ordnungszahl bewegt sich — das ist kein neuer Inhalt"
        );
    }

    #[tokio::test]
    async fn der_schmale_abruf_hat_in_der_cloud_eine_eigene_marke() {
        // Sonst bekäme ein Feld-Monitor die Bestätigung auf die Marke der
        // ganzen Halle — und umgekehrt.
        const NS: &str = "88888888-8888-8888-8888-888888888888";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![
                relay_proto::CourtBrief {
                    id: 101,
                    label: "1".into(),
                    hall: String::new(),
                    hall_color: None,
                },
                relay_proto::CourtBrief {
                    id: 102,
                    label: "2".into(),
                    hall: String::new(),
                    hall_color: None,
                },
            ];
        }
        register_host(&broker, NS, &host).await;

        let voll = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let m_voll = voll
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let schmal = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            feld_query("101"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let m_schmal = schmal
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert_ne!(m_voll, m_schmal);

        // Und die eigene Marke bestätigt auch.
        let wieder = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            feld_query("101"),
            if_none_match(&m_schmal),
        )
        .await
        .into_response();
        assert_eq!(wieder.status(), StatusCode::NOT_MODIFIED);
    }

    // ── Antwortcache der Cloud-Übersicht (Spec monitor-livestand-push, S9) ──

    /// Namespace mit Host, zwei Feldern und einem Monitor-Datensatz.
    async fn broker_mit_uebersicht(ns: &str) -> (Broker, Tx, mpsc::Receiver<Message>) {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.entry(ns.into()).or_insert_with(Namespace::new);
            n.courts = vec![
                relay_proto::CourtBrief {
                    id: 101,
                    label: "1".into(),
                    hall: String::new(),
                    hall_color: None,
                },
                relay_proto::CourtBrief {
                    id: 102,
                    label: "2".into(),
                    hall: String::new(),
                    hall_color: None,
                },
            ];
            n.court_matches.insert(101, brief(7));
            n.monitor = Some(MonitorBundle {
                config: MonitorConfig::default(),
                tournament_name: String::new(),
                ads: Vec::new(),
                call_timer: relay_proto::CallTimerView {
                    enabled: true,
                    second_call_minutes: 2.0,
                    third_call_minutes: 5.0,
                },
                logo: None,
            });
        }
        register_host(&broker, ns, &host).await;
        (broker, host, host_rx)
    }

    async fn hole_kombi(broker: &Broker, ns: &str, courts: &str) -> serde_json::Value {
        let r = combo_state(
            State(broker.clone()),
            Path(ns.into()),
            Query(ComboQuery {
                courts: courts.into(),
                device: None,
            }),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(r.into_body(), 65536).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// Die Ausrichtung schickt der Turnier-PC je Gerät mit; ohne Angabe
    /// (alter Host, fremdes Gerät, kein `?device=`) bleibt sie offen.
    #[tokio::test]
    async fn kombi_ausrichtung_kommt_vom_turnier_pc() {
        let ns = test_ns();
        let (broker, _host, _rx) = broker_mit_uebersicht(&ns).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .monitor_control
            .combo_vertical
            .extend([("pi-1".to_string(), true), ("pi-2".to_string(), false)]);
        for (geraet, soll) in [
            (Some("pi-1"), serde_json::json!(true)),
            (Some("pi-2"), serde_json::json!(false)),
            (Some("pi-3"), serde_json::Value::Null),
            (None, serde_json::Value::Null),
        ] {
            let r = combo_state(
                State(broker.clone()),
                Path(ns.clone()),
                Query(ComboQuery {
                    courts: "101".into(),
                    device: geraet.map(str::to_string),
                }),
                axum::http::HeaderMap::new(),
            )
            .await;
            let b = axum::body::to_bytes(r.into_body(), 65536).await.unwrap();
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            assert_eq!(v["vertical"], soll, "{geraet:?}");
        }
    }

    fn monitor_body(device: &str) -> axum::Json<relay_proto::MonitorAuftragBody> {
        axum::Json(relay_proto::MonitorAuftragBody {
            device: device.into(),
            halle: String::new(),
            auftrag: relay_proto::MonitorAuftrag::Befehl {
                kind: relay_proto::MonitorCommandKind::Identify,
            },
        })
    }

    async fn auftrag_antwort(r: Response) -> (StatusCode, serde_json::Value) {
        let s = r.status();
        let b = axum::body::to_bytes(r.into_body(), 65536).await.unwrap();
        (s, serde_json::from_slice(&b).unwrap())
    }

    /// Ohne Zusage des Turnier-PCs und für Geräte, die sich hier nie gemeldet
    /// haben, geht nichts hinaus.
    #[tokio::test]
    async fn monitor_auftrag_lehnt_alten_host_und_fremde_geraete_ab() {
        let ns = test_ns();
        let (broker, _host, mut rx) = broker_mit_uebersicht(&ns).await;
        let ruf = |d: &'static str| {
            let (b, n) = (broker.clone(), ns.clone());
            async move {
                auftrag_antwort(monitor_auftrag(State(b), Path(n), monitor_body(d)).await).await
            }
        };
        let (code, v) = ruf("pi-1").await;
        assert_eq!(code, StatusCode::CONFLICT);
        assert!(v["error"].as_str().unwrap().contains("aktualisieren"));
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            n.monitor_control.fern_auftraege = true;
            n.monitor_seen.insert("pi-alt".into(), now_ms() - 60_000);
        }
        for geraet in ["pi-1", "pi-alt"] {
            let (code, v) = ruf(geraet).await;
            assert_eq!(code, StatusCode::CONFLICT);
            assert!(v["error"].as_str().unwrap().contains("meldet sich"));
        }
        while let Ok(m) = rx.try_recv() {
            assert!(!format!("{m:?}").contains("monitor_auftrag"));
        }
    }

    #[tokio::test]
    async fn monitor_auftrag_reicht_das_urteil_des_turnier_pcs_zurueck() {
        let ns = test_ns();
        let (broker, host, _rx) = broker_mit_uebersicht(&ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            n.monitor_control.fern_auftraege = true;
            n.monitor_seen.insert("pi-1".into(), now_ms());
        }
        for (ok, code) in [(true, StatusCode::OK), (false, StatusCode::CONFLICT)] {
            let lauf = tokio::spawn(monitor_auftrag_kasten(
                broker.clone(),
                ns.clone(),
                monitor_body("pi-1"),
            ));
            let req_id = loop {
                if let Some(id) = broker.namespaces.lock().await[&ns]
                    .monitor_auftrag_offen
                    .iter()
                    .next()
                    .copied()
                {
                    break id;
                }
                tokio::task::yield_now().await;
            };
            handle_host_frame(
                &broker,
                &ns,
                HostFrame::MonitorAuftragAck {
                    req_id,
                    ok,
                    error: (!ok).then(|| "andere Halle".to_string()),
                },
                &host,
            )
            .await;
            let (c, v) = auftrag_antwort(lauf.await.unwrap()).await;
            assert_eq!(c, code);
            assert_eq!(v["ok"], ok);
            let map = broker.namespaces.lock().await;
            assert!(map[&ns].monitor_auftrag_offen.is_empty() && map[&ns].pending.is_empty());
        }
    }

    /// Bricht der Slave-PC ab, während der Turnier-PC noch prüft, wird der
    /// Platz trotzdem frei.
    #[tokio::test(start_paused = true)]
    async fn abgebrochener_monitor_auftrag_gibt_seinen_platz_frei() {
        let ns = test_ns();
        let (broker, _host, _rx) = broker_mit_uebersicht(&ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            n.monitor_control.fern_auftraege = true;
            n.monitor_seen.insert("pi-1".into(), now_ms());
        }
        let body = relay_proto::MonitorAuftragBody {
            device: "pi-1".into(),
            halle: "Halle 2".into(),
            auftrag: relay_proto::MonitorAuftrag::Befehl {
                kind: relay_proto::MonitorCommandKind::Reload,
            },
        };
        let anfrage = tokio::spawn(monitor_auftrag(
            State(broker.clone()),
            Path(ns.clone()),
            Json(body),
        ));
        while broker.namespaces.lock().await[&ns]
            .monitor_auftrag_offen
            .is_empty()
        {
            tokio::task::yield_now().await;
        }
        tokio::task::yield_now().await;
        anfrage.abort();
        tokio::time::sleep(RESULT_TIMEOUT + Duration::from_secs(1)).await;
        let map = broker.namespaces.lock().await;
        assert!(map[&ns].monitor_auftrag_offen.is_empty() && map[&ns].pending.is_empty());
    }

    async fn monitor_auftrag_kasten(
        b: Broker,
        ns: String,
        body: axum::Json<relay_proto::MonitorAuftragBody>,
    ) -> Response {
        monitor_auftrag(State(b), Path(ns), body).await
    }

    #[test]
    fn kombi_ausrichtung_folgt_dem_turnier_pc_und_faellt_nur_bei_altem_auf_die_liste() {
        let liste = "pi-1\r\n pi-2 \n\n";
        let mut c = relay_proto::MonitorControl::default();
        assert_eq!(kombi_ausrichtung(&c, Some("pi-2"), liste), Some(true));
        assert_eq!(kombi_ausrichtung(&c, Some("pi-"), liste), None);
        assert_eq!(kombi_ausrichtung(&c, Some(""), liste), None);
        assert_eq!(kombi_ausrichtung(&c, None, liste), None);
        // Neuer Turnier-PC: nur sein Wort zählt.
        c.fern_auftraege = true;
        c.combo_vertical.insert("pi-1".into(), false);
        assert_eq!(kombi_ausrichtung(&c, Some("pi-1"), liste), Some(false));
        assert_eq!(kombi_ausrichtung(&c, Some("pi-2"), liste), None);
    }

    #[tokio::test]
    async fn kombi_liefert_felder_in_reihenfolge_mit_stand_aufschlag_und_pause() {
        let ns = test_ns();
        let (broker, _host, _rx) = broker_mit_uebersicht(&ns).await;
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            n.court_scores
                .insert(101, vec![relay_proto::SetAb { a: 21, b: 18 }]);
            n.court_state.insert(
                101,
                r#"{"serving":{"team":"b","index":1},"pause":{"kind":"game","endsAt":17}}"#.into(),
            );
        }
        // Reihenfolge der Adresse, Doppelte und Unbekannte fallen weg.
        let v = hole_kombi(&broker, &ns, "102,101,102,999").await;
        let felder = v["courts"].as_array().unwrap();
        assert_eq!(felder.len(), 2);
        assert_eq!(felder[0]["court_id"], 102);
        assert_eq!(felder[0]["match_id"], 0, "freies Feld");
        assert_eq!(felder[1]["court"], "1");
        assert_eq!(felder[1]["match_id"], 7);
        assert!(!felder[1]["team1"].as_array().unwrap().is_empty());
        assert_eq!(felder[1]["sets"][0]["a"], 21);
        assert_eq!(felder[1]["serving_team"], 2);
        assert_eq!(felder[1]["serving_player"], 1);
        assert_eq!(felder[1]["pause"]["kind"], "game");
        assert!(v["vertical"].is_null());
        assert!(v["serverNowMs"].as_u64().unwrap() > 0);

        let leer = hole_kombi(&broker, &ns, "abc").await;
        assert_eq!(leer["courts"].as_array().unwrap().len(), 0);
    }

    /// Wie oft die Übersicht seit Beginn gebaut wurde.
    async fn bauten(broker: &Broker, ns: &str) -> u64 {
        broker
            .namespaces
            .lock()
            .await
            .get(ns)
            .map(|n| n.overview_builds)
            .unwrap_or(0)
    }

    async fn hole(broker: &Broker, ns: &str) -> serde_json::Value {
        let r = overview_health(
            State(broker.clone()),
            Path(ns.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let bytes = axum::body::to_bytes(r.into_body(), 65536).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn zwei_abrufe_ohne_aenderung_bauen_die_uebersicht_nur_einmal() {
        // Der Kern von S9. Bis dahin sparte die Bestätigung aus S8 nur Bytes:
        // Der Projektionsbau lief auch für sie — samt des globalen Schlosses
        // über ALLE Namespaces. Wer eine Namespace-UUID kannte, konnte mit
        // wenigen Byte je Anfrage die Rechenzeit des Relays binden und traf
        // damit jedes andere Turnier auf derselben Instanz mit
        // (Sicherheits-Review 19.08.2026).
        const NS: &str = "c0000000-0000-0000-0000-000000000001";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;

        let erst = hole(&broker, NS).await;
        assert_eq!(bauten(&broker, NS).await, 1, "der erste Abruf baut");
        let zweit = hole(&broker, NS).await;
        assert_eq!(
            bauten(&broker, NS).await,
            1,
            "der zweite bedient sich am Zwischenspeicher"
        );

        // Der Zwischenspeicher ist Beschleuniger, nicht Wahrheit: Was er
        // ausliefert, muss dasselbe sein wie der Direktbau. (`serverNowMs`
        // steht im Umschlag und ist naturgemäß neu.)
        assert_eq!(erst["courts"], zweit["courts"]);
        assert_eq!(erst["seqs"], zweit["seqs"]);
        assert_eq!(erst["callTimer"], zweit["callTimer"]);
    }

    #[tokio::test]
    async fn ein_anstoss_macht_den_zwischenspeicher_ungueltig() {
        const NS: &str = "c0000000-0000-0000-0000-000000000002";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let _ = hole(&broker, NS).await;

        {
            let mut map = broker.namespaces.lock().await;
            notify_monitor(map.get_mut(NS).unwrap(), 101);
        }
        let _ = hole(&broker, NS).await;
        assert_eq!(bauten(&broker, NS).await, 2, "nach einem Anstoß neu bauen");
    }

    #[tokio::test]
    async fn eine_neue_feldliste_macht_den_zwischenspeicher_ungueltig() {
        // Die Feldliste kommt über `HostFrame::Courts` und stößt NICHT an —
        // ohne eigene Meldung bliebe eine umbenannte oder neu geordnete Halle
        // bis zur Hart-Frist stehen.
        const NS: &str = "c0000000-0000-0000-0000-000000000003";
        let (broker, host, _rx) = broker_mit_uebersicht(NS).await;
        let _ = hole(&broker, NS).await;

        // Über den ECHTEN Weg, nicht mit einem Handstempel: Sonst bliebe die
        // Suite grün, wenn jemand die Meldung im `Courts`-Arm entfernt — und
        // genau das ist die Regression, gegen die S9 absichern muss
        // (Review-Fund 20.08.2026).
        handle_host_frame(
            &broker,
            NS,
            HostFrame::Courts {
                courts: vec![
                    relay_proto::CourtBrief {
                        id: 101,
                        label: "Feld 1 neu".into(),
                        hall: String::new(),
                        hall_color: None,
                    },
                    relay_proto::CourtBrief {
                        id: 102,
                        label: "2".into(),
                        hall: String::new(),
                        hall_color: None,
                    },
                ],
                azure_tts: None,
                reconnect_legacy_rev: false,
            },
            &host,
        )
        .await;
        let neu = hole(&broker, NS).await;
        assert_eq!(bauten(&broker, NS).await, 2);
        assert_eq!(neu["courts"][0]["court"], serde_json::json!("Feld 1 neu"));
    }

    #[tokio::test]
    async fn ein_neuer_monitor_datensatz_macht_den_zwischenspeicher_ungueltig() {
        // Der Aufruf-Timer und der S6-Schalter reisen im selben Umschlag mit
        // und gehen in die Marke ein. Der Host lädt sie über eine eigene
        // Route hoch, ganz ohne Anstoß.
        const NS: &str = "c0000000-0000-0000-0000-000000000004";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let _ = hole(&broker, NS).await;

        // Über den ECHTEN Weg (`monitor_upload`), damit die Suite rot wird,
        // wenn jemand die Meldung dort entfernt (Review-Fund 20.08.2026).
        let upload = relay_proto::MonitorUpload {
            config: MonitorConfig::default(),
            tournament_name: String::new(),
            ads: Vec::new(),
            call_timer: relay_proto::CallTimerView {
                enabled: true,
                second_call_minutes: 9.0,
                third_call_minutes: 5.0,
            },
            logo: None,
        };
        let resp = monitor_upload(State(broker.clone()), Path(NS.into()), axum::Json(upload))
            .await
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);

        let neu = hole(&broker, NS).await;
        assert_eq!(bauten(&broker, NS).await, 2);
        assert_eq!(
            neu["callTimer"]["secondCallMinutes"],
            serde_json::json!(9.0)
        );
    }

    #[test]
    fn abgelegt_wird_nur_der_stand_der_noch_gilt() {
        // Der schwerste Fund dieser Etappe, jetzt an der Entscheidung selbst
        // festgenagelt. Der erste Wächter-Test dazu prüfte in Wahrheit nichts:
        // Er stieß NACH dem Abruf an und war deshalb auch gegen die kaputte
        // Fassung grün — nachgemessen im Review vom 20.08.2026. Das Fenster
        // zwischen Bau und Ablage lässt sich ohne Nebenläufigkeit nicht
        // nachstellen, also wird die Regel selbst geprüft.
        assert!(darf_ablegen(Some(4), 4), "Revision stand still → ablegen");
        assert!(
            !darf_ablegen(Some(4), 5),
            "ein Anstoß im Fenster → NICHT ablegen, sonst hält der Eintrag \
             einen Vor-Punkt-Stand unter der neuen Revision fest"
        );
        assert!(
            !darf_ablegen(None, 0),
            "beim Bau gab es den Namespace nicht → die leere Projektion darf \
             nicht unter einer frischen Revision festgenagelt werden"
        );
        assert!(
            !darf_ablegen(None, 7),
            "dasselbe bei fortgeschrittener Revision"
        );
    }

    #[tokio::test]
    async fn ein_anstoss_zwischen_bau_und_ablage_verhindert_die_ablage() {
        // Die Invariante hinter dem schwersten Fund dieser Etappe: Der
        // abgelegte Eintrag trägt die Revision, aus der er GEBAUT wurde — nicht
        // die, die beim Ablegen gerade gilt.
        //
        // Zwischen Bau und Ablage ist das Schloss frei. Trifft dort ein
        // gezählter Punkt ein, stempelte die alte Fassung den Vor-Punkt-Stand
        // unter die neue Revision; die vom Anstoß geweckten Anzeigen holten
        // genau ihn und bekamen wegen der inhaltsgleichen Marke sogar „nichts
        // Neues". Der Punkt fehlte dann bis zum nächsten Anstoß.
        //
        // Nachgestellt wird das Fenster durch einen Anstoß NACH dem Abruf: Der
        // Eintrag aus dem Abruf darf danach nicht mehr gelten.
        const NS: &str = "c0000000-0000-0000-0000-000000000007";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let _ = hole(&broker, NS).await;

        let (rev_danach, cache_rev) = {
            let map = broker.namespaces.lock().await;
            let n = map.get(NS).unwrap();
            (n.overview_rev, n.overview_cache.as_ref().map(|c| c.rev))
        };
        assert_eq!(
            cache_rev,
            Some(rev_danach),
            "der frische Eintrag trägt die Revision, aus der er gebaut wurde"
        );

        // Jetzt der Anstoß — der Eintrag muss dadurch verfallen.
        {
            let mut map = broker.namespaces.lock().await;
            notify_monitor(map.get_mut(NS).unwrap(), 101);
        }
        {
            let map = broker.namespaces.lock().await;
            let n = map.get(NS).unwrap();
            assert_ne!(
                n.overview_cache.as_ref().map(|c| c.rev),
                Some(n.overview_rev),
                "nach dem Anstoß passt der Eintrag nicht mehr zur Revision"
            );
        }
        let _ = hole(&broker, NS).await;
        assert_eq!(bauten(&broker, NS).await, 2);
    }

    #[tokio::test]
    async fn ein_unveraenderter_satzstand_stoesst_nicht_an() {
        // Ein Tablet, das denselben Stand erneut meldet — nach einem
        // Reconnect, oder weil es seinen Zustand periodisch spiegelt —, weckte
        // sonst alle Anzeigen der Halle und verwarf ihren Zwischenspeicher,
        // ohne dass sich ein Zeichen geändert hätte. Damit ließe sich der
        // Gewinn aus S9 gezielt aushebeln (Sicherheits-Review 20.08.2026).
        let (broker, _tablet_rx, _host) = broker_with_tablet(101).await;
        // Eigener Host mit Empfänger — der Helfer verwirft seinen.
        let (host_tx, mut host_rx) = kanal_test();
        let tx = {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut("ns1").unwrap();
            n.host = Some(host_tx);
            n.tablets.get(&101).unwrap().clone()
        };
        // Abonnent, der die Anstöße mitzählt.
        let (mon, mut mon_rx) = kanal_test();
        assert!(subscribe_monitor(&broker, "ns1", Some(101), &mon).await);

        forward_score(&broker, "ns1", 101, 5, 3, Vec::new(), 0, false, &tx).await;
        assert!(mon_rx.try_recv().is_ok(), "der erste Stand stößt an");

        forward_score(&broker, "ns1", 101, 5, 3, Vec::new(), 0, false, &tx).await;
        assert!(
            mon_rx.try_recv().is_err(),
            "derselbe Stand noch einmal: kein Anstoß"
        );

        forward_score(&broker, "ns1", 101, 6, 3, Vec::new(), 0, false, &tx).await;
        assert!(
            mon_rx.try_recv().is_ok(),
            "ein echter Punkt stößt wieder an"
        );

        // Der Host bekommt weiterhin JEDEN Frame — er führt die
        // Liveticker-Strecke und darf keinen verpassen.
        let mut host_frames = 0;
        while host_rx.try_recv().is_ok() {
            host_frames += 1;
        }
        assert_eq!(
            host_frames, 3,
            "alle drei Meldungen erreichen den Host, auch die unveränderte"
        );
    }

    #[tokio::test]
    async fn die_hart_frist_erzwingt_einen_neubau() {
        // Das Sicherheitsnetz gegen eine Quelle, an die niemand gedacht hat —
        // dieselbe Überlegung wie im Hallennetz: Schlimmstenfalls ist die
        // Anzeige eine Viertelsekunde alt, statt bis zum nächsten Ereignis
        // falsch zu bleiben.
        const NS: &str = "c0000000-0000-0000-0000-000000000005";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let _ = hole(&broker, NS).await;

        // Den Zwischenspeicher künstlich altern lassen.
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(NS).unwrap();
            if let Some(c) = n.overview_cache.as_mut() {
                c.gebaut_ms -= OVERVIEW_CACHE_TTL_MS + 1;
            }
        }
        let _ = hole(&broker, NS).await;
        assert_eq!(bauten(&broker, NS).await, 2, "nach der Frist neu bauen");
    }

    #[tokio::test]
    async fn der_schmale_abruf_nutzt_den_zwischenspeicher_nicht() {
        // Er filtert schon vor dem Bau auf ein Feld und ist damit ohnehin
        // billiger; ihn mit einzulagern hieße, für jede Feldnummer einen
        // eigenen Eintrag zu halten. Wichtig ist nur, dass er den Eintrag der
        // vollen Antwort nicht überschreibt — sonst bekäme die nächste
        // Übersicht ein einzelnes Feld zu sehen.
        const NS: &str = "c0000000-0000-0000-0000-000000000006";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let voll = hole(&broker, NS).await;
        assert_eq!(voll["courts"].as_array().unwrap().len(), 2);

        let r = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            feld_query("101"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let bytes = axum::body::to_bytes(r.into_body(), 65536).await.unwrap();
        let schmal: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(schmal["courts"].as_array().unwrap().len(), 1);

        let wieder = hole(&broker, NS).await;
        assert_eq!(
            wieder["courts"].as_array().unwrap().len(),
            2,
            "die volle Antwort bleibt vollständig"
        );
    }

    #[test]
    fn die_marken_pruefung_haelt_sich_an_rfc_9110() {
        // An dieser Funktion hängt, ob S8 in Produktion überhaupt etwas tut.
        // Vor dem Relay steht nginx, und dessen gzip-Filter **schwächt** eine
        // starke Marke zu `W/"…"` ab. Bräche die `W/`-Behandlung oder die
        // Listen-Zerlegung, antwortete der Relay still immer mit 200 — die
        // Einsparung wäre lautlos weg, und niemand merkte es (Review-Fund
        // 19.08.2026; die LAN-Zwillingsfunktion hat diese Prüfung längst).
        let etag = "\"ov-42-abc\"";
        assert!(marke_passt(&if_none_match(etag), etag), "die eigene Marke");
        assert!(
            marke_passt(&if_none_match(&format!("\"ov-9-xyz\", {etag}")), etag),
            "eine Liste, in der sie vorkommt"
        );
        assert!(
            marke_passt(&if_none_match(&format!("W/{etag}")), etag),
            "abgeschwächt durch einen Zwischenspeicher"
        );
        assert!(marke_passt(&if_none_match("*"), etag), "der Joker");
        assert!(
            !marke_passt(&if_none_match("\"ov-9-xyz\""), etag),
            "eine fremde Marke"
        );
        assert!(
            !marke_passt(&axum::http::HeaderMap::new(), etag),
            "gar kein Kopf"
        );
    }

    #[tokio::test]
    async fn eine_geaenderte_aufruf_schwelle_wechselt_die_marke() {
        // Der `callTimer` geht mit in die Marke — sonst bekäme eine
        // Cloud-Übersicht nach einer geänderten Schwelle so lange „nichts
        // Neues", bis sich zufällig ein Feld ändert, und rechnete bis dahin
        // mit den alten Minuten. Dieselbe Falle wie im LAN, wo sie ein Review
        // gefunden hat; hier war sie im Code richtig gelöst, aber ungetestet
        // (Review-Fund 19.08.2026). Gleiches gilt für den S6-Schalter: Auch
        // er reist im `callTimer`-Umschlag mit.
        const NS: &str = "bbbbbbbb-9999-9999-9999-999999999999";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "1".into(),
                hall: String::new(),
                hall_color: None,
            }];
            ns.monitor = Some(MonitorBundle {
                config: MonitorConfig::default(),
                tournament_name: String::new(),
                ads: Vec::new(),
                call_timer: relay_proto::CallTimerView {
                    enabled: true,
                    second_call_minutes: 2.0,
                    third_call_minutes: 5.0,
                },
                logo: None,
            });
        }
        register_host(&broker, NS, &host).await;

        let erst = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let marke = erst
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        // Nur die Schwelle ändern — die Feld-Liste bleibt, wie sie war.
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(NS).unwrap();
            n.monitor.as_mut().unwrap().call_timer.second_call_minutes = 3.0;
            // Wie in Produktion: Der Host lädt den Datensatz über
            // `monitor_upload` hoch, und der meldet die Änderung (S9).
            n.bump_overview_rev();
        }
        let zweit = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            if_none_match(&marke),
        )
        .await
        .into_response();
        assert_eq!(
            zweit.status(),
            StatusCode::OK,
            "die neue Schwelle muss durchkommen"
        );

        // Und dasselbe für den Fallback-Schalter aus S6.
        let marke2 = zweit
            .headers()
            .get(header::ETAG)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(NS).unwrap();
            n.monitor.as_mut().unwrap().config.push_fallback_slow = true;
            n.bump_overview_rev();
        }
        let dritt = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            if_none_match(&marke2),
        )
        .await
        .into_response();
        assert_eq!(
            dritt.status(),
            StatusCode::OK,
            "der umgelegte Schalter muss durchkommen"
        );
    }

    #[tokio::test]
    async fn die_antwort_verraet_nicht_ob_es_den_namespace_gibt() {
        // Wächter (Sicherheits-Review 19.08.2026, angepasst mit PR 7 der Spec
        // relay-haerten): Wer eine UUID durchprobiert, darf an der Antwort
        // nicht ablesen, ob dahinter ein Turnier OHNE Turnier-PC liegt. Ein
        // Namespace, den es nie gab, und einer, dessen Turnier-PC länger als
        // die Karenz weg ist, antworten gleich: 503, derselbe Rumpf, keine
        // Marke. (Ein Turnier MIT verbundenem Turnier-PC antwortet 200 — das
        // ist der Zweck der Route und bei 122 Bit Zufall kein Orakel.)
        const VERWAIST: &str = "99999999-9999-9999-9999-999999999999";
        const FEHLT: &str = "aaaaaaaa-9999-9999-9999-999999999999";
        let mut broker = Broker::new("https://example.test/bts-relay".into());
        broker.start_ms = 0;
        let (host, _host_rx) = kanal_test();
        register_host(&broker, VERWAIST, &host).await;
        {
            // Ein Tablet hält den Namespace; der Turnier-PC ist lange weg.
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(VERWAIST).unwrap();
            n.tablets.insert(1, host.clone());
            n.host = None;
            n.host_weg_seit = Some(0);
        }
        let mut antworten = Vec::new();
        for ns in [VERWAIST, FEHLT] {
            let r = overview_health(
                State(broker.clone()),
                Path(ns.into()),
                leer_query(),
                axum::http::HeaderMap::new(),
            )
            .await
            .into_response();
            let status = r.status();
            let marke = r.headers().get(header::ETAG).cloned();
            let rumpf = axum::body::to_bytes(r.into_body(), 4096).await.unwrap();
            antworten.push((status, marke, rumpf));
        }
        assert_eq!(antworten[0], antworten[1]);
        assert_eq!(antworten[0].0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn eine_verwaiste_ordnungszahl_verraet_kein_feld() {
        // Review-Fund 19.08.2026: `monitor_seq` und `courts` sind zwei
        // unabhängige Quellen. Die Zahlen entstehen aus Anstößen und werden
        // **nie** aufgeräumt; die Feldliste ersetzt der Host komplett. Für
        // eine CourtID, die nur noch in `monitor_seq` steht — ein Nudge vor
        // der ersten Feldliste, oder ein Turnierwechsel im selben Namespace —
        // antwortete der schmale Abruf mit einer leeren Liste, aber einer
        // gefüllten `seqs`-Karte. Genau das Existenz-Signal, das die Etappe
        // ausschließen soll.
        const NS: &str = "55555555-5555-5555-5555-555555555555";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry(NS.into()).or_insert_with(Namespace::new);
            ns.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "1".into(),
                hall: String::new(),
                hall_color: None,
            }];
            // Feld 777 gibt es nicht (mehr) — seine Zahl steht aber noch da.
            ns.monitor_seq.insert(101, 3);
            ns.monitor_seq.insert(777, 9);
        }
        register_host(&broker, NS, &host).await;

        let verwaist = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            feld_query("777"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let v: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(verwaist.into_body(), 8192)
                .await
                .unwrap(),
        )
        .unwrap();
        let nie_dagewesen = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            feld_query("888"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let n: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(nie_dagewesen.into_body(), 8192)
                .await
                .unwrap(),
        )
        .unwrap();

        assert_eq!(v["courts"], serde_json::json!([]));
        assert_eq!(
            v["seqs"],
            serde_json::json!({}),
            "ohne Feld auch keine Zahl — sonst wäre sie der Beweis, dass es das Feld gab"
        );
        assert_eq!(v["seqs"], n["seqs"], "ununterscheidbar");
        assert_eq!(v["courts"], n["courts"]);
    }

    #[tokio::test]
    async fn cloud_health_mit_court_bleibt_im_eigenen_namespace() {
        // Namespace-Isolation: Ein Feld mit derselben Nummer in einem
        // fremden Namespace ist über den Selektor nicht erreichbar.
        const NS_A: &str = "33333333-3333-3333-3333-333333333333";
        const NS_B: &str = "44444444-4444-4444-4444-444444444444";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host_a, _rx_a) = kanal_test();
        let (host_b, _rx_b) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let a = map.entry(NS_A.into()).or_insert_with(Namespace::new);
            a.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "A-Feld".into(),
                hall: String::new(),
                hall_color: None,
            }];
            let b = map.entry(NS_B.into()).or_insert_with(Namespace::new);
            b.courts = vec![relay_proto::CourtBrief {
                id: 101,
                label: "B-Feld".into(),
                hall: String::new(),
                hall_color: None,
            }];
        }
        register_host(&broker, NS_A, &host_a).await;
        register_host(&broker, NS_B, &host_b).await;

        let r = overview_health(
            State(broker.clone()),
            Path(NS_A.into()),
            feld_query("101"),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let v: serde_json::Value =
            serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 8192).await.unwrap())
                .unwrap();
        assert_eq!(
            v["courts"][0]["court"],
            serde_json::json!("A-Feld"),
            "jeder Namespace sieht nur sein eigenes Feld 101"
        );
    }

    #[tokio::test]
    async fn timeline_without_recording_yields_404_and_foreign_token_is_rejected() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;

        // Fremder Zugang → zurückhaltende 503 (wie tl_state_route: ein
        // unbekannter Zugang ist vom kurz abwesenden Turnier-PC nicht zu
        // unterscheiden und darf nie wie „entzogen" aussehen), und der
        // Host wird gar nicht erst behelligt.
        let mut falsch = axum::http::HeaderMap::new();
        falsch.insert(header::AUTHORIZATION, "Bearer falsch".parse().unwrap());
        let antwort = tl_timeline_route(State(broker.clone()), falsch, Path(42)).await;
        assert_eq!(antwort.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(host_rx.try_recv().is_err(), "kein Frame beim Host");

        // Papier-Spiel: der Host meldet found:false → ehrliches 404.
        let broker2 = broker.clone();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let warten =
            tokio::spawn(async move { tl_timeline_route(State(broker2), headers, Path(43)).await });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let RelayFrame::TimelineRequest { req_id, .. } =
            serde_json::from_str::<RelayFrame>(t.as_str()).unwrap()
        else {
            panic!("TimelineRequest erwartet")
        };
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TimelineData {
                req_id,
                found: false,
                json: String::new(),
            },
            &host,
        )
        .await;
        assert_eq!(warten.await.unwrap().status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn official_details_pass_through_and_reject_foreign_tokens() {
        // Sperrlisten sind Personendaten: Der Relay hält sie nie vor, er
        // reicht Anfrage und Antwort durch — und nur mit gültigem Zugang.
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;

        let mut falsch = axum::http::HeaderMap::new();
        falsch.insert(header::AUTHORIZATION, "Bearer falsch".parse().unwrap());
        let antwort = tl_official_detail_route(State(broker.clone()), falsch, Path(3)).await;
        assert_eq!(antwort.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(host_rx.try_recv().is_err(), "kein Frame beim Host");

        let broker2 = broker.clone();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let warten = tokio::spawn(async move {
            tl_official_detail_route(State(broker2), headers, Path(3)).await
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let RelayFrame::OfficialDetailRequest {
            req_id,
            official_id,
        } = serde_json::from_str::<RelayFrame>(t.as_str()).unwrap()
        else {
            panic!("OfficialDetailRequest erwartet")
        };
        assert_eq!(official_id, 3);
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::OfficialDetail {
                req_id,
                json: r#"{"blocked_clubs":["SC Nachbar"]}"#.to_string(),
            },
            &host,
        )
        .await;
        let antwort = warten.await.unwrap();
        assert_eq!(antwort.status(), StatusCode::OK);
        let body = axum::body::to_bytes(antwort.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("SC Nachbar"));
    }

    fn such_headers(token: &str) -> axum::http::HeaderMap {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        headers
    }

    fn such_body(q: &str) -> axum::body::Bytes {
        axum::body::Bytes::from(serde_json::json!({ "q": q, "candidates": true }).to_string())
    }

    /// Wartet auf die Suchanfrage beim Host und liefert ihre `req_id`.
    async fn suchanfrage_beim_host(host_rx: &mut mpsc::Receiver<Message>) -> (u64, String, bool) {
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let RelayFrame::TlSearchRequest {
            req_id,
            query,
            candidates,
        } = serde_json::from_str::<RelayFrame>(t.as_str()).unwrap()
        else {
            panic!("TlSearchRequest erwartet")
        };
        (req_id, query, candidates)
    }

    #[tokio::test]
    async fn search_passes_through_and_rejects_foreign_tokens() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;

        let antwort = tl_search_route(
            State(broker.clone()),
            such_headers("falsch"),
            such_body("müller"),
        )
        .await;
        assert_ne!(antwort.status(), StatusCode::OK);
        assert!(host_rx.try_recv().is_err(), "kein Frame beim Host");

        let broker2 = broker.clone();
        let warten = tokio::spawn(async move {
            tl_search_route(State(broker2), such_headers("token"), such_body("müller")).await
        });
        let (req_id, query, candidates) = suchanfrage_beim_host(&mut host_rx).await;
        assert_eq!(query, "müller");
        assert!(candidates);
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlSearchResult {
                req_id,
                json: r#"{"has_data":true,"treffer":"Max Müller"}"#.to_string(),
            },
            &host,
        )
        .await;
        let antwort = warten.await.unwrap();
        assert_eq!(antwort.status(), StatusCode::OK);
        assert_eq!(
            antwort.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        let body = axum::body::to_bytes(antwort.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Max Müller"));
        assert!(broker.namespaces.lock().await["ns1"]
            .search_pending
            .is_empty());
    }

    #[tokio::test]
    async fn an_invalid_search_term_never_reaches_the_host() {
        let (broker, mut host_rx, _host) = broker_with_tl_device("token").await;
        for q in [
            "a".to_string(),
            "x".repeat(65),
            "a b c d e f g".to_string(),
            "a-b-c-d-e-f-g".to_string(),
            "..".to_string(),
        ] {
            let antwort =
                tl_search_route(State(broker.clone()), such_headers("token"), such_body(&q)).await;
            assert_eq!(antwort.status(), StatusCode::BAD_REQUEST, "{q}");
        }
        let gross = axum::body::Bytes::from(format!(r#"{{"q":"{}"}}"#, "x".repeat(2000)));
        let antwort = tl_search_route(State(broker.clone()), such_headers("token"), gross).await;
        assert_eq!(antwort.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(host_rx.try_recv().is_err(), "kein Frame beim Host");
    }

    #[tokio::test]
    async fn a_host_side_validation_error_becomes_400_or_429() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;
        for (code, status) in [
            (relay_proto::TL_SEARCH_ERR_INVALID, StatusCode::BAD_REQUEST),
            (
                relay_proto::TL_SEARCH_ERR_BUSY,
                StatusCode::TOO_MANY_REQUESTS,
            ),
        ] {
            let broker2 = broker.clone();
            let warten = tokio::spawn(async move {
                tl_search_route(State(broker2), such_headers("token"), such_body("ue")).await
            });
            let (req_id, _, _) = suchanfrage_beim_host(&mut host_rx).await;
            handle_host_frame(
                &broker,
                "ns1",
                HostFrame::TlSearchResult {
                    req_id,
                    json: serde_json::json!({ "error": code }).to_string(),
                },
                &host,
            )
            .await;
            assert_eq!(warten.await.unwrap().status(), status, "{code}");
        }
    }

    #[tokio::test]
    async fn an_old_host_times_out_and_leaves_no_pending_search() {
        let (broker, mut host_rx, _host) = broker_with_tl_device("token").await;
        let broker2 = broker.clone();
        let warten = tokio::spawn(async move {
            tl_search_route(State(broker2), such_headers("token"), such_body("müller")).await
        });
        let _ = suchanfrage_beim_host(&mut host_rx).await;
        // Ein älterer Turnier-PC verwirft den Frame still und antwortet nie.
        tokio::time::pause();
        tokio::time::advance(TL_TIMEOUT + Duration::from_secs(1)).await;
        let antwort = warten.await.unwrap();
        assert_eq!(antwort.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(broker.namespaces.lock().await["ns1"]
            .search_pending
            .is_empty());
    }

    #[tokio::test]
    async fn an_oversized_search_answer_becomes_an_honest_error() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;
        let broker2 = broker.clone();
        let warten = tokio::spawn(async move {
            tl_search_route(State(broker2), such_headers("token"), such_body("müller")).await
        });
        let (req_id, _, _) = suchanfrage_beim_host(&mut host_rx).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::TlSearchResult {
                req_id,
                json: "x".repeat(relay_proto::MAX_TL_SEARCH_LEN + 1),
            },
            &host,
        )
        .await;
        assert_eq!(
            warten.await.unwrap().status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn a_disconnecting_host_drops_pending_searches() {
        let mut ns = Namespace::new();
        let (tx, _rx) = oneshot::channel();
        ns.search_pending.insert(1, tx);
        forget_tl_access(&mut ns);
        assert!(ns.search_pending.is_empty());
    }

    #[tokio::test]
    async fn without_a_tournament_pc_the_page_gets_a_clear_answer() {
        // Kein Warten ins Leere: Die Seite soll sagen können, woran es liegt.
        let broker = Broker::new("https://example.test/bts-relay".into());
        let antwort = tl_forward(
            &broker,
            "ns1",
            "dev-1".to_string(),
            "op-1".to_string(),
            0,
            TlAction::SetAutoAssign { enabled: true },
        )
        .await;
        assert!(!antwort.ok);
        assert_eq!(antwort.code, Some(TlErrorCode::HostOffline));
    }

    #[tokio::test]
    async fn the_ninth_device_is_turned_away_and_a_stale_slot_frees_up() {
        // Ein Turnier hat eine Handvoll Helfer. Die Grenze schützt den
        // Turnier-PC davor, von Dutzenden Browsern abgefragt zu werden —
        // aber ein Gerät, das nur den Tab geschlossen hat, darf seinen Platz
        // nicht auf Dauer blockieren.
        let broker = Broker::new("https://example.test/bts-relay".into());
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            let (tx, _rx) = kanal_test();
            ns.host = Some(tx);
            for i in 0..9 {
                ns.tl_tokens.insert(format!("token-{i}"), format!("tl-{i}"));
            }
            for i in 0..MAX_TL_DEVICES {
                assert!(
                    claim_tl_slot(ns, &format!("token-{i}"), 100_000),
                    "Gerät {i} passt noch"
                );
            }
            assert!(
                !claim_tl_slot(ns, "token-8", 100_000),
                "das neunte wird abgewiesen"
            );
            // Dasselbe Gerät noch einmal: kein neuer Platz nötig.
            assert!(claim_tl_slot(ns, "token-0", 100_001));
            // Eine Minute später sind die stummen Plätze frei.
            assert!(claim_tl_slot(ns, "token-8", 100_000 + TL_DEVICE_TTL_MS + 1));
        }
    }

    #[tokio::test]
    async fn der_fernbefehl_erreicht_jedes_tablet_des_namespace() {
        // Der Befehl gilt allen Feldern, nicht einem — anders als jedes
        // andere Tablet-Frame, das einen Empfänger adressiert.
        let (broker, mut rx1, host) = broker_with_tablet(101).await;
        let mut rx2 = {
            let (tx, rx) = kanal_test();
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").expect("Namespace steht");
            ns.tablets.insert(202, tx);
            rx
        };

        handle_host_frame(&broker, "ns1", HostFrame::ReloadTablets, &host).await;

        for (nr, rx) in [(101, &mut rx1), (202, &mut rx2)] {
            let msg = rx.try_recv().unwrap_or_else(|_| {
                panic!("Feld {nr} bekommt den Befehl");
            });
            let Message::Text(t) = msg else {
                panic!("Text-Frame erwartet")
            };
            let parsed: ServerMsg = serde_json::from_str(t.as_str()).unwrap();
            let ServerMsg::Reload { marke } = parsed else {
                panic!("Reload erwartet, war {t}")
            };
            // Die Marke ist die UNSERE: Die Cloud-Tablets haben ihre Seite
            // von diesem Relay geladen, nicht vom Turnier-PC. Käme dessen
            // Marke an, hielte sich jede Seite sofort wieder für veraltet.
            assert_eq!(marke, seiten_marke());
        }
    }

    #[tokio::test]
    async fn die_ruecknahme_des_rufs_erreicht_nur_das_tablet_des_felds() {
        let (broker, mut rx1, host) = broker_with_tablet(101).await;
        let mut rx2 = {
            let (tx, rx) = kanal_test();
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").expect("Namespace steht");
            ns.tablets.insert(202, tx);
            rx
        };

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::OfficialCallCleared { court_id: 101 },
            &host,
        )
        .await;

        let Message::Text(t) = rx1.try_recv().expect("Feld 101 erfährt es") else {
            panic!("Text-Frame erwartet")
        };
        assert_eq!(t.as_str(), r#"{"type":"official_call_cleared"}"#);
        assert!(rx2.try_recv().is_err(), "Feld 202 hat damit nichts zu tun");

        // Ein Feld ohne Tablet (oder eins, das es nicht gibt): kein Fehler,
        // und vor allem kein neu angelegtes Feld im Namespace.
        let felder_vorher = broker.namespaces.lock().await["ns1"].court_labels.len();
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::OfficialCallCleared { court_id: 999 },
            &host,
        )
        .await;
        assert_eq!(
            broker.namespaces.lock().await["ns1"].court_labels.len(),
            felder_vorher
        );
    }

    #[tokio::test]
    async fn host_match_assigned_reaches_the_courts_tablet() {
        let (broker, mut rx, host) = broker_with_tablet(101).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;
        let msg = rx.try_recv().expect("Tablet bekommt das Frame");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let parsed: ServerMsg = serde_json::from_str(t.as_str()).unwrap();
        assert_eq!(
            parsed,
            ServerMsg::MatchAssigned {
                match_brief: brief(7),
                host_sets: Vec::new(),
            }
        );
    }

    #[tokio::test]
    async fn host_frame_for_unknown_court_is_dropped() {
        let (broker, mut rx, host) = broker_with_tablet(101).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchCleared {
                court_id: 999,
                court_label: "Feld 99".into(),
                hall: String::new(),
            },
            &host,
        )
        .await;
        assert!(rx.try_recv().is_err(), "fremdes Feld bekommt nichts");
    }

    /// Mehr-Hallen-Regression: zwei Felder heißen beide „1", haben aber
    /// verschiedene CourtIDs. Ein `MatchAssigned` für das eine Feld darf
    /// nur dessen Tablet erreichen, nicht das des gleichnamigen Felds.
    #[tokio::test]
    async fn host_frame_routes_by_court_id_not_name() {
        let broker = Broker::new("x".into());
        let (tx_a, mut rx_a) = kanal_test();
        let (tx_b, mut rx_b) = kanal_test();
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.tablets.insert(101, tx_a); // Halle 1 · Feld „1"
            ns.tablets.insert(401, tx_b); // Halle 2 · Feld „1"
        }
        register_host(&broker, "ns1", &host).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 401,
                court_label: "1".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;
        // Nur das Tablet von Feld 401 bekommt das Match.
        assert!(rx_b.try_recv().is_ok(), "Feld 401 bekommt das Match");
        assert!(rx_a.try_recv().is_err(), "Feld 101 bleibt unberührt");
    }

    // ── Zuweisungs-Nudge (Spec monitor-livestand-push, S3) ─────────────────

    /// Meldet eine Übersichts-Anzeige an (alle Felder) und gibt ihr
    /// Empfangs-Ende zurück.
    async fn uebersicht_anmelden(broker: &Broker, ns: &str) -> mpsc::Receiver<Message> {
        let (tx, rx) = kanal_test();
        subscribe_monitor(broker, ns, None, &tx).await;
        rx
    }

    #[tokio::test]
    async fn match_assigned_nudgt_die_anzeigen() {
        // Bis S3 stieß der Relay eine Zuweisung nicht an — die Anzeige
        // erfuhr davon erst über ihren Poll (TODO(A1) an `monitor_conn`).
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        register_host(&broker, "ns1", &host).await;
        let mut anzeige = uebersicht_anmelden(&broker, "ns1").await;

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;

        let (court, seq) = nudge_of(anzeige.try_recv().expect("Anstoß nach Zuweisung"));
        assert_eq!(court, 101);
        assert!(seq > 0);
    }

    /// Spec tablet-stand-robust, Regel A: Die Host-Sätze gehen ans Tablet,
    /// der Relay behält sie nicht — im Zwischenspeicher liegt nur der Brief.
    #[tokio::test]
    async fn relay_reicht_hostsets_durch_ohne_sie_zu_cachen() {
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        let (tablet_tx, mut tablet_rx) = kanal_test();
        register_host(&broker, "ns1", &host).await;
        broker
            .namespaces
            .lock()
            .await
            .get_mut("ns1")
            .unwrap()
            .tablets
            .insert(101, tablet_tx);

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: None,
                host_sets: vec![SetAb { a: 21, b: 10 }, SetAb { a: 5, b: 3 }],
            },
            &host,
        )
        .await;

        let Message::Text(json) = tablet_rx.try_recv().expect("match_assigned ans Tablet") else {
            panic!("Text-Frame erwartet");
        };
        assert!(
            json.contains(r#""hostSets":[{"a":21,"b":10},{"a":5,"b":3}]"#),
            "{json}"
        );
        let map = broker.namespaces.lock().await;
        let ns = &map["ns1"];
        assert_eq!(
            ns.court_matches[&101],
            brief(7),
            "gespeichert ist nur der Brief"
        );
        assert!(
            !ns.court_scores.contains_key(&101),
            "die Sätze werden nicht zum Anzeige-Stand"
        );

        // Ohne Host-Sätze (Legacy, älterer Host) bleibt das Feld von der Leitung.
        drop(map);
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(8),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;
        let Message::Text(json) = tablet_rx.try_recv().expect("zweites match_assigned") else {
            panic!("Text-Frame erwartet");
        };
        assert!(!json.contains("hostSets"), "{json}");
    }

    #[tokio::test]
    async fn match_cleared_nudgt_die_anzeigen() {
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.court_matches.insert(101, brief(7));
        }
        register_host(&broker, "ns1", &host).await;
        let mut anzeige = uebersicht_anmelden(&broker, "ns1").await;

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchCleared {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
            },
            &host,
        )
        .await;

        let (court, _) = nudge_of(anzeige.try_recv().expect("Anstoß nach Räumung"));
        assert_eq!(court, 101);
    }

    #[tokio::test]
    async fn dasselbe_match_erneut_nudgt_nicht() {
        // Ein Tablet-Reconnect löst ein erneutes `MatchAssigned` fürs selbe
        // Match aus. Für die Anzeigen ändert sich dabei nichts — sie zu
        // wecken hieße, sie den vollen Stand ohne Anlass zu holen.
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            // Vollständiger Ausgangsstand: Match, Feldname, Halle UND
            // Aufruf-Zeitpunkt. Fehlte eines davon, wäre schon dessen
            // Hinzukommen eine echte Anzeige-Änderung — der Test prüfte dann
            // nicht, was er soll. (Der Zeitstempel kam am 20.08.2026 dazu: Er
            // speist die Aufruf-Uhr der Übersicht und gehört deshalb in den
            // Vergleich.)
            ns.court_matches.insert(101, brief(7));
            ns.court_labels.insert(101, "Feld 1".into());
            ns.court_hall.insert(101, String::new());
            ns.court_on_court_since.insert(101, 1000);
        }
        register_host(&broker, "ns1", &host).await;
        let mut anzeige = uebersicht_anmelden(&broker, "ns1").await;

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: Some(1000),
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;

        assert!(
            anzeige.try_recv().is_err(),
            "gleiches Match, gleicher Feldname, gleiche Halle: kein Anstoß"
        );
    }

    #[tokio::test]
    async fn ein_geaenderter_anzeige_stand_desselben_matches_nudgt() {
        // Der Host schickt `MatchAssigned` fürs selbe Match erneut, wenn sich
        // die Schiedsrichter-Besetzung oder das Finalisiert-Kennzeichen
        // geändert hat. Ein Vergleich nur über die Match-ID hätte genau diese
        // Frames verworfen — die Änderung erschiene auf den Cloud-Monitoren
        // erst mit dem Fallback-Poll.
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.court_matches.insert(101, brief(7));
            ns.court_labels.insert(101, "Feld 1".into());
            ns.court_hall.insert(101, String::new());
        }
        register_host(&broker, "ns1", &host).await;
        let mut anzeige = uebersicht_anmelden(&broker, "ns1").await;

        // Gleiches Match, aber jetzt mit Schiedsrichter-Namen.
        let mut mit_sr = brief(7);
        mit_sr.sr_names = vec!["Heinz Kelzenberg".into()];
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: mit_sr,
                on_court_since_ms: Some(1000),
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;

        let (court, _) = nudge_of(anzeige.try_recv().expect("Anstoß bei geänderter Besetzung"));
        assert_eq!(court, 101);

        // Der Satzstand darf dabei NICHT geräumt werden — dafür gilt
        // weiterhin nur der echte Match-Wechsel.
        let map = broker.namespaces.lock().await;
        let ns = map.get("ns1").unwrap();
        assert!(
            !ns.court_scores.contains_key(&101) || ns.court_scores[&101].is_empty(),
            "hier war ohnehin kein Stand gesetzt — die Prüfung hält die Absicht fest"
        );
    }

    /// Spec tablet-stand-robust, „über Kreuz" (AK24): Jeder angenommene
    /// Zustand eines Cloud-Tablets geht an den Host — verworfene nicht, und
    /// ein unveränderter nicht noch einmal.
    #[tokio::test]
    async fn store_court_state_reicht_an_host_weiter() {
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        let (fremd_tx, _fremd_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(7));
        }
        let stand = r#"{"match":{"matchId":7},"rev":3}"#.to_string();
        store_court_state(&broker, "ns1", 101, stand.clone(), &tablet_tx).await;
        let Message::Text(json) = host_rx.try_recv().expect("StateSync an den Host") else {
            panic!("Text-Frame erwartet");
        };
        assert_eq!(
            serde_json::from_str::<RelayFrame>(&json).unwrap(),
            RelayFrame::StateSync {
                court_id: 101,
                match_id: 7,
                state: stand.clone(),
            }
        );
        // Unverändert → kein zweites Frame.
        store_court_state(&broker, "ns1", 101, stand, &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_err(),
            "derselbe Zustand reist nicht doppelt"
        );
        // Nicht der Halter, altes Spiel, zu groß → nichts.
        store_court_state(&broker, "ns1", 101, r#"{"rev":4}"#.into(), &fremd_tx).await;
        store_court_state(
            &broker,
            "ns1",
            101,
            r#"{"match":{"matchId":6},"rev":5}"#.into(),
            &tablet_tx,
        )
        .await;
        let zu_gross = format!(r#"{{"blob":"{}"}}"#, "x".repeat(MAX_STATE_LEN));
        store_court_state(&broker, "ns1", 101, zu_gross, &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_err(),
            "verworfene Zustände erreichen den Host nicht"
        );
    }

    /// Riegel 2: Der Spiegel des Hosts überschreibt den Zustand nicht,
    /// solange ein Cloud-Tablet das Feld hält — ohne Tablet schon (so kommt
    /// der Stand nach einem Relay-Neustart zurück).
    #[tokio::test]
    async fn host_spiegel_ueberschreibt_aktives_cloud_tablet_nicht() {
        let (broker, _tablet_rx, host) = broker_with_tablet(101).await;
        let tx = {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.court_matches.insert(101, brief(7));
            ns.tablets.get(&101).unwrap().clone()
        };
        let vom_tablet = r#"{"match":{"matchId":7},"rev":9}"#.to_string();
        store_court_state(&broker, "ns1", 101, vom_tablet.clone(), &tx).await;
        let spiegel = |state: &str| HostFrame::ScoreUpdate {
            court_id: 101,
            match_id: 7,
            sets: vec![SetAb { a: 3, b: 2 }],
            state: Some(state.to_string()),
        };
        handle_host_frame(
            &broker,
            "ns1",
            spiegel(r#"{"match":{"matchId":7},"rev":8}"#),
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            let ns = &map["ns1"];
            assert_eq!(
                ns.court_state.get(&101),
                Some(&vom_tablet),
                "der Tablet-Zustand bleibt"
            );
            assert_eq!(
                ns.court_scores.get(&101),
                Some(&vec![SetAb { a: 3, b: 2 }]),
                "der Satzstand des Spiegels gilt weiter"
            );
        }
        // Ein Spiegel OHNE Zustand (Riegel 1 des Hosts) löscht nichts.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoreUpdate {
                court_id: 101,
                match_id: 7,
                sets: vec![SetAb { a: 4, b: 2 }],
                state: None,
            },
            &host,
        )
        .await;
        assert_eq!(
            broker.namespaces.lock().await["ns1"].court_state.get(&101),
            Some(&vom_tablet)
        );

        // Das Cloud-Tablet bleibt ANGEMELDET, spiegelt aber nicht mehr — ein
        // LAN-Tablet hat das Feld übernommen. Nach der Frist gilt der
        // Zustand aus dem Hallennetz; sonst fröre der Relay ein.
        {
            let mut map = broker.namespaces.lock().await;
            let alt = std::time::Instant::now()
                .checked_sub(RIEGEL2_FENSTER + Duration::from_secs(1))
                .expect("Instant weit genug in der Vergangenheit");
            map.get_mut("ns1")
                .unwrap()
                .tablet_state_seit
                .insert(101, alt);
        }
        let vom_lan = r#"{"match":{"matchId":7},"rev":30}"#;
        handle_host_frame(&broker, "ns1", spiegel(vom_lan), &host).await;
        assert_eq!(
            broker.namespaces.lock().await["ns1"]
                .court_state
                .get(&101)
                .map(String::as_str),
            Some(vom_lan),
            "ein nur noch angemeldetes Cloud-Tablet sperrt den Host-Spiegel nicht"
        );

        // Das Tablet ist weg → der Spiegel des Hosts füllt den Zustand sofort.
        store_court_state(&broker, "ns1", 101, vom_tablet.clone(), &tx).await;
        detach_tablet(&broker, "ns1", 101, &tx).await;
        let vom_host = r#"{"match":{"matchId":7},"rev":10}"#;
        handle_host_frame(&broker, "ns1", spiegel(vom_host), &host).await;
        assert_eq!(
            broker.namespaces.lock().await["ns1"]
                .court_state
                .get(&101)
                .map(String::as_str),
            Some(vom_host)
        );
    }

    /// Ein Gerät im Dauerfeuer trifft den Turnier-PC nur gebremst; der
    /// Relay selbst nimmt jeden Zustand weiter an.
    #[tokio::test]
    async fn state_weitergabe_an_den_host_ist_gebremst() {
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(7));
        }
        for i in 0..50 {
            let stand = format!(r#"{{"match":{{"matchId":7}},"rev":{i}}}"#);
            store_court_state(&broker, "ns1", 101, stand, &tablet_tx).await;
        }
        let mut angekommen = 0;
        while host_rx.try_recv().is_ok() {
            angekommen += 1;
        }
        let schwung = STATE_WEITERGABE_SCHWUNG as usize;
        assert!(
            (schwung..=schwung + 1).contains(&angekommen),
            "nur der erste Schwung erreicht den Host: {angekommen}"
        );
        assert_eq!(
            broker.namespaces.lock().await["ns1"]
                .court_state
                .get(&101)
                .map(String::as_str),
            Some(r#"{"match":{"matchId":7},"rev":49}"#),
            "der Relay hält trotzdem den jüngsten Zustand"
        );
        // Das Kontingent wächst nach: später kommt wieder etwas durch.
        {
            let mut map = broker.namespaces.lock().await;
            let frueher = std::time::Instant::now()
                .checked_sub(Duration::from_secs(5))
                .expect("Instant weit genug in der Vergangenheit");
            map.get_mut("ns1").unwrap().state_weitergabe.insert(
                101,
                Eimer {
                    stand: 0.0,
                    seit: frueher,
                },
            );
        }
        let spaeter = r#"{"match":{"matchId":7},"rev":99}"#.to_string();
        store_court_state(&broker, "ns1", 101, spaeter, &tablet_tx).await;
        assert!(host_rx.try_recv().is_ok());
    }

    #[tokio::test]
    async fn store_court_state_ueber_deckel_wird_geloggt_nicht_gespeichert() {
        // Vorher: `return` ohne ein Wort. Cloud-Monitore zeigten dann einen
        // alten Aufschlag, und eine Übernahme bekam einen viele Punkte alten
        // Stand — ohne dass irgendwo stand, warum (Spec tablet-stand-robust,
        // AK13).
        let (broker, _tablet_rx, _host) = broker_with_tablet(101).await;
        let tx = {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.court_matches.insert(101, brief(7));
            ns.tablets.get(&101).unwrap().clone()
        };
        store_court_state(&broker, "ns1", 101, r#"{"pause":true}"#.into(), &tx).await;
        let zu_gross = format!(r#"{{"blob":"{}"}}"#, "x".repeat(MAX_STATE_LEN));
        store_court_state(&broker, "ns1", 101, zu_gross.clone(), &tx).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            assert_eq!(
                ns.court_state.get(&101).map(String::as_str),
                Some(r#"{"pause":true}"#),
                "der vorige Stand bleibt"
            );
            assert_eq!(
                ns.state_deckel_gemeldet.get(&101),
                Some(&7),
                "gemeldet für das Spiel am Feld"
            );
            // Je Feld und Spiel nur einmal — nicht bei jedem Punkt.
            assert!(!ns.melde_state_ueber_deckel("ns1", 101, 1, "Test"));
            ns.court_matches.insert(101, brief(8));
            assert!(ns.melde_state_ueber_deckel("ns1", 101, 1, "Test"));
        }

        // Ein Fremder ohne das Feld erzeugt keine Meldung (und keine Logzeile).
        let (fremd, _rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut("ns1").unwrap().state_deckel_gemeldet.clear();
        }
        store_court_state(&broker, "ns1", 101, zu_gross, &fremd).await;
        let map = broker.namespaces.lock().await;
        assert!(map["ns1"].state_deckel_gemeldet.is_empty());
    }

    #[tokio::test]
    async fn host_spiegel_ueber_deckel_wird_geloggt() {
        // Derselbe Deckel gilt für den Spiegel des Turnier-PCs (LAN-Tablets
        // im Betrieb LAN+Cloud) — auch dort nicht mehr still.
        let (broker, _tablet_rx, host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.court_matches.insert(101, brief(7));
            ns.set_court_state(101, r#"{"pause":true}"#.into());
        }
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoreUpdate {
                court_id: 101,
                match_id: 7,
                sets: vec![SetAb { a: 3, b: 1 }],
                state: Some("x".repeat(MAX_STATE_LEN + 1)),
            },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        let ns = &map["ns1"];
        assert_eq!(
            ns.court_state.get(&101).map(String::as_str),
            Some(r#"{"pause":true}"#)
        );
        assert_eq!(ns.state_deckel_gemeldet.get(&101), Some(&7));
        // Der Satzstand kommt trotzdem an — nur der Zustand fällt weg.
        assert_eq!(ns.court_scores.get(&101), Some(&vec![SetAb { a: 3, b: 1 }]));
    }

    #[tokio::test]
    async fn monitor_state_traegt_schlanken_stand() {
        // Vorher reichte das Relay den vollen Tablet-Stand an jeden
        // Cloud-Monitor: 50 Undo-Stände, das Ballwechsel-Protokoll und die
        // Karten-Ereignisse. Der Turnier-PC verschlankt im LAN längst
        // (Spec tablet-stand-robust, AK14).
        let (broker, _tablet_rx, _host) = broker_with_tablet(101).await;
        let tx = {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.court_matches.insert(101, brief(7));
            ns.tablets.get(&101).unwrap().clone()
        };
        let voll = r#"{"match":{"matchId":7},"serving":{"team":"a"},"history":[{"rl":[[3],false]}],"rallyLog":{"sets":[]},"events":[{"kind":"card_red"}]}"#;
        store_court_state(&broker, "ns1", 101, voll.into(), &tx).await;

        let mut map = broker.namespaces.lock().await;
        let ns = map.get_mut("ns1").unwrap();
        let anzeige = build_monitor_state(ns, 101)
            .court_state
            .expect("Stand am Feld");
        let v: serde_json::Value = serde_json::from_str(&anzeige).unwrap();
        for weg in ["history", "rallyLog", "events"] {
            assert!(v.get(weg).is_none(), "{weg} geht nicht an Monitore");
        }
        assert_eq!(v["serving"]["team"], "a", "der Aufschlag schon");
        // Ein übernehmendes Tablet bekommt weiterhin ALLES.
        assert_eq!(ns.court_state.get(&101).map(String::as_str), Some(voll));

        // Beim Match-Wechsel fallen beide Fassungen.
        ns.clear_court_state(101);
        assert!(build_monitor_state(ns, 101).court_state.is_none());
    }

    #[tokio::test]
    async fn ein_geaenderter_spielzustand_nudgt_genau_einmal() {
        // Pause, Behandlung und Aufschlag reisen im `state_sync` des Tablets.
        // Sie stehen nicht in der Übersicht, aber im Zustand des festen
        // Feld-Monitors — und sie stießen bisher gar nicht an: Sie erschienen
        // nur, wenn zufällig ein Score-Frame hinterherkam. Genau diesen
        // Zufalls-Träger nimmt die Entprellung von `forward_score` weg
        // (Review-Fund 20.08.2026).
        let (broker, _tablet_rx, _host) = broker_with_tablet(101).await;
        let tx = {
            let map = broker.namespaces.lock().await;
            map.get("ns1").unwrap().tablets.get(&101).unwrap().clone()
        };
        let (mon, mut mon_rx) = kanal_test();
        assert!(subscribe_monitor(&broker, "ns1", Some(101), &mon).await);

        store_court_state(&broker, "ns1", 101, "{\"pause\":true}".into(), &tx).await;
        assert!(mon_rx.try_recv().is_ok(), "die begonnene Pause stößt an");

        store_court_state(&broker, "ns1", 101, "{\"pause\":true}".into(), &tx).await;
        assert!(
            mon_rx.try_recv().is_err(),
            "derselbe Zustand noch einmal: kein Anstoß"
        );

        store_court_state(&broker, "ns1", 101, "{\"pause\":false}".into(), &tx).await;
        assert!(mon_rx.try_recv().is_ok(), "das Ende der Pause stößt an");
    }

    #[tokio::test]
    async fn ein_korrigierter_aufruf_zeitpunkt_nudgt() {
        // Gegenstück zu `dasselbe_match_erneut_nudgt_nicht`: Der
        // Aufruf-Zeitpunkt steht als `on_court_since_ms` in der Übersicht und
        // speist dort die Aufruf-Uhr. Ohne ihn im Vergleich blieb die Uhr bei
        // einem korrigierten Stempel bis zur Hart-Frist auf dem alten Wert —
        // und ohne diesen Test bliebe die Suite grün, wenn jemand die
        // Vergleichszeile wieder entfernt (Review-Fund 20.08.2026).
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.court_matches.insert(101, brief(7));
            ns.court_labels.insert(101, "Feld 1".into());
            ns.court_hall.insert(101, String::new());
            ns.court_on_court_since.insert(101, 1000);
        }
        register_host(&broker, "ns1", &host).await;
        let mut anzeige = uebersicht_anmelden(&broker, "ns1").await;

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(7),
                // Alles gleich — nur der Aufruf-Zeitpunkt ist korrigiert.
                on_court_since_ms: Some(2000),
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;

        let (court, _) = nudge_of(
            anzeige
                .try_recv()
                .expect("Anstoß bei korrigiertem Aufruf-Zeitpunkt"),
        );
        assert_eq!(court, 101);
    }

    #[tokio::test]
    async fn reassign_same_match_keeps_the_score() {
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.court_matches.insert(101, brief(7));
            ns.court_scores.insert(101, vec![SetAb { a: 21, b: 15 }]);
        }
        register_host(&broker, "ns1", &host).await;
        // Erneutes MatchAssigned fürs SELBE Match (Tablet-Reconnect) →
        // der gemerkte Satzstand bleibt erhalten.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(7),
                on_court_since_ms: Some(1000),
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;
        assert_eq!(
            broker.namespaces.lock().await["ns1"].court_scores.get(&101),
            Some(&vec![SetAb { a: 21, b: 15 }])
        );
        // Aufruf-Timer: der Host-Stempel wird übernommen (auch bei Reconnect).
        assert_eq!(
            broker.namespaces.lock().await["ns1"]
                .court_on_court_since
                .get(&101),
            Some(&1000)
        );
        // Echter Match-Wechsel → Satzstand zurückgesetzt, neuer Aufruf-Stempel.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(9),
                on_court_since_ms: Some(2000),
                host_sets: Vec::new(),
            },
            &host,
        )
        .await;
        let ns = broker.namespaces.lock().await;
        assert!(!ns["ns1"].court_scores.contains_key(&101));
        assert_eq!(ns["ns1"].court_on_court_since.get(&101), Some(&2000));
    }

    /// Host-Score-Spiegel (Turnier-Befund 13.08.2026): Im LAN(+Cloud)-Betrieb
    /// zählen die Tablets am Relay vorbei — der Host spiegelt den Stand per
    /// `HostFrame::ScoreUpdate`. Der Relay übernimmt ihn in den Anzeige-Cache
    /// (`court_scores` + `court_state`), weckt die Monitor-Abonnenten des
    /// Felds und `build_monitor_state` zeigt den Stand. Ein Nachzügler eines
    /// fremden Matches wird verworfen (Stale-Schutz wie beim Tablet-Weg).
    #[tokio::test]
    async fn host_score_mirror_fills_the_display_cache_and_nudges() {
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        let (mon_tx, mut mon_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.court_matches.insert(101, brief(7));
            ns.monitor_subs.entry(101).or_default().push(mon_tx);
        }
        register_host(&broker, "ns1", &host).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoreUpdate {
                court_id: 101,
                match_id: 7,
                sets: vec![SetAb { a: 21, b: 19 }, SetAb { a: 3, b: 1 }],
                state: Some(r#"{"matchId":7}"#.into()),
            },
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            let ns = &map["ns1"];
            assert_eq!(
                ns.court_scores.get(&101),
                Some(&vec![SetAb { a: 21, b: 19 }, SetAb { a: 3, b: 1 }])
            );
            assert_eq!(
                ns.court_state.get(&101),
                Some(&r#"{"matchId":7}"#.to_string())
            );
            let state = build_monitor_state(ns, 101);
            assert_eq!(
                state.match_info.expect("Match am Feld").sets,
                vec![SetAb { a: 21, b: 19 }, SetAb { a: 3, b: 1 }]
            );
        }
        assert!(mon_rx.try_recv().is_ok(), "Monitor-Abonnent wird geweckt");

        // Nachzügler eines fremden Matches → verworfen, Cache unangetastet.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoreUpdate {
                court_id: 101,
                match_id: 9,
                sets: vec![SetAb { a: 1, b: 0 }],
                state: Some(r#"{"matchId":9}"#.into()),
            },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        assert_eq!(
            map["ns1"].court_scores.get(&101),
            Some(&vec![SetAb { a: 21, b: 19 }, SetAb { a: 3, b: 1 }]),
            "fremdes Match verändert den Stand nicht"
        );
        assert_eq!(
            map["ns1"].court_state.get(&101),
            Some(&r#"{"matchId":7}"#.to_string()),
            "fremdes Match verändert den Zustand nicht"
        );
    }

    /// Zwei Schutzregeln des Host-Spiegels (Review-Befunde zum v0.9.200-Fix):
    /// (a) Ein LEERER Spiegel (Host ohne lokalen Stand, z. B. frisch
    /// ersetzter Turnier-PC, dessen `live-scores.json` nicht mitreist) darf
    /// einen vorhandenen Live-Stand eines Cloud-Tablets nicht auf 0:0
    /// zurückwerfen. (b) Ein `court_state`, dessen EINGEBETTETE Match-ID
    /// (`match.matchId`) nicht zum gemeldeten Match passt (Host-Cache nach
    /// Court-Move noch nicht geleert), wird verworfen — dieselbe Prüfung,
    /// die `store_court_state` beim direkten Tablet-Weg macht.
    #[tokio::test]
    async fn host_score_mirror_guards_against_empty_and_stale_payloads() {
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.court_matches.insert(101, brief(7));
            // Live-Stand eines zählenden Cloud-Tablets.
            ns.court_scores.insert(101, vec![SetAb { a: 11, b: 9 }]);
            ns.court_state
                .insert(101, r#"{"match":{"matchId":7},"a":11}"#.into());
        }
        register_host(&broker, "ns1", &host).await;

        // (a) Leerer Spiegel → Live-Stand bleibt unangetastet.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoreUpdate {
                court_id: 101,
                match_id: 7,
                sets: vec![],
                state: None,
            },
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            assert_eq!(
                map["ns1"].court_scores.get(&101),
                Some(&vec![SetAb { a: 11, b: 9 }]),
                "leerer Spiegel wirft den Live-Stand nicht auf 0:0 zurück"
            );
        }

        // (b) State mit fremder eingebetteter Match-ID → sets übernommen,
        // state verworfen (der alte, korrekte State bleibt stehen).
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoreUpdate {
                court_id: 101,
                match_id: 7,
                sets: vec![SetAb { a: 12, b: 9 }],
                state: Some(r#"{"match":{"matchId":6},"a":21}"#.into()),
            },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        assert_eq!(
            map["ns1"].court_scores.get(&101),
            Some(&vec![SetAb { a: 12, b: 9 }]),
            "plausible Sätze werden übernommen"
        );
        assert_eq!(
            map["ns1"].court_state.get(&101),
            Some(&r#"{"match":{"matchId":7},"a":11}"#.to_string()),
            "State eines fremden Matches wird verworfen"
        );
    }

    #[tokio::test]
    async fn meetingpoint_stand_wird_je_halle_ausgeliefert_und_ack_durchgereicht() {
        // Spec meetingpoint-spielbereit: Der Host pusht den Gesamtstand, die
        // Seite bekommt nur ihre Halle; der Check-in-Ack erreicht die
        // wartende Anfrage unverändert.
        use relay_proto::{MeetingpointView, MpPartie};
        let broker = Broker::new("x".into());
        let (host, _host_rx) = kanal_test();
        register_host(&broker, "ns1", &host).await;
        let partie = |id: i64, halle: &str| MpPartie {
            match_id: id,
            halle: halle.into(),
            label: String::new(),
            called_at_ms: 0,
            plaetze: Vec::new(),
            bereit: false,
            ohne_sr: false,
            sr_noetig: false,
            feld_frei_ms: None,
            feld_frei_unsicher: false,
            aufgerufen_feld: None,
            ar: None,
        };
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::Meetingpoint {
                view: MeetingpointView {
                    enabled: true,
                    hallen: vec!["Halle A".into(), "Halle B".into()],
                    partien: vec![partie(1, "Halle A"), partie(2, "Halle B")],
                    ..Default::default()
                },
            },
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            let a = map["ns1"].meetingpoint.fuer_halle("Halle A");
            assert_eq!(a.partien.len(), 1);
            assert_eq!(a.partien[0].match_id, 1);
            assert!(map["ns1"].meetingpoint.fuer_halle("").halle_waehlen);
        }
        // Der AR-Name wird wie alle Texte gedeckelt (ADR 0080, Security M4).
        let mut lang = partie(3, "Halle A");
        lang.ar = Some("x".repeat(MAX_MP_TEXT + 50));
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::Meetingpoint {
                view: MeetingpointView {
                    enabled: true,
                    partien: vec![lang],
                    ..Default::default()
                },
            },
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            let ar = map["ns1"].meetingpoint.partien[0].ar.clone().unwrap();
            assert_eq!(ar.chars().count(), MAX_MP_TEXT);
        }
        let (ack_tx, ack_rx) = oneshot::channel();
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut("ns1").unwrap().pending.insert(9, ack_tx);
        }
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MeetingpointAck {
                req_id: 9,
                ok: false,
                error: Some("andere Halle".into()),
            },
            &host,
        )
        .await;
        let r = ack_rx.await.unwrap();
        assert!(!r.ok);
        assert_eq!(r.error.as_deref(), Some("andere Halle"));
    }

    #[tokio::test]
    async fn result_ack_resolves_the_pending_request() {
        let broker = Broker::new("x".into());
        let (ack_tx, ack_rx) = oneshot::channel();
        let (host, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.pending.insert(5, ack_tx);
        }
        register_host(&broker, "ns1", &host).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ResultAck {
                req_id: 5,
                ok: true,
                error: None,
                permanent: false,
                superseded: false,
            },
            &host,
        )
        .await;
        assert_eq!(ack_rx.await.unwrap(), ResultResponse::ok());
    }

    /// Nettostart beim ersten Aufschlag: Der Relay reicht `playStarted`
    /// unverändert an den Host — auch beim Stand 0:0, der für die Anzeige
    /// nichts Neues ist.
    #[tokio::test]
    async fn spielbeginn_reist_zum_host() {
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
        }
        forward_score(&broker, "ns1", 101, 0, 0, vec![], 0, true, &tablet_tx).await;
        let msg = host_rx.try_recv().expect("Score an den Host");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let parsed: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        assert!(matches!(
            parsed,
            RelayFrame::ScoreUpdate {
                play_started: true,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn score_from_tablet_is_forwarded_to_the_host() {
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        // Der Sender muss als aktives Tablet des Felds eingetragen sein —
        // nur der aktuelle Halter darf Scores liefern (is_holder).
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
        }
        forward_score(&broker, "ns1", 101, 11, 9, vec![], 0, false, &tablet_tx).await;
        let msg = host_rx.try_recv().expect("Host bekommt den Score");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let parsed: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        assert_eq!(
            parsed,
            RelayFrame::ScoreUpdate {
                court_id: 101,
                court_label: String::new(),
                score_a: 11,
                score_b: 9,
                sets_history: vec![],
                match_id: 0,
                play_started: false,
            }
        );
    }

    #[tokio::test]
    async fn der_relay_haelt_keine_zettel_vor() {
        // ADR 0039: Der Relay ist Briefträger, nicht Speicher. Beim
        // Punktverlauf ist das eine Frage des Mobilfunk-Budgets — beim
        // Zettel zusätzlich eine des Datenschutzes: Er trägt Namen UND
        // Sanktionsdaten. Ohne Host gibt es 503 und kein Dokument.
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;
        let broker2 = broker.clone();

        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let warten = tokio::spawn(async move {
            tl_scoresheet_route(
                State(broker2),
                headers,
                Path("42".to_string()),
                axum::extract::Query(SheetQuery::default()),
            )
            .await
        });

        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let frame: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        let RelayFrame::ScoresheetRequest {
            req_id, match_ids, ..
        } = frame
        else {
            panic!("ScoresheetRequest erwartet, war: {frame:?}")
        };
        assert_eq!(match_ids, vec![42]);

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoresheetData {
                req_id,
                found: true,
                html: "<!doctype html><html></html>".to_string(),
            },
            &host,
        )
        .await;
        let antwort = warten.await.unwrap();
        assert_eq!(antwort.status(), StatusCode::OK);

        // Host trennt sich — der nächste Abruf liefert 503 und KEIN
        // zwischengespeichertes Dokument.
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.host = None;
        }
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let antwort = tl_scoresheet_route(
            State(broker.clone()),
            headers,
            Path("42".to_string()),
            axum::extract::Query(SheetQuery::default()),
        )
        .await;
        assert_eq!(antwort.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(antwort.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&body).contains("doctype"),
            "kein zwischengespeichertes Dokument"
        );
    }

    /// Die Statuscodes des Zettel-Abrufs, nach dem Vorbild von
    /// `timeline_without_recording_yields_404_and_foreign_token_is_rejected`.
    ///
    /// Wichtig ist die Unterscheidung 401/503: **401 nur bei verbundenem
    /// Host mit unbekanntem Token.** Ein fremder Bearer ohne
    /// `tl_index`-Eintrag bekommt bewusst 503 — sonst kostete ein
    /// Netzwackler jedem Gerät seine Kopplung.
    #[tokio::test]
    async fn zettel_ohne_aufzeichnung_gibt_404_und_fremder_token_wird_abgewiesen() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;

        // Fremder Bearer, dem Relay unbekannt → 503, und der Host wird
        // gar nicht erst behelligt.
        let mut fremd = axum::http::HeaderMap::new();
        fremd.insert(header::AUTHORIZATION, "Bearer fremd".parse().unwrap());
        let antwort = tl_scoresheet_route(
            State(broker.clone()),
            fremd,
            Path("42".to_string()),
            axum::extract::Query(SheetQuery::default()),
        )
        .await;
        assert_eq!(antwort.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(host_rx.try_recv().is_err(), "kein Frame beim Host");

        // Bekannter Zugang, aber der Host kennt keine Aufzeichnung → 404.
        let broker2 = broker.clone();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let warten = tokio::spawn(async move {
            tl_scoresheet_route(
                State(broker2),
                headers,
                Path("42".to_string()),
                axum::extract::Query(SheetQuery::default()),
            )
            .await
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(txt) = msg else {
            panic!("Text-Frame erwartet")
        };
        let RelayFrame::ScoresheetRequest { req_id, .. } =
            serde_json::from_str(txt.as_str()).unwrap()
        else {
            panic!("ScoresheetRequest erwartet")
        };
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoresheetData {
                req_id,
                found: false,
                html: String::new(),
            },
            &host,
        )
        .await;
        assert_eq!(warten.await.unwrap().status(), StatusCode::NOT_FOUND);
    }

    /// Ein überlanges Dokument wird zur ehrlichen Fehlanzeige statt zum
    /// Speicherfresser — wie beim Punktverlauf.
    #[tokio::test]
    async fn ein_ueberlanger_zettel_wird_zur_fehlanzeige() {
        let (broker, mut host_rx, host) = broker_with_tl_device("token").await;
        let broker2 = broker.clone();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer token".parse().unwrap());
        let warten = tokio::spawn(async move {
            tl_scoresheet_route(
                State(broker2),
                headers,
                Path("42".to_string()),
                axum::extract::Query(SheetQuery::default()),
            )
            .await
        });
        let msg = tokio::time::timeout(Duration::from_secs(2), host_rx.recv())
            .await
            .expect("keine Anfrage beim Host")
            .expect("Kanal zu");
        let Message::Text(txt) = msg else {
            panic!("Text-Frame erwartet")
        };
        let RelayFrame::ScoresheetRequest { req_id, .. } =
            serde_json::from_str(txt.as_str()).unwrap()
        else {
            panic!("ScoresheetRequest erwartet")
        };

        let riesig = "x".repeat(MAX_SCORESHEET_HTML_LEN + 1);
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::ScoresheetData {
                req_id,
                found: true,
                html: riesig,
            },
            &host,
        )
        .await;
        let antwort = warten.await.unwrap();
        assert_eq!(
            antwort.status(),
            StatusCode::NOT_FOUND,
            "überlanges Dokument wird zur Fehlanzeige, nicht durchgereicht"
        );
    }

    #[test]
    fn zu_viele_kennungen_werden_vor_der_arbeit_abgewiesen() {
        assert_eq!(parse_sheet_ids("42"), Some(vec![42]));
        assert_eq!(parse_sheet_ids("41, 42,43"), Some(vec![41, 42, 43]));
        // Genau am Deckel noch gut …
        let genau: String = (1..=relay_proto::MAX_SHEETS_PER_DOC)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_sheet_ids(&genau).is_some());
        // … einer mehr wird abgewiesen, bevor irgendetwas gesucht wird.
        let zu_viele: String = (1..=relay_proto::MAX_SHEETS_PER_DOC + 1)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_sheet_ids(&zu_viele).is_none());
        // Unfug ebenso.
        assert!(parse_sheet_ids("").is_none());
        assert!(parse_sheet_ids("0").is_none());
        assert!(parse_sheet_ids("-5").is_none());
        assert!(parse_sheet_ids("42,abc").is_none());
        assert!(parse_sheet_ids("../../etc").is_none());
    }

    #[tokio::test]
    async fn zettel_ereignisse_werden_verbatim_durchgereicht_und_gedeckelt() {
        // ADR 0037: Der Relay ist auch hier nur Briefträger — er prüft
        // Gültigkeit, Halter, Stale und die EIGENEN Deckel des Zettels,
        // deutet aber nichts und hält nichts vor.
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(9));
        }

        let karte = relay_proto::MatchEvent {
            id: "a1b2c3d4e5f6".into(),
            seq: 1,
            set: 1,
            after_n: 7,
            score_a: 5,
            score_b: 3,
            ts_ms: 1_755_600_000_000,
            kind: relay_proto::EventKind::CardRed,
            team: 1,
            player: 0,
            receiver_team: 0,
            receiver_player: 0,
            phase: relay_proto::Phase::Play,
            retracts: String::new(),
        };

        // Verbatim durch, unverändert.
        forward_match_event(&broker, "ns1", 101, 9, karte.clone(), &tablet_tx).await;
        let Message::Text(txt) = host_rx.try_recv().expect("Ereignis erreicht den Host") else {
            panic!("Text-Frame erwartet")
        };
        let parsed: RelayFrame = serde_json::from_str(txt.as_str()).unwrap();
        assert_eq!(
            parsed,
            RelayFrame::MatchEvent {
                court_id: 101,
                match_id: 9,
                event: karte.clone(),
            }
        );

        // Fremdes Match (Stale, HM-03) → verworfen. Bei Sanktionsdaten
        // wiegt das schwerer als beim Punktverlauf: eine Karte am falschen
        // Spiel ist eine Falschbeschuldigung im Archiv.
        forward_match_event(&broker, "ns1", 101, 7, karte.clone(), &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "Stale-Ereignis verworfen");

        // Ungültiges Ereignis → verworfen, ohne den Host zu behelligen.
        let mut kaputt = karte.clone();
        kaputt.team = 9;
        forward_match_event(&broker, "ns1", 101, 9, kaputt, &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "ungültiges Ereignis verworfen");

        // Gültiger Abgleich fließt …
        forward_match_event_sync(&broker, "ns1", 101, 9, vec![karte.clone()], &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_ok(),
            "gültiger Abgleich erreicht den Host"
        );

        // … ein überzähliger wird verworfen (MAX_EVENTS_PER_MATCH) …
        let zu_viele: Vec<relay_proto::MatchEvent> = (0..=relay_proto::MAX_EVENTS_PER_MATCH)
            .map(|i| relay_proto::MatchEvent {
                id: format!("{i:04x}"),
                ..karte.clone()
            })
            .collect();
        forward_match_event_sync(&broker, "ns1", 101, 9, zu_viele, &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_err(),
            "überzähliger Abgleich verworfen"
        );

        // … und ein überlanger ebenso (MAX_SHEET_LEN). Der Deckel greift
        // erst bei absurden Zahlenwerten — mit realistischen bindet der
        // Zähl-Deckel zuerst (gemessen in E2).
        let zu_gross: Vec<relay_proto::MatchEvent> = (0..relay_proto::MAX_EVENTS_PER_MATCH)
            .map(|i| relay_proto::MatchEvent {
                id: format!("{i:032x}"),
                seq: i64::MAX,
                ts_ms: u64::MAX,
                kind: relay_proto::EventKind::Retract,
                retracts: "a".repeat(relay_proto::MAX_EVENT_ID_LEN),
                ..karte.clone()
            })
            .collect();
        assert!(
            relay_proto::match_events_valid(&zu_gross),
            "Fixture muss den Zähl-Deckel einhalten, sonst prüft der Größen-Deckel nichts"
        );
        assert!(
            serde_json::to_string(&zu_gross).unwrap().len() > relay_proto::MAX_SHEET_LEN,
            "Fixture reißt den Größen-Deckel nicht — der Test prüft den Pfad nicht"
        );
        forward_match_event_sync(&broker, "ns1", 101, 9, zu_gross, &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "überlanger Abgleich verworfen");
    }

    #[tokio::test]
    async fn nur_der_halter_darf_zettel_ereignisse_schreiben() {
        // Sanktionsdaten dürfen erst recht nicht von einem verdrängten
        // Tablet kommen: Der Halter-Filter ist derselbe wie beim Rally.
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (halter_tx, _halter_rx) = kanal_test();
        let (fremd_tx, _fremd_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, halter_tx.clone());
            ns.court_matches.insert(101, brief(9));
        }
        let karte = relay_proto::MatchEvent {
            id: "ff01".into(),
            seq: 1,
            set: 1,
            after_n: 0,
            score_a: 0,
            score_b: 0,
            ts_ms: 1,
            kind: relay_proto::EventKind::CardYellow,
            team: 0,
            player: 0,
            receiver_team: 0,
            receiver_player: 0,
            phase: relay_proto::Phase::Play,
            retracts: String::new(),
        };
        // Das verdrängte Tablet kommt nicht durch …
        forward_match_event(&broker, "ns1", 101, 9, karte.clone(), &fremd_tx).await;
        forward_match_event_sync(&broker, "ns1", 101, 9, vec![karte.clone()], &fremd_tx).await;
        assert!(host_rx.try_recv().is_err(), "Nicht-Halter abgewiesen");
        // … der Halter schon.
        forward_match_event(&broker, "ns1", 101, 9, karte, &halter_tx).await;
        assert!(host_rx.try_recv().is_ok(), "Halter kommt durch");
    }

    #[tokio::test]
    async fn rally_is_forwarded_verbatim_and_oversized_sync_dropped() {
        // Punktverlauf (ADR 0014): Der Relay ist Briefträger — ein Rally
        // des aktiven Halters mit passender matchId geht 1:1 an den Host;
        // ein Sync jenseits der geteilten Deckel wird verworfen.
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(9));
        }
        forward_rally(&broker, "ns1", 101, 9, 1, 1, "A".into(), 1, 0, &tablet_tx).await;
        let Message::Text(t) = host_rx.try_recv().expect("Rally erreicht den Host") else {
            panic!("Text-Frame erwartet")
        };
        let parsed: RelayFrame = serde_json::from_str(t.as_str()).unwrap();
        assert_eq!(
            parsed,
            RelayFrame::Rally {
                court_id: 101,
                match_id: 9,
                set: 1,
                n: 1,
                winner: "A".into(),
                score_a: 1,
                score_b: 0,
            }
        );
        // Fremdes Match (Stale, HM-03) → verworfen.
        forward_rally(&broker, "ns1", 101, 7, 1, 2, "A".into(), 2, 0, &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "Stale-Rally verworfen");
        // Gültiger Sync fließt …
        let timeline = relay_proto::MatchTimeline {
            sets: vec![relay_proto::TimelineSet {
                start_a: 0,
                start_b: 0,
                points: "AB".into(),
            }],
            ..Default::default()
        };
        forward_rally_sync(&broker, "ns1", 101, 9, timeline, &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_ok(),
            "gültiger Sync erreicht den Host"
        );
        // … ein überlanger nicht (Deckel MAX_RALLIES_PER_SET greift über
        // is_valid, bevor irgendetwas transportiert wird).
        let zu_lang = relay_proto::MatchTimeline {
            sets: vec![relay_proto::TimelineSet {
                start_a: 0,
                start_b: 0,
                points: "A".repeat(relay_proto::MAX_RALLIES_PER_SET + 1),
            }],
            ..Default::default()
        };
        forward_rally_sync(&broker, "ns1", 101, 9, zu_lang, &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "überlanger Sync verworfen");
    }

    /// Spec tablet-stand-robust, Regel D: Der komplette Abgleich für das
    /// Spiel, das eben vom Feld ging, kommt noch durch — auch wenn das Feld
    /// schon neu belegt ist. Einzelne Ballwechsel und Einzel-Ereignisse
    /// nicht, ein fremdes Spiel nicht, und nach dem Fenster nichts mehr.
    #[tokio::test]
    async fn relay_reicht_sync_fuers_vormatch_im_fenster_durch() {
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx.clone());
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(7));
        }
        let verlauf = || relay_proto::MatchTimeline {
            sets: vec![relay_proto::TimelineSet {
                start_a: 0,
                start_b: 0,
                points: "AAB".into(),
            }],
            finished: true,
            ..Default::default()
        };
        let karte = || relay_proto::MatchEvent {
            id: "ff01".into(),
            seq: 1,
            set: 1,
            after_n: 2,
            score_a: 2,
            score_b: 0,
            ts_ms: 1_755_600_000_000,
            kind: relay_proto::EventKind::CardYellow,
            team: 1,
            player: 0,
            receiver_team: 0,
            receiver_player: 0,
            phase: relay_proto::Phase::Play,
            retracts: String::new(),
        };

        // Der Host räumt das Feld (Ergebnis ist da).
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchCleared {
                court_id: 101,
                court_label: String::new(),
                hall: String::new(),
            },
            &host_tx,
        )
        .await;
        while host_rx.try_recv().is_ok() {}
        let frame = |m: Message| -> RelayFrame {
            match m {
                Message::Text(s) => serde_json::from_str(&s).expect("RelayFrame"),
                anderes => panic!("kein Text-Frame: {anderes:?}"),
            }
        };

        forward_rally_sync(&broker, "ns1", 101, 7, verlauf(), &tablet_tx).await;
        assert!(
            matches!(
                frame(host_rx.try_recv().expect("Verlauf des Vor-Spiels")),
                RelayFrame::RallySync { match_id: 7, .. }
            ),
            "kompletter Verlauf kommt durch"
        );
        forward_match_event_sync(&broker, "ns1", 101, 7, vec![karte()], &tablet_tx).await;
        assert!(
            matches!(
                frame(host_rx.try_recv().expect("Ereignisse des Vor-Spiels")),
                RelayFrame::MatchEventSync { match_id: 7, .. }
            ),
            "kompletter Ereignis-Abgleich kommt durch"
        );

        // Einzel-Frames bekommen das Fenster nicht.
        forward_rally(&broker, "ns1", 101, 7, 1, 4, "A".into(), 3, 1, &tablet_tx).await;
        forward_match_event(&broker, "ns1", 101, 7, karte(), &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_err(),
            "Einzel-Frames bleiben verworfen"
        );

        // Ein fremdes Spiel auch nicht.
        forward_rally_sync(&broker, "ns1", 101, 8, verlauf(), &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "fremdes Spiel verworfen");

        // Neu belegtes Feld: Das Fenster des Vor-Spiels bleibt offen.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(9),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host_tx,
        )
        .await;
        while host_rx.try_recv().is_ok() {}
        forward_rally_sync(&broker, "ns1", 101, 7, verlauf(), &tablet_tx).await;
        assert!(host_rx.try_recv().is_ok(), "auch bei neu belegtem Feld");

        // Wechselt das Feld direkt von 9 auf 10, ist 9 das Vor-Spiel —
        // und 7 ist draußen.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchAssigned {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
                match_brief: brief(10),
                on_court_since_ms: None,
                host_sets: Vec::new(),
            },
            &host_tx,
        )
        .await;
        while host_rx.try_recv().is_ok() {}
        forward_rally_sync(&broker, "ns1", 101, 9, verlauf(), &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_ok(),
            "direkter Wechsel merkt das Vor-Spiel"
        );
        forward_rally_sync(&broker, "ns1", 101, 7, verlauf(), &tablet_tx).await;
        assert!(
            host_rx.try_recv().is_err(),
            "das vorletzte Spiel ist draußen"
        );

        // Fenster abgelaufen → verworfen.
        {
            let mut map = broker.namespaces.lock().await;
            let alt = std::time::Instant::now()
                .checked_sub(VOR_MATCH_FENSTER + Duration::from_secs(1))
                .expect("Instant weit genug in der Vergangenheit");
            map.get_mut("ns1").unwrap().vor_match.insert(101, (9, alt));
        }
        forward_rally_sync(&broker, "ns1", 101, 9, verlauf(), &tablet_tx).await;
        forward_match_event_sync(&broker, "ns1", 101, 9, vec![karte()], &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "nach dem Fenster verworfen");
    }

    /// Ein erneutes `MatchAssigned` fürs SELBE Spiel (Reconnect,
    /// SR-Umbesetzung) verschiebt das Vor-Spiel nicht.
    #[tokio::test]
    async fn gleiches_match_erneut_zugewiesen_laesst_vormatch_stehen() {
        let broker = Broker::new("x".into());
        let (host_tx, _host_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx.clone());
            ns.court_matches.insert(101, brief(7));
        }
        for id in [9, 9] {
            handle_host_frame(
                &broker,
                "ns1",
                HostFrame::MatchAssigned {
                    court_id: 101,
                    court_label: "Feld 1".into(),
                    hall: String::new(),
                    match_brief: brief(id),
                    on_court_since_ms: None,
                    host_sets: Vec::new(),
                },
                &host_tx,
            )
            .await;
        }
        assert_eq!(
            broker.namespaces.lock().await["ns1"]
                .vor_match
                .get(&101)
                .map(|v| v.0),
            Some(7)
        );
    }

    #[tokio::test]
    async fn score_for_foreign_match_is_dropped() {
        // Stale-Filter (A4, Turnier-Befund HM-03): Das Feld hat Match 9,
        // ein hängengebliebenes Tablet meldet noch Match 7 → Score wird
        // weder gecacht noch an den Host weitergereicht. Mit passender
        // (oder ohne) matchId fließt er normal.
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(9));
        }
        forward_score(&broker, "ns1", 101, 14, 16, vec![], 7, false, &tablet_tx).await;
        assert!(host_rx.try_recv().is_err(), "fremder Match-Score verworfen");
        assert!(
            !broker.namespaces.lock().await["ns1"]
                .court_scores
                .contains_key(&101),
            "Cache bleibt leer"
        );
        // Passende matchId → normal verarbeitet.
        forward_score(&broker, "ns1", 101, 1, 0, vec![], 9, false, &tablet_tx).await;
        assert!(host_rx.try_recv().is_ok(), "passender Score fließt");
        assert!(broker.namespaces.lock().await["ns1"]
            .court_scores
            .contains_key(&101));
    }

    #[tokio::test]
    async fn state_sync_for_foreign_match_is_dropped() {
        // Stale-Filter (A4): Ein state_sync des ALTEN Matches darf den
        // beim Match-Wechsel geleerten court_state nicht wieder befüllen.
        let broker = Broker::new("x".into());
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.tablets.insert(101, tablet_tx.clone());
            ns.court_matches.insert(101, brief(9));
        }
        let stale = r#"{"match":{"matchId":7},"finished":false}"#.to_string();
        store_court_state(&broker, "ns1", 101, stale, &tablet_tx).await;
        assert!(
            !broker.namespaces.lock().await["ns1"]
                .court_state
                .contains_key(&101),
            "alter Match-State verworfen"
        );
        let current = r#"{"match":{"matchId":9},"finished":false}"#.to_string();
        store_court_state(&broker, "ns1", 101, current, &tablet_tx).await;
        assert!(broker.namespaces.lock().await["ns1"]
            .court_state
            .contains_key(&101));
    }

    #[tokio::test]
    async fn score_after_match_cleared_is_dropped() {
        // A4-Review-Befund: Nach MatchCleared (Feld frei, kein Eintrag in
        // court_matches) ist ein Frame MIT Match-ID ein Nachzügler des
        // alten Spiels — er darf den geleerten Cache nicht neu befüllen.
        // Nur matchId 0 (alte Tablet-Seite) läuft weiter durch.
        let broker = Broker::new("x".into());
        let (tablet_tx, _tablet_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.tablets.insert(101, tablet_tx.clone());
            // KEIN court_matches-Eintrag — wie nach MatchCleared.
        }
        forward_score(&broker, "ns1", 101, 21, 15, vec![], 7, false, &tablet_tx).await;
        let stale = r#"{"match":{"matchId":7}}"#.to_string();
        store_court_state(&broker, "ns1", 101, stale, &tablet_tx).await;
        let map = broker.namespaces.lock().await;
        assert!(!map["ns1"].court_scores.contains_key(&101));
        assert!(!map["ns1"].court_state.contains_key(&101));
    }

    #[test]
    fn second_host_for_a_namespace_is_refused_while_first_is_live() {
        // R4: Ein LEBENDIGER Host wird nie verdrängt — der zweite
        // Verbindungsversuch (z. B. versehentlich zweiter Master mit
        // derselben install_id) wird abgewiesen.
        let mut ns = Namespace::new();
        let (tx1, _rx1) = kanal_test();
        let (tx2, _rx2) = kanal_test();
        assert!(matches!(
            try_claim_host(&mut ns, &tx1, 1_000_000),
            HostClaim::Accepted { superseded: false }
        ));
        // 5 s später (Host hat gerade gepongt): Abweisung.
        ns.host_last_seen = 1_000_000;
        assert!(matches!(
            try_claim_host(&mut ns, &tx2, 1_005_000),
            HostClaim::Refused
        ));
        assert!(ns.host.as_ref().unwrap().same_channel(&tx1));
    }

    #[test]
    fn silent_host_is_superseded_after_stale_timeout() {
        // Zombie-Ablösung (Turnier-Befund 19.07.: tote TCP-Verbindung
        // hielt den Slot 17 Minuten): Ist der Inhaber ≥ HOST_STALE stumm,
        // übernimmt die neue Verbindung.
        let mut ns = Namespace::new();
        let (tx1, _rx1) = kanal_test();
        let (tx2, _rx2) = kanal_test();
        try_claim_host(&mut ns, &tx1, 1_000_000);
        let stale_ms = HOST_STALE.as_millis() as u64;
        // 1 ms UNTER der Schwelle: noch abgewiesen (Grenze ist `>=`).
        assert!(matches!(
            try_claim_host(&mut ns, &tx2, 1_000_000 + stale_ms - 1),
            HostClaim::Refused
        ));
        // Genau an der Schwelle: Übernahme.
        assert!(matches!(
            try_claim_host(&mut ns, &tx2, 1_000_000 + stale_ms),
            HostClaim::Accepted { superseded: true }
        ));
        assert!(
            ns.host.as_ref().unwrap().same_channel(&tx2),
            "neuer Host hält den Slot"
        );
    }

    #[test]
    fn superseded_connection_does_not_release_the_new_hosts_slot() {
        // Der wichtigste Korrektheits-Baustein der Ablösung: Stirbt die
        // verdrängte Alt-Verbindung SPÄTER, darf ihr Aufräumen den Slot
        // des neuen Hosts nicht leeren.
        let mut ns = Namespace::new();
        let (old_tx, _old_rx) = kanal_test();
        let (new_tx, _new_rx) = kanal_test();
        try_claim_host(&mut ns, &old_tx, 0);
        let stale_ms = HOST_STALE.as_millis() as u64;
        try_claim_host(&mut ns, &new_tx, stale_ms);
        // Alt-Verbindung stirbt und räumt auf → Slot bleibt beim neuen Host.
        assert!(!release_host_slot(&mut ns, &old_tx));
        assert!(ns.host.as_ref().unwrap().same_channel(&new_tx));
        // Der echte Inhaber gibt den Slot dagegen frei.
        assert!(release_host_slot(&mut ns, &new_tx));
        assert!(ns.host.is_none());
    }

    #[tokio::test]
    async fn frames_from_superseded_host_are_ignored() {
        // Eine verdrängte Alt-Verbindung, die wieder erwacht, darf den
        // Namespace-Zustand nicht mehr verändern (Sender-Guard).
        let (broker, _rx, host) = broker_with_tablet(101).await;
        let (old_host, _old_rx) = kanal_test();
        let accepted = handle_host_frame(
            &broker,
            "ns1",
            HostFrame::MatchCleared {
                court_id: 101,
                court_label: "Feld 1".into(),
                hall: String::new(),
            },
            &old_host,
        )
        .await;
        assert!(!accepted, "fremder/abgelöster Sender wird abgewiesen");
        // Der eingetragene Host bleibt unangetastet.
        assert!(broker.namespaces.lock().await["ns1"]
            .host
            .as_ref()
            .unwrap()
            .same_channel(&host));
    }

    #[test]
    fn host_frame_stamps_liveness() {
        // Konstanten-Beziehung der Stale-Erkennung: Ein gesunder Host
        // pongt alle HOST_PING — die Übernahme-Schwelle muss deutlich
        // darüber liegen, sonst würde ein lebendiger Host verdrängt.
        assert!(HOST_STALE >= HOST_PING * 3);
    }

    #[test]
    fn tablet_stale_invariant() {
        // Analog zum Host: Ein gesundes Tablet pongt alle TABLET_PING —
        // die Stale-Schwelle muss ≥ 3× darüber liegen (3 verpasste Pongs),
        // sonst würde ein lebendes (auch backgroundetes) Feld fälschlich
        // gedroppt.
        assert!(TABLET_STALE >= TABLET_PING * 3);
    }

    #[test]
    fn is_stale_grenzfaelle() {
        use tokio::time::{Duration, Instant};
        let t0 = Instant::now();
        let threshold = Duration::from_secs(15);
        // Knapp unter der Schwelle → noch lebendig (Grenze ist `>=`).
        let almost = t0 + threshold - Duration::from_millis(1);
        assert!(!is_stale(t0, almost, threshold));
        // Exakt an der Schwelle → tot.
        let exact = t0 + threshold;
        assert!(is_stale(t0, exact, threshold));
        // Deutlich darüber → tot.
        assert!(is_stale(
            t0,
            t0 + threshold + Duration::from_secs(5),
            threshold
        ));
    }

    #[test]
    fn gesundes_tablet_nicht_stale() {
        use tokio::time::{Duration, Instant};
        // Ein Tablet, dessen Stempel je Ping/Pong frisch bleibt (hier: erst
        // 4 s alt bei TABLET_STALE = 15 s), wird nie gedroppt.
        let now = Instant::now();
        let last = now - Duration::from_secs(4);
        assert!(!is_stale(last, now, TABLET_STALE));
    }

    /// Reconnect-Erkennung: Meldet sich DASSELBE Gerät erneut an einem
    /// belegten Feld, löst es seine tote Vorgänger-Session nahtlos ab —
    /// kein „Feld belegt" fürs eigene Gerät (Turnier-Feedback 18.07.2026:
    /// Tablet verlor nach Netz-Aussetzer den Stand an sein „fremdes" Ich).
    #[tokio::test]
    async fn same_device_reconnect_replaces_old_session() {
        let (broker, mut old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.tablet_devices.insert(101, "dev-x".into());
        }
        let (new_tx, _new_rx) = kanal_test();
        let res = attach_tablet(&broker, "ns1", 101, "dev-x", &new_tx).await;
        assert!(
            matches!(res, AttachResult::Active),
            "eigenes Gerät kommt sofort rein"
        );
        // Die alte Session wird gesperrt, damit sie nicht weiterzählt.
        let msg = old_rx
            .try_recv()
            .expect("alte Session bekommt SessionSuperseded");
        let Message::Text(t) = msg else {
            panic!("Text-Frame erwartet")
        };
        let parsed: ServerMsg = serde_json::from_str(t.as_str()).unwrap();
        assert_eq!(parsed, ServerMsg::SessionSuperseded);
    }

    /// Ein FREMDES Gerät sieht weiterhin „belegt" (Übernehmen-Dialog).
    #[tokio::test]
    async fn foreign_device_still_sees_occupied() {
        let (broker, mut old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut("ns1")
                .unwrap()
                .tablet_devices
                .insert(101, "dev-x".into());
        }
        let (new_tx, _new_rx) = kanal_test();
        let res = attach_tablet(&broker, "ns1", 101, "dev-anders", &new_tx).await;
        assert!(
            matches!(res, AttachResult::Occupied),
            "fremdes Gerät bleibt draußen"
        );
        assert!(old_rx.try_recv().is_err(), "alte Session bleibt aktiv");
    }

    /// A2 / ADR 0017: Wahrheitstabelle des Cloud-Pendants zu
    /// `reconnect_decision`. Autorität nach Slot-Halter (`tablet_devices`):
    /// gleicher Eintrag → Rückkehrer ist autoritativ; fremder Eintrag hängt am
    /// „hat gezählt".
    #[test]
    fn relay_reconnect_authoritative_truth_table() {
        // Feld frei → Rückkehrer ist die Wahrheit.
        assert!(relay_reconnect_authoritative("dev-a", None, false, false));
        // Gleicher tablet_devices-Eintrag (eigener Reclaim) → autoritativ,
        // auch wenn schon gezählt wurde.
        assert!(relay_reconnect_authoritative(
            "dev-a",
            Some("dev-a"),
            true,
            false
        ));
        // Fremder Halter, hat gezählt → Rückkehrer tritt zurück.
        assert!(!relay_reconnect_authoritative(
            "dev-a",
            Some("dev-b"),
            true,
            false
        ));
        // Fremder Halter, hat NICHT gezählt → Rückkehrer gewinnt.
        assert!(relay_reconnect_authoritative(
            "dev-a",
            Some("dev-b"),
            false,
            false
        ));
        // Finalisiert → nie überbügeln (StandDown), egal wer hält.
        assert!(!relay_reconnect_authoritative(
            "dev-a",
            Some("dev-a"),
            false,
            true
        ));
    }

    /// A2 / ADR 0017 (Wire-Ebene): Beim Reconnect DESSELBEN Geräts liefert der
    /// Relay ein `StateRestore` mit `authoritative=true` — der Reclaimer setzt
    /// seinen lokalen Stand durch.
    #[tokio::test]
    async fn same_device_reconnect_state_restore_is_authoritative() {
        let (broker, _old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.tablet_devices.insert(101, "dev-x".into());
            ns.court_state.insert(101, "{\"score\":\"7:5\"}".into());
        }
        let (new_tx, mut new_rx) = kanal_test();
        let res = attach_tablet(&broker, "ns1", 101, "dev-x", &new_tx).await;
        assert!(matches!(res, AttachResult::Active));
        // Unter den gesendeten Frames muss das StateRestore mit
        // authoritative=true sein.
        let mut saw_authoritative = false;
        while let Ok(Message::Text(t)) = new_rx.try_recv() {
            if let Ok(ServerMsg::StateRestore { authoritative, .. }) =
                serde_json::from_str::<ServerMsg>(t.as_str())
            {
                assert!(authoritative, "eigener Reclaim ist autoritativ");
                saw_authoritative = true;
            }
        }
        assert!(saw_authoritative, "StateRestore wurde gesendet");
    }

    /// A2 / ADR 0017 (Wire-Ebene): `ownership_active` im `StateRestore`
    /// spiegelt den durchgereichten Legacy-Schalter. Default (kein Legacy) →
    /// `ownership_active=true` (Tablet folgt der Autorität); Legacy an →
    /// `ownership_active=false` (Tablet nutzt seine rev-Logik).
    #[tokio::test]
    async fn state_restore_ownership_active_reflects_legacy_flag() {
        // Default: Ownership aktiv.
        let (broker, _old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.tablet_devices.insert(101, "dev-x".into());
            ns.court_state.insert(101, "{\"score\":\"7:5\"}".into());
        }
        let (tx, mut rx) = kanal_test();
        attach_tablet(&broker, "ns1", 101, "dev-x", &tx).await;
        let mut saw = false;
        while let Ok(Message::Text(t)) = rx.try_recv() {
            if let Ok(ServerMsg::StateRestore {
                ownership_active, ..
            }) = serde_json::from_str::<ServerMsg>(t.as_str())
            {
                assert!(ownership_active, "Default → Ownership aktiv");
                saw = true;
            }
        }
        assert!(saw, "StateRestore wurde gesendet");

        // Legacy an: der Relay meldet ownership_active=false.
        let (broker2, _old_rx2, _host2) = broker_with_tablet(101).await;
        {
            let mut map = broker2.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.reconnect_legacy_rev = true;
            ns.tablet_devices.insert(101, "dev-x".into());
            ns.court_state.insert(101, "{\"score\":\"7:5\"}".into());
        }
        let (tx2, mut rx2) = kanal_test();
        attach_tablet(&broker2, "ns1", 101, "dev-x", &tx2).await;
        let mut saw2 = false;
        while let Ok(Message::Text(t)) = rx2.try_recv() {
            if let Ok(ServerMsg::StateRestore {
                ownership_active, ..
            }) = serde_json::from_str::<ServerMsg>(t.as_str())
            {
                assert!(!ownership_active, "Legacy → Ownership inaktiv (rev)");
                saw2 = true;
            }
        }
        assert!(saw2, "StateRestore wurde gesendet");
    }

    /// A2 / ADR 0017 (Wire-Ebene): Ein `HostFrame::Courts` mit
    /// `reconnect_legacy_rev=true` schaltet den Namespace auf Legacy — der
    /// nächste Reconnect meldet dann `ownership_active=false`.
    #[tokio::test]
    async fn courts_frame_sets_namespace_legacy_flag() {
        let (broker, _old_rx, host) = broker_with_tablet(101).await;
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::Courts {
                courts: vec![],
                azure_tts: None,
                reconnect_legacy_rev: true,
            },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        assert!(
            map.get("ns1").unwrap().reconnect_legacy_rev,
            "Courts-Frame hat den Legacy-Schalter übernommen"
        );
    }

    /// A2 / ADR 0017, Regel b (Wire-Ebene): Trägt das zuletzt zugewiesene Match
    /// des Felds `finalized:true` (vom Host im MatchBrief hereingereicht), tritt
    /// selbst der eigene Reclaimer beim Reconnect zurück — `StateRestore` mit
    /// `authoritative=false`, damit das Hand-Ergebnis nicht überbügelt wird.
    #[tokio::test]
    async fn reconnect_stands_down_when_court_match_finalized() {
        let (broker, _old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.tablet_devices.insert(101, "dev-x".into());
            ns.court_state.insert(101, "{\"score\":\"21:19\"}".into());
            // Zuletzt zugewiesenes Match ist in BTP finalisiert.
            let mut finalized = brief(7);
            finalized.finalized = true;
            ns.court_matches.insert(101, finalized);
        }
        let (new_tx, mut new_rx) = kanal_test();
        let res = attach_tablet(&broker, "ns1", 101, "dev-x", &new_tx).await;
        assert!(matches!(res, AttachResult::Active));
        let mut saw_restore = false;
        while let Ok(Message::Text(t)) = new_rx.try_recv() {
            if let Ok(ServerMsg::StateRestore { authoritative, .. }) =
                serde_json::from_str::<ServerMsg>(t.as_str())
            {
                assert!(
                    !authoritative,
                    "finalisiertes Match → Rückkehrer tritt zurück"
                );
                saw_restore = true;
            }
        }
        assert!(saw_restore, "StateRestore wurde gesendet");
    }

    /// A2 / ADR 0017 (Wire-Ebene): Eine bewusste Übernahme (`take_over_court`)
    /// liefert `authoritative=false` — das übernehmende Tablet adoptiert den
    /// laufenden Stand statt ihn zu überschreiben.
    #[tokio::test]
    async fn take_over_state_restore_is_not_authoritative() {
        let (broker, _old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.get_mut("ns1").unwrap();
            ns.court_state.insert(101, "{\"score\":\"9:9\"}".into());
        }
        let (new_tx, mut new_rx) = kanal_test();
        take_over_court(&broker, "ns1", 101, "dev-neu", &new_tx).await;
        let mut saw_restore = false;
        while let Ok(Message::Text(t)) = new_rx.try_recv() {
            if let Ok(ServerMsg::StateRestore { authoritative, .. }) =
                serde_json::from_str::<ServerMsg>(t.as_str())
            {
                assert!(!authoritative, "Übernahme adoptiert, ist nicht autoritativ");
                saw_restore = true;
            }
        }
        assert!(saw_restore, "StateRestore wurde gesendet");
    }

    /// Nachlaufende Frames einer ABGELÖSTEN Session (Reconnect-Reclaim/
    /// Übernahme) dürfen Cache und Host nicht mehr erreichen — sonst kehrt
    /// genau der alte Stand zurück, den die Reconnect-Logik verhindert.
    #[tokio::test]
    async fn superseded_session_frames_are_dropped() {
        let broker = Broker::new("x".into());
        let (host_tx, mut host_rx) = kanal_test();
        let (holder_tx, _holder_rx) = kanal_test();
        let (old_tx, _old_rx) = kanal_test();
        {
            let mut map = broker.namespaces.lock().await;
            let ns = map.entry("ns1".into()).or_insert_with(Namespace::new);
            ns.host = Some(host_tx);
            ns.tablets.insert(101, holder_tx); // aktueller Halter ist ein ANDERER
        }
        forward_score(&broker, "ns1", 101, 3, 1, vec![], 0, false, &old_tx).await;
        store_court_state(&broker, "ns1", 101, "{\"alt\":true}".into(), &old_tx).await;
        assert!(
            host_rx.try_recv().is_err(),
            "Score der alten Session wird verworfen"
        );
        let map = broker.namespaces.lock().await;
        assert!(
            !map.get("ns1").unwrap().court_state.contains_key(&101),
            "alter Stand landet nicht im Cache"
        );
    }

    fn prepared(match_id: i64, hall: &str) -> relay_proto::PreparedMatch {
        relay_proto::PreparedMatch {
            match_id,
            hall: hall.into(),
            hall_color: None,
            discipline: "mens_singles".into(),
            class_label: "A".into(),
            round_name: "G1".into(),
            team_a: vec![PlayerBrief {
                id: 1,
                name: "Anna Weber".into(),
                nationality: Some("GER".into()),
                club: None,
            }],
            team_b: vec![PlayerBrief {
                id: 2,
                name: "Bea Schulz".into(),
                nationality: None,
                club: None,
            }],
            match_number: Some(101),
            called_at_ms: 1_700_000_000_000,
            seed_a: None,
            seed_b: None,
        }
    }

    /// `HostFrame::Prepared` ersetzt die Liste vollständig; ein leerer Push
    /// leert sie (kein Aufruf mehr offen). Grundlage der Slave-Spielübersicht.
    #[tokio::test]
    async fn prepared_frame_replaces_and_clears_list() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, "ns1", &host).await;

        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::Prepared {
                prepared: vec![prepared(42, "Halle 1"), prepared(43, "Halle 2")],
            },
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            assert_eq!(map.get("ns1").unwrap().prepared.len(), 2);
        }

        // Zweiter Push mit nur einem Spiel ersetzt die Liste vollständig.
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::Prepared {
                prepared: vec![prepared(43, "Halle 2")],
            },
            &host,
        )
        .await;
        {
            let map = broker.namespaces.lock().await;
            let p = &map.get("ns1").unwrap().prepared;
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].match_id, 43);
        }

        // Leerer Push leert die Liste (alle Aufrufe zurückgenommen/aufs Feld).
        handle_host_frame(
            &broker,
            "ns1",
            HostFrame::Prepared { prepared: vec![] },
            &host,
        )
        .await;
        let map = broker.namespaces.lock().await;
        assert!(map.get("ns1").unwrap().prepared.is_empty());
    }

    #[tokio::test]
    async fn cloud_preparation_state_lists_prepared_matches() {
        // Cloud-Info-Monitor „In Vorbereitung": die gepushten aufgerufenen
        // Spiele erscheinen als Kandidaten (mit `call`), sodass preparation.html
        // sie im Cloud-Modus rendern kann.
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        // Spiel 42 trägt eine Hallen-Farbe (Spec hallen-farben), 43 kommt
        // wie von einem alten Host ohne — beide müssen sauber durchreisen.
        let mut p42 = prepared(42, "Halle 1");
        p42.hall_color = Some("#0ea5e9".into());
        // Setzplatz (Spec setzplaetze-anzeigen) nur an Seite A.
        p42.seed_a = Some("3/4".into());
        handle_host_frame(
            &broker,
            NS,
            HostFrame::Prepared {
                prepared: vec![p42, prepared(43, "Halle 2")],
            },
            &host,
        )
        .await;

        let resp = preparation_state(
            State(broker.clone()),
            Path(NS.into()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 16 * 1024)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let cands = json["candidates"].as_array().unwrap();
        assert_eq!(cands.len(), 2);
        // Jeder Kandidat ist „aufgerufen" (call gesetzt) und trägt die Halle.
        assert_eq!(cands[0]["call"]["hall"], serde_json::json!("Halle 1"));
        assert!(!cands[0]["team1"].as_array().unwrap().is_empty());
        // Hallen-Farbe: gesetzt reist durch, fehlend bleibt null (alter Host).
        assert_eq!(cands[0]["hall_color"], serde_json::json!("#0ea5e9"));
        assert!(cands[1]["hall_color"].is_null());
        // Setzplatz unter demselben Schlüssel wie die LAN-Antwort.
        assert_eq!(cands[0]["team1_seed"], serde_json::json!("3/4"));
        assert!(cands[0]["team2_seed"].is_null());
        assert!(cands[1]["team1_seed"].is_null());

        // Unbekannter Namespace → 404 (die Seite zeigt dann „keine Verbindung").
        let miss = preparation_state(
            State(broker.clone()),
            Path("nope".into()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(miss.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn cloud_monitor_state_inherits_hall_color_from_the_court_list() {
        // Spec hallen-farben: Der Cloud-Monitor bekommt die Farbe aus der
        // vom Host gepushten Feld-Liste — kein eigener Frame nötig.
        let mut ns = Namespace::new();
        ns.courts = vec![relay_proto::CourtBrief {
            id: 101,
            label: "1".into(),
            hall: "Halle 1".into(),
            hall_color: Some("#14b8a6".into()),
        }];
        let state = build_monitor_state(&ns, 101);
        assert_eq!(state.hall_color.as_deref(), Some("#14b8a6"));
        assert_eq!(
            build_monitor_state(&ns, 999).hall_color,
            None,
            "unbekanntes Feld bleibt farblos"
        );
    }

    // ─── Monitor-Stile + Nation/Verein (ADR 0068/0070) ───────────────────

    /// Namespace mit einem Match, an dem Nation UND Verein hängen.
    fn ns_mit_verein(config: Option<MonitorConfig>) -> Namespace {
        let mut ns = Namespace::new();
        ns.courts = vec![relay_proto::CourtBrief {
            id: 101,
            label: "1".into(),
            hall: String::new(),
            hall_color: None,
        }];
        let mut b = brief(7);
        b.team_a[0].club = Some("TSV X".into());
        ns.court_matches.insert(101, b);
        ns.monitor = config.map(|config| MonitorBundle {
            config,
            tournament_name: String::new(),
            ads: Vec::new(),
            call_timer: relay_proto::CallTimerView::default(),
            logo: None,
        });
        ns
    }

    #[test]
    fn alter_host_upload_ohne_schalter_zeigt_nation_ohne_verein() {
        // Ein Host vor den Schaltern lädt eine Config ohne `showNations`/
        // `showClubs` hoch: Flaggen bleiben wie bisher, der Verein bleibt weg.
        let mut json = serde_json::to_value(MonitorConfig::default()).unwrap();
        let obj = json.as_object_mut().unwrap();
        obj.remove("showNations");
        obj.remove("showClubs");
        let alt: MonitorConfig = serde_json::from_value(json).unwrap();
        for ns in [ns_mit_verein(Some(alt)), ns_mit_verein(None)] {
            let st = build_monitor_state(&ns, 101);
            let a = &st.match_info.as_ref().unwrap().team1[0];
            assert_eq!(a.nationality.as_deref(), Some("GER"));
            assert_eq!(a.club, None, "Verein nur mit Schalter");
        }
    }

    #[test]
    fn host_schaltet_nation_ab_und_verein_an_relay_filtert() {
        let ns = ns_mit_verein(Some(MonitorConfig {
            show_nations: false,
            show_clubs: true,
            ..Default::default()
        }));
        let st = build_monitor_state(&ns, 101);
        let a = &st.match_info.as_ref().unwrap().team1[0];
        assert_eq!(a.nationality, None);
        assert_eq!(a.club.as_deref(), Some("TSV X"));
        let json = serde_json::to_string(&st).unwrap();
        assert!(!json.contains("GER"), "{json}");
    }

    #[test]
    fn stream_state_folgt_den_stream_schaltern() {
        // Monitor ohne Nation und Verein, Stream mit beidem.
        let ns = ns_mit_verein(Some(MonitorConfig {
            show_nations: false,
            show_clubs: false,
            stream_nations: true,
            stream_clubs: true,
            ..Default::default()
        }));
        let mon = build_monitor_state(&ns, 101);
        let m = &mon.match_info.as_ref().unwrap().team1[0];
        assert_eq!((m.nationality.as_deref(), m.club.as_deref()), (None, None));
        let st = build_stream_state(&ns, 101);
        let s = &st.match_info.as_ref().unwrap().team1[0];
        assert_eq!(s.nationality.as_deref(), Some("GER"));
        assert_eq!(s.club.as_deref(), Some("TSV X"));
        // Und umgekehrt: Stream-Schalter aus, Monitor an.
        let ns = ns_mit_verein(Some(MonitorConfig {
            show_nations: true,
            show_clubs: true,
            stream_nations: false,
            stream_clubs: false,
            ..Default::default()
        }));
        let json = serde_json::to_string(&build_stream_state(&ns, 101)).unwrap();
        assert!(!json.contains("GER") && !json.contains("TSV X"), "{json}");
    }

    #[tokio::test]
    async fn cloud_health_ohne_nationen_bei_schalter_aus() {
        const NS: &str = "c0000000-0000-0000-0000-000000000068";
        let broker = Broker::new("x".into());
        {
            let mut map = broker.namespaces.lock().await;
            map.insert(
                NS.into(),
                ns_mit_verein(Some(MonitorConfig {
                    show_nations: false,
                    ..Default::default()
                })),
            );
        }
        let resp = overview_health(
            State(broker.clone()),
            Path(NS.into()),
            leer_query(),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let bytes = axum::body::to_bytes(resp.into_body(), 8192).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let c0 = &v["courts"][0];
        assert_eq!(c0["team1_nationalities"], serde_json::json!([]));
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("GER"), "{text}");
        assert!(
            !text.contains("TSV X"),
            "die Cloud-Übersicht kennt keinen Verein"
        );
    }

    #[tokio::test]
    async fn relay_geraet_court_mit_stil() {
        const NS: &str = "c0000000-0000-0000-0000-000000000069";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let mut control = relay_proto::MonitorControl::default();
        control.targets.insert(
            "pi-riesen".into(),
            relay_proto::MonitorTarget::court_mit_stil(101, relay_proto::MonitorStil::Riesen),
        );
        control
            .targets
            .insert("pi-standard".into(), relay_proto::MonitorTarget::court(101));
        control.targets.insert(
            "pi-tafel".into(),
            relay_proto::MonitorTarget::court_tafel(101),
        );
        let up =
            monitor_control_upload(State(broker.clone()), Path(NS.into()), axum::Json(control))
                .await
                .into_response();
        assert_eq!(up.status(), StatusCode::OK);
        let (_, e_riesen, riesen) = hole_monitor(&broker, NS, "pi-riesen", &[]).await;
        assert_eq!(riesen["stil"], serde_json::json!("riesen"));
        assert_eq!(riesen["courtId"], serde_json::json!(101));
        let (_, e_standard, standard) = hole_monitor(&broker, NS, "pi-standard", &[]).await;
        assert!(standard.get("stil").is_none(), "Standard wird weggelassen");
        assert_ne!(e_riesen, e_standard, "der Stil gehört zur Marke");
        let (_, _, tafel) = hole_monitor(&broker, NS, "pi-tafel", &[]).await;
        assert!(tafel.get("stil").is_none());
    }

    #[tokio::test]
    async fn relay_akzeptiert_upload_mit_unbekanntem_stil() {
        // Der Tafel-Fall (ADR 0055) darf sich nicht wiederholen: Ein Stil aus
        // einer neueren App friert die Zuweisungen nicht ein.
        const NS: &str = "c0000000-0000-0000-0000-000000000070";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let control: relay_proto::MonitorControl = serde_json::from_str(
            r#"{"targets":{"pi":{"kind":"court","court_id":101,"stil":"aus_der_zukunft"}},"commands":{}}"#,
        )
        .unwrap();
        let up =
            monitor_control_upload(State(broker.clone()), Path(NS.into()), axum::Json(control))
                .await
                .into_response();
        assert_eq!(up.status(), StatusCode::OK);
        let (s, _, body) = hole_monitor(&broker, NS, "pi", &[]).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(body["courtId"], serde_json::json!(101));
        assert!(body.get("stil").is_none());
    }

    #[tokio::test]
    async fn feste_state_route_antwortet_304_bei_bekannter_marke() {
        // ADR 0069: Die Stream-Einblendung fragt die feste Route je Feld im
        // Viertelsekundentakt — ohne Marke wäre jede Antwort voll.
        const NS: &str = "c0000000-0000-0000-0000-000000000072";
        let (broker, _host, _rx) = broker_mit_uebersicht(NS).await;
        let erste = monitor_state(
            State(broker.clone()),
            Path((NS.to_string(), 101)),
            Query(ZweckQuery::default()),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(erste.status(), StatusCode::OK);
        let marke = erste
            .headers()
            .get(header::ETAG)
            .expect("feste Route trägt eine Marke")
            .clone();
        let mut hm = axum::http::HeaderMap::new();
        hm.insert(header::IF_NONE_MATCH, marke);
        let zweite = monitor_state(
            State(broker.clone()),
            Path((NS.to_string(), 101)),
            Query(ZweckQuery::default()),
            hm,
        )
        .await
        .into_response();
        assert_eq!(zweite.status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn stream_route_liefert_seite_mit_basis_und_404_bei_falschem_namespace() {
        const NS: &str = "c0000000-0000-0000-0000-000000000073";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let r = stream_page(State(broker.clone()), Path(NS.to_string())).await;
        assert_eq!(r.status(), StatusCode::OK);
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        let html = String::from_utf8_lossy(&b);
        assert!(
            html.contains(&format!(r#"var BASE = "/bts-relay/{NS}/";"#)),
            "{html}"
        );
        let falsch = stream_page(State(broker), Path("kein-namespace".to_string())).await;
        assert_eq!(falsch.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn stream_werbung_seite_traegt_mount_basis_und_prueft_namespace() {
        const NS: &str = "d1b2c3d4-e5f6-7890-abcd-ef1234567890";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let r = stream_werbung_page(State(broker.clone()), Path(NS.to_string())).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        let html = String::from_utf8_lossy(&b);
        assert!(html.contains(&format!(r#"var BASE = "/bts-relay/{NS}/";"#)));
        assert!(!html.contains("__BASE__"));
        let falsch = stream_werbung_page(State(broker), Path("kein-namespace".to_string())).await;
        assert_eq!(falsch.status(), StatusCode::NOT_FOUND);
    }

    // ───────── Monitoransicht „Begegnung“ (Spec punktspiel-monitoransicht) ─────────

    fn beg_zeile(nr: i64, status: relay_proto::BegegnungStatus) -> relay_proto::BegegnungZeile {
        relay_proto::BegegnungZeile {
            nr,
            disziplin: format!("{nr}.HE"),
            heim: vec!["Hans Heim".into()],
            gast: vec!["Gerd Gast".into()],
            status,
            ausgang: "normal".into(),
            ..Default::default()
        }
    }

    fn beg_sicht() -> relay_proto::BegegnungSicht {
        let mut beendet = beg_zeile(1, relay_proto::BegegnungStatus::Beendet);
        beendet.saetze = vec![SetAb { a: 21, b: 10 }, SetAb { a: 21, b: 12 }];
        beendet.sieger = Some(relay_proto::BegegnungSeite::Heim);
        let mut laeuft = beg_zeile(2, relay_proto::BegegnungStatus::Laeuft);
        laeuft.feld = Some(1);
        relay_proto::BegegnungSicht {
            position: 0,
            heim: "TV Heim 2".into(),
            gast: "SV Gast 1".into(),
            staffel: "Bezirksklasse".into(),
            heim_verein_id: Some(17),
            gast_verein_id: None,
            best_of: 3,
            ziel: 21,
            kappe: 30,
            spiele: vec![
                beendet,
                laeuft,
                beg_zeile(3, relay_proto::BegegnungStatus::Offen),
            ],
        }
    }

    async fn beg_stand(
        broker: &Broker,
        ns: &str,
        headers: axum::http::HeaderMap,
    ) -> (StatusCode, Option<String>, serde_json::Value) {
        let r = begegnung_state(
            State(broker.clone()),
            Path(ns.to_string()),
            Query(BegegnungQuery::default()),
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
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, marke, json)
    }

    fn tt_laeuft(ende: u64) -> relay_proto::TurnierTimerView {
        relay_proto::TurnierTimerView {
            minutes: 20,
            title: Some("Runde 3".into()),
            paused: false,
            ends_at_ms: Some(ende),
            rest_s: None,
        }
    }

    async fn tt_monitor_json(broker: &Broker, ns: &str) -> serde_json::Value {
        let r = monitor_state(
            State(broker.clone()),
            Path((ns.to_string(), 5)),
            Query(ZweckQuery::default()),
            Default::default(),
        )
        .await
        .into_response();
        assert_eq!(r.status(), StatusCode::OK);
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&b).unwrap()
    }

    async fn tt_uebersicht(broker: &Broker, ns: &str) -> (String, String) {
        let r = overview_health(
            State(broker.clone()),
            Path(ns.to_string()),
            Query(OverviewQuery { court: None }),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(r.status(), StatusCode::OK);
        let marke = r.headers()[header::ETAG].to_str().unwrap().to_string();
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        (String::from_utf8(b.to_vec()).unwrap(), marke)
    }

    /// Timer des Turniers über die Cloud: Der Frame landet umgerechnet im
    /// Monitor-Zustand und im Übersichts-Umschlag, weckt alle Anzeigen,
    /// ändert die Marke — und ohne Timer bleibt alles wie bisher.
    #[tokio::test]
    async fn turnier_timer_frame_erreicht_monitor_und_uebersicht() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host, _hrx) = turnier_mit_stand(&broker, &ns).await;
        let (mon, mut mon_rx) = kanal_test();
        assert!(subscribe_monitor(&broker, &ns, None, &mon).await);

        // Ohne Timer: kein Feld im Zustand, kein Zusatz im Umschlag.
        let vorher = tt_monitor_json(&broker, &ns).await;
        assert!(vorher.get("turnierTimer").is_none());
        let (rumpf_ohne, marke_ohne) = tt_uebersicht(&broker, &ns).await;
        assert!(!rumpf_ohne.contains("turnierTimer"));

        // Turnier-PC-Uhr 10 s vor der Relay-Uhr: Ende 10 s früher.
        let jetzt = now_ms();
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::TurnierTimer {
                timer: Some(tt_laeuft(jetzt + 600_000 + 10_000)),
                host_now_ms: jetzt + 10_000,
            },
            &host,
        )
        .await;
        assert!(mon_rx.try_recv().is_ok(), "alle Anzeigen werden geweckt");
        let ende = broker.namespaces.lock().await[&ns]
            .turnier_timer
            .as_ref()
            .and_then(|t| t.ends_at_ms)
            .unwrap();
        let rest = ende as i64 - jetzt as i64;
        assert!(
            (599_000..=601_000).contains(&rest),
            "auf Relay-Uhr umgerechnet: {rest}"
        );
        let mit = tt_monitor_json(&broker, &ns).await;
        assert_eq!(mit["turnierTimer"]["minutes"], serde_json::json!(20));
        assert_eq!(mit["turnierTimer"]["endsAtMs"], serde_json::json!(ende));
        let (rumpf_mit, marke_mit) = tt_uebersicht(&broker, &ns).await;
        let v: serde_json::Value = serde_json::from_str(&rumpf_mit).unwrap();
        assert_eq!(v["turnierTimer"]["title"], serde_json::json!("Runde 3"));
        assert_ne!(marke_mit, marke_ohne, "der Timer gehört in die Marke");

        // Derselbe Timer noch einmal: kein Anstoß.
        while mon_rx.try_recv().is_ok() {}
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::TurnierTimer {
                timer: Some(tt_laeuft(jetzt + 610_000)),
                host_now_ms: jetzt + 10_000,
            },
            &host,
        )
        .await;
        assert!(mon_rx.try_recv().is_err(), "unverändert → still");

        // Räumen: wieder genau der Stand ohne Timer, samt Marke.
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::TurnierTimer {
                timer: None,
                host_now_ms: jetzt,
            },
            &host,
        )
        .await;
        assert!(tt_monitor_json(&broker, &ns)
            .await
            .get("turnierTimer")
            .is_none());
        let (rumpf_weg, marke_weg) = tt_uebersicht(&broker, &ns).await;
        assert!(!rumpf_weg.contains("turnierTimer"));
        assert_eq!(marke_weg, marke_ohne);
    }

    /// Ein neuer Host beginnt ohne Timer; überlange Bezeichnungen werden
    /// gekürzt; ein fremder Absender ändert nichts.
    #[tokio::test]
    async fn turnier_timer_neue_host_sitzung_deckel_und_fremder_absender() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host, _hrx) = turnier_mit_stand(&broker, &ns).await;
        let mut lang = tt_laeuft(now_ms() + 60_000);
        lang.title = Some("y".repeat(500));
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::TurnierTimer {
                timer: Some(lang),
                host_now_ms: now_ms(),
            },
            &host,
        )
        .await;
        let titel = broker.namespaces.lock().await[&ns]
            .turnier_timer
            .as_ref()
            .and_then(|t| t.title.clone())
            .unwrap();
        assert_eq!(titel.chars().count(), relay_proto::MAX_TURNIER_TIMER_TITEL);

        // Fremder Kanal: verworfen.
        let (fremd, _frx) = kanal_test();
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::TurnierTimer {
                timer: None,
                host_now_ms: 1,
            },
            &fremd,
        )
        .await;
        assert!(broker.namespaces.lock().await[&ns].turnier_timer.is_some());

        // Host weg, neuer Host übernimmt: Timer geräumt.
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            n.host = None;
            let (neu, _) = kanal_test();
            assert!(matches!(
                try_claim_host(n, &neu, now_ms()),
                HostClaim::Accepted { .. }
            ));
            assert!(n.turnier_timer.is_none());
        }
    }

    #[tokio::test]
    async fn begegnung_frame_ersetzt_den_stand_und_weckt_keine_andere_anzeige() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host, _hrx) = kanal_test();
        register_host(&broker, &ns, &host).await;
        let (mon, mut mon_rx) = kanal_test();
        assert!(subscribe_monitor(&broker, &ns, None, &mon).await);

        let frame = || HostFrame::Begegnung {
            sicht: Some(beg_sicht()),
            sichten: vec![],
        };
        handle_host_frame(&broker, &ns, frame(), &host).await;
        // Übersicht und Kombi zeigen die Begegnung nicht — sie werden nicht
        // geweckt. Die Begegnungs-Seite fragt selbst.
        assert!(mon_rx.try_recv().is_err(), "kein Anstoß an andere Anzeigen");
        {
            let map = broker.namespaces.lock().await;
            let n = map.get(&ns).unwrap();
            assert_eq!(n.begegnungen, vec![beg_sicht()]);
            assert!(n.monitor_seq.is_empty(), "der Frame legt kein Feld an");
        }
        // `None` (kein Punktspiel mehr) räumt.
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::Begegnung {
                sicht: None,
                sichten: vec![],
            },
            &host,
        )
        .await;
        assert!(broker.namespaces.lock().await[&ns].begegnungen.is_empty());
    }

    #[tokio::test]
    async fn begegnung_state_mischt_den_live_stand_ueber_die_match_id() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host, _hrx) = kanal_test();
        register_host(&broker, &ns, &host).await;

        // Ohne Sicht: inaktiv (Hinweisseite), kein Fehler.
        let (status, _, leer) = beg_stand(&broker, &ns, axum::http::HeaderMap::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(leer["aktiv"], serde_json::json!(false));

        handle_host_frame(
            &broker,
            &ns,
            HostFrame::Begegnung {
                sicht: Some(beg_sicht()),
                sichten: vec![],
            },
            &host,
        )
        .await;
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            // Feld 1: Spiel 2 läuft. Feld 2: ein fremdes Spiel (Nr. 9) mit
            // Stand — der darf in keine Zeile rutschen.
            n.court_matches.insert(1, brief(2));
            n.court_scores
                .insert(1, vec![SetAb { a: 21, b: 18 }, SetAb { a: 4, b: 6 }]);
            n.court_matches.insert(2, brief(9));
            n.court_scores.insert(2, vec![SetAb { a: 30, b: 29 }]);
        }
        let (status, marke, j) = beg_stand(&broker, &ns, axum::http::HeaderMap::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(j["aktiv"], serde_json::json!(true));
        assert_eq!(j["heim"], serde_json::json!("TV Heim 2"));
        assert_eq!(j["heimVereinId"], serde_json::json!(17));
        assert_eq!(j["stand"]["heim"]["spiele"], serde_json::json!(1));
        assert_eq!(j["stand"]["gast"]["spiele"], serde_json::json!(0));
        assert_eq!(j["stand"]["heim"]["punkte"], serde_json::json!(42));
        assert_eq!(j["endstand"], serde_json::json!(false));
        let spiele = j["spiele"].as_array().unwrap();
        assert_eq!(spiele[0]["zustand"], serde_json::json!("beendet"));
        assert_eq!(spiele[1]["zustand"], serde_json::json!("laeuft"));
        assert_eq!(spiele[1]["feld"], serde_json::json!(1));
        assert_eq!(
            spiele[1]["saetze"],
            serde_json::json!([{"a": 21, "b": 18}, {"a": 4, "b": 6}])
        );
        assert_eq!(spiele[2]["zustand"], serde_json::json!("offen"));
        assert_eq!(spiele[2]["saetze"], serde_json::json!([]));
        // Datenschutz: keine Personenschlüssel in der Antwort.
        let text = j.to_string();
        for verboten in ["lizenz", "memberId", "\"id\"", "nationality", "club"] {
            assert!(!text.contains(verboten), "{verboten} in der Antwort");
        }

        // Dieselbe Marke → 304; nach einem Punkt eine neue Marke.
        let marke = marke.expect("ETag gesetzt");
        let (status, _, _) = beg_stand(&broker, &ns, if_none_match(&marke)).await;
        assert_eq!(status, StatusCode::NOT_MODIFIED);
        broker
            .namespaces
            .lock()
            .await
            .get_mut(&ns)
            .unwrap()
            .court_scores
            .insert(1, vec![SetAb { a: 21, b: 18 }, SetAb { a: 21, b: 6 }]);
        let (status, _, j) = beg_stand(&broker, &ns, if_none_match(&marke)).await;
        assert_eq!(status, StatusCode::OK);
        // Am Feld entschieden, vom Host noch nicht als beendet gemeldet.
        assert_eq!(
            j["spiele"][1]["zustand"],
            serde_json::json!("wird_uebermittelt")
        );
        assert_eq!(j["stand"]["heim"]["spiele"], serde_json::json!(1));
    }

    #[tokio::test]
    async fn begegnung_state_ohne_host_ist_gesperrt_und_leeren_raeumt() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        // Unbekannter Namespace ohne Marke: 503 „Host weg“.
        let (status, _, j) = beg_stand(&broker, &test_ns(), axum::http::HeaderMap::new()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(j["grund"], serde_json::json!("host_weg"));
        let falsch = begegnung_state(
            State(broker.clone()),
            Path("kein-namespace".to_string()),
            Query(BegegnungQuery::default()),
            axum::http::HeaderMap::new(),
        )
        .await;
        assert_eq!(falsch.status(), StatusCode::NOT_FOUND);

        let ns = test_ns();
        let (host, _hrx) = kanal_test();
        register_host(&broker, &ns, &host).await;
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::Begegnung {
                sicht: Some(beg_sicht()),
                sichten: vec![],
            },
            &host,
        )
        .await;
        let mut map = broker.namespaces.lock().await;
        let n = map.get_mut(&ns).unwrap();
        assert!(!n.begegnungen.is_empty());
        n.leeren();
        assert!(n.begegnungen.is_empty(), "Daten-Frist räumt die Begegnung");
    }

    #[test]
    fn begegnung_frame_wird_gedeckelt() {
        let mut sicht = beg_sicht();
        sicht.heim = "ä".repeat(999);
        sicht.spiele = vec![beg_zeile(1, relay_proto::BegegnungStatus::Offen); 40];
        sicht.spiele[0].heim = vec!["x".repeat(999); 5];
        let (frame, hinweis) = host_frame_deckeln(HostFrame::Begegnung {
            sicht: Some(sicht),
            sichten: vec![],
        });
        assert_eq!(hinweis, None);
        let Some(HostFrame::Begegnung { sicht: Some(s), .. }) = frame else {
            panic!("Sicht bleibt erhalten");
        };
        assert_eq!(s.heim.chars().count(), 80);
        assert_eq!(s.spiele.len(), relay_proto::MAX_BEGEGNUNG_SPIELE);
        assert_eq!(s.spiele[0].saetze, vec![]);
        assert_eq!(s.spiele[0].heim.len(), 2);
        assert!(s.passt());
        // `None` reist unverändert durch.
        let (frame, _) = host_frame_deckeln(HostFrame::Begegnung {
            sicht: None,
            sichten: vec![],
        });
        assert_eq!(
            frame,
            Some(HostFrame::Begegnung {
                sicht: None,
                sichten: vec![]
            })
        );
    }

    // ───────── Hallenspieltag (ADR 0110) ─────────

    fn beg_an(position: u8, heim: &str, mid: i64) -> relay_proto::BegegnungSicht {
        let mut l = beg_zeile(mid, relay_proto::BegegnungStatus::Laeuft);
        l.feld = Some(i64::from(position));
        relay_proto::BegegnungSicht {
            position,
            heim: heim.into(),
            spiele: vec![l],
            ..beg_sicht()
        }
    }

    #[tokio::test]
    async fn spieltag_frame_traegt_alle_begegnungen_und_jede_seite_findet_ihre() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host, _hrx) = kanal_test();
        register_host(&broker, &ns, &host).await;
        handle_host_frame(
            &broker,
            &ns,
            HostFrame::Begegnung {
                sicht: Some(beg_an(1, "A", 101)),
                sichten: vec![beg_an(1, "A", 101), beg_an(2, "B", 201)],
            },
            &host,
        )
        .await;
        {
            let mut map = broker.namespaces.lock().await;
            let n = map.get_mut(&ns).unwrap();
            assert_eq!(n.begegnungen.len(), 2);
            // Feld 3 zählt Spiel 201 der zweiten Begegnung.
            n.court_matches.insert(3, brief(201));
            n.court_scores.insert(3, vec![SetAb { a: 7, b: 5 }]);
        }
        // Begegnung 2 über `?pos=2`.
        let r = begegnung_state(
            State(broker.clone()),
            Path(ns.to_string()),
            Query(BegegnungQuery { pos: Some(2) }),
            axum::http::HeaderMap::new(),
        )
        .await;
        let bytes = axum::body::to_bytes(r.into_body(), 64 * 1024)
            .await
            .unwrap();
        let j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(j["heim"], serde_json::json!("B"));
        assert_eq!(j["position"], serde_json::json!(2));
        assert_eq!(j["spiele"][0]["feld"], serde_json::json!(3));
        assert_eq!(
            j["spiele"][0]["saetze"],
            serde_json::json!([{"a": 7, "b": 5}])
        );
        // Ohne `pos`: Position 1 wie bisher.
        let (_, _, j) = beg_stand(&broker, &ns, axum::http::HeaderMap::new()).await;
        assert_eq!(j["heim"], serde_json::json!("A"));
        // Alle zusammen.
        let r = spieltag_state(
            State(broker.clone()),
            Path(ns.to_string()),
            axum::http::HeaderMap::new(),
        )
        .await;
        let bytes = axum::body::to_bytes(r.into_body(), 64 * 1024)
            .await
            .unwrap();
        let j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(j["aktiv"], serde_json::json!(true));
        let b = j["begegnungen"].as_array().unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(
            b[1]["spiele"][0]["saetze"],
            serde_json::json!([{"a": 7, "b": 5}])
        );
        assert!(b[0]["spiele"][0]["saetze"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn host_vor_dem_hallenspieltag_schickt_nur_die_sicht() {
        let broker = Broker::new("https://example.test/bts-relay".into());
        let ns = test_ns();
        let (host, _hrx) = kanal_test();
        register_host(&broker, &ns, &host).await;
        let alt: HostFrame = serde_json::from_value(serde_json::json!({
            "type": "begegnung",
            "sicht": serde_json::to_value(beg_sicht()).unwrap(),
        }))
        .unwrap();
        handle_host_frame(&broker, &ns, alt, &host).await;
        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).unwrap();
        assert_eq!(n.begegnungen, vec![beg_sicht()]);
        assert_eq!(spieltag_anzeige_von(n).begegnungen.len(), 1);
    }

    #[test]
    fn spieltag_frame_wird_auf_vier_gekappt() {
        let (frame, hinweis) = host_frame_deckeln(HostFrame::Begegnung {
            sicht: None,
            sichten: (1..=6)
                .map(|p| beg_an(p, "X", i64::from(p) * 100 + 1))
                .collect(),
        });
        assert!(hinweis.is_some());
        let Some(HostFrame::Begegnung { sichten, .. }) = frame else {
            panic!("Frame bleibt");
        };
        assert_eq!(sichten.len(), relay_proto::MAX_BEGEGNUNGEN);
    }

    #[tokio::test]
    async fn spieltag_seiten_pruefen_ihre_adresse() {
        let ns = test_ns();
        let ok = spieltag_paar_page(Path((ns.clone(), "1,2".into())))
            .await
            .into_response();
        assert_eq!(ok.status(), StatusCode::OK);
        for falsch in ["", "1,2,3", "0,1", "5", "a"] {
            let r = spieltag_paar_page(Path((ns.clone(), falsch.into())))
                .await
                .into_response();
            assert_eq!(r.status(), StatusCode::NOT_FOUND, "{falsch:?}");
        }
        assert_eq!(
            begegnung_nr_page(Path((ns.clone(), "2".into())))
                .await
                .into_response()
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            begegnung_nr_page(Path((ns.clone(), "9".into())))
                .await
                .into_response()
                .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            spieltag_page(Path(ns)).await.into_response().status(),
            StatusCode::OK
        );
    }

    /// ADR 0109: Der Relay muss das Ziel kennen, bevor ein Client es zuweist
    /// — sonst scheitert der ganze Zuweisungs-Upload.
    #[tokio::test]
    async fn begegnung_ziel_wird_angenommen_und_leitet_um() {
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567891";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        // Der Upload in der Form, wie der Client ihn schickt.
        let control: relay_proto::MonitorControl = serde_json::from_str(
            r#"{"assignments":{},"targets":{"pi-beg":{"kind":"info_begegnung"}},"commands":{}}"#,
        )
        .expect("Relay kennt das Ziel");
        let up =
            monitor_control_upload(State(broker.clone()), Path(NS.into()), axum::Json(control))
                .await
                .into_response();
        assert_eq!(up.status(), StatusCode::OK);
        let r = monitor_device_state(
            State(broker.clone()),
            Path(NS.into()),
            axum::extract::Query(DeviceQuery {
                device: "pi-beg".into(),
            }),
            axum::http::HeaderMap::new(),
        )
        .await
        .into_response();
        let bytes = axum::body::to_bytes(r.into_body(), 8192).await.unwrap();
        let j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(j["redirectTo"], serde_json::json!("/info/begegnung"));
        assert_eq!(j["unassigned"], serde_json::json!(false));
        // Die Seite selbst wird ausgeliefert.
        let seite = begegnung_page(Path(NS.to_string())).await.into_response();
        assert_eq!(seite.status(), StatusCode::OK);
    }

    /// ADR 0110: Die Ziele des Hallenspieltags werden angenommen und leiten um.
    #[tokio::test]
    async fn spieltag_ziele_werden_angenommen_und_leiten_um() {
        const NS: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567892";
        let broker = Broker::new("https://example.test/bts-relay".into());
        let (host, _hrx) = kanal_test();
        register_host(&broker, NS, &host).await;
        let control: relay_proto::MonitorControl = serde_json::from_str(
            r#"{"assignments":{},"targets":{"a":{"kind":"info_begegnung_nr","position":2},"b":{"kind":"info_begegnungen","positionen":[1,2]},"c":{"kind":"info_spieltag"}},"commands":{}}"#,
        )
        .expect("Relay kennt die Ziele");
        let up =
            monitor_control_upload(State(broker.clone()), Path(NS.into()), axum::Json(control))
                .await
                .into_response();
        assert_eq!(up.status(), StatusCode::OK);
        for (geraet, ziel) in [
            ("a", "/info/begegnung/2"),
            ("b", "/info/begegnungen/1,2"),
            ("c", "/info/spieltag"),
        ] {
            let r = monitor_device_state(
                State(broker.clone()),
                Path(NS.into()),
                axum::extract::Query(DeviceQuery {
                    device: geraet.into(),
                }),
                axum::http::HeaderMap::new(),
            )
            .await
            .into_response();
            let bytes = axum::body::to_bytes(r.into_body(), 8192).await.unwrap();
            let j: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(j["redirectTo"], serde_json::json!(ziel), "{geraet}");
        }
    }

    #[test]
    fn club_logo_ziel_id_nimmt_nur_positive_zahlen() {
        assert_eq!(
            club_logo_ziel_id(" 42 ").as_deref(),
            Some("/api/v1/club-logo?id=42")
        );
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
            assert_eq!(club_logo_ziel_id(muell), None, "{muell:?}");
        }
    }

    #[tokio::test]
    async fn club_logo_route_mit_id() {
        const NS: &str = "c0000000-0000-0000-0000-000000000072";
        let anfrage = |id: Option<&str>, name: &str| {
            club_logo(
                Path(NS.to_string()),
                Query(ClubLogoQuery {
                    name: name.to_string(),
                    id: id.map(str::to_string),
                }),
            )
        };
        let r = anfrage(Some("17"), "").await;
        assert_eq!(r.status(), StatusCode::FOUND);
        assert_eq!(
            r.headers().get(header::LOCATION).unwrap(),
            "/api/v1/club-logo?id=17"
        );
        // Eine ungültige ID fällt nicht auf den Namen zurück: 404, keine
        // Umleitung.
        let r = anfrage(Some("//evil.example"), "TSV").await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert!(r.headers().get(header::LOCATION).is_none());
    }

    #[test]
    fn club_logo_ziel_kodiert_und_kappt() {
        assert_eq!(
            club_logo_ziel(" TSV Ölbach 1890 ").as_deref(),
            Some("/api/v1/club-logo?name=TSV%20%C3%96lbach%201890")
        );
        // Kein Ausbruch aus dem Query-Wert: Trenner werden kodiert.
        assert_eq!(
            club_logo_ziel("a&b=c#d/../x").as_deref(),
            Some("/api/v1/club-logo?name=a%26b%3Dc%23d%2F..%2Fx")
        );
        assert_eq!(club_logo_ziel("   "), None);
        let lang = "x".repeat(500);
        let ziel = club_logo_ziel(&lang).unwrap();
        assert_eq!(
            ziel.len(),
            "/api/v1/club-logo?name=".len() + CLUB_LOGO_NAME_MAX
        );
    }

    #[tokio::test]
    async fn club_logo_route_leitet_relativ_um() {
        const NS: &str = "c0000000-0000-0000-0000-000000000071";
        let r = club_logo(
            Path(NS.into()),
            Query(ClubLogoQuery {
                name: "TSV X".into(),
                id: None,
            }),
        )
        .await;
        assert_eq!(r.status(), StatusCode::FOUND);
        assert_eq!(
            r.headers().get(header::LOCATION).unwrap(),
            "/api/v1/club-logo?name=TSV%20X"
        );
        let leer = club_logo(
            Path(NS.into()),
            Query(ClubLogoQuery {
                name: String::new(),
                id: None,
            }),
        )
        .await;
        assert_eq!(leer.status(), StatusCode::NOT_FOUND);
        let falsch = club_logo(
            Path("kein-namespace".into()),
            Query(ClubLogoQuery {
                name: "TSV X".into(),
                id: None,
            }),
        )
        .await;
        assert_eq!(falsch.status(), StatusCode::NOT_FOUND);
    }

    /// Der Hallenfilter der Ansage-Antwort zeigt jeder Halle nur ihre eigenen
    /// aufgerufenen Spiele (leere Halle am Match = überall sichtbar).
    #[test]
    fn prepared_hall_filter_matches_court_rule() {
        let all = [prepared(42, "Halle 1"), prepared(43, "Halle 2"), {
            let mut p = prepared(44, "");
            p.hall = String::new();
            p
        }];
        let for_hall = |hall: &str| -> Vec<i64> {
            all.iter()
                .filter(|p| hall.is_empty() || p.hall.is_empty() || p.hall == hall)
                .map(|p| p.match_id)
                .collect()
        };
        assert_eq!(for_hall("Halle 1"), vec![42, 44]);
        assert_eq!(for_hall("Halle 2"), vec![43, 44]);
        assert_eq!(for_hall(""), vec![42, 43, 44]);
    }

    /// Alte Tablet-Seiten (ohne deviceId) zählen nie als „dasselbe Gerät" —
    /// leere Kennungen dürfen einander nicht matchen.
    #[tokio::test]
    async fn empty_device_id_never_matches() {
        let (broker, _old_rx, _host) = broker_with_tablet(101).await;
        {
            let mut map = broker.namespaces.lock().await;
            map.get_mut("ns1")
                .unwrap()
                .tablet_devices
                .insert(101, String::new());
        }
        let (new_tx, _new_rx) = kanal_test();
        let res = attach_tablet(&broker, "ns1", 101, "", &new_tx).await;
        assert!(
            matches!(res, AttachResult::Occupied),
            "leer = wie bisher belegt"
        );
    }
}

// ─────────────────────────── Last-/Soak-Harness (Hebel C) ──────────────────
//
// In-Process-Concurrency-Test des Brokers (ADR 0019,
// docs/features/last-soak-test.md). Viele `tokio::spawn`-Tasks treiben die
// Broker-Eintrittspunkte gegen EINEN geteilten `Broker` (Clone) unter echter
// Multi-Thread-Contention am globalen `namespaces`-Mutex.
//
// **BEWIESEN** (nur das, nichts mehr): Cap-Einhaltung, Ownership-End-Invariante
// (genau ein Halter je Court, `T-1` Superseded), Routing/Nudge-Zählung,
// Namespace-Isolation, `is_empty`-Cleanup, „kein Panic + terminiert unter
// Timeout". **NICHT bewiesen** (bewusst, ADR 0019): Socket-`send().await`-
// Backpressure, unbegrenztes Wachstum der `UnboundedSender`-Queue, HTTP-Layer,
// echte Scheduling-Reihenfolge; „Deadlock-Freiheit" wird NICHT behauptet.
//
// Assertions-Doktrin (gegen Flakiness): JEDE End-Assertion läuft NACH dem Join
// ALLER Tasks und prüft NUR reihenfolge-unabhängige Invarianten (Zählung/
// Existenz) — nie „welches Gerät gewann", nie `seq`-Reihenfolge. Die
// Empfangs-Enden (`rx`) bleiben im Test-Hauptscope; nur `tx`-Klone wandern in
// die Tasks/den Broker — sonst siebte `retain(send.is_ok())` einen Sender aus
// und die Zählung würde falsch. Ein umschließender `tokio::time::timeout` gilt
// als Testfehler (Hang). Leichte Variante = CI-Regressionswache; schwere
// `#[ignore]`-Soak-Variante ≥ reales Setup, manuell.
#[cfg(test)]
mod load {
    use super::*;
    use tokio::sync::mpsc::Receiver;
    use tokio::task::JoinSet;

    /// Größe eines Lastszenarios. Leichte (CI) und schwere (Soak) Variante
    /// rufen denselben `run_*`-Kern mit unterschiedlichen Werten — so gibt es
    /// keine doppelten Assertionen.
    struct LoadParams {
        /// Anzahl gleichzeitiger Namespaces (Turniere/Installationen).
        namespaces: usize,
        /// Felder je Namespace.
        courts_per_ns: usize,
        /// Gleichzeitig um EIN Feld ringende Tablets (Massen-Connect + der
        /// Reconnect-Sturm nutzen dies als `T`).
        tablets_per_court: usize,
        /// Monitor-Abonnenten je Namespace (Massen-Connect + Cleanup).
        subs_per_ns: usize,
        /// Nudges je Feld im Fan-out-Szenario (`N_c`).
        notifies_per_court: usize,
        /// Ergebnis-`POST`s je Namespace im Ergebnis-Schwall.
        results: usize,
        /// Großzügiges Gesamt-Timeout je Lauf; Ablauf = Hang = Testfehler.
        timeout: Duration,
    }

    /// Kleine, in Sekunden laufende Werte — genug Contention für die
    /// CI-Wache, ohne die Suite zu bremsen. Muss REPRODUZIERBAR grün sein.
    fn light() -> LoadParams {
        LoadParams {
            namespaces: 3,
            courts_per_ns: 4,
            tablets_per_court: 4,
            subs_per_ns: 4,
            notifies_per_court: 6,
            results: 20,
            timeout: Duration::from_secs(10),
        }
    }

    /// Schwere Werte ≥ reales Setup (z. B. eine 18-Feld-Halle) für den
    /// manuellen Soak-Lauf vor dem Turnier.
    fn soak() -> LoadParams {
        LoadParams {
            namespaces: 3,
            courts_per_ns: 18,
            tablets_per_court: 8,
            subs_per_ns: 32,
            notifies_per_court: 40,
            results: 200,
            timeout: Duration::from_secs(60),
        }
    }

    /// Baut eine gültige, im `valid_namespace`-Format (`8-4-4-4-12`) liegende
    /// UUID aus dem Index — deterministisch und kollisionsfrei je `i`.
    fn fresh_ns(i: usize) -> String {
        let ns = format!("{:08x}-0000-4000-8000-{:012x}", i as u32, i as u64);
        debug_assert!(
            valid_namespace(&ns),
            "fresh_ns muss valid_namespace erfüllen"
        );
        ns
    }

    /// Registriert `tx` als Host des Namespace (wie eine frisch angenommene
    /// Host-Verbindung). Eigener schmaler Helfer — das Pendant in `mod tests`
    /// ist modul-privat.
    async fn register_host(broker: &Broker, ns: &str, tx: &Tx) {
        let mut map = broker.namespaces.lock().await;
        let namespace = map.entry(ns.into()).or_insert_with(Namespace::new);
        namespace.host = Some(tx.clone());
        namespace.host_last_seen = now_ms();
        namespace.host_weg_seit = None;
    }

    /// Liest `court`/`seq` aus einem Nudge-Text-Frame (wie in `mod tests`).
    fn nudge_of(m: Message) -> (i64, u64) {
        let Message::Text(t) = m else {
            panic!("kein Text-Frame");
        };
        let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap();
        (v["court"].as_i64().unwrap(), v["seq"].as_u64().unwrap())
    }

    /// Ist der Frame ein `session_superseded` (abgelöstes Tablet)?
    fn is_superseded(m: &Message) -> bool {
        let Message::Text(t) = m else { return false };
        serde_json::from_str::<serde_json::Value>(t.as_str())
            .ok()
            .and_then(|v| v["type"].as_str().map(|s| s == "session_superseded"))
            .unwrap_or(false)
    }

    /// Bekannte, erlaubte Fehlermeldungen des Ergebnis-Wegs (Cap/Timeout/
    /// Verbindungsverlust). Alles andere gilt als unerwartet.
    fn known_result_error(msg: Option<&str>) -> bool {
        matches!(
            msg,
            Some("Zu viele offene Übermittlungen – bitte kurz warten.")
                | Some("Zeitüberschreitung – bts-light hat nicht geantwortet.")
                | Some("bts-light ist nicht erreichbar.")
                | Some("bts-light ist nicht mit dem Relay verbunden.")
                | Some("Verbindung zu bts-light verloren.")
        )
    }

    // ─────────────────────────── Szenarien ─────────────────────────────────

    /// **Massen-Connect:** M NS × Host × F Felder × je T ringende Tablets + S
    /// Monitor-Subs, alle gleichzeitig. Endcheck: je NS `tablets.len() ==
    /// min(F, MAX_TABLETS_PER_NS)` (genau ein Halter je Feld), Subs-Summe
    /// `== min(S, MAX_MONITOR_SUBS)`, `namespaces.len() <= MAX_NAMESPACES` und
    /// KEIN Cap überschritten.
    async fn run_mass_connect(broker: Broker, p: &LoadParams) {
        let courts = p.courts_per_ns;
        let tablets = p.tablets_per_court;
        let subs = p.subs_per_ns;

        // rx im Hauptscope halten — nur tx-Klone wandern in die Tasks.
        let mut rxs: Vec<Receiver<Message>> = Vec::new();
        let mut host_rxs: Vec<Receiver<Message>> = Vec::new();
        let mut ns_list: Vec<String> = Vec::new();
        let mut set = JoinSet::new();

        for i in 0..p.namespaces {
            let ns = fresh_ns(i);
            let (host_tx, host_rx) = kanal_test();
            register_host(&broker, &ns, &host_tx).await;
            host_rxs.push(host_rx);

            // T Tablets je Feld, distinct device_id → genau eines wird Halter,
            // die übrigen bleiben passiv (Occupied), nichts wird abgelehnt,
            // solange F <= MAX_TABLETS_PER_NS.
            for c in 0..courts {
                for t in 0..tablets {
                    let (tx, rx) = kanal_test();
                    rxs.push(rx);
                    let b = broker.clone();
                    let ns_c = ns.clone();
                    let dev = format!("dev-{i}-{c}-{t}");
                    let court = c as i64;
                    set.spawn(async move {
                        attach_tablet(&b, &ns_c, court, &dev, &tx).await;
                    });
                }
            }
            // S Subs, gemischt court-spezifisch/„alle" — Deckel greift auf die
            // Summe.
            for s in 0..subs {
                let (tx, rx) = kanal_test();
                rxs.push(rx);
                let b = broker.clone();
                let ns_c = ns.clone();
                let court = if s % 2 == 0 {
                    Some((s % courts.max(1)) as i64)
                } else {
                    None
                };
                set.spawn(async move {
                    subscribe_monitor(&b, &ns_c, court, &tx).await;
                });
            }
            ns_list.push(ns);
        }

        while let Some(r) = set.join_next().await {
            r.expect("Task-Panik im Massen-Connect");
        }

        let map = broker.namespaces.lock().await;
        assert!(map.len() <= MAX_NAMESPACES, "Namespace-Cap eingehalten");
        for ns in &ns_list {
            let n = map.get(ns).expect("Namespace existiert");
            let expect_tablets = courts.min(MAX_TABLETS_PER_NS);
            assert_eq!(
                n.tablets.len(),
                expect_tablets,
                "genau ein Halter je Feld, Cap eingehalten"
            );
            assert!(
                n.tablets.len() <= MAX_TABLETS_PER_NS,
                "Tablet-Cap nie überschritten"
            );
            let sub_total: usize =
                n.monitor_subs.values().map(Vec::len).sum::<usize>() + n.monitor_subs_all.len();
            assert_eq!(
                sub_total,
                subs.min(MAX_MONITOR_SUBS),
                "Subs-Summe == min(S, Deckel)"
            );
            assert!(
                sub_total <= MAX_MONITOR_SUBS,
                "Monitor-Cap nie überschritten"
            );
        }
        // rx/host_rx bewusst bis hier halten (Sender-Klone sonst ausgesiebt).
        drop(rxs);
        drop(host_rxs);
    }

    /// **Reconnect-Sturm:** je Feld ringen T Tasks per `take_over_court`
    /// (distinct device_id) um den Slot. Der Mutex serialisiert die `insert`s:
    /// der erste trifft den leeren Slot (kein Supersede), die restlichen `T-1`
    /// verdrängen den Vorgänger. Endcheck je Feld: GENAU ein Halter (Identität
    /// offen), Superseded-Summe `== T-1`, kein Panic.
    async fn run_reconnect_storm(broker: Broker, p: &LoadParams) {
        let t = p.tablets_per_court;
        // Je (NS, Feld) alle rx sammeln, um die Superseded-Frames zu zählen.
        let mut groups: Vec<(String, i64, Vec<Receiver<Message>>)> = Vec::new();
        let mut set = JoinSet::new();

        for i in 0..p.namespaces {
            let ns = fresh_ns(i);
            for c in 0..p.courts_per_ns {
                let court = c as i64;
                let mut court_rx = Vec::with_capacity(t);
                for k in 0..t {
                    let (tx, rx) = kanal_test();
                    court_rx.push(rx);
                    let b = broker.clone();
                    let ns_c = ns.clone();
                    let dev = format!("dev-{i}-{c}-{k}");
                    set.spawn(async move {
                        take_over_court(&b, &ns_c, court, &dev, &tx).await;
                    });
                }
                groups.push((ns.clone(), court, court_rx));
            }
        }

        while let Some(r) = set.join_next().await {
            r.expect("Task-Panik im Reconnect-Sturm");
        }

        let map = broker.namespaces.lock().await;
        for (ns, court, mut court_rx) in groups {
            let n = map.get(&ns).expect("Namespace existiert");
            assert!(
                n.tablets.contains_key(&court),
                "Feld {court} hat genau einen Halter"
            );
            let mut superseded = 0usize;
            for rx in court_rx.iter_mut() {
                while let Ok(m) = rx.try_recv() {
                    assert!(is_superseded(&m), "nur Ablöse-Frames erwartet");
                    superseded += 1;
                }
            }
            assert_eq!(superseded, t - 1, "Feld {court}: genau T-1 Ablösungen");
        }
    }

    /// **Nudge-Fan-out:** ein Namespace A mit je Feld einem court-spezifischen
    /// Sub + einem „alle"-Sub; dazu ein Fremd-Namespace B mit Sub. Viele
    /// `notify_monitor`-Tasks feuern `N_c` Nudges je Feld. Endcheck: jeder
    /// court-c-Sub sah GENAU `N_c` Nudges (alle `court==c`), der „alle"-Sub sah
    /// `Σ N_c`, der Fremd-NS-Sub 0 (Isolation). `seq`-Reihenfolge NICHT geprüft.
    async fn run_nudge_fanout(broker: Broker, p: &LoadParams) {
        let courts = p.courts_per_ns;
        let notifies = p.notifies_per_court;
        let nsa = fresh_ns(0);
        let nsb = fresh_ns(1);

        // Hosts, damit `subscribe_monitor` die Namespaces bespielt. Die Host-rx
        // bleiben bis Funktionsende gebunden (nicht `let _ = …`, das dropt).
        let (ha, _rha) = kanal_test();
        let (hb, _rhb) = kanal_test();
        register_host(&broker, &nsa, &ha).await;
        register_host(&broker, &nsb, &hb).await;

        // court-spezifische Subs (Index == Feld), „alle"-Sub, Fremd-NS-Sub.
        let mut court_rx: Vec<Receiver<Message>> = Vec::with_capacity(courts);
        for c in 0..courts {
            let (tx, rx) = kanal_test();
            subscribe_monitor(&broker, &nsa, Some(c as i64), &tx).await;
            court_rx.push(rx);
        }
        let (tx_all, mut all_rx) = kanal_test();
        subscribe_monitor(&broker, &nsa, None, &tx_all).await;
        let (tx_f, mut foreign_rx) = kanal_test();
        subscribe_monitor(&broker, &nsb, Some(0), &tx_f).await;

        let mut set = JoinSet::new();
        for c in 0..courts {
            for _ in 0..notifies {
                let b = broker.clone();
                let ns = nsa.clone();
                let court = c as i64;
                set.spawn(async move {
                    let mut m = b.namespaces.lock().await;
                    if let Some(n) = m.get_mut(&ns) {
                        notify_monitor(n, court);
                    }
                });
            }
        }
        while let Some(r) = set.join_next().await {
            r.expect("Task-Panik im Nudge-Fan-out");
        }

        for (c, rx) in court_rx.iter_mut().enumerate() {
            let mut cnt = 0usize;
            while let Ok(m) = rx.try_recv() {
                let (court, _seq) = nudge_of(m);
                assert_eq!(court, c as i64, "court-Sub sah nur sein Feld");
                cnt += 1;
            }
            assert_eq!(cnt, notifies, "Feld {c}: genau N_c Nudges");
        }
        let mut all_cnt = 0usize;
        while all_rx.try_recv().is_ok() {
            all_cnt += 1;
        }
        assert_eq!(all_cnt, courts * notifies, "„alle\"-Sub sah Σ N_c");
        assert!(
            foreign_rx.try_recv().is_err(),
            "Fremd-NS-Sub blieb still (Isolation)"
        );
    }

    /// **Ergebnis-Schwall:** je NS ein Host + eine schlanke Acker-Task, die die
    /// weitergeleiteten `RelayFrame::Result` sofort mit `HostFrame::ResultAck`
    /// beantwortet. Viele parallele `result`-`POST`s (inkl. idempotenter Retries
    /// mit geteilter `match_id`). Endcheck: je NS `pending.is_empty()`; jede
    /// Antwort `ok()` ODER bekannter Fehlerstring; `MAX_PENDING_PER_NS` nie
    /// überschritten (Nachweis = End-`pending` leer); kein Panic.
    async fn run_result_storm(broker: Broker, p: &LoadParams) {
        let results = p.results;
        let courts = p.courts_per_ns.max(1);
        let mut ns_list: Vec<String> = Vec::new();
        let mut ackers: Vec<tokio::task::JoinHandle<()>> = Vec::new();

        for i in 0..p.namespaces {
            let ns = fresh_ns(i);
            let (host_tx, mut host_rx) = kanal_test();
            register_host(&broker, &ns, &host_tx).await;
            // Schlanke Acker-Task: Frame lesen → `reqId` ziehen → sofort acken.
            // So schlägt das 8-s-`RESULT_TIMEOUT` nie zu. `host_tx` wandert mit
            // (jeder Klon erfüllt den `same_channel`-Check); die Task wird nach
            // dem Join der POSTs abgebrochen (sie hält selbst einen Sender).
            let b = broker.clone();
            let ns_c = ns.clone();
            let acker = tokio::spawn(async move {
                while let Some(msg) = host_rx.recv().await {
                    let Message::Text(txt) = msg else { continue };
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(txt.as_str()) else {
                        continue;
                    };
                    if let Some(req_id) = v.get("reqId").and_then(|x| x.as_u64()) {
                        handle_host_frame(
                            &b,
                            &ns_c,
                            HostFrame::ResultAck {
                                req_id,
                                ok: true,
                                error: None,
                                permanent: false,
                                superseded: false,
                            },
                            &host_tx,
                        )
                        .await;
                    }
                }
            });
            ackers.push(acker);
            ns_list.push(ns);
        }

        let mut set: JoinSet<ResultResponse> = JoinSet::new();
        for ns in &ns_list {
            for k in 0..results {
                let b = broker.clone();
                let ns_c = ns.clone();
                // Geteilte `match_id` für ~die Hälfte = idempotente Retries;
                // der Relay vergibt je POST dennoch eine eigene `req_id`.
                let match_id = (k % (results / 2 + 1)) as i64;
                let court_id = (k % courts) as i64;
                set.spawn(async move {
                    let body = ResultBody {
                        match_id,
                        court_id,
                        court_label: String::new(),
                        sets: Vec::new(),
                        retired: false,
                        walkover: false,
                        winner: None,
                        cascade_walkover: false,
                        shuttles: None,
                    };
                    result(State(b), Path(ns_c), Json(body)).await.0
                });
            }
        }
        while let Some(r) = set.join_next().await {
            let resp = r.expect("Task-Panik im Ergebnis-Schwall");
            assert!(
                resp.ok || known_result_error(resp.error.as_deref()),
                "Antwort ok() oder bekannter Fehler, war: {resp:?}"
            );
        }

        // Alle POSTs sind zurück → jeder weitergeleitete Frame wurde entweder
        // geackt (pending entfernt) oder lief in den Timeout (Handler entfernt
        // pending selbst). Die Acker werden jetzt abgebrochen.
        for acker in &ackers {
            acker.abort();
        }
        let map = broker.namespaces.lock().await;
        for ns in &ns_list {
            let empty = map.get(ns).map(|n| n.pending.is_empty()).unwrap_or(true);
            assert!(
                empty,
                "je NS keine offenen Übermittlungen (Cap nie gerissen)"
            );
        }
    }

    /// **Cleanup:** ein voll bespielter Namespace (Host + je Feld ein Tablet +
    /// S Subs) wird komplett getrennt. Endcheck: nach dem Austragen aller Subs
    /// sind die Sub-Listen `is_empty`; nach Host-Freigabe + Tablet-Detach ist
    /// der Namespace via `Namespace::is_empty()` aus `namespaces` entfernt
    /// (kein unbegrenztes Wachsen).
    async fn run_cleanup(broker: Broker, p: &LoadParams) {
        let courts = p.courts_per_ns;
        let subs = p.subs_per_ns;
        let mut ns_list: Vec<String> = Vec::new();
        // Pro NS die Sende-Enden + rx aufbewahren (detach/unsubscribe brauchen
        // den EIGENEN Sender via `same_channel`).
        let mut per_ns_tablets: Vec<Vec<(i64, Tx)>> = Vec::new();
        let mut per_ns_subs: Vec<Vec<(Option<i64>, Tx)>> = Vec::new();
        let mut host_txs: Vec<Tx> = Vec::new();
        let mut keep_rx: Vec<Receiver<Message>> = Vec::new();

        for i in 0..p.namespaces {
            let ns = fresh_ns(i);
            let (host_tx, host_rx) = kanal_test();
            register_host(&broker, &ns, &host_tx).await;
            keep_rx.push(host_rx);

            let mut tablets = Vec::with_capacity(courts);
            for c in 0..courts {
                let (tx, rx) = kanal_test();
                keep_rx.push(rx);
                let dev = format!("dev-{i}-{c}");
                attach_tablet(&broker, &ns, c as i64, &dev, &tx).await;
                tablets.push((c as i64, tx));
            }
            let mut sub_list = Vec::with_capacity(subs);
            for s in 0..subs {
                let (tx, rx) = kanal_test();
                keep_rx.push(rx);
                let court = if s % 2 == 0 {
                    Some((s % courts.max(1)) as i64)
                } else {
                    None
                };
                subscribe_monitor(&broker, &ns, court, &tx).await;
                sub_list.push((court, tx));
            }

            per_ns_tablets.push(tablets);
            per_ns_subs.push(sub_list);
            host_txs.push(host_tx);
            ns_list.push(ns);
        }

        // Phase A (nebenläufig): alle Subs austragen. Der Namespace lebt noch
        // (Host + Tablets), also lässt sich die leere Sub-Liste danach prüfen.
        let mut set = JoinSet::new();
        for (ns, sub_list) in ns_list.iter().zip(per_ns_subs) {
            for (court, tx) in sub_list {
                let b = broker.clone();
                let ns_c = ns.clone();
                set.spawn(async move {
                    unsubscribe_monitor(&b, &ns_c, court, &tx).await;
                });
            }
        }
        while let Some(r) = set.join_next().await {
            r.expect("Task-Panik beim Sub-Austragen");
        }
        {
            let map = broker.namespaces.lock().await;
            for ns in &ns_list {
                let n = map.get(ns).expect("Namespace lebt noch (Host+Tablets)");
                assert!(n.monitor_subs.is_empty(), "court-Sub-Listen leer");
                assert!(n.monitor_subs_all.is_empty(), "„alle\"-Sub-Liste leer");
            }
        }

        // Host-Slot je NS freigeben (setzt nur `host = None`, entfernt nicht) —
        // danach räumt der LETZTE Tablet-Detach den nun leeren Namespace ab.
        {
            let mut map = broker.namespaces.lock().await;
            for (ns, host_tx) in ns_list.iter().zip(&host_txs) {
                if let Some(n) = map.get_mut(ns) {
                    release_host_slot(n, host_tx);
                }
            }
        }

        // Phase B (nebenläufig): alle Tablets trennen. Der letzte Detach je NS
        // sieht `is_empty()` und entfernt den Namespace.
        let mut set = JoinSet::new();
        for (ns, tablets) in ns_list.iter().zip(per_ns_tablets) {
            for (court, tx) in tablets {
                let b = broker.clone();
                let ns_c = ns.clone();
                set.spawn(async move {
                    detach_tablet(&b, &ns_c, court, &tx).await;
                });
            }
        }
        while let Some(r) = set.join_next().await {
            r.expect("Task-Panik beim Tablet-Detach");
        }

        // Der Namespace überlebt den Abgang für die Karenz; danach entfernt
        // ihn der Aufräum-Lauf.
        fegen(&broker, now_ms() + DATEN_FRIST_MS).await;
        let map = broker.namespaces.lock().await;
        for ns in &ns_list {
            assert!(
                map.get(ns).is_none(),
                "Namespace nach vollständiger Trennung entfernt"
            );
        }
        drop(keep_rx);
    }

    /// **Cap-Boundary:** treibt die Deckel ABSICHTLICH ÜBER ihre Grenze und
    /// prüft, dass GENAU am Deckel abgeschnitten wird (Überschuss abgewiesen).
    /// Anders als die übrigen Szenarien (die unter den Caps bleiben und deren
    /// `== min(N, Cap)` sich auf `== N` reduziert) macht DAS die ADR-0019-Aussage
    /// „Cap-Einhaltung bewiesen" wahr: entfernte man einen Cap-Check im Broker,
    /// würde `== Cap` rot (Review-Befund MEDIUM). `over` = Überschuss über den
    /// Deckel. Alle Abos/Attaches laufen nebenläufig gegen den Namespace-Mutex.
    async fn run_cap_boundary(broker: Broker, over: usize) {
        let ns = fresh_ns(0);
        let (host_tx, host_rx) = kanal_test();
        register_host(&broker, &ns, &host_tx).await;

        let mut rxs: Vec<Receiver<Message>> = Vec::new();
        let mut set = JoinSet::new();

        // Monitor-Subs: MAX_MONITOR_SUBS + over Abos (alle in die „alle"-Liste).
        for _ in 0..(MAX_MONITOR_SUBS + over) {
            let (tx, rx) = kanal_test();
            rxs.push(rx);
            let b = broker.clone();
            let ns_c = ns.clone();
            set.spawn(async move {
                subscribe_monitor(&b, &ns_c, None, &tx).await;
            });
        }
        // Tablets: MAX_TABLETS_PER_NS + over DISTINKTE Felder (je ein Tablet) —
        // jenseits des Deckels wird ein neues Feld abgewiesen.
        for c in 0..(MAX_TABLETS_PER_NS + over) {
            let (tx, rx) = kanal_test();
            rxs.push(rx);
            let b = broker.clone();
            let ns_c = ns.clone();
            let dev = format!("cap-dev-{c}");
            let court = c as i64;
            set.spawn(async move {
                attach_tablet(&b, &ns_c, court, &dev, &tx).await;
            });
        }
        while let Some(r) = set.join_next().await {
            r.expect("Task-Panik im Cap-Boundary");
        }

        let map = broker.namespaces.lock().await;
        let n = map.get(&ns).expect("Namespace existiert");
        let sub_total: usize =
            n.monitor_subs.values().map(Vec::len).sum::<usize>() + n.monitor_subs_all.len();
        assert_eq!(
            sub_total, MAX_MONITOR_SUBS,
            "Monitor-Sub-Cap schneidet GENAU am Deckel ab (Überschuss abgewiesen)"
        );
        assert_eq!(
            n.tablets.len(),
            MAX_TABLETS_PER_NS,
            "Tablet-Cap schneidet GENAU am Deckel ab (Überschuss abgewiesen)"
        );
        drop(rxs);
        drop(host_rx);
    }

    // ─────────────────── Leichte CI-Wache (Sekunden, grün) ──────────────────

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn light_cap_boundary() {
        // over=4: knapp über MAX_MONITOR_SUBS/MAX_TABLETS_PER_NS, schnell +
        // deterministisch (der Deckel ist eine harte Grenze unter dem Mutex).
        tokio::time::timeout(
            Duration::from_secs(10),
            run_cap_boundary(Broker::new("t".into()), 4),
        )
        .await
        .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn light_mass_connect() {
        let p = light();
        tokio::time::timeout(p.timeout, run_mass_connect(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn light_reconnect_storm() {
        let p = light();
        tokio::time::timeout(p.timeout, run_reconnect_storm(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn light_nudge_fanout() {
        let p = light();
        tokio::time::timeout(p.timeout, run_nudge_fanout(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn light_result_storm() {
        let p = light();
        tokio::time::timeout(p.timeout, run_result_storm(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn light_cleanup() {
        let p = light();
        tokio::time::timeout(p.timeout, run_cleanup(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    // ────────────── Schwere Soak-Variante (manuell, `--ignored`) ────────────

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "Soak: manuell vor dem Turnier (cargo test -p bts-relay -- --ignored)"]
    async fn soak_cap_boundary() {
        // Deutlich über dem Deckel — die harte Grenze muss auch unter starkem
        // gleichzeitigem Andrang exakt greifen.
        tokio::time::timeout(
            Duration::from_secs(60),
            run_cap_boundary(Broker::new("t".into()), 128),
        )
        .await
        .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "Soak: manuell vor dem Turnier (cargo test -p bts-relay -- --ignored)"]
    async fn soak_mass_connect() {
        let p = soak();
        tokio::time::timeout(p.timeout, run_mass_connect(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "Soak: manuell vor dem Turnier (cargo test -p bts-relay -- --ignored)"]
    async fn soak_reconnect_storm() {
        let p = soak();
        tokio::time::timeout(p.timeout, run_reconnect_storm(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "Soak: manuell vor dem Turnier (cargo test -p bts-relay -- --ignored)"]
    async fn soak_nudge_fanout() {
        let p = soak();
        tokio::time::timeout(p.timeout, run_nudge_fanout(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "Soak: manuell vor dem Turnier (cargo test -p bts-relay -- --ignored)"]
    async fn soak_result_storm() {
        let p = soak();
        tokio::time::timeout(p.timeout, run_result_storm(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "Soak: manuell vor dem Turnier (cargo test -p bts-relay -- --ignored)"]
    async fn soak_cleanup() {
        let p = soak();
        tokio::time::timeout(p.timeout, run_cleanup(Broker::new("t".into()), &p))
            .await
            .expect("Timeout = Hang → Testfehler");
    }
}
