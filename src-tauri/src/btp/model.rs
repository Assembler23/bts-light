//! Parser: VISUALXML-Knotenbaum einer `SENDTOURNAMENTINFO`-Antwort →
//! `BtpSnapshot`.
//!
//! BTP speichert ein Round-Robin als Teilnehmer-Slots (Match-Einträge mit
//! `EntryID`) und Paarungen (Match-Einträge mit `From1`/`From2`, die auf die
//! `PlanningID` der Slots verweisen). Echte, anzeigbare Paarungen tragen
//! `IsMatch = true`. Siehe `docs/btp_protocol.md`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Serialize;

use crate::btp::xml::{self, Node};

/// Spielzustand eines Matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchStatus {
    /// Eingeplant, aber weder auf einem Court noch beendet.
    Scheduled,
    /// Aktuell einem Court zugewiesen.
    OnCourt,
    /// Mit Sieger abgeschlossen.
    Finished,
}

/// Wie ein Match entschieden wurde (BTP-Feld `ScoreStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchResult {
    /// Regulär ausgespielt.
    Normal,
    /// Kampfloser Sieg (Walkover) – kein Spiel stattgefunden.
    Walkover,
    /// Aufgabe während des Spiels.
    Retired,
    /// Disqualifikation.
    Disqualified,
}

impl MatchResult {
    /// Leitet das Ergebnis aus dem BTP-Feld `ScoreStatus` ab.
    fn from_score_status(score_status: i64) -> MatchResult {
        match score_status {
            1 => MatchResult::Walkover,
            2 => MatchResult::Retired,
            3 => MatchResult::Disqualified,
            _ => MatchResult::Normal,
        }
    }
}

/// Disziplin eines Matches, aus dem BTP-Event abgeleitet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Discipline {
    /// Herreneinzel.
    MensSingles,
    /// Dameneinzel.
    WomensSingles,
    /// Herrendoppel.
    MensDoubles,
    /// Damendoppel.
    WomensDoubles,
    /// Gemischtes Doppel.
    Mixed,
    /// Nicht bestimmbar (Event fehlt oder unbekannte IDs).
    #[default]
    Unknown,
}

impl Discipline {
    /// Leitet die Disziplin aus den BTP-Event-Feldern ab.
    /// `GameTypeID`: 1 = Einzel, 2 = Doppel. `GenderID`: 1 = Herren,
    /// 2 = Damen, 3 = Mixed.
    fn from_event(game_type_id: i64, gender_id: i64) -> Discipline {
        match (game_type_id, gender_id) {
            (_, 3) => Discipline::Mixed,
            (1, 1) => Discipline::MensSingles,
            (1, 2) => Discipline::WomensSingles,
            (2, 1) => Discipline::MensDoubles,
            (2, 2) => Discipline::WomensDoubles,
            _ => Discipline::Unknown,
        }
    }

    /// Rückfall, wenn BTP keine bekannte `GenderID` liefert: die Disziplin
    /// aus dem Event-/Draw-Namen lesen. Ein DBV-Jugendturnier (10/2026,
    /// „JE U15", „MD U17") trug Werte jenseits von 1–3 — die Disziplin war
    /// „unbekannt", die Ansage ließ Disziplin und Klasse ganz weg.
    /// Erkannt werden die Kürzel (HE … MD, MX/GD) und die ausgeschriebenen
    /// Formen, auch zweiteilig („Jungen Einzel"). „U11 offenes Doppel" nennt
    /// kein Geschlecht und bleibt `Unknown`.
    ///
    /// Dazu die englischen Kürzel MS/WS/WD/XD/MIX. **„MD" ist doppeldeutig:**
    /// im deutschen Jugend-Schema „Mädchendoppel", im englischen „Men's
    /// Doubles". Das entscheidet nicht der einzelne Name, sondern das ganze
    /// Turnier — `englisch` sagt, ob seine Events das englische Schema benutzen
    /// ([`englisches_schema`]).
    fn from_name(name: &str, englisch: bool) -> Discipline {
        let mut maennlich = false;
        let mut weiblich = false;
        let mut einzel = false;
        let mut doppel = false;
        for tok in name
            .split(|c: char| c.is_whitespace() || c == '-')
            .map(str::to_lowercase)
        {
            match tok.as_str() {
                "md" if englisch => return Discipline::MensDoubles,
                "he" | "je" | "ms" | "herreneinzel" | "jungeneinzel" => {
                    return Discipline::MensSingles
                }
                "de" | "me" | "ws" | "dameneinzel" | "mädcheneinzel" | "maedcheneinzel" => {
                    return Discipline::WomensSingles
                }
                "hd" | "jd" | "herrendoppel" | "jungendoppel" => return Discipline::MensDoubles,
                "dd" | "md" | "wd" | "damendoppel" | "mädchendoppel" | "maedchendoppel" => {
                    return Discipline::WomensDoubles
                }
                "mx" | "gd" | "xd" | "mix" | "mixed" | "gemischtes" => return Discipline::Mixed,
                "herren" | "jungen" => maennlich = true,
                "damen" | "mädchen" | "maedchen" => weiblich = true,
                "einzel" => einzel = true,
                "doppel" => doppel = true,
                _ => {}
            }
        }
        match (maennlich, weiblich, einzel, doppel) {
            (true, false, true, false) => Discipline::MensSingles,
            (false, true, true, false) => Discipline::WomensSingles,
            (true, false, false, true) => Discipline::MensDoubles,
            (false, true, false, true) => Discipline::WomensDoubles,
            _ => Discipline::Unknown,
        }
    }

    /// BTP-Felder zuerst; nur wenn sie nichts Bekanntes ergeben, die Namen
    /// (Event vor Draw) — siehe [`Discipline::from_name`].
    fn resolve(game_type_id: i64, gender_id: i64, names: &[&str], englisch: bool) -> Discipline {
        let aus_btp = Discipline::from_event(game_type_id, gender_id);
        if aus_btp != Discipline::Unknown {
            return aus_btp;
        }
        names
            .iter()
            .map(|n| Discipline::from_name(n, englisch))
            .find(|d| *d != Discipline::Unknown)
            .unwrap_or(Discipline::Unknown)
    }

    /// snake_case-Schlüssel der Disziplin – identisch zur serde-Form, für
    /// die Wire-Typen ([`relay_proto::MatchBrief`]). Der Court-Monitor und
    /// die Sprachansage lokalisieren ihn selbst.
    pub fn as_str(self) -> &'static str {
        match self {
            Discipline::MensSingles => "mens_singles",
            Discipline::WomensSingles => "womens_singles",
            Discipline::MensDoubles => "mens_doubles",
            Discipline::WomensDoubles => "womens_doubles",
            Discipline::Mixed => "mixed",
            Discipline::Unknown => "unknown",
        }
    }
}

/// Ein Spieler einer Paarung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtpPlayer {
    /// BTP-interne `PlayerID` — für Spieler-Updates im `SENDUPDATE`
    /// (`Player.LastTimeOnCourt`/`CheckedIn` beim Spielende). 0 = unbekannt.
    pub id: i64,
    /// Anzeigename ("Vorname Nachname" bzw. nur Nachname).
    pub name: String,
    /// Vorname(n) (BTP `Firstname`) – getrennt geführt, damit der
    /// Court-Monitor Vor- und Nachnamen exakt darstellen kann (statt zu
    /// raten). Leer, wenn BTP keinen Vornamen liefert.
    pub first: String,
    /// Nachname (BTP `Lastname`) – getrennt geführt, siehe `first`.
    pub last: String,
    /// Lizenznummer (BTP `MemberID`, z. B. "08-010493"), falls vorhanden.
    pub member_id: Option<String>,
    /// Nationalität als ISO-Code (BTP `Country`, z. B. "GER"), falls vorhanden.
    pub nationality: Option<String>,
    /// Verein (BTP `Player.ClubID` → `Clubs > Club.Name`), falls zugeordnet.
    pub club: Option<String>,
}

/// Eine Spielklasse des Turniers (BTP `Event`).
///
/// Trägt die Disziplin (`GameTypeID` + `GenderID`) und existiert unabhängig
/// von jeder Auslosung — anders als ein `Draw`, der erst beim Losen entsteht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtpEvent {
    /// Stabile BTP-interne EventID.
    pub id: i64,
    /// Anzeigename der Klasse, wie in BTP gepflegt (z. B. "HE" oder "HD A").
    pub name: String,
    /// Disziplin der Klasse.
    pub discipline: Discipline,
}

/// Eine Meldung zu einer Spielklasse (BTP `Entry`) — ein Spieler bei Einzel,
/// zwei bei Doppel.
///
/// **Der `Entry` kennt seine Klasse direkt** (`EventID`) und braucht dafür
/// weder Draw noch Match. Deshalb steht die Meldeliste einer Klasse schon
/// **vor** der Auslosung bereit — die Voraussetzung des Hallen-Check-Ins
/// (siehe `docs/features/spieler-check-in.md`). Die Slot-Kette
/// (`From → Slot → Entry → Player`) weiter unten setzt dagegen Matches voraus
/// und taugt dafür nicht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtpEntry {
    /// Stabile BTP-interne EntryID.
    pub id: i64,
    /// Klasse, zu der gemeldet wurde (BTP `Entry.EventID`).
    pub event_id: i64,
    /// Aufgelöste Spieler der Meldung. Nie leer — Meldungen, deren Spieler
    /// sich nicht auflösen lassen, werden verworfen (sonst stünden namenlose
    /// Einträge auf der öffentlichen Check-In-Seite).
    pub players: Vec<BtpPlayer>,
    /// Setzplatz im **Hauptfeld** (Stage-Typ 1) als fertiger Text („1",
    /// „3/4") — für den Check-In, der nur das Hauptfeld kennt (ADR 0059).
    /// `None` = ungesetzt.
    pub seed: Option<String>,
}

/// Ein Standort/eine Halle des Turniers (BTP `Location`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtpLocation {
    /// Stabile BTP-interne LocationID.
    pub id: i64,
    /// Anzeigename, z. B. „Halle 1".
    pub name: String,
}

/// Ein Spielfeld des Turniers (BTP `Court`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtpCourt {
    /// Stabile BTP-interne CourtID – die Feld-Identität. Feldnamen können
    /// sich über Hallen hinweg wiederholen, die ID nicht.
    pub id: i64,
    /// Anzeigename, z. B. „1" oder „Feld 3".
    pub name: String,
    /// LocationID der Halle, der das Feld zugeordnet ist; `None`, wenn das
    /// Feld keiner Location zugeordnet ist.
    pub location_id: Option<i64>,
    /// Sortierreihenfolge innerhalb der Halle (BTP `SortOrder`).
    pub sort_order: i64,
}

/// Ein Schiedsrichter/Aufschlagrichter des Turniers (BTP `Official`).
///
/// Gemessene Feldform (13.08.2026, `tests/btp_officials_probe.rs`): BTP
/// liefert nur `ID`, `Name`, `FirstName` und optional `Country` —
/// insbesondere **keinen Verein**. Der Stammverein wird deshalb in
/// bts-light gepflegt (docs/features/schiedsrichter-management.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtpOfficial {
    /// Stabile BTP-interne OfficialID — turnier-spezifisch, im nächsten
    /// Turnier bezeichnet dieselbe ID jemand anderen.
    pub id: i64,
    /// Nachname (BTP `Official.Name` — Schreibweise weicht von Player ab).
    pub name: String,
    /// Vorname (BTP `FirstName`); leer, wenn nicht gepflegt.
    pub first: String,
    /// Nationalität als IOC-Code (BTP `Country`, z. B. „GER"), falls
    /// gepflegt — gleicher Begriff wie `BtpPlayer::nationality`, damit der
    /// Anzeige-Schalter „Nationalität" beide Stellen meint.
    pub nationality: Option<String>,
}

impl BtpOfficial {
    /// Anzeigename „Vorname Nachname" — ohne hängende Leerzeichen, wenn
    /// ein Teil fehlt (Muster `checkin_state::display_name`).
    pub fn display_name(&self) -> String {
        match (self.first.trim(), self.name.trim()) {
            (first, "") => first.to_string(),
            ("", name) => name.to_string(),
            (first, name) => format!("{first} {name}"),
        }
    }
}

/// Eine anzeigbare Paarung.
/// Aufgelöste Zählweise eines Matches (aus dem BTP-`ScoringFormat`). BTP führt
/// die Formate zentral (`ScoringFormats`) und ordnet sie je `Stage` zu; der
/// Draw hängt über `StageID` an der Stage. Aus dem `SetType` ergeben sich
/// Spielende, Cap und die Intervall-Pausenschwelle (offizielle BWF-Werte,
/// Tabelle wie im Original-BTS).
#[derive(Debug, Clone, PartialEq)]
pub struct ScoringFormat {
    /// Anzahl Sätze (BTP `NumSets`), z. B. 3 → Best-of-3.
    pub best_of: i64,
    /// Punktzahl zum Satzgewinn (z. B. 21 oder 15).
    pub target_score: i64,
    /// Maximalpunktzahl/Cap: bei Gleichstand wird bis dahin gespielt, dann
    /// gewinnt der Führende (z. B. 30 bei 21, 21 bei 15).
    pub cap_score: i64,
    /// Punktestand, bei dem die Intervall-Pause (60 s) ausgelöst wird; `None`,
    /// wenn das Format keine reguläre Intervall-Pause je Satz kennt.
    pub interval_at: Option<i64>,
}

impl Default for ScoringFormat {
    /// Klassisch 3×21 (Cap 30, Intervall bei 11) – BTP-Standard und Fallback.
    fn default() -> Self {
        Self {
            best_of: 3,
            target_score: 21,
            cap_score: 30,
            interval_at: Some(11),
        }
    }
}

impl ScoringFormat {
    /// Leitet Spielende/Cap/Intervall aus BTP `NumSets`/`SetType`/`Score` ab.
    /// SetType-Tabelle (BWF, identisch zum Original-BTS):
    /// `0` = 3×21 (Ende 21, Cap 30, Intervall 11); `306` = 15 (21), Intervall 8;
    /// `301/304/305` = 11er-Sätze (Cap 11/15/13, keine reguläre Intervall-Pause
    /// in Mehrsatz-Formaten); `999` = Score-getrieben; sonst → klassisch 21.
    fn from_btp(num_sets: i64, set_type: i64, score: i64) -> Self {
        let best_of = if num_sets > 0 { num_sets } else { 3 };
        let (target_score, cap_score, interval_at) = match set_type {
            0 => (21, 30, Some(11)),
            301 => (11, 11, None),
            304 => (11, 15, None),
            305 => (11, 13, None),
            306 => (15, 21, Some(8)),
            999 if score > 0 => (score, score, None),
            // Unbekannter SetType: sicher auf klassisch 21 zurückfallen,
            // aber die echte Satzzahl behalten.
            _ => {
                return ScoringFormat {
                    best_of,
                    ..ScoringFormat::default()
                }
            }
        };
        ScoringFormat {
            best_of,
            target_score,
            cap_score,
            interval_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BtpMatch {
    pub id: i64,
    /// Draw-ID des Matches – zusammen mit `planning_id` adressiert es das
    /// Match beim Zurückschreiben nach BTP (`SENDUPDATE`).
    pub draw_id: i64,
    /// Planungsposition des Matches im Draw (`Match.PlanningID`).
    pub planning_id: i64,
    /// Die Ansetzungsreihenfolge innerhalb des Zeitfensters (BTP
    /// `DisplayOrder`).
    ///
    /// In BTP tragen alle Spiele eines Zeitfensters **dieselbe** angesetzte
    /// Zeit — der ganze Vormittag steht auf 9:00. Welches zuerst drankommt,
    /// sagt allein dieses Feld: Es ist die Reihenfolge der Spielliste, die
    /// die Turnierleitung ausdruckt und abarbeitet.
    ///
    /// `None` bei BTP-Wert 0. Ein solches Spiel steht in BTP **vor** den
    /// geordneten seines Zeitfensters; untereinander entscheiden Auslosung
    /// und Spielnummer (`assign::sort_key_parts`).
    pub display_order: Option<i64>,
    /// Zeilenfarbe aus BTPs Menü „Hervorheben" (`Match.Highlight`, Spec
    /// `tl-zeilenfarbe`): `0` = keine, `1`–`6` = Gelb, Pink, Orange, Blau,
    /// Grün, Lila (gemessen 05.09.2026). Werte darüber gelten als `0` —
    /// eine unbekannte Farbe falsch zu zeigen wäre schlimmer als keine.
    /// Dasselbe Feld trägt auch die Aufrufmarke des Vorbereitungs-Aufrufs
    /// (P1, `sync.rs::reconcile_highlights`, ADR 0056).
    pub highlight: u8,
    /// Verbrauchte Bälle (`Match.Shuttles`, Spec `tablet-ballzaehler`).
    /// BTP liefert das Feld an jedem Spiel, `0` = keine Angabe (gemessen
    /// 13.11.2026). Jeder Match-Write muss den Wert mittragen — ein
    /// fehlendes Element liest BTP als 0 (`btp::eigene_writes`).
    pub shuttles: i64,
    /// Die beiden Planungspositionen, aus denen die Teilnehmer kommen
    /// (`Match.From1`/`From2`) — die **Kante im Turnierbaum**, roh und
    /// ungedeutet. In einem KO-Draw zeigt sie auf die vorangehenden Spiele
    /// bzw. Setzplätze; in einer Gruppe fehlt sie.
    ///
    /// Gebraucht für die Frage, ob eine Ergebnis-Korrektur ein Folgespiel
    /// beträfe: Ein beendetes Spiel wird selbst zum Feeder-Slot der nächsten
    /// Runde, und wer den Sieger ändert, ändert damit die nächste Paarung.
    /// Wer über dieses Spiel hinausschaut, findet den Nachfolger über
    /// `from1`/`from2 == planning_id` im selben Draw.
    pub from1: Option<i64>,
    pub from2: Option<i64>,
    /// Name der Auslosung, z. B. "HE".
    pub draw_name: String,
    /// Name der Konkurrenz (BTP-Event) der Auslosung, z. B. „HD-A". Leer,
    /// wenn die Quelle keine kennt. Grundlage der Hallen-Regel je Konkurrenz.
    pub event_name: String,
    /// Disziplin des Matches (aus dem BTP-Event abgeleitet).
    pub discipline: Discipline,
    /// Klassen-Kürzel („A", „B", „U15" …) für die Ansage — aus Event- bzw.
    /// Draw-Name extrahiert ([`class_label`]). Leer, wenn keins erkennbar
    /// ist; Gruppen-/Auslosungsnamen („Gruppe 3") zählen bewusst NICHT.
    pub class_label: String,
    /// Runden-/Spielbezeichnung, z. B. "G1".
    pub round_name: String,
    /// Spielnummer (BTP `MatchNr`), falls vergeben.
    pub match_num: Option<i64>,
    /// Angesetzte Spielzeit (BTP `PlannedTime`) als sortierbarer Schlüssel
    /// `YYYYMMDDHHMM` (z. B. 202606141330), falls BTP eine Ansetzung liefert.
    /// Steuert die Reihenfolge der Auto-Feldvergabe („Zeitplan abspielen").
    /// `None`, wenn keine/ungültige Ansetzung.
    pub planned_time: Option<i64>,
    /// Team 1 (ein Spieler bei Einzel, zwei bei Doppel).
    pub team1: Vec<BtpPlayer>,
    pub team2: Vec<BtpPlayer>,
    /// EntryID von Team 1 – identifiziert die Mannschaft draw-weit
    /// eindeutig (0, falls der Platz noch offen ist). Damit lassen sich
    /// nach einer Aufgabe die übrigen Spiele derselben Mannschaft finden.
    pub entry1_id: i64,
    /// EntryID von Team 2 (0, falls der Platz noch offen ist).
    pub entry2_id: i64,
    /// Setzplatz von Team 1 als fertiger Text („1", „3/4") — die Setzung
    /// an der Stage dieses Draws, sonst die Hauptfeld-Setzung derselben
    /// Meldung (ADR 0059). `None` = ungesetzt oder Platz noch offen.
    pub team1_seed: Option<String>,
    /// Setzplatz von Team 2, Regel wie `team1_seed`.
    pub team2_seed: Option<String>,
    /// Court-Name, falls dem Match ein Court zugewiesen ist. Achtung: bei
    /// Mehr-Hallen-Turnieren nicht eindeutig – für Identität `court_id`.
    pub court: Option<String>,
    /// CourtID (stabile Feld-Identität) des zugewiesenen Felds; `None`,
    /// wenn das Match keinem Feld zugewiesen ist.
    pub court_id: Option<i64>,
    /// **Geplanter Spielort** (`Match.LocationID`) — die Halle, in der das
    /// Spiel stattfinden soll, schon **bevor** es auf ein Feld kommt.
    ///
    /// Nur gefüllt, wenn das Turnier die Spalte „Spielort" pflegt: In zwei
    /// älteren Mitschnitten fehlte sie durchgehend, weshalb sie hier lange
    /// gar nicht gelesen wurde. Am 09.08.2026 an einem echten Turnier
    /// gemessen, das sie pflegt — dort trugen 48 Matches eine `LocationID`,
    /// die meisten davon ohne jede Feldzuweisung.
    pub location_id: Option<i64>,
    /// **Schiedsrichter** des Spiels (BTP `Match.Official1ID` →
    /// `Officials > Official`). Semantik am 13.08.2026 an der BTP-Maske
    /// verifiziert: Official1 = Schiedsrichter. Nur gefüllt, wenn gepflegt.
    pub official1_id: Option<i64>,
    /// **Aufschlagrichter** des Spiels (BTP `Match.Official2ID`);
    /// Official2 = Aufschlagrichter (gemessen wie `official1_id`).
    pub official2_id: Option<i64>,
    /// Satz-Ergebnisse als (Team1, Team2)-Punkte.
    pub sets: Vec<(i64, i64)>,
    /// Sieger: 1 oder 2, falls entschieden.
    pub winner: Option<u8>,
    /// Art der Entscheidung (normal, Walkover, Aufgabe, Disqualifikation).
    pub result: MatchResult,
    pub status: MatchStatus,
    /// Zeitpunkt (Unix-Millisekunden), zu dem das Match erstmals als
    /// beendet erkannt wurde. BTP liefert keinen End-Zeitstempel – dieses
    /// Feld wird von der Sync-Engine gesetzt, nicht vom Parser.
    pub finished_at: Option<u64>,
    /// Die Pflichtpause (Millisekunden), die beim Spielende galt — zusammen
    /// mit `finished_at` von der Sync-Engine gesetzt, nie vom Parser. Damit
    /// wirkt eine später geänderte Pausenzeit nur auf Spiele, die danach
    /// enden. `None` = unbekannt (Altbestand), dann gilt der aktuelle Wert.
    pub pause_ms: Option<u64>,
    /// Zeitpunkt (Unix-Millisekunden), zu dem die Turnierleitung das Match
    /// „in Vorbereitung" gerufen hat. Transientes Feld: BTP kennt keinen
    /// Vorbereitungs-Zustand – der Parser schreibt immer `None`, gesetzt
    /// wird es ausschließlich von [`crate::tablet::state::TabletState::apply_preparation_calls`].
    pub preparation_call_ts: Option<u64>,
    /// Halle, für die der Aufruf gilt (aufgelöster `Location`-Name), falls
    /// hallenweise gerufen wurde. Transientes Feld wie `preparation_call_ts`:
    /// der Parser schreibt immer `None`.
    pub preparation_hall: Option<String>,
    /// Aufruf-Rang (Position in der Liste der aktiven Aufrufe, ADR 0077) —
    /// gestempelt im selben Moment wie `preparation_call_ts`, damit der
    /// Liveticker gerufene Spiele in Aufruf-Reihenfolge zeigt. Transient,
    /// der Parser schreibt immer `None`.
    pub preparation_call_rank: Option<usize>,
    /// Zählweise des Matches (Sätze, Spielende, Cap, Intervall-Schwelle) –
    /// aus dem BTP-`ScoringFormat` der Stage des Draws aufgelöst. Steuert auf
    /// dem Tablet Satzgewinn und Pausen. Default = 3×21.
    pub scoring: ScoringFormat,
}

/// Aufbereiteter Turnier-Stand aus einer `SENDTOURNAMENTINFO`-Antwort.
#[derive(Debug, Clone, PartialEq)]
pub struct BtpSnapshot {
    pub tournament_name: String,
    /// Mindest-Pause zwischen zwei Spielen eines Spielers in Minuten
    /// (BTP-Setting 1303). `None`, wenn BTP keine Pause gesetzt hat. Die
    /// Auto-Feldvergabe ruft einen Spieler erst nach dieser Pause wieder auf.
    pub rest_minutes: Option<i64>,
    pub matches: Vec<BtpMatch>,
    /// Alle Court-Namen des Turniers (BTP-Reihenfolge), auch leere Courts –
    /// damit der Tablet-Server jedem Court eine Adresse zuordnen kann.
    pub courts: Vec<String>,
    /// Standorte/Hallen des Turniers (BTP `Locations`). Leer bei Turnieren
    /// ohne Standort-Angabe; ab zwei Einträgen liegt ein Mehr-Hallen-
    /// Turnier vor.
    pub locations: Vec<BtpLocation>,
    /// Alle Felder mit Identität (CourtID), Hallen-Zuordnung und
    /// Sortierreihenfolge – sortiert nach Halle und BTP-`SortOrder`.
    pub court_infos: Vec<BtpCourt>,
    /// Spielklassen des Turniers (BTP `Events`), nach EventID sortiert.
    /// Leer, wenn BTP keine Events liefert.
    pub events: Vec<BtpEvent>,
    /// Meldeliste des Turniers (BTP `Entries`), nach EntryID sortiert —
    /// **auch für Klassen ohne Auslosung**. Grundlage des Hallen-Check-Ins.
    pub entries: Vec<BtpEntry>,
    /// Schiedsrichterliste des Turniers (BTP `Officials`) in
    /// Dokumentreihenfolge. Leer, wenn das Turnier keine Schiedsrichter
    /// pflegt — der Normalfall, kein Fehler.
    pub officials: Vec<BtpOfficial>,
}

impl BtpSnapshot {
    /// Ist das ein Mehr-Hallen-Turnier? Ab zwei `Locations` liegen mehrere
    /// Hallen vor – erst dann zeigt bts-light Hallen-Bezeichnungen an.
    pub fn is_multi_hall(&self) -> bool {
        self.locations.len() >= 2
    }

    /// Hallenname (BTP-`Location`-Name) eines Felds. Leer bei Ein-Hallen-
    /// Turnieren oder wenn das Feld keiner auflösbaren Halle zugeordnet ist.
    pub fn court_location_name(&self, court_id: i64) -> String {
        if !self.is_multi_hall() {
            return String::new();
        }
        let Some(location_id) = self
            .court_infos
            .iter()
            .find(|c| c.id == court_id)
            .and_then(|c| c.location_id)
        else {
            return String::new();
        };
        self.locations
            .iter()
            .find(|l| l.id == location_id)
            .map(|l| l.name.clone())
            .unwrap_or_default()
    }

    /// Official zu einer BTP-`OfficialID` — die eine Auflösungsstelle für
    /// `BtpMatch::official1_id`/`official2_id` (Rotation, Konflikt-Prüfung,
    /// Anzeige), statt dass jeder Aufrufer die Liste selbst durchsucht.
    pub fn official(&self, id: i64) -> Option<&BtpOfficial> {
        self.officials.iter().find(|o| o.id == id)
    }

    /// Anzeige-Bezeichnung eines Felds für Monitore und Tablets. Bei einem
    /// Mehr-Hallen-Turnier mit auflösbarer Halle `"{Halle} · {Feld}"`
    /// (z. B. „Halle 2 · 6"), sonst nur der Feldname.
    pub fn court_display_label(&self, court_id: i64) -> String {
        let court_name = self
            .court_infos
            .iter()
            .find(|c| c.id == court_id)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let location = self.court_location_name(court_id);
        if location.is_empty() {
            court_name
        } else {
            format!("{location} · {court_name}")
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("Antwort enthält keine <Tournament>-Daten")]
    NoTournament,
}

/// Parst den Knotenbaum einer `SENDTOURNAMENTINFO`-Antwort.
pub fn parse_snapshot(nodes: &[Node]) -> Result<BtpSnapshot, ModelError> {
    let tournament = xml::find(nodes, "Result")
        .and_then(|r| xml::find(r.children(), "Tournament"))
        .ok_or(ModelError::NoTournament)?;
    let t = tournament.children();

    let clubs = id_name_map(t, "Clubs");
    let players = player_map(t, &clubs);
    let entries = entry_map(t);
    let slots = slot_map(t);
    let courts = court_map(t);
    let draws = draw_map(t);
    let disciplines = draw_discipline_map(t);
    let classes = draw_class_map(t);
    let scoring = scoring_by_draw(t);
    let seeds = SeedIndex::aus(t);

    // Court-Namen nach CourtID sortiert – das ergibt die BTP-Anlegereihenfolge.
    let mut court_pairs: Vec<(&i64, &String)> = courts.iter().collect();
    court_pairs.sort_by_key(|(id, _)| **id);
    let court_names: Vec<String> = court_pairs.into_iter().map(|(_, n)| n.clone()).collect();

    Ok(BtpSnapshot {
        tournament_name: setting_str(t, 1001).unwrap_or_default(),
        // BTP-Setting 1303 = Mindest-Pause zwischen Spielen (Minuten).
        rest_minutes: setting_int(t, 1303).filter(|&m| m > 0),
        matches: parse_matches(
            t,
            &players,
            &entries,
            &slots,
            &courts,
            &draws,
            &disciplines,
            &classes,
            &scoring,
            &seeds,
        ),
        courts: court_names,
        locations: location_list(t),
        court_infos: court_list(t),
        events: event_list(t),
        entries: entry_list(t, &players, &seeds),
        officials: official_list(t),
    })
}

// --- Lookup-Tabellen ------------------------------------------------------

/// PlayerID → Spielerdaten.
fn player_map(t: &[Node], clubs: &HashMap<i64, String>) -> HashMap<i64, BtpPlayer> {
    let mut map = HashMap::new();
    let Some(players) = xml::find(t, "Players") else {
        return map;
    };
    for p in players.children() {
        let Some(id) = child_int(p, "ID") else {
            continue;
        };
        let last = child_str(p, "Lastname").unwrap_or_default();
        let first = child_str(p, "Firstname").unwrap_or_default();
        let name = if first.is_empty() {
            last.to_string()
        } else {
            format!("{first} {last}")
        };
        map.insert(
            id,
            BtpPlayer {
                id,
                name,
                first: first.to_string(),
                last: last.to_string(),
                member_id: child_str(p, "MemberID").map(String::from),
                nationality: child_str(p, "Country").map(String::from),
                // Verein über Player.ClubID auflösen (fehlt → kein Verein).
                club: child_int(p, "ClubID").and_then(|cid| clubs.get(&cid).cloned()),
            },
        );
    }
    map
}

/// EntryID → enthaltene PlayerIDs (eine bei Einzel, zwei bei Doppel).
fn entry_map(t: &[Node]) -> HashMap<i64, Vec<i64>> {
    let mut map = HashMap::new();
    let Some(entries) = xml::find(t, "Entries") else {
        return map;
    };
    for e in entries.children() {
        let Some(id) = child_int(e, "ID") else {
            continue;
        };
        let player_ids = ["Player1ID", "Player2ID"]
            .iter()
            .filter_map(|field| child_int(e, field))
            .collect();
        map.insert(id, player_ids);
    }
    map
}

/// Spielklassen des Turniers (BTP `Events`), nach EventID sortiert.
fn event_list(t: &[Node]) -> Vec<BtpEvent> {
    let Some(events) = xml::find(t, "Events") else {
        return Vec::new();
    };
    let englisch = englisches_schema(t);
    let mut list: Vec<BtpEvent> = events
        .children()
        .iter()
        .filter_map(|e| {
            let id = child_int(e, "ID")?;
            let name = child_str(e, "Name").unwrap_or_default();
            Some(BtpEvent {
                id,
                name: name.to_string(),
                discipline: Discipline::resolve(
                    child_int(e, "GameTypeID").unwrap_or_default(),
                    child_int(e, "GenderID").unwrap_or_default(),
                    &[name],
                    englisch,
                ),
            })
        })
        .collect();
    list.sort_by_key(|e| e.id);
    list
}

/// BTP-`StageType`-Werte, gemessen am echten Mitschnitt
/// (`tests/fixtures/btp-tournament*.bin`): 1 = Hauptfeld, 2 = Qualifikation,
/// 8 = Playoff, 9998 = Reserve, 9999 = Ausschließen. Der **Typ** ist stabil —
/// der Stage-**Name** ist frei benennbar und taugt nicht zum Filtern.
const STAGE_HAUPTFELD: i64 = 1;
const STAGE_QUALIFIKATION: i64 = 2;
const STAGE_RESERVE: i64 = 9998;
const STAGE_AUSSCHLIESSEN: i64 = 9999;

/// Setzplatz als Anzeigetext aus BTPs `StageEntry.Seed1`/`Seed2` — die
/// **einzige** Formatierungsstelle (ADR 0059); alle Abnehmer setzen nur noch
/// die Klammern. `Seed1` ist der Platz bzw. die Untergrenze, `Seed2` die
/// Obergrenze eines geteilten Platzes (gemessen 12.10.2026).
///
/// Werte ≤ 0 gelten als fehlend. Bewusst großzügig (Spec-Entscheidung): Ein
/// Eintrag mit nur `Seed2` zeigt diesen Wert, eine verkehrt herum gelieferte
/// Spanne wird aufsteigend gezeigt.
pub fn seed_text(seed1: Option<i64>, seed2: Option<i64>) -> Option<String> {
    let lo = seed1.filter(|&v| v > 0);
    let hi = seed2.filter(|&v| v > 0);
    match (lo, hi) {
        (Some(a), Some(b)) if a == b => Some(a.to_string()),
        (Some(a), Some(b)) => Some(format!("{}/{}", a.min(b), a.max(b))),
        (Some(a), None) | (None, Some(a)) => Some(a.to_string()),
        (None, None) => None,
    }
}

/// Setzplätze des Turniers, einmal je Snapshot aus `StageEntries` gelesen.
///
/// BTP führt die Setzung **je Stage**: Eine Meldung, die aus der Gruppe ins
/// Playoff kommt, trägt sie an beiden `StageEntry`-Einträgen. Ein Spiel zeigt
/// deshalb die Setzung der Stage seines Draws und fällt nur ohne eine solche
/// auf die Hauptfeld-Setzung zurück (Spec `setzplaetze-anzeigen`).
#[derive(Debug, Default)]
struct SeedIndex {
    /// (EntryID, StageID) → Text.
    by_stage: HashMap<(i64, i64), String>,
    /// EntryID → Text an der Stage mit Typ Hauptfeld.
    main: HashMap<i64, String>,
    /// DrawID → StageID.
    draw_stage: HashMap<i64, i64>,
}

impl SeedIndex {
    fn aus(t: &[Node]) -> Self {
        let mut stage_type: HashMap<i64, i64> = HashMap::new();
        if let Some(group) = xml::find(t, "Stages") {
            for s in group.children() {
                if let (Some(id), Some(ty)) = (child_int(s, "ID"), child_int(s, "StageType")) {
                    stage_type.insert(id, ty);
                }
            }
        }
        let mut index = SeedIndex::default();
        if let Some(group) = xml::find(t, "Draws") {
            for d in group.children() {
                if let (Some(id), Some(stage)) = (child_int(d, "ID"), child_int(d, "StageID")) {
                    index.draw_stage.insert(id, stage);
                }
            }
        }
        if let Some(group) = xml::find(t, "StageEntries") {
            for se in group.children() {
                let (Some(entry), Some(stage)) =
                    (child_int(se, "EntryID"), child_int(se, "StageID"))
                else {
                    continue;
                };
                let Some(text) = seed_text(child_int(se, "Seed1"), child_int(se, "Seed2")) else {
                    continue;
                };
                if stage_type.get(&stage) == Some(&STAGE_HAUPTFELD) {
                    index.main.insert(entry, text.clone());
                }
                index.by_stage.insert((entry, stage), text);
            }
        }
        index
    }

    /// Setzung einer Spielseite: erst die Stage des Draws, dann das
    /// Hauptfeld. Ein offener Platz (`entry_id == 0`) ist nie gesetzt.
    fn fuer(&self, draw_id: i64, entry_id: i64) -> Option<String> {
        if entry_id == 0 {
            return None;
        }
        self.draw_stage
            .get(&draw_id)
            .and_then(|stage| self.by_stage.get(&(entry_id, *stage)))
            .or_else(|| self.main.get(&entry_id))
            .cloned()
    }
}

/// EntryIDs, die NICHT aufs Hauptfeld gehören (Filter der Check-In-Liste).
///
/// BTP ordnet Meldungen einer Stage zu (Hauptfeld, Qualifikation, Reserve,
/// Ausschließen). Auf der Check-In-Liste sollen nur Hauptfeld-Meldungen
/// stehen — Reservisten und Ausgeschlossene sollen sich nicht einchecken,
/// reine Quali-Teilnehmer erst, wenn sie sich qualifiziert haben.
///
/// Drei Quellen, defensiv kombiniert:
///
///  1. **`StageEntries`** — der Container, den BTP je Meldung führt
///     (`EntryID` → `StageID`). **In echten Turnieren die maßgebliche
///     Quelle** (Struktur-Probe 2026-08-12: HE C = 26 Hauptfeld / 1
///     Reserve / 4 Ausschließen ausschließlich hierüber; `Entry.StageID`
///     war leer). Eine Zuordnung auf eine Reserve-/Ausschließen-/Quali-
///     Stage schließt aus; eine auf Hauptfeld/Playoff hält.
///  2. **Direkt am Entry** (`Entry.StageID`), falls BTP es doch liefert —
///     in den Mitschnitten nie beobachtet, aber als Rückfall belassen.
///  3. **Über die Platzierung**: ein Entry, der ausschließlich in Draws von
///     Qualifikations-Stages steht, gehört (noch) nicht aufs Hauptfeld. Wer
///     sich qualifiziert, bekommt einen Slot in einem Hauptfeld-Draw und
///     fällt damit wieder aus dieser Menge. Playoff zählt bewusst zur
///     Hauptfeld-Seite (Turnierverlauf, keine Vorqualifikation).
///
/// Eine Hauptfeld-Evidenz aus IRGENDEINER Quelle rettet (im Zweifel steht
/// jemand zu viel auf der Liste, nie zu wenig).
///
/// **Unplatzierte Meldungen bleiben unangetastet**: vor der Auslosung gibt es
/// keine Slots, und genau dann muss die Meldeliste vollständig sein — die
/// Kern-Eigenschaft des Check-Ins (docs/spieler-check-in.md). Nicht
/// auflösbare Stage-Verweise kosten die Meldung ebenfalls nie: im Zweifel
/// steht jemand zu viel auf der Liste, nie jemand zu wenig.
fn non_main_stage_entries(t: &[Node]) -> HashSet<i64> {
    // StageID → StageType.
    let mut stage_type: HashMap<i64, i64> = HashMap::new();
    if let Some(group) = xml::find(t, "Stages") {
        for s in group.children() {
            if let (Some(id), Some(ty)) = (child_int(s, "ID"), child_int(s, "StageType")) {
                stage_type.insert(id, ty);
            }
        }
    }
    let ist_nicht_hauptfeld =
        |ty: i64| ty == STAGE_QUALIFIKATION || ty == STAGE_RESERVE || ty == STAGE_AUSSCHLIESSEN;

    // Platzierungs-Evidenz ZUERST: je Entry, ob er irgendwo hauptfeld-seitig
    // bzw. irgendwo nicht-hauptfeld-seitig in einem Draw steht. Draws ohne
    // auflösbare Stage liefern keine Evidenz (weder dafür noch dagegen).
    let mut draw_type: HashMap<i64, i64> = HashMap::new();
    if let Some(group) = xml::find(t, "Draws") {
        for d in group.children() {
            if let (Some(id), Some(ty)) = (
                child_int(d, "ID"),
                child_int(d, "StageID").and_then(|s| stage_type.get(&s).copied()),
            ) {
                draw_type.insert(id, ty);
            }
        }
    }
    let mut hauptfeld_platziert: HashSet<i64> = HashSet::new();
    let mut quali_platziert: HashSet<i64> = HashSet::new();
    if let Some(matches) = xml::find(t, "Matches") {
        for m in matches.children() {
            let (Some(draw), Some(entry)) = (child_int(m, "DrawID"), child_int(m, "EntryID"))
            else {
                continue;
            };
            let Some(&ty) = draw_type.get(&draw) else {
                continue;
            };
            if ist_nicht_hauptfeld(ty) {
                quali_platziert.insert(entry);
            } else {
                hauptfeld_platziert.insert(entry);
            }
        }
    }

    // Quelle 1: StageEntries (EntryID → StageID). In echten Daten die
    // maßgebliche Zuordnung. Je Entry Hauptfeld- bzw. Nicht-Hauptfeld-
    // Evidenz sammeln; unauflösbare Stages liefern keine.
    let mut se_hauptfeld: HashSet<i64> = HashSet::new();
    let mut se_nicht: HashSet<i64> = HashSet::new();
    if let Some(group) = xml::find(t, "StageEntries") {
        for se in group.children() {
            let (Some(entry), Some(stage)) = (child_int(se, "EntryID"), child_int(se, "StageID"))
            else {
                continue;
            };
            match stage_type.get(&stage).copied() {
                Some(ty) if ist_nicht_hauptfeld(ty) => {
                    se_nicht.insert(entry);
                }
                Some(_) => {
                    se_hauptfeld.insert(entry);
                }
                None => {}
            }
        }
    }

    // Hauptfeld-Evidenz aus IRGENDEINER Quelle rettet.
    let hat_hauptfeld =
        |entry: i64| hauptfeld_platziert.contains(&entry) || se_hauptfeld.contains(&entry);

    let mut raus: HashSet<i64> = HashSet::new();

    // Quelle 1: StageEntries-Zuordnung auf Reserve/Ausschließen/Quali.
    for &entry in &se_nicht {
        if !hat_hauptfeld(entry) {
            raus.insert(entry);
        }
    }

    // Quelle 3: ausschließlich in Nicht-Hauptfeld-Draws platziert.
    for &entry in &quali_platziert {
        if !hat_hauptfeld(entry) {
            raus.insert(entry);
        }
    }

    // Quelle 2: direkte Stage-Zuordnung am Entry (Rückfall).
    if let Some(entries) = xml::find(t, "Entries") {
        for e in entries.children() {
            let (Some(id), Some(stage)) = (child_int(e, "ID"), child_int(e, "StageID")) else {
                continue;
            };
            if stage_type
                .get(&stage)
                .is_some_and(|&ty| ist_nicht_hauptfeld(ty))
                && !hat_hauptfeld(id)
            {
                raus.insert(id);
            }
        }
    }

    raus
}

/// Zuletzt protokollierte Zahl gefilterter Meldungen — die Zeile erscheint
/// nur, wenn sich die Zahl aendert (auch zurueck auf 0, denn dass der Filter
/// nicht mehr greift, ist genauso eine Nachricht wie dass er greift).
static HAUPTFELD_FILTER_GEMELDET: AtomicUsize = AtomicUsize::new(0);

/// Meldet die Zahl der aus der Check-In-Liste gefilterten Meldungen, wenn sie
/// sich seit der letzten Meldung geaendert hat.
fn melde_hauptfeld_filter(gefiltert: usize) {
    melde_hauptfeld_filter_mit(&HAUPTFELD_FILTER_GEMELDET, gefiltert);
}

/// Die Regel dahinter mit austauschbarem Merker, damit der Test nicht am
/// prozessweiten Zaehler haengt (Tests laufen parallel). Liefert `true`, wenn
/// eine Zeile geschrieben wurde.
fn melde_hauptfeld_filter_mit(merker: &AtomicUsize, gefiltert: usize) -> bool {
    let vorher = merker.swap(gefiltert, Ordering::Relaxed);
    if vorher == gefiltert {
        return false;
    }
    tracing::info!(
        anzahl = gefiltert,
        vorher,
        "Meldungen ausserhalb des Hauptfelds aus der Check-In-Liste gefiltert \
         (Qualifikation/Reserve/Ausschliessen)"
    );
    true
}

/// Meldeliste des Turniers (BTP `Entries`) mit aufgelösten Spielern, nach
/// EntryID sortiert.
///
/// Anders als [`entry_map`] (die nur `EntryID → PlayerIDs` für die
/// Match-Auflösung liefert) wird hier die `EventID` **mitgeführt** — sie ist
/// der Grund, warum die Meldeliste ohne Auslosung auskommt.
///
/// Meldungen ohne auflösbare Spieler werden verworfen: ein Eintrag ohne Namen
/// wäre auf der Check-In-Seite nicht anklickbar und nur verwirrend. Ebenso
/// verworfen werden Meldungen, die laut Stage-Zuordnung nicht aufs Hauptfeld
/// gehören ([`non_main_stage_entries`]) — Reservisten, Ausgeschlossene und
/// reine Quali-Platzierungen haben auf der Check-In-Liste nichts verloren.
fn entry_list(t: &[Node], players: &HashMap<i64, BtpPlayer>, seeds: &SeedIndex) -> Vec<BtpEntry> {
    let Some(entries) = xml::find(t, "Entries") else {
        return Vec::new();
    };
    let nicht_hauptfeld = non_main_stage_entries(t);
    // Gesammelt protokollieren, warum Gemeldete auf der Check-In-Seite fehlen
    // — sonst faellt es niemandem auf (dieselbe Lehre wie beim
    // Anonymisierungs-Filter auf der badhub-Seite). Aber nur, wenn sich die
    // Zahl aendert: Der Parser laeuft mit jedem BTP-Abruf, also alle 5 s, und
    // dieselbe Zeile fuellte sonst mehr als die Haelfte des Tageslogs
    // (Turnier 12./13.09.2026: 10 000 von 17 000 Zeilen).
    let gefiltert = entries
        .children()
        .iter()
        .filter_map(|e| child_int(e, "ID"))
        .filter(|id| nicht_hauptfeld.contains(id))
        .count();
    melde_hauptfeld_filter(gefiltert);
    let mut list: Vec<BtpEntry> = entries
        .children()
        .iter()
        .filter_map(|e| {
            let id = child_int(e, "ID")?;
            if nicht_hauptfeld.contains(&id) {
                // Bewusst still im Normalfall protokolliert: die Anzahl steht
                // gesammelt im tracing unten, ein Log je Meldung wäre Rauschen.
                return None;
            }
            let event_id = child_int(e, "EventID")?;
            let referenced: Vec<i64> = ["Player1ID", "Player2ID"]
                .iter()
                .filter_map(|field| child_int(e, field))
                .collect();
            let resolved: Vec<BtpPlayer> = referenced
                .iter()
                .filter_map(|pid| players.get(pid).cloned())
                .collect();
            if resolved.is_empty() {
                return None;
            }
            // Teil-Auflösung bei einem Doppel: BTP nennt zwei Spieler, aber
            // einer fehlt in `Players`. Die Meldung wird behalten — der
            // anwesende Partner soll einchecken können —, aber sie erscheint
            // dann als Einzel-Meldung. Das ist ein Datenfehler in BTP, der
            // sonst still bliebe.
            if resolved.len() < referenced.len() {
                tracing::warn!(
                    entry_id = id,
                    event_id,
                    "Meldung verweist auf unbekannte Spieler — Partner fehlt in der Meldeliste"
                );
            }
            Some(BtpEntry {
                id,
                event_id,
                players: resolved,
                seed: seeds.main.get(&id).cloned(),
            })
        })
        .collect();
    list.sort_by_key(|e| e.id);
    list
}

/// (DrawID, PlanningID) eines Teilnehmer-Slots → EntryID.
///
/// PlanningIDs sind nur INNERHALB eines Draws eindeutig – BTP vergibt z. B.
/// in jedem Draw die Slots 1000, 2000, 3000 … Ohne die DrawID im Schlüssel
/// überschreiben sich gleichnamige Slots verschiedener Draws gegenseitig und
/// Paarungen lösen zu fremden Spielern auf ("Hilde gegen Hilde").
fn slot_map(t: &[Node]) -> HashMap<(i64, i64), i64> {
    let mut map = HashMap::new();
    let Some(matches) = xml::find(t, "Matches") else {
        return map;
    };
    for m in matches.children() {
        if let (Some(draw), Some(planning), Some(entry)) = (
            child_int(m, "DrawID"),
            child_int(m, "PlanningID"),
            child_int(m, "EntryID"),
        ) {
            map.insert((draw, planning), entry);
        }
    }
    map
}

/// CourtID → Court-Name.
fn court_map(t: &[Node]) -> HashMap<i64, String> {
    id_name_map(t, "Courts")
}

/// Standorte/Hallen in BTP-Dokumentreihenfolge.
fn location_list(t: &[Node]) -> Vec<BtpLocation> {
    let Some(group) = xml::find(t, "Locations") else {
        return Vec::new();
    };
    group
        .children()
        .iter()
        .filter_map(|n| {
            Some(BtpLocation {
                id: child_int(n, "ID")?,
                name: child_str(n, "Name").unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// Alle Felder mit Hallen-Zuordnung, sortiert nach LocationID und
/// BTP-`SortOrder` (so liegen die Felder hallenweise gruppiert vor).
fn court_list(t: &[Node]) -> Vec<BtpCourt> {
    let Some(group) = xml::find(t, "Courts") else {
        return Vec::new();
    };
    let mut courts: Vec<BtpCourt> = group
        .children()
        .iter()
        .filter_map(|n| {
            Some(BtpCourt {
                id: child_int(n, "ID")?,
                name: child_str(n, "Name").unwrap_or_default().to_string(),
                location_id: child_int(n, "LocationID"),
                sort_order: child_int(n, "SortOrder").unwrap_or(0),
            })
        })
        .collect();
    // Nach Halle (LocationID) und SortOrder gruppieren; die CourtID als
    // dritter Schlüssel macht die Reihenfolge bei fehlendem SortOrder
    // deterministisch. Felder ohne LocationID sortieren zuerst – in echten
    // BTP-Daten trägt jedes Feld eine LocationID.
    courts.sort_by_key(|c| (c.location_id, c.sort_order, c.id));
    courts
}

/// Schiedsrichterliste in BTP-Dokumentreihenfolge. Einträge ohne ID werden
/// verworfen; ein fehlender Container ergibt eine leere Liste.
fn official_list(t: &[Node]) -> Vec<BtpOfficial> {
    let Some(group) = xml::find(t, "Officials") else {
        return Vec::new();
    };
    group
        .children()
        .iter()
        .filter_map(|n| {
            Some(BtpOfficial {
                id: child_int(n, "ID")?,
                name: child_str(n, "Name").unwrap_or_default().to_string(),
                first: child_str(n, "FirstName").unwrap_or_default().to_string(),
                nationality: child_str(n, "Country")
                    .map(str::to_string)
                    .filter(|c| !c.is_empty()),
            })
        })
        .collect()
}

/// DrawID → Draw-Name.
fn draw_map(t: &[Node]) -> HashMap<i64, String> {
    id_name_map(t, "Draws")
}

/// DrawID → Name der Konkurrenz (Event), zu der der Draw gehört.
fn draw_event_map(t: &[Node]) -> HashMap<i64, String> {
    let event_names = id_name_map(t, "Events");
    let mut map = HashMap::new();
    if let Some(group) = xml::find(t, "Draws") {
        for d in group.children() {
            if let (Some(draw_id), Some(name)) = (
                child_int(d, "ID"),
                child_int(d, "EventID").and_then(|eid| event_names.get(&eid)),
            ) {
                map.insert(draw_id, name.trim().to_string());
            }
        }
    }
    map
}

/// Extrahiert das Klassen-Kürzel aus einem Event- oder Draw-Namen: bekannte
/// Disziplin-Wörter werden entfernt, übrig bleiben darf nur EIN kurzes
/// Kürzel (≤ 4 Zeichen, z. B. „A", „B2", „U15"). Alles andere — insbesondere
/// Gruppen-/Auslosungsnamen wie „Gruppe 3" oder „Hauptrunde" — ergibt Leer:
/// Die Ansage nennt nach Nutzer-Vorgabe NUR Disziplin + Klasse, nie Gruppen.
///
/// Getrennt wird an Leerzeichen **und** Bindestrichen: Die BBB-Ranglisten
/// nennen ihre Events „HD-A", „MX-C" — Disziplin und Klasse in einem Wort.
///
/// Jugendturniere heißen „JE U15", „MD U17" oder „U11 offenes Doppel" —
/// deshalb stehen auch die Jungen-/Mädchen-Kürzel und „offenes" in der
/// Liste, sonst bliebe neben der Altersklasse ein zweiter Rest übrig.
/// Ebenso die englischen Kürzel (MS, WS, WD, XD, MIX): „MS A" ergäbe sonst
/// zwei Reste und keine Klasse.
fn class_from(name: &str) -> String {
    const DISCIPLINE_TOKENS: &[&str] = &[
        "herreneinzel",
        "dameneinzel",
        "herrendoppel",
        "damendoppel",
        "jungeneinzel",
        "jungendoppel",
        "mädcheneinzel",
        "mädchendoppel",
        "maedcheneinzel",
        "maedchendoppel",
        "herren",
        "damen",
        "jungen",
        "mädchen",
        "maedchen",
        "gemischtes",
        "offenes",
        "mixed",
        "einzel",
        "doppel",
        "he",
        "de",
        "hd",
        "dd",
        "gd",
        "mx",
        "je",
        "jd",
        "me",
        "md",
        "ms",
        "ws",
        "wd",
        "xd",
        "mix",
    ];
    let rest: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|tok| !tok.is_empty())
        .filter(|tok| !DISCIPLINE_TOKENS.contains(&tok.to_lowercase().as_str()))
        .collect();
    match rest.as_slice() {
        [tok] if tok.chars().count() <= 4 && tok.chars().all(|c| c.is_alphanumeric()) => {
            (*tok).to_string()
        }
        _ => String::new(),
    }
}

/// Benutzt das Turnier das englische Kürzel-Schema (MS, WS, WD, XD)?
///
/// Nur dafür da, „MD" aufzulösen: Ein Turnier mit MS/WS/WD/XD meint mit MD
/// „Men's Doubles", ein deutsches Jugendturnier (JE/ME/JD/MD) „Mädchendoppel".
/// Deutsche Erwachsenenturniere heißen HD, nie MD — ohne englisches Kürzel
/// bleibt es deshalb beim Mädchendoppel. Geprüft werden Event- **und**
/// Draw-Namen, weil manche Turniere die Disziplin nur am Draw tragen.
fn englisches_schema(t: &[Node]) -> bool {
    const ENGLISCH: &[&str] = &["ms", "ws", "wd", "xd"];
    ["Events", "Draws"].iter().any(|gruppe| {
        id_name_map(t, gruppe).values().any(|name| {
            name.split(|c: char| c.is_whitespace() || c == '-')
                .any(|tok| ENGLISCH.contains(&tok.to_lowercase().as_str()))
        })
    })
}

/// Klassen-Kürzel eines Draws: bevorzugt aus dem Event-Namen (trägt die
/// Klasse auch in der Gruppenphase, wo Draws nur „Gruppe 1…n" heißen),
/// sonst aus dem Draw-Namen („HE A" in der K.-o.-Phase).
pub fn class_label(event_name: &str, draw_name: &str) -> String {
    let from_event = class_from(event_name);
    if !from_event.is_empty() {
        return from_event;
    }
    class_from(draw_name)
}

/// DrawID → Klassen-Kürzel (über Event-Name des Draws, sonst Draw-Name).
fn draw_class_map(t: &[Node]) -> HashMap<i64, String> {
    let event_names = id_name_map(t, "Events");
    let draw_names = id_name_map(t, "Draws");
    let mut map = HashMap::new();
    if let Some(group) = xml::find(t, "Draws") {
        for d in group.children() {
            let Some(draw_id) = child_int(d, "ID") else {
                continue;
            };
            let event_name = child_int(d, "EventID")
                .and_then(|eid| event_names.get(&eid))
                .map(String::as_str)
                .unwrap_or("");
            let draw_name = draw_names.get(&draw_id).map(String::as_str).unwrap_or("");
            map.insert(draw_id, class_label(event_name, draw_name));
        }
    }
    map
}

/// DrawID → Disziplin. BTP führt die Disziplin am Event (`GameTypeID` +
/// `GenderID`); jeder Draw verweist per `EventID` auf sein Event. Ergeben
/// die Felder nichts Bekanntes, entscheiden Event- und Draw-Name
/// ([`Discipline::resolve`]).
fn draw_discipline_map(t: &[Node]) -> HashMap<i64, Discipline> {
    let englisch = englisches_schema(t);
    // EventID → (GameTypeID, GenderID, Name).
    let mut events: HashMap<i64, (i64, i64, String)> = HashMap::new();
    if let Some(group) = xml::find(t, "Events") {
        for e in group.children() {
            if let Some(id) = child_int(e, "ID") {
                let game = child_int(e, "GameTypeID").unwrap_or(0);
                let gender = child_int(e, "GenderID").unwrap_or(0);
                let name = child_str(e, "Name").unwrap_or_default().to_string();
                events.insert(id, (game, gender, name));
            }
        }
    }
    // DrawID → Disziplin (über die EventID des Draws).
    let mut map = HashMap::new();
    if let Some(group) = xml::find(t, "Draws") {
        for d in group.children() {
            if let (Some(draw_id), Some(event_id)) = (child_int(d, "ID"), child_int(d, "EventID")) {
                let draw_name = child_str(d, "Name").unwrap_or_default();
                let disziplin = match events.get(&event_id) {
                    Some((game, gender, name)) => {
                        Discipline::resolve(*game, *gender, &[name, draw_name], englisch)
                    }
                    None => Discipline::Unknown,
                };
                map.insert(draw_id, disziplin);
            }
        }
    }
    map
}

/// DrawID → aufgelöste Zählweise. BTP ordnet die Formate je `Stage` zu
/// (`Stage.ScoringFormat` = Format-ID), der Draw verweist per `StageID` auf
/// seine Stage. Ohne auflösbare Zuordnung gilt das als Standard markierte
/// Format (`IsDefault`), sonst 3×21. (BTP erlaubt theoretisch auch eine
/// Zählweise pro Spiel; wie das Original-BTS lösen wir auf Stage-Ebene auf.)
fn scoring_by_draw(t: &[Node]) -> HashMap<i64, ScoringFormat> {
    // FormatID → ScoringFormat; zugleich das Default-Format merken.
    let mut formats: HashMap<i64, ScoringFormat> = HashMap::new();
    let mut default_format = ScoringFormat::default();
    if let Some(group) = xml::find(t, "ScoringFormats") {
        for f in group.children() {
            let Some(id) = child_int(f, "ID") else {
                continue;
            };
            let sf = ScoringFormat::from_btp(
                child_int(f, "NumSets").unwrap_or(3),
                child_int(f, "SetType").unwrap_or(0),
                child_int(f, "Score").unwrap_or(0),
            );
            // BTP kann `IsDefault` als Bool ODER Integer (1) liefern – beides
            // als „Standard" werten, sonst fiele die Default-Auflösung still
            // auf 3×21 zurück.
            if child_bool(f, "IsDefault") == Some(true) || child_int(f, "IsDefault") == Some(1) {
                default_format = sf.clone();
            }
            formats.insert(id, sf);
        }
    }
    // StageID → FormatID.
    let mut stage_format: HashMap<i64, i64> = HashMap::new();
    if let Some(group) = xml::find(t, "Stages") {
        for s in group.children() {
            if let (Some(id), Some(fmt)) = (child_int(s, "ID"), child_int(s, "ScoringFormat")) {
                stage_format.insert(id, fmt);
            }
        }
    }
    // DrawID → Format über die StageID des Draws.
    let mut map = HashMap::new();
    if let Some(group) = xml::find(t, "Draws") {
        for d in group.children() {
            let Some(draw_id) = child_int(d, "ID") else {
                continue;
            };
            let sf = child_int(d, "StageID")
                .and_then(|sid| stage_format.get(&sid))
                .and_then(|fid| formats.get(fid))
                .cloned()
                .unwrap_or_else(|| default_format.clone());
            map.insert(draw_id, sf);
        }
    }
    map
}

/// Generische ID→Name-Tabelle für Container mit gleichförmigen Einträgen.
fn id_name_map(t: &[Node], container: &str) -> HashMap<i64, String> {
    let mut map = HashMap::new();
    let Some(group) = xml::find(t, container) else {
        return map;
    };
    for node in group.children() {
        if let (Some(id), Some(name)) = (child_int(node, "ID"), child_str(node, "Name")) {
            map.insert(id, name.to_string());
        }
    }
    map
}

// --- Match-Parsing --------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn parse_matches(
    t: &[Node],
    players: &HashMap<i64, BtpPlayer>,
    entries: &HashMap<i64, Vec<i64>>,
    slots: &HashMap<(i64, i64), i64>,
    courts: &HashMap<i64, String>,
    draws: &HashMap<i64, String>,
    disciplines: &HashMap<i64, Discipline>,
    classes: &HashMap<i64, String>,
    scoring: &HashMap<i64, ScoringFormat>,
    seeds: &SeedIndex,
) -> Vec<BtpMatch> {
    let mut out = Vec::new();
    let Some(matches) = xml::find(t, "Matches") else {
        return out;
    };
    let draw_events = draw_event_map(t);
    for m in matches.children() {
        // Nur echte, anzeigbare Paarungen – Slots und Spiegel-Einträge
        // tragen kein IsMatch=true.
        if child_bool(m, "IsMatch") != Some(true) {
            continue;
        }
        // From1/From2 verweisen auf Slots im SELBEN Draw wie das Match.
        let draw_id = child_int(m, "DrawID");
        let resolve =
            |planning: Option<i64>| resolve_team(draw_id, planning, slots, entries, players);
        // `0` gilt wie bei `LocationID` als „nicht gepflegt" — ein Match ist
        // sonst fälschlich OnCourt, sobald BTP einmal ein explizites
        // `<CourtID>0</CourtID>` statt des Weglassens sendet (Code-Review-
        // Fund 14.08.2026: mehrere Stellen verlassen sich inzwischen auf
        // „None heißt wirklich nie zugewiesen").
        let court_id = child_int(m, "CourtID").filter(|&id| id > 0);
        let court = court_id.and_then(|id| courts.get(&id).cloned());
        // BTP nutzt Winner=0 als „noch kein Sieger" — nur 1/2 sind echte
        // Sieger. Sonst gälte ein Match mit Winner=0 fälschlich als entschieden
        // (Status=beendet) und Team 2 würde als Sieger gewertet.
        let winner = child_int(m, "Winner")
            .and_then(|w| u8::try_from(w).ok())
            .filter(|&w| w == 1 || w == 2);
        // „Auf dem Feld" hängt an der CourtID, nicht am aufgelösten Namen:
        // eine CourtID, die (noch) in keinem Courts-Eintrag steht, ist
        // trotzdem eine Feld-Zuweisung.
        let status = if winner.is_some() {
            MatchStatus::Finished
        } else if court_id.is_some() {
            MatchStatus::OnCourt
        } else {
            MatchStatus::Scheduled
        };
        let (entry1_id, team1) = resolve(child_int(m, "From1"));
        let (entry2_id, team2) = resolve(child_int(m, "From2"));
        out.push(BtpMatch {
            id: child_int(m, "ID").unwrap_or_default(),
            draw_id: draw_id.unwrap_or_default(),
            planning_id: child_int(m, "PlanningID").unwrap_or_default(),
            // Roh übernehmen, nicht deuten: Was die Kante bedeutet,
            // entscheidet der Aufrufer.
            from1: child_int(m, "From1"),
            from2: child_int(m, "From2"),
            // 0 heißt „nicht gepflegt" — als fehlend behandeln, sonst
            // sortierte sich ein ungepflegtes Turnier nach lauter Nullen.
            display_order: child_int(m, "DisplayOrder").filter(|d| *d > 0),
            highlight: highlight_from(child_int(m, "Highlight")),
            // Negatives gibt es nicht; ein kaputter Wert gilt als „keine".
            shuttles: child_int(m, "Shuttles").unwrap_or(0).max(0),
            draw_name: draw_id
                .and_then(|id| draws.get(&id).cloned())
                .unwrap_or_default(),
            event_name: draw_id
                .and_then(|id| draw_events.get(&id).cloned())
                .unwrap_or_default(),
            discipline: draw_id
                .and_then(|id| disciplines.get(&id).copied())
                .unwrap_or(Discipline::Unknown),
            class_label: draw_id
                .and_then(|id| classes.get(&id).cloned())
                .unwrap_or_default(),
            round_name: child_str(m, "RoundName").unwrap_or_default().to_string(),
            match_num: child_int(m, "MatchNr").filter(|&n| n > 0),
            planned_time: parse_planned_time(m),
            team1,
            team2,
            team1_seed: seeds.fuer(draw_id.unwrap_or_default(), entry1_id),
            team2_seed: seeds.fuer(draw_id.unwrap_or_default(), entry2_id),
            entry1_id,
            entry2_id,
            court,
            court_id,
            // Geplanter Spielort; 0 gilt als „nicht gesetzt".
            location_id: child_int(m, "LocationID").filter(|&id| id > 0),
            // Schiedsrichter/Aufschlagrichter; 0 gilt als „nicht gesetzt"
            // (dieselbe Konvention, mit der der Rücksync löscht, ADR 0021).
            official1_id: child_int(m, "Official1ID").filter(|&id| id > 0),
            official2_id: child_int(m, "Official2ID").filter(|&id| id > 0),
            sets: parse_sets(m),
            winner,
            result: MatchResult::from_score_status(child_int(m, "ScoreStatus").unwrap_or(0)),
            status,
            // BTP liefert keinen End-Zeitstempel; die Sync-Engine setzt das
            // — und mit ihm die beim Ende geltende Pflichtpause.
            finished_at: None,
            pause_ms: None,
            // Vorbereitungs-Zustand ist bts-light-eigen; setzt
            // apply_preparation_calls, nicht der Parser.
            preparation_call_ts: None,
            preparation_hall: None,
            preparation_call_rank: None,
            // Zählweise über die Stage des Draws; ohne Zuordnung 3×21.
            scoring: draw_id
                .and_then(|id| scoring.get(&id).cloned())
                .unwrap_or_default(),
        });
    }
    out
}

/// Löst die `From`-PlanningID über Slot → Entry → Player auf und liefert
/// `(EntryID, Spieler)`. Der Slot wird im Draw des Matches gesucht
/// (PlanningIDs sind nur dort eindeutig). `(0, [])`, wenn die Kette nicht
/// aufgeht (z. B. noch offener KO-Platz).
fn resolve_team(
    draw_id: Option<i64>,
    planning_id: Option<i64>,
    slots: &HashMap<(i64, i64), i64>,
    entries: &HashMap<i64, Vec<i64>>,
    players: &HashMap<i64, BtpPlayer>,
) -> (i64, Vec<BtpPlayer>) {
    let (Some(draw), Some(planning)) = (draw_id, planning_id) else {
        return (0, Vec::new());
    };
    let Some(entry_id) = slots.get(&(draw, planning)) else {
        return (0, Vec::new());
    };
    let Some(player_ids) = entries.get(entry_id) else {
        return (*entry_id, Vec::new());
    };
    let team = player_ids
        .iter()
        .filter_map(|id| players.get(id).cloned())
        .collect();
    (*entry_id, team)
}

/// Liest die Satz-Ergebnisse aus dem `Sets`-Container eines Matches.
fn parse_sets(m: &Node) -> Vec<(i64, i64)> {
    let Some(sets) = xml::find(m.children(), "Sets") else {
        return Vec::new();
    };
    sets.children()
        .iter()
        .filter_map(|set| Some((child_int(set, "T1")?, child_int(set, "T2")?)))
        .collect()
}

/// Parst den `PlannedTime`-Knoten eines Matches zu einem sortierbaren
/// `YYYYMMDDHHMM`-Schlüssel. BTP liefert die Ansetzung als verschachtelten
/// Knoten (Year/Month/Day/Hour/Minute), nicht als Text. Die Feldnamen werden
/// gross- UND kleingeschrieben akzeptiert (defensiv gegen XML-Casing).
/// `None`, wenn kein PlannedTime-Knoten existiert oder das Jahr fehlt/0 ist.
fn parse_planned_time(m: &Node) -> Option<i64> {
    let pt = xml::find(m.children(), "PlannedTime")?;
    let dt = match pt.value() {
        Some(xml::Value::DateTime(dt)) => dt,
        _ => return None,
    };
    // Jahr begrenzen – schützt den YYYYMMDDHHMM-Schlüssel vor i64-Overflow bei
    // korruptem XML (reale BTP-Jahre liegen weit innerhalb 1..9999).
    let year = i64::from(dt.year);
    if !(1..10_000).contains(&year) {
        return None;
    }
    let month = i64::from(dt.month).clamp(0, 12);
    let day = i64::from(dt.day).clamp(0, 31);
    let hour = i64::from(dt.hour).clamp(0, 23);
    let minute = i64::from(dt.minute).clamp(0, 59);
    Some(year * 100_000_000 + month * 1_000_000 + day * 10_000 + hour * 100 + minute)
}

/// BTP `PlannedTime` (`YYYYMMDDHHMM`) → Unix-ms.
///
/// Die Zahl ist **lokale Wandzeit**, keine UTC — sie kommt aus einem
/// Turnierplan, den jemand in einer Halle aufgestellt hat, und der Rechner
/// steht am selben Ort (dasselbe `Local`-Muster wie `btp/proto.rs`). Ohne die
/// Zonen-Zuordnung läge im Sommer jede Anwurfzeit zwei Stunden daneben.
///
/// `None` bei unplausibler Zahl und bei mehrdeutiger Wandzeit (Zeitumstellung):
/// dann lieber keine Zeit als eine falsche — badhub zeigt das Feld einfach
/// nicht an, die Zeitplan-Kachel im TL-Web bleibt neutral.
///
/// Steht hier und nicht beim Liveticker, weil zwei Abnehmer sie teilen: der
/// `sched`-Push und der TL-Zustand (Spec `tl-zeitplan`).
pub(crate) fn planned_time_unix_ms(pt: i64) -> Option<u64> {
    use chrono::{Local, NaiveDate, TimeZone};

    let minute = (pt % 100) as u32;
    let rest = pt / 100;
    let stunde = (rest % 100) as u32;
    let rest = rest / 100;
    let tag = (rest % 100) as u32;
    let rest = rest / 100;
    let monat = (rest % 100) as u32;
    let jahr = (rest / 100) as i32;

    let naiv = NaiveDate::from_ymd_opt(jahr, monat, tag)?.and_hms_opt(stunde, minute, 0)?;

    Local
        .from_local_datetime(&naiv)
        .single()
        .map(|dt| dt.timestamp_millis() as u64)
}

// --- Kleine Knoten-Zugriffshelfer -----------------------------------------

fn child_int(node: &Node, id: &str) -> Option<i64> {
    xml::find(node.children(), id)?.value()?.as_int()
}

/// `Match.Highlight` → Zeilenfarbe 0–6 (Spec `tl-zeilenfarbe`). Fehlend,
/// negativ oder über [`relay_proto::MAX_HIGHLIGHT`] → `0`: Eine Farbe, die
/// BTPs Menü nicht kennt, hat auch bei uns keinen Ton.
fn highlight_from(raw: Option<i64>) -> u8 {
    match raw {
        Some(v) if (1..=i64::from(relay_proto::MAX_HIGHLIGHT)).contains(&v) => v as u8,
        _ => 0,
    }
}

fn child_str<'a>(node: &'a Node, id: &str) -> Option<&'a str> {
    xml::find(node.children(), id)?.value()?.as_str()
}

fn child_bool(node: &Node, id: &str) -> Option<bool> {
    xml::find(node.children(), id)?.value()?.as_bool()
}

/// Wert eines `Setting` mit gegebener numerischer ID.
fn setting_str(t: &[Node], setting_id: i64) -> Option<String> {
    let settings = xml::find(t, "Settings")?;
    settings.children().iter().find_map(|s| {
        if child_int(s, "ID") == Some(setting_id) {
            child_str(s, "Value").map(String::from)
        } else {
            None
        }
    })
}

/// Wert eines `Setting` als Ganzzahl – akzeptiert sowohl einen Integer- als
/// auch einen String-`Value` (BTP typisiert Settings unterschiedlich).
fn setting_int(t: &[Node], setting_id: i64) -> Option<i64> {
    let settings = xml::find(t, "Settings")?;
    settings.children().iter().find_map(|s| {
        if child_int(s, "ID") == Some(setting_id) {
            let v = xml::find(s.children(), "Value")?.value()?;
            v.as_int()
                .or_else(|| v.as_str()?.trim().parse::<i64>().ok())
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::btp::xml::{Node, Value};

    #[test]
    fn missing_tournament_is_an_error() {
        assert!(matches!(parse_snapshot(&[]), Err(ModelError::NoTournament)));
    }

    /// Die Filter-Zeile erscheint nur bei einer Aenderung der Zahl — der
    /// Parser laeuft alle 5 s, und dieselbe Zeile fuellte sonst mehr als die
    /// Haelfte des Tageslogs (Turnier 12./13.09.2026).
    #[test]
    fn hauptfeld_filter_meldet_nur_bei_aenderung() {
        let merker = AtomicUsize::new(0);
        assert!(
            !melde_hauptfeld_filter_mit(&merker, 0),
            "nichts gefiltert, nie gemeldet"
        );
        assert!(
            melde_hauptfeld_filter_mit(&merker, 21),
            "erstes Greifen wird gemeldet"
        );
        assert!(
            !melde_hauptfeld_filter_mit(&merker, 21),
            "gleiche Zahl bleibt still"
        );
        assert!(!melde_hauptfeld_filter_mit(&merker, 21));
        assert!(
            melde_hauptfeld_filter_mit(&merker, 24),
            "Aenderung wird gemeldet"
        );
        assert!(
            melde_hauptfeld_filter_mit(&merker, 0),
            "Rueckgang auf 0 wird gemeldet"
        );
        assert!(!melde_hauptfeld_filter_mit(&merker, 0));
    }

    #[test]
    fn class_label_extracts_short_class_tokens() {
        // Event-Name trägt die Klasse (auch in der Gruppenphase).
        assert_eq!(class_label("Herreneinzel A", "Gruppe 3"), "A");
        assert_eq!(class_label("HE A", "Gruppe 1"), "A");
        assert_eq!(class_label("DD B", ""), "B");
        assert_eq!(class_label("Gemischtes Doppel C", ""), "C");
        assert_eq!(class_label("Dameneinzel U15", ""), "U15");
        // Ohne Event-Klasse greift der Draw-Name (K.-o.-Phase „HE A").
        assert_eq!(class_label("Herreneinzel", "HE A"), "A");
        assert_eq!(class_label("", "HE B"), "B");
    }

    #[test]
    fn class_label_reads_hyphenated_event_names() {
        // BBB-Ranglisten 09/2026: Events und K.-o.-Draws heißen „HD-A",
        // „DD-B", „MX-C" — Disziplin und Klasse mit Bindestrich in EINEM
        // Wort. Ohne Bindestrich-Trennung blieb die Klasse leer, die
        // Turnierleitung zeigte nur „HD".
        assert_eq!(class_label("HD-A", "Gruppe A"), "A");
        assert_eq!(class_label("DD-B", "DD-B"), "B");
        assert_eq!(class_label("MX-E", ""), "E");
        assert_eq!(class_label("", "HE-C"), "C");
        assert_eq!(class_label("Herrendoppel-U15", ""), "U15");
        // Weiterhin kein Kürzel, wenn nach der Trennung mehr als ein Rest bleibt.
        assert_eq!(class_label("U15 HE-A", ""), "");
    }

    #[test]
    fn class_label_reads_youth_event_names() {
        // DBV-Jugendturnier 10/2026: Events heißen „JE U15", „MD U17",
        // „U11 offenes Doppel". JE/JD/ME/MD standen nicht in der Liste,
        // also blieben zwei Reste übrig und die Altersklasse ging verloren.
        for (event, klasse) in [
            ("JE U11", "U11"),
            ("JD U13", "U13"),
            ("ME U15", "U15"),
            ("MD U17", "U17"),
            ("MX U19", "U19"),
            ("U11 offenes Doppel", "U11"),
            ("Jungeneinzel U15", "U15"),
            ("Mädchendoppel U13", "U13"),
            ("Maedcheneinzel U13", "U13"),
            ("Jungen Doppel U17", "U17"),
            ("JE-U15", "U15"),
        ] {
            assert_eq!(class_label(event, "Gruppe 2"), klasse, "{event}");
        }
        // Ohne Event greift der Draw-Name.
        assert_eq!(class_label("", "ME U19"), "U19");
        // Nur die Disziplin, keine Klasse.
        assert_eq!(class_label("JE", "JE"), "");
    }

    #[test]
    fn discipline_falls_back_to_youth_event_names() {
        // DBV-Jugendturnier 10/2026: GenderID jenseits von 1–3 → ohne
        // Rückfall „unbekannt", die Ansage ließ die Disziplin ganz weg.
        for (name, erwartet) in [
            ("JE U15", Discipline::MensSingles),
            ("ME U11", Discipline::WomensSingles),
            ("JD U17", Discipline::MensDoubles),
            ("MD U13", Discipline::WomensDoubles),
            ("MX U19", Discipline::Mixed),
            ("JE-U15", Discipline::MensSingles),
            ("Jungeneinzel U15", Discipline::MensSingles),
            ("Mädchendoppel U13", Discipline::WomensDoubles),
            ("Jungen Doppel U17", Discipline::MensDoubles),
            ("Damen Einzel O35", Discipline::WomensSingles),
            ("HD-A", Discipline::MensDoubles),
            // Kein Geschlecht im Namen → bleibt unbekannt.
            ("U11 offenes Doppel", Discipline::Unknown),
            ("Gruppe 3", Discipline::Unknown),
        ] {
            assert_eq!(
                Discipline::resolve(2, 4, &[name], false),
                erwartet,
                "{name}"
            );
        }
    }

    #[test]
    fn discipline_prefers_btp_fields_over_the_name() {
        // Bekannte BTP-Werte haben Vorrang — auch gegen einen irreführenden Namen.
        assert_eq!(
            Discipline::resolve(1, 2, &["JE U15"], false),
            Discipline::WomensSingles
        );
        // Event-Name vor Draw-Name; leerer Event-Name → Draw-Name.
        assert_eq!(
            Discipline::resolve(0, 0, &["", "MD U17 Gruppe 1"], false),
            Discipline::WomensDoubles
        );
        assert_eq!(Discipline::resolve(0, 0, &[], false), Discipline::Unknown);
    }

    #[test]
    fn discipline_reads_english_codes() {
        // Englisch benannte Turniere: MS/WS/MD/WD/XD, dazu MIX. Ohne
        // bekannte GenderID entscheidet der Name.
        for (name, erwartet) in [
            ("MS A", Discipline::MensSingles),
            ("WS", Discipline::WomensSingles),
            ("MD-B", Discipline::MensDoubles),
            ("WD C", Discipline::WomensDoubles),
            ("XD A", Discipline::Mixed),
            ("MIX", Discipline::Mixed),
            ("GD B", Discipline::Mixed),
        ] {
            assert_eq!(Discipline::resolve(0, 0, &[name], true), erwartet, "{name}");
        }
        // XD/MIX/MS/WS/WD sind eindeutig — auch ohne englisches Schema.
        assert_eq!(Discipline::resolve(0, 0, &["XD"], false), Discipline::Mixed);
        assert_eq!(
            Discipline::resolve(0, 0, &["MIX U15"], false),
            Discipline::Mixed
        );
        assert_eq!(
            Discipline::resolve(0, 0, &["MS"], false),
            Discipline::MensSingles
        );
    }

    #[test]
    fn md_haengt_am_schema_des_turniers() {
        // Deutsches Jugendturnier: MD = Mädchendoppel; englisches: Men's Doubles.
        assert_eq!(
            Discipline::resolve(0, 0, &["MD U17"], false),
            Discipline::WomensDoubles
        );
        assert_eq!(
            Discipline::resolve(0, 0, &["MD A"], true),
            Discipline::MensDoubles
        );
        // Bekannte BTP-Felder schlagen das Schema.
        assert_eq!(
            Discipline::resolve(2, 2, &["MD"], true),
            Discipline::WomensDoubles
        );
    }

    #[test]
    fn englisches_schema_erkennt_das_turnier() {
        let turnier = |namen: &[&str]| {
            vec![Node::group(
                "Events",
                namen
                    .iter()
                    .enumerate()
                    .map(|(i, n)| {
                        Node::group(
                            "Event",
                            vec![Node::integer("ID", i as i64 + 1), Node::string("Name", *n)],
                        )
                    })
                    .collect(),
            )]
        };
        assert!(englisches_schema(&turnier(&["MS A", "MD A", "XD A"])));
        assert!(englisches_schema(&turnier(&["WD-B"])));
        assert!(!englisches_schema(&turnier(&[
            "JE U15", "MD U17", "MX U19"
        ])));
        assert!(!englisches_schema(&turnier(&["HE A", "HD A", "GD A"])));
        // MIX ist auch deutsch gebräuchlich — es schaltet das Schema nicht um.
        assert!(!englisches_schema(&turnier(&["MIX A", "MD U17"])));
        assert!(!englisches_schema(&[]));

        // Manche Turniere tragen die Disziplin nur am Draw.
        let nur_draws = vec![Node::group(
            "Draws",
            vec![Node::group(
                "Draw",
                vec![Node::integer("ID", 1), Node::string("Name", "XD A")],
            )],
        )];
        assert!(englisches_schema(&nur_draws));
    }

    #[test]
    fn md_im_englischen_turnier_kommt_als_herrendoppel_an() {
        // Ende zu Ende über draw_discipline_map: unbekannte GenderID, das
        // Schema kommt aus einem ANDEREN Event desselben Turniers.
        let event = |id: i64, name: &str| {
            Node::group(
                "Event",
                vec![
                    Node::integer("ID", id),
                    Node::string("Name", name),
                    Node::integer("GameTypeID", 2),
                    Node::integer("GenderID", 9),
                ],
            )
        };
        let draw = |id: i64, event_id: i64| {
            Node::group(
                "Draw",
                vec![
                    Node::integer("ID", id),
                    Node::integer("EventID", event_id),
                    Node::string("Name", "Gruppe 1"),
                ],
            )
        };
        let t = vec![
            Node::group("Events", vec![event(1, "MS A"), event(2, "MD A")]),
            Node::group("Draws", vec![draw(10, 1), draw(20, 2)]),
        ];
        let map = draw_discipline_map(&t);
        assert_eq!(map.get(&10), Some(&Discipline::MensSingles));
        assert_eq!(map.get(&20), Some(&Discipline::MensDoubles));

        // Konkurrenz je Draw (Hallen-Regel je Konkurrenz): getrimmt.
        let t2 = vec![
            Node::group("Events", vec![event(1, " HD-A "), event(2, "HD-B")]),
            Node::group("Draws", vec![draw(10, 1), draw(20, 2), draw(30, 9)]),
        ];
        let ev = draw_event_map(&t2);
        assert_eq!(ev.get(&10).map(String::as_str), Some("HD-A"));
        assert_eq!(ev.get(&20).map(String::as_str), Some("HD-B"));
        assert_eq!(ev.get(&30), None, "unbekanntes Event: keine Konkurrenz");

        // Dasselbe ohne englisches Kürzel: MD bleibt Mädchendoppel.
        let t = vec![
            Node::group("Events", vec![event(1, "JE U15"), event(2, "MD U15")]),
            Node::group("Draws", vec![draw(10, 1), draw(20, 2)]),
        ];
        assert_eq!(
            draw_discipline_map(&t).get(&20),
            Some(&Discipline::WomensDoubles)
        );
    }

    #[test]
    fn class_label_reads_english_event_names() {
        for (event, klasse) in [
            ("MS A", "A"),
            ("WS-B", "B"),
            ("MD C", "C"),
            ("WD A", "A"),
            ("XD-D", "D"),
            ("MIX E", "E"),
            ("GD U15", "U15"),
        ] {
            assert_eq!(class_label(event, "Gruppe 1"), klasse, "{event}");
        }
    }

    #[test]
    fn class_label_never_announces_groups_or_long_names() {
        // Nutzer-Vorgabe: nie Gruppen-/Auslosungsnamen als „Klasse" ansagen.
        assert_eq!(class_label("", "Gruppe 3"), "");
        assert_eq!(class_label("Herreneinzel", "Gruppe 12"), "");
        assert_eq!(class_label("Herreneinzel", "Hauptrunde"), "");
        assert_eq!(class_label("HE", "HE"), "");
        assert_eq!(class_label("", ""), "");
        // Mehr als ein Rest-Token → kein eindeutiges Kürzel.
        assert_eq!(class_label("Herreneinzel A Nord", ""), "");
    }

    #[test]
    fn empty_tournament_yields_name_without_matches() {
        // Result > Tournament > Settings > Setting(1001 = Name).
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![Node::group(
                    "Settings",
                    vec![Node::group(
                        "Setting",
                        vec![
                            Node::integer("ID", 1001),
                            Node::string("Value", "Leeres Turnier"),
                        ],
                    )],
                )],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.tournament_name, "Leeres Turnier");
        assert!(snapshot.matches.is_empty());
        // Fehlende Locations-/Courts-Gruppen ergeben leere Listen, kein Fehler.
        assert!(snapshot.locations.is_empty());
        assert!(snapshot.court_infos.is_empty());
        // Ebenso für die Meldeliste: ein Turnier ohne Events/Entries ist kein
        // Fehlerfall, sondern nur ein Turnier ohne Check-In-Daten.
        assert!(snapshot.events.is_empty());
        assert!(snapshot.entries.is_empty());
    }

    /// Baut `Result > Tournament` um die übergebenen Container.
    fn tournament_with(children: Vec<Node>) -> Vec<Node> {
        vec![Node::group(
            "Result",
            vec![Node::group("Tournament", children)],
        )]
    }

    #[test]
    fn roster_resolves_entries_over_their_event_without_any_draw() {
        // Ein Doppel-Event mit einer Meldung aus zwei Spielern. Es gibt weder
        // Draws noch Matches — genau die Lage vor der Auslosung.
        let tree = tournament_with(vec![
            Node::group(
                "Events",
                vec![Node::group(
                    "Event",
                    vec![
                        Node::integer("ID", 7),
                        Node::string("Name", "HD A"),
                        Node::integer("GameTypeID", 2),
                        Node::integer("GenderID", 1),
                    ],
                )],
            ),
            Node::group(
                "Players",
                vec![
                    Node::group(
                        "Player",
                        vec![
                            Node::integer("ID", 1),
                            Node::string("Firstname", "Anna"),
                            Node::string("Lastname", "Beispiel"),
                        ],
                    ),
                    Node::group(
                        "Player",
                        vec![
                            Node::integer("ID", 2),
                            Node::string("Firstname", "Bea"),
                            Node::string("Lastname", "Muster"),
                        ],
                    ),
                ],
            ),
            Node::group(
                "Entries",
                vec![Node::group(
                    "Entry",
                    vec![
                        Node::integer("ID", 30),
                        Node::integer("EventID", 7),
                        Node::integer("Player1ID", 1),
                        Node::integer("Player2ID", 2),
                    ],
                )],
            ),
        ]);

        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(snapshot.matches.is_empty(), "kein Match, keine Auslosung");

        assert_eq!(snapshot.events.len(), 1);
        assert_eq!(snapshot.events[0].name, "HD A");
        assert_eq!(snapshot.events[0].discipline, Discipline::MensDoubles);

        assert_eq!(snapshot.entries.len(), 1);
        let entry = &snapshot.entries[0];
        assert_eq!((entry.id, entry.event_id), (30, 7));
        assert_eq!(
            entry
                .players
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Anna Beispiel", "Bea Muster"]
        );
    }

    #[test]
    fn roster_tolerates_players_without_licence_or_club() {
        // MemberID und ClubID sind in BTP optional und in vielen Turnieren
        // leer (auch im Fixture-Mitschnitt). Der Check-In muss ohne sie gehen.
        let tree = tournament_with(vec![
            Node::group(
                "Players",
                vec![Node::group(
                    "Player",
                    vec![
                        Node::integer("ID", 1),
                        Node::string("Firstname", "Carl"),
                        Node::string("Lastname", "Ohnelizenz"),
                    ],
                )],
            ),
            Node::group(
                "Entries",
                vec![Node::group(
                    "Entry",
                    vec![
                        Node::integer("ID", 5),
                        Node::integer("EventID", 1),
                        Node::integer("Player1ID", 1),
                    ],
                )],
            ),
        ]);

        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        let player = &snapshot.entries[0].players[0];
        assert_eq!(player.name, "Carl Ohnelizenz");
        assert_eq!(player.member_id, None);
        assert_eq!(player.club, None);
        assert_eq!(player.nationality, None);
    }

    #[test]
    fn roster_drops_entries_without_event_or_resolvable_players() {
        // Drei kaputte Meldungen: ohne EventID, mit unbekannter PlayerID und
        // ganz ohne Spieler. Keine davon darf auf der Check-In-Seite landen.
        let tree = tournament_with(vec![
            Node::group(
                "Players",
                vec![Node::group(
                    "Player",
                    vec![Node::integer("ID", 1), Node::string("Lastname", "Da")],
                )],
            ),
            Node::group(
                "Entries",
                vec![
                    Node::group(
                        "Entry",
                        vec![Node::integer("ID", 1), Node::integer("Player1ID", 1)],
                    ),
                    Node::group(
                        "Entry",
                        vec![
                            Node::integer("ID", 2),
                            Node::integer("EventID", 1),
                            Node::integer("Player1ID", 999),
                        ],
                    ),
                    Node::group(
                        "Entry",
                        vec![Node::integer("ID", 3), Node::integer("EventID", 1)],
                    ),
                    // Nur diese ist vollständig.
                    Node::group(
                        "Entry",
                        vec![
                            Node::integer("ID", 4),
                            Node::integer("EventID", 1),
                            Node::integer("Player1ID", 1),
                        ],
                    ),
                ],
            ),
        ]);

        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(
            snapshot.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![4]
        );
    }

    #[test]
    fn roster_keeps_a_half_resolvable_doubles_entry() {
        // BTP nennt zwei Spieler, einer fehlt in `Players`. Die Meldung bleibt
        // erhalten, damit der anwesende Partner einchecken kann — sie ist dann
        // aber nur noch einköpfig (und wird protokolliert).
        let tree = tournament_with(vec![
            Node::group(
                "Players",
                vec![Node::group(
                    "Player",
                    vec![
                        Node::integer("ID", 1),
                        Node::string("Firstname", "Anna"),
                        Node::string("Lastname", "Beispiel"),
                    ],
                )],
            ),
            Node::group(
                "Entries",
                vec![Node::group(
                    "Entry",
                    vec![
                        Node::integer("ID", 20),
                        Node::integer("EventID", 3),
                        Node::integer("Player1ID", 1),
                        Node::integer("Player2ID", 999),
                    ],
                )],
            ),
        ]);

        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].players.len(), 1);
        assert_eq!(snapshot.entries[0].players[0].id, 1);
    }

    /// Baum-Helfer für die Hauptfeld-Filter-Tests: zwei Stages (Hauptfeld
    /// Typ 1, Qualifikation Typ 2, Reserve 9998, Ausschließen 9999 — die
    /// Typen aus dem echten Mitschnitt), je ein Draw auf Hauptfeld und
    /// Qualifikation, drei Einzel-Meldungen.
    fn turnier_mit_stages(
        extra_matches: Vec<Node>,
        extra_entry_felder: Vec<(i64, i64)>,
    ) -> Vec<Node> {
        turnier_mit_stages_und_stageentries(extra_matches, extra_entry_felder, vec![])
    }

    /// Wie `turnier_mit_stages`, aber zusätzlich mit `StageEntries`-Einträgen
    /// (`(EntryID, StageID)`) — die in echten BTP-Daten maßgebliche
    /// Zuordnung Meldung → Stage (Struktur-Probe 2026-08-12).
    fn turnier_mit_stages_und_stageentries(
        extra_matches: Vec<Node>,
        extra_entry_felder: Vec<(i64, i64)>,
        stage_entries: Vec<(i64, i64)>,
    ) -> Vec<Node> {
        let spieler = |id: i64, name: &str| {
            Node::group(
                "Player",
                vec![Node::integer("ID", id), Node::string("Lastname", name)],
            )
        };
        let stage = |id: i64, typ: i64| {
            Node::group(
                "Stage",
                vec![
                    Node::integer("ID", id),
                    Node::integer("EventID", 1),
                    Node::integer("StageType", typ),
                ],
            )
        };
        let entry = |id: i64, player: i64| {
            let mut felder = vec![
                Node::integer("ID", id),
                Node::integer("EventID", 1),
                Node::integer("Player1ID", player),
            ];
            // Optional eine direkte Stage-Zuordnung am Entry anhängen.
            for (eid, stage_id) in &extra_entry_felder {
                if *eid == id {
                    felder.push(Node::integer("StageID", *stage_id));
                }
            }
            Node::group("Entry", felder)
        };
        vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group(
                        "Stages",
                        vec![
                            stage(1, 1),
                            stage(2, 2),
                            stage(3, 9998),
                            stage(4, 9999),
                            stage(5, 8),
                        ],
                    ),
                    Node::group(
                        "Draws",
                        vec![
                            Node::group(
                                "Draw",
                                vec![
                                    Node::integer("ID", 10),
                                    Node::integer("EventID", 1),
                                    Node::integer("StageID", 1), // Hauptfeld
                                ],
                            ),
                            Node::group(
                                "Draw",
                                vec![
                                    Node::integer("ID", 20),
                                    Node::integer("EventID", 1),
                                    Node::integer("StageID", 2), // Qualifikation
                                ],
                            ),
                            Node::group(
                                "Draw",
                                vec![
                                    Node::integer("ID", 30),
                                    Node::integer("EventID", 1),
                                    Node::integer("StageID", 5), // Playoff
                                ],
                            ),
                        ],
                    ),
                    Node::group(
                        "Players",
                        vec![spieler(1, "Anna"), spieler(2, "Bernd"), spieler(3, "Carla")],
                    ),
                    Node::group("Entries", vec![entry(101, 1), entry(102, 2), entry(103, 3)]),
                    Node::group(
                        "StageEntries",
                        stage_entries
                            .iter()
                            .enumerate()
                            .map(|(i, (entry, stage))| {
                                Node::group(
                                    "StageEntry",
                                    vec![
                                        Node::integer("ID", 900 + i as i64),
                                        Node::integer("EntryID", *entry),
                                        Node::integer("StageID", *stage),
                                        Node::integer("Status", 0),
                                    ],
                                )
                            })
                            .collect(),
                    ),
                    Node::group("Matches", extra_matches),
                ],
            )],
        )]
    }

    /// Teilnehmer-Slot (Platzierung) eines Entries in einem Draw.
    fn slot_in(draw: i64, planning: i64, entry: i64) -> Node {
        Node::group(
            "Match",
            vec![
                Node::integer("DrawID", draw),
                Node::integer("PlanningID", planning),
                Node::integer("EntryID", entry),
            ],
        )
    }

    #[test]
    fn roster_drops_entries_placed_only_in_qualification_draws() {
        // Entry 101 steht im Hauptfeld-Draw, 102 NUR im Quali-Draw, 103 ist
        // unplatziert (vor der Auslosung). Nur die reine Quali-Platzierung
        // fliegt aus der Meldeliste — Unplatzierte bleiben, sonst wäre die
        // Liste vor der Auslosung leer (Kern-Eigenschaft des Check-Ins).
        let tree = turnier_mit_stages(vec![slot_in(10, 1000, 101), slot_in(20, 1000, 102)], vec![]);
        let snapshot = parse_snapshot(&tree).unwrap();
        let ids: Vec<i64> = snapshot.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![101, 103]);
    }

    #[test]
    fn roster_keeps_entries_placed_in_quali_and_main_draw() {
        // Wer sich qualifiziert hat, steht in BEIDEN Draws — und gehört auf
        // die Liste.
        let tree = turnier_mit_stages(vec![slot_in(20, 1000, 102), slot_in(10, 2000, 102)], vec![]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(snapshot.entries.iter().any(|e| e.id == 102));
    }

    #[test]
    fn roster_keeps_playoff_only_placements() {
        // Playoff (StageType 8) ist Turnierverlauf, keine Vorqualifikation —
        // eine reine Playoff-Platzierung bleibt auf der Liste.
        let tree = turnier_mit_stages(vec![slot_in(30, 1000, 101)], vec![]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(snapshot.entries.iter().any(|e| e.id == 101));
    }

    #[test]
    fn roster_drops_reserve_and_exclude_via_stageentries() {
        // DER REALE FALL (Struktur-Probe 2026-08-12): BTP legt die
        // Meldungs→Stage-Zuordnung im StageEntries-Container ab, nicht am
        // Entry.StageID. Entry 101 steht im Hauptfeld (Stage 1), 102 in
        // Reserve (Stage 3 = Typ 9998), 103 in Ausschließen (Stage 4 =
        // Typ 9999) — nur 101 gehört auf die Check-In-Liste.
        let tree =
            turnier_mit_stages_und_stageentries(vec![], vec![], vec![(101, 1), (102, 3), (103, 4)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        let ids: Vec<i64> = snapshot.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![101]);
    }

    #[test]
    fn roster_keeps_main_stageentry_even_with_reserve_stageentry() {
        // Rettung über Quellen hinweg: Eine Hauptfeld-Zuordnung in
        // StageEntries hält die Meldung, selbst wenn zusätzlich eine
        // Reserve-Zuordnung existiert (im Zweifel zu viel, nie zu wenig).
        let tree = turnier_mit_stages_und_stageentries(vec![], vec![], vec![(101, 1), (101, 3)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(snapshot.entries.iter().any(|e| e.id == 101));
    }

    #[test]
    fn roster_stageentry_to_playoff_stage_stays() {
        // Playoff (Typ 8) zählt zur Hauptfeld-Seite — eine StageEntry-
        // Zuordnung dorthin bleibt auf der Liste.
        let tree = turnier_mit_stages_und_stageentries(vec![], vec![], vec![(101, 5)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(snapshot.entries.iter().any(|e| e.id == 101));
    }

    #[test]
    fn roster_drops_entries_with_direct_non_main_stage_assignment() {
        // Falls BTP die Meldungs-Stage direkt am Entry mitschickt (in den
        // Mitschnitten nie beobachtet, aber BTP lässt leere Felder generell
        // weg): Reserve (9998) und Ausschließen (9999) fliegen raus,
        // Hauptfeld (Typ 1) bleibt.
        let tree = turnier_mit_stages(vec![], vec![(101, 3), (102, 4), (103, 1)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        let ids: Vec<i64> = snapshot.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![103]);
    }

    #[test]
    fn roster_ignores_unknown_stage_references() {
        // Ein Entry mit StageID auf eine fehlende Stage darf die Meldung
        // NICHT kosten — im Zweifel bleibt sie auf der Liste (falsch fehlend
        // wäre schlimmer als falsch vorhanden; die Turnierleitung kann jeden
        // ignorieren).
        let tree = turnier_mit_stages(vec![], vec![(101, 777)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.entries.len(), 3);
    }

    #[test]
    fn roster_ignores_draws_with_unresolvable_stage() {
        // Auch ein Draw, dessen StageID auf keine bekannte Stage zeigt,
        // liefert keine Evidenz — eine Platzierung dort ist weder Hauptfeld
        // noch Qualifikation, die Meldung bleibt auf der Liste (dieselbe
        // "Grenze mit Absicht" wie beim Entry-Verweis oben).
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group(
                        "Stages",
                        vec![Node::group(
                            "Stage",
                            vec![
                                Node::integer("ID", 1),
                                Node::integer("EventID", 1),
                                Node::integer("StageType", 1),
                            ],
                        )],
                    ),
                    Node::group(
                        "Draws",
                        vec![Node::group(
                            "Draw",
                            vec![
                                Node::integer("ID", 99),
                                Node::integer("EventID", 1),
                                Node::integer("StageID", 777), // unbekannte Stage
                            ],
                        )],
                    ),
                    Node::group(
                        "Players",
                        vec![Node::group(
                            "Player",
                            vec![Node::integer("ID", 1), Node::string("Lastname", "Anna")],
                        )],
                    ),
                    Node::group(
                        "Entries",
                        vec![Node::group(
                            "Entry",
                            vec![
                                Node::integer("ID", 101),
                                Node::integer("EventID", 1),
                                Node::integer("Player1ID", 1),
                            ],
                        )],
                    ),
                    Node::group("Matches", vec![slot_in(99, 1000, 101)]),
                ],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.entries.len(), 1);
    }

    #[test]
    fn roster_rescues_direct_quali_assignment_with_main_draw_slot() {
        // Konfliktfall (Code-Review 2026-08-12): Entry 101 traegt DIREKT die
        // Quali-Stage (BTP hat die Zuordnung nach der Qualifikation nicht
        // nachgezogen), steht aber laengst in einem Hauptfeld-Draw. Die
        // nachweisliche Platzierung RETTET — der Qualifizierte gehoert auf
        // die Check-In-Liste.
        let tree = turnier_mit_stages(vec![slot_in(10, 1000, 101)], vec![(101, 2)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(snapshot.entries.iter().any(|e| e.id == 101));
        // Ohne die Rettung (nur direkte Zuordnung, keine Platzierung) fliegt
        // derselbe Entry weiterhin raus.
        let tree = turnier_mit_stages(vec![], vec![(101, 2)]);
        let snapshot = parse_snapshot(&tree).unwrap();
        assert!(!snapshot.entries.iter().any(|e| e.id == 101));
    }

    #[test]
    fn match_status_derives_from_winner_and_court() {
        // Bool-Helfer, da xml::Node keinen Bool-Konstruktor hat.
        let is_match = || Node::Item {
            id: "IsMatch".to_string(),
            value: Value::Bool(true),
        };
        let finished = Node::group(
            "Match",
            vec![
                Node::integer("ID", 1),
                is_match(),
                Node::integer("Winner", 1),
            ],
        );
        let on_court = Node::group(
            "Match",
            vec![
                Node::integer("ID", 2),
                is_match(),
                Node::integer("CourtID", 9),
            ],
        );
        let scheduled = Node::group("Match", vec![Node::integer("ID", 3), is_match()]);
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group(
                        "Courts",
                        vec![Node::group(
                            "Court",
                            vec![Node::integer("ID", 9), Node::string("Name", "Court 9")],
                        )],
                    ),
                    Node::group("Matches", vec![finished, on_court, scheduled]),
                ],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        let status: Vec<_> = snapshot.matches.iter().map(|m| &m.status).collect();
        assert_eq!(
            status,
            vec![
                &MatchStatus::Finished,
                &MatchStatus::OnCourt,
                &MatchStatus::Scheduled
            ]
        );
    }

    #[test]
    fn winner_zero_is_not_a_decided_match() {
        // BTP schreibt Winner=0 für „noch kein Sieger". Das darf NICHT als
        // beendetes Match (mit Team 2 als Sieger) durchgehen — sonst entstünde
        // ein falsches Podium in der Siegerermittlung.
        let is_match = || Node::Item {
            id: "IsMatch".to_string(),
            value: Value::Bool(true),
        };
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![Node::group(
                    "Matches",
                    vec![Node::group(
                        "Match",
                        vec![
                            Node::integer("ID", 1),
                            is_match(),
                            Node::integer("Winner", 0),
                        ],
                    )],
                )],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.matches[0].winner, None);
        assert_eq!(snapshot.matches[0].status, MatchStatus::Scheduled);
    }

    #[test]
    fn resolves_doubles_pairing_over_slot_and_entry() {
        // Doppel-Entry mit zwei Spielern; das Match verweist über From1 auf
        // den Teilnehmer-Slot (PlanningID 100 → Entry 10). From2 fehlt – das
        // Gegner-Team bleibt leer (wie bei einem Freilos).
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group(
                        "Players",
                        vec![
                            Node::group(
                                "Player",
                                vec![
                                    Node::integer("ID", 1),
                                    Node::string("Lastname", "Müller"),
                                    Node::string("Firstname", "Anna"),
                                    Node::string("MemberID", "08-001234"),
                                    Node::string("Country", "GER"),
                                ],
                            ),
                            // Spieler 2 ohne MemberID/Country.
                            Node::group(
                                "Player",
                                vec![
                                    Node::integer("ID", 2),
                                    Node::string("Lastname", "Schmidt"),
                                    Node::string("Firstname", "Ben"),
                                ],
                            ),
                        ],
                    ),
                    Node::group(
                        "Entries",
                        vec![Node::group(
                            "Entry",
                            vec![
                                Node::integer("ID", 10),
                                Node::integer("Player1ID", 1),
                                Node::integer("Player2ID", 2),
                            ],
                        )],
                    ),
                    Node::group(
                        "Matches",
                        vec![
                            // Teilnehmer-Slot.
                            Node::group(
                                "Match",
                                vec![
                                    Node::integer("DrawID", 1),
                                    Node::integer("PlanningID", 100),
                                    Node::integer("EntryID", 10),
                                ],
                            ),
                            // Echtes Match, verweist per From1 auf den Slot.
                            Node::group(
                                "Match",
                                vec![
                                    Node::integer("ID", 5),
                                    Node::integer("DrawID", 1),
                                    Node::Item {
                                        id: "IsMatch".to_string(),
                                        value: Value::Bool(true),
                                    },
                                    Node::integer("From1", 100),
                                ],
                            ),
                        ],
                    ),
                ],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.matches.len(), 1);
        let team1 = &snapshot.matches[0].team1;
        let names: Vec<&str> = team1.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Anna Müller", "Ben Schmidt"]);
        assert_eq!(team1[0].member_id.as_deref(), Some("08-001234"));
        assert_eq!(team1[0].nationality.as_deref(), Some("GER"));
        assert_eq!(team1[1].member_id, None);
        assert!(snapshot.matches[0].team2.is_empty());
        // EntryID von Team 1 ist aufgelöst, Team 2 bleibt offen (0).
        assert_eq!(snapshot.matches[0].entry1_id, 10);
        assert_eq!(snapshot.matches[0].entry2_id, 0);
    }

    /// Regression: zwei Draws verwenden beide den Slot PlanningID 100. Ohne
    /// DrawID im Slot-Schlüssel lösen beide Matches zum selben Spieler auf
    /// ("Hilde gegen Hilde"). Jedes Match muss den Slot seines eigenen Draws
    /// treffen.
    #[test]
    fn slots_with_same_planning_id_in_different_draws_do_not_collide() {
        let is_match = || Node::Item {
            id: "IsMatch".to_string(),
            value: Value::Bool(true),
        };
        let player = |id, name| {
            Node::group(
                "Player",
                vec![Node::integer("ID", id), Node::string("Lastname", name)],
            )
        };
        let entry = |id, player_id| {
            Node::group(
                "Entry",
                vec![
                    Node::integer("ID", id),
                    Node::integer("Player1ID", player_id),
                ],
            )
        };
        let slot = |draw, planning, entry_id| {
            Node::group(
                "Match",
                vec![
                    Node::integer("DrawID", draw),
                    Node::integer("PlanningID", planning),
                    Node::integer("EntryID", entry_id),
                ],
            )
        };
        let pairing = |id, draw, from| {
            Node::group(
                "Match",
                vec![
                    Node::integer("ID", id),
                    Node::integer("DrawID", draw),
                    is_match(),
                    Node::integer("From1", from),
                ],
            )
        };
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group("Players", vec![player(1, "Anna"), player(2, "Hilde")]),
                    Node::group("Entries", vec![entry(10, 1), entry(20, 2)]),
                    Node::group(
                        "Matches",
                        vec![
                            // Beide Draws nutzen Slot-PlanningID 100.
                            slot(1, 100, 10),
                            slot(2, 100, 20),
                            pairing(5, 1, 100),
                            pairing(6, 2, 100),
                        ],
                    ),
                ],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        let team1_name = |i: usize| snapshot.matches[i].team1[0].name.as_str();
        assert_eq!(team1_name(0), "Anna");
        assert_eq!(team1_name(1), "Hilde");
    }

    #[test]
    fn discipline_resolves_over_draw_and_event() {
        // Match → Draw 1 → Event 7 (GameTypeID 2, GenderID 3) → Mixed.
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group(
                        "Events",
                        vec![Node::group(
                            "Event",
                            vec![
                                Node::integer("ID", 7),
                                Node::integer("GameTypeID", 2),
                                Node::integer("GenderID", 3),
                            ],
                        )],
                    ),
                    Node::group(
                        "Draws",
                        vec![Node::group(
                            "Draw",
                            vec![
                                Node::integer("ID", 1),
                                Node::integer("EventID", 7),
                                Node::string("Name", "GD"),
                            ],
                        )],
                    ),
                    Node::group(
                        "Matches",
                        vec![Node::group(
                            "Match",
                            vec![
                                Node::integer("ID", 5),
                                Node::integer("DrawID", 1),
                                Node::Item {
                                    id: "IsMatch".to_string(),
                                    value: Value::Bool(true),
                                },
                            ],
                        )],
                    ),
                ],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.matches[0].discipline, Discipline::Mixed);
    }

    #[test]
    fn scoring_format_from_btp_maps_set_types() {
        let f = |s: ScoringFormat| (s.best_of, s.target_score, s.cap_score, s.interval_at);
        // 0 = klassisch 3×21 (Cap 30, Intervall 11).
        assert_eq!(f(ScoringFormat::from_btp(3, 0, 21)), (3, 21, 30, Some(11)));
        // 306 = „3×15 (21)" → Ende 15, Cap 21, Intervall bei 8 (Fall des Nutzers).
        assert_eq!(f(ScoringFormat::from_btp(3, 306, 15)), (3, 15, 21, Some(8)));
        // 11er-Sätze (301/304/305): Cap 11/15/13, kein reguläres Intervall.
        assert_eq!(f(ScoringFormat::from_btp(5, 301, 11)), (5, 11, 11, None));
        assert_eq!(f(ScoringFormat::from_btp(5, 304, 11)), (5, 11, 15, None));
        assert_eq!(f(ScoringFormat::from_btp(5, 305, 11)), (5, 11, 13, None));
        // Unbekannter SetType → klassisch 21, Satzzahl bleibt erhalten.
        assert_eq!(
            f(ScoringFormat::from_btp(1, 4242, 0)),
            (1, 21, 30, Some(11))
        );
    }

    #[test]
    fn scoring_resolves_via_stage_else_default() {
        // Format 1 = Default 3×21; Format 2 = 3×15 (21). Stage 10 → Format 2.
        // Draw 1 hängt an Stage 10, Draw 2 hat keine Stage → Default.
        let bool_item = |id: &str, v: bool| Node::Item {
            id: id.to_string(),
            value: Value::Bool(v),
        };
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![
                    Node::group(
                        "ScoringFormats",
                        vec![
                            Node::group(
                                "ScoringFormat",
                                vec![
                                    Node::integer("ID", 1),
                                    Node::integer("NumSets", 3),
                                    Node::integer("SetType", 0),
                                    Node::integer("Score", 21),
                                    bool_item("IsDefault", true),
                                ],
                            ),
                            Node::group(
                                "ScoringFormat",
                                vec![
                                    Node::integer("ID", 2),
                                    Node::integer("NumSets", 3),
                                    Node::integer("SetType", 306),
                                    Node::integer("Score", 15),
                                ],
                            ),
                        ],
                    ),
                    Node::group(
                        "Stages",
                        vec![Node::group(
                            "Stage",
                            vec![Node::integer("ID", 10), Node::integer("ScoringFormat", 2)],
                        )],
                    ),
                    Node::group(
                        "Draws",
                        vec![
                            Node::group(
                                "Draw",
                                vec![
                                    Node::integer("ID", 1),
                                    Node::integer("StageID", 10),
                                    Node::string("Name", "HE"),
                                ],
                            ),
                            Node::group(
                                "Draw",
                                vec![Node::integer("ID", 2), Node::string("Name", "DE")],
                            ),
                        ],
                    ),
                    Node::group(
                        "Matches",
                        vec![
                            Node::group(
                                "Match",
                                vec![
                                    Node::integer("ID", 5),
                                    Node::integer("DrawID", 1),
                                    bool_item("IsMatch", true),
                                ],
                            ),
                            Node::group(
                                "Match",
                                vec![
                                    Node::integer("ID", 6),
                                    Node::integer("DrawID", 2),
                                    bool_item("IsMatch", true),
                                ],
                            ),
                        ],
                    ),
                ],
            )],
        )];
        let snap = parse_snapshot(&tree).unwrap();
        let m1 = snap.matches.iter().find(|m| m.id == 5).unwrap();
        assert_eq!(
            (
                m1.scoring.target_score,
                m1.scoring.cap_score,
                m1.scoring.interval_at
            ),
            (15, 21, Some(8))
        );
        // Draw 2 ohne Stage → als Standard markiertes Format (3×21).
        let m2 = snap.matches.iter().find(|m| m.id == 6).unwrap();
        assert_eq!(
            (
                m2.scoring.target_score,
                m2.scoring.cap_score,
                m2.scoring.interval_at
            ),
            (21, 30, Some(11))
        );
    }

    /// Baut einen minimalen Snapshot mit gegebenen Hallen und Feldern –
    /// nur für die Tests der Anzeige-Helfer.
    fn label_snapshot(
        locations: Vec<(i64, &str)>,
        courts: Vec<(i64, &str, Option<i64>)>,
    ) -> BtpSnapshot {
        BtpSnapshot {
            tournament_name: "T".to_string(),
            rest_minutes: None,
            matches: Vec::new(),
            courts: courts.iter().map(|(_, n, _)| n.to_string()).collect(),
            locations: locations
                .into_iter()
                .map(|(id, name)| BtpLocation {
                    id,
                    name: name.to_string(),
                })
                .collect(),
            court_infos: courts
                .into_iter()
                .map(|(id, name, loc)| BtpCourt {
                    id,
                    name: name.to_string(),
                    location_id: loc,
                    sort_order: 0,
                })
                .collect(),
            events: Vec::new(),
            entries: Vec::new(),
            officials: Vec::new(),
        }
    }

    #[test]
    fn display_label_prefixes_hall_only_for_multi_hall_tournaments() {
        // Mehr-Hallen-Turnier: Feld 6 liegt in „Halle 2" → Komposit-Label.
        let multi = label_snapshot(
            vec![(1, "Halle 1"), (2, "Halle 2")],
            vec![(101, "6", Some(2)), (102, "1", Some(1))],
        );
        assert!(multi.is_multi_hall());
        assert_eq!(multi.court_display_label(101), "Halle 2 · 6");
        assert_eq!(multi.court_location_name(101), "Halle 2");
        // Ein-Hallen-Turnier: kein Präfix, leerer Hallenname.
        let single = label_snapshot(vec![(1, "Main Location")], vec![(101, "6", Some(1))]);
        assert!(!single.is_multi_hall());
        assert_eq!(single.court_display_label(101), "6");
        assert_eq!(single.court_location_name(101), "");
        // Mehr-Hallen, aber Feld ohne auflösbare Halle → nur der Feldname.
        let orphan = label_snapshot(vec![(1, "Halle 1"), (2, "Halle 2")], vec![(101, "6", None)]);
        assert_eq!(orphan.court_display_label(101), "6");
        assert_eq!(orphan.court_location_name(101), "");
        // Unbekannte CourtID → leeres Label, kein Panik.
        assert_eq!(multi.court_display_label(999), "");
    }

    #[test]
    fn discipline_unknown_when_event_missing() {
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![Node::group(
                    "Matches",
                    vec![Node::group(
                        "Match",
                        vec![
                            Node::integer("ID", 5),
                            Node::integer("DrawID", 1),
                            Node::Item {
                                id: "IsMatch".to_string(),
                                value: Value::Bool(true),
                            },
                        ],
                    )],
                )],
            )],
        )];
        let snapshot = parse_snapshot(&tree).unwrap();
        assert_eq!(snapshot.matches[0].discipline, Discipline::Unknown);
    }

    /// `player_map` muss Vor- und Nachnamen getrennt am `BtpPlayer` ablegen
    /// (BTP `Firstname`/`Lastname`) – die Grundlage für die Broadcast-
    /// Darstellung auf dem Court-Monitor.
    #[test]
    fn player_map_fills_first_and_last_separately() {
        let tree = vec![Node::group(
            "Players",
            vec![
                // Mehrteiliger Nachname: zeigt, dass nichts geraten wird.
                Node::group(
                    "Player",
                    vec![
                        Node::integer("ID", 1),
                        Node::string("Lastname", "van der Berg"),
                        Node::string("Firstname", "Jan"),
                    ],
                ),
                // Spieler nur mit Nachname: Vorname bleibt leer.
                Node::group(
                    "Player",
                    vec![Node::integer("ID", 2), Node::string("Lastname", "Müller")],
                ),
            ],
        )];
        let map = player_map(&tree, &std::collections::HashMap::new());
        let p1 = &map[&1];
        assert_eq!(p1.first, "Jan");
        assert_eq!(p1.last, "van der Berg");
        // `name` bleibt unverändert die kombinierte Form.
        assert_eq!(p1.name, "Jan van der Berg");
        let p2 = &map[&2];
        assert_eq!(p2.first, "");
        assert_eq!(p2.last, "Müller");
        assert_eq!(p2.name, "Müller");
    }

    #[test]
    fn player_map_resolves_club_from_clubid() {
        let tree = vec![
            Node::group(
                "Clubs",
                vec![Node::group(
                    "Club",
                    vec![
                        Node::integer("ID", 7),
                        Node::string("Name", "VfL Lichtenrade"),
                    ],
                )],
            ),
            Node::group(
                "Players",
                vec![
                    Node::group(
                        "Player",
                        vec![
                            Node::integer("ID", 1),
                            Node::string("Lastname", "Anne"),
                            Node::integer("ClubID", 7),
                        ],
                    ),
                    // Spieler ohne ClubID → kein Verein.
                    Node::group(
                        "Player",
                        vec![Node::integer("ID", 2), Node::string("Lastname", "Bernd")],
                    ),
                ],
            ),
        ];
        let clubs = id_name_map(&tree, "Clubs");
        let map = player_map(&tree, &clubs);
        assert_eq!(map[&1].club.as_deref(), Some("VfL Lichtenrade"));
        assert_eq!(map[&2].club, None);
    }

    #[test]
    fn official_list_reads_officials_country_optional() {
        // Gemessene Feldform (13.08.2026): ID, Name, FirstName, Country —
        // FirstName/Country fehlen, wenn in BTP nicht gepflegt.
        let tree = vec![Node::group(
            "Officials",
            vec![
                Node::group(
                    "Official",
                    vec![
                        Node::integer("ID", 1),
                        Node::string("Name", "Weber"),
                        Node::string("FirstName", "Hans"),
                        Node::string("Country", "GER"),
                    ],
                ),
                Node::group(
                    "Official",
                    vec![Node::integer("ID", 2), Node::string("Name", "Kaiser")],
                ),
                // Ohne ID → verworfen (kein anonymer Eintrag im Roster).
                Node::group("Official", vec![Node::string("Name", "Ohne")]),
            ],
        )];
        let list = official_list(&tree);
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0],
            BtpOfficial {
                id: 1,
                name: "Weber".into(),
                first: "Hans".into(),
                nationality: Some("GER".into()),
            }
        );
        assert_eq!(list[0].display_name(), "Hans Weber");
        assert_eq!(list[1].first, "");
        assert_eq!(list[1].nationality, None);
        assert_eq!(list[1].display_name(), "Kaiser");
        // Fehlender Nachname erzeugt kein hängendes Leerzeichen.
        let nur_vorname = BtpOfficial {
            id: 9,
            name: String::new(),
            first: "Hans".into(),
            nationality: None,
        };
        assert_eq!(nur_vorname.display_name(), "Hans");
    }

    #[test]
    fn missing_officials_container_yields_empty_list() {
        // Turniere ohne Schiedsrichter schicken gar keinen Container —
        // das ist der Normalfall und darf kein Fehler sein.
        assert!(official_list(&[]).is_empty());
    }

    #[test]
    fn matches_carry_official_ids_zero_counts_as_unset() {
        // Über parse_snapshot statt direkt über das private parse_matches —
        // so bleibt der Test von dessen Signatur unabhängig.
        let tree = tournament_with(vec![
            Node::group(
                "Officials",
                vec![Node::group(
                    "Official",
                    vec![Node::integer("ID", 2), Node::string("Name", "Kaiser")],
                )],
            ),
            Node::group(
                "Matches",
                vec![Node::group(
                    "Match",
                    vec![
                        Node::integer("ID", 5),
                        Node::boolean("IsMatch", true),
                        Node::integer("Official1ID", 2),
                        // 0 = „nicht gepflegt" (projektweite Konvention,
                        // wie LocationID) — muss als fehlend gelten.
                        Node::integer("Official2ID", 0),
                    ],
                )],
            ),
        ]);
        let snap = parse_snapshot(&tree).expect("Snapshot");
        assert_eq!(snap.matches.len(), 1);
        assert_eq!(snap.matches[0].official1_id, Some(2));
        assert_eq!(snap.matches[0].official2_id, None);
        // Die Auflösungsstelle: OfficialID → Official.
        assert_eq!(snap.official(2).map(|o| o.name.as_str()), Some("Kaiser"));
        assert_eq!(snap.official(99), None);
    }

    /// Zeilenfarbe (Spec `tl-zeilenfarbe`): `Highlight` 1–6 kommt durch,
    /// alles andere (fehlend, 0, 7, negativ) ist „keine".
    #[test]
    fn parse_liest_die_ballzahl_und_verkraftet_ihr_fehlen() {
        let spiel = |id: i64, extra: Vec<Node>| {
            let mut kinder = vec![Node::integer("ID", id), Node::boolean("IsMatch", true)];
            kinder.extend(extra);
            Node::group("Match", kinder)
        };
        let tree = tournament_with(vec![Node::group(
            "Matches",
            vec![
                spiel(1, vec![Node::integer("Shuttles", 5)]),
                spiel(2, vec![Node::integer("Shuttles", 0)]),
                spiel(3, Vec::new()),
                spiel(4, vec![Node::integer("Shuttles", -2)]),
            ],
        )]);
        let snap = parse_snapshot(&tree).expect("Snapshot");
        let zahl = |id: i64| snap.matches.iter().find(|m| m.id == id).unwrap().shuttles;
        assert_eq!(zahl(1), 5);
        assert_eq!(zahl(2), 0);
        assert_eq!(zahl(3), 0, "fehlendes Feld = keine Angabe");
        assert_eq!(zahl(4), 0, "ein negativer Wert gilt als keine");
    }

    #[test]
    fn parse_reads_highlight_and_clamps_unknown_values_to_none() {
        let spiel = |id: i64, extra: Vec<Node>| {
            let mut kinder = vec![Node::integer("ID", id), Node::boolean("IsMatch", true)];
            kinder.extend(extra);
            Node::group("Match", kinder)
        };
        let tree = tournament_with(vec![Node::group(
            "Matches",
            vec![
                spiel(1, vec![Node::integer("Highlight", 3)]),
                spiel(2, vec![Node::integer("Highlight", 6)]),
                spiel(3, vec![Node::integer("Highlight", 7)]),
                spiel(4, vec![Node::integer("Highlight", -1)]),
                spiel(5, vec![Node::integer("Highlight", 0)]),
                spiel(6, Vec::new()),
            ],
        )]);
        let snap = parse_snapshot(&tree).expect("Snapshot");
        let farbe = |id: i64| snap.matches.iter().find(|m| m.id == id).unwrap().highlight;
        assert_eq!(farbe(1), 3);
        assert_eq!(farbe(2), 6);
        assert_eq!(farbe(3), 0, "7 kennt BTPs Menü nicht");
        assert_eq!(farbe(4), 0);
        assert_eq!(farbe(5), 0);
        assert_eq!(farbe(6), 0, "fehlendes Feld = keine Farbe");
    }

    #[test]
    fn parse_planned_time_builds_sortable_key() {
        // **So liefert BTP wirklich**: ein `ITEM` vom Typ DateTime, dessen
        // Wert der `<DATETIME Y MM D H M .../>`-Knoten ist. Der frühere Test
        // baute stattdessen Kind-Knoten „Year"/„Month" — eine Form, die in
        // keinem Mitschnitt vorkommt. Er war grün, während die Ansetzung in
        // jedem echten Turnier ungelesen blieb: `planned_time` war immer
        // `None`, und die Warteliste sortierte sich nach der Spielnummer
        // statt nach dem Turnierplan.
        let m = Node::group(
            "Match",
            vec![Node::datetime(
                "PlannedTime",
                crate::btp::xml::DateTime {
                    year: 2025,
                    month: 6,
                    day: 14,
                    hour: 13,
                    minute: 30,
                    second: 0,
                    millis: 0,
                },
            )],
        );
        assert_eq!(parse_planned_time(&m), Some(202_506_141_330));
    }

    #[test]
    fn parse_planned_time_is_none_without_node() {
        let m = Node::group("Match", vec![Node::integer("ID", 1)]);
        assert_eq!(parse_planned_time(&m), None);
    }

    #[test]
    fn parse_snapshot_reads_rest_minutes_from_setting_1303() {
        let tree = vec![Node::group(
            "Result",
            vec![Node::group(
                "Tournament",
                vec![Node::group(
                    "Settings",
                    vec![
                        Node::group(
                            "Setting",
                            vec![Node::integer("ID", 1001), Node::string("Value", "T")],
                        ),
                        Node::group(
                            "Setting",
                            vec![Node::integer("ID", 1303), Node::string("Value", "20")],
                        ),
                    ],
                )],
            )],
        )];
        let snap = parse_snapshot(&tree).unwrap();
        assert_eq!(snap.rest_minutes, Some(20));
    }

    // --- Setzplätze (Spec setzplaetze-anzeigen, ADR 0059) ----------------

    #[test]
    fn seed_text_formatiert_alle_randfaelle() {
        assert_eq!(seed_text(Some(1), None).as_deref(), Some("1"));
        assert_eq!(seed_text(Some(3), Some(4)).as_deref(), Some("3/4"));
        assert_eq!(seed_text(Some(5), Some(8)).as_deref(), Some("5/8"));
        // Verkehrt herum geliefert → aufsteigend gezeigt.
        assert_eq!(seed_text(Some(4), Some(3)).as_deref(), Some("3/4"));
        assert_eq!(seed_text(Some(3), Some(3)).as_deref(), Some("3"));
        // Ausreißer aus der Messung: nur Seed2 → großzügig angezeigt.
        assert_eq!(seed_text(None, Some(6)).as_deref(), Some("6"));
        assert_eq!(seed_text(None, None), None);
        assert_eq!(seed_text(Some(0), None), None);
        assert_eq!(seed_text(Some(0), Some(0)), None);
        assert_eq!(seed_text(Some(-1), Some(2)).as_deref(), Some("2"));
    }

    /// Turnier mit Hauptfeld (Stage 1, Draw 10), Qualifikation (Stage 2,
    /// Draw 20) und Playoff (Stage 5, Draw 30), vier Einzel-Meldungen.
    /// `setzungen`: (EntryID, StageID, Seed1, Seed2). Spiel 1 (Hauptfeld)
    /// und Spiel 3 (Playoff) sind 101 gegen 102, Spiel 2 (Quali) 104 gegen
    /// 103, Spiel 4 (Playoff) hat einen offenen zweiten Platz.
    fn turnier_mit_setzungen(setzungen: Vec<(i64, i64, Option<i64>, Option<i64>)>) -> Vec<Node> {
        let stage = |id: i64, typ: i64| {
            Node::group(
                "Stage",
                vec![
                    Node::integer("ID", id),
                    Node::integer("EventID", 1),
                    Node::integer("StageType", typ),
                ],
            )
        };
        let draw = |id: i64, stage: i64| {
            Node::group(
                "Draw",
                vec![
                    Node::integer("ID", id),
                    Node::integer("EventID", 1),
                    Node::integer("StageID", stage),
                ],
            )
        };
        let spieler = |id: i64, name: &str| {
            Node::group(
                "Player",
                vec![Node::integer("ID", id), Node::string("Lastname", name)],
            )
        };
        let entry = |id: i64, player: i64| {
            Node::group(
                "Entry",
                vec![
                    Node::integer("ID", id),
                    Node::integer("EventID", 1),
                    Node::integer("Player1ID", player),
                ],
            )
        };
        let slot = |draw: i64, planning: i64, entry: i64| {
            Node::group(
                "Match",
                vec![
                    Node::integer("DrawID", draw),
                    Node::integer("PlanningID", planning),
                    Node::integer("EntryID", entry),
                ],
            )
        };
        let spiel = |id: i64, draw: i64, from1: i64, from2: i64| {
            Node::group(
                "Match",
                vec![
                    Node::integer("ID", id),
                    Node::integer("DrawID", draw),
                    Node::Item {
                        id: "IsMatch".to_string(),
                        value: Value::Bool(true),
                    },
                    Node::integer("From1", from1),
                    Node::integer("From2", from2),
                ],
            )
        };
        let stage_entries: Vec<Node> = setzungen
            .iter()
            .enumerate()
            .map(|(i, (entry, stage, s1, s2))| {
                let mut felder = vec![
                    Node::integer("ID", 900 + i as i64),
                    Node::integer("EntryID", *entry),
                    Node::integer("StageID", *stage),
                    Node::integer("Status", 0),
                ];
                if let Some(v) = s1 {
                    felder.push(Node::integer("Seed1", *v));
                }
                if let Some(v) = s2 {
                    felder.push(Node::integer("Seed2", *v));
                }
                Node::group("StageEntry", felder)
            })
            .collect();
        tournament_with(vec![
            Node::group("Stages", vec![stage(1, 1), stage(2, 2), stage(5, 8)]),
            Node::group("Draws", vec![draw(10, 1), draw(20, 2), draw(30, 5)]),
            Node::group(
                "Players",
                vec![
                    spieler(1, "Anna"),
                    spieler(2, "Bernd"),
                    spieler(3, "Carla"),
                    spieler(4, "Dora"),
                ],
            ),
            Node::group(
                "Entries",
                vec![entry(101, 1), entry(102, 2), entry(103, 3), entry(104, 4)],
            ),
            Node::group("StageEntries", stage_entries),
            Node::group(
                "Matches",
                vec![
                    slot(10, 1, 101),
                    slot(10, 2, 102),
                    spiel(1, 10, 1, 2),
                    slot(20, 1, 104),
                    slot(20, 2, 103),
                    spiel(2, 20, 1, 2),
                    slot(30, 1, 101),
                    slot(30, 2, 102),
                    spiel(3, 30, 1, 2),
                    // Offener zweiter Platz: From2 zeigt auf keinen Slot.
                    spiel(4, 30, 1, 77),
                ],
            ),
        ])
    }

    fn spiel_mit_id(snap: &BtpSnapshot, id: i64) -> &BtpMatch {
        snap.matches.iter().find(|m| m.id == id).expect("Spiel")
    }

    #[test]
    fn setzung_kommt_aus_der_stage_des_spiels() {
        // 101 ist im Hauptfeld [1], im Playoff aber [2] gesetzt; das
        // Playoff-Spiel zeigt die Playoff-, das Gruppenspiel die
        // Hauptfeld-Setzung.
        let tree = turnier_mit_setzungen(vec![
            (101, 1, Some(1), None),
            (101, 5, Some(2), None),
            (102, 1, Some(3), Some(4)),
        ]);
        let snap = parse_snapshot(&tree).unwrap();
        let gruppe = spiel_mit_id(&snap, 1);
        assert_eq!(gruppe.team1_seed.as_deref(), Some("1"));
        assert_eq!(gruppe.team2_seed.as_deref(), Some("3/4"));
        let playoff = spiel_mit_id(&snap, 3);
        assert_eq!(playoff.team1_seed.as_deref(), Some("2"));
    }

    #[test]
    fn playoff_ohne_setzung_faellt_auf_das_hauptfeld_zurueck() {
        // 102 hat einen Playoff-Eintrag OHNE Setzung, aber eine im Hauptfeld.
        let tree = turnier_mit_setzungen(vec![
            (101, 1, Some(1), None),
            (102, 1, Some(3), Some(4)),
            (102, 5, None, None),
        ]);
        let snap = parse_snapshot(&tree).unwrap();
        let playoff = spiel_mit_id(&snap, 3);
        assert_eq!(playoff.team1_seed.as_deref(), Some("1"));
        assert_eq!(playoff.team2_seed.as_deref(), Some("3/4"));
    }

    #[test]
    fn offener_platz_und_ungesetzte_meldung_haben_keine_setzung() {
        let tree = turnier_mit_setzungen(vec![(101, 1, Some(1), None)]);
        let snap = parse_snapshot(&tree).unwrap();
        let offen = spiel_mit_id(&snap, 4);
        assert_eq!(offen.entry2_id, 0);
        assert_eq!(offen.team1_seed.as_deref(), Some("1"));
        assert_eq!(offen.team2_seed, None);
        // 102 trägt nirgends eine Setzung.
        assert_eq!(spiel_mit_id(&snap, 1).team2_seed, None);
    }

    #[test]
    fn meldung_traegt_nur_die_hauptfeld_setzung() {
        // 103 ist nur in der Qualifikation gesetzt → keine Marke im
        // Check-In; 101 trägt die Hauptfeld-, nicht die Playoff-Setzung.
        let tree = turnier_mit_setzungen(vec![
            (101, 1, Some(1), None),
            (101, 5, Some(2), None),
            (103, 2, Some(1), None),
        ]);
        let snap = parse_snapshot(&tree).unwrap();
        let seed_of = |id: i64| {
            snap.entries
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.seed.clone())
        };
        assert_eq!(seed_of(101).as_deref(), Some("1"));
        assert_eq!(seed_of(102), None);
        // 103 ist Quali-only platziert und fliegt deshalb ganz aus der
        // Meldeliste; das Quali-Spiel selbst zeigt seine Stage-Setzung.
        assert_eq!(spiel_mit_id(&snap, 2).team2_seed.as_deref(), Some("1"));
    }
}
