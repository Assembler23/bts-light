//! Vorlagen für typische Turniere (Spec `einstellungen-entschlacken`,
//! Abschnitt „Vorlagen“, ADR 0111).
//!
//! Eine Vorlage setzt **genau zehn Funktionsschalter** ([`SCHALTER`]) — nie
//! einen Detailwert, nie einen Zugang. Sie wird **einmal** angewendet, nach
//! einer Vorschau, und danach vergessen: Es gibt kein dauerhaftes Profil, das
//! später eigene Änderungen überschreibt.
//!
//! Rein und ohne Tauri: [`vorschau`] und [`anwenden`] rechnen auf einer Kopie;
//! die Commands in `commands.rs` legen Sperre, Datei und Nebenwirkungen
//! drumherum. Vorschau und Anwendung teilen sich [`plan`] — was die Vorschau
//! zeigt, ist genau das, was angewendet wird.

use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, QuelleArt};
use crate::config_teile::Funktion;

/// Die vier Vorlagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Vorlage {
    ZaehlTablets,
    ZaehlTabletsAnsage,
    GrossesTurnier,
    Punktspiel,
}

/// Der Schalter-Satz einer Vorlage, in der Reihenfolge der Vorschau.
pub const SCHALTER: [Funktion; 10] = [
    Funktion::Turnierleitung,
    Funktion::Ansagen,
    Funktion::AufrufTimer,
    Funktion::Monitore,
    Funktion::Schiedsrichter,
    Funktion::Meetingpoint,
    Funktion::Feldvergabe,
    Funktion::Autodruck,
    Funktion::CheckIn,
    Funktion::Zaehltafel,
];

/// Abgelehnt am Ansage-PC.
pub const AM_ANSAGE_PC: &str =
    "Am zusätzlichen Ansage-PC gibt es keine Vorlagen — er übernimmt alles vom Turnier-PC.";
/// Abgelehnt bei unpassender Quelle.
pub const NUR_PUNKTSPIEL: &str = "Die Vorlage „Punktspiel“ passt nur zur Turnierquelle Punktspiel.";
/// Abgelehnt bei unpassender Quelle.
pub const NICHT_BEI_PUNKTSPIEL: &str =
    "Bei der Turnierquelle Punktspiel passt nur die Vorlage „Punktspiel“.";
/// Grund, warum der Autodruck trotz Vorlage aus bleibt.
pub const AUTODRUCK_OHNE_DRUCKER: &str =
    "Bleibt aus: Es ist noch kein Drucker gewählt (Schiedsrichter › Schiedsrichterzettel).";

impl Vorlage {
    /// Anzeigename, wortgleich auf der Karte im Frontend.
    pub fn name(self) -> &'static str {
        match self {
            Vorlage::ZaehlTablets => "Zähl-Tablets",
            Vorlage::ZaehlTabletsAnsage => "Zähl-Tablets und Ansage",
            Vorlage::GrossesTurnier => "Großes Turnier",
            Vorlage::Punktspiel => "Punktspiel",
        }
    }

    /// Sollwert eines Schalters (Tabelle der Spec).
    pub fn soll(self, f: Funktion) -> bool {
        use Funktion as F;
        use Vorlage as V;
        match f {
            F::Turnierleitung => self != V::Punktspiel,
            F::Ansagen | F::AufrufTimer => {
                matches!(self, V::ZaehlTabletsAnsage | V::GrossesTurnier)
            }
            F::Monitore => matches!(self, V::GrossesTurnier | V::Punktspiel),
            F::Schiedsrichter | F::Meetingpoint | F::Feldvergabe | F::Autodruck => {
                self == V::GrossesTurnier
            }
            // In keiner Vorlage an; Prognose und Ballzähler gehören nicht
            // zum Satz und werden nie gefragt.
            F::CheckIn | F::Zaehltafel | F::Prognose | F::Ballzaehler => false,
        }
    }

    /// Passt die Vorlage zur Turnierquelle?
    pub fn passt_zur_quelle(self, quelle: QuelleArt) -> bool {
        (self == Vorlage::Punktspiel) == (quelle == QuelleArt::Punktspiel)
    }
}

/// Anzeigename eines Schalters in der Vorschau.
pub fn funktion_name(f: Funktion) -> &'static str {
    match f {
        Funktion::Turnierleitung => "Turnierleitung im Browser",
        Funktion::Ansagen => "Ansagen",
        Funktion::AufrufTimer => "Aufruf-Timer",
        Funktion::Monitore => "Monitore und Siegerehrung",
        Funktion::Schiedsrichter => "Schiedsrichter",
        Funktion::Meetingpoint => "Meetingpoint",
        Funktion::Feldvergabe => "Automatische Feldvergabe",
        Funktion::Autodruck => "Zettel automatisch drucken",
        Funktion::CheckIn => "Hallen-Check-In",
        Funktion::Zaehltafel => "Zähltafelbediener",
        Funktion::Prognose => "Startzeit-Prognose",
        Funktion::Ballzaehler => "Ballzähler",
    }
}

/// Ziel eines Sprungs aus der Vorschau (Reiter + Abschnitts-id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sprung {
    pub view: &'static str,
    pub abschnitt: &'static str,
}

/// Eine Zeile der Vorschau: ein Schalter, alt → neu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Zeile {
    pub funktion: Funktion,
    pub name: &'static str,
    pub alt: bool,
    pub neu: bool,
    /// Wirkt erst nach einem Neustart der Übertragung (Meetingpoint).
    pub nach_neustart: bool,
    /// Warum der Sollwert nicht erreicht wird (Pflichtangabe fehlt).
    pub grund: Option<&'static str>,
    pub sprung: Option<Sprung>,
}

/// Ein Hinweis, der nichts blockiert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hinweis {
    pub text: &'static str,
    pub sprung: Option<Sprung>,
}

/// Die Vorschau einer Vorlage auf den aktuellen Stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vorschau {
    pub vorlage: Vorlage,
    pub name: &'static str,
    /// Alle zehn Schalter, auch die unveränderten.
    pub zeilen: Vec<Zeile>,
    pub hinweise: Vec<Hinweis>,
    /// Ändert sich etwas? Beim zweiten Anwenden derselben Vorlage: nein.
    pub aendert_etwas: bool,
    /// Ändert sich der Meetingpoint? Dann braucht es einen Neustart.
    pub braucht_neustart: bool,
}

/// Darf an diesem Stand überhaupt eine Vorlage angewendet werden?
fn pruefe(cfg: &AppConfig, v: Vorlage) -> Result<(), String> {
    if cfg.slave_mode {
        return Err(AM_ANSAGE_PC.into());
    }
    if !v.passt_zur_quelle(cfg.quelle) {
        return Err(if v == Vorlage::Punktspiel {
            NUR_PUNKTSPIEL
        } else {
            NICHT_BEI_PUNKTSPIEL
        }
        .into());
    }
    Ok(())
}

/// Rechnet die Vorlage auf einer Kopie durch: der neue Stand und die
/// Vorschau dazu. Gemeinsamer Kern von [`vorschau`] und [`anwenden`].
fn plan(cfg: &AppConfig, v: Vorlage) -> Result<(AppConfig, Vorschau), String> {
    pruefe(cfg, v)?;
    let mut neu = cfg.clone();
    let mut zeilen = Vec::with_capacity(SCHALTER.len());
    for f in SCHALTER {
        let alt = f.ist_an(cfg);
        let mut soll = v.soll(f);
        let mut grund = None;
        let mut sprung = None;
        // Pflichtangabe: Ohne ausdrücklich gewählten Drucker druckte der
        // Autodruck still auf den Windows-Standarddrucker.
        if f == Funktion::Autodruck && soll && cfg.print.printer_name.trim().is_empty() {
            soll = false;
            grund = Some(AUTODRUCK_OHNE_DRUCKER);
            sprung = Some(Sprung {
                view: "officials",
                abschnitt: "section-zetteldruck",
            });
        }
        // Check-In ist in keiner Vorlage an; ausschalten geht immer.
        f.setzen(&mut neu, soll)?;
        zeilen.push(Zeile {
            funktion: f,
            name: funktion_name(f),
            alt,
            neu: soll,
            nach_neustart: f == Funktion::Meetingpoint,
            grund,
            sprung,
        });
    }

    let mut hinweise = Vec::new();
    if neu.meetingpoint.enabled && neu.meetingpoint.require_umpire && !neu.officials.enabled {
        hinweise.push(Hinweis {
            text: "Der Meetingpoint verlangt eingecheckte Schiedsrichter, der Schiedsrichter-Betrieb ist aber aus.",
            sprung: Some(Sprung {
                view: "spielbetrieb",
                abschnitt: "section-meetingpoint",
            }),
        });
    }
    if neu.meetingpoint.enabled && !neu.announce.enabled {
        hinweise.push(Hinweis {
            text: "Der Meetingpoint ruft Partien auf, die Ansagen sind aber aus — gerufen wird dann ohne Durchsage.",
            sprung: None,
        });
    }
    if cfg.auto_assign.enabled && !neu.auto_assign.enabled && cfg.auto_assign_paused {
        hinweise.push(Hinweis {
            text: "Die Turnierleitung hat die automatische Feldvergabe pausiert; mit dem Ausschalten ist die Pause aufgehoben.",
            sprung: None,
        });
    }

    let aendert_etwas = zeilen.iter().any(|z| z.alt != z.neu);
    let braucht_neustart = zeilen.iter().any(|z| z.nach_neustart && z.alt != z.neu);
    Ok((
        neu,
        Vorschau {
            vorlage: v,
            name: v.name(),
            zeilen,
            hinweise,
            aendert_etwas,
            braucht_neustart,
        },
    ))
}

/// Vorschau ohne Änderung.
pub fn vorschau(cfg: &AppConfig, v: Vorlage) -> Result<Vorschau, String> {
    plan(cfg, v).map(|(_, vs)| vs)
}

/// Der neue Stand nach der Vorlage — genau das, was [`vorschau`] zeigt.
pub fn anwenden(cfg: &AppConfig, v: Vorlage) -> Result<(AppConfig, Vorschau), String> {
    plan(cfg, v)
}

#[cfg(test)]
#[path = "vorlagen_tests.rs"]
mod tests;
