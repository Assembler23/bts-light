//! Monitore der fernen Halle am Slave-PC zuordnen
//! ([ADR 0112](../../../docs/adr/0112-monitore-am-slave-pc-zuordnen.md)).
//!
//! Zwei Hälften: Der **Turnier-PC** prüft einen Auftrag und schreibt ihn mit
//! demselben Code wie seine eigene Oberfläche ([`ausfuehren`]). Der
//! **Slave-PC** schickt ihn über den Relay und bekommt das Urteil zurück
//! ([`senden`]) — er hält selbst keinen Stand.

use relay_proto::{
    MonitorAuftrag, MonitorAuftragBody, MonitorDeviceInfo, MonitorTarget, MpCheckinResponse,
};

use super::monitor;
use super::server::ServerCtx;
use crate::btp::model::BtpSnapshot;

/// Obergrenze der Felder einer Kombi-Anzeige (wie in der Oberfläche).
const MAX_KOMBI: usize = 3;

/// So viele Geräte dürfen Zuweisung bzw. Befehl tragen, bevor ein Auftrag der
/// fernen Halle kein **neues** mehr anlegt. Unter dem Deckel des Relays (256):
/// Darüber lehnte er die ganze Monitor-Steuerung ab, und jede
/// Cloud-Anzeige des Turniers stünde still. Geräte melden sich ohne
/// Anmeldung — erfundene Kennungen könnten die Liste sonst füllen.
const MAX_GERAETE: usize = 200;

/// Kennung, wie Monitore sie selbst erzeugen (UUID, `pi-…`).
fn kennung_gueltig(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Ist für dieses Gerät Platz? Bekannte Geräte lassen sich immer ändern.
fn platz<T>(liste: &std::collections::HashMap<String, T>, id: &str) -> Result<(), String> {
    if liste.contains_key(id) || liste.len() < MAX_GERAETE {
        Ok(())
    } else {
        Err("Zu viele Monitore gespeichert – bitte am Turnier-PC alte entfernen.".to_string())
    }
}

/// Darf die ferne Halle dieses Ziel setzen?
///
/// Eine **Positivliste**: nur Anzeigen, die der Relay ausliefert und die zu
/// einer Halle gehören. Siegerehrung, Einzelbild und Spielfolge zeigte das
/// Gerät in der Cloud gar nicht.
fn ziel_pruefen(ziel: &MonitorTarget, halle: &str, snap: &BtpSnapshot) -> Result<(), String> {
    let feld = |id: i64| -> Result<(), String> {
        if !snap.court_infos.iter().any(|c| c.id == id) {
            return Err("Dieses Feld gibt es im Turnier nicht.".to_string());
        }
        let ort = snap.court_location_name(id);
        // Ein-Hallen-Turnier: kein Ort, nichts zu trennen.
        if ort.is_empty() || relay_proto::halle_passt(&ort, halle) && !halle.trim().is_empty() {
            Ok(())
        } else {
            Err("Dieses Feld gehört zu einer anderen Halle.".to_string())
        }
    };
    match ziel {
        MonitorTarget::Court { court_id, .. } | MonitorTarget::CourtTafel { court_id } => {
            feld(*court_id)
        }
        MonitorTarget::CourtCombo { court_ids } => {
            if court_ids.is_empty() || court_ids.len() > MAX_KOMBI {
                return Err(format!("Eine Kombi zeigt 1 bis {MAX_KOMBI} Felder."));
            }
            court_ids.iter().try_for_each(|id| feld(*id))
        }
        MonitorTarget::InfoOverview { hall: Some(h) }
            if !snap.locations.iter().any(|l| l.name == *h) =>
        {
            Err("Diese Halle gibt es im Turnier nicht.".to_string())
        }
        MonitorTarget::InfoOverview { .. }
        | MonitorTarget::InfoPreparation
        | MonitorTarget::AdRotation => Ok(()),
        _ => Err("Diese Anzeige lässt sich nur am Turnier-PC zuweisen.".to_string()),
    }
}

/// Turnier-PC: Auftrag der fernen Halle prüfen und ausführen.
pub fn ausfuehren(ctx: &ServerCtx, body: MonitorAuftragBody) -> Result<(), String> {
    let id = body.device;
    if !kennung_gueltig(&id) {
        return Err("Ungültige Geräte-ID.".to_string());
    }
    // Der Relay prüft das schon; hier noch einmal, weil hier geschrieben wird
    // (R5-Analogie). Ein Gerät im eigenen Hallennetz gehört der Oberfläche
    // dieses PCs — auch wenn die Liste des Relays es als zugewiesen kennt.
    let gemeldet = ctx
        .tablet
        .relay_monitor_devices()
        .iter()
        .any(|d| d.id == id && d.online);
    if !gemeldet {
        return Err("Dieser Monitor meldet sich noch nicht – kurz warten.".to_string());
    }
    if ctx.tablet.is_monitor_online(&id, monitor::now_ms()) {
        return Err("Dieser Monitor hängt im Netz des Turnier-PCs.".to_string());
    }
    match body.auftrag {
        MonitorAuftrag::Befehl { kind } => {
            platz(&ctx.tablet.monitor_commands(), &id)?;
            ctx.tablet.set_monitor_command(&id, kind);
            Ok(())
        }
        MonitorAuftrag::Zuweisen {
            target,
            combo_vertical,
        } => {
            if let Some(ziel) = &target {
                let snap = ctx
                    .tablet
                    .snapshot_clone()
                    .ok_or("Der Turnier-PC hat noch kein Turnier geladen.")?;
                ziel_pruefen(ziel, &body.halle, &snap)?;
                platz(&monitor::read_assignments(&ctx.assignments_path), &id)?;
            }
            // Eine Ausrichtung ohne Kombi wüchse unbemerkt in ihrer Datei.
            let combo_vertical =
                combo_vertical.filter(|_| matches!(target, Some(MonitorTarget::CourtCombo { .. })));
            monitor::zuweisung_setzen(&ctx.assignments_path, &id, target, combo_vertical).map_err(
                |e| {
                    tracing::warn!("Monitor-Zuweisung der fernen Halle nicht gespeichert: {e}");
                    "Der Turnier-PC konnte die Zuweisung nicht speichern.".to_string()
                },
            )?;
            tracing::info!(
                "Ferne Halle hat Monitor {} zugewiesen",
                relay_proto::device_code(&id)
            );
            Ok(())
        }
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())
}

fn basis(namespace: &str) -> String {
    format!("{}/{namespace}", crate::badhub_host::relay_https())
}

/// Slave-PC: Geräteliste des Relays.
pub async fn geraete_holen(namespace: &str) -> Result<Vec<MonitorDeviceInfo>, String> {
    let antwort = client()?
        .get(format!("{}/monitor-devices", basis(namespace)))
        .send()
        .await
        .map_err(|_| "badhub.de ist gerade nicht erreichbar.".to_string())?;
    antwort
        .json()
        .await
        .map_err(|_| "Die Geräteliste kam nicht lesbar an.".to_string())
}

/// Macht aus der Antwort des Relays das, was am Slave-PC steht.
fn urteil(status: u16, rumpf: &str) -> Result<(), String> {
    match serde_json::from_str::<MpCheckinResponse>(rumpf) {
        Ok(r) if r.ok => Ok(()),
        Ok(r) => Err(r
            .error
            .unwrap_or_else(|| "Der Turnier-PC hat abgelehnt.".to_string())),
        // Ein Relay ohne diese Route antwortet 404/405 ohne unseren Rumpf.
        Err(_) if status == 404 || status == 405 => {
            Err("badhub.de unterstützt das noch nicht – bitte am Turnier-PC zuordnen.".to_string())
        }
        Err(_) => {
            Err("Die Änderung ist nicht angekommen – bitte noch einmal versuchen.".to_string())
        }
    }
}

/// Slave-PC: Auftrag senden und auf das Urteil des Turnier-PCs warten.
pub async fn senden(namespace: &str, body: &MonitorAuftragBody) -> Result<(), String> {
    let antwort = client()?
        .post(format!("{}/monitor/auftrag", basis(namespace)))
        .json(body)
        .send()
        .await
        .map_err(|_| "badhub.de ist gerade nicht erreichbar.".to_string())?;
    let status = antwort.status().as_u16();
    urteil(status, &antwort.text().await.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::btp::model::{BtpCourt, BtpLocation};
    use crate::tablet::state::TabletState;
    use relay_proto::MonitorCommandKind;
    use std::sync::{Arc, Mutex};

    fn ctx(dir: &std::path::Path) -> ServerCtx {
        let tablet = Arc::new(TabletState::default());
        let feld = |id: i64, ort: i64| BtpCourt {
            id,
            name: id.to_string(),
            location_id: Some(ort),
            sort_order: id,
        };
        let ort = |id: i64, name: &str| BtpLocation {
            id,
            name: name.into(),
        };
        tablet.set_snapshot(BtpSnapshot {
            tournament_name: String::new(),
            rest_minutes: None,
            matches: vec![],
            courts: vec![],
            events: vec![],
            entries: vec![],
            officials: vec![],
            court_infos: vec![feld(1, 1), feld(15, 2), feld(18, 2)],
            locations: vec![ort(1, "Haupthalle"), ort(2, "Halle 2")],
        });
        let geraet = |id: &str, online: bool| MonitorDeviceInfo {
            id: id.into(),
            code: String::new(),
            court_id: None,
            court: None,
            target: None,
            online,
            hall: None,
            combo_vertical: None,
        };
        tablet.set_relay_monitor_devices(vec![geraet("pi-fern", true), geraet("pi-aus", false)]);
        ServerCtx::new(
            tablet,
            Default::default(),
            reqwest::Client::new(),
            dir.into(),
            dir.join("config.json"),
            dir.join(monitor::MONITOR_ASSIGN_FILE),
            dir.into(),
            Arc::new(Mutex::new(Default::default())),
        )
    }

    fn zuweisen(
        ctx: &ServerCtx,
        device: &str,
        halle: &str,
        t: Option<MonitorTarget>,
        v: Option<bool>,
    ) -> Result<(), String> {
        ausfuehren(
            ctx,
            MonitorAuftragBody {
                device: device.into(),
                halle: halle.into(),
                auftrag: MonitorAuftrag::Zuweisen {
                    target: t,
                    combo_vertical: v,
                },
            },
        )
    }

    fn kombi(ids: &[i64]) -> Option<MonitorTarget> {
        Some(MonitorTarget::CourtCombo {
            court_ids: ids.to_vec(),
        })
    }

    #[test]
    fn zuweisung_landet_in_denselben_dateien_wie_am_turnier_pc() {
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(dir.path());
        zuweisen(&c, "pi-fern", "Halle 2", kombi(&[18, 15]), Some(true)).unwrap();
        assert_eq!(
            monitor::read_assignments(&c.assignments_path).get("pi-fern"),
            kombi(&[18, 15]).as_ref(),
            "Reihenfolge bleibt: 18 links, 15 rechts"
        );
        assert!(c.combo_dirs().vertikal_fuer("pi-fern"));
        zuweisen(&c, "pi-fern", "halle 2 ", None, None).unwrap();
        assert!(monitor::read_assignments(&c.assignments_path).is_empty());
        assert!(
            c.combo_dirs().vertikal_fuer("pi-fern"),
            "None = unverändert"
        );
    }

    #[test]
    fn fremde_felder_geraete_und_anzeigen_werden_abgelehnt() {
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(dir.path());
        let nein = |d: &str, h: &str, t: Option<MonitorTarget>| {
            zuweisen(&c, d, h, t, Some(true)).unwrap_err()
        };
        assert!(nein("pi-fern", "Halle 2", Some(MonitorTarget::court(1))).contains("anderen Halle"));
        assert!(nein("pi-fern", "Halle 2", kombi(&[15, 1])).contains("anderen Halle"));
        // Ohne gewählte Halle darf ein Slave bei zwei Hallen nichts belegen.
        assert!(nein("pi-fern", "", Some(MonitorTarget::court(15))).contains("anderen Halle"));
        assert!(nein("pi-fern", "Halle 2", Some(MonitorTarget::court(99))).contains("gibt es"));
        assert!(nein("pi-fern", "Halle 2", kombi(&[])).contains("Kombi"));
        assert!(nein(
            "pi-fern",
            "Halle 2",
            Some(MonitorTarget::InfoWinners { rank: None })
        )
        .contains("Turnier-PC"));
        assert!(nein("pi-aus", "Halle 2", None).contains("meldet sich"));
        assert!(nein("pi-fremd", "Halle 2", None).contains("meldet sich"));
        // Gerät im Hallennetz des Turnier-PCs.
        c.tablet.record_monitor_poll("pi-fern");
        assert!(nein("pi-fern", "Halle 2", None).contains("Netz des Turnier-PCs"));
        assert!(monitor::read_assignments(&c.assignments_path).is_empty());
        assert!(
            !c.combo_dirs().vertikal_fuer("pi-fern"),
            "abgelehnt schreibt nichts"
        );
    }

    #[test]
    fn befehl_wird_zum_abholen_abgelegt() {
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(dir.path());
        ausfuehren(
            &c,
            MonitorAuftragBody {
                device: "pi-fern".into(),
                halle: "Halle 2".into(),
                auftrag: MonitorAuftrag::Befehl {
                    kind: MonitorCommandKind::Identify,
                },
            },
        )
        .unwrap();
        assert_eq!(
            c.tablet.monitor_commands()["pi-fern"].kind,
            MonitorCommandKind::Identify
        );
    }

    #[test]
    fn erfundene_geraete_fuellen_die_listen_nicht() {
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(dir.path());
        let mut voll: std::collections::HashMap<String, MonitorTarget> = (0..MAX_GERAETE)
            .map(|i| (format!("geist-{i}"), MonitorTarget::court(15)))
            .collect();
        monitor::write_assignments(&c.assignments_path, &voll).unwrap();
        let feld = || Some(MonitorTarget::court(18));
        assert!(zuweisen(&c, "pi-fern", "Halle 2", feld(), None)
            .unwrap_err()
            .contains("Zu viele"));
        assert_eq!(monitor::read_assignments(&c.assignments_path), voll);
        // Aufheben und das Ändern eines bekannten Geräts gehen weiter.
        zuweisen(&c, "pi-fern", "Halle 2", None, Some(true)).unwrap();
        assert!(!c.combo_dirs().vertikal_fuer("pi-fern"), "keine Kombi");
        voll.remove("geist-0");
        voll.insert("pi-fern".into(), MonitorTarget::court(15));
        monitor::write_assignments(&c.assignments_path, &voll).unwrap();
        zuweisen(&c, "pi-fern", "Halle 2", feld(), None).unwrap();

        for i in 0..MAX_GERAETE {
            c.tablet
                .set_monitor_command(&format!("geist-{i}"), MonitorCommandKind::Reload);
        }
        let befehl = |device: &str| {
            ausfuehren(
                &c,
                MonitorAuftragBody {
                    device: device.into(),
                    halle: "Halle 2".into(),
                    auftrag: MonitorAuftrag::Befehl {
                        kind: MonitorCommandKind::Identify,
                    },
                },
            )
        };
        assert!(befehl("pi-fern").unwrap_err().contains("Zu viele"));
        assert!(befehl("../x").unwrap_err().contains("Ungültige"));
    }

    #[test]
    fn urteil_erklaert_alte_gegenstellen() {
        assert!(urteil(200, r#"{"ok":true}"#).is_ok());
        assert_eq!(
            urteil(409, r#"{"ok":false,"error":"andere Halle"}"#),
            Err("andere Halle".into())
        );
        assert!(urteil(404, "").unwrap_err().contains("noch nicht"));
        assert!(urteil(502, "<html>").unwrap_err().contains("noch einmal"));
    }
}
