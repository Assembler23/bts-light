//! Tests der Vorlagen (Spec `einstellungen-entschlacken`, Abschnitt „Vorlagen“).

use super::*;
use crate::config::AppConfig;

const ALLE: [Vorlage; 4] = [
    Vorlage::ZaehlTablets,
    Vorlage::ZaehlTabletsAnsage,
    Vorlage::GrossesTurnier,
    Vorlage::Punktspiel,
];

/// Ein Stand mit vielen Abweichungen vom Standard und allen zehn Schaltern
/// verstreut an/aus.
fn bestand() -> AppConfig {
    let mut c = AppConfig::default();
    c.badhub.password = "geheim".into();
    c.tournament_uuid = "A1B2C3D4-0000-4000-8000-000000000001".into();
    c.checkin.tournament_uuid = c.tournament_uuid.clone();
    c.checkin.enabled = true;
    c.scorekeeper.enabled = true;
    c.prediction.enabled = true;
    c.shuttle_counter = true;
    c.announce.enabled = true;
    c.court_monitor.enabled = true;
    c.court_monitor.ad_interval_s = 17;
    c.call_timer.second_call_minutes = 3.5;
    c.meetingpoint.announce_text_de = "Bitte".into();
    c.print.printer_name = "Halle 1".into();
    c.locked_courts = vec![3];
    c
}

fn punktspiel(mut c: AppConfig) -> AppConfig {
    c.quelle = QuelleArt::Punktspiel;
    c
}

fn quelle_fuer(v: Vorlage, c: AppConfig) -> AppConfig {
    if v == Vorlage::Punktspiel {
        punktspiel(c)
    } else {
        c
    }
}

/// JSON ohne die zehn Schalter-Pfade (und die Pause, die das Ausschalten der
/// Feldvergabe bewusst aufhebt).
fn ohne_schalter(cfg: &AppConfig) -> serde_json::Value {
    let mut v = serde_json::to_value(cfg).unwrap();
    for (a, b) in [
        ("tl_web", "enabled"),
        ("announce", "enabled"),
        ("call_timer", "enabled"),
        ("court_monitor", "enabled"),
        ("officials", "enabled"),
        ("meetingpoint", "enabled"),
        ("auto_assign", "enabled"),
        ("print", "auto_enabled"),
        ("checkin", "enabled"),
        ("scorekeeper", "enabled"),
    ] {
        v[a].as_object_mut().unwrap().remove(b);
    }
    let o = v.as_object_mut().unwrap();
    o.remove("auto_assign_paused");
    o.remove("auto_assign_paused_tournament");
    v
}

#[test]
fn sollwerte_entsprechen_der_tabelle_der_spec() {
    use Funktion as F;
    // Reihenfolge: Zähl-Tablets, +Ansage, Großes Turnier, Punktspiel.
    let tabelle: [(F, [bool; 4]); 10] = [
        (F::Turnierleitung, [true, true, true, false]),
        (F::Ansagen, [false, true, true, false]),
        (F::AufrufTimer, [false, true, true, false]),
        (F::Monitore, [false, false, true, true]),
        (F::Schiedsrichter, [false, false, true, false]),
        (F::Meetingpoint, [false, false, true, false]),
        (F::Feldvergabe, [false, false, true, false]),
        (F::Autodruck, [false, false, true, false]),
        (F::CheckIn, [false, false, false, false]),
        (F::Zaehltafel, [false, false, false, false]),
    ];
    for (f, soll) in tabelle {
        for (v, s) in ALLE.iter().zip(soll) {
            assert_eq!(v.soll(f), s, "{v:?} {f:?}");
        }
    }
    assert_eq!(SCHALTER.len(), 10);
}

#[test]
fn jede_vorlage_setzt_genau_ihre_werte_und_sonst_nichts() {
    for v in ALLE {
        let alt = quelle_fuer(v, bestand());
        let (neu, vs) = anwenden(&alt, v).unwrap();
        for f in SCHALTER {
            assert_eq!(f.ist_an(&neu), v.soll(f), "{v:?} {f:?}");
        }
        assert_eq!(
            ohne_schalter(&alt),
            ohne_schalter(&neu),
            "{v:?} änderte mehr"
        );
        // Prognose und Ballzähler gehören nicht zum Satz.
        assert!(neu.prediction.enabled && neu.shuttle_counter);
        assert_eq!(vs.zeilen.len(), 10);
    }
}

#[test]
fn vorschau_und_anwendung_stimmen_ueberein() {
    for v in ALLE {
        let alt = quelle_fuer(v, bestand());
        let vs = vorschau(&alt, v).unwrap();
        let (neu, vs2) = anwenden(&alt, v).unwrap();
        assert_eq!(vs, vs2);
        for z in &vs.zeilen {
            assert_eq!(z.alt, z.funktion.ist_an(&alt));
            assert_eq!(z.neu, z.funktion.ist_an(&neu));
        }
    }
}

#[test]
fn zweimal_dieselbe_vorlage_aendert_nichts_mehr() {
    for v in ALLE {
        let (einmal, vs) = anwenden(&quelle_fuer(v, bestand()), v).unwrap();
        assert!(vs.aendert_etwas, "{v:?}: bestand weicht ab");
        let (zweimal, vs2) = anwenden(&einmal, v).unwrap();
        assert!(!vs2.aendert_etwas, "{v:?}");
        assert!(!vs2.braucht_neustart);
        assert_eq!(
            serde_json::to_value(&einmal).unwrap(),
            serde_json::to_value(&zweimal).unwrap()
        );
    }
}

#[test]
fn autodruck_bleibt_ohne_gewaehlten_drucker_aus_mit_grund() {
    let mut alt = bestand();
    alt.print.printer_name = "  ".into();
    let (neu, vs) = anwenden(&alt, Vorlage::GrossesTurnier).unwrap();
    assert!(!neu.print.auto_enabled);
    let z = vs
        .zeilen
        .iter()
        .find(|z| z.funktion == Funktion::Autodruck)
        .unwrap();
    assert!(!z.neu);
    assert_eq!(z.grund, Some(AUTODRUCK_OHNE_DRUCKER));
    assert_eq!(z.sprung.as_ref().unwrap().abschnitt, "section-zetteldruck");
    // Mit Drucker: an, ohne Grund.
    let (neu, vs) = anwenden(&bestand(), Vorlage::GrossesTurnier).unwrap();
    assert!(neu.print.auto_enabled);
    assert!(vs.zeilen.iter().all(|z| z.grund.is_none()));
}

#[test]
fn quelle_und_vorlage_muessen_passen() {
    let btp = bestand();
    assert_eq!(
        vorschau(&btp, Vorlage::Punktspiel).unwrap_err(),
        NUR_PUNKTSPIEL
    );
    let mut badhub = bestand();
    badhub.quelle = QuelleArt::Badhub;
    assert!(vorschau(&badhub, Vorlage::GrossesTurnier).is_ok());
    assert!(vorschau(&badhub, Vorlage::Punktspiel).is_err());
    let ps = punktspiel(bestand());
    for v in [
        Vorlage::ZaehlTablets,
        Vorlage::ZaehlTabletsAnsage,
        Vorlage::GrossesTurnier,
    ] {
        assert_eq!(anwenden(&ps, v).unwrap_err(), NICHT_BEI_PUNKTSPIEL);
    }
    assert!(anwenden(&ps, Vorlage::Punktspiel).is_ok());
}

#[test]
fn am_ansage_pc_gibt_es_keine_vorlagen() {
    let mut c = bestand();
    c.slave_mode = true;
    for v in ALLE {
        assert_eq!(
            anwenden(&quelle_fuer(v, c.clone()), v).unwrap_err(),
            AM_ANSAGE_PC
        );
    }
}

#[test]
fn ausschalten_der_feldvergabe_hebt_die_pause_auf_und_sagt_es() {
    let mut alt = bestand();
    alt.auto_assign.enabled = true;
    alt.auto_assign_paused = true;
    alt.auto_assign_paused_tournament = "t".into();
    let (neu, vs) = anwenden(&alt, Vorlage::ZaehlTablets).unwrap();
    assert!(!neu.auto_assign_paused);
    assert!(neu.auto_assign_paused_tournament.is_empty());
    assert!(vs.hinweise.iter().any(|h| h.text.contains("pausiert")));
}

#[test]
fn hinweise_meetingpoint_ohne_schiedsrichter_oder_ansage() {
    // Großes Turnier schaltet SR und Ansagen ein → keine Hinweise.
    let mut alt = bestand();
    alt.meetingpoint.require_umpire = true;
    let (_, vs) = anwenden(&alt, Vorlage::GrossesTurnier).unwrap();
    assert!(vs.hinweise.is_empty(), "{:?}", vs.hinweise);
    // Die Zähl-Tablet-Vorlage schaltet den Meetingpoint aus → auch keine.
    let (_, vs) = anwenden(&alt, Vorlage::ZaehlTablets).unwrap();
    assert!(vs.hinweise.is_empty());
}

#[test]
fn meetingpoint_zeile_ist_als_neustart_markiert() {
    let (_, vs) = anwenden(&bestand(), Vorlage::GrossesTurnier).unwrap();
    let z = vs
        .zeilen
        .iter()
        .find(|z| z.funktion == Funktion::Meetingpoint)
        .unwrap();
    assert!(z.nach_neustart && !z.alt && z.neu);
    assert!(vs.braucht_neustart);
    assert!(vs.zeilen.iter().filter(|z| z.nach_neustart).count() == 1);
}

#[test]
fn check_in_wird_auch_ohne_guid_ausgeschaltet() {
    let mut alt = bestand();
    alt.tournament_uuid.clear();
    alt.checkin.tournament_uuid.clear();
    let (neu, _) = anwenden(&alt, Vorlage::ZaehlTablets).unwrap();
    assert!(!neu.checkin.enabled);
}

#[test]
fn vorschau_ist_als_json_lesbar() {
    let vs = vorschau(&bestand(), Vorlage::ZaehlTabletsAnsage).unwrap();
    let j = serde_json::to_value(&vs).unwrap();
    assert_eq!(j["vorlage"], "zaehl_tablets_ansage");
    assert_eq!(j["zeilen"][0]["funktion"], "turnierleitung");
    assert_eq!(j["name"], "Zähl-Tablets und Ansage");
}
