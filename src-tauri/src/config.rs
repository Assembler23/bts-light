//! Verbindungs-Konfiguration der App: BTP-Quelle und Badhub-Ziel.

use serde::{Deserialize, Serialize};

/// Verbindungsdaten für das lokale BTP (TP-Network).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BtpConfig {
    pub host: String,
    pub port: u16,
    /// TP-Network-Passwort, falls in BTP gesetzt.
    pub password: Option<String>,
}

impl Default for BtpConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 9901,
            password: None,
        }
    }
}

/// Verbindungsdaten für den Badhub-Liveticker-Endpunkt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BadhubConfig {
    /// Push-Endpunkt (`live_update.php`).
    pub url: String,
    /// Bearer-Token aus dem Badhub-Liveticker-Admin.
    pub password: String,
    /// Öffentliche Live-Seite, z. B. `https://badhub.de/live?t=bvbb`.
    /// Leer, wenn nicht hinterlegt. `#[serde(default)]` hält ältere
    /// Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub live_url: String,
}

impl Default for BadhubConfig {
    fn default() -> Self {
        Self {
            url: "https://badhub.de/api/live_update.php".to_string(),
            password: String::new(),
            live_url: String::new(),
        }
    }
}

/// Verbindungsart für die Schiedsrichter-Tablets.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionMode {
    /// Eingebetteter Server im Hallen-LAN (schnell, offline – braucht aber
    /// einen offenen eingehenden Port 8088).
    #[default]
    Lan,
    /// Über den Cloud-Relay auf badhub.de – funktioniert auch hinter
    /// gesperrten Firmen-Firewalls (nur ausgehende Verbindungen).
    Cloud,
    /// LAN **und** Cloud gleichzeitig – z. B. ein Zwei-Hallen-Turnier, bei
    /// dem die Haupthalle die Tablets per LAN anbindet und die zweite Halle
    /// über den Cloud-Relay. Beide Wege laufen für dieselbe Turnierinstanz.
    /// Eigener `rename`, damit die Wire-Form `"lan+cloud"` ist – `"lan"`
    /// und `"cloud"` bleiben unverändert.
    #[serde(rename = "lan+cloud")]
    LanAndCloud,
}

impl ConnectionMode {
    /// Ist der LAN-Pfad aktiv (eingebetteter Server + mDNS)?
    pub fn lan_enabled(self) -> bool {
        matches!(self, ConnectionMode::Lan | ConnectionMode::LanAndCloud)
    }

    /// Ist der Cloud-Pfad aktiv (Relay-Client)?
    pub fn cloud_enabled(self) -> bool {
        matches!(self, ConnectionMode::Cloud | ConnectionMode::LanAndCloud)
    }
}

/// Sprachmodus der gesprochenen Feld-Ansagen.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AnnounceLanguageMode {
    /// Immer Deutsch ansagen.
    De,
    /// Immer Englisch ansagen.
    En,
    /// Automatisch: Englisch, wenn mindestens die Hälfte der Spieler auf
    /// dem Feld international ist (Nationalität gesetzt und ≠ `GER`).
    #[default]
    Auto,
}

/// Einstellungen für die gesprochene Ansage neu aufs Feld gezogener Spiele.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AnnounceConfig {
    /// Sind Ansagen aktiv?
    pub enabled: bool,
    /// Sprachmodus (Deutsch / Englisch / Automatisch).
    pub language_mode: AnnounceLanguageMode,
    /// Bevorzugte deutsche Stimme (`voiceURI`); leer = Browser-Standard.
    pub voice_de: String,
    /// Bevorzugte englische Stimme (`voiceURI`); leer = Browser-Standard.
    pub voice_en: String,
    /// Sprech-Geschwindigkeit (sinnvoll 0,5–1,5).
    pub rate: f64,
    /// Gong vor der Ansage abspielen? Standard aus: Bisher wollte ihn kein
    /// Verein, also muss ihn niemand erst abschalten.
    pub gong: bool,
    /// Phonetische Aussprache-Korrekturen: Name oder Namensteil → gesprochene
    /// Schreibweise. Behebt z. B. asiatische Namen, die die deutsche/englische
    /// TTS-Stimme falsch ausspricht. Offline, kein externer Dienst.
    pub name_overrides: Vec<NameOverride>,
    /// Aussprache-Korrekturen (Basis-Wörterbuch + obige Nutzer-Einträge)
    /// überhaupt anwenden? Default an; aus = Namen werden 1:1 vorgelesen.
    pub name_overrides_enabled: bool,
    /// Mehr-Hallen-Turnier: Diese Instanz sagt NUR Spiele dieser Halle an
    /// (BTP-Location-Name). Leer = alle Hallen (Standard, Einzelhalle unberührt).
    /// So hört in einem 2-Hallen-Setup jede Halle nur ihre eigenen Ansagen.
    pub announce_hall: String,
    /// Gespeicherte Ansage-Blöcke für wiederkehrende Freitext-Ansagen
    /// (z. B. „Siegerehrung in 10 Minuten"). Werden auf der Ansagen-Seite
    /// per Knopfdruck abgespielt (wie Freitext, Halle wählbar).
    pub saved_announcements: Vec<String>,
    /// Opt-in: Eigene Aussprache-Korrekturen mit der Community-DB teilen
    /// (POST an badhub). Default aus. Das geteilte Wörterbuch wird unabhängig
    /// davon immer geladen.
    pub share_corrections: bool,
    /// Zähltafelbedienung mit ansagen? Default an.
    ///
    /// Löst die feste Regel aus ADR 0007 ab, die **nur** den beim Aufruf
    /// zugewiesenen Bediener ansagte und den älteren pro-Feld-Hinweis
    /// („Verlierer des zuletzt hier beendeten Spiels") bewusst verschwieg.
    /// Turniere, die nur mit dem pro-Feld-Hinweis arbeiten, hörten dadurch
    /// nie eine Bedienungs-Ansage, obwohl die Bedienung auf dem Bildschirm
    /// stand. Ist dieser Schalter an, wird angesagt, was am Feld steht —
    /// zugewiesen oder Hinweis; ist er aus, bleibt die Bedienung stumm.
    pub announce_scorekeeper: bool,
    /// Schiedsrichter und Aufschlagrichter mit ansagen? Default an.
    ///
    /// Betrifft die Feldansage (automatisch wie manuell, inkl. Nachruf).
    /// Der eigene Knopf „SR/AR ansagen" bleibt unberührt — wer ihn drückt,
    /// will genau diese Ansage.
    pub announce_umpire: bool,
    /// Halle im Vorbereitungs-Aufruf nennen („Bitte in Halle 2.") und im
    /// Meetingpoint-Nachruf („Bitte zum Meetingpoint in Halle 2.")? Default
    /// an. Aus, wenn die Disziplinen ohnehin auf die Hallen verteilt sind und
    /// jeder weiß, wohin. Gilt je PC wie die anderen Ansage-Schalter; die
    /// Feldansage nennt ohnehin keine Halle.
    pub announce_hall_name: bool,
    /// „Audio für Ansage-Seiten erzeugen" (Spec `ansage-im-browser`): Der
    /// Turnier-PC vertont Ansagen für die Browser-Seite `/ansage`. Bewusst
    /// **getrennt** von `enabled` (= am PC selbst abspielen): Der PC kann im
    /// Büro stumm bleiben und trotzdem die Hallen versorgen. Default aus —
    /// eine Seite kostet Azure-Aufrufe, das soll niemand ungefragt bekommen.
    pub page_audio: bool,
    /// Notfall-Schalter „Alter Abspielweg" (Spec `ansage-ausgabegeraet`, D10):
    /// Ansage wie bis v0.9.317 über das Programmfenster (AudioContext +
    /// `speechSynthesis`) statt über den Kern. Gedacht für den Fall, den kein
    /// automatischer Rückfall erkennt: Der Kern spielt fehlerfrei, aber auf
    /// dem falschen Gerät. Default aus. **Befristet:** wird drei Versionen
    /// nach PR 1 der Spec wieder entfernt (Termin in `docs/roadmap.md`).
    pub legacy_output: bool,
    /// Gewähltes Ausgabegerät der Ansage (Spec `ansage-ausgabegeraet`, PR 2):
    /// cpal-Geräte-ID als Text, z. B. `wasapi:{0.0.0.00000000}.{…}`. Leer =
    /// Windows-Standard. Gilt **je PC** — wird nur über
    /// `ansage_ausgabe_setzen` gesetzt, nie über `save_config`, wandert nicht
    /// im Identitäts-Bündel und wird nie an Ansage-Slaves vererbt.
    #[serde(default)]
    pub output_device: String,
    /// Name des gewählten Geräts — nur für die Anzeige, wenn das Gerät gerade
    /// fehlt („<Gerät> nicht verfügbar …"). Nie fürs Log.
    #[serde(default)]
    pub output_device_name: String,
}

/// Eine Aussprache-Korrektur für die Ansage. `name` ist der ganze Name ODER ein
/// einzelner Namensteil (z. B. ein Nachname), `say` die phonetische Ersatz-
/// Schreibweise, die die TTS besser trifft (z. B. „Nguyen" → „Nwujen").
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NameOverride {
    pub name: String,
    pub say: String,
    /// Optionale manuelle Sprach-Korrektur für den Azure-`<lang>`-Pfad, falls die
    /// automatische Erkennung daneben liegt. Leer = automatisch; `"de"` = erzwingt
    /// deutschen Default (kein `<lang>`); sonst ein `NameLang` ("cn","vn","es",…).
    #[serde(default)]
    pub lang: String,
}

impl Default for AnnounceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            language_mode: AnnounceLanguageMode::Auto,
            voice_de: String::new(),
            voice_en: String::new(),
            rate: 0.8,
            gong: false,
            name_overrides: Vec::new(),
            name_overrides_enabled: true,
            announce_hall: String::new(),
            saved_announcements: Vec::new(),
            share_corrections: false,
            // Beide an: Wer eine Bedienung oder einen Schiedsrichter
            // einträgt, erwartet, dass sie auch gerufen werden. Bestehende
            // Installationen bekommen die Felder per `#[serde(default)]`
            // still dazu — sie hören ab dem Update mehr, nicht weniger.
            announce_scorekeeper: true,
            announce_umpire: true,
            announce_hall_name: true,
            page_audio: false,
            legacy_output: false,
            output_device: String::new(),
            output_device_name: String::new(),
        }
    }
}

/// Turnierweite Anzeige-Optionen für Spielernamen (TL-Web + Tablet).
///
/// **Zentral, nicht je Gerät** (Nutzer-Entscheidung 12.08.2026): einmal im
/// Tool gesetzt, gilt für alle Turnierleitungs-Bildschirme und Tablets. Die
/// TL-Web-Seite bekommt die Werte live über den Zustand; das Tablet erhält
/// sie beim Ausliefern getemplatet (greift dort nach dem nächsten Neuladen).
///
/// Datenschutz: Der **Verein** ist wie die Nationalität ein bewusst
/// zuschaltbares, standardmäßig ausgeschaltetes Anzeige-Feld (Entscheidung
/// analog zur Nation vom 09.08.2026 — der Sieger-Monitor zeigt ihn ohnehin
/// öffentlich). Kein Geburtsjahr, keine Lizenznummer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct DisplayConfig {
    /// Vereinsnamen an den Spielernamen anzeigen?
    pub show_club_names: bool,
    /// Vereinslogos anzeigen (über den badhub-Logo-Weg `/info/club-logo`)?
    pub show_club_logos: bool,
}

/// Was am Feld-Monitor **vor** dem Spielernamen steht (ADR 0070).
/// Unbekannte Werte einer neueren Fassung lesen sich als `Ohne`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamenDavor {
    /// Flagge der Nation — so zeigten die Monitore es schon immer.
    #[default]
    Flagge,
    /// Vereinslogo.
    Logo,
    #[serde(other)]
    Ohne,
}

/// Was am Feld-Monitor **unter** dem Spielernamen steht (ADR 0070).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamenDarunter {
    /// Vereinsname.
    Verein,
    /// Nation als Kürzel („GER").
    Nation,
    #[default]
    #[serde(other)]
    Ohne,
}

impl NamenDavor {
    pub fn als_str(self) -> &'static str {
        match self {
            Self::Flagge => "flagge",
            Self::Logo => "logo",
            Self::Ohne => "ohne",
        }
    }
}

impl NamenDarunter {
    pub fn als_str(self) -> &'static str {
        match self {
            Self::Verein => "verein",
            Self::Nation => "nation",
            Self::Ohne => "ohne",
        }
    }
}

/// Einstellungen der Court-Monitor-Anzeige (TV am Spielfeld, Raspberry Pi).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CourtMonitorConfig {
    /// Ist die Court-Monitor-Anzeige eingerichtet/aktiv? Steuert nur die
    /// Sichtbarkeit der Monitor-Adressen in der Oberfläche – die
    /// Anzeige-Seite selbst ist immer erreichbar.
    pub enabled: bool,
    /// Wechsel-Intervall der Werbebilder im Leerlauf (Sekunden).
    pub ad_interval_s: i64,
    /// Disziplin in der Kopfzeile anzeigen?
    pub show_discipline: bool,
    /// Runde in der Fußzeile anzeigen?
    pub show_round: bool,
    /// Spielnummer in der Fußzeile anzeigen?
    pub show_match_number: bool,
    /// Pausen-Countdown (Retro-Klappanzeige) anzeigen?
    pub show_timer: bool,
    /// Spieldauer (Minuten, mit Stoppuhr-Symbol) in der Kopfzeile anzeigen?
    pub show_match_clock: bool,
    /// Werbung im Leerlauf anzeigen? Aus → leeres Feld zeigt die neutrale
    /// Leerlauf-Seite statt der Werbebilder.
    pub show_ads: bool,
    /// **Veraltet** (ADR 0068): Anzeige-Layout des Monitors, kannte nur
    /// `split`. Die Darstellung wählt man seit den Monitor-Stilen je Gerät an
    /// der Zuweisung. Das Feld hat kein Bedienelement mehr, bleibt aber
    /// lesbar und reist weiter auf dem Draht (`MonitorConfig.layout`), damit
    /// ältere Seiten unverändert bleiben.
    pub layout: String,
    /// Kombi-Anzeige: Felder NEBENEINANDER (Hochformat je Feld) statt
    /// übereinander — **der alte globale Schalter**.
    ///
    /// Seit [ADR 0049](../../docs/adr/0049-kombi-ausrichtung-eigene-geraete-datei.md)
    /// wird die Ausrichtung **je Gerät** gewählt (`monitor-combo-dir.json`).
    /// Dieses Feld hat kein Bedienelement mehr und wird nicht mehr
    /// geschrieben; es bleibt eine Version lang **lesbar**, weil es die Quelle
    /// der einmaligen Migration beim Start ist. Entfernung erst danach — und
    /// dann auch der Spread in `SetupWizard.tsx`, der es am Leben hält.
    pub combo_vertical: bool,
    /// Darf eine Anzeige mit gesundem Push-Kanal ihren Sicherheits-Poll auf
    /// vier Sekunden verlangsamen (Spec monitor-livestand-push, S6)?
    ///
    /// **Standardmäßig aus.** Der langsame Takt ist der eigentliche
    /// Last-Gewinn der Spec — und zugleich ihr größtes Risiko: Wer sich auf
    /// den Push verlässt, hängt daran, dass „Kanal ist gesund" wirklich
    /// stimmt. Deshalb bleibt er ein bewusst zu setzender Schalter, und eine
    /// frisch aktualisierte Installation verhält sich exakt wie vorher.
    ///
    /// `#[serde(default)]` über die ganze Struktur hält ältere
    /// `config.json` lesbar.
    #[serde(default)]
    pub push_fallback_slow: bool,
    /// Platz vor dem Namen (ADR 0070). **Standard Flagge** — die Monitore
    /// zeigten die Flagge schon immer; ein Update soll keine verschwinden
    /// lassen.
    pub name_davor: NamenDavor,
    /// Platz unter dem Namen (ADR 0070). Standard ohne. Getrennt vom
    /// Tablet-/TL-Schalter `DisplayConfig.show_club_names`, weil die
    /// Hallen-TVs eine andere Öffentlichkeit sind.
    pub name_darunter: NamenDarunter,
    /// Flagge in der Stream-Einblendung (ADR 0069/0070)? Unabhängig von den
    /// Plätzen am Feld-Monitor — der Stream ist ein eigenes Publikum.
    /// Standard **an**, wie die Leiste es seit ihrem Start zeigte.
    pub stream_nations: bool,
    /// Verein (Name + Logo) in der Stream-Einblendung? Standard aus.
    pub stream_clubs: bool,
}

impl CourtMonitorConfig {
    /// Braucht irgendein Platz die Nation? Nur dann verlässt sie den Server
    /// Richtung Anzeige — gefiltert wird serverseitig (ADR 0070).
    pub fn nation_an(&self) -> bool {
        self.name_davor == NamenDavor::Flagge || self.name_darunter == NamenDarunter::Nation
    }

    /// Braucht irgendein Platz den Verein?
    /// Dieselbe Konfiguration, wie sie der Stream sehen darf: Die Plätze
    /// werden durch die Stream-Schalter ersetzt, damit `player()` und
    /// `build_monitor_state` unverändert nach `nation_an`/`verein_an`
    /// filtern (ADR 0070 — gefiltert wird serverseitig).
    pub fn fuer_stream(&self) -> Self {
        Self {
            name_davor: if self.stream_nations {
                NamenDavor::Flagge
            } else {
                NamenDavor::Ohne
            },
            name_darunter: if self.stream_clubs {
                NamenDarunter::Verein
            } else {
                NamenDarunter::Ohne
            },
            ..self.clone()
        }
    }

    pub fn verein_an(&self) -> bool {
        self.name_davor == NamenDavor::Logo || self.name_darunter == NamenDarunter::Verein
    }
}

impl Default for CourtMonitorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ad_interval_s: 10,
            show_discipline: true,
            show_round: true,
            show_match_number: true,
            show_timer: true,
            show_match_clock: true,
            show_ads: true,
            layout: "split".to_string(),
            combo_vertical: false,
            // Aus (Spec monitor-livestand-push, S6): Eine frisch
            // aktualisierte Installation verhält sich exakt wie vorher.
            push_fallback_slow: false,
            name_davor: NamenDavor::Flagge,
            name_darunter: NamenDarunter::Ohne,
            stream_nations: true,
            stream_clubs: false,
        }
    }
}

/// Einstellungen des Aufruf-Timers (1./2./3. Aufruf). Der 1. Aufruf ist das
/// Aufrufen aufs Feld; danach zeigt bts-light je belegtem Feld eine
/// hochzählende Uhr und ab den Schwellen den 2. bzw. 3./letzten Aufruf als
/// fällig an. Die Anzeige/Logik läuft im Frontend; hier stehen nur die
/// Schwellen, damit sie über die Geräte hinweg einheitlich sind.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CallTimerConfig {
    /// Aufruf-Timer aktiv?
    pub enabled: bool,
    /// Minuten nach dem 1. Aufruf, ab denen der 2. Aufruf fällig ist.
    pub second_call_minutes: f64,
    /// Minuten nach dem 1. Aufruf, ab denen der 3./letzte Aufruf fällig ist.
    pub third_call_minutes: f64,
    /// Minuten nach dem 1. Aufruf, ab denen ein Spiel, in dem **noch kein
    /// Punkt gefallen ist**, als überfällig gilt. Die Turnierleitungs-Seite
    /// färbt solche Felder auffällig ein.
    ///
    /// Bewusst unabhängig vom `enabled`-Schalter oben: Die Einfärbung ist
    /// eine Anzeige, kein Aufruf-Automatismus — sie soll auch in Turnieren
    /// wirken, die ohne Aufruf-Timer arbeiten.
    pub not_started_minutes: f64,
}

impl Default for CallTimerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            second_call_minutes: 2.0,
            third_call_minutes: 4.0,
            not_started_minutes: 5.0,
        }
    }
}

/// Startzeit-Prognose in der Turnierleitungs-Oberfläche (Spec
/// `docs/features/spielzeiten-prognose.md`, E7). Standardmäßig **an** —
/// reine Anzeige ohne Schreibpfad; wer sie nicht will, schaltet sie im
/// Setup ab.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PredictionConfig {
    /// Prognostizierte Startzeiten in TL-Web anzeigen?
    pub enabled: bool,
    /// Angenommene Bruttodauer eines Spiels (Minuten), solange weder die
    /// Gruppe (Klasse × Disziplin) noch Klasse oder Turnier mindestens
    /// drei Messwerte haben.
    pub default_duration_mins: f64,
}

impl Default for PredictionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_duration_mins: 25.0,
        }
    }
}

/// Druck der Schiedsrichterzettel (Spec
/// `docs/features/schiedsrichterzettel-autodruck.md`, ADR 0042).
///
/// Opt-in: Ohne ausdrückliches Einschalten druckt nichts von selbst. Der
/// leere Druckername bedeutet **Windows-Standarddrucker** — so muss
/// niemand etwas auswählen, der ohnehin nur einen Drucker hat.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PrintConfig {
    /// Zettel selbsttätig drucken? Wann, sagt [`PrintConfig::trigger`].
    pub auto_enabled: bool,
    /// Zieldrucker; leer = Windows-Standarddrucker.
    pub printer_name: String,
    /// Druckzeitpunkt des Autodrucks (Spec `zettel-druck-bei-aufruf`,
    /// ADR 0082). Fehlt das Feld (alte Config), gilt die Feldvergabe —
    /// bestehende Installationen merken vom Update nichts.
    pub trigger: PrintTrigger,
}

/// Wann der Autodruck den Zettel druckt.
///
/// Ein unbekannter Wert (etwa aus einer neueren Version nach einem
/// Rollback) wird zur Feldvergabe — dem Verhalten, das jede Version kennt.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrintTrigger {
    /// Schon beim Aufruf in die Vorbereitung; Nachdruck, wenn sich der
    /// Schiedsrichter vor der Feldvergabe ändert.
    Aufruf,
    /// Wenn das Spiel auf ein Feld kommt (Verhalten bis v0.9.372). Steht
    /// zuletzt, weil `#[serde(other)]` nur am letzten Wert erlaubt ist.
    #[default]
    #[serde(other)]
    Feldvergabe,
}

/// TP-Datei an badhub (Spec `docs/features/tp-datei-upload.md`, ADR 0060).
///
/// Die offene Turnierdatenbank von BTP, im Setup per Dateiwähler gewählt. Der
/// Pfad ist an die Turnier-GUID gebunden, die **beim Wählen** eingetragen war:
/// Ändert der Turnierleiter die GUID später, bleibt der Pfad sichtbar, aber
/// [`AppConfig::tp_datei_fuer_turnier`] liefert `None`, bis die Datei neu
/// gewählt wird — eine fremde Datei darf nie unter einer anderen GUID landen.
/// Es wird nichts still gelöscht.
///
/// **Stufe 2 (Spec `docs/features/tp-takt-upload.md`, ADR 0061):** `auto_*`
/// schaltet den Takt, der die Datei bei Änderung von selbst sendet — nur
/// solange der Liveticker läuft. Standard **aus**: Der Takt veröffentlicht
/// alles aus der Datei ohne Klick, das muss jemand bewusst wollen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TpUploadConfig {
    /// Pfad, wie ihn der Dialog geliefert hat; leer = keine Datei gewählt.
    pub path: String,
    /// Turnier-GUID zum Zeitpunkt der Dateiwahl (kanonisch gespeichert).
    pub tournament_uuid: String,
    /// Automatisch senden, solange der Liveticker läuft (Stufe 2).
    pub auto_enabled: bool,
    /// Takt in Minuten. Gespeichert wird, was der Nutzer eintippt; die
    /// Wahrheit ist [`TpUploadConfig::takt`], die unter
    /// [`TP_TAKT_MIN_MINUTEN`] klemmt.
    pub auto_minutes: u16,
    /// Ereignis-Auslöser (ADR 0062): Prüfung vorziehen, sobald BTP neue
    /// Spiele oder eine gefüllte Paarung meldet. Wirkt nur mit `auto_enabled`.
    /// Standard **an**; abschaltbar, falls Netz oder badhub zu viel abbekommen
    /// — dann bleibt der reine Takt.
    pub ereignis_enabled: bool,
    /// Drossel: Mindestabstand in Minuten zwischen dem letzten Upload und
    /// einem durch ein Ereignis vorgezogenen. Wahrheit ist
    /// [`TpUploadConfig::ereignis_abstand`] (klemmt unter
    /// [`TP_EREIGNIS_MIN_MINUTEN`]).
    pub ereignis_minuten: u16,
    /// Die in BTP geöffnete Datei selbst finden (Spec `tp-datei-finden`,
    /// ADR 0096). Standard **an** — auch für Bestandsinstallationen, deren
    /// Config das Feld nicht kennt. Wer die Datei von Hand wählt oder eine
    /// Rückfrage verneint, schaltet es aus; es ist zugleich der Notschalter.
    pub finden_automatisch: bool,
    /// Schreibzähler (ADR 0098): erhöht sich bei jedem Schreibvorgang der
    /// Automatik **außerhalb** des Setups. Ein Setup-Formular, das einen
    /// älteren Zähler zurückschickt, ist veraltet — dann gelten Pfad,
    /// Bindung, Schalter und Turnier-Kennung aus dem gespeicherten Stand
    /// (`keep_host_managed_fields`).
    pub stand: u64,
}

/// Voreinstellung des Ereignis-Mindestabstands (Handbuch-Anker).
pub const TP_EREIGNIS_STANDARD_MINUTEN: u16 = 5;
/// Untergrenze der Drossel — dieselbe wie beim Takt: nie öfter als alle 5 min
/// Schreib-Gate und Upload, weit über dem 60-s-Cooldown des Servers.
pub const TP_EREIGNIS_MIN_MINUTEN: u16 = 5;

/// Voreinstellung des Takts (Handbuch-Anker).
pub const TP_TAKT_STANDARD_MINUTEN: u16 = 15;
/// Untergrenze des Takts: 1 min läge auf der 60-s-Cooldown-Kante des Servers
/// und kostete bei geänderter Datei ~5 s Write-Sperre je Minute.
pub const TP_TAKT_MIN_MINUTEN: u16 = 5;

impl Default for TpUploadConfig {
    fn default() -> Self {
        Self {
            path: String::new(),
            tournament_uuid: String::new(),
            auto_enabled: false,
            auto_minutes: TP_TAKT_STANDARD_MINUTEN,
            ereignis_enabled: true,
            ereignis_minuten: TP_EREIGNIS_STANDARD_MINUTEN,
            finden_automatisch: true,
            stand: 0,
        }
    }
}

impl TpUploadConfig {
    /// Wirksamer Mindestabstand des Ereignis-Auslösers: `None`, wenn die
    /// Automatik oder der Auslöser aus ist, sonst mindestens
    /// [`TP_EREIGNIS_MIN_MINUTEN`].
    pub fn ereignis_abstand(&self) -> Option<std::time::Duration> {
        (self.auto_enabled && self.ereignis_enabled).then(|| {
            std::time::Duration::from_secs(
                60 * u64::from(self.ereignis_minuten.max(TP_EREIGNIS_MIN_MINUTEN)),
            )
        })
    }

    /// Wirksamer Takt: `None` wenn aus, sonst mindestens [`TP_TAKT_MIN_MINUTEN`].
    pub fn takt(&self) -> Option<std::time::Duration> {
        self.auto_enabled.then(|| {
            std::time::Duration::from_secs(
                60 * u64::from(self.auto_minutes.max(TP_TAKT_MIN_MINUTEN)),
            )
        })
    }
}

/// Verschlüsselte LAN-Strecke (Spec `docs/features/lan-tls-verschluesselt.md`,
/// ADR 0047, löst ADR 0005 ein).
///
/// **Additiv:** Der Klartext-Port 8088 bleibt unverändert offen, damit die
/// Court-Monitor-Pis (Subnetz-Scan auf `:8088/health`) und jede getippte
/// Adresse weiterlaufen. Deshalb ist `enabled` standardmäßig **an** — es geht
/// nichts kaputt, und nur so bekommen die Tablets ohne Zutun den Secure
/// Context, den die Akkuanzeige braucht.
///
/// Schlägt der TLS-Start fehl (Port belegt, Zertifikat unlesbar), läuft der
/// HTTP-Server unbeeinträchtigt weiter — der Turnierbetrieb hängt nie daran.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TlsConfig {
    /// Zusätzlichen HTTPS-Port anbieten?
    pub enabled: bool,
    /// Port für HTTPS; 8088 bleibt davon unberührt.
    ///
    /// **Vorgabe 443** — der Standard-Port für https. Nur so lässt sich die
    /// Adresse ohne Portangabe schreiben und am Telefon diktieren. Ist er
    /// belegt, weicht der Server auf [`TLS_PORT_RUECKFALL`] aus (siehe
    /// `server::run_tls`); wer hier **selbst** einen Port einträgt, bekommt
    /// keinen Rückfall — eine bewusste Wahl wird nicht übergangen.
    pub port: u16,
}

/// Standard-Port für https. Ohne Portangabe in der Adresse.
pub const TLS_PORT_STANDARD: u16 = 443;

/// Ausweichport, wenn 443 belegt ist.
///
/// Unter Windows darf zwar jeder Prozess an 443 binden (keine privilegierten
/// Ports), aber `http.sys` kann ihn für IIS, WinRM & Co. reserviert haben.
/// Dann ist der Turnierbetrieb wichtiger als die schöne Adresse.
pub const TLS_PORT_RUECKFALL: u16 = 8443;

impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: TLS_PORT_STANDARD,
        }
    }
}

/// Transport-Bündelung der fernen Halle (Spec
/// `docs/features/ferne-halle-transport-buendelung.md`, ADR 0048).
///
/// **Vorgabe an** (ADR 0112, bis v0.9.498: aus). Ohne sie zeigen die Felder
/// der Feldwahl auf badhub.de, und die Kiosk-App lässt nur Adressen des
/// PCs in der Halle zu — ein Tipp aufs Feld tat dort nichts (Turnier
/// 02.01.2027). Der Preis bleibt: Der Slave-PC ist der alleinige Weg der
/// ganzen Halle.
///
/// Die Umstellung ist ein **Herkunftswechsel**: Ein Tablet bewahrt sein
/// noch nicht bestätigtes Ergebnis unter der Adresse auf, unter der es
/// erfasst wurde. Deshalb gehört das Umschalten **zwischen** zwei Turniere,
/// nie in ein laufendes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SlaveMuxConfig {
    /// Geräte der fernen Halle über den Slave bündeln?
    pub enabled: bool,
    /// Wurde die neue Vorgabe „an" schon übernommen? Bis v0.9.498 stand in
    /// jeder gespeicherten Datei `enabled: false`, ohne dass es jemand gewählt
    /// hätte. `load_from` stellt solche Dateien einmal um; danach gilt die
    /// Wahl aus den Einstellungen. Das feldweise Default (`false`) ist
    /// Absicht: Es kennzeichnet genau die alten Dateien.
    #[serde(default)]
    pub vorgabe_uebernommen: bool,
}

impl Default for SlaveMuxConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            vorgabe_uebernommen: true,
        }
    }
}

/// Automatische Hallen-Vorverteilung (Spec
/// `docs/features/hallen-vorverteilung.md`, ADR 0029/0030). Opt-in —
/// standardmäßig aus; nur bei Mehr-Hallen-Turnieren wirksam, und niemals
/// zusammen mit einer gesetzten aktiven Halle (E2).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HallPrefillConfig {
    /// Vorverteilung aktiv?
    pub enabled: bool,
    /// Fenstergröße x — wie viele Spiele im Voraus eine Halle bekommen.
    /// 0 = automatisch (Gesamtzahl der Spielfelder, B4). Host klemmt auf
    /// 1..=120 (Wartelisten-Limit).
    pub window: u32,
}

/// Zähltafelbediener-Verwaltung (ADR 0007, Phase 1). Opt-in — standardmäßig
/// aus, damit Turniere ohne dieses Konzept unverändert laufen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ScorekeeperConfig {
    /// Warteschlange der Zähltafelbediener führen (Verlierer einreihen)?
    pub enabled: bool,
    /// Garantierte Mindestpause (Sekunden) nach einem Bedien-Einsatz, bevor
    /// jemand erneut gezogen wird. Wirkt erst mit der Zuweisung (Phase 1
    /// Scheibe 2/3); hier bereits konfigurierbar. Default 300 s (Tilo).
    pub break_seconds: u64,
}

impl Default for ScorekeeperConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            break_seconds: 300,
        }
    }
}

/// Schiedsrichtermanagement (Spec `docs/features/schiedsrichter-management.md`).
/// Opt-in — standardmäßig aus, damit Turniere ohne Schiedsrichter unverändert
/// laufen und nirgends SR/AR-Bedienelemente erscheinen.
///
/// Hier liegen nur die **geräteweiten** Schalter. Alles Turnier-Spezifische
/// (feldweise Schalter, Rotationsreihenfolge, Pausen, Sperrlisten,
/// Vereins-Overrides) liegt bewusst in einer turniergebundenen Datei außerhalb
/// der config.json (ADR 0022) — Sperrlisten sind Personendaten und dürfen
/// nicht ins Identitäts-Export-Bündel wandern.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct OfficialsConfig {
    /// Mit Schiedsrichtern spielen? Aus ⇒ keine SR/AR-Elemente in Client,
    /// TL-Web, Tablet und Ansagen (wie heute).
    pub enabled: bool,
    /// Automatische Rotation für Schiedsrichter (Official1)?
    pub rotation_sr: bool,
    /// Automatische Rotation für Aufschlagrichter (Official2)?
    pub rotation_ar: bool,
    /// Einteilungsprinzip der Rotation (Spec `sr-rotationsmodus`, ADR 0079).
    /// Fehlt das Feld (ältere config.json), gilt „Abwechselnd".
    pub rotation_mode: RotationMode,
}

/// Einteilungsprinzip der automatischen Officials-Rotation (ADR 0079).
///
/// Gespeichert als Kleinbuchstaben-String. Ein unbekannter Wert (etwa aus
/// einer neueren Version) bricht das Laden nicht, sondern fällt auf den
/// Standard zurück — eine kaputte config.json kostet sonst alle Einstellungen.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RotationMode {
    /// A: eigene SR- und AR-Reihenfolge.
    Getrennt,
    /// C: eine Liste, jeder bekommt den Dienst, den er zuletzt nicht hatte.
    Rollenwechsel,
    /// B: eine Liste, erster Freier SR, nächster AR (Standard). Steht als
    /// letzte Variante, weil `serde(other)` nur dort erlaubt ist.
    #[default]
    #[serde(other)]
    Abwechselnd,
}

/// Einstellungen des Hallen-Check-Ins (ADR 0009). Opt-in — standardmäßig aus,
/// damit Turniere ohne Check-In unverändert laufen.
///
/// Die Anfangszeiten, Anmeldeschlüsse und Check-In-Stände liegen bewusst
/// **nicht** hier, sondern bei badhub unter der Turnier-GUID: eine
/// Installation läuft über Jahre über viele Turniere, und `AppConfig` kennt
/// keine Turnier-Trennung. Lokal steht nur, welches Turnier gerade läuft.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CheckinConfig {
    /// Hallen-Check-In für dieses Turnier aktiv?
    pub enabled: bool,
    /// turnier.de-Turnier-GUID (36 Zeichen, aus der Turnier-URL
    /// `turnier.de/tournament/<GUID>/matches`). Leer = nicht eingerichtet;
    /// ohne sie wird nichts an badhub gesendet. BTP liefert diese ID **nicht**
    /// mit, sie muss einmalig eingetragen werden.
    pub tournament_uuid: String,
    /// Bis zu wie vielen fehlenden Spielern nennt die Ansage Namen? Darüber
    /// wird nur die Anzahl angesagt („In Herrendoppel B fehlen noch 23
    /// Anmeldungen") — sonst läuft die Ansage kurz nach Fensteröffnung
    /// minutenlang, wenn noch fast niemand eingecheckt ist.
    pub missing_names_max: u32,
}

impl Default for CheckinConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tournament_uuid: String::new(),
            missing_names_max: 8,
        }
    }
}

impl CheckinConfig {
    /// Ist der Check-In einsatzbereit — eingeschaltet **und** mit gültiger
    /// Turnier-GUID? Ohne beides wird nichts gesendet und nichts angezeigt.
    pub fn is_ready(&self) -> bool {
        self.enabled && is_tournament_uuid(&self.tournament_uuid)
    }
}

/// Prüft das Format einer turnier.de-Turnier-GUID:
/// `8-4-4-4-12` Hex-Zeichen, z. B. `0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA`.
///
/// Geschweifte Klammern (BTP schreibt GUIDs als `{…}`) und Groß-/Kleinschreibung
/// sind erlaubt; die Prüfung soll den Tippfehler abfangen, nicht den Nutzer
/// über Formalien belehren.
pub fn is_tournament_uuid(value: &str) -> bool {
    let trimmed = value.trim().trim_start_matches('{').trim_end_matches('}');
    let groups: Vec<&str> = trimmed.split('-').collect();
    if groups.len() != 5 {
        return false;
    }
    let expected = [8, 4, 4, 4, 12];
    groups
        .iter()
        .zip(expected)
        .all(|(g, len)| g.len() == len && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Kanonische Form einer Turnier-GUID: getrimmt, ohne BTPs `{…}`,
/// Großschreibung. `None`, wenn [`is_tournament_uuid`] sie ablehnt. Muss zur
/// Normalisierung in badhub (`liveticker_guid_normalisieren`) passen — beide
/// Seiten leiten daraus denselben Kindschlüssel ab.
pub fn kanonische_guid(value: &str) -> Option<String> {
    if !is_tournament_uuid(value) {
        return None;
    }
    Some(
        value
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .to_ascii_uppercase(),
    )
}

/// Einstellungen der automatischen Feldvergabe. Ist sie aktiv, weist bts-light
/// ein spielbereites Match automatisch einem freien, nicht gesperrten Feld zu,
/// sobald dieses lange genug frei ist – schreibt das wie die manuelle Vergabe
/// nach BTP.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AutoAssignConfig {
    /// Automatische Feldvergabe aktiv?
    pub enabled: bool,
    /// Wartezeit in Minuten, die ein Feld frei sein muss, bevor automatisch
    /// belegt wird (verhindert Zuweisung in der kurzen Lücke zwischen Spielen).
    pub wait_minutes: f64,
    /// Mindest-Pause eines Spielers nach seinem letzten Spiel, bevor er
    /// automatisch wieder aufgerufen wird (Minuten). `0.0` = Wert aus BTP
    /// (Setting 1303) übernehmen; >0 überschreibt den BTP-Wert. Unabhängig
    /// davon wird ein Spieler nie aufgerufen, solange er gerade spielt.
    pub pause_minutes: f64,
    /// Aktive Halle (BTP-`Location`-Name) für Mehr-Hallen-Turniere, bei denen
    /// an einem Tag nur in EINER Halle gespielt wird (z. B. 2-Tage-1-Datei).
    /// Ist sie gesetzt, vergibt die Auto-Feldvergabe nur auf die Felder DIESER
    /// Halle und braucht KEINEN manuellen „in Vorbereitung"-Aufruf je Halle.
    /// Leer = alle Hallen (bei Mehr-Hallen dann wie bisher: Aufruf nötig).
    pub active_hall: String,
    /// Mehr-Hallen ohne aktive Halle: Ersetzt die Halle aus einer
    /// „Disziplinen je Halle"-Regel den Vorbereitungs-Aufruf? Für Turniere,
    /// in denen jede Disziplin fest in einer Halle spielt — dann vergibt die
    /// Automatik ein solches Spiel in seiner Halle, ohne dass es vorher
    /// gerufen werden muss. Aus = wie bisher: Die Regel bindet nur, der
    /// Aufruf bleibt Pflicht (eine Regel gilt pauschal für ganze Disziplinen
    /// und hebt sonst die Aufruf-Pflicht für halbe Turniere auf einmal auf).
    pub rule_hall_replaces_call: bool,
}

impl Default for AutoAssignConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            wait_minutes: 1.0,
            pause_minutes: 0.0,
            active_hall: String::new(),
            rule_hall_replaces_call: false,
        }
    }
}

/// Eine Disziplin/Klasse→Halle-Regel (Mehr-Hallen-Turniere). Schränkt die
/// Feldvergabe ein: Spiele dieser Disziplin (bzw. genau dieser Auslosung) dürfen
/// NUR auf Felder der angegebenen Halle — manuell wie automatisch.
///
/// `draw_name` leer = **Kategorie-Default** (gilt für alle Auslosungen der
/// `discipline`); `draw_name` gesetzt = **Override** für genau diese Auslosung
/// (z. B. „HE A"), schlägt den Kategorie-Default. `discipline` ist der
/// snake_case-Schlüssel (`Discipline::as_str()`, z. B. „mens_singles").
/// `hall` = BTP-`Location`-Name; leer = Regel ohne Wirkung.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisciplineHallRule {
    pub discipline: String,
    /// Konkurrenz (BTP-Event, z. B. „HD-A"): allein gesetzt = Regel für die
    /// ganze Konkurrenz; zusammen mit `draw_name` = genau diese Stufe dieser
    /// Konkurrenz („Gruppe A" gibt es in mehreren). Leer bei älteren Regeln.
    #[serde(default)]
    pub event_name: String,
    #[serde(default)]
    pub draw_name: String,
    pub hall: String,
}

/// `discipline`-Wert der **Standard-Halle**: gilt für jedes Spiel ohne
/// eigene Regel. Regeln sind damit nur noch die Ausnahmen. Ältere Versionen
/// kennen keine Disziplin „*" und übergehen die Regel.
pub const STANDARD_HALLE: &str = "*";

/// `draw_name`-Wert einer Regel für die **ganze Konkurrenz**. Warum nicht
/// leer: Eine Version vor v0.9.497 kennt `event_name` nicht und läse eine
/// Regel mit leerem `draw_name` als Regel für die ganze Disziplin — nach
/// einem Kern-Rückweg lägen alle Spiele der Disziplin in dieser Halle. Mit
/// „*" findet sie keine solche Stufe und übergeht die Regel.
pub const GANZE_KONKURRENZ: &str = "*";

/// Turnierlogo für den badhub-Liveticker. BTP liefert kein Logo (verifiziert),
/// deshalb lädt es der Operator in den Einstellungen hoch; bts-light schickt es
/// im `tset`-Event mit, wo badhubs `#live-logo`-Element es anzeigt — genau wie
/// das Original-BTS. Leere `data` ⇒ kein Logo; die Felder reisen dann **leer**
/// mit (`""` heißt für badhub „löschen", ein fehlendes Feld „unverändert").
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LogoConfig {
    /// Base64-kodierte Bilddaten OHNE `data:`-Präfix.
    pub data: String,
    /// MIME-Typ, z. B. `image/png`.
    pub mime: String,
    /// CSS-Hintergrundfarbe hinter dem Logo (viele Logos sind transparent).
    /// Leer ⇒ badhub fällt auf sein Standard-Weiß zurück.
    pub background_color: String,
    /// Das Logo kommt aus badhub (Turnier-Einstellungen, `badhub::logo_abruf`):
    /// badhub ist Master, im Setup nicht änderbar, nicht zurück an badhub.
    pub von_badhub: bool,
    /// Kennung des übernommenen badhub-Stands (Prüfsumme, sonst die Adresse mit `?v=`).
    pub badhub_md5: String,
    /// Das eigene Logo von vor der Übernahme — kommt zurück, wenn badhub seins
    /// entfernt (Security-/Code-Review 19.11.2026).
    pub eigen_data: String,
    pub eigen_mime: String,
}

/// Hochwertige Cloud-Ansage über Azure Cognitive Services Speech (Neural TTS).
/// Opt-in; ist sie aus oder schlägt der Aufruf fehl, greift die lokale
/// Web-Speech-Ansage als Fallback. Schlüssel/Region aus dem Azure-Portal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AzureTtsConfig {
    /// Azure-TTS für die Ansage verwenden?
    pub enabled: bool,
    /// Azure-Region der Speech-Ressource, z. B. „westeurope".
    pub region: String,
    /// Subscription-Key (KEY 1) der Speech-Ressource.
    pub key: String,
    /// Stimme (mehrsprachig, für `<lang>`-Spans), z. B.
    /// „de-DE-SeraphinaMultilingualNeural". Das ist die Standard-/Hauptstimme.
    pub voice: String,
    /// Optionale Stimme **je Disziplin** (Schlüssel = Disziplin-Kürzel wie
    /// „mens_singles", Wert = Azure-Stimmenname). Leer/fehlend für eine
    /// Disziplin → es gilt `voice`. Damit lässt sich z. B. Herreneinzel/
    /// -doppel von einer männlichen und Damen-Disziplinen von einer weiblichen
    /// Stimme ansagen — frei pro Disziplin wählbar, kein Zwang.
    #[serde(default)]
    pub discipline_voices: std::collections::HashMap<String, String>,
    /// Gewählter Sprachdienst (Spec `ansage-elevenlabs`), Werte siehe
    /// [`dienst_art`]. Bewusst Text statt Enum: ein unbekannter Wert einer
    /// neueren Version darf die Config nicht unlesbar machen — er gilt dann
    /// einfach als Azure.
    pub dienst: String,
    /// API-Schlüssel von ElevenLabs. Secret wie `key`: nie loggen, nie im
    /// Identitäts-Bündel.
    pub elevenlabs_key: String,
    /// ElevenLabs-Stimmen-ID (eine für alle Disziplinen).
    pub elevenlabs_voice: String,
    /// API-Schlüssel von OpenAI (Secret).
    pub openai_key: String,
    /// OpenAI-Stimme, z. B. „coral".
    pub openai_voice: String,
    /// API-Schlüssel aus Google AI Studio für Gemini (Secret).
    pub gemini_key: String,
    /// Gemini-Stimme, z. B. „Kore".
    pub gemini_voice: String,
    /// API-Schlüssel von OpenRouter (Secret, Spec `ansage-openrouter`): ein
    /// Zugang für mehrere Modelle, zusätzlich zu den direkten Schlüsseln.
    pub openrouter_key: String,
    /// Stimme je Modell-Familie über OpenRouter (`elevenlabs` | `google` |
    /// `microsoft` → Stimmenname). Fehlt eine Familie oder ist sie leer, gilt
    /// [`openrouter_standard_stimme`]. Je Familie, weil die Stimmen der
    /// Anbieter nicht untereinander passen („sarah" gibt es nur bei ElevenLabs).
    pub openrouter_voices: std::collections::BTreeMap<String, String>,
    /// Ansage in Teilen vertonen und je Teil cachen (Spec `ansage-in-teilen`,
    /// spart Zeichen). Standard aus.
    pub teile: bool,
}

/// Voreingestellte ElevenLabs-Stimme: „Sarah", eine der mehrsprachigen
/// Standardstimmen, die jedes Konto ohne Freischaltung nutzen darf.
pub const ELEVENLABS_STANDARD_STIMME: &str = "EXAVITQu4vr4xnSDxMaL";
/// Voreingestellte OpenAI-Stimme.
pub const OPENAI_STANDARD_STIMME: &str = "coral";
/// Voreingestellte Gemini-Stimme.
pub const GEMINI_STANDARD_STIMME: &str = "Kore";

/// Modell-Familie eines OpenRouter-Modells: der Teil vor dem `/`
/// (`elevenlabs/eleven-v3` → `elevenlabs`). Schlüssel von
/// `AzureTtsConfig.openrouter_voices`.
pub fn openrouter_familie(modell: &str) -> &str {
    modell.split('/').next().unwrap_or("")
}

/// Voreingestellte Stimme je OpenRouter-Familie (Stimmenlisten laut
/// OpenRouter-Modellseiten, Stand 30.11.2026).
pub fn openrouter_standard_stimme(familie: &str) -> &'static str {
    match familie {
        "elevenlabs" => "sarah",
        "google" => GEMINI_STANDARD_STIMME,
        "microsoft" => "de-DE-Mia:MAI-Voice-2.1",
        _ => "",
    }
}

/// Welcher Anbieter hinter einem `dienst`-Wert steht, mit Modell-ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DienstArt {
    Azure,
    ElevenLabs(&'static str),
    OpenAi(&'static str),
    Gemini(&'static str),
    /// Über OpenRouter (Spec `ansage-openrouter`); Modell-ID wie bei
    /// OpenRouter, z. B. `elevenlabs/eleven-v3`.
    OpenRouter(&'static str),
}

/// Alle wählbaren `dienst`-Werte in Anzeige-Reihenfolge (für „Dienste prüfen").
pub const DIENSTE: &[&str] = &[
    "azure",
    "elevenlabs_v2",
    "elevenlabs_v3",
    "elevenlabs_v4",
    "elevenlabs_flash",
    "openai",
    "openai_realtime",
    "gemini_38_flash",
    "gemini_38_lite",
    "openrouter_eleven_v2",
    "openrouter_eleven_v3",
    "openrouter_eleven_v4",
    "openrouter_eleven_flash",
    "openrouter_gemini_38_flash",
    "openrouter_gemini_38_lite",
    "openrouter_mai_voice",
];

/// `dienst`-Wert → Anbieter + Modell. Unbekannt (oder leer) = Azure. Die Liste
/// spiegelt `src/io/sprachdienst.mjs` (Drift-Test `test-sprachdienst.mjs`).
/// Alte Dienst-Werte auf ihre Nachfolger: Die Gemini-2.5-Vorschaumodelle
/// (`gemini_flash`/`gemini_pro`, v0.9.336) schaltet Google am 17.11.2026 ab;
/// wer sie gewählt hatte, landet bei Gemini 3.8 Flash. Gilt für die eigene
/// Config (beim Laden) wie für die Share eines älteren Masters.
pub fn dienst_normalisiert(dienst: &str) -> &str {
    match dienst {
        "gemini_flash" | "gemini_pro" => "gemini_38_flash",
        d => d,
    }
}

pub fn dienst_art(dienst: &str) -> DienstArt {
    match dienst_normalisiert(dienst) {
        "elevenlabs_v2" => DienstArt::ElevenLabs("eleven_multilingual_v2"),
        "elevenlabs_v3" => DienstArt::ElevenLabs("eleven_v3"),
        "elevenlabs_v4" => DienstArt::ElevenLabs("eleven_v4"),
        "elevenlabs_flash" => DienstArt::ElevenLabs("eleven_flash_v2_5"),
        "openai" => DienstArt::OpenAi("gpt-4o-mini-tts"),
        // Nachfolger (v0.9.496); der alte Weg bleibt wählbar bis zur Abschaltung.
        "openai_realtime" => DienstArt::OpenAi(crate::openai_realtime::MODELL),
        "gemini_38_flash" => DienstArt::Gemini("gemini-3.8-flash-tts"),
        "gemini_38_lite" => DienstArt::Gemini("gemini-3.8-flash-lite-tts"),
        "openrouter_eleven_v2" => DienstArt::OpenRouter("elevenlabs/eleven-multilingual-v2"),
        "openrouter_eleven_v3" => DienstArt::OpenRouter("elevenlabs/eleven-v3"),
        "openrouter_eleven_v4" => DienstArt::OpenRouter("elevenlabs/eleven-v4"),
        "openrouter_eleven_flash" => DienstArt::OpenRouter("elevenlabs/eleven-flash-v2.5"),
        "openrouter_gemini_38_flash" => DienstArt::OpenRouter("google/gemini-3.8-flash-tts"),
        "openrouter_gemini_38_lite" => DienstArt::OpenRouter("google/gemini-3.8-flash-lite-tts"),
        "openrouter_mai_voice" => DienstArt::OpenRouter("microsoft/mai-voice-2.1"),
        _ => DienstArt::Azure,
    }
}

/// Umkehrung von [`dienst_art`]: Anbieter+Modell → Config-Wert (für Zähler
/// und Anzeige). Unbekannt → `"azure"`.
pub fn dienst_wert(art: DienstArt) -> &'static str {
    DIENSTE
        .iter()
        .copied()
        .find(|w| dienst_art(w) == art)
        .unwrap_or("azure")
}

impl AzureTtsConfig {
    /// Ist der **gewählte** Dienst vollständig eingerichtet? Der Schalter
    /// `enabled` („Cloud-Stimme verwenden") gilt für alle Dienste.
    pub fn vollstaendig(&self) -> bool {
        if !self.enabled {
            return false;
        }
        match dienst_art(&self.dienst) {
            DienstArt::Azure => !self.key.trim().is_empty() && !self.region.trim().is_empty(),
            DienstArt::ElevenLabs(_) => !self.elevenlabs_key.trim().is_empty(),
            DienstArt::OpenAi(_) => !self.openai_key.trim().is_empty(),
            DienstArt::Gemini(_) => !self.gemini_key.trim().is_empty(),
            DienstArt::OpenRouter(_) => !self.openrouter_key.trim().is_empty(),
        }
    }
}

impl Default for AzureTtsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            region: String::new(),
            key: String::new(),
            voice: "de-DE-SeraphinaMultilingualNeural".to_string(),
            discipline_voices: std::collections::HashMap::new(),
            dienst: "azure".to_string(),
            elevenlabs_key: String::new(),
            elevenlabs_voice: ELEVENLABS_STANDARD_STIMME.to_string(),
            openai_key: String::new(),
            openai_voice: OPENAI_STANDARD_STIMME.to_string(),
            gemini_key: String::new(),
            gemini_voice: GEMINI_STANDARD_STIMME.to_string(),
            openrouter_key: String::new(),
            openrouter_voices: std::collections::BTreeMap::new(),
            teile: false,
        }
    }
}

/// Betriebsart der Aufruf-Automatik des Meetingpoints (Spec
/// `meetingpoint-spielbereit`, Entscheidung 9).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AutoCallMode {
    /// Keine automatischen Aufrufe.
    #[default]
    Aus,
    /// Je Halle immer `fixed_per_hall` vergebbare Partien gerufen halten.
    Fest,
    /// Bedarf aus der erwarteten Restzeit der laufenden Spiele.
    Restzeit,
    /// Unbekannter Wert aus einer neueren Version — wie `Aus` (die Config
    /// wandert per Identitäts-Export zwischen Versionen).
    #[serde(other)]
    Unbekannt,
}

/// Aufruf-Automatik des Meetingpoints (ADR 0075).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AutoCallConfig {
    pub mode: AutoCallMode,
    /// Ziel im Modus `fest`: gerufene, vergebbare Partien je Halle.
    pub fixed_per_hall: u32,
    /// Modus `restzeit`: Felder, die innerhalb dieser Minuten frei werden,
    /// brauchen eine wartende Partie.
    pub horizon_minutes: u32,
    /// Modus `restzeit`: zusätzliche Partien über den Bedarf hinaus.
    pub buffer: u32,
    /// Höchstzahl aktiver Aufrufe je Halle (beide Modi).
    pub cap_per_hall: u32,
    /// Nur Spiele rufen, die in BTP angesetzt sind (eine geplante Zeit
    /// tragen). Spiele ohne Ansetzung bleiben für den Aufruf von Hand.
    pub only_scheduled: bool,
}

impl Default for AutoCallConfig {
    fn default() -> Self {
        Self {
            mode: AutoCallMode::Aus,
            fixed_per_hall: 2,
            horizon_minutes: 10,
            buffer: 1,
            cap_per_hall: 4,
            only_scheduled: false,
        }
    }
}

/// Meetingpoint: Einchecken je Partie und „spielbereit" (Spec
/// `meetingpoint-spielbereit`). Alles standardmäßig aus.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MeetingpointConfig {
    /// Meetingpoint an (Seite, Check-in, TL-Status). Aus → Routen 404.
    pub enabled: bool,
    /// Muss der Schiedsrichter für „spielbereit" eingecheckt sein?
    pub require_umpire: bool,
    /// Feld-Automatik vergibt nur spielbereite Partien (ADR 0073).
    pub strict_auto_assign: bool,
    /// Aufruf-Automatik (ADR 0075).
    pub auto_call: AutoCallConfig,
    /// Warnung in der TL, wenn eine Partie nach X Minuten nicht bereit ist.
    pub missing_warn_enabled: bool,
    pub missing_warn_minutes: u32,
    /// Ansage der Fehlenden nach X Minuten (genau einmal je Partie).
    pub missing_announce_enabled: bool,
    pub missing_announce_minutes: u32,
    /// Anwesenheits-Bestätigung am Zähl-Tablet (nur Anzeige für die TL).
    pub field_check_enabled: bool,
    /// Zusatz am Ende jeder Vorbereitungs-Ansage, solange der Meetingpoint
    /// an ist (deutsch). Frei änderbar, um den Ort in der Halle genauer zu
    /// nennen; leer = kein Zusatz.
    pub announce_text_de: String,
    /// Dasselbe für englische Ansagen.
    pub announce_text_en: String,
}

/// Höchstlänge des Meetingpoint-Zusatzes (Zeichen).
pub const MP_ANSAGE_MAX: usize = 200;

/// Der Meetingpoint-Zusatz je Ansagesprache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MpAnsageZusatz {
    pub de: String,
    pub en: String,
}

/// Vorgabe des Meetingpoint-Zusatzes in deutschen Ansagen.
pub const MP_ANSAGE_DE: &str = "Bitte zum Meetingpoint gehen.";
/// Vorgabe des Meetingpoint-Zusatzes in englischen Ansagen.
pub const MP_ANSAGE_EN: &str = "Please proceed to the meeting point.";

impl Default for MeetingpointConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            require_umpire: false,
            strict_auto_assign: false,
            auto_call: AutoCallConfig::default(),
            missing_warn_enabled: false,
            missing_warn_minutes: 5,
            missing_announce_enabled: false,
            missing_announce_minutes: 5,
            field_check_enabled: false,
            announce_text_de: MP_ANSAGE_DE.to_string(),
            announce_text_en: MP_ANSAGE_EN.to_string(),
        }
    }
}

impl MeetingpointConfig {
    /// Zusatz für die Vorbereitungs-Ansage, `None` bei ausgeschaltetem
    /// Meetingpoint. Leere Texte bleiben leer (= bewusst kein Zusatz);
    /// gekappt, damit kein Romantext in jede Ansage gerät.
    pub fn ansage_zusatz(&self) -> Option<MpAnsageZusatz> {
        if !self.enabled {
            return None;
        }
        let kappen = |s: &str| s.trim().chars().take(MP_ANSAGE_MAX).collect::<String>();
        Some(MpAnsageZusatz {
            de: kappen(&self.announce_text_de),
            en: kappen(&self.announce_text_en),
        })
    }

    /// Wirkt der strikte Modus? Nur zusammen mit dem Meetingpoint.
    pub fn strict(&self) -> bool {
        self.enabled && self.strict_auto_assign
    }

    /// Läuft die Aufruf-Automatik, und in welcher Betriebsart?
    pub fn auto_call_mode(&self) -> AutoCallMode {
        match (self.enabled, self.auto_call.mode) {
            (true, m @ (AutoCallMode::Fest | AutoCallMode::Restzeit)) => m,
            _ => AutoCallMode::Aus,
        }
    }
}

/// Turnierquelle: BTP oder ein in badhub organisiertes Turnier, dessen Stand
/// der Turnierkern lokal faltet (ADR-0084 in badhub, Spec
/// `docs/features/turnierquelle.md`).
///
/// Ein unbekannter Wert (etwa aus einer neueren Version nach einem Downgrade)
/// wird als BTP gelesen, statt die ganze Konfiguration unlesbar zu machen.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QuelleArt {
    /// badhub-Turnier über das Turnierpaket (`badhub_turnier`); lesend seit
    /// Paket L2, schreibend unter der Lease seit L3.
    Badhub,
    /// Punktspiel (Ligabegegnung) aus badhub, Live-Scoring für Punktspiele
    /// (`punktspiel`, `docs/features/punktspiel.md`). Ohne Kern und Lease.
    Punktspiel,
    /// Badminton Tournament Planner über TP-Network (`config.btp`). Steht
    /// zuletzt, weil serde `other` nur an der letzten Variante erlaubt.
    #[default]
    #[serde(other)]
    Btp,
}

/// Gekoppeltes badhub-Turnier (Quelle `badhub`, Paket L2).
///
/// Bewusst **ohne** das Gerätetoken: Das liegt verschlüsselt neben dem
/// Turnierpaket unter `turniere/<uuid>/` (`quelle::badhub::ablage`). So reist
/// es weder im Umzugs-Bündel mit, noch geht es verloren, wenn eine ältere
/// Version die Konfiguration ohne diesen Block zurückschreibt.
///
/// Wird nur vom Kern gesetzt (Kopplung), nie vom Einrichtungsassistenten
/// (`keep_host_managed_fields`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BadhubTurnierConfig {
    /// UUID des Turniers in badhub (`torg_turniere.uuid`); benennt das
    /// Verzeichnis `turniere/<uuid>/`. Leer = nicht gekoppelt.
    #[serde(default)]
    pub uuid: String,
    /// Turnier-ID in badhub (nur zur Anzeige und für Logs).
    #[serde(default)]
    pub id: i64,
    /// Turniername aus der Kopplung.
    #[serde(default)]
    pub name: String,
    /// API-Basis zum Zeitpunkt der Kopplung, z. B.
    /// `https://test.badhub.de/api/torg/v1`. Das Token gilt nur dort; ein
    /// späterer Wechsel des Testsystem-Schalters schickt es nicht an das
    /// andere System.
    #[serde(default)]
    pub basis: String,
    /// Gerätename, unter dem dieser PC in badhub gekoppelt ist.
    #[serde(default)]
    pub geraet_name: String,
    /// GUID der Turnierseite in badhub (`turnier.guid` im Turnierpaket): die
    /// turnier.de-GUID, wenn das Turnier eine hat, sonst die eigene UUID.
    /// Unter ihr laufen Liveticker, Check-In und Aushang — sonst landete der
    /// Stand unter der GUID, die zuletzt im Feld „Turnier bei turnier.de“
    /// stand (Köpi-Cup 2027 auf Test, 20.11.2026). Leer bei Kopplungen von
    /// vor v0.9.453 und bei badhub ohne das Feld → [`Self::turnier_guid`]
    /// nimmt die UUID.
    #[serde(default)]
    pub guid: String,
}

impl BadhubTurnierConfig {
    /// Ist ein Turnier gekoppelt?
    pub fn gekoppelt(&self) -> bool {
        !self.uuid.trim().is_empty() && !self.basis.trim().is_empty()
    }

    /// Turnier-GUID für Liveticker, Check-In und Aushang in kanonischer Form:
    /// `guid`, hilfsweise die UUID; `None` ohne Kopplung.
    pub fn turnier_guid(&self) -> Option<String> {
        if !self.gekoppelt() {
            return None;
        }
        kanonische_guid(&self.guid).or_else(|| kanonische_guid(&self.uuid))
    }
}

/// Gekoppeltes Punktspiel (Quelle `punktspiel`).
///
/// Wie beim badhub-Turnier **ohne** das Gerätetoken: das liegt verschlüsselt
/// unter `punktspiele/<uuid>/` (`quelle::punktspiel`). Wird nur von der
/// Kopplung gesetzt, nie vom Einrichtungsassistenten
/// (`keep_host_managed_fields`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PunktspielConfig {
    /// Kennung der Begegnung in badhub (`ls_begegnungen.uuid`). Unter ihr
    /// läuft auch der Liveticker. Leer = nicht gekoppelt.
    #[serde(default)]
    pub uuid: String,
    /// „Heim – Gast“ aus der Kopplung.
    #[serde(default)]
    pub name: String,
    /// API-Basis zum Zeitpunkt der Kopplung, z. B.
    /// `https://badhub.de/api/ls/v1`. Das Token gilt nur dort.
    #[serde(default)]
    pub basis: String,
    /// Gerätename, unter dem dieser PC in badhub gekoppelt ist.
    #[serde(default)]
    pub geraet_name: String,
}

impl PunktspielConfig {
    /// Ist ein Punktspiel gekoppelt?
    pub fn gekoppelt(&self) -> bool {
        !self.uuid.trim().is_empty() && !self.basis.trim().is_empty()
    }
}

/// Gesamte App-Konfiguration.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AppConfig {
    /// Woher der Turnierstand kommt (badhub `docs/features/bts_light_steuerung.md`).
    /// Fehlt der Eintrag — jede Konfiguration von vor Paket L1 —, gilt BTP.
    #[serde(default)]
    pub quelle: QuelleArt,
    /// Gekoppeltes badhub-Turnier (nur bei `quelle = badhub` wirksam).
    #[serde(default)]
    pub badhub_turnier: BadhubTurnierConfig,
    /// Ordner für die Notfall-Sicherung eines badhub-Turniers
    /// (`notfall-<uuid>.btsk`, Paket S2), z. B. USB-Stick oder Netzlaufwerk.
    /// Leer = keine Sicherung (Vorgabe).
    #[serde(default)]
    pub badhub_notfall_ordner: String,
    /// Gekoppeltes Punktspiel (nur bei `quelle = punktspiel` wirksam).
    #[serde(default)]
    pub punktspiel: PunktspielConfig,
    /// Kein Liveticker-Push an badhub. Nur für ein Punktspiel ohne Oberfläche
    /// (`kopflos`): dort gibt es kein Liveticker-Passwort, der Punktestand
    /// geht mit den Meldungen des Punktspiels an badhub. Vorgabe aus — jede
    /// bestehende Einrichtung sendet unverändert.
    #[serde(default)]
    pub liveticker_aus: bool,
    pub btp: BtpConfig,
    pub badhub: BadhubConfig,
    /// Diagnose-Logs automatisch an badhub.de hochladen, damit Fehler über
    /// alle Installationen hinweg auswertbar sind.
    ///
    /// Bei einer **Neuinstallation** steht der Schalter auf **an** (siehe
    /// [`AppConfig::neu_installation`]) — sonst erreicht uns von genau den
    /// Turnieren, bei denen etwas schiefgeht, typischerweise nichts. Der
    /// Assistent zeigt das Häkchen gesetzt; die Turnierleitung kann es dort
    /// jederzeit bewusst abwählen (Opt-out).
    ///
    /// `#[serde(default)]` (= `false`) gilt nur für Konfigurationsdateien
    /// **ohne** dieses Feld. Das sind bestehende Installationen aus der Zeit
    /// vor dem Schalter — die werden bewusst **nicht** stillschweigend
    /// eingeschaltet, denn ein Update ist keine Neuinstallation.
    #[serde(default)]
    pub upload_logs: bool,
    /// Zufällige, dauerhafte Installations-ID (vom Frontend erzeugt) –
    /// ordnet hochgeladene Logs einer Installation zu und ist zugleich der
    /// Namespace im Cloud-Relay.
    #[serde(default)]
    pub install_id: String,
    /// turnier.de-Turnier-GUID (kanonisch: `8-4-4-4-12`, Großschreibung).
    /// **Pflicht** für den Liveticker-Push: badhub führt jedes Turnier eines
    /// Verbandszugangs als eigenes Kind-Turnier unter dieser GUID (ADR 0054),
    /// sonst überschrieben sich zwei parallele Turniere gegenseitig.
    ///
    /// Ursprünglich lebte der Wert nur im Check-In-Block. Der Lader übernimmt
    /// ihn von dort einmalig und **spiegelt** dieses Feld danach immer nach
    /// `checkin.tournament_uuid` zurück — so bleiben die Check-In-Leser
    /// unverändert, und eine ältere Version nach einem Rückrollen findet ihre
    /// GUID an der gewohnten Stelle. `#[serde(default)]` hält ältere
    /// Konfigurationsdateien lesbar.
    #[serde(default)]
    pub tournament_uuid: String,
    /// Verbindungsart für die Tablets (LAN oder Cloud). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub connection_mode: ConnectionMode,
    /// Verschlüsselte LAN-Strecke (ADR 0047). `#[serde(default)]` hält
    /// ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub tls: TlsConfig,
    /// Ansage-Slave-Modus (Mehr-Hallen): diese Instanz liest nur BTP und sagt
    /// ihre Halle (`announce.announce_hall`) an — KEIN Liveticker-Push, KEINE
    /// Auto-Feldvergabe, KEIN Tablet-Server/mDNS/Relay. Für einen zweiten
    /// Rechner in der anderen Halle, der nur Ansagen macht (Master steuert).
    /// `#[serde(default)]` hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub slave_mode: bool,
    /// „BTP nur lesen“ (Spec `btp-nur-lesen`): Ein anderes Programm führt BTP;
    /// bts-light liest nur und pusht an den Liveticker — kein Schreibweg nach
    /// BTP (`quelle::btp_nur_lesen`). Standard: aus. Wirkt nur bei Quelle BTP.
    #[serde(default)]
    pub btp_nur_lesen: bool,
    /// Cloud-Ansage-Slave (Mehr-Hallen über Cloud, B1a): Namespace/Kopplungs-Code
    /// des MASTERS. Ist er gesetzt UND `slave_mode` aktiv, holt diese Instanz die
    /// Hallen-Matches + Freitext NICHT aus BTP, sondern aus dem Cloud-Relay des
    /// Masters und sagt sie lokal an. Leer = klassischer LAN-Slave (liest BTP).
    /// `#[serde(default)]` hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub master_namespace: String,
    /// Transport-Bündelung der fernen Halle (ADR 0048). Wirkt nur zusammen
    /// mit `slave_mode` und gesetztem `master_namespace`.
    /// `#[serde(default)]` hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub slave_mux: SlaveMuxConfig,
    /// Einstellungen der gesprochenen Feld-Ansagen. `#[serde(default)]`
    /// hält ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub announce: AnnounceConfig,
    /// Hochwertige Cloud-Ansage über Azure Neural TTS (opt-in). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub azure_tts: AzureTtsConfig,
    /// Einstellungen der Court-Monitor-Anzeige. `#[serde(default)]` hält
    /// ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub court_monitor: CourtMonitorConfig,
    /// Turnierweite Anzeige-Optionen (Vereinsnamen/-logos). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub display: DisplayConfig,
    /// „Bälle am Tablet zählen" (Spec `tablet-ballzaehler`, ADR 0093):
    /// Zähler am Zähl-Tablet, Zahl mit dem Ergebnis als `Match.Shuttles`
    /// nach BTP. Standard **aus**; `#[serde(default)]` hält ältere
    /// Konfigurationsdateien lesbar. Unabhängig vom Schalter tragen alle
    /// Match-Writes die Ballzahl mit, die BTP schon hat.
    #[serde(default)]
    pub shuttle_counter: bool,
    /// Richtzeit der Behandlungspause (Spec `verletzungsunterbrechung`, ADR
    /// 0095): nach so vielen Sekunden wird die Behandlungsuhr am Tablet rot
    /// und zählt weiter. Turnier-Konvention, keine Regel — deshalb kein
    /// „aus". Gelesen wird sie nur über [`AppConfig::richtzeit_s`] (klemmt).
    #[serde(default)]
    pub injury_guide_seconds: RichtzeitS,
    /// Einstellungen des Aufruf-Timers (1./2./3. Aufruf). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub call_timer: CallTimerConfig,
    /// Startzeit-Prognose (Spec `spielzeiten-prognose`). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub prediction: PredictionConfig,
    /// Automatische Hallen-Vorverteilung (Spec `hallen-vorverteilung`).
    /// `#[serde(default)]` hält ältere Konfigurationsdateien lesbar;
    /// Default ist **aus**.
    #[serde(default)]
    pub hall_prefill: HallPrefillConfig,
    /// Druck der Schiedsrichterzettel (Spec
    /// `schiedsrichterzettel-autodruck`). `#[serde(default)]` hält ältere
    /// Konfigurationsdateien lesbar; Default ist **aus**.
    #[serde(default)]
    pub print: PrintConfig,
    /// Zähltafelbediener-Verwaltung (ADR 0007). `#[serde(default)]` hält
    /// ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub scorekeeper: ScorekeeperConfig,
    /// Einstellungen der automatischen Feldvergabe. `#[serde(default)]` hält
    /// ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub auto_assign: AutoAssignConfig,
    /// Hallen-Check-In (ADR 0009). `#[serde(default)]` hält ältere
    /// Konfigurationsdateien lesbar.
    #[serde(default)]
    pub checkin: CheckinConfig,
    /// Schiedsrichtermanagement (globale Schalter; Turnierdaten liegen in
    /// einer eigenen Datei, ADR 0022). `#[serde(default)]` hält ältere
    /// Konfigurationsdateien lesbar.
    #[serde(default)]
    pub officials: OfficialsConfig,
    /// Meetingpoint (Spec `meetingpoint-spielbereit`). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub meetingpoint: MeetingpointConfig,
    /// Disziplin/Klasse→Halle-Regeln (Mehr-Hallen): schränken die Feldvergabe
    /// ein (manuell + automatisch). Leer = keine Einschränkung. `#[serde(default)]`
    /// hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub discipline_hall_rules: Vec<DisciplineHallRule>,
    /// Turnierlogo für den badhub-Liveticker (Upload in den Einstellungen).
    /// `#[serde(default)]` hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub tournament_logo: LogoConfig,
    /// TP-Datei an badhub (Pfad + gebundene GUID). `#[serde(default)]` hält
    /// ältere Konfigurationsdateien lesbar; eine ältere App-Version verwirft
    /// den Block beim nächsten Speichern (hinnehmbar, Spec).
    #[serde(default)]
    pub tp_upload: TpUploadConfig,
    /// Vom Operator gesperrte Felder (CourtIDs) – werden nicht automatisch
    /// belegt. bts-light-seitig, persistiert über Neustarts. `#[serde(default)]`
    /// hält ältere Konfigurationsdateien lesbar.
    #[serde(default)]
    pub locked_courts: Vec<i64>,
    /// Nach wie vielen **Sekunden** ein Spiel, das nach seinen Sätzen fertig
    /// aussieht, dessen Feld aber belegt bleibt, in der Turnierleitungs-Sicht
    /// gemeldet wird (Spec `tl-warnung-fertiges-spiel`). `0` = Warnung aus.
    ///
    /// Konfigurierbar, weil das der **einzige Rollback-Weg** einer reinen
    /// Anzeige ist: Meldet sie im laufenden Turnier zu oft falsch, muss man
    /// sie abstellen können, ohne eine neue Version einzuspielen.
    /// `#[serde(default = …)]` hält ältere Konfigurationsdateien lesbar.
    #[serde(default = "default_fertig_warnung_s")]
    pub finished_warning_seconds: u32,
    /// Turnier, zu dem [`Self::locked_courts`] gehört (BTP-Turniername).
    ///
    /// BTP vergibt CourtIDs je Turnier neu — eine Sperre vom Vortag träfe
    /// sonst am nächsten Turnier ein beliebiges anderes Feld (ADR 0044).
    /// Wechselt der Turniername im Snapshot, werden die Sperren verworfen.
    /// Leer = „Turnier unbekannt" (Configs von vor v0.9.258); dann greift
    /// die erste Sperre und schreibt den Namen mit.
    #[serde(default)]
    pub locked_courts_tournament: String,
    /// Ist die automatische Feldvergabe in der Turnierleitungs-Sicht
    /// angehalten? Gesetzt ausschließlich über `TlAction::SetAutoAssign`
    /// (Host-verwaltet, siehe `keep_host_managed_fields`).
    ///
    /// Lebte bis v0.9.322 nur im Arbeitsspeicher — nach Neustart, Update
    /// oder dem Speichern der Einstellungen lief die Automatik wieder
    /// (Roadmap 06.09.2026). `#[serde(default)]` = nicht pausiert.
    #[serde(default)]
    pub auto_assign_paused: bool,
    /// Turnier, zu dem [`Self::auto_assign_paused`] gehört (BTP-Turniername,
    /// Muster ADR 0044). Meldet BTP ein anderes Turnier, verfällt die Pause.
    #[serde(default)]
    pub auto_assign_paused_tournament: String,
    /// PIN für das Einstellungs-Menü am Zähltablett (Feldwechsel ohne QR).
    /// Reiner Bedien-Schutz gegen versehentliche Änderungen durch Helfer –
    /// KEINE Sicherheitsgrenze (der echte Kiosk-Lock liegt im Kiosk-Browser).
    /// Default „0000"; pro Verleih-Set änderbar. `#[serde(default = …)]` hält
    /// ältere Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default = "default_tablet_settings_pin")]
    pub tablet_settings_pin: String,
    /// Turnierleitungs-Oberfläche im Browser (ADR 0012/0012). `#[serde(default)]`
    /// hält ältere Konfigurationsdateien lesbar; der Default ist **aus**.
    #[serde(default)]
    pub tl_web: TlWebConfig,
    /// Raster-Anordnung der Felder je Halle (Felderübersicht + TL-Web).
    /// `#[serde(default)]` hält ältere Konfigurationsdateien lesbar; Default
    /// leer = Fließ-Darstellung ohne festes Raster.
    #[serde(default)]
    pub hall_layouts: Vec<HallLayoutConfig>,
    /// Farb-Übersteuerungen je Halle (Spec hallen-farben, ADR 0031). Bewusst
    /// eine EIGENE namensbasierte Zuordnung neben `hall_layouts` — eine Halle
    /// kann eine Farbe ohne Raster haben (und umgekehrt). Leer = alle Hallen
    /// bekommen ihre Farbe aus der Auto-Palette (`hall_colors::HALL_PALETTE`,
    /// ADR 0032). `#[serde(default)]` hält ältere Konfigurationsdateien
    /// lesbar.
    #[serde(default)]
    pub hall_colors: Vec<HallColorConfig>,
    /// A2 / ADR 0017 (Reconnect-Wahrheit): Rückfall auf das alte
    /// rev-Zähler-Verhalten. `false` (Default) = NEUES Ownership-Verhalten
    /// aktiv — nach einem Tablet-Reconnect entscheidet der Slot-Halter, wessen
    /// Stand gilt (Server/Relay liefern die Autorität im `StateRestore`).
    /// `true` = Legacy: der Server setzt `authoritative` immer auf `true` und
    /// das Tablet entscheidet wie bisher selbst per rev-Zähler — der
    /// Laufzeit-Rollback im laufenden Turnier, falls das neue Verhalten
    /// Probleme macht. Server/Relay lesen das Flag bei JEDER
    /// Reconnect-Entscheidung frisch aus der `config.json`, damit der Schalter
    /// ohne App-Neustart greift. `#[serde(default)]` hält ältere
    /// Konfigurationsdateien ohne dieses Feld lesbar.
    #[serde(default)]
    pub reconnect_legacy_rev: bool,
}

/// Standard-Richtzeit der Behandlungspause: fünf Minuten.
pub const RICHTZEIT_STANDARD_S: u32 = 300;
/// Kürzeste einstellbare Richtzeit (1 min).
pub const RICHTZEIT_MIN_S: u32 = 60;
/// Längste einstellbare Richtzeit (30 min) — wer „rot" nicht will, stellt
/// sie hierauf.
pub const RICHTZEIT_MAX_S: u32 = 1800;

/// Richtzeit in Sekunden, als eigener Typ nur wegen des Standardwerts:
/// `AppConfig` leitet `Default` ab, ein blankes `u32` stünde dann bei einer
/// frisch angelegten Config auf 0 (→ geklemmt 1 min statt 5 min).
/// `transparent`: In `config.json` und im Frontend bleibt es eine Zahl.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct RichtzeitS(pub u32);

impl Default for RichtzeitS {
    fn default() -> Self {
        RichtzeitS(RICHTZEIT_STANDARD_S)
    }
}

impl AppConfig {
    /// Wirksame Richtzeit in Sekunden, geklemmt auf
    /// [`RICHTZEIT_MIN_S`]..=[`RICHTZEIT_MAX_S`] — eine von Hand verstellte
    /// `config.json` (0, 10, 99999) erreicht das Tablet nie ungeprüft.
    pub fn richtzeit_s(&self) -> u32 {
        self.injury_guide_seconds
            .0
            .clamp(RICHTZEIT_MIN_S, RICHTZEIT_MAX_S)
    }
}

/// Standard-Frist der „Spiel scheint fertig"-Warnung: eine Minute, wie vom
/// Turnierleiter angefragt (Spec tl-warnung-fertiges-spiel).
fn default_fertig_warnung_s() -> u32 {
    60
}

/// Standard-PIN fürs Tablet-Einstellungsmenü (überschreibbar in der Config).
fn default_tablet_settings_pin() -> String {
    "0000".to_string()
}

/// Ecke, in der die Feld-Nummerierung beginnt — aus Sicht der
/// Turnierleitung auf die Halle geschaut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutOrigin {
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

/// Anordnung der Felder einer Halle als Raster. Host-Einstellung: Alle
/// Geräte zeigen dasselbe Raster — sonst meinte „das Feld links unten"
/// auf jedem Tablet ein anderes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HallLayoutConfig {
    pub hall: String,
    pub columns: u8,
    pub origin: LayoutOrigin,
    /// Richtungswechsel je Reihe (Schlangen-Nummerierung), wie Hallen
    /// mit 1-2-3 / 6-5-4 zählen. Bei `vertical` gilt sie je Spalte.
    pub serpentine: bool,
    /// Spaltenweise statt reihenweise nummerieren (Feld 1 an der Start-Ecke,
    /// Feld 2 in derselben Spalte weiter weg von der Start-Reihe, bis die
    /// Spalte voll ist, dann die nächste Spalte). `#[serde(default)]` hält
    /// Konfigurationen aus v0.9.178 (vor dieser Option) lesbar — dort galt
    /// ausschließlich die reihenweise Zählung, also `false`.
    #[serde(default)]
    pub vertical: bool,
}

/// Farb-Übersteuerung einer Halle (Spec hallen-farben, ADR 0031/0033).
/// `color` ist immer ein Palettenton als lowercase `#rrggbb` — validiert
/// am einzigen Schreibpunkt `upsert_hall_color`, damit der Draht überall
/// den Hex-Wert selbst tragen kann.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HallColorConfig {
    pub hall: String,
    pub color: String,
}

/// Ein gekoppeltes Turnierleitungs-Gerät (ADR 0012).
///
/// Das `token` ist der Zugang — **vom Turnier-PC ausgestellt**, damit die
/// `install_id` (Relay-Namespace, Log-Kennung, Host-Slot, Azure-Erbe) den
/// Master nicht verlässt. Es liegt im Klartext in der `config.json`, wie die
/// bereits dort stehenden Passwörter: Wer Zugriff auf den Turnier-PC hat, hat
/// ohnehin alles.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TlDevice {
    /// Stabile Kennung des Geräts — taucht im Protokoll auf, damit
    /// nachvollziehbar bleibt, wer was ausgelöst hat.
    pub id: String,
    /// Der Zugang. Wird nie protokolliert und nie exportiert.
    pub token: String,
    /// Was die Turnierleitung in der Geräteliste liest („Tablet Meeting
    /// Point"). Bleibt am Host — der Relay bekommt nur die Tokens.
    pub label: String,
    pub created_at_ms: u64,
    /// Optionale Bindung an eine Halle. Leer = keine Einschränkung; in dieser
    /// Stufe noch nicht erzwungen, aber vorgesehen, damit ein Helfer der
    /// zweiten Halle später nicht versehentlich in der ersten vergibt.
    pub hall: String,
    /// Gewähltes Panel-Profil (Spec tl-web-panelsystem, ADR 0025). Leer =
    /// `TlWebConfig.default_profile_id` (bzw. das eingebaute Standardprofil,
    /// wenn auch das leer ist). Kein eigenes `#[serde(default)]` nötig — der
    /// Container trägt bereits `#[serde(default)]`, das deckt fehlende
    /// Felder in jeder Tiefe ab (siehe `tl_device_without_hall_loads_unrestricted`).
    /// Wird bewusst NICHT vom Identitäts-Export mitgenommen (bleibt lokal an
    /// diesem Gerät hängen, wie Token/Label).
    pub profile_id: String,
}

/// Turnierleitungs-Oberfläche im Browser (ADR 0012/0012). Opt-in —
/// standardmäßig **aus** (`enabled: false`, keine Geräte), damit Turniere
/// ohne sie unverändert laufen.
///
/// Der Schalter ist zugleich die Sicherung des schreibenden Cloud-Pfads: Der
/// Relay kennt Turnierleitungs-Geräte **ausschließlich** über die vom Host
/// gepushten Tokens. Bleibt das Feature aus, pusht der Host nichts, die
/// Token-Zuordnung im Relay bleibt leer, und jede Anfrage endet abgewiesen,
/// bevor neuer Code Zustand berührt.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TlWebConfig {
    /// Oberfläche freigeschaltet?
    pub enabled: bool,
    /// Die gekoppelten Geräte. Entfernen = Zugang entziehen; mehr braucht
    /// der Widerruf nicht.
    pub devices: Vec<TlDevice>,
    /// Der Panel-Profil-Katalog (Spec tl-web-panelsystem, ADR 0024/0025) —
    /// installationsweit, nicht turniergebunden (Profile sind
    /// geräteklassen-, keine Turnierdaten). Angelegt/bearbeitet/gelöscht
    /// wird ausschließlich über `TlAction` aus `tl.html` (R1 greift hier
    /// nicht, siehe ADR 0024), nie über den Setup-Assistenten — deshalb
    /// schützt `keep_host_managed_fields` dieses Feld wie `devices`.
    ///
    /// Kein eigenes `#[serde(default)]`: Dieser Struct trägt bereits
    /// `#[serde(default)]` auf Container-Ebene (siehe oben), das deckt jedes
    /// fehlende Feld ab — anders als `HallLayoutConfig.vertical`, dessen
    /// Struct KEINEN Container-Default hat. Ein weiteres `#[serde(default)]`
    /// hier wäre redundant.
    pub profiles: Vec<TlPanelProfile>,
    /// Turnierweiter Standard, wenn ein Gerät kein eigenes Profil gewählt
    /// hat. Leer = eingebautes Standardprofil (`tl.html` kennt es, ohne dass
    /// es hier ein Element bräuchte). Selbe Begründung wie bei `profiles`:
    /// kein eigenes `#[serde(default)]` nötig.
    pub default_profile_id: String,
}

impl TlWebConfig {
    /// Nimmt ein neu gekoppeltes Gerät auf.
    ///
    /// Fehler statt stiller Ablehnung, wenn die Liste voll ist: Der Relay
    /// verwirft eine zu lange Liste vollständig, und das bliebe sonst
    /// unbemerkt, bis niemand mehr durchkommt. Die Grenze ist die geteilte
    /// aus `relay-proto` — beide Seiten müssen dieselbe Zahl meinen.
    pub fn add_device(&mut self, device: TlDevice) -> Result<(), String> {
        if device.token.trim().is_empty() || device.id.trim().is_empty() {
            return Err("Gerät ohne Kennung oder Zugang.".to_string());
        }
        // Reserviert für den Kern-Zugang von badhub (Paket L3) — ein normales
        // Gerät mit dieser Kennung dürfte sonst Kernbefehle senden.
        if device.id.trim() == relay_proto::TL_GERAET_KERN {
            return Err("Diese Gerätekennung ist reserviert.".to_string());
        }
        if self.devices.iter().any(|d| d.id == device.id) {
            return Err("Dieses Gerät ist schon gekoppelt.".to_string());
        }
        if self.devices.len() >= relay_proto::MAX_TL_DEVICES_MIRRORED {
            return Err(format!(
                "Mehr als {} gekoppelte Geräte kann der Relay nicht führen — \
                 bitte alte Kopplungen entfernen.",
                relay_proto::MAX_TL_DEVICES_MIRRORED
            ));
        }
        self.devices.push(device);
        Ok(())
    }

    /// Entzieht einem Gerät den Zugang. `true`, wenn es eines gab.
    ///
    /// Mehr braucht der Widerruf nicht: Der nächste Push nennt das Gerät
    /// nicht mehr, und der Relay ersetzt seine Liste damit vollständig.
    pub fn remove_device(&mut self, id: &str) -> bool {
        let vorher = self.devices.len();
        self.devices.retain(|d| d.id != id);
        self.devices.len() != vorher
    }
}

/// Seite, auf der die Warteliste/Ergebnis-Spalte im Panel-System erscheint
/// (Spec tl-web-panelsystem). Muster [`LayoutOrigin`]: Rust-Enum statt
/// String, `rename_all = "snake_case"` liefert dieselbe Wire-Form wie
/// `relay_proto::TlListPositionWire`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlListPosition {
    Right,
    Bottom,
}

/// Nach welcher Achse das Panel „Spielzeiten" gruppiert (Spec
/// `tl-sicht-feinschliff`, Punkt 1). Muster [`TlListPosition`]: Rust-Enum
/// statt String, `rename_all = "snake_case"` liefert dieselbe Wire-Form wie
/// `relay_proto::TlTimeStatsAxisWire`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlTimeStatsAxis {
    /// Klasse × Disziplin („HE-A") — die ursprüngliche Ansicht.
    ///
    /// Bewusst **ohne** `#[serde(other)]`-Auffang: Serde verlangt den auf
    /// der letzten Variante, und dieselbe Lücke hat der Nachbar
    /// [`TlListPosition`] seit jeher. Folge: Rollt jemand von einer
    /// künftigen Version mit einer fünften Achse zurück, scheitert das
    /// Laden der `config.json`. Wenn das je auftritt, gehört der Auffang
    /// an BEIDE Enums — nicht nur hier.
    Group,
    /// Nur die Klasse, über alle Disziplinen.
    Class,
    /// Nur die Disziplin, über alle Klassen.
    Discipline,
    /// Nur die Halle. Bei Ein-Hallen-Turnieren nicht wählbar.
    Hall,
}

impl Default for TlTimeStatsAxis {
    /// **Zugleich die fachliche Vorgabe**, anders als bei
    /// [`TlListPosition`]: Ein Profil, das die Einstellung noch nicht
    /// kennt (jedes vor v0.9.231 gespeicherte), landet damit auf der
    /// bisherigen Ansicht — für niemanden ändert sich etwas, der nichts
    /// umstellt (Akzeptanzkriterium A1.2).
    fn default() -> Self {
        Self::Group
    }
}

impl Default for TlListPosition {
    /// Reiner Serde-Nothilfe-Wert für ein einzelnes, unvollständig
    /// gespeichertes Profil (siehe `TlDisplaySettings`) — **nicht** die
    /// fachliche Vorgabe. Das eingebaute Standardprofil (Liste rechts) lebt
    /// in `tl.html`, nicht hier.
    fn default() -> Self {
        Self::Right
    }
}

/// Ein einzelnes Panel innerhalb eines [`TlPanelProfile`]: Sichtbarkeit +
/// relative Höhe. `key` benennt den Abschnitt (`"courts"`, `"walkovers"`,
/// `"scorekeepers"`, `"officials"`, `"queue_called"`, `"queue_ready"`,
/// `"queue_waiting"`, `"queue_no_hall"`, `"finished"`) — als String statt
/// Enum, damit künftige Panels ohne Protokolländerung dazukommen können.
///
/// `#[serde(default)]` auf Container-Ebene: Ein einzelnes Profil-Element,
/// dem (z. B. nach einer künftigen Erweiterung) ein Feld fehlt, soll das
/// Laden der GANZEN `config.json` nicht zum Scheitern bringen — Muster
/// [`TlDevice`], nicht [`HallLayoutConfig`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TlPanelSetting {
    pub key: String,
    pub visible: bool,
    /// Relative Höhen-Gewichtung; clientseitig gegen ein Mindestmaß
    /// geklammert (`tl.html`), hier unbeschränkt gespeichert.
    pub height_fr: f64,
    /// Zugeklappt? **Zweite, unabhängige Dimension neben `visible`**:
    /// ausgeblendet (`visible = false`) heißt „gar nicht da", zugeklappt
    /// heißt „Kopfzeile sichtbar, Inhalt eingeklappt". Beide Zustände
    /// liegen im Profil, überstehen also den Reload.
    ///
    /// Fehlt das Feld (Bestandsprofile), greift `false` — aufgeklappt,
    /// also das bisherige Verhalten.
    pub collapsed: bool,
    /// In welcher Spalte des Mehrspalten-Layouts das Panel steht —
    /// **1-basiert**, passend zu [`TlPanelProfile::columns`].
    ///
    /// `0`/fehlend heißt „Spalte 1". Die eine Ausnahme ist ein Profil, dem
    /// auch `columns` fehlt: Dort leitet `tl.html` die ganze Aufteilung aus
    /// `display.list_position` ab („rechts" = Felder links, Rest rechts).
    /// Diese Ableitung sitzt bewusst **nur dort** — der Host reicht die
    /// Zahlen durch und kennt die Panel-Fachlichkeit nicht.
    pub column: u8,
}

/// Turnierweite Anzeige-Optionen eines Panel-Profils — dieselben Schalter,
/// die vorher als lose `localStorage`-Werte in `tl.html` lebten (Spec
/// tl-web-panelsystem). Container-`#[serde(default)]` wie
/// [`TlPanelSetting`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TlDisplaySettings {
    pub show_numbers: bool,
    pub show_nations: bool,
    pub show_club_names: bool,
    pub show_club_logos: bool,
    pub show_discipline: bool,
    pub show_round: bool,
    pub show_group: bool,
    /// Geschätzte Restzeit laufender Spiele am Feld anzeigen (Spec
    /// `spielzeiten-prognose`, Etappe D)? Default aus, wie die anderen
    /// Zusatzfelder.
    pub show_court_remaining: bool,
    /// Aufrufe am Feld beliebig oft anbieten — auch über den dritten hinaus
    /// und auch bei laufendem Spiel (Feldtest 17.08.2026). Default aus:
    /// Dann endet der Knopf wie bisher nach dem dritten Aufruf.
    pub unlimited_court_calls: bool,
    /// Spiele mit noch offener Paarung **ausblenden** (Spec
    /// `tl-offene-paarungen`).
    ///
    /// **Bewusst invertiert benannt.** `TlDisplaySettings` ist
    /// `#[serde(default)]` mit reinen `bool`s — ein Feld, das in einer
    /// bestehenden `config.json` fehlt, kommt als `false` zurück. Hieße das
    /// Feld `show_open_matches`, stünde jedes Bestandsprofil nach dem
    /// Auto-Update auf „aus", und niemand sähe die neue Anzeige, bis er den
    /// Schalter findet. So herum gilt für alle Profile — alte wie neue — der
    /// gewollte Standard „anzeigen".
    pub hide_open_matches: bool,
    /// Setzplätze (`[1]`, `[3/4]`) **ausblenden** (Spec
    /// `setzplaetze-anzeigen`). Invertiert aus demselben Grund wie
    /// `hide_open_matches`: Bestandsprofile ohne das Feld zeigen sie.
    pub hide_seeds: bool,
    /// Suchfeld der Spielersuche **ausblenden** (Spec `tl-spielersuche`).
    /// Invertiert wie `hide_open_matches`: Bestandsprofile zeigen die Suche.
    /// Nur Anzeige, kein Zugriffsschutz (ADR 0081).
    pub hide_search: bool,
    /// Vier Verschiebe-Knöpfe (⤒ ↑ ↓ ⤓) an JEDER umsortierbaren Zeile der
    /// Warteliste statt nur „↑ an den Anfang" (Wunsch 06.09.2026: Ziehen ist
    /// auf manchen Geräten nicht praktikabel). Default aus — die Zeile wird
    /// damit spürbar breiter; wer es braucht, schaltet es im Profil ein.
    pub show_move_buttons: bool,
    /// Seit wann jede Seite einer wartenden/gerufenen Paarung nicht mehr
    /// auf dem Feld stand (Spec `tl-zuletzt-gespielt`). Default aus — hier
    /// ist „fehlt = aus" ausnahmsweise genau der gewollte Standard, deshalb
    /// nicht invertiert wie `hide_seeds`.
    pub show_last_played: bool,
    /// Geplante Zeit aus BTP an Wartelisten-Zeilen und beendeten Spielen
    /// (Spec `tl-zeitplan`). Default aus wie `show_last_played` — „fehlt =
    /// aus" ist der gewollte Standard, Bestandsprofile bleiben unverändert.
    pub show_planned_times: bool,
    pub list_position: TlListPosition,
    /// Achse des Panels „Spielzeiten" (Spec `tl-sicht-feinschliff`).
    /// Gehört ins Profil und nicht ins Gerät: Sie beschreibt, WAS gezeigt
    /// wird — dieselbe Regel, die das Panelsystem für alle Inhalts-Schalter
    /// zieht (einzige Ausnahme dort ist der Schriftgrößen-Zoom, eine reine
    /// Display-Eigenschaft).
    pub time_stats_axis: TlTimeStatsAxis,
}

/// Ein benanntes Panel-Profil: Panel-Sichtbarkeit/-Reihenfolge/-Höhe +
/// Anzeige-Optionen, an einem einzigen Ort statt auf drei Bedienstellen
/// verstreut (Spec tl-web-panelsystem, ADR 0024/0025). `panels`-Reihenfolge
/// = Panel-Reihenfolge auf der Seite.
///
/// Enthält **keine Personendaten** — reine Layout-/Sichtbarkeits-Angaben,
/// deshalb ohne Bedenken auf einer aus dem Internet erreichbaren Seite
/// pflegbar (ADR 0024) und ohne Bedenken im Identitäts-Export enthalten
/// (`identity_bundle` strippt dieses Feld NICHT, anders als `TlDevice`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TlPanelProfile {
    pub id: String,
    pub name: String,
    pub panels: Vec<TlPanelSetting>,
    pub display: TlDisplaySettings,
    /// Spaltenzahl des Seitenlayouts (1…3, feste Presets — kein freies
    /// Dashboard). `0`/fehlend = aus `display.list_position` ableiten:
    /// „rechts" ⇒ zwei Spalten (Felder links, alles Übrige rechts),
    /// „darunter" ⇒ eine Spalte. Damit sehen Bestandsprofile unverändert
    /// aus, ohne dass `list_position` entfernt werden müsste.
    ///
    /// Die Ableitung selbst steht **ausschließlich** in `tl.html`
    /// (`normalizedLayout()`) — hier wird nur gespeichert, was ankommt.
    pub columns: u8,
    /// Relative Spaltenbreiten, wie [`TlPanelSetting::height_fr`] bei den
    /// Panel-Höhen: leer = gleichmäßig. Geklammert wird clientseitig
    /// (`tl.html`), hier unbeschränkt gespeichert.
    pub column_widths: Vec<f64>,
    /// Last-Write-Wins-Marker — **immer** vom Host beim Speichern
    /// gestempelt (`tablet::tl::profile_save`), nie vom Client übernommen.
    pub updated_at_ms: u64,
}

impl AppConfig {
    /// Erlaubte Halle (BTP-`Location`-Name) für ein Match anhand seiner
    /// Disziplin (`Discipline::as_str()`), Konkurrenz (`event_name`) und
    /// Auslosung (`draw_name`). `None` = keine Einschränkung. Vorrang vom
    /// Engsten zum Weitesten: Stufe einer Konkurrenz → Stufe (ältere Regel
    /// ohne Konkurrenz) → Konkurrenz → Disziplin → Standard-Halle.
    pub fn allowed_hall_for(
        &self,
        discipline: &str,
        event_name: &str,
        draw_name: &str,
    ) -> Option<&str> {
        let gleich = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let leer = |a: &str| a.trim().is_empty();
        let dn = draw_name.trim();
        let ev = event_name.trim();
        let finde = |f: &dyn Fn(&DisciplineHallRule) -> bool| {
            self.discipline_hall_rules
                .iter()
                .find(|r| !leer(&r.hall) && f(r))
                .map(|r| r.hall.trim())
        };
        // Gleicher draw_name in zwei Disziplinen wäre mehrdeutig: Stufe und
        // Konkurrenz gelten nur in DERSELBEN Disziplin.
        let ganz =
            |r: &DisciplineHallRule| leer(&r.draw_name) || r.draw_name.trim() == GANZE_KONKURRENZ;
        let stufe_mit_konkurrenz = |r: &DisciplineHallRule| {
            r.discipline == discipline
                && !ganz(r)
                && gleich(&r.draw_name, dn)
                && !leer(&r.event_name)
                && gleich(&r.event_name, ev)
        };
        let stufe_alt = |r: &DisciplineHallRule| {
            r.discipline == discipline
                && !ganz(r)
                && gleich(&r.draw_name, dn)
                && leer(&r.event_name)
        };
        let konkurrenz = |r: &DisciplineHallRule| {
            r.discipline == discipline
                && ganz(r)
                && !leer(&r.event_name)
                && gleich(&r.event_name, ev)
        };
        let disziplin = |r: &DisciplineHallRule| {
            r.discipline == discipline && leer(&r.draw_name) && leer(&r.event_name)
        };
        let standard = |r: &DisciplineHallRule| r.discipline == STANDARD_HALLE;
        (!dn.is_empty() && !ev.is_empty())
            .then(|| finde(&stufe_mit_konkurrenz))
            .flatten()
            .or_else(|| (!dn.is_empty()).then(|| finde(&stufe_alt)).flatten())
            .or_else(|| (!ev.is_empty()).then(|| finde(&konkurrenz)).flatten())
            .or_else(|| finde(&disziplin))
            .or_else(|| finde(&standard))
    }

    /// Darf ein Match (Disziplin + Auslosung) auf ein Feld in `court_hall`
    /// (BTP-`Location`-Name, leer = keine Halle) vergeben werden? Ohne passende
    /// Regel: immer erlaubt.
    pub fn hall_allows_match(
        &self,
        discipline: &str,
        event_name: &str,
        draw_name: &str,
        court_hall: &str,
    ) -> bool {
        // Sicherung: ohne ermittelbare Hallenzuordnung (Ein-Hallen-Turnier oder
        // Feld ohne Location) NICHT blocken — sonst würde eine versehentlich
        // mitgeschleppte Regel die Vergabe lahmlegen.
        if court_hall.trim().is_empty() {
            return true;
        }
        match self.allowed_hall_for(discipline, event_name, draw_name) {
            None => true,
            Some(allowed) => court_hall.trim().eq_ignore_ascii_case(allowed),
        }
    }

    /// Legt die Raster-Anordnung einer Halle fest (oder ersetzt sie).
    ///
    /// Der Hallenname wird getrimmt gespeichert und beim Abgleich mit
    /// vorhandenen Einträgen Groß-/Kleinschreibung-unabhängig verglichen
    /// (wie `hall_allows_match`) — sonst würde aus „Halle 1 " gegenüber
    /// „halle 1" ein Duplikat statt eines Ersatzes, und `remove_hall_layout`
    /// fände die Zeile hinterher nie wieder.
    pub fn upsert_hall_layout(&mut self, mut layout: HallLayoutConfig) -> Result<(), String> {
        if layout.columns == 0 || layout.columns > 12 {
            return Err("Spaltenzahl muss zwischen 1 und 12 liegen.".to_string());
        }
        layout.hall = layout.hall.trim().to_string();
        self.hall_layouts
            .retain(|l| !l.hall.trim().eq_ignore_ascii_case(&layout.hall));
        self.hall_layouts.push(layout);
        Ok(())
    }

    /// Entfernt die Anordnung einer Halle — zurück zur Fließ-Darstellung.
    /// `true`, wenn es eine gab (trimmt + vergleicht Groß-/Kleinschreibung-
    /// unabhängig, siehe `upsert_hall_layout`).
    pub fn remove_hall_layout(&mut self, hall: &str) -> bool {
        let hall = hall.trim();
        let vorher = self.hall_layouts.len();
        self.hall_layouts
            .retain(|l| !l.hall.trim().eq_ignore_ascii_case(hall));
        self.hall_layouts.len() != vorher
    }

    /// Übersteuert die Farbe einer Halle (oder ersetzt die Übersteuerung).
    /// Gleiche Matching-Regeln wie `upsert_hall_layout`: getrimmt gespeichert,
    /// case-insensitiv ersetzt. Nur Palettentöne sind zulässig — das ist der
    /// EINZIGE Punkt mit Palettenzwang (ADR 0033), der Draht trägt danach
    /// den Hex-Wert selbst.
    pub fn upsert_hall_color(&mut self, hall: &str, color: &str) -> Result<(), String> {
        let hall = hall.trim();
        if hall.is_empty() {
            return Err("Halle darf nicht leer sein.".to_string());
        }
        let color = color.trim().to_lowercase();
        if !crate::hall_colors::HALL_PALETTE.contains(&color.as_str()) {
            return Err("Die Farbe muss ein Ton aus der Palette sein.".to_string());
        }
        // Voller `to_lowercase`-Vergleich statt `eq_ignore_ascii_case`:
        // Hallennamen tragen Umlaute („Süd"), und der Lese-Resolver
        // (`hall_colors::effective_hall_colors`) schlüsselt genauso —
        // sonst ersetzte „süd" die Zeile „SÜD" nie (Review 2026-08-16).
        let schluessel = hall.to_lowercase();
        self.hall_colors
            .retain(|c| c.hall.trim().to_lowercase() != schluessel);
        self.hall_colors.push(HallColorConfig {
            hall: hall.to_string(),
            color,
        });
        Ok(())
    }

    /// Entfernt die Farb-Übersteuerung einer Halle — zurück zur Auto-Palette.
    /// `true`, wenn es eine gab (Matching wie `upsert_hall_color`).
    pub fn remove_hall_color(&mut self, hall: &str) -> bool {
        let schluessel = hall.trim().to_lowercase();
        let vorher = self.hall_colors.len();
        self.hall_colors
            .retain(|c| c.hall.trim().to_lowercase() != schluessel);
        self.hall_colors.len() != vorher
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("Konfiguration konnte nicht gelesen werden: {0}")]
    Read(std::io::Error),
    #[error("Konfiguration konnte nicht geschrieben werden: {0}")]
    Write(std::io::Error),
    #[error("Konfiguration ist beschädigt: {0}")]
    Parse(#[from] serde_json::Error),
}

impl AppConfig {
    /// Zieht den **Betriebsteil** aus der geteilten Konfiguration in diese
    /// Wertkopie (Spec `einstellungen-entschlacken`, ADR 0111).
    ///
    /// Die Sync-Schleife und der badhub-Sender arbeiten mit einer Kopie vom
    /// Start der Übertragung. Seit die Funktions-Reiter ohne Neustart
    /// speichern, holen beide diesen Teil in jedem Durchlauf nach — sonst
    /// legte die Automatik weiter Spiele auf, obwohl sie ausgeschaltet ist.
    ///
    /// Bewusst **nicht** dabei: Verbindung, Quelle, Liveticker-Ziel und
    /// Turnier-Kennung (wirken nach einem Neustart, R3), der Meetingpoint
    /// (Merker der Vorab-Rotation) und `hall_prefill` (bisher nur aus der
    /// Kopie gelesen — eine Änderung wäre eine Verhaltensänderung).
    pub fn betrieb_uebernehmen(&mut self, von: &AppConfig) {
        self.auto_assign = von.auto_assign.clone();
        self.print = von.print.clone();
        self.scorekeeper = von.scorekeeper.clone();
        self.prediction = von.prediction.clone();
        self.checkin.enabled = von.checkin.enabled;
        self.checkin.missing_names_max = von.checkin.missing_names_max;
        self.discipline_hall_rules = von.discipline_hall_rules.clone();
        self.call_timer = von.call_timer.clone();
        self.tl_web.enabled = von.tl_web.enabled;
    }

    /// Die Turnier-GUID in kanonischer Form — oder `None`, wenn keine
    /// gültige eingetragen ist. Einzige Quelle für Push, Check-In und Links.
    ///
    /// Bei Quelle badhub mit gekoppeltem Turnier gilt die GUID aus der
    /// Kopplung ([`BadhubTurnierConfig::turnier_guid`]), nicht das Feld
    /// „Turnier bei turnier.de“: Das Turnier steht fest, ein dort stehen
    /// gebliebener Wert eines anderen Turniers darf den Liveticker nicht
    /// umleiten. Das Feld selbst bleibt unangetastet — zurück auf BTP gilt
    /// es wieder.
    /// GUID aus der badhub-Kopplung, wenn sie gilt (Quelle badhub, Turnier
    /// gekoppelt) — sonst `None`, und es bleibt beim Feld.
    fn badhub_guid(&self) -> Option<String> {
        match self.quelle {
            QuelleArt::Badhub => self.badhub_turnier.turnier_guid(),
            // Punktspiel: die Kennung der Begegnung ist zugleich die GUID
            // des Livetickers.
            QuelleArt::Punktspiel if self.punktspiel.gekoppelt() => {
                kanonische_guid(&self.punktspiel.uuid)
            }
            _ => None,
        }
    }

    /// Ist der Check-In einsatzbereit? Bei Quelle badhub mit der GUID aus der
    /// Kopplung, sonst unverändert [`CheckinConfig::is_ready`].
    pub fn checkin_bereit(&self) -> bool {
        // Ein Punktspiel hat keinen Check-In: die Meldeliste eines früheren
        // Turniers ginge sonst unter der Kennung der Begegnung an badhub.
        if self.quelle == QuelleArt::Punktspiel {
            return false;
        }
        match self.badhub_guid() {
            Some(_) => self.checkin.enabled,
            None => self.checkin.is_ready(),
        }
    }

    /// GUID für Check-In, Punktverlauf und Zettel: bei Quelle badhub die aus
    /// der Kopplung, sonst unverändert `checkin.tournament_uuid` (getrimmt).
    pub fn checkin_guid(&self) -> String {
        self.badhub_guid()
            .unwrap_or_else(|| self.checkin.tournament_uuid.trim().to_string())
    }

    pub fn tournament_uuid_kanonisch(&self) -> Option<String> {
        self.badhub_guid()
            .or_else(|| kanonische_guid(&self.tournament_uuid))
    }

    /// Pfad der TP-Datei für das **aktuelle** Turnier — nur, wenn die beim
    /// Wählen gebundene GUID zur heutigen kanonischen GUID passt. Beide Seiten
    /// werden normalisiert verglichen (`{…}`, Groß/Klein), damit eine andere
    /// Schreibweise nicht grundlos „Datei neu wählen" auslöst. Leerer Pfad,
    /// fehlende oder abweichende GUID → `None`.
    pub fn tp_datei_fuer_turnier(&self) -> Option<std::path::PathBuf> {
        // Für badhub-Turniere und Punktspiele gibt es keinen TP-Datei-Upload.
        if self.quelle != QuelleArt::Btp {
            return None;
        }
        let pfad = self.tp_upload.path.trim();
        if pfad.is_empty() {
            return None;
        }
        let aktuell = self.tournament_uuid_kanonisch()?;
        let gebunden = kanonische_guid(&self.tp_upload.tournament_uuid)?;
        (aktuell == gebunden).then(|| std::path::PathBuf::from(pfad))
    }

    /// Migration + Spiegel der Turnier-GUID (siehe Feld-Kommentar). Wird
    /// beim Laden gerufen; idempotent.
    pub fn spiegele_turnier_guid(&mut self) {
        if kanonische_guid(&self.tournament_uuid).is_none() {
            if let Some(alt) = kanonische_guid(&self.checkin.tournament_uuid) {
                self.tournament_uuid = alt;
            }
        }
        if let Some(k) = kanonische_guid(&self.tournament_uuid) {
            self.tournament_uuid = k.clone();
            self.checkin.tournament_uuid = k;
        }
    }

    /// Startwerte einer frischen Installation — das, was der Assistent beim
    /// allerersten Start anzeigt.
    ///
    /// Unterscheidet sich bewusst von [`Default::default`]: `default()` ist
    /// der neutrale Nullwert (und in Tests die Basis für `..Default::default()`),
    /// `neu_installation()` ist die **Auslieferungs-Einstellung**. Heute
    /// betrifft das nur [`Self::upload_logs`].
    pub fn neu_installation() -> Self {
        Self {
            upload_logs: true,
            ..Self::default()
        }
    }

    /// Lädt die Konfiguration aus einer JSON-Datei. Fehlt die Datei, werden
    /// die Startwerte einer Neuinstallation zurückgegeben (erster Start).
    pub fn load_from(path: &std::path::Path) -> Result<AppConfig, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(json) => {
                let mut cfg: AppConfig = serde_json::from_str(&json)?;
                // Turnierleitungs-Geräte ohne Zugang verwerfen. Ein leeres
                // Token ist kein Gerät, sondern ein Loch: Die Autorisierung
                // schlägt eingehende Tokens in dieser Liste nach, und eine
                // Anfrage OHNE Token träfe sonst auf einen leeren Eintrag —
                // und käme als vollwertiges Turnierleitungs-Gerät durch.
                // Solche Einträge entstehen durch handgeschriebene oder halb
                // geschriebene Dateien, nicht durch die Kopplung.
                let before = cfg.tl_web.devices.len();
                cfg.tl_web.devices.retain(|d| !d.token.trim().is_empty());
                let dropped = before - cfg.tl_web.devices.len();
                if dropped > 0 {
                    tracing::warn!(
                        "{dropped} Turnierleitungs-Gerät(e) ohne Zugang aus der Konfiguration verworfen"
                    );
                }
                // Turnier-GUID: altes Check-In-Feld übernehmen, Wurzelfeld
                // spiegeln (ADR 0054). Vor dem Push-URL-Schalter, damit ein
                // Fehler hier nicht den Testsystem-Schalter überspringt.
                cfg.spiegele_turnier_guid();
                // Abgeschaltete Sprachdienst-Werte auf den Nachfolger heben,
                // damit Auswahl im Frontend und Kern denselben Dienst zeigen.
                cfg.azure_tts.dienst = dienst_normalisiert(&cfg.azure_tts.dienst).to_string();
                // Slave-PC trägt die Geräte seiner Halle: alte Vorgabe „aus"
                // einmalig auf „an" heben (siehe `SlaveMuxConfig`).
                if !cfg.slave_mux.vorgabe_uebernommen {
                    cfg.slave_mux = SlaveMuxConfig::default();
                }
                // Produktiv- oder Testsystem? Die Push-URL ist die einzige
                // Wahrheit; Cloud-Relay und Diagnose-Logs haben keinen
                // Config-Zugriff und lesen den daraus gesetzten
                // Prozess-Schalter (siehe `crate::badhub_host`).
                crate::badhub_host::set_aus_push_url(&cfg.badhub.url);
                Ok(cfg)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::neu_installation()),
            Err(e) => Err(ConfigError::Read(e)),
        }
    }

    /// Schreibt die Konfiguration als JSON. Fehlende Verzeichnisse werden
    /// angelegt.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), ConfigError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(ConfigError::Write)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        // **Erst daneben schreiben, dann umbenennen.** Ein direktes Schreiben
        // kürzt die Datei zuerst auf null: Wer sie in diesem Augenblick liest
        // — und die Turnierleitungs-Zugänge werden bei **jeder** Anfrage
        // gelesen —, bekommt eine halbe oder leere Datei und daraus die
        // Standardwerte. Das hieße für einen Wimpernschlag: kein Gerät
        // zugelassen. Das Umbenennen ist auf beiden Dateisystemen atomar.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(ConfigError::Write)?;
        std::fs::rename(&tmp, path).map_err(ConfigError::Write)
    }
}

#[cfg(test)]
mod slave_mux_tests {
    use super::*;

    fn geladen(slave_mux: Option<serde_json::Value>) -> AppConfig {
        let dir = tempfile::tempdir().unwrap();
        let datei = dir.path().join("config.json");
        let mut v = serde_json::to_value(AppConfig::default()).unwrap();
        match slave_mux {
            Some(m) => v["slave_mux"] = m,
            None => {
                v.as_object_mut().unwrap().remove("slave_mux");
            }
        }
        std::fs::write(&datei, v.to_string()).unwrap();
        AppConfig::load_from(&datei).unwrap()
    }

    #[test]
    fn alte_vorgabe_aus_wird_einmal_umgestellt() {
        let c = geladen(Some(serde_json::json!({ "enabled": false })));
        assert!(c.slave_mux.enabled && c.slave_mux.vorgabe_uebernommen);
        assert!(geladen(None).slave_mux.enabled);
        assert!(AppConfig::default().slave_mux.enabled);
    }

    #[test]
    fn bewusst_ausgeschaltet_bleibt_aus() {
        let c = geladen(Some(
            serde_json::json!({ "enabled": false, "vorgabe_uebernommen": true }),
        ));
        assert!(!c.slave_mux.enabled);
    }
}

#[cfg(test)]
mod sprachdienst_tests {
    use super::*;

    #[test]
    fn alte_gemini_werte_landen_bei_3_8_flash() {
        for alt in ["gemini_flash", "gemini_pro"] {
            assert_eq!(dienst_normalisiert(alt), "gemini_38_flash");
            assert_eq!(dienst_art(alt), DienstArt::Gemini("gemini-3.8-flash-tts"));
        }
        assert_eq!(dienst_normalisiert("openai"), "openai");
        let dir = std::env::temp_dir().join(format!("bts-dienst-alt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let datei = dir.join("config.json");
        let mut cfg = AppConfig::default();
        cfg.azure_tts.dienst = "gemini_pro".into();
        std::fs::write(&datei, serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(
            AppConfig::load_from(&datei).unwrap().azure_tts.dienst,
            "gemini_38_flash"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn openai_realtime_steht_neben_dem_alten_weg() {
        assert_eq!(
            dienst_art("openai_realtime"),
            DienstArt::OpenAi(crate::openai_realtime::MODELL)
        );
        assert_eq!(dienst_art("openai"), DienstArt::OpenAi("gpt-4o-mini-tts"));
        assert_eq!(
            dienst_wert(dienst_art("openai_realtime")),
            "openai_realtime"
        );
        assert_eq!(dienst_wert(dienst_art("openai")), "openai");
    }

    #[test]
    fn dienst_wert_kehrt_dienst_art_um() {
        for d in DIENSTE {
            assert_eq!(dienst_wert(dienst_art(d)), *d);
        }
        assert_eq!(dienst_wert(DienstArt::ElevenLabs("gibt_es_nicht")), "azure");
    }

    #[test]
    fn dienstliste_und_zuordnung_passen_zusammen() {
        assert_eq!(DIENSTE[0], "azure");
        for d in &DIENSTE[1..] {
            assert_ne!(dienst_art(d), DienstArt::Azure, "{d} fehlt in dienst_art");
        }
    }

    #[test]
    fn altes_azure_json_ohne_dienst_bleibt_azure() {
        let az: AzureTtsConfig =
            serde_json::from_str(r#"{"enabled":true,"region":"westeurope","key":"k","voice":"v"}"#)
                .unwrap();
        assert_eq!(az.dienst, "azure");
        assert_eq!(dienst_art(&az.dienst), DienstArt::Azure);
        assert!(az.vollstaendig());
        assert_eq!(az.elevenlabs_voice, ELEVENLABS_STANDARD_STIMME);
    }

    #[test]
    fn jeder_dienst_braucht_seinen_eigenen_schluessel() {
        let mut az = AzureTtsConfig {
            enabled: true,
            key: "azure".into(),
            region: "we".into(),
            ..Default::default()
        };
        for (dienst, feld) in [
            ("elevenlabs_v3", 0),
            ("openai", 1),
            ("gemini_38_flash", 2),
            ("openrouter_eleven_v3", 3),
        ] {
            az.dienst = dienst.into();
            assert!(!az.vollstaendig(), "{dienst} ohne Schlüssel");
            match feld {
                0 => az.elevenlabs_key = "x".into(),
                1 => az.openai_key = "x".into(),
                2 => az.gemini_key = "x".into(),
                _ => az.openrouter_key = "x".into(),
            }
            assert!(az.vollstaendig(), "{dienst} mit Schlüssel");
        }
        az.dienst = "unbekannt_v9".into();
        assert_eq!(dienst_art(&az.dienst), DienstArt::Azure);
    }

    /// OpenRouter ist nur eine zusätzliche Option: Ein OpenRouter-Schlüssel
    /// macht keinen direkten Dienst vollständig und umgekehrt.
    #[test]
    fn openrouter_schluessel_ist_getrennt_von_den_direkten() {
        let mut az = AzureTtsConfig {
            enabled: true,
            openrouter_key: "or".into(),
            dienst: "elevenlabs_v3".into(),
            ..Default::default()
        };
        assert!(!az.vollstaendig());
        az.dienst = "openrouter_eleven_v3".into();
        assert!(az.vollstaendig());
        az.openrouter_key.clear();
        az.elevenlabs_key = "el".into();
        assert!(!az.vollstaendig());
    }

    #[test]
    fn openrouter_familien_haben_eine_standardstimme() {
        for d in DIENSTE {
            if let DienstArt::OpenRouter(m) = dienst_art(d) {
                let f = openrouter_familie(m);
                assert!(
                    !openrouter_standard_stimme(f).is_empty(),
                    "{d}: Familie {f}"
                );
            }
        }
        assert_eq!(openrouter_familie("elevenlabs/eleven-v3"), "elevenlabs");
    }

    /// Eine Config von vor OpenRouter liest sich unverändert.
    #[test]
    fn alte_config_ohne_openrouter_felder_bleibt_lesbar() {
        let az: AzureTtsConfig =
            serde_json::from_str(r#"{"enabled":true,"dienst":"gemini_38_flash","gemini_key":"g"}"#)
                .unwrap();
        assert!(az.openrouter_key.is_empty() && az.openrouter_voices.is_empty());
        assert!(az.vollstaendig());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Turnierquelle (Paket L1, badhub ADR-0084): BTP bleibt Vorgabe ──

    #[test]
    fn quelle_fehlt_in_alter_konfiguration_ergibt_btp() {
        // Jede Konfiguration von vor Paket L1 kennt das Feld nicht.
        let alt = serde_json::to_value(AppConfig::default()).unwrap();
        let mut alt = alt.as_object().unwrap().clone();
        alt.remove("quelle");
        let gelesen: AppConfig = serde_json::from_value(alt.into()).unwrap();
        assert_eq!(gelesen.quelle, QuelleArt::Btp);
        assert_eq!(AppConfig::default().quelle, QuelleArt::Btp);
    }

    #[test]
    fn quelle_unbekannter_wert_ergibt_btp_statt_lesefehler() {
        // Downgrade nach einer Version mit weiterer Quelle: die Konfiguration
        // bleibt lesbar, es gilt BTP.
        let q: QuelleArt = serde_json::from_str(r#""turnierkern2""#).unwrap();
        assert_eq!(q, QuelleArt::Btp);
        let q: QuelleArt = serde_json::from_str(r#""btp""#).unwrap();
        assert_eq!(q, QuelleArt::Btp);
        assert_eq!(serde_json::to_string(&QuelleArt::Btp).unwrap(), r#""btp""#);
    }

    #[test]
    fn quelle_badhub_rundreise_und_turnierblock_optional() {
        // Paket L2: die zweite Quelle wird gelesen und geschrieben.
        let q: QuelleArt = serde_json::from_str(r#""badhub""#).unwrap();
        assert_eq!(q, QuelleArt::Badhub);
        assert_eq!(
            serde_json::to_string(&QuelleArt::Badhub).unwrap(),
            r#""badhub""#
        );
        // Eine Konfiguration ohne Turnierblock (jede vor L2) bleibt lesbar
        // und gilt als nicht gekoppelt.
        let mut alt = serde_json::to_value(AppConfig::default()).unwrap();
        alt.as_object_mut().unwrap().remove("badhub_turnier");
        let gelesen: AppConfig = serde_json::from_value(alt).unwrap();
        assert!(!gelesen.badhub_turnier.gekoppelt());
        assert_eq!(gelesen.quelle, QuelleArt::Btp);
        // Das Token steht nie in der Konfiguration.
        let text = serde_json::to_string(&AppConfig::default()).unwrap();
        assert!(!text.contains("token"), "kein Token-Feld in config.json");
    }

    /// Köpi-Cup 2027 auf Test (20.11.2026): Bei Quelle badhub ging der
    /// Liveticker unter der GUID aus dem Feld „Turnier bei turnier.de“ hinaus
    /// — einem älteren Testturnier — statt unter der des gekoppelten Turniers.
    #[test]
    fn quelle_badhub_nimmt_die_guid_der_kopplung() {
        const FELD: &str = "6b2352e2-2231-45a2-a338-5ed0cb2e1a5c";
        const UUID: &str = "0ea5fd86-a64f-4445-a8de-bae3dbf762ba";
        const TDE: &str = "{11111111-2222-4333-8444-555555555555}";
        let feld = FELD.to_ascii_uppercase();
        let uuid = UUID.to_ascii_uppercase();
        let mut cfg = AppConfig {
            tournament_uuid: FELD.into(),
            ..AppConfig::default()
        };
        cfg.checkin.enabled = true;
        cfg.checkin.tournament_uuid = FELD.into();
        cfg.badhub_turnier = BadhubTurnierConfig {
            uuid: UUID.into(),
            basis: "https://test.badhub.de/api/torg/v1".into(),
            ..BadhubTurnierConfig::default()
        };

        // BTP: unverändert das Feld, auch wenn noch eine Kopplung besteht.
        assert_eq!(cfg.tournament_uuid_kanonisch(), Some(feld.clone()));

        // badhub ohne `guid` (Kopplung von vor v0.9.453): die UUID.
        cfg.quelle = QuelleArt::Badhub;
        assert_eq!(cfg.tournament_uuid_kanonisch(), Some(uuid.clone()));
        assert_eq!(cfg.checkin_guid(), uuid);
        assert!(cfg.checkin_bereit());

        // badhub mit turnier.de-GUID: die gewinnt.
        cfg.badhub_turnier.guid = TDE.into();
        assert_eq!(
            cfg.tournament_uuid_kanonisch().as_deref(),
            Some("11111111-2222-4333-8444-555555555555")
        );

        // Ungültige `guid` fällt auf die UUID zurück, nicht aufs Feld.
        cfg.badhub_turnier.guid = "kaputt".into();
        assert_eq!(cfg.tournament_uuid_kanonisch(), Some(uuid));

        // badhub ohne Kopplung: wieder das Feld.
        cfg.badhub_turnier = BadhubTurnierConfig::default();
        assert_eq!(cfg.tournament_uuid_kanonisch(), Some(feld));

        // Check-In braucht weiter den Schalter.
        cfg.checkin.enabled = false;
        assert!(!cfg.checkin_bereit());
    }

    /// badhub-Turniere haben keine TP-Datei: auch eine passend gebundene
    /// Datei gilt bei Quelle badhub nicht (sonst Upload/Rückfragen im Takt).
    #[test]
    fn quelle_badhub_hat_keine_tp_datei() {
        const G: &str = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA";
        let mut cfg = AppConfig {
            tournament_uuid: G.into(),
            ..AppConfig::default()
        };
        cfg.tp_upload.path = "C:/t.tp".into();
        cfg.tp_upload.tournament_uuid = G.into();
        assert!(cfg.tp_datei_fuer_turnier().is_some());
        cfg.quelle = QuelleArt::Badhub;
        assert!(cfg.tp_datei_fuer_turnier().is_none());
    }

    #[test]
    fn badhub_turnier_ohne_guid_bleibt_lesbar() {
        let t: BadhubTurnierConfig = serde_json::from_str(
            r#"{"uuid":"0ea5fd86-a64f-4445-a8de-bae3dbf762ba","id":3,"name":"X","basis":"https://badhub.de/api/torg/v1","geraet_name":"PC"}"#,
        )
        .unwrap();
        assert_eq!(t.guid, "");
        assert_eq!(
            t.turnier_guid().as_deref(),
            Some("0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA")
        );
    }

    // ── Druckzeitpunkt des Autodrucks (Spec `zettel-druck-bei-aufruf`) ──

    #[test]
    fn print_trigger_fehlt_ergibt_feldvergabe() {
        let alt: PrintConfig =
            serde_json::from_str(r#"{"auto_enabled":true,"printer_name":"X"}"#).unwrap();
        assert_eq!(alt.trigger, PrintTrigger::Feldvergabe);
        assert_eq!(PrintConfig::default().trigger, PrintTrigger::Feldvergabe);
    }

    #[test]
    fn print_trigger_unbekannt_ergibt_feldvergabe() {
        let c: PrintConfig = serde_json::from_str(r#"{"trigger":"beim_mond"}"#).unwrap();
        assert_eq!(c.trigger, PrintTrigger::Feldvergabe);
    }

    #[test]
    fn print_trigger_roundtrip_snake_case() {
        let c = PrintConfig {
            trigger: PrintTrigger::Aufruf,
            ..Default::default()
        };
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains(r#""trigger":"aufruf""#), "{json}");
        assert_eq!(serde_json::from_str::<PrintConfig>(&json).unwrap(), c);
        assert!(serde_json::to_string(&PrintTrigger::Feldvergabe)
            .unwrap()
            .contains("feldvergabe"));
    }

    // ── Takt-Upload (Spec tp-takt-upload, L2, AK 1) ────────────────────
    #[test]
    fn tp_upload_takt_alte_config_aus_klemmung_und_standard() {
        // Alte config.json ohne die neuen Felder: Automatik aus, Standard 15.
        let json = r#"{"path":"C:\\t.tp","tournament_uuid":"X"}"#;
        let alt: TpUploadConfig = serde_json::from_str(json).unwrap();
        assert!(!alt.auto_enabled);
        assert_eq!(alt.auto_minutes, TP_TAKT_STANDARD_MINUTEN);
        assert_eq!(alt.takt(), None, "aus → kein Takt");

        let mut t = TpUploadConfig {
            auto_enabled: true,
            auto_minutes: 1,
            ..Default::default()
        };
        assert_eq!(
            t.takt(),
            Some(std::time::Duration::from_secs(60 * 5)),
            "unter dem Minimum → 5 min, gespeicherter Wert bleibt"
        );
        assert_eq!(t.auto_minutes, 1);
        t.auto_minutes = 30;
        assert_eq!(t.takt(), Some(std::time::Duration::from_secs(60 * 30)));
        // Roundtrip hält die Felder.
        let wieder: TpUploadConfig =
            serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(wieder, t);
    }

    // ── Ereignis-Auslöser (Spec tp-ereignis-upload, ADR 0062) ─────────
    #[test]
    fn tp_ereignis_schalter_und_drossel() {
        // Alte config.json ohne die Felder: Ereignis an, 5 min Mindestabstand —
        // wirkt aber erst mit eingeschalteter Automatik.
        let alt: TpUploadConfig =
            serde_json::from_str(r#"{"path":"C:\\t.tp","tournament_uuid":"X"}"#).unwrap();
        assert!(alt.ereignis_enabled);
        assert_eq!(alt.ereignis_minuten, TP_EREIGNIS_STANDARD_MINUTEN);
        assert_eq!(
            alt.ereignis_abstand(),
            None,
            "Automatik aus → kein Ereignis"
        );

        let mut t = TpUploadConfig {
            auto_enabled: true,
            ..Default::default()
        };
        assert_eq!(
            t.ereignis_abstand(),
            Some(std::time::Duration::from_secs(60 * 5))
        );
        // Drosseln: größerer Abstand wirkt, kleinerer wird auf 5 geklemmt.
        t.ereignis_minuten = 20;
        assert_eq!(
            t.ereignis_abstand(),
            Some(std::time::Duration::from_secs(60 * 20))
        );
        t.ereignis_minuten = 1;
        assert_eq!(
            t.ereignis_abstand(),
            Some(std::time::Duration::from_secs(60 * 5))
        );
        // Abschalten: nur der Ereignis-Auslöser, der Takt läuft weiter.
        t.ereignis_enabled = false;
        assert_eq!(t.ereignis_abstand(), None);
        assert!(t.takt().is_some());
        let wieder: TpUploadConfig =
            serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert_eq!(wieder, t);
    }

    // ── TP-Datei an badhub (Spec tp-datei-upload, L1) ──────────────────
    #[test]
    fn tp_upload_config_roundtrip_und_alte_config_ohne_block() {
        // Alte config.json ohne `tp_upload` lädt mit leerem Block …
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config lädt");
        assert_eq!(cfg.tp_upload, TpUploadConfig::default());
        assert!(cfg.tp_datei_fuer_turnier().is_none());
        // … und Pfad + GUID überleben den Roundtrip unverändert.
        let mut cfg = cfg;
        cfg.tp_upload.path = r"C:\Turniere\Köpi-Cup 2026.TP".to_string();
        cfg.tp_upload.tournament_uuid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string();
        let json = serde_json::to_string(&cfg).unwrap();
        let wieder: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(wieder.tp_upload, cfg.tp_upload);
    }

    // ── TP-Datei selbst finden (Spec tp-datei-finden, AK8) ─────────────
    #[test]
    fn tp_upload_ohne_feld_ist_automatik_an() {
        // Bestands-Config mit gewählter Datei, aber ohne das neue Feld: Nach
        // dem Auto-Update ist die Automatik an, Pfad und Bindung bleiben.
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "tp_upload":{"path":"C:\\Turniere\\a.TP",
                             "tournament_uuid":"0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"}}"#,
        )
        .expect("Bestands-Config lädt");
        assert!(cfg.tp_upload.finden_automatisch);
        assert_eq!(cfg.tp_upload.path, r"C:\Turniere\a.TP");
        // Ganz ohne Block ebenso.
        assert!(AppConfig::default().tp_upload.finden_automatisch);
    }

    #[test]
    fn finden_automatisch_ueberlebt_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.tp_upload.finden_automatisch = false;
        let json = serde_json::to_string(&cfg).unwrap();
        let wieder: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(!wieder.tp_upload.finden_automatisch);
    }

    #[test]
    fn tp_datei_nur_bei_gleicher_guid() {
        let mut cfg = AppConfig::default();
        cfg.tp_upload.path = r"D:\tp\turnier.tp".to_string();
        // Gebunden in BTP-Schreibweise (geschweift, klein), aktuell kanonisch → passt.
        cfg.tp_upload.tournament_uuid = "{0ea5fd86-a64f-4445-a8de-bae3dbf762ba}".to_string();
        cfg.tournament_uuid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string();
        assert_eq!(
            cfg.tp_datei_fuer_turnier(),
            Some(std::path::PathBuf::from(r"D:\tp\turnier.tp"))
        );
        // GUID geändert → None („Datei neu wählen"), Pfad bleibt stehen.
        cfg.tournament_uuid = "9AA7FE89-0000-4000-8000-000000000001".to_string();
        assert!(cfg.tp_datei_fuer_turnier().is_none());
        assert!(!cfg.tp_upload.path.is_empty());
        // Keine aktuelle GUID → None.
        cfg.tournament_uuid.clear();
        assert!(cfg.tp_datei_fuer_turnier().is_none());
        // Pfad leer → None, auch bei passender GUID.
        cfg.tournament_uuid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string();
        cfg.tp_upload.path = "   ".to_string();
        assert!(cfg.tp_datei_fuer_turnier().is_none());
    }

    #[test]
    fn missing_file_yields_default_config() {
        let path = std::env::temp_dir().join("bts-light-does-not-exist-xyz.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            AppConfig::load_from(&path).unwrap(),
            AppConfig::neu_installation()
        );
    }

    /// Neuinstallation (keine Config-Datei) sendet Diagnose-Logs — sonst
    /// erreicht uns von genau den Turnieren, bei denen etwas schiefgeht,
    /// typischerweise nichts. Abwählbar bleibt es im Assistenten.
    #[test]
    fn neuinstallation_sendet_diagnose_logs() {
        let path = std::env::temp_dir().join("bts-light-neuinstallation-xyz.json");
        let _ = std::fs::remove_file(&path);
        assert!(AppConfig::load_from(&path).unwrap().upload_logs);
        assert!(AppConfig::neu_installation().upload_logs);
    }

    /// Gegenprobe: Wer den Schalter bewusst abgewählt hat, bleibt abgewählt.
    /// Eine Config-Datei ist eine getroffene Entscheidung — der Startwert der
    /// Neuinstallation darf sie nicht überschreiben.
    #[test]
    fn abgewaehlter_log_upload_bleibt_aus() {
        let dir = std::env::temp_dir().join("bts-light-optout-xyz");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let mut cfg = AppConfig::neu_installation();
        cfg.upload_logs = false;
        cfg.save_to(&path).unwrap();
        assert!(!AppConfig::load_from(&path).unwrap().upload_logs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ein Update ist keine Neuinstallation: Eine Datei aus der Zeit VOR dem
    /// Schalter (Feld fehlt) wird nicht stillschweigend eingeschaltet.
    #[test]
    fn alte_config_ohne_feld_bleibt_aus() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"https://badhub.de/api/live_update.php","password":"","live_url":""}}"#,
        )
        .unwrap();
        assert!(!cfg.upload_logs);
    }

    #[test]
    fn prediction_config_defaults_and_roundtrip() {
        // Alte Configs ohne `prediction`-Block laden mit Defaults (Spec
        // `spielzeiten-prognose`, E7): Prognose an, 25 Minuten Startwert.
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config lädt");
        assert!(cfg.prediction.enabled);
        assert_eq!(cfg.prediction.default_duration_mins, 25.0);
        // … und geänderte Werte überleben den Roundtrip.
        let mut cfg = cfg;
        cfg.prediction.enabled = false;
        cfg.prediction.default_duration_mins = 18.0;
        let json = serde_json::to_string(&cfg).unwrap();
        let wieder: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(wieder.prediction, cfg.prediction);
    }

    #[test]
    fn hall_prefill_defaults_and_roundtrip() {
        // Alte Configs ohne `hall_prefill` laden mit Default AUS (Spec
        // `hallen-vorverteilung`, B3); gesetzte Werte überleben.
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config lädt");
        assert!(!cfg.hall_prefill.enabled);
        assert_eq!(cfg.hall_prefill.window, 0, "0 = automatisch");
        let mut cfg = cfg;
        cfg.hall_prefill.enabled = true;
        cfg.hall_prefill.window = 18;
        let json = serde_json::to_string(&cfg).unwrap();
        let wieder: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(wieder.hall_prefill, cfg.hall_prefill);
    }

    #[test]
    fn hall_layouts_survive_a_config_roundtrip_and_default_empty() {
        // Alte Configs ohne das Feld laden weiter (serde default) — `btp` und
        // `badhub` sind Pflichtfelder ohne Default, deshalb minimal statt "{}"
        // (Muster aus `config_without_announce_key_loads_with_defaults`).
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config lädt");
        assert!(cfg.hall_layouts.is_empty());
        // … und ein gesetztes Layout überlebt Speichern + Laden.
        let mut cfg = cfg;
        cfg.hall_layouts.push(HallLayoutConfig {
            hall: "Halle 1".into(),
            columns: 3,
            origin: LayoutOrigin::BottomRight,
            serpentine: true,
            vertical: true,
        });
        let json = serde_json::to_string(&cfg).expect("serialisiert");
        let zurueck: AppConfig = serde_json::from_str(&json).expect("lädt");
        assert_eq!(zurueck.hall_layouts, cfg.hall_layouts);
    }

    /// A2 / ADR 0017: Der Reconnect-Schalter ist standardmäßig AUS
    /// (`false` = neues Ownership-Verhalten aktiv), und eine ältere
    /// `config.json` ohne das Feld bleibt lesbar und fällt auf den Default.
    #[test]
    fn reconnect_legacy_rev_defaults_off_and_old_config_stays_readable() {
        // Default: neues Verhalten aktiv.
        assert!(!AppConfig::default().reconnect_legacy_rev);
        // Alte Config ohne das Feld → serde default (false), lädt weiter.
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config ohne Reconnect-Feld lädt");
        assert!(!cfg.reconnect_legacy_rev);
        // Explizit gesetzter Legacy-Schalter überlebt Speichern + Laden.
        let mut cfg = cfg;
        cfg.reconnect_legacy_rev = true;
        let json = serde_json::to_string(&cfg).expect("serialisiert");
        let zurueck: AppConfig = serde_json::from_str(&json).expect("lädt");
        assert!(zurueck.reconnect_legacy_rev);
    }

    /// Ballzähler (Spec `tablet-ballzaehler`): Standard AUS, eine ältere
    /// `config.json` ohne das Feld bleibt lesbar, ein gesetzter Schalter
    /// überlebt Speichern + Laden.
    #[test]
    fn ballzaehler_ist_standardmaessig_aus_und_alte_config_bleibt_lesbar() {
        assert!(!AppConfig::default().shuttle_counter);
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Config ohne Ballzähler-Feld lädt");
        assert!(!cfg.shuttle_counter);
        let mut cfg = cfg;
        cfg.shuttle_counter = true;
        let json = serde_json::to_string(&cfg).expect("serialisiert");
        let zurueck: AppConfig = serde_json::from_str(&json).expect("lädt");
        assert!(zurueck.shuttle_counter);
    }

    #[test]
    fn richtzeit_standard_ist_300() {
        assert_eq!(RICHTZEIT_STANDARD_S, 300);
        assert_eq!(AppConfig::default().richtzeit_s(), 300);
    }

    #[test]
    fn alte_config_ohne_richtzeit_liest_standard() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Config ohne Richtzeit lädt");
        assert_eq!(cfg.richtzeit_s(), 300);
        // Eine gesetzte Richtzeit überlebt Speichern + Laden, als Zahl.
        let mut cfg = cfg;
        cfg.injury_guide_seconds = RichtzeitS(600);
        let json = serde_json::to_string(&cfg).expect("serialisiert");
        assert!(json.contains(r#""injury_guide_seconds":600"#), "{json}");
        let zurueck: AppConfig = serde_json::from_str(&json).expect("lädt");
        assert_eq!(zurueck.richtzeit_s(), 600);
    }

    #[test]
    fn richtzeit_wird_auf_60_bis_1800_geklemmt() {
        let mit = |s| AppConfig {
            injury_guide_seconds: RichtzeitS(s),
            ..AppConfig::default()
        };
        assert_eq!(mit(0).richtzeit_s(), 60);
        assert_eq!(mit(10).richtzeit_s(), 60);
        assert_eq!(mit(60).richtzeit_s(), 60);
        assert_eq!(mit(1800).richtzeit_s(), 1800);
        assert_eq!(mit(99_999).richtzeit_s(), 1800);
        assert_eq!(mit(u32::MAX).richtzeit_s(), 1800);
    }

    /// Schiedsrichtermanagement (Spec Schritt 3): Die globalen Schalter sind
    /// standardmäßig AUS — Bestandsinstallationen verhalten sich nach dem
    /// Auto-Update unverändert — und eine ältere config.json ohne das Feld
    /// bleibt lesbar. (Der Speichern+Laden-Roundtrip gesetzter Schalter läuft
    /// in `save_then_load_roundtrip` mit.)
    #[test]
    fn officials_default_off_and_old_config_stays_readable() {
        // Default: Feature aus, keine Rotation.
        let def = OfficialsConfig::default();
        assert!(!def.enabled);
        assert!(!def.rotation_sr);
        assert!(!def.rotation_ar);
        // Alte Config ohne das Feld → serde default, lädt weiter.
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config ohne officials-Feld lädt");
        assert_eq!(cfg.officials, OfficialsConfig::default());
    }

    /// Rotationsmodus (ADR 0079): fehlt das Feld, gilt „Abwechselnd"; ein
    /// unbekannter Wert lädt ebenfalls als „Abwechselnd", statt die ganze
    /// config.json unlesbar zu machen. Die drei Werte reisen als
    /// Kleinbuchstaben.
    #[test]
    fn rotation_mode_default_abwechselnd_und_unbekannt_faellt_zurueck() {
        assert_eq!(
            OfficialsConfig::default().rotation_mode,
            RotationMode::Abwechselnd
        );
        let alt: OfficialsConfig =
            serde_json::from_str(r#"{"enabled":true,"rotation_sr":true}"#).unwrap();
        assert_eq!(alt.rotation_mode, RotationMode::Abwechselnd);
        let fremd: OfficialsConfig = serde_json::from_str(r#"{"rotation_mode":"zufall"}"#).unwrap();
        assert_eq!(fremd.rotation_mode, RotationMode::Abwechselnd);
        for (modus, text) in [
            (RotationMode::Getrennt, "\"getrennt\""),
            (RotationMode::Abwechselnd, "\"abwechselnd\""),
            (RotationMode::Rollenwechsel, "\"rollenwechsel\""),
        ] {
            assert_eq!(serde_json::to_string(&modus).unwrap(), text);
            assert_eq!(serde_json::from_str::<RotationMode>(text).unwrap(), modus);
        }
    }

    /// Teilbefüllter officials-Block (z. B. von Hand editiert oder aus einer
    /// künftigen Version mit weniger Feldern): fehlende Schalter fallen auf
    /// ihren Default (aus) statt das Laden scheitern zu lassen.
    #[test]
    fn officials_block_with_missing_keys_falls_back_to_defaults() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "officials":{"enabled":true}}"#,
        )
        .expect("Config mit teilbefülltem officials-Block lädt");
        assert!(cfg.officials.enabled);
        assert!(!cfg.officials.rotation_sr);
        assert!(!cfg.officials.rotation_ar);
    }

    #[test]
    fn hall_layout_without_vertical_key_loads_as_horizontal() {
        // Upgrade-Pfad v0.9.178 → danach: Ein Raster-Eintrag ohne das neue
        // `vertical`-Feld (ältere config.json) muss weiter laden — mit dem
        // bisherigen (einzigen) Verhalten, reihenweiser Nummerierung.
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "hall_layouts":[{"hall":"Halle 1","columns":3,"origin":"bottom_left","serpentine":false}]}"#,
        )
        .expect("Config mit altem Raster-Eintrag lädt");
        assert_eq!(cfg.hall_layouts.len(), 1);
        assert!(
            !cfg.hall_layouts[0].vertical,
            "fehlendes vertical muss false sein (Bestandsverhalten reihenweise)"
        );
    }

    /// Spec tl-web-panelsystem: Ein Panel-Profil (inkl. verschachtelter
    /// Panel-Liste + Anzeige-Optionen) übersteht Serialisieren + Laden
    /// unverändert.
    #[test]
    fn tl_panel_profile_serde_roundtrip() {
        let profile = TlPanelProfile {
            id: "profil-1".to_string(),
            name: "Wandmonitor Halle 2".to_string(),
            panels: vec![
                TlPanelSetting {
                    key: "courts".to_string(),
                    visible: true,
                    height_fr: 3.0,
                    collapsed: false,
                    column: 1,
                },
                TlPanelSetting {
                    key: "officials".to_string(),
                    visible: true,
                    height_fr: 1.0,
                    collapsed: true,
                    column: 2,
                },
                TlPanelSetting {
                    key: "finished".to_string(),
                    visible: false,
                    height_fr: 1.0,
                    collapsed: false,
                    column: 3,
                },
            ],
            display: TlDisplaySettings {
                show_numbers: true,
                show_nations: true,
                show_club_names: false,
                show_club_logos: false,
                show_discipline: true,
                show_round: true,
                show_group: false,
                show_court_remaining: true,
                hide_open_matches: false,
                show_move_buttons: false,
                show_last_played: true,
                show_planned_times: true,
                unlimited_court_calls: true,
                list_position: TlListPosition::Bottom,
                time_stats_axis: Default::default(),
                hide_seeds: false,
                hide_search: false,
            },
            columns: 3,
            column_widths: vec![2.0, 1.0, 1.5],
            updated_at_ms: 1_700_000_000_000,
        };
        let json = serde_json::to_string(&profile).expect("serialisiert");
        let back: TlPanelProfile = serde_json::from_str(&json).expect("lädt");
        assert_eq!(profile, back);
    }

    /// Ein Profil aus einer `config.json` von vor dem Mehrspalten-Layout
    /// kennt weder `columns`/`column_widths` noch `column` am Panel. Es lädt
    /// trotzdem — und zwar mit den Nullwerten, die `tl.html` als „aus
    /// `list_position` ableiten" bzw. „Spalte 1" liest. Ohne das wäre die
    /// ganze `config.json` unlesbar.
    #[test]
    fn tl_panel_profile_columns_default_to_zero_on_old_config() {
        let profile: TlPanelProfile = serde_json::from_str(
            r#"{"id":"profil-1","name":"Alt",
                "panels":[{"key":"queue","visible":true,"height_fr":2.0,"collapsed":false}],
                "display":{"list_position":"right"},
                "updated_at_ms":1}"#,
        )
        .expect("altes Profil lädt");
        assert_eq!(profile.columns, 0, "0 = aus list_position ableiten");
        assert!(profile.column_widths.is_empty(), "leer = gleichmäßig");
        assert_eq!(profile.panels[0].column, 0, "0 = Spalte 1");
    }

    /// Ein Profil aus einer `config.json` von vor dem Auf-/Zuklappen kennt
    /// `collapsed` nicht — es lädt trotzdem, und zwar aufgeklappt (das
    /// bisherige Verhalten), nicht zugeklappt.
    #[test]
    fn tl_panel_setting_collapsed_defaults_to_open_on_old_config() {
        let profile: TlPanelProfile = serde_json::from_str(
            r#"{"id":"profil-1","name":"Alt",
                "panels":[{"key":"queue","visible":true,"height_fr":2.0}],
                "updated_at_ms":1}"#,
        )
        .expect("altes Profil lädt");
        assert_eq!(profile.panels.len(), 1);
        assert!(!profile.panels[0].collapsed);
    }

    /// Ein neu gekoppeltes Gerät (bzw. eines aus einer `config.json` ohne
    /// das Feld) hat keine Profilbindung — leer heißt „Standardprofil"
    /// (ADR 0025).
    #[test]
    fn tl_device_profile_id_defaults_empty_on_old_config() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"h","port":1,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "tl_web":{"enabled":true,"devices":[
                    {"id":"d","token":"t","label":"L","created_at_ms":1}]}}"#,
        )
        .expect("Config mit altem Geräte-Eintrag ohne profile_id lädt");
        assert_eq!(cfg.tl_web.devices.len(), 1);
        assert!(cfg.tl_web.devices[0].profile_id.is_empty());
    }

    /// Fehlt der ganze `profiles`/`default_profile_id`-Block (ältere
    /// `config.json`), bleibt `tl_web` trotzdem ladbar — Container-Default
    /// von `TlWebConfig` deckt beide neuen Felder ab.
    #[test]
    fn tl_web_config_profiles_default_empty_on_missing_field() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"h","port":1,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "tl_web":{"enabled":true,"devices":[]}}"#,
        )
        .expect("Config mit tl_web-Block ohne Profil-Felder lädt");
        assert!(cfg.tl_web.profiles.is_empty());
        assert!(cfg.tl_web.default_profile_id.is_empty());
    }

    /// Eine komplette `config.json` aus einer Version vor diesem Feature
    /// (kein `tl_web`-Block überhaupt) lädt unverändert — dieselbe Prüfung
    /// wie bei anderen Feature-Einführungen (`officials_default_off_and_old_config_stays_readable`),
    /// hier über den ganzen Rollout-Weg hinweg: von „gar kein tl_web" bis
    /// „tl_web ohne die neuen Felder".
    #[test]
    fn old_config_without_profiles_stays_readable() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config ganz ohne tl_web lädt");
        assert!(!cfg.tl_web.enabled);
        assert!(cfg.tl_web.devices.is_empty());
        assert!(cfg.tl_web.profiles.is_empty());
        assert!(cfg.tl_web.default_profile_id.is_empty());
    }

    /// Eine Config von vor v0.9.323 kennt die gespeicherte Pause nicht —
    /// sie lädt als „nicht pausiert", also wie bisher nach jedem Start.
    #[test]
    fn old_config_without_auto_assign_pause_is_not_paused() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .expect("Minimal-Config ohne Pause-Feld lädt");
        assert!(!cfg.auto_assign_paused);
        assert!(cfg.auto_assign_paused_tournament.is_empty());
    }

    /// Die Pause überlebt Speichern und Laden der Datei — der Weg, den sie
    /// bei Neustart und Update nimmt.
    #[test]
    fn auto_assign_pause_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let cfg = AppConfig {
            auto_assign_paused: true,
            auto_assign_paused_tournament: "Köpi-Cup".to_string(),
            ..Default::default()
        };
        cfg.save_to(&path).unwrap();
        let geladen = AppConfig::load_from(&path).unwrap();
        assert!(geladen.auto_assign_paused);
        assert_eq!(geladen.auto_assign_paused_tournament, "Köpi-Cup");
    }

    fn rule(disc: &str, draw: &str, hall: &str) -> DisciplineHallRule {
        DisciplineHallRule {
            event_name: String::new(),
            discipline: disc.to_string(),
            draw_name: draw.to_string(),
            hall: hall.to_string(),
        }
    }

    #[test]
    fn no_rules_means_no_restriction() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.allowed_hall_for("mens_singles", "", "HE A"), None);
        assert!(cfg.hall_allows_match("mens_singles", "", "HE A", "Halle 2"));
    }

    #[test]
    fn category_default_restricts_all_draws_of_discipline() {
        let cfg = AppConfig {
            discipline_hall_rules: vec![rule("mens_singles", "", "Halle 1")],
            ..AppConfig::default()
        };
        assert_eq!(
            cfg.allowed_hall_for("mens_singles", "", "HE A"),
            Some("Halle 1")
        );
        assert!(cfg.hall_allows_match("mens_singles", "", "HE A", "Halle 1"));
        assert!(!cfg.hall_allows_match("mens_singles", "", "HE A", "Halle 2"));
        // Andere Disziplin bleibt unbeschränkt.
        assert!(cfg.hall_allows_match("womens_singles", "", "DE A", "Halle 2"));
    }

    #[test]
    fn class_override_beats_category_default() {
        // HE-Default Halle 1, aber HE C ausdrücklich Halle 2.
        let cfg = AppConfig {
            discipline_hall_rules: vec![
                rule("mens_singles", "", "Halle 1"),
                rule("mens_singles", "HE C", "Halle 2"),
            ],
            ..AppConfig::default()
        };
        assert!(cfg.hall_allows_match("mens_singles", "", "HE A", "Halle 1"));
        assert!(!cfg.hall_allows_match("mens_singles", "", "HE A", "Halle 2"));
        assert!(cfg.hall_allows_match("mens_singles", "", "HE C", "Halle 2"));
        assert!(!cfg.hall_allows_match("mens_singles", "", "HE C", "Halle 1"));
    }

    #[test]
    fn hall_match_is_case_and_space_insensitive() {
        let cfg = AppConfig {
            discipline_hall_rules: vec![rule("mixed", "", "  Halle B ")],
            ..AppConfig::default()
        };
        assert!(cfg.hall_allows_match("mixed", "", "MX A", "halle b"));
    }

    #[test]
    fn draw_override_is_scoped_to_its_discipline() {
        // Gleicher draw_name „A" in zwei Disziplinen, verschiedene Hallen.
        let cfg = AppConfig {
            discipline_hall_rules: vec![
                rule("mens_singles", "A", "Halle 1"),
                rule("womens_singles", "A", "Halle 2"),
            ],
            ..AppConfig::default()
        };
        assert_eq!(
            cfg.allowed_hall_for("mens_singles", "", "A"),
            Some("Halle 1")
        );
        assert_eq!(
            cfg.allowed_hall_for("womens_singles", "", "A"),
            Some("Halle 2")
        );
    }

    fn regel(disc: &str, event: &str, draw: &str, hall: &str) -> DisciplineHallRule {
        DisciplineHallRule {
            event_name: event.to_string(),
            ..rule(disc, draw, hall)
        }
    }

    #[test]
    fn vorrang_stufe_konkurrenz_disziplin_standard() {
        let cfg = AppConfig {
            discipline_hall_rules: vec![
                regel(STANDARD_HALLE, "", "", "Halle 1"),
                regel("mens_doubles", "", "", "Halle 2"),
                regel("mens_doubles", "HD-A", GANZE_KONKURRENZ, "Halle 3"),
                regel("mens_doubles", "HD-A", "Gruppe A", "Halle 4"),
            ],
            ..AppConfig::default()
        };
        let h = |d, e, s| cfg.allowed_hall_for(d, e, s);
        // Stufe der Konkurrenz schlägt alles.
        assert_eq!(h("mens_doubles", "HD-A", "Gruppe A"), Some("Halle 4"));
        // Gleichnamige Stufe einer ANDEREN Konkurrenz: nicht betroffen.
        assert_eq!(h("mens_doubles", "HD-B", "Gruppe A"), Some("Halle 2"));
        // Übrige Stufen der Konkurrenz: Konkurrenz-Regel.
        assert_eq!(h("mens_doubles", "HD-A", "Gruppe B"), Some("Halle 3"));
        // Disziplin ohne eigene Konkurrenz-Regel.
        assert_eq!(h("mens_doubles", "HD-C", "Gruppe A"), Some("Halle 2"));
        // Alles andere: Standard-Halle.
        assert_eq!(h("mixed", "XD-A", "Gruppe A"), Some("Halle 1"));
        assert_eq!(h("mixed", "", ""), Some("Halle 1"));
        assert!(!cfg.hall_allows_match("mixed", "XD-A", "x", "Halle 2"));
    }

    #[test]
    fn alte_stufen_regel_ohne_konkurrenz_gilt_weiter() {
        let cfg = AppConfig {
            discipline_hall_rules: vec![
                rule("mens_doubles", "Gruppe A", "Halle 2"),
                regel("mens_doubles", "HD-B", "Gruppe A", "Halle 3"),
            ],
            ..AppConfig::default()
        };
        assert_eq!(
            cfg.allowed_hall_for("mens_doubles", "HD-A", "Gruppe A"),
            Some("Halle 2")
        );
        // Die genauere Regel mit Konkurrenz gewinnt.
        assert_eq!(
            cfg.allowed_hall_for("mens_doubles", "HD-B", "gruppe a"),
            Some("Halle 3")
        );
        // Ohne Standard bleibt ein Spiel ohne Regel frei.
        assert_eq!(cfg.allowed_hall_for("mixed", "XD-A", "Gruppe A"), None);
    }

    #[test]
    fn konkurrenz_regel_auch_mit_leerer_stufe() {
        // So schreibt sie niemand (die Oberfläche setzt „*"), lesbar bleibt sie.
        let cfg = AppConfig {
            discipline_hall_rules: vec![regel("mens_doubles", "HD-A", "", "Halle 3")],
            ..AppConfig::default()
        };
        assert_eq!(
            cfg.allowed_hall_for("mens_doubles", "HD-A", "Gruppe A"),
            Some("Halle 3")
        );
        assert_eq!(
            cfg.allowed_hall_for("mens_doubles", "HD-B", "Gruppe A"),
            None
        );
    }

    #[test]
    fn alte_version_uebergeht_konkurrenz_und_standard() {
        // Vor v0.9.497 galt nur: Stufe (draw_name exakt) → Disziplin (draw_name
        // leer). Konkurrenz- und Standard-Regeln dürfen dort nichts treffen.
        let alt = |r: &DisciplineHallRule, disc: &str, draw: &str| {
            r.discipline == disc
                && (r.draw_name.trim().eq_ignore_ascii_case(draw) || r.draw_name.trim().is_empty())
        };
        let konk = regel("mens_doubles", "HD-A", GANZE_KONKURRENZ, "Halle 3");
        let std = regel(STANDARD_HALLE, "", "", "Halle 1");
        for draw in ["Gruppe A", "HD-A", "HD-B"] {
            assert!(!alt(&konk, "mens_doubles", draw));
            assert!(!alt(&std, "mens_doubles", draw));
        }
    }

    #[test]
    fn standard_ohne_halle_wirkt_nicht() {
        let cfg = AppConfig {
            discipline_hall_rules: vec![regel(STANDARD_HALLE, "", "", " ")],
            ..AppConfig::default()
        };
        assert_eq!(cfg.allowed_hall_for("mixed", "", ""), None);
    }

    #[test]
    fn empty_court_hall_never_blocks() {
        // Ein-Hallen-Turnier (court_hall leer) + versehentliche Regel → nicht blocken.
        let cfg = AppConfig {
            discipline_hall_rules: vec![rule("mens_singles", "", "Halle 1")],
            ..AppConfig::default()
        };
        assert!(cfg.hall_allows_match("mens_singles", "", "HE A", ""));
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.json");

        let config = AppConfig {
            quelle: QuelleArt::Btp,
            badhub_turnier: BadhubTurnierConfig::default(),
            punktspiel: PunktspielConfig::default(),
            liveticker_aus: false,
            badhub_notfall_ordner: String::new(),
            btp: BtpConfig {
                host: "192.168.1.50".to_string(),
                port: 9901,
                password: Some("geheim".to_string()),
            },
            badhub: BadhubConfig {
                url: "https://badhub.de/api/live_update.php".to_string(),
                password: "token123".to_string(),
                live_url: "https://badhub.de/live?t=test".to_string(),
            },
            upload_logs: true,
            install_id: "inst-abc123".to_string(),
            tournament_uuid: "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string(),
            connection_mode: ConnectionMode::Cloud,
            tls: TlsConfig::default(),
            slave_mode: false,
            btp_nur_lesen: false,
            master_namespace: String::new(),
            slave_mux: SlaveMuxConfig::default(),
            announce: AnnounceConfig {
                enabled: true,
                language_mode: AnnounceLanguageMode::En,
                voice_de: "voice-de-1".to_string(),
                voice_en: "voice-en-1".to_string(),
                rate: 1.1,
                gong: false,
                name_overrides: vec![NameOverride {
                    name: "Nguyen".to_string(),
                    say: "Nujen".to_string(),
                    lang: "vn".to_string(),
                }],
                name_overrides_enabled: false,
                announce_hall: "Halle A".to_string(),
                saved_announcements: vec!["Siegerehrung in 10 Minuten".to_string()],
                share_corrections: true,
                announce_scorekeeper: false,
                announce_umpire: false,
                announce_hall_name: false,
                page_audio: true,
                legacy_output: true,
                output_device: "wasapi:{0.0.0.00000000}.{box}".to_string(),
                output_device_name: "USB-Box".to_string(),
            },
            azure_tts: AzureTtsConfig {
                enabled: true,
                region: "westeurope".to_string(),
                key: "secret-key".to_string(),
                voice: "de-DE-FlorianMultilingualNeural".to_string(),
                discipline_voices: std::collections::HashMap::from([(
                    "womens_singles".to_string(),
                    "de-DE-SeraphinaMultilingualNeural".to_string(),
                )]),
                dienst: "elevenlabs_v3".to_string(),
                elevenlabs_key: "el-secret".to_string(),
                elevenlabs_voice: "stimme-x".to_string(),
                openai_key: "oa-secret".to_string(),
                openai_voice: "nova".to_string(),
                gemini_key: "gm-secret".to_string(),
                gemini_voice: "Puck".to_string(),
                openrouter_key: "or-secret".to_string(),
                openrouter_voices: std::collections::BTreeMap::from([(
                    "elevenlabs".to_string(),
                    "george".to_string(),
                )]),
                teile: true,
            },
            court_monitor: CourtMonitorConfig {
                enabled: true,
                ad_interval_s: 8,
                show_discipline: false,
                show_round: true,
                show_match_number: false,
                show_timer: true,
                show_match_clock: false,
                show_ads: false,
                layout: "split".to_string(),
                combo_vertical: true,
                push_fallback_slow: true,
                name_davor: NamenDavor::Logo,
                name_darunter: NamenDarunter::Nation,
                stream_nations: false,
                stream_clubs: true,
            },
            call_timer: CallTimerConfig {
                enabled: true,
                second_call_minutes: 1.5,
                third_call_minutes: 3.0,
                not_started_minutes: 6.0,
            },
            prediction: PredictionConfig {
                enabled: false,
                default_duration_mins: 18.0,
            },
            hall_prefill: HallPrefillConfig {
                enabled: true,
                window: 12,
            },
            print: PrintConfig {
                auto_enabled: true,
                printer_name: "Drucker im Turnierbüro".to_string(),
                trigger: PrintTrigger::Aufruf,
            },
            scorekeeper: ScorekeeperConfig {
                enabled: true,
                break_seconds: 300,
            },
            auto_assign: AutoAssignConfig {
                enabled: true,
                wait_minutes: 0.5,
                pause_minutes: 2.0,
                active_hall: "Halle A".to_string(),
                rule_hall_replaces_call: true,
            },
            checkin: CheckinConfig {
                enabled: true,
                tournament_uuid: "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string(),
                missing_names_max: 5,
            },
            officials: OfficialsConfig {
                enabled: true,
                rotation_sr: true,
                rotation_ar: false,
                rotation_mode: RotationMode::Rollenwechsel,
            },
            meetingpoint: MeetingpointConfig {
                enabled: true,
                require_umpire: true,
                strict_auto_assign: true,
                auto_call: AutoCallConfig {
                    mode: AutoCallMode::Restzeit,
                    fixed_per_hall: 3,
                    horizon_minutes: 12,
                    buffer: 2,
                    cap_per_hall: 5,
                    only_scheduled: true,
                },
                missing_warn_enabled: true,
                missing_warn_minutes: 7,
                missing_announce_enabled: true,
                missing_announce_minutes: 8,
                field_check_enabled: true,
                announce_text_de: "Bitte zum Meetingpoint am Eingang.".to_string(),
                announce_text_en: "Please go to the meeting point.".to_string(),
            },
            discipline_hall_rules: vec![DisciplineHallRule {
                event_name: String::new(),
                discipline: "mens_singles".to_string(),
                draw_name: String::new(),
                hall: "Halle A".to_string(),
            }],
            locked_courts: vec![3, 7],
            finished_warning_seconds: 60,
            locked_courts_tournament: "Testturnier".to_string(),
            auto_assign_paused: true,
            auto_assign_paused_tournament: "Testturnier".to_string(),
            tablet_settings_pin: "1234".to_string(),
            tp_upload: TpUploadConfig {
                path: r"C:\Turniere\test.tp".to_string(),
                tournament_uuid: "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string(),
                auto_enabled: true,
                auto_minutes: 10,
                ereignis_enabled: false,
                ereignis_minuten: 12,
                finden_automatisch: false,
                stand: 7,
            },
            tournament_logo: LogoConfig {
                data: "aGVsbG8=".to_string(),
                mime: "image/png".to_string(),
                background_color: "#112233".to_string(),
                ..Default::default()
            },
            tl_web: TlWebConfig {
                enabled: true,
                devices: vec![TlDevice {
                    id: "dev-1".to_string(),
                    token: "tok-1".to_string(),
                    label: "Tablet Meeting Point".to_string(),
                    created_at_ms: 1_700_000_000_000,
                    hall: "Halle A".to_string(),
                    profile_id: "profil-1".to_string(),
                }],
                profiles: vec![TlPanelProfile {
                    id: "profil-1".to_string(),
                    name: "Wandmonitor".to_string(),
                    panels: vec![TlPanelSetting {
                        key: "courts".to_string(),
                        visible: true,
                        height_fr: 2.0,
                        collapsed: true,
                        column: 1,
                    }],
                    display: TlDisplaySettings {
                        show_numbers: true,
                        list_position: TlListPosition::Bottom,
                        time_stats_axis: Default::default(),
                        ..Default::default()
                    },
                    columns: 2,
                    column_widths: vec![1.5, 1.0],
                    updated_at_ms: 1_700_000_000_500,
                }],
                default_profile_id: "profil-1".to_string(),
            },
            hall_layouts: vec![HallLayoutConfig {
                hall: "Halle A".to_string(),
                columns: 4,
                origin: LayoutOrigin::TopLeft,
                serpentine: true,
                vertical: true,
            }],
            hall_colors: vec![HallColorConfig {
                hall: "Halle A".to_string(),
                color: crate::hall_colors::HALL_PALETTE[0].to_string(),
            }],
            display: DisplayConfig {
                show_club_names: true,
                show_club_logos: true,
            },
            reconnect_legacy_rev: true,
            shuttle_counter: false,
            injury_guide_seconds: RichtzeitS::default(),
        };
        config.save_to(&path).unwrap();
        assert_eq!(AppConfig::load_from(&path).unwrap(), config);
    }

    #[test]
    fn announce_block_without_name_overrides_enabled_defaults_to_true() {
        // Upgrade-Pfad v0.9.107 → v0.9.108: announce-Block vorhanden, aber das
        // neue Feld name_overrides_enabled fehlt. #[serde(default)] am Struct
        // muss den Default aus AnnounceConfig::default() (= true) ziehen, NICHT
        // bool::default() (= false) — sonst verlören Bestandsnutzer das Feature.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "announce":{"enabled":true,"rate":0.9,"gong":true,"name_overrides":[]}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert!(
            loaded.announce.name_overrides_enabled,
            "fehlendes name_overrides_enabled muss true sein (Default-Impl)"
        );
    }

    #[test]
    fn announce_block_without_new_switches_defaults_to_on() {
        // Upgrade-Pfad zu den Schaltern „Bedienung ansagen" / „Schiedsrichter
        // ansagen": Der announce-Block einer bestehenden Installation kennt
        // beide Felder nicht. Sie müssen auf true kommen (Default-Impl), nicht
        // auf bool::default() — sonst verstummten nach dem Update genau die
        // Ansagen, die der Schalter bringen soll.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "announce":{"enabled":true,"rate":0.9,"gong":true,"name_overrides":[]}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert!(
            loaded.announce.announce_scorekeeper,
            "fehlendes announce_scorekeeper muss true sein"
        );
        assert!(
            loaded.announce.announce_umpire,
            "fehlendes announce_umpire muss true sein"
        );
        assert!(
            loaded.announce.announce_hall_name,
            "fehlendes announce_hall_name muss true sein"
        );
        // Ansage-Seiten (Spec ansage-im-browser, Kriterium 15): Eine alte
        // Config lädt, und die Seiten-Vertonung bleibt aus — sie kostet
        // Azure-Aufrufe und soll niemand ungefragt bekommen.
        assert!(!loaded.announce.page_audio, "page_audio muss aus sein");
        assert!(!AnnounceConfig::default().page_audio);
    }

    #[test]
    fn announce_legacy_output_fehlt_in_alter_config_und_ist_dann_aus() {
        // Spec `ansage-ausgabegeraet` D10: Eine config.json von vor dem
        // Notfall-Schalter kennt das Feld nicht — sie muss laden und den
        // neuen Abspielweg (Schalter aus) bekommen.
        let alt: AnnounceConfig =
            serde_json::from_str(r#"{"enabled":true,"voice_de":"Microsoft Katja","rate":0.9}"#)
                .unwrap();
        assert!(!alt.legacy_output);
        assert!(alt.enabled);
        assert!(!AnnounceConfig::default().legacy_output);
        // Und der gesetzte Schalter überlebt den Roundtrip.
        let an = AnnounceConfig {
            legacy_output: true,
            ..AnnounceConfig::default()
        };
        let zurueck: AnnounceConfig =
            serde_json::from_str(&serde_json::to_string(&an).unwrap()).unwrap();
        assert!(zurueck.legacy_output);
    }

    #[test]
    fn announce_ausgabegeraet_fehlt_in_alter_config_und_ist_dann_standard() {
        // Spec `ansage-ausgabegeraet`, Kriterium 23: Eine config.json von vor
        // der Gerätewahl lädt und bedeutet Windows-Standard (leere Felder).
        let alt: AnnounceConfig =
            serde_json::from_str(r#"{"enabled":true,"legacy_output":false}"#).unwrap();
        assert!(alt.output_device.is_empty());
        assert!(alt.output_device_name.is_empty());
        assert!(AnnounceConfig::default().output_device.is_empty());
        assert!(AnnounceConfig::default().output_device_name.is_empty());
        // Eine gesetzte Wahl überlebt den Roundtrip.
        let gewaehlt = AnnounceConfig {
            output_device: "wasapi:{0.0.0.00000000}.{abc}".to_string(),
            output_device_name: "USB-Box".to_string(),
            ..AnnounceConfig::default()
        };
        let zurueck: AnnounceConfig =
            serde_json::from_str(&serde_json::to_string(&gewaehlt).unwrap()).unwrap();
        assert_eq!(zurueck, gewaehlt);
    }

    #[test]
    fn config_without_announce_key_loads_with_defaults() {
        // Ältere config.json kennt den announce-Block nicht – er muss mit
        // den Default-Werten geladen werden, statt das Laden scheitern zu
        // lassen.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded.announce, AnnounceConfig::default());
        assert!(!loaded.announce.enabled);
        assert_eq!(loaded.announce.rate, 0.8);
        assert!(!loaded.announce.gong);
        // Ebenso der court_monitor-Block – ältere config.json kennt ihn nicht.
        assert_eq!(loaded.court_monitor, CourtMonitorConfig::default());
        assert!(!loaded.court_monitor.enabled);
        assert_eq!(loaded.court_monitor.ad_interval_s, 10);
        assert!(loaded.court_monitor.show_timer);
        // Ebenso der call_timer-Block – ältere config.json (vor v0.9.52) kennt
        // ihn nicht; er muss mit den Defaults laden (Auto-Update-Pfad).
        assert_eq!(loaded.call_timer, CallTimerConfig::default());
        assert!(!loaded.call_timer.enabled);
        assert_eq!(loaded.call_timer.second_call_minutes, 2.0);
        assert_eq!(loaded.call_timer.third_call_minutes, 4.0);
        // Ebenso die Auto-Feldvergabe (vor v0.9.56 unbekannt) → Defaults.
        assert_eq!(loaded.auto_assign, AutoAssignConfig::default());
        assert!(!loaded.auto_assign.enabled);
        assert_eq!(loaded.auto_assign.wait_minutes, 1.0);
        // Tablet-Einstellungs-PIN (vor diesem Feature unbekannt) → Default „0000".
        assert_eq!(loaded.tablet_settings_pin, "0000");
        // Ebenso der Hallen-Check-In (ADR 0009) → Defaults, insbesondere aus.
        // Eine Installation, die per Auto-Update auf diese Version kommt,
        // darf ohne Zutun nichts an badhub senden.
        assert_eq!(loaded.checkin, CheckinConfig::default());
        assert!(!loaded.checkin.enabled);
        assert!(loaded.checkin.tournament_uuid.is_empty());
        assert_eq!(loaded.checkin.missing_names_max, 8);
        assert!(!loaded.checkin.is_ready());
    }

    #[test]
    fn turnier_guid_wird_aus_dem_checkin_block_uebernommen() {
        // Konfiguration einer Version vor diesem Feature: die GUID steht nur
        // im Check-In-Block. Sie muss beim Laden ins Wurzelfeld wandern —
        // sonst stünde eine Installation nach dem Auto-Update ohne GUID da
        // und dürfte nicht mehr starten.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "checkin":{"enabled":true,"tournament_uuid":"{0ea5fd86-a64f-4445-a8de-bae3dbf762ba}","missing_names_max":8}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(
            loaded.tournament_uuid,
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"
        );
        // Spiegel: der Check-In-Block trägt danach dieselbe kanonische Form.
        assert_eq!(
            loaded.checkin.tournament_uuid,
            "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"
        );
        assert!(loaded.checkin.is_ready());
    }

    #[test]
    fn wurzelfeld_gewinnt_und_spiegelt_in_den_checkin_block() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "tournament_uuid":"11111111-2222-3333-4444-555555555555",
                "checkin":{"enabled":false,"tournament_uuid":"0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA","missing_names_max":8}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(
            loaded.tournament_uuid,
            "11111111-2222-3333-4444-555555555555"
        );
        assert_eq!(
            loaded.checkin.tournament_uuid,
            "11111111-2222-3333-4444-555555555555"
        );
    }

    #[test]
    fn ohne_guid_bleibt_alles_leer_und_kanonisch_ist_none() {
        let cfg = AppConfig::default();
        assert!(cfg.tournament_uuid.is_empty());
        assert_eq!(cfg.tournament_uuid_kanonisch(), None);

        let kaputt = AppConfig {
            tournament_uuid: "nicht-gueltig".to_string(),
            ..AppConfig::default()
        };
        assert_eq!(kaputt.tournament_uuid_kanonisch(), None);

        let ok = AppConfig {
            tournament_uuid: "  {0ea5fd86-a64f-4445-a8de-bae3dbf762ba} ".to_string(),
            ..AppConfig::default()
        };
        assert_eq!(
            ok.tournament_uuid_kanonisch().as_deref(),
            Some("0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA")
        );
    }

    #[test]
    fn roundtrip_behaelt_das_wurzelfeld() {
        let cfg = AppConfig {
            tournament_uuid: "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string(),
            ..AppConfig::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""tournament_uuid":"0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA""#));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tournament_uuid, cfg.tournament_uuid);
    }

    #[test]
    fn config_without_tl_web_loads_with_the_feature_switched_off() {
        // Eine Installation, die per Auto-Update auf diese Version kommt,
        // darf die Turnierleitungs-Oberfläche NICHT stillschweigend
        // mitbringen: ohne Schalter ist der schreibende Cloud-Pfad
        // unerreichbar, weil der Relay ohne gepushte Tokens niemanden
        // hereinlässt (ADR 0011).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded.tl_web, TlWebConfig::default());
        assert!(!loaded.tl_web.enabled);
        assert!(loaded.tl_web.devices.is_empty());
    }

    #[test]
    fn tl_web_devices_survive_save_and_load() {
        // Die Gerätetokens liegen am Host und müssen einen App-Neustart
        // überleben — sonst müsste die Turnierleitung nach jedem Start alle
        // Geräte neu koppeln (ADR 0012).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut cfg = AppConfig::default();
        cfg.tl_web.enabled = true;
        cfg.tl_web.devices.push(TlDevice {
            id: "dev-1".to_string(),
            token: "tok-geheim".to_string(),
            label: "Tablet Turnierleitung".to_string(),
            created_at_ms: 1_700_000_000_000,
            hall: "Halle 2".to_string(),
            profile_id: String::new(),
        });
        cfg.save_to(&path).unwrap();

        let loaded = AppConfig::load_from(&path).unwrap();
        assert!(loaded.tl_web.enabled);
        assert_eq!(loaded.tl_web.devices.len(), 1);
        assert_eq!(loaded.tl_web.devices[0].token, "tok-geheim");
        assert_eq!(loaded.tl_web.devices[0].label, "Tablet Turnierleitung");
        assert_eq!(loaded.tl_web.devices[0].hall, "Halle 2");
    }

    #[test]
    fn tl_device_without_a_token_is_dropped_on_load() {
        // Ein Eintrag ohne Zugang ist kein Gerät, sondern ein Loch: Sobald
        // die Autorisierung eingehende Tokens in dieser Liste nachschlägt,
        // passte eine Anfrage *ohne* Token auf einen leeren Eintrag und
        // käme als vollwertiges Turnierleitungs-Gerät durch — genau der
        // Zugang, den ADR 0011 absichern soll. Solche Einträge entstehen
        // durch handgeschriebene oder halb geschriebene Dateien.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"h","port":1,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "tl_web":{"enabled":true,"devices":[
                    {"id":"kaputt","label":"ohne Token","created_at_ms":1},
                    {"id":"gut","token":"tok","label":"echt","created_at_ms":2}]}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded.tl_web.devices.len(), 1);
        assert_eq!(loaded.tl_web.devices[0].id, "gut");
    }

    #[test]
    fn tl_device_without_hall_loads_unrestricted() {
        // Die Hallen-Bindung ist optional (Ein-Hallen-Turniere, und der
        // Scope wird in dieser Stufe noch nicht erzwungen). Ein Eintrag ohne
        // das Feld muss lesbar bleiben statt das Laden scheitern zu lassen.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"h","port":1,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "tl_web":{"enabled":true,"devices":[
                    {"id":"d","token":"t","label":"L","created_at_ms":1}]}}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded.tl_web.devices.len(), 1);
        assert!(loaded.tl_web.devices[0].hall.is_empty());
    }

    #[test]
    fn checkin_is_only_ready_with_switch_and_valid_guid() {
        // Eingeschaltet allein reicht nicht — ohne GUID weiß badhub nicht,
        // zu welchem Turnier die Meldeliste gehört.
        let mut cfg = CheckinConfig {
            enabled: true,
            ..CheckinConfig::default()
        };
        assert!(!cfg.is_ready(), "ohne GUID nicht bereit");

        cfg.tournament_uuid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA".to_string();
        assert!(cfg.is_ready());

        // Ausgeschaltet bleibt ausgeschaltet, auch mit gültiger GUID.
        cfg.enabled = false;
        assert!(!cfg.is_ready());
    }

    #[test]
    fn tournament_uuid_accepts_real_turnier_de_guids() {
        // Echte Turnier-GUID aus einer turnier.de-URL.
        assert!(is_tournament_uuid("0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"));
        // Kleinschreibung, umgebende Leerzeichen und die BTP-Schreibweise
        // mit geschweiften Klammern sind dasselbe Turnier.
        assert!(is_tournament_uuid("0ea5fd86-a64f-4445-a8de-bae3dbf762ba"));
        assert!(is_tournament_uuid(
            "  0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA  "
        ));
        assert!(is_tournament_uuid("{0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA}"));
    }

    #[test]
    fn tournament_uuid_rejects_typos_and_wrong_ids() {
        assert!(!is_tournament_uuid(""));
        // Zu kurz / zu lang in einer Gruppe (klassischer Tippfehler).
        assert!(!is_tournament_uuid("0EA5FD8-A64F-4445-A8DE-BAE3DBF762BA"));
        assert!(!is_tournament_uuid("0EA5FD866-A64F-4445-A8DE-BAE3DBF762BA"));
        // Nicht-Hex-Zeichen.
        assert!(!is_tournament_uuid("0EA5FD8G-A64F-4445-A8DE-BAE3DBF762BA"));
        // Zu wenige Gruppen.
        assert!(!is_tournament_uuid("0EA5FD86-A64F-4445-A8DE"));
        // Die numerische turnier.de-Turniernummer ist NICHT die GUID.
        assert!(!is_tournament_uuid("488544"));
        // Eine ganze URL ist es auch nicht.
        assert!(!is_tournament_uuid(
            "https://www.turnier.de/tournament/0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"
        ));
    }

    /// Jede bestehende Installation bekommt die neue Fassung per Auto-Update,
    /// ihre `config.json` kennt den `tls`-Abschnitt aber nicht. Sie muss
    /// unverändert lesbar bleiben und die Vorgaben erben.
    #[test]
    fn config_ohne_tls_abschnitt_bleibt_lesbar() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        // Eine Konfiguration wie vor ADR 0047 nachstellen: alles Heutige,
        // aber der `tls`-Schluessel fehlt. Ueber den Umweg ueber `Value`
        // statt eines handgeschriebenen JSON, damit der Test nicht bricht,
        // sobald irgendwo ein Pflichtfeld dazukommt.
        let mut wert = serde_json::to_value(AppConfig::default()).unwrap();
        wert.as_object_mut()
            .expect("Config ist ein JSON-Objekt")
            .remove("tls")
            .expect("Default muss den tls-Abschnitt enthalten");
        std::fs::write(&path, serde_json::to_string_pretty(&wert).unwrap()).unwrap();

        let geladen = AppConfig::load_from(&path).expect("alte config.json muss lesbar bleiben");
        assert!(
            geladen.tls.enabled,
            "TLS ist additiv und daher standardmaessig an"
        );
        // Gegen die Konstante, nicht gegen die Zahl: Der Vorgabe-Port hat
        // sich schon einmal geändert (8443 → 443), und dieser Test soll die
        // Abwärtskompatibilität prüfen, nicht die Portwahl.
        assert_eq!(geladen.tls.port, TLS_PORT_STANDARD);
    }

    /// Der Klartext-Port darf sich durch TLS nicht verschieben — die
    /// Bestands-Pis suchen per Subnetz-Scan genau dort.
    #[test]
    fn tls_port_kollidiert_nicht_mit_dem_klartext_port() {
        let tls = TlsConfig::default();
        assert_ne!(
            tls.port,
            crate::tablet::server::TABLET_PORT,
            "TLS muss NEBEN 8088 laufen, nicht darauf"
        );
        assert_ne!(
            TLS_PORT_RUECKFALL,
            crate::tablet::server::TABLET_PORT,
            "auch der Ausweichport darf 8088 nicht wegnehmen"
        );
    }

    /// Die Vorgabe ist der Standard-Port — nur so lässt sich die Adresse
    /// ohne Portangabe schreiben, und genau dafür wurde sie gewählt.
    #[test]
    fn tls_vorgabe_ist_der_standard_port() {
        assert_eq!(TlsConfig::default().port, 443);
        assert_eq!(TLS_PORT_STANDARD, 443);
        assert_ne!(
            TLS_PORT_STANDARD, TLS_PORT_RUECKFALL,
            "der Ausweichport muss ein anderer sein"
        );
    }

    #[test]
    fn lan_and_cloud_mode_save_then_load_roundtrip() {
        // Der neue Doppelmodus muss verlustfrei gespeichert und geladen
        // werden – die Wire-Form ist `"lan+cloud"`.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let config = AppConfig {
            connection_mode: ConnectionMode::LanAndCloud,
            ..AppConfig::default()
        };
        config.save_to(&path).unwrap();
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains(r#""connection_mode": "lan+cloud""#));
        assert_eq!(AppConfig::load_from(&path).unwrap(), config);
    }

    #[test]
    fn legacy_cloud_mode_string_still_loads() {
        // Regression: eine bestehende config.json mit "connection_mode":
        // "cloud" muss unverändert als Cloud geladen werden.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "connection_mode":"cloud"}"#,
        )
        .unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded.connection_mode, ConnectionMode::Cloud);
        // Und ebenso "lan".
        std::fs::write(
            &path,
            r#"{"btp":{"host":"127.0.0.1","port":9901,"password":null},
                "badhub":{"url":"u","password":"p","live_url":""},
                "connection_mode":"lan"}"#,
        )
        .unwrap();
        assert_eq!(
            AppConfig::load_from(&path).unwrap().connection_mode,
            ConnectionMode::Lan
        );
    }

    #[test]
    fn connection_mode_enable_flags_truth_table() {
        // lan_enabled()/cloud_enabled() für alle drei Varianten.
        assert!(ConnectionMode::Lan.lan_enabled());
        assert!(!ConnectionMode::Lan.cloud_enabled());
        assert!(!ConnectionMode::Cloud.lan_enabled());
        assert!(ConnectionMode::Cloud.cloud_enabled());
        assert!(ConnectionMode::LanAndCloud.lan_enabled());
        assert!(ConnectionMode::LanAndCloud.cloud_enabled());
    }

    #[test]
    fn corrupt_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{ kaputt").unwrap();
        assert!(matches!(
            AppConfig::load_from(&path),
            Err(ConfigError::Parse(_))
        ));
    }
}

#[cfg(test)]
mod tl_device_tests {
    use super::*;

    fn geraet(id: &str) -> TlDevice {
        TlDevice {
            id: id.to_string(),
            token: format!("tok-{id}"),
            label: "Tablet".to_string(),
            created_at_ms: 1,
            hall: String::new(),
            profile_id: String::new(),
        }
    }

    #[test]
    fn a_paired_device_can_be_revoked_again() {
        // Entfernen ist der ganze Widerruf: Der nächste Push nennt das Gerät
        // nicht mehr, und der Relay ersetzt seine Liste damit vollständig.
        let mut cfg = TlWebConfig::default();
        cfg.add_device(geraet("a")).unwrap();
        cfg.add_device(geraet("b")).unwrap();
        assert!(cfg.remove_device("a"));
        assert_eq!(cfg.devices.len(), 1);
        assert!(!cfg.remove_device("a"), "zweimal entziehen ändert nichts");
    }

    #[test]
    fn pairing_the_same_device_twice_is_refused() {
        let mut cfg = TlWebConfig::default();
        cfg.add_device(geraet("a")).unwrap();
        assert!(cfg.add_device(geraet("a")).is_err());
        // Reserviert für den Kern-Zugang von badhub.
        let e = cfg
            .add_device(geraet(relay_proto::TL_GERAET_KERN))
            .unwrap_err();
        assert!(e.contains("reserviert"), "{e}");
    }

    #[test]
    fn a_device_without_access_is_no_device() {
        let mut cfg = TlWebConfig::default();
        let mut ohne = geraet("a");
        ohne.token = String::new();
        assert!(cfg.add_device(ohne).is_err());
    }

    #[test]
    fn the_list_stops_where_the_relay_stops() {
        // Der Relay verwirft eine zu lange Liste **vollständig**. Ohne diese
        // Grenze hier bliebe das unbemerkt, bis kein Gerät mehr durchkommt —
        // und auch ein Widerruf käme nicht mehr an.
        let mut cfg = TlWebConfig::default();
        for i in 0..relay_proto::MAX_TL_DEVICES_MIRRORED {
            cfg.add_device(geraet(&format!("g{i}"))).unwrap();
        }
        let err = cfg.add_device(geraet("zuviel")).unwrap_err();
        assert!(err.contains("Relay"), "sagt, woran es liegt: {err}");
    }
}

#[cfg(test)]
mod hall_layout_tests {
    use super::*;

    fn layout(hall: &str, columns: u8) -> HallLayoutConfig {
        HallLayoutConfig {
            hall: hall.to_string(),
            columns,
            origin: LayoutOrigin::BottomLeft,
            serpentine: false,
            vertical: false,
        }
    }

    #[test]
    fn upsert_replaces_an_existing_entry_by_trimmed_case_insensitive_hall_name() {
        // "Halle 1 " (Leerzeichen) und "halle 1" (Groß/klein) müssen dieselbe
        // Zeile treffen wie "Halle 1" — sonst entstünde ein Duplikat statt
        // eines Ersatzes.
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_layout(layout("Halle 1", 2)).unwrap();
        cfg.upsert_hall_layout(layout("  halle 1  ", 5)).unwrap();
        assert_eq!(cfg.hall_layouts.len(), 1, "keine Dublette");
        assert_eq!(cfg.hall_layouts[0].columns, 5, "der neue Stand gewinnt");
        assert_eq!(
            cfg.hall_layouts[0].hall, "halle 1",
            "getrimmt gespeichert (nicht Ursprungsschreibweise erzwungen)"
        );
    }

    #[test]
    fn upsert_leaves_other_halls_untouched() {
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_layout(layout("Halle 1", 2)).unwrap();
        cfg.upsert_hall_layout(layout("Halle 2", 3)).unwrap();
        assert_eq!(cfg.hall_layouts.len(), 2);
    }

    #[test]
    fn columns_boundaries_are_enforced_with_a_german_error() {
        let mut cfg = AppConfig::default();
        let err = cfg.upsert_hall_layout(layout("H", 0)).unwrap_err();
        assert_eq!(err, "Spaltenzahl muss zwischen 1 und 12 liegen.");
        assert!(
            cfg.upsert_hall_layout(layout("H", 1)).is_ok(),
            "1 ist erlaubt"
        );
        assert!(
            cfg.upsert_hall_layout(layout("H", 12)).is_ok(),
            "12 ist erlaubt"
        );
        let err = cfg.upsert_hall_layout(layout("H", 13)).unwrap_err();
        assert_eq!(err, "Spaltenzahl muss zwischen 1 und 12 liegen.");
    }

    #[test]
    fn remove_finds_the_hall_regardless_of_case_and_whitespace() {
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_layout(layout("Halle 1", 2)).unwrap();
        assert!(cfg.remove_hall_layout("  HALLE 1 "));
        assert!(cfg.hall_layouts.is_empty());
    }

    #[test]
    fn remove_reports_false_for_an_unknown_hall() {
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_layout(layout("Halle 1", 2)).unwrap();
        assert!(!cfg.remove_hall_layout("Halle 2"));
        assert_eq!(cfg.hall_layouts.len(), 1, "unbekannte Halle ändert nichts");
    }
}

#[cfg(test)]
mod hall_color_tests {
    use super::*;
    use crate::hall_colors::HALL_PALETTE;

    #[test]
    fn hall_colors_survive_a_config_roundtrip_and_default_empty() {
        // Alte Configs ohne das Feld müssen lesbar bleiben (Auto-Update!) —
        // und gespeicherte Übersteuerungen den Neustart überleben.
        let mut json: serde_json::Value =
            serde_json::to_value(AppConfig::default()).expect("Default serialisiert");
        json.as_object_mut()
            .unwrap()
            .remove("hall_colors")
            .expect("Feld existiert im neuen Schema");
        let alt: AppConfig = serde_json::from_value(json).expect("alte Config lädt");
        assert!(
            alt.hall_colors.is_empty(),
            "Default ist leer = Auto-Palette"
        );

        let mut cfg = AppConfig::default();
        cfg.upsert_hall_color("Nord", HALL_PALETTE[3]).unwrap();
        let json = serde_json::to_string(&cfg).unwrap();
        let wieder: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(wieder.hall_colors, cfg.hall_colors);
    }

    #[test]
    fn upsert_hall_color_trims_and_replaces_case_insensitive() {
        // "Halle 1 " und "halle 1" müssen dieselbe Zeile treffen — sonst
        // entstünde ein Duplikat und remove fände die Zeile nie wieder
        // (dasselbe Muster wie upsert_hall_layout).
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_color("Halle 1", HALL_PALETTE[0]).unwrap();
        cfg.upsert_hall_color("  halle 1  ", HALL_PALETTE[4])
            .unwrap();
        assert_eq!(cfg.hall_colors.len(), 1, "keine Dublette");
        assert_eq!(
            cfg.hall_colors[0].color, HALL_PALETTE[4],
            "neuer Stand gewinnt"
        );
        assert_eq!(cfg.hall_colors[0].hall, "halle 1", "getrimmt gespeichert");
    }

    #[test]
    fn upsert_hall_color_rejects_a_tone_outside_the_palette() {
        // Der Palettenzwang gilt am einzigen Schreibpunkt (ADR 0033) — auch
        // ein gültiges Hex außerhalb der Palette wird abgelehnt.
        let mut cfg = AppConfig::default();
        let err = cfg.upsert_hall_color("Nord", "#123456").unwrap_err();
        assert!(err.contains("Palette"), "deutsche Fehlermeldung: {err}");
        assert!(cfg.hall_colors.is_empty(), "nichts gespeichert");
        let err = cfg.upsert_hall_color("Nord", "rot").unwrap_err();
        assert!(err.contains("Palette"), "auch kein freier Name: {err}");
    }

    #[test]
    fn upsert_hall_color_accepts_palette_tones_case_insensitive() {
        // tl.html/React reichen den Ton durch — eine Großschreibung aus
        // fremder Quelle darf nicht an der Validierung scheitern, gespeichert
        // wird normalisiert lowercase (ADR 0033).
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_color("Nord", &HALL_PALETTE[1].to_uppercase())
            .unwrap();
        assert_eq!(cfg.hall_colors[0].color, HALL_PALETTE[1]);
    }

    #[test]
    fn upsert_hall_color_rejects_an_empty_hall_name() {
        let mut cfg = AppConfig::default();
        let err = cfg.upsert_hall_color("   ", HALL_PALETTE[0]).unwrap_err();
        assert!(err.contains("Halle"), "deutsche Fehlermeldung: {err}");
    }

    #[test]
    fn umlaut_hall_names_replace_case_insensitive() {
        // Review 2026-08-16: `eq_ignore_ascii_case` kennt keine Umlaute —
        // „SÜD" und „süd" müssen trotzdem dieselbe Zeile treffen, sonst
        // wirkt die neu gewählte Farbe nie (der Resolver nimmt die alte
        // Zeile) und remove ließe die aktive Übersteuerung stehen.
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_color("SÜD", HALL_PALETTE[0]).unwrap();
        cfg.upsert_hall_color("süd", HALL_PALETTE[1]).unwrap();
        assert_eq!(cfg.hall_colors.len(), 1, "keine Umlaut-Dublette");
        assert_eq!(cfg.hall_colors[0].color, HALL_PALETTE[1]);
        assert!(cfg.remove_hall_color("Süd"));
        assert!(cfg.hall_colors.is_empty());
    }

    #[test]
    fn remove_hall_color_matches_trimmed_case_insensitive() {
        let mut cfg = AppConfig::default();
        cfg.upsert_hall_color("Halle 1", HALL_PALETTE[0]).unwrap();
        assert!(cfg.remove_hall_color("  HALLE 1 "));
        assert!(cfg.hall_colors.is_empty());
        assert!(
            !cfg.remove_hall_color("Halle 1"),
            "zweites Entfernen: false"
        );
    }
}

/// Der alte globale Kombi-Schalter (ADR 0049) — er bleibt eine Version lang
/// lesbar, weil die einmalige Migration ihn braucht.
#[cfg(test)]
mod combo_dir_tests {
    use super::*;

    #[test]
    fn court_monitor_ohne_combo_vertical_ist_false() {
        // AK9: Eine Neuinstallation fällt auf „übereinander" — ohne Fehler.
        let cm: CourtMonitorConfig = serde_json::from_str("{}").unwrap();
        assert!(!cm.combo_vertical);
    }

    #[test]
    fn gespeicherte_config_ohne_das_feld_bleibt_lesbar() {
        // AK9 am echten Dokument: Der Assistent schreibt das Feld seit
        // ADR 0049 nicht mehr — eine so gespeicherte Datei muss laden, und
        // zwar auf den Standard, nicht in einen Fehler.
        let mut doc: serde_json::Value = serde_json::to_value(AppConfig::default()).unwrap();
        doc["court_monitor"]
            .as_object_mut()
            .expect("court_monitor ist ein Objekt")
            .remove("combo_vertical")
            .expect("die Vorgabe schreibt es noch");

        let cfg: AppConfig = serde_json::from_value(doc).unwrap();
        assert!(!cfg.court_monitor.combo_vertical);
    }

    #[test]
    fn ein_alter_gesetzter_wert_bleibt_lesbar() {
        // Das ist die Migrationsquelle: Wer heute global „nebeneinander"
        // fährt, muss beim Update noch gelesen werden können.
        let mut doc: serde_json::Value = serde_json::to_value(AppConfig::default()).unwrap();
        doc["court_monitor"]["combo_vertical"] = serde_json::Value::Bool(true);

        let cfg: AppConfig = serde_json::from_value(doc).unwrap();
        assert!(cfg.court_monitor.combo_vertical);
    }
}

/// Plätze vor/unter dem Namen der Anzeigen (ADR 0070).
#[cfg(test)]
mod anzeige_schalter_tests {
    use super::*;

    #[test]
    fn alte_config_ohne_plaetze_flagge_davor_nichts_darunter() {
        // Eine config.json von vor den Plätzen: Flaggen bleiben an.
        let c: CourtMonitorConfig =
            serde_json::from_str(r#"{"enabled":true,"layout":"split"}"#).unwrap();
        assert_eq!(c.name_davor, NamenDavor::Flagge);
        assert_eq!(c.name_darunter, NamenDarunter::Ohne);
        assert!(c.nation_an() && !c.verein_an());
        let d = CourtMonitorConfig::default();
        assert_eq!(
            (d.name_davor, d.name_darunter),
            (c.name_davor, c.name_darunter)
        );
    }

    #[test]
    fn plaetze_roundtrip_und_unbekannt_liest_als_ohne() {
        let c = CourtMonitorConfig {
            name_davor: NamenDavor::Logo,
            name_darunter: NamenDarunter::Nation,
            ..Default::default()
        };
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains(r#""name_davor":"logo""#), "{json}");
        let zurueck: CourtMonitorConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(zurueck, c);
        let neu: CourtMonitorConfig =
            serde_json::from_str(r#"{"name_davor":"zukunft","name_darunter":"zukunft"}"#).unwrap();
        assert_eq!(neu.name_davor, NamenDavor::Ohne);
        assert_eq!(neu.name_darunter, NamenDarunter::Ohne);
    }

    #[test]
    fn datenbedarf_folgt_den_plaetzen() {
        let mit = |davor, darunter| CourtMonitorConfig {
            name_davor: davor,
            name_darunter: darunter,
            ..Default::default()
        };
        use NamenDarunter as U;
        use NamenDavor as V;
        let c = mit(V::Ohne, U::Ohne);
        assert!(!c.nation_an() && !c.verein_an());
        let c = mit(V::Flagge, U::Ohne);
        assert!(c.nation_an() && !c.verein_an());
        let c = mit(V::Ohne, U::Nation);
        assert!(c.nation_an() && !c.verein_an());
        let c = mit(V::Logo, U::Ohne);
        assert!(!c.nation_an() && c.verein_an());
        let c = mit(V::Ohne, U::Verein);
        assert!(!c.nation_an() && c.verein_an());
        let c = mit(V::Logo, U::Nation);
        assert!(c.nation_an() && c.verein_an());
    }

    #[test]
    fn fuer_stream_ersetzt_plaetze_durch_stream_schalter() {
        let c = CourtMonitorConfig {
            name_davor: NamenDavor::Logo,
            name_darunter: NamenDarunter::Ohne,
            ..Default::default()
        };
        // Standard: Stream mit Flagge, ohne Verein — unabhängig vom Monitor.
        let s = c.fuer_stream();
        assert!(s.nation_an() && !s.verein_an());
        let c = CourtMonitorConfig {
            stream_nations: false,
            stream_clubs: true,
            ..c
        };
        let s = c.fuer_stream();
        assert!(!s.nation_an() && s.verein_an());
        // Alte config.json ohne die Felder: Flagge an, Verein aus.
        let alt: CourtMonitorConfig = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(alt.stream_nations && !alt.stream_clubs);
    }
}

#[cfg(test)]
mod meetingpoint_ansage_tests {
    use super::*;

    #[test]
    fn alte_config_ohne_text_bekommt_die_vorgabe() {
        let mp: MeetingpointConfig = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert_eq!(mp.announce_text_de, MP_ANSAGE_DE);
        assert_eq!(mp.announce_text_en, MP_ANSAGE_EN);
        assert_eq!(
            mp.ansage_zusatz(),
            Some(MpAnsageZusatz {
                de: MP_ANSAGE_DE.into(),
                en: MP_ANSAGE_EN.into()
            })
        );
    }

    #[test]
    fn ohne_meetingpoint_kein_zusatz() {
        assert_eq!(MeetingpointConfig::default().ansage_zusatz(), None);
    }

    #[test]
    fn eigener_text_wird_getrimmt_und_gekappt_leer_bleibt_leer() {
        let mp = MeetingpointConfig {
            enabled: true,
            announce_text_de: format!(
                "  Bitte zum Meetingpoint an der Tribüne. {}",
                "x".repeat(500)
            ),
            announce_text_en: "   ".into(),
            ..Default::default()
        };
        let z = mp.ansage_zusatz().unwrap();
        assert!(z.de.starts_with("Bitte zum Meetingpoint an der Tribüne."));
        assert_eq!(z.de.chars().count(), MP_ANSAGE_MAX);
        assert_eq!(z.en, "");
    }
}
