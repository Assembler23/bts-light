//! Geteilter Zustand zwischen Sync-Loop und Tablet-Server.
//!
//! Der Sync-Loop legt hier den jeweils neuesten BTP-Snapshot ab, der
//! Tablet-Server pflegt die laufenden Court-Sessions. Beide Seiten teilen
//! sich ein `Arc<TabletState>`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use relay_proto::{MonitorCommand, MonitorCommandKind, MonitorDeviceInfo};

use crate::btp::model::{BtpCourt, BtpMatch, BtpSnapshot, Discipline, MatchStatus};
use crate::tablet::perf;

/// Match-ID → (Feld frei in Unix-ms, Prognose unsicher).
pub(crate) type MpPrognoseWerte = HashMap<i64, (u64, bool)>;

/// Wie alt die Meetingpoint-Prognose höchstens sein darf, bevor die Seite
/// sie verschweigt — Takt 30 s, also reichlich Luft für einen langsamen
/// Zyklus, aber kein minutenlang erstarrter Countdown.
pub(crate) const MP_PROGNOSE_MAX_ALTER_MS: u64 = 3 * 60_000;

/// Aktuelle Unix-Zeit in Millisekunden.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Wie lange das Echo einer nach BTP geschriebenen Zeilenfarbe den
/// BTP-Stand überlagert (Spec `tl-zeilenfarbe`): mehrere Abruf-Takte, damit
/// ein Abruf, der vor dem Write begann, die Farbe nicht kurz wegflackern
/// lässt — und kurz genug, dass eine von BTP verworfene Farbe zügig ehrlich
/// verschwindet.
pub const HIGHLIGHT_ECHO_MS: u64 = 20_000;

/// Obergrenze verfolgter Monitor-Geräte (Missbrauchs-Schutz). Bei
/// Überschreitung wird das am längsten nicht gesehene Gerät verdrängt.
const MAX_MONITOR_DEVICES: usize = 128;

/// Fan-out-Deckel der Court-Monitor-Nudge-Abos je Server (A1, ADR 0016) —
/// derselbe Wert wie im Relay (`MAX_MONITOR_SUBS`). Über der Grenze lehnt
/// `subscribe_monitor` ein weiteres Abo ab; die Anzeige fällt still auf ihren
/// Poll-Fallback zurück. Schützt Speicher und Broadcast-Kosten gegen einen
/// Zuschauer-DoS (viele TVs/Tabs, die den Monitor-WS öffnen).
const MAX_MONITOR_SUBS: usize = 256;

/// Fan-out-Deckel der TL-Push-Abos (`/tl-ws`, Spec tl-web-push): das
/// Doppelte des 8-Geräte-Caps — Reserve für Reconnect-Überlappung, aber
/// kein offenes Scheunentor. Über der Grenze lehnt `subscribe_tl` ab und
/// die Seite fällt still auf ihren Poll zurück (Muster Monitor-Nudge).
const MAX_TL_PUSH_SUBS: usize = 16;

/// Lebensdauer des Finalisiert-Merkers (A2 / ADR 0017, Regel b). Lang genug,
/// dass ein kurz abgerissenes Tablet nach seiner Rückkehr noch „finalized"
/// erfährt und das Hand-Ergebnis nicht überbügelt; kurz genug, dass der Merker
/// nicht ewig hängt, falls das Feld nie ein neues Match bekommt (Turnierende).
/// Ein neues Match auf dem Feld räumt den Merker unabhängig davon sofort.
const FINALIZED_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// Wie lange der Host nach dem Ende eines Spiels noch einen **kompletten**
/// Abgleich von Punktverlauf und Zettel-Ereignissen dafür annimmt (Spec
/// tablet-stand-robust, Regel D; ADR 0085). Der Abgleich reist über den
/// WebSocket, das Ergebnis über HTTP — die beiden haben keine Ordnung, und
/// nach einem Verbindungsabriss kommt der Abgleich oft erst hinter dem
/// Ergebnis an. Ohne das Fenster fehlten dem Verlauf die letzten Punkte und
/// dem Zettel die Karten aus der Lücke.
const NACHZUEGLER_FENSTER: std::time::Duration = std::time::Duration::from_secs(120);

/// Frühestens so lange nach einem Spielende glaubt der Host dem BTP-Stand,
/// dass das Spiel (wieder) auf dem Feld liegt
/// ([`TabletState::spiel_wieder_auf_dem_feld`]). Drei Poll-Takte: Ein Stand,
/// der vor dem Ergebnis gelesen wurde, ist bis dahin sicher ersetzt.
const RUECKKEHR_KARENZ: std::time::Duration = std::time::Duration::from_secs(15);

/// So lange hat ein eben von einem LAN-Tablet geschriebener Zustand Vorrang
/// vor einem aus der Cloud ([`TabletState::uebernimm_cloud_stand`]). Bricht
/// das LAN-Tablet nur kurz weg (WLAN, Doze), gibt `court_occupied` das Feld
/// frei — ohne diese Frist dürfte dann jeder Cloud-Zustand den frischen
/// LAN-Zustand ersetzen, den das Tablet bei seiner Rückkehr braucht. Der
/// Gegenriegel im Relay läuft gleich lang (`RIEGEL2_FENSTER`).
const LAN_VORRANG: std::time::Duration = std::time::Duration::from_secs(15);

/// Woher der gespiegelte Zustand eines Felds stammt (Spec
/// tablet-stand-robust, „über Kreuz"; ADR 0083).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandQuelle {
    /// Von einem Tablet am eingebetteten Server (Hallennetz).
    Lan,
    /// Von einem Cloud-Tablet, weitergereicht vom Relay.
    Cloud,
}

/// Wohin ein kompletter Abgleich eines Tablets gehört
/// ([`TabletState::sync_ziel`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncZiel {
    /// Das Spiel liegt auf dem Feld — der Halter ist die Wahrheit.
    Aktuell,
    /// Das Spiel ist gerade erst beendet — der Abgleich darf ergänzen,
    /// aber weder kürzen noch den Abschluss aufheben.
    Nachzuegler,
}

/// Wie lange eine frisch nach BTP geschriebene Feldzuweisung als belegt gilt,
/// bevor BTP sie bestätigt hat.
///
/// Lang genug, um den Abfragetakt samt einer trägen BTP-Antwort zu
/// überbrücken; kurz genug, dass ein fehlgeschlagener Schreibvorgang das Feld
/// nicht spürbar blockiert.
const RESERVATION_TTL_MS: u64 = 15_000;

/// Wie lange die Antwort auf einen Vorgang der Turnierleitungs-Oberfläche
/// aufgehoben wird, um Wiederholungen dieselbe Antwort zu geben.
///
/// Deckt Netzwackler und Doppeltipps ab. Danach ist der Vorgang vergessen —
/// die Liste soll über ein Turnier hinweg nicht unbegrenzt wachsen.
const OP_MEMORY_MS: u64 = 60_000;

/// Obergrenze für die Länge einer Vorgangskennung. Sie kommt von außen; eine
/// Kennung, die länger ist als jede sinnvolle Kennung, wird verworfen.
const MAX_OP_ID_LEN: usize = 128;

/// Wie viele Vorgänge höchstens erinnert werden. Bei acht Geräten und einer
/// Minute Gedächtnis reichlich bemessen — die Grenze existiert, damit ein
/// Gerät mit gültigem Zugang den Arbeitsspeicher nicht füllen kann.
const MAX_REMEMBERED_OPS: usize = 512;

/// Flüchtiger Live-Zustand eines Court-Monitor-Geräts (nicht persistiert –
/// die Feld-Zuweisungen liegen in `monitor-assignments.json`).
#[derive(Debug, Clone, Default)]
struct MonitorLive {
    /// Zeitpunkt des letzten Polls (Unix-ms) – für den Online-Status.
    last_seen_ms: u64,
    /// Offener Fernbefehl (Neu laden / Identifizieren).
    command: Option<MonitorCommand>,
}

/// Akkustand eines Tablets. Liefern nur Android-/Chrome-Tablets – iPads
/// (Safari) geben den Akkustand grundsätzlich nicht her.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct TabletBattery {
    /// Ladestand in Prozent (0–100).
    pub percent: i64,
    /// Lädt das Tablet gerade?
    pub charging: bool,
}

/// Laufende Tablet-Sitzung an einem Court.
#[derive(Debug, Clone)]
struct CourtSession {
    /// BTP-Match-ID, das dieses Tablet zählt (0 = noch keins).
    match_id: i64,
    /// Zuletzt vom Tablet gemeldeter Satzstand (Team1, Team2).
    sets: Vec<(i64, i64)>,
    /// Ist die WebSocket-Verbindung des Tablets offen?
    connected: bool,
    /// Zuletzt gemeldeter Akkustand (falls das Tablet ihn liefert).
    battery: Option<TabletBattery>,
    /// Verletzung/Behandlung – das Tablet hat das Spiel unterbrochen.
    injury: bool,
    /// Die Turnierleitung wurde an dieses Feld gerufen.
    official: bool,
    /// Die Turnierleitung hat den Ruf aus ihrer Oberfläche zurückgenommen,
    /// das Tablet hat das noch nicht bestätigt.
    ///
    /// Der Ruf lebt am Tablet und kommt nach jedem Neuverbinden erneut.
    /// Solange dieser Merker steht, hält der Host einen (wieder) gemeldeten
    /// Ruf zurück und sagt dem Tablet, dass er erledigt ist. Er fällt, sobald
    /// das Tablet einmal „kein Ruf" meldet — danach gilt ein Ruf wieder als
    /// neu. Nur im Arbeitsspeicher: Nach einem Neustart des Turnier-PCs
    /// meldet ein Tablet, das die Rücknahme nie erfahren hat, den Ruf erneut.
    ruf_ruecknahme_offen: bool,
}

/// Eine Court-Zeile für die Felder-Übersicht der Turnierleitung.
/// `Default` existiert für Tests und den `paint`-Helfer — im Betrieb baut
/// ausschließlich `overview_from` die Zeilen.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CourtOverview {
    /// Stabile BTP-CourtID des Felds – die Identität. Feldnamen wiederholen
    /// sich bei Mehr-Hallen-Turnieren, die CourtID nicht.
    pub court_id: i64,
    /// Feldname (Anzeige), z. B. „1" oder „Feld 3".
    pub court: String,
    /// Hallenname (BTP-`Location`) des Felds – Grundlage der hallenweisen
    /// Gruppierung im Frontend. Leerer String bei Ein-Hallen-Turnieren
    /// oder wenn das Feld keiner auflösbaren Halle zugeordnet ist.
    pub location: String,
    /// Effektive Hallen-Farbe (Hex, Spec hallen-farben) — von
    /// `hall_colors::paint` an den Serving-Stellen gefüllt, weil dort die
    /// Config greifbar ist. `None` bei Ein-Hallen-Turnieren oder Feldern
    /// ohne Halle.
    pub hall_color: Option<String>,
    /// BTP-Match-ID des aktuellen Spiels (0 = kein Match). Damit erkennt
    /// die Oberfläche, wenn ein Feld ein neues Spiel bekommt (Sprachansage).
    pub match_id: i64,
    /// Anzeigename des Matches, z. B. "HE G1"; leer wenn kein Match.
    pub match_name: String,
    /// Reine Runde aus BTP (`RoundName`), z. B. "VF", "HF", "Finale",
    /// "Spiel um Platz 3" – ohne Draw-Präfix. Grundlage der K.-o.-Runden-Ansage
    /// (ab Viertelfinale). Leer, wenn kein Match / keine Runde.
    pub round_name: String,
    /// Disziplin des aktuellen Matches (für die Sprachansage).
    pub discipline: Discipline,
    /// Klassen-Kürzel („A", „B", …) für die Ansage „Herreneinzel A";
    /// leer, wenn keins erkennbar ist (siehe `model::class_label`).
    pub class_label: String,
    pub team1: Vec<String>,
    pub team2: Vec<String>,
    /// Nationalitäten von Team 1, parallel zu `team1` (leerer String,
    /// wenn unbekannt) – Grundlage der automatischen DE/EN-Ansage.
    pub team1_nationalities: Vec<String>,
    pub team2_nationalities: Vec<String>,
    /// Vereinsnamen, parallel zu `team1`/`team2` (leerer String, wenn BTP
    /// keinen führt) – zuschaltbares Anzeige-Feld in TL-Web/Tablet.
    pub team1_clubs: Vec<String>,
    pub team2_clubs: Vec<String>,
    /// Setzplatz von Team 1 als Text („1", „3/4"), aus dem BTP-Match
    /// (ADR 0059). Ohne Schalter: Monitore zeigen ihn immer, wenn gesetzt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team1_seed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team2_seed: Option<String>,
    /// Aktueller Satzstand – vom Tablet, falls aktiv, sonst aus BTP.
    pub sets: Vec<(i64, i64)>,
    pub tablet_connected: bool,
    /// Akkustand des Tablets, falls es ihn liefert (Android/Chrome).
    pub battery: Option<TabletBattery>,
    /// Verletzung/Behandlung läuft an diesem Court.
    pub injury: bool,
    /// Die Turnierleitung wurde an diesen Court gerufen.
    pub official_call: bool,
    /// Welches Team schlägt gerade auf? 1 = team1, 2 = team2, None =
    /// unbekannt. Abgeleitet aus dem Tablet-`court_state`.
    pub serving_team: Option<u8>,
    /// Index (0/1) des konkret aufschlagenden Spielers innerhalb seines
    /// Teams (BWF-Doppelregel; vom Tablet berechnet). None bei Einzel oder
    /// altem Tablet-Stand ohne diese Info.
    pub serving_player: Option<u8>,
    /// Laufende Pause am Feld (BWF-Intervall/Satzpause/Behandlung), 1:1 aus
    /// dem Tablet-`court_state` übernommen: `{kind, endsAt}`. Damit zeigt die
    /// Kombi-Anzeige den Pausen-Countdown direkt am betroffenen Feld. None =
    /// keine Pause. `endsAt` steht in Server-Zeit (vom Tablet so gesetzt).
    pub pause: Option<serde_json::Value>,
    /// Zähltafelbediener für das aktuelle Spiel: bei aktiver Verwaltung der
    /// beim Aufruf zugewiesene Bediener, sonst der pro-Feld-Hinweis (Verlierer
    /// des Vorspiels). Leer, wenn keiner bekannt ist.
    pub scorekeeper: Vec<String>,
    /// `true`, wenn `scorekeeper` aus einer echten Zuweisung stammt (Verwaltung
    /// aktiv) — nur dann wird der Bediener angesagt (ADR 0007).
    pub scorekeeper_assigned: bool,
    /// Feld vom Operator gesperrt (bts-light-seitig): wird nicht automatisch
    /// belegt und im UI rot markiert. BTP kennt keinen Sperr-Zustand.
    pub locked: bool,
    /// Hinweis zur Sperre eines badhub-Turniers (Kern 0.27.0): „Siegerehrung
    /// bis 13:00“ bzw. „von Hand gesperrt“. Bei BTP immer `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_info: Option<String>,
    /// Zeitpunkt (Unix-ms) des 1. Aufrufs = seit wann das Spiel auf dem Feld
    /// steht. `None`, wenn kein Spiel auf dem Feld ist. Grundlage des
    /// Aufruf-Timers (hochzählende Uhr + 2./3. Aufruf).
    pub on_court_since_ms: Option<u64>,
    /// Wie oft dieses Spiel schon aufgerufen wurde, gezählt am Turnier-PC
    /// (0 = noch nie; mit „Aufrufe unbegrenzt" nach oben offen, sonst
    /// maximal 3 — Konsumenten dürfen KEIN `min(…, 3)` daraufsetzen).
    /// Damit zeigen Desktop-Übersicht und Turnierleitungs-Seite dieselbe
    /// Stufe — auch wenn die eine gerufen hat und die andere nicht.
    pub call_stage: u8,
    /// Zählformat des aktuellen Matches (Sätze/Zielpunkt/Cap), damit die
    /// Felderübersicht Satz-/Matchball berechnen kann (Plan 16). 0 = kein
    /// Match / unbekannt (dann keine Satzball-Anzeige).
    pub best_of: i64,
    pub target_score: i64,
    pub cap_score: i64,
    /// Gibt es zum laufenden Match einen Punktverlauf (Spec
    /// punktverlauf-graph)? Felderübersicht und TL-Web bieten den
    /// Graph-Klick nur dann an.
    pub has_timeline: bool,
    /// Schiedsrichter des laufenden Spiels (Spec `schiedsrichter-management`).
    /// Leer, wenn keiner zugewiesen ist oder ohne Schiedsrichter gespielt
    /// wird. Als Liste, damit die Anzeige dieselbe Form hat wie `scorekeeper`.
    pub sr: Vec<String>,
    /// Aufschlagrichter des laufenden Spiels.
    pub ar: Vec<String>,
    /// Konflikt-Kategorie („Verein"/„Person"), wenn ein zugewiesener
    /// Official nicht zu diesem Spiel passt. Bewusst nur die Kategorie —
    /// der Grund (welcher Verein, welcher Spieler) bleibt am Turnier-PC.
    pub official_warn: Option<String>,
    /// IDs der wirksamen Besetzung (0 = keiner). Die **Bedienung** braucht
    /// sie: Zwei Schiedsrichter können denselben Anzeigenamen tragen, und
    /// eine Auswahl über den Namen träfe dann den Falschen.
    pub sr_id: i64,
    pub ar_id: i64,
}

/// Ein noch nicht gespieltes Match, das nach einer Aufgabe kampflos
/// (Walkover) für den Gegner gewertet werden kann.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WalkoverCandidate {
    /// BTP-Match-ID.
    pub match_id: i64,
    /// Draw des Matches (`Match.DrawID`) – fürs Zurückschreiben nach BTP.
    pub draw_id: i64,
    /// Planungsposition im Draw (`Match.PlanningID`).
    pub planning_id: i64,
    /// Runden-/Spielbezeichnung, z. B. "G3".
    pub round_name: String,
    /// Anzeigename des Gegners, der den kampflosen Sieg erhielte.
    pub opponent: String,
    /// Steht die aufgebende Mannschaft auf Seite 1 des Matches? Bestimmt
    /// den Sieger des Walkovers (immer die jeweils andere Seite).
    pub retired_is_team1: bool,
    /// Ballzahl des Spiels laut BTP — die kampflose Wertung trägt sie
    /// unverändert mit, sonst setzte BTP sie auf 0 (Messung 13.11.2026).
    /// Nicht für die Oberflächen: bleibt aus dem JSON heraus.
    #[serde(skip)]
    pub shuttles: i64,
}

/// Vorschlag, nach einer Aufgabe die restlichen Spiele derselben
/// Mannschaft in derselben Disziplin kampflos zu werten. Die konkreten
/// Kandidaten-Spiele werden bei Bedarf frisch aus dem Snapshot ermittelt
/// ([`TabletState::walkover_candidates`]) – so fallen bereits gewertete
/// Spiele von selbst heraus.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WalkoverProposal {
    /// Stabile ID des Vorschlags (= EntryID der aufgebenden Mannschaft).
    pub id: String,
    /// EntryID der aufgebenden Mannschaft.
    pub entry_id: i64,
    /// Anzeigename der aufgebenden Mannschaft.
    pub retired_team: String,
    /// Name der Disziplin/Auslosung, in der aufgegeben wurde, z. B. "HE".
    pub draw_name: String,
    /// Zeitpunkt der Aufgabe (Unix-Millisekunden).
    pub created_at_ms: u64,
}

/// Ein von der Turnierleitung „in Vorbereitung" gerufenes Spiel. BTP kennt
/// keinen Vorbereitungs-Zustand – bts-light verwaltet ihn selbst, genau wie
/// die Walkover-Vorschläge. Je Match gibt es höchstens einen Aufruf.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PreparationCall {
    /// BTP-Match-ID des gerufenen Spiels.
    pub match_id: i64,
    /// LocationID der Halle, für die gerufen wurde; `None` bei einem
    /// hallenunabhängigen Aufruf (Ein-Hallen-Turnier).
    pub location_id: Option<i64>,
    /// Zeitpunkt des Aufrufs (Unix-Millisekunden).
    pub called_at_ms: u64,
}

/// Ein Wartender in der Zähltafelbediener-Warteschlange (ADR 0007, Phase 1).
/// Nach Tilos Vorbild ist das der Verlierer eines regulär beendeten Spiels;
/// die FIFO-Reihenfolge bestimmt, wer als Nächstes ein Feld bedient. Ein
/// Doppel steht als EIN Eintrag (das ganze Team).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ScorekeeperEntry {
    /// Stabiler Schlüssel für die manuelle Pflege (Vorziehen/Entfernen).
    pub key: String,
    /// Spieler-Namen (1 bei Einzel, 2 bei Doppel).
    pub names: Vec<String>,
    /// BTP-CourtID des Felds, auf dem die Person zuletzt gespielt hat
    /// (0 = manuell hinzugefügt) — für die „bevorzugt aufs eigene Feld"-Regel.
    pub from_court_id: i64,
    /// Zeitpunkt des Einreihens (Unix-ms) — FIFO-Reihenfolge + Mindestpause.
    pub enqueued_ms: u64,
}

/// Ownership-Token eines Felds (A2 / ADR 0017): WER hält den Slot gerade und
/// hat er seit seiner Übernahme gezählt? `epoch` = der monotone `claim_court`-
/// Token, `device` = aktives Tablet. Autorität ist der Slot-Halter, nicht ein
/// rev-Zähler — das ist die Grundlage der Reconnect-Konfliktregel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourtOwner {
    /// Monotone Claim-Epoche (`token` aus `claim_court`).
    pub epoch: u64,
    /// Geräte-ID des aktuellen Halters (leer bei alten Tablet-Seiten).
    pub device: String,
    /// Hat dieser Halter seit seinem Claim mindestens einen Score erzeugt?
    pub scored_since_claim: bool,
}

/// Ausgang der reinen Reconnect-Entscheidung (A2 / ADR 0017).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconnectDecision {
    /// Das zurückkehrende Tablet setzt seinen LOKALEN Stand durch.
    KeepLocal,
    /// Das zurückkehrende Tablet tritt zurück (adoptiert / zählt nicht mehr).
    StandDown,
}

/// Reine, unit-testbare Reconnect-Entscheidung (A2 / ADR 0017): Nach einem
/// Tablet-Reconnect im selben Spiel entscheidet der SLOT-HALTER, nicht ein
/// rev-Zähler, wessen Stand gilt. Deterministisch, ohne `self`/Lock.
///
/// `returning_device` = Geräte-ID des zurückkehrenden Tablets.
/// `current_owner` = aktueller Slot-Halter (`None` = Feld frei). Für die
/// Reconnect-Stelle ist das der Halter VOR dem erneuten Claim.
/// `finalized` = das Match wurde per Hand fertig eingegeben (aus dem BTP-Status
/// abgeleitet, siehe [`TabletState::recently_finalized`]) — dann darf kein
/// Tablet das Ergebnis überbügeln.
///
/// Regeln (in dieser Reihenfolge, deterministisch):
/// 1. `finalized` → `StandDown` (Hand-Ergebnis nicht überbügeln).
/// 2. Feld frei (`None`) → `KeepLocal` (niemand hat übernommen).
/// 3. Halter == Rückkehrer → `KeepLocal` (der Reclaimer/Halter ist die Wahrheit).
/// 4. Fremder Halter UND hat seit der Übernahme gezählt → `StandDown`
///    (der legitime Übernehmer gewinnt).
/// 5. Fremder Halter OHNE Score seit der Übernahme → `KeepLocal` (der
///    Rückkehrer gewinnt deterministisch; bei echter Divergenz ist der
///    stille Verlierer bewusst in Kauf genommen — siehe ADR 0017).
///
/// `epoch` des Rückkehrers ist für die Entscheidung NICHT nötig (Autorität ist
/// gerätebasiert); sie wird nur zur Diagnose mitgeführt.
pub fn reconnect_decision(
    returning_device: &str,
    current_owner: Option<CourtOwner>,
    finalized: bool,
) -> ReconnectDecision {
    // Regel b (A2 / ADR 0017): Das Finalisiert-Signal wird vom Sync-Loop aus
    // dem BTP-Status abgeleitet (`TabletState::recently_finalized`) und an den
    // Reconnect-Eintritten hereingereicht — ein finalisiertes Match darf kein
    // Tablet mehr überbügeln.
    if finalized {
        return ReconnectDecision::StandDown;
    }
    match current_owner {
        None => ReconnectDecision::KeepLocal,
        Some(owner) if owner.device == returning_device => ReconnectDecision::KeepLocal,
        Some(owner) if owner.scored_since_claim => ReconnectDecision::StandDown,
        Some(_) => ReconnectDecision::KeepLocal,
    }
}

/// Beobachtet den Fernbefehl-Zähler für **einen** Beobachter — eine
/// Tablet-Verbindung im LAN, die Relay-Sitzungsfolge in der Cloud (Spec
/// `tablet-version-abgleich`).
///
/// Eigener Typ, weil beide Schleifen dieselben zwei Fehler machen könnten:
/// bei 0 beginnen (der Beobachter führte einen Befehl nachträglich aus, den
/// er nie hätte sehen dürfen — Neulade-Schleife) oder den Stand nach dem
/// Melden nicht fortschreiben (er meldete ihn in jedem Takt erneut). So ist
/// beides an einer Stelle geregelt und geprüft.
pub struct ReloadWacht(u64);

impl ReloadWacht {
    /// Merkt den aktuellen Stand: Was davor befohlen wurde, gilt für diesen
    /// Beobachter nicht mehr.
    pub fn beim_verbinden(state: &TabletState) -> Self {
        Self(state.tablet_reload_gen())
    }

    /// Ist seither ein Befehl gegeben worden? Meldet ihn **genau einmal**.
    ///
    /// Mehrere Befehle, während niemand hinsah, sind ein einziger
    /// Nachholbedarf — einmal neu laden macht die Seite aktuell, zweimal
    /// wäre nur ein zweiter Sprung auf dem Bildschirm.
    pub fn faellig(&mut self, state: &TabletState) -> bool {
        let jetzt = state.tablet_reload_gen();
        if jetzt == self.0 {
            return false;
        }
        self.0 = jetzt;
        true
    }
}

/// Merkt für **einen** Beobachter (eine Relay-Sitzung), welchen Feldern er
/// die offene Rücknahme des Rufs nach der Turnierleitung schon weitergesagt
/// hat.
///
/// Die Rücknahme ist ein Zustand, kein Ereignis: Im Betrieb LAN+Cloud sehen
/// ihn zwei Schleifen, und jede muss ihn genau einmal melden — eine
/// Warteschlange könnte nur eine von beiden leeren. Eine neue Sitzung
/// beginnt leer und sagt deshalb alles Offene noch einmal; das Tablet
/// verträgt die Wiederholung (es antwortet nur erneut „kein Ruf").
#[derive(Default)]
pub struct RufWacht(HashSet<i64>);

impl RufWacht {
    /// Felder, deren offene Rücknahme dieser Beobachter noch nicht gemeldet
    /// hat — jedes **genau einmal**, in fester Reihenfolge. Erledigte Felder
    /// fallen aus dem Merker, damit eine spätere Rücknahme am selben Feld
    /// wieder gemeldet wird.
    pub fn faellig(&mut self, state: &TabletState) -> Vec<i64> {
        let offen: HashSet<i64> = state
            .felder_mit_offener_ruf_ruecknahme()
            .into_iter()
            .collect();
        let mut neu: Vec<i64> = offen.difference(&self.0).copied().collect();
        neu.sort_unstable();
        self.0 = offen;
        neu
    }
}

/// Lage des eingebetteten LAN-Servers.
#[derive(Debug, Default)]
struct LanLage {
    /// Zählt Starts und Stopps. Ein Server-Task meldet seinen Fehler mit der
    /// Nummer, unter der er gestartet wurde — kommt die Meldung erst nach
    /// einem Stopp oder Neustart an, gilt sie nicht mehr.
    lauf: u64,
    /// Warum der Port nicht offen ist (für die Meldeleiste).
    fehler: Option<String>,
    /// Anhaltezeit der Vorversion, solange die Lücke noch nicht gemessen ist.
    wieder_offen_seit_stop_ms: Option<u64>,
}

/// Geteilt zwischen Sync-Loop und Tablet-Server (`Arc<TabletState>`).
#[derive(Default)]
pub struct TabletState {
    snapshot: RwLock<Option<BtpSnapshot>>,
    /// Schlüssel der turniergebundenen Stores, wenn er nicht der
    /// Turniername ist: bei badhub-Turnieren die UUID (Paket L3). `None` =
    /// wie bisher `snapshot.tournament_name` (BTP).
    turnier_schluessel: RwLock<Option<String>>,
    /// CourtID → laufende Tablet-Session des Felds.
    courts: RwLock<HashMap<i64, CourtSession>>,
    /// CourtID → (Token, Geräte-ID) des aktuell schiedsenden Tablets
    /// (LAN-Tablet-Übernahme + Reconnect-Erkennung). Fehlt der Eintrag,
    /// ist der Court frei. Geräte-ID leer bei alten Tablet-Seiten.
    active: RwLock<HashMap<i64, (u64, String)>>,
    /// Fortlaufender Zähler, vergibt eindeutige Court-Tokens.
    token_seq: AtomicU64,
    /// CourtID → hat der AKTUELLE Slot-Halter seit seinem `claim_court`
    /// mindestens einen Score erzeugt? (A2 / ADR 0017, Reconnect-Wahrheit.)
    /// Grundlage der Konfliktregel „legitim weitergezählt": nur wenn ein
    /// ANDERES Gerät den Slot hält UND seit der Übernahme gezählt hat, tritt
    /// ein zurückkehrendes Tablet zurück. Gesetzt in `record_score`,
    /// zurückgesetzt in `claim_court` (neuer Claim = neuer Zähl-Abschnitt).
    /// Ein Court ohne Eintrag hat seit dem letzten Claim nicht gezählt.
    scored_since_claim: RwLock<HashSet<i64>>,
    /// CourtID → (Match-ID, Zeitpunkt) des zuletzt in BTP FINALISIERTEN Matches
    /// dieses Felds (A2 / ADR 0017, Regel b). `match_for_court` liefert beendete
    /// Matches nicht mehr (Status Finished ≠ OnCourt); dieser Merker erlaubt es
    /// dem Server, dem Tablet — das noch dieselbe matchId trägt — `finalized:true`
    /// zu schicken (Rücktritt statt bloßer `MatchCleared`) und einen nachlaufenden
    /// Score fürs finalisierte Match zu verwerfen. R2 gewahrt: die Wahrheit
    /// bleibt BTP, wir spiegeln nur den Finished-Status. Kurze TTL
    /// ([`FINALIZED_TTL`]), damit der Merker nicht ewig hängt; ein Feld mit
    /// OnCourt-Match räumt ihn ohnehin bedingungslos (`clear_finalized`). Vom
    /// Sync-Loop beim Übergang OnCourt→Finished gesetzt.
    recently_finalized: RwLock<HashMap<i64, (i64, std::time::Instant)>>,
    /// CourtID → (Match-ID, Zeitpunkt) des zuletzt auf diesem Feld beendeten
    /// Spiels — Grundlage des Nachzügler-Fensters ([`NACHZUEGLER_FENSTER`]).
    /// Anders als `recently_finalized` räumt ein neues Spiel auf dem Feld den
    /// Merker **nicht**: Der Abgleich des alten Spiels kommt gerade dann, wenn
    /// das Feld schon wieder belegt ist. Nur im RAM; nach einem Neustart des
    /// Turnier-PCs gibt es kein Fenster.
    kuerzlich_beendet: Mutex<HashMap<i64, (i64, std::time::Instant)>>,
    /// CourtID → gespiegelter Spielzustand (JSON) des aktiven Tablets –
    /// wird einem übernehmenden Gerät übergeben.
    court_state: RwLock<HashMap<i64, String>>,
    /// CourtID → Herkunft des Eintrags in `court_state`. Ein Zustand aus der
    /// Cloud wird nicht an den Relay zurückgespiegelt (er käme dort als
    /// veraltetes Echo an) — siehe [`TabletState::score_mirror_of`].
    court_state_quelle: RwLock<HashMap<i64, (StandQuelle, std::time::Instant)>>,
    /// CourtID → Match, für das „LAN- und Cloud-Tablet zählen dasselbe
    /// Feld" schon gemeldet wurde (eine Warnung je Feld und Spiel).
    doppelbetrieb_gemeldet: Mutex<HashMap<i64, i64>>,
    /// Derselbe Stand ohne `history`/`rallyLog` — die Fassung, die an
    /// Anzeigen geht (siehe [`TabletState::display_court_state`]).
    /// Einmal beim Eingang gerechnet statt bei jedem Abruf.
    display_court_state: RwLock<HashMap<i64, String>>,
    /// CourtID → Ballzahl aus dem gespiegelten Tablet-Stand (Spec
    /// `tablet-ballzaehler`). Eigene Tabelle statt Feld im Anzeige-Stand:
    /// Die Zahl gehört nur der Turnierleitung, nie einer Anzeige. Mit der
    /// Match-ID aus demselben Stand: Die Zahl gilt nur für dieses Spiel —
    /// steht inzwischen ein anderes auf dem Feld, zählt sie nicht.
    court_shuttles: RwLock<HashMap<i64, (i64, u32)>>,
    /// CourtID → Match, für das ein zu großer Tablet-Stand schon gemeldet
    /// wurde. Hält die Warnung auf **eine je Feld und Spiel** — sonst
    /// schriebe ein Gerät über dem Deckel bei jedem Punkt eine Zeile.
    state_deckel_gemeldet: Mutex<HashMap<i64, i64>>,
    /// Offene Walkover-Vorschläge nach Aufgaben (je EntryID höchstens einer).
    walkovers: RwLock<Vec<WalkoverProposal>>,
    /// „In Vorbereitung" gerufene Spiele (je Match-ID höchstens einer).
    /// Vorbereitungs-Aufrufe, persistent und turniergebunden (ADR 0071).
    preparation_calls: crate::tablet::meetingpoint::MeetingpointStore,
    /// Strikter Modus: seit wann ein Feld frei steht, ohne dass eine
    /// spielbereite Partie wartet (Warnung in der TL, ADR 0073). Im
    /// TabletState, nicht in der SyncEngine — überlebt den Sync-Neustart.
    mp_idle_since: RwLock<Option<u64>>,
    /// Geräte-ID → Live-Zustand der Court-Monitore (zuletzt gesehen +
    /// offener Fernbefehl). Im LAN-Modus vom Server gepflegt.
    monitor_live: RwLock<HashMap<String, MonitorLive>>,
    /// Im Cloud-Modus die vom Relay gemeldete Monitor-Geräteliste – der
    /// Relay-Client hält sie aktuell, die „Court-Monitore"-Seite liest sie.
    relay_monitor_devices: RwLock<Vec<MonitorDeviceInfo>>,
    /// CourtID → Namen des Verlierer-Teams des zuletzt auf diesem Feld
    /// beendeten Spiels (= voraussichtlicher Zähltafelbediener fürs nächste
    /// Spiel). Vom Sync-Loop beim Übergang OnCourt→Finished gepflegt, weil
    /// BTP beendete Spiele nicht zuverlässig dem Feld zugeordnet behält.
    scorekeeper_by_court: RwLock<HashMap<i64, Vec<String>>>,
    /// Globale FIFO-Warteschlange der Zähltafelbediener (ADR 0007, Phase 1):
    /// Verlierer regulär beendeter Spiele, in Reihenfolge des Einreihens.
    scorekeeper_queue: RwLock<Vec<ScorekeeperEntry>>,
    /// Match-IDs, deren Verlierer bereits eingereiht wurde — Dedup gegen
    /// Mehrfach-Einreihen desselben Spielendes.
    enqueued_finishes: RwLock<HashSet<i64>>,
    /// CourtID → (Match-ID, Bediener-Namen): der beim Feld-Aufruf aus der
    /// Warteschlange gezogene Zähltafelbediener dieses Felds (ADR 0007,
    /// Scheibe 2). Wird geräumt, sobald das Feld frei ist / das Spiel wechselt.
    assigned_scorekeeper: RwLock<HashMap<i64, (i64, Vec<String>)>>,
    /// CourtID → Match-ID, für das die Bediener-Vergabe bereits **stattgefunden
    /// hat** — auch wenn sie leer ausging (niemand wartete).
    ///
    /// Ohne diesen Merker versuchte der Sync-Lauf es sekündlich erneut und
    /// hängte einem längst laufenden Spiel nachträglich den Nächstbesten an,
    /// sobald irgendwo jemand fertig wurde: Der am Feld angezeigte Name
    /// sprang mitten im Spiel um (Feldtest 21.08.2026). Die Vergabe gehört
    /// zum Aufruf — findet sie niemanden, bleibt dieses Spiel ohne Bediener.
    scorekeeper_assign_done: RwLock<HashMap<i64, i64>>,
    /// Nachrufe an den Zähltafelbediener je Feld: `(Match-ID, Stufe)`.
    /// Die Match-ID im Wert setzt den Zähler bei einem Spielwechsel von
    /// selbst zurück — dasselbe Muster wie `call_stages`.
    ///
    /// Bewusst **getrennt** von `call_stages`: Der Bediener-Nachruf ist
    /// kein Spieler-Aufruf. Liefen sie über denselben Zähler, zöge ein
    /// Nachruf an die Bedienung die an der Kachel angezeigte Aufruf-Zahl
    /// der Spieler hoch — und an der dritten hängt die kampflose Wertung.
    ///
    /// Der Stand wird **nicht** ausgeliefert (Nicht-Ziel N-7 der Spec): Er
    /// bestimmt allein die Ansage-Stufe. Anders als beim Spieler-Aufruf
    /// steht hinter dem letzten Nachruf keine Rechtsfolge, die man anzeigen
    /// müsste.
    scorekeeper_call_stages: RwLock<HashMap<i64, (i64, u8)>>,
    /// Pfad der `live-scores.json` (CourtID → Match-ID + Satzstand). Beim
    /// Start gesetzt, damit ein App-Neustart den laufenden Live-Stand nicht
    /// verliert (sonst fiele der TV auf BTPs 0:0 zurück). `None` =
    /// Persistenz aus.
    ///
    /// **Geschrieben wird seit v0.9.237 entprellt** (Spec
    /// monitor-livestand-push, S2): Ein gezählter Punkt merkt nur vor
    /// ([`TabletState::mark_scores_dirty`]), die Datei entsteht im
    /// Sekundentakt des Sync-Loops. Wo ein Verlust nicht hinnehmbar ist —
    /// Ergebnis, Räumung, Stoppen, App-Ende — wird ausdrücklich geflusht.
    scores_path: RwLock<Option<PathBuf>>,
    /// Serialisiert die Schreibvorgänge auf `live-scores.json` – mehrere
    /// Felder können (LAN, mehrere WS-Handler) gleichzeitig zählen; ohne das
    /// Lock könnten sich die Schreiber gegenseitig die Datei abschneiden.
    scores_persist_lock: Mutex<()>,
    /// Vom Operator gesperrte Felder (CourtID). bts-light-seitig (BTP kennt das
    /// nicht): gesperrte Felder werden nicht automatisch belegt und rot
    /// markiert. Beim Start aus der Config geseedet, bei Änderung persistiert.
    locked_courts: RwLock<HashSet<i64>>,
    /// Turnier, zu dem [`Self::locked_courts`] gehört — Guard nach ADR 0044.
    /// BTP vergibt CourtIDs je Turnier neu; eine Sperre vom Vortag träfe
    /// sonst ein beliebiges anderes Feld. Leer = noch kein Turnier gesehen.
    locked_courts_tournament: RwLock<String>,
    /// Hinweise zu den Sperren eines badhub-Turniers (CourtID → Text), aus dem
    /// Kern je Takt gesetzt ([`Self::set_kern_sperren`]). Bei BTP leer.
    sperr_hinweise: RwLock<HashMap<i64, String>>,
    /// CourtID → (Match-ID, Zeitpunkt des 1. Aufrufs in Unix-ms), seit wann
    /// das aktuelle Spiel auf dem Feld steht. Grundlage des Aufruf-Timers; vom
    /// Sync-Loop je Poll abgeglichen.
    on_court_since: RwLock<HashMap<i64, (i64, u64)>>,
    /// Hat der erste Abgleich nach dem Prozessstart schon stattgefunden?
    /// Nur dieser erste Lauf darf die Feldstempel aus dem persistierten
    /// Bruttostart (`match-times.json`) übernehmen — sonst begänne die
    /// Aufruf-Uhr nach jedem Update bei null (Spec
    /// `update-im-turnierbetrieb`). Danach gilt wieder: ein Spiel, das neu
    /// aufs Feld kommt, wird mit „jetzt" gestempelt.
    on_court_seeded: AtomicBool,
    /// Aktuell für die Siegerehrung gewählte Disziplin (Draw-ID), die der
    /// Sieger-Monitor zeigt. `None` = nichts gewählt (Begrüßungsbild). Vom
    /// Operator in bts-light gesetzt; NICHT rotierend — die Ehrung wird
    /// bewusst gesteuert (Leute fotografieren das Podium).
    winners_selection: RwLock<Option<i64>>,
    /// CourtID → (Match-ID, Zeitpunkt): Zuweisungen, die schon nach BTP
    /// geschrieben, aber noch nicht zurückgelesen wurden.
    ///
    /// Der Schnappschuss hinkt BTP um bis zu einen Abfragetakt hinterher —
    /// in diesem Fenster sähe eine zweite Prüfung das Feld noch frei und
    /// ließe eine konkurrierende Zuweisung durch. Die Reservierung schließt
    /// genau dieses Fenster. Sie verfällt von selbst, damit ein
    /// fehlgeschlagener Schreibvorgang das Feld nicht dauerhaft blockiert.
    pending_assign: RwLock<HashMap<i64, (i64, u64)>>,
    /// Vorgangskennung → (Zeitpunkt, Antwort): schon ausgeführte Aktionen
    /// der Turnierleitungs-Oberfläche.
    ///
    /// Ein Doppeltipp bei träger Verbindung schickt dieselbe Aktion zweimal.
    /// Ohne dieses Gedächtnis schriebe der zweite Versuch erneut nach BTP.
    recent_ops: RwLock<HashMap<String, (u64, String, relay_proto::TlResponse)>>,
    /// Automatische Feldvergabe zur Laufzeit angehalten?
    ///
    /// Der Sync-Lauf bekommt seine Konfiguration **einmal beim Start** und
    /// liest sie nie neu — eine Änderung an der Datei bliebe also wirkungslos.
    /// Dieser Schalter wirkt sofort und ist genau dafür da: Während die
    /// Turnierleitung von Hand umsortiert, soll die Automatik nicht
    /// dazwischenfunken. Seit v0.9.323 steht er zusätzlich in der Config
    /// (`auto_assign_paused`) und wird beim Start von dort geladen — so
    /// überlebt die Pause Neustart, Update und das Speichern der
    /// Einstellungen (das die Übertragung neu startet).
    auto_assign_paused: RwLock<bool>,
    /// Turnier, an das die Pause gebunden ist (Muster ADR 0044). Wechselt
    /// das Turnier im Snapshot, verfällt die Pause. Leer = noch keins.
    auto_assign_paused_tournament: RwLock<String>,
    /// Letzte Warnung des Autodrucks (Spec
    /// `schiedsrichterzettel-autodruck`, E5). Reine Anzeige fürs
    /// Dashboard: Ein Drucker, der schweigt, darf nicht stumm scheitern —
    /// sonst wartet die Turnierleitung auf Zettel, die nie kommen.
    /// Bewusst ein eigener `Arc`: Der Druck läuft in einer abgesetzten
    /// Aufgabe, die den ganzen `TabletState` nicht braucht — sie soll nur
    /// ihr Scheitern melden können.
    print_warning: std::sync::Arc<RwLock<Option<String>>>,
    /// Lage der Cloud-Verbindung fürs Dashboard (Spec relay-haerten, PR 9):
    /// Weist der Relay diesen PC ab, weil ein anderer dasselbe Turnier
    /// hält? Gesetzt vom Relay-Client.
    cloud_lage: std::sync::Mutex<crate::tablet::ws_verbindung::CloudLage>,
    /// Lage des LAN-Servers (Spec hotfix-ohne-neustart, PR 5): Ist der
    /// Tablet-Port offen, oder ließ er sich nicht binden?
    lan_lage: std::sync::Mutex<LanLage>,
    /// Erfolgte Aufrufe je Feld:
    /// `court_id → (match_id, Stufe, bereits gerufene Parteien)`.
    ///
    /// Gehört an den Turnier-PC und nicht in die Geräte: Zählte jede Seite
    /// für sich, riefe ein Helfer zum zweiten Mal, während der nächste schon
    /// beim dritten ist — und niemand wüsste, ob das Spiel gleich gestrichen
    /// wird. Die Zahl ist die Zahl der **Aufrufe**, nicht der Zeitablauf; die
    /// Fälligkeitsanzeige bleibt davon unberührt.
    ///
    /// Die Parteien-Maske ([`SIDE_TEAM1`]/[`SIDE_TEAM2`]) merkt sich, wer auf
    /// der **aktuellen** Stufe schon gerufen wurde — damit „Partei A rufen"
    /// und direkt danach „Partei B rufen" **eine** Aufruf-Runde bleiben und
    /// die Stufe nicht zweimal hochzählen (Spec tl-liste-vereinfachen E1).
    call_stages: RwLock<HashMap<i64, (i64, u8, u8)>>,
    /// Nachrufe am Meeting Point: `(match_id, Partei) → Stufe`. Getrennt nach
    /// Partei, weil in der Regel nur eine fehlt.
    prep_call_stages: RwLock<HashMap<(i64, String), u8>>,
    /// Punktverlauf-Speicher (Spec `punktverlauf-graph`, ADR 0014/0015):
    /// Ballwechsel-Verläufe je Match, dauerhaft je Turnier persistiert.
    /// Er hängt hier, weil LAN-Server, Relay-Client und Tauri-Commands
    /// denselben Stand sehen müssen — wie beim übrigen Tablet-Zustand.
    timeline: crate::tablet::timeline::TimelineStore,
    /// Zettel-Ereignisse je Match (Spec `schiedsrichterzettel-druck`,
    /// ADR 0037): Karten, Verletzungen, Unterbrechungen, Aufschlagfolge.
    /// **Eigener Store neben dem Punktverlauf**, weil das personenbezogene
    /// Sanktionsdaten sind und `MatchTimeline` personenbezugsfrei bleiben
    /// muss (ADR 0015). Hängt aus demselben Grund hier wie der
    /// Punktverlauf: LAN-Server, Relay-Client und Tauri-Commands müssen
    /// denselben Stand sehen.
    sheet: crate::tablet::sheet::SheetStore,
    /// Schiedsrichter-Roster (Spec `schiedsrichter-management`, ADR 0022):
    /// Rotationsreihenfolge, Pausen, Sperrlisten, feldweise Schalter und
    /// lokale SR/AR-Zuweisungen — turniergebunden persistiert. Er hängt hier,
    /// weil LAN-Server, Relay-Client und Tauri-Commands denselben Stand
    /// sehen müssen; die Stammliste selbst bleibt BTPs (R2).
    officials: crate::tablet::officials::OfficialsStore,
    /// Ausnahmeliste der automatischen Feldvergabe (Spec
    /// `feldvergabe-ausnahme`, Muster ADR 0022): Match-IDs, die die
    /// Turnierleitung von `sync.rs::auto_assign` ausgenommen hat —
    /// turniergebunden persistiert, kein Personendatum. Er hängt hier aus
    /// demselben Grund wie `officials`: TL-Web-Actions und Tauri-Commands
    /// müssen denselben Stand sehen.
    auto_assign_exclusions: crate::tablet::exclusion::AutoAssignExclusionStore,
    /// Wunschfelder der Automatik (Spec `tl-wunschfeld`) — turniergebunden
    /// wie die Ausnahmeliste, aus demselben Grund geteilt zwischen TL-Web,
    /// Sync-Lauf und Anzeige.
    wish_courts: crate::tablet::wish_court::WishCourtStore,
    /// Echo der zuletzt nach BTP geschriebenen Zeilenfarben (Spec
    /// `tl-zeilenfarbe`, ADR 0056): Match-ID → (Farbe, Schreibzeitpunkt).
    /// **Kein** Speicher der Wahrheit — BTP ist sie (R2). Das Echo überlagert
    /// nur die nächsten Snapshots, bis BTP denselben Wert liefert oder
    /// [`HIGHLIGHT_ECHO_MS`] verstrichen sind: So sieht die Turnierleitung
    /// ihre Farbe sofort statt erst mit dem nächsten Abruf, und eine von
    /// BTP verworfene Farbe ist nach der Frist ehrlich wieder weg.
    highlight_echo: RwLock<HashMap<i64, (u8, u64)>>,
    /// Spiele, deren Zeilenfarbe die Turnierleitung über die Web-Sicht
    /// gesetzt hat (auch „keine"). Der Vorbereitungs-Abgleich färbt sie
    /// nicht mehr gelb (ADR 0056). Nur im Speicher: Ein Neustart der App
    /// vergisst die Marken, BTP hat die Farbe ohnehin.
    highlight_by_hand: RwLock<std::collections::HashSet<i64>>,
    /// Manuelle Spielreihenfolge je Halle (Spec
    /// `spielliste-manuelle-reihenfolge`, ADR 0023): Match-IDs im
    /// Präfix-Block ihrer Halle, turniergebunden persistiert. Er hängt hier
    /// aus demselben Grund wie `officials`/`auto_assign_exclusions`: TL-Web
    /// und Desktop müssen denselben Stand sehen; die BTP-Reihenfolge selbst
    /// bleibt unangetastet (R2).
    queue_order: crate::tablet::queue_order::QueueOrderStore,
    /// Druck-Gedächtnis des Autodrucks (Spec
    /// `schiedsrichterzettel-autodruck`, E5): welche Spiele schon ein
    /// Blatt bekommen haben — turniergebunden persistiert, nur Match-IDs.
    /// Er hängt hier, weil der Sync-Loop ihn schreibt und die Commands
    /// denselben Stand sehen müssen.
    print_log: crate::tablet::print_log::PrintLogStore,
    /// Spielzeiten-Messung je Match (Spec `spielzeiten-prognose`, ADR 0027):
    /// erste Feldzuweisung, erster Punkt, Spielende — turniergebunden
    /// persistiert (`match-times.json`). Er hängt hier, weil Sync-Loop,
    /// Ergebnis-Pfade (LAN/Cloud/TL-Web/Desktop) und die TL-Anzeige
    /// denselben Stand sehen müssen; `on_court_since` bleibt reiner
    /// RAM-Zubringer für den Aufruf-Timer.
    match_times: crate::tablet::match_times::MatchTimesStore,
    /// Automatisch vorverteilte Hallen (Spec `hallen-vorverteilung`,
    /// ADR 0029): turniergebunden persistiert (`auto-halls.json`). Hier,
    /// weil Sync-Loop (verteilt), TL-Web (Badge, Räumen) und die Kaskade
    /// denselben Stand sehen müssen.
    auto_halls: crate::tablet::hall_assign::AutoHallStore,
    /// Match-ID → zuletzt publizierte Startzeit-Prognose (Unix-ms) — reines
    /// Diagnose-Gedächtnis für den Prognose/Wirklichkeit-Vergleich (E12),
    /// gepflegt von `tl::build_state_limited`.
    predicted_starts: RwLock<HashMap<i64, u64>>,
    /// Frische Prognose für die Meetingpoint-Seite: (Rechenzeitpunkt,
    /// Match-ID → (Feld frei in Unix-ms, unsicher)). **Ersetzt** statt
    /// gemergt — anders als `predicted_starts` darf hier kein Altwert eines
    /// Spiels stehen bleiben, das keine Prognose mehr hat (Wunschfeld,
    /// Schalter aus): Ein stehengebliebener Countdown wäre schlimmer als
    /// keiner. Gefüllt vom Sync-Loop (`SyncEngine::mp_prognose_auffrischen`).
    mp_prognose: RwLock<(u64, MpPrognoseWerte)>,
    /// (Messwert-Generation, Statistik): Cache für `cached_time_stats` —
    /// neu gerechnet nur, wenn sich am Zeiten-Store etwas geändert hat.
    time_stats_cache: Mutex<Option<(u64, std::sync::Arc<crate::tablet::predict::TimeStats>)>>,
    /// Letzter Check-In-Klassenstand von badhub fürs TL-Panel
    /// „Anfangszeiten" (Feldtest 17.08.2026) — **ohne** Spielerlisten, die
    /// streift der Sync-Zyklus vor dem Ablegen ab (Datensparsamkeit; der
    /// TL-Zustand zeigt Zeitplan und Zähler, nie Namen). Reiner
    /// RAM-Zwischenstand, bewusst nicht persistiert — die
    /// „kein Cache"-Regel des Check-Ins (AK-C13) betrifft Gespeichertes.
    /// `None` = Check-In nicht eingerichtet oder von badhub abgelehnt →
    /// die TL-Seite zeigt das Panel gar nicht. Der [`std::time::Instant`]
    /// ist der Abrufzeitpunkt — daraus leitet `tl::build_state` die
    /// Stale-Marke ab (ein Offline-Aussetzer lässt den Stand bewusst
    /// stehen, aber nicht unmarkiert, Review 17.08.2026).
    checkin_classes: RwLock<
        Option<(
            std::time::Instant,
            Vec<crate::badhub::checkin_state::CheckinClass>,
        )>,
    >,
    /// Match-ID → Halle, die die Turnierleitung diesem Spiel **von Hand**
    /// gegeben hat.
    ///
    /// BTP führt an angesetzten Spielen keinen Spielort (nachgewiesen an zwei
    /// echten Mitschnitten, siehe `assign::hall_for_match`) — ohne diese
    /// Ablage gäbe es für ein Spiel ohne Disziplin-Regel keine Möglichkeit,
    /// überhaupt zu sagen, in welche Halle es gehört, bevor es aufgerufen
    /// wird.
    ///
    /// Nur zur Laufzeit, wie die Vorbereitungs-Aufrufe: Match-IDs gelten je
    /// Turnier, und ein Neustart der Übertragung ist der Moment, in dem man
    /// ohnehin neu ordnet.
    manual_halls: RwLock<HashMap<i64, String>>,
    /// Datei, in der die Spielorte liegen. `OnceLock`, weil `TabletState`
    /// `derive(Default)` benutzt und den Pfad erst beim Start erfährt.
    manual_halls_path: std::sync::OnceLock<std::path::PathBuf>,
    /// Revision des Anzeige-Zustands: `(Nummer, Fingerabdruck)`. Steigt nur
    /// bei echter Änderung — **die eine** Quelle für LAN und Cloud. Zwei
    /// getrennte Zähler wären schlimmer als keiner: Dieselbe Zahl meinte
    /// dann verschiedene Stände.
    tl_state_rev: RwLock<(u64, String)>,
    /// Freitext-Ansagen (Master legt ab; Master + Slaves pollen + sprechen die
    /// für ihre Halle bestimmten). Dedup über die fortlaufende `id`.
    freetext: RwLock<Vec<FreetextItem>>,
    freetext_seq: AtomicU64,
    /// Ansage-Aufträge der Turnierleitung, von den Ansage-Geräten abgeholt.
    announce_jobs: RwLock<Vec<AnnounceJob>>,
    announce_seq: AtomicU64,
    /// Zuletzt gesehene Ansage-Geräte: Halle (klein) → Zeitpunkt des Abrufs.
    announce_listeners: RwLock<HashMap<String, u64>>,
    /// Hallen der Cloud-Ansage-Slaves, die Aufträge sprechen (Spec
    /// `ansage-ferne-halle`) — aus der Slave-Liste des Relays, samt
    /// Zeitpunkt der letzten Abfrage. Leer ohne Cloud oder ohne Slave.
    ferne_ansage: RwLock<(Vec<String>, u64)>,
    /// Ansagen für die Browser-Seite `/ansage` samt deren Zuhörern (Spec
    /// `ansage-im-browser`) — nur im RAM.
    ansage: crate::tablet::ansage::AnsageStore,
    /// Feldbelegung für die Erst-Ansage im Kern (Spec `ansage-im-browser`,
    /// E2). Bewusst hier und nicht in der `SyncEngine`: Die wird beim
    /// Speichern der Einstellungen neu gebaut, ein Merker dort riefe danach
    /// alle laufenden Spiele erneut auf.
    erst_ansage: Mutex<crate::tablet::erst_ansage::ErstAnsageStand>,
    /// Fehlgeschlagene BTP-Ergebnis-Writes, die der Sync-Loop nachschiebt
    /// (Nachschub-Queue, Cluster A5 — needsync-Prinzip aus Tilos BTS,
    /// robuster: periodischer Retry statt nur beim Reconnect). Je Match
    /// höchstens ein Eintrag, der neueste Stand gewinnt.
    btp_retry: RwLock<Vec<PendingBtpWrite>>,
    /// Pfad der `btp-retry.json` (persistente Nachschub-Queue, ADR 0018).
    /// `OnceLock`, weil `TabletState` `derive(Default)` nutzt und den Pfad
    /// erst beim Start erfährt. Ungesetzt = Persistenz aus (z. B. in Tests).
    btp_retry_path: OnceLock<PathBuf>,
    /// Serialisiert die Schreibvorgänge auf `btp-retry.json` (Vorbild
    /// `scores_persist_lock`): mehrere Ergebnis-Writes können gleichzeitig
    /// einreihen; ohne dieses Lock schnitten sich die Schreiber die Datei ab.
    btp_retry_persist_lock: Mutex<()>,
    /// Turnier-Guard der persistierten Queue = `snapshot.tournament_name`
    /// (immer verfügbar, ADR 0015). Beim Laden wird bei Mismatch verworfen
    /// (BTP-`match_id` sind nur pro Turnier eindeutig); leerer Name → die
    /// Queue wird nicht geschrieben (ließe sich keinem Turnier zuordnen).
    btp_retry_tournament: RwLock<String>,
    /// Ob die Queue schon einmal von Platte geladen wurde. Der erste
    /// `set_snapshot` (Turnier-Guard nun verfügbar) triggert das Laden genau
    /// einmal (CAS); spätere Snapshots aktualisieren nur den Guard.
    btp_retry_loaded: AtomicBool,
    /// Match-ID → (letzter ERFOLGREICHER Direkt-Write, Zeitpunkt Unix-ms).
    /// Schließt das Nachschub-Race: Landet ein (langsamer) Queue-Write NACH
    /// einer zwischenzeitlich erfolgreichen Korrektur, erkennt der Flush
    /// das hieran und schreibt die neuere Korrektur sofort erneut
    /// (Selbstheilung statt stillem Überschreiben).
    last_direct_btp_write: RwLock<HashMap<i64, (crate::btp::proto::MatchUpdate, u64)>>,
    /// Court-Monitor-Nudge-Abonnenten (A1, ADR 0016): CourtID → Sende-Enden der
    /// Monitor-WS-Verbindungen, die **genau dieses Feld** beobachten (ein
    /// Court-Monitor, `monitor.html`). Bei einer Änderung des Felds bekommt
    /// jeder Eintrag ein winziges „Feld geändert, seq N"-Signal; die Anzeige
    /// holt daraufhin den Vollstand über ihre bestehende Poll-Route (eine
    /// Datenquelle, kein Flackern).
    monitor_subs: RwLock<HashMap<i64, Vec<MonitorNudgeTx>>>,
    /// Nudge-Abonnenten **ohne** Feld-Filter: die Feld-Übersicht
    /// (`overview.html`) will Signale ALLER Felder. Jeder `notify_monitor`
    /// weckt zusätzlich diese Liste.
    monitor_subs_all: RwLock<Vec<MonitorNudgeTx>>,
    /// TL-Push-Abonnenten (`/tl-ws`, Spec tl-web-push): bekommen bei jeder
    /// neuen TL-Revision den winzigen Anstoß `{"rev":n}` — nie Daten, die
    /// holt die Seite über ihren bestehenden Poll-Pfad (eine Wahrheit für
    /// Auth/ETag/Kürzung, Muster ADR 0016).
    tl_subs: RwLock<Vec<MonitorNudgeTx>>,
    /// Antwort-Cache des TL-Erkennungstakts (Spec tl-web-push): der
    /// Sekundentakt baut den LAN-Zustand EINMAL zentral; die
    /// `GET /tl/api/state`-Anfragen aller Geräte bedienen sich hier statt
    /// je Anfrage Snapshot zu klonen und zweimal zu serialisieren. Reiner
    /// Beschleuniger, keine Wahrheit — ist er kalt oder abgestanden,
    /// rechnet der Handler wie eh und je selbst.
    tl_state_cache: RwLock<Option<TlStateCache>>,
    /// Wann zuletzt ein TL-Gerät den Zustand abgerufen hat (Unix-ms) —
    /// zusammen mit `tl_subs` die Antwort auf „sieht überhaupt jemand
    /// zu?". `0` = noch nie.
    tl_last_request_ms: AtomicU64,
    /// Pro-Court monoton steigende Nudge-Sequenz. Der Client verwirft anhand
    /// dieses Werts veraltete Nudges (kein Rückwärtsspringen der Anzeige).
    monitor_seq: RwLock<HashMap<i64, u64>>,
    /// Zuletzt an die Anzeigen gemeldete Belegung je Feld: CourtID →
    /// (Match-ID, Satzstand aus BTP). Grundlage des Zuweisungs-Nudges (Spec
    /// monitor-livestand-push, S3).
    ///
    /// Warum der Satzstand mit hineingehört, obwohl die Zuweisung schon an
    /// der Match-ID hängt: Trägt jemand in BTP von Hand einen Stand ein,
    /// ändert sich nur er — ohne diesen Vergleich blieb der Sprung für die
    /// Anzeigen still (das zweite offene A1-TODO). Ein Punkt **vom Tablet**
    /// steht hier nie drin: `set_snapshot` legt den rohen BTP-Stand ab,
    /// `apply_tablet_scores` arbeitet danach auf einer eigenen Kopie.
    monitor_belegung: RwLock<HashMap<i64, CourtBelegung>>,
    /// Steht ein Schreibvorgang der `live-scores.json` aus (Spec
    /// monitor-livestand-push, S2)? Gesetzt von jedem Punkt, geleert vom
    /// Flush. Ein `AtomicBool` genügt: Es gibt nur einen Zustand („es hat
    /// sich etwas geändert"), und die Daten selbst liegen ohnehin in
    /// `courts`.
    scores_dirty: AtomicBool,
    /// Fingerabdruck des zuletzt **geschriebenen** Standes. Verhindert, dass
    /// ein Flush eine inhaltsgleiche Datei erneut schreibt — bei 20 ms je
    /// Schreibvorgang (gemessen in S0) lohnt sich der Hash.
    scores_fingerprint: AtomicU64,
    /// Revision des Anzeige-Zustands für den `/health`-Antwortcache (Spec
    /// monitor-livestand-push, S1). Steigt bei jedem Ereignis, das die
    /// Übersicht verändern kann: Nudge, neuer BTP-Schnappschuss,
    /// Config-Schreibvorgang.
    ///
    /// Bewusst **kein** Fingerabdruck wie bei `tl_state_rev`: Diese Zahl
    /// muss nur „hat sich etwas geändert" beantworten, und sie wird auf dem
    /// heißesten Pfad gelesen. Ein zu häufiges Hochzählen kostet einen
    /// überflüssigen Neubau — ein zu seltenes zeigte einen alten Stand.
    /// Deshalb im Zweifel hochzählen, plus die Hart-TTL im Handler.
    overview_rev: AtomicU64,
    /// Zählt die Fernbefehle „alle Tablets neu laden" (Spec
    /// `tablet-version-abgleich`).
    ///
    /// **Kein Broadcast-Kanal, sondern ein Zähler:** Jede Tablet-Verbindung
    /// sieht ohnehin im 2-Sekunden-Takt im Zustand nach (dort hängt schon die
    /// Match-Zuweisung dran), und der Relay-Client sweept ebenso. Beide
    /// merken sich den Stand beim Verbinden und schlagen zu, wenn er sich
    /// erhöht hat. Das kostet keine Verdrahtung in zwei Binärdateien und
    /// verzögert um höchstens einen Takt.
    ///
    /// Das Merken **beim Verbinden** ist der Kern: Ein Tablet, das sich nach
    /// dem Befehl frisch verbindet, hat die neue Seite längst geladen — es
    /// darf den alten Befehl nicht nachträglich ausführen und in eine
    /// Neulade-Schleife geraten.
    tablet_reload_gen: AtomicU64,
    /// Die zuletzt gebaute Feld-Liste als fertiges JSON (Spec
    /// monitor-livestand-push, S1). Reiner **Beschleuniger, keine
    /// Wahrheit**: Ist er kalt oder abgestanden, baut der Handler direkt,
    /// genau wie vorher.
    overview_cache: RwLock<Option<OverviewCache>>,
    /// Ein-Feld-Ausschnitte zur aktuellen Übersicht (Spec
    /// monitor-livestand-push, S7) — faul gefüllt, siehe [`FeldCache`].
    feld_cache: RwLock<Option<FeldCache>>,
    /// Wie oft die Ausschnitte gebaut wurden. Nur Messung: Der Test hält
    /// damit fest, dass fünf schmale Abrufe **einen** Schnitt kosten.
    feld_schnitte: AtomicU64,
    /// Perf-Zähler der Anzeige-Strecke (Spec monitor-livestand-push, S0).
    /// Reine Messgrößen — sie beeinflussen nichts, sie beschreiben nur, was
    /// die Anzeigen kosten. Ohne diese Vorher-Zahlen wird laut Spec keine
    /// der folgenden Etappen begonnen.
    perf: perf::PerfCounters,
    /// Fernseher der Court-Monitore: gemeldeter Zustand und Schaltbefehle
    /// (`tablet/tv.rs`). Nur im Arbeitsspeicher.
    tv: crate::tablet::tv::TvStore,
}

/// Der Monitor-Nudge auf der Wire: `{"court":<id>,"seq":<n>}` (A1, ADR 0016).
/// Geteilter Typ für Erzeuger ([`TabletState::notify_monitor`]) und
/// Verbraucher (LAN-Monitor-WS reicht den String 1:1 durch; der
/// Relay-Client parst ihn für den Score-Spiegel) — Producer und Consumer
/// können so nicht stillschweigend auseinanderlaufen.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct MonitorNudge {
    pub court: i64,
    pub seq: u64,
}

/// Sende-Ende eines Monitor-Nudge-Kanals (A1, ADR 0016). Trägt den fertig
/// serialisierten JSON-Nudge `{"court":<i64>,"seq":<u64>}`; der WS-Handler
/// reicht ihn 1:1 auf seinen Socket. Unbounded, weil `notify_monitor` NIE
/// blockieren darf (es läuft unter dem `record_score`-Lock).
pub type MonitorNudgeTx = tokio::sync::mpsc::UnboundedSender<String>;

/// Belegung eines Felds, wie die Anzeigen sie sehen: Match-ID plus
/// Satzstand aus BTP (Spec monitor-livestand-push, S3).
type CourtBelegung = (i64, Vec<(i64, i64)>);

/// Ein Eintrag des `/health`-Antwortcaches (Spec monitor-livestand-push, S1).
/// Gehalten wird **nur die Feld-Liste**, nicht die ganze Antwort: Der
/// Umschlag trägt `serverNowMs` und ist bei jedem Abruf ein anderer.
#[derive(Debug, Clone)]
pub struct OverviewCache {
    pub rev: u64,
    pub etag: String,
    pub courts_json: String,
    /// Ordnungszahlen je Feld als fertiges JSON-Objekt (Spec
    /// monitor-livestand-push, S4). Gehören zum **selben Bau** wie
    /// `courts_json` — sonst könnte eine gecachte Liste mit frisch gelesenen
    /// Zahlen ausgeliefert werden, und die wären neuer als der Inhalt.
    /// Fließen bewusst **nicht** in `etag` ein (siehe `monitor_seqs`).
    pub seqs_json: String,
    pub gebaut_ms: u64,
}

/// Die Ein-Feld-Ausschnitte einer Cache-Generation (Spec
/// monitor-livestand-push, S7).
///
/// **Faul gefüllt.** Der Schnitt ersetzt keinen Neubau — er kommt obendrauf,
/// und heute ruft ihn kein einziger Client. Würde er bei jedem Bau der
/// Übersicht mitberechnet, zahlte ihn also jeder, ohne dass ihn jemand
/// nutzt. Deshalb entsteht er erst beim ersten schmalen Abruf und gilt dann
/// für alle weiteren derselben Generation.
///
/// Der Schlüssel ist die **geparste** Zahl, nicht der Rohtext: `?court=0101`
/// und `?court=101` meinen dasselbe Feld, und über den Rohtext ließen sich
/// beliebig viele Schlüssel erzeugen (Sicherheits-Review 19.08.2026).
#[derive(Debug, Clone)]
pub struct FeldCache {
    /// Zu welchem Bau der vollen Antwort diese Ausschnitte gehören — deren
    /// **Marke**, nicht deren Revision.
    ///
    /// Die Revision allein wäre schwächer als die Quelle: Der Übersichts-Cache
    /// verlangt gleiche Revision **und** nicht abgelaufene Hart-TTL, und die
    /// TTL ist das Netz gegen Änderungen, die niemand meldet — `attach_tablet`,
    /// `detach_tablet` und `record_battery` ändern die Anzeige, ohne die
    /// Revision zu heben. Der volle Weg richtet sich nach 250 ms von selbst,
    /// der schmale hinge bei stehender Revision für immer fest
    /// (Review-Fund 19.08.2026). Die Marke ist ein Inhalts-Hash und deckt
    /// beides ab; ergab ein TTL-Neubau denselben Inhalt, erspart sie sogar den
    /// Neuschnitt.
    pub marke: String,
    /// CourtID → (Feld-Liste mit einem Eintrag, Ordnungszahl, Marke).
    pub felder: HashMap<i64, (String, String, String)>,
    /// Antwort auf jede unbrauchbare Feldnummer — eine leere Liste. Auch sie
    /// hat eine Marke, damit der Bestätigungs-Pfad für sie genauso arbeitet.
    pub leer: (String, String, String),
}

impl Default for FeldCache {
    /// **Von Hand, nicht abgeleitet.** Der leere Ausschnitt geht unverändert
    /// in den Antwort-Umschlag; mit abgeleiteten Leerstrings entstünde dort
    /// `"courts":,` — eine unparsbare Antwort und damit eine tote Anzeige.
    /// Als abgeleitetes `Default` wäre das ein stiller Fallstrick statt eines
    /// Compile-Fehlers (Review-Fund 19.08.2026).
    fn default() -> Self {
        Self {
            marke: String::new(),
            felder: HashMap::new(),
            leer: ("[]".to_string(), "{}".to_string(), String::new()),
        }
    }
}

/// Ein Eintrag des TL-Antwort-Caches (Spec tl-web-push): die fertig
/// serialisierte Zustands-Antwort samt ETag, wie der LAN-Handler sie
/// ausliefert. `gebaut_ms` entscheidet über Frische (Handler akzeptiert
/// nur junge Einträge, sonst rechnet er selbst).
#[derive(Debug, Clone)]
pub struct TlStateCache {
    pub rev: u64,
    pub etag: String,
    pub json: String,
    pub gebaut_ms: u64,
}
/// Empfangs-Ende eines Monitor-Nudge-Kanals; der WS-Handler leert es auf
/// seinen Socket. Fällt die Verbindung weg, wird das `Rx` fallengelassen und
/// der zugehörige `Tx` beim nächsten `notify_monitor` ausgesiebt.
pub type MonitorNudgeRx = tokio::sync::mpsc::UnboundedReceiver<String>;

/// Ein fehlgeschlagener BTP-Ergebnis-Write in der Nachschub-Queue.
#[derive(Debug, Clone)]
pub struct PendingBtpWrite {
    pub update: crate::btp::proto::MatchUpdate,
    /// Bezugszeitpunkt (Unix-ms) — Spielende bzw. erste Einreihung. Steuert
    /// das 5-Minuten-Fenster des Spieler-Checkouts und die Höchst-Lebensdauer
    /// (bleibt beim Ersetzen durch einen neueren Stand erhalten).
    pub enqueued_ms: u64,
}

/// Kapazitäts-Deckel der Nachschub-Queue — weit über jedem realen Turnier
/// (148 Ergebnisse am stärksten Tag); schützt nur vor Endlos-Wachstum.
const BTP_RETRY_CAP: usize = 200;

/// Eine manuelle Freitext-Ansage. `hall` = Ziel-Halle (BTP-Location-Name;
/// leer = alle Hallen). `id` ist fortlaufend, damit Sprecher (Master/Slaves)
/// nur neue Einträge ansagen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreetextItem {
    pub id: u64,
    pub hall: String,
    pub text: String,
}

/// Parteien-Maske der Aufruf-Zählung (siehe `TabletState::call_stages`):
/// Bit 0 = erste Partei, Bit 1 = zweite Partei.
///
/// Bewusst eine Bitmaske statt eines zweiten `HashMap`-Schlüssels wie bei
/// den Vorbereitungs-Nachrufen (`prep_call_stages`): Dort ist die Stufe je
/// Partei eigenständig, hier bleibt sie **eine** Zahl je Feld (die Zusage
/// „alle Geräte zeigen dieselbe Zahl"). Die Maske sagt nur, wer auf dieser
/// Stufe schon dran war.
pub const SIDE_TEAM1: u8 = 0b01;
/// Siehe [`SIDE_TEAM1`].
pub const SIDE_TEAM2: u8 = 0b10;
/// Beide Parteien — das bisherige Verhalten eines Aufrufs.
pub const SIDE_BOTH: u8 = SIDE_TEAM1 | SIDE_TEAM2;

/// Übersetzt die Wire-Partei in die Maske der Aufruf-Zählung. `None` =
/// beide (neutralste Variante, siehe `TlAction::AnnounceCourtCall`).
pub fn side_mask(side: Option<relay_proto::PrepCallSide>) -> u8 {
    match side {
        Some(relay_proto::PrepCallSide::Team1) => SIDE_TEAM1,
        Some(relay_proto::PrepCallSide::Team2) => SIDE_TEAM2,
        Some(relay_proto::PrepCallSide::Both) | None => SIDE_BOTH,
    }
}

/// Serde-Default für [`AnnounceJobKind::CourtCall::side`].
fn both_side() -> relay_proto::PrepCallSide {
    relay_proto::PrepCallSide::Both
}

/// Worum es bei einem Ansage-Auftrag geht.
///
/// Bewusst **keine** fertigen Worte: Text, Gong, Stimme und die Aussprache
/// der Namen entstehen am Ansage-Gerät — mit demselben Code wie bei einer
/// Ansage aus der Desktop-App. Ein Freitext von der Turnierleitungs-Seite
/// klänge anders als derselbe Aufruf vom Turnier-PC, und die Namenskorrektur
/// bliebe außen vor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnnounceJobKind {
    /// Erneuter Aufruf eines Spiels, das schon auf dem Feld steht.
    CourtCall {
        #[serde(rename = "courtId")]
        court_id: i64,
        #[serde(rename = "matchId")]
        match_id: i64,
        /// Die Stufe, die der Turnier-PC gezählt hat (2 oder 3).
        stage: u8,
        /// Welche Partei gemeint ist — Vorbild [`AnnounceJobKind::PrepCall`].
        /// Das Ansage-Gerät nennt dann nur diese Partei, genau wie beim
        /// Vorbereitungs-Nachruf. Fehlt das Feld (Auftrag aus einer älteren
        /// Fassung), gilt `Both`.
        #[serde(default = "both_side")]
        side: relay_proto::PrepCallSide,
    },
    /// Nur die Besetzung eines Felds ansagen (Schiedsrichter,
    /// Aufschlagrichter) — der manuelle Knopf aus Client und TL-Web. Eine
    /// nachträgliche Zuweisung sagt nie von selbst an (Spec Nr. 8).
    Officials {
        #[serde(rename = "courtId")]
        court_id: i64,
    },
    /// Nachruf für den Zähltafelbediener eines Felds („… bitte als
    /// Tabletbedienung melden", ADR 0007). Eigene Ansageart statt eines
    /// vierten Werts an `PrepCall.side`: Es ist ein anderer Satz, ein
    /// anderer Adressat und ein eigener Zähler — die Spieler-Nachrufzahl
    /// darf davon nicht hochgezogen werden (Spec `tl-sicht-feinschliff`,
    /// Punkt 2).
    ScorekeeperCall {
        #[serde(rename = "courtId")]
        court_id: i64,
        /// Damit das Ansage-Gerät verstummt, wenn inzwischen ein anderes
        /// Spiel auf dem Feld steht — wie beim Feld-Aufruf.
        #[serde(rename = "matchId")]
        match_id: i64,
        /// 1 = erster Nachruf, 2/3 mit Stufenwort davor.
        stage: u8,
    },
    /// Erneuter Aufruf eines in Vorbereitung gerufenen Spiels.
    PrepCall {
        #[serde(rename = "matchId")]
        match_id: i64,
        side: relay_proto::PrepCallSide,
        /// Die Stufe, die der Turnier-PC gezählt hat (2 oder 3). Ohne sie
        /// bliebe jeder Nachruf ein „Zweiter Aufruf", und die Wartenden
        /// erführen nie, dass es der letzte vor der kampflosen Wertung war.
        stage: u8,
    },
    /// Die Aufruf-Automatik des Meetingpoints hat ein Spiel in die
    /// Vorbereitung gerufen (Spec `meetingpoint-spielbereit`) — gesprochen
    /// wie ein Vorbereitungs-Aufruf aus der Desktop-App. Ältere
    /// Ansage-Geräte schweigen (`Unknown`).
    MeetingpointCall {
        #[serde(rename = "matchId")]
        match_id: i64,
        /// Namen von Schiedsrichter und Aufschlagrichter, **fertig vom
        /// Turnier-PC** (ADR 0080): Das Abspielgerät — etwa ein LAN-Slave —
        /// hat keine Schiedsrichter-Daten. Leer = niemand (oder älterer
        /// Turnier-PC); ältere Abspielgeräte ignorieren die Felder.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sr: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ar: Vec<String>,
    },
    /// Nachruf an die Fehlenden einer gerufenen Partie („<Name>, bitte zum
    /// Meetingpoint"). Ausnahmsweise **mit Namen**: Wer fehlt, weiß nur der
    /// Turnier-PC (Check-in-Stand); die Aussprache-Korrektur greift am
    /// Ansage-Gerät trotzdem.
    MeetingpointMissing {
        #[serde(rename = "matchId")]
        match_id: i64,
        names: Vec<String>,
    },
    /// „Feld X. Bitte mit dem Spielen beginnen." — die Aufforderung an ein
    /// besetztes Feld, auf dem noch kein Punkt gefallen ist. **Kein
    /// Aufruf:** Sie trägt keine Stufe, und der Host zählt bei ihr keine
    /// (Spec `tl-sicht-feinschliff`, Punkt 3).
    StartPlay {
        #[serde(rename = "courtId")]
        court_id: i64,
        /// Damit das Ansage-Gerät verstummt, wenn inzwischen ein anderes
        /// Spiel auf dem Feld steht — wie beim Feld-Aufruf.
        #[serde(rename = "matchId")]
        match_id: i64,
    },
    /// Erst-Ansage „neues Spiel auf dem Feld" — entsteht im Kern beim
    /// Vergleich der Feldbelegung (Spec `ansage-im-browser`, E2, ADR 0064).
    /// Geht über `/info/announce/jobs` nur mit `?auto=1` hinaus: Ein
    /// LAN-Ansage-Slave erkennt neue Spiele selbst und sagte sonst doppelt an.
    CourtAssigned {
        #[serde(rename = "courtId")]
        court_id: i64,
        /// Die Ansage verstummt, wenn inzwischen ein anderes Spiel dort steht.
        #[serde(rename = "matchId")]
        match_id: i64,
    },
    /// Auffang für Ansagearten, die dieser Stand noch nicht kennt.
    #[serde(other)]
    Unknown,
}

/// Ein Ansage-Auftrag für die Geräte einer Halle.
///
/// `hall` leer = alle Hallen. `id` ist fortlaufend, damit ein Gerät nur
/// spricht, was es noch nicht gehört hat — dieselbe Buchführung wie beim
/// Freitext.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnounceJob {
    pub id: u64,
    pub hall: String,
    /// Zeitpunkt der Erteilung — Grundlage des Verfalls.
    #[serde(rename = "createdAtMs")]
    pub created_at_ms: u64,
    #[serde(flatten)]
    pub kind: AnnounceJobKind,
}

/// Ansage-Aufträge aus einer HTTP-Antwort lesen, **ohne** an einem einzelnen
/// Eintrag die ganze Charge zu verlieren.
///
/// Der Fall ist real: Im Auto-Update-Fenster steht ein Master mit neuerem
/// Stand neben einem Ansage-Slave mit älterem. Ein typisiertes Lesen der
/// **ganzen Liste** scheiterte dann an einem einzigen Eintrag — die zweite
/// Halle bliebe 60 Sekunden stumm, auch für ganz normale Aufrufe.
///
/// Zwei Fehlerarten, und sie brauchen **zwei** Vorkehrungen:
///
/// 1. **Unbekannte Ansageart** (neuer `kind`-Wert) — fängt
///    [`AnnounceJobKind::Unknown`] per `#[serde(other)]`.
/// 2. **Bekannte Ansageart mit verändertem Rumpf** (ein neues Pflichtfeld,
///    ein Enum-Wert, den dieser Stand nicht kennt) — dagegen hilft
///    `#[serde(other)]` **nicht**, es greift nur beim Tag. Deshalb wird die
///    Liste hier Element für Element ausgewertet und ein unlesbarer Eintrag
///    einzeln verworfen. Genau so ist `CourtCall.side` einmal dazugekommen;
///    es überlebte nur, weil jemand an einen Serde-Default gedacht hat —
///    darauf soll sich der Schutz nicht verlassen müssen (Review
///    18.08.2026).
///
/// Was übersprungen wurde, steht im Protokoll: Am Turniertag ist „die
/// zweite Halle ruft nicht" sonst ein Symptom ohne jede Spur.
pub fn announce_jobs_aus_json(json: &str) -> Vec<AnnounceJob> {
    let roh: Vec<serde_json::Value> = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(e) => {
            // Abgeschnittene Antwort, HTML-Fehlerseite des Masters: Hier ist
            // nichts zu retten, aber es darf nicht lautlos passieren.
            tracing::warn!(
                "Ansage-Aufträge nicht lesbar ({e}) — Anfang der Antwort: {:.120}",
                json
            );
            return Vec::new();
        }
    };
    let gesamt = roh.len();
    let jobs: Vec<AnnounceJob> = roh
        .into_iter()
        .filter_map(|wert| serde_json::from_value::<AnnounceJob>(wert).ok())
        .filter(|job| job.kind != AnnounceJobKind::Unknown)
        .collect();
    if jobs.len() < gesamt {
        tracing::info!(
            "{} von {gesamt} Ansage-Aufträgen übersprungen (unbekannt oder unlesbar) \
             — vermutlich ein Turnier-PC mit neuerem Stand",
            gesamt - jobs.len()
        );
    }
    jobs
}

/// Nach dieser Zeit wird ein Auftrag nicht mehr gesprochen.
///
/// Ein Gerät, das eine Minute weg war, soll beim Wiederkommen nicht die
/// Aufrufe der letzten Minute nachplärren — die Spiele laufen längst.
const ANNOUNCE_JOB_TTL_MS: u64 = 60_000;

/// Obergrenze der Ansage-Aufträge. Seit der Erst-Ansage im Kern (E2) legt
/// der Turniermorgen einen Schwall ab — eine Feldvergabe über alle Felder in
/// einem Lauf. Bei 50 hätten 26 Felder zusammen mit Nachrufen der
/// Turnierleitung schon Aufträge verdrängt, bevor ein Gerät sie abholte.
const MAX_ANNOUNCE_JOBS: usize = 128;

/// So lange gilt ein Ansage-Gerät nach seinem letzten Abruf als anwesend.
///
/// Großzügig gegenüber dem Abfragetakt der Geräte: Ein einzelner
/// ausgefallener Abruf soll die Turnierleitung nicht mit „hier hört niemand
/// zu" beunruhigen.
const ANNOUNCE_LISTENER_TTL_MS: u64 = 30_000;

/// Obergrenze der Zuhörer-Liste. Ein Turnier hat eine Handvoll Hallen; alles
/// darüber ist ein Fehler oder ein Angriff, und beides darf den Turnier-PC
/// nicht zum Absturz bringen.
const MAX_ANNOUNCE_LISTENERS: usize = 64;

/// Auf Platte gesicherter Live-Stand eines Felds (für den App-Neustart).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedScore {
    match_id: i64,
    sets: Vec<(i64, i64)>,
}

/// Auf Platte gesicherte BTP-Nachschub-Queue (übersteht App-Neustart, ADR
/// 0018). **Eigenes Schema** statt `#[derive(Serialize)]` direkt auf dem
/// BTP-Wire-Typ `MatchUpdate` (Entscheidung 3): explizite, versionierbare
/// Grenze zwischen Platten-Format und Protokoll — eine Protokolländerung
/// zieht nicht stillschweigend das Disk-Schema mit. Vorbild `PersistedScore`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedBtpQueue {
    /// Turnier-Guard = `snapshot.tournament_name`. Beim Laden wird die Datei
    /// bei Mismatch verworfen (BTP-`match_id` sind nur pro Turnier eindeutig).
    tournament: String,
    entries: Vec<PersistedBtpEntry>,
}

/// Liest die Ballzahl aus einem gespiegelten Tablet-Stand — nur dieses eine
/// Feld, der Rest (Undo-Verlauf, Ballwechsel) wird übersprungen statt
/// aufgebaut. Der Stand kommt vom Tablet: Alles außer einer ganzen Zahl im
/// erlaubten Bereich zählt als „keine Angabe".
///
/// Liefert `(Match-ID, Ballzahl)`; ohne Match im Stand gibt es keine Zahl,
/// weil sie sich dann keinem Spiel zuordnen ließe.
fn ballzahl_im_stand(state: &str) -> Option<(i64, u32)> {
    #[derive(Deserialize)]
    struct Spiel {
        #[serde(rename = "matchId", default)]
        match_id: Option<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Nur {
        #[serde(default)]
        shuttles: Option<serde_json::Value>,
        #[serde(rename = "match", default)]
        spiel: Option<Spiel>,
    }
    let nur: Nur = serde_json::from_str(state).ok()?;
    let match_id = nur.spiel?.match_id?.as_i64()?;
    let n = u32::try_from(nur.shuttles?.as_u64()?).ok()?;
    Some((match_id, relay_proto::ballzahl_geprueft(Some(n))?))
}

/// Ein persistierter Nachschub-Eintrag (Platten-Spiegel von `PendingBtpWrite`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedBtpEntry {
    update: PersistedMatchUpdate,
    /// Bezugszeitpunkt (Unix-ms) — steuert nach dem Laden weiterhin das
    /// Spieler-Checkout-Fenster und die Höchst-Lebensdauer (`prepare_btp_retry`).
    enqueued_ms: u64,
}

/// Platten-Spiegel aller `MatchUpdate`-Felder (inkl. `player_ids`,
/// `end_ts_ms` — nur BTP-IDs, keine Namen/Geburtsjahr).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedMatchUpdate {
    btp_match_id: i64,
    draw_id: i64,
    planning_id: i64,
    sets: Vec<(i64, i64)>,
    team1_won: bool,
    duration_mins: i64,
    /// Nettozeit (Kern 0.17.0). `#[serde(default)]`: ältere Queue-Dateien
    /// laden ohne Messung.
    #[serde(default)]
    netto_mins: Option<i64>,
    score_status: i64,
    free_court_id: Option<i64>,
    player_ids: Vec<i64>,
    end_ts_ms: Option<u64>,
    /// Schiedsrichter-Besetzung (Live-Befund 14.08.2026, siehe
    /// `MatchUpdate::officials`). `#[serde(default)]`, damit eine vor diesem
    /// Feld persistierte Queue-Datei beim App-Neustart weiter lesbar bleibt.
    #[serde(default)]
    officials: Option<(i64, i64)>,
    /// Ballzahl (Spec `tablet-ballzaehler`). `#[serde(default)]`: Ein
    /// Eintrag aus einer älteren Version lädt mit 0 = keine Angabe.
    #[serde(default)]
    shuttles: i64,
}

impl From<&crate::btp::proto::MatchUpdate> for PersistedMatchUpdate {
    fn from(u: &crate::btp::proto::MatchUpdate) -> Self {
        PersistedMatchUpdate {
            btp_match_id: u.btp_match_id,
            draw_id: u.draw_id,
            planning_id: u.planning_id,
            sets: u.sets.clone(),
            team1_won: u.team1_won,
            duration_mins: u.duration_mins,
            netto_mins: u.netto_mins,
            score_status: u.score_status,
            free_court_id: u.free_court_id,
            player_ids: u.player_ids.clone(),
            end_ts_ms: u.end_ts_ms,
            officials: u.officials,
            shuttles: u.shuttles,
        }
    }
}

impl From<PersistedMatchUpdate> for crate::btp::proto::MatchUpdate {
    fn from(p: PersistedMatchUpdate) -> Self {
        crate::btp::proto::MatchUpdate {
            btp_match_id: p.btp_match_id,
            draw_id: p.draw_id,
            planning_id: p.planning_id,
            sets: p.sets,
            team1_won: p.team1_won,
            duration_mins: p.duration_mins,
            netto_mins: p.netto_mins,
            score_status: p.score_status,
            free_court_id: p.free_court_id,
            player_ids: p.player_ids,
            end_ts_ms: p.end_ts_ms,
            officials: p.officials,
            shuttles: p.shuttles,
        }
    }
}

impl From<&PendingBtpWrite> for PersistedBtpEntry {
    fn from(w: &PendingBtpWrite) -> Self {
        PersistedBtpEntry {
            update: (&w.update).into(),
            enqueued_ms: w.enqueued_ms,
        }
    }
}

impl From<PersistedBtpEntry> for PendingBtpWrite {
    fn from(e: PersistedBtpEntry) -> Self {
        PendingBtpWrite {
            update: e.update.into(),
            enqueued_ms: e.enqueued_ms,
        }
    }
}

/// Ein laufendes Spiel mit seinem Live-Stand (Tablet-Stand vor dem der
/// Quelle) — Ergebnis von [`TabletState::laufende_saetze_alle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaufendesSpiel {
    pub feld: i64,
    pub match_id: i64,
    pub saetze: Vec<(i64, i64)>,
}

impl TabletState {
    /// Schlüssel der Stores setzen (vom Sync-Loop je Abruf, aus der Quelle).
    pub fn set_turnier_schluessel(&self, schluessel: Option<String>) {
        *self
            .turnier_schluessel
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = schluessel;
    }

    /// Der Schlüssel, an den die turniergebundenen Stores binden: bei BTP
    /// der Turniername (unverändert), bei badhub die Turnier-UUID.
    pub fn turnier_schluessel(&self, snapshot: &BtpSnapshot) -> String {
        self.turnier_schluessel
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| snapshot.tournament_name.clone())
    }

    /// Den neuesten BTP-Snapshot ablegen (vom Sync-Loop aufgerufen).
    pub fn set_snapshot(&self, snapshot: BtpSnapshot) {
        let schluessel = self.turnier_schluessel(&snapshot);
        // Das Zeilenfarben-Echo (Spec `tl-zeilenfarbe`) legt `run_once`
        // EINMAL über den Stand, bevor er hierher und an den P1-Abgleich
        // geht — nicht hier, sonst sähe der Abgleich einen anderen Stand
        // als die Anzeige.
        // Punktverlauf folgt dem Turnier des Snapshots (öffnet/lädt bei
        // Wechsel die zugehörige Datei) — ein leerer Name ändert nichts.
        self.timeline.set_tournament(&schluessel);
        // Die Zettel-Ereignisse folgen demselben Turnier — eigene Datei,
        // eigener Wechsel (ADR 0037).
        self.sheet.set_tournament(&schluessel);
        // Schiedsrichter-Roster ebenso (ADR 0022) — und danach die
        // BTP-Officials-Liste in die Rotationsreihenfolge aufnehmen: neue
        // hinten dran, bekannte auf ihrem Platz. Reihenfolge der beiden
        // Aufrufe zählt: erst binden/verwerfen, dann füllen.
        self.officials.set_tournament(&schluessel);
        let official_ids: Vec<i64> = snapshot.officials.iter().map(|o| o.id).collect();
        self.officials.sync_roster(&official_ids);
        // Ausnahmeliste der Auto-Vergabe ebenso turniergebunden (Muster
        // ADR 0022, Spec `feldvergabe-ausnahme`).
        self.auto_assign_exclusions.set_tournament(&schluessel);
        // Wunschfelder ebenso turniergebunden (Spec `tl-wunschfeld`):
        // Match- UND CourtIDs gelten nur innerhalb eines Turniers.
        self.wish_courts.set_tournament(&schluessel);
        // Vorbereitungs-Aufrufe ebenso (ADR 0071).
        self.preparation_calls.set_tournament(&schluessel);
        // Manuelle Spielreihenfolge ebenso turniergebunden (ADR 0023).
        self.queue_order.set_tournament(&schluessel);
        // Gesperrte Felder ebenso (ADR 0044). Sie liegen zwar in der Config
        // und nicht in einem eigenen Store, gelten aber genauso nur für EIN
        // Turnier: CourtIDs vergibt BTP je Turnier neu.
        self.bind_locked_courts(&schluessel);
        // Die Pause der automatischen Vergabe ebenso — sie gilt nur für das
        // Turnier, in dem sie gesetzt wurde.
        self.bind_auto_assign_pause(&schluessel);
        // Druck-Gedächtnis ebenso turniergebunden (Spec
        // `schiedsrichterzettel-autodruck`): Match-IDs gelten nur
        // innerhalb eines Turniers, ein Wechsel beginnt frisch.
        self.print_log.set_tournament(&schluessel);
        // Spielzeiten-Messung ebenso turniergebunden (Spec
        // `spielzeiten-prognose`, Muster ADR 0022).
        self.match_times.set_tournament(&schluessel);
        // Auto-Hallen ebenso turniergebunden (Spec `hallen-vorverteilung`).
        self.auto_halls.set_tournament(&schluessel);
        // Turnier-Guard der persistenten Nachschub-Queue mitführen (ADR 0018):
        // dieselbe Identität wie der Punktverlauf-Speicher (`tournament_name`).
        *self.btp_retry_tournament.write().unwrap() = schluessel.clone();
        // Beim ERSTEN Snapshot ist der Guard verfügbar → die Queue genau
        // einmal (CAS) von Platte laden (Merge, nicht Replace). Spätere
        // Snapshots aktualisieren nur den Guard.
        if self
            .btp_retry_loaded
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.load_btp_retry();
        }
        // S3 (Spec monitor-livestand-push): Belegung je Feld festhalten, bevor
        // der Snapshot verschoben wird — geweckt wird gleich danach.
        let belegung: HashMap<i64, CourtBelegung> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt)
            .filter_map(|m| m.court_id.map(|cid| (cid, (m.id, m.sets.clone()))))
            .collect();
        *self.snapshot.write().unwrap() = Some(snapshot);
        // Anzeigen der Felder wecken, deren Belegung sich geändert hat —
        // Zuweisung, Räumung, Feldwechsel und der in BTP von Hand
        // eingetragene Satzstand. **Nach** dem Ablegen: Die geweckte Anzeige
        // holt sofort und muss den neuen Stand sehen.
        self.nudge_belegungs_wechsel(belegung);
        // S1 (Spec monitor-livestand-push): Ein neuer BTP-Stand kann jedes
        // Feld verändern — Zuweisung, Räumung, Ergebnis, Satzstand. Der
        // Antwortcache der Übersicht ist damit in jedem Fall überholt.
        //
        // **Nach** dem Ablegen des Snapshots, nicht davor: Ein `/health`,
        // das dazwischen fiele, läse schon die neue Revision, baute aber
        // noch aus dem alten Stand — und legte ihn unter der neuen Revision
        // ab. Bis zum nächsten Sync-Zyklus lieferte der Server dann den
        // alten Stand, ETag-Abrufer bekämen sogar „nichts Neues"
        // (Review-Fund 19.08.2026; `notify_monitor` macht es ebenso: erst
        // schreiben, dann melden).
        //
        // Bewusst unbedingt und ohne Vergleich: Ein übersehener Unterschied
        // wäre ein falscher Stand auf allen Anzeigen, ein überflüssiger
        // Neubau kostet eine Millisekunde.
        self.bump_overview_rev();
    }

    /// Der Punktverlauf-Speicher (geteilt von LAN-Server, Relay-Client
    /// und Tauri-Commands).
    pub fn timeline_store(&self) -> &crate::tablet::timeline::TimelineStore {
        &self.timeline
    }

    /// Der Zettel-Ereignis-Speicher (Spec `schiedsrichterzettel-druck`).
    pub fn sheet_store(&self) -> &crate::tablet::sheet::SheetStore {
        &self.sheet
    }

    /// Der Schiedsrichter-Roster (Spec `schiedsrichter-management`).
    pub fn officials_store(&self) -> &crate::tablet::officials::OfficialsStore {
        &self.officials
    }

    /// Ist dieses Match gerade von der automatischen Feldvergabe ausgenommen
    /// (Spec `feldvergabe-ausnahme`)? Aufrufer bleiben `auto_assign`
    /// (sync.rs) und beide Anzeigen (TL-Web-Warteliste,
    /// Desktop-Kandidatenliste) — nie der Store direkt, damit es nur diese
    /// eine Prüfung gibt.
    pub fn auto_assign_excluded(&self, match_id: i64) -> bool {
        self.auto_assign_exclusions.is_excluded(match_id)
    }

    /// Ausnahme setzen oder zurücknehmen — Ziel sowohl des TL-Web-Actions-
    /// Pfads (`tl.rs`) als auch des Desktop-Commands (`commands.rs`), beide
    /// auf demselben Speicher.
    pub fn set_auto_assign_excluded(&self, match_id: i64, excluded: bool) {
        self.auto_assign_exclusions.set_excluded(match_id, excluded);
    }

    /// Aufräumen bei Spielende (aus `sync.rs::reconcile_auto_assign_exclusions`):
    /// entfernt jede Ausnahme, deren Match nicht mehr in `keep` steht.
    pub fn retain_auto_assign_exclusions(&self, keep: &std::collections::HashSet<i64>) {
        self.auto_assign_exclusions.retain(keep);
    }

    /// Der Wunschfeld-Speicher (Spec `tl-wunschfeld`) — geteilt von
    /// TL-Web-Actions, `sync.rs` und dem TL-Zustand.
    pub fn wish_court_store(&self) -> &crate::tablet::wish_court::WishCourtStore {
        &self.wish_courts
    }

    /// Wunschfeld dieses Spiels (`None` = keins gesetzt). **Die** eine
    /// Abfrage für Vergabe und Anzeige — nie der Store direkt, damit es nur
    /// diese eine Stelle gibt.
    pub fn wish_court(&self, match_id: i64) -> Option<i64> {
        self.wish_courts.wish(match_id)
    }

    /// Wunschfeld setzen (`Some`) oder aufheben (`None`).
    pub fn set_wish_court(&self, match_id: i64, court_id: Option<i64>) {
        self.wish_courts.set_wish(match_id, court_id);
    }

    /// Eine soeben erfolgreich nach BTP geschriebene Zeilenfarbe merken
    /// (Spec `tl-zeilenfarbe`) und **sofort** in den liegenden Stand
    /// eintragen — die Turnierleitung sieht ihre Farbe im nächsten
    /// Anzeigetakt, nicht erst nach dem nächsten BTP-Abruf. Die folgenden
    /// Snapshots überlagert [`Self::apply_highlight_echo`], bis BTP den Wert
    /// selbst liefert oder [`HIGHLIGHT_ECHO_MS`] um sind.
    ///
    /// Der Zeitstempel entsteht **hier**, nach dem geglückten Write — nicht
    /// beim Eingang der Aktion: Login und Update nach BTP können Sekunden
    /// dauern, und die Frist soll ab dem Moment laufen, ab dem BTP den Wert
    /// hat.
    ///
    /// Zugleich gilt das Spiel als **von Hand gefärbt** (auch bei „keine"):
    /// Der Vorbereitungs-Abgleich setzt an ein solches Spiel kein Gelb mehr
    /// (ADR 0056) — sonst würde ein bewusst auf „keine" gestelltes gerufenes
    /// Spiel im nächsten Zyklus wieder gelb.
    pub fn remember_highlight(&self, match_id: i64, highlight: u8) {
        let now = now_ms();
        self.highlight_echo
            .write()
            .unwrap()
            .insert(match_id, (highlight, now));
        self.highlight_by_hand.write().unwrap().insert(match_id);
        if let Some(snap) = self.snapshot.write().unwrap().as_mut() {
            if let Some(m) = snap.matches.iter_mut().find(|m| m.id == match_id) {
                m.highlight = highlight;
            }
        }
    }

    /// Hat die Turnierleitung dieses Spiel über die Web-Sicht gefärbt (oder
    /// bewusst auf „keine" gestellt)? Für den Vorbereitungs-Abgleich
    /// (`sync.rs::highlight_desired`): kein Gelb über eine Handentscheidung.
    pub fn highlight_by_hand(&self) -> std::collections::HashSet<i64> {
        self.highlight_by_hand.read().unwrap().clone()
    }

    /// Legt das Farb-Echo über einen frischen BTP-Stand — **genau einmal je
    /// Abruf**, in `sync.rs::run_once`, bevor der Stand an alle Leser geht
    /// (Anzeige über `set_snapshot`, P1-Abgleich). Ein Eintrag erlischt,
    /// sobald BTP denselben Wert liefert (dann ist er überflüssig) oder
    /// seine Frist abgelaufen ist (dann gilt, was BTP sagt — auch wenn das
    /// „verworfen" heißt, R2). Dazwischen gewinnt das Echo: Der Abruf könnte
    /// noch vor unserem Write begonnen haben.
    ///
    /// Räumt zugleich die Hand-Marken: Ein Spiel, das nicht mehr angesetzt
    /// ist oder fehlt, braucht keine mehr (bei Spielende nimmt der Abgleich
    /// ohnehin nichts mehr vor).
    pub fn apply_highlight_echo(&self, snapshot: &mut BtpSnapshot) {
        self.apply_highlight_echo_at(snapshot, now_ms());
    }

    fn apply_highlight_echo_at(&self, snapshot: &mut BtpSnapshot, now_ms: u64) {
        self.highlight_by_hand.write().unwrap().retain(|id| {
            snapshot
                .matches
                .iter()
                .any(|m| m.id == *id && m.status == MatchStatus::Scheduled)
        });
        let mut echo = self.highlight_echo.write().unwrap();
        if echo.is_empty() {
            return;
        }
        echo.retain(|match_id, (highlight, written_ms)| {
            // Abgelaufen ist auch, was in der Zukunft liegt: Springt die Uhr
            // zurück, darf das Echo nicht bis zum Aufholen weiterleben
            // (dasselbe Muster wie bei den Reservierungen).
            let frisch = *written_ms <= now_ms && now_ms - *written_ms <= HIGHLIGHT_ECHO_MS;
            if !frisch {
                return false;
            }
            let Some(m) = snapshot.matches.iter_mut().find(|m| m.id == *match_id) else {
                return false;
            };
            if m.highlight == *highlight {
                return false;
            }
            m.highlight = *highlight;
            true
        });
    }

    /// Der Speicher der manuellen Spielreihenfolge (Spec
    /// `spielliste-manuelle-reihenfolge`) — geteilt von TL-Web-Actions,
    /// Tauri-Commands und `sync.rs`.
    pub fn queue_order_store(&self) -> &crate::tablet::queue_order::QueueOrderStore {
        &self.queue_order
    }

    /// Ein noch nicht gerufenes Spiel vor ein anderes ziehen (Spec
    /// `spielliste-manuelle-reihenfolge`) — **geteilter Einstiegspunkt**
    /// für den TL-Web-Dispatch (`tl.rs::apply_state_action`) und den
    /// Desktop-Command (`commands::queue_reorder`), damit ein Zug auf
    /// beiden Oberflächen identisch wirkt (Konsistenz-Pflicht, ADR 0023).
    /// Die Reihenfolge gilt turnierweit, nicht je Halle (ADR 0026).
    /// Liefert `false`, wenn das Match nicht (mehr) im aktuellen Snapshot
    /// steht.
    /// Wie weit die Turnierleitungs-Seite die Liste **lückenlos** zeigen
    /// konnte.
    ///
    /// Wartende und offene Spiele haben getrennte Deckel
    /// ([`tl::QUEUE_LIMIT`] und [`tl::OPEN_QUEUE_LIMIT`]), also werden sie
    /// getrennt gezählt. Zurück kommt die Position des **ersten
    /// unsichtbaren** Eintrags — nicht die hinter dem letzten sichtbaren.
    ///
    /// Der Unterschied ist der ganze Zweck der Funktion. Offene Spiele sind
    /// spätere Runden und sortieren deshalb ans Ende; eines von ihnen ist
    /// fast immer sichtbar (eigener Deckel). Zählte man bis dorthin, läge
    /// die halbe unsichtbare Warteliste dazwischen mit im Präfix — genau
    /// der Fehler, gegen den der Deckel am 14.08.2026 eingeführt wurde.
    /// Ohne offene Spiele fällt die Rechnung auf `QUEUE_LIMIT` zurück.
    fn sichtbare_laenge_intern(effective: &[i64], offene: &HashSet<i64>) -> usize {
        let mut wartend = 0usize;
        let mut offen = 0usize;
        for (i, id) in effective.iter().enumerate() {
            let sichtbar = if offene.contains(id) {
                offen += 1;
                offen <= crate::tablet::tl::OPEN_QUEUE_LIMIT
            } else {
                wartend += 1;
                wartend <= crate::tablet::tl::QUEUE_LIMIT
            };
            // Beim ersten Eintrag, den die Seite nicht mehr zeigen konnte,
            // ist Schluss: Alles dahinter hat niemand gesehen.
            if !sichtbar {
                return i;
            }
        }
        effective.len()
    }

    pub fn queue_reorder(
        &self,
        config: &crate::config::AppConfig,
        match_id: i64,
        before_match_id: Option<i64>,
    ) -> bool {
        let Some(snap) = self.snapshot_clone() else {
            return false;
        };
        if !snap.matches.iter().any(|m| m.id == match_id) {
            return false;
        }
        let manual = self.manual_halls();
        let auto = self.auto_halls.halls();
        let called: HashSet<i64> = self
            .preparation_calls()
            .iter()
            .map(|c| c.match_id)
            .collect();
        let effective = crate::tablet::assign::ready_queue(
            config,
            &snap,
            &manual,
            &auto,
            &called,
            &self.queue_order,
        );
        // TL-Web zeigt nur die ersten `QUEUE_LIMIT` wartenden **und** die
        // ersten `OPEN_QUEUE_LIMIT` offenen Spiele (`tl::build_state_limited`)
        // — der neue Präfix darf serverseitig nie mehr Spiele umfassen, als
        // die ziehende Oberfläche überhaupt zeigen konnte. Sonst zöge ein Zug
        // ans (dort unsichtbare) Ende der vollen Liste Spiele in den Präfix,
        // die auf TL-Web niemand gesehen hat (Code-Review-Fund 14.08.2026).
        //
        // Seit die Liste auch offene Paarungen führt (Spec
        // `tl-offene-paarungen`, ADR 0053), reicht eine einzelne Zahl dafür
        // nicht mehr: Beide Sorten haben ihren eigenen Deckel, also werden
        // sie getrennt gezählt — und der Präfix endet beim ERSTEN
        // unsichtbaren Eintrag, siehe `sichtbare_laenge_intern`. Ohne offene
        // Spiele fällt die Rechnung exakt auf `QUEUE_LIMIT` zurück — der
        // Bestandstest daneben belegt es.
        //
        // Das gezogene und das Zielspiel selbst bleiben immer erreichbar —
        // auch wenn sie (nur vom unbegrenzten Desktop-Weg aus möglich)
        // jenseits der Grenze liegen.
        let offene: HashSet<i64> = snap
            .matches
            .iter()
            .filter(|m| m.team1.is_empty() || m.team2.is_empty())
            .map(|m| m.id)
            .collect();
        let visible = [
            Some(Self::sichtbare_laenge_intern(&effective, &offene)),
            effective
                .iter()
                .position(|id| *id == match_id)
                .map(|p| p + 1),
            before_match_id
                .and_then(|b| effective.iter().position(|id| *id == b))
                .map(|p| p + 1),
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(effective.len())
        .min(effective.len());
        self.queue_order
            .reorder(&effective[..visible], match_id, before_match_id);
        true
    }

    /// Die manuelle Reihenfolge auf einmal verwerfen
    /// (globaler Reset-Knopf, Spec `spielliste-manuelle-reihenfolge`).
    pub fn queue_order_reset(&self) {
        self.queue_order.reset_all();
    }

    /// Ablage-Datei der Auto-Vergabe-Ausnahmeliste setzen (beim App-Start).
    pub fn set_auto_assign_exclusions_path(&self, path: std::path::PathBuf) {
        self.auto_assign_exclusions.set_path(path);
    }

    /// Ablage-Datei der Wunschfelder setzen (beim App-Start).
    pub fn set_wish_courts_path(&self, path: std::path::PathBuf) {
        self.wish_courts.set_path(path);
    }

    /// Ablage-Datei der manuellen Spielreihenfolge setzen (beim App-Start).
    pub fn set_queue_order_path(&self, path: std::path::PathBuf) {
        self.queue_order.set_path(path);
    }

    /// Ablage-Datei des Druck-Gedächtnisses setzen (beim App-Start).
    pub fn set_print_log_path(&self, path: std::path::PathBuf) {
        self.print_log.set_path(path);
    }

    /// Druck-Gedächtnis des Autodrucks (Spec
    /// `schiedsrichterzettel-autodruck`).
    pub fn print_log(&self) -> &crate::tablet::print_log::PrintLogStore {
        &self.print_log
    }

    /// Ablage der Browser-Ansagen (Spec `ansage-im-browser`).
    pub fn ansage(&self) -> &crate::tablet::ansage::AnsageStore {
        &self.ansage
    }

    /// Beansprucht für den Vertoner die TL-Aufträge und Freitexte, die noch
    /// keiner bekommen hat (siehe [`crate::tablet::ansage::AnsageStore::beanspruche`]).
    ///
    /// Liest die Aufträge **direkt**, nicht über [`Self::announce_jobs_since`]:
    /// Dieser Abruf ist kein Ansage-Gerät und darf der Turnierleitung nicht
    /// melden, es höre jemand zu.
    pub fn ansage_quellen_beanspruchen(&self, now_ms: u64) -> crate::tablet::ansage::OffeneQuellen {
        let jobs: Vec<AnnounceJob> = self
            .announce_jobs
            .read()
            .unwrap()
            .iter()
            .filter(|j| j.created_at_ms + ANNOUNCE_JOB_TTL_MS > now_ms)
            .cloned()
            .collect();
        let freitexte = self.freetext.read().unwrap().clone();
        self.ansage.beanspruche(jobs, freitexte, now_ms)
    }

    /// Welches Spiel gerade auf welchem Feld steht — die Abspiel-Kontrolle
    /// der Ansage-Seiten. Direkt aus dem BTP-Stand (R2), ohne den teuren
    /// Bau der Feld-Übersicht: Eine Seite fragt alle 1,5 s.
    pub fn ansage_belegung(&self) -> Vec<relay_proto::AnsageBelegung> {
        let guard = self.snapshot.read().unwrap();
        let Some(snap) = guard.as_ref() else {
            return Vec::new();
        };
        snap.matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt)
            .filter_map(|m| {
                m.court_id.map(|court_id| relay_proto::AnsageBelegung {
                    court_id,
                    match_id: m.id,
                })
            })
            .collect()
    }

    /// Die Hallen zur Auswahl auf der Ansage-Seite — leer, solange das
    /// Turnier nur eine Halle hat (dann gibt es nichts zu wählen).
    pub fn ansage_hallen(&self) -> Vec<String> {
        let mehrere = self
            .snapshot
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|s| s.is_multi_hall());
        if !mehrere {
            return Vec::new();
        }
        let mut hallen = self.hall_names();
        hallen.sort();
        hallen.dedup();
        hallen
    }

    /// Hallen, in denen eine Ansage-Seite **und** ein klassisches
    /// Ansage-Gerät (diese App mit „Ansagen aktivieren" oder ein
    /// Windows-Ansage-Slave) zugleich zuhören — dort klänge jeder Aufruf
    /// doppelt. Die Oberfläche warnt; verhindert wird es bewusst nicht
    /// (Grundentscheidung „Doppelbetrieb").
    pub fn ansage_doppelbetrieb(&self, now_ms: u64) -> Vec<String> {
        let klassisch: Vec<String> = self
            .announce_listeners
            .read()
            .unwrap()
            .iter()
            .filter(|(_, seen)| **seen + ANNOUNCE_LISTENER_TTL_MS > now_ms)
            .map(|(hall, _)| hall.clone())
            .collect();
        self.ansage
            .seiten_hallen(now_ms)
            .into_iter()
            .filter(|seite| klassisch.iter().any(|k| relay_proto::halle_passt(seite, k)))
            .collect()
    }

    /// Der Spielzeiten-Speicher (Spec `spielzeiten-prognose`) — geteilt von
    /// Sync-Loop, Ergebnis-Pfaden und TL-Web.
    pub fn match_times_store(&self) -> &crate::tablet::match_times::MatchTimesStore {
        &self.match_times
    }

    /// Ablage-Datei der Spielzeiten-Messung setzen (beim App-Start).
    pub fn set_match_times_path(&self, path: std::path::PathBuf) {
        self.match_times.set_path(path);
    }

    /// Der Speicher der automatisch vorverteilten Hallen (Spec
    /// `hallen-vorverteilung`) — geteilt von Sync-Loop, TL-Web und Kaskade.
    pub fn auto_hall_store(&self) -> &crate::tablet::hall_assign::AutoHallStore {
        &self.auto_halls
    }

    /// Ablage-Datei der Auto-Hallen setzen (beim App-Start).
    pub fn set_auto_halls_path(&self, path: std::path::PathBuf) {
        self.auto_halls.set_path(path);
    }

    /// Zuletzt publizierte Startzeit-Prognosen merken (Match-ID → Unix-ms) —
    /// nur fürs Diagnose-Log: Beim echten Aufruf vergleicht der Sync-Loop
    /// Prognose und Wirklichkeit (Erfolgsmaß E12, ±10 min / 70 %).
    ///
    /// **Gemergt statt ersetzt** (Review 2026-08-16, F6): Die Relay-
    /// Größenleiter baut denselben Zustand mit kleineren Wartelisten —
    /// ein Ersetzen ließe nur die Matches der kleinsten Stufe übrig und
    /// die Prognose-Kontrolle bliebe für alle dahinter stumm. Aufgeräumt
    /// wird über [`Self::take_predicted_start`] (geloggt) und
    /// [`Self::retain_predicted_starts`] (aus dem Turnier verschwunden).
    pub(crate) fn merge_predicted_starts(&self, map: std::collections::HashMap<i64, u64>) {
        self.predicted_starts.write().unwrap().extend(map);
    }

    /// Meetingpoint-Prognose ersetzen (siehe Feld `mp_prognose`).
    pub(crate) fn set_mp_prognose(&self, stand_ms: u64, werte: MpPrognoseWerte) {
        *self.mp_prognose.write().unwrap() = (stand_ms, werte);
    }

    /// Prognose „Feld frei" einer gerufenen Partie für die Meetingpoint-
    /// Seite. Ein Stand, der älter als [`MP_PROGNOSE_MAX_ALTER_MS`] ist,
    /// zählt nicht: Steht der Sync-Loop (BTP weg, Übertragung gestoppt),
    /// soll die Seite keinen erstarrten Countdown zeigen.
    pub(crate) fn mp_prognose(&self, match_id: i64, now_ms: u64) -> Option<(u64, bool)> {
        let g = self.mp_prognose.read().unwrap();
        if now_ms.saturating_sub(g.0) > MP_PROGNOSE_MAX_ALTER_MS {
            return None;
        }
        g.1.get(&match_id).copied()
    }

    /// Zuletzt publizierte Prognose eines Matches — nur die Tests lesen
    /// hier; die Produktion konsumiert über [`Self::take_predicted_start`].
    #[cfg(test)]
    pub(crate) fn predicted_start_ms(&self, match_id: i64) -> Option<u64> {
        self.predicted_starts
            .read()
            .unwrap()
            .get(&match_id)
            .copied()
    }

    /// Prognose eines Matches herausnehmen (genau eine Log-Zeile je
    /// Aufruf — der Eintrag ist danach verbraucht).
    pub(crate) fn take_predicted_start(&self, match_id: i64) -> Option<u64> {
        self.predicted_starts.write().unwrap().remove(&match_id)
    }

    /// Prognosen von Matches vergessen, die nicht mehr warten (beendet,
    /// kampflos, aus dem Snapshot verschwunden) — sonst wüchse das
    /// Gedächtnis über das Turnier hinweg.
    pub(crate) fn retain_predicted_starts(&self, keep: &std::collections::HashSet<i64>) {
        self.predicted_starts
            .write()
            .unwrap()
            .retain(|id, _| keep.contains(id));
    }

    /// Endzeitpunkt eines Ergebnisses für die BTP-`Duration` (Spec
    /// `spielzeiten-prognose`, E3): der ursprüngliche Ende-Stempel, falls
    /// vorhanden (eine Korrektur rechnet nicht mit „jetzt"), sonst `now`.
    /// **Der** gemeinsame Weg aller Ergebnis-Pfade — Gegenstück zu
    /// [`Self::brutto_start_ms`] (Review 2026-08-16, F9).
    pub(crate) fn result_end_ms(&self, match_id: i64, now: u64) -> u64 {
        self.match_times
            .entry(match_id)
            .and_then(|e| e.finished_ms)
            .unwrap_or(now)
    }

    /// Median-Statistik der Spielzeiten — je Messwert-Generation genau
    /// einmal gerechnet (Review 2026-08-16, F8): Der TL-Zustand wird alle
    /// ~2 s je Gerät gebaut (Relay-Leiter: mehrfach je Push); ohne Cache
    /// klonte und sortierte jeder Aufruf die komplette Zeiten-Map, obwohl
    /// sich Messwerte nur beim Stempeln ändern.
    pub(crate) fn cached_time_stats(&self) -> std::sync::Arc<crate::tablet::predict::TimeStats> {
        let generation = self.match_times.generation();
        let mut cache = self.time_stats_cache.lock().unwrap();
        if let Some((g, stats)) = cache.as_ref() {
            if *g == generation {
                return stats.clone();
            }
        }
        let stats = std::sync::Arc::new(crate::tablet::predict::time_stats(
            &self.match_times.entries(),
        ));
        *cache = Some((generation, stats.clone()));
        stats
    }

    /// Check-In-Klassenstand fürs „Anfangszeiten"-Panel ablegen (Lese-Takt)
    /// bzw. räumen (`None`, wenn der Check-In aus ist oder badhub ablehnt).
    /// Stempelt den Abrufzeitpunkt für die Stale-Marke.
    pub fn set_checkin_classes(
        &self,
        classes: Option<Vec<crate::badhub::checkin_state::CheckinClass>>,
    ) {
        if classes.is_none() && self.checkin_classes.read().unwrap().is_none() {
            // Nichts zu räumen — kein Write-Lock im 5-Sekunden-Takt, nur
            // weil der Check-In gar nicht eingerichtet ist (Review
            // 17.08.2026).
            return;
        }
        *self.checkin_classes.write().unwrap() = classes.map(|c| (std::time::Instant::now(), c));
    }

    /// Der abgelegte Check-In-Klassenstand samt Abrufzeitpunkt — `None`,
    /// solange keiner da ist.
    pub fn checkin_classes(
        &self,
    ) -> Option<(
        std::time::Instant,
        Vec<crate::badhub::checkin_state::CheckinClass>,
    )> {
        self.checkin_classes.read().unwrap().clone()
    }

    /// Bruttostart eines Matches für die BTP-`Duration` (Spec
    /// `spielzeiten-prognose`, E1): der persistierte Erst-Stempel, mit
    /// `on_court_since` (RAM) als Zubringer-Fallback, solange der Sync-Poll
    /// noch nicht gestempelt hat. **Der** gemeinsame Weg aller
    /// Ergebnis-Pfade — vier verschiedene Schreibweisen derselben Kaskade
    /// wären der sichere Weg, eine davon zu vergessen.
    pub(crate) fn brutto_start_ms(&self, match_id: i64, court_id: Option<i64>) -> Option<u64> {
        self.match_times
            .first_assigned_ms(match_id)
            .or_else(|| court_id.and_then(|cid| self.on_court_since_ms(cid, match_id)))
    }

    /// [`Self::brutto_start_ms`] plus Erster-Punkt-Stempel in EINEM
    /// Store-Zugriff — für den TL-State-Bau, der beide je belegtem Feld
    /// alle ~2 s liest (Review 2026-08-17). Die Fallback-Kaskade des
    /// Bruttostarts lebt damit weiterhin nur HIER, nicht in tl.rs
    /// nachbuchstabiert.
    pub(crate) fn court_time_stamps(
        &self,
        match_id: i64,
        court_id: Option<i64>,
    ) -> (Option<u64>, Option<u64>) {
        let (assigned, first_point) = self.match_times.stamps(match_id);
        let start =
            assigned.or_else(|| court_id.and_then(|cid| self.on_court_since_ms(cid, match_id)));
        (start, first_point)
    }

    /// Die Schiedsrichter-Besetzung, die beim Ruf aufs Feld **mit nach BTP**
    /// geschrieben werden soll (ADR 0021): `(Official1ID, Official2ID)`,
    /// `0` = kein Dienst.
    ///
    /// `None` heißt „gar nicht anfassen": ohne Schiedsrichter-Betrieb und
    /// bei einem Spiel, das in BTS Light nie eingeteilt wurde, bleibt der
    /// Request exakt wie im Bestand.
    ///
    /// Hier — und **nur** hier — schlägt die lokale Absicht den BTP-Stand:
    /// Wer von Hand umteilt oder eine Zuweisung löst, will genau das nach
    /// BTP schreiben; sonst ließe sich eine einmal geschriebene Besetzung nie
    /// wieder ändern. Die **Anzeige** folgt weiter der Spec-Regel „BTP
    /// gewinnt" (`OfficialsStore::effective`) — bestätigt ist erst, was der
    /// nächste Snapshot zeigt. Ein Dienst, den BTS Light nie angefasst hat,
    /// wird unverändert mitgeschrieben statt gelöscht.
    pub fn officials_for_write(&self, m: &BtpMatch) -> Option<(i64, i64)> {
        if !self.officials.enabled() {
            return None;
        }
        let lokal = self.officials.assignment(m.id);
        if lokal.sr.is_none() && lokal.ar.is_none() {
            return None;
        }
        // Dieselbe Sicht „Hand vor BTP" wie die Reservierung (ADR 0078) —
        // die Regel steht nur in `OfficialsStore::fuer_schreiben`.
        let w = self
            .officials
            .fuer_schreiben(m.id, m.official1_id, m.official2_id);
        Some((w.sr.unwrap_or(0), w.ar.unwrap_or(0)))
    }

    /// Die Besetzung, die ein **Feld-Write** (Ruf aufs Feld oder Freigeben)
    /// mitträgt — nie „weglassen".
    ///
    /// BTP setzt `Official1ID`/`Official2ID` bei jedem Match-Write auf den
    /// Wert im Knoten, ein fehlendes Element heißt 0 (Messung 09.11.2026,
    /// `docs/btp_protocol.md`). „Weglassen" ist also kein „nicht anfassen",
    /// sondern Löschen: Eine von BTP schon bestätigte Besetzung (lokal steht
    /// dann nichts mehr) verschwand beim Ruf aufs Feld, und die
    /// Feld-Rotation besetzte das Feld neu — mit wem gerade oben auf der
    /// Liste stand (Feldbefund 14.11.2026). Deshalb: mit
    /// Schiedsrichter-Betrieb die Sicht „Hand vor BTP"
    /// ([`officials_for_write`](Self::officials_for_write), sonst BTP), ohne
    /// ihn der BTP-Wert unverändert — dann bleibt eine Einteilung, die die
    /// Turnierleitung in BTP selbst pflegt, ebenfalls stehen.
    pub fn officials_fuer_feld_write(&self, m: &BtpMatch) -> (i64, i64) {
        self.officials_for_write(m).unwrap_or((
            m.official1_id.filter(|v| *v > 0).unwrap_or(0),
            m.official2_id.filter(|v| *v > 0).unwrap_or(0),
        ))
    }

    /// Die wirksamen Official-IDs eines Spiels (0 = keiner) — für die
    /// Bedienung, die eine Person eindeutig treffen muss.
    pub fn court_official_ids(&self, m: Option<&BtpMatch>) -> (i64, i64) {
        if !self.officials.enabled() {
            return (0, 0);
        }
        let Some(m) = m else { return (0, 0) };
        let w = self
            .officials
            .effective(m.id, m.official1_id, m.official2_id);
        (w.sr.unwrap_or(0), w.ar.unwrap_or(0))
    }

    /// Nur die Namen von SR und AR eines Spiels — die Form, die ins
    /// [`MatchBrief`](relay_proto::MatchBrief) ans Tablet geht (LAN wie
    /// Cloud, ferne Halle eingeschlossen). Holt sich den Snapshot selbst,
    /// weil die Push-Pfade keinen zur Hand haben.
    pub fn match_officials(&self, m: &BtpMatch) -> (Vec<String>, Vec<String>) {
        let Some(snap) = self.snapshot_clone() else {
            return (Vec::new(), Vec::new());
        };
        let (sr, ar, _) = self.court_officials(Some(m), &snap);
        (sr, ar)
    }

    /// Namen von SR und AR eines Spiels plus Konflikt-Kategorie — die Form,
    /// die Feldübersicht, TL-State und Tablet gleichermaßen anzeigen.
    ///
    /// Ohne SR-Betrieb (`officials.enabled` aus) ist alles leer: Ein Turnier,
    /// das ohne Schiedsrichter spielt, soll auch dann keinen sehen, wenn in
    /// BTP zufällig einer am Spiel steht (Spec Nr. 1).
    pub fn court_officials(
        &self,
        m: Option<&BtpMatch>,
        snap: &BtpSnapshot,
    ) -> (Vec<String>, Vec<String>, Option<String>) {
        self.officials_anzeige(m, snap, false)
    }

    /// Wie [`court_officials`](Self::court_officials), aber für **wartende**
    /// Zeilen (Warteliste, offene Paarungen) in der Sicht „Hand vor BTP"
    /// (`fuer_schreiben`, ADR 0080): Eine Umteilung ist sofort sichtbar,
    /// auch bevor BTP sie spiegelt. Laufende Felder bleiben bei `effective`
    /// (R2).
    pub fn wartende_officials(
        &self,
        m: &BtpMatch,
        snap: &BtpSnapshot,
    ) -> (Vec<String>, Vec<String>, Option<String>) {
        self.officials_anzeige(Some(m), snap, true)
    }

    /// IDs zu [`wartende_officials`](Self::wartende_officials) (0 = keiner).
    pub fn wartende_official_ids(&self, m: &BtpMatch) -> (i64, i64) {
        if !self.officials.enabled() {
            return (0, 0);
        }
        let w = self
            .officials
            .fuer_schreiben(m.id, m.official1_id, m.official2_id);
        (
            w.sr.filter(|v| *v > 0).unwrap_or(0),
            w.ar.filter(|v| *v > 0).unwrap_or(0),
        )
    }

    fn officials_anzeige(
        &self,
        m: Option<&BtpMatch>,
        snap: &BtpSnapshot,
        hand_vor_btp: bool,
    ) -> (Vec<String>, Vec<String>, Option<String>) {
        let leer = (Vec::new(), Vec::new(), None);
        if !self.officials.enabled() {
            return leer;
        }
        let Some(m) = m else { return leer };
        let wirksam = if hand_vor_btp {
            let w = self
                .officials
                .fuer_schreiben(m.id, m.official1_id, m.official2_id);
            // `Some(0)` = ausdrücklich keiner.
            crate::tablet::officials::MatchOfficials {
                sr: w.sr.filter(|v| *v > 0),
                ar: w.ar.filter(|v| *v > 0),
            }
        } else {
            self.officials
                .effective(m.id, m.official1_id, m.official2_id)
        };
        let name = |id: Option<i64>| -> Vec<String> {
            id.and_then(|id| snap.official(id))
                .map(|o| vec![o.display_name()])
                .unwrap_or_default()
        };
        // Konflikt-Warnung: Der Grund bleibt hier, nach außen geht nur die
        // Kategorie. Beide Dienste werden geprüft, der erste Treffer zählt.
        let spieler: Vec<crate::btp::model::BtpPlayer> =
            m.team1.iter().chain(m.team2.iter()).cloned().collect();
        let konflikt = [wirksam.sr, wirksam.ar]
            .into_iter()
            .flatten()
            .find_map(|id| {
                crate::tablet::officials::official_conflict(&self.officials.extra(id), &spieler)
            })
            .map(|k| k.label().to_string());
        // Dazu „SR: nur AR"/„AR: nur SR" (ADR 0079) — Kachel, TL-Feld,
        // Übersicht und Warteliste lesen alle hier.
        let mut teile: Vec<String> = konflikt.into_iter().collect();
        teile.extend(self.officials.rollen_warnung(wirksam.sr, wirksam.ar));
        let warn = (!teile.is_empty()).then(|| teile.join(" · "));
        (name(wirksam.sr), name(wirksam.ar), warn)
    }

    /// Reiht einen fehlgeschlagenen BTP-Ergebnis-Write in die
    /// Nachschub-Queue ein (Cluster A5). Existiert für das Match schon ein
    /// Eintrag, ersetzt der neuere Stand den alten — der Bezugszeitpunkt
    /// des ERSTEN Fehlschlags bleibt (er steuert das Spieler-Checkout-
    /// Fenster und die Höchst-Lebensdauer).
    pub fn queue_btp_retry(&self, update: crate::btp::proto::MatchUpdate, now: u64) {
        {
            let mut q = self.btp_retry.write().unwrap();
            if let Some(e) = q
                .iter_mut()
                .find(|e| e.update.btp_match_id == update.btp_match_id)
            {
                e.update = update;
            } else {
                if q.len() >= BTP_RETRY_CAP {
                    // Ältesten opfern — die Queue darf nie unbegrenzt wachsen.
                    // Das ist ein ECHTER Ergebnisverlust und muss laut sein:
                    // Seit v0.9.254 quittiert der Host ein eingereihtes
                    // Ergebnis gegenüber dem Tablet, das es daraufhin
                    // loslässt. Verschwindet es hier still, weiß niemand
                    // davon. Bei 200 Plätzen und 148 Ergebnissen am stärksten
                    // Turniertag heißt diese Zeile: BTP war sehr lange weg.
                    let verloren = q.remove(0);
                    tracing::error!(
                        "Nachschub-Queue voll ({BTP_RETRY_CAP}) — Ergebnis für Match {}                          geht verloren und muss von Hand in BTP nachgetragen werden",
                        verloren.update.btp_match_id
                    );
                }
                q.push(PendingBtpWrite {
                    update,
                    enqueued_ms: now,
                });
            }
        } // Write-Lock hier freigeben — die Platten-I/O läuft NIE unter dem
          // Daten-Lock (ADR 0018, Entscheidung 4; Vorbild `persist_scores`).
        self.persist_btp_retry();
    }

    /// Entfernt den Queue-Eintrag eines Matches — nach erfolgreichem Write
    /// (egal ob durch Nachschub oder den regulären Weg gelungen).
    pub fn clear_btp_retry(&self, match_id: i64) {
        self.btp_retry
            .write()
            .unwrap()
            .retain(|e| e.update.btp_match_id != match_id);
        // Verkleinerte Queue synchron auf Platte spiegeln (der Write-Lock der
        // Zeile oben ist mit dem Statement schon wieder freigegeben).
        self.persist_btp_retry();
    }

    /// Pfad der persistenten Nachschub-Queue setzen (beim Start). Aktiviert
    /// die Persistenz; ohne Pfad sind `persist`/`load` No-ops (Tests).
    pub fn set_btp_retry_path(&self, path: PathBuf) {
        let _ = self.btp_retry_path.set(path);
    }

    /// Die aktuelle Nachschub-Queue synchron + atomar nach `btp-retry.json`
    /// schreiben (best effort: ein Schreibfehler darf die Ergebnisannahme NIE
    /// blockieren — wie `persist_scores`). No-op ohne Pfad oder ohne Turnier.
    fn persist_btp_retry(&self) {
        let Some(path) = self.btp_retry_path.get().cloned() else {
            return; // kein Pfad → Persistenz aus
        };
        // Schreiber serialisieren (Vorbild `scores_persist_lock`): sonst
        // könnten zwei gleichzeitige Ergebnis-Writes Temp- oder Zieldatei
        // gegenseitig zerlegen.
        let _guard = self.btp_retry_persist_lock.lock().unwrap();
        let tournament = self.btp_retry_tournament.read().unwrap().clone();
        if tournament.is_empty() {
            // Ohne Turnier-Guard nicht schreiben — die Datei ließe sich beim
            // Laden keinem Turnier zuordnen (und würde verworfen).
            return;
        }
        // Queue unter kurzem `read()` klonen, Read-Guard sofort fallenlassen —
        // die anschließende Datei-I/O hält KEIN Daten-Lock.
        let entries: Vec<PersistedBtpEntry> = {
            let q = self.btp_retry.read().unwrap();
            q.iter().map(PersistedBtpEntry::from).collect()
        };
        let data = PersistedBtpQueue {
            tournament,
            entries,
        };
        if let Ok(json) = serde_json::to_string(&data) {
            // Atomar: erst Temp-Datei, dann umbenennen — nie eine halb
            // geschriebene btp-retry.json (kein `fsync` → Durabilität nur
            // gegen App-Neustart, nicht Stromausfall; bewusst, ADR 0018).
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Die persistierte Nachschub-Queue beim ersten Snapshot laden (Turnier-
    /// Guard verfügbar). Fehlende/korrupte Datei → leere Queue, kein Panic.
    /// **Merge statt Replace**: nur match_ids laden, die noch nicht in der
    /// Queue stehen — frisch (nach Start) Eingereihtes gewinnt. **Keine**
    /// erneute Match-Validierung (R5): die Einträge waren vor dem Neustart
    /// validiert; Turnier-Guard + `prepare_btp_retry`-Drop-Regeln (Sieger da,
    /// zu alt, Feld neu belegt) fangen Veraltetes beim Flush ab.
    fn load_btp_retry(&self) {
        let Some(path) = self.btp_retry_path.get() else {
            return; // kein Pfad → nichts zu laden
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return; // keine Datei (erster Start) → leere Queue
        };
        let Ok(data) = serde_json::from_str::<PersistedBtpQueue>(&text) else {
            tracing::warn!("btp-retry.json unlesbar – ignoriere");
            return;
        };
        let current = self.btp_retry_tournament.read().unwrap().clone();
        if data.tournament != current {
            // Fremdes Turnier: verwerfen — ein Replay schriebe sonst in ein
            // gleichnamiges Match eines ANDEREN Turniers (match_id-Kollision).
            tracing::warn!("btp-retry.json gehört zu einem anderen Turnier – verworfen");
            return;
        }
        let mut q = self.btp_retry.write().unwrap();
        for entry in data.entries {
            let mid = entry.update.btp_match_id;
            if q.iter().any(|e| e.update.btp_match_id == mid) {
                continue; // frisch Eingereihtes gewinnt (Merge, nicht Replace)
            }
            if q.len() >= BTP_RETRY_CAP {
                break; // Kapazitäts-Deckel — geladene Reste verwerfen
            }
            q.push(entry.into());
        }
    }

    /// Kopie der aktuellen Nachschub-Queue (für den Flush im Sync-Loop).
    pub fn btp_retries(&self) -> Vec<PendingBtpWrite> {
        self.btp_retry.read().unwrap().clone()
    }

    /// Steht das Match noch in der Nachschub-Queue? Der Flush prüft das
    /// unmittelbar vor jedem Write erneut — ein zwischenzeitlich
    /// erfolgreicher Direkt-Write (Tablet-Retry) hat den Eintrag dann
    /// bereits geräumt und der Nachschub entfällt.
    pub fn btp_retry_pending(&self, match_id: i64) -> bool {
        self.btp_retry
            .read()
            .unwrap()
            .iter()
            .any(|e| e.update.btp_match_id == match_id)
    }

    /// Vermerkt einen ERFOLGREICHEN Direkt-Write (process_result /
    /// Turnierleitungs-Walkover) für die Race-Erkennung des Nachschubs.
    pub fn note_direct_btp_write(&self, update: crate::btp::proto::MatchUpdate, now: u64) {
        self.last_direct_btp_write
            .write()
            .unwrap()
            .insert(update.btp_match_id, (update, now));
    }

    /// Gab es seit `since_ms` einen erfolgreichen Direkt-Write für das
    /// Match? Liefert dessen Stand — der Flush schreibt ihn dann erneut,
    /// falls sein eigener (älterer) Write die Korrektur überholt hat.
    pub fn direct_btp_write_since(
        &self,
        match_id: i64,
        since_ms: u64,
    ) -> Option<crate::btp::proto::MatchUpdate> {
        self.last_direct_btp_write
            .read()
            .unwrap()
            .get(&match_id)
            .filter(|(_, ts)| *ts >= since_ms)
            .map(|(u, _)| u.clone())
    }

    /// Merkt den Zähltafelbediener (Verlierer-Team-Namen) für ein Feld.
    /// Vom Sync-Loop beim Spielende auf dem Feld gesetzt.
    pub fn set_scorekeeper(&self, court_id: i64, loser_names: Vec<String>) {
        self.scorekeeper_by_court
            .write()
            .unwrap()
            .insert(court_id, loser_names);
    }

    // ── Zähltafelbediener-Warteschlange (ADR 0007, Phase 1) ────────────────

    /// Reiht den Verlierer eines regulär beendeten Spiels in die globale
    /// FIFO-Warteschlange ein (Tilos Modell). Idempotent je `match_id`
    /// (Dedup über `enqueued_finishes`), damit ein Spielende nicht mehrfach
    /// zählt. Leere Namen werden ignoriert.
    pub fn enqueue_scorekeeper(
        &self,
        match_id: i64,
        names: Vec<String>,
        from_court_id: i64,
        now_ms: u64,
    ) {
        if names.is_empty() {
            return;
        }
        {
            let mut done = self.enqueued_finishes.write().unwrap();
            if !done.insert(match_id) {
                return; // schon eingereiht
            }
        }
        self.scorekeeper_queue
            .write()
            .unwrap()
            .push(ScorekeeperEntry {
                key: format!("m{match_id}-{now_ms}"),
                names,
                from_court_id,
                enqueued_ms: now_ms,
            });
    }

    /// Manuell einen Wartenden hinzufügen (nicht aus einem Spielende).
    pub fn add_scorekeeper_manual(&self, names: Vec<String>, now_ms: u64) {
        let names: Vec<String> = names
            .into_iter()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        if names.is_empty() {
            return;
        }
        let mut q = self.scorekeeper_queue.write().unwrap();
        let key = format!("x{}-{}", now_ms, q.len());
        q.push(ScorekeeperEntry {
            key,
            names,
            from_court_id: 0,
            enqueued_ms: now_ms,
        });
    }

    /// Aktuelle Warteschlange (FIFO-Reihenfolge) für die Anzeige.
    pub fn scorekeeper_queue(&self) -> Vec<ScorekeeperEntry> {
        self.scorekeeper_queue.read().unwrap().clone()
    }

    /// Einen Wartenden aus der Schlange entfernen (per Schlüssel).
    pub fn remove_scorekeeper(&self, key: &str) {
        self.scorekeeper_queue
            .write()
            .unwrap()
            .retain(|e| e.key != key);
    }

    /// Einen Wartenden an den Anfang der Schlange ziehen (als Nächsten dran).
    pub fn advance_scorekeeper(&self, key: &str) {
        let mut q = self.scorekeeper_queue.write().unwrap();
        if let Some(pos) = q.iter().position(|e| e.key == key) {
            let e = q.remove(pos);
            q.insert(0, e);
        }
    }

    /// Weist dem Feld beim Aufruf einen Zähltafelbediener aus der Warteschlange
    /// zu (ADR 0007, Scheibe 2): bevorzugt jemanden, der zuletzt AUF DIESEM Feld
    /// gespielt hat (`from_court_id`), sonst den ältesten Wartenden. Idempotent
    /// je (Feld, Match): steht schon ein Bediener für genau dieses Spiel, passiert
    /// nichts. Ist die Schlange leer, bleibt das Feld ohne Bediener.
    /// Felder, auf denen die Bediener-Vergabe abgeschaltet ist (Spec
    /// `schiedsrichter-management` Nr. 6 — dort bedient der Schiedsrichter
    /// selbst), bleiben außen vor und verbrauchen **keinen** Eintrag aus der
    /// Warteschlange. Ohne Eintrag gilt „aktiv", das Bestandsverhalten.
    ///
    /// Der Schalter greift **nur bei eingeschaltetem Schiedsrichter-Betrieb**:
    /// Seine einzige Bedienstelle liegt in der Schiedsrichter-Oberfläche, und
    /// die ist ohne das Feature nicht erreichbar. Ohne diese Bedingung bliebe
    /// ein einmal ausgenommenes Feld nach dem Abschalten für immer ohne
    /// Bediener, ohne dass es irgendwo zurückzunehmen wäre.
    pub fn assign_scorekeeper_for_court(&self, court_id: i64, match_id: i64) {
        if self.feld_ohne_bediener(court_id) {
            return;
        }
        {
            let assigned = self.assigned_scorekeeper.read().unwrap();
            if assigned.get(&court_id).map(|(m, _)| *m) == Some(match_id) {
                return; // schon zugewiesen für dieses Spiel
            }
        }
        {
            // Für dieses Spiel wurde schon vergeben — auch wenn niemand
            // wartete. Ein zweiter Versuch würde den Namen am Feld mitten im
            // laufenden Spiel austauschen.
            let done = self.scorekeeper_assign_done.read().unwrap();
            if done.get(&court_id) == Some(&match_id) {
                return;
            }
        }
        let mut q = self.scorekeeper_queue.write().unwrap();
        // Bevorzugt „eigenes Feld", sonst der Älteste (Index 0, FIFO).
        let pos = q
            .iter()
            .position(|e| e.from_court_id == court_id)
            .or(if q.is_empty() { None } else { Some(0) });
        if let Some(pos) = pos {
            let e = q.remove(pos);
            self.assigned_scorekeeper
                .write()
                .unwrap()
                .insert(court_id, (match_id, e.names));
        }
        // Vergeben ist vergeben — auch die leere Vergabe zählt.
        self.scorekeeper_assign_done
            .write()
            .unwrap()
            .insert(court_id, match_id);
    }

    /// Soll auf diesem Feld niemand das Tablet bedienen (Schalter
    /// „Bediener" je Feld in der Schiedsrichter-Oberfläche)? Gilt wie der
    /// Schalter selbst nur bei eingeschaltetem Schiedsrichter-Betrieb.
    ///
    /// Dann gibt es dort auch **keinen** Bediener zu nennen oder anzusagen —
    /// weder den pro-Feld-Hinweis (Verlierer des Vorspiels) noch eine
    /// Zuweisung, die noch von vor dem Umschalten stammt. Vorher prüfte nur
    /// die Vergabe den Schalter, der Hinweis rutschte in jede Ansage
    /// („Tabletbedienung: …", Schiri-Feedback 08.11.2026).
    pub fn feld_ohne_bediener(&self, court_id: i64) -> bool {
        self.officials.enabled() && !self.officials.court_switches(court_id).operator
    }

    /// Anzuzeigender Zähltafelbediener eines Felds für Tablet/ferne Halle:
    /// zugewiesener Bediener (Verwaltung aktiv) mit Flag `true`, sonst der
    /// pro-Feld-Hinweis mit `false`. Nur bei `true` wird er angesagt.
    /// Leer auf einem Feld ohne Bediener (`feld_ohne_bediener`).
    pub fn scorekeeper_display(&self, court_id: i64) -> (Vec<String>, bool) {
        if self.feld_ohne_bediener(court_id) {
            return (Vec::new(), false);
        }
        if let Some(names) = self.assigned_scorekeeper(court_id) {
            (names, true)
        } else {
            (self.scorekeeper(court_id), false)
        }
    }

    /// Einen Nachruf an die Zähltafelbedienung eines Felds verbuchen und
    /// die Stufe zurückgeben (1, 2, dann dauerhaft 3).
    ///
    /// Gedeckelt wie der Vorbereitungs-Nachruf: Über „Dritter und letzter
    /// Aufruf" hinaus gibt es kein Sprachbild — und anders als beim
    /// Spieler-Aufruf auch keinen Grund, weiterzuzählen.
    pub fn note_scorekeeper_call(&self, court_id: i64, match_id: i64) -> u8 {
        let mut g = self.scorekeeper_call_stages.write().unwrap();
        let entry = g.entry(court_id).or_insert((match_id, 0));
        // Anderes Spiel auf dem Feld: von vorn. Sonst erbte die neue
        // Paarung die Nachrufe ihres Vorgängers.
        if entry.0 != match_id {
            *entry = (match_id, 0);
        }
        entry.1 = (entry.1 + 1).min(3);
        entry.1
    }

    /// Wie oft die Bedienung dieses Felds für dieses Spiel schon nachgerufen
    /// wurde (0 = noch nie). Nur für Tests und die Ansage-Stufe — der Wert
    /// verlässt den Host nicht.
    pub fn scorekeeper_calls_made(&self, court_id: i64, match_id: i64) -> u8 {
        self.scorekeeper_call_stages
            .read()
            .unwrap()
            .get(&court_id)
            .filter(|(id, _)| *id == match_id)
            .map(|(_, stage)| *stage)
            .unwrap_or(0)
    }

    /// Zugewiesener Zähltafelbediener eines Felds (Namen), falls vorhanden.
    pub fn assigned_scorekeeper(&self, court_id: i64) -> Option<Vec<String>> {
        self.assigned_scorekeeper
            .read()
            .unwrap()
            .get(&court_id)
            .map(|(_, names)| names.clone())
    }

    /// Räumt Bediener-Zuweisungen für Felder, die nicht mehr mit demselben
    /// Match belegt sind (Feld frei / Spiel gewechselt / beendet). `active` =
    /// CourtID → aktuell dort laufende Match-ID.
    pub fn retain_scorekeeper_assignments(&self, active: &HashMap<i64, i64>) {
        self.assigned_scorekeeper
            .write()
            .unwrap()
            .retain(|court_id, (match_id, _)| active.get(court_id) == Some(match_id));
        // Der „schon vergeben"-Merker folgt derselben Regel: Räumt das Feld
        // sein Spiel, ist die nächste Belegung ein neuer Aufruf und darf
        // wieder aus der Warteschlange ziehen.
        self.scorekeeper_assign_done
            .write()
            .unwrap()
            .retain(|court_id, match_id| active.get(court_id) == Some(match_id));
    }

    /// Alle Bediener-Zuweisungen löschen. Wird gerufen, sobald die Verwaltung
    /// aus ist, damit keine veraltete Zuweisung in der Anzeige hängen bleibt.
    pub fn clear_scorekeeper_assignments(&self) {
        self.assigned_scorekeeper.write().unwrap().clear();
        // Mit den Zuweisungen geht auch der Merker: Wird die Verwaltung
        // wieder eingeschaltet, sollen die laufenden Felder erneut bedacht
        // werden.
        self.scorekeeper_assign_done.write().unwrap().clear();
    }

    /// Gesperrte Felder beim Start aus der Config übernehmen.
    pub fn set_locked_courts(&self, ids: impl IntoIterator<Item = i64>) {
        *self.locked_courts.write().unwrap() = ids.into_iter().collect();
    }

    /// Feld sperren (`true`) oder entsperren (`false`).
    /// Bindet die Sperrliste an ein Turnier und verwirft sie beim Wechsel
    /// (ADR 0044). Ein **leerer** Name ändert nichts — den liefert der
    /// Snapshot, bevor BTP den Turniernamen kennt, und er darf keine
    /// gültigen Sperren wegwerfen.
    ///
    /// Die Config wird hier bewusst NICHT angefasst: Sie kann kurzzeitig eine
    /// Sperre des Vortags tragen. Sie wird beim Start in den Laufzeit-Zustand
    /// geladen und hier beim ersten Snapshot des neuen Turniers verworfen —
    /// und ohne Snapshot vergibt die Automatik ohnehin nichts. Der nächste
    /// Sperr-Vorgang bereinigt auch die Datei.
    pub fn bind_locked_courts(&self, tournament: &str) {
        let neu = tournament.trim();
        if neu.is_empty() {
            return;
        }
        let mut gemerkt = self.locked_courts_tournament.write().unwrap();
        if gemerkt.as_str() == neu {
            return;
        }
        if !gemerkt.is_empty() {
            let mut set = self.locked_courts.write().unwrap();
            if !set.is_empty() {
                tracing::info!(
                    "Turnierwechsel ({} → {}): {} gesperrte Felder verworfen (ADR 0044)",
                    gemerkt,
                    neu,
                    set.len()
                );
                set.clear();
            }
        }
        *gemerkt = neu.to_string();
    }

    /// Turnier, an das die Sperrliste gebunden ist (leer = noch keins).
    pub fn locked_courts_tournament(&self) -> String {
        self.locked_courts_tournament.read().unwrap().clone()
    }

    /// Sperren eines badhub-Turniers aus dem Kern (Kern 0.27.0, `feld_gesperrt`):
    /// ersetzt die Laufzeit-Sperrliste, aus der Feldansicht, TL-Plan und
    /// Auto-Vergabe lesen, samt Hinweis je Feld. Nur Quelle badhub; die Config
    /// bleibt unberührt (das Protokoll des Kerns ist die Ablage).
    pub fn set_kern_sperren(&self, sperren: Vec<(i64, String)>) {
        *self.locked_courts.write().unwrap() = sperren.iter().map(|(c, _)| *c).collect();
        *self.sperr_hinweise.write().unwrap() = sperren.into_iter().collect();
    }

    /// Hinweis zur Sperre eines Felds (nur badhub-Turniere).
    pub fn sperr_hinweis(&self, court_id: i64) -> Option<String> {
        self.sperr_hinweise.read().unwrap().get(&court_id).cloned()
    }

    pub fn set_court_locked(&self, court_id: i64, locked: bool) {
        let mut set = self.locked_courts.write().unwrap();
        if locked {
            set.insert(court_id);
        } else {
            set.remove(&court_id);
        }
    }

    /// Aktuelle Sperrliste (für Persistenz + Auto-Vergabe).
    pub fn locked_courts(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self.locked_courts.read().unwrap().iter().copied().collect();
        v.sort_unstable();
        v
    }

    /// Ist das Feld gesperrt?
    pub fn is_court_locked(&self, court_id: i64) -> bool {
        self.locked_courts.read().unwrap().contains(&court_id)
    }

    /// Gleicht je Poll ab, seit wann das aktuelle Spiel auf dem Feld steht
    /// (= 1. Aufruf). `oncourt` bildet CourtID → aktuelle Match-ID. Ein neues
    /// oder gewechseltes Spiel wird mit `now` gestempelt; verlässt ein Spiel
    /// das Feld, fällt sein Eintrag weg. Idempotent – mehrfacher Aufruf mit
    /// gleichem Stand ändert die Zeitstempel nicht.
    ///
    /// **Erster Lauf nach dem Prozessstart:** Spiele, die schon auf dem Feld
    /// stehen, bekommen den persistierten Bruttostart aus `match-times.json`
    /// statt „jetzt" — so läuft die Aufruf-Uhr nach einem Update oder
    /// Neustart weiter, statt bei null zu beginnen. Fehlt der Stempel
    /// (Spiel wurde vor dem Start der App in BTP aufgerufen), bleibt es bei
    /// „jetzt".
    pub fn reconcile_on_court(&self, oncourt: &HashMap<i64, i64>, now: u64) {
        // Der Seed zählt erst, wenn der Store ans Turnier gebunden ist
        // (Review 06.09.2026): Vorher ist er leer — etwa solange eine
        // unlesbare `match-times.json` noch Ladeversuche bekommt — und der
        // einmalige erste Lauf wäre folgenlos verbraucht. Ungebunden bleibt
        // das Flag stehen, der Seed wartet auf den nächsten Poll.
        let store_gebunden = !self.match_times.tournament().is_empty();
        let erster_lauf = store_gebunden && !self.on_court_seeded.swap(true, Ordering::SeqCst);
        // Stempel VOR dem Schreib-Lock holen — der Store hat sein eigenes
        // Lock, und verschachtelte Locks sind hier unnötig.
        let seed = |mid: i64| {
            if erster_lauf {
                self.match_times.first_assigned_ms(mid)
            } else {
                None
            }
        };
        let neu: Vec<(i64, i64, u64)> = oncourt
            .iter()
            .map(|(&court_id, &mid)| (court_id, mid, seed(mid).unwrap_or(now)))
            .collect();
        let mut map = self.on_court_since.write().unwrap();
        // Felder vergessen, auf denen jetzt kein bzw. ein anderes Spiel steht.
        map.retain(|court_id, (mid, _)| oncourt.get(court_id) == Some(mid));
        // Neu hinzugekommene Spiele stempeln (gewechselte sind oben rausgeflogen).
        for (court_id, mid, ts) in neu {
            map.entry(court_id).or_insert((mid, ts));
        }
        // Die Aufrufe gehören zur Standzeit: Verlässt ein Spiel das Feld,
        // müssen auch seine Aufrufe vergessen werden. Sonst zeigte dasselbe
        // Spiel nach einer erneuten Zuweisung sofort „3. Aufruf erfolgt" —
        // und der Aufruf-Knopf verschwände dauerhaft.
        self.call_stages
            .write()
            .unwrap()
            .retain(|court_id, (mid, _, _)| oncourt.get(court_id) == Some(mid));
    }

    /// Zeitpunkt (Unix-ms) des 1. Aufrufs für ein Feld, sofern dort das
    /// angegebene Match steht.
    pub(crate) fn on_court_since_ms(&self, court_id: i64, match_id: i64) -> Option<u64> {
        self.on_court_since
            .read()
            .unwrap()
            .get(&court_id)
            .filter(|(mid, _)| *mid == match_id)
            .map(|(_, ts)| *ts)
    }

    /// Voraussichtlicher Zähltafelbediener eines Felds (leer, wenn keiner).
    pub fn scorekeeper(&self, court_id: i64) -> Vec<String> {
        self.scorekeeper_by_court
            .read()
            .unwrap()
            .get(&court_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Kopie des aktuellen BTP-Snapshots (oder `None`, falls noch keiner
    /// geladen ist) – für Commands, die den Stand frisch auswerten.
    pub fn snapshot_clone(&self) -> Option<BtpSnapshot> {
        self.snapshot.read().unwrap().clone()
    }

    /// Turniername des aktuellen Snapshots (leer, falls noch keiner geladen
    /// ist) – für die Leerlauf-Anzeige des Court-Monitors.
    pub fn tournament_name(&self) -> String {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| s.tournament_name.clone())
            .unwrap_or_default()
    }

    /// Alle Court-Namen des Turniers (BTP-Reihenfolge) – nur für Tests und
    /// Anzeigen, die keine Identität brauchen. Adressen/QR-Codes nutzen
    /// [`TabletState::courts`].
    pub fn court_names(&self) -> Vec<String> {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| s.court_infos.iter().map(|c| c.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Alle Felder des Turniers mit Identität (CourtID) und Anzeigenamen –
    /// Grundlage der Tablet-Adressen, QR-Codes und Monitor-Zuordnungen.
    pub fn courts(&self) -> Vec<BtpCourt> {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| s.court_infos.clone())
            .unwrap_or_default()
    }

    /// CourtID → Feldname aller Felder (für die Monitor-Geräteliste).
    pub fn court_name_map(&self) -> HashMap<i64, String> {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| {
                s.court_infos
                    .iter()
                    .map(|c| (c.id, c.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Anzeige-Bezeichnung eines Felds für Monitore und Tablets. Bei einem
    /// Mehr-Hallen-Turnier `"{Halle} · {Feld}"`, sonst nur der Feldname.
    /// Leer, wenn die CourtID kein bekanntes Feld ist.
    pub fn court_display_label(&self, court_id: i64) -> String {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| s.court_display_label(court_id))
            .unwrap_or_default()
    }

    /// Hallenname (BTP-Location) eines Felds; leer bei Ein-Hallen-Turnieren
    /// oder unbekanntem Feld. Für die hallengefilterte Cloud-Ansage.
    pub fn court_hall(&self, court_id: i64) -> String {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| s.court_location_name(court_id))
            .unwrap_or_default()
    }

    /// Die Hallennamen des Turniers (BTP-`Locations`, getrimmt, ohne leere).
    /// DIE kanonische Hallenliste der Hallen-Farben (Review 2026-08-16):
    /// Desktop-`paint`, Farb-Picker und TL-Web müssen aus derselben Liste
    /// auflösen — sonst trüge dieselbe Halle je Oberfläche verschiedene
    /// Auto-Farben, sobald eine Location ohne Felder existiert.
    pub fn hall_names(&self) -> Vec<String> {
        self.snapshot
            .read()
            .unwrap()
            .as_ref()
            .map(|s| {
                s.locations
                    .iter()
                    .map(|l| l.name.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Das Match, das BTP gerade diesem Feld (per CourtID) zugewiesen hat.
    pub fn match_for_court(&self, court_id: i64) -> Option<BtpMatch> {
        let guard = self.snapshot.read().unwrap();
        let snap = guard.as_ref()?;
        snap.matches
            .iter()
            .find(|m| m.status == MatchStatus::OnCourt && m.court_id == Some(court_id))
            .cloned()
    }

    /// (DrawID, PlanningID) eines Matches per Match-ID – zum Adressieren eines
    /// `SENDUPDATE` (BTP braucht ID + DrawID + PlanningID). `None`, wenn das
    /// Match nicht im aktuellen Snapshot ist.
    pub fn match_planning(&self, match_id: i64) -> Option<(i64, i64)> {
        let guard = self.snapshot.read().unwrap();
        let snap = guard.as_ref()?;
        snap.matches
            .iter()
            .find(|m| m.id == match_id)
            .map(|m| (m.draw_id, m.planning_id))
    }

    /// Die Schiedsrichter-Besetzung, die ein Ergebnis-`SENDUPDATE` für dieses
    /// Match reassertieren soll (Live-Befund 14.08.2026, siehe
    /// `MatchUpdate::officials`): `None`, wenn ohne Schiedsrichter-Betrieb
    /// gespielt wird — dann bleibt der Request unverändert zum Bestand.
    /// Sonst immer `Some((sr, ar))` (`0` = kein Dienst), auch wenn nie
    /// jemand zugewiesen war — das schreibt explizit „niemand" und ist
    /// dieselbe Werte-Reassertion wie beim Feld selbst.
    pub fn officials_for_result(&self, match_id: i64) -> Option<(i64, i64)> {
        if !self.officials.enabled() {
            return None;
        }
        let (btp_sr, btp_ar) = self
            .snapshot
            .read()
            .unwrap()
            .as_ref()
            .and_then(|s| s.matches.iter().find(|m| m.id == match_id))
            .map(|m| (m.official1_id, m.official2_id))
            .unwrap_or((None, None));
        let wirksam = self.officials.effective(match_id, btp_sr, btp_ar);
        Some((wirksam.sr.unwrap_or(0), wirksam.ar.unwrap_or(0)))
    }

    /// Tablet hat sich für ein Feld verbunden. `match_id` startet auf 0 –
    /// den echten Wert setzt der erste `record_score`.
    pub fn attach_tablet(&self, court_id: i64) {
        self.courts
            .write()
            .unwrap()
            .entry(court_id)
            .or_insert(CourtSession {
                match_id: 0,
                sets: Vec::new(),
                connected: true,
                battery: None,
                injury: false,
                official: false,
                ruf_ruecknahme_offen: false,
            })
            .connected = true;
    }

    /// Tablet-WebSocket für ein Feld ist geschlossen.
    pub fn detach_tablet(&self, court_id: i64) {
        if let Some(session) = self.courts.write().unwrap().get_mut(&court_id) {
            session.connected = false;
        }
    }

    /// Satzstand vom Tablet übernehmen.
    pub fn record_score(&self, court_id: i64, match_id: i64, sets: Vec<(i64, i64)>) {
        // A2 / ADR 0017: Der aktuelle Slot-Halter hat seit seinem Claim gezählt —
        // das macht ihn zum „legitimen Weiterzähler". Das Flag wird BEWUSST VOR
        // dem Score-Write gesetzt (getrennte Locks): Ein gleichzeitig
        // reconnectendes Tablet, das `court_owner` liest, sieht dann nie „Score
        // schon geschrieben, Flag noch nicht" — das Fenster löst sich in die
        // SICHERE Richtung auf (im Zweifel `scored=true` ⇒ Rückkehrer tritt
        // zurück, überschreibt den Übernehmer NICHT). Review-Befund M2.
        self.scored_since_claim.write().unwrap().insert(court_id);
        {
            let mut courts = self.courts.write().unwrap();
            let session = courts.entry(court_id).or_insert(CourtSession {
                match_id,
                sets: Vec::new(),
                connected: true,
                battery: None,
                injury: false,
                official: false,
                ruf_ruecknahme_offen: false,
            });
            session.match_id = match_id;
            session.sets = sets;
        }
        // Nur vormerken (Spec monitor-livestand-push, S2): Der Sekundentakt
        // im Sync-Loop schreibt. Ein gezählter Punkt ist das häufigste
        // Ereignis im Turnier und kostete hier gemessene 20 ms Plattenzeit —
        // synchron, mitten im Tablet-Handler.
        self.mark_scores_dirty();
        // Niedrig-latente Anzeige (A1, ADR 0016): Court-Monitor + Feld-
        // Übersicht sofort anstoßen, statt auf ihren nächsten Poll zu warten.
        self.notify_monitor(court_id);
    }

    /// Pfad der Live-Score-Datei setzen (beim Start). Aktiviert die Persistenz.
    pub fn set_scores_path(&self, path: PathBuf) {
        *self.scores_path.write().unwrap() = Some(path);
    }

    /// Live-Stände beim Start aus der Datei laden. Die wiederhergestellten
    /// Sessions sind `connected: false` (kein Tablet-WebSocket offen) – der
    /// Stand wird trotzdem angezeigt/gepusht (siehe `apply_tablet_scores`),
    /// bis das Tablet zurückkehrt oder das Match wechselt.
    pub fn load_scores(&self, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return; // keine Datei (erster Start) → nichts zu tun
        };
        let Ok(data) = serde_json::from_str::<HashMap<i64, PersistedScore>>(&text) else {
            tracing::warn!("live-scores.json unlesbar – ignoriere");
            return;
        };
        let mut courts = self.courts.write().unwrap();
        for (court_id, ps) in data {
            courts.entry(court_id).or_insert(CourtSession {
                match_id: ps.match_id,
                sets: ps.sets,
                connected: false,
                battery: None,
                injury: false,
                official: false,
                ruf_ruecknahme_offen: false,
            });
        }
    }

    /// Aktuellen Live-Stand aller Felder in die Datei schreiben (best effort:
    /// Schreibfehler dürfen das Zählen nie stören). No-op, wenn kein Pfad
    /// gesetzt ist (z. B. in Tests).
    ///
    /// Meldet `false`, wenn der Schreibvorgang **fehlgeschlagen** ist —
    /// [`Self::flush_scores`] merkt die Arbeit dann erneut vor. Ein
    /// inhaltsgleicher Stand und ein fehlender Pfad gelten als Erfolg: Da
    /// gibt es nichts nachzuholen.
    fn persist_scores(&self) -> bool {
        let Some(path) = self.scores_path.read().unwrap().clone() else {
            return true;
        };
        // Schreiber serialisieren: verhindert, dass zwei gleichzeitige
        // record_score den Temp-Pfad oder die Zieldatei gegenseitig zerlegen.
        let _guard = self.scores_persist_lock.lock().unwrap();
        let data: HashMap<i64, PersistedScore> = {
            let courts = self.courts.read().unwrap();
            courts
                .iter()
                .filter(|(_, s)| !s.sets.is_empty())
                .map(|(c, s)| {
                    (
                        *c,
                        PersistedScore {
                            match_id: s.match_id,
                            sets: s.sets.clone(),
                        },
                    )
                })
                .collect()
        };
        if let Ok(json) = serde_json::to_string(&data) {
            // Inhaltsgleiches nicht erneut schreiben (Spec
            // monitor-livestand-push, S2). Der Sekundentakt fragt sonst einen
            // ganzen Turniertag lang die Platte, obwohl sich nur zwischen den
            // Ballwechseln etwas tut — und ein Schreibvorgang kostet gemessene
            // 20 ms. Der Hash über die fertige Zeichenkette ist dagegen nichts.
            let abdruck = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                json.hash(&mut hasher);
                hasher.finish()
            };
            if self.scores_fingerprint.load(Ordering::Relaxed) == abdruck {
                return true;
            }
            let bytes = json.len() as u64;
            let begonnen = std::time::Instant::now();
            // Atomar schreiben: erst in eine Temp-Datei, dann umbenennen –
            // so liegt nie eine halb geschriebene live-scores.json vor (ein
            // Absturz mitten im Schreiben würde sie sonst korrumpieren).
            let tmp = path.with_extension("json.tmp");
            let geschrieben =
                std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, &path).is_ok();
            // **Erst nach dem geglückten Umbenennen vermerken.** Sonst
            // behauptete der Fingerabdruck nach einem fehlgeschlagenen
            // Schreibvorgang (volle Platte, Virenscanner auf der Temp-Datei,
            // Verzeichnis weg), der Inhalt liege auf Platte — und jeder
            // spätere Flush mit demselben Stand kehrte sofort zurück. Die
            // Datei bliebe für den Rest des Laufs veraltet, obwohl vorher
            // jeder Punkt es erneut versucht hätte (Review-Fund 19.08.2026).
            if geschrieben {
                self.scores_fingerprint.store(abdruck, Ordering::Relaxed);
            }
            // Messung (Spec monitor-livestand-push, S0): der Posten, den
            // diese Etappe entprellt — die Zahl belegt die Wirkung.
            self.perf
                .note_persist(begonnen.elapsed().as_nanos() as u64, bytes);
            return geschrieben;
        }
        // Unserialisierbar wäre ein Programmfehler, kein vorübergehendes
        // Hindernis — ein Wiederholen brächte nichts.
        true
    }

    /// Akkustand des Tablets an einem Feld übernehmen.
    pub fn record_battery(&self, court_id: i64, percent: i64, charging: bool) {
        let mut courts = self.courts.write().unwrap();
        courts
            .entry(court_id)
            .or_insert(CourtSession {
                match_id: 0,
                sets: Vec::new(),
                connected: true,
                battery: None,
                injury: false,
                official: false,
                ruf_ruecknahme_offen: false,
            })
            .battery = Some(TabletBattery { percent, charging });
    }

    /// Meldungs-Zustand (Verletzung / Turnierleitung gerufen) des Felds setzen.
    ///
    /// Gibt `true` zurück, wenn ein gemeldeter Ruf **zurückgehalten** wurde,
    /// weil die Turnierleitung ihn schon zurückgenommen hat
    /// ([`Self::ruf_zuruecknehmen`]). Der Aufrufer sagt es dem Tablet dann
    /// noch einmal — es hat die erste Nachricht offenbar nicht bekommen
    /// (Verbindung weg) oder kennt sie nicht (ältere Seite).
    pub fn record_alert(&self, court_id: i64, injury: bool, official: bool) -> bool {
        let zurueckgehalten = {
            let mut courts = self.courts.write().unwrap();
            let session = courts.entry(court_id).or_insert(CourtSession {
                match_id: 0,
                sets: Vec::new(),
                connected: true,
                battery: None,
                injury: false,
                official: false,
                ruf_ruecknahme_offen: false,
            });
            session.injury = injury;
            // „Kein Ruf" vom Tablet ist die Bestätigung der Rücknahme: Ab
            // jetzt ist ein Ruf wieder ein neuer.
            if !official {
                session.ruf_ruecknahme_offen = false;
            }
            let zurueckgehalten = official && session.ruf_ruecknahme_offen;
            session.official = official && !zurueckgehalten;
            zurueckgehalten
        };
        // Meldungs-Zustand (Pause/Verletzung) ist am Court-Monitor sichtbar →
        // Anzeige anstoßen. Wie bei `record_score` erst den `courts`-Guard
        // droppen, DANN nudgen (Lock nicht über den Broadcast halten).
        self.notify_monitor(court_id);
        zurueckgehalten
    }

    /// Die Turnierleitung nimmt den Ruf eines Felds zurück (TL-Web).
    ///
    /// Löscht den Ruf am Host und merkt vor, dass das Tablet es noch erfahren
    /// muss — die Schleifen der Tablet-Verbindungen (LAN und Cloud) lesen das
    /// über [`Self::ruf_ruecknahme_offen`] und schicken die Nachricht.
    ///
    /// Gibt zurück, ob überhaupt ein Ruf anstand. Ohne Ruf geschieht nichts:
    /// Ein zweites Gerät, das dasselbe Feld quittiert, darf keinen Merker
    /// hinterlassen, der den **nächsten** Ruf verschluckte.
    pub fn ruf_zuruecknehmen(&self, court_id: i64) -> bool {
        let anstehend = {
            let mut courts = self.courts.write().unwrap();
            match courts.get_mut(&court_id) {
                Some(session) if session.official => {
                    session.official = false;
                    session.ruf_ruecknahme_offen = true;
                    true
                }
                _ => false,
            }
        };
        if anstehend {
            // Übersicht, Feld-Monitor und Desktop zeigen den Ruf ebenfalls.
            self.notify_monitor(court_id);
        }
        anstehend
    }

    /// Wartet an diesem Feld eine Rücknahme darauf, dass das Tablet sie
    /// bestätigt?
    pub fn ruf_ruecknahme_offen(&self, court_id: i64) -> bool {
        self.courts
            .read()
            .unwrap()
            .get(&court_id)
            .is_some_and(|s| s.ruf_ruecknahme_offen)
    }

    /// Alle Felder mit offener Rücknahme — für die Cloud-Schleife, die eine
    /// Verbindung für alle Felder führt.
    pub fn felder_mit_offener_ruf_ruecknahme(&self) -> Vec<i64> {
        self.courts
            .read()
            .unwrap()
            .iter()
            .filter(|(_, s)| s.ruf_ruecknahme_offen)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Meldet einen Court-Monitor als Nudge-Abonnenten an (A1, ADR 0016).
    /// `court = Some(id)` → nur Nudges dieses Felds (Court-Monitor
    /// `monitor.html`); `court = None` → Nudges ALLER Felder (Feld-Übersicht
    /// `overview.html`). Der Aufrufer (`monitor_socket`) besitzt den Kanal und
    /// reicht sein Sende-Ende herein — analog zum Relay-Muster, damit
    /// `unsubscribe_monitor` denselben Sender per `same_channel` wiederfindet.
    ///
    /// Liefert `true`, wenn das Abo eingetragen wurde; `false`, wenn der
    /// Fan-out-Deckel `MAX_MONITOR_SUBS` erreicht ist — dann bedient der
    /// Aufrufer die Verbindung nicht und die Anzeige fällt still auf Poll
    /// zurück (Zuschauer-DoS-Schutz, spiegelt das Relay).
    pub fn subscribe_monitor(&self, court: Option<i64>, tx: &MonitorNudgeTx) -> bool {
        // Beide Listen in fester Reihenfolge (erst feld-spezifisch, dann
        // „alle") sperren, um den Gesamtstand konsistent zu zählen. Nur diese
        // Methode hält je beide Locks gleichzeitig; `notify_monitor`/
        // `unsubscribe_monitor` fassen immer nur eines an → kein Deadlock.
        let mut subs = self.monitor_subs.write().unwrap();
        let mut subs_all = self.monitor_subs_all.write().unwrap();
        let total = subs.values().map(Vec::len).sum::<usize>() + subs_all.len();
        if total >= MAX_MONITOR_SUBS {
            return false;
        }
        match court {
            Some(c) => subs.entry(c).or_default().push(tx.clone()),
            None => subs_all.push(tx.clone()),
        }
        true
    }

    /// Trägt eine Monitor-Verbindung wieder aus (Verbindungsende, A1). Der
    /// `notify_monitor`-Pfad siebt tote Sender zwar ohnehin lazy aus, doch das
    /// greift erst beim nächsten Nudge des betroffenen Felds — ein stiller
    /// Court könnte tote Einträge beliebig lange halten. Darum trägt der
    /// WS-Handler seinen Sender beim Schließen explizit aus (per
    /// `same_channel`, damit nur der eigene verschwindet). Spiegelt das Relay.
    pub fn unsubscribe_monitor(&self, court: Option<i64>, tx: &MonitorNudgeTx) {
        match court {
            Some(c) => {
                let mut subs = self.monitor_subs.write().unwrap();
                if let Some(list) = subs.get_mut(&c) {
                    list.retain(|t| !t.same_channel(tx));
                    if list.is_empty() {
                        subs.remove(&c);
                    }
                }
            }
            None => self
                .monitor_subs_all
                .write()
                .unwrap()
                .retain(|t| !t.same_channel(tx)),
        }
    }

    /// Weckt die Monitor-Abonnenten eines Felds (A1, ADR 0016): erhöht die
    /// pro-Court-Sequenz und schickt den winzigen Nudge
    /// `{"court":<id>,"seq":<n>}` an die Abonnenten GENAU dieses Felds UND an
    /// die „alle Felder"-Abonnenten (Feld-Übersicht). Tote Sender (Anzeige
    /// weg) werden dabei ausgesiebt. Kein `.await`, kein Netz — der Kanal ist
    /// unbounded, `send` kehrt sofort zurück; das Halten des `record_score`-
    /// Locks ist damit unkritisch.
    pub fn notify_monitor(&self, court_id: i64) {
        // Messung (S0): gezählt wird der ANSTOSS, nicht der Fan-out — die
        // Zahl beantwortet „wie oft wird geweckt", die Frage nach „wie viele
        // Anzeigen holen daraufhin was" beantworten die `health_*`-Zähler.
        self.perf.note_nudge();
        // S1: Ein Nudge heißt „dieses Feld hat sich geändert" — der
        // Antwortcache der Übersicht ist damit überholt. MUSS vor dem
        // Verschicken stehen: Die geweckte Anzeige holt sofort, und sie darf
        // nicht den Stand bekommen, der den Nudge gerade ausgelöst hat.
        self.bump_overview_rev();
        let seq = {
            let mut seqs = self.monitor_seq.write().unwrap();
            // Erstbelegung mit der Uhrzeit statt mit 0 (Spec
            // monitor-livestand-push, S4; Muster `set_monitor_command`): Die
            // Zahl bleibt so über Prozess-Neustarts monoton. Sonst begänne
            // sie nach jedem Neustart wieder klein, und eine Anzeige mit
            // gemerktem `seq` verwürfe jeden neuen Stand als veraltet, bis
            // der Zähler den alten Wert überholt hätte.
            let s = seqs.entry(court_id).or_insert_with(now_ms);
            *s += 1;
            *s
        };
        let nudge = serde_json::to_string(&MonitorNudge {
            court: court_id,
            seq,
        })
        .unwrap_or_default();
        // Feld-spezifische Abonnenten: senden + tote aussieben, leere Liste
        // ganz entfernen (kein Speicher-Leck über die Turnierdauer).
        {
            let mut subs = self.monitor_subs.write().unwrap();
            if let Some(list) = subs.get_mut(&court_id) {
                list.retain(|tx| tx.send(nudge.clone()).is_ok());
                if list.is_empty() {
                    subs.remove(&court_id);
                }
            }
        }
        // „Alle Felder"-Abonnenten (Feld-Übersicht `overview.html`).
        self.monitor_subs_all
            .write()
            .unwrap()
            .retain(|tx| tx.send(nudge.clone()).is_ok());
    }

    /// Meldet eine TL-Seite als Push-Abonnenten an (`/tl-ws`, Spec
    /// tl-web-push). `false` = Fan-out-Deckel erreicht — der Aufrufer
    /// schließt die Verbindung, die Seite fällt still auf ihren Poll
    /// zurück (Muster [`Self::subscribe_monitor`]).
    pub fn subscribe_tl(&self, tx: &MonitorNudgeTx) -> bool {
        let mut subs = self.tl_subs.write().unwrap();
        if subs.len() >= MAX_TL_PUSH_SUBS {
            return false;
        }
        subs.push(tx.clone());
        true
    }

    /// Trägt eine TL-Push-Verbindung wieder aus (Verbindungsende) — per
    /// `same_channel`, damit nur der eigene Sender verschwindet.
    pub fn unsubscribe_tl(&self, tx: &MonitorNudgeTx) {
        self.tl_subs
            .write()
            .unwrap()
            .retain(|t| !t.same_channel(tx));
    }

    /// Weckt alle TL-Push-Abonnenten: `{"rev":n}` — nur die Nummer, nie
    /// Daten. Tote Sender werden dabei ausgesiebt. Kein `.await`, der
    /// Kanal ist unbounded (Muster [`Self::notify_monitor`]).
    pub fn notify_tl(&self, rev: u64) {
        let nudge = format!("{{\"rev\":{rev}}}");
        self.tl_subs
            .write()
            .unwrap()
            .retain(|tx| tx.send(nudge.clone()).is_ok());
    }

    /// Legt die zentral gebaute Zustands-Antwort ab (Erkennungstakt,
    /// Spec tl-web-push).
    pub fn set_tl_state_cache(&self, rev: u64, etag: String, json: String, gebaut_ms: u64) {
        *self.tl_state_cache.write().unwrap() = Some(TlStateCache {
            rev,
            etag,
            json,
            gebaut_ms,
        });
    }

    /// Die zuletzt zentral gebaute Zustands-Antwort — `None`, solange der
    /// Erkennungstakt noch nichts abgelegt hat.
    pub fn tl_state_cache(&self) -> Option<TlStateCache> {
        self.tl_state_cache.read().unwrap().clone()
    }

    /// Weckt die Anzeigen jedes Felds, dessen Belegung sich gegenüber dem
    /// letzten Schnappschuss geändert hat (Spec monitor-livestand-push, S3).
    ///
    /// Deckt in einem Griff ab, was bisher nur der Poll-Fallback auffing:
    /// neue Zuweisung, Räumung, Feldwechsel und den in BTP von Hand
    /// eingetragenen Satzstand. Ein Feld, dessen Belegung gleich geblieben
    /// ist, wird **nicht** geweckt — sonst weckte jeder BTP-Poll alle
    /// Anzeigen aller Felder.
    ///
    /// Nimmt die fertige Projektion statt des Snapshots: Der Aufrufer bildet
    /// sie, bevor er den Snapshot ablegt (der wird dabei verschoben), und
    /// spart so einen Klon des ganzen Turnierstands je Poll.
    fn nudge_belegungs_wechsel(&self, neu: HashMap<i64, CourtBelegung>) {
        // Betroffen ist jedes Feld, das in genau einer der beiden Fassungen
        // steht oder in beiden mit unterschiedlichem Inhalt. Die Liste wird
        // erst gesammelt und **nach** dem Freigeben des Schreib-Locks
        // geweckt — `notify_monitor` nimmt selbst Locks (Muster
        // `record_score`).
        let betroffen: Vec<i64> = {
            let alt = self.monitor_belegung.read().unwrap();
            alt.keys()
                .chain(neu.keys())
                .filter(|cid| alt.get(cid) != neu.get(cid))
                .copied()
                .collect::<std::collections::BTreeSet<i64>>()
                .into_iter()
                .collect()
        };
        if betroffen.is_empty() {
            return;
        }
        *self.monitor_belegung.write().unwrap() = neu;
        for court_id in betroffen {
            self.notify_monitor(court_id);
        }
    }

    /// Meldet, dass sich der Live-Stand geändert hat (Spec
    /// monitor-livestand-push, S2). Schreibt **nicht** — das tut der
    /// Sekundentakt oder ein Pfad, der auf Nummer sicher gehen muss.
    ///
    /// Bewusst akzeptiert: Stürzt die App zwischen zwei Takten ab, fehlt bis
    /// zu einer Sekunde auf Platte. Die Tablets sind die Wahrheit und
    /// stellen den Stand beim Wiederverbinden per `state_sync` her — dafür
    /// kostet ein gezählter Punkt keine 20 ms Plattenzeit mehr im
    /// async-Handler.
    pub fn mark_scores_dirty(&self) {
        self.scores_dirty.store(true, Ordering::Relaxed);
    }

    /// Schreibt den Live-Stand, falls seit dem letzten Schreibvorgang etwas
    /// passiert ist. Synchron: Die kritischen Pfade (Ergebnis, Räumung,
    /// Stoppen, App-Ende) dürfen erst zurückkehren, wenn die Datei steht.
    pub fn flush_scores(&self) {
        // Das Flag wird VOR dem Schreiben geleert: Eine Änderung, die
        // währenddessen eintrifft, setzt es erneut und wird beim nächsten
        // Takt geschrieben. Andersherum ginge sie verloren.
        if !self.scores_dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        // Schlug der Schreibvorgang fehl, bleibt es zu tun. Ohne dieses
        // Zurücksetzen wäre der Versuch verloren: Das Flag ist leer, der
        // Fingerabdruck unverändert — der nächste Takt kehrte sofort zurück
        // und die Datei bliebe für den Rest des Laufs veraltet. Vor der
        // Entprellung hätte jeder Punkt es erneut versucht
        // (Review-Fund 19.08.2026).
        if !self.persist_scores() {
            self.mark_scores_dirty();
        }
    }

    /// Ordnungszahl des Feld-Stands (Spec monitor-livestand-push, S4) —
    /// dieselbe Zahl, die der letzte Nudge dieses Felds getragen hat.
    /// `0`, solange das Feld noch nie geweckt wurde.
    ///
    /// Die Voll-Antworten (`/health`, `/court/{id}/state`) reichen sie mit,
    /// damit die Anzeige Push und Abruf zueinander ordnen kann.
    pub fn monitor_seq_of(&self, court_id: i64) -> u64 {
        self.monitor_seq
            .read()
            .unwrap()
            .get(&court_id)
            .copied()
            .unwrap_or(0)
    }

    /// Alle Ordnungszahlen auf einmal — die Karte, die `/health` neben der
    /// Feld-Liste ausliefert (Spec monitor-livestand-push, S4).
    ///
    /// **Sie steht bewusst NEBEN der Feld-Liste und nicht darin:** Die Marke
    /// der Antwort ist ein Streuwert über die Feld-Liste, und die Zahlen
    /// steigen bei jedem Anstoß — auch bei einem, der die Anzeige gar nicht
    /// verändert (etwa ein Tablet-Abgleich mit unverändertem Anzeige-Stand).
    /// Steckten sie in der Liste, wechselte die Marke jedes Mal und die
    /// Bestätigung ohne Nutzdaten aus S1 wäre wirkungslos — auf genau der
    /// Strecke, die sie entlasten soll (Review-Fund 19.08.2026).
    pub fn monitor_seqs(&self) -> HashMap<i64, u64> {
        self.monitor_seq.read().unwrap().clone()
    }

    /// Aktuelle Revision des Anzeige-Zustands (Spec monitor-livestand-push, S1).
    pub fn overview_rev(&self) -> u64 {
        self.overview_rev.load(Ordering::Relaxed)
    }

    /// Meldet eine Änderung, die die Übersicht betreffen kann.
    pub fn bump_overview_rev(&self) {
        self.overview_rev.fetch_add(1, Ordering::Relaxed);
    }

    /// Stand des Fernbefehl-Zählers (Spec `tablet-version-abgleich`).
    /// Nicht direkt vergleichen — dafür ist [`ReloadWacht`] da.
    pub fn tablet_reload_gen(&self) -> u64 {
        self.tablet_reload_gen.load(Ordering::Relaxed)
    }

    /// „Alle Tablets laden ihre Seite neu" — der Befehl aus der
    /// Turnierleitung. Wirkt auf alle Verbindungen, die den Zähler seither
    /// beobachten; wer sich danach neu verbindet, ist ohnehin frisch.
    pub fn request_tablet_reload(&self) {
        self.tablet_reload_gen.fetch_add(1, Ordering::Relaxed);
    }

    /// Legt die gebaute Feld-Liste samt ihrer Ordnungszahlen als Antwortcache
    /// ab.
    pub fn set_overview_cache(
        &self,
        rev: u64,
        etag: String,
        courts_json: String,
        seqs_json: String,
        ms: u64,
    ) {
        *self.overview_cache.write().unwrap() = Some(OverviewCache {
            rev,
            etag,
            courts_json,
            seqs_json,
            gebaut_ms: ms,
        });
    }

    /// Der abgelegte Antwortcache — `None`, solange nichts gebaut wurde.
    pub fn overview_cache(&self) -> Option<OverviewCache> {
        self.overview_cache.read().unwrap().clone()
    }

    /// Der Ausschnitt eines Felds aus der aktuellen Übersicht (Spec
    /// monitor-livestand-push, S7): `(Feld-Liste, Ordnungszahl, Marke)`.
    ///
    /// Gehören die abgelegten Ausschnitte zu **demselben Bau** — erkennbar an
    /// der Marke der vollen Antwort, einem Inhalts-Hash —, ist das ein
    /// Nachschlagen; sonst baut `schneiden` die Ausschnitte einmal für
    /// **alle** Felder, und sie gelten für den Rest dieses Baus. Eine
    /// unbrauchbare Nummer bekommt immer denselben leeren Ausschnitt.
    ///
    /// Geklont wird unter der Sperre nur das eine Tripel — die ganze Karte
    /// herauszugeben würde den häufigen Fall (volle Antwort) verteuern.
    /// Während `schneiden` läuft, ist keine Sperre gehalten; zwei gleichzeitig
    /// verfehlende Abrufe schneiden dann beide, was nur doppelt zählt.
    pub fn feld_ausschnitt<F>(
        &self,
        voll_marke: &str,
        id: Option<i64>,
        schneiden: F,
    ) -> (String, String, String)
    where
        F: FnOnce() -> FeldCache,
    {
        {
            let c = self.feld_cache.read().unwrap();
            if let Some(fc) = c.as_ref() {
                if fc.marke == voll_marke {
                    return Self::aus_feld_cache(fc, id);
                }
            }
        }
        let mut neu = schneiden();
        neu.marke = voll_marke.to_string();
        self.feld_schnitte.fetch_add(1, Ordering::Relaxed);
        let ergebnis = Self::aus_feld_cache(&neu, id);
        *self.feld_cache.write().unwrap() = Some(neu);
        ergebnis
    }

    fn aus_feld_cache(fc: &FeldCache, id: Option<i64>) -> (String, String, String) {
        id.and_then(|i| fc.felder.get(&i))
            .cloned()
            .unwrap_or_else(|| fc.leer.clone())
    }

    /// Wie oft die Ein-Feld-Ausschnitte gebaut wurden (nur für Tests).
    pub fn feld_schnitte(&self) -> u64 {
        self.feld_schnitte.load(Ordering::Relaxed)
    }

    /// Die Perf-Zähler der Anzeige-Strecke (Spec monitor-livestand-push, S0).
    /// Die Routen vermerken hier ihre Abrufe, der Sync-Loop liest sie für
    /// die Log-Zeile.
    pub fn perf(&self) -> &perf::PerfCounters {
        &self.perf
    }

    /// Zustand und Schaltbefehle der Fernseher an den Pi-Monitoren.
    pub fn tv(&self) -> &crate::tablet::tv::TvStore {
        &self.tv
    }

    /// Hält fest, dass gerade ein TL-Gerät den Zustand abgerufen hat
    /// (Spec tl-web-push): Der Erkennungstakt arbeitet nur, wenn wirklich
    /// jemand zusieht.
    pub fn note_tl_request(&self, now_ms: u64) {
        self.tl_last_request_ms.store(now_ms, Ordering::Relaxed);
    }

    /// Sieht gerade jemand zu? `true`, wenn ein Push-Kanal offen ist oder
    /// innerhalb der letzten Minute ein Zustand abgerufen wurde.
    ///
    /// Ohne diese Frage liefe der Erkennungstakt auch in einem Turnier
    /// ohne ein einziges TL-Gerät sekündlich durch — mit Config-Lesen von
    /// Platte, Snapshot-Kopie und voller Serialisierung (Review
    /// 18.08.2026). Die Minute ist großzügig: Der Fallback-Poll einer
    /// stillen Seite kommt alle 30 s.
    pub fn tl_interest(&self, now_ms: u64) -> bool {
        if !self.tl_subs.read().unwrap().is_empty() {
            return true;
        }
        let letzte = self.tl_last_request_ms.load(Ordering::Relaxed);
        letzte != 0 && now_ms.saturating_sub(letzte) <= 60_000
    }

    /// Beansprucht das Feld für ein Tablet und gibt dessen Token zurück.
    /// Ein bereits aktives Tablet wird dadurch abgelöst (Tablet-Übernahme).
    /// `device_id` = persistente Geräte-Kennung des Tablets (leer bei alten
    /// Tablet-Seiten) — Grundlage der Reconnect-Erkennung.
    pub fn claim_court(&self, court_id: i64, device_id: &str) -> u64 {
        let token = self.token_seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.active
            .write()
            .unwrap()
            .insert(court_id, (token, device_id.to_string()));
        // A2 / ADR 0017: Ein neuer Claim eröffnet einen neuen Zähl-Abschnitt —
        // der neue Halter hat noch nicht gezählt. Ohne dieses Zurücksetzen
        // würde ein alter „scored"-Zustand fälschlich den frischen Übernehmer
        // als „hat schon weitergezählt" ausweisen.
        self.scored_since_claim.write().unwrap().remove(&court_id);
        token
    }

    /// Aktueller Slot-Halter eines Felds als Ownership-Token (A2 / ADR 0017):
    /// `(epoch, device, scored_since_claim)`. `None` = Feld frei. Baut den
    /// Wert aus `active` (Epoch + Gerät) und dem `scored_since_claim`-Flag.
    /// Grundlage für [`reconnect_decision`] an den Reconnect-Eintritten.
    pub fn court_owner(&self, court_id: i64) -> Option<CourtOwner> {
        let active = self.active.read().unwrap();
        let (epoch, device) = active.get(&court_id)?;
        let scored = self.scored_since_claim.read().unwrap().contains(&court_id);
        Some(CourtOwner {
            epoch: *epoch,
            device: device.clone(),
            scored_since_claim: scored,
        })
    }

    /// Ein Match per ID aus dem aktuellen Snapshot – UNABHÄNGIG vom Status
    /// (anders als [`Self::match_for_court`], das nur OnCourt liefert). Für das
    /// Finalisiert-Signal (A2 / ADR 0017): das gerade beendete Match trägt
    /// Status Finished, muss dem Tablet aber noch mit `finalized:true`
    /// nachgereicht werden. `None`, wenn das Match nicht im Snapshot steht.
    pub fn snapshot_match(&self, match_id: i64) -> Option<BtpMatch> {
        let guard = self.snapshot.read().unwrap();
        let snap = guard.as_ref()?;
        snap.matches.iter().find(|m| m.id == match_id).cloned()
    }

    /// OnCourt→Finished: das dem Feld zugewiesene Match ist in BTP finalisiert
    /// (Sieger steht, per Hand fertig eingegeben — A2 / ADR 0017, Regel b). Vom
    /// Sync-Loop beim Übergang mit der Match-ID gesetzt; TTL-frisch gehalten.
    pub fn mark_finalized(&self, court_id: i64, match_id: i64) {
        self.recently_finalized
            .write()
            .unwrap()
            .insert(court_id, (match_id, std::time::Instant::now()));
        // Ein von Hand in BTP beendetes Spiel bekommt dasselbe
        // Nachzügler-Fenster wie eines mit Tablet-Ergebnis.
        self.merke_beendet(court_id, match_id);
    }

    /// Dieses Spiel ist auf diesem Feld eben zu Ende gegangen — ab jetzt
    /// läuft das Nachzügler-Fenster. Ein zweiter Aufruf fürs selbe Spiel
    /// (Ergebnisweg **und** Sync-Loop melden es beide) verlängert es nicht:
    /// Das Fenster zählt ab dem ersten Ende.
    pub fn merke_beendet(&self, court_id: i64, match_id: i64) {
        if match_id <= 0 {
            return;
        }
        let mut map = self.kuerzlich_beendet.lock().unwrap();
        match map.get(&court_id) {
            Some((mid, at)) if *mid == match_id && at.elapsed() < NACHZUEGLER_FENSTER => {}
            _ => {
                map.insert(court_id, (match_id, std::time::Instant::now()));
            }
        }
    }

    /// Ist `match_id` das zuletzt auf diesem Feld beendete Spiel, und läuft
    /// sein Nachzügler-Fenster noch? Räumt einen abgelaufenen Merker weg.
    fn im_nachzuegler_fenster(&self, court_id: i64, match_id: i64) -> bool {
        let mut map = self.kuerzlich_beendet.lock().unwrap();
        match map.get(&court_id) {
            Some((mid, at)) if at.elapsed() < NACHZUEGLER_FENSTER => *mid == match_id,
            Some(_) => {
                map.remove(&court_id);
                false
            }
            None => false,
        }
    }

    /// Darf ein **kompletter** Abgleich für `match_id` von diesem Feld
    /// angenommen werden, und als was? `None` = verwerfen (fremdes Spiel,
    /// Fenster abgelaufen). Einzelne Ballwechsel und Einzel-Ereignisse
    /// fragen hier **nicht** — sie gelten weiter nur fürs Spiel auf dem Feld.
    pub fn sync_ziel(&self, court_id: i64, match_id: i64) -> Option<SyncZiel> {
        if match_id <= 0 {
            return None;
        }
        // Das Fenster ZUERST: Nach dem Ergebnis führt der BTP-Stand das
        // Spiel noch bis zum nächsten Poll (bis zu 5 s) auf dem Feld. In
        // dieser Zeit gälte ein Abgleich sonst als „aktuell" und dürfte den
        // eben abgeschlossenen Verlauf kürzen (Review-Fund 11.11.2026).
        if self.im_nachzuegler_fenster(court_id, match_id) {
            return Some(SyncZiel::Nachzuegler);
        }
        self.match_for_court(court_id)
            .is_some_and(|m| m.id == match_id)
            .then_some(SyncZiel::Aktuell)
    }

    /// Das Spiel liegt laut BTP (wieder) auf diesem Feld — etwa nach einer
    /// Ergebniskorrektur der Turnierleitung. Dann ist es nicht „eben
    /// beendet": Der Merker fällt, und das Tablet ist wieder die Wahrheit.
    /// Vom Sync-Loop je Zyklus für jedes belegte Feld gerufen. Greift erst
    /// nach [`RUECKKEHR_KARENZ`]: Der Poll unmittelbar nach dem Ergebnis
    /// kennt es womöglich noch nicht und zeigt das Spiel weiter auf dem
    /// Feld — er darf das frische Fenster nicht gleich wieder abräumen.
    pub fn spiel_wieder_auf_dem_feld(&self, court_id: i64, match_id: i64) {
        let mut map = self.kuerzlich_beendet.lock().unwrap();
        if map
            .get(&court_id)
            .is_some_and(|(mid, seit)| *mid == match_id && seit.elapsed() >= RUECKKEHR_KARENZ)
        {
            map.remove(&court_id);
        }
    }

    /// Kompletter Verlaufs-Abgleich eines Tablets (LAN und Cloud teilen
    /// sich diesen Weg; die Halter-Prüfung macht der Aufrufer). `true` =
    /// übernommen.
    pub fn verlauf_sync_annehmen(
        &self,
        court_id: i64,
        match_id: i64,
        timeline: relay_proto::MatchTimeline,
    ) -> bool {
        match self.sync_ziel(court_id, match_id) {
            Some(SyncZiel::Aktuell) => self.timeline_store().apply_sync(match_id, timeline),
            Some(SyncZiel::Nachzuegler) => {
                self.timeline_store().apply_nachzuegler(match_id, timeline)
            }
            None => false,
        }
    }

    /// Kompletter Ereignis-Abgleich eines Tablets. Der Zettel **vereinigt**
    /// (ADR 0038) — ein Nachzügler kann dort nichts wegnehmen, deshalb
    /// braucht er keinen eigenen Weg im Store.
    pub fn ereignis_sync_annehmen(
        &self,
        court_id: i64,
        match_id: i64,
        events: Vec<relay_proto::MatchEvent>,
    ) -> bool {
        self.sync_ziel(court_id, match_id).is_some()
            && self.sheet_store().apply_event_sync(match_id, events)
    }

    /// Match-ID des zuletzt finalisierten Matches dieses Felds, falls der Merker
    /// noch frisch ist (innerhalb [`FINALIZED_TTL`]); sonst `None`. Räumt einen
    /// abgelaufenen Eintrag nebenbei weg, damit die Karte nicht wächst.
    pub fn recently_finalized(&self, court_id: i64) -> Option<i64> {
        let mut map = self.recently_finalized.write().unwrap();
        match map.get(&court_id) {
            Some((mid, at)) if at.elapsed() < FINALIZED_TTL => Some(*mid),
            Some(_) => {
                map.remove(&court_id);
                None
            }
            None => None,
        }
    }

    /// Ist GENAU dieses Match auf dem Feld gerade finalisiert? Grundlage des
    /// Finalisiert-Gates in `handle_score` (A2 / ADR 0017): ein nachlaufender
    /// Score fürs finalisierte Match wird verworfen — das Gate ERGÄNZT den
    /// Stale-/Plausibilitäts-Filter, R5 (`process_result`) bleibt unberührt.
    pub fn is_match_finalized(&self, court_id: i64, match_id: i64) -> bool {
        self.recently_finalized(court_id) == Some(match_id)
    }

    /// Räumt den Finalisiert-Merker eines Felds **bedingungslos** — vom Sync-Loop
    /// je Zyklus für jedes Feld aufgerufen, das ein Match **OnCourt** hat. Ein
    /// OnCourt-Match ist per BTP-Definition nicht finalisiert; jeder Merker auf so
    /// einem Feld ist daher veraltet und muss weg — auch wenn dieselbe matchId
    /// zurückkehrt (TL-Ergebniskorrektur/Undo setzt ein finalisiertes Match auf
    /// demselben Feld wieder OnCourt; ohne dieses bedingungslose Räumen verwürfe
    /// `handle_score` dessen Punkte still bis zum TTL-Ablauf — Review-Befund).
    /// Felder OHNE OnCourt-Match iteriert der Aufrufer nicht → dort hält der
    /// Merker (das Tablet zeigt noch das fertige Spiel; späte Scores gegated),
    /// bis die TTL greift.
    pub fn clear_finalized(&self, court_id: i64) {
        self.recently_finalized.write().unwrap().remove(&court_id);
    }

    /// Ist `token` noch das aktive Tablet dieses Felds?
    pub fn is_court_active(&self, court_id: i64, token: u64) -> bool {
        self.active
            .read()
            .unwrap()
            .get(&court_id)
            .map(|(t, _)| *t == token)
            .unwrap_or(false)
    }

    /// Wird das Feld bereits von einem Tablet geschiedst?
    pub fn court_occupied(&self, court_id: i64) -> bool {
        self.active.read().unwrap().contains_key(&court_id)
    }

    /// Hält GENAU DIESES Gerät das Feld gerade? (Reconnect-Erkennung: das
    /// zurückkehrende Tablet darf seine eigene, tote Session nahtlos
    /// ablösen, ohne das „Feld belegt"-Overlay zu sehen.) Leere Geräte-IDs
    /// zählen nie als „dasselbe Gerät" (alte Tablet-Seiten).
    pub fn court_held_by_device(&self, court_id: i64, device_id: &str) -> bool {
        !device_id.is_empty()
            && self
                .active
                .read()
                .unwrap()
                .get(&court_id)
                .map(|(_, d)| d == device_id)
                .unwrap_or(false)
    }

    /// Gibt das Feld frei – nur, wenn `token` noch der aktive ist.
    pub fn release_court(&self, court_id: i64, token: u64) {
        let mut active = self.active.write().unwrap();
        if active.get(&court_id).map(|(t, _)| *t) == Some(token) {
            active.remove(&court_id);
        }
    }

    /// Spiegelt den Spielzustand des aktiven Tablets am Feld.
    ///
    /// Legt zwei Fassungen ab: den **vollen** Stand (für ein Tablet, das
    /// sich wieder verbindet oder das Feld übernimmt — es braucht seinen
    /// Wiedergabe-Verlauf) und einen **schlanken** für alle Anzeigen
    /// (siehe [`Self::display_court_state`]).
    ///
    /// Ein Stand über [`relay_proto::MAX_STATE_LEN`] wird **verworfen und
    /// gemeldet**; der vorige bleibt stehen. Das Tablet hält den Deckel seit
    /// Format 2 selbst ein — wer hier ankommt, ist ein altes oder defektes
    /// Gerät, und ein stiller Verlust wäre erst bei der nächsten Übernahme
    /// aufgefallen (Spec tablet-stand-robust, ADR 0084). Geloggt werden nur
    /// Feld, Match und Länge — nie der Inhalt.
    pub fn set_court_state(&self, court_id: i64, state: String) {
        self.set_court_state_von(court_id, state, StandQuelle::Lan);
    }

    /// Übernimmt den Zustand eines **Cloud-Tablets**, den der Relay
    /// weiterreicht (`RelayFrame::StateSync`; Spec tablet-stand-robust,
    /// „über Kreuz"). So kennt der Turnier-PC auch den vollen Stand eines per
    /// Cloud gezählten Felds: Ein LAN-Tablet, das es übernimmt, bekommt Undo
    /// und Verlauf, und nach einem Relay-Neustart ist die Kopie nicht weg.
    ///
    /// `false` = verworfen:
    /// - das Spiel liegt nicht (mehr) auf dem Feld (Stale-Filter wie im LAN,
    ///   gegen die Match-ID des Relays **und** die im Zustand);
    /// - **Riegel 3:** ein LAN-Tablet hält das Feld — dann ist dessen
    ///   Zustand der aktuelle. Dass zwei Tablets über verschiedene Wege
    ///   dasselbe Feld zählen, löst diese Spec nicht; es gibt eine Warnung.
    ///   Dasselbe gilt noch [`LAN_VORRANG`] nach dem letzten LAN-Zustand;
    /// - der Text ist kein JSON-Objekt (der Absender ist ein Gerät aus dem
    ///   Internet — was ins Hallennetz weitergeht, soll wenigstens die
    ///   Form eines Zustands haben).
    pub fn uebernimm_cloud_stand(&self, court_id: i64, match_id: i64, state: String) -> bool {
        if !state.trim_start().starts_with('{') {
            return false;
        }
        let Some(m) = self.match_for_court(court_id) else {
            return false;
        };
        if match_id != m.id || relay_proto::state_sync_match_id(&state).is_some_and(|sm| sm != m.id)
        {
            return false;
        }
        let lan_frisch = self
            .court_state_quelle
            .read()
            .unwrap()
            .get(&court_id)
            .is_some_and(|(q, seit)| *q == StandQuelle::Lan && seit.elapsed() < LAN_VORRANG);
        if self.court_occupied(court_id) || lan_frisch {
            let erstmals = self
                .doppelbetrieb_gemeldet
                .lock()
                .unwrap()
                .insert(court_id, m.id)
                != Some(m.id);
            if erstmals {
                tracing::warn!(
                    "Feld {court_id}: ein LAN- und ein Cloud-Tablet zählen dasselbe Spiel \
                     (Match {}) — der Zustand des LAN-Tablets gilt",
                    m.id
                );
            }
            return false;
        }
        self.set_court_state_von(court_id, state, StandQuelle::Cloud)
    }

    /// Herkunft des gespiegelten Zustands, `None` ohne Zustand.
    pub fn court_state_quelle(&self, court_id: i64) -> Option<StandQuelle> {
        self.court_state_quelle
            .read()
            .unwrap()
            .get(&court_id)
            .map(|(q, _)| *q)
    }

    fn set_court_state_von(&self, court_id: i64, state: String, quelle: StandQuelle) -> bool {
        if state.len() > relay_proto::MAX_STATE_LEN {
            let match_id = self.match_for_court(court_id).map_or(0, |m| m.id);
            if self.deckel_erstmals(court_id, match_id) {
                tracing::warn!(
                    "Tablet-Stand von Feld {court_id} verworfen: {} Bytes (Grenze {}), \
                     Match {match_id} — der vorige Stand bleibt",
                    state.len(),
                    relay_proto::MAX_STATE_LEN
                );
            }
            return false;
        }
        self.display_court_state
            .write()
            .unwrap()
            .insert(court_id, relay_proto::schlanker_anzeige_stand(&state));
        match ballzahl_im_stand(&state) {
            Some(n) => self.court_shuttles.write().unwrap().insert(court_id, n),
            None => self.court_shuttles.write().unwrap().remove(&court_id),
        };
        self.court_state.write().unwrap().insert(court_id, state);
        self.court_state_quelle
            .write()
            .unwrap()
            .insert(court_id, (quelle, std::time::Instant::now()));
        // Aufschlag/Pause (`court_state`) ist am Court-Monitor sichtbar →
        // Anzeige anstoßen (A1, ADR 0016). Der Schreib-Guard ist mit dem
        // Semikolon oben schon gefallen; kein Lock über den Broadcast.
        self.notify_monitor(court_id);
        true
    }

    /// `true` genau beim ersten zu großen Stand je Feld **und Spiel** —
    /// hält die Warnung in [`Self::set_court_state`] auf eine Zeile, statt
    /// bei jedem Punkt eine zu schreiben.
    fn deckel_erstmals(&self, court_id: i64, match_id: i64) -> bool {
        self.state_deckel_gemeldet
            .lock()
            .unwrap()
            .insert(court_id, match_id)
            != Some(match_id)
    }

    /// Die am Tablet gezählten Bälle des Felds, soweit ein Stand gespiegelt
    /// wurde (Spec `tablet-ballzaehler`). Nur für die Turnierleitung und
    /// „bestmöglich": ohne gespiegelten Stand (altes Relay, Tablet offline)
    /// `None`. Verbindlich ist erst die Zahl im Ergebnis.
    ///
    /// `match_id` ist das Spiel, das der Aufrufer auf dem Feld sieht: Die
    /// Zahl kommt nur zurück, wenn der gespiegelte Stand zu **diesem** Spiel
    /// gehört. Sonst trüge ein neues Spiel die Bälle seines Vorgängers — und
    /// der Ergebnis-Dialog schriebe sie vorbelegt nach BTP.
    pub fn court_shuttles(&self, court_id: i64, match_id: i64) -> Option<u32> {
        self.court_shuttles
            .read()
            .unwrap()
            .get(&court_id)
            .filter(|(spiel, _)| *spiel == match_id)
            .map(|(_, n)| *n)
    }

    /// Liefert den gespiegelten Spielzustand eines Felds (für die Übernahme).
    pub fn court_state(&self, court_id: i64) -> Option<String> {
        self.court_state.read().unwrap().get(&court_id).cloned()
    }

    /// Derselbe Stand **ohne den Wiedergabe-Ballast** — für alles, was
    /// anzeigt: Court-Monitore, Feld-Übersicht, Kombi, den
    /// Cloud-Spiegel und die Turnierleitungs-Seite.
    ///
    /// Warum: Der volle Stand trägt `history` (bis zu 50 Zwischenstände,
    /// jeder mit einer Vollkopie des Ballwechsel-Protokolls) und
    /// `rallyLog`. Spät im Match sind das zweistellige Kilobyte — und die
    /// gehen bei **jedem** Monitor-Abruf über das Hallen-WLAN, viermal je
    /// Sekunde und Gerät. Keine Anzeige liest diese Felder; nur das
    /// Tablet selbst braucht sie beim Wiederverbinden.
    pub fn display_court_state(&self, court_id: i64) -> Option<String> {
        self.display_court_state
            .read()
            .unwrap()
            .get(&court_id)
            .cloned()
    }

    /// Court-Session entfernen (nach übermitteltem Ergebnis).
    /// Beansprucht ein Feld für ein Spiel — **bevor** nach BTP geschrieben
    /// wird.
    ///
    /// Liefert `false`, wenn das Feld oder das Spiel bereits beansprucht ist.
    /// Genau darin liegt der Zweck: Zwei Geräte, die im selben Moment
    /// dasselbe Feld antippen, laufen sonst beide durch die Prüfung (der
    /// Schnappschuss zeigt das Feld ja noch frei) und schreiben nacheinander
    /// nach BTP — der spätere gewinnt, und die Spieler des ersten stehen vor
    /// einem fremd belegten Feld. Die Entscheidung muss fallen, bevor der
    /// Schreibvorgang beginnt, denn der dauert.
    ///
    /// Auch die Spiel-Achse zählt: Dasselbe Spiel auf zwei Feldern hinterließe
    /// eines davon dauerhaft mit einem Geisterspiel belegt.
    pub fn try_reserve_court(&self, court_id: i64, match_id: i64, now_ms: u64) -> bool {
        let mut pending = self.pending_assign.write().unwrap();
        Self::drop_stale_reservations(&mut pending, now_ms);
        let court_taken = pending.get(&court_id).is_some_and(|(m, _)| *m != match_id);
        let match_taken = pending
            .iter()
            .any(|(c, (m, _))| *m == match_id && *c != court_id);
        if court_taken || match_taken {
            return false;
        }
        pending.insert(court_id, (match_id, now_ms));
        true
    }

    /// Warnung des Autodrucks setzen (überschreibt die vorherige — die
    /// jüngste ist die, die zählt).
    pub fn set_print_warning(&self, text: impl Into<String>) {
        melde_druckwarnung(&self.print_warning, text);
    }

    /// Klonbarer Griff auf den Warnungs-Slot — für die abgesetzte
    /// Druckaufgabe.
    pub fn print_warning_slot(&self) -> std::sync::Arc<RwLock<Option<String>>> {
        self.print_warning.clone()
    }

    /// Letzte Warnung des Autodrucks, falls eine offen ist.
    pub fn print_warning(&self) -> Option<String> {
        self.print_warning.read().unwrap().clone()
    }

    /// Ändert die Lage der Cloud-Verbindung (nur der Relay-Client).
    pub fn cloud_lage_aendern(&self, f: impl FnOnce(&mut crate::tablet::ws_verbindung::CloudLage)) {
        f(&mut self.cloud_lage.lock().unwrap());
    }

    /// Vor dem Start des LAN-Servers: alte Lage vergessen. `stop_ms` ist der
    /// Zeitpunkt, zu dem die Vorversion vor einem Update anhielt — dann wird
    /// beim Binden die Lücke gemessen. Rückgabe: die Nummer dieses Laufs für
    /// [`Self::lan_fehler`].
    pub fn lan_start(&self, stop_ms: Option<u64>) -> u64 {
        let mut lage = self.lan_lage.lock().unwrap();
        *lage = LanLage {
            lauf: lage.lauf + 1,
            fehler: None,
            wieder_offen_seit_stop_ms: stop_ms,
        };
        lage.lauf
    }

    /// Der Tablet-Port ist offen. Nach einem Update loggt das die Lücke —
    /// genau einmal — und gibt sie zurück.
    pub fn lan_gebunden(&self, jetzt_ms: u64) -> Option<u64> {
        let mut lage = self.lan_lage.lock().unwrap();
        lage.fehler = None;
        let luecke = lage
            .wieder_offen_seit_stop_ms
            .take()
            .map(|stop| crate::update::luecke_ms(stop, jetzt_ms));
        if let Some(ms) = luecke {
            tracing::info!(
                "Wiederanlauf nach Update: Tablet-Port wieder offen, Lücke {ms} ms (Anhalten der Vorversion → Port offen)"
            );
        }
        luecke
    }

    /// Der Tablet-Port ließ sich nicht binden oder der Server endete. `lauf`
    /// ist die Nummer aus [`Self::lan_start`]: Die Meldung eines Tasks, der
    /// inzwischen gestoppt oder abgelöst wurde, wird verworfen — sonst
    /// stünde nach „Stoppen" ein roter Balken über einer stehenden App.
    pub fn lan_fehler(&self, lauf: u64, grund: &str) {
        let mut lage = self.lan_lage.lock().unwrap();
        if lage.lauf == lauf {
            lage.fehler = Some(grund.to_string());
        }
    }

    /// Die Übertragung wurde gestoppt: Es gibt nichts mehr zu melden.
    pub fn lan_gestoppt(&self) {
        let mut lage = self.lan_lage.lock().unwrap();
        *lage = LanLage {
            lauf: lage.lauf + 1,
            ..LanLage::default()
        };
    }

    /// Hinweis fürs Dashboard, wenn der Tablet-Server nicht läuft, obwohl
    /// die Übertragung es soll — sonst sähe man das nur im Log, und die
    /// Tablets im Hallennetz blieben still ohne Verbindung.
    pub fn lan_hinweis(&self) -> Option<String> {
        self.lan_lage.lock().unwrap().fehler.clone()
    }

    /// Hinweis fürs Dashboard, wenn ein anderer PC dieses Turnier in der
    /// Cloud hält.
    pub fn cloud_hinweis(&self) -> Option<&'static str> {
        self.cloud_lage.lock().unwrap().meldung(now_ms())
    }

    /// Warnung wegklicken (aus dem Dashboard).
    pub fn clear_print_warning(&self) {
        *self.print_warning.write().unwrap() = None;
    }

    /// Hält die automatische Feldvergabe an oder gibt sie wieder frei —
    /// nur im Laufzeit-Zustand. Wer die Pause dauerhaft setzt (TL-Web,
    /// Desktop-Knopf), geht über [`Self::persist_auto_assign_pause`].
    pub fn set_auto_assign_paused(&self, paused: bool) {
        *self.auto_assign_paused.write().unwrap() = paused;
    }

    /// Übernimmt die gespeicherte Pause samt Turnierbezug — beim Start der
    /// Übertragung aus der Config und nach jedem Umschalten (TL-Web, PC).
    ///
    /// Der Turnierbezug kommt **mit** (anders als bei der Sperrliste, deren
    /// Laufzeit-Turnier leer startet): Sonst übernähme der erste Snapshot
    /// nach einem Neustart jedes beliebige Turnier als „das eigene", und eine
    /// Pause vom Vortag hielte das neue Turnier an.
    pub fn load_auto_assign_pause(&self, paused: bool, tournament: &str) {
        *self.auto_assign_paused.write().unwrap() = paused;
        *self.auto_assign_paused_tournament.write().unwrap() = tournament.trim().to_string();
    }

    /// Setzt oder hebt die Pause der automatischen Feldvergabe **dauerhaft**
    /// — der eine gemeinsame Weg für das TL-Web (`SetAutoAssign`) und den
    /// Desktop-Knopf „Fortsetzen" (`set_auto_assign_paused`-Command).
    ///
    /// `schreibe` bekommt die Änderung als Funktion auf die Config und führt
    /// sie über den jeweils eigenen, gesperrten Schreibpfad aus (TL:
    /// `ServerCtx::mutate_app_config`, Desktop: `mutate_config`). Erst die
    /// Datei, dann der Arbeitsspeicher: Scheitert das Schreiben, bleibt der
    /// Laufzeit-Zustand unverändert — nie eine Pause, die nur im RAM steht
    /// und beim nächsten Start wieder verschwindet.
    ///
    /// Turnierbezug (Muster ADR 0044): aus dem Snapshot; ohne Snapshot (BTP
    /// noch nicht verbunden) der bisher gemerkte, sonst leer — den übernimmt
    /// dann der erste Snapshot.
    pub fn persist_auto_assign_pause<E>(
        &self,
        paused: bool,
        schreibe: impl FnOnce(&dyn Fn(&mut crate::config::AppConfig)) -> Result<(), E>,
    ) -> Result<(), E> {
        let tournament = self
            .snapshot_clone()
            .map(|s| s.tournament_name.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.auto_assign_paused_tournament());
        let anwenden = |cfg: &mut crate::config::AppConfig| {
            cfg.auto_assign_paused = paused;
            cfg.auto_assign_paused_tournament = if paused {
                tournament.clone()
            } else {
                String::new()
            };
        };
        schreibe(&anwenden)?;
        self.load_auto_assign_pause(paused, &tournament);
        Ok(())
    }

    /// Turnier, an das die Pause gebunden ist (leer = noch keins).
    pub fn auto_assign_paused_tournament(&self) -> String {
        self.auto_assign_paused_tournament.read().unwrap().clone()
    }

    /// Bindet die Pause an ein Turnier und lässt sie beim Wechsel verfallen
    /// (Muster ADR 0044). Ein **leerer** Name ändert nichts — den liefert der
    /// Snapshot, bevor BTP den Turniernamen kennt.
    ///
    /// Die Config wird hier bewusst NICHT angefasst: Sie trägt dann noch die
    /// Pause des alten Turniers, die beim nächsten Start geladen und beim
    /// ersten Snapshot des neuen Turniers wieder verworfen wird. Ohne
    /// Snapshot vergibt die Automatik ohnehin nichts.
    pub fn bind_auto_assign_pause(&self, tournament: &str) {
        let neu = tournament.trim();
        if neu.is_empty() {
            return;
        }
        let mut gemerkt = self.auto_assign_paused_tournament.write().unwrap();
        if gemerkt.as_str() == neu {
            return;
        }
        if !gemerkt.is_empty() {
            let mut paused = self.auto_assign_paused.write().unwrap();
            if *paused {
                tracing::info!(
                    "Turnierwechsel ({} → {}): Pause der automatischen Vergabe verfällt",
                    gemerkt,
                    neu
                );
                *paused = false;
            }
        }
        *gemerkt = neu.to_string();
    }

    /// Ist die automatische Feldvergabe gerade angehalten?
    pub fn auto_assign_paused(&self) -> bool {
        *self.auto_assign_paused.read().unwrap()
    }

    /// Hält einen Nachruf am Meeting Point fest und liefert seine Stufe.
    ///
    /// Je Spiel **und Partei**: Die eine kann längst da sein, während die
    /// andere fehlt. Der erste Nachruf ist der zweite Aufruf, jeder weitere
    /// der dritte und letzte — dieselbe Staffelung wie in der
    /// Desktop-Oberfläche, aber an einer Stelle gezählt, damit beide Wege
    /// dieselbe Ansage erzeugen.
    pub fn note_prep_call(&self, match_id: i64, side: &str) -> u8 {
        let mut g = self.prep_call_stages.write().unwrap();
        // Beschränken: Vorbereitungs-Aufrufe werden zwar aufgeräumt, wenn der
        // Aufruf zurückgenommen wird, aber ein langes Turnier soll die Liste
        // auch dann nicht unbegrenzt wachsen lassen.
        if g.len() > 500 {
            g.clear();
        }
        let entry = g.entry((match_id, side.to_string())).or_insert(1);
        *entry = (*entry + 1).min(3);
        *entry
    }

    /// Höchste bisher gesprochene Nachruf-Stufe eines Spiels (0 = keiner).
    ///
    /// Die Turnierleitungs-Seite braucht sie, um einen Doppeltipp von einem
    /// bewussten zweiten Nachruf zu unterscheiden.
    pub fn prep_calls_made(&self, match_id: i64) -> u8 {
        self.prep_call_stages
            .read()
            .unwrap()
            .iter()
            .filter(|((mid, _), _)| *mid == match_id)
            .map(|(_, stage)| *stage)
            .max()
            .unwrap_or(0)
    }

    /// Legt die Datei fest, in der die von Hand gesetzten Spielorte liegen,
    /// und liest sie ein.
    ///
    /// Getrennt vom Konstruktor, weil `TabletState` sein Datenverzeichnis
    /// nicht kennt — es kommt beim Start der Übertragung vom Tauri-Handle.
    /// Fehlt die Datei oder ist sie unlesbar, bleibt es leer (kein Fehler);
    /// beim ersten Setzen entsteht sie neu.
    pub fn use_manual_hall_file(&self, path: &std::path::Path) {
        let geladen: HashMap<i64, String> = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        *self.manual_halls.write().unwrap() = geladen;
        let _ = self.manual_halls_path.set(path.to_path_buf());
    }

    /// Schreibt die Spielorte, falls eine Datei dafür bekannt ist.
    fn save_manual_halls(&self, halls: &HashMap<i64, String>) {
        let Some(path) = self.manual_halls_path.get() else {
            return;
        };
        if let Ok(text) = serde_json::to_string(halls) {
            // Ein Schreibfehler darf die Aktion nicht scheitern lassen: Der
            // Ort gilt zur Laufzeit, nur der Neustart verlöre ihn.
            let _ = std::fs::write(path, text);
        }
    }

    /// Gibt einem Spiel von Hand eine Halle; leerer Name nimmt sie zurück.
    ///
    /// Gibt zurück, ob sich etwas geändert hat — der Anzeige-Zustand soll nur
    /// dann eine neue Revision bekommen, wenn wirklich etwas anders ist.
    pub fn set_manual_hall(&self, match_id: i64, hall: &str) -> bool {
        let hall = hall.trim();
        let mut g = self.manual_halls.write().unwrap();
        let geaendert = if hall.is_empty() {
            g.remove(&match_id).is_some()
        } else {
            // Deckel gegen unbegrenztes Wachsen über ein langes Turnier. 2000
            // Einträge sind mehr als jedes Turnier an Spielen hat.
            if g.len() > 2000 {
                g.clear();
            }
            g.insert(match_id, hall.to_string()).as_deref() != Some(hall)
        };
        if geaendert {
            self.save_manual_halls(&g);
        }
        geaendert
    }

    /// Die von Hand gesetzte Halle eines Spiels, falls es eine gibt.
    pub fn manual_hall(&self, match_id: i64) -> Option<String> {
        self.manual_halls.read().unwrap().get(&match_id).cloned()
    }

    /// Alle Handzuweisungen — für den Aufbau des Anzeige-Zustands, damit
    /// nicht je Spiel einzeln gesperrt werden muss.
    pub fn manual_halls(&self) -> HashMap<i64, String> {
        self.manual_halls.read().unwrap().clone()
    }

    /// Vergisst die Nachruf-Stufen eines Spiels — beim Zurücknehmen des
    /// Vorbereitungs-Aufrufs, damit ein erneuter Aufruf wieder von vorn
    /// beginnt.
    pub fn forget_prep_calls(&self, match_id: i64) {
        self.prep_call_stages
            .write()
            .unwrap()
            .retain(|(mid, _), _| *mid != match_id);
    }

    /// Kennung **dieses Programmlaufs** — Teil der Fassungs-Marke des
    /// Anzeige-Zustands.
    ///
    /// Die Revision beginnt nach einem Neustart der App wieder bei 1. Ein
    /// Gerät mit gemerkter Fassung „1" bekäme sonst „unverändert" auf einen
    /// völlig anderen Turnierstand und arbeitete auf einem Plan von vorhin.
    ///
    /// Bewusst **kein Feld**: `TabletState` wird über `Default` erzeugt, und
    /// eine dort genullte Kennung wäre über Neustarts hinweg dieselbe —
    /// genau das, was sie verhindern soll.
    pub fn process_tag(&self) -> u64 {
        static TAG: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        *TAG.get_or_init(now_ms)
    }

    /// Die Revision des Anzeige-Zustands zu diesem Fingerabdruck.
    ///
    /// Zählt **nur** hoch, wenn sich der Fingerabdruck geändert hat. Damit
    /// erkennt ein abrufendes Gerät „nichts Neues" und der Turnier-PC einen
    /// Tipp, der auf einem überholten Stand beruht. Die Zählung lebt hier,
    /// weil LAN-Server und Relay-Weg dieselbe Zahl meinen müssen.
    pub fn tl_revision(&self, fingerprint: &str) -> u64 {
        let mut g = self.tl_state_rev.write().unwrap();
        if g.1 != fingerprint {
            g.0 += 1;
            g.1 = fingerprint.to_string();
        }
        g.0
    }

    /// Sind auf diesem Feld schon Punkte gefallen?
    ///
    /// Antwort auf die Frage „sind die Spieler da?" — und damit der Riegel
    /// vor dem Aufruf-Timer: Wird gespielt, ist er gegenstandslos. Der Stand
    /// des Zähltabletts zählt, weil er dem BTP-Stand voraus ist.
    pub fn points_scored(&self, court_id: i64, match_id: i64) -> bool {
        self.courts
            .read()
            .unwrap()
            .get(&court_id)
            .filter(|s| s.match_id == match_id)
            .is_some_and(|s| s.sets.iter().any(|(a, b)| *a > 0 || *b > 0))
    }

    /// Wie viele Aufrufe für dieses Spiel schon **gesprochen** wurden
    /// (0 = noch keiner; nach oben offen, siehe „Aufrufe unbegrenzt").
    ///
    /// `0` heißt: noch keiner. Das ist nicht dasselbe wie „Stufe 1" — auf dem
    /// Feld zu stehen ist noch kein gesprochener Aufruf, und der erste Druck
    /// auf „Aufrufen" in der Desktop-Übersicht ist genau dieser schlichte
    /// erste. Diese Unterscheidung ist der Grund, warum hier Aufrufe gezählt
    /// werden und keine Stufen: Sonst liefe die gemeinsame Zählung der
    /// Desktop-Oberfläche dauerhaft um eins voraus.
    ///
    /// Steht auf dem Feld inzwischen ein anderes Spiel, gilt die alte Zählung
    /// nicht mehr.
    pub fn calls_made(&self, court_id: i64, match_id: i64) -> u8 {
        match self.call_stages.read().unwrap().get(&court_id) {
            Some((known, made, _)) if *known == match_id => *made,
            _ => 0,
        }
    }

    /// Hält einen **erneuten** Aufruf fest und liefert die gesprochene Stufe.
    ///
    /// Für die Turnierleitungs-Seite, die nur „noch einmal" weiß. Sie zeigt
    /// als erfolgte Stufe `max(1, calls_made)` und bietet die nächste an —
    /// die Rechnung hier muss dazu passen. `at_least` hebt auf die zeitlich
    /// fällige Stufe an.
    ///
    /// `unlimited` (Option „Aufrufe unbegrenzt", Feldtest 17.08.2026):
    /// `true` lässt den Zähler über den dritten Aufruf hinaus ehrlich
    /// weiterlaufen (4, 5, …). `false` behält den alten Deckel bei 3 —
    /// host-seitig, damit ein Turnier ohne die Option sich nicht allein
    /// auf das Client-Gating verlassen muss (Review 17.08.2026);
    /// zurückgedreht wird dabei trotzdem nie.
    ///
    /// `sides` ist die Parteien-Maske des Aufrufs
    /// ([`SIDE_BOTH`]/[`SIDE_TEAM1`]/[`SIDE_TEAM2`]). Die Stufe steigt nur,
    /// wenn eine der gerufenen Parteien auf der aktuellen Stufe **schon
    /// einmal** gerufen wurde — „Partei A rufen, dann Partei B rufen" ist
    /// damit eine Runde und zählt einmal, „zweimal Partei A" sind zwei
    /// (Spec tl-liste-vereinfachen E1).
    pub fn note_court_call_at_least(
        &self,
        court_id: i64,
        match_id: i64,
        at_least: u8,
        sides: u8,
        unlimited: bool,
    ) -> u8 {
        let mut g = self.call_stages.write().unwrap();
        let entry = g.entry(court_id).or_insert((match_id, 0, 0));
        // Anderes Spiel auf dem Feld: von vorn, sonst erbte es die Aufrufe
        // seines Vorgängers und stünde sofort als dritter Aufruf da.
        if entry.0 != match_id {
            *entry = (match_id, 0, 0);
        }
        let vorher = entry.1;
        // Neue Runde, sobald sich die gerufenen Parteien mit den auf dieser
        // Stufe bereits gerufenen überschneiden — oder wenn überhaupt noch
        // nichts gerufen wurde (dann ist dieser Aufruf der zweite, denn auf
        // dem Feld zu stehen war der erste). Ab Stufe 4 spricht das
        // Ansage-Gerät die schlichte Feld-Ansage ohne Stufenwort
        // (`AnnounceJobPlayer`).
        if entry.1 == 0 || entry.2 & sides != 0 {
            entry.1 = entry.1.max(1).saturating_add(1);
            entry.2 = 0;
        }
        entry.1 = entry.1.max(at_least);
        if !unlimited {
            // Ohne die Option gilt der alte Deckel bei 3 — aber nie unter
            // einen Stand zurück, den ein Gerät MIT der Option schon
            // erreicht hat (zwei Geräte, verschiedene Profile).
            entry.1 = entry.1.min(vorher.max(3));
        }
        entry.2 |= sides;
        entry.1
    }

    /// Wie [`Self::note_court_call_at_least`] ohne zeitliche Untergrenze,
    /// für beide Parteien.
    pub fn note_court_call(&self, court_id: i64, match_id: i64, unlimited: bool) -> u8 {
        self.note_court_call_at_least(court_id, match_id, 0, SIDE_BOTH, unlimited)
    }

    /// Hält fest, dass eine bestimmte Stufe **gesprochen wurde**.
    ///
    /// Der Gegenpart zu [`Self::note_court_call_at_least`]: Dort weiß der
    /// Aufrufer nur „noch einmal", hier weiß er genau, was in der Halle
    /// erklang. Die Desktop-Übersicht rechnet ihre Stufe selbst aus — würde
    /// sie stattdessen hochzählen lassen, liefe die gemeinsame Zählung ihr
    /// dauerhaft um eins voraus.
    ///
    /// Der Desktop-Aufruf gilt **immer beiden Parteien** — die Runde ist
    /// damit voll, ein anschließender Partei-Aufruf von der TL-Seite
    /// eröffnet also die nächste Stufe.
    ///
    /// Zurückgedreht wird nie: Zwei Geräte können sich überholen.
    pub fn reached_court_call(&self, court_id: i64, match_id: i64, stage: u8) -> u8 {
        let mut g = self.call_stages.write().unwrap();
        let entry = g.entry(court_id).or_insert((match_id, 0, 0));
        if entry.0 != match_id {
            *entry = (match_id, 0, 0);
        }
        // Kein Deckel bei 3: Steht der geteilte Zähler durch „Aufrufe
        // unbegrenzt" schon höher, drückte `min(3)` ihn zurück — genau das
        // verbietet der Satz unten.
        entry.1 = entry.1.max(stage);
        entry.2 = SIDE_BOTH;
        entry.1
    }

    /// Gibt den Anspruch auf ein Feld sofort wieder frei.
    ///
    /// Nötig, wenn der Schreibvorgang fehlschlägt oder das Feld gleich wieder
    /// geräumt wird — sonst bliebe es bis zum Ablauf der Frist blockiert, und
    /// wer seine eigene Zuweisung zurücknimmt, käme an sein Feld nicht mehr
    /// heran.
    pub fn release_court_claim(&self, court_id: i64) {
        self.pending_assign.write().unwrap().remove(&court_id);
    }

    /// Die noch gültigen Reservierungen als `(Feld, Spiel)`.
    pub fn reserved_courts(&self, now_ms: u64) -> Vec<(i64, i64)> {
        let mut pending = self.pending_assign.write().unwrap();
        Self::drop_stale_reservations(&mut pending, now_ms);
        let mut out: Vec<(i64, i64)> = pending.iter().map(|(c, (m, _))| (*c, *m)).collect();
        out.sort_unstable();
        out
    }

    /// Wirft abgelaufene Reservierungen weg.
    ///
    /// Abgelaufen ist auch, was in der **Zukunft** liegt: Eine rückwärts
    /// gestellte Uhr (Zeitumstellung, Zeitabgleich) machte sonst aus jeder
    /// Reservierung eine ewige, weil die Differenz auf null gesättigt würde.
    fn drop_stale_reservations(pending: &mut HashMap<i64, (i64, u64)>, now_ms: u64) {
        pending.retain(|_, (_, ts)| *ts <= now_ms && now_ms - *ts < RESERVATION_TTL_MS);
    }

    /// Räumt Reservierungen weg, die der BTP-Stand inzwischen bestätigt hat.
    ///
    /// Wird im Abfrage-Takt aufgerufen: Sobald das Spiel wirklich auf dem
    /// Feld steht, hat die Reservierung ihren Zweck erfüllt.
    pub fn release_confirmed_reservations(&self) {
        let guard = self.snapshot.read().unwrap();
        let Some(snap) = guard.as_ref() else { return };
        self.pending_assign
            .write()
            .unwrap()
            .retain(|court, (m, _)| {
                !snap
                    .matches
                    .iter()
                    .any(|x| x.id == *m && x.court_id == Some(*court))
            });
    }

    /// Antwort eines schon ausgeführten Vorgangs, falls noch bekannt.
    /// `fingerprint` beschreibt die Aktion. Er wird mitgeprüft, damit eine
    /// zufällig oder böswillig wiederverwendete Kennung nicht die
    /// Erfolgsmeldung eines ganz anderen Vorgangs bekommt — die zweite
    /// Aktion würde sonst nie ausgeführt und trotzdem als erledigt gemeldet.
    pub fn remembered_result(
        &self,
        op_id: &str,
        fingerprint: &str,
        now_ms: u64,
    ) -> Option<relay_proto::TlResponse> {
        let mut ops = self.recent_ops.write().unwrap();
        Self::drop_stale_ops(&mut ops, now_ms);
        ops.get(op_id)
            .filter(|(_, fp, _)| fp == fingerprint)
            .map(|(_, _, resp)| resp.clone())
    }

    /// Hält das Ergebnis eines Vorgangs fest, damit eine Wiederholung
    /// dieselbe Antwort bekommt, statt erneut zu schreiben.
    pub fn remember_result(
        &self,
        op_id: &str,
        fingerprint: &str,
        response: relay_proto::TlResponse,
        now_ms: u64,
    ) {
        let key = op_id.trim();
        // Leere und übermäßig lange Kennungen gar nicht erst behalten: Der
        // Wert kommt von außen, und der Turnier-PC soll sich davon nicht den
        // Arbeitsspeicher füllen lassen.
        if key.is_empty() || key.len() > MAX_OP_ID_LEN {
            return;
        }
        let mut ops = self.recent_ops.write().unwrap();
        Self::drop_stale_ops(&mut ops, now_ms);
        if ops.len() >= MAX_REMEMBERED_OPS && !ops.contains_key(key) {
            // Voll: den ältesten Eintrag weichen lassen. Die Erinnerung ist
            // eine Bequemlichkeit gegen Doppeltipps, kein Gedächtnis, für das
            // es sich zu wachsen lohnte.
            if let Some(oldest) = ops
                .iter()
                .min_by_key(|(_, (ts, _, _))| *ts)
                .map(|(k, _)| k.clone())
            {
                ops.remove(&oldest);
            }
        }
        ops.insert(key.to_string(), (now_ms, fingerprint.to_string(), response));
    }

    /// Wie viele Vorgänge gerade erinnert werden (Tests und Diagnose).
    pub fn remembered_op_count(&self) -> usize {
        self.recent_ops.read().unwrap().len()
    }

    fn drop_stale_ops(
        ops: &mut HashMap<String, (u64, String, relay_proto::TlResponse)>,
        now_ms: u64,
    ) {
        // Wie bei den Reservierungen gilt auch ein Zeitstempel aus der
        // Zukunft als abgelaufen (rückwärts gestellte Uhr).
        ops.retain(|_, (ts, _, _)| *ts <= now_ms && now_ms - *ts < OP_MEMORY_MS);
    }

    /// Zieht den laufenden Spielstand eines Spiels auf ein anderes Feld um.
    ///
    /// Nötig, wenn die Turnierleitung ein **laufendes** Spiel umhängt: Der
    /// Stand hängt am Feld, nicht am Spiel. Ohne den Umzug zeigte das neue
    /// Feld 0:0 und das alte den stehengebliebenen Stand — auf dem
    /// Court-Monitor wie im Liveticker, und ein neu verbundenes Zähltablett
    /// finge bei null an.
    ///
    /// Das Tablet selbst wandert **nicht** mit: Es bleibt an seinem Feld.
    /// Übertragen wird nur, was zum Spiel gehört (Satzstand und gespiegelter
    /// Spielzustand), nicht der Gerätezustand (Verbindung, Akku, Meldungen).
    pub fn move_match_score(&self, from_court_id: i64, to_court_id: i64, match_id: i64) {
        {
            let mut courts = self.courts.write().unwrap();
            // Nur umziehen, wenn das Quellfeld wirklich dieses Spiel zählt —
            // sonst überschriebe ein verspäteter Aufruf einen fremden Stand.
            let Some(sets) = courts
                .get(&from_court_id)
                .filter(|s| s.match_id == match_id)
                .map(|s| s.sets.clone())
            else {
                return;
            };
            let target = courts.entry(to_court_id).or_insert(CourtSession {
                match_id,
                sets: Vec::new(),
                connected: false,
                battery: None,
                injury: false,
                official: false,
                ruf_ruecknahme_offen: false,
            });
            target.match_id = match_id;
            target.sets = sets;
            // Das Quellfeld verliert Spiel und Stand, behält aber sein
            // Tablet (Verbindung, Akku) — dort steht ja weiterhin ein Gerät.
            if let Some(src) = courts.get_mut(&from_court_id) {
                src.match_id = 0;
                src.sets = Vec::new();
                src.injury = false;
                src.official = false;
                // Das Spiel ist weg — eine offene Rücknahme galt ihm.
                src.ruf_ruecknahme_offen = false;
            }
        }
        // Den gespiegelten Spielzustand (Aufschlag, Pause) mitnehmen, damit
        // ein Tablett am neuen Feld dort weiterzählen kann, wo aufgehört
        // wurde.
        let mirrored = self.court_state.write().unwrap().remove(&from_court_id);
        if let Some(state) = mirrored {
            self.court_state.write().unwrap().insert(to_court_id, state);
        }
        // Die Ballzahl gehört zum Spiel und zieht mit ihm um.
        let baelle = self.court_shuttles.write().unwrap().remove(&from_court_id);
        match baelle {
            Some(b) => self.court_shuttles.write().unwrap().insert(to_court_id, b),
            None => self.court_shuttles.write().unwrap().remove(&to_court_id),
        };
        // Die Herkunft zieht mit um — sonst gälte ein Cloud-Zustand am
        // Zielfeld als LAN-Zustand und ginge als Echo an den Relay zurück.
        let quelle = self
            .court_state_quelle
            .write()
            .unwrap()
            .remove(&from_court_id);
        if let Some(q) = quelle {
            self.court_state_quelle
                .write()
                .unwrap()
                .insert(to_court_id, q);
        }
        // Die Anzeige-Fassung zieht mit um — sonst zeigte das Zielfeld
        // Aufschlag und Pause des Vorgängers (bzw. gar nichts).
        let schlank = self
            .display_court_state
            .write()
            .unwrap()
            .remove(&from_court_id);
        if let Some(state) = schlank {
            self.display_court_state
                .write()
                .unwrap()
                .insert(to_court_id, state);
        }
        // Synchron (Spec monitor-livestand-push, S2): Ein Feldwechsel ist
        // kein Ballwechsel, sondern ein seltener Eingriff — und ginge er bei
        // einem Absturz verloren, stünde der Stand beim Neustart auf dem
        // falschen Feld.
        self.mark_scores_dirty();
        self.flush_scores();
        // Der Stand wandert von Quell- auf Zielfeld — BEIDE Anzeigen sind
        // betroffen (Quellfeld wird leer, Zielfeld zeigt den Stand). Sonst
        // hinge jeder TV bis zu seinem nächsten Poll (A1, ADR 0016). Erst hier,
        // nachdem alle Schreib-Guards gefallen sind (wie `record_score`).
        self.notify_monitor(from_court_id);
        self.notify_monitor(to_court_id);
    }

    pub fn clear_court(&self, court_id: i64) {
        self.courts.write().unwrap().remove(&court_id);
        // Gespiegelten Spielstand löschen, sonst bekäme ein nach dem Ergebnis
        // neu/ersatzweise verbundenes Tablet via StateRestore kurz den BEENDETEN
        // Stand (Render-Blitz, im schmalen Fenster sogar Doppel-Submit). Wird nur
        // nach Ergebnis-Submit aufgerufen (nicht beim Disconnect), daher bleibt
        // der Crash-Restore eines laufenden Spiels unberührt.
        self.court_state.write().unwrap().remove(&court_id);
        self.display_court_state.write().unwrap().remove(&court_id);
        self.court_shuttles.write().unwrap().remove(&court_id);
        self.court_state_quelle.write().unwrap().remove(&court_id);
        // Eine noch offene Vormerkung gehört zum Spiel, das hier gerade
        // beendet wurde. Bliebe sie stehen, wies die nächste Zuweisung auf
        // dieses Feld mit „hat gerade jemand anderes belegt" ab — obwohl es
        // sichtbar leer ist.
        self.release_court_claim(court_id);
        // Entfernten Stand auch aus der Datei nehmen — **synchron** (Spec
        // monitor-livestand-push, S2): Die Räumung folgt dem Ergebnis, und
        // ein danach neu verbundenes Tablet darf den beendeten Stand nicht
        // aus der Datei zurückbekommen.
        self.mark_scores_dirty();
        self.flush_scores();
        // Match-Räumung ist am Monitor sichtbar (Feld wird leer) → anstoßen.
        self.notify_monitor(court_id);
    }

    /// Hinterlegt einen Walkover-Vorschlag. Je EntryID gibt es höchstens
    /// einen – ein erneuter für dieselbe Mannschaft ersetzt den alten.
    pub fn add_walkover_proposal(&self, proposal: WalkoverProposal) {
        let mut list = self.walkovers.write().unwrap();
        list.retain(|p| p.entry_id != proposal.entry_id);
        list.push(proposal);
    }

    /// Alle offenen Walkover-Vorschläge.
    pub fn walkover_proposals(&self) -> Vec<WalkoverProposal> {
        self.walkovers.read().unwrap().clone()
    }

    /// Entfernt einen Walkover-Vorschlag (umgesetzt oder verworfen).
    pub fn remove_walkover_proposal(&self, id: &str) {
        self.walkovers.write().unwrap().retain(|p| p.id != id);
    }

    /// Nimmt einen Vorschlag **beanspruchend** heraus: Nur der erste Aufruf
    /// bekommt ihn, jeder weitere geht leer aus.
    ///
    /// Das ist der Anspruch für die kampflose Wertung. Zwei gleichzeitig
    /// tippende Turnierleitungs-Geräte schrieben sonst beide dieselben
    /// Wertungen nach BTP. Ging danach gar nichts durch, legt der Aufrufer
    /// ihn mit `add_walkover_proposal` zurück.
    pub fn take_walkover_proposal(&self, id: &str) -> Option<WalkoverProposal> {
        let mut list = self.walkovers.write().unwrap();
        let pos = list.iter().position(|p| p.id == id)?;
        Some(list.remove(pos))
    }

    /// Noch nicht gespielte Matches einer Mannschaft (per EntryID) – die
    /// Kandidaten für eine kampflose Wertung nach deren Aufgabe. Nur Spiele
    /// mit bereits feststehendem Gegner; offene KO-Plätze bleiben außen vor.
    pub fn walkover_candidates(&self, entry_id: i64) -> Vec<WalkoverCandidate> {
        if entry_id == 0 {
            return Vec::new();
        }
        let guard = self.snapshot.read().unwrap();
        let Some(snap) = guard.as_ref() else {
            return Vec::new();
        };
        snap.matches
            .iter()
            .filter(|m| m.status == MatchStatus::Scheduled)
            .filter_map(|m| {
                let retired_is_team1 = m.entry1_id == entry_id;
                if !retired_is_team1 && m.entry2_id != entry_id {
                    return None;
                }
                let opponent = if retired_is_team1 { &m.team2 } else { &m.team1 };
                if opponent.is_empty() {
                    return None; // Gegner steht noch nicht fest
                }
                Some(WalkoverCandidate {
                    match_id: m.id,
                    draw_id: m.draw_id,
                    planning_id: m.planning_id,
                    round_name: m.round_name.clone(),
                    opponent: opponent
                        .iter()
                        .map(|p| p.name.clone())
                        .collect::<Vec<_>>()
                        .join(" / "),
                    retired_is_team1,
                    shuttles: m.shuttles,
                })
            })
            .collect()
    }

    // ─────────────────────────── Spiele in Vorbereitung ───────────────────

    /// Hinterlegt einen „in Vorbereitung"-Aufruf. Je Match-ID gibt es
    /// höchstens einen. Erneut in dieselbe Halle gerufen, bleibt der erste
    /// Zeitpunkt stehen; in eine andere Halle ersetzt der Aufruf den alten
    /// (Spec `meetingpoint-spielbereit`, Entscheidung 4).
    pub fn add_preparation_call(&self, call: PreparationCall) {
        self.add_preparation_call_mit(call, false);
    }

    /// Wie [`add_preparation_call`](Self::add_preparation_call); `auto`
    /// markiert einen Aufruf der Aufruf-Automatik. Der Aufruf nimmt das Spiel
    /// aus dem Präfix der Warteliste (ADR 0077): Unter Gerufenen zählt nur
    /// der Aufruf-Rang, „nach oben gezogen" hieß „als Nächstes gerufen" —
    /// und nach einer Rücknahme steht es wieder auf seinem BTP-Platz.
    pub fn add_preparation_call_mit(&self, call: PreparationCall, auto: bool) {
        let match_id = call.match_id;
        self.preparation_calls.call_mit(call, auto);
        self.queue_order.remove(match_id);
    }

    /// Bindet die Aufrufe ans Turnier des Snapshots (vor `auto_assign`, ADR
    /// 0071) und ordnet eine Altdatei einmal nach dem **bisherigen**
    /// Vergabe-Schlüssel (ADR 0077) — vor `reconcile_queue_order`, solange
    /// der Präfix der Gerufenen noch steht.
    pub fn binde_meetingpoint(&self, snapshot: &BtpSnapshot) {
        let schluessel = self.turnier_schluessel(snapshot);
        self.preparation_calls.set_tournament(&schluessel);
        // Den Präfix VOR der Ordnung laden: Im ersten Abruf nach dem Start
        // läuft `set_snapshot` erst später — ohne das sähe die Migration
        // keinen einzigen Präfix-Rang und ordnete still falsch
        // (Review-Fund 08.11.2026). Idempotent.
        self.queue_order.set_tournament(&schluessel);
        self.preparation_calls.ordne_einmalig(|id| {
            snapshot
                .matches
                .iter()
                .find(|m| m.id == id)
                .map(|m| crate::tablet::assign::sort_key_for(m, None, &self.queue_order))
                // Unbekannte Spiele ans Ende (`None` < `Some` umgekehrt).
                .map_or((1u8, None), |k| (0u8, Some(k)))
        });
    }

    /// Alle aktiven „in Vorbereitung"-Aufrufe in Aufrufreihenfolge. Spiele,
    /// die gerade auf dem Feld stehen, zählen nicht (ihr Aufruf ruht).
    pub fn preparation_calls(&self) -> Vec<PreparationCall> {
        self.preparation_calls.active_calls()
    }

    /// Entfernt den Aufruf eines Matches (zurückgenommen).
    pub fn remove_preparation_call(&self, match_id: i64) {
        self.preparation_calls.retract(match_id);
        // Rotations-Zuteilungen des Aufrufs sofort freigeben (ADR 0080);
        // Hand- und BTP-Einteilungen bleiben. Das Nachrücken der frei
        // gewordenen Person geschieht im nächsten Sync-Takt.
        if let Some(m) = self.snapshot_match(match_id) {
            if m.status == crate::btp::model::MatchStatus::Scheduled {
                use crate::tablet::officials::OfficialRole;
                self.officials
                    .rotation_freigeben(match_id, OfficialRole::Sr, m.official1_id);
                self.officials
                    .rotation_freigeben(match_id, OfficialRole::Ar, m.official2_id);
            }
        }
    }

    /// Der Meetingpoint-Speicher (Tests, Sync-Frühbindung).
    pub fn meetingpoint_store(&self) -> &crate::tablet::meetingpoint::MeetingpointStore {
        &self.preparation_calls
    }

    /// Strikter Modus: Feld frei ohne spielbereite Partie seit (Unix-ms).
    pub fn mp_idle_since(&self) -> Option<u64> {
        *self.mp_idle_since.read().unwrap()
    }

    /// Setzt bzw. löscht die Leerlauf-Marke; ein bestehender Zeitpunkt bleibt.
    pub fn set_mp_idle(&self, idle: bool, now: u64) {
        let mut g = self.mp_idle_since.write().unwrap();
        match (idle, *g) {
            (true, None) => *g = Some(now),
            (false, Some(_)) => *g = None,
            _ => {}
        }
    }

    /// Ablage-Datei der Vorbereitungs-Aufrufe setzen (beim App-Start).
    pub fn set_meetingpoint_path(&self, path: std::path::PathBuf) {
        self.preparation_calls.set_path(path);
    }

    /// Gleicht die Aufrufe mit dem BTP-Stand ab und stempelt die aktiven in
    /// den Snapshot. Spiele auf dem Feld parken ihren Aufruf; wird ein Spiel
    /// bestätigt wieder vom Feld genommen, lebt er wieder auf. Beendete,
    /// verschwundene oder nicht mehr gepaarte Spiele verlieren ihn — so
    /// bleiben keine Geister-Aufrufe stehen. Für jeden aktiven Aufruf werden
    /// die transienten Felder `preparation_call_ts` und `preparation_hall`
    /// des zugehörigen Matches gesetzt.
    pub fn apply_preparation_calls(&self, snapshot: &mut BtpSnapshot) {
        self.binde_meetingpoint(snapshot);
        // Gelöschte Aufrufe vergessen auch ihre Nachruf-Stufen — sonst erbte
        // ein späterer neuer Aufruf desselben Spiels „Dritter Aufruf".
        for match_id in self.preparation_calls.reconcile(snapshot) {
            self.forget_prep_calls(match_id);
        }
        // Wer anderswo auf dem Feld steht, ist hier ausgecheckt; wen BTP
        // ersetzt hat, ebenso (Spec `meetingpoint-spielbereit`, Nr. 4).
        let feld = crate::tablet::meetingpoint::auf_dem_feld(self, snapshot);
        let sr = crate::tablet::meetingpoint::sr_fingerabdruecke(self, snapshot);
        self.preparation_calls
            .bereinige_checkins(snapshot, &feld, &sr);
        for (rang, call) in self.preparation_calls.active_calls().iter().enumerate() {
            // Hallenname aus der LocationID auflösen (None → kein Halleneintrag).
            let hall = call.location_id.and_then(|lid| {
                snapshot
                    .locations
                    .iter()
                    .find(|l| l.id == lid)
                    .map(|l| l.name.clone())
            });
            if let Some(m) = snapshot.matches.iter_mut().find(|m| m.id == call.match_id) {
                m.preparation_call_ts = Some(call.called_at_ms);
                m.preparation_call_rank = Some(rang);
                m.preparation_hall = hall;
            }
        }

        // Von Hand gesetzte Spielorte genauso einstempeln — **ohne**
        // Aufruf-Zeitstempel: Einen Ort festzulegen ist kein Aufruf, sonst
        // meldete der Liveticker „vor X Min gerufen" für ein Spiel, nach dem
        // niemand gerufen hat. Ein echter Aufruf für dieselbe Partie hat
        // Vorrang; er hat die Halle oben schon gesetzt.
        //
        // Damit erreicht die Angabe den Hallenfilter des Livetickers
        // (`display=next&halle=…`) — bis hierher blieb er leer, sobald ein
        // Turnier seine Aufrufe über BTP statt über bts-light machte.
        let manual = self.manual_halls.read().unwrap();
        for (match_id, hall) in manual.iter() {
            let Some(m) = snapshot.matches.iter_mut().find(|m| m.id == *match_id) else {
                continue;
            };
            if m.preparation_hall.is_some() || m.status != MatchStatus::Scheduled {
                continue;
            }
            // In BTPs Schreibweise, damit der Filter greift.
            let name = snapshot
                .locations
                .iter()
                .find(|l| l.name.trim().eq_ignore_ascii_case(hall.trim()))
                .map(|l| l.name.trim().to_string())
                .unwrap_or_else(|| hall.trim().to_string());
            m.preparation_hall = Some(name);
        }
        drop(manual);

        // Automatisch vorverteilte Hallen als DRITTE Stufe einstempeln
        // (Spec `hallen-vorverteilung`, E7) — gleiche Regeln wie die
        // Hand-Hallen darüber (kein Aufruf-Zeitstempel, nur Scheduled,
        // BTP-Schreibweise), und durch die Block-Reihenfolge gilt der
        // Vorrang Aufruf > Hand > Auto von selbst. Damit sehen Spieler
        // ihre Halle früh im Liveticker (`display=next&halle=…`) und auf
        // den Hallen-Monitoren — genau der Zweck der Vorverteilung.
        for (match_id, hall) in self.auto_halls.halls() {
            let Some(m) = snapshot.matches.iter_mut().find(|m| m.id == match_id) else {
                continue;
            };
            if m.preparation_hall.is_some() || m.status != MatchStatus::Scheduled {
                continue;
            }
            let name = snapshot
                .locations
                .iter()
                .find(|l| l.name.trim().eq_ignore_ascii_case(hall.trim()))
                .map(|l| l.name.trim().to_string())
                .unwrap_or_else(|| hall.trim().to_string());
            m.preparation_hall = Some(name);
        }
    }

    /// Felder (CourtIDs) mit verbundenem Tablet – diese treiben ihren
    /// Live-Score selbst.
    pub fn active_courts(&self) -> Vec<i64> {
        self.courts
            .read()
            .unwrap()
            .iter()
            .filter(|(_, s)| s.connected)
            .map(|(c, _)| *c)
            .collect()
    }

    /// Überschreibt im Snapshot die Sätze jedes tablet-getriebenen Matches
    /// mit dem Tablet-Stand. So pusht die Liveticker-Pipeline den
    /// Tablet-Score statt BTPs veraltetem Poll-Wert. Greift, sobald eine
    /// Session zum selben Match einen Stand hat – BEWUSST OHNE
    /// `connected`-Prüfung: Ein kurzer WebSocket-Aussetzer (Router weg,
    /// Display gesperrt) oder ein App-Neustart (Stand aus `live-scores.json`
    /// wiederhergestellt, Tablet noch nicht zurück) darf den Liveticker
    /// nicht auf BTPs 0:0 zurückwerfen. `match_id == m.id` schützt gegen
    /// Match-Wechsel, `!is_empty()` gegen das Überschreiben mit Leerstand.
    pub fn apply_tablet_scores(&self, snapshot: &mut BtpSnapshot) {
        let courts = self.courts.read().unwrap();
        for m in &mut snapshot.matches {
            let Some(court_id) = m.court_id else {
                continue;
            };
            if let Some(session) = courts.get(&court_id) {
                if session.match_id == m.id && !session.sets.is_empty() {
                    m.sets = session.sets.clone();
                }
            }
        }
    }

    /// Felder-Übersicht für die Turnierleitung – je Court das aktuelle
    /// Match mit Live-Satzstand und Tablet-Status.
    /// Podien aller ausgespielten Disziplinen (Sieger-Monitor). Leitet aus dem
    /// aktuellen Snapshot ab (siehe `tablet::winners`).
    pub fn discipline_results(&self) -> Vec<crate::tablet::winners::DisciplineResult> {
        let guard = self.snapshot.read().unwrap();
        match guard.as_ref() {
            Some(snap) => crate::tablet::winners::discipline_results(snap),
            None => Vec::new(),
        }
    }

    /// Setzt die für die Siegerehrung gewählte Disziplin (`None` = nichts).
    pub fn set_winners_selection(&self, draw_id: Option<i64>) {
        *self.winners_selection.write().unwrap() = draw_id;
    }

    /// Aktuell für die Siegerehrung gewählte Disziplin (Draw-ID), falls eine.
    pub fn winners_selection(&self) -> Option<i64> {
        *self.winners_selection.read().unwrap()
    }

    /// Eine Freitext-Ansage ablegen (Master). `hall` leer = alle Hallen.
    /// Liefert die neue laufende ID.
    pub fn publish_freetext(&self, hall: String, text: String) -> u64 {
        // Längen begrenzen – konsistent mit dem Relay-Cap, kein Byte-Panic.
        let text: String = text.chars().take(1000).collect();
        let hall: String = hall.chars().take(128).collect();
        // ID monoton AUCH über einen Master-Neustart: auf mindestens die
        // aktuelle Uhrzeit (ms) heben. Sonst begännen die IDs nach Neustart
        // wieder klein und ein Slave mit gemerkter `lastId` verstummte, bis die
        // ID seinen Stand übersteigt.
        self.freetext_seq.fetch_max(now_ms(), Ordering::Relaxed);
        let id = self.freetext_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut g = self.freetext.write().unwrap();
        g.push(FreetextItem { id, hall, text });
        // Nur die letzten 50 behalten (Speicher beschränken).
        let len = g.len();
        if len > 50 {
            g.drain(0..len - 50);
        }
        id
    }

    /// Freitexte mit `id > since`, die für `hall` bestimmt sind. Eine leere
    /// Instanz-Halle (`hall`) bekommt ALLE; sonst die an „alle" oder an genau
    /// diese Halle gerichteten.
    pub fn freetext_since(&self, hall: &str, since: u64) -> Vec<FreetextItem> {
        let h = hall.trim();
        self.freetext
            .read()
            .unwrap()
            .iter()
            .filter(|f| f.id > since)
            .filter(|f| {
                let target = f.hall.trim();
                h.is_empty() || target.is_empty() || target.eq_ignore_ascii_case(h)
            })
            .cloned()
            .collect()
    }

    /// Legt einen Ansage-Auftrag ab und liefert seine laufende Nummer.
    ///
    /// Die Nummer wird — wie beim Freitext — mindestens auf die aktuelle
    /// Uhrzeit gehoben. Sonst begänne sie nach einem Neustart des Turnier-PCs
    /// wieder klein, und ein Gerät mit gemerkter Nummer verstummte, bis sie
    /// seinen Stand wieder überholt.
    pub fn publish_announce_job(&self, hall: String, kind: AnnounceJobKind, now_ms: u64) -> u64 {
        let hall: String = hall.chars().take(128).collect();
        self.announce_seq.fetch_max(now_ms, Ordering::Relaxed);
        let id = self.announce_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut g = self.announce_jobs.write().unwrap();
        g.push(AnnounceJob {
            id,
            hall,
            created_at_ms: now_ms,
            kind,
        });
        // Verfallene und überzählige Aufträge gleich hier wegräumen — sie
        // werden nie wieder gesprochen und müssen nicht mitwachsen.
        g.retain(|j| j.created_at_ms + ANNOUNCE_JOB_TTL_MS > now_ms);
        let len = g.len();
        if len > MAX_ANNOUNCE_JOBS {
            g.drain(0..len - MAX_ANNOUNCE_JOBS);
        }
        id
    }

    /// Erst-Ansage im Kern (Spec `ansage-im-browser`, E2): vergleicht die
    /// Feldbelegung dieses Stands mit der zuletzt gesehenen und legt je neu
    /// belegtem Feld einen Auftrag `court_assigned` ab. Liefert die Zahl der
    /// Aufträge.
    ///
    /// Nur der Master ruft das (Sync-Lauf, hinter dem Slave-Rücksprung) —
    /// ein Slave kennt dieselben Felder und erzeugte sonst eine zweite
    /// Ansage-Quelle.
    pub fn erst_ansage_pruefen(&self, snap: &BtpSnapshot, now_ms: u64) -> usize {
        use crate::tablet::erst_ansage::Feld;
        let belegt: HashMap<i64, i64> = snap
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt)
            .filter_map(|m| m.court_id.map(|c| (c, m.id)))
            .collect();
        let felder: Vec<Feld> = snap
            .court_infos
            .iter()
            .map(|c| Feld {
                court_id: c.id,
                match_id: belegt.get(&c.id).copied().unwrap_or(0),
                // Dieselbe Halle wie in der Feld-Übersicht (`location`), an
                // der sich der Hallenfilter der Desktop-Ansage bisher maß.
                hall: snap.court_location_name(c.id),
            })
            .collect();
        let neue =
            self.erst_ansage
                .lock()
                .unwrap()
                .vergleiche(&snap.tournament_name, &felder, now_ms);
        for f in &neue {
            self.publish_announce_job(
                f.hall.clone(),
                AnnounceJobKind::CourtAssigned {
                    court_id: f.court_id,
                    match_id: f.match_id,
                },
                now_ms,
            );
        }
        if !neue.is_empty() {
            tracing::info!("Erst-Ansage: {} Feld(er) neu belegt", neue.len());
        }
        neue.len()
    }

    /// Aufträge mit `id > since` für `hall`, die noch nicht verfallen sind.
    ///
    /// Eine leere Geräte-Halle bekommt ALLE (Einzelhallen-Betrieb); sonst die
    /// an „alle" oder an genau diese Halle gerichteten — dieselbe Regel wie
    /// beim Freitext.
    ///
    /// Nebenbei zählt der Abruf als Lebenszeichen der Halle: Wer abholt, ist
    /// ein Ansage-Gerät. Nur so kann die Turnierleitung erfahren, dass ihr
    /// Aufruf nirgends erklingt.
    ///
    /// `mit_auto` entscheidet über die Erst-Ansage `court_assigned`: Die
    /// Desktop-App am Master holt sie ab, ein LAN-Ansage-Slave nicht — der
    /// erkennt neue Spiele selbst (`MatchAnnouncer`) und sagte sonst doppelt
    /// an.
    pub fn announce_jobs_since(
        &self,
        hall: &str,
        since: u64,
        now_ms: u64,
        mit_auto: bool,
    ) -> Vec<AnnounceJob> {
        let h = hall.trim();
        {
            // Die Abhol-Route steht im Hallennetz offen und der Hallenname
            // kommt ungeprüft aus der Anfrage. Deshalb hier kappen, Abgelaufenes
            // wegräumen und die Liste beschränken: Ein fehlkonfiguriertes
            // Gerät soll den Turnier-PC nicht mit erfundenen Hallennamen
            // volllaufen lassen — mit ihm stürbe auch die BTP-Übertragung.
            let key: String = h.to_lowercase().chars().take(128).collect();
            let mut g = self.announce_listeners.write().unwrap();
            g.retain(|_, seen| *seen + ANNOUNCE_LISTENER_TTL_MS > now_ms);
            if g.len() < MAX_ANNOUNCE_LISTENERS || g.contains_key(&key) {
                g.insert(key, now_ms);
            }
        }
        self.announce_jobs
            .read()
            .unwrap()
            .iter()
            .filter(|j| j.id > since)
            .filter(|j| j.created_at_ms + ANNOUNCE_JOB_TTL_MS > now_ms)
            .filter(|j| mit_auto || !matches!(j.kind, AnnounceJobKind::CourtAssigned { .. }))
            .filter(|j| {
                let target = j.hall.trim();
                h.is_empty() || target.is_empty() || target.eq_ignore_ascii_case(h)
            })
            .cloned()
            .collect()
    }

    /// Aufträge mit `id > since` für die ferne Halle (Spec
    /// `ansage-ferne-halle`): alle Hallen, ohne verfallene und **ohne**
    /// `court_assigned` — die Erst-Ansage erkennt der Cloud-Slave selbst und
    /// spräche sie sonst doppelt.
    ///
    /// Anders als [`Self::announce_jobs_since`] zählt dieser Abruf **nicht**
    /// als Ansage-Gerät: Er stammt vom eigenen Relay-Client, nicht von einem
    /// Gerät, das spricht.
    pub fn announce_jobs_fuer_relay(&self, since: u64, now_ms: u64) -> Vec<AnnounceJob> {
        self.announce_jobs
            .read()
            .unwrap()
            .iter()
            .filter(|j| j.id > since)
            .filter(|j| j.created_at_ms + ANNOUNCE_JOB_TTL_MS > now_ms)
            .filter(|j| !matches!(j.kind, AnnounceJobKind::CourtAssigned { .. }))
            .cloned()
            .collect()
    }

    /// Merkt sich die Hallen der Cloud-Ansage-Slaves, die gerade Aufträge
    /// sprechen (Spec `ansage-ferne-halle`). Der Relay-Client fragt die
    /// Slave-Liste regelmäßig ab und meldet sie hier; die Prüfung in
    /// [`Self::has_announce_listener`] verfällt mit derselben Frist wie bei
    /// den Geräten im Hallennetz.
    pub fn ferne_ansage_setzen(&self, hallen: Vec<String>, now_ms: u64) {
        let hallen: Vec<String> = hallen
            .into_iter()
            .take(MAX_ANNOUNCE_LISTENERS)
            .map(|h| h.chars().take(128).collect())
            .collect();
        *self.ferne_ansage.write().unwrap() = (hallen, now_ms);
    }

    /// Hört in dieser Halle gerade ein Ansage-Gerät zu?
    ///
    /// **Spiegelbild der Zustellung** in [`Self::announce_jobs_since`]: Ein
    /// Gerät ohne eingestellte Halle bekommt alles, und ein Auftrag ohne
    /// Halle geht an alle. Beides muss hier gelten — sonst meldete die Seite
    /// „kein Ansage-Gerät verbunden", während der Aufruf gerade erklingt.
    ///
    /// Die Frist ist großzügig gegenüber dem Abfragetakt: Ein einzelner
    /// ausgefallener Abruf soll nicht als „niemand da" gelten.
    pub fn has_announce_listener(&self, hall: &str, now_ms: u64) -> bool {
        // Eine Ansage-Seite im Browser zählt genauso (Spec
        // `ansage-im-browser`): Sie meldet sich nur, wenn sie wirklich
        // sprechen kann und der Ton freigeschaltet ist.
        if self.ansage.hat_seite(hall, now_ms) {
            return true;
        }
        // Ein Cloud-Ansage-Slave, der Aufträge spricht, zählt genauso (Spec
        // `ansage-ferne-halle`) — dieselbe Hallenregel wie bei der
        // Zustellung im Relay (`halle_passt`).
        {
            let g = self.ferne_ansage.read().unwrap();
            if g.1 + ANNOUNCE_LISTENER_TTL_MS > now_ms
                && g.0.iter().any(|h| relay_proto::halle_passt(hall, h))
            {
                return true;
            }
        }
        let h = hall.trim().to_lowercase();
        self.announce_listeners
            .read()
            .unwrap()
            .iter()
            .any(|(known, seen)| {
                (h.is_empty() || known.is_empty() || *known == h)
                    && seen + ANNOUNCE_LISTENER_TTL_MS > now_ms
            })
    }

    /// Wie viele Ansage-Geräte die Liste gerade führt (nur für Tests).
    #[cfg(test)]
    pub fn announce_listener_count(&self) -> usize {
        self.announce_listeners.read().unwrap().len()
    }

    /// Längster Hallen-Schlüssel in der Zuhörer-Liste (nur für Tests).
    #[cfg(test)]
    pub fn longest_announce_listener_key(&self) -> usize {
        self.announce_listeners
            .read()
            .unwrap()
            .keys()
            .map(|k| k.chars().count())
            .max()
            .unwrap_or(0)
    }

    pub fn overview(&self) -> Vec<CourtOverview> {
        // Messung (Spec monitor-livestand-push, S0): Diese Rechnung läuft
        // heute bei JEDEM `/health` — je Feld ein linearer Scan über alle
        // Matches plus ein JSON-Parse des Tablet-Zustands. Sie ist der
        // Posten, den S1 mit einem Antwortcache einspart; gezählt wird der
        // **Direktbau**, damit die Trefferquote danach eine Gegenprobe hat.
        //
        // Ein leerer Schnappschuss zählt bewusst nicht mit: Vor dem ersten
        // BTP-Kontakt gibt es nichts zu bauen, und die Nullen würden das
        // p95 der echten Bauten verwässern.
        let begonnen = std::time::Instant::now();
        let guard = self.snapshot.read().unwrap();
        let Some(snap) = guard.as_ref() else {
            return Vec::new();
        };
        let courts = self.overview_from(snap);
        self.perf
            .note_overview_build(begonnen.elapsed().as_nanos() as u64);
        courts
    }

    /// Wie [`Self::overview`], aber auf einem **übergebenen** Schnappschuss.
    ///
    /// Für Aufrufer, die mehrere Sichten aus demselben BTP-Stand bauen: Zwei
    /// getrennte Lesevorgänge könnten den Sync-Lauf dazwischen erwischen, und
    /// die Teilsichten beschrieben dann verschiedene Turnierstände.
    pub fn overview_from(&self, snap: &BtpSnapshot) -> Vec<CourtOverview> {
        let courts = self.courts.read().unwrap();
        snap.court_infos
            .iter()
            .map(|court| {
                let m = snap
                    .matches
                    .iter()
                    .find(|m| m.status == MatchStatus::OnCourt && m.court_id == Some(court.id));
                let session = courts.get(&court.id);
                let tablet_connected = session.map(|s| s.connected).unwrap_or(false);
                // Satzstand vom Tablet, sobald dessen Session zum selben Match
                // einen Stand hat – BEWUSST OHNE `connected`-Prüfung (wie
                // `monitor_court`/`apply_tablet_scores`): ein kurzer Aussetzer
                // oder ein App-Neustart darf die Übersicht nicht auf BTPs 0:0
                // zurückwerfen. `tablet_connected` bleibt rein der Online-Indikator.
                let sets = match (session, m) {
                    (Some(s), Some(mm)) if s.match_id == mm.id && !s.sets.is_empty() => {
                        s.sets.clone()
                    }
                    (_, Some(mm)) => mm.sets.clone(),
                    _ => Vec::new(),
                };
                let nationalities = |team: &[crate::btp::model::BtpPlayer]| {
                    team.iter()
                        .map(|p| p.nationality.clone().unwrap_or_default())
                        .collect::<Vec<String>>()
                };
                let clubs = |team: &[crate::btp::model::BtpPlayer]| {
                    team.iter()
                        .map(|p| p.club.clone().unwrap_or_default())
                        .collect::<Vec<String>>()
                };
                // Tablet-court_state EINMAL lesen + parsen — so sind Aufschlag-
                // und Pause-Info garantiert vom selben Stand abgeleitet (kein
                // zweiter Lock, kein doppeltes Parsen).
                // Die schlanke Fassung parsen, nicht die volle: Sie trägt
                // dieselben Felder (Aufschlag, Pause), ist aber um den
                // Wiedergabe-Verlauf erleichtert — und diese Stelle läuft
                // je Feld bei JEDEM Übersichts-Abruf.
                let court_state_json: Option<serde_json::Value> = self
                    .display_court_state
                    .read()
                    .unwrap()
                    .get(&court.id)
                    .and_then(|cs| serde_json::from_str(cs).ok());
                // Aufschlag-Info aus dem court_state: (team 1/2, optional
                // Spieler-Index 0/1). Bevorzugt das Tablet-berechnete
                // `serving:{team,index}`; Fallback auf servingSide/teamOnSide.
                let serving_info: Option<(u8, Option<u8>)> =
                    court_state_json.as_ref().and_then(|v| {
                        if let Some(s) = v.get("serving").filter(|s| !s.is_null()) {
                            let team = if s.get("team")?.as_str()? == "a" {
                                1u8
                            } else {
                                2u8
                            };
                            let idx = s.get("index").and_then(|i| i.as_u64()).map(|i| i as u8);
                            return Some((team, idx));
                        }
                        // Fallback (altes Tablet ohne `serving`): nur Team.
                        let serving = v.get("servingSide")?.as_str()?;
                        let team_a = v.get("teamOnSide")?.get("a")?.as_str()?;
                        Some((if serving == team_a { 1u8 } else { 2u8 }, None))
                    });
                // Laufende Pause (BWF-Intervall/Satzpause/Behandlung) — 1:1 für
                // den Kombi-Pausen-Countdown.
                let pause_info: Option<serde_json::Value> = court_state_json
                    .as_ref()
                    .and_then(|v| v.get("pause").filter(|p| !p.is_null()).cloned());
                // Zugewiesener Zähltafelbediener (einmal lesen, für scorekeeper
                // + scorekeeper_assigned wiederverwendet).
                // Auf einem Feld ohne Bediener (Schalter je Feld) weder
                // Zuweisung noch Hinweis — sonst würde er angesagt.
                let ohne_bediener = self.feld_ohne_bediener(court.id);
                let assigned_sk = if m.is_some() && !ohne_bediener {
                    self.assigned_scorekeeper(court.id)
                } else {
                    None
                };
                let (sr_names, ar_names, official_warn) = self.court_officials(m, snap);
                let official_ids = self.court_official_ids(m);
                CourtOverview {
                    court_id: court.id,
                    court: court.name.clone(),
                    // Hallenname nur bei Mehr-Hallen-Turnieren; sonst leer.
                    location: snap.court_location_name(court.id),
                    // Farbe füllt `hall_colors::paint` an den Serving-Stellen
                    // nach — hier fehlt die Config.
                    hall_color: None,
                    has_timeline: m.is_some_and(|mm| self.timeline.has_timeline(mm.id)),
                    match_id: m.map(|mm| mm.id).unwrap_or(0),
                    match_name: m
                        .map(|mm| {
                            format!("{} {}", mm.draw_name, mm.round_name)
                                .trim()
                                .to_string()
                        })
                        .unwrap_or_default(),
                    round_name: m.map(|mm| mm.round_name.clone()).unwrap_or_default(),
                    discipline: m.map(|mm| mm.discipline).unwrap_or(Discipline::Unknown),
                    class_label: m.map(|mm| mm.class_label.clone()).unwrap_or_default(),
                    team1: m
                        .map(|mm| mm.team1.iter().map(|p| p.name.clone()).collect())
                        .unwrap_or_default(),
                    team2: m
                        .map(|mm| mm.team2.iter().map(|p| p.name.clone()).collect())
                        .unwrap_or_default(),
                    team1_nationalities: m.map(|mm| nationalities(&mm.team1)).unwrap_or_default(),
                    team2_nationalities: m.map(|mm| nationalities(&mm.team2)).unwrap_or_default(),
                    team1_clubs: m.map(|mm| clubs(&mm.team1)).unwrap_or_default(),
                    team2_clubs: m.map(|mm| clubs(&mm.team2)).unwrap_or_default(),
                    team1_seed: m.and_then(|mm| mm.team1_seed.clone()),
                    team2_seed: m.and_then(|mm| mm.team2_seed.clone()),
                    sets,
                    tablet_connected,
                    // Aufruf-Stufe aus der gemeinsamen Zählung: Beide
                    // Oberflächen sollen dieselbe Zahl anzeigen und beim
                    // nächsten Aufruf dieselbe Stufe ansagen.
                    call_stage: self.calls_made(court.id, m.map(|mm| mm.id).unwrap_or(0)),
                    battery: session.and_then(|s| s.battery),
                    injury: session.map(|s| s.injury).unwrap_or(false),
                    official_call: session.map(|s| s.official).unwrap_or(false),
                    // Aufschlagendes Team + konkreter Spieler aus dem
                    // Tablet-court_state. Bevorzugt das vom Tablet berechnete
                    // `serving: {team, index}` (BWF-Doppelregel, Spieler-genau);
                    // fällt sonst auf die servingSide/teamOnSide-Ableitung
                    // zurück (nur Team, für alte Tablet-Stände).
                    serving_team: serving_info.map(|(t, _)| t),
                    serving_player: serving_info.and_then(|(_, p)| p),
                    // Pause am Feld (für den Kombi-Pausen-Countdown).
                    pause: pause_info,
                    // Zähltafelbediener: bei aktiver Warteschlangen-Verwaltung
                    // (ADR 0007) der beim Aufruf ZUGEWIESENE Bediener; sonst der
                    // pro-Feld-Hinweis (Verlierer des zuletzt hier beendeten
                    // Spiels). Nur zeigen, wenn gerade ein Spiel läuft.
                    scorekeeper: if m.is_some() && !ohne_bediener {
                        assigned_sk.clone().unwrap_or_else(|| {
                            self.scorekeeper_by_court
                                .read()
                                .unwrap()
                                .get(&court.id)
                                .cloned()
                                .unwrap_or_default()
                        })
                    } else {
                        Vec::new()
                    },
                    // true nur, wenn der scorekeeper aus einer echten Zuweisung
                    // stammt (Verwaltung an) — dann wird er auch angesagt; der
                    // reine pro-Feld-Hinweis wird nicht angesagt.
                    scorekeeper_assigned: assigned_sk.is_some(),
                    locked: self.locked_courts.read().unwrap().contains(&court.id),
                    lock_info: self.sperr_hinweise.read().unwrap().get(&court.id).cloned(),
                    on_court_since_ms: m.and_then(|mm| self.on_court_since_ms(court.id, mm.id)),
                    best_of: m.map(|mm| mm.scoring.best_of).unwrap_or(0),
                    target_score: m.map(|mm| mm.scoring.target_score).unwrap_or(0),
                    cap_score: m.map(|mm| mm.scoring.cap_score).unwrap_or(0),
                    // Schiedsrichter/Aufschlagrichter des laufenden Spiels
                    // (Spec schiedsrichter-management Nr. 7). BTP gewinnt
                    // gegen die lokale Zuweisung; ohne SR-Betrieb bleibt
                    // alles leer.
                    sr: sr_names,
                    ar: ar_names,
                    official_warn,
                    sr_id: official_ids.0,
                    ar_id: official_ids.1,
                }
            })
            .collect()
    }

    /// Monitor-relevante Daten eines Feldes: das aktuelle Match mit
    /// effektivem Satzstand (Tablet-getrieben falls aktiv, sonst aus BTP)
    /// und der gespiegelte Tablet-Spielzustand (Aufschlag/Pause). Vom
    /// Court-Monitor-Endpunkt genutzt.
    /// Schlanker Blick fürs Score-Spiegeln zum Relay (v0.9.200) — dieselbe
    /// Auswahl wie [`Self::monitor_court`] (Tablet-Stand vor BTP-Stand, ohne
    /// `connected`-Prüfung), aber ohne das Klonen des vollen `BtpMatch`: Der
    /// Spiegel läuft bei jedem Nudge und im 2-s-Sweep über alle Felder.
    /// `None` = kein Match auf dem Feld, nichts zu spiegeln.
    /// Die Sätze, die der Host für `match_id` auf diesem Feld selbst kennt —
    /// abgeschlossene plus laufender (Spec tablet-stand-robust, Regel A;
    /// ADR 0083). Sie reisen im `match_assigned` ans Tablet: Ein Ersatzgerät
    /// ohne eigenen Stand steigt damit ein statt bei 0:0. Quelle ist der
    /// Live-Stand ([`Self::score_mirror_of`]), nach einem Neustart also
    /// `live-scores.json`.
    ///
    /// Leer, wenn das Spiel nicht (mehr) auf dem Feld liegt, wenn nichts
    /// gezählt ist oder der Legacy-Schalter gilt (`legacy` — dann verhält
    /// sich das Tablet wie vor ADR 0083). Ein abschließender 0:0-Satz fällt
    /// weg: Er trägt keine Auskunft, und „nichts gezählt" soll leer sein.
    pub fn host_sets(&self, court_id: i64, match_id: i64, legacy: bool) -> Vec<relay_proto::SetAb> {
        if legacy {
            return Vec::new();
        }
        // Nur der vom Tablet gemeldete Live-Stand — NICHT der Rückfall auf
        // die BTP-Sätze, den die Anzeige nutzt: Ein Spiel, das mit alten
        // Sätzen in BTP neu aufs Feld kommt, soll bei 0:0 beginnen und
        // nicht „einsteigen" (Review-Fund 11.11.2026). Nach einem Neustart
        // steht der Live-Stand aus `live-scores.json` wieder in `courts`.
        if self
            .match_for_court(court_id)
            .is_none_or(|m| m.id != match_id)
        {
            return Vec::new();
        }
        let sets = {
            let courts = self.courts.read().unwrap();
            match courts.get(&court_id) {
                Some(s) if s.match_id == match_id && s.sets.len() <= 9 => s.sets.clone(),
                _ => return Vec::new(),
            }
        };
        let mut sets = sets;
        while sets.last() == Some(&(0, 0)) {
            sets.pop();
        }
        sets.into_iter()
            .map(|(a, b)| relay_proto::SetAb { a, b })
            .collect()
    }

    /// Match-ID und effektiver Satzstand des Felds (Tablet-Stand vor
    /// BTP-Stand) — der Teil von [`Self::score_mirror_of`] ohne den
    /// gespiegelten Zustand, den niemand klonen muss, der nur Sätze will.
    fn live_sets_of(&self, court_id: i64) -> Option<(i64, Vec<(i64, i64)>)> {
        let (match_id, btp_sets) = {
            let guard = self.snapshot.read().unwrap();
            let m = guard.as_ref().and_then(|snap| {
                snap.matches
                    .iter()
                    .find(|m| m.status == MatchStatus::OnCourt && m.court_id == Some(court_id))
            })?;
            (m.id, m.sets.clone())
        };
        let courts = self.courts.read().unwrap();
        let sets = match courts.get(&court_id) {
            Some(s) if s.match_id == match_id && !s.sets.is_empty() => s.sets.clone(),
            _ => btp_sets,
        };
        Some((match_id, sets))
    }

    /// Match-ID und laufender Satzstand eines Felds (Tablet-Stand vor dem der
    /// Quelle) — für die Quelle „Punktspiel“, die den Punktestand an badhub
    /// meldet. Ohne den gespiegelten Tablet-Zustand von [`Self::score_mirror_of`].
    pub fn laufende_saetze(&self, court_id: i64) -> Option<(i64, Vec<(i64, i64)>)> {
        self.live_sets_of(court_id)
    }

    /// Alle Felder mit laufendem Spiel, nach Feld sortiert — für die Monitoransicht „Begegnung“, die den Live-Stand
    /// jedes laufenden Spiels zeigt. Die Felder kommen aus den Spielen auf
    /// dem Feld, nicht aus der Feldliste.
    pub fn laufende_saetze_alle(&self) -> Vec<LaufendesSpiel> {
        let mut felder: Vec<i64> = {
            let guard = self.snapshot.read().unwrap();
            guard
                .as_ref()
                .map(|snap| {
                    snap.matches
                        .iter()
                        .filter(|m| m.status == MatchStatus::OnCourt)
                        .filter_map(|m| m.court_id)
                        .collect()
                })
                .unwrap_or_default()
        };
        felder.sort_unstable();
        felder.dedup();
        felder
            .into_iter()
            .filter_map(|feld| {
                self.live_sets_of(feld)
                    .map(|(match_id, saetze)| LaufendesSpiel {
                        feld,
                        match_id,
                        saetze,
                    })
            })
            .collect()
    }

    pub fn score_mirror_of(&self, court_id: i64) -> Option<ScoreMirror> {
        let (match_id, sets) = self.live_sets_of(court_id)?;
        Some(ScoreMirror {
            match_id,
            sets,
            // **Voller** Stand, nicht die Anzeige-Fassung: Der Relay legt
            // diesen Spiegel unter `namespace.court_state` ab und schickt
            // ihn beim (Neu-)Verbinden oder Übernehmen als `StateRestore`
            // an ein **Cloud-Tablet** zurück — nicht nur an Anzeigen. Ohne
            // `history`/`rallyLog` stünde ein Ersatz-Tablet mitten im Spiel
            // ohne Rückgängig-Gedächtnis da, der Punktverlauf begänne neu,
            // und bei 0:0 würde aus „↩" sogar „Aufstellung ändern"
            // (Review-Fund 18.08.2026). Die Anzeige-Ersparnis holt der
            // LAN-Weg (`monitor_court`); hier wiegt die Wiederherstellung
            // schwerer als die Übertragungsgröße.
            // **Riegel 1** (Spec tablet-stand-robust, „über Kreuz"): Ein
            // Zustand, der selbst aus der Cloud kam, geht nicht zurück —
            // beim Relay träfe er als Echo von eben ein und drehte den
            // Stand des zählenden Cloud-Tablets zurück. Die eine Ausnahme
            // (erster Spiegel je neuer Relay-Verbindung) macht der
            // Relay-Client selbst.
            state: match self.court_state_quelle(court_id) {
                Some(StandQuelle::Cloud) => None,
                _ => self.court_state(court_id),
            },
        })
    }

    pub fn monitor_court(&self, court_id: i64) -> MonitorCourt {
        // Ordnungszahl **zuerst** (Spec monitor-livestand-push, S4): Wird sie
        // nach dem Inhalt gelesen, kann sie neuer sein als er — die Anzeige
        // merkte sich dann eine Zahl, die zu einem Stand gehört, den sie nie
        // gesehen hat, und verwürfe den zugehörigen Nudge als „schon
        // bekannt". Der Punkt erschiene erst beim nächsten Fallback-Poll.
        // In dieser Reihenfolge ist die Zahl höchstens ÄLTER als der Inhalt,
        // und das ist harmlos: Der nächste Nudge holt ihn nach
        // (Review-Fund 19.08.2026).
        let seq = self.monitor_seq_of(court_id);
        let guard = self.snapshot.read().unwrap();
        let tournament_name = guard
            .as_ref()
            .map(|s| s.tournament_name.clone())
            .unwrap_or_default();
        let current_match = guard.as_ref().and_then(|snap| {
            snap.matches
                .iter()
                .find(|m| m.status == MatchStatus::OnCourt && m.court_id == Some(court_id))
                .cloned()
        });
        drop(guard);
        // Satzstand vom Tablet, sobald dessen Session zum selben Match
        // gehört – bewusst OHNE `connected`-Prüfung: ein kurzer Tablet-
        // Aussetzer (Browser zu, Display gesperrt) soll den Monitor nicht
        // auf 0:0 zurückwerfen; der zuletzt bekannte Stand bleibt stehen.
        let sets = match &current_match {
            Some(mm) => {
                let courts = self.courts.read().unwrap();
                match courts.get(&court_id) {
                    Some(s) if s.match_id == mm.id && !s.sets.is_empty() => s.sets.clone(),
                    _ => mm.sets.clone(),
                }
            }
            None => Vec::new(),
        };
        let on_court_since_ms = current_match
            .as_ref()
            .and_then(|mm| self.on_court_since_ms(court_id, mm.id));
        MonitorCourt {
            tournament_name,
            current_match,
            sets,
            // Anzeige-Fassung: Court-Monitore lesen Aufschlag, Pause,
            // Aufgabe und Startzeit — nie den Wiedergabe-Verlauf.
            court_state: self.display_court_state(court_id),
            on_court_since_ms,
            // Ordnung für die Anzeige — oben vor dem Inhalt gelesen.
            seq,
        }
    }

    // ─────────────────────────── Court-Monitor-Geräte ─────────────────────

    /// Registriert einen Monitor-Poll (setzt „zuletzt gesehen") und liefert
    /// den offenen Fernbefehl des Geräts zurück. Bei erreichter Obergrenze
    /// wird das am längsten nicht gesehene Gerät verdrängt.
    pub fn record_monitor_poll(&self, device_id: &str) -> Option<MonitorCommand> {
        let mut live = self.monitor_live.write().unwrap();
        if !live.contains_key(device_id) && live.len() >= MAX_MONITOR_DEVICES {
            if let Some(oldest) = live
                .iter()
                .min_by_key(|(_, l)| l.last_seen_ms)
                .map(|(id, _)| id.clone())
            {
                live.remove(&oldest);
            }
        }
        let entry = live.entry(device_id.to_string()).or_default();
        entry.last_seen_ms = now_ms();
        entry.command
    }

    /// Hinterlegt einen Fernbefehl für ein Gerät. Die `id` zählt je Gerät
    /// hoch, damit der Monitor jeden Befehl genau einmal ausführt.
    pub fn set_monitor_command(&self, device_id: &str, kind: MonitorCommandKind) {
        let mut live = self.monitor_live.write().unwrap();
        let entry = live.entry(device_id.to_string()).or_default();
        // ID zeitstempel-basiert (ms seit Epoch) statt reiner +1-Zähler: der
        // Zähler lebt nur im RAM und startet nach jedem bts-light-Neustart
        // wieder bei 1, während die Monitore die zuletzt gesehene ID im
        // localStorage ÜBER den Neustart hinweg behalten. Eine kleinere ID
        // würde als „schon erledigt" verworfen → Identify/Neu-laden feuerten
        // erst nach mehrfachem Klicken. now_ms() ist über Neustarts hinweg
        // monoton; max(+1) sichert Eindeutigkeit bei zwei Befehlen je ms.
        // (Einziger Restfall: wird die Systemuhr zurückgestellt, kann genau ein
        // Befehl verworfen werden – für ein LAN-Tool akzeptabel.)
        let next_id = now_ms().max(entry.command.map(|c| c.id + 1).unwrap_or(0));
        entry.command = Some(MonitorCommand { id: next_id, kind });
    }

    /// Ist das Gerät aktuell online (letzter Poll innerhalb des
    /// Online-Fensters)? Unbekannte Geräte gelten als offline.
    pub fn is_monitor_online(&self, device_id: &str, now_ms: u64) -> bool {
        self.monitor_live
            .read()
            .unwrap()
            .get(device_id)
            .map(|l| now_ms.saturating_sub(l.last_seen_ms) <= relay_proto::MONITOR_ONLINE_WINDOW_MS)
            .unwrap_or(false)
    }

    /// Entfernt ein Gerät aus dem Live-State (vergisst es). Damit
    /// verschwindet es aus der Geräteliste, sofern es auch keine
    /// Zuweisung mehr hat (die räumt der Aufrufer separat ab).
    pub fn forget_monitor(&self, device_id: &str) {
        self.monitor_live.write().unwrap().remove(device_id);
    }

    /// Geräte-ID → letzter Poll (ms) aller bekannten Monitor-Geräte.
    pub fn monitor_live_seen(&self) -> HashMap<String, u64> {
        self.monitor_live
            .read()
            .unwrap()
            .iter()
            .map(|(id, l)| (id.clone(), l.last_seen_ms))
            .collect()
    }

    /// Geräte-ID → offener Fernbefehl (für den Cloud-Push zum Relay).
    pub fn monitor_commands(&self) -> HashMap<String, MonitorCommand> {
        self.monitor_live
            .read()
            .unwrap()
            .iter()
            .filter_map(|(id, l)| l.command.map(|c| (id.clone(), c)))
            .collect()
    }

    /// Übernimmt die vom Relay gemeldete Geräteliste (Cloud-Modus).
    pub fn set_relay_monitor_devices(&self, devices: Vec<MonitorDeviceInfo>) {
        *self.relay_monitor_devices.write().unwrap() = devices;
    }

    /// Vom Relay gemeldete Monitor-Geräteliste (Cloud-Modus).
    pub fn relay_monitor_devices(&self) -> Vec<MonitorDeviceInfo> {
        self.relay_monitor_devices.read().unwrap().clone()
    }
}

/// Monitor-relevante Daten eines Feldes (Rückgabe von
/// [`TabletState::monitor_court`]). Reiner Transport – nicht serialisiert.
/// Spiegel-Stand eines Felds fürs Relay ([`TabletState::score_mirror_of`]):
/// Match, effektiver Satzstand und roher Tablet-Spielzustand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreMirror {
    pub match_id: i64,
    pub sets: Vec<(i64, i64)>,
    /// Gespiegelter Tablet-Spielzustand (JSON-String), falls vorhanden.
    pub state: Option<String>,
}

pub struct MonitorCourt {
    /// Turniername (für die Werbe-/Leerlauf-Anzeige).
    pub tournament_name: String,
    /// Aktuelles Match auf dem Feld, falls eines zugewiesen ist.
    pub current_match: Option<BtpMatch>,
    /// Effektiver Satzstand (Tablet-getrieben falls aktiv, sonst BTP).
    pub sets: Vec<(i64, i64)>,
    /// Gespiegelter Tablet-Spielzustand (JSON-String), falls vorhanden.
    pub court_state: Option<String>,
    /// Zeitpunkt (Unix-ms) des 1. Aufrufs = seit wann das Spiel auf dem Feld
    /// steht; `None` = kein Spiel. Grundlage der Aufruf-Uhr am Monitor.
    pub on_court_since_ms: Option<u64>,
    /// Ordnungszahl des Feld-Stands (Spec monitor-livestand-push, S4) —
    /// wandert von hier in den `MonitorState`, damit die Anzeige Push und
    /// Voll-Abruf zueinander ordnen kann.
    pub seq: u64,
}

/// Eine Druckwarnung ablegen — aus dem `TabletState` oder aus der
/// abgesetzten Druckaufgabe, die nur den Slot hält.
///
/// Ein vergifteter Lock kostet hier höchstens die Anzeige einer Warnung;
/// er darf niemals den Druckpfad zum Absturz bringen.
pub fn melde_druckwarnung(slot: &std::sync::Arc<RwLock<Option<String>>>, text: impl Into<String>) {
    let text = text.into();
    tracing::warn!("Zettel-Autodruck: {text}");
    if let Ok(mut w) = slot.write() {
        *w = Some(text);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::btp::model::{BtpPlayer, MatchResult};

    fn player(name: &str) -> BtpPlayer {
        BtpPlayer {
            id: 0,
            name: name.to_string(),
            first: String::new(),
            last: name.to_string(),
            member_id: None,
            nationality: None,
            club: None,
        }
    }

    /// Baut ein Match, das (per CourtID) einem Feld zugewiesen ist. `court`
    /// ist die CourtID des Felds (`None` = kein Feld).
    pub(crate) fn match_on(id: i64, court: Option<i64>, status: MatchStatus) -> BtpMatch {
        BtpMatch {
            event_name: String::new(),
            display_order: None,
            highlight: 0,
            shuttles: 0,
            from1: None,
            from2: None,
            id,
            draw_id: 1,
            planning_id: 1000 + id,
            draw_name: "HE".to_string(),
            discipline: Discipline::MensSingles,
            class_label: String::new(),
            round_name: "G1".to_string(),
            match_num: Some(id),
            planned_time: None,
            team1: vec![player("Anna")],
            team2: vec![player("Ben")],
            entry1_id: 10,
            entry2_id: 20,
            // Court-Name spielt für die Identität keine Rolle – die
            // CourtID ist maßgeblich. Wir setzen einen Platzhalter-Namen.
            court: court.map(|cid| format!("C{cid}")),
            court_id: court,
            location_id: None,
            sets: vec![(5, 3)],
            winner: None,
            result: MatchResult::Normal,
            status,
            finished_at: None,
            pause_ms: None,
            preparation_call_ts: None,
            preparation_hall: None,
            preparation_call_rank: None,
            official1_id: None,
            official2_id: None,
            scoring: crate::btp::model::ScoringFormat::default(),
            team1_seed: None,
            team2_seed: None,
        }
    }

    /// Baut einen Snapshot. `courts` ist eine Liste `(CourtID, Feldname)`.
    pub(crate) fn snapshot(matches: Vec<BtpMatch>, courts: Vec<(i64, &str)>) -> BtpSnapshot {
        let court_infos: Vec<BtpCourt> = courts
            .iter()
            .enumerate()
            .map(|(i, (id, name))| BtpCourt {
                id: *id,
                name: name.to_string(),
                location_id: Some(1),
                sort_order: i as i64,
            })
            .collect();
        BtpSnapshot {
            tournament_name: "T".to_string(),
            rest_minutes: None,
            matches,
            courts: courts.into_iter().map(|(_, n)| n.to_string()).collect(),
            locations: Vec::new(),
            court_infos,
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        }
    }

    #[test]
    fn match_for_court_finds_the_on_court_match() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![
                match_on(1, Some(101), MatchStatus::OnCourt),
                match_on(2, None, MatchStatus::Scheduled),
            ],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        assert_eq!(st.match_for_court(101).unwrap().id, 1);
        assert!(st.match_for_court(102).is_none());
    }

    /// Regression Mehr-Hallen-Turnier: zwei Felder heißen beide „1", haben
    /// aber verschiedene CourtIDs. Ein Tablet auf dem einen Feld darf den
    /// anderen Court nicht beeinflussen – ohne CourtID-Keying kollidierten
    /// beide auf demselben Namen.
    #[test]
    fn courts_with_same_name_but_different_id_do_not_collide() {
        let st = TabletState::default();
        // Halle 1 · Feld „1" (CourtID 101) und Halle 2 · Feld „1" (CourtID 401).
        st.set_snapshot(snapshot(
            vec![
                match_on(1, Some(101), MatchStatus::OnCourt),
                match_on(2, Some(401), MatchStatus::OnCourt),
            ],
            vec![(101, "1"), (401, "1")],
        ));
        // Jedes Feld findet sein eigenes Match.
        assert_eq!(st.match_for_court(101).unwrap().id, 1);
        assert_eq!(st.match_for_court(401).unwrap().id, 2);
        // Tablet bindet sich nur an Feld 101 und zählt dort.
        st.attach_tablet(101);
        st.record_score(101, 1, vec![(21, 5)]);
        // Feld 401 bleibt unberührt: keine Session, kein Satzstand.
        assert_eq!(st.active_courts(), vec![101]);
        let ov = st.overview();
        let c101 = ov.iter().find(|o| o.court_id == 101).unwrap();
        let c401 = ov.iter().find(|o| o.court_id == 401).unwrap();
        assert!(c101.tablet_connected);
        assert_eq!(c101.sets, vec![(21, 5)]);
        assert!(!c401.tablet_connected);
        assert_eq!(c401.sets, vec![(5, 3)]); // BTP-Stand, kein Tablet
                                             // Beide Felder tragen denselben Anzeigenamen.
        assert_eq!(c101.court, "1");
        assert_eq!(c401.court, "1");
    }

    #[test]
    fn apply_tablet_scores_overrides_only_active_matching_court() {
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        );
        st.set_snapshot(snap.clone());
        st.record_score(101, 1, vec![(21, 19), (8, 6)]);
        st.apply_tablet_scores(&mut snap);
        assert_eq!(snap.matches[0].sets, vec![(21, 19), (8, 6)]);
    }

    #[test]
    fn apply_tablet_scores_ignores_session_for_other_match() {
        // Court hat inzwischen ein anderes Match – der Tablet-Stand darf
        // nicht aufs neue Match durchschlagen.
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![match_on(9, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        );
        st.record_score(101, 1, vec![(21, 0)]);
        st.apply_tablet_scores(&mut snap);
        assert_eq!(snap.matches[0].sets, vec![(5, 3)]);
    }

    #[test]
    fn detached_tablet_is_not_active() {
        let st = TabletState::default();
        st.attach_tablet(101);
        assert_eq!(st.active_courts(), vec![101]);
        st.detach_tablet(101);
        assert!(st.active_courts().is_empty());
    }

    /// Steht an diesem Feld der Ruf in der Übersicht?
    fn ruf_steht(st: &TabletState, court_id: i64) -> bool {
        st.overview()
            .iter()
            .find(|o| o.court_id == court_id)
            .is_some_and(|o| o.official_call)
    }

    fn zustand_mit_ruf() -> TabletState {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        st.attach_tablet(101);
        st.record_score(101, 1, vec![(3, 2)]);
        assert!(!st.record_alert(101, false, true));
        assert!(ruf_steht(&st, 101));
        st
    }

    #[test]
    fn ruf_zuruecknehmen_loescht_den_ruf_und_merkt_die_ruecknahme_vor() {
        let st = zustand_mit_ruf();
        assert!(st.ruf_zuruecknehmen(101), "es stand ein Ruf an");
        assert!(!ruf_steht(&st, 101));
        assert!(st.ruf_ruecknahme_offen(101));
        assert_eq!(st.felder_mit_offener_ruf_ruecknahme(), vec![101]);
    }

    #[test]
    fn zurueckgenommener_ruf_kommt_nach_dem_neuverbinden_nicht_wieder() {
        // Der Ruf lebt am Tablet: Nach einem Wackler meldet es ihn erneut.
        // Genau das darf die Rücknahme nicht rückgängig machen.
        let st = zustand_mit_ruf();
        st.ruf_zuruecknehmen(101);
        assert!(
            st.record_alert(101, false, true),
            "der Aufrufer muss erfahren, dass er dem Tablet antworten soll"
        );
        assert!(!ruf_steht(&st, 101));
        assert!(st.ruf_ruecknahme_offen(101), "bleibt offen, bis bestätigt");
    }

    #[test]
    fn nach_der_bestaetigung_ist_ein_ruf_wieder_ein_neuer() {
        let st = zustand_mit_ruf();
        st.ruf_zuruecknehmen(101);
        // Das Tablet bestätigt mit „kein Ruf" …
        assert!(!st.record_alert(101, false, false));
        assert!(!st.ruf_ruecknahme_offen(101));
        assert!(st.felder_mit_offener_ruf_ruecknahme().is_empty());
        // … und der nächste Ruf vom Feld kommt wieder an.
        assert!(!st.record_alert(101, false, true));
        assert!(ruf_steht(&st, 101));
    }

    #[test]
    fn ruecknahme_ohne_ruf_hinterlaesst_keinen_merker() {
        // Zweites Turnierleitungs-Gerät quittiert dasselbe Feld, oder das
        // Tablet war schneller: Der nächste Ruf darf nicht verschluckt werden.
        let st = zustand_mit_ruf();
        st.record_alert(101, false, false);
        assert!(!st.ruf_zuruecknehmen(101));
        assert!(!st.ruf_ruecknahme_offen(101));
        // Feld ohne Tablet-Sitzung und unbekanntes Feld: ebenso nichts.
        assert!(!st.ruf_zuruecknehmen(102));
        assert!(!st.ruf_zuruecknehmen(999));
        assert!(!st.record_alert(101, false, true));
        assert!(ruf_steht(&st, 101));
    }

    #[test]
    fn ruecknahme_laesst_die_verletzungsmeldung_stehen() {
        let st = zustand_mit_ruf();
        st.record_alert(101, true, true);
        st.ruf_zuruecknehmen(101);
        let ov = st.overview();
        let c = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert!(c.injury, "die Behandlung läuft weiter");
        assert!(!c.official_call);
        // Eine zurückgehaltene Meldung trägt die Verletzung trotzdem weiter:
        // Zurückgehalten wird nur der Ruf, nicht die ganze Nachricht.
        assert!(st.record_alert(101, false, true));
        assert!(!st.overview().iter().any(|o| o.injury || o.official_call));
        assert!(st.record_alert(101, true, true));
        let ov = st.overview();
        let c = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert!(c.injury);
        assert!(!c.official_call);
    }

    #[test]
    fn ruf_wacht_meldet_jede_ruecknahme_genau_einmal() {
        let st = zustand_mit_ruf();
        let mut wacht = RufWacht::default();
        assert!(wacht.faellig(&st).is_empty(), "nichts offen");

        assert!(st.ruf_zuruecknehmen(101));
        assert_eq!(wacht.faellig(&st), vec![101]);
        assert!(wacht.faellig(&st).is_empty(), "nicht in jedem Takt erneut");
        // Eine zweite Schleife (LAN+Cloud) hört dieselbe Rücknahme auch.
        assert_eq!(RufWacht::default().faellig(&st), vec![101]);

        // Das Tablet bestätigt, ruft neu, die Turnierleitung nimmt wieder
        // zurück: Das ist eine neue Rücknahme und wird wieder gemeldet.
        st.record_alert(101, false, false);
        assert!(wacht.faellig(&st).is_empty());
        st.record_alert(101, false, true);
        assert!(st.ruf_zuruecknehmen(101));
        assert_eq!(wacht.faellig(&st), vec![101]);
    }

    #[test]
    fn offene_ruecknahme_wandert_nicht_mit_dem_feldwechsel() {
        let st = zustand_mit_ruf();
        st.ruf_zuruecknehmen(101);
        st.move_match_score(101, 102, 1);
        assert!(!st.ruf_ruecknahme_offen(101));
        assert!(!st.ruf_ruecknahme_offen(102));
    }

    /// Verlässt das Spiel das Feld, ist auch eine nie bestätigte Rücknahme
    /// erledigt — sie darf den ersten Ruf des nächsten Spiels nicht
    /// verschlucken.
    #[test]
    fn offene_ruecknahme_endet_mit_dem_raeumen_des_felds() {
        let st = zustand_mit_ruf();
        st.ruf_zuruecknehmen(101);
        st.clear_court(101);
        assert!(!st.ruf_ruecknahme_offen(101));
        assert!(st.felder_mit_offener_ruf_ruecknahme().is_empty());
        assert!(
            !st.record_alert(101, false, true),
            "der nächste Ruf ist ein neuer"
        );
        assert!(ruf_steht(&st, 101));
    }

    #[test]
    fn overview_lists_each_court_with_its_match() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        st.record_score(101, 1, vec![(15, 12)]);
        st.attach_tablet(101);
        let ov = st.overview();
        assert_eq!(ov.len(), 2);
        let c1 = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert_eq!(c1.court, "Court 1");
        assert_eq!(c1.team1, vec!["Anna".to_string()]);
        assert_eq!(c1.sets, vec![(15, 12)]);
        assert!(c1.tablet_connected);
        let c2 = ov.iter().find(|o| o.court_id == 102).unwrap();
        assert_eq!(c2.match_name, "");
        assert!(!c2.tablet_connected);
    }

    /// Spec setzplaetze-anzeigen: Der Setzplatz reist vom BTP-Match in die
    /// Übersicht (`/health`); eine ungesetzte Seite fehlt im JSON.
    #[test]
    fn overview_traegt_die_setzung() {
        let st = TabletState::default();
        let mut m = match_on(1, Some(101), MatchStatus::OnCourt);
        m.team1_seed = Some("3/4".into());
        st.set_snapshot(snapshot(vec![m], vec![(101, "Court 1")]));
        let ov = st.overview();
        let c1 = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert_eq!(c1.team1_seed.as_deref(), Some("3/4"));
        assert_eq!(c1.team2_seed, None);
        let json = serde_json::to_string(c1).unwrap();
        assert!(json.contains("\"team1_seed\":\"3/4\""), "{json}");
        assert!(!json.contains("team2_seed"), "{json}");
    }

    #[test]
    fn overview_carries_scoring_format_for_matchball_hint() {
        // Plan 16: overview() reicht das Zählformat (best_of/target/cap) des
        // Matches durch, damit die Felderübersicht Satz-/Matchball rechnen
        // kann. Belegtes Feld → Werte aus mm.scoring; leeres Feld → 0/0/0
        // (dann zeigt die Übersicht bewusst keinen „Ball").
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        let ov = st.overview();
        let c1 = ov.iter().find(|o| o.court_id == 101).unwrap();
        // ScoringFormat::default = 3×21, Cap 30.
        assert_eq!(c1.best_of, 3);
        assert_eq!(c1.target_score, 21);
        assert_eq!(c1.cap_score, 30);
        let c2 = ov.iter().find(|o| o.court_id == 102).unwrap();
        assert_eq!((c2.best_of, c2.target_score, c2.cap_score), (0, 0, 0));
    }

    #[test]
    fn a_fresh_assignment_reserves_the_court_until_btp_confirms() {
        // Zwischen dem Schreiben nach BTP und der Rückmeldung sieht der
        // Schnappschuss das Feld noch leer. Ohne Reservierung ließe die
        // Prüfung eine zweite Zuweisung durch, und die Spieler der ersten
        // stünden vor einem Feld, auf dem ein fremdes Spiel läuft.
        let st = TabletState::default();
        assert!(st.try_reserve_court(3, 42, 1_000));
        assert_eq!(st.reserved_courts(1_000), vec![(3, 42)]);
        // Kurz danach gilt sie noch …
        assert_eq!(st.reserved_courts(5_000), vec![(3, 42)]);
    }

    #[test]
    fn a_second_claim_on_the_same_court_loses() {
        // Der eigentliche Zweck: Zwei Geräte tippen im selben Moment
        // dasselbe Feld an. Genau eines darf gewinnen — und die
        // Entscheidung muss VOR dem Schreiben nach BTP fallen, sonst läuft
        // sie ins Leere, solange BTP antwortet.
        let st = TabletState::default();
        assert!(st.try_reserve_court(3, 42, 1_000));
        assert!(
            !st.try_reserve_court(3, 77, 1_100),
            "das Feld ist schon vergeben"
        );
        // Derselbe Vorgang noch einmal ist dagegen in Ordnung.
        assert!(st.try_reserve_court(3, 42, 1_200));
    }

    #[test]
    fn the_same_match_cannot_be_claimed_for_two_courts() {
        // Sonst stünde dasselbe Spiel in BTP auf zwei Feldern: Eines davon
        // bliebe dauerhaft mit einem Geisterspiel belegt.
        let st = TabletState::default();
        assert!(st.try_reserve_court(3, 42, 1_000));
        assert!(
            !st.try_reserve_court(5, 42, 1_100),
            "das Spiel ist schon einem Feld zugesagt"
        );
    }

    #[test]
    fn a_failed_write_releases_its_claim_at_once() {
        // Schlägt der Schreibvorgang fehl, darf das Feld nicht bis zum
        // Ablauf der Frist blockiert bleiben — der nächste Versuch soll
        // sofort möglich sein.
        let st = TabletState::default();
        assert!(st.try_reserve_court(3, 42, 1_000));
        st.release_court_claim(3);
        assert!(st.reserved_courts(1_100).is_empty());
        assert!(st.try_reserve_court(3, 77, 1_200), "Feld ist wieder frei");
    }

    #[test]
    fn a_clock_jumping_backwards_does_not_freeze_a_reservation() {
        // Zeitumstellung oder Zeitabgleich können die Uhr zurückstellen.
        // Ein Zeitstempel aus der „Zukunft" darf keine ewige Reservierung
        // ergeben.
        let st = TabletState::default();
        st.try_reserve_court(3, 42, 10_000);
        assert!(
            st.reserved_courts(1_000).is_empty(),
            "Zeitstempel aus der Zukunft wird verworfen"
        );
    }

    #[test]
    fn a_reservation_expires_so_a_failed_write_does_not_block_the_court() {
        // Schlägt der Schreibvorgang fehl, bestätigt BTP nie — die
        // Reservierung muss von selbst verfallen, sonst wäre das Feld
        // dauerhaft blockiert.
        let st = TabletState::default();
        st.try_reserve_court(3, 42, 1_000);
        let after_ttl = 1_000 + RESERVATION_TTL_MS + 1;
        assert!(st.reserved_courts(after_ttl).is_empty());
    }

    #[test]
    fn a_reservation_is_released_once_btp_reports_the_match_on_the_court() {
        // Sobald der Schnappschuss die Zuweisung zeigt, ist die Reservierung
        // überflüssig — sie darf das Feld nicht länger blockieren, als nötig.
        let st = TabletState::default();
        st.try_reserve_court(3, 42, 1_000);
        st.set_snapshot(snapshot(
            vec![match_on(42, Some(3), MatchStatus::OnCourt)],
            vec![(3, "Feld 3")],
        ));
        st.release_confirmed_reservations();
        assert!(st.reserved_courts(1_500).is_empty());
    }

    #[test]
    fn repeating_an_operation_returns_the_stored_answer_instead_of_acting_twice() {
        // Ein Doppeltipp bei träger Verbindung darf nicht zweimal nach BTP
        // schreiben. Der Vorgangsschlüssel entscheidet: gleiche Kennung =
        // gleiche Antwort, ohne die Aktion erneut auszuführen.
        let st = TabletState::default();
        assert_eq!(st.remembered_result("op-1", "assign:42:3", 1_000), None);
        st.remember_result("op-1", "assign:42:3", relay_proto::TlResponse::ok(7), 1_000);
        let again = st
            .remembered_result("op-1", "assign:42:3", 1_200)
            .expect("gespeichert");
        assert!(again.ok);
        assert_eq!(again.state_rev, 7);
        // Ein anderer Vorgang ist davon unberührt.
        assert_eq!(st.remembered_result("op-2", "assign:42:3", 1_200), None);
    }

    #[test]
    fn a_reused_key_for_a_different_action_is_not_answered_from_memory() {
        // Sonst bekäme eine völlig andere Aktion die gespeicherte
        // Erfolgsmeldung der ersten — und würde nie ausgeführt.
        let st = TabletState::default();
        st.remember_result("op-1", "assign:42:3", relay_proto::TlResponse::ok(1), 1_000);
        assert_eq!(
            st.remembered_result("op-1", "free:5", 1_100),
            None,
            "andere Aktion, also keine gespeicherte Antwort"
        );
    }

    #[test]
    fn the_operation_memory_cannot_be_flooded() {
        // Ein Gerät mit gültigem Zugang darf den Arbeitsspeicher des
        // Turnier-PCs nicht mit erfundenen Kennungen füllen.
        let st = TabletState::default();
        for i in 0..(MAX_REMEMBERED_OPS * 3) {
            st.remember_result(
                &format!("op-{i}"),
                "a",
                relay_proto::TlResponse::ok(1),
                1_000,
            );
        }
        assert!(st.remembered_op_count() <= MAX_REMEMBERED_OPS);
        // Übermäßig lange Kennungen werden gar nicht erst behalten.
        let overlong = "x".repeat(500);
        st.remember_result(&overlong, "a", relay_proto::TlResponse::ok(1), 1_000);
        assert_eq!(st.remembered_result(&overlong, "a", 1_000), None);
    }

    #[test]
    fn a_remembered_operation_is_forgotten_after_a_while() {
        // Sonst wüchse die Liste über ein Turnier hinweg unbegrenzt, und ein
        // zufällig wiederholter Schlüssel bekäme Jahre später eine Antwort.
        let st = TabletState::default();
        st.remember_result("op-1", "a", relay_proto::TlResponse::ok(1), 1_000);
        assert!(st
            .remembered_result("op-1", "a", 1_000 + OP_MEMORY_MS + 1)
            .is_none());
    }

    #[test]
    fn moving_a_match_takes_its_score_along() {
        // Der Spielstand hängt am Feld, nicht am Spiel. Hängt die
        // Turnierleitung ein laufendes Spiel um, muss er mitwandern — sonst
        // zeigt das neue Feld 0:0 und das alte den stehengebliebenen Stand,
        // auf dem Court-Monitor wie im Liveticker.
        let st = TabletState::default();
        st.attach_tablet(1);
        st.record_score(1, 42, vec![(21, 15), (11, 8)]);
        st.set_court_state(1, r#"{"serving":{"team":"a"}}"#.to_string());

        st.move_match_score(1, 2, 42);

        // Nach dem Umzug steht das Spiel auf Feld 2 — so, wie BTP es nach
        // dem Schreibvorgang meldet.
        st.set_snapshot(snapshot(
            vec![match_on(42, Some(2), MatchStatus::OnCourt)],
            vec![(1, "Feld 1"), (2, "Feld 2")],
        ));
        let ov = st.overview();
        let neu = ov.iter().find(|c| c.court_id == 2).unwrap();
        let alt = ov.iter().find(|c| c.court_id == 1).unwrap();
        assert_eq!(
            neu.sets,
            vec![(21, 15), (11, 8)],
            "der Stand ist mitgewandert"
        );
        assert_eq!(alt.match_id, 0, "das alte Feld ist leer");
        assert_eq!(
            st.court_state(2).as_deref(),
            Some(r#"{"serving":{"team":"a"}}"#),
            "auch Aufschlag und Pause ziehen mit um"
        );
        assert_eq!(st.court_state(1), None);
    }

    #[test]
    fn moving_does_not_touch_a_court_that_counts_another_match() {
        // Ein verspäteter Umhänge-Auftrag darf keinen fremden Stand
        // überschreiben.
        let st = TabletState::default();
        st.attach_tablet(1);
        st.record_score(1, 99, vec![(5, 3)]); // ein ANDERES Spiel
        st.move_match_score(1, 2, 42);

        st.set_snapshot(snapshot(
            vec![match_on(99, Some(1), MatchStatus::OnCourt)],
            vec![(1, "Feld 1"), (2, "Feld 2")],
        ));
        let ov = st.overview();
        assert_eq!(
            ov.iter().find(|c| c.court_id == 1).unwrap().sets,
            vec![(5, 3)],
            "der fremde Stand bleibt, wo er ist"
        );
        assert_eq!(ov.iter().find(|c| c.court_id == 2).unwrap().match_id, 0);
    }

    #[test]
    fn overview_extracts_pause_and_serving_from_court_state() {
        // overview() übernimmt Pause + Aufschlag-Info 1:1 aus dem Tablet-
        // court_state (Grundlage für Kombi-Pausen-Countdown + Aufschlag-Punkt).
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        st.attach_tablet(101);
        st.set_court_state(
            101,
            r#"{"serving":{"team":"b","index":1},"pause":{"kind":"game","endsAt":1700000000000}}"#
                .to_string(),
        );
        let ov = st.overview();
        let c = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert_eq!(c.serving_team, Some(2));
        assert_eq!(c.serving_player, Some(1));
        let pause = c.pause.as_ref().expect("pause present");
        assert_eq!(pause.get("kind").and_then(|v| v.as_str()), Some("game"));
        assert_eq!(
            pause.get("endsAt").and_then(|v| v.as_i64()),
            Some(1_700_000_000_000)
        );
    }

    #[test]
    fn overview_has_no_pause_without_court_state() {
        // Kein court_state (kein zählendes Tablet) → pause = None.
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        let ov = st.overview();
        let c = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert!(c.pause.is_none());
    }

    #[test]
    fn overview_fills_location_only_for_multi_hall_tournaments() {
        use crate::btp::model::BtpLocation;
        // Ein-Hallen-Turnier (snapshot()-Helfer setzt locations leer):
        // location bleibt überall leer.
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        for c in st.overview() {
            assert_eq!(c.location, "");
        }
        // Mehr-Hallen-Turnier: Feld 101 in „Halle 1", Feld 401 in „Halle 2".
        let mut snap = snapshot(
            vec![
                match_on(1, Some(101), MatchStatus::OnCourt),
                match_on(2, Some(401), MatchStatus::OnCourt),
            ],
            vec![(101, "1"), (401, "1")],
        );
        snap.locations = vec![
            BtpLocation {
                id: 1,
                name: "Halle 1".to_string(),
            },
            BtpLocation {
                id: 2,
                name: "Halle 2".to_string(),
            },
        ];
        // court_infos[1] ist Feld 401 → der Halle 2 zuordnen.
        snap.court_infos[1].location_id = Some(2);
        st.set_snapshot(snap);
        let ov = st.overview();
        assert_eq!(
            ov.iter().find(|o| o.court_id == 101).unwrap().location,
            "Halle 1"
        );
        assert_eq!(
            ov.iter().find(|o| o.court_id == 401).unwrap().location,
            "Halle 2"
        );
        // Das Komposit-Label kombiniert Halle und Feldname.
        assert_eq!(st.court_display_label(401), "Halle 2 · 1");
    }

    /// Spec tablet-stand-robust, Regel A: Die Host-Sätze im `match_assigned`
    /// kommen aus dem Live-Stand — nur fürs Spiel auf dem Feld, ohne
    /// abschließendes 0:0, und gar nicht beim Legacy-Schalter (AK10).
    #[test]
    fn push_match_traegt_hostsets_aus_live_scores() {
        let st = TabletState::default();
        let mut m = match_on(1, Some(101), MatchStatus::OnCourt);
        m.sets = Vec::new();
        st.set_snapshot(snapshot(vec![m], vec![(101, "Court 1")]));
        assert!(st.host_sets(101, 1, false).is_empty(), "nichts gezählt");

        st.record_score(101, 1, vec![(21, 10), (5, 3)]);
        let ab = |a, b| relay_proto::SetAb { a, b };
        assert_eq!(st.host_sets(101, 1, false), vec![ab(21, 10), ab(5, 3)]);
        assert!(
            st.host_sets(101, 1, true).is_empty(),
            "Legacy: keine Host-Sätze"
        );
        assert!(st.host_sets(101, 2, false).is_empty(), "anderes Spiel");
        assert!(st.host_sets(102, 1, false).is_empty(), "anderes Feld");

        // Zwischen den Sätzen führt der Host ein 0:0 — das reist nicht mit.
        st.record_score(101, 1, vec![(21, 10), (0, 0)]);
        assert_eq!(st.host_sets(101, 1, false), vec![ab(21, 10)]);
        st.record_score(101, 1, vec![(0, 0)]);
        assert!(
            st.host_sets(101, 1, false).is_empty(),
            "0:0 ist „nichts bekannt“"
        );
    }

    // ── Über Kreuz (Spec tablet-stand-robust, Regel A; AK24) ───────────

    fn feld_mit_spiel() -> TabletState {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        st
    }

    #[test]
    fn host_uebernimmt_cloud_stand_mit_stale_filter() {
        let st = feld_mit_spiel();
        let stand = r#"{"match":{"matchId":1},"rev":7,"history":[1,2]}"#;
        assert!(st.uebernimm_cloud_stand(101, 1, stand.to_string()));
        assert_eq!(
            st.court_state(101).as_deref(),
            Some(stand),
            "voller Stand samt Undo"
        );
        assert_eq!(st.court_state_quelle(101), Some(StandQuelle::Cloud));
        // Ein LAN-Tablet, das übernimmt, bekommt genau diesen Stand
        // (`state_restore` liest `court_state`).

        // Stale: anderes Spiel laut Relay, anderes Spiel im Zustand,
        // Feld ohne Spiel, zu groß.
        assert!(!st.uebernimm_cloud_stand(101, 2, stand.to_string()));
        assert!(!st.uebernimm_cloud_stand(101, 1, r#"{"match":{"matchId":2}}"#.to_string()));
        assert!(!st.uebernimm_cloud_stand(102, 1, stand.to_string()));
        assert!(!st.uebernimm_cloud_stand(101, 0, stand.to_string()));
        let zu_gross = format!(r#"{{"blob":"{}"}}"#, "x".repeat(relay_proto::MAX_STATE_LEN));
        assert!(!st.uebernimm_cloud_stand(101, 1, zu_gross));
        assert_eq!(
            st.court_state(101).as_deref(),
            Some(stand),
            "der vorige Stand bleibt"
        );
        // Mit dem Ergebnis verschwindet auch die Herkunft.
        st.clear_court(101);
        assert_eq!(st.court_state_quelle(101), None);
    }

    /// Riegel 1: Ein Zustand aus der Cloud wird nicht an den Relay
    /// zurückgespiegelt — die Sätze schon.
    #[test]
    fn score_mirror_ohne_echo_bei_cloud_quelle() {
        let st = feld_mit_spiel();
        st.record_score(101, 1, vec![(3, 2)]);
        assert!(st.uebernimm_cloud_stand(101, 1, r#"{"rev":7}"#.to_string()));
        let spiegel = st.score_mirror_of(101).unwrap();
        assert_eq!(spiegel.sets, vec![(3, 2)]);
        assert_eq!(spiegel.state, None, "kein Echo");
        // Ein LAN-Zustand reist wie bisher mit.
        st.set_court_state(101, r#"{"rev":8}"#.to_string());
        assert_eq!(st.court_state_quelle(101), Some(StandQuelle::Lan));
        assert_eq!(
            st.score_mirror_of(101).unwrap().state.as_deref(),
            Some(r#"{"rev":8}"#)
        );
    }

    /// Riegel 3: Hält ein LAN-Tablet das Feld, gilt dessen Zustand.
    #[test]
    fn cloud_stand_verworfen_bei_aktivem_lan_halter() {
        let st = feld_mit_spiel();
        let token = st.claim_court(101, "dev-lan");
        st.set_court_state(101, r#"{"rev":8}"#.to_string());
        assert!(!st.uebernimm_cloud_stand(101, 1, r#"{"rev":99}"#.to_string()));
        assert_eq!(st.court_state(101).as_deref(), Some(r#"{"rev":8}"#));
        assert_eq!(st.court_state_quelle(101), Some(StandQuelle::Lan));
        assert_eq!(
            st.doppelbetrieb_gemeldet.lock().unwrap().get(&101),
            Some(&1),
            "einmal je Feld und Spiel gemeldet"
        );

        // Das LAN-Tablet bricht kurz weg (WLAN): Sein frischer Zustand hat
        // noch Vorrang — bei der Rückkehr braucht es ihn.
        st.release_court(101, token);
        assert!(!st.court_occupied(101));
        assert!(!st.uebernimm_cloud_stand(101, 1, r#"{"rev":99}"#.to_string()));
        assert_eq!(st.court_state(101).as_deref(), Some(r#"{"rev":8}"#));

        // Bleibt es weg, übernimmt nach der Frist das Cloud-Tablet.
        let alt = std::time::Instant::now()
            .checked_sub(LAN_VORRANG + std::time::Duration::from_secs(1))
            .expect("Instant weit genug in der Vergangenheit");
        st.court_state_quelle
            .write()
            .unwrap()
            .insert(101, (StandQuelle::Lan, alt));
        assert!(st.uebernimm_cloud_stand(101, 1, r#"{"rev":99}"#.to_string()));
        assert_eq!(st.court_state_quelle(101), Some(StandQuelle::Cloud));
    }

    /// Was aus dem Internet ins Hallennetz weitergeht, muss wenigstens die
    /// Form eines Zustands haben.
    #[test]
    fn cloud_stand_muss_ein_json_objekt_sein() {
        let st = feld_mit_spiel();
        for kaputt in ["", "kein json", "[1,2]", "7", "\"text\"", "null"] {
            assert!(
                !st.uebernimm_cloud_stand(101, 1, kaputt.to_string()),
                "{kaputt}"
            );
        }
        assert!(st.court_state(101).is_none());
        assert!(st.uebernimm_cloud_stand(101, 1, r#"  {"rev":1}"#.to_string()));
    }

    /// AK10: Mit `reconnect_legacy_rev` trägt `match_assigned` keine
    /// Host-Sätze — der Schalter bleibt der vollständige Laufzeit-Rollback.
    #[test]
    fn hostsets_leer_bei_legacy_schalter() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        st.record_score(101, 1, vec![(21, 10), (5, 3)]);
        assert!(!st.host_sets(101, 1, false).is_empty());
        assert!(st.host_sets(101, 1, true).is_empty());
    }

    /// Die BTP-Sätze eines Spiels zählen NICHT als Host-Sätze: Kommt ein
    /// Spiel mit alten Sätzen in BTP neu aufs Feld, beginnt das Tablet bei
    /// 0:0. Nach einem Neustart kommt der Live-Stand aus `live-scores.json`.
    #[test]
    fn hostsets_ohne_btp_rueckfall_aber_aus_live_scores_json() {
        let st = TabletState::default();
        // `match_on` setzt in BTP sets = [(5, 3)]; kein Tablet hat gemeldet.
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        assert!(st.host_sets(101, 1, false).is_empty());

        // Neustart: Der Live-Stand wird aus der Datei geladen.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live-scores.json");
        let vorher = TabletState::default();
        vorher.set_scores_path(path.clone());
        vorher.record_score(101, 1, vec![(21, 10), (5, 3)]);
        vorher.flush_scores();
        st.load_scores(&path);
        assert_eq!(
            st.host_sets(101, 1, false),
            vec![
                relay_proto::SetAb { a: 21, b: 10 },
                relay_proto::SetAb { a: 5, b: 3 }
            ]
        );
    }

    /// Schlanker Spiegel-Blick fürs Relay (v0.9.200): dieselbe effektive
    /// Satzstand-Auswahl wie `monitor_court` (Tablet-Stand vor BTP-Stand),
    /// aber ohne das Klonen des vollen `BtpMatch` — der Spiegel läuft bei
    /// jedem Nudge und im 2-s-Sweep über alle Felder.
    #[test]
    fn score_mirror_of_returns_the_effective_court_state() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        // Ohne Tablet: BTP-Stand (match_on setzt sets = [(5,3)]), kein State.
        assert_eq!(
            st.score_mirror_of(101),
            Some(ScoreMirror {
                match_id: 1,
                sets: vec![(5, 3)],
                state: None,
            })
        );
        // Tablet zählt und spiegelt seinen Zustand: beides kommt mit.
        st.record_score(101, 1, vec![(11, 9)]);
        st.set_court_state(101, r#"{"match":{"matchId":1}}"#.into());
        assert_eq!(
            st.score_mirror_of(101),
            Some(ScoreMirror {
                match_id: 1,
                sets: vec![(11, 9)],
                state: Some(r#"{"match":{"matchId":1}}"#.to_string()),
            })
        );
        // Feld ohne Match → nichts zu spiegeln.
        assert_eq!(st.score_mirror_of(102), None);
    }

    #[test]
    fn monitor_court_returns_match_with_effective_sets() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1"), (102, "Court 2")],
        ));
        // Ohne Tablet: Satzstand aus BTP (match_on setzt sets = [(5,3)]).
        let mc = st.monitor_court(101);
        assert_eq!(mc.tournament_name, "T");
        assert_eq!(mc.current_match.as_ref().unwrap().id, 1);
        assert_eq!(mc.sets, vec![(5, 3)]);
        assert!(mc.court_state.is_none());
        // Mit Tablet-Score: der Satzstand kommt vom Tablet.
        st.record_score(101, 1, vec![(21, 19), (8, 4)]);
        assert_eq!(st.monitor_court(101).sets, vec![(21, 19), (8, 4)]);
        // Tablet getrennt (Browser zu): der zuletzt bekannte Stand bleibt
        // stehen – der Monitor fällt NICHT auf den BTP-Stand zurück.
        st.detach_tablet(101);
        assert_eq!(st.monitor_court(101).sets, vec![(21, 19), (8, 4)]);
        // Leeres Feld: kein Match.
        assert!(st.monitor_court(102).current_match.is_none());
    }

    #[test]
    fn tablet_score_is_trusted_even_when_disconnected() {
        // Regression: Ein kurzer WS-Aussetzer (connected=false) darf weder
        // den Liveticker-Push (apply_tablet_scores) noch die Übersicht
        // (overview) auf BTPs 0:0/Poll-Stand zurückwerfen.
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        );
        st.set_snapshot(snap.clone());
        st.record_score(101, 1, vec![(21, 19), (8, 4)]);
        st.detach_tablet(101); // Browser zu / Netz weg → connected=false
                               // apply_tablet_scores überschreibt den BTP-Stand trotzdem.
        st.apply_tablet_scores(&mut snap);
        assert_eq!(snap.matches[0].sets, vec![(21, 19), (8, 4)]);
        // overview zeigt den Tablet-Stand, markiert das Tablet aber als offline.
        let ov = st.overview();
        let c = ov.iter().find(|o| o.court_id == 101).unwrap();
        assert_eq!(c.sets, vec![(21, 19), (8, 4)]);
        assert!(!c.tablet_connected);
    }

    #[test]
    fn live_scores_persist_and_reload_across_restart() {
        // Simuliert einen App-Neustart: Stand sichern, neue Instanz lädt ihn
        // und zeigt ihn (auch ohne verbundenes Tablet) statt BTPs 0:0.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live-scores.json");

        let st = TabletState::default();
        st.set_scores_path(path.clone());
        st.record_score(101, 7, vec![(21, 5), (2, 9)]);
        // Seit der Entprellung (Spec monitor-livestand-push, S2) schreibt der
        // Punkt nicht mehr selbst — im Betrieb tut es der Sekundentakt des
        // Sync-Loops, hier der ausdrückliche Flush.
        assert!(!path.exists(), "der Punkt allein schreibt nicht");
        st.flush_scores();
        assert!(path.exists());

        // „Neustart": frische Instanz, gleiches Match noch OnCourt.
        let st2 = TabletState::default();
        st2.load_scores(&path);
        let mut snap = snapshot(
            vec![match_on(7, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        );
        st2.set_snapshot(snap.clone());
        // monitor_court + apply_tablet_scores liefern den wiederhergestellten Stand.
        assert_eq!(st2.monitor_court(101).sets, vec![(21, 5), (2, 9)]);
        st2.apply_tablet_scores(&mut snap);
        assert_eq!(snap.matches[0].sets, vec![(21, 5), (2, 9)]);

        // clear_court entfernt den Stand auch aus der Datei.
        st2.set_scores_path(path.clone());
        st2.clear_court(101);
        let st3 = TabletState::default();
        st3.load_scores(&path);
        st3.set_snapshot(snapshot(
            vec![match_on(7, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        assert_eq!(st3.monitor_court(101).sets, vec![(5, 3)]); // wieder BTP-Stand
    }

    #[test]
    fn a_second_recall_at_the_meeting_point_becomes_the_last_one() {
        // Wer dreimal „Nachruf" drückt und dreimal „Zweiter Aufruf" hört,
        // erfährt nie, dass es der letzte vor der kampflosen Wertung war.
        // Die Desktop-Oberfläche eskaliert seit jeher 2 → 3; die
        // Turnierleitungs-Seite muss dasselbe tun, und gezählt wird an einer
        // Stelle: hier.
        let st = TabletState::default();
        assert_eq!(st.note_prep_call(42, "team1"), 2, "der erste Nachruf");
        assert_eq!(st.note_prep_call(42, "team1"), 3);
        assert_eq!(
            st.note_prep_call(42, "team1"),
            3,
            "mehr als drei gibt es nicht"
        );
        // Die andere Partei zählt für sich — sie war ja vielleicht längst da.
        assert_eq!(st.note_prep_call(42, "team2"), 2);
    }

    #[test]
    fn the_display_state_drops_only_the_heavy_replay_fields() {
        // Anzeigen (Court-Monitore, Übersicht, TL) brauchen den
        // Wiedergabe-Ballast des Tabletts nicht: `history` (bis zu 50
        // Stände, jeder mit einer Vollkopie des Ballwechsel-Protokolls)
        // und `rallyLog` machen den Anzeige-Zustand spät im Match
        // zweistellig kilobytegroß — und der geht bei jedem Abruf an
        // jeden Monitor. Alles ANDERE bleibt bewusst drin: Ein
        // Weglassen nach Positivliste risse jedem künftigen Feld den
        // Boden weg, das eine Anzeige liest.
        let st = TabletState::default();
        st.set_court_state(
            1,
            r#"{"serving":{"team":"a"},"pause":null,"startedAt":7,
                "history":[{"a":1,"rallyLog":["A","B"]}],"rallyLog":["A"],
                "finished":false,"teamOnSide":{"a":"links"}}"#
                .into(),
        );
        let schlank = st.display_court_state(1).expect("gerade gesetzt");
        let v: serde_json::Value = serde_json::from_str(&schlank).unwrap();
        assert!(v.get("history").is_none(), "Wiedergabe-Verlauf fällt weg");
        assert!(
            v.get("rallyLog").is_none(),
            "Ballwechsel-Protokoll fällt weg"
        );
        assert_eq!(v["serving"]["team"], "a", "Aufschlag bleibt");
        assert_eq!(v["startedAt"], 7, "Startzeit bleibt");
        assert_eq!(v["finished"], false, "Ende-Kennzeichen bleibt");
        assert!(v.get("teamOnSide").is_some(), "Seitenzuordnung bleibt");
        assert!(
            v.get("pause").is_some(),
            "auch ein leeres Pausenfeld bleibt"
        );

        // Das Tablet bekommt beim Wiederverbinden weiterhin ALLES — sonst
        // verlöre es sein Rückgängig-Gedächtnis.
        let voll = st.court_state(1).expect("gerade gesetzt");
        assert!(voll.contains("history"), "voller Stand bleibt vollständig");

        // Und das gilt AUCH über die Cloud: Der Spiegel an den Relay wird
        // dort zum `StateRestore` eines Cloud-Tabletts — er muss den
        // vollen Stand tragen, nicht die Anzeige-Fassung (Review-Fund
        // 18.08.2026).
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(1), MatchStatus::OnCourt)],
            vec![(1, "Court 1")],
        ));
        let spiegel = st
            .score_mirror_of(1)
            .and_then(|m| m.state)
            .expect("Spiegel vorhanden");
        assert!(
            spiegel.contains("history"),
            "der Cloud-Spiegel trägt den vollen Stand — ein Ersatz-Tablet \
             stellt daraus sein Rückgängig-Gedächtnis wieder her"
        );

        // Unparsbares bleibt unangetastet (lieber unverändert als leer).
        st.set_court_state(2, "kein json".into());
        assert_eq!(st.display_court_state(2).as_deref(), Some("kein json"));
    }

    #[test]
    fn set_court_state_verwirft_ueber_deckel_und_laesst_alten_stand() {
        // Vor Format 2 hatte der LAN-Server keinen Deckel, das Relay einen
        // stillen. Jetzt gilt überall derselbe — und ein zu großer Stand
        // darf den guten vorigen nicht verdrängen (Spec tablet-stand-robust,
        // AK13): Ein übernehmendes Tablet bekommt lieber den letzten
        // passenden Stand als gar keinen.
        let st = TabletState::default();
        st.set_court_state(1, r#"{"serving":{"team":"a"},"history":[]}"#.into());
        let gut = st.court_state(1).expect("gerade gesetzt");
        let anzeige = st.display_court_state(1).expect("gerade gesetzt");

        let zu_gross = format!(r#"{{"blob":"{}"}}"#, "x".repeat(relay_proto::MAX_STATE_LEN));
        st.set_court_state(1, zu_gross);
        assert_eq!(st.court_state(1).as_deref(), Some(gut.as_str()));
        assert_eq!(st.display_court_state(1).as_deref(), Some(anzeige.as_str()));

        // Genau an der Grenze wird noch angenommen.
        let rand = "y".repeat(relay_proto::MAX_STATE_LEN);
        st.set_court_state(1, rand.clone());
        assert_eq!(st.court_state(1), Some(rand));

        // Ein Feld ohne vorigen Stand bleibt ohne Stand.
        st.set_court_state(2, "z".repeat(relay_proto::MAX_STATE_LEN + 1));
        assert!(st.court_state(2).is_none());
        assert!(st.display_court_state(2).is_none());
    }

    #[test]
    fn deckel_log_nur_einmal_je_match() {
        // Ein Gerät über dem Deckel meldet bei JEDEM Punkt einen zu großen
        // Stand. Eine Zeile je Punkt flutete das Diagnose-Log; eine je Feld
        // und Spiel reicht, um den Fall zu finden.
        let st = TabletState::default();
        assert!(st.deckel_erstmals(1, 7), "erster Fall wird gemeldet");
        assert!(!st.deckel_erstmals(1, 7), "derselbe nicht noch einmal");
        assert!(st.deckel_erstmals(2, 7), "ein anderes Feld schon");
        assert!(st.deckel_erstmals(1, 8), "das nächste Spiel am Feld auch");
        assert!(!st.deckel_erstmals(1, 8));
    }

    #[test]
    fn tl_push_nudges_reach_subscribers_and_dead_ones_are_dropped() {
        // TL-Push (Spec tl-web-push): Der Anstoß-Kanal trägt nur die
        // Revisionsnummer; tote Sender (Seite weg) werden beim nächsten
        // Nudge ausgesiebt, ein ausgetragener bekommt nichts mehr.
        let st = TabletState::default();
        let (tx1, mut rx1) = tokio::sync::mpsc::unbounded_channel::<String>();
        let (tx2, rx2) = tokio::sync::mpsc::unbounded_channel::<String>();
        assert!(st.subscribe_tl(&tx1));
        assert!(st.subscribe_tl(&tx2));
        drop(rx2); // Gerät weg — der Sender ist tot.
        st.notify_tl(7);
        assert_eq!(rx1.try_recv().unwrap(), "{\"rev\":7}");
        st.unsubscribe_tl(&tx1);
        st.notify_tl(8);
        assert!(
            rx1.try_recv().is_err(),
            "ausgetragen heißt: keine Nudges mehr"
        );
    }

    #[test]
    fn tl_push_subscriptions_are_capped() {
        // Fan-out-Deckel wie beim Monitor-Nudge: Über der Grenze wird das
        // Abo abgelehnt und die Seite fällt still auf ihren Poll zurück.
        let st = TabletState::default();
        let mut halter = Vec::new();
        for _ in 0..MAX_TL_PUSH_SUBS {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            assert!(st.subscribe_tl(&tx));
            halter.push((tx, rx));
        }
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        assert!(!st.subscribe_tl(&tx), "über dem Deckel wird abgelehnt");
    }

    #[test]
    fn the_tl_takt_only_works_while_someone_is_watching() {
        // Ohne offenen Push-Kanal und ohne frischen Abruf hat der
        // Erkennungstakt nichts zu tun — sonst läse ein Turnier ganz ohne
        // TL-Gerät sekündlich die Config von Platte und serialisierte den
        // vollen Zustand (Review 18.08.2026).
        let st = TabletState::default();
        assert!(!st.tl_interest(100_000), "niemand da");
        st.note_tl_request(100_000);
        assert!(st.tl_interest(130_000), "Abruf vor 30 s zählt");
        assert!(
            !st.tl_interest(200_000),
            "eine Minute nach dem letzten Abruf ist Ruhe"
        );
        // Ein offener Kanal zählt für sich, auch ohne jeden Abruf.
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        st.subscribe_tl(&tx);
        assert!(st.tl_interest(999_000), "offener Kanal zählt");
    }

    #[test]
    fn the_tl_state_cache_round_trips() {
        // Antwort-Cache des Erkennungstakts (Spec tl-web-push): Was der
        // Takt ablegt, liest der LAN-Handler unverändert zurück.
        let st = TabletState::default();
        assert!(st.tl_state_cache().is_none(), "kalt = kein Cache");
        st.set_tl_state_cache(3, "\"tag-3\"".into(), "{}".into(), 1_000);
        let c = st.tl_state_cache().expect("gerade abgelegt");
        assert_eq!(
            (c.rev, c.etag.as_str(), c.json.as_str(), c.gebaut_ms),
            (3, "\"tag-3\"", "{}", 1_000)
        );
    }

    #[test]
    fn a_match_returning_to_a_court_starts_its_calls_from_the_beginning() {
        // Die Standzeit wird beim Verlassen des Feldes vergessen — die
        // Aufrufe müssen es auch. Sonst zeigte ein gerade erst aufgerufenes
        // Spiel „3. Aufruf erfolgt", und der Aufruf-Knopf verschwände
        // dauerhaft: Die Turnierleitung könnte es nicht mehr rufen.
        let st = TabletState::default();
        st.note_court_call(101, 42, false);
        st.note_court_call(101, 42, false);
        assert_eq!(st.calls_made(101, 42), 3);

        // Feld geräumt (Spiel 42 steht nirgends mehr).
        st.reconcile_on_court(&HashMap::new(), 5_000);
        // Und später wieder aufgerufen.
        st.reconcile_on_court(&HashMap::from([(101, 42)]), 9_000);
        assert_eq!(
            st.calls_made(101, 42),
            0,
            "frisch auf dem Feld heißt: noch kein Aufruf gesprochen"
        );
    }

    #[test]
    fn an_announcement_device_without_a_hall_answers_for_a_job_without_one() {
        // Ein Auftrag ohne Halle geht an JEDES Gerät. Dann muss auch jedes
        // Gerät als Zuhörer dafür zählen — sonst meldete die Seite „kein
        // Ansage-Gerät verbunden", während der Aufruf gerade erklingt, und
        // jemand ruft zur Sicherheit per Funk ein zweites Mal.
        let st = TabletState::default();
        st.announce_jobs_since("Halle A", 0, 10_000, true);
        assert!(
            st.has_announce_listener("", 10_000),
            "das Gerät in Halle A hört auch den Aufruf ohne Halle"
        );
    }

    #[test]
    fn relay_bekommt_auftraege_ohne_erst_ansage_und_ohne_zuhoerer_meldung() {
        // Spec `ansage-ferne-halle`: Der Relay-Client holt alle Hallen ab,
        // ohne `court_assigned` (der Cloud-Slave erkennt neue Spiele selbst)
        // — und sein Abruf macht niemanden zum Ansage-Gerät.
        let st = TabletState::default();
        let a = st.publish_announce_job(
            "Halle 2".into(),
            AnnounceJobKind::CourtCall {
                court_id: 7,
                match_id: 9,
                stage: 2,
                side: relay_proto::PrepCallSide::Both,
            },
            10_000,
        );
        st.publish_announce_job(
            "Halle 2".into(),
            AnnounceJobKind::CourtAssigned {
                court_id: 7,
                match_id: 9,
            },
            10_000,
        );
        let b = st.publish_announce_job(
            "Halle 1".into(),
            AnnounceJobKind::StartPlay {
                court_id: 1,
                match_id: 2,
            },
            10_000,
        );
        let jobs = st.announce_jobs_fuer_relay(0, 10_000);
        assert_eq!(jobs.iter().map(|j| j.id).collect::<Vec<_>>(), vec![a, b]);
        assert_eq!(st.announce_jobs_fuer_relay(a, 10_000).len(), 1);
        assert!(st
            .announce_jobs_fuer_relay(0, 10_000 + ANNOUNCE_JOB_TTL_MS)
            .is_empty());
        assert!(!st.has_announce_listener("Halle 2", 10_000));
    }

    #[test]
    fn ein_cloud_slave_der_auftraege_spricht_zaehlt_als_ansage_geraet() {
        let st = TabletState::default();
        assert!(!st.has_announce_listener("Halle 2", 10_000));
        st.ferne_ansage_setzen(vec!["halle 2 ".into()], 10_000);
        assert!(st.has_announce_listener("Halle 2", 10_000));
        assert!(
            !st.has_announce_listener("Halle 1", 10_000),
            "nur seine Halle"
        );
        // Bleibt die Abfrage aus, verfällt die Zusage wie im Hallennetz.
        assert!(!st.has_announce_listener("Halle 2", 10_000 + ANNOUNCE_LISTENER_TTL_MS));
        // Eine leere Meldung (Slave weg oder Ansagen aus) nimmt sie zurück.
        st.ferne_ansage_setzen(Vec::new(), 20_000);
        assert!(!st.has_announce_listener("Halle 2", 20_000));
    }

    #[test]
    fn made_up_hall_names_cannot_grow_the_listener_list_without_end() {
        // Die Abhol-Route ist im Hallennetz offen. Ohne Grenze könnte ein
        // fehlkonfiguriertes (oder böswilliges) Gerät mit wechselnden
        // Hallennamen den Speicher des Turnier-PCs volllaufen lassen —
        // mitsamt Tablet-Server und BTP-Übertragung.
        let st = TabletState::default();
        for i in 0..500 {
            st.announce_jobs_since(&format!("Halle {i}"), 0, 10_000, true);
        }
        assert!(
            st.announce_listener_count() <= 64,
            "die Liste bleibt beschränkt, war aber {}",
            st.announce_listener_count()
        );
        // Ein überlanger Name wird gekappt statt in voller Länge behalten.
        st.announce_jobs_since(&"A".repeat(4096), 0, 10_000, true);
        assert!(st.longest_announce_listener_key() <= 128);
    }

    #[test]
    fn a_hall_counts_as_covered_while_a_device_is_picking_up_announcements() {
        // Die Turnierleitung muss erfahren, wenn ihr Aufruf nirgends
        // erklingt. Wer Aufträge abholt, ist ein Ansage-Gerät — einen
        // anderen Nachweis gibt es nicht, und einen zweiten Meldeweg
        // bräuchte es dafür auch nicht.
        let st = TabletState::default();
        assert!(!st.has_announce_listener("Halle A", 10_000));

        st.announce_jobs_since("Halle A", 0, 10_000, true);
        assert!(st.has_announce_listener("Halle A", 10_000));
        assert!(
            !st.has_announce_listener("Halle B", 10_000),
            "nur die eigene Halle"
        );

        // Ein Gerät ohne eingestellte Halle spricht für alle (Einzelhalle).
        st.announce_jobs_since("", 0, 10_000, true);
        assert!(st.has_announce_listener("Halle B", 10_000));

        // Und wer lange nicht mehr abgeholt hat, zählt nicht mehr.
        assert!(!st.has_announce_listener("Halle A", 10_000 + 60_000));
    }

    #[test]
    fn an_announcement_job_reaches_only_its_own_hall() {
        // In einer Zwei-Hallen-Veranstaltung darf der Aufruf für Halle B
        // nicht aus den Lautsprechern von Halle A kommen. Ein Gerät ohne
        // eingestellte Halle (Einzelhallen-Betrieb) hört alles.
        let st = TabletState::default();
        let now = 100_000;
        st.publish_announce_job(
            "Halle B".to_string(),
            AnnounceJobKind::CourtCall {
                court_id: 7,
                match_id: 42,
                stage: 2,
                side: relay_proto::PrepCallSide::Both,
            },
            now,
        );
        assert!(st.announce_jobs_since("Halle A", 0, now, true).is_empty());
        assert_eq!(st.announce_jobs_since("Halle B", 0, now, true).len(), 1);
        assert_eq!(
            st.announce_jobs_since("", 0, now, true).len(),
            1,
            "ohne Halle: alles"
        );
    }

    #[test]
    fn an_announcement_nobody_could_play_expires_instead_of_arriving_late() {
        // Ein Ansage-Gerät, das eine Minute weg war, darf beim Wiederkommen
        // nicht die Aufrufe der letzten Minute nachplärren — die Spiele
        // laufen längst.
        let st = TabletState::default();
        let job = AnnounceJobKind::PrepCall {
            match_id: 42,
            side: relay_proto::PrepCallSide::Both,
            stage: 2,
        };
        st.publish_announce_job(String::new(), job, 100_000);
        assert_eq!(
            st.announce_jobs_since("", 0, 155_000, true).len(),
            1,
            "55 s: noch gültig"
        );
        assert!(
            st.announce_jobs_since("", 0, 161_000, true).is_empty(),
            "nach 60 s verfällt der Auftrag"
        );
    }

    #[test]
    fn each_announcement_device_picks_up_only_what_it_has_not_heard() {
        // Dieselbe Buchführung wie beim Freitext: fortlaufende Nummer, das
        // Gerät merkt sich die letzte. Sonst spräche es bei jeder Abfrage
        // alles noch einmal.
        let st = TabletState::default();
        let kind = AnnounceJobKind::CourtCall {
            court_id: 1,
            match_id: 7,
            stage: 2,
            side: relay_proto::PrepCallSide::Both,
        };
        let first = st.publish_announce_job(String::new(), kind.clone(), 1_000);
        let second = st.publish_announce_job(String::new(), kind, 1_000);
        assert!(second > first, "die Nummer läuft weiter");
        let neu = st.announce_jobs_since("", first, 1_000, true);
        assert_eq!(neu.len(), 1);
        assert_eq!(neu[0].id, second);
        assert!(st.announce_jobs_since("", second, 1_000, true).is_empty());
    }

    #[test]
    fn the_call_stage_is_counted_at_the_host_not_on_the_device() {
        // Zweiter und dritter Aufruf müssen auf jedem Gerät dieselbe Zahl
        // zeigen. Zählte jeder Browser für sich, riefe die eine Turnierleitung
        // zum zweiten Mal, während die andere schon beim dritten ist — und
        // niemand wüsste, ob das Spiel gleich gestrichen wird.
        let st = TabletState::default();
        assert_eq!(st.calls_made(101, 7), 0, "noch kein Aufruf gesprochen");
        assert_eq!(
            st.note_court_call(101, 7, false),
            2,
            "der erneute Aufruf ist der 2."
        );
        assert_eq!(st.note_court_call(101, 7, false), 3);
        assert_eq!(st.calls_made(101, 7), 3, "und jedes Gerät liest dieselbe 3");
    }

    #[test]
    fn repeated_calls_keep_counting_beyond_the_third() {
        // Option „Aufrufe unbegrenzt" (Feldtest 17.08.2026): Die TL-Seite
        // darf beliebig oft rufen — der Zähler läuft dann ehrlich weiter,
        // statt bei drei festzuhängen. Ab dem vierten Aufruf spricht das
        // Ansage-Gerät die schlichte Feld-Ansage ohne Stufenwort
        // (`AnnounceJobPlayer`): „Dritter und letzter Aufruf" noch einmal
        // wäre gelogen.
        let st = TabletState::default();
        st.note_court_call(101, 7, true);
        st.note_court_call(101, 7, true);
        assert_eq!(
            st.note_court_call(101, 7, true),
            4,
            "nach dem dritten kommt der vierte, kein Deckel"
        );
        assert_eq!(st.note_court_call(101, 7, true), 5);
        assert_eq!(st.calls_made(101, 7), 5, "jedes Gerät liest dieselbe 5");
        // Eine zeitliche Untergrenze (Uhr, maximal 3) drückt den Zähler
        // dabei nie wieder herunter.
        assert_eq!(st.note_court_call_at_least(101, 7, 3, SIDE_BOTH, true), 6);
        // Ein Gerät OHNE die Option dreht den geteilten Zähler nicht
        // zurück — treibt ihn aber auch nicht weiter über seinen Deckel
        // hinaus (sein Client bietet jenseits von 3 ohnehin keinen Knopf).
        assert_eq!(st.note_court_call(101, 7, false), 6);
    }

    #[test]
    fn without_the_option_the_counter_keeps_its_cap_of_three() {
        // Sicherheitsnetz aus dem Review 17.08.2026: Ohne „Aufrufe
        // unbegrenzt" bleibt der alte Deckel host-seitig bestehen — ein
        // Turnier ohne die Option darf sich nicht allein auf das
        // Client-Gating verlassen (alte tl.html-Stände, schnelle
        // Doppel-Tipps über Geschwister-Knöpfe).
        let st = TabletState::default();
        st.note_court_call(101, 7, false);
        st.note_court_call(101, 7, false);
        assert_eq!(st.note_court_call(101, 7, false), 3, "Deckel hält");
        assert_eq!(st.calls_made(101, 7), 3);
    }

    #[test]
    fn the_court_overview_carries_the_call_stage_for_every_ui() {
        // Nur wenn die Feld-Übersicht die Stufe mitliefert, kann auch die
        // Desktop-Oberfläche sehen, dass die Turnierleitungs-Seite gerufen
        // hat — sonst bliebe sie zurück und böte erneut den zweiten Aufruf
        // an, während die Halle den dritten gehört hat.
        let st = TabletState::default();
        let snap = snapshot(
            vec![match_on(7, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        );
        st.set_snapshot(snap.clone());
        assert_eq!(st.overview()[0].call_stage, 0, "noch nichts gesprochen");
        st.note_court_call(101, 7, false);
        assert_eq!(st.overview()[0].call_stage, 2);
    }

    #[test]
    fn the_desktop_reports_the_stage_it_actually_spoke() {
        // Die Desktop-Übersicht sagt beim ersten Druck den schlichten Aufruf
        // an (ohne Stufenwort) — das ist Stufe 1. Zählte der Turnier-PC das
        // als „einen weiteren Aufruf", stünde er sofort auf 2: Die
        // Turnierleitungs-Seite zeigte „2. Aufruf erfolgt", obwohl die Halle
        // erst einen gehört hat, und nach dem zweiten Druck verschwände dort
        // der Aufruf-Knopf ganz. Deshalb meldet der Desktop, was er
        // gesprochen hat, statt hochzählen zu lassen.
        let st = TabletState::default();
        assert_eq!(st.reached_court_call(101, 7, 1), 1, "schlichter Aufruf");
        assert_eq!(st.calls_made(101, 7), 1);
        assert_eq!(st.reached_court_call(101, 7, 2), 2, "„Zweiter Aufruf\"");
        assert_eq!(st.calls_made(101, 7), 2);
        // Eine niedrigere Meldung dreht nicht zurück (zwei Geräte gleichzeitig).
        assert_eq!(st.reached_court_call(101, 7, 1), 2);
        // Und ein anderes Spiel auf dem Feld beginnt von vorn.
        assert_eq!(st.reached_court_call(101, 8, 1), 1);
    }

    #[test]
    fn the_clock_can_lift_the_call_stage_without_skipping_a_step() {
        // Die Desktop-Übersicht sagt mindestens die Stufe an, die ihre Uhr
        // schon als fällig zeigt — sonst stünde am Feld „3. Aufruf fällig",
        // während der Knopf den zweiten ansagt. Diese Vorgabe darf die
        // gemeinsame Zählung anheben, aber nie zurückdrehen.
        let st = TabletState::default();
        assert_eq!(
            st.note_court_call_at_least(101, 7, 3, SIDE_BOTH, false),
            3,
            "die Uhr war weiter"
        );
        assert_eq!(
            st.note_court_call_at_least(101, 7, 2, SIDE_BOTH, false),
            3,
            "und eine niedrigere Vorgabe dreht nicht zurück"
        );
    }

    #[test]
    fn calling_both_parties_one_after_the_other_is_one_call_round() {
        // Spec tl-liste-vereinfachen E1: Ein Partei-Aufruf ist ein
        // vollwertiger Aufruf und zählt die Stufe hoch — aber nur EINMAL
        // je Runde. Wer erst Partei A und dann Partei B ruft, hat einmal
        // gerufen, nicht zweimal.
        let st = TabletState::default();
        assert_eq!(
            st.note_court_call_at_least(101, 7, 0, SIDE_TEAM1, false),
            2,
            "der erste Partei-Aufruf ist der zweite Aufruf"
        );
        assert_eq!(
            st.note_court_call_at_least(101, 7, 0, SIDE_TEAM2, false),
            2,
            "die andere Partei gehört zur selben Runde"
        );
        assert_eq!(st.calls_made(101, 7), 2, "alle Geräte lesen dieselbe 2");

        // Dieselbe Partei ein zweites Mal: das ist eine neue Runde.
        assert_eq!(st.note_court_call_at_least(101, 7, 0, SIDE_TEAM1, false), 3);
        assert_eq!(st.calls_made(101, 7), 3);
    }

    #[test]
    fn a_party_call_after_a_full_call_opens_the_next_stage() {
        // Nach einem Aufruf an beide Parteien ist die Runde voll — der
        // nächste Aufruf, egal an wen, ist der dritte und letzte.
        let st = TabletState::default();
        assert_eq!(st.note_court_call(101, 7, false), 2);
        assert_eq!(st.note_court_call_at_least(101, 7, 0, SIDE_TEAM2, false), 3);
        // Und die Gegenpartei schließt dieselbe (dritte) Runde ab.
        assert_eq!(st.note_court_call_at_least(101, 7, 0, SIDE_TEAM1, false), 3);
    }

    #[test]
    fn a_desktop_call_closes_the_round_for_the_web_side_too() {
        // Der Desktop-Aufruf gilt immer beiden Parteien und meldet nur
        // seine Stufe (`reached_court_call`). Ein anschließender
        // Partei-Aufruf von der TL-Seite muss deshalb die nächste Stufe
        // eröffnen — sonst hörte die Halle zweimal „Zweiter Aufruf".
        let st = TabletState::default();
        assert_eq!(st.reached_court_call(101, 7, 2), 2);
        assert_eq!(st.note_court_call_at_least(101, 7, 0, SIDE_TEAM1, false), 3);
    }

    #[test]
    fn a_new_match_on_the_court_starts_counting_calls_from_the_beginning() {
        // Sonst erbte das nächste Spiel die Stufe seines Vorgängers und
        // stünde sofort als „dritter Aufruf" da.
        let st = TabletState::default();
        st.note_court_call(101, 7, false);
        st.note_court_call(101, 7, false);
        assert_eq!(st.calls_made(101, 8), 0, "anderes Spiel, neue Zählung");
        assert_eq!(st.note_court_call(101, 8, false), 2);
        assert_eq!(st.calls_made(101, 7), 0, "und der Vorgänger ist vergessen");
    }

    #[test]
    fn die_gespeicherte_pause_ueberlebt_den_start_im_selben_turnier() {
        // Roadmap 06.09.2026: Nach Neustart/Update lief die Automatik wieder,
        // obwohl sie im TL-Web pausiert war. Beim Start wird die Pause samt
        // Turnierbezug aus der Config geladen; der erste Snapshot desselben
        // Turniers bestätigt sie nur.
        let st = TabletState::default();
        st.load_auto_assign_pause(true, "Köpi-Cup");
        st.set_snapshot(snap_named("Köpi-Cup"));
        assert!(st.auto_assign_paused(), "gleiches Turnier ⇒ Pause bleibt");
        st.set_snapshot(snap_named(""));
        assert!(st.auto_assign_paused(), "leerer Name ist kein Wechsel");
    }

    #[test]
    fn die_pause_verfaellt_bei_einem_anderen_turnier() {
        // Eine Pause vom Vortag darf das nächste Turnier nicht anhalten —
        // auch nicht direkt nach dem Start, wenn der erste Snapshot das
        // neue Turnier meldet (deshalb reist der Turnierbezug mit).
        let st = TabletState::default();
        st.load_auto_assign_pause(true, "Köpi-Cup Tag 1");
        st.set_snapshot(snap_named("Kreismeisterschaft"));
        assert!(!st.auto_assign_paused(), "anderes Turnier ⇒ Pause verfällt");

        // Auch zur Laufzeit: Turnierwechsel im laufenden Betrieb.
        st.load_auto_assign_pause(true, "Kreismeisterschaft");
        st.set_snapshot(snap_named("Kreismeisterschaft"));
        assert!(st.auto_assign_paused());
        st.set_snapshot(snap_named("Bezirksrangliste"));
        assert!(!st.auto_assign_paused());
    }

    #[test]
    fn dauerhafte_pause_schreibt_erst_die_config_und_dann_den_laufzeitzustand() {
        // Gemeinsamer Weg von TL-Web und Desktop-Knopf „Fortsetzen":
        // Turnierbezug aus dem Snapshot, Config und Arbeitsspeicher gleich.
        let st = TabletState::default();
        st.set_snapshot(snap_named("Köpi-Cup"));
        let mut cfg = crate::config::AppConfig::default();
        st.persist_auto_assign_pause(true, |anwenden| {
            anwenden(&mut cfg);
            Ok::<(), ()>(())
        })
        .unwrap();
        assert!(cfg.auto_assign_paused);
        assert_eq!(cfg.auto_assign_paused_tournament, "Köpi-Cup");
        assert!(st.auto_assign_paused());
        assert_eq!(st.auto_assign_paused_tournament(), "Köpi-Cup");

        // Fortsetzen leert den Turnierbezug in der Datei, damit eine alte
        // Pause nie wieder aufleben kann.
        st.persist_auto_assign_pause(false, |anwenden| {
            anwenden(&mut cfg);
            Ok::<(), ()>(())
        })
        .unwrap();
        assert!(!cfg.auto_assign_paused);
        assert!(cfg.auto_assign_paused_tournament.is_empty());
        assert!(!st.auto_assign_paused());
    }

    #[test]
    fn scheitert_das_schreiben_bleibt_die_pause_im_laufzeitzustand_stehen() {
        // Sonst hieße „Fortsetzen" am PC: Automatik läuft — bis zum nächsten
        // Start, der die Pause wieder aus der Datei lädt.
        let st = TabletState::default();
        st.load_auto_assign_pause(true, "Köpi-Cup");
        let ergebnis = st.persist_auto_assign_pause(false, |_| Err("Platte voll"));
        assert_eq!(ergebnis, Err("Platte voll"));
        assert!(
            st.auto_assign_paused(),
            "Pause bleibt, wenn die Datei nicht geschrieben wurde"
        );
        assert_eq!(st.auto_assign_paused_tournament(), "Köpi-Cup");
    }

    #[test]
    fn ohne_snapshot_bleibt_der_gemerkte_turnierbezug() {
        // BTP noch nicht verbunden: Der Turnierbezug kommt aus dem
        // Laufzeit-Zustand statt leer geschrieben zu werden.
        let st = TabletState::default();
        st.load_auto_assign_pause(false, "Köpi-Cup");
        let mut cfg = crate::config::AppConfig::default();
        st.persist_auto_assign_pause(true, |anwenden| {
            anwenden(&mut cfg);
            Ok::<(), ()>(())
        })
        .unwrap();
        assert_eq!(cfg.auto_assign_paused_tournament, "Köpi-Cup");
    }

    #[test]
    fn only_one_device_gets_a_walkover_proposal_to_work_on() {
        // Zwei Turnierleitungs-Geräte tippen im selben Moment „kampflos
        // werten". Ohne Anspruch schrieben beide dieselben Wertungen nach
        // BTP. Wer den Vorschlag nimmt, hat ihn — der andere sieht, dass
        // schon jemand da war.
        let st = TabletState::default();
        st.add_walkover_proposal(WalkoverProposal {
            id: "p-1".to_string(),
            entry_id: 10,
            retired_team: "Weber / Fischer".to_string(),
            draw_name: "HD B".to_string(),
            created_at_ms: 1_000,
        });
        let first = st.take_walkover_proposal("p-1");
        assert!(first.is_some(), "der erste bekommt den Vorschlag");
        assert!(
            st.take_walkover_proposal("p-1").is_none(),
            "der zweite geht leer aus"
        );
        // Ging gar nichts nach BTP, kommt er zurück und bleibt bearbeitbar.
        st.add_walkover_proposal(first.unwrap());
        assert!(st.take_walkover_proposal("p-1").is_some());
    }

    #[test]
    fn clearing_a_court_also_drops_its_pending_claim() {
        // Ein geräumtes Feld darf sofort wieder vergeben werden. Blieb die
        // Vormerkung des Schreibvorgangs stehen, wies der nächste Versuch mit
        // „hat gerade jemand anderes belegt" ab — bis zu 15 Sekunden lang,
        // obwohl das Feld sichtbar leer war.
        let st = TabletState::default();
        assert!(st.try_reserve_court(101, 7, 1_000));
        st.clear_court(101);
        assert!(
            st.reserved_courts(1_000).is_empty(),
            "die Vormerkung gehört zum Spiel, das gerade beendet wurde"
        );
        assert!(st.try_reserve_court(101, 8, 1_000), "und das Feld ist frei");
    }

    #[test]
    fn walkover_candidates_lists_scheduled_matches_of_the_entry() {
        let st = TabletState::default();
        // match_on setzt entry1_id = 10, entry2_id = 20.
        st.set_snapshot(snapshot(
            vec![
                match_on(1, Some(101), MatchStatus::OnCourt), // läuft – kein Kandidat
                match_on(2, None, MatchStatus::Scheduled),
                match_on(3, None, MatchStatus::Scheduled),
            ],
            vec![(101, "Court 1")],
        ));
        let cands = st.walkover_candidates(10);
        let ids: Vec<i64> = cands.iter().map(|c| c.match_id).collect();
        assert_eq!(ids, vec![2, 3]);
        assert!(cands.iter().all(|c| c.retired_is_team1));
        assert_eq!(cands[0].opponent, "Ben");
        // Fremde Entry → keine Kandidaten; Entry 0 (unaufgelöst) ebenfalls.
        assert!(st.walkover_candidates(999).is_empty());
        assert!(st.walkover_candidates(0).is_empty());
    }

    /// Regression: Eine Aufgabe gilt NUR für die Disziplin, in der aufgegeben
    /// wurde (die EntryID ist pro Draw/Disziplin eindeutig). Annas Einzel und
    /// das andere Doppel ihrer Partnerin dürfen NICHT als Walkover-Kandidaten
    /// auftauchen, wenn das gemeinsame Herrendoppel aufgibt.
    #[test]
    fn walkover_candidates_stay_within_the_retiring_entrys_discipline() {
        // Übriges HD-Spiel des Paares "Anna / Cara" (EntryID 100) → Kandidat.
        let mut hd_next = match_on(1, None, MatchStatus::Scheduled);
        hd_next.draw_name = "HD".into();
        hd_next.discipline = Discipline::MensDoubles;
        hd_next.team1 = vec![player("Anna"), player("Cara")];
        hd_next.entry1_id = 100;
        hd_next.team2 = vec![player("Eva"), player("Fia")];
        hd_next.entry2_id = 110;

        // Annas Einzel (EntryID 200) → KEIN Kandidat (andere Disziplin/Entry).
        let mut he_anna = match_on(2, None, MatchStatus::Scheduled);
        he_anna.draw_name = "HE".into();
        he_anna.team1 = vec![player("Anna")];
        he_anna.entry1_id = 200;
        he_anna.team2 = vec![player("Gustav")];
        he_anna.entry2_id = 300;

        // Caras anderes Doppel (EntryID 400) → KEIN Kandidat.
        let mut cara_other = match_on(3, None, MatchStatus::Scheduled);
        cara_other.draw_name = "DD".into();
        cara_other.discipline = Discipline::WomensDoubles;
        cara_other.team1 = vec![player("Cara"), player("Hanna")];
        cara_other.entry1_id = 400;
        cara_other.team2 = vec![player("Ida"), player("Jana")];
        cara_other.entry2_id = 410;

        let st = TabletState::default();
        st.set_snapshot(snapshot(vec![hd_next, he_anna, cara_other], vec![]));

        // Aufgabe des HD-Paares (EntryID 100): nur dessen übriges HD-Spiel.
        let cands = st.walkover_candidates(100);
        let ids: Vec<i64> = cands.iter().map(|c| c.match_id).collect();
        assert_eq!(ids, vec![1]); // NICHT 2 (HE) und NICHT 3 (DD)
        assert!(cands[0].retired_is_team1);
        assert_eq!(cands[0].opponent, "Eva / Fia");

        // Gegenprobe: Annas Einzel-Entry ist davon unabhängig (nur ihr HE).
        let he_ids: Vec<i64> = st
            .walkover_candidates(200)
            .iter()
            .map(|c| c.match_id)
            .collect();
        assert_eq!(he_ids, vec![2]);
    }

    #[test]
    fn preparation_call_is_unique_per_match_and_removable() {
        let st = TabletState::default();
        let mk = |match_id: i64| PreparationCall {
            match_id,
            location_id: None,
            called_at_ms: 1000,
        };
        st.add_preparation_call(mk(5));
        st.add_preparation_call(mk(5)); // ersetzt – kein Duplikat
        assert_eq!(st.preparation_calls().len(), 1);
        st.add_preparation_call(mk(6));
        assert_eq!(st.preparation_calls().len(), 2);
        st.remove_preparation_call(5);
        let rest = st.preparation_calls();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].match_id, 6);
    }

    #[test]
    fn apply_preparation_calls_drops_calls_for_non_scheduled_matches() {
        use crate::btp::model::BtpLocation;
        let st = TabletState::default();
        // Match 2 ist eingeplant, Match 1 läuft (OnCourt).
        let mut snap = snapshot(
            vec![
                match_on(1, Some(101), MatchStatus::OnCourt),
                match_on(2, None, MatchStatus::Scheduled),
            ],
            vec![(101, "Court 1")],
        );
        snap.locations = vec![BtpLocation {
            id: 7,
            name: "Halle A".to_string(),
        }];
        // Aufruf für ein laufendes Match (1) und ein eingeplantes (2).
        st.add_preparation_call(PreparationCall {
            match_id: 1,
            location_id: None,
            called_at_ms: 1000,
        });
        st.add_preparation_call(PreparationCall {
            match_id: 2,
            location_id: Some(7),
            called_at_ms: 2000,
        });
        st.apply_preparation_calls(&mut snap);
        // Aufruf für Match 1 fällt heraus (kein Geister-Aufruf).
        let remaining: Vec<i64> = st.preparation_calls().iter().map(|c| c.match_id).collect();
        assert_eq!(remaining, vec![2]);
        // Match 1 trägt keinen Stempel, Match 2 schon.
        let m1 = snap.matches.iter().find(|m| m.id == 1).unwrap();
        let m2 = snap.matches.iter().find(|m| m.id == 2).unwrap();
        assert_eq!(m1.preparation_call_ts, None);
        assert_eq!(m2.preparation_call_ts, Some(2000));
        assert_eq!(m2.preparation_hall.as_deref(), Some("Halle A"));
    }

    #[test]
    fn halls_set_by_hand_survive_a_restart() {
        // Aus dem Test am Gerät (09.08.): Nach einem Neustart des Turnier-PCs
        // waren alle von Hand gesetzten Spielorte weg — 0 von 120 Spielen
        // hatten noch eine Halle. Für Vorbereitungs-Aufrufe ist das richtig
        // (die sind Minuten alt), für den Spielort nicht: Den setzt die
        // Turnierleitung einmal für den Tag, und ein Absturz mitten im
        // Turnier darf diese Arbeit nicht vernichten.
        let dir = tempfile::tempdir().unwrap();
        let datei = dir.path().join("spielorte.json");

        let st = TabletState::default();
        st.use_manual_hall_file(&datei);
        st.set_manual_hall(4711, "Halle B");
        st.set_manual_hall(4712, "Halle A");
        st.set_manual_hall(4712, ""); // wieder zurückgenommen

        // Neuer Zustand, dieselbe Datei — wie nach einem Neustart.
        let neu = TabletState::default();
        neu.use_manual_hall_file(&datei);
        assert_eq!(neu.manual_hall(4711).as_deref(), Some("Halle B"));
        assert_eq!(neu.manual_hall(4712), None, "zurückgenommen bleibt weg");
    }

    #[test]
    fn a_missing_hall_file_is_not_an_error() {
        // Erster Start, noch nichts gesetzt: leer statt Fehler.
        let dir = tempfile::tempdir().unwrap();
        let st = TabletState::default();
        st.use_manual_hall_file(&dir.path().join("gibt-es-nicht.json"));
        assert_eq!(st.manual_hall(1), None);
        // Und danach lässt sich trotzdem setzen.
        st.set_manual_hall(1, "Halle A");
        assert_eq!(st.manual_hall(1).as_deref(), Some("Halle A"));
    }

    #[test]
    fn a_hall_set_by_hand_reaches_the_liveticker() {
        // Der Hallenfilter des Livetickers (`display=next&halle=…`) liest die
        // Halle am anstehenden Spiel. Bisher füllte sie nur ein
        // Vorbereitungs-Aufruf — lief das Turnier über BTP, blieb sie leer und
        // der Monitor einer Halle zeigte gar nichts. Eine von Hand gesetzte
        // Halle muss deshalb genauso durchschlagen, **ohne** dass das Spiel
        // dadurch als „aufgerufen" gilt.
        use crate::btp::model::BtpLocation;
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![match_on(4, None, MatchStatus::Scheduled)],
            vec![(101, "Court 1")],
        );
        snap.locations = vec![BtpLocation {
            id: 7,
            name: "Halle A".to_string(),
        }];
        st.set_manual_hall(4, "halle a");

        st.apply_preparation_calls(&mut snap);

        let m = &snap.matches[0];
        assert_eq!(
            m.preparation_hall.as_deref(),
            Some("Halle A"),
            "in BTPs Schreibweise"
        );
        assert_eq!(
            m.preparation_call_ts, None,
            "einen Ort zu setzen ist kein Aufruf - sonst meldete der Monitor einen Aufruf, den es nie gab"
        );
    }

    #[test]
    fn eine_auto_verteilte_halle_erreicht_den_liveticker() {
        // Spec `hallen-vorverteilung` (E7): Die automatisch vorverteilte
        // Halle ist der Spieler-Kanal des Features — sie muss den
        // Hallenfilter des Livetickers erreichen wie eine Hand-Halle,
        // ohne als „aufgerufen" zu gelten. Hand schlägt Auto.
        use crate::btp::model::BtpLocation;
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![
                match_on(4, None, MatchStatus::Scheduled),
                match_on(5, None, MatchStatus::Scheduled),
            ],
            vec![(101, "Court 1")],
        );
        snap.locations = vec![BtpLocation {
            id: 7,
            name: "Halle A".to_string(),
        }];
        st.auto_hall_store()
            .insert_many(&[(4, "halle a".into()), (5, "halle a".into())]);
        st.set_manual_hall(5, "Halle B");

        st.apply_preparation_calls(&mut snap);

        let m4 = snap.matches.iter().find(|m| m.id == 4).unwrap();
        assert_eq!(
            m4.preparation_hall.as_deref(),
            Some("Halle A"),
            "Auto-Halle in BTPs Schreibweise"
        );
        assert_eq!(m4.preparation_call_ts, None, "kein Aufruf");
        let m5 = snap.matches.iter().find(|m| m.id == 5).unwrap();
        assert_eq!(
            m5.preparation_hall.as_deref(),
            Some("Halle B"),
            "die Hand-Halle behält Vorrang vor der Auto-Halle"
        );
    }

    #[test]
    fn vom_feld_genommen_lebt_der_aufruf_wieder_auf() {
        // Spec `meetingpoint-spielbereit`, Entscheidung 4: Der Aufruf ruht,
        // solange das Spiel auf dem Feld steht, und kommt nach bestätigter
        // Abnahme mit seinem ersten Zeitpunkt zurück.
        let st = TabletState::default();
        st.add_preparation_call(PreparationCall {
            match_id: 1,
            location_id: None,
            called_at_ms: 1000,
        });
        let mut feld = snapshot(vec![match_on(1, Some(101), MatchStatus::OnCourt)], vec![]);
        st.apply_preparation_calls(&mut feld);
        assert!(
            st.preparation_calls().is_empty(),
            "auf dem Feld kein Aufruf"
        );
        assert_eq!(feld.matches[0].preparation_call_ts, None);

        for _ in 0..crate::tablet::match_times::DEASSIGN_CONFIRM_POLLS {
            let mut geplant = snapshot(vec![match_on(1, None, MatchStatus::Scheduled)], vec![]);
            st.apply_preparation_calls(&mut geplant);
        }
        let mut geplant = snapshot(vec![match_on(1, None, MatchStatus::Scheduled)], vec![]);
        st.apply_preparation_calls(&mut geplant);
        assert_eq!(st.preparation_calls().len(), 1);
        assert_eq!(geplant.matches[0].preparation_call_ts, Some(1000));
    }

    #[test]
    fn die_aufrufe_ueberleben_einen_neustart_des_tablet_zustands() {
        // ADR 0071: vorher nur im RAM — nach einem Update waren alle weg.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meetingpoint.json");
        {
            let st = TabletState::default();
            st.set_meetingpoint_path(path.clone());
            st.set_snapshot(snapshot(
                vec![match_on(1, None, MatchStatus::Scheduled)],
                vec![],
            ));
            st.add_preparation_call(PreparationCall {
                match_id: 1,
                location_id: Some(7),
                called_at_ms: 1000,
            });
        }
        let st = TabletState::default();
        st.set_meetingpoint_path(path);
        st.set_snapshot(snapshot(
            vec![match_on(1, None, MatchStatus::Scheduled)],
            vec![],
        ));
        assert_eq!(
            st.preparation_calls(),
            vec![PreparationCall {
                match_id: 1,
                location_id: Some(7),
                called_at_ms: 1000,
            }]
        );
    }

    #[test]
    fn apply_preparation_calls_leaves_hall_none_without_location() {
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![match_on(3, None, MatchStatus::Scheduled)],
            vec![(101, "Court 1")],
        );
        st.add_preparation_call(PreparationCall {
            match_id: 3,
            location_id: None,
            called_at_ms: 500,
        });
        st.apply_preparation_calls(&mut snap);
        let m = &snap.matches[0];
        assert_eq!(m.preparation_call_ts, Some(500));
        assert_eq!(m.preparation_hall, None);
    }

    #[test]
    fn walkover_proposal_is_unique_per_entry_and_removable() {
        let st = TabletState::default();
        let mk = |entry: i64| WalkoverProposal {
            id: entry.to_string(),
            entry_id: entry,
            retired_team: "X".to_string(),
            draw_name: "HE".to_string(),
            created_at_ms: 0,
        };
        st.add_walkover_proposal(mk(10));
        st.add_walkover_proposal(mk(10)); // ersetzt – kein Duplikat
        assert_eq!(st.walkover_proposals().len(), 1);
        st.add_walkover_proposal(mk(20));
        assert_eq!(st.walkover_proposals().len(), 2);
        st.remove_walkover_proposal("10");
        let rest = st.walkover_proposals();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].entry_id, 20);
    }

    #[test]
    fn on_court_since_stamps_holds_restamps_and_clears() {
        let st = TabletState::default();
        // 1. Aufruf: Match 100 kommt auf Feld 1 um t=1000.
        st.reconcile_on_court(&HashMap::from([(1, 100)]), 1000);
        assert_eq!(st.on_court_since_ms(1, 100), Some(1000));

        // Gleicher Stand später: Zeitstempel bleibt (idempotent).
        st.reconcile_on_court(&HashMap::from([(1, 100)]), 5000);
        assert_eq!(st.on_court_since_ms(1, 100), Some(1000));

        // Anderes Match auf demselben Feld: neu stempeln.
        st.reconcile_on_court(&HashMap::from([(1, 200)]), 8000);
        assert_eq!(st.on_court_since_ms(1, 100), None);
        assert_eq!(st.on_court_since_ms(1, 200), Some(8000));

        // Feld wird frei: Eintrag verschwindet.
        st.reconcile_on_court(&HashMap::new(), 9000);
        assert_eq!(st.on_court_since_ms(1, 200), None);
    }

    /// Nach einem Neustart (Update) übernimmt der ERSTE Abgleich den
    /// persistierten Bruttostart, damit die Aufruf-Uhr weiterläuft; spätere
    /// Abgleiche stempeln wie gehabt mit „jetzt" (Spec
    /// `update-im-turnierbetrieb`).
    #[test]
    fn on_court_since_uebernimmt_beim_ersten_lauf_den_persistierten_start() {
        let st = TabletState::default();
        st.match_times_store().set_tournament("Testturnier");
        // „Vor dem Neustart": Match 100 seit t=1000 auf dem Feld, Stempel
        // liegt im Store (der die Datei überlebt hätte).
        st.match_times_store()
            .reconcile(&[(100, "HE", "mens_singles", "")], &HashSet::new(), 1000);

        // Erster Abgleich der neuen App-Instanz bei t=60000: alter Stempel.
        st.reconcile_on_court(&HashMap::from([(1, 100)]), 60_000);
        assert_eq!(st.on_court_since_ms(1, 100), Some(1000));

        // Match 200 hat ebenfalls einen alten Stempel, kommt aber erst im
        // ZWEITEN Lauf aufs Feld (Feldwechsel im laufenden Betrieb): „jetzt".
        st.match_times_store()
            .reconcile(&[(200, "HE", "mens_singles", "")], &HashSet::new(), 2000);
        st.reconcile_on_court(&HashMap::from([(1, 100), (2, 200)]), 70_000);
        assert_eq!(st.on_court_since_ms(2, 200), Some(70_000));
        assert_eq!(st.on_court_since_ms(1, 100), Some(1000), "bleibt");
    }

    /// Ohne persistierten Stempel bleibt auch der erste Lauf bei „jetzt".
    #[test]
    fn on_court_since_erster_lauf_ohne_store_stempel_nimmt_jetzt() {
        let st = TabletState::default();
        st.match_times_store().set_tournament("Testturnier");
        st.reconcile_on_court(&HashMap::from([(1, 100)]), 60_000);
        assert_eq!(st.on_court_since_ms(1, 100), Some(60_000));
    }

    /// Solange der Store nicht ans Turnier gebunden ist, wird der erste Lauf
    /// NICHT verbraucht — der Seed greift, sobald die Bindung da ist.
    #[test]
    fn on_court_since_seed_wartet_auf_die_store_bindung() {
        let st = TabletState::default();
        // Ungebunden: Feld 1 wird mit „jetzt" gestempelt, Flag bleibt frei.
        st.reconcile_on_court(&HashMap::from([(1, 100)]), 60_000);
        assert_eq!(st.on_court_since_ms(1, 100), Some(60_000));

        st.match_times_store().set_tournament("Testturnier");
        st.match_times_store()
            .reconcile(&[(200, "HE", "mens_singles", "")], &HashSet::new(), 1000);
        // Erster GEBUNDENER Lauf: Match 200 bekommt seinen alten Stempel.
        st.reconcile_on_court(&HashMap::from([(1, 100), (2, 200)]), 61_000);
        assert_eq!(st.on_court_since_ms(2, 200), Some(1000));
        assert_eq!(st.on_court_since_ms(1, 100), Some(60_000), "bleibt");
    }

    /// Reconnect-Erkennung (Turnier-Feedback 18.07.2026): Das Feld merkt
    /// sich die Geräte-Kennung des Halters — nur DASSELBE Gerät gilt beim
    /// Wiederverbinden als Halter, fremde und leere Kennungen nicht.
    #[test]
    fn claim_court_tracks_holder_device() {
        let st = TabletState::default();
        let token = st.claim_court(1, "dev-x");
        assert!(st.court_occupied(1));
        assert!(st.is_court_active(1, token));
        assert!(st.court_held_by_device(1, "dev-x"));
        assert!(!st.court_held_by_device(1, "dev-anders"));
        // Leere Kennung (alte Tablet-Seite) matcht nie — auch nicht leer↔leer.
        let st2 = TabletState::default();
        st2.claim_court(2, "");
        assert!(!st2.court_held_by_device(2, ""));
    }

    /// Ein Re-Claim desselben Geräts löst den alten Token ab; die alte
    /// Session kann das Feld danach nicht mehr freigeben.
    #[test]
    fn reclaim_supersedes_old_token() {
        let st = TabletState::default();
        let old = st.claim_court(1, "dev-x");
        let new = st.claim_court(1, "dev-x");
        assert!(!st.is_court_active(1, old), "alter Token ist abgelöst");
        assert!(st.is_court_active(1, new));
        // Aufräumen der toten alten Session darf das Feld NICHT freigeben.
        st.release_court(1, old);
        assert!(st.court_occupied(1), "Feld bleibt beim neuen Token");
        // Der aktive Halter kann regulär freigeben.
        st.release_court(1, new);
        assert!(!st.court_occupied(1));
        assert!(!st.court_held_by_device(1, "dev-x"));
    }

    // ───────────── A2 / ADR 0017: Reconnect-Wahrheit „Slot-Halter gewinnt" ─────────────

    fn owner(epoch: u64, device: &str, scored: bool) -> CourtOwner {
        CourtOwner {
            epoch,
            device: device.to_string(),
            scored_since_claim: scored,
        }
    }

    /// Regel 2: Feld frei (kein Halter) → der Rückkehrer setzt lokal durch.
    #[test]
    fn reconnect_decision_slot_free_keeps_local() {
        assert_eq!(
            reconnect_decision("dev-a", None, false),
            ReconnectDecision::KeepLocal
        );
    }

    /// Regel 3: Der Rückkehrer ist selbst der Halter (eigener Reclaim) →
    /// KeepLocal, auch wenn dieser Halter schon gezählt hat.
    #[test]
    fn reconnect_decision_own_reclaim_keeps_local() {
        assert_eq!(
            reconnect_decision("dev-a", Some(owner(5, "dev-a", true)), false),
            ReconnectDecision::KeepLocal
        );
    }

    /// Regel 4: Ein FREMDES Gerät hält den Slot UND hat seit der Übernahme
    /// gezählt → der Rückkehrer tritt zurück (legitimer Übernehmer gewinnt).
    #[test]
    fn reconnect_decision_foreign_owner_scored_stands_down() {
        assert_eq!(
            reconnect_decision("dev-a", Some(owner(7, "dev-b", true)), false),
            ReconnectDecision::StandDown
        );
    }

    /// Regel 5: Fremder Halter, aber OHNE Score seit der Übernahme → der
    /// Rückkehrer gewinnt deterministisch (KeepLocal).
    #[test]
    fn reconnect_decision_foreign_owner_not_scored_keeps_local() {
        assert_eq!(
            reconnect_decision("dev-a", Some(owner(7, "dev-b", false)), false),
            ReconnectDecision::KeepLocal
        );
    }

    /// Regel 1: Ein finalisiertes Match darf nie überbügelt werden → StandDown,
    /// unabhängig vom Halter (auch beim eigenen Reclaim, auch bei freiem Feld).
    #[test]
    fn reconnect_decision_finalized_always_stands_down() {
        assert_eq!(
            reconnect_decision("dev-a", None, true),
            ReconnectDecision::StandDown
        );
        assert_eq!(
            reconnect_decision("dev-a", Some(owner(5, "dev-a", false)), true),
            ReconnectDecision::StandDown
        );
        assert_eq!(
            reconnect_decision("dev-a", Some(owner(7, "dev-b", false)), true),
            ReconnectDecision::StandDown
        );
    }

    /// `scored_since_claim`: nach dem Claim false, nach `record_score` true,
    /// nach erneutem Claim wieder false (neuer Zähl-Abschnitt).
    #[test]
    fn scored_since_claim_tracks_counting_section() {
        let st = TabletState::default();
        st.claim_court(1, "dev-a");
        assert_eq!(
            st.court_owner(1),
            Some(owner(1, "dev-a", false)),
            "frisch geclaimt: noch nicht gezählt"
        );

        st.record_score(1, 100, vec![(5, 3)]);
        assert_eq!(
            st.court_owner(1),
            Some(owner(1, "dev-a", true)),
            "nach record_score: gezählt"
        );

        // Übernahme durch ein anderes Gerät: neuer Zähl-Abschnitt, Flag zurück.
        st.claim_court(1, "dev-b");
        assert_eq!(
            st.court_owner(1),
            Some(owner(2, "dev-b", false)),
            "neuer Claim: Zähler wieder auf false"
        );
    }

    /// `court_owner` liefert `None` für ein freies Feld.
    #[test]
    fn court_owner_none_when_free() {
        let st = TabletState::default();
        assert_eq!(st.court_owner(9), None);
    }

    /// Epoch-Monotonie: aufeinanderfolgende Claims liefern strikt steigende
    /// Tokens (die Epoch der Ownership) — auch über verschiedene Felder hinweg.
    #[test]
    fn claim_court_epochs_are_strictly_increasing() {
        let st = TabletState::default();
        let e1 = st.claim_court(1, "dev-a");
        let e2 = st.claim_court(1, "dev-b");
        let e3 = st.claim_court(2, "dev-c");
        assert!(e1 < e2, "erneuter Claim desselben Felds steigt");
        assert!(e2 < e3, "Claim eines anderen Felds steigt weiter");
        assert_eq!(st.court_owner(1).map(|o| o.epoch), Some(e2));
        assert_eq!(st.court_owner(2).map(|o| o.epoch), Some(e3));
    }

    /// Die Reconnect-Kette real durchgespielt: Gerät A zählt, Gerät B
    /// übernimmt den Slot und zählt weiter — A kehrt zurück und tritt zurück.
    #[test]
    fn reconnect_end_to_end_foreign_takeover_scored() {
        let st = TabletState::default();
        st.claim_court(1, "dev-a");
        st.record_score(1, 100, vec![(11, 9)]);
        // B übernimmt und zählt.
        st.claim_court(1, "dev-b");
        st.record_score(1, 100, vec![(11, 11)]);
        // A kehrt zurück: der aktuelle Halter (B) hat gezählt → StandDown.
        assert_eq!(
            reconnect_decision("dev-a", st.court_owner(1), false),
            ReconnectDecision::StandDown
        );
    }

    /// Gegenprobe: B übernimmt, hat aber noch NICHT gezählt — A gewinnt.
    #[test]
    fn reconnect_end_to_end_foreign_takeover_not_scored() {
        let st = TabletState::default();
        st.claim_court(1, "dev-a");
        st.record_score(1, 100, vec![(11, 9)]);
        st.claim_court(1, "dev-b"); // Übernahme ohne eigenen Score
        assert_eq!(
            reconnect_decision("dev-a", st.court_owner(1), false),
            ReconnectDecision::KeepLocal
        );
    }

    // ─────────── A2 / ADR 0017, Regel b: Finalisiert-Signal ───────────

    /// Setzen und Lesen des Finalisiert-Merkers samt Match-Bindung.
    #[test]
    fn recently_finalized_set_and_lookup() {
        let st = TabletState::default();
        assert_eq!(st.recently_finalized(5), None, "frisch: kein Merker");
        st.mark_finalized(5, 42);
        assert_eq!(st.recently_finalized(5), Some(42));
        assert!(st.is_match_finalized(5, 42));
        assert!(!st.is_match_finalized(5, 43), "andere Match-ID → nein");
        assert!(!st.is_match_finalized(6, 42), "anderes Feld → nein");
    }

    // ───────── Nachzügler: Verlauf und Zettel hinter dem Ergebnis ─────────
    // Spec tablet-stand-robust, Regel D / AK23.

    fn verlauf(punkte: &str) -> relay_proto::MatchTimeline {
        relay_proto::MatchTimeline {
            sets: vec![relay_proto::TimelineSet {
                start_a: 0,
                start_b: 0,
                points: punkte.to_string(),
            }],
            ..Default::default()
        }
    }

    fn karte(id: &str) -> relay_proto::MatchEvent {
        serde_json::from_value(serde_json::json!({
            "id": id, "seq": 1, "set": 1, "afterN": 2, "scoreA": 2, "scoreB": 0,
            "tsMs": 1_760_000_000_000_i64, "kind": "card_yellow", "team": 1,
            "player": 0, "phase": "play",
        }))
        .expect("gültiges Ereignis")
    }

    /// Feld 101 mit Spiel 1; der Host kennt zwei Punkte, dann geht das
    /// Ergebnis ein (Feld geräumt, Verlauf abgeschlossen, Fenster läuft).
    fn feld_nach_ergebnis() -> TabletState {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        assert!(st.verlauf_sync_annehmen(101, 1, verlauf("AA")));
        // Wie `process_result`: Verlauf abschließen, Fenster öffnen. Der
        // BTP-Stand führt das Spiel bis zum nächsten Poll WEITER auf dem
        // Feld — genau so sieht es in den ersten Sekunden aus.
        st.timeline_store().finalize(1, false);
        st.merke_beendet(101, 1);
        st
    }

    /// In den Sekunden zwischen Ergebnis und nächstem BTP-Poll steht das
    /// Spiel noch als „auf dem Feld" im Stand. Auch dann ist ein Abgleich
    /// ein Nachzügler — „Wieder öffnen" darf den Verlauf nicht kürzen.
    #[test]
    fn nachzuegler_schon_vor_dem_naechsten_poll() {
        let st = feld_nach_ergebnis();
        assert_eq!(st.match_for_court(101).map(|m| m.id), Some(1));
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Nachzuegler));
        assert!(
            !st.verlauf_sync_annehmen(101, 1, verlauf("A")),
            "kürzen verworfen"
        );
        let tl = st.timeline_store().timeline(1).unwrap();
        assert_eq!(tl.sets[0].points, "AA");
        assert!(tl.finished);
    }

    /// Kehrt das Spiel nach einer Ergebniskorrektur aufs Feld zurück, ist
    /// das Tablet wieder die Wahrheit — auch innerhalb der 120 s.
    #[test]
    fn zurueckgekehrtes_spiel_ist_wieder_aktuell() {
        let st = feld_nach_ergebnis();
        // Der Poll gleich nach dem Ergebnis zeigt das Spiel noch auf dem
        // Feld — das frische Fenster bleibt.
        st.spiel_wieder_auf_dem_feld(101, 1);
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Nachzuegler));
        let frueher = std::time::Instant::now()
            .checked_sub(RUECKKEHR_KARENZ + std::time::Duration::from_secs(1))
            .expect("Instant weit genug in der Vergangenheit");
        st.kuerzlich_beendet
            .lock()
            .unwrap()
            .insert(101, (1, frueher));
        st.spiel_wieder_auf_dem_feld(101, 2); // anderes Spiel: Merker bleibt
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Nachzuegler));
        st.spiel_wieder_auf_dem_feld(101, 1);
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Aktuell));
        assert!(st.verlauf_sync_annehmen(101, 1, verlauf("A")));
        assert!(!st.timeline_store().timeline(1).unwrap().finished);
    }

    #[test]
    fn nachzuegler_sync_nach_ergebnis_wird_angenommen() {
        let st = feld_nach_ergebnis();
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Nachzuegler));
        assert!(st.verlauf_sync_annehmen(101, 1, verlauf("AAB")));
        let tl = st.timeline_store().timeline(1).unwrap();
        assert_eq!(tl.sets[0].points, "AAB");
        assert!(tl.finished, "der Abschluss bleibt");
        // Die Karte aus der Lücke kommt mit dem Ereignis-Abgleich nach.
        assert!(st.ereignis_sync_annehmen(101, 1, vec![karte("ff01")]));
        assert_eq!(st.sheet_store().sheet(1).unwrap().events.len(), 1);
    }

    #[test]
    fn nachzuegler_nach_fensterablauf_verworfen() {
        let st = feld_nach_ergebnis();
        // Zwei Minuten später hat BTP das Spiel längst vom Feld genommen.
        st.set_snapshot(snapshot(
            vec![match_on(1, None, MatchStatus::Finished)],
            vec![(101, "Court 1")],
        ));
        let alt = std::time::Instant::now()
            .checked_sub(NACHZUEGLER_FENSTER + std::time::Duration::from_secs(1))
            .expect("Instant weit genug in der Vergangenheit");
        st.kuerzlich_beendet.lock().unwrap().insert(101, (1, alt));
        assert_eq!(st.sync_ziel(101, 1), None);
        assert!(!st.verlauf_sync_annehmen(101, 1, verlauf("AAB")));
        assert!(!st.ereignis_sync_annehmen(101, 1, vec![karte("ff01")]));
        assert_eq!(
            st.timeline_store().timeline(1).unwrap().sets[0].points,
            "AA"
        );
        assert!(st.sheet_store().sheet(1).is_none());
        assert!(
            !st.kuerzlich_beendet.lock().unwrap().contains_key(&101),
            "abgelaufener Merker wird geräumt"
        );
    }

    #[test]
    fn nachzuegler_fremdes_match_verworfen() {
        let st = feld_nach_ergebnis();
        // Ein anderes Spiel …
        assert!(!st.verlauf_sync_annehmen(101, 2, verlauf("AAB")));
        assert!(st.timeline_store().timeline(2).is_none());
        // … und dasselbe Spiel von einem anderen Feld.
        assert!(!st.verlauf_sync_annehmen(102, 1, verlauf("AAB")));
        assert!(!st.ereignis_sync_annehmen(102, 1, vec![karte("ff01")]));
        assert_eq!(
            st.timeline_store().timeline(1).unwrap().sets[0].points,
            "AA"
        );
        // Match-ID 0 hat nie ein Fenster.
        st.merke_beendet(101, 0);
        assert_eq!(st.sync_ziel(101, 0), None);
    }

    #[test]
    fn nachzuegler_bei_neu_belegtem_feld_angenommen() {
        let st = feld_nach_ergebnis();
        // Das Folgespiel liegt schon auf dem Feld.
        st.set_snapshot(snapshot(
            vec![
                match_on(1, None, MatchStatus::Finished),
                match_on(2, Some(101), MatchStatus::OnCourt),
            ],
            vec![(101, "Court 1")],
        ));
        st.clear_finalized(101);
        assert_eq!(st.sync_ziel(101, 2), Some(SyncZiel::Aktuell));
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Nachzuegler));
        assert!(st.verlauf_sync_annehmen(101, 1, verlauf("AAB")));
        assert_eq!(
            st.timeline_store().timeline(1).unwrap().sets[0].points,
            "AAB"
        );
        assert!(
            st.timeline_store().timeline(2).is_none(),
            "das neue Spiel bleibt unberührt"
        );
    }

    /// Nur KOMPLETTE Abgleiche bekommen das Fenster. Ein einzelner
    /// Ballwechsel hinter dem Ergebnis scheitert am abgeschlossenen Verlauf.
    #[test]
    fn einzel_rally_nach_ergebnis_bleibt_verworfen() {
        let st = feld_nach_ergebnis();
        assert!(!st.timeline_store().apply_rally(1, 1, 3, "B", 2, 1));
        assert!(st.verlauf_sync_annehmen(101, 1, verlauf("AAB")));
        assert!(!st.timeline_store().apply_rally(1, 1, 4, "A", 3, 1));
    }

    /// Das Fenster zählt ab dem ERSTEN Ende: Ergebnisweg und Sync-Loop
    /// melden dasselbe Spiel beide, der zweite verlängert nicht.
    #[test]
    fn nachzuegler_fenster_wird_nicht_verlaengert() {
        let st = TabletState::default();
        let frueh = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(100))
            .expect("Instant weit genug in der Vergangenheit");
        st.kuerzlich_beendet.lock().unwrap().insert(101, (1, frueh));
        st.mark_finalized(101, 1);
        assert_eq!(
            st.kuerzlich_beendet.lock().unwrap().get(&101).unwrap().1,
            frueh
        );
        // Ein anderes Spiel ersetzt den Merker.
        st.merke_beendet(101, 2);
        assert_eq!(st.kuerzlich_beendet.lock().unwrap().get(&101).unwrap().0, 2);
    }

    /// Ein von Hand in BTP beendetes Spiel bekommt dasselbe Fenster.
    #[test]
    fn hand_ergebnis_oeffnet_das_nachzuegler_fenster() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, None, MatchStatus::Finished)],
            vec![(101, "Court 1")],
        ));
        st.mark_finalized(101, 1);
        assert_eq!(st.sync_ziel(101, 1), Some(SyncZiel::Nachzuegler));
    }

    /// TTL-Ablauf: ein Merker älter als [`FINALIZED_TTL`] gilt als abgelaufen
    /// und wird beim Lesen weggeräumt (der Merker darf nicht ewig hängen).
    #[test]
    fn recently_finalized_expires_after_ttl() {
        let st = TabletState::default();
        // Direkt einen überalterten Zeitstempel setzen (Test im selben Modul).
        let stale = std::time::Instant::now()
            .checked_sub(FINALIZED_TTL + std::time::Duration::from_secs(1))
            .expect("Instant weit genug in der Vergangenheit");
        st.recently_finalized
            .write()
            .unwrap()
            .insert(5, (42, stale));
        assert_eq!(st.recently_finalized(5), None, "abgelaufen → None");
        assert!(
            !st.recently_finalized.read().unwrap().contains_key(&5),
            "abgelaufener Eintrag wird beim Lesen geräumt"
        );
    }

    /// `clear_finalized`: ein Feld mit OnCourt-Match räumt den Merker
    /// bedingungslos — auch bei derselben matchId (TL-Ergebniskorrektur/Undo),
    /// sonst würden dessen Punkte still verworfen (Review-Befund M1).
    #[test]
    fn clear_finalized_removes_marker_unconditionally() {
        let st = TabletState::default();
        st.mark_finalized(5, 42);
        // Dasselbe Match kehrt OnCourt zurück (Ergebniskorrektur) → Merker weg.
        st.clear_finalized(5);
        assert_eq!(
            st.recently_finalized(5),
            None,
            "OnCourt (auch gleiche matchId) → geräumt"
        );
    }

    /// End-to-End: Ist das Feld finalisiert, tritt sogar der EIGENE Halter beim
    /// Reconnect zurück (Regel b schlägt „eigener Reclaim = KeepLocal"). So
    /// überbügelt kein Tablet das per Hand eingegebene Ergebnis.
    #[test]
    fn reconnect_end_to_end_finalized_stands_down() {
        let st = TabletState::default();
        st.claim_court(1, "dev-a");
        st.record_score(1, 100, vec![(21, 10)]);
        st.mark_finalized(1, 100);
        let finalized = st.recently_finalized(1).is_some();
        assert!(finalized);
        assert_eq!(
            reconnect_decision("dev-a", st.court_owner(1), finalized),
            ReconnectDecision::StandDown
        );
    }

    // ───────────────────── Nachschub-Queue (A5) ─────────────────────

    fn upd(match_id: i64, duration: i64) -> crate::btp::proto::MatchUpdate {
        crate::btp::proto::MatchUpdate {
            btp_match_id: match_id,
            draw_id: 1,
            planning_id: 1000 + match_id,
            sets: vec![(21, 10)],
            team1_won: true,
            duration_mins: duration,
            netto_mins: None,
            score_status: 0,
            free_court_id: None,
            player_ids: Vec::new(),
            end_ts_ms: None,
            officials: None,
            shuttles: 0,
        }
    }

    #[test]
    fn btp_retry_queue_dedups_per_match_and_keeps_first_timestamp() {
        let st = TabletState::default();
        st.queue_btp_retry(upd(7, 30), 1_000);
        // Zweiter Fehlschlag desselben Matches mit neuerem Stand: Update
        // ersetzt, Bezugszeitpunkt des ERSTEN Fehlschlags bleibt (steuert
        // das Spieler-Checkout-Fenster).
        st.queue_btp_retry(upd(7, 31), 9_000);
        st.queue_btp_retry(upd(8, 20), 2_000);
        let q = st.btp_retries();
        assert_eq!(q.len(), 2);
        let seven = q.iter().find(|e| e.update.btp_match_id == 7).unwrap();
        assert_eq!(seven.update.duration_mins, 31, "neuester Stand gewinnt");
        assert_eq!(seven.enqueued_ms, 1_000, "erster Zeitpunkt bleibt");
    }

    #[test]
    fn direct_btp_write_note_and_since() {
        // Race-Erkennung des Nachschubs: Nur Direkt-Writes AB dem
        // Vergleichszeitpunkt zählen (ts >= since).
        let st = TabletState::default();
        assert!(st.direct_btp_write_since(7, 0).is_none());
        st.note_direct_btp_write(upd(7, 30), 5_000);
        assert!(
            st.direct_btp_write_since(7, 6_000).is_none(),
            "Write liegt VOR dem Vergleichszeitpunkt"
        );
        let u = st.direct_btp_write_since(7, 5_000).expect("Write ab 5000");
        assert_eq!(u.duration_mins, 30);
        assert!(st.direct_btp_write_since(8, 0).is_none(), "fremdes Match");
    }

    #[test]
    fn btp_retry_clear_removes_only_that_match() {
        let st = TabletState::default();
        st.queue_btp_retry(upd(7, 30), 1_000);
        st.queue_btp_retry(upd(8, 20), 2_000);
        st.clear_btp_retry(7);
        let q = st.btp_retries();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].update.btp_match_id, 8);
    }

    // ── Persistente Nachschub-Queue (ADR 0018, Hebel B/(b)) ────────────────

    /// Snapshot mit einem bestimmten Turnier-Namen (Turnier-Guard).
    fn snap_named(name: &str) -> BtpSnapshot {
        let mut s = snapshot(Vec::new(), Vec::new());
        s.tournament_name = name.to_string();
        s
    }

    /// Spec `tl-zeilenfarbe`: Das Echo einer geschriebenen Farbe ist sofort
    /// im liegenden Stand, überlagert einen Abruf mit altem Wert, erlischt
    /// bei Gleichstand — und nach der Frist gilt wieder, was BTP sagt.
    /// Der Abruf-Weg ist wie in `run_once`: erst `apply_highlight_echo`,
    /// dann `set_snapshot`.
    #[test]
    fn zeilenfarben_echo_ueberlagert_alte_abrufe_und_erlischt() {
        let st = TabletState::default();
        let mut snap = snap_named("Cup");
        snap.matches.push(match_on(7, None, MatchStatus::Scheduled));
        st.set_snapshot(snap.clone());
        let abruf = |st: &TabletState, s: &BtpSnapshot| {
            let mut frisch = s.clone();
            st.apply_highlight_echo(&mut frisch);
            st.set_snapshot(frisch);
        };

        // Write nach BTP gelang → sofort sichtbar, ohne neuen Abruf, und das
        // Spiel gilt als von Hand gefärbt.
        st.remember_highlight(7, 3);
        assert_eq!(st.snapshot_clone().unwrap().matches[0].highlight, 3);
        assert!(st.highlight_by_hand().contains(&7));

        // Ein Abruf, der noch den alten Wert (0) bringt, wird überlagert …
        abruf(&st, &snap);
        assert_eq!(st.snapshot_clone().unwrap().matches[0].highlight, 3);

        // … sobald BTP die Farbe selbst liefert, erlischt das Echo …
        snap.matches[0].highlight = 3;
        abruf(&st, &snap);
        assert!(st.highlight_echo.read().unwrap().is_empty());

        // … und danach gilt wieder allein BTP (jemand färbt im Planer um).
        snap.matches[0].highlight = 5;
        abruf(&st, &snap);
        assert_eq!(st.snapshot_clone().unwrap().matches[0].highlight, 5);

        // Nach der Frist gewinnt BTP auch gegen ein noch offenes Echo …
        snap.matches[0].highlight = 0;
        st.highlight_echo.write().unwrap().insert(7, (2, 5_000));
        st.apply_highlight_echo_at(&mut snap, 5_000 + HIGHLIGHT_ECHO_MS + 1);
        assert_eq!(snap.matches[0].highlight, 0, "Frist um → BTP-Wert");
        assert!(st.highlight_echo.read().unwrap().is_empty());

        // … und eine rückwärts gesprungene Uhr hält das Echo nicht am Leben.
        st.highlight_echo.write().unwrap().insert(7, (2, 900_000));
        st.apply_highlight_echo_at(&mut snap, 100_000);
        assert_eq!(snap.matches[0].highlight, 0, "Zukunft = abgelaufen");
        assert!(st.highlight_echo.read().unwrap().is_empty());

        // Die Hand-Marke fällt, sobald das Spiel nicht mehr angesetzt ist.
        snap.matches[0].status = MatchStatus::OnCourt;
        abruf(&st, &snap);
        assert!(!st.highlight_by_hand().contains(&7));
    }

    #[test]
    fn ein_turnierwechsel_verwirft_die_gesperrten_felder() {
        // ADR 0044 / Spec `tl-web-felder-sperren` E10: BTP vergibt CourtIDs je
        // Turnier neu — eine Sperre vom Vortag träfe sonst ein beliebiges
        // anderes Feld, und niemand sucht dort die Ursache.
        let st = TabletState::default();
        st.set_snapshot(snap_named("Köpi-Cup Tag 1"));
        st.set_court_locked(7, true);
        assert!(st.is_court_locked(7));

        // Derselbe Snapshot nochmal ändert nichts.
        st.set_snapshot(snap_named("Köpi-Cup Tag 1"));
        assert!(st.is_court_locked(7), "gleiches Turnier, gleiche Sperren");

        st.set_snapshot(snap_named("Kreismeisterschaft"));
        assert!(
            !st.is_court_locked(7),
            "anderes Turnier ⇒ die Sperre gilt nicht mehr"
        );
    }

    #[test]
    fn ein_leerer_turniername_wirft_keine_sperren_weg() {
        // Den liefert der Snapshot, bevor BTP den Namen kennt. Würde er als
        // Wechsel gelten, verlöre der erste Poll nach dem Start alle Sperren.
        let st = TabletState::default();
        st.set_snapshot(snap_named("Köpi-Cup"));
        st.set_court_locked(3, true);

        st.set_snapshot(snap_named(""));
        assert!(st.is_court_locked(3), "leerer Name ist kein Turnierwechsel");
        assert_eq!(st.locked_courts_tournament(), "Köpi-Cup");
    }

    #[test]
    fn die_erste_bindung_verwirft_nichts() {
        // Beim Start werden die Sperren aus der Config geladen, BEVOR der
        // erste Snapshot da ist. Dieser erste Snapshot darf sie nicht
        // wegwerfen — er sagt ja nur, um welches Turnier es geht.
        let st = TabletState::default();
        st.set_locked_courts([3, 7]);
        st.set_snapshot(snap_named("Köpi-Cup"));
        assert!(st.is_court_locked(3), "erste Bindung ist kein Wechsel");
        assert!(st.is_court_locked(7));
    }

    /// Ein Official mit dieser ID (Name nur zur Unterscheidung).
    fn official(id: i64) -> crate::btp::model::BtpOfficial {
        crate::btp::model::BtpOfficial {
            id,
            name: format!("Schiri{id}"),
            first: String::new(),
            nationality: None,
        }
    }

    #[test]
    fn overview_zeigt_schiedsrichter_nur_bei_aktivem_betrieb() {
        let st = TabletState::default();
        let mut snap = snapshot(
            vec![match_on(1, Some(5), MatchStatus::OnCourt)],
            vec![(5, "Feld 1"), (6, "Feld 2")],
        );
        snap.officials = vec![official(1), official(2)];
        st.set_snapshot(snap);
        st.officials_store()
            .assign(1, crate::tablet::officials::OfficialRole::Sr, 1);

        // Feature aus (Default) ⇒ kein Wort von Schiedsrichtern.
        let c = &st.overview()[0];
        assert!(c.sr.is_empty());
        assert!(c.official_warn.is_none());

        // Feature an ⇒ Name am belegten Feld, freies Feld bleibt leer.
        st.officials_store().set_enabled(true);
        let o = st.overview();
        assert_eq!(o[0].sr, vec!["Schiri1".to_string()]);
        assert!(o[0].ar.is_empty(), "kein AR zugewiesen");
        assert!(o[1].sr.is_empty(), "Feld ohne Spiel");
    }

    #[test]
    fn der_feld_write_laesst_die_besetzung_nie_weg() {
        // BTP liest ein fehlendes `Official1ID/2ID` als 0 (Messung
        // 09.11.2026). Ein Feld-Write trägt die Besetzung deshalb immer.
        use crate::tablet::officials::OfficialRole;
        let st = TabletState::default();
        let mut m = match_on(1, None, MatchStatus::Scheduled);
        m.official1_id = Some(7);
        m.official2_id = Some(8);
        st.set_snapshot(snapshot(vec![m.clone()], vec![(5, "Feld 1")]));

        // Ohne Schiedsrichter-Betrieb: was in BTP steht, bleibt stehen.
        assert_eq!(st.officials_fuer_feld_write(&m), (7, 8));

        // Mit Betrieb, lokal nichts (von BTP bestätigt): BTP-Wert.
        st.officials_store().set_enabled(true);
        assert_eq!(st.officials_fuer_feld_write(&m), (7, 8));

        // Lokale Absicht schlägt BTP (Hand vor BTP), der andere Dienst
        // bleibt.
        st.officials_store().assign(1, OfficialRole::Sr, 9);
        assert_eq!(st.officials_fuer_feld_write(&m), (9, 8));

        // Ohne jede Besetzung ausdrücklich 0.
        let leer = match_on(2, None, MatchStatus::Scheduled);
        assert_eq!(st.officials_fuer_feld_write(&leer), (0, 0));
    }

    #[test]
    fn das_tablet_bekommt_die_namen_von_sr_und_ar() {
        // Spec Nr. 7: Das Schiri-Tablet zeigt SR/AR des laufenden Spiels —
        // als Namen, damit es nichts auflösen muss (LAN wie Cloud).
        let st = TabletState::default();
        let m = match_on(1, Some(5), MatchStatus::OnCourt);
        let mut snap = snapshot(vec![m.clone()], vec![(5, "Feld 1")]);
        snap.officials = vec![official(1), official(2)];
        st.set_snapshot(snap);
        st.officials_store()
            .assign(1, crate::tablet::officials::OfficialRole::Sr, 1);
        st.officials_store()
            .assign(1, crate::tablet::officials::OfficialRole::Ar, 2);

        // Ohne Schiedsrichter-Betrieb bleibt der Brief leer.
        assert_eq!(st.match_officials(&m), (Vec::new(), Vec::new()));

        st.officials_store().set_enabled(true);
        assert_eq!(
            st.match_officials(&m),
            (vec!["Schiri1".to_string()], vec!["Schiri2".to_string()])
        );
    }

    #[test]
    fn overview_meldet_die_konflikt_kategorie_am_feld() {
        // Manuelle Zuweisung mit Konflikt wird ausgeführt UND gewarnt
        // (Spec Nr. 2) — die Anzeige trägt nur die Kategorie, nie den Grund.
        let st = TabletState::default();
        let mut m = match_on(1, Some(5), MatchStatus::OnCourt);
        m.team1[0].club = Some("TSV Musterstadt".into());
        let mut snap = snapshot(vec![m], vec![(5, "Feld 1")]);
        snap.officials = vec![official(1)];
        st.set_snapshot(snap);
        st.officials_store().set_enabled(true);
        st.officials_store().set_club(1, "TSV Musterstadt");
        st.officials_store()
            .assign(1, crate::tablet::officials::OfficialRole::Sr, 1);

        let c = &st.overview()[0];
        assert_eq!(c.official_warn.as_deref(), Some("Verein"));
    }

    #[test]
    fn ein_feld_ohne_bedienervergabe_verbraucht_keinen_eintrag() {
        // Spec Nr. 6: Felder, auf denen der Schiedsrichter selbst das Tablet
        // bedient, brauchen keinen Spieler als Bediener — und dürfen der
        // Warteschlange deshalb auch keinen wegnehmen.
        let st = TabletState::default();
        st.officials_store().set_enabled(true);
        st.officials_store().set_court_switches(
            5,
            crate::tablet::officials::CourtSwitches {
                sr: true,
                ar: true,
                operator: false,
            },
        );
        st.enqueue_scorekeeper(1, vec!["A".into()], 9, 1_000);

        st.assign_scorekeeper_for_court(5, 42);
        assert!(st.assigned_scorekeeper(5).is_none(), "Feld ist ausgenommen");
        assert_eq!(
            st.scorekeeper_queue().len(),
            1,
            "der Eintrag bleibt für ein anderes Feld erhalten"
        );

        // Default (kein Eintrag) bleibt aktiv — Bestandsverhalten.
        st.assign_scorekeeper_for_court(6, 43);
        assert!(st.assigned_scorekeeper(6).is_some());
        assert!(st.scorekeeper_queue().is_empty());

        // Und ohne Schiedsrichter-Betrieb greift der Schalter gar nicht:
        // Sonst bliebe ein ausgenommenes Feld nach dem Abschalten für immer
        // ohne Bediener — die Bedienstelle dafür ist dann unerreichbar.
        st.officials_store().set_enabled(false);
        st.enqueue_scorekeeper(2, vec!["B".into()], 9, 2_000);
        st.assign_scorekeeper_for_court(5, 44);
        assert_eq!(st.assigned_scorekeeper(5), Some(vec!["B".to_string()]));
    }

    #[test]
    fn feld_ohne_bediener_nennt_und_sagt_keinen_an() {
        // Schiri-Feedback 08.11.2026: Auf einem Feld ohne Tabletbedienung
        // wurde trotzdem „Tabletbedienung: …" angesagt — der pro-Feld-Hinweis
        // (Verlierer des Vorspiels) umging den Schalter. Weder Hinweis noch
        // eine Zuweisung von vor dem Umschalten dürfen dort erscheinen.
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        st.set_scorekeeper(101, vec!["Hint".into()]);
        st.officials_store().set_enabled(true);
        // Zuweisung, solange das Feld noch einen Bediener hatte.
        st.enqueue_scorekeeper(9, vec!["Op".into()], 7, 1_000);
        st.assign_scorekeeper_for_court(101, 1);
        assert_eq!(st.scorekeeper_display(101), (vec!["Op".to_string()], true));

        st.officials_store().set_court_switches(
            101,
            crate::tablet::officials::CourtSwitches {
                sr: true,
                ar: true,
                operator: false,
            },
        );
        assert_eq!(st.scorekeeper_display(101), (Vec::new(), false));
        let c = st
            .overview()
            .into_iter()
            .find(|c| c.court_id == 101)
            .unwrap();
        assert!(c.scorekeeper.is_empty(), "kein Hinweis in der Übersicht");
        assert!(!c.scorekeeper_assigned);

        // Ohne Schiedsrichter-Betrieb greift der Schalter nicht (wie bei der
        // Vergabe) — dann bleibt alles beim Alten.
        st.officials_store().set_enabled(false);
        assert_eq!(st.scorekeeper_display(101), (vec!["Op".to_string()], true));
    }

    #[test]
    fn leere_warteschlange_beim_belegen_bleibt_leer_fuer_dieses_spiel() {
        // Feldtest Köpi-Cup 21.08.2026: Beim zweiten Aufruf einer Paarung
        // stand plötzlich ein anderer Tabletbediener am Feld.
        //
        // Ursache: War die Warteschlange beim Belegen leer, merkte sich die
        // Vergabe nichts — der Sync-Lauf versuchte es sekündlich erneut und
        // hängte dem längst laufenden Spiel den Nächstbesten an, sobald
        // irgendwo jemand fertig wurde. Bis dahin zeigte das Feld den
        // pro-Feld-Hinweis (Verlierer des Vorspiels); mit der späten Vergabe
        // sprang der angezeigte Name um.
        //
        // Die Vergabe gehört zum Aufruf. Findet sie niemanden, bleibt dieses
        // Spiel ohne Bediener — wer später frei wird, ist fürs nächste da.
        let st = TabletState::default();

        // Feld 5 wird belegt, während niemand wartet.
        st.assign_scorekeeper_for_court(5, 42);
        assert!(
            st.assigned_scorekeeper(5).is_none(),
            "leere Warteschlange ⇒ kein Bediener"
        );

        // Jetzt wird jemand frei (anderes Feld, anderes Spiel).
        st.enqueue_scorekeeper(99, vec!["Später".into()], 7, 1_000);

        // Nächster Sync-Zyklus, dasselbe Spiel auf demselben Feld.
        st.assign_scorekeeper_for_court(5, 42);
        assert!(
            st.assigned_scorekeeper(5).is_none(),
            "kein Nachrücken ins laufende Spiel — sonst wechselt der Name am Feld"
        );
        assert_eq!(
            st.scorekeeper_queue().len(),
            1,
            "der Wartende bleibt für das nächste Spiel in der Schlange"
        );

        // Das nächste Spiel auf demselben Feld bekommt ihn dagegen sofort.
        st.assign_scorekeeper_for_court(5, 43);
        assert_eq!(st.assigned_scorekeeper(5), Some(vec!["Später".to_string()]));
    }

    #[test]
    fn snapshot_bindet_das_officials_roster_ans_turnier() {
        // Der Roster folgt dem Snapshot: Turnier binden, neue Officials in
        // die Rotationsreihenfolge aufnehmen — beim Turnierwechsel wird der
        // Stand verworfen (ADR 0022).
        let dir = tempfile::tempdir().unwrap();
        let st = TabletState::default();
        st.officials_store()
            .set_path(dir.path().join("officials-state.json"));

        let mut snap = snap_named("Cup A");
        snap.officials = vec![official(3), official(5)];
        st.set_snapshot(snap);
        assert_eq!(st.officials_store().tournament(), "Cup A");
        assert_eq!(st.officials_store().order(), vec![3, 5]);

        // Zusatzdaten des laufenden Turniers …
        st.officials_store().set_paused(3, true);
        let mut snap = snap_named("Cup A");
        snap.officials = vec![official(3), official(5), official(8)];
        st.set_snapshot(snap);
        assert_eq!(
            st.officials_store().order(),
            vec![3, 5, 8],
            "neuer kommt an"
        );
        assert!(st.officials_store().extra(3).paused, "Pause bleibt");

        // … überleben den Turnierwechsel NICHT.
        let mut snap = snap_named("Cup B");
        snap.officials = vec![official(9)];
        st.set_snapshot(snap);
        assert_eq!(st.officials_store().order(), vec![9]);
        assert!(!st.officials_store().extra(3).paused);
    }

    #[test]
    fn officials_for_result_reasserts_the_known_occupation() {
        // Live-Befund 14.08.2026: Das Ergebnis-SENDUPDATE verlor die
        // Schiedsrichter-Besetzung, wenn der Match-Knoten sie wegliess.
        // `officials_for_result` liefert deshalb immer einen konkreten
        // Wert, solange der Schiedsrichter-Betrieb läuft.
        let st = TabletState::default();

        // Ohne Schiedsrichter-Betrieb: nichts anfassen.
        let mut m = match_on(10, Some(5), MatchStatus::OnCourt);
        st.set_snapshot(snapshot(vec![m.clone()], Vec::new()));
        assert_eq!(st.officials_for_result(10), None);

        st.officials_store().set_enabled(true);

        // BTP kennt die Besetzung bereits — die gewinnt.
        m.official1_id = Some(3);
        st.set_snapshot(snapshot(vec![m.clone()], Vec::new()));
        assert_eq!(st.officials_for_result(10), Some((3, 0)));

        // BTP kennt nichts, aber lokal ist eine Zuweisung vorgemerkt.
        m.official1_id = None;
        st.set_snapshot(snapshot(vec![m.clone()], Vec::new()));
        st.officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Sr, 4);
        assert_eq!(st.officials_for_result(10), Some((4, 0)));

        // Gar nichts bekannt: explizit „niemand" (0, 0), nicht None — sonst
        // bliebe der Request unverändert und ein späterer BTP-Eintrag würde
        // nie überschrieben.
        let unbekannt = match_on(11, Some(6), MatchStatus::OnCourt);
        st.set_snapshot(snapshot(vec![unbekannt], Vec::new()));
        assert_eq!(st.officials_for_result(11), Some((0, 0)));
    }

    #[test]
    fn snapshot_bindet_die_auto_vergabe_ausnahmeliste_ans_turnier() {
        // Spec `feldvergabe-ausnahme`, Muster ADR 0022: Turnier binden, beim
        // Wechsel wird der Stand verworfen.
        let dir = tempfile::tempdir().unwrap();
        let st = TabletState::default();
        st.set_auto_assign_exclusions_path(dir.path().join("excluded-matches.json"));

        st.set_snapshot(snap_named("Cup A"));
        st.set_auto_assign_excluded(10, true);
        assert!(st.auto_assign_excluded(10));

        // Derselbe Turniername im nächsten Snapshot lässt die Ausnahme
        // stehen …
        st.set_snapshot(snap_named("Cup A"));
        assert!(st.auto_assign_excluded(10));

        // … ein Turnierwechsel verwirft sie.
        st.set_snapshot(snap_named("Cup B"));
        assert!(!st.auto_assign_excluded(10));
    }

    #[test]
    fn queue_reorder_never_backfills_matches_beyond_what_tl_web_could_show() {
        // Code-Review-Fund 14.08.2026: TL-Web zeigt nur die ersten
        // `tl::QUEUE_LIMIT` (120) Spiele. Ohne Deckel würde ein Zug
        // ans (dort unsichtbare) Ende der VOLLEN Liste auch Spiele jenseits
        // der 120 in den Präfix ziehen, die niemand gesehen hat.
        let matches: Vec<BtpMatch> = (1..=125)
            .map(|id| match_on(id, None, MatchStatus::Scheduled))
            .collect();
        let st = TabletState::default();
        st.set_snapshot(snapshot(matches, Vec::new()));

        // Match 119 liegt innerhalb der sichtbaren ersten 120 — ans Ende
        // ziehen (before=None).
        assert!(st.queue_reorder(&crate::config::AppConfig::default(), 119, None));

        assert_eq!(
            st.queue_order_store().rank(121),
            None,
            "Match 121 lag jenseits der TL-Web-Kappungsgrenze — darf nicht in den Präfix gezogen werden"
        );
        assert_eq!(st.queue_order_store().rank(125), None);
        // Das gezogene Match selbst landet weiterhin im Präfix.
        assert!(st.queue_order_store().rank(119).is_some());
    }

    #[test]
    fn ein_sichtbares_offenes_spiel_zieht_keine_unsichtbaren_wartenden_mit() {
        // Code-Review 30.08.2026: Offene Spiele sind spätere Runden und
        // sortieren ans Ende — eines ist wegen des eigenen Deckels fast
        // immer sichtbar. Zählte der Präfix bis dorthin, läge die gesamte
        // unsichtbare Warteliste dazwischen mit drin, und ein einziges
        // „ans Ende ziehen" schriebe Ränge für Spiele, die auf TL-Web
        // niemand gesehen hat. Genau dagegen gibt es den Deckel.
        let mut matches: Vec<BtpMatch> = (1..=(crate::tablet::tl::QUEUE_LIMIT as i64 + 10))
            .map(|id| match_on(id, None, MatchStatus::Scheduled))
            .collect();
        let mut offen = match_on(900, None, MatchStatus::Scheduled);
        offen.team1 = Vec::new();
        offen.team2 = Vec::new();
        matches.push(offen);
        let st = TabletState::default();
        st.set_snapshot(snapshot(matches, Vec::new()));

        assert!(st.queue_reorder(&crate::config::AppConfig::default(), 1, None));

        assert_eq!(
            st.queue_order_store().rank(125),
            None,
            "Match 125 lag jenseits der sichtbaren 120 — es darf nicht in den Präfix"
        );
        assert_eq!(
            st.queue_order_store().rank(900),
            None,
            "auch das offene Spiel dahinter bleibt draußen, es war nicht lückenlos erreichbar"
        );
        assert!(st.queue_order_store().rank(1).is_some());
    }

    #[test]
    fn ein_offenes_spiel_laesst_sich_umsortieren() {
        // ADR 0053: Was die Turnierleitung sieht, muss sie auch greifen
        // können — sonst meldet die Seite Erfolg und nichts geschieht.
        let mut offen = match_on(2, None, MatchStatus::Scheduled);
        offen.team1 = Vec::new();
        offen.team2 = Vec::new();
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, None, MatchStatus::Scheduled), offen],
            Vec::new(),
        ));

        assert!(st.queue_reorder(&crate::config::AppConfig::default(), 2, Some(1)));
        assert_eq!(
            st.queue_order_store().rank(2),
            Some(0),
            "das offene Spiel steht jetzt vorn"
        );
    }

    #[test]
    fn der_sichtbare_praefix_zaehlt_echte_und_offene_spiele_getrennt() {
        // Mit 120 wartenden Spielen ist der Wartelisten-Deckel erreicht; die
        // offenen dahinter zeigt TL-Web trotzdem (eigener Deckel). Ein Zug
        // ans Ende muss deshalb WIRKLICH ans Ende gehen — mit einer einzigen
        // Zahl als Grenze bliebe das gezogene Spiel vor den offenen hängen,
        // obwohl die Turnierleitung sie sehr wohl vor sich hat.
        let mut matches: Vec<BtpMatch> = (1..=crate::tablet::tl::QUEUE_LIMIT as i64)
            .map(|id| match_on(id, None, MatchStatus::Scheduled))
            .collect();
        for id in 900..=904 {
            let mut offen = match_on(id, None, MatchStatus::Scheduled);
            offen.team1 = Vec::new();
            offen.team2 = Vec::new();
            matches.push(offen);
        }
        let st = TabletState::default();
        st.set_snapshot(snapshot(matches, Vec::new()));

        assert!(st.queue_reorder(&crate::config::AppConfig::default(), 1, None));

        let rang_gezogen = st
            .queue_order_store()
            .rank(1)
            .expect("das gezogene Spiel steht im Präfix");
        let rang_letztes_offenes = st
            .queue_order_store()
            .rank(904)
            .expect("das letzte offene Spiel war sichtbar und gehört in den Präfix");
        assert!(
            rang_gezogen > rang_letztes_offenes,
            "ans Ende gezogen heißt hinter das letzte sichtbare Spiel, war {rang_gezogen} vs. {rang_letztes_offenes}"
        );
    }

    #[test]
    fn btp_retry_persist_and_reload_roundtrip() {
        // App-Neustart: gefüllte Queue sichern, frische Instanz mit gleichem
        // Turnier lädt sie identisch (inkl. player_ids + enqueued_ms).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");

        let st = TabletState::default();
        st.set_btp_retry_path(path.clone());
        st.set_snapshot(snap_named("Cup A"));
        let mut u = upd(7, 42);
        u.player_ids = vec![55, 66];
        u.end_ts_ms = Some(1_700_000_000_000);
        st.queue_btp_retry(u, 4_242);
        assert!(path.exists(), "queue_btp_retry schreibt die Datei");

        let st2 = TabletState::default();
        st2.set_btp_retry_path(path.clone());
        st2.set_snapshot(snap_named("Cup A"));
        let q = st2.btp_retries();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].update.btp_match_id, 7);
        assert_eq!(q[0].update.duration_mins, 42);
        assert_eq!(q[0].update.player_ids, vec![55, 66]);
        assert_eq!(q[0].update.end_ts_ms, Some(1_700_000_000_000));
        assert_eq!(q[0].enqueued_ms, 4_242, "Bezugszeitpunkt bleibt erhalten");
    }

    #[test]
    fn die_ballzahl_des_tablets_kommt_aus_dem_gespiegelten_stand() {
        // Spec tablet-ballzaehler: Die Turnierleitung sieht die Zahl am
        // laufenden Spiel — aus dem Stand, den das Tablet ohnehin spiegelt.
        let stand =
            |extra: &str| format!(r#"{{"fmt":2,"match":{{"matchId":7}},{extra}"history":[]}}"#);
        let st = TabletState::default();
        assert_eq!(st.court_shuttles(5, 7), None, "ohne Stand keine Zahl");
        st.set_court_state(5, stand(r#""shuttles":3,"#));
        assert_eq!(st.court_shuttles(5, 7), Some(3));
        // Die Zahl gehört zu Spiel 7: Steht inzwischen ein anderes auf dem
        // Feld, trägt es nicht die Bälle des Vorgängers.
        assert_eq!(st.court_shuttles(5, 8), None);
        // Der Anzeige-Stand trägt sie nie.
        assert!(!st.display_court_state(5).unwrap().contains("shuttles"));
        // Unsinn vom Tablet zählt als „keine Angabe".
        for kaputt in [
            r#""shuttles":100,"#,
            r#""shuttles":-1,"#,
            r#""shuttles":"7","#,
            r#""shuttles":2.5,"#,
            "",
        ] {
            st.set_court_state(5, stand(kaputt));
            assert_eq!(st.court_shuttles(5, 7), None, "{kaputt}");
        }
        st.set_court_state(5, "kein json".into());
        assert_eq!(st.court_shuttles(5, 7), None);
        // Ohne Spiel im Stand ließe sich die Zahl nicht zuordnen.
        st.set_court_state(5, r#"{"shuttles":4}"#.into());
        assert_eq!(st.court_shuttles(5, 7), None);
        st.set_court_state(5, stand(r#""shuttles":0,"#));
        assert_eq!(st.court_shuttles(5, 7), Some(0));
        // Spielende räumt die Zahl mit dem Stand ab.
        st.set_court_state(5, stand(r#""shuttles":4,"#));
        st.clear_court(5);
        assert_eq!(st.court_shuttles(5, 7), None);
    }

    #[test]
    fn die_ballzahl_zieht_beim_umhaengen_mit_dem_spiel_um() {
        let st = TabletState::default();
        st.record_score(1, 7, vec![(5, 3)]);
        st.set_court_state(1, r#"{"match":{"matchId":7},"shuttles":5}"#.into());
        // Am Zielfeld liegt noch die Zahl eines früheren Spiels.
        st.set_court_state(2, r#"{"match":{"matchId":3},"shuttles":9}"#.into());
        st.move_match_score(1, 2, 7);
        assert_eq!(st.court_shuttles(2, 7), Some(5), "zieht mit dem Spiel um");
        assert_eq!(st.court_shuttles(1, 7), None, "das alte Feld gibt sie ab");
        assert_eq!(st.court_shuttles(2, 3), None);
    }

    #[test]
    fn btp_retry_traegt_die_ballzahl_ueber_den_neustart() {
        // Spec tablet-ballzaehler: Die Nachschub-Queue sendet die Zahl
        // unverändert nach.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");
        let st = TabletState::default();
        st.set_btp_retry_path(path.clone());
        st.set_snapshot(snap_named("Cup A"));
        let mut u = upd(7, 42);
        u.shuttles = 6;
        st.queue_btp_retry(u, 4_242);

        let st2 = TabletState::default();
        st2.set_btp_retry_path(path);
        st2.set_snapshot(snap_named("Cup A"));
        assert_eq!(st2.btp_retries()[0].update.shuttles, 6);
    }

    #[test]
    fn ein_queue_eintrag_ohne_ballzahl_laedt_mit_null() {
        // Eintrag aus einer Version vor dem Ballzähler: Das Feld fehlt.
        let alt = r#"{"btp_match_id":7,"draw_id":1,"planning_id":1007,
            "sets":[[21,10]],"team1_won":true,"duration_mins":42,
            "score_status":0,"free_court_id":null,"player_ids":[],
            "end_ts_ms":null}"#;
        let p: PersistedMatchUpdate = serde_json::from_str(alt).expect("Altformat lädt");
        let u: crate::btp::proto::MatchUpdate = p.into();
        assert_eq!(u.shuttles, 0);
        assert_eq!(u.officials, None);
    }

    #[test]
    fn btp_retry_discards_foreign_tournament() {
        // Turnier-Guard: unter „Cup A" persistiert, Load mit „Cup B" verwirft
        // (BTP-match_id kollidieren sonst über Turniere hinweg).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");

        let st = TabletState::default();
        st.set_btp_retry_path(path.clone());
        st.set_snapshot(snap_named("Cup A"));
        st.queue_btp_retry(upd(7, 30), 1_000);

        let st2 = TabletState::default();
        st2.set_btp_retry_path(path.clone());
        st2.set_snapshot(snap_named("Cup B"));
        assert!(
            st2.btp_retries().is_empty(),
            "fremdes Turnier → Queue verworfen"
        );
    }

    #[test]
    fn btp_retry_missing_file_is_empty() {
        // Erster Start: Datei fehlt → leere Queue, kein Fehler.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");
        let st = TabletState::default();
        st.set_btp_retry_path(path);
        st.set_snapshot(snap_named("Cup A"));
        assert!(st.btp_retries().is_empty());
    }

    #[test]
    fn btp_retry_corrupt_file_is_empty_no_panic() {
        // Halbe/kaputte JSON → leere Queue + warn, kein Panic.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");
        std::fs::write(&path, b"{ \"tournament\": \"Cup A\", \"entr").unwrap();
        let st = TabletState::default();
        st.set_btp_retry_path(path);
        st.set_snapshot(snap_named("Cup A"));
        assert!(st.btp_retries().is_empty());
    }

    #[test]
    fn btp_retry_clear_persists_shrunken_queue() {
        // clear_btp_retry schreibt synchron die verkleinerte Datei.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");

        let st = TabletState::default();
        st.set_btp_retry_path(path.clone());
        st.set_snapshot(snap_named("Cup A"));
        st.queue_btp_retry(upd(7, 30), 1_000);
        st.queue_btp_retry(upd(8, 20), 2_000);
        st.clear_btp_retry(7);

        let st2 = TabletState::default();
        st2.set_btp_retry_path(path.clone());
        st2.set_snapshot(snap_named("Cup A"));
        let q = st2.btp_retries();
        assert_eq!(q.len(), 1, "nach clear nur noch ein Eintrag auf Platte");
        assert_eq!(q[0].update.btp_match_id, 8);
    }

    #[test]
    fn btp_retry_load_merges_keeping_fresh_entries() {
        // Merge statt Replace: ein zwischen Start und erstem Snapshot frisch
        // eingereihter Eintrag überlebt das Laden (frisch gewinnt).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("btp-retry.json");

        // Alt-Stand auf Platte: Match 7, duration 30.
        let st = TabletState::default();
        st.set_btp_retry_path(path.clone());
        st.set_snapshot(snap_named("Cup A"));
        st.queue_btp_retry(upd(7, 30), 1_000);

        // „Neustart": Match 7 (duration 99) frisch eingereiht, BEVOR der erste
        // Snapshot das Laden auslöst.
        let st2 = TabletState::default();
        st2.set_btp_retry_path(path.clone());
        st2.queue_btp_retry(upd(7, 99), 5_000);
        st2.set_snapshot(snap_named("Cup A"));
        let q = st2.btp_retries();
        assert_eq!(q.len(), 1);
        assert_eq!(
            q.iter()
                .find(|e| e.update.btp_match_id == 7)
                .unwrap()
                .update
                .duration_mins,
            99,
            "frisch Eingereihtes wird nicht vom Alt-Stand überschrieben"
        );
    }

    // ── Zähltafelbediener-Warteschlange (ADR 0007, Phase 1) ────────────────

    #[test]
    fn overview_marks_assigned_scorekeeper_for_announcement() {
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        // Ohne Zuweisung: nicht angesagt (assigned = false).
        let c = st
            .overview()
            .into_iter()
            .find(|c| c.court_id == 101)
            .unwrap();
        assert!(!c.scorekeeper_assigned);
        // Bediener zuweisen → assigned = true, Namen im scorekeeper.
        st.enqueue_scorekeeper(9, vec!["A".into()], 101, 1_000);
        st.assign_scorekeeper_for_court(101, 1);
        let c = st
            .overview()
            .into_iter()
            .find(|c| c.court_id == 101)
            .unwrap();
        assert!(c.scorekeeper_assigned);
        assert_eq!(c.scorekeeper, vec!["A".to_string()]);
    }

    #[test]
    fn scorekeeper_enqueue_is_fifo_and_dedups_per_match() {
        let st = TabletState::default();
        st.enqueue_scorekeeper(1, vec!["A".into()], 5, 1_000);
        st.enqueue_scorekeeper(2, vec!["B".into(), "C".into()], 6, 2_000);
        // Zweiter Versuch für Match 1 → kein Duplikat.
        st.enqueue_scorekeeper(1, vec!["A".into()], 5, 3_000);
        let q = st.scorekeeper_queue();
        assert_eq!(q.len(), 2, "kein Doppel-Eintrag je Spielende");
        assert_eq!(q[0].names, vec!["A".to_string()]); // FIFO: ältester zuerst
        assert_eq!(q[1].names, vec!["B".to_string(), "C".to_string()]);
        // Leere Namen werden ignoriert.
        st.enqueue_scorekeeper(3, vec![], 7, 4_000);
        assert_eq!(st.scorekeeper_queue().len(), 2);
    }

    #[test]
    fn scorekeeper_display_flags_assigned_vs_hint() {
        let st = TabletState::default();
        // Nur pro-Feld-Hinweis (Verwaltung aus) → nicht als „zugewiesen".
        st.set_scorekeeper(5, vec!["Hint".into()]);
        assert_eq!(st.scorekeeper_display(5), (vec!["Hint".to_string()], false));
        // Zugewiesener Bediener gewinnt → als „zugewiesen" markiert (angesagt).
        st.enqueue_scorekeeper(1, vec!["Op".into()], 5, 1_000);
        st.assign_scorekeeper_for_court(5, 42);
        assert_eq!(st.scorekeeper_display(5), (vec!["Op".to_string()], true));
    }

    #[test]
    fn scorekeeper_assignment_prefers_own_court_then_oldest() {
        let st = TabletState::default();
        // A hat auf Feld 5 gespielt, B auf Feld 6, C manuell (Feld 0).
        st.enqueue_scorekeeper(1, vec!["A".into()], 5, 1_000);
        st.enqueue_scorekeeper(2, vec!["B".into()], 6, 2_000);
        st.add_scorekeeper_manual(vec!["C".into()], 3_000);
        // Feld 6 bekommt Match 42 → B bevorzugt (spielte auf 6).
        st.assign_scorekeeper_for_court(6, 42);
        assert_eq!(st.assigned_scorekeeper(6), Some(vec!["B".to_string()]));
        // B ist aus der Schlange raus.
        assert_eq!(st.scorekeeper_queue().len(), 2);
        // Feld 9 (niemand spielte dort) → der Älteste (A).
        st.assign_scorekeeper_for_court(9, 43);
        assert_eq!(st.assigned_scorekeeper(9), Some(vec!["A".to_string()]));
        // Idempotent: gleiche (Feld, Match) zieht nicht erneut.
        st.assign_scorekeeper_for_court(9, 43);
        assert_eq!(st.scorekeeper_queue().len(), 1); // nur noch C
                                                     // Leere Schlange: nächstes Feld bekommt niemanden — erst C ziehen.
        st.assign_scorekeeper_for_court(1, 44);
        assert_eq!(st.assigned_scorekeeper(1), Some(vec!["C".to_string()]));
        st.assign_scorekeeper_for_court(2, 45);
        assert_eq!(st.assigned_scorekeeper(2), None, "Schlange leer");
    }

    #[test]
    fn scorekeeper_assignment_is_cleared_when_court_frees() {
        let st = TabletState::default();
        st.enqueue_scorekeeper(1, vec!["A".into()], 5, 1_000);
        st.assign_scorekeeper_for_court(5, 42);
        assert!(st.assigned_scorekeeper(5).is_some());
        // Feld 5 trägt jetzt ein ANDERES Match → alte Zuweisung räumen.
        let mut active = std::collections::HashMap::new();
        active.insert(5, 99);
        st.retain_scorekeeper_assignments(&active);
        assert_eq!(st.assigned_scorekeeper(5), None);
        // Leeres active → alles geräumt.
        st.assign_scorekeeper_for_court(5, 99);
        st.retain_scorekeeper_assignments(&std::collections::HashMap::new());
        assert_eq!(st.assigned_scorekeeper(5), None);
    }

    #[test]
    fn scorekeeper_remove_and_advance_and_manual_add() {
        let st = TabletState::default();
        st.enqueue_scorekeeper(1, vec!["A".into()], 5, 1_000);
        st.enqueue_scorekeeper(2, vec!["B".into()], 6, 2_000);
        st.add_scorekeeper_manual(vec![" C ".into()], 3_000); // getrimmt
        let keys: Vec<String> = st
            .scorekeeper_queue()
            .iter()
            .map(|e| e.key.clone())
            .collect();
        assert_eq!(keys.len(), 3);
        // Manuellen Eintrag „C" nach vorne ziehen.
        let c_key = st
            .scorekeeper_queue()
            .into_iter()
            .find(|e| e.names == vec!["C".to_string()])
            .unwrap()
            .key;
        st.advance_scorekeeper(&c_key);
        assert_eq!(st.scorekeeper_queue()[0].names, vec!["C".to_string()]);
        // „A" entfernen.
        st.remove_scorekeeper(&keys[0]);
        let names: Vec<Vec<String>> = st
            .scorekeeper_queue()
            .into_iter()
            .map(|e| e.names)
            .collect();
        assert_eq!(names, vec![vec!["C".to_string()], vec!["B".to_string()]]);
    }

    // ───────────── Court-Monitor-Nudge (A1, ADR 0016) ─────────────

    /// Liest den `court`/`seq` aus einem Nudge-JSON.
    fn parse_nudge(json: &str) -> (i64, u64) {
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        (v["court"].as_i64().unwrap(), v["seq"].as_u64().unwrap())
    }

    /// Legt einen Monitor-Kanal an, abonniert ihn und gibt das Empfangs-Ende
    /// zurück (der State hält eine Sender-Klon-Referenz). Kapselt das seit dem
    /// Fan-out-Deckel geänderte `subscribe_monitor(court, &tx)`-Muster.
    fn sub_monitor(st: &TabletState, court: Option<i64>) -> MonitorNudgeRx {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        assert!(
            st.subscribe_monitor(court, &tx),
            "unter dem Deckel akzeptiert"
        );
        rx
    }

    #[test]
    fn der_fernbefehl_erreicht_nur_wer_ihn_vorher_beobachtet_hat() {
        let state = TabletState::default();
        let mut bestehend = ReloadWacht::beim_verbinden(&state);
        assert!(!bestehend.faellig(&state), "ohne Befehl passiert nichts");

        state.request_tablet_reload();
        assert!(
            bestehend.faellig(&state),
            "eine bestehende Verbindung bekommt den Befehl"
        );
        assert!(!bestehend.faellig(&state), "und zwar genau einmal");

        // Der Kern des Entwurfs: Wer sich NACH dem Befehl verbindet, hat die
        // neue Seite längst geladen. Führte er ihn nachträglich aus, liefe er
        // beim nächsten Verbinden wieder hinein — eine Neulade-Schleife.
        let mut frisch = ReloadWacht::beim_verbinden(&state);
        assert!(
            !frisch.faellig(&state),
            "ein frisch verbundener Beobachter holt nichts nach"
        );

        // Zwei Befehle, während die Verbindung weg war, sind EIN Nachholbedarf.
        state.request_tablet_reload();
        state.request_tablet_reload();
        assert!(frisch.faellig(&state), "der Nachholbedarf kommt an");
        assert!(!frisch.faellig(&state), "aber nicht doppelt");
    }

    #[test]
    fn notify_monitor_wakes_only_the_courts_subscribers_and_the_all_list() {
        // Broker-Routing: `notify_monitor(5)` weckt GENAU die Court-5-Anzeige
        // und die „alle Felder"-Übersicht — die Court-3-Anzeige bleibt still.
        let st = TabletState::default();
        let mut sub5 = sub_monitor(&st, Some(5));
        let mut sub3 = sub_monitor(&st, Some(3));
        let mut sub_all = sub_monitor(&st, None);

        st.notify_monitor(5);

        // Court-5-Abonnent bekommt den Nudge fürs Feld 5.
        let (court, seq) = parse_nudge(&sub5.try_recv().expect("Court-5 wird geweckt"));
        assert_eq!(court, 5);
        // Seit S4 startet die Sequenz bei der Uhrzeit (neustart-fest), nicht
        // bei 1 — geprüft wird deshalb nur, dass sie gesetzt ist.
        assert!(seq > 0);
        // „Alle Felder"-Abonnent ebenfalls.
        let (court_all, _) = parse_nudge(&sub_all.try_recv().expect("Übersicht wird geweckt"));
        assert_eq!(court_all, 5);
        // Court-3-Abonnent NICHT.
        assert!(sub3.try_recv().is_err(), "Feld 3 bleibt unberührt");
    }

    #[test]
    fn monitor_seq_is_monotonic_per_court() {
        // `seq` steigt je Feld streng monoton und zählt getrennt je Feld.
        //
        // Seit S4 (Spec monitor-livestand-push) beginnt die Zählung bei der
        // Uhrzeit statt bei 1, damit sie über Prozess-Neustarts monoton
        // bleibt. Geprüft wird deshalb der Abstand, nicht der absolute Wert.
        let st = TabletState::default();
        let mut a = sub_monitor(&st, Some(1));
        let mut b = sub_monitor(&st, Some(2));

        st.notify_monitor(1);
        st.notify_monitor(1);
        st.notify_monitor(2);

        let erst = parse_nudge(&a.try_recv().unwrap()).1;
        let zweit = parse_nudge(&a.try_recv().unwrap()).1;
        assert_eq!(zweit, erst + 1, "je Anstoß genau eins weiter");
        let feld2 = parse_nudge(&b.try_recv().unwrap()).1;
        assert!(feld2 > 0);

        // Getrennte Zählung: Ein weiterer Anstoß auf Feld 1 lässt den Wert
        // von Feld 2 unberührt.
        //
        // Bewusst SO geprüft und nicht über `feld2 != zweit`: Beide Zähler
        // starten bei der Uhrzeit, und zwei Felder können dieselbe Zahl
        // erreichen, wenn ihre Seeds eine Millisekunde auseinanderliegen —
        // das ist erlaubt (die Zahlen gelten je Feld, nicht global) und
        // machte den Test sonst zufällig rot (CI-Fund 19.08.2026).
        st.notify_monitor(1);
        assert_eq!(
            st.monitor_seq_of(2),
            feld2,
            "Feld 1 rührt die Zählung von Feld 2 nicht an"
        );
    }

    #[test]
    fn dead_monitor_subscriber_is_pruned_on_next_notify() {
        // Subscribe/Unsubscribe-Lebenszyklus: Fällt die Anzeige weg (Rx
        // fallengelassen), siebt der nächste Nudge den toten Sender aus —
        // die interne Liste des Felds verschwindet danach ganz.
        let st = TabletState::default();
        let sub = sub_monitor(&st, Some(7));
        assert_eq!(
            st.monitor_subs.read().unwrap().get(&7).map(|v| v.len()),
            Some(1)
        );

        drop(sub); // Anzeige verschwindet.
        st.notify_monitor(7);

        assert!(
            st.monitor_subs.read().unwrap().get(&7).is_none(),
            "toter Abonnent ausgesiebt, leere Liste entfernt"
        );
    }

    #[test]
    fn unsubscribe_monitor_removes_only_the_own_sender() {
        // Explizites Austragen (Verbindungsende) entfernt GENAU den eigenen
        // Sender; ein zweiter Abonnent desselben Felds bleibt bestehen.
        let st = TabletState::default();
        let (tx_a, _rx_a) = tokio::sync::mpsc::unbounded_channel();
        let (tx_b, _rx_b) = tokio::sync::mpsc::unbounded_channel();
        assert!(st.subscribe_monitor(Some(4), &tx_a));
        assert!(st.subscribe_monitor(Some(4), &tx_b));

        st.unsubscribe_monitor(Some(4), &tx_a);

        let subs = st.monitor_subs.read().unwrap();
        let list = subs.get(&4).expect("Feld-Liste bleibt (tx_b noch drin)");
        assert_eq!(list.len(), 1, "nur tx_a ausgetragen");
        assert!(list[0].same_channel(&tx_b), "der verbliebene ist tx_b");
    }

    #[test]
    fn monitor_fanout_cap_rejects_the_over_limit_subscription() {
        // Fan-out-Deckel (N5): Bis exakt `MAX_MONITOR_SUBS` werden Abos
        // eingetragen; das (N+1)-te wird abgelehnt (Zuschauer-DoS-Schutz).
        let st = TabletState::default();
        // Rx-Enden lebendig halten, sonst gälten die Sender als tot.
        let mut keep = Vec::new();
        for _ in 0..MAX_MONITOR_SUBS {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            keep.push(rx);
            assert!(
                st.subscribe_monitor(Some(1), &tx),
                "unter dem Deckel akzeptiert"
            );
        }
        let (tx_over, _rx_over) = tokio::sync::mpsc::unbounded_channel();
        assert!(
            !st.subscribe_monitor(Some(1), &tx_over),
            "über dem Deckel abgelehnt"
        );
        let total: usize = st.monitor_subs.read().unwrap().values().map(Vec::len).sum();
        assert_eq!(total, MAX_MONITOR_SUBS, "genau der Deckel ist eingetragen");
    }

    #[test]
    fn ein_unbekannter_auftragstyp_verwirft_nicht_die_ganze_charge() {
        // Ein Master mit neuerem Stand erteilt eine Ansageart, die dieser
        // Slave noch nicht kennt (Auto-Update-Fenster: zwei Rechner, einer
        // aktualisiert). Wird die Liste als Ganzes typisiert gelesen,
        // scheitert an dem einen unbekannten Eintrag die GESAMTE Antwort —
        // die ferne Halle bliebe 60 Sekunden stumm, auch fuer voellig
        // normale Aufrufe. Genau das darf nicht passieren.
        let json = r#"[
          {"id":1,"hall":"Halle A","createdAtMs":1000,"kind":"officials","courtId":3},
          {"id":2,"hall":"Halle A","createdAtMs":1001,"kind":"was_ganz_neues","courtId":4},
          {"id":3,"hall":"Halle A","createdAtMs":1002,"kind":"officials","courtId":5}
        ]"#;

        let jobs = announce_jobs_aus_json(json);

        assert_eq!(jobs.len(), 2, "die beiden bekannten Auftraege ueberleben");
        assert_eq!(jobs[0].id, 1);
        assert_eq!(jobs[1].id, 3);
    }

    #[test]
    fn der_aufruf_auftrag_mit_besetzung_bleibt_abwaertskompatibel() {
        // ADR 0080: alter Auftrag ohne `sr`/`ar` lesbar (Default leer), neuer
        // mit Namen im Roundtrip; ohne Namen fehlen die Felder ganz.
        let json = r#"[
          {"id":1,"hall":"","createdAtMs":1000,"kind":"meetingpoint_call","matchId":7},
          {"id":2,"hall":"","createdAtMs":1001,"kind":"meetingpoint_call","matchId":8,
           "sr":["Anna Schulz"],"ar":["Bob Meier"]}
        ]"#;
        let jobs = announce_jobs_aus_json(json);
        assert_eq!(jobs.len(), 2);
        assert_eq!(
            jobs[0].kind,
            AnnounceJobKind::MeetingpointCall {
                match_id: 7,
                sr: vec![],
                ar: vec![]
            }
        );
        assert_eq!(
            jobs[1].kind,
            AnnounceJobKind::MeetingpointCall {
                match_id: 8,
                sr: vec!["Anna Schulz".into()],
                ar: vec!["Bob Meier".into()],
            }
        );
        let ohne = serde_json::to_string(&AnnounceJobKind::MeetingpointCall {
            match_id: 7,
            sr: vec![],
            ar: vec![],
        })
        .unwrap();
        assert!(
            !ohne.contains("\"sr\"") && !ohne.contains("\"ar\""),
            "{ohne}"
        );
    }

    #[test]
    fn ein_kaputter_auftrag_verwirft_die_uebrigen_ebenso_wenig() {
        // Die zweite Haelfte desselben Risikos, und die wahrscheinlichere
        // (Review 18.08.2026): Nicht nur ein UNBEKANNTER Typ kann kommen,
        // sondern auch ein bekannter mit veraendertem Rumpf — ein neues
        // Pflichtfeld, ein Enum-Wert, den dieser Stand nicht kennt. Genau so
        // ist `CourtCall.side` einmal entstanden; es ueberlebte nur, weil
        // jemand an einen Serde-Default gedacht hat. Darauf darf sich der
        // Schutz nicht verlassen: `#[serde(other)]` greift NUR beim Tag.
        let json = r#"[
          {"id":1,"hall":"Halle A","createdAtMs":1000,"kind":"officials","courtId":3},
          {"id":2,"hall":"Halle A","createdAtMs":1001,"kind":"court_call","courtId":4},
          {"id":3,"hall":"Halle A","createdAtMs":1002,"kind":"officials","courtId":5}
        ]"#;

        let jobs = announce_jobs_aus_json(json);

        assert_eq!(
            jobs.len(),
            2,
            "der Auftrag ohne matchId faellt weg, die uebrigen bleiben"
        );
        assert_eq!(jobs[0].id, 1);
        assert_eq!(jobs[1].id, 3);
    }

    #[test]
    fn eine_voellig_kaputte_antwort_liefert_nichts_statt_zu_stuerzen() {
        // Abgeschnittenes JSON, HTML-Fehlerseite des Masters: nichts
        // Brauchbares, aber auch kein Absturz.
        assert!(announce_jobs_aus_json("nicht mal JSON").is_empty());
        assert!(announce_jobs_aus_json(r#"{"kein":"array"}"#).is_empty());
    }

    // ── Perf-Messung der Anzeige-Strecke (Spec monitor-livestand-push, S0) ──

    #[test]
    fn ein_gezaehlter_punkt_vermerkt_schreibvorgang_und_nudge() {
        // Die beiden Posten, die die Analyse als eigentliche Last benannt
        // hat: der Vollschreibvorgang der live-scores.json und der
        // Nudge-Fan-out.
        //
        // **Bis S2 stand hier `persist_calls == 3` — ein Schreibvorgang je
        // Punkt.** Dass daraus einer geworden ist, ist der Beleg jener
        // Etappe; die Gegenprobe führt
        // `drei_punkte_in_einer_sekunde_ergeben_einen_schreibvorgang`.
        let dir = tempfile::tempdir().unwrap();
        let st = TabletState::default();
        st.set_scores_path(dir.path().join("live-scores.json"));

        st.record_score(101, 7, vec![(5, 3)]);
        st.record_score(101, 7, vec![(6, 3)]);
        st.record_score(101, 7, vec![(7, 3)]);
        st.flush_scores();

        let s = st.perf().snapshot();
        assert_eq!(s.persist_calls, 1, "drei Punkte, ein Schreibvorgang");
        assert!(s.persist_bytes > 0, "die geschriebene Größe wird vermerkt");
        assert!(s.persist_ns > 0, "die Schreibdauer wird vermerkt");
        assert_eq!(s.nudges_sent, 3, "jeder Punkt weckt die Anzeigen");
    }

    #[test]
    fn ein_punkt_ohne_persistenz_vermerkt_trotzdem_den_nudge() {
        // Ohne gesetzten Pfad (Tests, Cloud-Slave) schreibt niemand — der
        // Zähler darf dann auch nichts melden, der Nudge aber schon.
        let st = TabletState::default();
        st.record_score(101, 7, vec![(1, 0)]);
        let s = st.perf().snapshot();
        assert_eq!(s.persist_calls, 0);
        assert_eq!(s.nudges_sent, 1);
    }

    // ── Ordnung über `seq` (Spec monitor-livestand-push, S4) ───────────────

    #[test]
    fn die_feld_sequenz_startet_neustart_fest() {
        // Sie muss über Prozess-Neustarts monoton bleiben: Eine Anzeige, die
        // sich `seq` gemerkt hat, verwürfe sonst nach einem Neustart des
        // Turnier-PCs jeden neuen Stand als „veraltet", bis der Zähler den
        // alten Wert überholt hat — die Anzeige hinge fest.
        let st = TabletState::default();
        let vor = now_ms();
        st.notify_monitor(101);
        let seq = st.monitor_seq_of(101);
        assert!(
            seq >= vor,
            "die Sequenz startet bei der Uhrzeit ({seq} < {vor})"
        );
    }

    #[test]
    fn die_feld_sequenz_steigt_mit_jedem_nudge_und_je_feld_getrennt() {
        let st = TabletState::default();
        st.notify_monitor(101);
        let erst = st.monitor_seq_of(101);
        st.notify_monitor(101);
        let zweit = st.monitor_seq_of(101);
        assert!(zweit > erst, "jeder Anstoß erhöht sie");

        // Ein anderes Feld hat seine eigene Zählung.
        assert_eq!(st.monitor_seq_of(999), 0, "unberührtes Feld: keine Ordnung");
        st.notify_monitor(999);
        assert!(st.monitor_seq_of(999) > 0);
    }

    #[test]
    fn die_ordnungszahlen_stehen_neben_der_feldliste() {
        // Sie gehören **nicht** in `CourtOverview`: Die Marke der
        // `/health`-Antwort ist ein Streuwert über die Feld-Liste, und die
        // Zahlen steigen bei jedem Anstoß — auch bei einem ohne sichtbare
        // Folge. Steckten sie in der Liste, wechselte die Marke jedes Mal und
        // die Bestätigung ohne Nutzdaten aus S1 wäre wirkungslos
        // (Review-Fund 19.08.2026).
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Feld 1"), (102, "Feld 2")],
        ));
        st.notify_monitor(101);

        let seqs = st.monitor_seqs();
        assert_eq!(
            seqs.get(&101).copied(),
            Some(st.monitor_seq_of(101)),
            "dieselbe Zahl wie im Nudge"
        );
        assert!(
            !seqs.contains_key(&102),
            "unberührtes Feld hat keinen Eintrag (die Anzeige liest das als 0)"
        );

        // Gegenprobe: Die Feld-Liste selbst bleibt von der Zählung unberührt.
        // Zwei Bauten um einen Anstoß herum müssen zeichengleich sein.
        let vorher = serde_json::to_string(&st.overview()).unwrap();
        st.notify_monitor(101);
        let nachher = serde_json::to_string(&st.overview()).unwrap();
        assert_eq!(
            vorher, nachher,
            "ein Anstoß ohne Inhaltsänderung darf die Feld-Liste nicht ändern"
        );
    }

    // ── Zuweisungs-Nudge (Spec monitor-livestand-push, S3) ─────────────────

    /// Ein Snapshot mit einem Match auf einem Feld — Satzstand einstellbar.
    fn snapshot_mit_stand(
        match_id: i64,
        court_id: Option<i64>,
        sets: Vec<(i64, i64)>,
    ) -> BtpSnapshot {
        let mut snap = snapshot(
            vec![match_on(match_id, court_id, MatchStatus::OnCourt)],
            vec![(101, "Feld 1"), (102, "Feld 2")],
        );
        snap.matches[0].sets = sets;
        snap
    }

    #[test]
    fn ein_snapshot_mit_neuer_zuweisung_nudgt_genau_dieses_feld() {
        // Das erste der beiden offenen A1-TODOs: Bisher fing nur der
        // Poll-Fallback eine Zuweisung auf.
        let st = TabletState::default();
        // Erster Snapshot: Feld 101 belegt. (Beim allerersten Stand ist noch
        // keine Anzeige verbunden — die Nudges hier sind folgenlos.)
        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![]));
        let vorher = st.perf().snapshot().nudges_sent;

        // Dasselbe Match wandert auf Feld 102.
        st.set_snapshot(snapshot_mit_stand(7, Some(102), vec![]));

        let nudges = st.perf().snapshot().nudges_sent - vorher;
        assert_eq!(
            nudges, 2,
            "genau die zwei betroffenen Felder: 101 wird frei, 102 belegt"
        );
    }

    #[test]
    fn ein_unveraenderter_snapshot_nudgt_nicht() {
        // Der BTP-Poll läuft alle fünf Sekunden. Weckte er jedes Mal alle
        // Anzeigen, wäre der Nudge-Kanal wertlos.
        let st = TabletState::default();
        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![(11, 8)]));
        let vorher = st.perf().snapshot().nudges_sent;

        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![(11, 8)]));
        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![(11, 8)]));

        assert_eq!(
            st.perf().snapshot().nudges_sent,
            vorher,
            "gleiche Belegung, gleicher Stand: kein Anstoß"
        );
    }

    #[test]
    fn eine_raeumung_im_snapshot_nudgt() {
        let st = TabletState::default();
        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![(21, 19)]));
        let vorher = st.perf().snapshot().nudges_sent;

        // Das Match ist beendet und steht auf keinem Feld mehr.
        st.set_snapshot(snapshot_mit_stand(7, None, vec![(21, 19)]));

        assert_eq!(
            st.perf().snapshot().nudges_sent - vorher,
            1,
            "das freigewordene Feld wird geweckt"
        );
    }

    #[test]
    fn ein_btp_satzstand_sprung_nudgt() {
        // Das zweite offene A1-TODO: Trägt jemand den Stand in BTP von Hand
        // ein, ist kein Tablet beteiligt — der Sprung war für die Anzeigen
        // bisher still.
        let st = TabletState::default();
        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![(5, 3)]));
        let vorher = st.perf().snapshot().nudges_sent;

        st.set_snapshot(snapshot_mit_stand(7, Some(101), vec![(11, 3)]));

        assert_eq!(
            st.perf().snapshot().nudges_sent - vorher,
            1,
            "der Satzstand-Sprung weckt das Feld"
        );
    }

    // ── Entprellter Schreibvorgang (Spec monitor-livestand-push, S2) ───────

    #[test]
    fn ein_gezaehlter_punkt_schreibt_nicht_mehr_sofort() {
        // Der teuerste Einzelposten der Vorher-Messung: 20 ms je Punkt,
        // synchron im async-Handler. Der Punkt meldet jetzt nur noch, dass
        // etwas zu schreiben ist.
        let dir = tempfile::tempdir().unwrap();
        let st = TabletState::default();
        st.set_scores_path(dir.path().join("live-scores.json"));

        st.record_score(101, 7, vec![(5, 3)]);

        assert_eq!(
            st.perf().snapshot().persist_calls,
            0,
            "der Punkt selbst schreibt nicht mehr"
        );
    }

    #[test]
    fn drei_punkte_in_einer_sekunde_ergeben_einen_schreibvorgang() {
        let dir = tempfile::tempdir().unwrap();
        let pfad = dir.path().join("live-scores.json");
        let st = TabletState::default();
        st.set_scores_path(pfad.clone());

        st.record_score(101, 7, vec![(5, 3)]);
        st.record_score(101, 7, vec![(6, 3)]);
        st.record_score(101, 7, vec![(7, 3)]);
        st.flush_scores();

        assert_eq!(st.perf().snapshot().persist_calls, 1);
        // Und es steht der NEUESTE Stand in der Datei, nicht der erste.
        assert_eq!(gespeicherte_saetze(&pfad, 101), vec![(7, 3)]);
    }

    /// Die Sätze eines Felds, wie der Zustand sie im Speicher hält.
    fn gehaltene_saetze(st: &TabletState, court_id: i64) -> Vec<(i64, i64)> {
        st.courts
            .read()
            .unwrap()
            .get(&court_id)
            .map(|s| s.sets.clone())
            .unwrap_or_default()
    }

    /// Die Sätze eines Felds, wie sie in der `live-scores.json` stehen.
    fn gespeicherte_saetze(pfad: &Path, court_id: i64) -> Vec<(i64, i64)> {
        let Ok(roh) = std::fs::read_to_string(pfad) else {
            return Vec::new();
        };
        serde_json::from_str::<HashMap<i64, PersistedScore>>(&roh)
            .ok()
            .and_then(|d| d.get(&court_id).map(|s| s.sets.clone()))
            .unwrap_or_default()
    }

    #[test]
    fn ein_inhaltsgleicher_stand_schreibt_gar_nicht() {
        // Ein Flush ohne Änderung darf die Platte nicht anfassen — sonst
        // schriebe der Sekundentakt einen ganzen Turniertag lang durch.
        let dir = tempfile::tempdir().unwrap();
        let st = TabletState::default();
        st.set_scores_path(dir.path().join("live-scores.json"));

        st.record_score(101, 7, vec![(5, 3)]);
        st.flush_scores();
        assert_eq!(st.perf().snapshot().persist_calls, 1);

        st.flush_scores();
        st.flush_scores();
        assert_eq!(
            st.perf().snapshot().persist_calls,
            1,
            "ohne neue Änderung wird nicht geschrieben"
        );

        // Auch ein Punkt, der denselben Stand erzeugt, schreibt nicht.
        st.record_score(101, 7, vec![(5, 3)]);
        st.flush_scores();
        assert_eq!(
            st.perf().snapshot().persist_calls,
            1,
            "gleicher Inhalt = kein Schreibvorgang"
        );
    }

    #[test]
    fn eine_match_raeumung_schreibt_synchron() {
        // Räumung, Ergebnis und Stoppen dürfen erst zurückkehren, wenn die
        // Datei steht — hier darf nichts im Puffer hängen bleiben.
        let dir = tempfile::tempdir().unwrap();
        let pfad = dir.path().join("live-scores.json");
        let st = TabletState::default();
        st.set_scores_path(pfad.clone());
        st.record_score(101, 7, vec![(21, 19)]);
        st.flush_scores();

        assert_eq!(gespeicherte_saetze(&pfad, 101), vec![(21, 19)]);

        st.clear_court(101);

        assert!(
            gespeicherte_saetze(&pfad, 101).is_empty(),
            "der geräumte Stand ist sofort aus der Datei verschwunden"
        );
    }

    #[test]
    fn ein_fehlgeschlagener_schreibvorgang_wird_nachgeholt() {
        // Ohne dieses Nachholen wäre der Versuch verloren: Das Dirty-Flag ist
        // geleert, der Fingerabdruck unverändert — der nächste Takt kehrte
        // sofort zurück und die Datei bliebe für den Rest des Laufs
        // veraltet. Vor der Entprellung hätte jeder Punkt es erneut versucht.
        //
        // Ein Schreibfehler wird hier erzeugt, indem der Zielpfad in einem
        // Verzeichnis liegt, das es nicht gibt.
        let dir = tempfile::tempdir().unwrap();
        let fehlt = dir.path().join("gibt-es-nicht").join("live-scores.json");
        let st = TabletState::default();
        st.set_scores_path(fehlt.clone());

        st.record_score(101, 7, vec![(5, 3)]);
        st.flush_scores();
        assert!(!fehlt.exists(), "der Schreibvorgang musste scheitern");

        // Jetzt ist der Weg frei — der nächste Takt muss es erneut versuchen.
        std::fs::create_dir_all(fehlt.parent().unwrap()).unwrap();
        st.flush_scores();

        assert_eq!(
            gespeicherte_saetze(&fehlt, 101),
            vec![(5, 3)],
            "der Stand ist beim nächsten Takt nachgeholt worden"
        );
    }

    #[test]
    fn ein_verlorener_puffer_wird_vom_tablet_geheilt() {
        // Der bewusst akzeptierte Preis der Entprellung: Stürzt die App
        // zwischen zwei Takten ab, fehlt bis zu eine Sekunde auf Platte.
        // Tragfähig ist das nur, weil die Tablets die Wahrheit sind und
        // ihren Stand beim Wiederverbinden erneut schicken.
        let dir = tempfile::tempdir().unwrap();
        let pfad = dir.path().join("live-scores.json");

        let st = TabletState::default();
        st.set_scores_path(pfad.clone());
        st.record_score(101, 7, vec![(15, 12)]);
        st.flush_scores(); // dieser Stand ist gesichert
        st.record_score(101, 7, vec![(16, 12)]);
        // …und hier stürzt die App ab: kein Flush mehr.
        assert_eq!(
            gespeicherte_saetze(&pfad, 101),
            vec![(15, 12)],
            "der letzte Punkt fehlt auf Platte — genau der akzeptierte Verlust"
        );

        // Neustart: Die Instanz lädt den gesicherten Stand …
        let neu = TabletState::default();
        neu.set_scores_path(pfad.clone());
        neu.load_scores(&pfad);
        assert_eq!(gehaltene_saetze(&neu, 101), vec![(15, 12)]);

        // … und das wiederverbundene Tablet schickt seinen Stand erneut.
        neu.record_score(101, 7, vec![(16, 12)]);
        neu.flush_scores();
        assert_eq!(gehaltene_saetze(&neu, 101), vec![(16, 12)]);
        assert_eq!(gespeicherte_saetze(&pfad, 101), vec![(16, 12)]);
    }

    #[test]
    fn die_datei_bleibt_neustartfest_lesbar() {
        // Das Plattenformat ändert sich in dieser Etappe NICHT (Rollback
        // muss zustandsfrei bleiben, siehe Spec).
        let dir = tempfile::tempdir().unwrap();
        let pfad = dir.path().join("live-scores.json");
        let st = TabletState::default();
        st.set_scores_path(pfad.clone());
        st.record_score(101, 7, vec![(21, 5), (2, 9)]);
        st.record_score(102, 8, vec![(11, 11)]);
        st.flush_scores();

        let roh = std::fs::read_to_string(&pfad).expect("Datei steht");
        let daten: std::collections::HashMap<i64, PersistedScore> =
            serde_json::from_str(&roh).expect("unverändertes Format");
        assert_eq!(daten.len(), 2);

        assert_eq!(gespeicherte_saetze(&pfad, 101), vec![(21, 5), (2, 9)]);
        assert_eq!(gespeicherte_saetze(&pfad, 102), vec![(11, 11)]);
        // Und eine frische Instanz liest ihn wie vor der Änderung.
        let st2 = TabletState::default();
        st2.load_scores(&pfad);
        st2.set_snapshot(snapshot(
            vec![match_on(7, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        assert_eq!(st2.monitor_court(101).sets, vec![(21, 5), (2, 9)]);
        // Keine Temp-Datei bleibt liegen (atomar: schreiben, dann umbenennen).
        assert!(!pfad.with_extension("json.tmp").exists());
    }

    // ── Antwortcache der Übersicht (Spec monitor-livestand-push, S1) ───────

    #[test]
    fn die_anzeige_revision_steigt_bei_jedem_aenderungs_ereignis() {
        // Der Cache-Schlüssel. Steigt er nicht, zeigte eine Anzeige bis zum
        // Ablauf der Hart-TTL einen überholten Stand.
        let st = TabletState::default();
        let start = st.overview_rev();

        st.notify_monitor(101);
        let nach_nudge = st.overview_rev();
        assert!(nach_nudge > start, "ein Nudge ändert die Anzeige");

        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        let nach_snapshot = st.overview_rev();
        assert!(
            nach_snapshot > nach_nudge,
            "ein neuer BTP-Stand ändert die Anzeige"
        );

        st.bump_overview_rev();
        assert!(
            st.overview_rev() > nach_snapshot,
            "und jede weitere gemeldete Änderung (z. B. Config) ebenso"
        );
    }

    #[test]
    fn der_uebersichts_cache_gibt_zurueck_was_er_bekam() {
        let st = TabletState::default();
        assert!(st.overview_cache().is_none(), "kalt = kein Cache");
        st.set_overview_cache(
            7,
            "\"tag-7\"".into(),
            "[{\"court_id\":1}]".into(),
            "{\"1\":42}".into(),
            5_000,
        );
        let c = st.overview_cache().expect("gerade abgelegt");
        assert_eq!(c.rev, 7);
        assert_eq!(c.etag, "\"tag-7\"");
        assert_eq!(c.courts_json, "[{\"court_id\":1}]");
        // Die Ordnungszahlen liegen mit im Cache — sie gehören zum selben
        // Bau wie die Feld-Liste (Spec monitor-livestand-push, S4).
        assert_eq!(c.seqs_json, "{\"1\":42}");
        assert_eq!(c.gebaut_ms, 5_000);
    }

    #[test]
    fn der_feld_cache_haengt_am_inhalt_der_vollen_antwort() {
        // Review-Fund 19.08.2026 (Spec monitor-livestand-push, S7): Zuerst
        // hing der Feld-Cache nur an der Revision — und war damit **schwächer
        // als die Quelle**, aus der er geschnitten ist. Der Übersichts-Cache
        // verlangt zweierlei: gleiche Revision UND Hart-TTL nicht abgelaufen.
        // Die TTL ist das Sicherheitsnetz gegen Änderungen, die niemand
        // meldet — und die gibt es wirklich: `attach_tablet`, `detach_tablet`
        // und `record_battery` ändern die Anzeige (`tablet_connected`,
        // `battery`), ohne die Revision zu heben. Der volle Weg richtete sich
        // nach 250 ms von selbst, der schmale nie: Bei stehender Revision
        // hätte er den alten Ausschnitt bis in alle Ewigkeit ausgeliefert,
        // mit gemerkter Marke sogar als endloses „nichts Neues".
        //
        // Die Marke der vollen Antwort deckt beides ab — sie ist ein
        // Inhalts-Hash und heißt damit wörtlich „derselbe Bau".
        let st = TabletState::default();
        let schnitt = |wert: &str| {
            let liste = format!("[{{\"court_id\":1,\"x\":\"{wert}\"}}]");
            let mut c = FeldCache::default();
            c.felder
                .insert(1, (liste, "{\"1\":9}".to_string(), format!("\"m-{wert}\"")));
            c
        };

        let (a, _, _) = st.feld_ausschnitt("\"voll-1\"", Some(1), || schnitt("alt"));
        assert!(a.contains("alt"));
        assert_eq!(st.feld_schnitte(), 1);

        // Gleiche Marke → nachschlagen, nicht neu schneiden.
        let (b, _, _) = st.feld_ausschnitt("\"voll-1\"", Some(1), || schnitt("neu"));
        assert!(b.contains("alt"), "derselbe Bau, derselbe Ausschnitt");
        assert_eq!(st.feld_schnitte(), 1);

        // Andere Marke = anderer Inhalt → neu schneiden, auch ohne dass sich
        // die Revision je bewegt hätte.
        let (c, _, _) = st.feld_ausschnitt("\"voll-2\"", Some(1), || schnitt("neu"));
        assert!(c.contains("neu"), "neuer Inhalt kommt durch");
        assert_eq!(st.feld_schnitte(), 2);
    }

    #[test]
    fn ein_leerer_feld_cache_liefert_gueltiges_json() {
        // Der leere Ausschnitt geht unverändert in den Antwort-Umschlag.
        // Kämen dort leere Strings an, entstünde `"courts":,` — eine
        // unparsbare Antwort und damit eine tote Anzeige. Als abgeleitetes
        // `Default` war das ein stiller Fallstrick, kein Compile-Fehler.
        let leer = FeldCache::default();
        let (liste, zahlen, _) = TabletState::aus_feld_cache(&leer, Some(7));
        assert_eq!(liste, "[]");
        assert_eq!(zahlen, "{}");
        serde_json::from_str::<serde_json::Value>(&liste).expect("gültiges JSON");
        serde_json::from_str::<serde_json::Value>(&zahlen).expect("gültiges JSON");
    }

    #[test]
    fn jeder_uebersichts_bau_wird_vermerkt() {
        // `overview()` scannt je Feld alle Matches und parst je Feld JSON —
        // die Rechnung, die S1 mit einem Antwortcache einspart. Gezählt wird
        // sie hier, damit die Trefferquote später eine Gegenprobe hat.
        let st = TabletState::default();
        st.set_snapshot(snapshot(
            vec![match_on(1, Some(101), MatchStatus::OnCourt)],
            vec![(101, "Court 1")],
        ));
        assert_eq!(st.perf().snapshot().overview_builds, 0);

        let _ = st.overview();
        let _ = st.overview();

        let s = st.perf().snapshot();
        assert_eq!(s.overview_builds, 2);
        assert!(
            s.overview_build_ns > 0,
            "die Bau-Dauer wird vermerkt (Grundlage des p95)"
        );
    }

    /// Lage des LAN-Servers (Spec hotfix-ohne-neustart, PR 5).
    #[test]
    fn lan_lage_misst_die_luecke_genau_einmal_und_meldet_fehler() {
        let s = TabletState::default();
        assert_eq!(s.lan_hinweis(), None);

        // Normaler Start ohne Update: keine Messung.
        s.lan_start(None);
        assert_eq!(s.lan_gebunden(1_000), None);

        // Wiederanlauf nach Update: Anhalten bei 10 000, Port offen bei 12 400.
        let lauf = s.lan_start(Some(10_000));
        assert_eq!(s.lan_gebunden(12_400), Some(2_400));
        // Ein späteres Binden misst nicht noch einmal.
        assert_eq!(s.lan_gebunden(99_000), None);

        // Der Port ließ sich nicht öffnen: Das steht in der Meldeleiste …
        s.lan_fehler(lauf, "Port belegt");
        assert_eq!(s.lan_hinweis().as_deref(), Some("Port belegt"));
        // … bis er offen ist oder die Übertragung gestoppt wird.
        s.lan_gebunden(1);
        assert_eq!(s.lan_hinweis(), None);
        s.lan_fehler(lauf, "Port belegt");
        s.lan_gestoppt();
        assert_eq!(s.lan_hinweis(), None);
    }

    /// Ein abgebrochener Server-Task kann seinen Fehler noch melden, nachdem
    /// schon gestoppt oder neu gestartet wurde. Diese Meldung gilt nicht.
    #[test]
    fn lan_fehler_eines_abgeloesten_laufs_wird_verworfen() {
        let s = TabletState::default();
        let alt = s.lan_start(None);
        s.lan_gestoppt();
        s.lan_fehler(alt, "zu spät");
        assert_eq!(s.lan_hinweis(), None, "nach dem Stoppen kein roter Balken");

        let neu = s.lan_start(None);
        assert_ne!(alt, neu);
        s.lan_fehler(alt, "vom alten Task");
        assert_eq!(s.lan_hinweis(), None, "der neue Lauf ist davon unberührt");
        s.lan_fehler(neu, "wirklich belegt");
        assert_eq!(s.lan_hinweis().as_deref(), Some("wirklich belegt"));
    }
}
