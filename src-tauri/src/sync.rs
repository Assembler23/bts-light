//! Sync-Engine: ein Poll-Push-Zyklus BTP → Badhub.
//!
//! Strategie bei Push-Fehlern (Resend-on-failure): Es gibt keine
//! persistente Outbox. Schlägt ein Push fehl, wird der zuletzt gesendete
//! Stand verworfen – der nächste Zyklus sendet dann einen vollen `tset`
//! mit dem aktuellen Komplettstand. Die Turnierdaten liegen ohnehin in
//! BTP und werden bei jedem Zyklus neu abgefragt.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::badhub::diff::{diff, roster_update, Update};
use crate::badhub::payload::{build_checkin_roster, CheckinRosterMessage};
use crate::badhub::push;
use crate::badhub::strecke::{Anzeige, HaltGrund, Kanal, Klasse, Strecke, Tor};
use crate::btp::model::{BtpSnapshot, MatchResult, MatchStatus};
use crate::config::{AppConfig, PrintTrigger};
use crate::tablet::state::TabletState;

/// Abstand der Heartbeats: Hat sich am Turnierstand >60 s nichts geändert,
/// sendet die Sync-Engine trotzdem einen vollen `tset` als Lebenszeichen.
/// So erkennt badhub.de ein laufendes Turnier als „live", auch wenn gerade
/// keine Punkte fallen — und meldet es als beendet, sobald bts-light
/// schließt und die Heartbeats ausbleiben.
const HEARTBEAT_AFTER: Duration = Duration::from_secs(60);

/// Takt des Sync-Zyklus in Sekunden — für die Angabe „nächster Versuch in
/// N s", wenn nur ein einzelner Punkt abgelehnt wurde.
const POLL_SEKUNDEN: u64 = 5;

/// Nach dieser Zeit reist das Turnierlogo auch dann wieder mit, wenn es
/// sich nicht geändert hat.
///
/// Sicherheitsnetz gegen den einen Fall, den bts-light nicht sehen kann:
/// Geht badhubs Snapshot verloren (Datenbank zurückgesetzt, Turnier neu
/// angelegt, `tournament_key` neu vergeben), stünde der Liveticker sonst
/// bis zum Neustart der App ohne Logo da. Zehn Minuten sind kurz genug,
/// dass das niemandem auffällt, und lang genug, dass die Ersparnis bleibt:
/// statt in jedem vollen `tset` (mindestens minütlich) geht das Logo
/// höchstens sechsmal je Stunde hinaus.
const LOGO_AUFFRISCHUNG: Duration = Duration::from_secs(600);

/// Fingerabdruck eines Spielplan-Inhalts für die Feldmessung: gleicher
/// Inhalt, gleiche Marke. Nur zum Vergleich mit dem vorigen Spielplan
/// derselben Sitzung — kein kryptografischer Wert, nichts davon wird
/// gespeichert oder gesendet.
fn sched_marke(event: &crate::badhub::payload::SchedEvent) -> u64 {
    use std::hash::{Hash, Hasher};
    let bytes = serde_json::to_vec(event).expect("sched-Serialisierung kann nicht fehlschlagen");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Erkennungsmarke des Logo-Stands: Turnier **und** Bildinhalt.
///
/// Der Turniername gehört hinein, weil badhub den Snapshot je Turnier
/// hält — ein Turnierwechsel heißt also „dort liegt noch kein Logo, das
/// unverändert bleiben könnte".
fn logo_marke(turnier: &str, logo: &crate::config::LogoConfig) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    turnier.hash(&mut hasher);
    logo.data.hash(&mut hasher);
    logo.mime.hash(&mut hasher);
    logo.background_color.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

/// Takt der Meetingpoint-Prognose: Die Seite zeigt ganze Minuten, öfter
/// zu rechnen brächte nichts — der Zustandsbau ist nicht umsonst.
const MP_PROGNOSE_TAKT_MS: u64 = 30_000;

/// Aktuelle Zeit in Unix-Millisekunden.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// Die Spieler-Identität für die Verfügbarkeitsprüfung liegt in
// `tablet::assign` — geteilt mit der Turnierleitungs-Anzeige, damit beide
// dieselbe Person meinen.
use crate::tablet::assign::player_key;

/// Ergebnis eines Sync-Zyklus.
#[derive(Debug)]
pub enum SyncOutcome {
    /// Ein vollständiger `tset` wurde gesendet.
    PushedFull,
    /// Ein kleines `tupdate_match` wurde gesendet.
    PushedUpdate,
    /// Keine Änderung – nichts gesendet.
    Idle,
    /// Ansage-Slave-Modus: BTP gelesen, nur lokal angesagt (kein Push/Vergabe).
    SlaveActive,
    /// BTP nicht erreichbar oder Antwort unbrauchbar.
    BtpError(String),
    /// Quelle badhub: Stand nicht lesbar (kein Turnier geladen, Master des
    /// Slaves weg). Eigene Variante, damit die Statuszeile nicht „BTP nicht
    /// erreichbar“ sagt, wo es kein BTP gibt (Paket L3).
    QuelleFehler(String),
    /// Verdächtig leerer BTP-Snapshot verworfen (Leer-Snapshot-Guard);
    /// der Zyklus hat keinerlei Zustand verändert.
    SnapshotDiscarded,
    /// Der Zyklus ist durch; der Stand liegt im Postfach des badhub-Senders
    /// (oder es gibt keinen Sender). Was aus der Übertragung wird, sagt die
    /// Lage des Senders — nicht mehr das Ergebnis des Zyklus.
    Abgeliefert,
    /// Die Internet-Strecke zu badhub ist gestört; der nächste Versuch folgt
    /// in `sekunden`. Die Halle läuft davon unberührt weiter.
    PushGestoert { sekunden: u64 },
    /// badhub drosselt (429) — kein Versuch vor `uhrzeit` (HH:MM).
    PushGedrosselt { uhrzeit: String },
    /// Angehalten bis zum Speichern der Einstellungen: Passwort abgelehnt
    /// oder (`wand`) eine vorgelagerte Anmeldung.
    PushAngehalten { wand: bool },
    /// badhub lehnt den Turnierstand ab; nächster Versuch in `sekunden`.
    PushAbgelehnt { status: u16, sekunden: u64 },
    /// Der badhub-Sender ist ausgefallen (Panik) — bis zum Neustart der
    /// Übertragung geht nichts mehr an badhub.
    PushAusgefallen,
}

/// Hält den Zustand zwischen den Zyklen.
pub struct SyncEngine {
    /// Zuletzt geloggte Turnier-Topologie (Hallen, Felder, Matches) –
    /// das Diagnose-Log nennt sie nur bei Änderung, nicht jeden Zyklus.
    last_topology: Option<(usize, usize, usize)>,
    /// Kern des letzten Snapshots für den Ereignis-Auslöser des TP-Uploads
    /// (ADR 0062). `None` = noch kein Stand: Der erste Abruf nach dem Start
    /// (auch nach dem Sync-Neustart beim Speichern) ist Ausgangslage, kein
    /// Ereignis.
    tp_kern: Option<crate::badhub::tp_ereignis::Kern>,
    /// Im letzten Zyklus erkanntes Ereignis, bis der Sync-Loop es abholt
    /// ([`SyncEngine::tp_ereignis_nehmen`]).
    tp_ereignis: Option<&'static str>,
    /// Drossel der Perf-Zeile der Anzeige-Strecke (Spec
    /// monitor-livestand-push, S0). Sitzt hier, weil der Sync-Loop in
    /// **beiden** Betriebsarten läuft — der LAN-Server tut das nicht.
    perf_log: crate::tablet::perf::PerfLog,
    /// CourtID → Match-ID des im letzten Zyklus dort OnCourt gewesenen
    /// Spiels. Wechselt das (Spiel verlässt das Feld) und ist es beendet,
    /// merkt sich der State den Verlierer als Zähltafelbediener fürs Feld.
    oncourt_prev: HashMap<i64, i64>,
    /// Derselbe Vorher-Stand, aber für die Schiedsrichter-Rotation: Sie
    /// bestückt nur **neu** belegte Felder, und ihr Hook läuft an anderer
    /// Stelle im Zyklus als der der Zähltafelbediener. Ein gemeinsamer
    /// Merker würde beide aneinanderketten.
    ///
    /// `None` heißt „noch nichts beobachtet" und ist ausdrücklich etwas
    /// anderes als eine leere Karte: Beim allerersten Zyklus — nach dem
    /// Einschalten des Häkchens, nach „Übertragung stoppen/starten" (das
    /// passiert bei JEDEM Speichern der Einstellungen) und nach einem
    /// App-Neustart — ist der vorgefundene Stand **Ausgangslage**, kein
    /// Belegungswechsel. Ohne diese Unterscheidung sähe jedes belegte Feld
    /// wie frisch belegt aus, und die Rotation setzte mitten im Spiel
    /// Schiedsrichter an laufende Partien (Feldtest 22.08.2026).
    officials_oncourt_prev: Option<HashMap<i64, i64>>,
    /// Zuletzt nach BTP geschriebene Besetzung je Match (ADR 0021).
    /// BTP übernimmt asynchron; ohne diesen Merker schriebe jeder Zyklus
    /// denselben Wert erneut, bis der Snapshot nachzieht.
    officials_written: HashMap<i64, (i64, i64)>,
    /// CourtID → Zeitpunkt (Unix-ms), seit dem ein Feld frei ist (kein Match
    /// referenziert es). Grundlage der Wartezeit der automatischen Feldvergabe.
    court_free_since: HashMap<i64, u64>,
    /// Schon automatisch vergebene, aber von BTP noch nicht bestätigte
    /// Zuweisungen: CourtID → (Match-ID, Versand-Zeitpunkt). Verhindert, dass
    /// dasselbe Match/Feld erneut vergeben wird, bevor der BTP-Write im
    /// nächsten Poll sichtbar ist (sonst Doppelvergabe bei langsamem BTP).
    /// Einträge fallen weg, sobald das Feld belegt erscheint oder nach
    /// [`PENDING_AUTO_TTL`] (fehlgeschlagener Write → erneuter Versuch).
    pending_auto: HashMap<i64, (i64, u64)>,
    /// Zeitpunkt des letzten Nachschub-Flushs (A5) — drosselt die
    /// Wiederholversuche auf [`BTP_RETRY_FLUSH_EVERY`].
    last_btp_retry_flush: Option<Instant>,
    /// Leer-Snapshot-Guard: Hat diese Sitzung schon einen Snapshot MIT
    /// Matches gesehen? Nur dann ist ein plötzlich leerer Stand verdächtig.
    seen_matches: bool,
    /// Anzahl der direkt aufeinanderfolgenden leeren Snapshots, die der
    /// Guard bereits verworfen hat.
    suspect_empty_polls: u32,
    /// Match-IDs, für die in BTP zuletzt `Highlight:1` geschrieben wurde
    /// (P1). Grundlage der Highlight-Reconciliation: nur der Diff zum
    /// aktuellen Aufruf-Stand wird nach BTP geschrieben.
    highlight_written: HashSet<i64>,
    /// Ab welcher Position der nächste Nachschub-Durchlauf beginnt —
    /// rotiert, damit das Zeitfenster nicht immer dieselben hinteren
    /// Einträge abschneidet (siehe `flush_btp_retries`).
    btp_retry_start: usize,
    /// Wann die Meetingpoint-Prognose zuletzt gerechnet wurde (Unix-ms,
    /// 0 = nie). Geht beim Speichern der Einstellungen verloren — dann wird
    /// eben sofort neu gerechnet, das ist gewollt.
    mp_prognose_ms: u64,
    /// Postfach des badhub-Senders — `None` am Slave und in Tests: Dann
    /// liefert der Zyklus nichts ab.
    postfach: Option<crate::badhub::sender::Griff>,
}

/// Wie lange eine offene Auto-Zuweisung als „unterwegs" gilt, bevor sie als
/// fehlgeschlagen verworfen und neu versucht wird (BTP-Write nicht sichtbar).
const PENDING_AUTO_TTL: Duration = Duration::from_secs(30);

/// Leer-Snapshot-Guard: Beim wievielten aufeinanderfolgenden leeren Abruf
/// der leere Stand als echt übernommen wird. 2 = ein einzelner leerer
/// Abruf wird verworfen, die Bestätigung im Folge-Poll übernommen
/// (Turnier-Befund 19.07.: BTP lieferte 2× je EINEN Abruf lang
/// „0 Hallen/Felder/Matches" → Massen-Freigabe aller Felder).
const EMPTY_CONFIRM_POLLS: u32 = 2;

/// Nachschub-Queue (A5): frühestens alle 30 s einen Flush versuchen —
/// der Poll-Zyklus läuft alle ~2 s, ein strauchelndes BTP soll nicht im
/// Sekundentakt mit Login+SENDUPDATE beharkt werden.
const BTP_RETRY_FLUSH_EVERY: Duration = Duration::from_secs(30);

/// **Startfenster** eines Nachschub-Durchlaufs: Nach dieser Zeit wird
/// kein weiterer Write mehr begonnen.
///
/// Bewusst „Startfenster", nicht „Obergrenze": Geprüft wird vor jedem
/// Write, ein bereits laufender wird nicht abgeschnitten. Der echte
/// schlechteste Fall ist deshalb dieses Fenster **plus bis zu zwei
/// Writes** — der eigentliche und der Selbstheilungs-Rewrite, falls eine
/// Korrektur dazwischenkam. Ein Write kostet im Extremfall zwei
/// TCP-Verbindungen mit je 5 s Verbindungs- und 10 s Lesefrist, also rund
/// 30 s; zusammen also grob eine Minute über dem Fenster
/// (Review-Präzisierung 18.08.2026). Der Mindestabstand zum nächsten
/// Durchlauf wird deshalb am **Ende** gestempelt.
///
/// Warum überhaupt: Der Durchlauf läuft **innerhalb** des Poll-Zyklus und
/// schreibt nacheinander. Ohne Grenze hielte eine volle Warteschlange bei
/// trägem BTP den ganzen Zyklus an — mit zwanzig gestauten Ergebnissen
/// wären das viele Minuten, in denen Liveticker, automatische Feldvergabe
/// und der Turnierleitungs-Zustand stillstehen. Die restlichen Einträge
/// bleiben in der Warteschlange und kommen beim nächsten Flush dran;
/// verloren geht nichts.
const BTP_RETRY_FLUSH_BUDGET: Duration = Duration::from_secs(20);

/// Spieler-Checkout-Fenster (Tilos 5-Minuten-Guard): Wird ein Ergebnis
/// später als 5 min nach Spielende nachgeschoben, bleibt der
/// Players-Block weg — sonst würde ein Replay die Spieler erneut
/// auschecken/umstempeln, obwohl sie längst im nächsten Spiel stecken.
const PLAYER_CHECKOUT_WINDOW: Duration = Duration::from_secs(5 * 60);

/// Höchst-Lebensdauer eines Queue-Eintrags — danach ist das Turnier
/// vorbei bzw. der Fall manuell geklärt; ein Uralt-Replay wäre nur
/// noch riskant.
const BTP_RETRY_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Entscheidung der Nachschub-Queue für EINEN Eintrag (rein, testbar).
#[derive(Debug, PartialEq)]
enum RetryAction {
    /// Eintrag verwerfen (Grund fürs Log).
    Drop(&'static str),
    /// Diesen (ggf. entschärften) Stand nach BTP schreiben.
    Write(Box<crate::btp::proto::MatchUpdate>),
}

/// Bereitet einen Nachschub-Write vor — oder verwirft ihn:
/// - BTP kennt für das Match bereits ein Ergebnis (z. B. von der
///   Turnierleitung manuell nachgetragen) → NIE überschreiben.
/// - Älter als [`BTP_RETRY_MAX_AGE`] → verwerfen.
/// - Außerhalb des [`PLAYER_CHECKOUT_WINDOW`] → Players-Block entfernen
///   (Tilos 5-Minuten-Guard gegen späte Spieler-Replays).
/// - Feld-Freigabe nur, wenn das Feld laut Snapshot noch UNSER Match
///   trägt — sonst würde das Replay einem inzwischen neu belegten Feld
///   die frische Zuweisung wegräumen.
fn prepare_btp_retry(
    entry: &crate::tablet::state::PendingBtpWrite,
    snapshot: &BtpSnapshot,
    now: u64,
    tablet: &TabletState,
) -> RetryAction {
    // winner.is_some() impliziert im Modell Finished (model.rs setzt den
    // Status genau dann) — der Sieger allein ist das Kriterium.
    let already_decided = snapshot
        .matches
        .iter()
        .any(|m| m.id == entry.update.btp_match_id && m.winner.is_some());
    if already_decided {
        return RetryAction::Drop("BTP hat bereits ein Ergebnis");
    }
    let age = now.saturating_sub(entry.enqueued_ms);
    if age > BTP_RETRY_MAX_AGE.as_millis() as u64 {
        return RetryAction::Drop("Eintrag zu alt");
    }
    let mut update = entry.update.clone();
    if age > PLAYER_CHECKOUT_WINDOW.as_millis() as u64 {
        update.player_ids.clear();
        update.end_ts_ms = None;
    }
    if let Some(fc) = update.free_court_id {
        let still_ours = snapshot
            .matches
            .iter()
            .any(|m| m.id == update.btp_match_id && m.court_id == Some(fc));
        if !still_ours {
            update.free_court_id = None;
        }
    }
    // Besetzung neu abfragen statt die beim Einreihen eingefrorene zu
    // wiederholen (Code-Review-Fund 14.08.2026): Zwischen Einreihen und
    // Nachschub kann die Turnierleitung die Zuweisung korrigiert haben —
    // der veraltete Wert würde die Korrektur sonst stillschweigend
    // überschreiben.
    if update.officials.is_some() {
        update.officials = tablet.officials_for_result(update.btp_match_id);
    }
    RetryAction::Write(Box::new(update))
}

/// Den Merker „schon geschrieben" auf das beschränken, was BTP noch nicht
/// zeigt. Was BTP übernommen hat, fällt heraus — sonst unterdrückte er
/// einen späteren, gleichen Write, nachdem jemand in BTP umgeteilt hat
/// (AK 12), und die Karte wüchse über das Turnier.
fn geschrieben_aufraeumen(geschrieben: &mut HashMap<i64, (i64, i64)>, snapshot: &BtpSnapshot) {
    geschrieben.retain(|id, wert| {
        snapshot.matches.iter().any(|m| {
            m.id == *id && (m.official1_id.unwrap_or(0), m.official2_id.unwrap_or(0)) != *wert
        })
    });
}

/// Lokale Schiedsrichter-Absichten loslassen, die BTP bestätigt oder in BTP
/// selbst umgeteilt hat (`OfficialsStore::confirm`, AK 12). Läuft vor dem
/// Diff, damit eine Änderung IN BTP nicht zurückgeschrieben wird.
fn officials_loslassen(tablet: &TabletState, snapshot: &BtpSnapshot) {
    let store = tablet.officials_store();
    for m in &snapshot.matches {
        store.confirm(m.id, m.official1_id, m.official2_id);
    }
}

/// Die Schiedsrichter-Änderungen, die noch nach BTP müssen (ADR 0021).
///
/// Rein und damit testbar: Soll-Stand ist die **wirksame** Besetzung
/// (BTP gewinnt, sonst die lokale Zuweisung), Ist-Stand das, was der
/// Snapshot am Match trägt. Geschrieben wird nur der Unterschied — und
/// nicht erneut, was schon geschrieben und von BTP noch nicht
/// zurückgemeldet wurde (`geschrieben`); BTP übernimmt asynchron (≤1 s,
/// Messung 13.08.2026), sonst liefe jeder Zyklus in denselben Write.
///
/// **Schreibt immer die aktuelle `CourtID` mit** (Live-Befund 14.08.2026,
/// siehe [`MatchCourt::court_id`]): Ein früherer, das Feld weglassender
/// Write liess BTP beobachtbar die gerade erst angekommene Feldzuweisung
/// wieder verlieren, wenn er kurz nach ihr auf demselben Match landete —
/// unabhängig davon, wie kurz „kurz" war (eine testweise Karenzzeit von
/// 10 s reichte am laufenden Turnier nicht). Reasserted der Write
/// stattdessen dieselbe `CourtID`, die der Snapshot gerade zeigt, ist die
/// Reihenfolge der beiden Requests folgenlos — eine Wartezeit erübrigt
/// sich.
fn officials_entries(
    tablet: &TabletState,
    snapshot: &BtpSnapshot,
    geschrieben: &HashMap<i64, (i64, i64)>,
    now: u64,
) -> Vec<crate::btp::proto::MatchCourt> {
    let store = tablet.officials_store();
    if !store.enabled() {
        return Vec::new();
    }
    // Spiele, deren Feldzuweisung gerade unterwegs ist (Auto-Vergabe oder
    // TL-Web, von BTP noch nicht bestätigt): Der Snapshot kennt ihr Feld
    // noch nicht und lieferte `court_id = 0`. Ein eigenständiger Write mit
    // `0` und leerem Courts-Block löschte in BTP die frische Feldzuweisung
    // (Regressionsklasse v0.9.103). Die Besetzung reist ohnehin im
    // Zuweisungs-Write mit (ADR 0021) — bis zur Bestätigung also warten.
    let unterwegs: std::collections::HashSet<i64> = tablet
        .reserved_courts(now)
        .into_iter()
        .map(|(_, match_id)| match_id)
        .collect();
    let mut out = Vec::new();
    for m in &snapshot.matches {
        if unterwegs.contains(&m.id) {
            continue;
        }
        // Ein gewertetes Spiel fasst der Rücksync nicht mehr an: Ein
        // Match-Write ohne Ergebnis-Felder nähme ihm in BTP den Sieger
        // (Messung 13.11.2026). Die Besetzung reist im Ergebnis-Write mit.
        if m.winner.is_some() {
            continue;
        }
        let Some((sr, ar)) = tablet.officials_for_write(m) else {
            continue;
        };
        let ist = (m.official1_id.unwrap_or(0), m.official2_id.unwrap_or(0));
        if ist == (sr, ar) || geschrieben.get(&m.id) == Some(&(sr, ar)) {
            continue;
        }
        out.push(crate::btp::proto::MatchCourt {
            match_id: m.id,
            draw_id: m.draw_id,
            planning_id: m.planning_id,
            court_id: m.court_id.unwrap_or(0),
            officials: Some((sr, ar)),
            highlight: None,
            shuttles: m.shuttles,
        });
    }
    out
}

/// Gleicht Schiedsrichter-Einträge mit einem **frisch** gelesenen BTP-Stand
/// ab, unmittelbar vor dem Write (`tablet::server::write_officials_to_btp`).
///
/// Warum: BTP übernimmt bei jedem Schiedsrichter-Write die CourtID aus dem
/// Write — `0` oder ein fehlendes Element löscht ein Feld, auch wenn BTP es
/// schon seit Sekunden zeigt (Messung 09.11.2026,
/// `btp_officials_ohne_feld_probe` K2/K3). Der Snapshot des Sync-Zyklus
/// (`alt`) ist dafür zu alt, sobald jemand das Feld zwischendurch in BTP von
/// Hand vergibt. Deshalb:
///
/// - `CourtID`, `DrawID`, `PlanningID` kommen aus `frisch`;
/// - Spiele, die `frisch` nicht kennt, fallen heraus;
/// - Spiele mit **jetzt** laufender eigener Feldvergabe (`reserviert`) fallen
///   heraus — BTP zeigt deren Feld womöglich noch nicht (Übernahme ≤ 1 s),
///   die Besetzung reist ohnehin im Zuweisungs-Write mit (ADR 0021);
/// - Spiele, deren SR/AR in BTP seit `alt` geändert wurden, fallen heraus —
///   sonst überschriebe der Write die Hand-Umteilung in BTP (R2); der
///   nächste Zyklus entscheidet auf dem neuen Stand.
///
/// `CourtID` und Farbe nimmt der Write aus dem **eigenen** Merkstand
/// (`eigen`, `btp::eigene_writes`), solange ein eigener Write desselben
/// Spiels noch nicht sicher in BTP sichtbar ist (gemessen bis 840 ms) — sonst
/// löschte ein SR-Write im selben Lauf das eben geschriebene Aufruf-Gelb.
pub(crate) fn feld_aus_frischem_stand(
    entries: &[crate::btp::proto::MatchCourt],
    alt: &[crate::btp::model::BtpMatch],
    frisch: &[crate::btp::model::BtpMatch],
    reserviert: &HashSet<i64>,
    eigen: &dyn Fn(i64) -> Option<crate::btp::eigene_writes::Planung>,
) -> Vec<crate::btp::proto::MatchCourt> {
    let besetzung = |m: &crate::btp::model::BtpMatch| {
        (m.official1_id.unwrap_or(0), m.official2_id.unwrap_or(0))
    };
    entries
        .iter()
        .filter(|e| !reserviert.contains(&e.match_id))
        .filter_map(|e| {
            let m = frisch.iter().find(|m| m.id == e.match_id)?;
            if let Some(vorher) = alt.iter().find(|a| a.id == e.match_id) {
                if besetzung(vorher) != besetzung(m) {
                    return None;
                }
            }
            let eigen = eigen(m.id);
            Some(crate::btp::proto::MatchCourt {
                match_id: m.id,
                draw_id: m.draw_id,
                planning_id: m.planning_id,
                court_id: eigen.map_or(m.court_id.unwrap_or(0), |p| p.court_id),
                officials: e.officials,
                // BTP übernimmt auch die Farbe aus dem Write, ein fehlendes
                // Element heißt 0 (Messung 09.11.2026) — sonst verlöre ein
                // gerufenes Spiel sein Gelb mit der Besetzung.
                highlight: Some(eigen.map_or(m.highlight, |p| p.highlight)),
                shuttles: eigen.map_or(m.shuttles, |p| p.shuttles),
            })
        })
        .collect()
}

/// Setzt Feld und Besetzung eines Farb-Writes aus dem **unmittelbar
/// vorher** gelesenen BTP-Stand (Gegenstück zu [`feld_aus_frischem_stand`]).
///
/// BTP übernimmt `CourtID`, `Official1ID` und `Official2ID` aus jedem
/// Match-Write; ein fehlendes Element löscht sie (Messung 09.11.2026,
/// `tests/btp_highlight_sr_write_probe.rs`). Ein Farb-Write muss sie also mit
/// dem Wert tragen, den BTP gerade zeigt — sonst verliert ein laufendes Spiel
/// sein Feld und ein wartendes seine Besetzung. Die Identität kommt ebenfalls
/// aus dem frischen Stand; Spiele, die BTP nicht mehr kennt, fallen heraus.
///
/// Feld und Besetzung aus dem **eigenen** Merkstand (`eigen`) haben Vorrang,
/// solange ein eigener Write desselben Spiels noch nicht sicher in BTP
/// sichtbar ist — sonst nähme der Farb-Write eine eben geschriebene
/// Feldvergabe oder SR/AR-Besetzung wieder weg. Rein.
pub(crate) fn planung_aus_frischem_stand(
    entries: &[crate::btp::proto::HighlightEntry],
    frisch: &[crate::btp::model::BtpMatch],
    eigen: &dyn Fn(i64) -> Option<crate::btp::eigene_writes::Planung>,
) -> Vec<crate::btp::proto::HighlightEntry> {
    entries
        .iter()
        .filter_map(|e| {
            let m = frisch.iter().find(|m| m.id == e.match_id)?;
            let (court_id, officials, shuttles) = match eigen(m.id) {
                Some(p) => (p.court_id, p.officials, p.shuttles),
                None => (
                    m.court_id.unwrap_or(0),
                    (m.official1_id.unwrap_or(0), m.official2_id.unwrap_or(0)),
                    m.shuttles,
                ),
            };
            Some(crate::btp::proto::HighlightEntry {
                match_id: m.id,
                draw_id: m.draw_id,
                planning_id: m.planning_id,
                highlight: e.highlight,
                // Die Ballzahl reist unverändert mit — fehlte sie, setzte BTP
                // sie auf 0 (Messung 13.11.2026).
                shuttles,
                court_id,
                officials,
            })
        })
        .collect()
}

/// Gewünschter Highlight-Stand (P1): Match-IDs, die gerufen sind UND im
/// Snapshot noch ruf-bar (Scheduled, beide Mannschaften stehen). Aufs Feld
/// gerufene/beendete Spiele fallen so automatisch heraus → Highlight:0.
///
/// **Die Handfarbe hat Vorrang (ADR 0056).** Ein gerufenes Spiel gehört zur
/// gewünschten Menge, wenn eines gilt:
///
/// - Es trägt **keine** Farbe und die Turnierleitung hat es auch nicht
///   über die Web-Sicht angefasst (`by_hand`) — der Normalfall.
/// - Es trägt **Gelb** (`HIGHLIGHT_PREP_CALL`). Gelb an einem gerufenen
///   Spiel gilt immer als Aufrufmarke — auch nach einem Neustart des Syncs,
///   der den Merkbestand `written` leert. Sonst bliebe eigenes Gelb nach
///   jedem „Speichern" der Einstellungen für immer stehen. Hand-Gelb an
///   einem gerufenen Spiel wird damit bewusst mitgelöscht (ADR 0056).
/// - Wir haben es selbst markiert (`written`) — es bleibt gewünscht, auch
///   wenn die Turnierleitung es inzwischen umgefärbt oder auf „keine"
///   gestellt hat: So schreibt der Abgleich nicht bei jedem Zyklus erneut
///   Gelb über eine bewusste Entscheidung.
///
/// Jede andere Farbe bleibt stehen; ein von Hand auf „keine" gestelltes
/// Spiel bleibt „keine". Rein.
fn highlight_desired(
    calls: &[crate::tablet::state::PreparationCall],
    written: &HashSet<i64>,
    by_hand: &HashSet<i64>,
    snapshot: &BtpSnapshot,
) -> HashSet<i64> {
    use crate::btp::proto::HIGHLIGHT_PREP_CALL;
    calls
        .iter()
        .filter_map(|c| snapshot.matches.iter().find(|m| m.id == c.match_id))
        .filter(|m| {
            m.status == MatchStatus::Scheduled && !m.team1.is_empty() && !m.team2.is_empty()
        })
        .filter(|m| {
            (m.highlight == 0 && !by_hand.contains(&m.id))
                || m.highlight == HIGHLIGHT_PREP_CALL
                || written.contains(&m.id)
        })
        .map(|m| m.id)
        .collect()
}

/// Diff `desired` gegen `written` → nur die geänderten Matches als
/// `HighlightEntry` (Identität aus dem Snapshot). Matches, die nicht mehr im
/// Snapshot stehen, werden ausgelassen (kein Knoten baubar).
///
/// Ein Aufruf-Ende löscht nur, wenn BTP noch **unser Gelb** liefert
/// (ADR 0056): Steht dort inzwischen eine andere Farbe, hat jemand das
/// gerufene Spiel bewusst umgefärbt — die bleibt. Das Spiel fällt trotzdem
/// aus dem Merkbestand (der Aufrufer setzt `written = desired`). Rein &
/// testbar.
fn highlight_entries(
    desired: &HashSet<i64>,
    written: &HashSet<i64>,
    snapshot: &BtpSnapshot,
) -> Vec<crate::btp::proto::HighlightEntry> {
    use crate::btp::proto::HIGHLIGHT_PREP_CALL;
    snapshot
        .matches
        .iter()
        .filter_map(|m| {
            let want = desired.contains(&m.id);
            if want == written.contains(&m.id) {
                return None;
            }
            if !want && m.highlight != HIGHLIGHT_PREP_CALL {
                // Handfarbe (oder schon „keine") — nicht anfassen.
                return None;
            }
            if want && m.highlight == HIGHLIGHT_PREP_CALL {
                // Steht schon auf Gelb (z. B. nach einem Sync-Neustart) —
                // nur in den Merkbestand aufnehmen, kein Write.
                return None;
            }
            Some(crate::btp::proto::HighlightEntry {
                match_id: m.id,
                draw_id: m.draw_id,
                planning_id: m.planning_id,
                highlight: if want { HIGHLIGHT_PREP_CALL } else { 0 },
                shuttles: m.shuttles,
                // Vorläufig aus dem Zyklus-Snapshot; `write_highlight_to_btp`
                // setzt beide unmittelbar vor dem Senden frisch.
                court_id: m.court_id.unwrap_or(0),
                officials: (m.official1_id.unwrap_or(0), m.official2_id.unwrap_or(0)),
            })
        })
        .collect()
}

impl Default for SyncEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Ein beanspruchter Zettel-Druck (Spec `schiedsrichterzettel-autodruck`,
/// erweitert durch `zettel-druck-bei-aufruf`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Druckauftrag {
    pub match_id: i64,
    pub bezug: Bezug,
    /// Stand vor dem Anspruch im Aufruf-Modus — zum Zurücknehmen, wenn
    /// kein Blatt entsteht. `None` = Feldvergabe-Modus (`vergessen`).
    pub vorher: Option<crate::tablet::print_log::Vorher>,
}

/// Worauf sich der Zettel bezieht — für Druckauftrag, Log und Warnung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Bezug {
    /// Das Spiel steht auf diesem Feld.
    Feld(String),
    /// Das Spiel steht noch auf keinem Feld: Spiel-Nr. (sonst Match-ID).
    Spiel(i64),
}

impl Druckauftrag {
    fn feld(match_id: i64, feld: &str) -> Self {
        Self {
            match_id,
            bezug: Bezug::Feld(feld.to_string()),
            vorher: None,
        }
    }

    /// „Feld 5" bzw. „Spiel-Nr. 12".
    fn bezug_text(&self) -> String {
        match &self.bezug {
            Bezug::Feld(f) => format!("Feld {f}"),
            Bezug::Spiel(n) => format!("Spiel-Nr. {n}"),
        }
    }
}

/// Text der Warnung, wenn der Schiedsrichter eines vorab gedruckten
/// Zettels entfernt wurde (ADR 0082).
fn ungueltig_text(nr: i64) -> String {
    format!("Zettel für Spiel-Nr. {nr} ungültig – Schiedsrichter entfernt")
}

/// Modus „bei der Feldvergabe" (Spec `schiedsrichterzettel-autodruck`):
/// Spiel auf dem Feld mit Schiedsrichter, höchstens ein Blatt.
fn beanspruche_bei_feldvergabe(snapshot: &BtpSnapshot, tablet: &TabletState) -> Vec<Druckauftrag> {
    let mut auftraege = Vec::new();
    for m in snapshot.matches.iter() {
        if m.status != MatchStatus::OnCourt || m.id <= 0 {
            continue;
        }
        let Some(feld) = m.court.clone().filter(|c| !c.trim().is_empty()) else {
            continue;
        };
        if tablet.print_log().ist_gedruckt(m.id) {
            continue;
        }
        // Ein Aufschlagrichter allein genügt nicht: Der Zettel gehört
        // dem Schiedsrichter, der ihn führt.
        let (sr, _ar, _warn) = tablet.court_officials(Some(m), snapshot);
        if sr.is_empty() {
            continue;
        }
        // Ab hier ist es unser Auftrag — und nur unserer.
        if tablet.print_log().merken(m.id) {
            auftraege.push(Druckauftrag::feld(m.id, &feld));
        }
    }
    auftraege
}

/// Gerufene, vollständige Spiele, die schon einen Schiedsrichter haben —
/// sie gelten beim Wirksamwerden des Aufruf-Modus als erledigt (ADR 0082).
/// Ohne Schiedsrichter bleiben sie offen und drucken, sobald einer kommt.
fn vormerken_beim_umschalten(snapshot: &BtpSnapshot, tablet: &TabletState) -> Vec<i64> {
    let gerufen: HashSet<i64> = tablet
        .preparation_calls()
        .iter()
        .map(|c| c.match_id)
        .collect();
    snapshot
        .matches
        .iter()
        .filter(|m| m.status == MatchStatus::Scheduled && gerufen.contains(&m.id))
        .filter(|m| !m.team1.is_empty() && !m.team2.is_empty())
        .filter(|m| tablet.wartende_official_ids(m).0 > 0)
        .map(|m| m.id)
        .collect()
}

/// Modus „schon beim Aufruf in die Vorbereitung" (Spec
/// `zettel-druck-bei-aufruf`, ADR 0082): je Spiel ein Schritt des
/// Zustandsautomaten in [`PrintLogStore::aufruf_schritt`](crate::tablet::print_log::PrintLogStore::aufruf_schritt).
///
/// Entschieden wird zuerst nach dem **Status** des Spiels, nicht nach dem
/// Aufruf: Der Autodruck läuft vor `apply_preparation_calls`, ein frisch
/// aufs Feld gekommenes Spiel kann hier also noch als gerufen gelten.
fn beanspruche_beim_aufruf(
    snapshot: &BtpSnapshot,
    tablet: &TabletState,
    jetzt_ms: u64,
) -> Vec<Druckauftrag> {
    use crate::tablet::print_log::{AufrufAktion, AufrufLage};
    // Ohne Schiedsrichter-Betrieb gibt es keinen SR — und damit auch keine
    // „ungültig"-Warnungen für schon gedruckte Zettel.
    if !tablet.officials_store().enabled() {
        return Vec::new();
    }
    let gerufen: HashSet<i64> = tablet
        .preparation_calls()
        .iter()
        .map(|c| c.match_id)
        .collect();
    let mut auftraege = Vec::new();
    for m in snapshot.matches.iter().filter(|m| m.id > 0) {
        let nr = m.match_num.unwrap_or(m.id);
        let lage = match m.status {
            MatchStatus::Scheduled => AufrufLage::Wartend {
                gerufen: gerufen.contains(&m.id),
                voll: !m.team1.is_empty() && !m.team2.is_empty(),
                sr: tablet.wartende_official_ids(m).0,
            },
            MatchStatus::OnCourt => {
                if m.court.as_deref().is_none_or(|c| c.trim().is_empty()) {
                    continue;
                }
                let sr = tablet.court_official_ids(Some(m)).0.max(0);
                let geschrieben = tablet
                    .officials_store()
                    .fuer_schreiben(m.id, m.official1_id, m.official2_id)
                    .sr
                    .filter(|v| *v > 0)
                    .unwrap_or(0);
                AufrufLage::AmFeld {
                    sr,
                    bestaetigt: sr == geschrieben,
                }
            }
            _ => continue,
        };
        match tablet.print_log().aufruf_schritt(m.id, lage, jetzt_ms) {
            AufrufAktion::Nichts => {}
            AufrufAktion::Ungueltig => crate::tablet::state::melde_druckwarnung(
                &tablet.print_warning_slot(),
                ungueltig_text(nr),
            ),
            AufrufAktion::DruckVorab { vorher } => auftraege.push(Druckauftrag {
                match_id: m.id,
                bezug: Bezug::Spiel(nr),
                vorher: Some(vorher),
            }),
            AufrufAktion::DruckFeld { vorher } => auftraege.push(Druckauftrag {
                match_id: m.id,
                bezug: Bezug::Feld(m.court.clone().unwrap_or_default()),
                vorher: Some(vorher),
            }),
        }
    }
    auftraege
}

impl SyncEngine {
    /// Engine ohne Postfach: Der Zyklus läuft, liefert aber nichts an badhub
    /// ab (Slave, Tests).
    pub fn new() -> Self {
        Self {
            last_topology: None,
            tp_kern: None,
            tp_ereignis: None,
            perf_log: crate::tablet::perf::PerfLog::neu(),
            oncourt_prev: HashMap::new(),
            officials_oncourt_prev: None,
            officials_written: HashMap::new(),
            court_free_since: HashMap::new(),
            pending_auto: HashMap::new(),
            last_btp_retry_flush: None,
            seen_matches: false,
            suspect_empty_polls: 0,
            highlight_written: HashSet::new(),
            btp_retry_start: 0,
            mp_prognose_ms: 0,
            postfach: None,
        }
    }

    /// Engine, die ihren Stand je Zyklus im Postfach des badhub-Senders
    /// ablegt (Spec `badhub-push-entkoppeln`, PR 2a).
    pub fn mit_postfach(postfach: crate::badhub::sender::Griff) -> Self {
        Self {
            postfach: Some(postfach),
            ..Self::new()
        }
    }

    /// Holt das im letzten Zyklus erkannte Ereignis ab (einmalig) — der
    /// Sync-Loop reicht es an den Takt-Zustand weiter (ADR 0062).
    pub fn tp_ereignis_nehmen(&mut self) -> Option<&'static str> {
        self.tp_ereignis.take()
    }

    /// Prognose „Feld frei" für die Meetingpoint-Seite frisch rechnen —
    /// höchstens alle [`MP_PROGNOSE_TAKT_MS`]. Eigener Takt statt des
    /// `sched`-Versands: Der läuft nur mit Liveticker, der Meetingpoint
    /// braucht die Zahl auch ohne. Derselbe volle Zustandsbau wie dort,
    /// damit Meetingpoint, TL-Liste und badhub nie verschiedene Zeiten
    /// nennen. Meetingpoint oder Prognose aus: Stand leeren, nichts rechnen.
    fn mp_prognose_auffrischen(&mut self, config: &AppConfig, tablet: &TabletState, jetzt_ms: u64) {
        if !config.meetingpoint.enabled || !config.prediction.enabled {
            if self.mp_prognose_ms != 0 {
                tablet.set_mp_prognose(0, Default::default());
                self.mp_prognose_ms = 0;
            }
            return;
        }
        if self.mp_prognose_ms != 0
            && jetzt_ms.saturating_sub(self.mp_prognose_ms) < MP_PROGNOSE_TAKT_MS
        {
            return;
        }
        let werte = crate::tablet::tl::prognose_mit_unsicherheit(tablet, config, jetzt_ms);
        tablet.set_mp_prognose(jetzt_ms, werte);
        self.mp_prognose_ms = jetzt_ms;
    }

    /// Highlight-Reconciliation (P1): macht „in Vorbereitung"-Aufrufe in BTP
    /// sichtbar. Vergleicht die Menge aktuell gerufener, noch ruf-barer Spiele
    /// (Scheduled, Paarung steht) mit dem zuletzt geschriebenen Stand und
    /// schreibt NUR den Diff — `Highlight:1` für neu gerufene, `Highlight:0`
    /// für nicht mehr gerufene (zurückgenommen / aufs Feld gerufen / beendet).
    /// Läuft im Master-Zyklus, wenn BTP nachweislich erreichbar ist; kein
    /// Schreiben, solange sich nichts geändert hat. Fehler sind nicht fatal —
    /// der Stand wird dann NICHT übernommen, sodass der nächste Zyklus es
    /// erneut versucht.
    async fn reconcile_highlights(
        &mut self,
        config: &AppConfig,
        tablet: &TabletState,
        snapshot: &BtpSnapshot,
    ) {
        // „BTP nur lesen“: keine Aufrufmarke — sonst scheiterte der Diff jeden
        // Takt erneut an der Weiche und schriebe eine Warnung. Bewusst nicht
        // `schreiben_moeglich`: badhub ohne Lease führt den Merker lokal weiter.
        if crate::quelle::btp_nur_lesen(config) {
            return;
        }
        // Gewünschter Stand: gerufene Matches, die im Snapshot noch ruf-bar
        // sind — und keine Handfarbe tragen (ADR 0056).
        let desired = highlight_desired(
            &tablet.preparation_calls(),
            &self.highlight_written,
            &tablet.highlight_by_hand(),
            snapshot,
        );
        if desired == self.highlight_written {
            return; // nichts zu tun – kein BTP-Write
        }
        // Diff → HighlightEntry (Identität aus dem Snapshot).
        let entries = highlight_entries(&desired, &self.highlight_written, snapshot);
        if entries.is_empty() {
            // Alle Diffs betrafen Matches, die nicht mehr im Snapshot stehen
            // (z. B. gelöscht) oder eine Handfarbe tragen, die bleiben soll —
            // Stand trotzdem übernehmen, um erneute Versuche zu vermeiden.
            self.highlight_written = desired;
            return;
        }
        match crate::tablet::server::write_highlight_to_btp(config, &entries).await {
            Ok(_) => {
                tracing::info!(
                    "BTP-Highlight aktualisiert: {} Änderung(en) ({} gerufen)",
                    entries.len(),
                    desired.len()
                );
                self.highlight_written = desired;
            }
            // Nicht übernehmen → nächster Zyklus versucht es erneut.
            Err(e) => tracing::warn!("BTP-Highlight-Update fehlgeschlagen: {e}"),
        }
    }

    /// Schiedsrichter-Zuweisungen nach BTP zurückschreiben (ADR 0021).
    ///
    /// Muster [`reconcile_highlights`]: nur der Unterschied geht raus, der
    /// Stand wird **nur bei `Ok`** übernommen — ein fehlgeschlagener Write
    /// wird im nächsten Zyklus wiederholt. BTP übernimmt asynchron (≤ 1 s,
    /// Messung 13.08.2026), deshalb der Merker: Ohne ihn schriebe jeder
    /// Zyklus dasselbe erneut, bis der Snapshot nachzieht.
    async fn reconcile_officials(
        &mut self,
        config: &AppConfig,
        tablet: &TabletState,
        snapshot: &BtpSnapshot,
    ) {
        // Erst loslassen, was BTP inzwischen zeigt (R2) — sonst schriebe der
        // Diff unten eine spätere Änderung IN BTP wieder zurück.
        officials_loslassen(tablet, snapshot);
        geschrieben_aufraeumen(&mut self.officials_written, snapshot);
        // Bei badhub ohne Lease kein Schreibversuch (und keine Warnung je
        // Takt); bei BTP immer `true`.
        if !crate::quelle::schreiben_moeglich(config) {
            return;
        }
        let entries = officials_entries(tablet, snapshot, &self.officials_written, now_ms());
        if entries.is_empty() {
            return;
        }
        match crate::tablet::server::write_officials_to_btp(config, &entries, snapshot, tablet)
            .await
        {
            // `gesendet` trägt die CourtID aus dem frisch gelesenen Stand und
            // nur die Spiele, die BTP noch kennt — gemerkt wird nur, was
            // wirklich rausging.
            Ok(gesendet) if gesendet.is_empty() => {}
            Ok(gesendet) => {
                let entries = gesendet;
                tracing::info!(
                    "BTP-Schiedsrichter aktualisiert: {} Änderung(en): {}",
                    entries.len(),
                    entries
                        .iter()
                        .map(|e| format!(
                            "Spiel {} (Feld {})→{:?}",
                            e.match_id, e.court_id, e.officials
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                for e in &entries {
                    if let Some(officials) = e.officials {
                        self.officials_written.insert(e.match_id, officials);
                    }
                }
            }
            // Nicht übernehmen → nächster Zyklus versucht es erneut.
            Err(e) => tracing::warn!("BTP-Schiedsrichter-Update fehlgeschlagen: {e}"),
        }
    }

    /// Aufräumen der Auto-Vergabe-Ausnahmeliste (Spec
    /// `feldvergabe-ausnahme`): Eine Ausnahme wird entfernt, sobald das Match
    /// `Finished` ist (deckt auch Walkover/Retired ab, die in BTP ebenfalls
    /// über `Finished` + `Winner` laufen, keine eigene `MatchStatus`-Variante)
    /// oder nicht mehr im Snapshot vorkommt. Kein BTP-Write, rein lokal —
    /// anders als die übrigen `reconcile_*` deshalb nicht `async`.
    /// Welche Spiele brauchen **jetzt** ein Blatt? Entscheidung und
    /// Anspruch in einem Zug — ohne Drucker, ohne Runtime, vollständig
    /// prüfbar.
    ///
    /// Liefert je beanspruchtem Auftrag Spiel und Bezug (Feld oder
    /// Spiel-Nr.). „Beansprucht" heißt: Der Vermerk im Druck-Gedächtnis
    /// steht bereits. Wer hier etwas zurückbekommt, ist allein zuständig —
    /// auch wenn der Druck danach scheitert.
    fn beanspruche_druckauftraege(
        &self,
        config: &AppConfig,
        snapshot: &BtpSnapshot,
        tablet: &TabletState,
        jetzt_ms: u64,
    ) -> Vec<Druckauftrag> {
        // `slave_mode` ist hier ein zweiter Riegel: Der Aufruf steht
        // ohnehin hinter der Slave-Rückkehr in `run_once`. Beides
        // zusammen macht die Zusage „nur der Master druckt" unabhängig
        // davon, wo der Aufruf eines Tages steht.
        if config.slave_mode {
            return Vec::new();
        }
        // Der wirksame Druckzeitpunkt wird auch bei ausgeschaltetem
        // Autodruck abgeglichen: Erst so gilt das Einschalten im
        // Aufruf-Modus als Umschalten (kein Druckstoß, ADR 0082). Ohne
        // Schiedsrichter-Betrieb ist der Aufruf-Modus ebenfalls nicht
        // wirksam — sonst druckte das spätere Einschalten des Betriebs alle
        // schon gerufenen Spiele auf einmal (Review-Befund).
        let wirksam = config
            .print
            .auto_enabled
            .then_some(config.print.trigger)
            .filter(|t| *t != PrintTrigger::Aufruf || tablet.officials_store().enabled());
        tablet
            .print_log()
            .modus_angleichen(wirksam, || vormerken_beim_umschalten(snapshot, tablet));
        match wirksam {
            None => Vec::new(),
            Some(PrintTrigger::Aufruf) => beanspruche_beim_aufruf(snapshot, tablet, jetzt_ms),
            Some(PrintTrigger::Feldvergabe) => beanspruche_bei_feldvergabe(snapshot, tablet),
        }
    }

    /// Erst-Ansage im Kern (Spec `ansage-im-browser`, E2, ADR 0064): Je
    /// neu belegtem Feld ein Ansage-Auftrag `court_assigned`.
    ///
    /// Der Aufrufer steht hinter dem Slave-Rücksprung und **nach**
    /// `track_officials`: Erst dann steht die Besetzung des frisch belegten
    /// Felds fest, und die Ansage nennt Schiedsrichter und Bedienung.
    /// `slave_mode` ist hier ein zweiter Riegel wie beim Autodruck — ein
    /// LAN-Ansage-Slave erkennt neue Spiele selbst (`MatchAnnouncer`).
    ///
    /// Der Stand des Vergleichs lebt im `TabletState`: Diese Engine wird beim
    /// Speichern der Einstellungen neu gebaut.
    fn erst_ansage(config: &AppConfig, snapshot: &BtpSnapshot, tablet: &TabletState) -> usize {
        if config.slave_mode {
            return 0;
        }
        tablet.erst_ansage_pruefen(snapshot, now_ms())
    }

    /// Zettel-Autodruck: Für jedes Spiel, das **auf einem Feld steht und
    /// einen Schiedsrichter hat**, einmal ein Blatt drucken (Spec
    /// `schiedsrichterzettel-autodruck`, E5).
    ///
    /// **Geprüft wird ein Zustand, kein Ereignis.** Der Schiedsrichter darf
    /// nach der Feldvergabe dazukommen — Rotation oder Handzuteilung —, und
    /// der nächste Lauf löst dann aus. Umgekehrt kann die Vergabe der
    /// Zuteilung folgen; beide Reihenfolgen enden beim selben Blatt.
    ///
    /// Drei Riegel halten das im Turnier gutmütig:
    /// - Der Vermerk im [`print_log`](crate::tablet::print_log) steht
    ///   **vor** dem Druckversuch. Ein Feld- oder Schiedsrichterwechsel
    ///   erzeugt deshalb kein zweites Blatt, und ein gescheiterter Druck
    ///   wiederholt sich nicht im Sekundentakt.
    /// - Der Vermerk ist persistent: Ein App-Neustart mitten im Turnier
    ///   druckt nichts nach.
    /// - Gedruckt wird in einer eigenen Aufgabe. **Der Sync-Lauf wartet
    ///   nie auf den Drucker** — ein Spooler, der hängt, darf weder
    ///   Liveticker noch Feldvergabe anhalten.
    fn autodruck(&self, config: &AppConfig, snapshot: &BtpSnapshot, tablet: &TabletState) {
        for auftrag in self.beanspruche_druckauftraege(config, snapshot, tablet, now_ms()) {
            let m_id = auftrag.match_id;
            let bezug = auftrag.bezug_text();
            let logo = crate::tablet::scoresheet::logo_data_uri(&config.tournament_logo);
            let seiten = crate::tablet::scoresheet::seiten_fuer(
                tablet,
                logo.as_deref(),
                crate::tablet::scoresheet::Modus::Vorab,
                &[m_id],
            );
            let Some(seiten) = seiten else {
                // Kein Blatt zu erzeugen — dann war es auch kein
                // Druckversuch, und der Vermerk darf nicht stehen bleiben.
                match auftrag.vorher {
                    Some(vorher) => tablet.print_log().zuruecksetzen(m_id, vorher),
                    None => tablet.print_log().vergessen(m_id),
                }
                continue;
            };
            let drucker = config.print.printer_name.clone();
            let titel = format!("Schiedsrichterzettel {bezug}");
            let warnung = tablet.print_warning_slot();
            tokio::task::spawn_blocking(move || {
                match crate::print::drucke(&seiten, &titel, &drucker) {
                    Ok(()) => tracing::info!("Zettel für {bezug} gedruckt"),
                    Err(e) => crate::tablet::state::melde_druckwarnung(
                        &warnung,
                        format!("Zettel für {bezug}: {e}"),
                    ),
                }
            });
        }
    }

    fn reconcile_auto_assign_exclusions(&self, tablet: &TabletState, snapshot: &BtpSnapshot) {
        let keep: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status != MatchStatus::Finished)
            .map(|m| m.id)
            .collect();
        tablet.retain_auto_assign_exclusions(&keep);
    }

    /// Wunschfelder je Poll aufräumen (Spec `tl-wunschfeld`).
    ///
    /// Zwei Gründe, einen Wunsch zu verwerfen:
    ///
    /// - **Das Spiel ist durch** (beendet oder aus dem Stand verschwunden) —
    ///   wie bei der Ausnahmeliste.
    /// - **Das Spiel steht auf dem Feld.** Der Wunsch hat getan, was er
    ///   sollte. Bliebe er stehen, zöge er das Spiel nach einer
    ///   Ergebniskorrektur — wenn BTP es wieder auf `Scheduled` setzt —
    ///   erneut auf ein Feld, das niemand mehr gemeint hat. Und er hielte
    ///   dieses Feld weiter für sich reserviert.
    /// - **Das Feld gibt es nicht mehr.** Ein Wunsch auf eine CourtID, die
    ///   der Snapshot nicht mehr führt, ließe das Spiel für immer warten —
    ///   und in der Liste stünde nur „wartet", ohne Grund.
    fn reconcile_wish_courts(&self, tablet: &TabletState, snapshot: &BtpSnapshot) {
        let keep: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::Scheduled && m.court_id.is_none())
            .map(|m| m.id)
            .collect();
        tablet.wish_court_store().retain(&keep);

        let felder: HashSet<i64> = snapshot.court_infos.iter().map(|c| c.id).collect();
        let verloren = tablet.wish_court_store().retain_courts(&felder);
        if !verloren.is_empty() {
            tracing::info!(
                "Wunschfeld verworfen für {verloren:?}: das Feld gibt es in diesem \
                 Turnierstand nicht mehr"
            );
        }
    }

    /// Spielzeiten-Messung je Poll abgleichen (Spec `spielzeiten-prognose`,
    /// E4): Alle OnCourt-Matches werden — nur wenn noch kein Stempel steht —
    /// mit ihrer ersten Feldzuweisung gestempelt; Matches, die BTP wieder als
    /// `Scheduled` ohne Feld führt, zählen Richtung bestätigter Abnahme
    /// (Reset nach [`match_times::DEASSIGN_CONFIRM_POLLS`] Polls). Finished
    /// steht in keinem der beiden Sets und setzt den Zähler nur zurück.
    /// Kein BTP-Write, rein lokal; die Reset-Logik selbst ist im Store
    /// getestet.
    fn reconcile_match_times(&self, tablet: &TabletState, snapshot: &BtpSnapshot, now: u64) {
        // Store ans Turnier binden, BEVOR gestempelt wird (Review 2026-08-16,
        // F4): `set_snapshot` läuft erst später im Poll — ohne die Bindung
        // landeten die Stempel des ERSTEN Polls im ungebundenen Store und
        // würden beim Laden verworfen; beim Turnierwechsel stempelte der
        // Wechsel-Poll noch in den alten Stand. Idempotent, `set_snapshot`
        // ruft dasselbe gleich nochmal.
        tablet
            .match_times_store()
            .set_tournament(&tablet.turnier_schluessel(snapshot));
        // Halle je Feld einmal auflösen (ADR 0036), und zwar wirklich
        // linear: `court_location_name` würde das Feld selbst noch einmal
        // in `court_infos` suchen — über alle Felder wäre das quadratisch
        // (Review 18.08.2026). Stattdessen die Hallen einmal indizieren und
        // dann je Feld nur die `location_id` nachschlagen. Alles geborgt,
        // damit die Tupel unten ohne Allokation auskommen.
        let leer = String::new();
        let orte: std::collections::HashMap<i64, &str> = snapshot
            .locations
            .iter()
            .map(|l| (l.id, l.name.as_str()))
            .collect();
        // Ein-Hallen-Turniere führen die Halle nirgends (siehe
        // `is_multi_hall`) — dort bleibt sie überall leer, wie auch
        // `court_location_name` es täte.
        let hallen: std::collections::HashMap<i64, &str> = if snapshot.is_multi_hall() {
            snapshot
                .court_infos
                .iter()
                .map(|c| {
                    let name = c
                        .location_id
                        .and_then(|id| orte.get(&id).copied())
                        .unwrap_or("");
                    (c.id, name)
                })
                .collect()
        } else {
            std::collections::HashMap::new()
        };
        let assigned: Vec<(i64, &str, &str, &str)> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt && m.court_id.is_some())
            .map(|m| {
                let halle = m
                    .court_id
                    .and_then(|id| hallen.get(&id).copied())
                    .unwrap_or(leer.as_str());
                (m.id, m.class_label.as_str(), m.discipline.as_str(), halle)
            })
            .collect();
        let deassigned: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::Scheduled && m.court_id.is_none())
            .map(|m| m.id)
            .collect();
        // Ende-Stempel gegen die BTP-Wahrheit halten (Review 2026-08-16,
        // F3): Führt BTP ein Match mit Ende-Stempel weiter als laufend —
        // und liegt sein Ergebnis nicht bloß in der Nachschub-Queue
        // (ADR 0018) —, wurde das Ergebnis in BTP gelöscht; der Stempel
        // muss weg, sonst rechnet das echte Ende mit der falschen Zeit.
        let on_court: HashSet<i64> = assigned.iter().map(|(id, _, _, _)| *id).collect();
        let retry_pending: HashSet<i64> = tablet
            .btp_retries()
            .iter()
            .map(|e| e.update.btp_match_id)
            .collect();
        tablet
            .match_times_store()
            .reconcile_finished_conflicts(&on_court, &retry_pending);
        let fresh = tablet
            .match_times_store()
            .reconcile(&assigned, &deassigned, now);
        // Prognose-Kontrolle (Erfolgsmaß E12): beim echten Aufruf die
        // zuletzt publizierte Prognose danebenlegen — daraus lässt sich am
        // Testturnier „±10 min bei ≥70 %" ohne Zusatz-Tooling auswerten.
        for id in fresh {
            // `take`: genau eine Log-Zeile je Aufruf, danach ist der
            // Eintrag verbraucht (F6).
            if let Some(predicted) = tablet.take_predicted_start(id) {
                let diff_min = (now as i64 - predicted as i64) / 60_000;
                tracing::info!(
                    "Prognose-Kontrolle: Match {id} aufs Feld — prognostiziert war \
                     {predicted}, tatsächlich {now} ({diff_min:+} min)"
                );
            }
        }
        // Prognosen von Spielen vergessen, die es nicht mehr aufs Feld
        // schaffen (beendet, kampflos, verschwunden) — sonst wüchse das
        // Gedächtnis übers Turnier. Bewusst großzügig (alles außer
        // Finished bleibt): ein Scheduled-Match mit frisch geschriebenem
        // Feld ist einen Poll lang weder wartend noch OnCourt.
        let keep: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status != MatchStatus::Finished)
            .map(|m| m.id)
            .collect();
        tablet.retain_predicted_starts(&keep);
    }

    /// Aufräumen der manuellen Spielreihenfolge (Spec
    /// `spielliste-manuelle-reihenfolge`, ADR 0026): Ein Match bleibt in
    /// der Reihenfolge, solange es spielbereit und noch nicht zugewiesen
    /// ist. Wird es zugewiesen/beendet oder verschwindet es aus dem
    /// Snapshot, steht es nicht mehr im `keep`-Set und fällt heraus.
    ///
    /// Ein **Hallenwechsel** räumt seit ADR 0026 nichts mehr auf — die
    /// Reihenfolge ist global, ein Wechsel der Halle ändert an der Abfolge
    /// nichts. Deshalb braucht diese Stelle weder Konfiguration noch
    /// Hallen-Auflösung. Kein BTP-Write, rein lokal.
    /// Automatische Hallen-Vorverteilung je Poll (Spec
    /// `hallen-vorverteilung`, ADR 0029/0030). Läuft nur auf dem Master
    /// (Aufrufer steht im `!slave_mode`-Block, unmittelbar vor der
    /// Auto-Vergabe — so sieht die Vergabe die frischen Hallen im selben
    /// Poll).
    ///
    /// **Aufräumen läuft immer** (auch bei Schalter aus): verschwundene/
    /// vergebene/beendete Spiele (retain), gerufene (E3-Netz — die
    /// Aufruf-Pfade räumen zusätzlich sofort) und Zuordnungen auf Hallen
    /// ohne entsperrte Felder (E12, im selben Lauf neu verteilt).
    /// **Verteilt wird nur**, wenn der Schalter an ist, das Turnier mehrere
    /// Hallen hat und keine aktive Halle gesetzt ist (E2 — die beiden Modi
    /// schließen sich aus).
    fn reconcile_auto_halls(
        &self,
        config: &AppConfig,
        snapshot: &BtpSnapshot,
        tablet: &TabletState,
    ) {
        let store = tablet.auto_hall_store();
        store.set_tournament(&tablet.turnier_schluessel(snapshot));

        let calls = tablet.preparation_calls();
        let called: HashSet<i64> = calls.iter().map(|c| c.match_id).collect();
        // Behalten wird nach STATUS, nicht nach Teams (Review 2026-08-16):
        // Eine Ergebnis-Korrektur kann BTP einen Abruf lang leere
        // Teamlisten liefern lassen — der Eintrag darf davon nicht
        // wegfliegen und beim Neu-Verteilen die Halle wechseln (B2). Die
        // Team-Bedingung gilt weiter fürs FENSTER (unten), nur nicht fürs
        // Räumen.
        let keep: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::Scheduled)
            .filter(|m| !called.contains(&m.id))
            .map(|m| m.id)
            .collect();
        store.retain(&keep);

        let manual_halls = tablet.manual_halls();
        // Von einer HÖHERRANGIGEN Quelle überschattete Auto-Einträge räumen
        // (Review 2026-08-16): Entsteht nach der Vorverteilung eine
        // Disziplin-Regel oder ein BTP-Ort, löst die Kaskade nicht mehr
        // Auto auf — der stehen gebliebene Eintrag zeigte im
        // Liveticker-Stempel (der Regel/BTP bewusst nicht kennt) eine
        // andere Halle als TL-Web und Vergabe. Aufruf/Hand räumen zwar
        // schon an der Aktions-Stelle — die Kaskaden-Prüfung hier deckt
        // alle Quellen in einem Netz ab.
        for (id, _) in store.halls() {
            let Some(m) = snapshot.matches.iter().find(|m| m.id == id) else {
                continue;
            };
            let call = calls.iter().find(|c| c.match_id == id);
            let called_hall = call.and_then(|c| c.location_id).and_then(|lid| {
                snapshot
                    .locations
                    .iter()
                    .find(|l| l.id == lid)
                    .map(|l| l.name.as_str())
            });
            let (hall, _) = crate::tablet::assign::hall_for_match(
                config,
                snapshot,
                m,
                manual_halls.get(&id).map(String::as_str),
                called_hall,
                None, // bewusst OHNE Auto: löst hier trotzdem etwas auf ⇒ überschattet
            );
            if !hall.is_empty() {
                store.remove(id);
            }
        }

        // Entsperrte Felder je Halle, in BTP-Locations-Reihenfolge
        // (deterministischer Gleichstands-Brecher der Verteilung). Felder
        // ohne `location_id` zählen in kein Verhältnis.
        let locked: HashSet<i64> = tablet.locked_courts().into_iter().collect();
        let felder_je_halle: Vec<(String, usize)> = snapshot
            .locations
            .iter()
            .filter(|l| !l.name.trim().is_empty())
            .map(|l| {
                let felder = snapshot
                    .court_infos
                    .iter()
                    .filter(|c| c.location_id == Some(l.id) && !locked.contains(&c.id))
                    .count();
                (l.name.trim().to_string(), felder)
            })
            .collect();
        // E12 räumt nur Zuordnungen auf Hallen, die es nicht mehr GIBT
        // (kein einziges Feld) — eine vorübergehend komplett GESPERRTE
        // Halle behält ihren Bestand (E11/B2, Review 2026-08-16) und
        // bekommt lediglich nichts Neues (ihre Quote ist 0).
        let existierend: HashSet<String> = snapshot
            .locations
            .iter()
            .filter(|l| !l.name.trim().is_empty())
            .filter(|l| {
                snapshot
                    .court_infos
                    .iter()
                    .any(|c| c.location_id == Some(l.id))
            })
            .map(|l| l.name.trim().to_string())
            .collect();
        store.remove_where_hall_not_in(&existierend);

        if !config.hall_prefill.enabled || !snapshot.is_multi_hall() {
            return;
        }
        let active = config.auto_assign.active_hall.trim();
        if !active.is_empty()
            && snapshot
                .locations
                .iter()
                .any(|l| l.name.trim().eq_ignore_ascii_case(active))
        {
            // E2: Tages-Halle gesetzt → Modi schließen sich aus. Der
            // BESTAND wird dabei geräumt (Review 2026-08-16): Die Vergabe
            // bedient nur noch die aktive Halle — ein stehen gebliebenes
            // Auto-Versprechen auf eine andere Halle bände das Spiel an
            // Felder, die nie vergeben werden (stilles Verhungern). Der
            // Host-Guard verhindert nur das EINSCHALTEN bei aktiver Halle;
            // die aktive Halle kann auch NACHTRÄGLICH aus dem Setup kommen.
            store.clear_all();
            return;
        }

        // Fenster: die vordersten x der globalen Warteliste — dieselbe
        // Sortierung wie überall (`resolve_and_sort_key`), gerufene stehen
        // vorn und zählen auf die Quote (E8).
        let auto_halls = store.halls();
        let mut ordered: Vec<(
            crate::tablet::assign::ManualOrderSortKey,
            i64,
            Option<String>,
        )> = snapshot
            .matches
            .iter()
            .filter(|m| {
                m.status == MatchStatus::Scheduled && !m.team1.is_empty() && !m.team2.is_empty()
            })
            .map(|m| {
                let call = calls.iter().find(|c| c.match_id == m.id);
                let called_hall = call.and_then(|c| c.location_id).and_then(|lid| {
                    snapshot
                        .locations
                        .iter()
                        .find(|l| l.id == lid)
                        .map(|l| l.name.as_str())
                });
                let (hall, _, key) = crate::tablet::assign::resolve_and_sort_key(
                    config,
                    snapshot,
                    m,
                    manual_halls.get(&m.id).map(String::as_str),
                    called_hall,
                    auto_halls.get(&m.id).map(String::as_str),
                    calls.iter().position(|c| c.match_id == m.id),
                    tablet.queue_order_store(),
                );
                (key, m.id, (!hall.is_empty()).then_some(hall))
            })
            .collect();
        ordered.sort_by_key(|(key, _, _)| *key);

        let x = crate::tablet::hall_assign::effective_window(
            config.hall_prefill.window,
            snapshot.court_infos.len(),
        );
        let window: Vec<crate::tablet::hall_assign::PrefillSlot> = ordered
            .into_iter()
            .take(x)
            .map(|(_, id, hall)| crate::tablet::hall_assign::PrefillSlot {
                match_id: id,
                hall,
                called: called.contains(&id),
            })
            .collect();
        let neu = crate::tablet::hall_assign::distribute(&window, &felder_je_halle);
        if !neu.is_empty() {
            tracing::info!(
                "Hallen-Vorverteilung: {} Spiel(e) neu zugeteilt ({})",
                neu.len(),
                neu.iter()
                    .map(|(id, h)| format!("{id}→{h}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        store.insert_many(&neu);
    }

    fn reconcile_queue_order(&self, tablet: &TabletState, snapshot: &BtpSnapshot) {
        // Auch Spiele mit noch offener Paarung bleiben im Präfix (Spec
        // `tl-offene-paarungen`, ADR 0053). Ohne das würfe dieser Aufräumer
        // im nächsten Takt — also Sekunden später — jeden gerade gesetzten
        // Rang wieder weg, und das Umsortieren nähme sich vor den Augen der
        // Turnierleitung selbst zurück. Der Lebenszyklus bleibt sonst
        // unverändert: Wer aufs Feld geht oder beendet wird, fällt heraus.
        // Gerufene fallen ebenfalls heraus (ADR 0077): Unter ihnen zählt nur
        // der Aufruf-Rang. Der Aufruf nimmt sie schon selbst heraus; das hier
        // ist das Netz für Altbestände (nach der einmaligen Ordnung).
        let gerufen: HashSet<i64> = tablet
            .preparation_calls()
            .iter()
            .map(|c| c.match_id)
            .collect();
        let keep: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::Scheduled && !gerufen.contains(&m.id))
            .map(|m| m.id)
            .collect();
        tablet.queue_order_store().retain(&keep);
    }

    /// Nachschub-Queue flushen (A5): fehlgeschlagene Ergebnis-Writes
    /// erneut nach BTP schreiben. Läuft nur im Master-Modus, frühestens
    /// alle [`BTP_RETRY_FLUSH_EVERY`], und nur wenn der aktuelle Poll BTP
    /// erreicht hat (der Snapshot dieses Zyklus liegt vor) — das ist
    /// Tilos needsync-Prinzip, nur periodisch statt nur beim Reconnect.
    async fn flush_btp_retries(
        &mut self,
        config: &AppConfig,
        tablet: &TabletState,
        snapshot: &BtpSnapshot,
    ) {
        // „BTP nur lesen“: kein Nachschub, die Einträge bleiben liegen.
        if crate::quelle::btp_nur_lesen(config) {
            return;
        }
        let entries = tablet.btp_retries();
        if entries.is_empty() {
            return;
        }
        // Bestätigt leerer Snapshot (Turnier in BTP geschlossen/entladen):
        // ein Nachschub in ein nicht (mehr) geladenes Turnier ergibt keinen
        // Sinn — Einträge bleiben liegen, bis wieder Matches da sind oder
        // die Höchst-Lebensdauer greift.
        if snapshot.matches.is_empty() {
            return;
        }
        if self
            .last_btp_retry_flush
            .is_some_and(|t| t.elapsed() < BTP_RETRY_FLUSH_EVERY)
        {
            return;
        }
        let now = now_ms();
        let mut still_failing = 0usize;
        let begonnen = Instant::now();
        let gesamt = entries.len();
        // Rotierender Einstieg (Review-Fund 18.08.2026): Das Zeitfenster
        // unten schneidet den Durchlauf ab — bei stabiler Reihenfolge
        // immer an derselben Stelle. Ein zäher Eintrag am Anfang ließe
        // die hinteren dann nie an die Reihe kommen, und ihre
        // Verfalls-Regeln (`prepare_btp_retry`) würden nie geprüft.
        // Deshalb beginnt jeder Durchlauf eine Position weiter.
        let mut entries = entries;
        if gesamt > 1 {
            entries.rotate_left(self.btp_retry_start % gesamt);
            self.btp_retry_start = self.btp_retry_start.wrapping_add(1);
        }
        for (erledigt, entry) in entries.into_iter().enumerate() {
            // Zeit-Deckel (siehe `BTP_RETRY_FLUSH_BUDGET`): Der Rest des
            // Zyklus — Liveticker, Auto-Vergabe, TL-Zustand — darf nicht
            // hinter einer langen Warteschlange verhungern. Die übrigen
            // Einträge bleiben stehen und sind beim nächsten Flush dran.
            if begonnen.elapsed() >= BTP_RETRY_FLUSH_BUDGET {
                tracing::info!(
                    "Nachschub-Durchlauf nach {erledigt}/{gesamt} Einträgen abgebrochen \
                     (Zeitdeckel {} s) — Rest folgt beim nächsten Versuch",
                    BTP_RETRY_FLUSH_BUDGET.as_secs()
                );
                break;
            }
            let match_id = entry.update.btp_match_id;
            // Direkt vor dem Write erneut prüfen: Hat ein zwischenzeitlich
            // erfolgreicher Direkt-Write (Tablet-Retry) den Eintrag schon
            // geräumt, entfällt der Nachschub.
            if !tablet.btp_retry_pending(match_id) {
                continue;
            }
            match prepare_btp_retry(&entry, snapshot, now, tablet) {
                RetryAction::Drop(reason) => {
                    tablet.clear_btp_retry(match_id);
                    tracing::warn!("Nachschub für Match {match_id} verworfen: {reason}");
                }
                RetryAction::Write(update) => {
                    let write_started = now_ms();
                    match crate::tablet::server::write_result_to_btp(config, &update).await {
                        Ok(()) => {
                            tablet.clear_btp_retry(match_id);
                            tracing::info!("Nachschub OK: Match {match_id} nach BTP geschrieben");
                            // Race-Selbstheilung: Ist WÄHREND unseres Writes
                            // eine Korrektur direkt durchgegangen, hat unser
                            // (älterer) Stand sie gerade überschrieben —
                            // die neuere Korrektur sofort erneut schreiben.
                            if let Some(newer) =
                                tablet.direct_btp_write_since(match_id, write_started)
                            {
                                tracing::warn!(
                                    "Nachschub für Match {match_id} hat eine \
                                     zwischenzeitliche Korrektur überholt — schreibe \
                                     die Korrektur erneut"
                                );
                                if let Err(e) =
                                    crate::tablet::server::write_result_to_btp(config, &newer).await
                                {
                                    // Korrektur erneut einreihen — der nächste
                                    // Flush versucht es wieder.
                                    tablet.queue_btp_retry(newer, now);
                                    tracing::warn!(
                                        "Korrektur-Rewrite für Match {match_id} \
                                         fehlgeschlagen ({e}) — wieder eingereiht"
                                    );
                                }
                            }
                        }
                        Err(_) => {
                            // Eintrag bleibt — nächster Versuch in ≥30 s.
                            // Sammel-Log statt einer Zeile je Match (Queue
                            // kann viele Einträge halten).
                            still_failing += 1;
                        }
                    }
                }
            }
        }
        // Erst JETZT stempeln, nicht beim Betreten (Review-Fund
        // 18.08.2026): Der Durchlauf selbst kann mit Startfenster und
        // auslaufendem Write über eine Minute dauern. Stempelte er zu
        // Beginn, wäre der Mindestabstand längst abgelaufen, sobald er
        // fertig ist — der nächste Zyklus liefe sofort wieder hinein, und
        // genau das Aushungern von Liveticker und Auto-Vergabe, das das
        // Fenster verhindern soll, käme durch die Hintertür zurück.
        self.last_btp_retry_flush = Some(Instant::now());
        if still_failing > 0 {
            tracing::info!("Nachschub-Queue: {still_failing} Eintrag/Einträge weiter erfolglos");
        }
    }

    /// Leer-Snapshot-Guard (Turnier-Befund 19.07.2026): BTP lieferte
    /// vereinzelt einen Abruf lang einen leeren Turnier-Stand — ungefiltert
    /// gab das alle Felder frei (samt Auto-Neuvergabe Sekunden später) und
    /// leerte den Liveticker. Ein leerer Snapshot direkt nach gefüllten
    /// Daten wird deshalb verworfen und erst übernommen, wenn BTP ihn im
    /// Folge-Poll bestätigt (echte Leerung, z. B. Turnier in BTP
    /// geschlossen). R2 bleibt gewahrt: BTP ist die Wahrheit — nur eben
    /// erst, wenn es zweimal dasselbe sagt.
    ///
    /// Bewusste Grenzen: (a) Nach einem App-Neustart ist `seen_matches`
    /// leer — trifft der Aussetzer exakt den allerersten Poll, greift der
    /// Guard nicht (Neustart mitten im Turnier + Aussetzer im selben
    /// Moment: akzeptiertes Restrisiko). (b) `BtpError`-Zyklen dazwischen
    /// setzen den Zähler NICHT zurück — zwei leere Abrufe, getrennt nur
    /// durch technische Fehl-Polls, gelten weiter als Bestätigung.
    ///
    /// Liefert `true`, wenn der Snapshot verdächtig ist und der Zyklus
    /// ohne jede Zustandsänderung abgebrochen werden soll.
    fn empty_snapshot_is_suspect(&mut self, snapshot: &BtpSnapshot) -> bool {
        if !snapshot.matches.is_empty() {
            self.seen_matches = true;
            self.suspect_empty_polls = 0;
            return false;
        }
        // Noch nie Matches gesehen (Start vor Turnier-Aufbau) → leer ist
        // der normale Zustand, nichts zu schützen.
        if !self.seen_matches {
            return false;
        }
        self.suspect_empty_polls += 1;
        if self.suspect_empty_polls >= EMPTY_CONFIRM_POLLS {
            // BTP bleibt dabei → leeren Stand als echt übernehmen. Guard
            // zurücksetzen: leer ist ab jetzt der bekannte Zustand, bis
            // wieder Matches auftauchen.
            tracing::info!(
                "BTP bestätigt den leeren Turnier-Stand ({}. Abruf in Folge) — übernommen",
                self.suspect_empty_polls
            );
            self.seen_matches = false;
            self.suspect_empty_polls = 0;
            return false;
        }
        true
    }

    /// Stempelt beendete Matches: Beim ersten Erkennen eines Siegers wird
    /// der aktuelle Zeitpunkt gemerkt und in jedes beendete Match
    /// zurückgeschrieben (stabil über alle folgenden Zyklen).
    ///
    /// Der Merker liegt im **persistenten** Zeitspeicher, nicht in der
    /// Engine: Jedes Speichern der Einstellungen stoppt und startet die
    /// Übertragung, und eine frische Engine hielte sonst jedes längst
    /// beendete Spiel für soeben beendet — womit schlagartig alle Spieler
    /// wieder in der Mindestpause stünden (Feldtest 22.08.2026). Dasselbe
    /// galt nach jedem App-Neustart.
    ///
    /// Mitgestempelt wird die **beim Ende geltende** Pflichtpause. Nur so
    /// wirkt eine später geänderte Pausenzeit ausschließlich auf Spiele, die
    /// danach enden, statt rückwirkend auf alle.
    fn stamp_finished(
        &mut self,
        snapshot: &mut BtpSnapshot,
        tablet: &TabletState,
        config: &AppConfig,
        now: u64,
    ) {
        // Store ans Turnier binden, BEVOR gestempelt wird — aus demselben
        // Grund wie in `reconcile_match_times`, das im Zyklus erst später
        // kommt. Idempotent.
        let store = tablet.match_times_store();
        store.set_tournament(&tablet.turnier_schluessel(snapshot));
        let pause_ms = crate::tablet::assign::pflichtpause_ms(snapshot, config);
        for m in &mut snapshot.matches {
            if m.status == MatchStatus::Finished {
                let (ende, pause) = store.stamp_finished_seen(m.id, pause_ms, now);
                m.finished_at = Some(ende);
                m.pause_ms = Some(pause);
            }
        }
    }

    /// Stempelt Spiele, die nach ihren Sätzen **entschieden** aussehen, deren
    /// Feld aber weiterhin belegt ist (Spec `tl-warnung-fertiges-spiel`).
    ///
    /// Der Stempel sagt nur „seit wann sieht das so aus" — ob daraus eine
    /// Warnung wird, entscheidet erst die Anzeige anhand der eingestellten
    /// Frist. So bleibt der Zustand stabil (und damit
    /// Fingerabdruck-tauglich), statt im Sekundentakt zwischen wahr und
    /// falsch zu springen.
    ///
    /// **Ausgeschlossen ist der häufigste Fehlalarm:** Ein Ergebnis, das in
    /// der BTP-Nachschub-Queue liegt, ist beim Host angekommen und wird
    /// nachgereicht — das Feld bleibt trotzdem belegt und der Satzstand steht
    /// weiter. Dorthin muss niemand laufen; die Ursache liegt bei BTP.
    fn stempel_entschiedene_spiele(snapshot: &BtpSnapshot, tablet: &TabletState, now: u64) {
        let store = tablet.match_times_store();
        for m in &snapshot.matches {
            if m.status != MatchStatus::OnCourt {
                continue;
            }
            let Some(court_id) = m.court_id else { continue };
            // Ergebnis liegt beim Host und wartet nur auf BTP ⇒ kein Fall
            // für die Turnierleitung.
            if tablet.btp_retry_pending(m.id) {
                store.clear_decided_seen(m.id);
                continue;
            }
            let sets = tablet.monitor_court(court_id).sets;
            if crate::tablet::server::spiel_ist_entschieden(&sets, &m.scoring) {
                store.stamp_decided_seen(m.id, now);
            } else {
                // Nicht (mehr) entschieden — etwa nach einer Korrektur. Beim
                // nächsten Ende läuft die Uhr von vorn.
                store.clear_decided_seen(m.id);
            }
        }
    }

    /// Verfolgt den Zähltafelbediener je Feld: Verlässt das im letzten
    /// Zyklus auf einem Feld OnCourt gewesene Spiel das Feld und ist es
    /// beendet, merkt sich der TabletState den Verlierer als
    /// Zähltafelbediener fürs nächste Spiel auf diesem Feld. BTP behält die
    /// Feld-Zuordnung beendeter Spiele nicht zuverlässig — daher tracken
    /// wir den Übergang selbst über die Zyklen.
    fn track_scorekeepers(
        &mut self,
        snapshot: &BtpSnapshot,
        tablet: &TabletState,
        manage_queue: bool,
    ) {
        let oncourt_now: HashMap<i64, i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt)
            .filter_map(|m| m.court_id.map(|c| (c, m.id)))
            .collect();
        for (&court_id, &prev_match_id) in &self.oncourt_prev {
            // Steht auf dem Feld jetzt ein anderes (oder kein) Spiel?
            if oncourt_now.get(&court_id) == Some(&prev_match_id) {
                continue;
            }
            // Das vorige Spiel hat das Feld verlassen — beendet + mit Sieger?
            if let Some(fm) = snapshot.matches.iter().find(|m| m.id == prev_match_id) {
                if fm.status == MatchStatus::Finished {
                    // A2 / ADR 0017, Regel b: Der Übergang OnCourt→Finished ist
                    // genau das Finalisiert-Signal — das Feld hat sein Match in
                    // BTP fertig (Sieger steht). Merken (mit der Match-ID), damit
                    // der Server dem Tablet, das noch dieselbe matchId trägt,
                    // `finalized:true` schickt und ein nachlaufender Score
                    // verworfen wird. R2 gewahrt: die Wahrheit bleibt BTP.
                    tablet.mark_finalized(court_id, prev_match_id);
                    if let Some(w) = fm.winner {
                        let loser = if w == 1 { &fm.team2 } else { &fm.team1 };
                        let names: Vec<String> = loser.iter().map(|p| p.name.clone()).collect();
                        if !names.is_empty() {
                            tablet.set_scorekeeper(court_id, names.clone());
                            // Zähltafelbediener-Warteschlange (ADR 0007): nur
                            // bei REGULÄR ausgespieltem Ergebnis einreihen —
                            // Walkover/Aufgabe/DQ erzeugen keinen Bediener.
                            if manage_queue && fm.result == MatchResult::Normal {
                                tablet.enqueue_scorekeeper(fm.id, names, court_id, now_ms());
                            }
                        }
                    }
                }
            }
        }
        // A2 / ADR 0017, Regel b: Jedes Feld mit einem Match OnCourt ist per
        // BTP-Definition nicht finalisiert — den Finalisiert-Merker dort
        // BEDINGUNGSLOS räumen. Das deckt sowohl ein neues Match als auch die
        // TL-Ergebniskorrektur ab (finalisiertes Match kehrt mit DERSELBEN
        // matchId auf dasselbe Feld zurück); sonst verwürfe `handle_score` dessen
        // Punkte still bis zum TTL-Ablauf. Die TTL fängt nur Felder ab, die kein
        // neues Match bekommen (Tablet zeigt noch das fertige Spiel).
        for (&court_id, &match_id) in &oncourt_now {
            tablet.clear_finalized(court_id);
            // Dasselbe fürs Nachzügler-Fenster (Spec tablet-stand-robust,
            // Regel D): Liegt das „eben beendete" Spiel laut BTP weiter
            // oder wieder auf dem Feld, ist das Tablet wieder die Wahrheit.
            // Die Karenz gegen den Poll, der das frische Ergebnis noch
            // nicht kennt, sitzt in der Methode.
            tablet.spiel_wieder_auf_dem_feld(court_id, match_id);
        }
        // Zuweisung beim Feld-Aufruf (ADR 0007, Scheibe 2): jedem belegten Feld
        // einen Bediener aus der Warteschlange zuordnen (idempotent je Spiel);
        // Zuweisungen frei gewordener/gewechselter Felder räumen. Ist die
        // Verwaltung aus, alle Zuweisungen löschen — sonst bliebe eine alte
        // Zuweisung in der Anzeige hängen (Review-Befund).
        if manage_queue {
            // Nach CourtID sortiert zuweisen → deterministische, faire
            // FIFO-Verteilung bei mehreren gleichzeitig neu belegten Feldern
            // (HashMap-Iteration wäre zufällig).
            let mut courts: Vec<(i64, i64)> = oncourt_now.iter().map(|(&c, &m)| (c, m)).collect();
            courts.sort_by_key(|&(c, _)| c);
            for (court_id, match_id) in courts {
                tablet.assign_scorekeeper_for_court(court_id, match_id);
            }
            tablet.retain_scorekeeper_assignments(&oncourt_now);
        } else {
            tablet.clear_scorekeeper_assignments();
        }
        self.oncourt_prev = oncourt_now;
    }

    /// Schiedsrichter-Rotation (Spec `schiedsrichter-management` Nr. 4).
    ///
    /// Master-only und bewusst **nur beim Neu-Belegen**: Bestückt wird ein
    /// Feld in dem Zyklus, in dem ein anderes Spiel darauf kommt. Wer eine
    /// Zuweisung von Hand löscht, bekäme sie sonst im nächsten Poll zurück.
    /// Nach Spielende rücken die Officials ans Ende der Reihenfolge — ihre
    /// Zuweisung bleibt am Match stehen (Grundlage der Einsatz-Ableitung).
    /// Die globalen Schalter kommen aus dem Roster-Speicher, nicht aus der
    /// Sync-Konfiguration: Diese wird einmal beim Start gelesen, jene folgt
    /// den Einstellungen sofort.
    fn track_officials(&mut self, snapshot: &BtpSnapshot, tablet: &TabletState) {
        let store = tablet.officials_store();
        let (rotation_sr, rotation_ar) = store.rotation();
        if !store.enabled() {
            // Abschalten mitten im Turnier räumt alles (Spec Nr. 1) — sonst
            // bliebe ein Name in einer Anzeige hängen.
            store.clear_assignments();
            // Nicht bloß leeren, sondern vergessen: Beim Wiedereinschalten
            // sind die dann laufenden Spiele Ausgangslage.
            self.officials_oncourt_prev = None;
            return;
        }
        let oncourt_now: HashMap<i64, i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt)
            .filter_map(|m| m.court_id.map(|c| (c, m.id)))
            .collect();

        // Erster beobachteter Zyklus? Dann ist der vorgefundene Stand die
        // Ausgangslage: Weder rückt jemand ans Ende (wir haben kein Spiel
        // enden sehen), noch wird bestückt (wir haben kein Feld neu belegen
        // sehen). Siehe `officials_oncourt_prev`.
        let ausgangslage = self.officials_oncourt_prev.is_none();
        let prev = self.officials_oncourt_prev.take().unwrap_or_default();
        let modus = store.rotation_mode();

        // Verlassene Felder: War das vorige Spiel beendet, rücken seine
        // Officials ans Ende der Reihenfolge — nach CourtID sortiert, damit
        // bei mehreren gleichzeitig verlassenen Feldern dieselbe
        // Deterministik gilt wie bei der Zuteilung unten (sonst entschiede
        // die zufällige HashMap-Iterationsreihenfolge, wer zuerst ans Ende
        // rückt).
        let mut verlassen: Vec<(i64, i64)> = prev.iter().map(|(&c, &m)| (c, m)).collect();
        verlassen.sort_by_key(|&(c, _)| c);
        for (court_id, prev_match_id) in verlassen {
            if oncourt_now.get(&court_id) == Some(&prev_match_id) {
                continue;
            }
            let Some(fm) = snapshot.matches.iter().find(|m| m.id == prev_match_id) else {
                continue;
            };
            if fm.status != MatchStatus::Finished {
                continue;
            }
            let wirksam = store.effective(fm.id, fm.official1_id, fm.official2_id);
            let fertig: Vec<i64> = wirksam.sr.into_iter().chain(wirksam.ar).collect();
            if fertig.is_empty() {
                tracing::info!(
                    "Feld {court_id}: Spiel {} beendet, aber keine Schiedsrichter-Besetzung \
                     bekannt (weder BTP noch lokal) — nichts rückt ans Ende",
                    fm.id
                );
            } else {
                tracing::info!(
                    "Feld {court_id}: Spiel {} beendet — {:?} rücken ans Ende der Rotation",
                    fm.id,
                    fertig
                );
            }
            store.nach_spielende(wirksam.sr, wirksam.ar, modus);
        }

        // Vorrolle je Official (nur Modus C, ADR 0079): einmal je Takt aus
        // den beendeten Spielen — nach dem Ende-Rücken, damit das gerade
        // beendete Spiel schon zählt; Besetzungen dieses Takts ändern sie
        // nicht.
        let vorrolle = if modus == crate::config::RotationMode::Rollenwechsel {
            let fertige: Vec<crate::tablet::officials::FinishedMatch> = snapshot
                .matches
                .iter()
                .filter(|m| m.status == MatchStatus::Finished)
                .map(crate::tablet::officials::FinishedMatch::aus_btp)
                .collect();
            store.vorrollen(&fertige)
        } else {
            HashMap::new()
        };

        // Wer ist gebunden? Dienst auf einem laufenden Feld UND Reservierung
        // für ein wartendes Spiel (ADR 0078) — aus der einen Quelle
        // `Belegung`, damit niemand zwei Felder gleichzeitig bekommt und
        // niemand eingesetzt wird, der für sein eigenes Spiel feststeht.
        let bekannt: Vec<i64> = snapshot.officials.iter().map(|o| o.id).collect();
        let belegung = crate::tablet::officials::Belegung::aus(
            store,
            snapshot,
            crate::tablet::tl::heutiges_datum(now_ms()),
        );
        // In diesem Lauf zusätzlich Gebundene: frisch Zugewiesene.
        let mut zusaetzlich: HashSet<i64> = HashSet::new();
        // Vergabe-Sperre (ADR 0080): Ein Hand-Aufruf außerhalb des Takts darf
        // nicht dieselbe Person vergeben wie diese Feld-Rotation.
        let _sperre = store.vergabe_sperre();

        // Neu belegte Felder bestücken — nach CourtID sortiert, damit die
        // Verteilung bei mehreren gleichzeitig deterministisch ist.
        let mut courts: Vec<(i64, i64)> = oncourt_now.iter().map(|(&c, &m)| (c, m)).collect();
        courts.sort_by_key(|&(c, _)| c);
        for (court_id, match_id) in courts {
            if ausgangslage {
                continue; // erster Blick aufs Turnier ⇒ nichts nachfüllen
            }
            if prev.get(&court_id) == Some(&match_id) {
                continue; // unverändert belegt ⇒ nichts nachfüllen
            }
            let Some(m) = snapshot.matches.iter().find(|m| m.id == match_id) else {
                continue;
            };
            let schalter = store.court_switches(court_id);
            let players: Vec<crate::btp::model::BtpPlayer> =
                m.team1.iter().chain(m.team2.iter()).cloned().collect();
            let vorher = store.effective(match_id, m.official1_id, m.official2_id);
            // Reservierte überspringen, außer an ihrem eigenen Spiel.
            let mut belegt = belegung.belegt_ausser(match_id);
            belegt.extend(&zusaetzlich);
            store.rotate_court(crate::tablet::officials::RotationInput {
                match_id,
                players: &players,
                btp_sr: m.official1_id,
                btp_ar: m.official2_id,
                bekannt: &bekannt,
                belegt: &belegt,
                sr: rotation_sr && schalter.sr,
                ar: rotation_ar && schalter.ar,
                modus,
                vorrolle: &vorrolle,
                herkunft: crate::tablet::officials::Herkunft::Feld,
            });
            // Frisch Zugewiesene zählen sofort als im Dienst — sonst bekäme
            // das nächste Feld im selben Zyklus dieselbe Person.
            let nachher = store.effective(match_id, m.official1_id, m.official2_id);
            if vorher.sr != nachher.sr {
                zusaetzlich.extend(nachher.sr);
            }
            if vorher.ar != nachher.ar {
                zusaetzlich.extend(nachher.ar);
            }
        }
        self.officials_oncourt_prev = Some(oncourt_now);
    }

    /// Bestimmt die automatischen Feldvergaben dieses Zyklus und pflegt dabei
    /// `court_free_since`. Liefert die nach BTP zu schreibenden (Court-,
    /// Match-)Updates; leer, wenn die Funktion aus ist oder nichts ansteht.
    ///
    /// Regeln (bewusst konservativ – schreibt live nach BTP):
    /// - Nur Felder, die im Snapshot frei (kein Match referenziert sie) und
    ///   nicht gesperrt sind und seit ≥ `wait_minutes` frei stehen.
    /// - Nächstes spielbereites Match (Scheduled, beide Teams bekannt);
    ///   Reihenfolge gerufen-zuerst → Spielnummer → ID (wie die Vorbereitung).
    /// - Mehr-Hallen-Turnier: nur Matches, die für DIESE Halle in die
    ///   Vorbereitung gerufen wurden (kein Risiko, ein Spiel in die falsche
    ///   Halle zu legen). Ein-Hallen: das nächste bereite Match.
    /// - Kein Match doppelt in einem Zyklus.
    fn auto_assign(
        &mut self,
        config: &AppConfig,
        snapshot: &BtpSnapshot,
        tablet: &TabletState,
    ) -> (
        Vec<crate::btp::proto::CourtAssignment>,
        Vec<crate::btp::proto::MatchCourt>,
    ) {
        let now = now_ms();
        // Belegt = irgendein Match referenziert das Feld (OnCourt ODER noch
        // nicht abgeräumtes beendetes Spiel) → solche Felder sind nicht frei.
        // Die Definition liegt in `tablet::assign` und wird mit der manuellen
        // Vergabe geteilt — sonst hielte der eine Pfad ein Feld für frei, das
        // der andere als belegt sieht.
        let busy: HashSet<i64> = crate::tablet::assign::occupied_courts(snapshot);
        // Frei-seit pflegen: belegte vergessen, freie stempeln, unbekannte raus.
        let known: HashSet<i64> = snapshot.court_infos.iter().map(|c| c.id).collect();
        self.court_free_since.retain(|id, _| known.contains(id));
        for court in &snapshot.court_infos {
            if busy.contains(&court.id) {
                self.court_free_since.remove(&court.id);
            } else {
                self.court_free_since.entry(court.id).or_insert(now);
            }
        }

        // Offene (von BTP noch nicht bestätigte) Auto-Zuweisungen abgleichen:
        // belegt sichtbar gewordene Felder bzw. abgelaufene Einträge fallen
        // weg (Letzteres = Write vermutlich fehlgeschlagen → erneut versuchen).
        self.pending_auto.retain(|court_id, (_, ts)| {
            !busy.contains(court_id)
                && now.saturating_sub(*ts) < PENDING_AUTO_TTL.as_millis() as u64
        });

        // Ausgeschaltet in der Konfiguration ODER zur Laufzeit angehalten
        // (Turnierleitungs-Oberfläche). Die Vormerkungen oben werden trotzdem
        // gepflegt, damit ein Wiedereinschalten nicht auf altem Stand
        // aufsetzt.
        // „BTP nur lesen“ wie ausgeschaltet: ohne Write keine Reservierung,
        // keine Vormerkung, keine gelöste Rotation (Spec `btp-nur-lesen`).
        if !config.auto_assign.enabled
            || tablet.auto_assign_paused()
            || crate::quelle::btp_nur_lesen(config)
        {
            tablet.set_mp_idle(false, now);
            return (Vec::new(), Vec::new());
        }
        // Wartezeit robust: NaN/Inf/negativ → 0 (sofort).
        let wm = config.auto_assign.wait_minutes;
        let wait_ms = if wm.is_finite() && wm > 0.0 {
            (wm * 60_000.0) as u64
        } else {
            0
        };
        let locked: HashSet<i64> = tablet.locked_courts().into_iter().collect();
        // Felder/Matches mit offener (unbestätigter) Auto-Zuweisung sperren.
        let mut pending_courts: HashSet<i64> = self.pending_auto.keys().copied().collect();
        let mut pending_matches: HashSet<i64> =
            self.pending_auto.values().map(|(m, _)| *m).collect();
        // Dasselbe gilt für Zuweisungen, die von HAND geschrieben wurden und
        // auf die Bestätigung durch BTP warten (Turnierleitungs-Oberfläche).
        // Ohne das legte die Automatik im selben Takt ein zweites Spiel auf
        // ein Feld, das gerade jemand belegt hat.
        let reserved = tablet.reserved_courts(now);
        for (court_id, match_id) in &reserved {
            pending_courts.insert(*court_id);
            pending_matches.insert(*match_id);
        }
        // Und ihre Spieler gelten als belegt: Sonst ruft die Automatik
        // jemanden auf ein zweites Feld, den die Turnierleitung gerade
        // woanders hingestellt hat — im Schnappschuss steht er ja noch
        // nirgends.
        let reserved_players: HashSet<String> = reserved
            .iter()
            .filter_map(|(_, m)| snapshot.matches.iter().find(|x| x.id == *m))
            .flat_map(|m| m.team1.iter().chain(m.team2.iter()))
            .map(player_key)
            .collect();
        let multi_hall = snapshot.is_multi_hall();
        // Aktive Halle (Tages-Halle) aus der Config → LocationID auflösen.
        // Ist sie gesetzt, vergeben wir NUR auf Felder dieser Halle und brauchen
        // KEINEN manuellen „in Vorbereitung"-Aufruf (Mehr-Hallen-Turnier, an dem
        // Tag wird nur eine Halle bespielt). Unbekannter Name → wie nicht gesetzt.
        // Nur im Mehr-Hallen-Fall relevant: bei Ein-Hallen-Turnieren (auch wenn
        // versehentlich gesetzt) wird die aktive Halle ignoriert — sonst würden
        // Felder ohne `location_id` (häufig bei Ein-Hallen-BTP) alle gefiltert
        // und es würde nichts vergeben.
        let active_loc: Option<i64> = if !multi_hall {
            None
        } else {
            let name = config.auto_assign.active_hall.trim();
            if name.is_empty() {
                None
            } else {
                let found = snapshot
                    .locations
                    .iter()
                    .find(|l| l.name.trim().eq_ignore_ascii_case(name))
                    .map(|l| l.id);
                if found.is_none() {
                    tracing::warn!(
                        "Aktive Halle '{name}' nicht gefunden – Auto-Vergabe fällt auf \
                         Aufruf-Pflicht zurück. Verfügbar: {:?}",
                        snapshot
                            .locations
                            .iter()
                            .map(|l| &l.name)
                            .collect::<Vec<_>>()
                    );
                }
                found
            }
        };
        // Aufruf-Pflicht nur im Mehr-Hallen-Fall OHNE gesetzte aktive Halle.
        let require_call = multi_hall && active_loc.is_none();
        // Strikter Meetingpoint-Modus (ADR 0073): zusätzliches Gate, ändert
        // an Aufruf-Pflicht und Hallenbindung nichts.
        let strict = config.meetingpoint.strict();
        let mp_bereit: HashSet<i64> = if strict {
            crate::tablet::meetingpoint::bereite_partien(tablet, snapshot, &config.meetingpoint)
        } else {
            HashSet::new()
        };
        // Schiedsrichter-Bindung (ADR 0078): Dienst und Reservierung aus der
        // einen Quelle. Ohne Schiedsrichter-Betrieb leer ⇒ keine Wartesperre.
        let belegung = crate::tablet::officials::Belegung::aus(
            tablet.officials_store(),
            snapshot,
            crate::tablet::tl::heutiges_datum(now),
        );
        let bekannte_officials: HashSet<i64> = snapshot.officials.iter().map(|o| o.id).collect();
        // Die feststehende Besetzung eines Kandidaten (Sicht „Hand vor BTP",
        // nur echte Dienste von Personen, die BTP kennt).
        let besetzung_von = |m: &crate::btp::model::BtpMatch| -> Vec<i64> {
            if !tablet.officials_store().enabled() {
                return Vec::new();
            }
            let w = tablet
                .officials_store()
                .fuer_schreiben(m.id, m.official1_id, m.official2_id);
            [w.sr, w.ar]
                .into_iter()
                .flatten()
                .filter(|id| *id > 0 && bekannte_officials.contains(id))
                .collect()
        };
        // Wartesperre: Tut der SR oder AR des Spiels gerade auf einem anderen
        // Feld Dienst, wartet das Spiel (AK 14). Pause blockiert nicht. Nur
        // hier, nicht in `PlayerAvailability` — die Hand-Vergabe bleibt frei.
        let sr_im_dienst = |m: &crate::btp::model::BtpMatch| -> bool {
            besetzung_von(m)
                .iter()
                .any(|id| belegung.im_dienst_bei(*id).is_some())
        };
        // Officials, die in diesem Lauf (oder mit einer noch unbestätigten
        // Vergabe) schon an ein Feld gehen — kein zweites Feld mit derselben
        // Person, solange BTP den ersten Ruf noch nicht zurückmeldet.
        let mut used_officials: HashSet<i64> = snapshot
            .matches
            .iter()
            .filter(|m| pending_matches.contains(&m.id))
            .flat_map(&besetzung_von)
            .collect();
        // Feld frei, aber keine spielbereite Partie — für die Warnung.
        let mut feld_ohne_bereite = false;
        let calls = tablet.preparation_calls();
        let call_for = |mid: i64| calls.iter().find(|c| c.match_id == mid);

        // Spielbereite Matches in Vorbereitungs-Reihenfolge.
        let mut ready: Vec<&crate::btp::model::BtpMatch> = snapshot
            .matches
            .iter()
            .filter(|m| {
                m.status == MatchStatus::Scheduled && !m.team1.is_empty() && !m.team2.is_empty()
            })
            .collect();
        // Reihenfolge: manuell „in Vorbereitung" gerufene zuerst (Override),
        // dann der manuelle Präfix je Halle (Spec
        // `spielliste-manuelle-reihenfolge`), sonst den BTP-Zeitplan von
        // oben nach unten (PlannedTime), dann Spielnummer/ID als
        // Tiebreaker. Ohne Ansetzung → ans Ende der Zeitgruppe, danach
        // greift die Spielnummer (Verhalten wie bisher).
        // Die Reihenfolge liegt in `tablet::assign` und wird mit der Anzeige
        // geteilt — zeigte die Liste eine andere als die Automatik benutzt,
        // verlöre die Turnierleitung das Vertrauen in beide.
        let manual_halls = tablet.manual_halls();
        let auto_halls = tablet.auto_hall_store().halls();
        // Halle je Match EINMAL auflösen: Seit ADR 0030 braucht die Vergabe
        // sie als Constraint, nicht nur zum Sortieren — je Feld×Match neu
        // aufzulösen wäre quadratisch.
        let resolved: HashMap<
            i64,
            (
                String,
                crate::tablet::assign::HallSource,
                crate::tablet::assign::ManualOrderSortKey,
            ),
        > = ready
            .iter()
            .map(|m| {
                let call = call_for(m.id);
                // Das Wunschfeld legt die Halle mit fest (Spec
                // `tl-wunschfeld`) — sonst könnte die Hallenbindung dem
                // Wunsch widersprechen und das Spiel wartete auf ein Feld,
                // das es nie bekommen darf.
                let manual_hall = crate::tablet::assign::manual_hall_from_wish(
                    snapshot,
                    tablet.wish_court(m.id),
                    manual_halls.get(&m.id).map(String::as_str),
                );
                let called_hall = call.and_then(|c| c.location_id).and_then(|lid| {
                    snapshot
                        .locations
                        .iter()
                        .find(|l| l.id == lid)
                        .map(|l| l.name.as_str())
                });
                let (hall, source, key) = crate::tablet::assign::resolve_and_sort_key(
                    config,
                    snapshot,
                    m,
                    manual_hall,
                    called_hall,
                    auto_halls.get(&m.id).map(String::as_str),
                    calls.iter().position(|c| c.match_id == m.id),
                    tablet.queue_order_store(),
                );
                (m.id, (hall, source, key))
            })
            .collect();
        ready.sort_by_key(|m| resolved[&m.id].2);

        // ── Spieler-Verfügbarkeit ────────────────────────────────────────
        // Wer gerade spielt und wer noch pausiert, liegt in `tablet::assign`
        // — dieselbe Auskunft, die die Turnierleitungs-Anzeige gibt. Die
        // zyklusinterne Regel „kein Spieler auf zwei gleichzeitig frei
        // werdende Felder" bleibt hier, sie gilt nur innerhalb eines Laufs.
        let availability =
            crate::tablet::assign::PlayerAvailability::from_snapshot(snapshot, config);

        // ── Wunschfelder reservieren (Spec `tl-wunschfeld`) ─────────────
        //
        // Ein Wunschfeld hält sein Feld frei, **sobald das Wunschspiel
        // spielbereit ist** — und keine Sekunde früher. Ohne diese
        // Reservierung wäre das Feature wirkungslos: Wird das Hauptfeld frei,
        // während das Endspiel noch in der Pflichtpause nach dem Halbfinale
        // steckt (die Lage, in der ein Endspiel immer ist), bekäme ein
        // anderes Spiel das Feld — und es wäre für vierzig Minuten weg.
        //
        // „Spielbereit" heißt: Das Spiel könnte jetzt aufs Feld, wenn eines
        // frei wäre — nicht ausgenommen und kein Spieler spielt oder pausiert
        // noch. So kostet die Reservierung nur so lange Feldkapazität, wie
        // sie wirklich gebraucht wird: Ein Endspiel, dessen Spieler noch im
        // Halbfinale stehen, blockiert nichts.
        let reserviert: HashMap<i64, i64> = ready
            .iter()
            .filter_map(|m| {
                let court = tablet.wish_court(m.id)?;
                if tablet.auto_assign_excluded(m.id) {
                    return None;
                }
                if availability.blocked(m, now).is_some() {
                    return None;
                }
                // Strikt: reserviert erst ab Spielbereitschaft (ADR 0073) —
                // sonst hielte ein nicht eingechecktes Wunschspiel sein Feld
                // unbegrenzt leer.
                if strict && !mp_bereit.contains(&m.id) {
                    return None;
                }
                // Der SR des Wunschspiels pfeift noch woanders ⇒ das Feld
                // wird nicht freigehalten (AK 14): Es bekäme das Spiel ja
                // ohnehin erst, wenn er frei ist.
                if sr_im_dienst(m) {
                    return None;
                }
                Some((court, m.id))
            })
            .collect();

        let mut courts = Vec::new();
        let mut match_courts = Vec::new();
        let mut used: HashSet<i64> = HashSet::new();
        // Spieler, die in DIESEM Zyklus schon ein Feld bekommen haben – kein
        // Spieler darf auf zwei gleichzeitig frei werdende Felder kommen.
        let mut used_players: HashSet<String> = HashSet::new();

        for court in &snapshot.court_infos {
            if busy.contains(&court.id)
                || locked.contains(&court.id)
                || pending_courts.contains(&court.id)
            {
                continue;
            }
            // Aktive Halle gesetzt → nur deren Felder bespielen.
            if let Some(loc) = active_loc {
                if court.location_id != Some(loc) {
                    continue;
                }
            }
            // Hallenname dieses Felds (für die Disziplin→Halle-Regeln).
            let court_hall = snapshot.court_location_name(court.id);
            let free_since = self.court_free_since.get(&court.id).copied().unwrap_or(now);
            if now.saturating_sub(free_since) < wait_ms {
                continue;
            }
            let strikt_verhindert = std::cell::Cell::new(false);
            let pick = ready.iter().find(|m| {
                if used.contains(&m.id) || pending_matches.contains(&m.id) {
                    return false;
                }
                // Von der Turnierleitung ausgenommen (Spec
                // `feldvergabe-ausnahme`) — manuelles Zuweisen bleibt davon
                // unberührt, nur die Automatik überspringt es.
                if tablet.auto_assign_excluded(m.id) {
                    return false;
                }
                // Wunschfeld (Spec `tl-wunschfeld`), zwei Richtungen:
                //
                // 1. Dieses Spiel will ein bestimmtes Feld ⇒ es bekommt kein
                //    anderes. Es wartet, statt auf das nächstbeste zu gehen.
                if tablet.wish_court(m.id).is_some_and(|w| w != court.id) {
                    return false;
                }
                // 2. Dieses Feld ist für ein anderes Spiel reserviert ⇒ es
                //    bleibt frei. Ohne diese Richtung hielte der Wunsch das
                //    Feld nicht, und das Feature liefe ins Leere.
                if reserviert.get(&court.id).is_some_and(|&wer| wer != m.id) {
                    return false;
                }
                // Verfügbarkeit: kein Spieler darf gerade spielen oder noch in
                // seiner Pause stecken (geteilte Regel) …
                if availability.blocked(m, now).is_some() {
                    return false;
                }
                // … und keiner darf in DIESEM Zyklus schon ein Feld bekommen
                // haben (rein zykluslokal, deshalb hier) oder gerade von Hand
                // auf ein Feld gestellt worden sein, das BTP noch nicht
                // zurückmeldet.
                if m.team1.iter().chain(m.team2.iter()).any(|p| {
                    let k = player_key(p);
                    used_players.contains(&k) || reserved_players.contains(&k)
                }) {
                    return false;
                }
                // Wartesperre der Schiedsrichter (ADR 0078): Die feststehende
                // Besetzung tut woanders Dienst oder geht in diesem Lauf schon
                // an ein anderes Feld ⇒ das Spiel wartet. Vor dem strikten
                // Meetingpoint-Gate, damit dessen Warnung eindeutig bleibt.
                if sr_im_dienst(m)
                    || besetzung_von(m)
                        .iter()
                        .any(|id| used_officials.contains(id))
                {
                    return false;
                }
                // Disziplin/Klasse→Halle-Regel: Match darf nur in seine erlaubte
                // Halle (manuell wie automatisch). Ohne Regel: keine Einschränkung.
                if !config.hall_allows_match(
                    m.discipline.as_str(),
                    &m.event_name,
                    &m.draw_name,
                    &court_hall,
                ) {
                    return false;
                }
                // Die aufgelöste Halle BINDET (Spec `hallen-vorverteilung`,
                // ADR 0030): Ein Spiel mit Regel-, Hand- oder Auto-Halle
                // bekommt nur Felder SEINER Halle — sonst wäre die dem
                // Spieler gezeigte Halle eine Falschauskunft. Nur im
                // Mehr-Hallen-Betrieb: In Ein-Hallen-Turnieren ist
                // `court_hall` leer, ein gesetzter Name würde sonst JEDE
                // Vergabe blockieren. BTP-Ort und Aufruf binden bewusst
                // nicht hart (der Aufruf wirkt unten wie bisher).
                use crate::tablet::assign::HallSource as Quelle;
                let (hall, source) = resolved
                    .get(&m.id)
                    .map(|(h, s, _)| (h.as_str(), *s))
                    .unwrap_or(("", Quelle::None));
                if multi_hall
                    && !hall.is_empty()
                    && matches!(source, Quelle::Rule | Quelle::Manual | Quelle::Auto)
                    && !court_hall.eq_ignore_ascii_case(hall)
                {
                    return false;
                }
                let vergebbar = if require_call {
                    // Mehr-Hallen ohne aktive Halle: nur für diese Halle
                    // gerufene Matches — ODER ein Spiel, dessen Halle bereits
                    // feststeht und das in genau dieser Halle ein Feld
                    // bekommt (ADR 0030): Das Hallen-Signal tritt an die
                    // Stelle des Aufrufs, denn es sagt dasselbe.
                    //
                    // Gilt für die **Vorverteilung** (Auto) und für die
                    // **Hand-Zuweisung** (Manual). Die Hand war bis v0.9.260
                    // ausgenommen, und das kehrte die Wirkung um: Eine
                    // Hand-Zuweisung räumt die Auto-Zuordnung (richtig — die
                    // Turnierleitung entscheidet), womit die Quelle von `Auto`
                    // auf `Manual` wechselte und der Aufruf-Ersatz wegfiel.
                    // Das Spiel, das eben noch verteilt wurde, war danach für
                    // die Automatik unsichtbar (Turnier-Befund 23.08.2026).
                    // Ausgerechnet der Eingriff, mit dem die TL steuern will,
                    // legte das Spiel still.
                    //
                    // Regel und BTP-Ort bleiben bewusst **draußen**: Sie
                    // gelten pauschal für ganze Disziplinen bzw. kommen aus
                    // den Turnierstammdaten. Sie als Aufruf zu werten würde
                    // die Aufruf-Pflicht für halbe Turniere auf einmal
                    // aufheben — hier geht es um den Eingriff für EIN Spiel.
                    //
                    // Ausnahme auf ausdrücklichen Wunsch: Spielt jede
                    // Disziplin fest in einer Halle, ist die Regel genau
                    // das Signal, das sonst der Aufruf gibt
                    // (`rule_hall_replaces_call`, Turnier Potsdam 01/2027).
                    let regel_zaehlt = config.auto_assign.rule_hall_replaces_call
                        && matches!(source, Quelle::Rule);
                    let halle_statt_aufruf = (matches!(source, Quelle::Auto | Quelle::Manual)
                        || regel_zaehlt)
                        && !hall.is_empty()
                        && court_hall.eq_ignore_ascii_case(hall);
                    halle_statt_aufruf
                        || call_for(m.id)
                            .and_then(|c| c.location_id)
                            .zip(court.location_id)
                            .map(|(a, b)| a == b)
                            .unwrap_or(false)
                } else {
                    // Ein-Hallen oder aktive Halle gesetzt: jedes spielbereite
                    // Match (Reihenfolge regelt die Zeit-Sortierung).
                    true
                };
                if !vergebbar {
                    return false;
                }
                // Strikter Meetingpoint-Modus als LETZTES Gate (ADR 0073):
                // nur spielbereite Partien, im Mehr-Hallen-Betrieb nur in
                // ihrer Aufruf-Halle. Zuletzt geprüft, damit „das Feld blieb
                // wegen des strikten Modus leer" eindeutig ist — nur dann
                // warnt die TL (nicht bei Turnierende oder Pausen).
                if strict {
                    let falsche_halle = multi_hall
                        && call_for(m.id)
                            .and_then(|c| c.location_id)
                            .is_some_and(|loc| court.location_id != Some(loc));
                    if !mp_bereit.contains(&m.id) || falsche_halle {
                        strikt_verhindert.set(true);
                        return false;
                    }
                }
                true
            });
            let Some(m) = pick else {
                feld_ohne_bereite |= strikt_verhindert.get();
                continue;
            };
            used.insert(m.id);
            // Spieler dieses Matches für den Rest des Zyklus als belegt merken.
            for p in m.team1.iter().chain(m.team2.iter()) {
                used_players.insert(player_key(p));
            }
            courts.push(crate::btp::proto::CourtAssignment {
                court_id: court.id,
                match_id: Some(m.id),
            });
            // Rotations-Zuteilung einer Rolle, die dieses Feld nicht will,
            // vorher lösen (ADR 0080) — sie reist dann nicht mit.
            tablet
                .officials_store()
                .rotation_loesen_am_feld(m, court.id);
            // Die Besetzung dieses Felds ist für den Rest des Laufs vergeben.
            used_officials.extend(besetzung_von(m));
            match_courts.push(crate::btp::proto::MatchCourt {
                match_id: m.id,
                draw_id: m.draw_id,
                planning_id: m.planning_id,
                court_id: court.id,
                // Die Besetzung wandert mit ins Zuweisungs-Update
                // (ADR 0021) — ein Request statt zwei. Immer mit: Ein
                // fehlendes Element löscht sie in BTP.
                officials: Some(tablet.officials_fuer_feld_write(m)),
                highlight: None,
                shuttles: m.shuttles,
            });
            // Feld gilt jetzt als belegt – Wartezeit zurücksetzen und die
            // Zuweisung als „unterwegs" merken, damit weder Feld noch Match bis
            // zur BTP-Rückmeldung erneut vergeben werden (keine Doppelvergabe).
            self.court_free_since.remove(&court.id);
            self.pending_auto.insert(court.id, (m.id, now));
            // Dieselbe Vormerkung auch im geteilten Zustand: Sonst wüsste die
            // Turnierleitungs-Oberfläche nichts davon und könnte im selben
            // Zeitfenster ein zweites Spiel auf dasselbe Feld legen. Der
            // Schutz muss in BEIDE Richtungen wirken, sonst ist er keiner.
            tablet.try_reserve_court(court.id, m.id, now);
        }
        tablet.set_mp_idle(strict && feld_ohne_bereite, now);
        (courts, match_courts)
    }

    /// Führt einen vollständigen Poll-Push-Zyklus aus.
    ///
    /// `tablet` bekommt den frischen BTP-Snapshot (Court→Match-Auflösung für
    /// den Tablet-Server); Courts mit aktivem Tablet treiben anschließend
    /// ihren Live-Score selbst – ihr Satzstand überschreibt den BTP-Poll.
    pub async fn run_once(&mut self, config: &AppConfig, tablet: &TabletState) -> SyncOutcome {
        // Perf-Zeile der Anzeige-Strecke (Spec monitor-livestand-push, S0).
        //
        // **Ganz vorn, vor jedem Frühausstieg.** Steht BTP still, laufen die
        // Anzeigen weiter (sie holen ihren Stand vom Tablet-Server) — und
        // genau dann will man die Zahlen sehen. Hinter `fetch_snapshot`
        // gesetzt, würde die Messung ausgerechnet im Störungsfall
        // verstummen. Die Drossel selbst sitzt in `PerfLog` und meldet
        // höchstens alle zehn Sekunden, bei Stille gar nicht.
        if let Some(zeile) = self
            .perf_log
            .faellig(tablet.perf(), crate::tablet::monitor::now_ms())
        {
            tracing::info!("{zeile}");
        }

        // Lesen über die Turnierquelle (Paket L1): bei BTP genau der
        // bisherige `client::fetch_snapshot`-Abruf samt Fehlertext.
        let mut snapshot = match crate::quelle::stand(config).await {
            Ok(snapshot) => snapshot,
            Err(e) if config.quelle != crate::config::QuelleArt::Btp => {
                return SyncOutcome::QuelleFehler(e)
            }
            Err(e) => return SyncOutcome::BtpError(e),
        };

        // Schlüssel der lokalen Stores (Paket L3): bei badhub die Turnier-
        // UUID statt des Namens, bei BTP unverändert der Name (`None`).
        tablet.set_turnier_schluessel(crate::quelle::turnier_schluessel(config));

        // Leer-Snapshot-Guard: verdächtig leere Stände verwerfen, BEVOR
        // irgendetwas davon abgeleitet wird (Feld-Freigaben, Auto-Vergabe,
        // Tablet-Snapshot, Liveticker-Push). MUSS der erste Schritt nach
        // fetch_snapshot bleiben — jeder Schritt davor würde bei einem
        // Aussetzer bereits Zustand aus dem leeren Stand ableiten.
        if self.empty_snapshot_is_suspect(&snapshot) {
            tracing::warn!(
                "BTP-Snapshot ohne Matches direkt nach gefülltem Stand — verworfen \
                 (Abruf {}/{}), warte auf Bestätigung im nächsten Abruf",
                self.suspect_empty_polls,
                EMPTY_CONFIRM_POLLS
            );
            return SyncOutcome::SnapshotDiscarded;
        }

        // Feldsperren eines badhub-Turniers aus dem Kern (Kern 0.27.0): vor
        // Hallen-Vorverteilung und Auto-Vergabe, die beide die Sperrliste
        // lesen. Bei BTP passiert hier nichts.
        crate::quelle::sperren_abgleichen(config, tablet);

        // Ereignis-Auslöser des TP-Uploads (ADR 0062): Auslosung oder
        // gefüllte Paarung seit dem letzten Abruf? Nur merken — den Termin
        // zieht der Sync-Loop vor, der den Takt-Zustand kennt.
        {
            let neu = crate::badhub::tp_ereignis::kern(&snapshot);
            let (gemerkt, ereignis) =
                crate::badhub::tp_ereignis::fortschreiben(self.tp_kern.take(), neu);
            self.tp_kern = Some(gemerkt);
            if ereignis.is_some() {
                self.tp_ereignis = ereignis;
            }
        }

        // Turnier-Topologie ins Diagnose-Log – nur bei Änderung, damit es
        // den Log nicht jeden Poll-Zyklus flutet. Zeigt u. a., ob ein
        // Mehr-Hallen-Turnier korrekt erkannt wurde.
        let topology = (
            snapshot.locations.len(),
            snapshot.court_infos.len(),
            snapshot.matches.len(),
        );
        if self.last_topology != Some(topology) {
            tracing::info!(
                "BTP-Snapshot: {} Hallen, {} Felder, {} Matches",
                topology.0,
                topology.1,
                topology.2
            );
            // Diagnose: welche Zählweisen liefert BTP? Distinkte Formate
            // (Sätze/Ende/Cap/Intervall) ohne Spielernamen – zur Kontrolle,
            // ob z. B. „3×15 (21)" korrekt als 15/21/Intervall-8 ankommt.
            let mut formats: Vec<(i64, i64, i64, Option<i64>)> = snapshot
                .matches
                .iter()
                .map(|m| {
                    (
                        m.scoring.best_of,
                        m.scoring.target_score,
                        m.scoring.cap_score,
                        m.scoring.interval_at,
                    )
                })
                .collect();
            formats.sort_unstable();
            formats.dedup();
            tracing::info!("BTP-Zählweisen (best_of, Ende, Cap, Intervall): {formats:?}");
            self.last_topology = Some(topology);
        }

        self.stamp_finished(&mut snapshot, tablet, config, now_ms());
        self.track_scorekeepers(&snapshot, tablet, config.scorekeeper.enabled);
        // Aufruf-Timer: je Feld festhalten, seit wann das aktuelle Spiel dort
        // steht (1. Aufruf). Aus demselben OnCourt-Stand wie die Scorekeeper.
        // Bewusst VOR set_snapshot: so ist der Zeitstempel spätestens da, wenn
        // overview() das neue OnCourt-Match sieht (sonst fehlte der Chip einen
        // Poll lang). Reihenfolge nicht umdrehen.
        let oncourt_now: HashMap<i64, i64> = snapshot
            .matches
            .iter()
            .filter(|m| m.status == MatchStatus::OnCourt)
            .filter_map(|m| m.court_id.map(|c| (c, m.id)))
            .collect();
        // Der Store `match_times` ist hier schon ans Turnier gebunden
        // (`stamp_finished` weiter oben ruft `set_tournament`) — nur so
        // greift beim ersten Lauf nach einem Neustart der Seed der
        // Aufruf-Uhr aus `match-times.json` (Spec `update-im-turnierbetrieb`).
        tablet.reconcile_on_court(&oncourt_now, now_ms());
        // Spielzeiten-Messung (Spec `spielzeiten-prognose`, E4): der
        // persistente Erst-Stempel je Match — bewusst NACH
        // reconcile_on_court aus demselben Snapshot, damit beide Uhren
        // dieselbe Zuweisung sehen.
        self.reconcile_match_times(tablet, &snapshot, now_ms());
        // Pause der Automatik ans Turnier binden, BEVOR `auto_assign` sie
        // liest — `set_snapshot` läuft erst später im Poll, und sonst hielte
        // die Pause des alten Turniers den Wechsel-Poll noch an. Idempotent.
        tablet.bind_auto_assign_pause(&tablet.turnier_schluessel(&snapshot));
        // Vorbereitungs-Aufrufe ebenso VOR `auto_assign` binden (ADR 0071):
        // Sonst sähe die Vergabe im ersten Poll nach dem Start noch keinen
        // der gespeicherten Aufrufe, beim Turnierwechsel die alten.
        tablet.binde_meetingpoint(&snapshot);
        self.reconcile_wish_courts(tablet, &snapshot);
        // Warnung „Spiel scheint fertig, aber kein Ergebnis" (Spec
        // `tl-warnung-fertiges-spiel`): einmal je Poll gegen den Live-Stand
        // prüfen. Der Minutentakt der Warnung verträgt das mühelos.
        Self::stempel_entschiedene_spiele(&snapshot, tablet, now_ms());
        // Automatische Feldvergabe: freie, lange genug freie, nicht gesperrte
        // Felder mit dem nächsten spielbereiten Match belegen (schreibt nach
        // BTP). Aus dem aktuellen Snapshot bestimmt – kollidiert so nicht mit
        // einer BTP-seitigen Zuweisung; der nächste Poll liest beides gleich.
        // Auto-Feldvergabe nur im Normalbetrieb – ein Ansage-Slave schreibt nie
        // nach BTP (nur der Master vergibt Felder).
        if !config.slave_mode {
            // Nachschub-Queue (A5): liegengebliebene Ergebnis-Writes
            // nachreichen — BTP ist in diesem Zyklus nachweislich erreichbar.
            // Kollidiert nicht mit der Auto-Vergabe direkt darunter: beide
            // arbeiten auf DEMSELBEN (vor dem Flush geladenen) Snapshot, ein
            // hier frisch freigegebenes Feld erscheint dort noch belegt und
            // wird frühestens im nächsten Poll neu vergeben.
            self.flush_btp_retries(config, tablet, &snapshot).await;
            // Hallen-Vorverteilung (Spec `hallen-vorverteilung`) — bewusst
            // VOR der Auto-Vergabe: Die Vergabe sieht die frisch verteilten
            // Hallen im selben Poll (Auto ersetzt dort die Aufruf-Pflicht).
            self.reconcile_auto_halls(config, &snapshot, tablet);
            let (auto_courts, auto_matches) = self.auto_assign(config, &snapshot, tablet);
            // Bei badhub ohne Lease schweigt die Vergabe, statt jeden Takt zu
            // warnen (bei BTP immer `true`, Verhalten unverändert).
            if !auto_courts.is_empty() && crate::quelle::schreiben_moeglich(config) {
                match crate::tablet::server::write_courts_to_btp(
                    config,
                    &auto_courts,
                    &auto_matches,
                )
                .await
                {
                    Ok(()) => {
                        tracing::info!("Auto-Feldvergabe: {} Feld(er) belegt", auto_courts.len())
                    }
                    Err(e) => tracing::warn!("Auto-Feldvergabe fehlgeschlagen: {e}"),
                }
            }
        }
        // Zeilenfarben-Echo (Spec `tl-zeilenfarbe`) EINMAL über diesen
        // Stand legen, bevor er an alle Leser geht: die Anzeige über
        // `set_snapshot` und gleich darauf der P1-Abgleich mit `&snapshot`.
        // Beide müssen denselben Wert sehen — sonst schriebe der Abgleich
        // Gelb über eine Farbe, die die Turnierleitung gerade gesetzt hat.
        tablet.apply_highlight_echo(&mut snapshot);
        // Rohen BTP-Stand dem Tablet-Server geben, dann die Sätze
        // tablet-getriebener Courts überschreiben.
        tablet.set_snapshot(snapshot.clone());
        // Ansage-Slave: nur lesen + lokal ansagen (MatchAnnouncer liest den
        // Snapshot). KEIN Liveticker-Push (würde mit dem Master kollidieren).
        if config.slave_mode {
            // Auch am Slave gespeicherte Aufrufe aufräumen (ADR 0071): Sie
            // lägen sonst bis zum Turnierwechsel auf der Platte und lebten
            // nach einem Wechsel zum Master als Geister-Aufrufe wieder auf.
            tablet.apply_preparation_calls(&mut snapshot.clone());
            return SyncOutcome::SlaveActive;
        }
        // Quelle „Punktspiel“: laufenden Punktestand an badhub melden. Bei
        // BTP und badhub-Turnieren ohne Wirkung.
        crate::quelle::nach_zyklus(config, tablet, &snapshot);
        // Schiedsrichter-Rotation (Spec schiedsrichter-management Nr. 4):
        // bewusst NACH `set_snapshot` — der Roster ist dann ans Turnier
        // gebunden und um neue BTP-Officials ergänzt. Master-only: der
        // Ansage-Slave ist oben schon zurückgekehrt.
        // „BTP nur lesen“: keine lokale Besetzung, die BTP nie erreicht (R2).
        let sr_besetzen = !crate::quelle::btp_nur_lesen(config);
        if sr_besetzen {
            self.track_officials(&snapshot, tablet);
        }
        // Aufruf-Automatik (ADR 0075): ruft über denselben Weg wie ein
        // Hand-Aufruf; der Aufruf räumt die Auto-Halle (E3). Erst alle
        // eintragen, dann SR/AR zuteilen, dann ansagen (ADR 0080) — so trägt
        // der Ansage-Auftrag schon die Besetzung desselben Laufs.
        let auto_gerufen =
            crate::tablet::meetingpoint::auto_aufrufe(tablet, &snapshot, config, now_ms());
        for (match_id, location_id) in &auto_gerufen {
            tablet.add_preparation_call_mit(
                crate::tablet::state::PreparationCall {
                    match_id: *match_id,
                    location_id: *location_id,
                    called_at_ms: now_ms(),
                },
                true,
            );
            tablet.auto_hall_store().remove(*match_id);
            tracing::info!("Meetingpoint: Spiel {match_id} automatisch gerufen");
        }
        // Gerufene Partien besetzen (ADR 0080) — nach der Feld-Rotation, die
        // Vorrang hat; auch ohne neue Aufrufe (Nachrücken, Freigaben).
        if sr_besetzen {
            crate::tablet::meetingpoint::gerufene_besetzen(
                tablet,
                &snapshot,
                crate::tablet::tl::heutiges_datum(now_ms()),
            );
        }
        for (match_id, location_id) in auto_gerufen {
            // Angesagt wie ein Hand-Aufruf (`meetingpoint::hand_aufruf`).
            tablet.publish_announce_job(
                crate::tablet::meetingpoint::hallen_name(&snapshot, location_id),
                crate::tablet::meetingpoint::aufruf_auftrag(tablet, &snapshot, match_id),
                now_ms(),
            );
        }
        // Fehlende nach X Minuten ansagen — genau einmal je Partie und Halle
        // (der Merker liegt im Store und überlebt Neustarts).
        crate::tablet::meetingpoint::fehlende_ansagen(
            tablet,
            &snapshot,
            &config.meetingpoint,
            now_ms(),
        );
        // Countdown „Feld frei in …" auf der Meetingpoint-Seite.
        self.mp_prognose_auffrischen(config, tablet, now_ms());
        // Zettel-Autodruck (Spec `schiedsrichterzettel-autodruck`, E5) —
        // **unmittelbar nach der Rotation**: Erst hier steht die
        // Besetzung des frisch belegten Felds fest. Eine Zeile früher
        // sähe der Druck systematisch keinen Schiedsrichter und bliebe
        // stumm.
        self.autodruck(config, &snapshot, tablet);
        // Erst-Ansage (Spec `ansage-im-browser`, E2) — nach Rotation und
        // Autodruck, damit die Besetzung des neuen Felds feststeht.
        Self::erst_ansage(config, &snapshot, tablet);
        tablet.apply_tablet_scores(&mut snapshot);
        // Von Hand geschriebene Feldzuweisungen, die BTP inzwischen
        // zurückmeldet, brauchen keine Vormerkung mehr — sie sollen das Feld
        // nicht länger blockieren als nötig.
        tablet.release_confirmed_reservations();
        // „In Vorbereitung" gerufene Spiele in den Snapshot stempeln, damit
        // der Aufruf-Zeitstempel im nächsten Push an badhub.de mitgeht.
        tablet.apply_preparation_calls(&mut snapshot);
        // Aufrufe zusätzlich in BTP sichtbar machen (P1, Highlight-Flag) —
        // nur der Diff zum letzten Stand, nur wenn sich etwas geändert hat.
        self.reconcile_highlights(config, tablet, &snapshot).await;
        // Schiedsrichter-Besetzung zurückschreiben (ADR 0021) — direkt nach
        // den Highlights, aus demselben Snapshot.
        self.reconcile_officials(config, tablet, &snapshot).await;
        // Ausnahmeliste der Auto-Vergabe aufräumen (Spec
        // `feldvergabe-ausnahme`) — braucht kein Slave, der macht ohnehin
        // keine Auto-Vergabe (oben schon zurückgekehrt).
        self.reconcile_auto_assign_exclusions(tablet, &snapshot);
        // Manuelle Spielreihenfolge ebenso aufräumen (Spec
        // `spielliste-manuelle-reihenfolge`) — direkt danach, gleiche
        // Bedingungen (lokal, kein Slave nötig).
        self.reconcile_queue_order(tablet, &snapshot);
        // Der Stand geht ins Postfach des Senders — der Zyklus wartet nie auf
        // badhub. Liegt dort noch ein älterer, ungesendeter Stand, ersetzt
        // ihn dieser (neuester gewinnt).
        if let Some(postfach) = &self.postfach {
            postfach.stand_abliefern(snapshot);
        }
        SyncOutcome::Abgeliefert
    }
}

/// Der badhub-Teil: alles, was der Sender zwischen zwei Sendungen behalten
/// muss. Bis v0.9.381 lebte das in der [`SyncEngine`] und lief im Zyklus —
/// ein hängendes badhub streckte ihn damit um bis zu eine Frist je Versuch.
/// Jetzt gehört es dem Sender-Task ([`crate::badhub::sender`]); der Zyklus
/// legt nur noch seinen Stand ins Postfach.
pub struct PushTeil {
    /// Zuletzt erfolgreich gesendeter Stand; `None` erzwingt einen vollen
    /// `tset` (erster Lauf oder nach einem Push-Fehler).
    last_pushed: Option<BtpSnapshot>,
    /// Fortlaufende Request-ID für Badhub.
    rid: u64,
    /// Zeitpunkt des letzten tatsächlich gesendeten Pushes (echtes Update
    /// oder Heartbeat). Steuert, wann das nächste Lebenszeichen fällig ist.
    last_push_at: Option<Instant>,
    /// Wann das Turnierlogo zuletzt **erfolgreich** an badhub ging, und mit
    /// welcher Marke ([`logo_marke`]). Solange die Marke stimmt und die
    /// Frist läuft, bleiben die Logo-Felder aus dem `tset` — badhub behält
    /// dann seinen Stand. Erst nach einem geglückten Push gestempelt: Sonst
    /// hielte bts-light das Logo für übertragen, obwohl es nie ankam.
    logo_gesendet: Option<(Instant, String)>,
    /// Zuletzt erfolgreich gesendete Meldeliste (Hallen-Check-In, ADR 0009).
    /// `None` = in dieser Sitzung noch nichts gesendet → der nächste Zyklus
    /// schickt sie vollständig. Getrennt von `last_pushed`, weil Meldeliste
    /// und Liveticker unabhängig voneinander scheitern dürfen.
    last_roster: Option<CheckinRosterMessage>,
    /// Taktgeber für den `sched`-Versand (vollständiger Spielplan).
    sched_takt: SchedTakt,
    /// Fingerabdruck des zuletzt von badhub angenommenen Spielplans (ohne `rid`) —
    /// nur für die Feldmessung „wie oft ändert er sich überhaupt?".
    sched_marke: Option<u64>,
    /// Was badhub vom Punktverlauf zuletzt angenommen hat (`tverlauf`).
    verlauf_stand: crate::badhub::verlauf::VerlaufStand,
    /// Turnier, zu dem `verlauf_stand` gehört — ein neues sendet alles neu
    /// (BTP-Match-IDs beginnen je Turnierdatei von vorn).
    verlauf_turnier: String,
    /// Die Strecke zu badhub (Fehlerklassen, Backoff, Halt, Kanal-Pausen,
    /// Logo-Regel) — geteilt mit den Punkt-Arbeitern der Tablets, damit
    /// nach einem abgelehnten Passwort wirklich NICHTS mehr hinausgeht.
    tor: Tor,
}

impl Default for PushTeil {
    fn default() -> Self {
        Self::new()
    }
}

impl PushTeil {
    /// Push-Teil mit einer eigenen, frischen Strecke (Tests).
    pub fn new() -> Self {
        Self::mit_tor(Strecke::frisch().als_tor())
    }

    /// Push-Teil an einer geteilten Strecke. Der Logo-Stempel kommt aus dem
    /// Merker der Strecke: Er überlebt das Speichern der Einstellungen —
    /// sonst ginge das Logo nach jedem Speichern sofort wieder hinaus.
    pub fn mit_tor(tor: Tor) -> Self {
        let logo_gesendet = tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .logo_stempel();
        Self {
            last_pushed: None,
            rid: 1,
            last_push_at: None,
            logo_gesendet,
            last_roster: None,
            sched_takt: SchedTakt::neu(),
            sched_marke: None,
            verlauf_stand: Default::default(),
            verlauf_turnier: String::new(),
            tor,
        }
    }

    /// Was die Statuszeile über die Strecke sagen soll.
    pub fn anzeige(&self) -> Anzeige {
        self.tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .anzeige(Instant::now())
    }

    /// Darf dieser Kanal jetzt senden (Lage der Strecke, Pause des Kanals)?
    fn tor_darf(&self, kanal: Kanal) -> bool {
        self.tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .darf(kanal, Instant::now())
    }

    /// Wie [`Self::tor_darf`], unmittelbar vor dem Senden — reserviert den
    /// Platz (siehe [`Strecke::beginnen`]).
    fn tor_beginnen(&self, kanal: Kanal) -> bool {
        self.tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .beginnen(kanal, Instant::now())
    }

    /// Meldet den Ausgang einer Sendung an die Strecke.
    fn tor_melden(
        &self,
        kanal: Kanal,
        ausgang: &crate::badhub::strecke::Ausgang,
        logo: Option<&str>,
    ) -> Klasse {
        self.tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .melden(kanal, ausgang, logo, Instant::now())
    }

    /// Der Zustand der Strecke als Ergebnis eines Durchgangs. Die Statuszeile
    /// liest ihn seit dem eigenen Sender-Task NICHT mehr hier (sondern über
    /// `PushLage`); geblieben ist die Prüfung „ist die Strecke frei?" und der
    /// Rückgabewert von [`Self::an_badhub_senden`] für die Tests.
    fn strecken_ergebnis(&self) -> SyncOutcome {
        let anzeige = self
            .tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .anzeige(Instant::now());
        // Aufgerundet: „in 0 s" stünde sonst bis zum nächsten Zyklus da.
        let sekunden = |rest: Duration| rest.as_secs() + u64::from(rest.subsec_nanos() > 0);
        match anzeige {
            Anzeige::Frei => SyncOutcome::Idle,
            Anzeige::Gestoert { rest } => SyncOutcome::PushGestoert {
                sekunden: sekunden(rest),
            },
            Anzeige::Gedrosselt { rest } => SyncOutcome::PushGedrosselt {
                uhrzeit: (chrono::Local::now()
                    + chrono::Duration::from_std(rest).unwrap_or_default())
                .format("%H:%M")
                .to_string(),
            },
            Anzeige::Angehalten { grund } => SyncOutcome::PushAngehalten {
                wand: grund == HaltGrund::Wand,
            },
            Anzeige::Abgelehnt { status, rest } => SyncOutcome::PushAbgelehnt {
                status,
                sekunden: sekunden(rest),
            },
        }
    }

    /// Entscheidet, ob in diesem Zyklus eine Meldeliste zu senden ist, und
    /// baut sie — ohne Netzwerkzugriff.
    ///
    /// Getrennt vom Senden, weil der Snapshot dafür gebraucht wird, der
    /// eigentliche Versand aber erst **nach** dem Liveticker-Push laufen darf.
    fn plan_checkin_roster(
        &self,
        config: &AppConfig,
        snapshot: &BtpSnapshot,
    ) -> Option<CheckinRosterMessage> {
        if !config.checkin_bereit() || !self.tor_darf(Kanal::Meldeliste) {
            return None;
        }
        let roster = build_checkin_roster(snapshot, &config.checkin_guid(), self.rid);
        // Nur bei echter Änderung senden — die Meldeliste sind Stammdaten,
        // kein Live-Stand (kein Heartbeat).
        roster_update(self.last_roster.as_ref(), roster)
    }

    /// Sendet die vorbereitete Meldeliste (ADR 0009).
    ///
    /// Bewusst mit **eigenem Fehlerpfad**: Der Check-In ist additiv — geht er
    /// schief, muss der Liveticker trotzdem laufen. Fehler werden deshalb nur
    /// geloggt und ändern den [`SyncOutcome`] nicht.
    async fn send_checkin_roster(
        &mut self,
        config: &AppConfig,
        http: &dyn push::Transport,
        roster: CheckinRosterMessage,
    ) {
        // Zwischen Planen und Senden lag der Liveticker-Push: Ist die Strecke
        // dabei gestört worden, entfällt das Additive in diesem Zyklus.
        if !self.tor_beginnen(Kanal::Meldeliste) {
            return;
        }
        let body = serde_json::to_vec(&roster)
            .expect("centry_list-Serialisierung kann nicht fehlschlagen");
        let ausgang = http
            .sende(
                &config.badhub.url,
                &config.badhub.password,
                Kanal::Meldeliste,
                body,
            )
            .await;
        // Alles außer „ok" merkt sich die Strecke (Pause des Kanals, Störung,
        // Halt) — auch der 409 „gehört einem anderen Verband", der bisher
        // alle 5 s mit der vollen Liste wiederholt wurde. `last_roster`
        // bleibt dann unverändert: Der nächste erlaubte Versuch schickt die
        // vollständige Liste.
        if self.tor_melden(Kanal::Meldeliste, &ausgang, None) == Klasse::Ok {
            tracing::debug!(
                klassen = roster.classes.len(),
                meldungen = roster.entries.len(),
                "Meldeliste an badhub gesendet"
            );
            self.last_roster = Some(roster);
        }
    }

    /// Sendet den vollständigen Spielplan (`sched`), höchstens minütlich.
    ///
    /// Wie der Check-In-Roster **additiv mit eigenem Fehlerpfad**: Der
    /// Spielplan ist eine Zusatzinformation für die Spielerseite — geht er
    /// schief, muss der Liveticker trotzdem laufen. Fehler ändern den
    /// [`SyncOutcome`] deshalb nicht.
    async fn send_sched(
        &mut self,
        config: &AppConfig,
        http: &dyn push::Transport,
        snapshot: &BtpSnapshot,
        ctx: &crate::badhub::payload::LivetickerContext<'_>,
        tablet: &TabletState,
        jetzt_ms: u64,
    ) {
        if !self.tor_darf(Kanal::Sched) {
            return;
        }
        if !self.sched_takt.faellig(jetzt_ms) {
            return;
        }

        // Prognose erst jetzt rechnen, also nur, wenn der Spielplan wirklich
        // hinausgeht — sonst stünde ohne offene Turnierleitungs-Ansicht nie
        // ein `predicted_start_ts` darin (oder ein veralteter). Nur die frisch
        // gerechneten Werte, nicht der gemergte Speicher (siehe dort).
        let predicted = crate::tablet::tl::prognose_auffrischen(tablet, config, jetzt_ms);
        let sched = crate::badhub::payload::build_sched(snapshot, ctx, &predicted, self.rid);
        let anzahl = sched.event.matches.len();

        // Ein leerer Spielplan geht gar nicht hinaus: badhub antwortet darauf
        // mit 400 („sched ohne matches"), und das hieße hier „Kanal
        // unbekannt" — 30 Minuten Pause ohne Grund.
        if anzahl == 0 || !self.tor_beginnen(Kanal::Sched) {
            return;
        }
        let body =
            serde_json::to_vec(&sched).expect("sched-Serialisierung kann nicht fehlschlagen");
        // Feldmessung (Spec `badhub-push-entkoppeln`, Messschritt B): Hat
        // sich der Inhalt gegenüber dem vorigen Spielplan geändert? Über das
        // Ereignis allein — die `rid` zählt bei jeder Sendung weiter.
        // Verglichen wird mit dem zuletzt **angenommenen** Spielplan: Die
        // Marke rückt erst nach einer geglückten Sendung nach (unten).
        let marke = sched_marke(&sched.event);
        crate::badhub::messung::spielplan_vermerken(self.sched_marke != Some(marke));
        let ausgang = http
            .sende(
                &config.badhub.url,
                &config.badhub.password,
                Kanal::Sched,
                body,
            )
            .await;
        if self.tor_melden(Kanal::Sched, &ausgang, None) == Klasse::Ok {
            self.sched_marke = Some(marke);
            tracing::debug!(spiele = anzahl, "Spielplan an badhub gesendet");
        }
    }

    /// Punktverlauf und Aufschlag an badhub (`tverlauf`, badhub ADR-0060).
    ///
    /// Im selben 5-s-Takt wie der Score-Push, aber danach und mit eigenem
    /// Fehlerpfad: der Liveticker-Stand ist die zeitkritische Funktion. Nur
    /// Matches, deren Eintrag sich seit dem letzten angenommenen Push
    /// geändert hat; ohne Änderung kein Request.
    async fn send_verlauf(
        &mut self,
        config: &AppConfig,
        http: &dyn push::Transport,
        snapshot: &BtpSnapshot,
        tablet: &TabletState,
    ) {
        use crate::badhub::verlauf;

        if !self.tor_darf(Kanal::Verlauf) {
            return;
        }
        if self.verlauf_turnier != snapshot.tournament_name {
            self.verlauf_stand.leeren();
            self.verlauf_turnier = snapshot.tournament_name.clone();
        }
        // Derselbe Stand wie der Verlauf (`overview_from`, nicht ein zweites
        // Lesen des Tablet-Snapshots).
        let pausen: HashMap<i64, serde_json::Value> = tablet
            .overview_from(snapshot)
            .into_iter()
            .filter_map(|c| c.pause.map(|p| (c.match_id, p)))
            .collect();
        // Erst die Marken (billig), dann nur für die geänderten Spiele den
        // Eintrag bauen — nicht mehr alle 5 s jeden Verlauf klonen.
        let kandidaten = verlauf::kandidaten(
            snapshot,
            |id| tablet.timeline_store().marke(id),
            |id| tablet.sheet_store().marke(id),
            &pausen,
        );
        let wahl = self.verlauf_stand.auswahl(&kandidaten);
        let mut neu = Vec::with_capacity(wahl.len());
        let mut gesendet = Vec::with_capacity(wahl.len());
        for k in wahl {
            let eintrag = snapshot
                .matches
                .iter()
                .find(|m| m.id == k.match_id)
                .and_then(|m| {
                    verlauf::eintrag_fuer(
                        m,
                        |id| tablet.timeline_store().timeline(id),
                        |id| tablet.sheet_store().sheet(id),
                        &pausen,
                    )
                });
            match eintrag {
                Some(e) => {
                    neu.push(e);
                    gesendet.push(k);
                }
                // Zettel ohne Aufschlagereignis und ohne Verlauf: nichts zu
                // senden — gilt als erledigt, bis sich das Spiel ändert.
                None => self.verlauf_stand.angenommen(std::slice::from_ref(&k)),
            }
        }
        if neu.is_empty() {
            return;
        }
        if !self.tor_beginnen(Kanal::Verlauf) {
            return;
        }
        let msg = verlauf::build_verlauf(neu, self.rid, config.tournament_uuid_kanonisch());
        let body =
            serde_json::to_vec(&msg).expect("tverlauf-Serialisierung kann nicht fehlschlagen");
        let ausgang = http
            .sende(
                &config.badhub.url,
                &config.badhub.password,
                Kanal::Verlauf,
                body,
            )
            .await;
        match self.tor_melden(Kanal::Verlauf, &ausgang, None) {
            // badhub antwortet auch dann mit 200, wenn es Einträge verworfen
            // hat (unbekanntes Spiel, ungültiger Inhalt) — und nennt nur ihre
            // Zahl. Bis v0.9.382 galt das Paket trotzdem als angenommen: Der
            // Verlauf fehlte bei badhub und kam nie wieder.
            Klasse::Ok if ausgang.verworfen.unwrap_or(0) > 0 => {
                let geparkt = self.verlauf_stand.verworfen(&gesendet);
                if geparkt > 0 {
                    tracing::warn!(
                        spiele = gesendet.len(),
                        verworfen = ausgang.verworfen.unwrap_or(0),
                        geparkt,
                        "badhub verwirft Punktverlauf-Eintraege — nach {} Versuchen geparkt bis zur naechsten Aenderung oder zum naechsten vollen Stand",
                        verlauf::MAX_VERSUCHE
                    );
                }
            }
            Klasse::Ok => {
                tracing::debug!(spiele = gesendet.len(), "Punktverlauf an badhub gesendet");
                self.verlauf_stand.angenommen(&gesendet);
            }
            // Ganz-Ablehnung (5xx, 413, 409): beim nächsten Mal eine andere
            // Auswahl — sonst blockierte ein Eintrag alle übrigen.
            Klasse::KanalBackoff => self.verlauf_stand.rotieren(gesendet.len()),
            _ => {}
        }
    }

    /// Legt das Turnierlogo in einen vollen `tset` — **nur wenn nötig**.
    ///
    /// Nur `tset` trägt den Event-Block; ein `tupdate_match` braucht das
    /// Logo nicht, weil badhub dort allein das Match-Element patcht.
    ///
    /// Mitgegeben wird es, wenn es sich geändert hat, das Turnier gewechselt
    /// hat, noch nie erfolgreich hinausging — oder die Auffrischungsfrist
    /// abgelaufen ist ([`LOGO_AUFFRISCHUNG`]). Sonst bleiben die Felder
    /// **weg**, was für badhub „unverändert" heißt und den Löwenanteil der
    /// Nutzlast spart (bis zu 2,7 MB je vollem `tset`).
    ///
    /// Beim Löschen gehen **alle drei** Felder leer hinaus, auch die
    /// Hintergrundfarbe: Sie steht in der Konfiguration noch, weil „Logo
    /// entfernen" im Setup sie nicht mit abräumt. Ginge sie so hinaus,
    /// verstünde badhub „Logo löschen, Farbe setzen" — ein halb gelöschter
    /// Zustand (Review-Fund 18.08.2026).
    ///
    /// Gibt die Marke zurück, die nach einem geglückten Push zu stempeln
    /// ist (siehe [`Self::logo_stempeln`]) — oder `None`, wenn nichts
    /// mitgegeben wurde.
    fn logo_in_tset_legen(&self, update: &mut Update, config: &AppConfig) -> Option<String> {
        let Update::Full(msg) = update else {
            return None;
        };
        let logo = &config.tournament_logo;
        let marke = logo_marke(&msg.event.tournament_name, logo);
        let noetig = match &self.logo_gesendet {
            Some((zeit, gemerkt)) => *gemerkt != marke || zeit.elapsed() >= LOGO_AUFFRISCHUNG,
            None => true,
        };
        if !noetig {
            return None;
        }
        // Im Fehlerfall nie die teuerste Nutzlast (bis ~2,7 MB): nur bei
        // freier Strecke, nicht nach einem gescheiterten `tset`, nicht in
        // der Logo-Sperre (Spec `badhub-push-entkoppeln`, L7).
        let erlaubt = self
            .tor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .logo_erlaubt(&marke, Instant::now());
        if !erlaubt {
            return None;
        }
        if logo.data.is_empty() {
            msg.event.tournament_logo = Some(String::new());
            msg.event.tournament_logo_mime = Some(String::new());
            msg.event.tournament_logo_background_color = Some(String::new());
        } else {
            msg.event.tournament_logo = Some(logo.data.clone());
            msg.event.tournament_logo_mime = Some(logo.mime.clone());
            msg.event.tournament_logo_background_color = Some(logo.background_color.clone());
        }
        Some(marke)
    }

    /// Stempelt die Logo-Marke nach einem **geglückten** Push.
    fn logo_stempeln(&mut self, marke: Option<String>) {
        if let Some(marke) = marke {
            let jetzt = Instant::now();
            self.tor
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .logo_stempeln(marke.clone(), jetzt);
            self.logo_gesendet = Some((jetzt, marke));
        }
    }

    /// Nimmt das Logo wieder aus einem vollen `tset` — für den einen
    /// sofortigen Versuch ohne Logo, nachdem badhub ihn als zu groß abgelehnt
    /// hat. Fehlende Felder heißen für badhub „unverändert".
    fn logo_aus_tset_nehmen(update: &mut Update) {
        if let Update::Full(msg) = update {
            msg.event.tournament_logo = None;
            msg.event.tournament_logo_mime = None;
            msg.event.tournament_logo_background_color = None;
        }
    }

    /// Ist ein Heartbeat fällig? `true`, wenn noch nie gepusht wurde oder
    /// der letzte Push länger als [`HEARTBEAT_AFTER`] zurückliegt.
    fn heartbeat_due(&self) -> bool {
        self.last_push_at
            .is_none_or(|t| t.elapsed() >= HEARTBEAT_AFTER)
    }

    /// Ein Durchgang des badhub-Teils: Liveticker, dann Meldeliste,
    /// Spielplan und Punktverlauf. Aufrufer ist der Sender-Task
    /// ([`crate::badhub::sender::lauf`]), je abgeholtem Stand einmal — der
    /// Sync-Zyklus wartet darauf nicht. Der Rückgabewert dient nur noch den
    /// Tests; die Statuszeile liest die Lage der Strecke.
    pub async fn an_badhub_senden(
        &mut self,
        config: &AppConfig,
        http: &dyn push::Transport,
        tablet: &TabletState,
        snapshot: BtpSnapshot,
    ) -> SyncOutcome {
        // Meldeliste für den Hallen-Check-In (ADR 0009) vorbereiten — gesendet
        // wird sie erst NACH dem Liveticker-Push (siehe unten).
        let roster = self.plan_checkin_roster(config, &snapshot);
        // Kontext der manuellen Spielreihenfolge (Spec
        // `spielliste-manuelle-reihenfolge`) — lebt außerhalb des Snapshots,
        // deshalb hier einmal je Zyklus frisch gebaut.
        let queue_ctx = crate::badhub::payload::LivetickerContext::new(
            config,
            tablet.manual_halls(),
            tablet.auto_hall_store().halls(),
            tablet.queue_order_store(),
        );
        // Heartbeat: Ist regulär nichts zu senden, aber seit dem letzten
        // Push >60 s vergangen, wird ein voller `tset` als Lebenszeichen
        // erzwungen (Diff gegen `None`). badhub frischt damit `updated_at`
        // auf und erkennt das Turnier als aktiv.
        // Ist die Strecke nicht frei (auch: von einem Tablet-Punkt gestört
        // gemeldet), gilt der gesendete Stand nicht mehr als bestätigt — der
        // nächste Versuch ist ein voller `tset`, der zugleich die verworfenen
        // Punkte nachträgt.
        if !matches!(self.strecken_ergebnis(), SyncOutcome::Idle) {
            self.last_pushed = None;
        }
        let geplant = self.plan(&snapshot, &queue_ctx);
        // Ein voller `tset`, der nur als Lebenszeichen hinausgeht (sonst
        // wäre nichts zu senden gewesen).
        let lebenszeichen = matches!(geplant, Update::None);
        let mut update = match geplant {
            Update::None if self.heartbeat_due() => diff(None, &snapshot, self.rid, &queue_ctx),
            other => other,
        };
        // Turnierlogo aus der Config in den vollen `tset`-Event injizieren –
        // aber nur, wenn badhub es noch nicht hat (siehe die Methode). Die
        // Marke wird erst nach einem geglückten Push gestempelt.
        //
        // Die Strecke entscheidet, ob überhaupt gesendet wird: Ist sie
        // gestört, gedrosselt oder angehalten, geht in diesem Zyklus nichts
        // hinaus — statt wie früher alle 5 s ein voller `tset` samt Logo.
        let mut liveticker: Option<Klasse> = None;
        // HTTP-Status der letzten Liveticker-Sendung (für die Statuszeile).
        let mut abgelehnt_status = 0u16;
        if let Some((kanal, _)) = push::update_koerper(&update) {
            if self.tor_beginnen(kanal) {
                let mut logo_marke = self.logo_in_tset_legen(&mut update, config);
                let (mut klasse, mut status) = self
                    .sende_liveticker(config, http, kanal, &update, logo_marke.as_deref())
                    .await;
                if klasse == Klasse::OhneLogoSofort {
                    // badhub fand den `tset` MIT Logo zu groß: genau ein
                    // sofortiger Versuch ohne.
                    Self::logo_aus_tset_nehmen(&mut update);
                    logo_marke = None;
                    (klasse, status) = self
                        .sende_liveticker(config, http, kanal, &update, None)
                        .await;
                }
                if klasse == Klasse::Ok {
                    // Erst jetzt: badhub hat das Logo nachweislich bekommen.
                    self.logo_stempeln(logo_marke);
                    self.last_push_at = Some(Instant::now());
                    // Ein voller Stand ist bestätigt: Verworfene Verläufe
                    // dürfen es wieder versuchen (badhub kennt die Spiele
                    // jetzt womöglich).
                    if matches!(update, Update::Full(_)) {
                        self.verlauf_stand.entparken(!lebenszeichen, Instant::now());
                    }
                }
                liveticker = Some(klasse);
                abgelehnt_status = status;
            } else {
                // Nicht gesendet zählt wie gescheitert: Der nächste Versuch
                // muss ein voller `tset` sein.
                liveticker = Some(Klasse::Stoerung);
            }
        }
        // Erst jetzt die Meldeliste: der Liveticker ist die zeitkritische
        // Funktion, der Check-In die additive. Jede dieser Sendungen fragt
        // die Strecke selbst — ist sie eben gestört worden, entfallen sie
        // in diesem Zyklus (früher hing jede ihre eigene Frist an).
        if let Some(roster) = roster {
            self.send_checkin_roster(config, http, roster).await;
        }
        // Der vollständige Spielplan (höchstens minütlich).
        let jetzt_ms = chrono::Local::now().timestamp_millis().max(0) as u64;
        self.send_sched(config, http, &snapshot, &queue_ctx, tablet, jetzt_ms)
            .await;
        // Punktverlauf und Aufschlag (badhub ADR-0060) — nur mit bestätigtem
        // Stand: badhub verwirft den Verlauf eines Spiels, das es noch nicht
        // aus einem `tset` kennt, still, und hier gälte er als angenommen.
        if matches!(liveticker, None | Some(Klasse::Ok)) {
            self.send_verlauf(config, http, &snapshot, tablet).await;
        }
        match liveticker {
            None => {
                self.on_success(snapshot);
                SyncOutcome::Idle
            }
            Some(Klasse::Ok) => {
                let outcome = match update {
                    Update::Full(_) => SyncOutcome::PushedFull,
                    _ => SyncOutcome::PushedUpdate,
                };
                self.on_success(snapshot);
                outcome
            }
            Some(_) => {
                self.on_failure();
                match self.strecken_ergebnis() {
                    // Die Strecke ist frei, nur dieser eine Punkt wurde
                    // abgelehnt: Der nächste Zyklus schickt den vollen Stand.
                    SyncOutcome::Idle => SyncOutcome::PushAbgelehnt {
                        status: abgelehnt_status,
                        sekunden: POLL_SEKUNDEN,
                    },
                    anderes => anderes,
                }
            }
        }
    }

    /// Sendet das Liveticker-Update und meldet den Ausgang der Strecke.
    async fn sende_liveticker(
        &self,
        config: &AppConfig,
        http: &dyn push::Transport,
        kanal: Kanal,
        update: &Update,
        logo: Option<&str>,
    ) -> (Klasse, u16) {
        let Some((_, body)) = push::update_koerper(update) else {
            return (Klasse::Ok, 200);
        };
        let ausgang = http
            .sende(&config.badhub.url, &config.badhub.password, kanal, body)
            .await;
        (
            self.tor_melden(kanal, &ausgang, logo),
            ausgang.status.unwrap_or(0),
        )
    }

    /// Plant das nächste Update gegen den zuletzt gesendeten Stand.
    fn plan(
        &self,
        current: &BtpSnapshot,
        ctx: &crate::badhub::payload::LivetickerContext,
    ) -> Update {
        diff(self.last_pushed.as_ref(), current, self.rid, ctx)
    }

    /// Nach erfolgreichem Push: Stand merken, Request-ID erhöhen.
    fn on_success(&mut self, pushed: BtpSnapshot) {
        self.last_pushed = Some(pushed);
        self.rid += 1;
    }

    /// Nach fehlgeschlagenem Push: gemerkten Stand verwerfen, damit der
    /// nächste Zyklus einen vollen `tset` sendet.
    fn on_failure(&mut self) {
        self.last_pushed = None;
        self.rid += 1;
    }
}

/// Taktgeber für den `sched`-Versand (vollständiger Spielplan an badhub).
///
/// Der `tset` geht bei jedem Poll raus. `sched` darf das nicht mitmachen,
/// sonst wäre der getrennte Kanal sinnlos — er existiert gerade, damit der
/// Liveticker nicht mehrere hundert Spiele mitschleppen muss.
///
/// **Warum ein Zeittakt und keine Änderungserkennung** (anders als beim
/// Check-In-Roster): Der Spielplan selbst ändert sich selten, die enthaltene
/// Startzeit-Prognose aber mit jedem beendeten Spiel. Eine Änderungserkennung
/// würde deshalb faktisch bei jedem Poll auslösen. 60 Sekunden liegen
/// unterhalb der Prognosegüte von ±10 Minuten (Spec `spielzeiten-prognose`,
/// E12) und sind damit nicht wahrnehmbar.
#[derive(Debug, Default)]
pub struct SchedTakt {
    letzter_versand_ms: Option<u64>,
}

/// Mindestabstand zwischen zwei `sched`-Nachrichten.
const SCHED_INTERVALL_MS: u64 = 60_000;

impl SchedTakt {
    pub fn neu() -> Self {
        Self::default()
    }

    /// `true` = jetzt senden. Stempelt dabei den Versandzeitpunkt, ist also
    /// bewusst **nicht** seiteneffektfrei: zweimaliges Fragen im selben
    /// Zyklus darf keine zwei Nachrichten erzeugen.
    pub fn faellig(&mut self, jetzt_ms: u64) -> bool {
        let faellig = match self.letzter_versand_ms {
            None => true,
            Some(t) => jetzt_ms.saturating_sub(t) >= SCHED_INTERVALL_MS,
        };
        if faellig {
            self.letzter_versand_ms = Some(jetzt_ms);
        }
        faellig
    }
}

/// Zustand des Check-In-**Lese**-Wegs fürs TL-Panel „Anfangszeiten"
/// (Feldtest 17.08.2026): Minuten-Drossel, Ablehnungs-Backoff und der
/// gehaltene HTTP-Client. Lebt AUSSERHALB der [`SyncEngine`] und läuft
/// als eigener, gespawnter Tick neben dem Zyklus (`commands.rs`): So
/// verzögert ein hängender Check-In-Endpunkt den Liveticker um keine
/// Millisekunde, und der Abruf (samt Räum-Pfad) läuft auch, wenn BTP
/// gerade nicht erreichbar ist — vorher saß er hinter den
/// BTP-Frühausstiegen von `run_once` (Review 17.08.2026).
pub struct CheckinLese {
    takt: SchedTakt,
    /// badhub hat abgelehnt (401/403 = Passwort, 400/404 = altes badhub)?
    /// Dann nicht minütlich weiterhämmern, sondern wie Roster/Spielplan
    /// [`CHECKIN_UNSUPPORTED_RETRY`] pausieren.
    gesperrt_seit: Option<Instant>,
    /// Einmal gebaut, gehalten — kein frischer Client je Minute.
    client: reqwest::Client,
}

impl CheckinLese {
    pub fn neu() -> Self {
        Self {
            takt: SchedTakt::neu(),
            gesperrt_seit: None,
            client: crate::badhub::checkin_state::build_client(),
        }
    }
}

/// Ein Tick des Check-In-Lese-Wegs — wird jeden Sync-Zyklus gespawnt und
/// entscheidet selbst, ob etwas zu tun ist (Gates, Drossel, Backoff).
/// Fehlerpfade nach [`checkin_state::fetch_state`]-Semantik: Offline lässt
/// den letzten Stand stehen (die Stale-Marke des TL-Zustands sagt der
/// Seite, dass er altert), Ablehnung räumt ihn — die Seite zeigt das
/// Panel dann nicht mehr.
pub async fn checkin_lese_tick(
    lese: &std::sync::Mutex<CheckinLese>,
    config: &AppConfig,
    tablet: &TabletState,
) {
    use crate::badhub::checkin_state::{self, Availability};
    // Einziger Konsument ist die TL-Web-Seite — ohne sie holte der Host
    // minütlich volle Klassenstände samt Spielerlisten, die nichts je
    // anzeigen kann (Review 17.08.2026).
    if !config.tl_web.enabled || !config.checkin_bereit() {
        tablet.set_checkin_classes(None);
        return;
    }
    // Sperr-/Takt-Prüfung unter dem Lock, der Abruf selbst ohne — ein
    // langsamer Endpunkt darf höchstens den nächsten Tick warten lassen,
    // nie den Sync-Zyklus.
    let client = {
        let mut g = lese.lock().unwrap();
        if g.gesperrt_seit
            .is_some_and(|t| t.elapsed() < crate::badhub::strecke::KANAL_PAUSE)
        {
            return;
        }
        let jetzt_ms = chrono::Local::now().timestamp_millis().max(0) as u64;
        if !g.takt.faellig(jetzt_ms) {
            return;
        }
        g.client.clone()
    };
    let Some(origin) = crate::commands::badhub_origin(&config.badhub.url) else {
        return;
    };
    // Getrimmt wie im Desktop-Pfad (`commands.rs`): `is_ready()` prüft
    // ebenfalls getrimmt — eine GUID mit Leerzeichen aus der Zwischenablage
    // ergäbe sonst still eine 404-URL (Review-Fund 17.08.2026).
    let uuid = config.checkin_guid();
    let uuid = uuid.as_str();
    let view = checkin_state::fetch_state(&client, &origin, &config.badhub.password, uuid).await;
    match view.availability {
        Availability::Ready => {
            lese.lock().unwrap().gesperrt_seit = None;
            tracing::debug!(
                klassen = view.classes.len(),
                "Check-In-Zeitplan für TL-Web geholt"
            );
            tablet.set_checkin_classes(Some(checkin_state::tl_ablage(view.classes)));
        }
        Availability::Offline => {
            tracing::debug!("Check-In-Zeitplan nicht erreichbar: {}", view.message);
        }
        Availability::Unsupported | Availability::Rejected => {
            {
                let mut g = lese.lock().unwrap();
                if g.gesperrt_seit.is_none() {
                    tracing::info!(
                        "badhub lehnt den Check-In-Zeitplan ab ({}) — nächster Versuch in {} Minuten",
                        view.message,
                        crate::badhub::strecke::KANAL_PAUSE.as_secs() / 60
                    );
                }
                g.gesperrt_seit = Some(Instant::now());
            }
            tablet.set_checkin_classes(None);
        }
    }
}

#[cfg(test)]
mod tests {

    // ── sched-Takt ──────────────────────────────────────────────────────────

    /// Feldmessung: Die Marke des Spielplans hängt am Inhalt, nicht an der
    /// fortlaufenden `rid` — sonst gälte jeder Spielplan als „geändert".
    #[test]
    fn sched_marke_haengt_am_inhalt_nicht_an_der_rid() {
        use crate::badhub::payload::{build_sched, LivetickerContext};
        let roh = include_bytes!("../tests/fixtures/btp-tournament-2halls.bin");
        let knoten = crate::btp::proto::decode_response(roh).expect("dekodierbar");
        let snapshot = crate::btp::model::parse_snapshot(&knoten).expect("Snapshot");
        let config = AppConfig::default();
        let ctx = LivetickerContext::bare(&config);

        let a = build_sched(&snapshot, &ctx, &HashMap::new(), 1);
        let b = build_sched(&snapshot, &ctx, &HashMap::new(), 2);
        assert_eq!(super::sched_marke(&a.event), super::sched_marke(&b.event));

        // Eine Prognose an einem wartenden Spiel ändert den Inhalt.
        let prognosen: HashMap<i64, u64> = snapshot
            .matches
            .iter()
            .map(|m| (m.id, 1_800_000_000_000))
            .collect();
        let c = build_sched(&snapshot, &ctx, &prognosen, 3);
        assert_ne!(
            serde_json::to_string(&a.event).unwrap(),
            serde_json::to_string(&c.event).unwrap(),
            "Fixture muss ein Spiel mit Prognose-Feld haben"
        );
        assert_ne!(super::sched_marke(&a.event), super::sched_marke(&c.event));
    }

    #[test]
    fn sched_wird_hoechstens_minuetlich_gesendet() {
        // Der tset geht bei jedem Poll raus (5 s). Würde sched mitziehen, wäre
        // der getrennte Kanal sinnlos - er existiert gerade, damit der
        // Liveticker nicht mehrere hundert Spiele mitschleppen muss.
        let mut takt = SchedTakt::neu();
        assert!(takt.faellig(0), "der erste Zyklus sendet");
        assert!(!takt.faellig(5_000), "nach 5 s nicht");
        assert!(!takt.faellig(59_999), "kurz vor der Minute nicht");
        assert!(takt.faellig(60_000), "nach 60 s wieder");
        assert!(!takt.faellig(60_001), "und danach wieder Ruhe");
    }

    #[test]
    fn mp_prognose_rechnet_im_takt_und_raeumt_beim_abschalten() {
        let tablet = TabletState::default();
        let mut engine = SyncEngine::new();
        let mut cfg = AppConfig::default();
        cfg.meetingpoint.enabled = true;
        cfg.prediction.enabled = true;
        let t0 = 10_000_000;
        engine.mp_prognose_auffrischen(&cfg, &tablet, t0);
        assert_eq!(engine.mp_prognose_ms, t0, "erster Lauf rechnet sofort");
        engine.mp_prognose_auffrischen(&cfg, &tablet, t0 + MP_PROGNOSE_TAKT_MS - 1);
        assert_eq!(engine.mp_prognose_ms, t0, "innerhalb des Takts nichts");
        engine.mp_prognose_auffrischen(&cfg, &tablet, t0 + MP_PROGNOSE_TAKT_MS);
        assert_eq!(engine.mp_prognose_ms, t0 + MP_PROGNOSE_TAKT_MS);
        // Ein Altwert liegt vor; Meetingpoint aus → sofort geleert, kein
        // erstarrter Countdown.
        let jetzt = t0 + MP_PROGNOSE_TAKT_MS;
        tablet.set_mp_prognose(jetzt, [(7, (jetzt + 60_000, false))].into_iter().collect());
        cfg.meetingpoint.enabled = false;
        engine.mp_prognose_auffrischen(&cfg, &tablet, jetzt);
        assert_eq!(engine.mp_prognose_ms, 0);
        assert_eq!(tablet.mp_prognose(7, jetzt), None);
        // Prognose aus wirkt genauso.
        cfg.meetingpoint.enabled = true;
        cfg.prediction.enabled = false;
        tablet.set_mp_prognose(jetzt, [(7, (jetzt + 60_000, false))].into_iter().collect());
        engine.mp_prognose_ms = 1;
        engine.mp_prognose_auffrischen(&cfg, &tablet, jetzt);
        assert_eq!(tablet.mp_prognose(7, jetzt), None);
    }

    #[test]
    fn sched_takt_stempelt_nur_beim_senden() {
        // faellig() ist bewusst nicht seiteneffektfrei: zweimaliges Fragen im
        // selben Zyklus darf nicht zwei Nachrichten erzeugen.
        let mut takt = SchedTakt::neu();
        assert!(takt.faellig(100_000));
        assert!(
            !takt.faellig(100_000),
            "dieselbe Zeit sendet kein zweites Mal"
        );
    }

    use super::*;
    use crate::btp::model::{BtpMatch, BtpPlayer, Discipline, MatchResult, MatchStatus};

    // ── Turnierlogo im vollen `tset` ────────────────────────────────────────

    /// Baut einen vollen `tset` und legt das Logo der Konfiguration hinein —
    /// genau der Weg, den ein echter Zyklus nimmt. `build_tset` allein taugt
    /// dafür nicht: Es setzt die Logo-Felder hart auf leer und liest die
    /// Konfiguration nie (Review-Fund 18.08.2026).
    ///
    /// Liefert den Event-Block und die Marke zurück, die der Zyklus nach
    /// einem geglückten Push stempeln würde.
    fn tset_zyklus(
        engine: &mut PushTeil,
        logo: crate::config::LogoConfig,
        turnier: &str,
    ) -> (crate::badhub::payload::TsetEvent, Option<String>) {
        let config = AppConfig {
            tournament_logo: logo,
            ..Default::default()
        };
        let mut snap = snapshot();
        snap.tournament_name = turnier.to_string();
        let ctx = crate::badhub::payload::LivetickerContext::bare(&config);
        let mut update = diff(None, &snap, 1, &ctx);
        let marke = engine.logo_in_tset_legen(&mut update, &config);
        match update {
            Update::Full(msg) => (msg.event, marke),
            other => panic!("ein Diff gegen None muss einen vollen tset ergeben: {other:?}"),
        }
    }

    /// Ein Zyklus, dessen Push geglückt ist (Marke wird gestempelt).
    fn tset_zyklus_mit_erfolg(
        engine: &mut PushTeil,
        logo: crate::config::LogoConfig,
        turnier: &str,
    ) -> crate::badhub::payload::TsetEvent {
        let (event, marke) = tset_zyklus(engine, logo, turnier);
        engine.logo_stempeln(marke);
        event
    }

    fn logo(data: &str) -> crate::config::LogoConfig {
        crate::config::LogoConfig {
            data: data.into(),
            mime: "image/png".into(),
            background_color: "#112233".into(),
            ..Default::default()
        }
    }

    #[test]
    fn ein_gesetztes_turnierlogo_landet_im_ersten_tset() {
        // Der Gegenfall — den es bisher nirgends gab.
        let mut engine = PushTeil::new();
        let event = tset_zyklus_mit_erfolg(&mut engine, logo("AAAA"), "T");
        assert_eq!(event.tournament_logo.as_deref(), Some("AAAA"));
        assert_eq!(event.tournament_logo_mime.as_deref(), Some("image/png"));
        assert_eq!(
            event.tournament_logo_background_color.as_deref(),
            Some("#112233")
        );
    }

    #[test]
    fn ein_unveraendertes_logo_reist_kein_zweites_mal_mit() {
        // Der Kern der Ersparnis: Bis zu 2,7 MB Base64 in jedem vollen
        // `tset` — mindestens minütlich, bei vielen Feldern alle paar
        // Sekunden. badhub behält den Stand, wenn das Feld FEHLT.
        let mut engine = PushTeil::new();
        tset_zyklus_mit_erfolg(&mut engine, logo("AAAA"), "T");
        let (event, marke) = tset_zyklus(&mut engine, logo("AAAA"), "T");
        assert!(
            event.tournament_logo.is_none(),
            "unverändert ⇒ Feld weglassen (heißt für badhub „unverändert\")"
        );
        assert!(event.tournament_logo_mime.is_none());
        assert!(event.tournament_logo_background_color.is_none());
        assert!(marke.is_none(), "ohne Mitgabe gibt es nichts zu stempeln");
    }

    #[test]
    fn ein_geaendertes_logo_reist_wieder_mit() {
        let mut engine = PushTeil::new();
        tset_zyklus_mit_erfolg(&mut engine, logo("AAAA"), "T");
        let (event, _) = tset_zyklus(&mut engine, logo("BBBB"), "T");
        assert_eq!(event.tournament_logo.as_deref(), Some("BBBB"));
    }

    #[test]
    fn ein_entferntes_logo_reist_als_leeres_feld_mit() {
        // Löschen muss ausdrücklich gesagt werden: `""`. Und zwar in allen
        // drei Feldern — „Logo entfernen" im Setup räumt die Hintergrundfarbe
        // nicht mit ab, sie stünde sonst als „Farbe ohne Logo" bei badhub.
        let mut engine = PushTeil::new();
        tset_zyklus_mit_erfolg(&mut engine, logo("AAAA"), "T");
        let (event, _) = tset_zyklus(
            &mut engine,
            crate::config::LogoConfig {
                data: String::new(),
                mime: String::new(),
                background_color: "#112233".into(),
                ..Default::default()
            },
            "T",
        );
        assert_eq!(event.tournament_logo.as_deref(), Some(""));
        assert_eq!(event.tournament_logo_mime.as_deref(), Some(""));
        assert_eq!(event.tournament_logo_background_color.as_deref(), Some(""));
    }

    #[test]
    fn ein_neues_turnier_bekommt_das_logo_erneut() {
        // badhub hält den Snapshot je `tournament_key`. Ein Turnierwechsel
        // heißt: dort liegt noch kein Logo, das „unverändert" bleiben könnte.
        let mut engine = PushTeil::new();
        tset_zyklus_mit_erfolg(&mut engine, logo("AAAA"), "Frühjahrs-Cup");
        let (event, _) = tset_zyklus(&mut engine, logo("AAAA"), "Herbst-Cup");
        assert_eq!(
            event.tournament_logo.as_deref(),
            Some("AAAA"),
            "anderes Turnier ⇒ Logo erneut mitgeben"
        );
    }

    #[test]
    fn nach_der_auffrischungsfrist_reist_das_logo_erneut_mit() {
        // Sicherheitsnetz: Geht badhubs Snapshot verloren (Datenbank
        // zurückgesetzt, Turnier neu angelegt), stünde der Liveticker sonst
        // bis zum Neustart der App ohne Logo da.
        let mut engine = PushTeil::new();
        tset_zyklus_mit_erfolg(&mut engine, logo("AAAA"), "T");
        let (event, _) = tset_zyklus(&mut engine, logo("AAAA"), "T");
        assert!(event.tournament_logo.is_none(), "frisch gestempelt");

        // Die Uhr zurückdrehen, statt zu warten.
        if let Some((zeit, _)) = &mut engine.logo_gesendet {
            *zeit = Instant::now()
                .checked_sub(LOGO_AUFFRISCHUNG + Duration::from_secs(1))
                .expect("Zeitpunkt liegt im darstellbaren Bereich");
        }
        let (event, _) = tset_zyklus(&mut engine, logo("AAAA"), "T");
        assert_eq!(
            event.tournament_logo.as_deref(),
            Some("AAAA"),
            "nach der Frist wieder mitgeben"
        );
    }

    #[test]
    fn ein_fehlgeschlagener_push_stempelt_die_marke_nicht() {
        // Sonst hielte bts-light das Logo für übertragen, obwohl badhub es
        // nie bekommen hat — und ließe es ab dann weg.
        let mut engine = PushTeil::new();
        let (event, _marke) = tset_zyklus(&mut engine, logo("AAAA"), "T");
        assert_eq!(event.tournament_logo.as_deref(), Some("AAAA"));
        // Kein `logo_stempeln` — der Push ist fehlgeschlagen.
        let (event, _) = tset_zyklus(&mut engine, logo("AAAA"), "T");
        assert_eq!(
            event.tournament_logo.as_deref(),
            Some("AAAA"),
            "nach einem Fehlschlag muss das Logo erneut mitreisen"
        );
    }

    #[test]
    fn ein_tupdate_traegt_nie_ein_logo() {
        // Nur der volle `tset` hat einen Event-Block; ein `tupdate_match`
        // patcht bei badhub allein das Match-Element.
        let engine = PushTeil::new();
        let config = AppConfig {
            tournament_logo: logo("AAAA"),
            ..Default::default()
        };
        let mut update = Update::None;
        assert!(engine.logo_in_tset_legen(&mut update, &config).is_none());
    }

    fn snapshot() -> BtpSnapshot {
        BtpSnapshot {
            tournament_name: "T".to_string(),
            rest_minutes: None,
            courts: Vec::new(),
            locations: Vec::new(),
            court_infos: Vec::new(),
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
            matches: vec![BtpMatch {
                event_name: String::new(),
                display_order: None,
                highlight: 0,
                shuttles: 0,
                from1: None,
                from2: None,
                id: 1,
                draw_id: 1,
                planning_id: 1001,
                draw_name: "HE".to_string(),
                discipline: Discipline::MensSingles,
                class_label: String::new(),
                round_name: "G1".to_string(),
                match_num: Some(1),
                planned_time: None,
                team1: vec![BtpPlayer {
                    id: 0,
                    name: "A".to_string(),
                    first: String::new(),
                    last: "A".to_string(),
                    member_id: None,
                    nationality: None,
                    club: None,
                }],
                team2: vec![BtpPlayer {
                    id: 0,
                    name: "B".to_string(),
                    first: String::new(),
                    last: "B".to_string(),
                    member_id: None,
                    nationality: None,
                    club: None,
                }],
                entry1_id: 0,
                entry2_id: 0,
                court: Some("1".to_string()),
                court_id: None,
                location_id: None,
                sets: vec![(5, 3)],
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
                scoring: crate::btp::model::ScoringFormat::default(),
                team1_seed: None,
                team2_seed: None,
            }],
        }
    }

    #[test]
    fn first_plan_is_always_full() {
        let engine = PushTeil::new();
        assert!(matches!(
            engine.plan(
                &snapshot(),
                &crate::badhub::payload::LivetickerContext::bare(&AppConfig::default())
            ),
            Update::Full(_)
        ));
    }

    #[test]
    fn unchanged_snapshot_after_success_plans_nothing() {
        let mut engine = PushTeil::new();
        engine.on_success(snapshot());
        assert!(matches!(
            engine.plan(
                &snapshot(),
                &crate::badhub::payload::LivetickerContext::bare(&AppConfig::default())
            ),
            Update::None
        ));
    }

    #[test]
    fn after_failure_next_plan_is_full_again() {
        let mut engine = PushTeil::new();
        engine.on_success(snapshot());
        // Ohne Fehler wäre ein unveränderter Snapshot ein No-op …
        assert!(matches!(
            engine.plan(
                &snapshot(),
                &crate::badhub::payload::LivetickerContext::bare(&AppConfig::default())
            ),
            Update::None
        ));
        // … nach einem Push-Fehler aber wird wieder voll gesendet.
        engine.on_failure();
        assert!(matches!(
            engine.plan(
                &snapshot(),
                &crate::badhub::payload::LivetickerContext::bare(&AppConfig::default())
            ),
            Update::Full(_)
        ));
    }

    #[test]
    fn heartbeat_due_until_a_push_happened() {
        let mut engine = PushTeil::new();
        // Noch nie gepusht → Heartbeat fällig.
        assert!(engine.heartbeat_due());
        // Direkt nach einem Push → noch kein Heartbeat fällig.
        engine.last_push_at = Some(Instant::now());
        assert!(!engine.heartbeat_due());
    }

    // ───────────────────────── Auto-Feldvergabe ─────────────────────────

    use crate::btp::model::{BtpCourt, BtpLocation};
    use crate::config::AutoAssignConfig;
    use crate::tablet::state::{PreparationCall, TabletState};

    fn player(n: &str) -> BtpPlayer {
        BtpPlayer {
            id: 0,
            name: n.to_string(),
            first: String::new(),
            last: n.to_string(),
            member_id: None,
            nationality: None,
            club: None,
        }
    }

    /// Match mit Status/Feld/Halle-unabhängig; Scheduled = spielbereit.
    fn ready_match(id: i64, num: i64) -> BtpMatch {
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
            match_num: Some(num),
            planned_time: None,
            team1: vec![player("A")],
            team2: vec![player("B")],
            entry1_id: 0,
            entry2_id: 0,
            court: None,
            court_id: None,
            location_id: None,
            sets: Vec::new(),
            winner: None,
            result: MatchResult::Normal,
            status: MatchStatus::Scheduled,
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

    fn court(id: i64, location_id: Option<i64>) -> BtpCourt {
        BtpCourt {
            id,
            name: id.to_string(),
            location_id,
            sort_order: id,
        }
    }

    fn snap_with(
        courts: Vec<BtpCourt>,
        matches: Vec<BtpMatch>,
        locs: Vec<BtpLocation>,
    ) -> BtpSnapshot {
        BtpSnapshot {
            tournament_name: "T".to_string(),
            rest_minutes: None,
            courts: Vec::new(),
            locations: locs,
            court_infos: courts,
            matches,
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        }
    }

    fn cfg_auto(enabled: bool, wait_minutes: f64) -> AppConfig {
        AppConfig {
            auto_assign: AutoAssignConfig {
                enabled,
                wait_minutes,
                pause_minutes: 0.0,
                active_hall: String::new(),
                rule_hall_replaces_call: false,
            },
            ..AppConfig::default()
        }
    }

    /// „BTP nur lesen“: Die Auto-Vergabe plant nichts und reserviert kein
    /// Feld lokal — es gäbe keinen Write, der die Reservierung einlöst.
    #[test]
    fn auto_assign_bei_nur_lesen_plant_nichts() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        let mut cfg = cfg_auto(true, 0.0);
        cfg.btp_nur_lesen = true;
        let (courts, matches) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(courts.is_empty() && matches.is_empty());
        assert!(engine.pending_auto.is_empty(), "keine Vormerkung");
    }

    #[test]
    fn auto_assign_fills_free_court_with_ready_match() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        // wait=0 → sofort belegen.
        let (courts, matches) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].court_id, 1);
        assert_eq!(courts[0].match_id, Some(7));
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].match_id, 7);
        assert_eq!(matches[0].court_id, 1);
    }

    /// „BTP nur lesen“: Ein alter Nachschub-Eintrag (etwa aus einem früheren
    /// Turnier) wird nicht abgearbeitet — kein Versuch, kein Takt-Stempel,
    /// der Eintrag bleibt liegen.
    #[tokio::test]
    async fn nur_lesen_arbeitet_alten_nachschub_nicht_ab() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let dir = tempfile::tempdir().unwrap();
        tablet.set_btp_retry_path(dir.path().join("btp-retry.json"));
        tablet.queue_btp_retry(upd(7, None), now_ms());
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        let cfg = AppConfig {
            btp_nur_lesen: true,
            ..AppConfig::default()
        };
        engine.flush_btp_retries(&cfg, &tablet, &snap).await;
        assert!(engine.last_btp_retry_flush.is_none(), "kein Versuch");
        assert!(tablet.btp_retry_pending(7), "Eintrag bleibt liegen");
    }

    #[test]
    fn highlight_desired_only_callable_scheduled_matches() {
        // P1: nur gerufene Spiele, die noch Scheduled sind + Paarung steht.
        let mut on_court = ready_match(8, 2);
        on_court.status = MatchStatus::OnCourt;
        on_court.court_id = Some(1);
        let snap = snap_with(Vec::new(), vec![ready_match(7, 1), on_court], Vec::new());
        let calls = vec![
            PreparationCall {
                match_id: 7,
                location_id: None,
                called_at_ms: 0,
            }, // Scheduled → dabei
            PreparationCall {
                match_id: 8,
                location_id: None,
                called_at_ms: 0,
            }, // aufs Feld gerufen → raus (Highlight:0)
            PreparationCall {
                match_id: 99,
                location_id: None,
                called_at_ms: 0,
            }, // nicht im Snapshot → raus
        ];
        assert_eq!(
            highlight_desired(&calls, &HashSet::new(), &HashSet::new(), &snap),
            HashSet::from([7])
        );
    }

    /// ADR 0056: Ein gerufenes Spiel mit **Handfarbe** bekommt kein Gelb —
    /// es sei denn, wir haben es selbst markiert (dann bleibt es gewünscht,
    /// auch wenn die Turnierleitung inzwischen umgefärbt oder auf „keine"
    /// gestellt hat — sonst schriebe jeder Zyklus erneut Gelb darüber).
    #[test]
    fn highlight_desired_leaves_hand_coloured_matches_alone() {
        let mut orange = ready_match(7, 1);
        orange.highlight = 3;
        let mut umgefaerbt = ready_match(8, 2);
        umgefaerbt.highlight = 2;
        let keine = ready_match(9, 3); // von uns markiert, TL stellte „keine"
        let snap = snap_with(Vec::new(), vec![orange, umgefaerbt, keine], Vec::new());
        let call = |id| PreparationCall {
            match_id: id,
            location_id: None,
            called_at_ms: 0,
        };
        let calls = vec![call(7), call(8), call(9)];
        let written = HashSet::from([8, 9]);
        assert_eq!(
            highlight_desired(&calls, &written, &HashSet::new(), &snap),
            HashSet::from([8, 9]),
            "7 trägt Orange von Hand → nicht gewünscht; 8/9 sind unsere"
        );
    }

    /// ADR 0056, Review-Fund: Ein von Hand auf „keine" gestelltes gerufenes
    /// Spiel (Hand-Marke, Farbe 0, nicht von uns markiert) bleibt „keine" —
    /// sonst würde es im nächsten Zyklus wieder gelb, und die Turnierleitung
    /// könnte die Farbe nie loswerden.
    #[test]
    fn highlight_desired_respects_a_hand_set_none() {
        let snap = snap_with(
            Vec::new(),
            vec![ready_match(7, 1), ready_match(8, 2)],
            Vec::new(),
        );
        let call = |id| PreparationCall {
            match_id: id,
            location_id: None,
            called_at_ms: 0,
        };
        let calls = vec![call(7), call(8)];
        let by_hand = HashSet::from([7]);
        assert_eq!(
            highlight_desired(&calls, &HashSet::new(), &by_hand, &snap),
            HashSet::from([8]),
            "7 wurde von Hand auf keine Farbe gestellt → kein Gelb; 8 normal"
        );
    }

    /// ADR 0056, Review-Fund: Nach einem Neustart des Syncs ist `written`
    /// leer. Gelb an einem gerufenen Spiel gilt trotzdem als Aufrufmarke —
    /// sonst bliebe eigenes Gelb nach jedem „Speichern" der Einstellungen
    /// für immer stehen. Hand-Gelb wird damit bewusst mitgelöscht.
    #[test]
    fn highlight_desired_treats_yellow_on_called_matches_as_ours() {
        let mut gelb = ready_match(7, 1);
        gelb.highlight = crate::btp::proto::HIGHLIGHT_PREP_CALL;
        let snap = snap_with(Vec::new(), vec![gelb], Vec::new());
        let calls = vec![PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        }];
        let desired = highlight_desired(&calls, &HashSet::new(), &HashSet::new(), &snap);
        assert_eq!(desired, HashSet::from([7]));
        // Kein Write nötig (steht schon auf Gelb) — nur der Merkbestand
        // nimmt es auf …
        let entries = highlight_entries(&desired, &HashSet::new(), &snap);
        assert!(entries.is_empty(), "schon gelb → kein Write: {entries:?}");
        // … und am Aufruf-Ende wird es gelöscht, weil es als unseres gilt.
        let entries = highlight_entries(&HashSet::new(), &desired, &snap);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.match_id, e.highlight))
                .collect::<Vec<_>>(),
            vec![(7, 0)]
        );
    }

    #[test]
    fn highlight_entries_only_the_diff() {
        let mut neun = ready_match(9, 3);
        neun.highlight = crate::btp::proto::HIGHLIGHT_PREP_CALL; // unser Gelb
        let snap = snap_with(
            Vec::new(),
            vec![ready_match(7, 1), ready_match(8, 2), neun],
            Vec::new(),
        );
        // 7 neu gerufen (→ 1), 9 nicht mehr gerufen (→ 0), 8 unverändert.
        let desired = HashSet::from([7, 8]);
        let written = HashSet::from([8, 9]);
        let entries = highlight_entries(&desired, &written, &snap);
        let mut got: Vec<(i64, u8)> = entries.iter().map(|e| (e.match_id, e.highlight)).collect();
        got.sort();
        assert_eq!(got, vec![(7, 1), (9, 0)]);
        // Identität (Draw/Planning) aus dem Snapshot mitgegeben.
        let e7 = entries.iter().find(|e| e.match_id == 7).unwrap();
        assert_eq!((e7.draw_id, e7.planning_id), (1, 1007));
    }

    /// ADR 0056: Am Aufruf-Ende wird nur **unser Gelb** gelöscht. Eine
    /// andere Farbe (jemand hat das gerufene Spiel umgefärbt) bleibt stehen,
    /// und ein schon leeres Spiel braucht keinen Write.
    #[test]
    fn highlight_entries_do_not_clear_hand_colours_at_call_end() {
        let mut lila = ready_match(9, 3);
        lila.highlight = 6;
        let leer = ready_match(10, 4);
        let snap = snap_with(Vec::new(), vec![lila, leer], Vec::new());
        let desired = HashSet::new();
        let written = HashSet::from([9, 10]);
        let entries = highlight_entries(&desired, &written, &snap);
        assert!(
            entries.is_empty(),
            "Lila bleibt, leer bleibt leer: {entries:?}"
        );
    }

    #[test]
    fn auto_assign_disabled_assigns_nothing_but_tracks_free() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        let (courts, _) = engine.auto_assign(&cfg_auto(false, 0.0), &snap, &tablet);
        assert!(courts.is_empty());
        // Frei-seit wird trotzdem gepflegt (für den Wartezeit-Start).
        assert!(engine.court_free_since.contains_key(&1));
    }

    #[test]
    fn the_tournament_desk_can_pause_the_automatic_assignment_at_once() {
        // Während die Turnierleitung von Hand umsortiert, soll die Automatik
        // nicht dazwischenfunken. Der Schalter muss SOFORT wirken: Der
        // Sync-Lauf bekommt seine Konfiguration einmal beim Start und liest
        // sie nie neu — eine Änderung an der Datei bliebe wirkungslos.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());

        tablet.set_auto_assign_paused(true);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(courts.is_empty(), "pausiert vergibt die Automatik nichts");

        tablet.set_auto_assign_paused(false);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1, "und danach wieder");
    }

    #[test]
    fn auto_assign_skips_a_court_someone_just_claimed_by_hand() {
        // Die Turnierleitung hat gerade ein Spiel auf Feld 1 geschrieben,
        // BTP hat es aber noch nicht zurückgemeldet. Ohne Rücksicht auf die
        // Reservierung legte die Automatik im selben Takt ein zweites Spiel
        // auf dasselbe Feld.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.try_reserve_court(1, 99, now_ms());
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(
            courts.is_empty(),
            "das von Hand belegte Feld bleibt der Automatik verschlossen"
        );
    }

    #[test]
    fn auto_assign_skips_locked_court() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_court_locked(1, true);
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(courts.is_empty());
    }

    #[test]
    fn exclusion_wird_bei_spielende_automatisch_entfernt() {
        // Spec `feldvergabe-ausnahme`: Sobald ein ausgenommenes Match
        // `Finished` ist, verschwindet die Ausnahme von selbst — sonst
        // bliebe die Datei über das Turnierende hinaus voll.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_auto_assign_excluded(7, true);
        tablet.set_auto_assign_excluded(8, true);

        // Match 7 ist beendet, Match 8 läuft noch.
        let snap = snap_with(
            Vec::new(),
            vec![
                finished_named(7, 0, "A", "B"),
                oncourt_named(8, 1, "C", "D"),
            ],
            Vec::new(),
        );
        engine.reconcile_auto_assign_exclusions(&tablet, &snap);
        assert!(
            !tablet.auto_assign_excluded(7),
            "beendetes Match aufgeräumt"
        );
        assert!(
            tablet.auto_assign_excluded(8),
            "laufendes Match bleibt ausgenommen"
        );

        // Match 8 verschwindet ganz aus dem Snapshot (z. B. gelöscht) —
        // auch das räumt auf.
        let snap = snap_with(Vec::new(), vec![finished_named(7, 0, "A", "B")], Vec::new());
        engine.reconcile_auto_assign_exclusions(&tablet, &snap);
        assert!(!tablet.auto_assign_excluded(8));
    }

    #[test]
    fn queue_order_wird_bei_spielende_automatisch_entfernt() {
        // Spec `spielliste-manuelle-reihenfolge`, Blocker 3: ein Match
        // verlässt den Präfix automatisch, sobald es beendet ist oder aus
        // dem Snapshot verschwindet.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.queue_order_store().reorder(&[7, 8], 7, Some(8));
        assert_eq!(tablet.queue_order_store().rank(7), Some(0));

        let snap = snap_with(
            Vec::new(),
            vec![
                finished_named(7, 0, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            Vec::new(),
        );
        engine.reconcile_queue_order(&tablet, &snap);
        assert_eq!(
            tablet.queue_order_store().rank(7),
            None,
            "beendetes Match aufgeräumt"
        );

        // Match 8 verschwindet ganz aus dem Snapshot.
        let snap = snap_with(Vec::new(), Vec::new(), Vec::new());
        engine.reconcile_queue_order(&tablet, &snap);
        assert_eq!(tablet.queue_order_store().rank(8), None);
    }

    #[test]
    fn reconcile_queue_order_behaelt_ein_offenes_spiel_im_praefix() {
        // ADR 0053: Ein umsortiertes offenes Spiel muss den nächsten
        // Sync-Takt überleben.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.queue_order_store().reorder(&[7, 8], 8, Some(7));
        assert_eq!(tablet.queue_order_store().rank(8), Some(0));

        let mut offen = ready_named(8, None, "C", "D");
        offen.team1 = Vec::new();
        offen.team2 = Vec::new();
        let snap = snap_with(
            Vec::new(),
            vec![ready_named(7, None, "A", "B"), offen],
            Vec::new(),
        );
        engine.reconcile_queue_order(&tablet, &snap);

        assert_eq!(
            tablet.queue_order_store().rank(8),
            Some(0),
            "das offene Spiel behält seinen Rang"
        );
    }

    #[test]
    fn reconcile_queue_order_wirft_ein_vergebenes_spiel_weiterhin_heraus() {
        // Gegenprobe zur Öffnung: Der Lebenszyklus bleibt, wie er war.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.queue_order_store().reorder(&[7, 8], 7, Some(8));
        assert_eq!(tablet.queue_order_store().rank(7), Some(0));

        let snap = snap_with(
            Vec::new(),
            vec![
                oncourt_named(7, 1, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            Vec::new(),
        );
        engine.reconcile_queue_order(&tablet, &snap);

        assert_eq!(
            tablet.queue_order_store().rank(7),
            None,
            "wer auf dem Feld steht, gehört nicht mehr in die Warteliste"
        );
    }

    fn zwei_hallen() -> Vec<crate::btp::model::BtpLocation> {
        vec![
            crate::btp::model::BtpLocation {
                id: 1,
                name: "Halle A".to_string(),
            },
            crate::btp::model::BtpLocation {
                id: 2,
                name: "Halle B".to_string(),
            },
        ]
    }

    #[test]
    fn die_vorverteilung_fuellt_das_fenster_im_feld_verhaeltnis() {
        // Spec `hallen-vorverteilung` (E6/B5): 2:1 entsperrte Felder,
        // x = 6 → die vordersten sechs Spiele ohne Halle bekommen
        // A, A, B, A, A, B; dahinter bleibt es leer. Zweiter Lauf: nichts.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut cfg = AppConfig::default();
        cfg.hall_prefill.enabled = true;
        cfg.hall_prefill.window = 6;
        let matches: Vec<BtpMatch> = (1..=8)
            .map(|i| ready_named(i, None, &format!("S{i}"), &format!("T{i}")))
            .collect();
        let snap = snap_with(
            vec![court(1, Some(1)), court(2, Some(1)), court(3, Some(2))],
            matches,
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&cfg, &snap, &tablet);
        let store = tablet.auto_hall_store();
        assert_eq!(store.hall(1).as_deref(), Some("Halle A"));
        assert_eq!(store.hall(2).as_deref(), Some("Halle A"));
        assert_eq!(store.hall(3).as_deref(), Some("Halle B"));
        assert_eq!(store.hall(4).as_deref(), Some("Halle A"));
        assert_eq!(store.hall(6).as_deref(), Some("Halle B"));
        assert_eq!(store.hall(7), None, "hinter dem Fenster");

        let g = store.generation();
        engine.reconcile_auto_halls(&cfg, &snap, &tablet);
        assert_eq!(store.generation(), g, "idempotent — keine Revisions-Flut");
    }

    #[test]
    fn schalter_aus_verteilt_nichts_raeumt_aber_auf() {
        // B2/E10: Ausschalten lässt Verteiltes stehen — aber verschwundene
        // Spiele werden weiter aufgeräumt.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle A".into()), (99, "Halle A".into())]);
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&AppConfig::default(), &snap, &tablet);
        let store = tablet.auto_hall_store();
        assert_eq!(store.hall(7).as_deref(), Some("Halle A"), "Bestand bleibt");
        assert_eq!(store.hall(99), None, "verschwundenes Spiel geräumt");
        assert_eq!(store.hall(8), None, "Schalter aus: nichts Neues");
    }

    #[test]
    fn eine_komplett_gesperrte_halle_behaelt_ihre_zuordnungen() {
        // Review 2026-08-16 (bestätigt): E12 gilt nur für Hallen, die es
        // nicht mehr GIBT — eine vorübergehend komplett gesperrte Halle
        // (Mittagspause) darf den Bestand nicht räumen (E11/B2: „fest =
        // fest"); sie bekommt nur nichts Neues.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle B".into())]);
        tablet.set_court_locked(3, true); // das einzige B-Feld gesperrt
        let mut cfg = AppConfig::default();
        cfg.hall_prefill.enabled = true;
        cfg.hall_prefill.window = 2;
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&cfg, &snap, &tablet);
        assert_eq!(
            tablet.auto_hall_store().hall(7).as_deref(),
            Some("Halle B"),
            "Bestand bleibt trotz Voll-Sperre"
        );
        assert_eq!(
            tablet.auto_hall_store().hall(8).as_deref(),
            Some("Halle A"),
            "Neues geht nur in die bespielbare Halle"
        );
    }

    #[test]
    fn eine_spaeter_greifende_regel_verdraengt_die_auto_halle() {
        // Review 2026-08-16 (bestätigt): Entsteht NACH der Vorverteilung
        // eine höherrangige Quelle (Disziplin-Regel, BTP-Ort), muss der
        // überschattete Auto-Eintrag weg — sonst zeigte der
        // Liveticker-Stempel (Kaskade Aufruf > Hand > Auto, ohne
        // Regel/BTP) eine andere Halle als TL-Web und Vergabe.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle A".into())]);
        let mut cfg = AppConfig::default();
        cfg.discipline_hall_rules
            .push(crate::config::DisciplineHallRule {
                event_name: String::new(),
                discipline: "mens_singles".to_string(),
                draw_name: String::new(),
                hall: "Halle B".to_string(),
            });
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![ready_named(7, None, "A", "B")],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&cfg, &snap, &tablet);
        assert_eq!(
            tablet.auto_hall_store().hall(7),
            None,
            "die Regel überschattet — der Auto-Eintrag ist geräumt"
        );
    }

    #[test]
    fn transient_leere_teams_loeschen_keinen_auto_eintrag() {
        // Review 2026-08-16 (plausibel): Bei einer Ergebnis-Korrektur kann
        // BTP einen Abruf lang leere Teamlisten liefern — der Eintrag darf
        // dann nicht wegfliegen und beim nächsten Poll in einer ANDEREN
        // Halle landen (B2). Nur Status-Wechsel/Verschwinden räumen.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle B".into())]);
        let mut flackernd = ready_named(7, None, "A", "B");
        flackernd.team2 = Vec::new();
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![flackernd],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&AppConfig::default(), &snap, &tablet);
        assert_eq!(
            tablet.auto_hall_store().hall(7).as_deref(),
            Some("Halle B"),
            "Team-Flackern räumt nicht"
        );
    }

    #[test]
    fn eine_aktive_halle_stoppt_die_verteilung_und_raeumt_den_bestand() {
        // E2: Tages-Halle gesetzt → keine Vorverteilung. Review-Befund
        // 2026-08-16 (bestätigt): Auch BESTEHENDE Auto-Zuordnungen müssen
        // dann weg — die Vergabe bedient nur noch die aktive Halle, ein
        // nach „Halle B" versprochenes Spiel würde sonst still verhungern
        // (Bindung ohne bedienbare Felder), bis jemand von Hand eingreift.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle B".into())]);
        let mut cfg = AppConfig::default();
        cfg.hall_prefill.enabled = true;
        cfg.auto_assign.active_hall = "Halle A".to_string();
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&cfg, &snap, &tablet);
        assert_eq!(
            tablet.auto_hall_store().hall(7),
            None,
            "stale Auto-Versprechen geräumt — Spiel 7 ist wieder frei vergebbar"
        );
        assert_eq!(tablet.auto_hall_store().hall(8), None, "nichts Neues");
    }

    #[test]
    fn ein_aufruf_raeumt_den_auto_eintrag() {
        // E3 (Sicherheitsnetz im Reconcile): Ein gerufenes Spiel verliert
        // seine Auto-Halle — der Aufruf ist die frischere Entscheidung.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle B".into())]);
        tablet.add_preparation_call(crate::tablet::state::PreparationCall {
            match_id: 7,
            location_id: Some(1),
            called_at_ms: 1_000,
        });
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![ready_named(7, None, "A", "B")],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&AppConfig::default(), &snap, &tablet);
        assert_eq!(tablet.auto_hall_store().hall(7), None);
    }

    #[test]
    fn eine_verschwundene_halle_wird_im_selben_lauf_neu_verteilt() {
        // E12: Zuordnung auf eine Halle ohne Felder → verwerfen und im
        // selben Lauf neu verteilen.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.auto_hall_store().set_tournament("T"); // wie der Snapshot
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle C".into())]);
        let mut cfg = AppConfig::default();
        cfg.hall_prefill.enabled = true;
        cfg.hall_prefill.window = 2;
        let snap = snap_with(
            vec![court(1, Some(1)), court(3, Some(2))],
            vec![ready_named(7, None, "A", "B")],
            zwei_hallen(),
        );
        engine.reconcile_auto_halls(&cfg, &snap, &tablet);
        let hall = tablet.auto_hall_store().hall(7);
        assert!(
            hall.as_deref() == Some("Halle A") || hall.as_deref() == Some("Halle B"),
            "neu verteilt statt Geisterhalle: {hall:?}"
        );
    }

    #[test]
    fn eine_hand_halle_bindet_die_automatische_vergabe() {
        // ADR 0030: Ein Spiel mit Hand-Halle B bekommt kein Feld in Halle A
        // — auch wenn dort eines frei ist und die aktive Halle A wäre.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_manual_hall(7, "Halle B");
        let snap = snap_with(
            vec![court(1, Some(1))],
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            zwei_hallen(),
        );
        let mut cfg = cfg_auto(true, 0.0);
        cfg.auto_assign.active_hall = "Halle A".to_string();
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(
            courts[0].match_id,
            Some(8),
            "das hallen-gebundene Spiel 7 wird übersprungen"
        );
    }

    #[test]
    fn eine_auto_halle_ersetzt_den_aufruf_und_bindet() {
        // ADR 0030: Im Aufruf-Pflicht-Modus (Mehr-Hallen ohne aktive Halle)
        // wird ein AUTO-vorverteiltes Spiel ohne Aufruf vergeben — aber nur
        // in SEINER Halle; ein Spiel ohne Halle braucht weiter den Aufruf.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet
            .auto_hall_store()
            .insert_many(&[(7, "Halle B".into())]);
        let snap = snap_with(
            vec![court(1, Some(1)), court(2, Some(2))],
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            zwei_hallen(),
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1, "nur das vorverteilte Spiel geht aufs Feld");
        assert_eq!(courts[0].court_id, 2, "und zwar in SEINE Halle B");
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn im_ein_hallen_turnier_blockiert_ein_hallenname_nichts() {
        // Der multi_hall-Guard: Bei Ein-Hallen-Turnieren ist der
        // Feld-Hallenname leer — ein (versehentlich) gesetzter Hallenname
        // am Spiel darf die Vergabe nicht lahmlegen.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_manual_hall(7, "Halle X");
        let snap = snap_with(
            vec![court(1, None)],
            vec![ready_named(7, None, "A", "B")],
            Vec::new(),
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn der_e4_stempel_traegt_die_halle_des_felds() {
        // Spec `tl-sicht-feinschliff` A1.7 / ADR 0036: Die Halle kommt aus
        // dem Snapshot in den Messwert — sonst wäre sie zur Auswertungszeit
        // nicht mehr auflösbar, weil BTP beendete Spiele vom Feld nimmt.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, Some(1)), court(2, Some(2))],
            vec![oncourt_named(7, 1, "A", "B"), oncourt_named(8, 2, "C", "D")],
            vec![
                BtpLocation {
                    id: 1,
                    name: "Halle A".to_string(),
                },
                BtpLocation {
                    id: 2,
                    name: "Halle B".to_string(),
                },
            ],
        );

        engine.reconcile_match_times(&tablet, &snap, 1_000);

        assert_eq!(tablet.match_times_store().entry(7).unwrap().hall, "Halle A");
        assert_eq!(tablet.match_times_store().entry(8).unwrap().hall, "Halle B");
    }

    #[test]
    fn ein_ein_hallen_turnier_stempelt_keine_halle() {
        // Ohne zweite Halle gibt `court_location_name` bewusst einen leeren
        // String zurück — die Hallen-Achse wird dort gar nicht angeboten.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, Some(1))],
            vec![oncourt_named(7, 1, "A", "B")],
            vec![BtpLocation {
                id: 1,
                name: "Einzige Halle".to_string(),
            }],
        );

        engine.reconcile_match_times(&tablet, &snap, 1_000);

        assert_eq!(tablet.match_times_store().entry(7).unwrap().hall, "");
    }

    #[test]
    fn spielzeiten_stempel_folgen_dem_snapshot() {
        // Spec `spielzeiten-prognose` (E4): OnCourt stempelt genau einmal;
        // Finished zählt nie als Feldabnahme; erst drei aufeinanderfolgende
        // Snapshots „Scheduled ohne Feld" verwerfen den Stempel.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();

        let snap = snap_with(
            Vec::new(),
            vec![
                oncourt_named(7, 1, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            Vec::new(),
        );
        engine.reconcile_match_times(&tablet, &snap, 1_000);
        assert_eq!(tablet.match_times_store().first_assigned_ms(7), Some(1_000));
        assert_eq!(
            tablet.match_times_store().first_assigned_ms(8),
            None,
            "wartendes Spiel bekommt keinen Stempel"
        );

        // Finished zählt nie als Abnahme — auch nach drei Polls.
        let snap = snap_with(
            Vec::new(),
            vec![finished_named(7, 9_000, "A", "B")],
            Vec::new(),
        );
        for t in [2_000, 3_000, 4_000] {
            engine.reconcile_match_times(&tablet, &snap, t);
        }
        assert_eq!(tablet.match_times_store().first_assigned_ms(7), Some(1_000));

        // Zurück auf „Scheduled ohne Feld": nach drei Polls ist der
        // Stempel weg (bestätigte Abnahme, Spiel wird neu angesetzt).
        let snap = snap_with(Vec::new(), vec![ready_named(7, None, "A", "B")], Vec::new());
        for t in [5_000, 6_000, 7_000] {
            engine.reconcile_match_times(&tablet, &snap, t);
        }
        assert_eq!(tablet.match_times_store().first_assigned_ms(7), None);
    }

    #[test]
    fn der_erste_poll_bindet_den_zeiten_store_vor_dem_stempeln() {
        // Review 2026-08-16 (F4): reconcile_match_times läuft VOR
        // set_snapshot — der Stempel des ersten Polls muss die spätere
        // Turnier-Bindung überleben, statt als „fremdes Turnier" verworfen
        // zu werden.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(Vec::new(), vec![oncourt_named(7, 1, "A", "B")], Vec::new());
        engine.reconcile_match_times(&tablet, &snap, 1_000);
        assert_eq!(tablet.match_times_store().tournament(), "T");
        tablet.set_snapshot(snap);
        assert_eq!(
            tablet.match_times_store().first_assigned_ms(7),
            Some(1_000),
            "Bindung stand schon beim Stempeln"
        );
    }

    #[test]
    fn ein_in_btp_geloeschtes_ergebnis_raeumt_den_ende_stempel() {
        // Review 2026-08-16 (F3, Sync-Verdrahtung): Spiel läuft laut BTP
        // weiter, obwohl ein Ende gestempelt ist (Ergebnis in BTP
        // gelöscht) → nach 3 Polls ist der Stempel weg, der Bruttostart
        // bleibt.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(Vec::new(), vec![oncourt_named(7, 1, "A", "B")], Vec::new());
        engine.reconcile_match_times(&tablet, &snap, 1_000);
        tablet.match_times_store().stamp_finished(7, true, 9_000);
        for t in [2_000, 3_000, 4_000] {
            engine.reconcile_match_times(&tablet, &snap, t);
        }
        let e = tablet.match_times_store().entry(7).unwrap();
        assert_eq!(e.finished_ms, None);
        assert_eq!(e.first_assigned_ms, Some(1_000));
    }

    #[test]
    fn ein_hallenwechsel_laesst_die_reihenfolge_unangetastet() {
        // ADR 0026: Die Reihenfolge ist global — ein Hallenwechsel räumt
        // seit dem NICHTS mehr auf (früher fiel der Eintrag aus der alten
        // Halle heraus). Das Spiel behält seinen Platz.
        let engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.queue_order_store().reorder(&[7, 8], 7, Some(8));
        assert_eq!(tablet.queue_order_store().rank(7), Some(0));

        // Match 7 bekommt jetzt von Hand die Halle "Halle B".
        tablet.set_manual_hall(7, "Halle B");
        let snap = snap_with(
            Vec::new(),
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            vec![
                crate::btp::model::BtpLocation {
                    id: 1,
                    name: "Halle A".to_string(),
                },
                crate::btp::model::BtpLocation {
                    id: 2,
                    name: "Halle B".to_string(),
                },
            ],
        );
        engine.reconcile_queue_order(&tablet, &snap);
        assert_eq!(tablet.queue_order_store().rank(7), Some(0));
    }

    // ─────────── Strikter Meetingpoint-Modus (ADR 0073) ───────────

    fn cfg_strikt() -> AppConfig {
        let mut c = cfg_auto(true, 0.0);
        c.meetingpoint = crate::config::MeetingpointConfig {
            enabled: true,
            strict_auto_assign: true,
            ..Default::default()
        };
        c
    }

    fn checke_alle_ein(tablet: &TabletState, cfg: &AppConfig, match_id: i64) {
        for (seite, pos) in [(1u8, 0u8), (2, 0)] {
            crate::tablet::meetingpoint::checkin(
                tablet,
                &cfg.meetingpoint,
                &relay_proto::MpCheckinBody {
                    halle: String::new(),
                    match_id,
                    platz: relay_proto::MpPlatz::Spieler { seite, pos },
                    present: true,
                    ort: relay_proto::MpOrt::Meetingpoint,
                },
                1,
            )
            .unwrap();
        }
    }

    #[test]
    fn strikt_vergibt_nie_gerufene_spiele_nicht_und_warnt() {
        // AK 28.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        tablet.set_snapshot(snap.clone());
        let (courts, _) = engine.auto_assign(&cfg_strikt(), &snap, &tablet);
        assert!(courts.is_empty());
        assert!(
            tablet.mp_idle_since().is_some(),
            "Warnung: Feld frei, nichts bereit"
        );
        // Schalter aus → wie bisher (AK 33).
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
    }

    #[test]
    fn strikt_warnt_nicht_wenn_gar_nichts_zu_vergeben_ist() {
        // Turnierende: freies Feld, kein Spiel mehr — keine Meetingpoint-Warnung.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], Vec::new(), Vec::new());
        tablet.set_snapshot(snap.clone());
        engine.auto_assign(&cfg_strikt(), &snap, &tablet);
        assert!(tablet.mp_idle_since().is_none());
    }

    #[test]
    fn strikt_vergibt_erst_nach_dem_letzten_checkin() {
        // AK 29.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        tablet.set_snapshot(snap.clone());
        let cfg = cfg_strikt();
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        });
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(courts.is_empty(), "gerufen, aber noch niemand da");
        checke_alle_ein(&tablet, &cfg, 7);
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(7));
        assert!(tablet.mp_idle_since().is_none(), "Warnung erlischt");
    }

    #[test]
    fn strikt_haelt_das_wunschfeld_erst_ab_spielbereitschaft() {
        // AK 31: Das nicht eingecheckte Wunschspiel blockiert sein Feld nicht.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut zweites = ready_match(8, 2);
        zweites.team1 = vec![player("C")];
        zweites.team2 = vec![player("D")];
        let snap = snap_with(
            vec![court(3, None)],
            vec![ready_match(7, 1), zweites],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        let cfg = cfg_strikt();
        for id in [7, 8] {
            tablet.add_preparation_call(PreparationCall {
                match_id: id,
                location_id: None,
                called_at_ms: 0,
            });
        }
        tablet.set_wish_court(7, Some(3));
        checke_alle_ein(&tablet, &cfg, 8);
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(
            courts[0].match_id,
            Some(8),
            "Feld 3 geht an die bereite Partie"
        );
    }

    #[test]
    fn strikt_bindet_im_mehrhallenbetrieb_an_die_aufrufhalle() {
        // AK 30.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let locs = vec![
            BtpLocation {
                id: 1,
                name: "Halle A".into(),
            },
            BtpLocation {
                id: 2,
                name: "Halle B".into(),
            },
        ];
        let snap = snap_with(vec![court(5, Some(2))], vec![ready_match(7, 1)], locs);
        tablet.set_snapshot(snap.clone());
        let cfg = cfg_strikt();
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: Some(1),
            called_at_ms: 0,
        });
        let mut c = cfg.clone();
        c.meetingpoint.strict_auto_assign = true;
        let halle = "Halle A".to_string();
        crate::tablet::meetingpoint::checkin(
            &tablet,
            &c.meetingpoint,
            &relay_proto::MpCheckinBody {
                halle: halle.clone(),
                match_id: 7,
                platz: relay_proto::MpPlatz::Spieler { seite: 1, pos: 0 },
                present: true,
                ort: relay_proto::MpOrt::Meetingpoint,
            },
            1,
        )
        .unwrap();
        crate::tablet::meetingpoint::checkin(
            &tablet,
            &c.meetingpoint,
            &relay_proto::MpCheckinBody {
                halle,
                match_id: 7,
                platz: relay_proto::MpPlatz::Spieler { seite: 2, pos: 0 },
                present: true,
                ort: relay_proto::MpOrt::Meetingpoint,
            },
            1,
        )
        .unwrap();
        let (courts, _) = engine.auto_assign(&c, &snap, &tablet);
        assert!(
            courts.is_empty(),
            "bereit in Halle A, Feld steht in Halle B"
        );
    }

    #[test]
    fn die_zuteilung_beim_aufruf_reist_im_selben_zuweisungs_write_mit() {
        // ADR 0080: Die feste Zuteilung steht schon vor dem Feld fest und
        // reist mit der Feldzuweisung.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        snap.officials = vec![crate::btp::model::BtpOfficial {
            id: 100,
            name: "Richter".into(),
            first: String::new(),
            nationality: None,
        }];
        tablet.set_snapshot(snap.clone());
        let store = tablet.officials_store();
        store.set_enabled(true);
        store.set_rotation(true, false);
        store.set_tournament("T");
        store.sync_roster(&[100]);
        let cfg = {
            let mut c = cfg_auto(true, 0.0);
            c.meetingpoint.enabled = true;
            c
        };
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        });
        crate::tablet::meetingpoint::gerufene_besetzen(
            &tablet,
            &snap,
            crate::tablet::tl::heutiges_datum(now_ms()),
        );
        assert_eq!(store.assignment(7).sr, Some(100));
        let (_, matches) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(matches[0].officials, Some((100, 0)));
    }

    #[test]
    fn auto_assign_skips_excluded_match() {
        // Spec `feldvergabe-ausnahme`: ein ausgenommenes Match wird
        // übersprungen, auch wenn ein Feld frei ist und es sonst spielbereit
        // wäre.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_auto_assign_excluded(7, true);
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(
            courts.is_empty(),
            "ausgenommenes Match bleibt unberücksichtigt"
        );

        // Reaktiviert: wird beim nächsten Zyklus wieder berücksichtigt.
        tablet.set_auto_assign_excluded(7, false);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn auto_assign_waits_until_court_free_long_enough() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        // Erste Runde mit Wartezeit 5 min: gerade erst frei → noch nichts.
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 5.0), &snap, &tablet);
        assert!(courts.is_empty());
        // Frei-seit künstlich 6 min in die Vergangenheit → jetzt belegen.
        let old = now_ms().saturating_sub(6 * 60_000);
        engine.court_free_since.insert(1, old);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 5.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn auto_assign_no_double_assign_one_match_two_courts() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None), court(2, None)],
            vec![ready_match(7, 1)],
            Vec::new(),
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        // Nur ein Feld belegt – das eine Match nicht doppelt.
        assert_eq!(courts.len(), 1);
    }

    #[test]
    fn auto_assign_does_not_rebook_match_until_btp_confirms() {
        // Regression (HIGH): schreibt der BTP-Write langsam, zeigt der nächste
        // Poll das Match noch als Scheduled und das Feld noch frei. Die
        // Zuweisung darf NICHT ein zweites Mal (auf ein anderes Feld) erfolgen.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None), court(2, None)],
            vec![ready_match(7, 1)],
            Vec::new(),
        );
        let cfg = cfg_auto(true, 0.0);
        let (first, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(first.len(), 1, "erste Runde: ein Feld belegt");
        // Zweite Runde mit UNVERÄNDERTEM Snapshot (BTP noch nicht bestätigt):
        // Match 7 ist „unterwegs" → keine erneute Vergabe.
        let (second, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(
            second.is_empty(),
            "kein erneutes Buchen vor BTP-Bestätigung"
        );
    }

    #[test]
    fn auto_assign_multi_hall_only_matches_called_for_that_hall() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        // Match 7 wurde für Halle 2 in die Vorbereitung gerufen.
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: Some(2),
            called_at_ms: 0,
        });
        let snap = snap_with(
            vec![court(1, Some(1)), court(2, Some(2))],
            vec![ready_match(7, 1)],
            vec![
                BtpLocation {
                    id: 1,
                    name: "Halle 1".into(),
                },
                BtpLocation {
                    id: 2,
                    name: "Halle 2".into(),
                },
            ],
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        // Nur das Feld in Halle 2 (location_id=2) bekommt das Match.
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].court_id, 2);
    }

    // ── Wunschfeld (Spec `tl-wunschfeld`) ────────────────────────────

    /// Eine Halle, drei Felder, zwei spielbereite Spiele — mit EIGENEN
    /// Spielern je Spiel. `ready_match` gibt allen dieselben („A"/„B"), und
    /// dann verhindert der Doppelbelegungs-Schutz die zweite Vergabe: Der
    /// Test misst dann nicht, was er messen soll.
    fn eine_halle_drei_felder() -> BtpSnapshot {
        snap_with(
            vec![court(1, None), court(2, None), court(3, None)],
            vec![
                ready_named(7, None, "Müller", "Weber"),
                ready_named(8, None, "Fischer", "Schulz"),
            ],
            Vec::new(),
        )
    }

    #[test]
    fn ein_wunschspiel_bekommt_genau_sein_feld() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = eine_halle_drei_felder();
        tablet.set_snapshot(snap.clone());
        // Spiel 7 soll auf Feld 3 — nicht auf Feld 1, das zuerst dran wäre.
        tablet.set_wish_court(7, Some(3));

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        let feld_von = |mid: i64| {
            courts
                .iter()
                .find(|c| c.match_id == Some(mid))
                .map(|c| c.court_id)
        };
        assert_eq!(feld_von(7), Some(3), "das Wunschspiel geht auf sein Feld");
        assert_eq!(
            feld_von(8),
            Some(1),
            "und das andere Spiel läuft normal weiter — der Wunsch blockiert \
             die Schlange nicht"
        );
    }

    #[test]
    fn das_wunschfeld_bleibt_fuer_sein_spiel_frei() {
        // **Der Kern des Features.** Ohne die Reservierung wäre es
        // wirkungslos: Ein anderes Spiel nähme das Feld, und das Endspiel
        // stünde vor einem belegten Hauptfeld.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        // Nur EIN Feld — und Spiel 8 will es.
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, None, "Müller", "Weber"),
                ready_named(8, None, "Fischer", "Schulz"),
            ],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        tablet.set_wish_court(8, Some(1));

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(
            courts[0].match_id,
            Some(8),
            "das reservierte Feld geht an sein Wunschspiel, nicht an das \
             Spiel, das in der Reihenfolge vorn steht"
        );
    }

    #[test]
    fn ein_noch_nicht_spielbereites_wunschspiel_blockiert_sein_feld_nicht() {
        // Nutzer-Entscheidung 24.08.2026: Reserviert wird erst, wenn das
        // Wunschspiel spielbereit IST. Ein Endspiel, dessen Spieler noch im
        // Halbfinale stehen (oder in der Pflichtpause danach), hält das
        // Hauptfeld nicht stundenlang leer — das wäre der teure Teil einer
        // Reservierung, und er ist vermeidbar.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        // Spiel 8 will Feld 1, seine Spieler kommen aber gerade aus einem
        // beendeten Spiel und sind noch in der Pflichtpause.
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, None, "Fischer", "Schulz"),
                ready_named(8, None, "Müller", "Weber"),
                // Ende JETZT — mit 0 läge die Pflichtpause Jahrzehnte
                // zurück und wäre längst abgelaufen.
                finished_named(9, now_ms(), "Müller", "Weber"),
            ],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        tablet.set_wish_court(8, Some(1));

        // 30 Minuten Pflichtpause ⇒ Spiel 8 ist nicht spielbereit.
        let (courts, _) = engine.auto_assign(&cfg_auto_pause(0.0, 30.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(
            courts[0].match_id,
            Some(7),
            "solange das Wunschspiel nicht kann, darf das Feld an ein anderes"
        );
    }

    #[test]
    fn ein_wunschspiel_wartet_lieber_als_auf_ein_anderes_feld_zu_gehen() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        // Feld 3 ist belegt — genau das Feld, das Spiel 7 will.
        let mut belegt = ready_named(9, None, "Fischer", "Schulz");
        belegt.status = MatchStatus::OnCourt;
        belegt.court = Some("3".into());
        belegt.court_id = Some(3);
        let snap = snap_with(
            vec![court(1, None), court(3, None)],
            vec![ready_named(7, None, "Müller", "Weber"), belegt],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        tablet.set_wish_court(7, Some(3));

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(
            courts.is_empty(),
            "Feld 1 ist frei, aber das Wunschspiel wartet auf Feld 3 — genau \
             dafür ist das Wunschfeld da"
        );
    }

    /// Zwei Hallen mit je einem Feld, ein spielbereites Match — die Lage,
    /// in der die Aufruf-Pflicht gilt (Mehr-Hallen ohne aktive Halle).
    fn zwei_hallen_ein_match() -> BtpSnapshot {
        snap_with(
            vec![court(1, Some(1)), court(2, Some(2))],
            vec![ready_match(7, 1)],
            vec![
                BtpLocation {
                    id: 1,
                    name: "Halle 1".into(),
                },
                BtpLocation {
                    id: 2,
                    name: "Halle 2".into(),
                },
            ],
        )
    }

    #[test]
    fn eine_von_hand_gesetzte_halle_ersetzt_den_aufruf() {
        // Turnier-Befund 23.08.2026: „Wenn man eine Halle manuell angibt
        // (vorher war schon automatisch die Halle vergeben), dann wird es bei
        // der Automatik ignoriert."
        //
        // Im Mehr-Hallen-Betrieb ohne aktive Halle braucht ein Spiel einen
        // Vorbereitungs-Aufruf für seine Halle — ODER eine Auto-Halle, die ihn
        // nach ADR 0030 ersetzt. Die Hand-Zuweisung räumt die Auto-Zuordnung
        // (richtig: die TL entscheidet), womit die Quelle von `Auto` auf
        // `Manual` wechselt — und damit fiel der Aufruf-Ersatz weg.
        //
        // Die Folge ist besonders tückisch: Vorher lief das Spiel, nach dem
        // Eingriff nicht mehr. Die Turnierleitung denkt, sie hilft, und legt
        // das Spiel damit still.
        //
        // Eine von Hand gesetzte Halle ist das STÄRKERE Signal als eine
        // automatisch verteilte — sie muss den Aufruf mindestens ebenso
        // ersetzen.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = zwei_hallen_ein_match();
        tablet.set_snapshot(snap.clone());
        tablet.set_manual_hall(7, "Halle 2");

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(
            courts.len(),
            1,
            "die von Hand gesetzte Halle muss den Aufruf ersetzen — sonst legt \
             der Hand-Eingriff das Spiel still"
        );
        assert_eq!(courts[0].court_id, 2, "und zwar in Halle 2");
    }

    #[test]
    fn eine_von_hand_gesetzte_halle_bindet_auch_weiterhin() {
        // Gegenprobe: Der Aufruf-Ersatz darf die Bindung nicht aufweichen.
        // Ist das Feld der gewählten Halle belegt, wartet das Spiel — es
        // rutscht NICHT in die andere Halle (ADR 0030).
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut snap = zwei_hallen_ein_match();
        // Halle 2 hat kein freies Feld mehr.
        snap.matches.push({
            let mut m = ready_match(8, 8);
            m.status = MatchStatus::OnCourt;
            m.court = Some("2".into());
            m.court_id = Some(2);
            m
        });
        tablet.set_snapshot(snap.clone());
        tablet.set_manual_hall(7, "Halle 2");

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(
            courts.is_empty(),
            "das Spiel wartet auf seine Halle, statt in die andere zu rutschen"
        );
    }

    fn regel_he_in(halle: &str) -> crate::config::DisciplineHallRule {
        crate::config::DisciplineHallRule {
            event_name: String::new(),
            discipline: "mens_singles".into(),
            draw_name: String::new(),
            hall: halle.into(),
        }
    }

    #[test]
    fn eine_regel_halle_ersetzt_den_aufruf_nur_mit_schalter() {
        // Turnier Potsdam 01/2027: Jede Disziplin spielt fest in einer Halle,
        // eine Turnierleitung für beide. Ohne Schalter bleibt es bei der
        // Aufruf-Pflicht — die Regel bindet nur.
        let snap = zwei_hallen_ein_match();
        let mut cfg = cfg_auto(true, 0.0);
        cfg.discipline_hall_rules = vec![regel_he_in("Halle 2")];

        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_snapshot(snap.clone());
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(
            courts.is_empty(),
            "ohne Schalter: Regel ersetzt den Aufruf nicht"
        );

        cfg.auto_assign.rule_hall_replaces_call = true;
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_snapshot(snap.clone());
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(courts.len(), 1, "mit Schalter: vergeben ohne Aufruf");
        assert_eq!(courts[0].court_id, 2, "und zwar in der Halle der Regel");
    }

    #[test]
    fn regel_halle_mit_schalter_bindet_weiterhin() {
        // Gegenprobe: Ist das Feld der Regel-Halle belegt, wartet das Spiel —
        // es rutscht nicht in die andere Halle, auch wenn dort frei ist.
        let mut snap = zwei_hallen_ein_match();
        snap.matches.push({
            let mut m = ready_match(8, 8);
            m.status = MatchStatus::OnCourt;
            m.court = Some("2".into());
            m.court_id = Some(2);
            m
        });
        let mut cfg = cfg_auto(true, 0.0);
        cfg.discipline_hall_rules = vec![regel_he_in("Halle 2")];
        cfg.auto_assign.rule_hall_replaces_call = true;
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_snapshot(snap.clone());
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(courts.is_empty(), "das Spiel wartet auf seine Halle");
    }

    #[test]
    fn regel_halle_umgeht_den_strikten_meetingpoint_nicht() {
        // Der Schalter ersetzt nur den Aufruf, nicht das Check-in-Gate des
        // strikten Meetingpoints: Ohne „spielbereit" bleibt das Spiel stehen.
        let snap = zwei_hallen_ein_match();
        let mut cfg = cfg_auto(true, 0.0);
        cfg.discipline_hall_rules = vec![regel_he_in("Halle 2")];
        cfg.auto_assign.rule_hall_replaces_call = true;
        cfg.meetingpoint.enabled = true;
        cfg.meetingpoint.strict_auto_assign = true;
        assert!(cfg.meetingpoint.strict());
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_snapshot(snap.clone());
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(courts.is_empty(), "strikter Meetingpoint bleibt maßgeblich");
    }

    #[test]
    fn schalter_ohne_regel_aendert_nichts() {
        // Ein Spiel ohne Regel-Halle braucht auch mit Schalter einen Aufruf.
        let snap = zwei_hallen_ein_match();
        let mut cfg = cfg_auto(true, 0.0);
        cfg.auto_assign.rule_hall_replaces_call = true;
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.set_snapshot(snap.clone());
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert!(courts.is_empty());
    }

    #[test]
    fn ohne_halle_und_ohne_aufruf_bleibt_es_bei_der_aufruf_pflicht() {
        // Der Sinn der Aufruf-Pflicht bleibt: Ein Spiel ohne jede
        // Hallenangabe wird im Mehr-Hallen-Betrieb NICHT einfach irgendwohin
        // vergeben — sonst stünde es plötzlich in einer Halle, in der niemand
        // damit rechnet.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = zwei_hallen_ein_match();
        tablet.set_snapshot(snap.clone());

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(
            courts.is_empty(),
            "ohne Halle und ohne Aufruf: keine Vergabe"
        );
    }

    // ── Zeit-Reihenfolge + Spieler-Verfügbarkeit ─────────────────────────
    fn ready_named(id: i64, planned: Option<i64>, p1: &str, p2: &str) -> BtpMatch {
        let mut m = ready_match(id, id);
        m.planned_time = planned;
        m.team1 = vec![player(p1)];
        m.team2 = vec![player(p2)];
        m
    }
    fn oncourt_named(id: i64, court_id: i64, p1: &str, p2: &str) -> BtpMatch {
        let mut m = ready_named(id, None, p1, p2);
        m.status = MatchStatus::OnCourt;
        m.court = Some(court_id.to_string());
        m.court_id = Some(court_id);
        m
    }
    fn finished_named(id: i64, end_ms: u64, p1: &str, p2: &str) -> BtpMatch {
        let mut m = ready_named(id, None, p1, p2);
        m.status = MatchStatus::Finished;
        m.winner = Some(1);
        m.finished_at = Some(end_ms);
        m
    }
    fn cfg_auto_pause(wait: f64, pause: f64) -> AppConfig {
        let mut c = cfg_auto(true, wait);
        c.auto_assign.pause_minutes = pause;
        c
    }

    #[test]
    fn player_key_prefers_member_id_then_name() {
        // Die Funktion ist mit der Turnierleitungs-Anzeige geteilt und wird
        // in `tablet::assign` wortgleich geprüft. Hier bleibt sie stehen,
        // weil die Auto-Vergabe auf ihr aufbaut: Ginge die Spieler-Identität
        // kaputt, käme derselbe Spieler auf zwei Felder gleichzeitig.
        let mut p = player("Müller");
        assert_eq!(player_key(&p), "müller");
        p.member_id = Some("  08-001234 ".to_string());
        assert_eq!(player_key(&p), "08-001234");
    }

    #[test]
    fn auto_assign_vergibt_gerufene_in_aufrufreihenfolge() {
        // ADR 0077: 8 ist früher angesetzt und steht im Präfix vorn, wurde
        // aber NACH 7 gerufen — das Feld bekommt 7.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, Some(202506141400), "A", "B"),
                ready_named(8, Some(202506141000), "C", "D"),
            ],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        let ruf = |id| crate::tablet::state::PreparationCall {
            match_id: id,
            location_id: None,
            called_at_ms: 1,
        };
        tablet.add_preparation_call(ruf(7));
        tablet.add_preparation_call(ruf(8));
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn eine_blockierte_erste_gerufene_bleibt_vorn_die_zweite_spielt() {
        // Regel 6: 7s Spieler A steht auf Feld 2 → 8 bekommt Feld 1; 7 bleibt
        // auf Rang 0 und ist beim nächsten Feld dran.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None), court(2, None)],
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
                oncourt_named(9, 2, "A", "X"),
            ],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        for id in [7, 8] {
            tablet.add_preparation_call(crate::tablet::state::PreparationCall {
                match_id: id,
                location_id: None,
                called_at_ms: 1,
            });
        }
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(8));
        assert_eq!(tablet.preparation_calls()[0].match_id, 7, "7 bleibt vorn");
    }

    #[test]
    fn ein_zug_in_der_warteliste_aendert_die_gerufenen_nicht() {
        // Regression: Ein Warteliste-Zug baute den Präfix ohne die Gerufenen
        // neu — deren Reihenfolge sprang. Jetzt zählt allein der Aufruf-Rang.
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, Some(3), "A", "B"),
                ready_named(8, Some(2), "C", "D"),
                ready_named(9, Some(1), "E", "F"),
            ],
            Vec::new(),
        );
        tablet.set_snapshot(snap.clone());
        for id in [7, 8] {
            tablet.add_preparation_call(crate::tablet::state::PreparationCall {
                match_id: id,
                location_id: None,
                called_at_ms: 1,
            });
        }
        tablet.queue_reorder(&AppConfig::default(), 9, None);
        let calls = tablet.preparation_calls();
        let rang = |id: i64| calls.iter().position(|c| c.match_id == id);
        let keys: Vec<_> = snap
            .matches
            .iter()
            .filter(|m| rang(m.id).is_some())
            .map(|m| crate::tablet::assign::sort_key_for(m, rang(m.id), tablet.queue_order_store()))
            .collect();
        assert!(
            keys[0] < keys[1],
            "7 (Rang 0) vor 8 (Rang 1), trotz Ansetzung"
        );
    }

    #[test]
    fn auto_assign_orders_by_planned_time() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        // Ein freies Feld, zwei spielbereite Spiele – das früher angesetzte gewinnt.
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, Some(202506141400), "A", "B"),
                ready_named(8, Some(202506141000), "C", "D"),
            ],
            Vec::new(),
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(8));
    }

    #[test]
    fn auto_assign_prefers_a_manually_advanced_match_over_the_earlier_schedule() {
        // Spec `spielliste-manuelle-reihenfolge`: ein manuell vorgezogenes
        // Match bekommt bevorzugt ein frei werdendes Feld — auch wenn ein
        // anderes Match früher angesetzt ist.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, Some(202506141400), "A", "B"), // später angesetzt
                ready_named(8, Some(202506141000), "C", "D"), // früher angesetzt
            ],
            Vec::new(),
        );
        // 7 vor 8 ziehen.
        tablet.queue_order_store().reorder(&[7, 8], 7, Some(8));

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(
            courts[0].match_id,
            Some(7),
            "manueller Vorrang schlägt PlannedTime"
        );
    }

    #[test]
    fn a_manually_advanced_but_excluded_match_is_still_skipped_by_auto_assign() {
        // Zusammenspiel mit der Feldvergabe-Ausnahme (Constraint aus dem
        // Brief `spielliste-manuelle-reihenfolge`): ein ausgenommenes Spiel
        // bleibt ausgenommen, unabhängig von seiner Präfix-Position — es
        // steht zwar ganz vorn in der Anzeige, wird aber nie automatisch
        // zugewiesen.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(1, None)],
            vec![
                ready_named(7, Some(202506141400), "A", "B"),
                ready_named(8, Some(202506141000), "C", "D"),
            ],
            Vec::new(),
        );
        tablet.queue_order_store().reorder(&[7, 8], 7, Some(8));
        tablet.set_auto_assign_excluded(7, true);

        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(
            courts.len(),
            1,
            "das Feld bleibt nicht leer, nur weil das vorgezogene Match ausgenommen ist"
        );
        assert_eq!(
            courts[0].match_id,
            Some(8),
            "ausgenommenes Match 7 wird trotz Präfix-Vorrang übersprungen"
        );
    }

    #[test]
    fn auto_assign_skips_player_on_other_court() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(9, None)],
            vec![
                oncourt_named(1, 5, "A", "B"),     // A spielt gerade
                ready_named(7, Some(1), "A", "X"), // teilt A → überspringen
                ready_named(8, Some(2), "C", "D"), // frei → bekommt das Feld
            ],
            Vec::new(),
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(8));
    }

    #[test]
    fn auto_assign_same_player_not_on_two_courts() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap = snap_with(
            vec![court(9, None), court(10, None)],
            vec![
                ready_named(7, Some(1), "A", "B"),
                ready_named(8, Some(2), "A", "C"), // teilt A mit 7
            ],
            Vec::new(),
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        // Nur ein Spiel vergeben – A kann nicht auf zwei Felder gleichzeitig.
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn auto_assign_respects_pause_after_finish() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let now = now_ms();
        let snap = snap_with(
            vec![court(9, None)],
            vec![
                finished_named(1, now - 120_000, "A", "B"), // A vor 2 Min fertig
                ready_named(7, Some(1), "A", "X"),          // A noch in Pause
                ready_named(8, Some(2), "C", "D"),          // C frei
            ],
            Vec::new(),
        );
        // 5-Min-Pause → A (vor 2 Min fertig) übersprungen, C kommt dran.
        let (courts, _) = engine.auto_assign(&cfg_auto_pause(0.0, 5.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(8));
    }

    #[test]
    fn auto_assign_pause_falls_back_to_btp_setting() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let now = now_ms();
        let mut snap = snap_with(
            vec![court(9, None)],
            vec![
                finished_named(1, now - 120_000, "A", "B"),
                ready_named(7, Some(1), "A", "X"),
            ],
            Vec::new(),
        );
        snap.rest_minutes = Some(5); // BTP-Setting 1303 = 5 Min
                                     // pause_minutes=0 → BTP-Wert greift → A noch in Pause → nichts vergeben.
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(courts.is_empty());
    }

    #[test]
    fn auto_assign_active_hall_assigns_without_call() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let locs = vec![
            BtpLocation {
                id: 1,
                name: "Halle A".into(),
            },
            BtpLocation {
                id: 2,
                name: "Halle B".into(),
            },
        ];
        // Feld 10 in Halle A, Feld 20 in Halle B; ein spielbereites Match, NICHT
        // „in Vorbereitung" gerufen.
        let snap = snap_with(
            vec![court(10, Some(1)), court(20, Some(2))],
            vec![ready_match(7, 1)],
            locs,
        );
        let mut cfg = cfg_auto(true, 0.0);
        cfg.auto_assign.active_hall = "Halle A".to_string();
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        // Aktive Halle A → Match landet ohne Aufruf auf Feld 10 (Halle A),
        // nicht auf Feld 20 (Halle B). (Ohne aktive Halle bräuchte es im
        // Mehr-Hallen-Fall einen Aufruf → nichts.)
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].court_id, 10);
    }

    #[test]
    fn auto_assign_active_hall_ignored_in_single_hall() {
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        // Ein-Hallen-Turnier (keine Locations), Feld ohne location_id, aber
        // active_hall gesetzt → muss ignoriert werden, sonst würde der Hall-
        // Filter das Feld überspringen und nichts vergeben.
        let snap = snap_with(vec![court(9, None)], vec![ready_match(7, 1)], Vec::new());
        let mut cfg = cfg_auto(true, 0.0);
        cfg.auto_assign.active_hall = "Halle A".to_string();
        let (courts, _) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].court_id, 9);
    }

    #[test]
    fn auto_assign_skips_match_with_unknown_opponent() {
        // Scheduled, aber Gegner noch offen (team2 leer) → nicht spielbereit,
        // darf NICHT auf ein Feld gelegt werden.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut m = ready_match(7, 1);
        m.team2 = Vec::new();
        let snap = snap_with(vec![court(1, None)], vec![m], Vec::new());
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(courts.is_empty(), "unvollständige Paarung nicht vergeben");
    }

    #[test]
    fn auto_assign_reuses_a_court_whose_match_is_over() {
        // **Umgekehrt seit 09.08.2026.** Bis dahin galt: Trägt ein beendetes
        // Spiel noch seine CourtID, bleibt das Feld belegt — ein
        // Sicherheitsnetz gegen Doppelvergabe (v0.9.113).
        //
        // Dieses Netz wurde zur Falle, als der Ergebnis-Pfad im Juli anfing,
        // die CourtID am beendeten Match **absichtlich** stehen zu lassen
        // (Turnier-Doku „wo wurde gespielt", `proto.rs`). Seither räumt sie
        // niemand mehr ab — und das Feld blieb bis zum Turnierende besetzt.
        // Im Test am 09.08. genau so aufgetreten: Feld 03 nahm nach dem
        // ersten Ergebnis kein Spiel mehr an.
        //
        // Vor Doppelvergabe schützt weiterhin die Wartezeit der Automatik
        // (`wait_minutes` auf `court_free_since`) — hier bewusst 0.0, damit
        // der Test die Belegung prüft und nicht die Uhr.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut fin = ready_match(5, 1);
        fin.status = MatchStatus::Finished;
        fin.court_id = Some(1);
        fin.winner = Some(1);
        let ready = ready_match(7, 2);
        let snap = snap_with(vec![court(1, None)], vec![fin, ready], Vec::new());
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert!(
            !courts.is_empty(),
            "das Feld des beendeten Spiels steht wieder zur Verfügung"
        );
    }

    // ───────────────────── Leer-Snapshot-Guard ─────────────────────

    #[test]
    fn empty_snapshot_before_any_data_is_not_suspect() {
        // App startet vor dem Turnier-Aufbau: BTP liefert (noch) keine
        // Matches — das ist der Normalzustand, kein Verdachtsfall.
        let mut engine = SyncEngine::new();
        let empty = snap_with(Vec::new(), Vec::new(), Vec::new());
        assert!(!engine.empty_snapshot_is_suspect(&empty));
        assert!(!engine.empty_snapshot_is_suspect(&empty));
    }

    #[test]
    fn single_empty_snapshot_after_data_is_discarded() {
        // Turnier-Befund 19.07.: BTP lieferte EINEN Abruf lang 0 Matches →
        // ohne Guard Massen-Freigabe aller Felder. Der erste leere Abruf
        // nach gefüllten Daten wird verworfen.
        let mut engine = SyncEngine::new();
        let full = snap_with(Vec::new(), vec![ready_match(1, 1)], Vec::new());
        let empty = snap_with(Vec::new(), Vec::new(), Vec::new());
        assert!(!engine.empty_snapshot_is_suspect(&full));
        assert!(
            engine.empty_snapshot_is_suspect(&empty),
            "1. leerer Abruf → verwerfen"
        );
    }

    #[test]
    fn second_consecutive_empty_snapshot_is_accepted() {
        // Bestätigt BTP den leeren Stand im Folge-Poll, ist er die Wahrheit
        // (R2) — z. B. Turnier in BTP geschlossen. Danach ist leer der
        // bekannte Zustand: keine weiteren Verwerfungen.
        let mut engine = SyncEngine::new();
        let full = snap_with(Vec::new(), vec![ready_match(1, 1)], Vec::new());
        let empty = snap_with(Vec::new(), Vec::new(), Vec::new());
        assert!(!engine.empty_snapshot_is_suspect(&full));
        assert!(engine.empty_snapshot_is_suspect(&empty));
        assert!(
            !engine.empty_snapshot_is_suspect(&empty),
            "2. leerer Abruf → übernehmen"
        );
        assert!(
            !engine.empty_snapshot_is_suspect(&empty),
            "leer bleibt akzeptiert"
        );
    }

    #[test]
    fn returning_matches_rearm_the_guard() {
        // Kommen nach einem verworfenen leeren Abruf wieder Matches, war es
        // ein Aussetzer: Zähler zurück, der NÄCHSTE leere Abruf wird wieder
        // als erster (verdächtiger) gewertet.
        let mut engine = SyncEngine::new();
        let full = snap_with(Vec::new(), vec![ready_match(1, 1)], Vec::new());
        let empty = snap_with(Vec::new(), Vec::new(), Vec::new());
        assert!(!engine.empty_snapshot_is_suspect(&full));
        assert!(engine.empty_snapshot_is_suspect(&empty));
        assert!(
            !engine.empty_snapshot_is_suspect(&full),
            "Daten zurück → alles normal"
        );
        assert!(
            engine.empty_snapshot_is_suspect(&empty),
            "neuer Aussetzer → wieder verwerfen"
        );
    }

    // ───────────────────── Nachschub-Queue (A5) ─────────────────────

    use crate::tablet::state::PendingBtpWrite;

    fn upd(match_id: i64, free_court: Option<i64>) -> crate::btp::proto::MatchUpdate {
        crate::btp::proto::MatchUpdate {
            btp_match_id: match_id,
            draw_id: 1,
            planning_id: 1000 + match_id,
            sets: vec![(21, 15), (21, 17)],
            team1_won: true,
            duration_mins: 33,
            netto_mins: None,
            score_status: 0,
            free_court_id: free_court,
            player_ids: vec![11, 12],
            end_ts_ms: Some(500_000),
            officials: None,
            shuttles: 0,
        }
    }

    fn pending(match_id: i64, free_court: Option<i64>, enqueued_ms: u64) -> PendingBtpWrite {
        PendingBtpWrite {
            update: upd(match_id, free_court),
            enqueued_ms,
        }
    }

    #[test]
    fn retry_is_dropped_when_btp_already_has_a_result() {
        // Turnierleitung hat das Ergebnis inzwischen manuell nachgetragen →
        // der Nachschub darf es NIE überschreiben.
        let snap = snap_with(Vec::new(), vec![finished_named(7, 1, "A", "B")], Vec::new());
        assert_eq!(
            prepare_btp_retry(&pending(7, None, 0), &snap, 1_000, &TabletState::default()),
            RetryAction::Drop("BTP hat bereits ein Ergebnis")
        );
    }

    #[test]
    fn retry_is_dropped_after_max_age() {
        let snap = snap_with(Vec::new(), Vec::new(), Vec::new());
        let too_old = BTP_RETRY_MAX_AGE.as_millis() as u64 + 1;
        assert_eq!(
            prepare_btp_retry(
                &pending(7, None, 0),
                &snap,
                too_old,
                &TabletState::default()
            ),
            RetryAction::Drop("Eintrag zu alt")
        );
    }

    #[test]
    fn retry_strips_player_checkout_after_five_minutes() {
        // Tilos 5-Minuten-Guard: späte Replays dürfen Spieler nicht erneut
        // auschecken/umstempeln — Ergebnis + Sätze bleiben unverändert.
        let snap = snap_with(Vec::new(), Vec::new(), Vec::new());
        let late = PLAYER_CHECKOUT_WINDOW.as_millis() as u64 + 1;
        let RetryAction::Write(u) =
            prepare_btp_retry(&pending(7, None, 0), &snap, late, &TabletState::default())
        else {
            panic!("Write erwartet");
        };
        assert!(u.player_ids.is_empty());
        assert_eq!(u.end_ts_ms, None);
        assert_eq!(u.sets, vec![(21, 15), (21, 17)], "Ergebnis unangetastet");
    }

    #[test]
    fn retry_keeps_court_release_only_while_court_is_still_ours() {
        // Feld trägt laut Snapshot noch UNSER Match → Freigabe bleibt.
        let mut ours = ready_match(7, 1);
        ours.court_id = Some(5);
        let snap = snap_with(Vec::new(), vec![ours], Vec::new());
        let RetryAction::Write(u) = prepare_btp_retry(
            &pending(7, Some(5), 0),
            &snap,
            1_000,
            &TabletState::default(),
        ) else {
            panic!("Write erwartet");
        };
        assert_eq!(u.free_court_id, Some(5));

        // Feld inzwischen anderweitig belegt (unser Match hat es verloren) →
        // Freigabe entfällt, sonst räumte das Replay die neue Zuweisung weg.
        let mut other = ready_match(9, 2);
        other.court_id = Some(5);
        let snap2 = snap_with(Vec::new(), vec![other], Vec::new());
        let RetryAction::Write(u2) = prepare_btp_retry(
            &pending(7, Some(5), 0),
            &snap2,
            1_000,
            &TabletState::default(),
        ) else {
            panic!("Write erwartet");
        };
        assert_eq!(u2.free_court_id, None);
    }

    #[test]
    fn fresh_retry_is_written_unchanged() {
        let mut ours = ready_match(7, 1);
        ours.court_id = Some(5);
        let snap = snap_with(Vec::new(), vec![ours], Vec::new());
        let entry = pending(7, Some(5), 0);
        let RetryAction::Write(u) =
            prepare_btp_retry(&entry, &snap, 1_000, &TabletState::default())
        else {
            panic!("Write erwartet");
        };
        assert_eq!(*u, entry.update, "frischer Eintrag geht 1:1 raus");
    }

    #[test]
    fn retry_refreshes_a_stale_officials_value_instead_of_replaying_it() {
        // Code-Review-Fund 14.08.2026: Zwischen Einreihen und Nachschub kann
        // die Turnierleitung die Besetzung korrigiert haben — der beim
        // Einreihen eingefrorene Wert darf die Korrektur nicht überschreiben.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut ours = ready_match(7, 1);
        ours.court_id = Some(5);
        let snap = snap_with(Vec::new(), vec![ours], Vec::new());
        // Nach dem Einreihen (mit Besetzung 5,0) korrigiert die
        // Turnierleitung auf Official 7.
        tablet
            .officials_store()
            .assign(7, crate::tablet::officials::OfficialRole::Sr, 7);

        let mut entry = pending(7, Some(5), 0);
        entry.update.officials = Some((5, 0));
        let RetryAction::Write(u) = prepare_btp_retry(&entry, &snap, 1_000, &tablet) else {
            panic!("Write erwartet");
        };
        assert_eq!(
            u.officials,
            Some((7, 0)),
            "der Nachschub schreibt die aktuelle Besetzung, nicht die beim \
             Einreihen eingefrorene"
        );
    }

    // ──────────────── Spielende-Stempel & Zähltafelbediener ────────────────

    /// Ein laufendes Spiel auf Feld 1 mit dieser Satzliste im Live-Stand.
    fn oncourt_mit_saetzen(id: i64, sets: Vec<(i64, i64)>) -> (BtpSnapshot, TabletState) {
        let m = oncourt_named(id, 1, "A", "B");
        let snap = snap_with(Vec::new(), vec![m], Vec::new());
        let tablet = TabletState::default();
        tablet.set_snapshot(snap.clone());
        tablet.record_score(1, id, sets);
        (snap, tablet)
    }

    #[test]
    fn ein_entschiedenes_spiel_auf_belegtem_feld_wird_gestempelt() {
        // Spec `tl-warnung-fertiges-spiel`: Grundlage der Warnung. Der Stempel
        // sagt nur „seit wann sieht es fertig aus" — die Frist rechnet die
        // Anzeige.
        let (snap, tablet) = oncourt_mit_saetzen(42, vec![(21, 10), (21, 15)]);
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 5_000);
        assert_eq!(
            tablet.match_times_store().decided_seen_ms(42),
            Some(5_000),
            "entschieden bei belegtem Feld ⇒ Stempel"
        );

        // Ein zweiter Durchgang darf ihn nicht verschieben — sonst liefe die
        // Frist nie ab.
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 60_000);
        assert_eq!(tablet.match_times_store().decided_seen_ms(42), Some(5_000));
    }

    #[test]
    fn ein_laufendes_spiel_wird_nicht_gestempelt() {
        let (snap, tablet) = oncourt_mit_saetzen(42, vec![(21, 10), (11, 9)]);
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 5_000);
        assert_eq!(tablet.match_times_store().decided_seen_ms(42), None);
    }

    #[test]
    fn eine_korrektur_nimmt_den_stempel_zurueck() {
        // Wird der Stand zurückgenommen (BTP-Korrektur, Tablet-Korrektur),
        // ist das Spiel nicht mehr fertig — und beim nächsten Ende läuft die
        // Frist von vorn, statt sofort zu warnen.
        let (snap, tablet) = oncourt_mit_saetzen(42, vec![(21, 10), (21, 15)]);
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 5_000);
        assert!(tablet.match_times_store().decided_seen_ms(42).is_some());

        tablet.record_score(1, 42, vec![(21, 10), (11, 9)]);
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 6_000);
        assert_eq!(tablet.match_times_store().decided_seen_ms(42), None);
    }

    #[test]
    fn ein_ergebnis_in_der_nachschub_queue_warnt_nicht() {
        // **Der wichtigste Negativfall** (Grill-Fund): Scheitert der
        // BTP-Write, quittiert der Host dem Tablet trotzdem und legt das
        // Ergebnis in die Nachschub-Queue — das Feld bleibt belegt und der
        // entschiedene Satzstand steht weiter. Dorthin muss niemand laufen,
        // die Ursache liegt bei BTP. Eine Warnung wäre hier schlicht falsch,
        // und falsche Warnungen kosten den Glauben an alle anderen.
        let (snap, tablet) = oncourt_mit_saetzen(42, vec![(21, 10), (21, 15)]);
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 5_000);
        assert!(tablet.match_times_store().decided_seen_ms(42).is_some());

        tablet.queue_btp_retry(
            crate::btp::proto::MatchUpdate {
                btp_match_id: 42,
                draw_id: 1,
                planning_id: 1,
                sets: vec![(21, 10), (21, 15)],
                team1_won: true,
                duration_mins: 30,
                netto_mins: None,
                score_status: 0,
                free_court_id: Some(1),
                player_ids: Vec::new(),
                end_ts_ms: Some(5_000),
                officials: None,
                shuttles: 0,
            },
            5_000,
        );
        SyncEngine::stempel_entschiedene_spiele(&snap, &tablet, 6_000);
        assert_eq!(
            tablet.match_times_store().decided_seen_ms(42),
            None,
            "Ergebnis liegt beim Host — kein Fall für die Turnierleitung"
        );
    }

    #[test]
    fn stamp_finished_stamps_once_and_keeps_timestamp() {
        // BTP liefert kein Endezeitpunkt-Feld — wir stempeln beim ERSTEN
        // Poll, der das Spiel als beendet sieht, und der Stempel bleibt über
        // alle folgenden Zyklen stabil (Pausen-Logik + Ticker hängen daran).
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let mut engine = SyncEngine::new();
        let mut snap = snap_with(
            Vec::new(),
            vec![finished_named(1, 0, "A", "B"), ready_match(2, 2)],
            Vec::new(),
        );
        snap.matches[0].finished_at = None;
        engine.stamp_finished(&mut snap, &tablet, &cfg, 1_000);
        let first = snap.matches[0].finished_at.expect("beendet → gestempelt");
        assert_eq!(first, 1_000);
        assert!(
            snap.matches[1].finished_at.is_none(),
            "laufend/geplant bleibt ungestempelt"
        );

        // Nächster Poll-Zyklus: frischer Snapshot, gleicher Stempel.
        let mut snap2 = snap_with(Vec::new(), vec![finished_named(1, 0, "A", "B")], Vec::new());
        snap2.matches[0].finished_at = None;
        engine.stamp_finished(&mut snap2, &tablet, &cfg, 9_000);
        assert_eq!(snap2.matches[0].finished_at, Some(first));
    }

    #[test]
    fn der_endestempel_ueberlebt_den_neustart_der_uebertragung() {
        // Feldtest 22.08.2026: Jedes Speichern der Einstellungen stoppt und
        // startet die Übertragung. Lag der Stempel in der Engine, hielt die
        // frische Engine JEDES längst beendete Spiel für soeben beendet —
        // und alle Spieler begannen ihre Mindestpause von vorn, obwohl an
        // der Wartezeit gar nichts geändert wurde.
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let mut snap = snap_with(Vec::new(), vec![finished_named(1, 0, "A", "B")], Vec::new());
        snap.matches[0].finished_at = None;
        SyncEngine::new().stamp_finished(&mut snap, &tablet, &cfg, 1_000);
        let erst = snap.matches[0].finished_at.expect("beendet → gestempelt");

        // Übertragung gestoppt und neu gestartet: frische Engine, derselbe
        // (persistente) Zeitspeicher im TabletState.
        let mut spaeter = snap_with(Vec::new(), vec![finished_named(1, 0, "A", "B")], Vec::new());
        spaeter.matches[0].finished_at = None;
        // Eine Viertelstunde später — mit dem alten Merker in der Engine
        // stünde hier 900_000 und jede Pause liefe von vorn los.
        SyncEngine::new().stamp_finished(&mut spaeter, &tablet, &cfg, 900_000);
        assert_eq!(
            spaeter.matches[0].finished_at,
            Some(erst),
            "der Neustart darf das Spielende nicht neu datieren"
        );
    }

    #[test]
    fn eine_geaenderte_pausenzeit_gilt_nur_fuer_neu_beendete_spiele() {
        // Feldtest 22.08.2026: Wird die Pause umgestellt, bekamen ALLE schon
        // beendeten Spiele die neue Länge. Die beim Spielende geltende Pause
        // wird deshalb mitgestempelt.
        let tablet = TabletState::default();
        let mut engine = SyncEngine::new();

        // Spiel 1 endet, während 30 Minuten Pause eingestellt sind.
        let mut snap = snap_with(Vec::new(), vec![finished_named(1, 0, "A", "B")], Vec::new());
        snap.matches[0].finished_at = None;
        engine.stamp_finished(&mut snap, &tablet, &cfg_auto_pause(1.0, 30.0), 1_000);
        assert_eq!(snap.matches[0].pause_ms, Some(30 * 60_000));

        // Danach stellt die Turnierleitung auf 5 Minuten um — und ein
        // zweites Spiel endet.
        let mut spaeter = snap_with(
            Vec::new(),
            vec![
                finished_named(1, 0, "A", "B"),
                finished_named(2, 0, "C", "D"),
            ],
            Vec::new(),
        );
        spaeter.matches[0].finished_at = None;
        spaeter.matches[1].finished_at = None;
        engine.stamp_finished(&mut spaeter, &tablet, &cfg_auto_pause(1.0, 5.0), 60_000);
        assert_eq!(
            spaeter.matches[0].pause_ms,
            Some(30 * 60_000),
            "das schon beendete Spiel behält die Pause, die bei seinem Ende galt"
        );
        assert_eq!(
            spaeter.matches[1].pause_ms,
            Some(5 * 60_000),
            "erst das neu beendete Spiel rechnet mit der neuen Pause"
        );
    }

    #[test]
    fn officials_writes_only_the_difference_to_btp() {
        // ADR 0021: geschrieben wird, was BTP noch nicht trägt — und nur das.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut m1 = oncourt_named(10, 5, "A", "B");
        m1.draw_id = 3;
        m1.planning_id = 1002;
        let mut m2 = oncourt_named(11, 6, "C", "D");
        m2.draw_id = 3;
        m2.planning_id = 1003;
        // BTP trägt an Match 11 schon denselben Schiedsrichter.
        m2.official1_id = Some(2);
        let snap = snap_officials(vec![m1, m2], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        tablet
            .officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Sr, 1);
        tablet
            .officials_store()
            .assign(11, crate::tablet::officials::OfficialRole::Sr, 2);

        let offen = officials_entries(&tablet, &snap, &HashMap::new(), now_ms());
        assert_eq!(offen.len(), 1, "nur Match 10 weicht ab");
        assert_eq!(offen[0].match_id, 10);
        assert_eq!(offen[0].draw_id, 3);
        assert_eq!(offen[0].planning_id, 1002);
        assert_eq!(offen[0].officials, Some((1, 0)), "kein AR ⇒ 0");

        // Schon geschrieben (und von BTP noch nicht zurückgemeldet) ⇒ nicht
        // erneut schreiben, sonst liefe jeder Zyklus in denselben Write.
        let mut geschrieben = HashMap::new();
        geschrieben.insert(10i64, (1i64, 0i64));
        assert!(officials_entries(&tablet, &snap, &geschrieben, now_ms()).is_empty());

        // Ohne Schiedsrichter-Betrieb wird gar nichts geschrieben.
        tablet.officials_store().set_enabled(false);
        assert!(officials_entries(&tablet, &snap, &HashMap::new(), now_ms()).is_empty());
    }

    #[test]
    fn officials_umteilen_gegen_btp_geht_nach_btp_und_eine_btp_aenderung_gewinnt() {
        // AK 12 (Spec tl-warteliste-schiedsrichter): BTP führt Y (7), die TL
        // teilt X (1) ein. Früher ließ das Loslassen vor dem Diff X sofort
        // fallen — es wurde nie geschrieben. Gilt für Feld und Warteliste.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut feld = oncourt_named(10, 5, "A", "B");
        feld.official1_id = Some(7);
        let mut wartend = ready_named(20, None, "C", "D");
        wartend.official1_id = Some(7);
        let snap = snap_officials(vec![feld.clone(), wartend.clone()], &[1, 2, 7, 9]);
        tablet.set_snapshot(snap.clone());
        let store = tablet.officials_store();
        store.assign(10, crate::tablet::officials::OfficialRole::Sr, 1);
        store.assign(20, crate::tablet::officials::OfficialRole::Sr, 2);

        officials_loslassen(&tablet, &snap);
        let offen = officials_entries(&tablet, &snap, &HashMap::new(), now_ms());
        let mut ziele: Vec<_> = offen.iter().map(|e| (e.match_id, e.officials)).collect();
        ziele.sort();
        assert_eq!(
            ziele,
            vec![(10, Some((1, 0))), (20, Some((2, 0)))],
            "die Einteilung ersetzt den BTP-Wert"
        );

        // Danach teilt jemand IN BTP auf Z (9) um: Z gilt, kein Write dagegen.
        feld.official1_id = Some(9);
        wartend.official1_id = Some(9);
        let snap2 = snap_officials(vec![feld, wartend], &[1, 2, 7, 9]);
        tablet.set_snapshot(snap2.clone());
        officials_loslassen(&tablet, &snap2);
        assert!(officials_entries(&tablet, &snap2, &HashMap::new(), now_ms()).is_empty());
    }

    #[test]
    fn officials_merker_faellt_nach_der_uebernahme_weg() {
        // Review-Befund: X geschrieben und übernommen, dann in BTP auf Z
        // umgeteilt, dann teilt die TL erneut X ein — der alte Merker (X, 0)
        // darf den Write nicht unterdrücken.
        let mut m = oncourt_named(10, 5, "A", "B");
        m.official1_id = Some(1);
        let snap = snap_officials(vec![m], &[1, 9]);
        let mut geschrieben = HashMap::new();
        geschrieben.insert(10i64, (1i64, 0i64));
        geschrieben.insert(99i64, (1i64, 0i64)); // Spiel nicht mehr im Snapshot
        geschrieben_aufraeumen(&mut geschrieben, &snap);
        assert!(
            geschrieben.is_empty(),
            "übernommen bzw. verschwunden ⇒ raus"
        );
        // Noch nicht übernommen ⇒ bleibt.
        geschrieben.insert(10, (2, 0));
        geschrieben_aufraeumen(&mut geschrieben, &snap);
        assert_eq!(geschrieben.get(&10), Some(&(2, 0)));
    }

    #[test]
    fn officials_write_clears_a_removed_assignment_with_zero() {
        // Löschen ist die 0 — sonst bliebe ein abgezogener Schiedsrichter in
        // BTP stehen.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut m = oncourt_named(10, 5, "A", "B");
        m.draw_id = 3;
        m.planning_id = 1002;
        m.official1_id = Some(1); // BTP kennt ihn noch
        let snap = snap_officials(vec![m], &[1]);
        tablet.set_snapshot(snap.clone());
        // Lokal ausdrücklich entfernt.
        tablet
            .officials_store()
            .clear_assignment(10, crate::tablet::officials::OfficialRole::Sr);

        let offen = officials_entries(&tablet, &snap, &HashMap::new(), now_ms());
        assert_eq!(offen.len(), 1);
        assert_eq!(
            offen[0].officials,
            Some((0, 0)),
            "das ausdrückliche Lösen geht als 0 nach BTP — sonst bliebe der \
             Schiedsrichter dort für immer stehen"
        );
    }

    #[test]
    fn feld_aus_frischem_stand_uebernimmt_die_courtid_von_jetzt() {
        // Messung 09.11.2026 (btp_officials_ohne_feld_probe, K2/K3): BTP
        // setzt bei JEDEM Schiedsrichter-Write die CourtID auf den Wert im
        // Write — 0 oder ein fehlendes Element löscht ein Feld, das BTP schon
        // seit Sekunden zeigt. Unmittelbar vor dem Write gilt deshalb die
        // CourtID aus dem frisch gelesenen Stand.
        use crate::btp::proto::MatchCourt;
        let eintrag = |id, court_id| MatchCourt {
            match_id: id,
            // Identität wie in `ready_match` — sie kommt aus dem frischen Stand.
            draw_id: 1,
            planning_id: 1000 + id,
            court_id,
            officials: Some((1, 2)),
            // Farbe kommt wie die CourtID aus dem frischen Stand (hier 0).
            highlight: Some(0),
            shuttles: 0,
        };
        let alt_stand = vec![
            ready_named(10, None, "A", "B"),
            oncourt_named(11, 4, "C", "D"),
            ready_named(12, None, "E", "F"),
        ];
        let alt = vec![eintrag(10, 0), eintrag(11, 4), eintrag(12, 0)];
        // Frisch: 10 inzwischen in BTP von Hand auf Feld 7, 11 wieder ohne
        // Feld, 12 gibt es nicht mehr.
        let frisch = vec![
            oncourt_named(10, 7, "A", "B"),
            ready_named(11, None, "C", "D"),
        ];
        let neu = feld_aus_frischem_stand(&alt, &alt_stand, &frisch, &HashSet::new(), &|_| None);
        assert_eq!(neu, vec![eintrag(10, 7), eintrag(11, 0)]);
    }

    #[test]
    fn feld_aus_frischem_stand_laesst_eigene_laufende_vergaben_aus() {
        // Review 09.11.2026: Eine TL-Web-Vergabe kann NACH dem Bauen der
        // Einträge starten. BTP zeigt ihr Feld beim frischen Lesen womöglich
        // noch nicht (Übernahme ≤ 1 s) — ein Write mit CourtID 0 löschte sie.
        use crate::btp::proto::MatchCourt;
        let e = MatchCourt {
            match_id: 10,
            draw_id: 10,
            planning_id: 10,
            court_id: 0,
            officials: Some((1, 2)),
            highlight: None,
            shuttles: 0,
        };
        let stand = vec![ready_named(10, None, "A", "B")];
        let reserviert: HashSet<i64> = [10].into_iter().collect();
        assert!(feld_aus_frischem_stand(&[e], &stand, &stand, &reserviert, &|_| None).is_empty());
    }

    #[test]
    fn feld_aus_frischem_stand_ueberschreibt_keine_umteilung_in_btp() {
        // R2: Teilt jemand zwischen Zyklus-Snapshot und Write in BTP um,
        // gewinnt BTP — der Eintrag fällt heraus, der nächste Zyklus
        // entscheidet auf dem neuen Stand.
        use crate::btp::proto::MatchCourt;
        let e = MatchCourt {
            match_id: 10,
            draw_id: 10,
            planning_id: 10,
            court_id: 0,
            officials: Some((1, 2)),
            highlight: None,
            shuttles: 0,
        };
        let alt = vec![ready_named(10, None, "A", "B")];
        let mut umgeteilt = ready_named(10, None, "A", "B");
        umgeteilt.official1_id = Some(5);
        assert!(
            feld_aus_frischem_stand(&[e], &alt, &[umgeteilt], &HashSet::new(), &|_| None)
                .is_empty()
        );
    }

    #[test]
    fn feld_aus_frischem_stand_traegt_die_zeilenfarbe_von_jetzt() {
        // Messung 09.11.2026 (btp_highlight_sr_write_probe, K1/K2): Ein
        // Schiedsrichter-Write ohne `Highlight` setzte die Farbe auf 0 — das
        // Gelb gerufener Spiele verschwand, sobald die Rotation SR/AR
        // schrieb. Der Write trägt deshalb die Farbe aus dem frischen Stand.
        use crate::btp::proto::MatchCourt;
        let e = MatchCourt {
            match_id: 10,
            draw_id: 10,
            planning_id: 10,
            court_id: 0,
            officials: Some((1, 2)),
            highlight: None,
            shuttles: 0,
        };
        let alt = vec![ready_named(10, None, "A", "B")];
        let mut gelb = ready_named(10, None, "A", "B");
        gelb.highlight = crate::btp::proto::HIGHLIGHT_PREP_CALL;
        let neu = feld_aus_frischem_stand(&[e], &alt, &[gelb], &HashSet::new(), &|_| None);
        assert_eq!(neu.len(), 1);
        assert_eq!(
            neu[0].highlight,
            Some(crate::btp::proto::HIGHLIGHT_PREP_CALL)
        );
    }

    #[test]
    fn planung_aus_frischem_stand_haelt_feld_und_besetzung_beim_farb_write() {
        // Messung 09.11.2026 (btp_highlight_sr_write_probe, K3/K4): Ein
        // Farb-Write ohne `CourtID`/`Official1ID`/`Official2ID` nahm einem
        // laufenden Spiel Feld und Schiedsrichter und einem wartenden seine
        // Besetzung. Unmittelbar vor dem Write gelten beide aus dem frisch
        // gelesenen Stand; Spiele, die BTP nicht mehr kennt, fallen heraus.
        use crate::btp::proto::HighlightEntry;
        let eintrag = |id| HighlightEntry {
            match_id: id,
            draw_id: 0,
            planning_id: 0,
            highlight: 3,
            shuttles: 0,
            court_id: 0,
            officials: (0, 0),
        };
        let mut laufend = oncourt_named(10, 4, "A", "B");
        laufend.official1_id = Some(7);
        let mut wartend = ready_named(11, None, "C", "D");
        wartend.official1_id = Some(1);
        wartend.official2_id = Some(2);
        let neu = planung_aus_frischem_stand(
            &[eintrag(10), eintrag(11), eintrag(12)],
            &[laufend.clone(), wartend.clone()],
            &|_| None,
        );
        assert_eq!(neu.len(), 2, "12 kennt BTP nicht mehr");
        assert_eq!(
            (neu[0].court_id, neu[0].officials, neu[0].highlight),
            (4, (7, 0), 3)
        );
        assert_eq!(
            (neu[0].draw_id, neu[0].planning_id),
            (laufend.draw_id, laufend.planning_id)
        );
        assert_eq!((neu[1].court_id, neu[1].officials), (0, (1, 2)));
    }

    #[test]
    fn eigene_writes_gehen_vor_einem_noch_nicht_uebernommenen_frischen_stand() {
        // Messung 09.11.2026: BTP zeigt einen eigenen Write erst nach
        // 350–840 ms. Im selben Sync-Lauf schreibt `reconcile_highlights` das
        // Aufruf-Gelb und Millisekunden später `reconcile_officials` SR/AR —
        // das frische Lesen des zweiten Writes sähe noch Farbe 0 und löschte
        // das Gelb (Review-Fund). Umgekehrt nähme ein Farb-Write eine eben
        // geschriebene Feldvergabe oder Besetzung weg. Der eigene Merkstand
        // hat deshalb Vorrang.
        use crate::btp::eigene_writes::Planung;
        use crate::btp::proto::{HighlightEntry, MatchCourt, HIGHLIGHT_PREP_CALL};
        let frisch = vec![ready_named(10, None, "A", "B")]; // BTP: noch alles 0
        let eigen = |id: i64| {
            (id == 10).then_some(Planung {
                court_id: 4,
                officials: (7, 8),
                highlight: HIGHLIGHT_PREP_CALL,
                shuttles: 0,
            })
        };

        let sr = MatchCourt {
            match_id: 10,
            draw_id: 0,
            planning_id: 0,
            court_id: 0,
            officials: Some((7, 8)),
            highlight: None,
            shuttles: 0,
        };
        let neu = feld_aus_frischem_stand(&[sr], &frisch, &frisch, &HashSet::new(), &eigen);
        assert_eq!(neu[0].highlight, Some(HIGHLIGHT_PREP_CALL), "Gelb bleibt");
        assert_eq!(neu[0].court_id, 4, "eben vergebenes Feld bleibt");

        let farbe = HighlightEntry {
            match_id: 10,
            draw_id: 0,
            planning_id: 0,
            highlight: 0,
            shuttles: 0,
            court_id: 0,
            officials: (0, 0),
        };
        let neu = planung_aus_frischem_stand(&[farbe], &frisch, &eigen);
        assert_eq!((neu[0].court_id, neu[0].officials), (4, (7, 8)));
        assert_eq!(neu[0].highlight, 0, "die eigene neue Farbe zählt");
    }

    #[test]
    fn officials_entries_always_reasserts_the_current_court_id() {
        // Live-Befund 14.08.2026 (Zwei-Hallen-Turnier, Match 1216/Feld 8,
        // erneut beobachtet nach einer testweise eingeführten 10s-Karenzzeit
        // — der Abstand zum zweiten Write war real z. T. 11–18s, eine feste
        // Wartezeit reicht also nicht): Ein eigenständiges
        // Schiedsrichter-SENDUPDATE, das die CourtID wegliess, ließ BTP die
        // gerade erst angekommene Feldzuweisung verlieren. Der Abgleich
        // schreibt die aktuelle CourtID deshalb IMMER mit (siehe
        // `MatchCourt::court_id`) — dann ist die Reihenfolge zweier Writes
        // zum selben Match folgenlos, unabhängig vom zeitlichen Abstand.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut m = oncourt_named(10, 8, "A", "B"); // Feld 8
        m.draw_id = 3;
        m.planning_id = 1002;
        let snap = snap_officials(vec![m], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        tablet
            .officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Sr, 1);

        let offen = officials_entries(&tablet, &snap, &HashMap::new(), now_ms());
        assert_eq!(offen.len(), 1);
        assert_eq!(
            offen[0].court_id, 8,
            "die aktuell bekannte CourtID reist immer mit, egal wie kurz nach der \
             Feldzuweisung der Abgleich schreibt"
        );
        assert_eq!(offen[0].officials, Some((1, 0)));

        // Ein Match, das noch nie auf einem Feld stand, schreibt 0 — das ist
        // dieselbe „nicht gepflegt"-Bedeutung, die BTP dort ohnehin zeigt,
        // keine Löschung einer echten Zuweisung.
        let mut ohne_feld = ready_named(20, None, "C", "D");
        ohne_feld.draw_id = 3;
        ohne_feld.planning_id = 2001;
        let snap2 = snap_officials(vec![ohne_feld], &[1, 2]);
        tablet.set_snapshot(snap2.clone());
        tablet
            .officials_store()
            .assign(20, crate::tablet::officials::OfficialRole::Sr, 2);
        let offen2 = officials_entries(&tablet, &snap2, &HashMap::new(), now_ms());
        assert_eq!(offen2.len(), 1);
        assert_eq!(offen2[0].court_id, 0);
    }

    #[test]
    fn officials_entries_fasst_gewertete_spiele_nicht_an() {
        // Messung 13.11.2026 (btp_shuttles_probe): Ein Schiedsrichter-Write
        // an ein gewertetes Spiel nahm ihm in BTP den Sieger.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut m = oncourt_named(10, 8, "A", "B");
        m.winner = Some(1);
        m.status = MatchStatus::Finished;
        let snap = snap_officials(vec![m], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        tablet
            .officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Sr, 1);
        assert!(officials_entries(&tablet, &snap, &HashMap::new(), now_ms()).is_empty());
    }

    #[test]
    fn match_writes_tragen_die_ballzahl_aus_dem_frischen_stand() {
        // Messung 13.11.2026: BTP setzt `Shuttles` bei jedem Match-Write auf
        // den Wert im Knoten, „fehlt" heißt 0. Farb- und Schiedsrichter-Write
        // tragen sie deshalb mit dem frisch gelesenen Wert — oder mit dem
        // eigenen Merkstand, solange BTP einen eigenen Write noch nicht zeigt.
        use crate::btp::eigene_writes::Planung;
        use crate::btp::proto::{HighlightEntry, MatchCourt};
        let mut frisch = oncourt_named(10, 4, "A", "B");
        frisch.shuttles = 3;
        let sr = MatchCourt {
            match_id: 10,
            draw_id: 0,
            planning_id: 0,
            court_id: 4,
            officials: Some((1, 2)),
            highlight: None,
            shuttles: 0,
        };
        let farbe = HighlightEntry {
            match_id: 10,
            draw_id: 0,
            planning_id: 0,
            highlight: 2,
            shuttles: 0,
            court_id: 0,
            officials: (0, 0),
        };
        let kein = |_| None;
        let neu = feld_aus_frischem_stand(
            &[sr],
            &[frisch.clone()],
            &[frisch.clone()],
            &HashSet::new(),
            &kein,
        );
        assert_eq!(neu[0].shuttles, 3);
        let neu = planung_aus_frischem_stand(&[farbe], &[frisch.clone()], &kein);
        assert_eq!(neu[0].shuttles, 3);

        let eigen = |_| {
            Some(Planung {
                court_id: 4,
                officials: (0, 0),
                highlight: 0,
                shuttles: 9,
            })
        };
        let neu = feld_aus_frischem_stand(
            &[sr],
            &[frisch.clone()],
            &[frisch.clone()],
            &HashSet::new(),
            &eigen,
        );
        assert_eq!(neu[0].shuttles, 9, "eigener Merkstand geht vor");
        let neu = planung_aus_frischem_stand(&[farbe], &[frisch], &eigen);
        assert_eq!(neu[0].shuttles, 9);
    }

    #[test]
    fn officials_entries_wartet_auf_die_bestaetigung_einer_unterwegs_befindlichen_feldzuweisung() {
        // Grill-Befund 08.11.2026: Die Auto-Vergabe schreibt Spiel+Feld+
        // Besetzung; im selben Lauf sah der Schiedsrichter-Abgleich danach
        // noch den alten Snapshot (Spiel ohne Feld) und schrieb
        // `court_id = 0` ohne Courts-Block hinterher — das hätte in BTP die
        // gerade gesetzte Feldzuweisung gelöscht. Getroffen hat das die
        // Übernahme des Meetingpoint-Vorab-SR.
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut m = ready_named(20, None, "C", "D");
        m.draw_id = 3;
        m.planning_id = 2001;
        let snap = snap_officials(vec![m], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        tablet
            .officials_store()
            .assign(20, crate::tablet::officials::OfficialRole::Sr, 1);
        let jetzt = now_ms();
        assert!(tablet.try_reserve_court(8, 20, jetzt));

        assert!(
            officials_entries(&tablet, &snap, &HashMap::new(), jetzt).is_empty(),
            "solange die Feldzuweisung unterwegs ist, kein eigenständiger Write mit Feld 0"
        );

        // Wird der Anspruch frei (bestätigt oder verworfen), schreibt der
        // Abgleich wieder — mit dem Feld, das der Snapshot dann zeigt.
        tablet.release_court_claim(8);
        let offen = officials_entries(&tablet, &snap, &HashMap::new(), jetzt);
        assert_eq!(offen.len(), 1);
        assert_eq!(offen[0].officials, Some((1, 0)));
    }

    // --- Schiedsrichter-Rotation (Spec schiedsrichter-management, Nr. 4) ---

    fn official_named(id: i64) -> crate::btp::model::BtpOfficial {
        crate::btp::model::BtpOfficial {
            id,
            name: format!("Schiri{id}"),
            first: String::new(),
            nationality: None,
        }
    }

    /// Snapshot mit Officials-Liste.
    fn snap_officials(matches: Vec<BtpMatch>, ids: &[i64]) -> BtpSnapshot {
        let mut s = snap_with(Vec::new(), matches, Vec::new());
        s.officials = ids.iter().copied().map(official_named).collect();
        s
    }

    /// Engine + Tablet mit eingeschaltetem Schiedsrichter-Betrieb.
    ///
    /// Die Engine hat das Turnier bereits **einmal leer gesehen**: Die
    /// Rotation bestückt nur Felder, deren Belegungswechsel sie selbst
    /// beobachtet hat, und ihr erster Blick ist immer nur Ausgangslage
    /// (siehe `officials_oncourt_prev`). Tests, die genau diesen ersten
    /// Blick prüfen, bauen ihre Engine selbst.
    fn officials_setup(rot_sr: bool, rot_ar: bool) -> (SyncEngine, TabletState) {
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        tablet.officials_store().set_rotation(rot_sr, rot_ar);
        let mut engine = SyncEngine::new();
        engine.track_officials(&snap_officials(Vec::new(), &[]), &tablet);
        (engine, tablet)
    }

    // ── Zettel-Autodruck (Spec `schiedsrichterzettel-autodruck`, E5) ──

    /// Konfiguration mit eingeschaltetem Autodruck.
    fn cfg_druck(an: bool) -> AppConfig {
        AppConfig {
            print: crate::config::PrintConfig {
                auto_enabled: an,
                printer_name: String::new(),
                trigger: PrintTrigger::Feldvergabe,
            },
            ..AppConfig::default()
        }
    }

    /// Engine + Tablet mit Schiedsrichterbetrieb und SR-Rotation.
    fn druck_setup() -> (SyncEngine, TabletState) {
        officials_setup(true, false)
    }

    // ── Druck beim Aufruf (Spec `zettel-druck-bei-aufruf`, ADR 0082) ──

    fn cfg_aufruf(an: bool) -> AppConfig {
        let mut c = cfg_druck(an);
        c.print.trigger = PrintTrigger::Aufruf;
        c
    }

    /// Ohne Rotation: Schiedsrichter kommen in diesen Tests von Hand.
    /// Spiel 7 wartet (Paarung A/B), Officials 1–3. Der Aufruf-Modus ist
    /// schon wirksam (ein erster Lauf ohne Aufrufe) — sonst merkte der
    /// erste Lauf im Test die Gerufenen als „beim Umschalten" vor.
    fn aufruf_setup() -> (SyncEngine, TabletState, BtpSnapshot) {
        let (engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![ready_named(7, None, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        assert!(engine
            .beanspruche_druckauftraege(&cfg_aufruf(true), &snap, &tablet, 0)
            .is_empty());
        (engine, tablet, snap)
    }

    fn rufe(tablet: &TabletState, match_id: i64) {
        tablet.add_preparation_call(crate::tablet::state::PreparationCall {
            match_id,
            location_id: None,
            called_at_ms: 1,
        });
    }

    fn sr(tablet: &TabletState, match_id: i64, id: i64) {
        tablet
            .officials_store()
            .assign(match_id, crate::tablet::officials::OfficialRole::Sr, id);
    }

    fn lauf(engine: &SyncEngine, tablet: &TabletState, snap: &BtpSnapshot, t: u64) -> Vec<Bezug> {
        engine
            .beanspruche_druckauftraege(&cfg_aufruf(true), snap, tablet, t)
            .into_iter()
            .map(|a| a.bezug)
            .collect()
    }

    /// Spiel 7 auf Feld 5; BTP führt `btp_sr` (0 = keiner).
    fn aufs_feld(btp_sr: i64) -> BtpMatch {
        let mut m = oncourt_named(7, 5, "A", "B");
        m.official1_id = (btp_sr > 0).then_some(btp_sr);
        m
    }

    #[test]
    fn aufruf_modus_druckt_gerufenes_spiel_ohne_feld() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        assert!(lauf(&engine, &tablet, &snap, 0).is_empty(), "nicht gerufen");
        rufe(&tablet, 7);
        assert_eq!(lauf(&engine, &tablet, &snap, 0), vec![Bezug::Spiel(7)]);
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty(), "nur einmal");
    }

    #[test]
    fn feldvergabe_modus_druckt_beim_aufruf_nicht() {
        let (engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![ready_named(7, None, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
            .is_empty());
    }

    #[test]
    fn aufruf_modus_offene_paarung_druckt_nicht() {
        let (engine, tablet, mut snap) = aufruf_setup();
        snap.matches[0].team2.clear();
        tablet.set_snapshot(snap.clone());
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        assert!(lauf(&engine, &tablet, &snap, 0).is_empty());
    }

    #[test]
    fn aufruf_modus_sr_kommt_spaeter_druckt_dann() {
        let (engine, tablet, snap) = aufruf_setup();
        rufe(&tablet, 7);
        assert!(
            lauf(&engine, &tablet, &snap, 0).is_empty(),
            "ohne SR nichts"
        );
        sr(&tablet, 7, 2);
        assert_eq!(lauf(&engine, &tablet, &snap, 1), vec![Bezug::Spiel(7)]);
    }

    #[test]
    fn aufruf_modus_ohne_aufruf_direkt_aufs_feld_druckt_mit_feld() {
        let (engine, tablet, _) = aufruf_setup();
        let snap = snap_officials(vec![aufs_feld(1)], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        assert_eq!(
            lauf(&engine, &tablet, &snap, 0),
            vec![Bezug::Feld("5".into())]
        );
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty());
    }

    #[test]
    fn sr_wechsel_druckt_erst_nach_20_s_stabil() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        assert_eq!(lauf(&engine, &tablet, &snap, 0).len(), 1);
        sr(&tablet, 7, 2);
        assert!(lauf(&engine, &tablet, &snap, 1_000).is_empty());
        assert!(lauf(&engine, &tablet, &snap, 20_999).is_empty());
        assert_eq!(lauf(&engine, &tablet, &snap, 21_000), vec![Bezug::Spiel(7)]);
    }

    #[test]
    fn sync_neustart_verliert_frist_nicht() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        sr(&tablet, 7, 2);
        lauf(&engine, &tablet, &snap, 1_000);
        // Speichern der Einstellungen baut die Engine neu — der Store lebt
        // im TabletState und behält die Frist.
        let neu = SyncEngine::new();
        assert_eq!(lauf(&neu, &tablet, &snap, 21_000), vec![Bezug::Spiel(7)]);
    }

    #[test]
    fn sr_entfernt_warnt_einmal_und_druckt_nicht() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        tablet
            .officials_store()
            .clear_assignment(7, crate::tablet::officials::OfficialRole::Sr);
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty());
        assert_eq!(
            tablet.print_warning().as_deref(),
            Some("Zettel für Spiel-Nr. 7 ungültig – Schiedsrichter entfernt")
        );
        tablet.clear_print_warning();
        assert!(lauf(&engine, &tablet, &snap, 2).is_empty());
        assert_eq!(tablet.print_warning(), None, "nur einmal");
    }

    #[test]
    fn hand_sr_bleibt_nach_ruecknahme_keine_warnung() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        tablet.remove_preparation_call(7);
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty());
        assert_eq!(tablet.print_warning(), None);
        // Erneut gerufen, derselbe SR: kein zweites Blatt.
        rufe(&tablet, 7);
        assert!(lauf(&engine, &tablet, &snap, 60_000).is_empty());
    }

    #[test]
    fn ruecknahme_gibt_rotations_sr_frei_und_warnt() {
        let (engine, tablet, snap) = aufruf_setup();
        let store = tablet.officials_store();
        store.set_rotation(true, false);
        store.set_tournament(&snap.tournament_name);
        store.sync_roster(&[1, 2, 3]);
        rufe(&tablet, 7);
        crate::tablet::meetingpoint::gerufene_besetzen(
            &tablet,
            &snap,
            chrono::NaiveDate::from_ymd_opt(2026, 11, 10).unwrap(),
        );
        let (gedruckt_mit, _) = tablet.wartende_official_ids(&snap.matches[0]);
        assert!(gedruckt_mit > 0, "Rotation hat beim Aufruf zugeteilt");
        assert_eq!(lauf(&engine, &tablet, &snap, 0), vec![Bezug::Spiel(7)]);

        tablet.remove_preparation_call(7);
        assert_eq!(tablet.wartende_official_ids(&snap.matches[0]).0, 0);
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty());
        assert!(tablet.print_warning().is_some(), "Zettel ist hinfällig");
    }

    #[test]
    fn feldvergabe_mit_abweichendem_sr_druckt_sofort_mit_feld() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        // Kurz vor der Vergabe auf 2 umgeteilt, BTP hat es übernommen.
        sr(&tablet, 7, 2);
        let am_feld = snap_officials(vec![aufs_feld(2)], &[1, 2, 3]);
        tablet.set_snapshot(am_feld.clone());
        assert_eq!(
            lauf(&engine, &tablet, &am_feld, 1),
            vec![Bezug::Feld("5".into())],
            "ohne 20 s, mit Feldnummer"
        );
        assert!(lauf(&engine, &tablet, &am_feld, 60_000).is_empty());
    }

    #[test]
    fn feldvergabe_mit_gedrucktem_sr_druckt_nichts() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        let am_feld = snap_officials(vec![aufs_feld(1)], &[1, 2, 3]);
        tablet.set_snapshot(am_feld.clone());
        assert!(lauf(&engine, &tablet, &am_feld, 1).is_empty());
        assert!(tablet.print_log().zettel(7).is_none(), "fertig");
    }

    #[test]
    fn feldvergabe_wartet_bis_btp_bestaetigt() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        // Lokal schon 2, BTP führt noch 1.
        sr(&tablet, 7, 2);
        let am_feld = snap_officials(vec![aufs_feld(1)], &[1, 2, 3]);
        tablet.set_snapshot(am_feld.clone());
        assert!(lauf(&engine, &tablet, &am_feld, 1).is_empty());
        assert!(tablet.print_log().zettel(7).is_some(), "noch offen");
        // BTP spiegelt die Umteilung.
        let bestaetigt = snap_officials(vec![aufs_feld(2)], &[1, 2, 3]);
        tablet.set_snapshot(bestaetigt.clone());
        assert_eq!(
            lauf(&engine, &tablet, &bestaetigt, 2),
            vec![Bezug::Feld("5".into())]
        );
    }

    #[test]
    fn umschalten_auf_aufruf_merkt_gerufene_vor_kein_stoss() {
        let (engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            &[1, 2, 3],
        );
        tablet.set_snapshot(snap.clone());
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        rufe(&tablet, 8); // ohne SR
                          // Bisher Feldvergabe …
        engine.beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0);
        // … jetzt umgeschaltet: 7 ist vorgemerkt, 8 nicht.
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty(), "kein Stoß");
        sr(&tablet, 8, 2);
        assert_eq!(lauf(&engine, &tablet, &snap, 2), vec![Bezug::Spiel(8)]);
        // Das vorgemerkte Spiel druckt auch am Feld nicht.
        let mut am_feld = snap.clone();
        am_feld.matches[0] = aufs_feld(1);
        tablet.set_snapshot(am_feld.clone());
        assert!(lauf(&engine, &tablet, &am_feld, 3).is_empty());
    }

    #[test]
    fn einschalten_im_aufruf_modus_merkt_vor() {
        let (engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![ready_named(7, None, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        assert!(engine
            .beanspruche_druckauftraege(&cfg_aufruf(false), &snap, &tablet, 0)
            .is_empty());
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty(), "kein Stoß");
    }

    #[test]
    fn umschalten_zurueck_auf_feldvergabe_druckt_vorab_gedruckte_nicht_am_feld() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        let am_feld = snap_officials(vec![aufs_feld(2)], &[1, 2, 3]);
        tablet.set_snapshot(am_feld.clone());
        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(true), &am_feld, &tablet, 1)
            .is_empty());
    }

    #[test]
    fn sr_betrieb_aus_keine_warnungen() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        lauf(&engine, &tablet, &snap, 0);
        tablet.officials_store().set_enabled(false);
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty());
        assert_eq!(tablet.print_warning(), None);
    }

    /// Review-Befund: Aufruf-Modus gewählt, Schiedsrichter-Betrieb aus,
    /// später eingeschaltet — das darf keinen Schwall drucken.
    #[test]
    fn sr_betrieb_einschalten_im_aufruf_modus_merkt_vor() {
        let (engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![ready_named(7, None, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        tablet.officials_store().set_enabled(false);
        assert!(lauf(&engine, &tablet, &snap, 0).is_empty());
        tablet.officials_store().set_enabled(true);
        assert!(lauf(&engine, &tablet, &snap, 1).is_empty(), "kein Stoß");
        // Ein neuer Aufruf danach druckt wie gewohnt.
        let mit_8 = snap_officials(
            vec![
                ready_named(7, None, "A", "B"),
                ready_named(8, None, "C", "D"),
            ],
            &[1, 2, 3],
        );
        tablet.set_snapshot(mit_8.clone());
        sr(&tablet, 8, 2);
        rufe(&tablet, 8);
        assert_eq!(lauf(&engine, &tablet, &mit_8, 2), vec![Bezug::Spiel(8)]);
    }

    #[test]
    fn aufruf_modus_slave_druckt_nie() {
        let (engine, tablet, snap) = aufruf_setup();
        sr(&tablet, 7, 1);
        rufe(&tablet, 7);
        let mut slave = cfg_aufruf(true);
        slave.slave_mode = true;
        assert!(engine
            .beanspruche_druckauftraege(&slave, &snap, &tablet, 0)
            .is_empty());
    }

    #[test]
    fn druckwarnung_nennt_spielnummer_ohne_feld() {
        let vorab = Druckauftrag {
            match_id: 7,
            bezug: Bezug::Spiel(12),
            vorher: None,
        };
        assert_eq!(vorab.bezug_text(), "Spiel-Nr. 12");
        assert_eq!(Druckauftrag::feld(7, "5").bezug_text(), "Feld 5");
        assert!(ungueltig_text(12).contains("Spiel-Nr. 12"));
    }

    /// Der Regelfall: Spiel steht auf dem Feld, ein Schiedsrichter ist
    /// zugeordnet — genau ein Auftrag, und nur einer.
    #[test]
    fn feld_und_schiedsrichter_ergeben_genau_einen_druckauftrag() {
        let (mut engine, tablet) = druck_setup();
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);

        let auftraege = engine.beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0);
        assert_eq!(auftraege, vec![Druckauftrag::feld(10, "5")]);
        // Der zweite Lauf sieht dasselbe Feld — und schweigt.
        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
            .is_empty());
    }

    /// **Der Fall, an dem eine Momentaufnahme scheitern würde:** Der
    /// Schiedsrichter kommt erst nach der Feldvergabe dazu. Geprüft wird
    /// ein Zustand, deshalb löst der nächste Lauf aus.
    #[test]
    fn sr_nach_der_vergabe_loest_den_druck_aus() {
        // Rotation aus: Der Schiedsrichter kommt von Hand, nicht von selbst.
        let (mut engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);

        assert!(
            engine
                .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
                .is_empty(),
            "ohne Schiedsrichter kein Blatt"
        );

        // Die Turnierleitung weist jetzt von Hand zu.
        tablet
            .officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Sr, 1);

        assert_eq!(
            engine.beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0),
            vec![Druckauftrag::feld(10, "5")],
            "sobald der Schiedsrichter steht, geht das Blatt raus"
        );
    }

    /// Ohne Schiedsrichter passiert nie etwas — auch nach beliebig vielen
    /// Läufen nicht.
    #[test]
    fn ohne_sr_wird_nicht_gedruckt() {
        let (mut engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        for _ in 0..5 {
            assert!(engine
                .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
                .is_empty());
        }
    }

    /// Ein Aufschlagrichter allein genügt nicht: Der Zettel gehört dem
    /// Schiedsrichter, der ihn führt.
    #[test]
    fn ar_allein_druckt_nicht() {
        let (mut engine, tablet) = officials_setup(false, false);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        tablet
            .officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Ar, 2);
        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
            .is_empty());
    }

    /// Ein Feldwechsel erzeugt kein zweites Blatt — es gibt höchstens
    /// einen Zettel je Spiel.
    #[test]
    fn feldwechsel_druckt_kein_zweites_blatt() {
        let (mut engine, tablet) = druck_setup();
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        assert_eq!(
            engine
                .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
                .len(),
            1
        );

        // Dasselbe Spiel steht jetzt auf Feld 7.
        let umgesetzt = snap_officials(vec![oncourt_named(10, 7, "A", "B")], &[1, 2]);
        tablet.set_snapshot(umgesetzt.clone());
        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(true), &umgesetzt, &tablet, 0)
            .is_empty());
    }

    /// Ausgeschaltet heißt ausgeschaltet — und ein Ansage-Slave druckt
    /// nie, auch wenn der Schalter an ist.
    #[test]
    fn ausgeschaltet_und_slave_drucken_nie() {
        let (mut engine, tablet) = druck_setup();
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);

        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(false), &snap, &tablet, 0)
            .is_empty());

        let mut slave = cfg_druck(true);
        slave.slave_mode = true;
        assert!(engine
            .beanspruche_druckauftraege(&slave, &snap, &tablet, 0)
            .is_empty());

        // Und nichts davon hat einen Vermerk hinterlassen: Sobald der
        // Schalter angeht, ist das Blatt fällig.
        assert_eq!(
            engine
                .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
                .len(),
            1
        );
    }

    /// Ein Spiel, das noch nicht auf dem Feld steht, bekommt nichts —
    /// Auslöser ist die Feldvergabe, nicht der Aufruf.
    #[test]
    fn ohne_feld_kein_autodruck() {
        let (mut engine, tablet) = druck_setup();
        // `ready_named` ist Scheduled ohne Feld.
        let snap = snap_officials(vec![ready_named(10, None, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        assert!(engine
            .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
            .is_empty());
    }

    /// Nach einem App-Neustart mitten im Turnier darf für die laufenden
    /// Spiele **nichts** nachgedruckt werden — sonst kämen bei zwanzig
    /// Feldern zwanzig Blatt.
    #[test]
    fn neustart_druckt_nicht_nach() {
        let dir = tempfile::tempdir().unwrap();
        let pfad = dir.path().join("gedruckt.json");
        let matches: Vec<BtpMatch> = (1..=20).map(|i| oncourt_named(i, i, "A", "B")).collect();
        let ids: Vec<i64> = (1..=20).collect();
        let snap = snap_officials(matches, &ids);

        {
            let (mut engine, tablet) = druck_setup();
            tablet.set_print_log_path(pfad.clone());
            tablet.set_snapshot(snap.clone());
            engine.track_officials(&snap, &tablet);
            assert_eq!(
                engine
                    .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
                    .len(),
                20
            );
        }

        // Neustart: frischer Zustand, dieselbe Datei, dasselbe Turnier.
        let (mut engine, tablet) = druck_setup();
        tablet.set_print_log_path(pfad);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        assert!(
            engine
                .beanspruche_druckauftraege(&cfg_druck(true), &snap, &tablet, 0)
                .is_empty(),
            "nach dem Neustart darf kein einziges Blatt nachkommen"
        );
    }

    #[test]
    fn track_officials_bestueckt_ein_neu_belegtes_feld() {
        let (mut engine, tablet) = officials_setup(true, false);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        let store = tablet.officials_store();
        assert_eq!(store.assignment(10).sr, Some(1));
        assert_eq!(store.assignment(10).ar, None, "AR-Rotation ist aus");
    }

    #[test]
    fn track_officials_laesst_beim_einschalten_laufende_spiele_in_ruhe() {
        // Feldtest Köpi-Cup 22.08.2026: Wird die Rotation mitten im Turnier
        // eingeschaltet, standen sofort an ALLEN laufenden Spielen
        // Schiedsrichter. Die Rotation gehört zum Aufruf — der erste
        // beobachtete Stand ist Ausgangslage, kein Belegungswechsel.
        let (mut engine, tablet) = officials_setup(true, true);
        let store = tablet.officials_store();
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());

        // Ohne Schiedsrichter-Betrieb läuft das Spiel an — dann schaltet die
        // Turnierleitung mitten im Turnier ein.
        store.set_enabled(false);
        engine.track_officials(&snap, &tablet);
        store.set_enabled(true);

        engine.track_officials(&snap, &tablet);
        assert_eq!(
            store.assignment(10).sr,
            None,
            "ein bereits laufendes Spiel bekommt beim Einschalten keinen SR"
        );
        assert_eq!(store.assignment(10).ar, None);

        // Und es bleibt auch in den Folgezyklen unangetastet.
        engine.track_officials(&snap, &tablet);
        assert_eq!(store.assignment(10).sr, None);
    }

    #[test]
    fn track_officials_bestueckt_nach_einem_neustart_nicht_nach() {
        // Derselbe Grund wie beim Einschalten: Nach „Übertragung stoppen /
        // starten" (jedes Speichern der Einstellungen!) und nach einem
        // App-Neustart ist der Vorher-Stand leer — ohne diese Regel sähe
        // jedes belegte Feld wie frisch belegt aus.
        let (_engine, tablet) = officials_setup(true, true);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());

        let mut neu = SyncEngine::new();
        neu.track_officials(&snap, &tablet);
        assert_eq!(
            tablet.officials_store().assignment(10).sr,
            None,
            "eine frische Engine trifft laufende Spiele als Ausgangslage an"
        );
    }

    #[test]
    fn track_officials_fuellt_eine_entfernte_zuweisung_nicht_wieder_auf() {
        // Spec Nr. 4: Bestückt wird beim NEU-Belegen. Wer bewusst ohne SR
        // spielen lässt, darf ihn nicht im nächsten Poll zurückbekommen.
        let (mut engine, tablet) = officials_setup(true, false);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        assert_eq!(tablet.officials_store().assignment(10).sr, Some(1));

        tablet
            .officials_store()
            .clear_assignment(10, crate::tablet::officials::OfficialRole::Sr);
        engine.track_officials(&snap, &tablet);
        assert_eq!(
            tablet.officials_store().assignment(10).sr,
            Some(0),
            "unverändertes Feld wird nicht neu bestückt; die Löschung bleibt \
             als ausdrückliches „keiner“ stehen — so geht sie nach BTP"
        );
    }

    #[test]
    fn track_officials_rueckt_nach_spielende_ans_ende_und_behaelt_die_zuweisung() {
        // Nach dem Spiel ans Ende der Reihenfolge (Spec Nr. 4) — die
        // Zuweisung selbst bleibt am Match stehen (Spec Nr. 11,
        // Einsatz-Ableitung).
        let (mut engine, tablet) = officials_setup(true, true);
        let snap1 = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap1.clone());
        engine.track_officials(&snap1, &tablet);
        assert_eq!(tablet.officials_store().order(), vec![1, 2, 3]);

        let snap2 = snap_officials(vec![finished_named(10, 42, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap2.clone());
        engine.track_officials(&snap2, &tablet);
        assert_eq!(
            tablet.officials_store().order(),
            vec![3, 2, 1],
            "AR (2) und SR (1) des beendeten Spiels rücken ans Ende — in der Folge \
             AR, SR, damit das Paar beim nächsten Mal getauscht hochkommt (ADR 0079)"
        );
        assert_eq!(
            tablet.officials_store().assignment(10).sr,
            Some(1),
            "Zuweisung bleibt dem beendeten Spiel erhalten"
        );
    }

    #[test]
    fn track_officials_rollenwechsel_nimmt_die_vorrolle_aus_beendeten_spielen() {
        // AK19 (ADR 0079): Zwei Felder im selben Takt, Modus C. Die Vorrolle
        // kommt aus dem beendeten Spiel 9 (SR 1, AR 2); die Besetzung von
        // Feld 3 ändert die Wahl auf Feld 7 nur über die Belegung.
        let (mut engine, tablet) = officials_setup(true, true);
        tablet
            .officials_store()
            .set_rotation_mode(crate::config::RotationMode::Rollenwechsel);
        let mut fertig = finished_named(9, 1, "X", "Y");
        fertig.official1_id = Some(1);
        fertig.official2_id = Some(2);
        let snap = snap_officials(
            vec![
                fertig,
                oncourt_named(10, 3, "A", "B"),
                oncourt_named(11, 7, "C", "D"),
            ],
            &[1, 2, 3, 4],
        );
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        let store = tablet.officials_store();
        assert_eq!(store.assignment(10).sr, Some(2), "zuletzt AR ⇒ jetzt SR");
        assert_eq!(store.assignment(10).ar, Some(1), "zuletzt SR ⇒ jetzt AR");
        assert_eq!(
            store.assignment(11).sr,
            Some(3),
            "ohne Vorgeschichte: SR zuerst"
        );
        assert_eq!(store.assignment(11).ar, Some(4));
    }

    #[test]
    fn track_officials_getrennt_rueckt_sr_und_ar_je_liste() {
        // AK8 auf Takt-Ebene: SR nur in der SR-Liste, AR nur in der AR-Liste.
        let (mut engine, tablet) = officials_setup(true, true);
        let store = tablet.officials_store();
        store.set_rotation_mode(crate::config::RotationMode::Getrennt);
        let snap1 = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2, 3]);
        // Turnier vorab binden — sonst verwirft der erste Takt den Stand.
        store.set_tournament(&snap1.tournament_name);
        store.sync_roster(&[1, 2, 3]);
        store.reorder_in(crate::tablet::officials::Reihenfolge::Ar, 3, Some(1));
        tablet.set_snapshot(snap1.clone());
        engine.track_officials(&snap1, &tablet);
        assert_eq!(store.assignment(10).sr, Some(1));
        assert_eq!(
            store.assignment(10).ar,
            Some(3),
            "AR kommt aus der AR-Liste"
        );

        let snap2 = snap_officials(vec![finished_named(10, 42, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap2.clone());
        engine.track_officials(&snap2, &tablet);
        assert_eq!(store.order(), vec![2, 3, 1]);
        assert_eq!(store.order_ar(), vec![1, 2, 3]);
    }

    #[test]
    fn track_officials_ans_ende_ruecken_ist_bei_mehreren_feldern_nach_courtid_sortiert() {
        // Zwei Felder werden im selben Zyklus fertig — welches zuerst ans
        // Ende der Reihenfolge rückt, muss wie bei der Zuteilung nach
        // CourtID sortiert sein, nicht von der HashMap-Iterationsreihenfolge
        // abhängen (sonst wäre das Ergebnis von Poll-Zyklus zu Poll-Zyklus
        // unvorhersehbar).
        let (mut engine, tablet) = officials_setup(true, true);
        let snap1 = snap_officials(
            vec![
                oncourt_named(10, 7, "A", "B"), // höhere CourtID
                oncourt_named(11, 3, "C", "D"), // niedrigere CourtID
            ],
            &[1, 2, 3, 4],
        );
        tablet.set_snapshot(snap1.clone());
        engine.track_officials(&snap1, &tablet);
        assert_eq!(tablet.officials_store().assignment(11).sr, Some(1));
        assert_eq!(tablet.officials_store().assignment(10).sr, Some(3));

        let snap2 = snap_officials(
            vec![
                finished_named(10, 1, "A", "B"),
                finished_named(11, 2, "C", "D"),
            ],
            &[1, 2, 3, 4],
        );
        tablet.set_snapshot(snap2.clone());
        engine.track_officials(&snap2, &tablet);
        assert_eq!(
            tablet.officials_store().order(),
            vec![2, 1, 4, 3],
            "Feld 3 (kleinere CourtID) rückt zuerst ans Ende (AR 2, SR 1), danach Feld 7 \
             (AR 4, SR 3) — deterministisch nach CourtID, nicht nach HashMap-Reihenfolge"
        );
    }

    #[test]
    fn track_officials_vergibt_niemanden_doppelt_ueber_zwei_felder() {
        let (mut engine, tablet) = officials_setup(true, true);
        let snap = snap_officials(
            vec![
                oncourt_named(10, 5, "A", "B"),
                oncourt_named(11, 6, "C", "D"),
            ],
            &[1, 2, 3, 4],
        );
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        let store = tablet.officials_store();
        // Feld 5 (kleinere CourtID) zuerst: 1+2, dann Feld 6: 3+4.
        assert_eq!(
            store.assignment(10),
            crate::tablet::officials::MatchOfficials {
                sr: Some(1),
                ar: Some(2)
            }
        );
        assert_eq!(
            store.assignment(11),
            crate::tablet::officials::MatchOfficials {
                sr: Some(3),
                ar: Some(4)
            }
        );
    }

    #[test]
    fn track_officials_respektiert_den_feldschalter() {
        let (mut engine, tablet) = officials_setup(true, true);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        tablet.officials_store().set_court_switches(
            5,
            crate::tablet::officials::CourtSwitches {
                sr: false,
                ar: true,
                operator: true,
            },
        );
        engine.track_officials(&snap, &tablet);
        let a = tablet.officials_store().assignment(10);
        assert_eq!(a.sr, None, "SR-Rotation ist für dieses Feld aus");
        assert_eq!(a.ar, Some(1), "AR-Rotation läuft weiter");
    }

    #[test]
    fn track_officials_raeumt_alles_wenn_der_globale_schalter_aus_ist() {
        // Spec Nr. 1: Abschalten mitten im Turnier räumt die Zuweisungen —
        // sonst bliebe ein Name in einer Anzeige hängen.
        let (mut engine, tablet) = officials_setup(true, true);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2]);
        tablet.set_snapshot(snap.clone());
        engine.track_officials(&snap, &tablet);
        assert!(!tablet.officials_store().assignments().is_empty());

        tablet.officials_store().set_enabled(false);
        engine.track_officials(&snap, &tablet);
        assert!(tablet.officials_store().assignments().is_empty());
    }

    // ── Reservierung wartender Spiele + Wartesperre (ADR 0078) ─────────

    #[test]
    fn track_officials_ueberspringt_reservierte() {
        let (mut engine, tablet) = officials_setup(true, false);
        // 1 steht in BTP vorab an Spiel 20, 2 ist von Hand für Spiel 21
        // eingeteilt — beide warten noch. Für Feld 5 bleibt nur 3.
        let mut btp_vorab = ready_named(20, None, "C", "D");
        btp_vorab.official1_id = Some(1);
        let hand = ready_named(21, None, "E", "F");
        let snap = snap_officials(
            vec![oncourt_named(10, 5, "A", "B"), btp_vorab, hand],
            &[1, 2, 3],
        );
        tablet.set_snapshot(snap.clone());
        tablet
            .officials_store()
            .assign(21, crate::tablet::officials::OfficialRole::Sr, 2);
        engine.track_officials(&snap, &tablet);
        assert_eq!(tablet.officials_store().assignment(10).sr, Some(3));
    }

    #[test]
    fn track_officials_ersetzt_die_feststehende_besetzung_nicht() {
        // AK 13: Kommt das Spiel aufs Feld, pfeift die eingeteilte Person.
        let (mut engine, tablet) = officials_setup(true, true);
        let snap = snap_officials(vec![oncourt_named(10, 5, "A", "B")], &[1, 2, 3]);
        tablet.set_snapshot(snap.clone());
        tablet
            .officials_store()
            .assign(10, crate::tablet::officials::OfficialRole::Sr, 3);
        engine.track_officials(&snap, &tablet);
        let a = tablet.officials_store().assignment(10);
        assert_eq!(a.sr, Some(3), "die Einteilung bleibt");
        assert_eq!(a.ar, Some(1), "nur der offene Dienst wird besetzt");
    }

    /// Auto-Vergabe mit Schiedsrichter-Betrieb: Felder und Officials 1–4.
    fn sr_auto_setup(
        courts: &[i64],
        matches: Vec<BtpMatch>,
    ) -> (SyncEngine, TabletState, BtpSnapshot) {
        let tablet = TabletState::default();
        tablet.officials_store().set_enabled(true);
        let mut snap = snap_officials(matches, &[1, 2, 3, 4]);
        snap.court_infos = courts.iter().map(|c| court(*c, None)).collect();
        tablet.set_snapshot(snap.clone());
        (SyncEngine::new(), tablet, snap)
    }

    /// SR (`Official1ID`) eines Spiels setzen.
    fn mit_btp_sr(mut m: BtpMatch, sr: i64) -> BtpMatch {
        m.official1_id = Some(sr);
        m
    }

    #[test]
    fn auto_assign_wartet_wenn_der_sr_noch_auf_einem_anderen_feld_pfeift() {
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1],
            vec![
                mit_btp_sr(oncourt_named(5, 9, "E", "F"), 1),
                mit_btp_sr(ready_named(7, Some(1), "A", "B"), 1),
                ready_named(8, Some(2), "C", "D"),
            ],
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(courts[0].match_id, Some(8), "7 wartet auf seinen SR");

        // Auch der AR sperrt.
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1],
            vec![
                mit_btp_sr(oncourt_named(5, 9, "E", "F"), 1),
                ready_named(7, Some(1), "A", "B"),
                ready_named(8, Some(2), "C", "D"),
            ],
        );
        tablet
            .officials_store()
            .assign(7, crate::tablet::officials::OfficialRole::Ar, 1);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(8));
    }

    #[test]
    fn auto_assign_umteilen_von_hand_loest_die_wartesperre() {
        // BTP führt 1 an Spiel 7, 1 pfeift woanders; die TL teilt 3 ein —
        // ab sofort zählt 3 (Sicht „Hand vor BTP"), 7 darf aufs Feld.
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1],
            vec![
                mit_btp_sr(oncourt_named(5, 9, "E", "F"), 1),
                mit_btp_sr(ready_named(7, Some(1), "A", "B"), 1),
            ],
        );
        tablet
            .officials_store()
            .assign(7, crate::tablet::officials::OfficialRole::Sr, 3);
        let (courts, matches) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(7));
        assert_eq!(matches[0].officials, Some((3, 0)));
    }

    #[test]
    fn auto_assign_vergibt_keine_zwei_felder_mit_derselben_person() {
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1, 2],
            vec![
                mit_btp_sr(ready_named(7, Some(1), "A", "B"), 1),
                mit_btp_sr(ready_named(8, Some(2), "C", "D"), 1),
                ready_named(9, Some(3), "E", "F"),
            ],
        );
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        let vergeben: Vec<_> = courts.iter().map(|c| (c.court_id, c.match_id)).collect();
        assert_eq!(vergeben, vec![(1, Some(7)), (2, Some(9))]);
    }

    #[test]
    fn auto_assign_zaehlt_den_sr_einer_unbestaetigten_vergabe_mit() {
        // Spiel 7 ging im letzten Lauf mit SR 1 auf Feld 1, BTP hat es noch
        // nicht bestätigt (steht noch wartend im Schnappschuss). Spiel 8 mit
        // demselben SR darf nicht auf Feld 2.
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1, 2],
            vec![
                mit_btp_sr(ready_named(7, Some(1), "A", "B"), 1),
                mit_btp_sr(ready_named(8, Some(2), "C", "D"), 1),
                ready_named(9, Some(3), "E", "F"),
            ],
        );
        engine.pending_auto.insert(1, (7, now_ms()));
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        let vergeben: Vec<_> = courts.iter().map(|c| (c.court_id, c.match_id)).collect();
        assert_eq!(vergeben, vec![(2, Some(9))]);
    }

    #[test]
    fn auto_assign_wunschfeld_haelt_nicht_frei_solange_der_sr_pfeift() {
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1],
            vec![
                mit_btp_sr(oncourt_named(5, 9, "E", "F"), 1),
                ready_named(7, Some(1), "A", "B"),
                mit_btp_sr(ready_named(8, Some(2), "C", "D"), 1),
            ],
        );
        tablet.set_wish_court(8, Some(1));
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts.len(), 1);
        assert_eq!(
            courts[0].match_id,
            Some(7),
            "das Wunschfeld wird nicht für ein Spiel freigehalten, dessen SR noch pfeift"
        );
    }

    #[test]
    fn auto_assign_ein_pausierter_reservierter_blockiert_nicht() {
        let (mut engine, tablet, snap) =
            sr_auto_setup(&[1], vec![mit_btp_sr(ready_named(7, Some(1), "A", "B"), 1)]);
        tablet.officials_store().set_paused(1, true);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn auto_assign_ohne_schiedsrichterbetrieb_keine_wartesperre() {
        // AK 19: Ohne Schiedsrichter-Betrieb bleibt alles wie bisher.
        let (mut engine, tablet, snap) = sr_auto_setup(
            &[1],
            vec![
                mit_btp_sr(oncourt_named(5, 9, "E", "F"), 1),
                mit_btp_sr(ready_named(7, Some(1), "A", "B"), 1),
                ready_named(8, Some(2), "C", "D"),
            ],
        );
        tablet.officials_store().set_enabled(false);
        let (courts, _) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(7));
    }

    #[test]
    fn auto_aufruf_hat_sr_vor_dem_ansage_auftrag_im_selben_lauf() {
        // AK2 (ADR 0080): Die Automatik ruft, der Lauf teilt im selben Takt
        // zu — der Auftrag entsteht erst danach.
        let tablet = TabletState::default();
        let mut snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        snap.officials = vec![official_named(100)];
        tablet.set_snapshot(snap.clone());
        let store = tablet.officials_store();
        store.set_enabled(true);
        store.set_rotation(true, false);
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        });
        let geaendert = crate::tablet::meetingpoint::gerufene_besetzen(
            &tablet,
            &snap,
            crate::tablet::tl::heutiges_datum(now_ms()),
        );
        assert_eq!(geaendert, vec![7]);
        assert_eq!(store.assignment(7).sr, Some(100));
    }

    #[test]
    fn aufruf_und_takt_gleichzeitig_vergeben_niemanden_doppelt() {
        // AK30: Vergabe-Sperre — zwei gerufene Partien, ein Official, zwei
        // Threads besetzen gleichzeitig.
        for _ in 0..20 {
            let tablet = std::sync::Arc::new(TabletState::default());
            let mut snap = snap_with(
                vec![court(1, None)],
                vec![ready_match(7, 1), ready_named(8, None, "C", "D")],
                Vec::new(),
            );
            snap.officials = vec![official_named(100)];
            tablet.set_snapshot(snap.clone());
            let store = tablet.officials_store();
            store.set_enabled(true);
            store.set_rotation(true, false);
            for id in [7, 8] {
                tablet.add_preparation_call(PreparationCall {
                    match_id: id,
                    location_id: None,
                    called_at_ms: 0,
                });
            }
            let heute = crate::tablet::tl::heutiges_datum(now_ms());
            let griffe: Vec<_> = (0..2)
                .map(|_| {
                    let t = tablet.clone();
                    let s = snap.clone();
                    std::thread::spawn(move || {
                        crate::tablet::meetingpoint::gerufene_besetzen(&t, &s, heute)
                    })
                })
                .collect();
            for g in griffe {
                g.join().unwrap();
            }
            let n = [7, 8]
                .iter()
                .filter(|id| store.assignment(**id).sr == Some(100))
                .count();
            assert_eq!(n, 1, "100 steht an genau einer Partie");
        }
    }

    #[test]
    fn nach_einem_sync_neustart_bleibt_die_zuteilung_und_luecken_fuellen_sich() {
        // AK10: Der Lauf ist zustandsbasiert — eine neue Engine (Speichern der
        // Einstellungen) ändert nichts Bestehendes.
        let tablet = TabletState::default();
        let mut snap = snap_with(
            vec![court(1, None)],
            vec![ready_match(7, 1), ready_named(8, None, "C", "D")],
            Vec::new(),
        );
        snap.officials = vec![official_named(100), official_named(101)];
        tablet.set_snapshot(snap.clone());
        let store = tablet.officials_store();
        store.set_enabled(true);
        store.set_rotation(true, false);
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        });
        let heute = crate::tablet::tl::heutiges_datum(now_ms());
        crate::tablet::meetingpoint::gerufene_besetzen(&tablet, &snap, heute);
        let vorher = store.assignment(7).sr;
        tablet.add_preparation_call(PreparationCall {
            match_id: 8,
            location_id: None,
            called_at_ms: 1,
        });
        // „Neue Engine": derselbe Store, erster Lauf.
        crate::tablet::meetingpoint::gerufene_besetzen(&tablet, &snap, heute);
        assert_eq!(store.assignment(7).sr, vorher);
        assert!(store.assignment(8).sr.is_some(), "Lücke gefüllt");
    }

    #[test]
    fn der_feld_write_traegt_die_von_btp_bestaetigte_aufruf_besetzung_mit() {
        // Feldbefund 14.11.2026: Gerufene Partie hatte SR/AR vom Aufruf, BTP
        // hatte sie bestätigt (lokal also nichts mehr). Der Feld-Write ließ
        // `Official1ID/2ID` weg — BTP liest das als 0 und löschte die
        // Besetzung; die Feld-Rotation sah danach ein Feld ohne SR und nahm
        // den Obersten der Liste. Fiel nur auf, wenn sich die Liste
        // inzwischen geändert hatte (Rückkehr aus der Pause).
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        snap.officials = vec![official_named(100), official_named(101)];
        tablet.set_snapshot(snap.clone());
        let store = tablet.officials_store();
        store.set_enabled(true);
        store.set_rotation(true, true);
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        });
        crate::tablet::meetingpoint::gerufene_besetzen(
            &tablet,
            &snap,
            crate::tablet::tl::heutiges_datum(now_ms()),
        );
        let (sr, ar) = (store.assignment(7).sr, store.assignment(7).ar);
        assert!(sr.is_some() && ar.is_some());

        // BTP bestätigt die Besetzung ⇒ lokal wird losgelassen.
        for m in &mut snap.matches {
            if m.id == 7 {
                m.official1_id = sr;
                m.official2_id = ar;
            }
        }
        tablet.set_snapshot(snap.clone());
        officials_loslassen(&tablet, &snap);
        assert_eq!(
            store.assignment(7).sr,
            None,
            "Vorbedingung: nur noch in BTP"
        );

        let (courts, matches) = engine.auto_assign(&cfg_auto(true, 0.0), &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(7));
        assert_eq!(
            matches[0].officials,
            Some((sr.unwrap(), ar.unwrap())),
            "der Feld-Write reassertiert die Besetzung, sonst setzt BTP sie auf 0"
        );
    }

    #[test]
    fn ein_feld_ohne_sr_schalter_loest_die_rotations_zuteilung_im_write() {
        // AK18 (ADR 0080): Kommt die gerufene Partie auf ein Feld ohne
        // SR-Rotation, reist der Rotations-SR nicht mit.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let mut snap = snap_with(vec![court(1, None)], vec![ready_match(7, 1)], Vec::new());
        snap.officials = vec![official_named(100)];
        tablet.set_snapshot(snap.clone());
        let store = tablet.officials_store();
        store.set_enabled(true);
        store.set_rotation(true, false);
        let cfg = cfg_auto(true, 0.0);
        tablet.add_preparation_call(PreparationCall {
            match_id: 7,
            location_id: None,
            called_at_ms: 0,
        });
        crate::tablet::meetingpoint::gerufene_besetzen(
            &tablet,
            &snap,
            crate::tablet::tl::heutiges_datum(now_ms()),
        );
        assert_eq!(store.assignment(7).sr, Some(100));
        let mut sw = store.court_switches(1);
        sw.sr = false;
        store.set_court_switches(1, sw);
        let (courts, matches) = engine.auto_assign(&cfg, &snap, &tablet);
        assert_eq!(courts[0].match_id, Some(7));
        assert_eq!(
            matches[0].officials,
            Some((0, 0)),
            "kein Rotations-SR im Write — ausdrücklich 0 (ein fehlendes Element \
             hieße für BTP ohnehin 0)"
        );
        assert_eq!(store.assignment(7).sr, None);
    }

    #[test]
    fn track_scorekeepers_remembers_loser_after_finish() {
        // Turnier-Regel: Der Verlierer zählt das nächste Spiel auf dem Feld.
        // Zyklus 1: Match 1 läuft auf Feld 5 — Zyklus 2: beendet, Sieger
        // Team 1 → Verlierer „B" wird als Zähltafelbediener von Feld 5 gemerkt.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, false);
        assert!(
            tablet.scorekeeper(5).is_empty(),
            "läuft noch → kein Bediener"
        );

        let snap2 = snap_with(
            Vec::new(),
            vec![finished_named(1, 42, "A", "B")],
            Vec::new(),
        );
        engine.track_scorekeepers(&snap2, &tablet, false);
        assert_eq!(tablet.scorekeeper(5), vec!["B".to_string()]);
    }

    #[test]
    fn track_scorekeepers_marks_finalized_on_court() {
        // A2 / ADR 0017, Regel b: Der Übergang OnCourt→Finished setzt den
        // Finalisiert-Merker (Feld + Match-ID) — Grundlage dafür, dem Tablet
        // `finalized:true` zu schicken und einen nachlaufenden Score zu
        // verwerfen. Zyklus 1: Match 1 läuft auf Feld 5; Zyklus 2: beendet.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, false);
        assert_eq!(
            tablet.recently_finalized(5),
            None,
            "läuft noch → nicht finalisiert"
        );
        let snap2 = snap_with(
            Vec::new(),
            vec![finished_named(1, 42, "A", "B")],
            Vec::new(),
        );
        engine.track_scorekeepers(&snap2, &tablet, false);
        assert_eq!(
            tablet.recently_finalized(5),
            Some(1),
            "beendet → Merker trägt die Match-ID"
        );
        assert!(tablet.is_match_finalized(5, 1));
        assert!(
            !tablet.is_match_finalized(5, 999),
            "andere Match-ID → nicht finalisiert"
        );
    }

    #[test]
    fn track_scorekeepers_clears_finalized_on_new_match() {
        // A2 / ADR 0017, Regel b (Ablauf des Merkers): Bekommt das Feld ein
        // NEUES Match, ist der alte Finalisiert-Merker Geschichte — sonst
        // gälte ein Score des neuen Spiels fälschlich als finalisiert.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, false);
        let snap2 = snap_with(
            Vec::new(),
            vec![finished_named(1, 42, "A", "B")],
            Vec::new(),
        );
        engine.track_scorekeepers(&snap2, &tablet, false);
        assert_eq!(tablet.recently_finalized(5), Some(1));
        // Neues Match 2 läuft nun auf Feld 5 → Merker geräumt.
        let snap3 = snap_with(Vec::new(), vec![oncourt_named(2, 5, "C", "D")], Vec::new());
        engine.track_scorekeepers(&snap3, &tablet, false);
        assert_eq!(
            tablet.recently_finalized(5),
            None,
            "neues Match räumt den Merker"
        );
    }

    #[test]
    fn scorekeeper_queue_enqueues_loser_of_regular_finish() {
        // ADR 0007: bei regulär beendetem Spiel wird der Verlierer in die
        // globale Warteschlange eingereiht (manage_queue = true).
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, true);
        assert!(tablet.scorekeeper_queue().is_empty());
        let snap2 = snap_with(
            Vec::new(),
            vec![finished_named(1, 42, "A", "B")],
            Vec::new(),
        );
        engine.track_scorekeepers(&snap2, &tablet, true);
        let q = tablet.scorekeeper_queue();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].names, vec!["B".to_string()]);
        assert_eq!(q[0].from_court_id, 5);
    }

    #[test]
    fn scorekeeper_queue_skips_walkover_finish() {
        // Walkover erzeugt keinen Zähltafelbediener (Tilo: nur reguläre Spiele).
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, true);
        let mut wo = finished_named(1, 42, "A", "B");
        wo.result = MatchResult::Walkover;
        let snap2 = snap_with(Vec::new(), vec![wo], Vec::new());
        engine.track_scorekeepers(&snap2, &tablet, true);
        assert!(tablet.scorekeeper_queue().is_empty());
    }

    #[test]
    fn scorekeeper_assignment_cleared_when_management_disabled() {
        // Review-Befund (HIGH): wird die Verwaltung mitten im Turnier aus-
        // geschaltet, darf keine alte Zuweisung in der Anzeige hängen bleiben.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.enqueue_scorekeeper(1, vec!["A".into()], 5, 1_000);
        let snap = snap_with(Vec::new(), vec![oncourt_named(9, 5, "X", "Y")], Vec::new());
        engine.track_scorekeepers(&snap, &tablet, true);
        assert!(
            tablet.assigned_scorekeeper(5).is_some(),
            "manage=on → zugewiesen"
        );
        engine.track_scorekeepers(&snap, &tablet, false);
        assert!(
            tablet.assigned_scorekeeper(5).is_none(),
            "manage=off → geräumt"
        );
    }

    #[test]
    fn scorekeeper_assignment_deterministic_by_court_order() {
        // Zwei Felder gleichzeitig neu belegt, ein Wartender ohne „eigenes Feld"
        // → das Feld mit der KLEINEREN CourtID bekommt ihn (sortierte Zuweisung,
        // nicht die zufällige HashMap-Reihenfolge).
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        tablet.enqueue_scorekeeper(1, vec!["A".into()], 99, 1_000);
        let snap = snap_with(
            Vec::new(),
            vec![
                oncourt_named(10, 3, "X", "Y"),
                oncourt_named(11, 7, "P", "Q"),
            ],
            Vec::new(),
        );
        engine.track_scorekeepers(&snap, &tablet, true);
        assert_eq!(
            tablet.assigned_scorekeeper(3),
            Some(vec!["A".to_string()]),
            "kleinere CourtID zuerst"
        );
        assert_eq!(tablet.assigned_scorekeeper(7), None, "Schlange danach leer");
    }

    #[test]
    fn scorekeeper_queue_off_when_disabled() {
        // manage_queue = false → keine Warteschlange (per-Feld-Hinweis bleibt).
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, false);
        let snap2 = snap_with(
            Vec::new(),
            vec![finished_named(1, 42, "A", "B")],
            Vec::new(),
        );
        engine.track_scorekeepers(&snap2, &tablet, false);
        assert!(tablet.scorekeeper_queue().is_empty());
        assert_eq!(
            tablet.scorekeeper(5),
            vec!["B".to_string()],
            "Hinweis bleibt"
        );
    }

    #[test]
    fn track_scorekeepers_ignores_match_leaving_court_unfinished() {
        // Verlässt ein Spiel das Feld OHNE beendet zu sein (z. B. Zuweisung in
        // BTP zurückgenommen), gibt es keinen Verlierer → kein Bediener-Eintrag.
        let mut engine = SyncEngine::new();
        let tablet = TabletState::default();
        let snap1 = snap_with(Vec::new(), vec![oncourt_named(1, 5, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap1, &tablet, false);

        let snap2 = snap_with(Vec::new(), vec![ready_named(1, None, "A", "B")], Vec::new());
        engine.track_scorekeepers(&snap2, &tablet, false);
        assert!(tablet.scorekeeper(5).is_empty());
    }

    // --- Meldeliste fuer den Hallen-Check-In (A-5) -------------------------

    /// Mini-HTTP-Mock wie in `badhub::push`: nimmt eine Anfrage entgegen,
    /// antwortet mit der vorgegebenen Statuszeile und meldet den empfangenen
    /// Rumpf zurueck.
    async fn spawn_checkin_mock(
        status_line: &'static str,
    ) -> (String, std::sync::Arc<tokio::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = vec![0u8; 65536];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                sink.lock()
                    .await
                    .push(String::from_utf8_lossy(&buf[..n]).to_string());
                // Wie badhub: jede Antwort ist ein JSON-Objekt mit `type`.
                let body = r#"{"type":"answer","status":"ok"}"#;
                let response = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(response.as_bytes()).await;
            }
        });
        (format!("http://{addr}/api/live_update.php"), seen)
    }

    fn roster_snapshot() -> BtpSnapshot {
        let mut s = snapshot();
        s.events = vec![crate::btp::model::BtpEvent {
            id: 1,
            name: "HE A".to_string(),
            discipline: crate::btp::model::Discipline::MensSingles,
        }];
        s.entries = vec![crate::btp::model::BtpEntry {
            id: 10,
            event_id: 1,
            players: vec![crate::btp::model::BtpPlayer {
                id: 1,
                name: "Anna Beispiel".to_string(),
                first: "Anna".to_string(),
                last: "Beispiel".to_string(),
                member_id: None,
                nationality: None,
                club: None,
            }],
            seed: None,
        }];
        s
    }

    impl PushTeil {
        /// Plant und sendet die Meldeliste in einem Schritt — im Produktivcode
        /// liegt der Liveticker-Push dazwischen.
        async fn push_roster_for_test(
            &mut self,
            config: &AppConfig,
            http: &reqwest::Client,
            snapshot: &BtpSnapshot,
        ) {
            if let Some(roster) = self.plan_checkin_roster(config, snapshot) {
                self.send_checkin_roster(config, http, roster).await;
            }
        }
    }

    fn checkin_config(url: String, uuid: &str, enabled: bool) -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.badhub.url = url;
        cfg.badhub.password = "pw".to_string();
        cfg.checkin.enabled = enabled;
        cfg.checkin.tournament_uuid = uuid.to_string();
        cfg
    }

    #[tokio::test]
    async fn roster_is_pushed_once_and_not_repeated_while_unchanged() {
        let (url, seen) = spawn_checkin_mock("200 OK").await;
        let cfg = checkin_config(url, "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA", true);
        let http = crate::badhub::push::build_client();
        let mut engine = PushTeil::new();
        let snap = roster_snapshot();

        engine.push_roster_for_test(&cfg, &http, &snap).await;
        engine.push_roster_for_test(&cfg, &http, &snap).await;

        let requests = seen.lock().await;
        assert_eq!(
            requests.len(),
            1,
            "unveraenderte Meldeliste nur einmal senden"
        );
        assert!(requests[0].contains("centry_list"));
        assert!(requests[0].contains("0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"));
    }

    #[tokio::test]
    async fn roster_is_not_pushed_without_a_tournament_guid() {
        // Eingeschaltet, aber nicht eingerichtet: badhub wuesste nicht, zu
        // welchem Turnier die Liste gehoert.
        let (url, seen) = spawn_checkin_mock("200 OK").await;
        let cfg = checkin_config(url, "", true);
        let http = crate::badhub::push::build_client();
        let mut engine = PushTeil::new();

        engine
            .push_roster_for_test(&cfg, &http, &roster_snapshot())
            .await;
        assert!(seen.lock().await.is_empty());
    }

    #[tokio::test]
    async fn roster_is_not_pushed_when_checkin_is_off() {
        let (url, seen) = spawn_checkin_mock("200 OK").await;
        let cfg = checkin_config(url, "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA", false);
        let http = crate::badhub::push::build_client();
        let mut engine = PushTeil::new();

        engine
            .push_roster_for_test(&cfg, &http, &roster_snapshot())
            .await;
        assert!(seen.lock().await.is_empty());
    }

    #[tokio::test]
    async fn an_old_badhub_pauses_the_roster_push_but_is_retried_later() {
        // 404 heisst hier nicht "kaputt", sondern "badhub kennt den Check-In
        // noch nicht" — dann nicht jeden Zyklus erneut anklopfen, aber auch
        // nicht fuer immer aufgeben.
        let (url, seen) = spawn_checkin_mock("404 Not Found").await;
        let cfg = checkin_config(url, "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA", true);
        let http = crate::badhub::push::build_client();
        let mut engine = PushTeil::new();
        let snap = roster_snapshot();

        engine.push_roster_for_test(&cfg, &http, &snap).await;
        assert!(!engine.tor_darf(Kanal::Meldeliste), "der Kanal pausiert");
        assert!(engine.tor_darf(Kanal::Tset), "der Liveticker läuft weiter");
        engine.push_roster_for_test(&cfg, &http, &snap).await;
        assert_eq!(
            seen.lock().await.len(),
            1,
            "innerhalb der Sperrfrist nicht erneut anklopfen"
        );
        // Dass nach 30 Minuten erneut versucht wird, prüft
        // `strecke::tests::kanal_pause_trifft_nur_den_kanal` — die Pause
        // lebt jetzt in der Strecke.
    }

    #[tokio::test]
    async fn a_failed_roster_push_is_retried_with_the_full_list() {
        // 500: last_roster bleibt leer, der naechste Zyklus sendet erneut.
        let (url, seen) = spawn_checkin_mock("500 Internal Server Error").await;
        let cfg = checkin_config(url, "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA", true);
        let http = crate::badhub::push::build_client();
        let mut engine = PushTeil::new();
        let snap = roster_snapshot();

        engine.push_roster_for_test(&cfg, &http, &snap).await;
        assert!(engine.last_roster.is_none());
        // 500 auf einem additiven Kanal: Backoff nur für diesen Kanal (5 s)
        // — nicht mehr im 5-s-Takt mit der vollen Liste, und der Liveticker
        // läuft weiter.
        assert!(engine.tor_darf(Kanal::Tset));
        engine.push_roster_for_test(&cfg, &http, &snap).await;
        assert_eq!(
            seen.lock().await.len(),
            1,
            "kein zweiter Versuch im Backoff"
        );
        assert!(
            engine.last_roster.is_none(),
            "die volle Liste steht noch aus"
        );
    }

    // ── Erst-Ansage im Kern (Spec `ansage-im-browser`, E2) ──

    /// Die Erst-Ansagen, die ein Gerät mit `auto=1` abholen würde.
    fn erst_ansagen(tablet: &TabletState, hall: &str) -> Vec<(i64, i64, String)> {
        tablet
            .announce_jobs_since(hall, 0, now_ms(), true)
            .into_iter()
            .filter_map(|j| match j.kind {
                crate::tablet::state::AnnounceJobKind::CourtAssigned { court_id, match_id } => {
                    Some((court_id, match_id, j.hall))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn erst_ansage_neues_spiel_ergibt_genau_einen_auftrag() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let leer = snap_with(vec![court(1, None), court(2, None)], Vec::new(), Vec::new());
        assert_eq!(SyncEngine::erst_ansage(&cfg, &leer, &tablet), 0);
        let belegt = snap_with(
            vec![court(1, None), court(2, None)],
            vec![oncourt_named(10, 1, "A", "B")],
            Vec::new(),
        );
        assert_eq!(SyncEngine::erst_ansage(&cfg, &belegt, &tablet), 1);
        assert_eq!(erst_ansagen(&tablet, ""), vec![(1, 10, String::new())]);
        // Der nächste Lauf mit demselben Stand legt nichts nach.
        assert_eq!(SyncEngine::erst_ansage(&cfg, &belegt, &tablet), 0);
        assert_eq!(erst_ansagen(&tablet, "").len(), 1);
    }

    /// Kriterium 19: App-Start mit laufenden Spielen — auch dann nicht,
    /// wenn der erste Stand noch leer war.
    #[test]
    fn erst_ansage_app_start_sagt_laufende_spiele_nicht_an() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let nichts = snap_with(Vec::new(), Vec::new(), Vec::new());
        assert_eq!(SyncEngine::erst_ansage(&cfg, &nichts, &tablet), 0);
        let laufend = snap_with(
            vec![court(1, None), court(2, None)],
            vec![
                oncourt_named(10, 1, "A", "B"),
                oncourt_named(11, 2, "C", "D"),
            ],
            Vec::new(),
        );
        assert_eq!(SyncEngine::erst_ansage(&cfg, &laufend, &tablet), 0);
        assert!(erst_ansagen(&tablet, "").is_empty());
    }

    /// Kriterium 20: Speichern der Einstellungen baut die Engine neu — der
    /// Stand im `TabletState` überlebt, nichts wird nachgerufen.
    #[test]
    fn erst_ansage_ueberlebt_neubau_der_engine() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let laufend = snap_with(
            vec![court(1, None)],
            vec![oncourt_named(10, 1, "A", "B")],
            Vec::new(),
        );
        let mut alt = SyncEngine::new();
        alt.track_officials(&laufend, &tablet);
        SyncEngine::erst_ansage(&cfg, &laufend, &tablet);
        drop(alt);
        let mut neu = SyncEngine::new();
        neu.track_officials(&laufend, &tablet);
        assert_eq!(SyncEngine::erst_ansage(&cfg, &laufend, &tablet), 0);
        assert!(erst_ansagen(&tablet, "").is_empty());
    }

    /// Kriterium 21: Turnierwechsel ohne Neustart — keine Ansage aller Felder.
    #[test]
    fn erst_ansage_turnierwechsel_ruft_nichts_auf() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let alt = snap_with(vec![court(1, None)], Vec::new(), Vec::new());
        SyncEngine::erst_ansage(&cfg, &alt, &tablet);
        let mut neu = snap_with(
            vec![court(1, None), court(2, None)],
            vec![
                oncourt_named(90, 1, "A", "B"),
                oncourt_named(91, 2, "C", "D"),
            ],
            Vec::new(),
        );
        neu.tournament_name = "Anderes Turnier".into();
        assert_eq!(SyncEngine::erst_ansage(&cfg, &neu, &tablet), 0);
    }

    /// Ein Ansage-Slave erzeugt nie eine Erst-Ansage (er hat seinen
    /// `MatchAnnouncer`) — und hinterlässt auch keinen Stand.
    #[test]
    fn erst_ansage_slave_erzeugt_nichts() {
        let tablet = TabletState::default();
        let slave = AppConfig {
            slave_mode: true,
            ..AppConfig::default()
        };
        let frei = snap_with(vec![court(1, None)], Vec::new(), Vec::new());
        let belegt = snap_with(
            vec![court(1, None)],
            vec![oncourt_named(10, 1, "A", "B")],
            Vec::new(),
        );
        SyncEngine::erst_ansage(&slave, &frei, &tablet);
        assert_eq!(SyncEngine::erst_ansage(&slave, &belegt, &tablet), 0);
        assert!(erst_ansagen(&tablet, "").is_empty());
    }

    /// Mehr-Hallen: Der Auftrag trägt die Halle des Felds; zugestellt wird
    /// nach Halle — und ohne `auto=1` gar nicht (LAN-Slave).
    #[test]
    fn erst_ansage_traegt_halle_und_braucht_auto() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let hallen = vec![
            BtpLocation {
                id: 1,
                name: "Halle A".into(),
            },
            BtpLocation {
                id: 2,
                name: "Halle B".into(),
            },
        ];
        let frei = snap_with(
            vec![court(1, Some(1)), court(2, Some(2))],
            Vec::new(),
            hallen.clone(),
        );
        SyncEngine::erst_ansage(&cfg, &frei, &tablet);
        let belegt = snap_with(
            vec![court(1, Some(1)), court(2, Some(2))],
            vec![
                oncourt_named(10, 1, "A", "B"),
                oncourt_named(20, 2, "C", "D"),
            ],
            hallen,
        );
        assert_eq!(SyncEngine::erst_ansage(&cfg, &belegt, &tablet), 2);
        assert_eq!(
            erst_ansagen(&tablet, "Halle A"),
            vec![(1, 10, "Halle A".to_string())]
        );
        assert_eq!(
            erst_ansagen(&tablet, "halle b"),
            vec![(2, 20, "Halle B".to_string())]
        );
        assert_eq!(erst_ansagen(&tablet, "").len(), 2);
        // Ohne `auto=1` (LAN-Ansage-Slave): keine Erst-Ansage.
        assert!(tablet
            .announce_jobs_since("", 0, now_ms(), false)
            .is_empty());
    }

    /// Die Ansage-Seiten (E1) bekommen die Erst-Ansage über den Vertoner —
    /// mit Feld und Spiel, gegen die die Seite vor dem Abspielen prüft.
    #[test]
    fn erst_ansage_erreicht_den_vertoner_der_seiten() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let t0 = now_ms();
        tablet.ansage().seite_hoert("", t0);
        // Erster Abruf des Vertoners ist Bestandsaufnahme.
        assert!(tablet.ansage_quellen_beanspruchen(t0).jobs.is_empty());
        SyncEngine::erst_ansage(
            &cfg,
            &snap_with(vec![court(1, None)], Vec::new(), Vec::new()),
            &tablet,
        );
        SyncEngine::erst_ansage(
            &cfg,
            &snap_with(
                vec![court(1, None)],
                vec![oncourt_named(10, 1, "A", "B")],
                Vec::new(),
            ),
            &tablet,
        );
        let jobs = tablet.ansage_quellen_beanspruchen(now_ms()).jobs;
        assert_eq!(jobs.len(), 1);
        assert_eq!(
            jobs[0].kind,
            crate::tablet::state::AnnounceJobKind::CourtAssigned {
                court_id: 1,
                match_id: 10
            }
        );
        // Und auf dem Draht als `court_assigned` mit courtId/matchId — so
        // kennt sie `ANSAGE_ARTEN` der Seite und der Typ im Frontend.
        let json = serde_json::to_value(&jobs[0]).unwrap();
        assert_eq!(json["kind"], "court_assigned");
        assert_eq!(json["courtId"], 1);
        assert_eq!(json["matchId"], 10);
        // Genau einmal beansprucht.
        assert!(tablet.ansage_quellen_beanspruchen(now_ms()).jobs.is_empty());
    }

    /// Turniermorgen: 26 Felder in einem Lauf — alle Aufträge bleiben
    /// liegen, auch neben einem Schwall Nachrufe der Turnierleitung.
    #[test]
    fn erst_ansage_burst_26_felder_ueberlebt_den_deckel() {
        let tablet = TabletState::default();
        let cfg = AppConfig::default();
        let felder: Vec<BtpCourt> = (1..=26).map(|c| court(c, None)).collect();
        SyncEngine::erst_ansage(
            &cfg,
            &snap_with(felder.clone(), Vec::new(), Vec::new()),
            &tablet,
        );
        let spiele: Vec<BtpMatch> = (1..=26)
            .map(|c| oncourt_named(100 + c, c, "A", "B"))
            .collect();
        assert_eq!(
            SyncEngine::erst_ansage(&cfg, &snap_with(felder, spiele, Vec::new()), &tablet),
            26
        );
        for i in 0..60 {
            tablet.publish_announce_job(
                String::new(),
                crate::tablet::state::AnnounceJobKind::Officials { court_id: i },
                now_ms(),
            );
        }
        assert_eq!(erst_ansagen(&tablet, "").len(), 26);
        // Der Deckel selbst: höchstens 128 Aufträge.
        for i in 0..200 {
            tablet.publish_announce_job(
                String::new(),
                crate::tablet::state::AnnounceJobKind::Officials { court_id: i },
                now_ms(),
            );
        }
        assert_eq!(tablet.announce_jobs_since("", 0, now_ms(), true).len(), 128);
    }

    // ── badhub-Strecke (Spec `badhub-push-entkoppeln`, PR 1) ───────────────

    use crate::badhub::strecke::PushMerker;
    use crate::badhub::testhilfe::{self, Antwort, Mock};

    fn strecken_config(url: &str) -> AppConfig {
        let mut cfg = AppConfig::default();
        cfg.badhub.url = url.to_string();
        cfg.badhub.password = "pw".to_string();
        cfg
    }

    fn mit_logo(mut cfg: AppConfig) -> AppConfig {
        cfg.tournament_logo.data = "QUJDREVG".to_string();
        cfg.tournament_logo.mime = "image/png".to_string();
        cfg
    }

    /// Die Nachrichtenarten aller gesehenen Anfragen, in Reihenfolge.
    fn arten(mock: &Mock) -> Vec<String> {
        mock.anfragen()
            .iter()
            .map(|a| {
                serde_json::from_str::<serde_json::Value>(&a.koerper)
                    .ok()
                    .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_string))
                    .unwrap_or_default()
            })
            .collect()
    }

    fn anzahl(mock: &Mock, art: &str) -> usize {
        arten(mock).iter().filter(|a| *a == art).count()
    }

    /// Ein Zyklus des badhub-Teils, ohne BTP.
    async fn zyklus(engine: &mut PushTeil, cfg: &AppConfig, snap: &BtpSnapshot) -> SyncOutcome {
        let http = crate::badhub::push::build_client_mit_fristen(
            Duration::from_millis(500),
            Duration::from_millis(800),
        );
        let tablet = TabletState::default();
        engine
            .an_badhub_senden(cfg, &http, &tablet, snap.clone())
            .await
    }

    fn vorspulen(engine: &PushTeil, d: Duration) {
        engine.tor.lock().unwrap().vorspulen(d);
    }

    #[tokio::test]
    async fn nach_transportfehler_wartet_der_naechste_zyklus() {
        // Der Server nimmt an und antwortet nie (schwarzes Loch).
        let mock = testhilfe::starten(vec![Antwort::Haengt]).await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let snap = snapshot();

        let erstes = zyklus(&mut engine, &cfg, &snap).await;
        assert!(
            matches!(erstes, SyncOutcome::PushGestoert { sekunden } if (1..=5).contains(&sekunden)),
            "war {erstes:?}"
        );
        assert_eq!(mock.anzahl(), 1, "ein Versuch, nicht vier Fristen");

        // Der nächste Zyklus (5 s später wäre die Frist gerade um; sofort
        // danach ist sie es nicht) sendet NICHTS.
        let zweites = zyklus(&mut engine, &cfg, &snap).await;
        assert!(matches!(zweites, SyncOutcome::PushGestoert { .. }));
        assert_eq!(mock.anzahl(), 1);

        // Nach der Frist genau ein weiterer Versuch — ein voller `tset`.
        vorspulen(&engine, Duration::from_secs(5));
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(arten(&mock), vec!["tset", "tset"]);
        // Zweiter Fehlversuch: die Pause ist auf 10 s gewachsen.
        vorspulen(&engine, Duration::from_secs(9));
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(mock.anzahl(), 2);
    }

    #[tokio::test]
    async fn additive_pushes_entfallen_wenn_der_tset_an_der_strecke_scheitert() {
        let cfg_fuer = |url: &str| {
            let mut cfg = checkin_config(
                url.to_string(),
                "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA",
                true,
            );
            cfg.badhub.password = "pw".to_string();
            cfg
        };
        // Gegenprobe zuerst: Im Gutfall gehen Meldeliste und Spielplan mit.
        let gut = testhilfe::starten(vec![Antwort::ok()]).await;
        let mut engine = PushTeil::new();
        zyklus(&mut engine, &cfg_fuer(&gut.url), &roster_snapshot()).await;
        assert_eq!(arten(&gut)[0], "tset");
        assert_eq!(anzahl(&gut, "centry_list"), 1);
        assert_eq!(anzahl(&gut, "sched"), 1);

        // 500 auf dem `tset`: eine Störung der Strecke — nichts Additives.
        let kaputt = testhilfe::starten(vec![Antwort::status("500 Internal Server Error")]).await;
        let mut engine = PushTeil::new();
        zyklus(&mut engine, &cfg_fuer(&kaputt.url), &roster_snapshot()).await;
        assert_eq!(arten(&kaputt), vec!["tset"]);
    }

    #[tokio::test]
    async fn nach_401_geht_kein_request_mehr_hinaus() {
        let mock = testhilfe::starten(vec![Antwort::status("401 Unauthorized")]).await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let snap = snapshot();

        let erstes = zyklus(&mut engine, &cfg, &snap).await;
        assert!(
            matches!(erstes, SyncOutcome::PushAngehalten { wand: false }),
            "war {erstes:?}"
        );
        // Auch Stunden später: kein Probe-Versuch. badhub sperrt die IP nach
        // fünf Fehlversuchen.
        for _ in 0..3 {
            vorspulen(&engine, Duration::from_secs(3600));
            let weiter = zyklus(&mut engine, &cfg, &snap).await;
            assert!(matches!(
                weiter,
                SyncOutcome::PushAngehalten { wand: false }
            ));
        }
        assert_eq!(mock.anzahl(), 1);
    }

    #[tokio::test]
    async fn meldeliste_409_wird_nicht_im_takt_wiederholt() {
        // `tset` ok, Meldeliste 409 („gehört einem anderen Verband"), danach
        // alles ok. Früher ging die volle Liste alle 5 s erneut hinaus.
        let mock = testhilfe::starten(vec![
            Antwort::ok(),
            Antwort::status("409 Conflict"),
            Antwort::ok(),
        ])
        .await;
        let mut cfg = checkin_config(
            mock.url.clone(),
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA",
            true,
        );
        cfg.badhub.password = "pw".to_string();
        let mut engine = PushTeil::new();
        let snap = roster_snapshot();

        for _ in 0..4 {
            let ergebnis = zyklus(&mut engine, &cfg, &snap).await;
            assert!(
                matches!(ergebnis, SyncOutcome::PushedFull | SyncOutcome::Idle),
                "der Liveticker läuft weiter: {ergebnis:?}"
            );
        }
        assert_eq!(arten(&mock)[..2], ["tset", "centry_list"]);
        assert_eq!(anzahl(&mock, "centry_list"), 1);
    }

    #[tokio::test]
    async fn leerer_spielplan_wird_nicht_gesendet() {
        let mock = testhilfe::starten(vec![Antwort::ok()]).await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let mut leer = snapshot();
        leer.matches.clear();

        zyklus(&mut engine, &cfg, &leer).await;
        assert_eq!(anzahl(&mock, "sched"), 0);
        // Der Kanal ist dadurch nicht gesperrt: Sobald es Spiele gibt, geht
        // der Plan hinaus.
        assert!(engine.tor_darf(Kanal::Sched));
    }

    #[tokio::test]
    async fn zweiter_versuch_traegt_kein_logo() {
        let mock = testhilfe::starten(vec![
            Antwort::status("500 Internal Server Error"),
            Antwort::ok(),
        ])
        .await;
        let cfg = mit_logo(strecken_config(&mock.url));
        let mut engine = PushTeil::new();
        let snap = snapshot();
        let hat_logo = |nr: usize| mock.anfragen()[nr].koerper.contains("tournament_logo");

        // Erster Versuch: mit Logo — und scheitert.
        zyklus(&mut engine, &cfg, &snap).await;
        assert!(hat_logo(0));

        // Zweiter Versuch nach der Frist: ohne Logo, glückt.
        vorspulen(&engine, Duration::from_secs(5));
        let zweites = zyklus(&mut engine, &cfg, &snap).await;
        assert!(matches!(zweites, SyncOutcome::PushedFull), "{zweites:?}");
        assert!(!hat_logo(1), "im Fehlerfall nie die teuerste Nutzlast");

        // Der gescheiterte Versuch MIT Logo sperrt es zehn Minuten: Auch der
        // nächste volle Stand geht ohne.
        engine.last_push_at = None;
        zyklus(&mut engine, &cfg, &snap).await;
        let dritter = arten(&mock).iter().rposition(|a| a == "tset").unwrap();
        assert!(dritter >= 2 && !hat_logo(dritter));

        // Nach der Sperre reist es wieder mit.
        vorspulen(&engine, Duration::from_secs(600));
        engine.last_push_at = None;
        zyklus(&mut engine, &cfg, &snap).await;
        let vierter = arten(&mock).iter().rposition(|a| a == "tset").unwrap();
        assert!(vierter > dritter && hat_logo(vierter));
    }

    #[tokio::test]
    async fn sync_neustart_im_fehler_sendet_kein_logo() {
        let mock = testhilfe::starten(vec![
            Antwort::status("500 Internal Server Error"),
            Antwort::ok(),
        ])
        .await;
        let cfg = mit_logo(strecken_config(&mock.url));
        let merker = std::sync::Arc::new(std::sync::Mutex::new(PushMerker::default()));
        let neue_engine = || {
            PushTeil::mit_tor(
                Strecke::neu(merker.clone(), &cfg.badhub.url, "ziel", Instant::now()).als_tor(),
            )
        };
        let snap = snapshot();

        let mut engine = neue_engine();
        zyklus(&mut engine, &cfg, &snap).await;
        assert!(mock.anfragen()[0].koerper.contains("tournament_logo"));

        // Speichern der Einstellungen: neue Engine, neue Strecke. Der Backoff
        // beginnt neu (ein Versuch sofort) — aber ohne Logo.
        let mut engine = neue_engine();
        let ergebnis = zyklus(&mut engine, &cfg, &snap).await;
        assert!(matches!(ergebnis, SyncOutcome::PushedFull), "{ergebnis:?}");
        assert_eq!(arten(&mock)[..2], ["tset", "tset"]);
        assert!(!mock.anfragen()[1].koerper.contains("tournament_logo"));
    }

    #[tokio::test]
    async fn zu_grosser_tset_mit_logo_geht_einmal_sofort_ohne() {
        let mock = testhilfe::starten(vec![
            Antwort::status("413 Payload Too Large"),
            Antwort::ok(),
        ])
        .await;
        let cfg = mit_logo(strecken_config(&mock.url));
        let mut engine = PushTeil::new();
        let ergebnis = zyklus(&mut engine, &cfg, &snapshot()).await;
        assert!(matches!(ergebnis, SyncOutcome::PushedFull), "{ergebnis:?}");
        let anfragen = mock.anfragen();
        assert!(anfragen[0].koerper.contains("tournament_logo"));
        assert!(!anfragen[1].koerper.contains("tournament_logo"));
        assert!(
            engine.logo_gesendet.is_none(),
            "ohne Logo gesendet → kein Stempel"
        );
    }

    #[tokio::test]
    async fn abgelehnter_tset_wird_nicht_im_takt_wiederholt() {
        let mock = testhilfe::starten(vec![Antwort::status("400 Bad Request")]).await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let snap = snapshot();
        let erstes = zyklus(&mut engine, &cfg, &snap).await;
        assert!(
            matches!(erstes, SyncOutcome::PushAbgelehnt { status: 400, sekunden } if sekunden <= 60),
            "{erstes:?}"
        );
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(anzahl(&mock, "tset"), 1);
        vorspulen(&engine, Duration::from_secs(60));
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(anzahl(&mock, "tset"), 2);
    }

    // ── Aus den Reviews von PR 1 ─────────────────────────────────────────

    #[tokio::test]
    async fn zyklus_meldet_drossel_mit_uhrzeit() {
        let mock = testhilfe::starten(vec![
            Antwort::status("429 Too Many Requests").mit_kopf("Retry-After: 900")
        ])
        .await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let snap = snapshot();
        let ergebnis = zyklus(&mut engine, &cfg, &snap).await;
        let SyncOutcome::PushGedrosselt { uhrzeit } = ergebnis else {
            panic!("war {ergebnis:?}");
        };
        assert_eq!(uhrzeit.len(), 5, "HH:MM: {uhrzeit}");
        // Bis zum Ablauf kein weiterer Versuch.
        vorspulen(&engine, Duration::from_secs(899));
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(mock.anzahl(), 1);
        vorspulen(&engine, Duration::from_secs(1));
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(mock.anzahl(), 2);
    }

    #[tokio::test]
    async fn zyklus_meldet_die_anmeldewand() {
        let mock = testhilfe::starten(vec![Antwort::http("401 Unauthorized", "<html>")
            .mit_kopf("WWW-Authenticate: Basic realm=\"x\"")])
        .await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let ergebnis = zyklus(&mut engine, &cfg, &snapshot()).await;
        assert!(
            matches!(ergebnis, SyncOutcome::PushAngehalten { wand: true }),
            "{ergebnis:?}"
        );
    }

    #[tokio::test]
    async fn fremdes_403_ist_eine_stoerung_kein_halt() {
        // Ein Filter im Hallen-WLAN antwortet mit 403 und HTML — badhub wurde
        // nie gefragt. Kein „Passwort prüfen", sondern Backoff.
        let mock = testhilfe::starten(vec![Antwort::http(
            "403 Forbidden",
            "<html>gesperrt</html>",
        )])
        .await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let ergebnis = zyklus(&mut engine, &cfg, &snapshot()).await;
        assert!(
            matches!(ergebnis, SyncOutcome::PushGestoert { .. }),
            "{ergebnis:?}"
        );
    }

    #[tokio::test]
    async fn abgelehnter_punkt_nennt_den_status() {
        // Voller Stand ok, der folgende Einzelpunkt wird mit 400 abgelehnt:
        // Die Statuszeile nennt den echten Status (nicht „HTTP 0"), und der
        // nächste Zyklus schickt den vollen Stand.
        // Reihenfolge der Anfragen: `tset`, `sched` (erster Zyklus), dann
        // der Einzelpunkt, dann wieder ein voller Stand.
        let mock = testhilfe::starten(vec![
            Antwort::ok(),
            Antwort::ok(),
            Antwort::status("400 Bad Request"),
            Antwort::ok(),
        ])
        .await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let mut snap = snapshot();
        snap.matches[0].status = MatchStatus::OnCourt;
        snap.matches[0].court = Some("1".to_string());
        snap.matches[0].court_id = Some(1);
        zyklus(&mut engine, &cfg, &snap).await;

        snap.matches[0].sets = vec![(17, 12)];
        let ergebnis = zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(
            arten(&mock).last().map(String::as_str),
            Some("tupdate_match")
        );
        assert!(
            matches!(ergebnis, SyncOutcome::PushAbgelehnt { status: 400, .. }),
            "{ergebnis:?}"
        );
        let voll = zyklus(&mut engine, &cfg, &snap).await;
        assert!(matches!(voll, SyncOutcome::PushedFull), "{voll:?}");
    }

    #[tokio::test]
    async fn stoerung_durch_einen_tablet_punkt_fuehrt_zum_vollen_stand() {
        let mock = testhilfe::starten(vec![Antwort::ok()]).await;
        let cfg = strecken_config(&mock.url);
        let mut engine = PushTeil::new();
        let snap = snapshot();
        zyklus(&mut engine, &cfg, &snap).await;
        assert_eq!(arten(&mock), vec!["tset", "sched"]);

        // Ein Punkt-Arbeiter meldet einen Transportfehler. Der Zyklus hätte
        // von sich aus nichts zu senden — er muss trotzdem probieren, sonst
        // bliebe die Strecke gestört und die Punkte verworfen.
        engine.tor.lock().unwrap().melden(
            Kanal::Tupdate,
            &crate::badhub::strecke::Ausgang::default(),
            None,
            Instant::now(),
        );
        let wartend = zyklus(&mut engine, &cfg, &snap).await;
        assert!(matches!(wartend, SyncOutcome::PushGestoert { .. }));
        vorspulen(&engine, Duration::from_secs(5));
        let probe = zyklus(&mut engine, &cfg, &snap).await;
        assert!(matches!(probe, SyncOutcome::PushedFull), "{probe:?}");
        assert_eq!(anzahl(&mock, "tset"), 2);
        assert!(engine.tor_darf(Kanal::Tupdate), "Punkte gehen wieder");
    }

    #[tokio::test]
    async fn verlauf_erst_mit_bestaetigtem_stand() {
        // Scheitert der `tset`, geht kein Punktverlauf: badhub verwürfe den
        // Verlauf eines Spiels, das es noch nicht kennt, still — und hier
        // gälte er als angenommen und käme nie wieder.
        let mock = testhilfe::starten(vec![
            Antwort::status("503 Service Unavailable"),
            Antwort::ok(),
        ])
        .await;
        let cfg = strecken_config(&mock.url);
        let http = crate::badhub::push::build_client_mit_fristen(
            Duration::from_millis(500),
            Duration::from_millis(800),
        );
        let tablet = TabletState::default();
        let snap = snapshot();
        assert!(
            tablet
                .timeline_store()
                .apply_rally(snap.matches[0].id, 1, 1, "A", 1, 0),
            "der Test braucht einen Verlauf"
        );
        let mut engine = PushTeil::new();

        engine
            .an_badhub_senden(&cfg, &http, &tablet, snap.clone())
            .await;
        assert_eq!(arten(&mock), vec!["tset"]);

        vorspulen(&engine, Duration::from_secs(5));
        engine
            .an_badhub_senden(&cfg, &http, &tablet, snap.clone())
            .await;
        assert_eq!(anzahl(&mock, "tverlauf"), 1, "{:?}", arten(&mock));
    }

    // ── Punktverlauf (Spec `badhub-push-entkoppeln`, PR 4) ─────────────────

    #[tokio::test]
    async fn verworfener_verlauf_gilt_nicht_als_angenommen() {
        // badhub nimmt `tset` und `sched` an, verwirft aber den Verlauf —
        // mit Status 200. Früher galt er damit als gesendet und kam nie
        // wieder.
        let verwirft = Antwort::http("200 OK", r#"{"type":"ok","rows":0,"verworfen":1}"#);
        let mock = testhilfe::starten(vec![
            Antwort::ok(),    // tset
            Antwort::ok(),    // sched
            verwirft.clone(), // tverlauf, Versuch 1
            verwirft.clone(), // Versuch 2
            verwirft,         // Versuch 3
            Antwort::ok(),    // danach alles ok
        ])
        .await;
        let cfg = strecken_config(&mock.url);
        let http = crate::badhub::push::build_client();
        let tablet = TabletState::default();
        let snap = snapshot();
        assert!(tablet
            .timeline_store()
            .apply_rally(snap.matches[0].id, 1, 1, "A", 1, 0));
        let mut engine = PushTeil::new();
        let zyklus = async |engine: &mut PushTeil| {
            engine
                .an_badhub_senden(&cfg, &http, &tablet, snap.clone())
                .await;
        };

        // Drei Durchgänge, drei Versuche — dann ist der Eintrag geparkt.
        for erwartet in 1..=3 {
            zyklus(&mut engine).await;
            assert_eq!(anzahl(&mock, "tverlauf"), erwartet);
        }
        zyklus(&mut engine).await;
        zyklus(&mut engine).await;
        assert_eq!(
            anzahl(&mock, "tverlauf"),
            3,
            "geparkt: kein vierter Versuch"
        );

        // Ein neuer voller Stand ist bestätigt → der Eintrag darf wieder, und
        // diesmal nimmt badhub ihn an.
        engine.last_push_at = None;
        zyklus(&mut engine).await;
        assert_eq!(anzahl(&mock, "tverlauf"), 4);
        zyklus(&mut engine).await;
        assert_eq!(anzahl(&mock, "tverlauf"), 4, "angenommen: kein weiterer");

        // Ein neuer Ballwechsel geht sofort wieder hinaus.
        assert!(tablet
            .timeline_store()
            .apply_rally(snap.matches[0].id, 1, 2, "B", 1, 1));
        zyklus(&mut engine).await;
        assert_eq!(anzahl(&mock, "tverlauf"), 5);
    }
}
