//! Teil-Schreiben der Konfiguration (Spec `einstellungen-entschlacken`, ADR 0111).
//!
//! Die Einstellungen wohnen in den Reitern ihrer Funktion. Jeder Reiter
//! schreibt **nur seinen eigenen Teil** — als ein [`ConfigTeil`], den der Kern
//! unter der Config-Sperre in den aktuellen Stand **mischt**. Was ein Teil
//! nicht nennt, bleibt wie es ist. Damit überschreibt ein Reiter mit altem
//! Stand nie die Änderung eines anderen, und kein Feld fällt still auf den
//! Rust-Standard zurück (die Falle des Feld-für-Feld-Baus im Frontend).
//!
//! Rein und ohne Tauri: [`ConfigTeil::anwenden`] und [`teile_anwenden`] sind
//! mit `cargo test` prüfbar; der Command `config_teile_setzen` in
//! `commands.rs` legt nur Sperre, Datei und Nebenwirkungen drumherum.

use serde::{Deserialize, Serialize};

use crate::config::{
    AppConfig, AutoCallConfig, AutoCallMode, BadhubConfig, BtpConfig, ConnectionMode,
    DisciplineHallRule, LogoConfig, NamenDarunter, NamenDavor, PrintTrigger, QuelleArt, RichtzeitS,
    RotationMode, TpUploadConfig,
};

/// Eine Funktion mit eigenem Ein-/Ausschalter. Die ersten zehn sind der
/// Schalter-Satz der Vorlagen (Spec, Abschnitt „Vorlagen“); `Prognose` und
/// `Ballzaehler` sind weitere eigenständige Schalter ohne Vorlagenbezug.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Funktion {
    Ansagen,
    Monitore,
    Schiedsrichter,
    Meetingpoint,
    Feldvergabe,
    AufrufTimer,
    Autodruck,
    CheckIn,
    Turnierleitung,
    Zaehltafel,
    Prognose,
    Ballzaehler,
}

/// Was ohne gültige Turnier-Kennung beim Einschalten des Check-Ins gemeldet
/// wird. Wortgleich im Reiter Check-In; der Kern lehnt ab, die Seite erklärt.
pub const CHECKIN_OHNE_GUID: &str =
    "Der Check-In braucht eine gültige Turnier-Kennung (Einstellungen › Liveticker-Ziel).";

/// Ein Punktspiel hat keinen Check-In (`AppConfig::checkin_bereit`).
pub const CHECKIN_BEI_PUNKTSPIEL: &str = "Bei einem Punktspiel gibt es keinen Check-In.";

impl Funktion {
    /// Setzt den Schalter dieser Funktion. Für den Check-In gilt dieselbe
    /// Regel wie im Betrieb ([`AppConfig::checkin_bereit`]): ohne wirksame
    /// Turnier-Kennung wird er nicht eingeschaltet.
    pub fn setzen(self, cfg: &mut AppConfig, an: bool) -> Result<(), String> {
        match self {
            Funktion::Ansagen => cfg.announce.enabled = an,
            Funktion::Monitore => cfg.court_monitor.enabled = an,
            Funktion::Schiedsrichter => cfg.officials.enabled = an,
            Funktion::Meetingpoint => cfg.meetingpoint.enabled = an,
            Funktion::Feldvergabe => {
                cfg.auto_assign.enabled = an;
                // Wer die Automatik ausschaltet, hebt die Pause der
                // Turnierleitung mit auf — wie bisher beim Speichern der
                // Einstellungen (`keep_host_managed_fields`).
                if !an {
                    cfg.auto_assign_paused = false;
                    cfg.auto_assign_paused_tournament.clear();
                }
            }
            Funktion::AufrufTimer => cfg.call_timer.enabled = an,
            Funktion::Autodruck => cfg.print.auto_enabled = an,
            Funktion::CheckIn => {
                cfg.checkin.enabled = an;
                if an && !cfg.checkin_bereit() {
                    return Err(if cfg.quelle == QuelleArt::Punktspiel {
                        CHECKIN_BEI_PUNKTSPIEL
                    } else {
                        CHECKIN_OHNE_GUID
                    }
                    .into());
                }
            }
            Funktion::Turnierleitung => cfg.tl_web.enabled = an,
            Funktion::Zaehltafel => cfg.scorekeeper.enabled = an,
            Funktion::Prognose => cfg.prediction.enabled = an,
            Funktion::Ballzaehler => cfg.shuttle_counter = an,
        }
        Ok(())
    }

    /// Steht der Schalter dieser Funktion gerade auf „an“?
    pub fn ist_an(self, cfg: &AppConfig) -> bool {
        match self {
            Funktion::Ansagen => cfg.announce.enabled,
            Funktion::Monitore => cfg.court_monitor.enabled,
            Funktion::Schiedsrichter => cfg.officials.enabled,
            Funktion::Meetingpoint => cfg.meetingpoint.enabled,
            Funktion::Feldvergabe => cfg.auto_assign.enabled,
            Funktion::AufrufTimer => cfg.call_timer.enabled,
            Funktion::Autodruck => cfg.print.auto_enabled,
            Funktion::CheckIn => cfg.checkin.enabled,
            Funktion::Turnierleitung => cfg.tl_web.enabled,
            Funktion::Zaehltafel => cfg.scorekeeper.enabled,
            Funktion::Prognose => cfg.prediction.enabled,
            Funktion::Ballzaehler => cfg.shuttle_counter,
        }
    }
}

/// Die globalen Einstellungen (Reiter „Einstellungen“): Verbindung, Quelle,
/// Liveticker, Logo, TP-Datei, Diagnose. Sie wirken erst nach einem Neustart
/// der Übertragung; die Seite startet nach dem Speichern neu (wie bisher).
///
/// Bewusst **nicht** enthalten: die Kopplungen (`badhub_turnier`,
/// `punktspiel`) — die setzt nur der Kern —, `install_id` und alles, was die
/// Funktions-Reiter schreiben.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalTeil {
    pub quelle: QuelleArt,
    pub badhub_notfall_ordner: String,
    pub btp: BtpConfig,
    pub badhub: BadhubConfig,
    pub upload_logs: bool,
    pub tournament_uuid: String,
    pub connection_mode: ConnectionMode,
    pub slave_mode: bool,
    pub btp_nur_lesen: bool,
    pub master_namespace: String,
    /// Trägt der Slave-PC die Geräte seiner Halle selbst (`slave_mux`)?
    pub slave_mux_enabled: bool,
    pub tp_upload: TpUploadConfig,
    pub tournament_logo: LogoConfig,
}

/// Ein Teil der Konfiguration, den ein Reiter schreibt. Die Schalter der
/// Funktionen reisen getrennt ([`ConfigTeil::Schalter`]): Sie speichern sofort,
/// die übrigen Felder eines Abschnitts mit dessen Knopf.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "abschnitt", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConfigTeil {
    Schalter {
        funktion: Funktion,
        an: bool,
    },
    Feldvergabe {
        wait_minutes: f64,
        pause_minutes: f64,
        active_hall: String,
    },
    DisziplinenHalle {
        regeln: Vec<DisciplineHallRule>,
        /// [`crate::config::AutoAssignConfig::rule_hall_replaces_call`].
        #[serde(default)]
        ersetzt_aufruf: bool,
    },
    Prognose {
        default_duration_mins: f64,
    },
    AufrufTimer {
        second_call_minutes: f64,
        third_call_minutes: f64,
        not_started_minutes: f64,
    },
    Meetingpoint {
        require_umpire: bool,
        strict_auto_assign: bool,
        auto_call: AutoCallTeil,
        missing_warn_enabled: bool,
        missing_warn_minutes: u32,
        missing_announce_enabled: bool,
        missing_announce_minutes: u32,
        field_check_enabled: bool,
        announce_text_de: String,
        announce_text_en: String,
    },
    Schiedsrichter {
        rotation_sr: bool,
        rotation_ar: bool,
        rotation_mode: RotationMode,
    },
    Zettel {
        printer_name: String,
        trigger: PrintTrigger,
    },
    Monitor {
        ad_interval_s: i64,
        show_discipline: bool,
        show_round: bool,
        show_match_number: bool,
        show_timer: bool,
        show_match_clock: bool,
        show_ads: bool,
        name_davor: NamenDavor,
        name_darunter: NamenDarunter,
        stream_nations: bool,
        stream_clubs: bool,
    },
    Vereine {
        show_club_names: bool,
        show_club_logos: bool,
    },
    Richtzeit {
        injury_guide_seconds: RichtzeitS,
    },
    TabletPin {
        pin: String,
    },
    CheckIn {
        missing_names_max: u32,
    },
    Global(Box<GlobalTeil>),
}

/// Aufruf-Automatik des Meetingpoints ohne eigene Standardwerte — der Teil
/// nennt jedes Feld, damit keins still auf den Rust-Standard fällt.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoCallTeil {
    pub mode: AutoCallMode,
    pub fixed_per_hall: u32,
    pub horizon_minutes: u32,
    pub buffer: u32,
    pub cap_per_hall: u32,
    pub only_scheduled: bool,
}

impl From<AutoCallTeil> for AutoCallConfig {
    fn from(t: AutoCallTeil) -> Self {
        AutoCallConfig {
            mode: t.mode,
            fixed_per_hall: t.fixed_per_hall,
            horizon_minutes: t.horizon_minutes,
            buffer: t.buffer,
            cap_per_hall: t.cap_per_hall,
            only_scheduled: t.only_scheduled,
        }
    }
}

/// Minutenwert: endlich und nicht negativ, sonst der Ersatzwert. Dieselbe
/// Regel, die bisher das Formular anwandte (leere/ungültige Eingabe →
/// Standard).
fn minuten(v: f64, ersatz: f64) -> f64 {
    if v.is_finite() && v >= 0.0 {
        v
    } else {
        ersatz
    }
}

/// Wie [`minuten`], aber 0 gilt ebenfalls als ungültig.
fn minuten_positiv(v: f64, ersatz: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        ersatz
    }
}

/// Tablet-Einstellungs-PIN: nur Ziffern, höchstens acht, leer → „0000“.
pub fn pin_normalisieren(pin: &str) -> String {
    let ziffern: String = pin.chars().filter(|c| c.is_ascii_digit()).take(8).collect();
    if ziffern.is_empty() {
        "0000".into()
    } else {
        ziffern
    }
}

impl ConfigTeil {
    /// Mischt diesen Teil in `cfg`. Felder, die der Teil nicht nennt, bleiben
    /// unberührt.
    pub fn anwenden(self, cfg: &mut AppConfig) -> Result<(), String> {
        match self {
            ConfigTeil::Schalter { funktion, an } => funktion.setzen(cfg, an)?,
            ConfigTeil::Feldvergabe {
                wait_minutes,
                pause_minutes,
                active_hall,
            } => {
                cfg.auto_assign.wait_minutes = minuten(wait_minutes, 1.0);
                cfg.auto_assign.pause_minutes = minuten(pause_minutes, 0.0);
                cfg.auto_assign.active_hall = active_hall.trim().to_string();
            }
            ConfigTeil::DisziplinenHalle {
                regeln,
                ersetzt_aufruf,
            } => {
                cfg.auto_assign.rule_hall_replaces_call = ersetzt_aufruf;
                // Nur vollständige Zeilen: eine Halle und Disziplin (oder
                // Standard), Konkurrenz oder Auslosung.
                cfg.discipline_hall_rules = regeln
                    .into_iter()
                    .filter(|r| {
                        !r.hall.trim().is_empty()
                            && (!r.discipline.is_empty()
                                || !r.event_name.is_empty()
                                || !r.draw_name.is_empty())
                    })
                    .collect();
            }
            ConfigTeil::Prognose {
                default_duration_mins,
            } => {
                cfg.prediction.default_duration_mins = minuten_positiv(default_duration_mins, 25.0);
            }
            ConfigTeil::AufrufTimer {
                second_call_minutes,
                third_call_minutes,
                not_started_minutes,
            } => {
                let zweiter = minuten_positiv(second_call_minutes, 2.0);
                let dritter = minuten_positiv(third_call_minutes, 4.0);
                cfg.call_timer.second_call_minutes = zweiter;
                // Der 3. Aufruf muss nach dem 2. liegen, sonst übersprünge die
                // Anzeige den 2.
                cfg.call_timer.third_call_minutes = if dritter > zweiter {
                    dritter
                } else {
                    zweiter + 1.0
                };
                cfg.call_timer.not_started_minutes = minuten_positiv(not_started_minutes, 5.0);
            }
            ConfigTeil::Meetingpoint {
                require_umpire,
                strict_auto_assign,
                auto_call,
                missing_warn_enabled,
                missing_warn_minutes,
                missing_announce_enabled,
                missing_announce_minutes,
                field_check_enabled,
                announce_text_de,
                announce_text_en,
            } => {
                let mp = &mut cfg.meetingpoint;
                mp.require_umpire = require_umpire;
                mp.strict_auto_assign = strict_auto_assign;
                mp.auto_call = auto_call.into();
                mp.auto_call.cap_per_hall = mp.auto_call.cap_per_hall.max(1);
                mp.missing_warn_enabled = missing_warn_enabled;
                mp.missing_warn_minutes = missing_warn_minutes.max(1);
                mp.missing_announce_enabled = missing_announce_enabled;
                mp.missing_announce_minutes = missing_announce_minutes.max(1);
                mp.field_check_enabled = field_check_enabled;
                mp.announce_text_de = announce_text_de.trim().to_string();
                mp.announce_text_en = announce_text_en.trim().to_string();
            }
            ConfigTeil::Schiedsrichter {
                rotation_sr,
                rotation_ar,
                rotation_mode,
            } => {
                cfg.officials.rotation_sr = rotation_sr;
                cfg.officials.rotation_ar = rotation_ar;
                cfg.officials.rotation_mode = rotation_mode;
            }
            ConfigTeil::Zettel {
                printer_name,
                trigger,
            } => {
                cfg.print.printer_name = printer_name.trim().to_string();
                cfg.print.trigger = trigger;
            }
            ConfigTeil::Monitor {
                ad_interval_s,
                show_discipline,
                show_round,
                show_match_number,
                show_timer,
                show_match_clock,
                show_ads,
                name_davor,
                name_darunter,
                stream_nations,
                stream_clubs,
            } => {
                // `layout`, `combo_vertical` und `push_fallback_slow` haben keine
                // Bedienelemente und bleiben, wie sie sind.
                let cm = &mut cfg.court_monitor;
                cm.ad_interval_s = ad_interval_s;
                cm.show_discipline = show_discipline;
                cm.show_round = show_round;
                cm.show_match_number = show_match_number;
                cm.show_timer = show_timer;
                cm.show_match_clock = show_match_clock;
                cm.show_ads = show_ads;
                cm.name_davor = name_davor;
                cm.name_darunter = name_darunter;
                cm.stream_nations = stream_nations;
                cm.stream_clubs = stream_clubs;
            }
            ConfigTeil::Vereine {
                show_club_names,
                show_club_logos,
            } => {
                cfg.display.show_club_names = show_club_names;
                cfg.display.show_club_logos = show_club_logos;
            }
            ConfigTeil::Richtzeit {
                injury_guide_seconds,
            } => cfg.injury_guide_seconds = injury_guide_seconds,
            ConfigTeil::TabletPin { pin } => cfg.tablet_settings_pin = pin_normalisieren(&pin),
            ConfigTeil::CheckIn { missing_names_max } => {
                cfg.checkin.missing_names_max = missing_names_max;
            }
            ConfigTeil::Global(g) => global_anwenden(cfg, *g),
        }
        Ok(())
    }
}

/// Übernimmt die globalen Felder samt der Schutzregeln, die bisher
/// `keep_host_managed_fields` beim Speichern der ganzen Seite anwandte.
fn global_anwenden(cfg: &mut AppConfig, g: GlobalTeil) {
    let vorher = cfg.clone();
    cfg.quelle = g.quelle;
    cfg.badhub_notfall_ordner = g.badhub_notfall_ordner.trim().to_string();
    cfg.btp = g.btp;
    cfg.badhub = g.badhub;
    cfg.upload_logs = g.upload_logs;
    cfg.tournament_uuid = g.tournament_uuid;
    cfg.checkin.tournament_uuid = cfg.tournament_uuid.clone();
    cfg.connection_mode = g.connection_mode;
    cfg.slave_mode = g.slave_mode;
    cfg.btp_nur_lesen = g.btp_nur_lesen;
    cfg.master_namespace = g.master_namespace.trim().to_string();
    cfg.slave_mux = crate::config::SlaveMuxConfig {
        enabled: g.slave_mux_enabled,
        ..Default::default()
    };
    cfg.tp_upload = g.tp_upload;
    cfg.tournament_logo = g.tournament_logo;
    logo_schuetzen(&mut cfg.tournament_logo, &vorher.tournament_logo);
    tp_stand_schuetzen(cfg, &vorher);
    cfg.spiegele_turnier_guid();
}

/// Turnierlogo aus badhub: badhub ist Master — ein Formular darf es weder
/// überschreiben noch entfernen, nur die Hintergrundfarbe bleibt lokal. Ein
/// Formular kann sich umgekehrt nicht selbst zum badhub-Logo erklären.
pub(crate) fn logo_schuetzen(neu: &mut LogoConfig, vorher: &LogoConfig) {
    if vorher.von_badhub {
        let farbe = std::mem::take(&mut neu.background_color);
        *neu = vorher.clone();
        neu.background_color = farbe;
    } else {
        neu.von_badhub = false;
        neu.badhub_md5.clear();
        neu.eigen_data.clear();
        neu.eigen_mime.clear();
    }
}

/// TP-Datei-Automatik (ADR 0098): Sie schreibt Pfad, Bindung, Schalter und
/// die Turnier-Kennung außerhalb des Formulars und zählt dabei `stand` hoch.
/// Kommt ein anderer Zähler zurück, hat das Formular diese Änderung nie
/// gesehen — dann gilt der Stand der Automatik.
pub(crate) fn tp_stand_schuetzen(neu: &mut AppConfig, vorher: &AppConfig) {
    if neu.tp_upload.stand != vorher.tp_upload.stand {
        neu.tp_upload.path = vorher.tp_upload.path.clone();
        neu.tp_upload.tournament_uuid = vorher.tp_upload.tournament_uuid.clone();
        neu.tp_upload.finden_automatisch = vorher.tp_upload.finden_automatisch;
        neu.tp_upload.stand = vorher.tp_upload.stand;
        neu.tournament_uuid = vorher.tournament_uuid.clone();
        neu.checkin.tournament_uuid = vorher.checkin.tournament_uuid.clone();
    }
}

/// Wendet alle Teile der Reihe nach auf eine Kopie von `aktuell` an. Schlägt
/// einer fehl, bleibt alles beim Alten (kein halber Stand).
pub fn teile_anwenden(aktuell: &AppConfig, teile: Vec<ConfigTeil>) -> Result<AppConfig, String> {
    let mut cfg = aktuell.clone();
    for teil in teile {
        teil.anwenden(&mut cfg)?;
    }
    Ok(cfg)
}

#[cfg(test)]
#[path = "config_teile_tests.rs"]
mod tests;
