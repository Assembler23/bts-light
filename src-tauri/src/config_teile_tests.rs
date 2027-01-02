//! Tests für das Teil-Schreiben (ADR 0111).

use super::*;
use crate::config::AppConfig;
use serde_json::json;

/// Ein Stand mit möglichst vielen Abweichungen vom Rust-Standard: Was ein
/// Teil nicht nennt, muss genau so bleiben.
fn bestand() -> AppConfig {
    let mut c = AppConfig::default();
    c.badhub.password = "geheim".into();
    c.tournament_uuid = "A1B2C3D4-0000-4000-8000-000000000001".into();
    c.checkin.tournament_uuid = c.tournament_uuid.clone();
    c.court_monitor.push_fallback_slow = true;
    c.court_monitor.combo_vertical = true;
    c.court_monitor.layout = "alt".into();
    c.scorekeeper.break_seconds = 123;
    c.tl_web.enabled = true;
    c.auto_assign.enabled = true;
    c.auto_assign_paused = true;
    c.auto_assign_paused_tournament = "t1".into();
    c.locked_courts = vec![3];
    c.announce.enabled = true;
    c.meetingpoint.announce_text_de = "Bitte".into();
    c.print.printer_name = "Halle".into();
    c
}

fn teil(v: serde_json::Value) -> ConfigTeil {
    serde_json::from_value(v).expect("Teil lesbar")
}

/// Wandelt in JSON und entfernt die genannten Pfade — was danach noch
/// abweicht, hat der Teil unerlaubt verändert.
fn ohne(cfg: &AppConfig, pfade: &[&str]) -> serde_json::Value {
    let mut v = serde_json::to_value(cfg).unwrap();
    for p in pfade {
        let teile: Vec<&str> = p.split('.').collect();
        let mut ziel = &mut v;
        for t in &teile[..teile.len() - 1] {
            ziel = ziel.get_mut(*t).expect("Pfad vorhanden");
        }
        ziel.as_object_mut()
            .unwrap()
            .remove(*teile.last().unwrap())
            .expect("Feld vorhanden");
    }
    v
}

fn nur_geaendert(alt: &AppConfig, neu: &AppConfig, pfade: &[&str]) {
    assert_eq!(
        ohne(alt, pfade),
        ohne(neu, pfade),
        "nur {pfade:?} darf sich ändern"
    );
}

#[test]
fn schalter_setzt_nur_die_eine_funktion() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "monitore", "an": true}),
        )],
    )
    .unwrap();
    assert!(neu.court_monitor.enabled);
    nur_geaendert(&alt, &neu, &["court_monitor.enabled"]);
}

#[test]
fn feldvergabe_aus_hebt_die_pause_der_turnierleitung_auf() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "feldvergabe", "an": false}),
        )],
    )
    .unwrap();
    assert!(!neu.auto_assign.enabled);
    assert!(!neu.auto_assign_paused);
    assert!(neu.auto_assign_paused_tournament.is_empty());
}

#[test]
fn feldvergabe_an_laesst_die_pause_stehen() {
    let mut alt = bestand();
    alt.auto_assign.enabled = false;
    let neu = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "feldvergabe", "an": true}),
        )],
    )
    .unwrap();
    assert!(neu.auto_assign_paused);
}

#[test]
fn turnierleitung_aus_behaelt_die_gekoppelten_geraete() {
    // Anders als das Speichern der ganzen Seite: Eine Vorlage oder der
    // Einschalter soll keine Zugänge vernichten.
    let mut alt = bestand();
    alt.tl_web.devices.push(crate::config::TlDevice {
        id: "g1".into(),
        label: "Tisch".into(),
        token: "t".into(),
        ..Default::default()
    });
    let neu = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "turnierleitung", "an": false}),
        )],
    )
    .unwrap();
    assert!(!neu.tl_web.enabled);
    assert_eq!(neu.tl_web.devices.len(), 1);
}

#[test]
fn check_in_ohne_kennung_wird_abgelehnt() {
    let mut alt = bestand();
    alt.tournament_uuid.clear();
    alt.checkin.tournament_uuid.clear();
    let fehler = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "check_in", "an": true}),
        )],
    )
    .unwrap_err();
    assert_eq!(fehler, CHECKIN_OHNE_GUID);
}

#[test]
fn check_in_mit_kennung_geht_an() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "check_in", "an": true}),
        )],
    )
    .unwrap();
    assert!(neu.checkin.enabled);
}

#[test]
fn ein_fehler_laesst_keinen_halben_stand_zurueck() {
    let mut alt = bestand();
    alt.tournament_uuid.clear();
    alt.checkin.tournament_uuid.clear();
    let ergebnis = teile_anwenden(
        &alt,
        vec![
            teil(json!({"abschnitt": "schalter", "funktion": "monitore", "an": true})),
            teil(json!({"abschnitt": "schalter", "funktion": "check_in", "an": true})),
        ],
    );
    assert!(ergebnis.is_err());
    assert!(!alt.court_monitor.enabled, "Bestand unverändert");
}

#[test]
fn monitor_laesst_felder_ohne_bedienelement_stehen() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(json!({
            "abschnitt": "monitor",
            "ad_interval_s": 20,
            "show_discipline": false,
            "show_round": true,
            "show_match_number": true,
            "show_timer": false,
            "show_match_clock": true,
            "show_ads": false,
            "name_davor": "ohne",
            "name_darunter": "verein",
            "stream_nations": true,
            "stream_clubs": false
        }))],
    )
    .unwrap();
    assert!(neu.court_monitor.push_fallback_slow);
    assert!(neu.court_monitor.combo_vertical);
    assert_eq!(neu.court_monitor.layout, "alt");
    assert_eq!(neu.court_monitor.ad_interval_s, 20);
    assert!(!neu.court_monitor.enabled, "Schalter reist getrennt");
}

#[test]
fn aufruf_timer_hebt_den_dritten_aufruf_ueber_den_zweiten() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(json!({
            "abschnitt": "aufruf_timer",
            "second_call_minutes": 5.0,
            "third_call_minutes": 3.0,
            "not_started_minutes": -1.0
        }))],
    )
    .unwrap();
    assert_eq!(neu.call_timer.second_call_minutes, 5.0);
    assert_eq!(neu.call_timer.third_call_minutes, 6.0);
    assert_eq!(neu.call_timer.not_started_minutes, 5.0);
    nur_geaendert(
        &alt,
        &neu,
        &[
            "call_timer.second_call_minutes",
            "call_timer.third_call_minutes",
            "call_timer.not_started_minutes",
        ],
    );
}

#[test]
fn feldvergabe_werte_ohne_schalter() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(json!({
            "abschnitt": "feldvergabe",
            "wait_minutes": -3.0,
            "pause_minutes": 10.0,
            "active_hall": "  Halle 2 "
        }))],
    )
    .unwrap();
    assert_eq!(neu.auto_assign.wait_minutes, 1.0);
    assert_eq!(neu.auto_assign.pause_minutes, 10.0);
    assert_eq!(neu.auto_assign.active_hall, "Halle 2");
    assert!(neu.auto_assign.enabled);
    assert!(neu.auto_assign_paused, "Pause bleibt");
}

#[test]
fn disziplinen_nur_vollstaendige_zeilen() {
    let alt = bestand();
    let neu = teile_anwenden(
        &alt,
        vec![teil(json!({
            "abschnitt": "disziplinen_halle",
            "regeln": [
                {"discipline": "mens_singles", "draw_name": "", "hall": "A"},
                {"discipline": "", "draw_name": "", "hall": "B"},
                {"discipline": "mens_doubles", "draw_name": "", "hall": "  "}
            ]
        }))],
    )
    .unwrap();
    assert_eq!(neu.discipline_hall_rules.len(), 1);
    assert_eq!(neu.discipline_hall_rules[0].hall, "A");
}

#[test]
fn disziplinen_speichern_den_aufruf_ersatz_mit() {
    let alt = bestand();
    assert!(!alt.auto_assign.rule_hall_replaces_call);
    let neu = teile_anwenden(
        &alt,
        vec![teil(json!({
            "abschnitt": "disziplinen_halle",
            "regeln": [{"discipline": "mens_singles", "draw_name": "", "hall": "A"}],
            "ersetzt_aufruf": true
        }))],
    )
    .unwrap();
    assert!(neu.auto_assign.rule_hall_replaces_call);
    // Die übrigen Werte der Feldvergabe bleiben stehen.
    assert_eq!(neu.auto_assign.active_hall, alt.auto_assign.active_hall);
    assert_eq!(neu.auto_assign.enabled, alt.auto_assign.enabled);
    // Ohne das Feld (älteres Frontend) gilt „aus".
    let wieder = teile_anwenden(
        &neu,
        vec![teil(
            json!({"abschnitt": "disziplinen_halle", "regeln": []}),
        )],
    )
    .unwrap();
    assert!(!wieder.auto_assign.rule_hall_replaces_call);
}

#[test]
fn meetingpoint_laesst_schalter_und_rest_stehen() {
    let mut alt = bestand();
    alt.meetingpoint.enabled = true;
    let neu = teile_anwenden(
        &alt,
        vec![teil(json!({
            "abschnitt": "meetingpoint",
            "require_umpire": true,
            "strict_auto_assign": false,
            "auto_call": {
                "mode": "aus",
                "fixed_per_hall": 2,
                "horizon_minutes": 10,
                "buffer": 1,
                "cap_per_hall": 0,
                "only_scheduled": true
            },
            "missing_warn_enabled": true,
            "missing_warn_minutes": 0,
            "missing_announce_enabled": false,
            "missing_announce_minutes": 7,
            "field_check_enabled": true,
            "announce_text_de": " Hallo ",
            "announce_text_en": ""
        }))],
    )
    .unwrap();
    assert!(neu.meetingpoint.enabled);
    assert!(neu.meetingpoint.require_umpire);
    assert_eq!(neu.meetingpoint.auto_call.cap_per_hall, 1);
    assert_eq!(neu.meetingpoint.missing_warn_minutes, 1);
    assert_eq!(neu.meetingpoint.announce_text_de, "Hallo");
}

#[test]
fn zettel_laesst_autodruck_stehen() {
    let mut alt = bestand();
    alt.print.auto_enabled = true;
    let neu = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "zettel", "printer_name": " Büro ", "trigger": "aufruf"}),
        )],
    )
    .unwrap();
    assert!(neu.print.auto_enabled);
    assert_eq!(neu.print.printer_name, "Büro");
}

#[test]
fn pin_wird_normalisiert() {
    assert_eq!(pin_normalisieren(""), "0000");
    assert_eq!(pin_normalisieren("12a34"), "1234");
    assert_eq!(pin_normalisieren("1234567890"), "12345678");
}

#[test]
fn kleine_teile_aendern_nur_ihr_feld() {
    let alt = bestand();
    for (json, pfade) in [
        (
            json!({"abschnitt": "vereine", "show_club_names": true, "show_club_logos": true}),
            vec!["display.show_club_names", "display.show_club_logos"],
        ),
        (
            json!({"abschnitt": "richtzeit", "injury_guide_seconds": 120}),
            vec!["injury_guide_seconds"],
        ),
        (
            json!({"abschnitt": "tablet_pin", "pin": "4711"}),
            vec!["tablet_settings_pin"],
        ),
        (
            json!({"abschnitt": "check_in", "missing_names_max": 3}),
            vec!["checkin.missing_names_max"],
        ),
        (
            json!({"abschnitt": "prognose", "default_duration_mins": 30.0}),
            vec!["prediction.default_duration_mins"],
        ),
        (
            json!({"abschnitt": "schiedsrichter", "rotation_sr": false, "rotation_ar": true, "rotation_mode": "getrennt"}),
            vec![
                "officials.rotation_sr",
                "officials.rotation_ar",
                "officials.rotation_mode",
            ],
        ),
    ] {
        let neu = teile_anwenden(&alt, vec![teil(json)]).unwrap();
        nur_geaendert(&alt, &neu, &pfade);
    }
}

#[test]
fn unbekanntes_feld_wird_abgelehnt() {
    let r: Result<ConfigTeil, _> = serde_json::from_value(
        json!({"abschnitt": "vereine", "show_club_names": true, "show_club_logos": true, "install_id": "x"}),
    );
    assert!(r.is_err());
}

fn global_json(alt: &AppConfig) -> serde_json::Value {
    json!({
        "abschnitt": "global",
        "quelle": alt.quelle,
        "badhub_notfall_ordner": "",
        "btp": alt.btp,
        "badhub": alt.badhub,
        "upload_logs": false,
        "tournament_uuid": "B1B2C3D4-0000-4000-8000-000000000002",
        "connection_mode": "lan+cloud",
        "slave_mode": false,
        "btp_nur_lesen": false,
        "master_namespace": "",
        "slave_mux_enabled": false,
        "tp_upload": alt.tp_upload,
        "tournament_logo": alt.tournament_logo
    })
}

#[test]
fn global_spiegelt_die_turnier_kennung_und_laesst_funktionen_stehen() {
    let alt = bestand();
    let neu = teile_anwenden(&alt, vec![teil(global_json(&alt))]).unwrap();
    assert_eq!(neu.tournament_uuid, neu.checkin.tournament_uuid);
    assert!(neu.connection_mode.lan_enabled() && neu.connection_mode.cloud_enabled());
    assert!(!neu.slave_mux.enabled, "Schalter aus den Einstellungen");
    assert!(
        neu.slave_mux.vorgabe_uebernommen,
        "die Wahl überlebt den nächsten Start"
    );
    assert_eq!(neu.badhub_turnier, alt.badhub_turnier);
    assert_eq!(neu.install_id, alt.install_id);
    assert!(neu.auto_assign_paused, "Pause unberührt");
    assert!(neu.announce.enabled && neu.tl_web.enabled);
}

#[test]
fn global_haelt_den_stand_der_tp_automatik() {
    let mut alt = bestand();
    alt.tp_upload.stand = 4;
    alt.tp_upload.path = "C:\\neu.tp".into();
    let mut formular = alt.clone();
    formular.tp_upload.stand = 3;
    formular.tp_upload.path = "C:\\alt.tp".into();
    let neu = teile_anwenden(&alt, vec![teil(global_json(&formular))]).unwrap();
    assert_eq!(neu.tp_upload.path, "C:\\neu.tp");
    assert_eq!(neu.tournament_uuid, alt.tournament_uuid);
}

#[test]
fn global_laesst_das_badhub_logo_stehen() {
    let mut alt = bestand();
    alt.tournament_logo.von_badhub = true;
    alt.tournament_logo.data = "QUJD".into();
    let mut formular = alt.clone();
    formular.tournament_logo.data = String::new();
    formular.tournament_logo.background_color = "#123456".into();
    let neu = teile_anwenden(&alt, vec![teil(global_json(&formular))]).unwrap();
    assert_eq!(neu.tournament_logo.data, "QUJD");
    assert_eq!(neu.tournament_logo.background_color, "#123456");
}

#[test]
fn funktion_ist_an_spiegelt_setzen() {
    let mut cfg = bestand();
    for f in [
        Funktion::Ansagen,
        Funktion::Monitore,
        Funktion::Schiedsrichter,
        Funktion::Meetingpoint,
        Funktion::Feldvergabe,
        Funktion::AufrufTimer,
        Funktion::Autodruck,
        Funktion::CheckIn,
        Funktion::Turnierleitung,
        Funktion::Zaehltafel,
        Funktion::Prognose,
        Funktion::Ballzaehler,
    ] {
        for an in [true, false] {
            f.setzen(&mut cfg, an).unwrap();
            assert_eq!(f.ist_an(&cfg), an, "{f:?}");
        }
    }
}

#[test]
fn betrieb_uebernehmen_holt_genau_den_betriebsteil() {
    let kopie = bestand();
    let mut geteilt = kopie.clone();
    // Betriebsteil: kommt an.
    geteilt.auto_assign.enabled = false;
    geteilt.print.auto_enabled = true;
    geteilt.scorekeeper.enabled = true;
    geteilt.prediction.enabled = false;
    geteilt.checkin.enabled = true;
    geteilt.checkin.missing_names_max = 2;
    geteilt
        .discipline_hall_rules
        .push(crate::config::DisciplineHallRule {
            event_name: String::new(),
            discipline: "mens_singles".into(),
            draw_name: String::new(),
            hall: "A".into(),
        });
    geteilt.call_timer.enabled = true;
    geteilt.tl_web.enabled = false;
    // Kein Betriebsteil: bleibt wie in der Kopie.
    geteilt.connection_mode = crate::config::ConnectionMode::Cloud;
    geteilt.badhub.password = "anders".into();
    geteilt.tournament_uuid = "c1c2c3c4-0000-4000-8000-000000000003".into();
    geteilt.checkin.tournament_uuid = geteilt.tournament_uuid.clone();
    geteilt.meetingpoint.enabled = true;
    geteilt.hall_prefill.enabled = true;
    geteilt.announce.enabled = false;

    let mut sync = kopie.clone();
    sync.betrieb_uebernehmen(&geteilt);

    assert!(!sync.auto_assign.enabled);
    assert!(sync.print.auto_enabled);
    assert!(sync.scorekeeper.enabled);
    assert!(!sync.prediction.enabled);
    assert!(sync.checkin.enabled);
    assert_eq!(sync.checkin.missing_names_max, 2);
    assert_eq!(sync.discipline_hall_rules.len(), 1);
    assert!(sync.call_timer.enabled);
    assert!(!sync.tl_web.enabled);

    assert_eq!(sync.connection_mode, kopie.connection_mode);
    assert_eq!(sync.badhub.password, kopie.badhub.password);
    assert_eq!(sync.tournament_uuid, kopie.tournament_uuid);
    assert_eq!(sync.checkin.tournament_uuid, kopie.checkin.tournament_uuid);
    assert_eq!(sync.meetingpoint.enabled, kopie.meetingpoint.enabled);
    assert_eq!(sync.hall_prefill.enabled, kopie.hall_prefill.enabled);
    assert_eq!(sync.announce.enabled, kopie.announce.enabled);
}

#[test]
fn check_in_bei_punktspiel_nennt_den_richtigen_grund() {
    let mut alt = bestand();
    alt.quelle = crate::config::QuelleArt::Punktspiel;
    let fehler = teile_anwenden(
        &alt,
        vec![teil(
            json!({"abschnitt": "schalter", "funktion": "check_in", "an": true}),
        )],
    )
    .unwrap_err();
    assert_eq!(fehler, CHECKIN_BEI_PUNKTSPIEL);
}

#[test]
fn global_lehnt_unbekannte_felder_ab() {
    let alt = bestand();
    let mut v = global_json(&alt);
    v["install_id"] = json!("fremd");
    assert!(serde_json::from_value::<ConfigTeil>(v).is_err());
}
