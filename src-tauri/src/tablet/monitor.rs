//! Court-Monitor: gemeinsame Helfer für die read-only TV-Anzeige am
//! Spielfeld.
//!
//! Die Anzeige-Seite selbst ist `assets/monitor.html`. Hier liegen die
//! serverseitigen Bausteine, die der LAN-Server, der Relay-Client und die
//! Werbebild-Verwaltung teilen: Werbebild-Verzeichnis, Dateinamen-
//! Validierung und der Bau des [`MonitorState`].

use std::collections::HashMap;
use std::path::Path;

use relay_proto::{
    device_code, AdStyleWire, MonitorConfig, MonitorMatch, MonitorPlayer, MonitorState,
    MonitorTarget, SetAb,
};

use crate::btp::model::BtpPlayer;
use crate::config::CourtMonitorConfig;
use crate::tablet::state::MonitorCourt;

/// Server-Zeit in Millisekunden seit Epoch. Wird in den `MonitorState`
/// gelegt (`server_now_ms`), damit der TV den Pausen-Countdown relativ
/// zur Server-Uhr rechnet statt zur eigenen (oft driftenden) Pi-Uhr.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Unterverzeichnis im App-Datenverzeichnis für die Werbebilder.
pub const AD_DIR_NAME: &str = "court-ads";

/// Erlaubte Bild-Endungen für Werbebilder.
const IMAGE_EXTS: [&str; 5] = ["jpg", "jpeg", "png", "webp", "gif"];

/// Ist `name` ein zulässiger Werbebild-Dateiname? Erlaubt nur einen reinen
/// Dateinamen (kein Pfad, keine `..`) mit Bild-Endung – schützt die
/// `/ads/{file}`-Route gegen Pfad-Traversal.
pub fn is_safe_image_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    if name.contains(['/', '\\']) || name.contains("..") {
        return false;
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return false;
    }
    image_ext(name).is_some()
}

/// Liefert die (kleingeschriebene) Bild-Endung, falls `name` eine trägt.
pub fn image_ext(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    IMAGE_EXTS
        .into_iter()
        .find(|ext| lower.ends_with(&format!(".{ext}")))
}

/// MIME-Typ einer Bilddatei anhand ihrer Endung.
pub fn image_mime(name: &str) -> &'static str {
    match image_ext(name) {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/jpeg",
    }
}

/// Listet die Werbebild-Dateinamen im Verzeichnis, alphabetisch sortiert.
/// Ein fehlendes Verzeichnis ergibt eine leere Liste.
pub fn list_ads(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_safe_image_name(n))
        .collect();
    names.sort();
    names
}

/// Dateiname der Werbebild-Label-Persistenz (im selben App-Config-
/// Verzeichnis wie [`MONITOR_ASSIGN_FILE`]). Mapping: Dateiname →
/// Anzeigename. Fehlende Eintraege bedeuten "kein Label gesetzt" und
/// werden in der UI als Dateiname dargestellt.
pub const AD_LABELS_FILE: &str = "court-ad-labels.json";

/// Liest die Werbebild-Labels aus der JSON-Datei. Fehlende oder
/// kaputte Datei → leere Map (kein Fehler – Labels sind rein optional).
pub fn read_ad_labels(path: &Path) -> HashMap<String, String> {
    let Ok(j) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str(&j).unwrap_or_default()
}

/// Schreibt eine Datei **atomar**: erst in eine temporäre Datei im selben
/// Verzeichnis, dann per `rename` über die Zieldatei. So sieht ein gleichzeitig
/// lesender Poll (z. B. `/monitor/state` jede Sekunde je Monitor) NIE eine halb
/// geschriebene Datei — sonst lieferte `serde_json::from_str` einen Fehler und
/// die Lese-Funktionen fielen auf eine leere Map zurück (Ursache für „Kombi
/// zeigt keine Daten", Turnier 2026-06-14).
fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

/// Schreibt die Werbebild-Labels in die JSON-Datei. Leere Werte werden
/// nicht persistiert (kein Punkt, "" zu speichern).
pub fn write_ad_labels(path: &Path, labels: &HashMap<String, String>) -> std::io::Result<()> {
    let cleaned: HashMap<&String, &String> = labels.iter().filter(|(_, v)| !v.is_empty()).collect();
    let json = serde_json::to_string_pretty(&cleaned).unwrap_or_else(|_| "{}".to_string());
    write_atomic(path, &json)
}

/// Datei mit den Werbebildern, die **zusätzlich klein in der oberen Leiste**
/// diverser Anzeigeseiten erscheinen sollen (neben dem Turnierlogo). Bewusst
/// getrennt von den Labels und ein reines String-Array — so bleibt der
/// Labels-Store unberührt und die Datei ist abwärtskompatibel (fehlt sie,
/// steht kein Bild in der Leiste). Liegt im `court-ads/`-Verzeichnis; ihre
/// `.json`-Endung fällt bei [`list_ads`] durchs Bild-Filter, stört den
/// Bildpool also nicht.
pub const AD_BAR_FILE: &str = "court-ad-bar.json";

/// Liest die Menge der als „Leisten-Sponsor" markierten Dateinamen. Fehlende
/// oder kaputte Datei → leere Menge (kein Fehler — die Markierung ist optional).
pub fn read_ad_bar(path: &Path) -> std::collections::HashSet<String> {
    read_namen_menge(path)
}

/// Schreibt die „Leisten-Sponsor"-Markierungen (atomar, sortiert für stabile
/// Diffs).
pub fn write_ad_bar(
    path: &Path,
    marked: &std::collections::HashSet<String>,
) -> std::io::Result<()> {
    write_namen_menge(path, marked)
}

/// Datei mit den Werbebildern, die in der **Stream-Werbung** (OBS-Ebene
/// `/stream/werbung`) erscheinen dürfen (Spec `stream-werbung`, ADR 0092).
/// Eigene Datei im selben Format wie [`AD_BAR_FILE`] statt eines Felds im
/// Werbe-Stil: Eine ältere Version ignoriert sie, Update und Rollback bleiben
/// folgenlos. Fehlt sie, steht kein Bild im Stream — gewollt, ohne Häkchen
/// soll nichts in die Übertragung.
pub const AD_STREAM_FILE: &str = "court-ad-stream.json";

/// Liest die Menge der für den Stream freigegebenen Dateinamen. Fehlende oder
/// kaputte Datei → leere Menge.
pub fn read_ad_stream(path: &Path) -> std::collections::HashSet<String> {
    read_namen_menge(path)
}

/// Schreibt die Stream-Markierungen (atomar, sortiert).
pub fn write_ad_stream(
    path: &Path,
    marked: &std::collections::HashSet<String>,
) -> std::io::Result<()> {
    write_namen_menge(path, marked)
}

/// Gemeinsames Lesen der Markierungs-Dateien (reines String-Array).
fn read_namen_menge(path: &Path) -> std::collections::HashSet<String> {
    let Ok(j) = std::fs::read_to_string(path) else {
        return std::collections::HashSet::new();
    };
    serde_json::from_str::<Vec<String>>(&j)
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

/// Gemeinsames Schreiben der Markierungs-Dateien — sortiert, damit derselbe
/// Inhalt dieselben Bytes ergibt (der LAN-Zwischenstand schlüsselt daran).
fn write_namen_menge(
    path: &Path,
    marked: &std::collections::HashSet<String>,
) -> std::io::Result<()> {
    let mut list: Vec<&String> = marked.iter().collect();
    list.sort();
    let json = serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string());
    write_atomic(path, &json)
}

/// Datei mit dem **Anzeige-Stil je Werbebild** für das Leerlauf-Vollbild:
/// Hintergrundfarbe und ob die Feldbezeichnung mit erscheint (Spec
/// `werbung-hintergrund-und-feld`, ADR 0041).
///
/// **Dritter** Store neben Labels und Leisten-Markierung, und das mit Absicht:
/// [`read_ad_labels`] deserialisiert strikt nach `HashMap<String,String>` und
/// schluckt Fehler mit `unwrap_or_default()`. Würde man das Format dort
/// aufbohren, verlöre jede ältere Installation beim Auto-Update **still alle
/// Anzeigenamen** — und beim Rollback noch einmal. Eine eigene Datei ist in
/// beide Richtungen folgenlos: Wer sie nicht kennt, ignoriert sie.
/// Liegt im `court-ads/`-Verzeichnis; die `.json`-Endung fällt bei
/// [`list_ads`] durchs Bild-Filter.
pub const AD_STYLE_FILE: &str = "court-ad-style.json";

/// Vorgabe-Hintergrund des Leerlauf-Vollbilds — der Zustand vor dem Feature.
pub const AD_BG_DEFAULT: &str = "#000000";

/// Anzeige-Stil eines Werbebilds.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AdStyle {
    /// Hintergrundfarbe `#rrggbb` (Kleinbuchstaben) hinter dem Bild.
    #[serde(default = "bg_default")]
    pub bg: String,
    /// Feldbezeichnung über der Werbung zeigen?
    #[serde(default)]
    pub show_court: bool,
}

fn bg_default() -> String {
    AD_BG_DEFAULT.to_string()
}

impl Default for AdStyle {
    fn default() -> Self {
        Self {
            bg: bg_default(),
            show_court: false,
        }
    }
}

impl AdStyle {
    /// Ein Stil, der nichts vom Vorzustand abweicht, muss nicht gespeichert
    /// werden — so bleibt die Datei leer, solange niemand etwas einstellt.
    pub fn ist_vorgabe(&self) -> bool {
        self.bg == AD_BG_DEFAULT && !self.show_court
    }
}

/// Liest den Stil je Werbebild. Fehlende oder kaputte Datei → leere Map
/// (kein Fehler — der Stil ist optional, ohne ihn gilt die Vorgabe).
pub fn read_ad_style(path: &Path) -> HashMap<String, AdStyle> {
    let Ok(j) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    parse_ad_style(&j)
}

/// Der Parse-Schritt für sich — der Monitor-Server hält den Dateiinhalt
/// ohnehin schon in der Hand (er ist sein Cache-Schlüssel) und soll ihn nicht
/// ein zweites Mal lesen müssen.
pub fn parse_ad_style(roh: &str) -> HashMap<String, AdStyle> {
    let mut map: HashMap<String, AdStyle> = serde_json::from_str(roh).unwrap_or_default();
    // Ein von Hand verfälschter Farbwert darf nicht bis ins `style`-Attribut
    // einer Anzeigeseite durchreisen — dort wäre er eine Einschleusstelle.
    // Dieselbe Wächter-Haltung wie beim Hallen-Farb-Store.
    map.retain(|_, s| crate::hall_colors::ist_hex_farbe(&s.bg));
    map
}

/// Schreibt den Stil je Werbebild (atomar). Einträge, die nichts von der
/// Vorgabe abweichen, fallen raus.
pub fn write_ad_style(path: &Path, styles: &HashMap<String, AdStyle>) -> std::io::Result<()> {
    let cleaned: HashMap<&String, &AdStyle> =
        styles.iter().filter(|(_, s)| !s.ist_vorgabe()).collect();
    let json = serde_json::to_string_pretty(&cleaned).unwrap_or_else(|_| "{}".to_string());
    write_atomic(path, &json)
}

/// Schriftfarbe, die auf `bg` lesbar ist — relative Luminanz nach WCAG 2.1.
///
/// Bewusst **nicht** einstellbar: Es soll keinen Weg geben, die
/// Feldbezeichnung unlesbar zu konfigurieren (ADR 0041). Die Schwelle 0,179
/// ist der Punkt, an dem Weiß und Schwarz denselben Kontrastwert erreichen —
/// darüber gewinnt Schwarz, darunter Weiß.
pub fn schriftfarbe(bg: &str) -> &'static str {
    const HELL: &str = "#ffffff";
    const DUNKEL: &str = "#111111";
    if !crate::hall_colors::ist_hex_farbe(bg) {
        // Unbekannte Form → Vorgabe ist Schwarz, also helle Schrift.
        return HELL;
    }
    let kanal = |i: usize| -> f64 {
        let roh = u8::from_str_radix(&bg[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        // sRGB linearisieren, sonst wirkt jedes Mittelgrau zu hell.
        if roh <= 0.040_45 {
            roh / 12.92
        } else {
            ((roh + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminanz = 0.2126 * kanal(1) + 0.7152 * kanal(3) + 0.0722 * kanal(5);
    if luminanz > 0.179 {
        DUNKEL
    } else {
        HELL
    }
}

/// Werbebilder samt ihrem Anzeige-Stil — zwei index-parallele Listen, die
/// nur gemeinsam Sinn ergeben und deshalb auch gemeinsam gereicht werden.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdAnzeige {
    /// Kennungen der Bilder (LAN: Dateiname, Cloud: Index).
    pub ids: Vec<String>,
    /// Stil je Bild, gleiche Reihenfolge; leer = überall Vorgabe.
    pub stile: Vec<AdStyleWire>,
}

/// Baut die Wire-Stile **index-parallel** zu `files` (ADR 0041) und rechnet
/// dabei die Kontrastschrift — hier und nur hier.
///
/// Hat kein einziges Bild einen abweichenden Stil, kommt eine leere Liste
/// zurück: Dann muss gar nichts über den Draht, und eine Anzeige, die das
/// Feld nicht kennt, sieht denselben leeren Fall wie vor dem Feature.
pub fn ad_styles_fuer(files: &[String], styles: &HashMap<String, AdStyle>) -> Vec<AdStyleWire> {
    if styles.is_empty() {
        return Vec::new();
    }
    files
        .iter()
        .map(|f| match styles.get(f) {
            Some(s) => AdStyleWire {
                bg: s.bg.clone(),
                fg: schriftfarbe(&s.bg).to_string(),
                show_court: s.show_court,
            },
            None => AdStyleWire::default(),
        })
        .collect()
}

/// Übersetzt die persistierte [`CourtMonitorConfig`] in die Wire-Form.
pub fn to_monitor_config(c: &CourtMonitorConfig) -> MonitorConfig {
    MonitorConfig {
        ad_interval_s: c.ad_interval_s,
        show_discipline: c.show_discipline,
        show_round: c.show_round,
        show_match_number: c.show_match_number,
        show_timer: c.show_timer,
        show_match_clock: c.show_match_clock,
        show_ads: c.show_ads,
        layout: c.layout.clone(),
        push_fallback_slow: c.push_fallback_slow,
        // Die Datenschalter folgen den Plätzen: Was kein Platz zeigt, geht
        // gar nicht erst raus — auch das Relay filtert nach ihnen.
        show_nations: c.nation_an(),
        show_clubs: c.verein_an(),
        name_davor: c.name_davor.als_str().to_string(),
        name_darunter: c.name_darunter.als_str().to_string(),
        stream_nations: c.stream_nations,
        stream_clubs: c.stream_clubs,
    }
}

/// Baut den vollständigen Anzeige-Zustand eines Feldes (LAN-Pfad).
/// `court_id` ist die Feld-Identität, `court_label` der Anzeigename.
pub fn build_monitor_state(
    court_id: i64,
    court_label: String,
    hall_color: Option<String>,
    court: MonitorCourt,
    config: &CourtMonitorConfig,
    call_timer: &crate::config::CallTimerConfig,
    ads: AdAnzeige,
) -> MonitorState {
    let sets: Vec<SetAb> = court.sets.iter().map(|&(a, b)| SetAb { a, b }).collect();
    let match_info = court.current_match.map(|m| MonitorMatch {
        match_id: m.id,
        discipline: m.discipline.as_str().to_string(),
        class_label: m.class_label.clone(),
        event_label: format!("{} {}", m.draw_name, m.round_name)
            .trim()
            .to_string(),
        match_number: m.match_num,
        team1: m.team1.iter().map(|p| player(p, config)).collect(),
        team2: m.team2.iter().map(|p| player(p, config)).collect(),
        sets,
        team1_seed: m.team1_seed.clone(),
        team2_seed: m.team2_seed.clone(),
    });
    MonitorState {
        court_id,
        court_label,
        hall_color,
        // Ordnung für die Anzeige (Spec monitor-livestand-push, S4) —
        // dieselbe Zahl, die der Nudge dieses Felds trägt.
        seq: court.seq,
        tournament_name: court.tournament_name,
        match_info,
        court_state: court.court_state,
        config: to_monitor_config(config),
        ads: ads.ids,
        ad_styles: ads.stile,
        command: None,
        device_code: String::new(),
        unassigned: false,
        host_offline: false,
        redirect_to: None,
        server_now_ms: now_ms(),
        on_court_since_ms: court.on_court_since_ms,
        call_timer: relay_proto::CallTimerView {
            enabled: call_timer.enabled,
            second_call_minutes: call_timer.second_call_minutes,
            third_call_minutes: call_timer.third_call_minutes,
        },
        // Den Stil setzt erst die Geräte-Route aus der Zuweisung (ADR 0068);
        // die feste Route `/court/{id}/state` liefert nie einen.
        stil: relay_proto::MonitorStil::Standard,
        turnier_timer: None,
    }
}

/// Ein Spieler für die Anzeige. Nation und Verein werden **hier** nach den
/// Schaltern gefiltert (ADR 0070) — was die Seite nicht bekommt, kann auch
/// keine URL sichtbar machen.
fn player(p: &BtpPlayer, config: &CourtMonitorConfig) -> MonitorPlayer {
    MonitorPlayer {
        name: p.name.clone(),
        // Vor- und Nachname getrennt aus den BTP-Daten – damit der
        // Court-Monitor sie exakt im Broadcast-Stil anzeigt, statt `name`
        // zu zerlegen.
        given: p.first.clone(),
        family: p.last.clone(),
        nationality: if config.nation_an() {
            p.nationality.clone()
        } else {
            None
        },
        club: if config.verein_an() {
            p.club.clone().filter(|c| !c.trim().is_empty())
        } else {
            None
        },
    }
}

/// Filtert Nation und Verein aus einer Feld-Übersicht, bevor sie an eine
/// Anzeige geht (`/health`, `/combo/state`; ADR 0070). Die interne
/// Übersicht für Desktop und TL-Web bleibt unberührt — gefiltert wird nur
/// die Kopie, die eine Anzeige zu sehen bekommt.
pub fn anzeige_filtern(
    courts: &mut [crate::tablet::state::CourtOverview],
    config: &CourtMonitorConfig,
) {
    for c in courts {
        if !config.nation_an() {
            c.team1_nationalities.clear();
            c.team2_nationalities.clear();
        }
        if !config.verein_an() {
            c.team1_clubs.clear();
            c.team2_clubs.clear();
        }
    }
}

// ─────────────────────────── Geräte-Verwaltung ────────────────────────────

/// Dateiname der Monitor-Geräte-Zuweisungen (im App-Config-Verzeichnis).
///
/// `…-v3`: der Wert-Typ ist seit dem Info-Monitor-Konzept ein
/// [`MonitorTarget`] (Feld ODER Info-Anzeige), vorher direkt eine `CourtID`
/// (v2) bzw. ein Feldname (v1). Eine vorhandene v2-Datei wird beim ersten
/// Lesen automatisch nach v3 migriert (jede CourtID → `Target::Court`),
/// die v1-Datei wird ignoriert.
pub const MONITOR_ASSIGN_FILE: &str = "monitor-assignments-v3.json";

/// Vorgänger-Dateiname (v2: nur CourtIDs). Wird beim Lesen als
/// Migrationsquelle benutzt, falls die v3-Datei fehlt.
const MONITOR_ASSIGN_FILE_V2: &str = "monitor-assignments-v2.json";

/// Liest die Geräte→Target-Zuweisungen aus der JSON-Datei.
/// Fehlt oder klemmt die Datei, ist die Zuweisung leer (kein Fehler).
///
/// **Reihenfolge:**
/// 1. v3-Datei lesen, wenn vorhanden — Erfolg → Map zurückgeben; **Fehler**
///    (Datei da, JSON kaputt) → leere Map. Eine vorhandene aber defekte
///    v3-Datei darf **nicht** auf v2 zurückfallen, sonst überschriebe
///    eine ältere v2 die jüngeren Info-Monitor-Zuweisungen (Code-Review
///    HIGH-Finding v0.9.19).
/// 2. Nur wenn v3-Datei **fehlt**: v2 als Migrationsquelle nutzen. Die
///    migrierte Map wird **sofort als v3 geschrieben**, damit die
///    Migration persistiert und Folge-Lesezugriffe direkt v3 finden.
pub fn read_assignments(path: &Path) -> HashMap<String, MonitorTarget> {
    // Schritt 1: v3 — Datei existiert?
    match std::fs::read_to_string(path) {
        Ok(j) => {
            // v3 da. JSON pro-Eintrag entserialisieren statt das ganze
            // Map auf einmal: bei einem **Downgrade** (z. B. zurück auf
            // v0.9.18/v0.9.19, die `ad_*`-Tags nicht kennen) würde sonst
            // ein einziger unbekannter Eintrag das gesamte File-Parse
            // zerstören → alle anderen Zuweisungen wären weg.
            // Mit `Value`-Zwischenstufe ignorieren wir nur die Einträge,
            // die wir nicht kennen, und bewahren die bekannten.
            // (Code-Review HIGH-Finding v0.9.21.)
            let raw: HashMap<String, serde_json::Value> =
                serde_json::from_str(&j).unwrap_or_default();
            return raw
                .into_iter()
                .filter_map(|(k, v)| serde_json::from_value(v).ok().map(|t| (k, t)))
                .collect();
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            // Lese-Fehler ungleich NotFound (Berechtigungen etc.):
            // konservativ leer, nicht implizit auf v2 wechseln.
            return HashMap::new();
        }
        Err(_) => {
            // NotFound → fällt durch zu Schritt 2.
        }
    }
    // Schritt 2: v3 fehlt → v2 als einmalige Migrationsquelle.
    let v2_path = path.with_file_name(MONITOR_ASSIGN_FILE_V2);
    let Ok(j) = std::fs::read_to_string(&v2_path) else {
        return HashMap::new();
    };
    let Ok(v2_map) = serde_json::from_str::<HashMap<String, i64>>(&j) else {
        return HashMap::new();
    };
    let migrated: HashMap<String, MonitorTarget> = v2_map
        .into_iter()
        .map(|(dev, court_id)| (dev, MonitorTarget::court(court_id)))
        .collect();
    // Persistenz: v3 sofort schreiben, damit die Migration einmalig bleibt.
    // Best-effort; Fehler werden bewusst ignoriert (Aufrufer sieht trotzdem
    // die migrierte Map; nächster Aufruf migriert eben nochmal).
    let _ = write_assignments(path, &migrated);
    migrated
}

/// Eine Zuweisung zur Zeit: Lesen, Ändern und Schreiben der Gerätedateien
/// gehören zusammen. Seit ADR 0112 schreiben zwei Wege (die Oberfläche und
/// die ferne Halle) — ohne Sperre ginge eine von zwei gleichzeitigen
/// Änderungen verloren.
static GERAETE_DATEIEN: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn geraete_dateien_sperren() -> std::sync::MutexGuard<'static, ()> {
    GERAETE_DATEIEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Setzt das Anzeige-Ziel eines Geräts (`None` = aufheben) und — falls
/// genannt — seine Kombi-Ausrichtung. **Der** Schreibweg für die Oberfläche
/// des Turnier-PCs und für die ferne Halle (ADR 0112).
///
/// Erst die Ausrichtung, dann die Zuweisung (ADR 0049): Zwei Dateien sind nie
/// gemeinsam atomar — in der anderen Reihenfolge stünde der TV schon auf der
/// Kombi, während noch die alte Ausrichtung gälte. `combo_vertical = None`
/// heißt **unverändert**, nicht „übereinander".
pub fn zuweisung_setzen(
    assign_path: &Path,
    device_id: &str,
    target: Option<MonitorTarget>,
    combo_vertical: Option<bool>,
) -> std::io::Result<()> {
    let _sperre = geraete_dateien_sperren();
    if combo_vertical.is_some() {
        let dir_path = assign_path.with_file_name(MONITOR_COMBO_DIR_FILE);
        let mut store = read_combo_dirs(&dir_path);
        store.apply_combo_dir(device_id, combo_vertical);
        write_combo_dirs(&dir_path, &store)?;
    }
    let mut map = read_assignments(assign_path);
    match target {
        Some(t) => {
            map.insert(device_id.to_string(), t);
        }
        None => {
            map.remove(device_id);
        }
    }
    write_assignments(assign_path, &map)
}

/// Schreibt die Geräte→Target-Zuweisungen als JSON (v3-Format).
pub fn write_assignments(path: &Path, map: &HashMap<String, MonitorTarget>) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(map).unwrap_or_else(|_| "{}".to_string());
    write_atomic(path, &json)
}

/// Dateiname der expliziten Hallen-Zuordnung je Monitor-Gerät (Geräte-ID →
/// Hallenname). Getrennt von den Feld-Zuweisungen, damit eine Halle auch für
/// nicht-feldgebundene Geräte (Info/Werbung/Kombi/unzugewiesen) gilt.
pub const MONITOR_HALLS_FILE: &str = "monitor-halls.json";

/// Liest die Geräte→Hallenname-Zuordnung. Fehlt/klemmt die Datei: leere Map.
pub fn read_halls(path: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Schreibt die Geräte→Hallenname-Zuordnung.
pub fn write_halls(path: &Path, map: &HashMap<String, String>) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(map).unwrap_or_else(|_| "{}".to_string());
    write_atomic(path, &json)
}

/// Dateiname der Kombi-Ausrichtung je Monitor-Gerät. Getrennt von den
/// Feld-Zuweisungen und von der Hallen-Zuordnung — die Begründung steht in
/// [ADR 0049](../../../docs/adr/0049-kombi-ausrichtung-eigene-geraete-datei.md):
/// am `MonitorTarget` hängend reiste die Ausrichtung über die Wire-Ebene zum
/// Relay, obwohl die Kombi-Anzeige reiner LAN-Betrieb ist, und ginge beim
/// Wechsel auf ein Einzelfeld verloren.
pub const MONITOR_COMBO_DIR_FILE: &str = "monitor-combo-dir.json";

/// Ausrichtung der Kombi-Anzeige je Gerät. `true` = Felder **nebeneinander**
/// (Hochformat je Feld), `false` = **übereinander**.
///
/// `last` merkt sich die zuletzt gewählte Ausrichtung als Vorschlagswert für
/// neu angelegte Kombi-Zuweisungen. Er wohnt hier und nicht in der Config,
/// weil jedes Config-Feld dem Rückschreiben des Setup-Assistenten unterliegt.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ComboDirStore {
    /// Geräte-ID → nebeneinander?
    #[serde(default)]
    pub devices: HashMap<String, bool>,
    /// Zuletzt gewählte Ausrichtung (Vorschlag für das nächste Gerät).
    #[serde(default)]
    pub last: bool,
}

impl ComboDirStore {
    /// Ausrichtung eines **bekannten** Geräts; unbekannt = übereinander.
    pub fn vertikal_fuer(&self, device_id: &str) -> bool {
        self.devices.get(device_id).copied().unwrap_or(false)
    }

    /// Ausrichtung für die Antwort an eine Kombi-Seite. `None`, wenn die Seite
    /// sich nicht als Gerät zu erkennen gibt (hand-getippte Kiosk-URL ohne
    /// `?device=`) — dann behält ihr URL-Startwert `?dir=v` das letzte Wort.
    pub fn ausrichtung_fuer(&self, device_id: Option<&str>) -> Option<bool> {
        device_id.map(|id| self.vertikal_fuer(id))
    }

    /// Setzt die Ausrichtung eines Geräts. `None` heißt **unverändert**, nicht
    /// „übereinander" — der Dropdown-Schlüssel des Bedienpanels trägt die
    /// Ausrichtung nicht, ein erneutes Auswählen derselben Kombi-Option darf
    /// sie also nicht still zurücksetzen.
    pub fn apply_combo_dir(&mut self, device_id: &str, vertical: Option<bool>) {
        let Some(v) = vertical else { return };
        self.devices.insert(device_id.to_string(), v);
        self.last = v;
    }
}

/// Liest die Kombi-Ausrichtungen. Fehlt/klemmt die Datei: Standardwerte.
pub fn read_combo_dirs(path: &Path) -> ComboDirStore {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Übernimmt den alten **globalen** Schalter `CourtMonitorConfig.combo_vertical`
/// einmalig in die Geräte-Datei und legt sie an. Gibt `true` zurück, wenn dabei
/// tatsächlich migriert wurde.
///
/// Merker ist die **Existenz** der Datei, nicht ein Config-Feld: Damit kann die
/// Migration sich nicht wiederholen und eine später von Hand geänderte
/// Ausrichtung überschreiben. Die Datei entsteht auch dann, wenn es (noch) kein
/// Kombi-Gerät gibt — sonst liefe die Migration bei jedem Start erneut.
pub fn migrate_combo_dirs(
    store_path: &Path,
    assignments: &HashMap<String, MonitorTarget>,
    global_vertical: bool,
) -> bool {
    if store_path.exists() {
        return false;
    }
    let mut store = ComboDirStore {
        last: global_vertical,
        ..Default::default()
    };
    for (device_id, target) in assignments {
        if matches!(target, MonitorTarget::CourtCombo { .. }) {
            store.devices.insert(device_id.clone(), global_vertical);
        }
    }
    write_combo_dirs(store_path, &store).is_ok()
}

/// Schreibt die Kombi-Ausrichtungen.
pub fn write_combo_dirs(path: &Path, store: &ComboDirStore) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(store).unwrap_or_else(|_| "{}".to_string());
    write_atomic(path, &json)
}

/// Anzeige-Zustand für ein noch keinem Feld zugewiesenes Gerät – der
/// Monitor zeigt damit die Kopplungs-Seite mit seinem Code.
pub fn unassigned_monitor_state(device_id: &str) -> MonitorState {
    MonitorState {
        court_id: 0,
        court_label: String::new(),
        // Kopplungs-Seite: kein Feld, keine Halle.
        hall_color: None,
        // Kein Feld, also keine Ordnung — die Seite zeigt nur ihren Code.
        seq: 0,
        tournament_name: String::new(),
        match_info: None,
        court_state: None,
        config: MonitorConfig::default(),
        ads: Vec::new(),
        ad_styles: Vec::new(),
        command: None,
        device_code: device_code(device_id),
        unassigned: true,
        host_offline: false,
        redirect_to: None,
        server_now_ms: now_ms(),
        on_court_since_ms: None,
        call_timer: relay_proto::CallTimerView::default(),
        stil: relay_proto::MonitorStil::Standard,
        turnier_timer: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn der_langsame_fallback_schalter_erreicht_die_anzeige() {
        // Spec monitor-livestand-push, S6. Der Schalter nützt nur, wenn er
        // die ganze Strecke überlebt: config.json → MonitorConfig →
        // JSON-Feld `pushFallbackSlow`, auf das die Seite schaut. Fällt er
        // unterwegs weg, pollt die Anzeige stillschweigend weiter im
        // 250-ms-Takt — die Entlastung bliebe unbemerkt aus.
        let mut cfg = crate::config::CourtMonitorConfig::default();
        assert!(!cfg.push_fallback_slow, "Standard ist aus");
        cfg.push_fallback_slow = true;

        let wire = to_monitor_config(&cfg);
        assert!(wire.push_fallback_slow);

        let json = serde_json::to_string(&wire).expect("serialisierbar");
        assert!(
            json.contains("\"pushFallbackSlow\":true"),
            "Feldname wie im Asset erwartet: {json}"
        );
    }

    /// Spec setzplaetze-anzeigen: Der Court-Monitor bekommt den Setzplatz im
    /// Monitor-Zustand, ohne Schalter.
    #[test]
    fn build_monitor_state_traegt_die_setzung() {
        use crate::btp::model::{BtpMatch, MatchResult, MatchStatus, ScoringFormat};
        let m = BtpMatch {
            event_name: String::new(),
            id: 7,
            draw_id: 1,
            planning_id: 0,
            from1: None,
            from2: None,
            display_order: None,
            highlight: 0,
            shuttles: 0,
            draw_name: "HE".into(),
            discipline: crate::btp::model::Discipline::MensSingles,
            class_label: String::new(),
            round_name: "Finale".into(),
            match_num: None,
            planned_time: None,
            team1: vec![],
            team2: vec![],
            entry1_id: 1,
            entry2_id: 2,
            team1_seed: None,
            team2_seed: Some("1".into()),
            court: None,
            court_id: Some(101),
            location_id: None,
            official1_id: None,
            official2_id: None,
            sets: vec![],
            winner: None,
            result: MatchResult::Normal,
            status: MatchStatus::OnCourt,
            finished_at: None,
            pause_ms: None,
            preparation_call_ts: None,
            preparation_hall: None,
            preparation_call_rank: None,
            scoring: ScoringFormat::default(),
        };
        let court = MonitorCourt {
            tournament_name: String::new(),
            current_match: Some(m),
            sets: vec![],
            court_state: None,
            on_court_since_ms: None,
            seq: 0,
        };
        let state = build_monitor_state(
            101,
            "1".into(),
            None,
            court,
            &crate::config::CourtMonitorConfig::default(),
            &crate::config::CallTimerConfig::default(),
            AdAnzeige::default(),
        );
        let mi = state.match_info.expect("Match am Feld");
        assert_eq!(mi.team1_seed, None);
        assert_eq!(mi.team2_seed.as_deref(), Some("1"));
    }

    // ─── Monitor-Stile + Nation/Verein (ADR 0068/0070) ───────────────────

    fn spieler_mit_allem() -> crate::btp::model::BtpPlayer {
        crate::btp::model::BtpPlayer {
            id: 1,
            name: "Anna Muster".into(),
            first: "Anna".into(),
            last: "Muster".into(),
            member_id: Some("05-123".into()),
            nationality: Some("GER".into()),
            club: Some("TSV X".into()),
        }
    }

    #[test]
    fn spieler_traegt_nation_und_verein_nur_mit_schalter() {
        let p = spieler_mit_allem();
        let standard = crate::config::CourtMonitorConfig::default();
        let a = player(&p, &standard);
        assert_eq!(
            a.nationality.as_deref(),
            Some("GER"),
            "Nation standardmäßig an"
        );
        assert_eq!(a.club, None, "Verein standardmäßig aus");

        let umgekehrt = crate::config::CourtMonitorConfig {
            name_davor: crate::config::NamenDavor::Logo,
            name_darunter: crate::config::NamenDarunter::Ohne,
            ..Default::default()
        };
        let b = player(&p, &umgekehrt);
        assert_eq!(b.nationality, None);
        assert_eq!(b.club.as_deref(), Some("TSV X"));

        // Leerer Verein reist nicht als leerer String.
        let leer = crate::btp::model::BtpPlayer {
            club: Some("  ".into()),
            ..p
        };
        assert_eq!(player(&leer, &umgekehrt).club, None);
    }

    /// Datenschutz-Wächter (Muster `the_state_never_carries_personal_data_
    /// beyond_its_purpose`): Was die Anzeige über einen Spieler bekommt, ist
    /// strukturell begrenzt — nie Lizenznummer, nie Vereins-/Nationsdaten an
    /// den Schaltern vorbei.
    #[test]
    fn monitor_state_traegt_verein_und_nation_nur_mit_schalter() {
        let p = spieler_mit_allem();
        let aus = crate::config::CourtMonitorConfig {
            name_davor: crate::config::NamenDavor::Ohne,
            name_darunter: crate::config::NamenDarunter::Ohne,
            ..Default::default()
        };
        let json = serde_json::to_value(player(&p, &aus)).unwrap();
        let schluessel: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for k in &schluessel {
            assert!(
                ["name", "given", "family", "nationality"].contains(k),
                "unerwartetes Feld {k} im Anzeige-Spieler"
            );
        }
        assert_eq!(json["nationality"], serde_json::Value::Null);
        let text = json.to_string();
        assert!(!text.contains("05-123"), "nie die Lizenznummer");
        assert!(!text.contains("TSV X"));
        assert!(!text.contains("GER"));
    }

    #[test]
    fn anzeige_filtern_leert_nur_was_ausgeschaltet_ist() {
        let feld = crate::tablet::state::CourtOverview {
            team1_nationalities: vec!["GER".into()],
            team2_nationalities: vec!["DEN".into()],
            team1_clubs: vec!["TSV X".into()],
            team2_clubs: vec!["SC Y".into()],
            ..Default::default()
        };
        let mut standard = vec![feld.clone()];
        anzeige_filtern(&mut standard, &crate::config::CourtMonitorConfig::default());
        assert_eq!(standard[0].team1_nationalities, vec!["GER".to_string()]);
        assert!(standard[0].team1_clubs.is_empty() && standard[0].team2_clubs.is_empty());

        let mut ohne_nation = vec![feld];
        anzeige_filtern(
            &mut ohne_nation,
            &crate::config::CourtMonitorConfig {
                name_davor: crate::config::NamenDavor::Ohne,
                name_darunter: crate::config::NamenDarunter::Verein,
                ..Default::default()
            },
        );
        assert!(ohne_nation[0].team1_nationalities.is_empty());
        assert!(ohne_nation[0].team2_nationalities.is_empty());
        assert_eq!(ohne_nation[0].team2_clubs, vec!["SC Y".to_string()]);
    }

    #[test]
    fn read_assignments_behaelt_court_mit_unbekanntem_stil() {
        // Downgrade-Fall (ADR 0068): Ein Stil aus einer neueren Fassung darf
        // das Gerät nicht unzugewiesen machen.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_ASSIGN_FILE);
        std::fs::write(
            &path,
            r#"{"a":{"kind":"court","court_id":5,"stil":"zukunft"},
                "b":{"kind":"court","court_id":6,"stil":"hell"}}"#,
        )
        .unwrap();
        let map = read_assignments(&path);
        assert_eq!(map["a"].court_id(), Some(5));
        assert_eq!(map["a"].stil(), relay_proto::MonitorStil::Standard);
        assert_eq!(map["b"].stil(), relay_proto::MonitorStil::Hell);
    }

    #[test]
    fn to_monitor_config_leitet_die_schalter_aus_den_plaetzen_ab() {
        let w = to_monitor_config(&crate::config::CourtMonitorConfig {
            name_davor: crate::config::NamenDavor::Logo,
            name_darunter: crate::config::NamenDarunter::Ohne,
            ..Default::default()
        });
        assert!(!w.show_nations);
        assert!(w.show_clubs);
        assert_eq!(
            (w.name_davor.as_str(), w.name_darunter.as_str()),
            ("logo", "ohne")
        );
        let w = to_monitor_config(&crate::config::CourtMonitorConfig {
            name_davor: crate::config::NamenDavor::Ohne,
            name_darunter: crate::config::NamenDarunter::Nation,
            ..Default::default()
        });
        assert!(w.show_nations && !w.show_clubs);
        assert_eq!(w.name_darunter, "nation");
    }

    #[test]
    fn safe_image_name_accepts_plain_images_rejects_traversal() {
        assert!(is_safe_image_name("ad-1.jpg"));
        assert!(is_safe_image_name("Sommerfest_2026.PNG"));
        assert!(!is_safe_image_name("../../etc/passwd"));
        assert!(!is_safe_image_name("ad/1.jpg"));
        assert!(!is_safe_image_name("ad-1.svg")); // keine Bild-Endung der Liste
        assert!(!is_safe_image_name("ad-1"));
        assert!(!is_safe_image_name(""));
    }

    #[test]
    fn image_mime_maps_by_extension() {
        assert_eq!(image_mime("x.png"), "image/png");
        assert_eq!(image_mime("x.JPG"), "image/jpeg");
        assert_eq!(image_mime("x.webp"), "image/webp");
    }

    #[test]
    fn read_halls_missing_file_is_empty_then_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join(MONITOR_HALLS_FILE);
        // Fehlt die Datei → leere Map (kein Fehler).
        assert!(read_halls(&path).is_empty());
        // Schreiben + Lesen erhält die Zuordnung.
        let mut map = HashMap::new();
        map.insert("dev-1".to_string(), "Halle 2".to_string());
        write_halls(&path, &map).unwrap();
        assert_eq!(
            read_halls(&path).get("dev-1").map(String::as_str),
            Some("Halle 2")
        );
    }

    #[test]
    fn read_halls_corrupt_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_HALLS_FILE);
        std::fs::write(&path, "{ kaputt").unwrap();
        assert!(read_halls(&path).is_empty());
    }

    #[test]
    fn read_write_assignments_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_ASSIGN_FILE);
        assert!(read_assignments(&path).is_empty()); // fehlende Datei → leer
        let mut map = HashMap::new();
        map.insert("dev-1".to_string(), MonitorTarget::court(103));
        map.insert(
            "dev-2".to_string(),
            MonitorTarget::InfoOverview { hall: None },
        );
        map.insert("dev-3".to_string(), MonitorTarget::InfoPreparation);
        map.insert(
            "dev-4".to_string(),
            MonitorTarget::InfoWinners { rank: None },
        );
        map.insert(
            "dev-5".to_string(),
            MonitorTarget::InfoWinners { rank: Some(1) },
        );
        write_assignments(&path, &map).unwrap();
        assert_eq!(read_assignments(&path), map);
    }

    #[test]
    fn read_write_ad_bar_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(AD_BAR_FILE);
        // Fehlende Datei → leere Menge.
        assert!(read_ad_bar(&path).is_empty());
        let mut set = std::collections::HashSet::new();
        set.insert("ad-1.png".to_string());
        set.insert("ad-2.jpg".to_string());
        write_ad_bar(&path, &set).unwrap();
        assert_eq!(read_ad_bar(&path), set);
        // Kaputte Datei → leere Menge (kein Fehler, Markierung ist optional).
        std::fs::write(&path, "{ kaputt").unwrap();
        assert!(read_ad_bar(&path).is_empty());
        // Leere Menge schreibt ein leeres Array, das wieder leer liest.
        write_ad_bar(&path, &std::collections::HashSet::new()).unwrap();
        assert!(read_ad_bar(&path).is_empty());
    }

    #[test]
    fn read_write_ad_stream_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(AD_STREAM_FILE);
        // Fehlende Datei → leere Menge: ohne Häkchen nichts im Stream.
        assert!(read_ad_stream(&path).is_empty());
        let mut set = std::collections::HashSet::new();
        set.insert("ad-1.png".to_string());
        set.insert("ad-3.webp".to_string());
        write_ad_stream(&path, &set).unwrap();
        assert_eq!(read_ad_stream(&path), set);
        // Getrennt von der Leiste: Die Leisten-Datei bleibt unberührt.
        assert!(read_ad_bar(&dir.path().join(AD_BAR_FILE)).is_empty());
        std::fs::write(&path, "{ kaputt").unwrap();
        assert!(read_ad_stream(&path).is_empty());
    }

    #[test]
    fn read_write_ad_style_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(AD_STYLE_FILE);
        // Fehlende Datei → leere Map, jedes Bild bekommt die Vorgabe.
        assert!(read_ad_style(&path).is_empty());

        let mut map = HashMap::new();
        map.insert(
            "ad-1.png".to_string(),
            AdStyle {
                bg: "#ffffff".to_string(),
                show_court: true,
            },
        );
        // Ein Eintrag, der nichts von der Vorgabe abweicht, wird nicht
        // gespeichert — sonst wüchse die Datei mit jedem Anfassen.
        map.insert("ad-2.jpg".to_string(), AdStyle::default());
        write_ad_style(&path, &map).unwrap();

        let gelesen = read_ad_style(&path);
        assert_eq!(gelesen.len(), 1, "nur der abweichende Eintrag bleibt");
        assert_eq!(gelesen["ad-1.png"].bg, "#ffffff");
        assert!(gelesen["ad-1.png"].show_court);

        // Kaputte Datei → leere Map (kein Fehler, der Stil ist optional).
        std::fs::write(&path, "{ kaputt").unwrap();
        assert!(read_ad_style(&path).is_empty());

        // Von Hand verfälschte Farbe fliegt beim Lesen raus, statt bis in ein
        // `style`-Attribut durchzureisen.
        std::fs::write(
            &path,
            r#"{"ad-3.png":{"bg":"red; background:url(x)","show_court":true}}"#,
        )
        .unwrap();
        assert!(read_ad_style(&path).is_empty(), "krumme Farbe muss raus");
    }

    #[test]
    fn eine_farbaenderung_aendert_den_dateiinhalt() {
        // Der Monitor-Server merkt sich den Stil am **Inhalt** der Datei, nicht
        // an (Änderungszeit, Größe). Der Grund steht hier als Test: Ein
        // Farbwechsel ist längenerhaltend, und Windows-Zeitstempel rücken nur
        // im ~15,6-ms-Takt vor — zwei Wechsel in einem Tick wären am alten
        // Schlüssel ununterscheidbar gewesen (Review 20.08.2026).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(AD_STYLE_FILE);
        let mut map = HashMap::new();
        map.insert(
            "ad-1.png".to_string(),
            AdStyle {
                bg: "#ff0000".to_string(),
                show_court: false,
            },
        );
        write_ad_style(&path, &map).unwrap();
        let vorher = std::fs::read_to_string(&path).unwrap();
        let laenge_vorher = vorher.len();

        map.insert(
            "ad-1.png".to_string(),
            AdStyle {
                bg: "#00ff00".to_string(),
                show_court: false,
            },
        );
        write_ad_style(&path, &map).unwrap();
        let nachher = std::fs::read_to_string(&path).unwrap();

        assert_eq!(
            laenge_vorher,
            nachher.len(),
            "Farbwechsel ist längenerhaltend — genau deshalb taugt die Größe nicht als Schlüssel"
        );
        assert_ne!(vorher, nachher, "der Inhalt unterscheidet sich sehr wohl");
        assert_eq!(parse_ad_style(&nachher)["ad-1.png"].bg, "#00ff00");
    }

    #[test]
    fn schriftfarbe_kontrastiert_zum_grund() {
        // Die beiden Ecken.
        assert_eq!(schriftfarbe("#000000"), "#ffffff");
        assert_eq!(schriftfarbe("#ffffff"), "#111111");
        // Beidseits der Schwelle: kräftiges Rot ist dunkel genug für helle
        // Schrift, ein Pastellgelb verlangt dunkle.
        assert_eq!(schriftfarbe("#c81432"), "#ffffff");
        assert_eq!(schriftfarbe("#ffe680"), "#111111");
        // Grün wiegt in der Luminanz am schwersten — mittleres Grün ist hell.
        assert_eq!(schriftfarbe("#00b050"), "#111111");
        // Unbekannte Form → wie auf der schwarzen Vorgabe.
        assert_eq!(schriftfarbe("rot"), "#ffffff");
        assert_eq!(schriftfarbe("#FFF"), "#ffffff");
    }

    #[test]
    fn read_assignments_migrates_v2_when_v3_absent() {
        // v2-Datei (Geräte-ID → CourtID als int) muss transparent in v3
        // (MonitorTarget::Court) übersetzt werden, wenn v3 noch nicht
        // existiert.
        let dir = tempfile::tempdir().unwrap();
        let v3_path = dir.path().join(MONITOR_ASSIGN_FILE);
        let v2_path = dir.path().join("monitor-assignments-v2.json");
        std::fs::write(&v2_path, r#"{"dev-1":103,"dev-2":205}"#).unwrap();
        let map = read_assignments(&v3_path);
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("dev-1"), Some(&MonitorTarget::court(103)));
        assert_eq!(map.get("dev-2"), Some(&MonitorTarget::court(205)));
        // v0.9.19: Migration muss persistieren – beim ersten read_assignments
        // wurde v3 sofort geschrieben, ein zweiter Aufruf ohne v2-Datei
        // muss die gleiche Map zurückgeben.
        assert!(v3_path.exists(), "v3-Datei muss nach Migration existieren");
        std::fs::remove_file(&v2_path).unwrap();
        assert_eq!(read_assignments(&v3_path), map);
    }

    #[test]
    fn read_assignments_skips_unknown_variants_but_keeps_known() {
        // v0.9.21 (Code-Review HIGH): Eine v3-Datei mit einer unbekannten
        // Variante (z.B. nach Downgrade von v0.9.20 zurück auf v0.9.19)
        // darf NICHT die ganze Map verwerfen. Bekannte Einträge bleiben,
        // unbekannte werden still ignoriert.
        let dir = tempfile::tempdir().unwrap();
        let v3_path = dir.path().join(MONITOR_ASSIGN_FILE);
        // Mix: 2 bekannte + 1 unbekannte Variante.
        std::fs::write(
            &v3_path,
            r#"{
                "dev-1": {"kind":"court","court_id":42},
                "dev-2": {"kind":"future_thing","payload":"ignored"},
                "dev-3": {"kind":"info_overview"}
            }"#,
        )
        .unwrap();
        let map = read_assignments(&v3_path);
        assert_eq!(
            map.len(),
            2,
            "unbekannte Variante muss still ignoriert werden, bekannte bleiben"
        );
        assert_eq!(map.get("dev-1"), Some(&MonitorTarget::court(42)));
        assert_eq!(
            map.get("dev-3"),
            Some(&MonitorTarget::InfoOverview { hall: None })
        );
        assert!(!map.contains_key("dev-2"));
    }

    #[test]
    fn read_assignments_corrupt_v3_returns_empty_without_v2_fallback() {
        // v0.9.19 (Code-Review HIGH): Wenn die v3-Datei existiert aber
        // beschädigt ist (z.B. abgebrochener Schreibvorgang), darf
        // read_assignments NICHT auf v2 zurückfallen — sonst überschriebe
        // eine ältere v2 die jüngeren Info-Monitor-Zuweisungen. Erwartet:
        // leere Map.
        let dir = tempfile::tempdir().unwrap();
        let v3_path = dir.path().join(MONITOR_ASSIGN_FILE);
        let v2_path = dir.path().join("monitor-assignments-v2.json");
        std::fs::write(&v3_path, "{ not valid json").unwrap();
        std::fs::write(&v2_path, r#"{"dev-1":999}"#).unwrap();
        assert!(read_assignments(&v3_path).is_empty());
    }

    #[test]
    fn read_assignments_prefers_v3_over_v2() {
        // Existiert v3, wird v2 ignoriert (sonst würde manuelles Editieren
        // an v3 nicht halten).
        let dir = tempfile::tempdir().unwrap();
        let v3_path = dir.path().join(MONITOR_ASSIGN_FILE);
        let v2_path = dir.path().join("monitor-assignments-v2.json");
        std::fs::write(&v2_path, r#"{"dev-1":999}"#).unwrap();
        let mut v3 = HashMap::new();
        v3.insert(
            "dev-1".to_string(),
            MonitorTarget::InfoOverview { hall: None },
        );
        write_assignments(&v3_path, &v3).unwrap();
        assert_eq!(read_assignments(&v3_path), v3);
    }

    #[test]
    fn monitor_target_serde_format_is_kind_tagged() {
        // Sanity-Check der JSON-Repräsentation – damit die TypeScript-
        // Seite (api.ts) verlässlich Bescheid weiß.
        let court = serde_json::to_string(&MonitorTarget::court(5)).unwrap();
        assert_eq!(court, r#"{"kind":"court","court_id":5}"#);
        let info = serde_json::to_string(&MonitorTarget::InfoOverview { hall: None }).unwrap();
        assert_eq!(info, r#"{"kind":"info_overview"}"#);
        let prep = serde_json::to_string(&MonitorTarget::InfoPreparation).unwrap();
        assert_eq!(prep, r#"{"kind":"info_preparation"}"#);
        let win = serde_json::to_string(&MonitorTarget::InfoWinners { rank: None }).unwrap();
        assert_eq!(win, r#"{"kind":"info_winners"}"#);
        let win1 = serde_json::to_string(&MonitorTarget::InfoWinners { rank: Some(3) }).unwrap();
        assert_eq!(win1, r#"{"kind":"info_winners","rank":3}"#);
        // v0.9.20: Ad-Targets.
        let rot = serde_json::to_string(&MonitorTarget::AdRotation).unwrap();
        assert_eq!(rot, r#"{"kind":"ad_rotation"}"#);
        let sng = serde_json::to_string(&MonitorTarget::ad_single("foo.png")).unwrap();
        assert_eq!(sng, r#"{"kind":"ad_single","file":"foo.png"}"#);
        // v0.9.27: Kombi-Target.
        let combo = serde_json::to_string(&MonitorTarget::court_combo(vec![1, 2, 3])).unwrap();
        assert_eq!(combo, r#"{"kind":"court_combo","court_ids":[1,2,3]}"#);
        // Roundtrip (auch fuer die read_assignments-Persistenz wichtig).
        let back: MonitorTarget = serde_json::from_str(&combo).unwrap();
        assert_eq!(back, MonitorTarget::court_combo(vec![1, 2, 3]));
    }

    #[test]
    fn monitor_target_ad_redirect_paths() {
        // Ad-Targets liefern Pfad+Query fuer ad.html.
        assert_eq!(
            MonitorTarget::AdRotation.redirect_path().as_deref(),
            Some("/info/ad?mode=rotation"),
        );
        assert_eq!(
            MonitorTarget::ad_single("sommerfest.png")
                .redirect_path()
                .as_deref(),
            Some("/info/ad?mode=single&file=sommerfest.png"),
        );
        // Sonderzeichen muessten URL-escaped werden — unsere Werbebild-
        // Namen sind aber per is_safe_image_name auf [A-Za-z0-9.-_]
        // beschraenkt, daher real eigentlich nie noetig. Sanity-Check
        // trotzdem:
        assert_eq!(
            MonitorTarget::ad_single("hat space.png")
                .redirect_path()
                .as_deref(),
            Some("/info/ad?mode=single&file=hat%20space.png"),
        );
    }

    #[test]
    fn monitor_target_combo_redirect_path() {
        // Kombi-Target leitet auf /combo?courts=1,2,3 um (v0.9.27).
        assert_eq!(
            MonitorTarget::court_combo(vec![1, 2, 3])
                .redirect_path()
                .as_deref(),
            Some("/combo?courts=1,2,3"),
        );
        assert_eq!(
            MonitorTarget::court_combo(vec![7])
                .redirect_path()
                .as_deref(),
            Some("/combo?courts=7"),
        );
        // court_id() ist None fuer Kombi → wird im Cloud-Filter (nur
        // Court-Targets) korrekt ausgeschlossen, LAN-only wie Info/Ad.
        assert_eq!(MonitorTarget::court_combo(vec![1, 2]).court_id(), None);
    }

    // ── Kombi-Ausrichtung je Gerät (Spec kombi-ausrichtung-je-monitor, ADR 0049) ──

    #[test]
    fn read_combo_dirs_missing_file_is_empty_then_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);

        // Fehlt die Datei, ist der Store leer und die Vorbelegung „übereinander".
        let leer = read_combo_dirs(&path);
        assert!(leer.devices.is_empty());
        assert!(!leer.last);

        let mut store = ComboDirStore::default();
        store.apply_combo_dir("geraet-a", Some(true));
        store.apply_combo_dir("geraet-b", Some(false));
        write_combo_dirs(&path, &store).unwrap();

        assert_eq!(read_combo_dirs(&path), store);
    }

    #[test]
    fn read_combo_dirs_corrupt_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);
        std::fs::write(&path, "{ kaputt").unwrap();
        assert_eq!(read_combo_dirs(&path), ComboDirStore::default());
    }

    #[test]
    fn unbekanntes_geraet_ist_uebereinander() {
        // AK9: eine frische Installation kennt kein Gerät und zeigt den
        // Standard — ohne dass irgendwo ein Wert gesetzt sein müsste.
        let store = ComboDirStore::default();
        assert!(!store.vertikal_fuer("nie-gesehen"));
        assert_eq!(store.ausrichtung_fuer(Some("nie-gesehen")), Some(false));
    }

    #[test]
    fn ausrichtung_fuer_ohne_geraet_ist_none() {
        // AK7: Eine hand-getippte /combo-URL ohne ?device= ist dem Host
        // unbekannt. Ein pauschales `false` kippte sie auf „übereinander" und
        // machte ihren Startwert ?dir=v wirkungslos — also gar nichts sagen.
        let mut store = ComboDirStore::default();
        store.apply_combo_dir("geraet-a", Some(true));
        assert_eq!(store.ausrichtung_fuer(None), None);
    }

    #[test]
    fn apply_combo_dir_none_laesst_den_wert_stehen() {
        // AK4: Kombi → Einzelfeld → Kombi. `assign_monitor` reicht bei einem
        // Court-Target `None` durch; das darf die Ausrichtung NICHT löschen.
        let mut store = ComboDirStore::default();
        store.apply_combo_dir("geraet-a", Some(true));
        store.apply_combo_dir("geraet-a", None);
        assert!(store.vertikal_fuer("geraet-a"), "None heißt unverändert");
    }

    #[test]
    fn apply_combo_dir_some_setzt_auch_zuletzt() {
        // AK11: der Vorschlagswert folgt der jeweils letzten echten Wahl.
        let mut store = ComboDirStore::default();
        store.apply_combo_dir("geraet-a", Some(true));
        assert!(store.last);
        store.apply_combo_dir("geraet-b", Some(false));
        assert!(!store.last);
        // `None` ist keine Wahl und rührt den Vorschlag nicht an.
        store.apply_combo_dir("geraet-c", None);
        assert!(!store.last);
    }

    #[test]
    fn apply_combo_dir_beruehrt_nur_das_genannte_geraet() {
        // AK1: zwei Kombi-TVs stehen unterschiedlich; das Umstellen des einen
        // lässt den anderen in Ruhe.
        let mut store = ComboDirStore::default();
        store.apply_combo_dir("geraet-a", Some(true));
        store.apply_combo_dir("geraet-b", Some(false));
        store.apply_combo_dir("geraet-a", Some(false));
        assert!(!store.vertikal_fuer("geraet-a"));
        assert!(!store.vertikal_fuer("geraet-b"));
        store.apply_combo_dir("geraet-b", Some(true));
        assert!(!store.vertikal_fuer("geraet-a"));
        assert!(store.vertikal_fuer("geraet-b"));
    }

    #[test]
    fn eine_ausrichtungs_aenderung_aendert_den_dateiinhalt() {
        // Wie bei den Werbe-Stilen: Der Server merkt sich den Store am
        // **Inhalt** der Datei, nicht an (Änderungszeit, Größe). Zwei Geräte
        // gegenläufig umzustellen ist längenerhaltend, und Windows-Zeitstempel
        // rücken nur im ~15,6-ms-Takt vor — am alten Schlüssel wäre der
        // Wechsel ununterscheidbar und die alte Ausrichtung bliebe stehen.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);
        let mut store = ComboDirStore::default();
        store.apply_combo_dir("geraet-a", Some(true));
        store.apply_combo_dir("geraet-b", Some(false));
        write_combo_dirs(&path, &store).unwrap();
        let vorher = std::fs::read_to_string(&path).unwrap();

        // Gegenläufig: a wird false, b wird true. `last` bleibt dabei gleich,
        // damit wirklich nur die längenerhaltende Änderung übrig bleibt.
        store.apply_combo_dir("geraet-a", Some(false));
        store.apply_combo_dir("geraet-b", Some(true));
        store.last = false;
        write_combo_dirs(&path, &store).unwrap();
        let nachher = std::fs::read_to_string(&path).unwrap();

        assert_eq!(
            vorher.len(),
            nachher.len(),
            "gegenläufiges Umstellen ist längenerhaltend — die Größe taugt nicht als Schlüssel"
        );
        assert_ne!(vorher, nachher, "der Inhalt unterscheidet sich sehr wohl");
    }

    /// Zwei Kombi-Geräte, ein Einzelfeld-Gerät, ein Info-Gerät.
    fn migrations_zuweisungen() -> HashMap<String, MonitorTarget> {
        HashMap::from([
            (
                "kombi-1".to_string(),
                MonitorTarget::court_combo(vec![1, 2]),
            ),
            (
                "kombi-2".to_string(),
                MonitorTarget::court_combo(vec![3, 4, 5]),
            ),
            ("einzel".to_string(), MonitorTarget::court(7)),
            ("info".to_string(), MonitorTarget::InfoPreparation),
        ])
    }

    #[test]
    fn migration_uebernimmt_den_globalen_wert_auf_alle_kombi_geraete() {
        // AK8: Wer heute global „nebeneinander" fährt, sieht nach dem Update
        // dasselbe Bild wie vorher.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);

        assert!(migrate_combo_dirs(&path, &migrations_zuweisungen(), true));

        let store = read_combo_dirs(&path);
        assert!(store.vertikal_fuer("kombi-1"));
        assert!(store.vertikal_fuer("kombi-2"));
        assert!(store.last, "auch der Vorschlag für das nächste Gerät");
    }

    #[test]
    fn migration_ruehrt_nicht_kombi_geraete_nicht_an() {
        // Einzelfeld- und Info-Geräte haben keine Kombi-Ausrichtung; ein
        // Eintrag für sie wäre Datenmüll, der bei einer späteren
        // Kombi-Zuweisung überraschend wieder auftauchte.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);

        migrate_combo_dirs(&path, &migrations_zuweisungen(), true);

        let store = read_combo_dirs(&path);
        assert!(!store.devices.contains_key("einzel"));
        assert!(!store.devices.contains_key("info"));
        assert_eq!(store.devices.len(), 2);
    }

    #[test]
    fn migration_laeuft_nur_einmal_und_ueberschreibt_nichts() {
        // AK8, zweiter Start: Der Turnierleiter hat ein Gerät nach dem Update
        // von Hand auf „übereinander" gestellt. Ein Neustart darf ihm das
        // nicht wieder wegnehmen.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);
        let zuweisungen = migrations_zuweisungen();

        assert!(migrate_combo_dirs(&path, &zuweisungen, true));

        let mut store = read_combo_dirs(&path);
        store.apply_combo_dir("kombi-1", Some(false));
        write_combo_dirs(&path, &store).unwrap();

        assert!(
            !migrate_combo_dirs(&path, &zuweisungen, true),
            "die Datei ist da — es gibt nichts mehr zu migrieren"
        );
        assert!(!read_combo_dirs(&path).vertikal_fuer("kombi-1"));
    }

    #[test]
    fn migration_legt_die_datei_auch_ohne_kombi_geraet_an() {
        // Sonst fehlte der Merker und die Migration liefe bei jedem Start
        // erneut — und griffe genau dann, wenn später das erste Kombi-Gerät
        // eingerichtet ist.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MONITOR_COMBO_DIR_FILE);

        assert!(migrate_combo_dirs(&path, &HashMap::new(), true));
        assert!(path.exists(), "der Merker muss entstehen");
        assert!(!migrate_combo_dirs(&path, &HashMap::new(), true));
    }
}
