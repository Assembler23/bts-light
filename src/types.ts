// TypeScript-Spiegel der Rust-Strukturen (src-tauri/src/config.rs, commands.rs).

export interface BtpConfig {
  host: string;
  port: number;
  password: string | null;
}

/** Turnierquelle (Rust `QuelleArt`): BTP, ein badhub-Turnier (Paket L2) oder
 *  ein Punktspiel aus badhub (Live-Scoring für Punktspiele). */
export type QuelleArt = "btp" | "badhub" | "punktspiel";

/** Gekoppeltes Punktspiel (Rust `PunktspielConfig`). Setzt nur die Kopplung;
 *  das Token steht nie in der Konfiguration. */
export interface PunktspielConfig {
  /** Kennung der Begegnung in badhub; darunter läuft auch der Liveticker. */
  uuid: string;
  /** „Heim – Gast“. */
  name: string;
  basis: string;
  geraet_name: string;
}

/** Ergebnis von `punktspiel_koppeln` (Rust `quelle::punktspiel::Kopplung`). */
export interface PunktspielKopplung {
  punktspiel: PunktspielConfig;
  spiele: number;
  felder: number;
  /** Spiele mit noch unvollständiger Aufstellung. */
  offen: number;
  /** Begegnungen des Spieltags (1 = ein Punktspiel, ADR 0110). */
  begegnungen: number;
}

/** Eine Begegnung des Hallenspieltags (Rust `quelle::punktspiel::BegegnungKurz`). */
export interface PunktspielBegegnung {
  position: number;
  name: string;
}

/** Abgleich mit badhub (Rust `quelle::badhub::Abgleich`, Paket L3). */
export interface BadhubAbgleich {
  /** "aktuell" | "wartet" | "keine_lease" | "entzogen" | "zurueckgegeben" | "angehalten" */
  zustand: string;
  wartend: number;
  letzter_kontakt_ms: number;
  /** Fertiger Text, z. B. "badhub: aktuell" oder "5 Ereignisse warten, letzter Kontakt 10:47". */
  text: string;
  kann_beenden: boolean;
  kann_uebernehmen: boolean;
  /** Roter Hinweis (Steuerung in badhub zurückgeholt, Abgleich angehalten). */
  rot: boolean;
  /** Hinweis der Standby-Übernahme („k Eingaben abgewiesen“, „Hauptrechner war vor x s online“). */
  warnung?: string;
}

/** Lage eines Standby-PCs (Paket S2). */
export interface StandbyLage {
  /** "standby" | "inhaber" | "keine" */
  rolle: string;
  hauptrechner: string;
  epoche: number;
  gespiegelt_n: number;
  gespiegelt_ms: number;
  /** "lan" | "sicherung" | "" */
  quelle: string;
  text: string;
  kann_uebernehmen: boolean;
  hinweis?: string;
}

/** Gekoppeltes badhub-Turnier (Rust `BadhubTurnierConfig`). Setzt nur die
 *  Kopplung im Kern; das Token steht nie in der Konfiguration. */
export interface BadhubTurnierConfig {
  uuid: string;
  id: number;
  name: string;
  basis: string;
  geraet_name: string;
  /** GUID der Turnierseite (turnier.de-GUID, sonst `uuid`); leer bei älteren
   *  Kopplungen — dann gilt `uuid`. Liveticker und Check-In laufen darunter. */
  guid?: string;
}

/** Ergebnis von `badhub_koppeln` (Rust `quelle::badhub::Kopplung`). */
export interface BadhubKopplung {
  turnier: BadhubTurnierConfig;
  konkurrenzen: number;
  spiele: number;
  kern_hinweis: string | null;
  /** Paket nur teilweise geladen (Netz brach beim Nachladen ab); der Rest kommt mit der Übertragung. */
  nachlade_hinweis?: string | null;
}

export interface BadhubConfig {
  url: string;
  password: string;
  /** Öffentliche Live-Seite, z. B. https://badhub.de/live?t=bvbb */
  live_url: string;
}

/** Verbindungsart für die Schiedsrichter-Tablets. `"lan+cloud"` betreibt
 *  beide Wege gleichzeitig (z. B. Zwei-Hallen-Turnier). */
export type ConnectionMode = "lan" | "cloud" | "lan+cloud";

/** Sprachmodus der Feld-Ansagen (Rust: config::AnnounceLanguageMode). */
export type AnnounceLanguageMode = "de" | "en" | "auto";

/** Einstellungen der gesprochenen Feld-Ansagen (Rust: config::AnnounceConfig). */
export interface AnnounceConfig {
  /** Ansagen aktiv? */
  enabled: boolean;
  /** Deutsch / Englisch / Automatisch. */
  language_mode: AnnounceLanguageMode;
  /** Bevorzugte deutsche Stimme (voiceURI); leer = Browser-Standard. */
  voice_de: string;
  /** Bevorzugte englische Stimme (voiceURI); leer = Browser-Standard. */
  voice_en: string;
  /** Sprech-Geschwindigkeit (0,5–1,5). */
  rate: number;
  /** Gong vor der Ansage abspielen? */
  gong: boolean;
  /** Phonetische Aussprache-Korrekturen (Name/Namensteil → gesprochene Form). */
  name_overrides: NameOverride[];
  /** Aussprache-Korrekturen anwenden (Basis-Wörterbuch + Einträge)? Default an. */
  name_overrides_enabled: boolean;
  /** Mehr-Hallen-Turnier: nur Spiele dieser Halle (BTP-Location-Name) ansagen.
   *  Leer = alle Hallen (Standard). So hört jede Halle nur ihre eigenen Ansagen. */
  announce_hall: string;
  /** Gespeicherte Ansage-Blöcke für wiederkehrende Freitext-Ansagen. */
  saved_announcements: string[];
  /** Opt-in: eigene Aussprache-Korrekturen mit der Community-DB teilen. */
  share_corrections: boolean;
  /** Zähltafelbedienung mit ansagen? Default an. Löst ADR 0007 ab: angesagt
   *  wird, was am Feld steht — zugewiesen ODER pro-Feld-Hinweis. */
  announce_scorekeeper: boolean;
  /** Schiedsrichter/Aufschlagrichter in der Feldansage nennen? Default an.
   *  Der eigene Knopf „SR/AR ansagen" bleibt davon unberührt. */
  announce_umpire: boolean;
  /** Halle im Vorbereitungs-/Meetingpoint-Aufruf nennen (Default an). */
  announce_hall_name: boolean;
  /** „Audio für Ansage-Seiten erzeugen" (Spec ansage-im-browser): Der PC
   *  vertont Ansagen für die Browser-Seite `/ansage` — unabhängig davon, ob
   *  er selbst spricht (`enabled`). Standard aus. */
  page_audio: boolean;
  /** Notfall-Schalter „Alter Abspielweg" (Spec ansage-ausgabegeraet, D10):
   *  Ansage wie bis v0.9.317 über das Programmfenster statt über den Kern.
   *  Befristet, Standard aus. */
  legacy_output: boolean;
  /** Gewähltes Ausgabegerät der Ansage (Windows-Endpunkt-ID, Spec
   *  ansage-ausgabegeraet PR 2); leer = Windows-Standard. Je PC, wird nur
   *  über `ansage_ausgabe_setzen` geändert. */
  output_device: string;
  /** Name des gewählten Geräts — nur zur Anzeige, wenn es fehlt. */
  output_device_name: string;
}

/** Azure Neural TTS für die Ansage (Rust: config::AzureTtsConfig). */
export interface AzureTtsConfig {
  /** Azure-TTS für die Ansage verwenden? */
  enabled: boolean;
  /** Azure-Region der Speech-Ressource, z. B. „westeurope". */
  region: string;
  /** Subscription-Key (KEY 1) der Speech-Ressource. */
  key: string;
  /** Mehrsprachige Standard-/Hauptstimme, z. B. „de-DE-SeraphinaMultilingualNeural". */
  voice: string;
  /** Optionale Stimme je Disziplin (Disziplin-Kürzel wie „mens_singles" →
   *  Azure-Stimmenname). Fehlt eine Disziplin → `voice`. Frei wählbar. */
  discipline_voices?: Record<string, string>;
  /** Gewählter Sprachdienst (Spec `ansage-elevenlabs`), Werte siehe
   *  `src/io/sprachdienst.mjs`; Standard "azure". */
  dienst?: string;
  /** ElevenLabs-API-Schlüssel (Secret, nicht im Export). */
  elevenlabs_key?: string;
  /** ElevenLabs-Stimmen-ID; leer → Standardstimme „Sarah". */
  elevenlabs_voice?: string;
  /** OpenAI-API-Schlüssel (Secret) und Stimme (z. B. „coral"). */
  openai_key?: string;
  openai_voice?: string;
  /** Gemini-Schlüssel aus Google AI Studio (Secret) und Stimme (z. B. „Kore"). */
  gemini_key?: string;
  gemini_voice?: string;
  /** OpenRouter-Schlüssel (Secret, Spec `ansage-openrouter`) — zusätzlich zu
   *  den direkten Schlüsseln, ein Zugang für mehrere Modelle. */
  openrouter_key?: string;
  /** Stimme je OpenRouter-Modell-Familie („elevenlabs“ → „sarah“ …); fehlt
   *  eine, gilt die Standardstimme der Familie. */
  openrouter_voices?: Record<string, string>;
  /** Ansage in Teilen vertonen und je Teil cachen (Spec `ansage-in-teilen`,
   *  spart Zeichen); Standard aus. */
  teile?: boolean;
}

/** Ergebnis von „Dienste prüfen" je Sprachdienst (Rust: commands::DienstPruefung). */
export interface DienstPruefung {
  dienst: string;
  ok: boolean;
  /** false = kein Schlüssel gespeichert, nicht geprüft. */
  eingerichtet: boolean;
  meldung: string;
  dauer_ms: number;
}

/** Zeichenzähler je Tag und Dienst (Rust: tts_verbrauch::VerbrauchZeile). */
export interface VerbrauchZeile {
  /** JJJJ-MM-TT (Ortszeit). */
  tag: string;
  dienst: string;
  /** Zeichen, die an den Anbieter gingen. */
  zeichen: number;
  /** Neu vertonte Ansagen (kosten). */
  neu: number;
  /** Ansagen aus dem Cache (kosten nichts). */
  aus_cache: number;
}

/** Aussprache-Korrektur für die Ansage (Rust: config::NameOverride). */
export interface NameOverride {
  /** Ganzer Name ODER einzelner Namensteil (z. B. Nachname). */
  name: string;
  /** Phonetische Ersatz-Schreibweise, z. B. „Nguyen" → „Nwujen". */
  say: string;
  /** Optionales IPA-Phoneme (W3C PLS) für den Azure-Pfad (`<phoneme>`).
   *  Kommt aus dem geteilten Wörterbuch (Lexikon); im Web-Speech-Pfad ungenutzt. */
  ipa?: string;
  /** Optionale manuelle Sprach-Korrektur für den Azure-`<lang>`-Pfad. Leer =
   *  automatisch; `"de"` = erzwingt deutschen Default; sonst NameLang. */
  lang?: string;
}

/** Einstellungen des Aufruf-Timers (Rust: config::CallTimerConfig). */
export interface CallTimerConfig {
  /** Aufruf-Timer aktiv? */
  enabled: boolean;
  /** Minuten nach dem 1. Aufruf, ab denen der 2. Aufruf fällig ist. */
  second_call_minutes: number;
  /** Minuten nach dem 1. Aufruf, ab denen der 3./letzte Aufruf fällig ist. */
  third_call_minutes: number;
  /**
   * Minuten nach dem 1. Aufruf, ab denen ein Spiel ohne einen einzigen Punkt
   * als überfällig gilt — die Turnierleitungs-Seite färbt das Feld dann rot.
   * Gilt unabhängig von `enabled`.
   */
  not_started_minutes: number;
}

/** Startzeit-Prognose in der TL-Sicht (Rust: config::PredictionConfig,
 *  Spec spielzeiten-prognose). */
export interface PredictionConfig {
  /** Prognostizierte Startzeiten in TL-Web anzeigen? */
  enabled: boolean;
  /** Angenommene Bruttodauer (Minuten), solange Messwerte fehlen. */
  default_duration_mins: number;
}

/** Zähltafelbediener-Verwaltung (Rust: config::ScorekeeperConfig, ADR 0007). */
export interface ScorekeeperConfig {
  enabled: boolean;
  break_seconds: number;
}

/** Druck der Schiedsrichterzettel (Rust: `config::PrintConfig`).
 *  `printer_name` leer = Windows-Standarddrucker. */
export interface PrintConfig {
  auto_enabled: boolean;
  printer_name: string;
  /** Druckzeitpunkt (Spec zettel-druck-bei-aufruf); fehlt in alten
   *  Configs → "feldvergabe". */
  trigger?: PrintTrigger;
}

/** Wann der Autodruck druckt (Rust: `config::PrintTrigger`). */
export type PrintTrigger = "feldvergabe" | "aufruf";

/** TP-Datei an badhub (Rust: `config::TpUploadConfig`, Spec tp-datei-upload).
 *  `path` = offene Turnierdatei von BTP, `tournament_uuid` = Turnier-GUID zum
 *  Zeitpunkt der Dateiwahl (Bindung; weicht sie von `AppConfig.tournament_uuid`
 *  ab, heißt es „Datei neu wählen"). */
export interface TpUploadConfig {
  path: string;
  tournament_uuid: string;
  /** Stufe 2 (Spec tp-takt-upload): automatisch senden, solange der Liveticker läuft. */
  auto_enabled: boolean;
  /** Takt in Minuten; Rust klemmt unter 5 (`TP_TAKT_MIN_MINUTEN`), Standard 15. */
  auto_minutes: number;
  /** Ereignis-Auslöser (ADR 0062): bei neuen Spielen/Paarungen vorziehen. Standard an. */
  ereignis_enabled: boolean;
  /** Drossel: Mindestabstand in Minuten; Rust klemmt unter 5, Standard 5. */
  ereignis_minuten: number;
  /** Die in BTP geöffnete Datei selbst finden (Spec tp-datei-finden). Standard an;
   *  Handwahl oder ein Nein auf die Rückfrage schaltet es aus. */
  finden_automatisch: boolean;
  /** Schreibzähler der Automatik außerhalb des Setups (ADR 0098). Das Setup
   *  schickt ihn unverändert zurück; weicht er ab, gilt das Formular als veraltet. */
  stand: number;
}

/** Offene Rückfrage der TP-Datei-Automatik (Rust: `commands::TpFrageSicht`). */
export interface TpFrageSicht {
  name: string;
  /** Kennung aus der Datei; null = die Datei nennt keine. */
  datei_guid: string | null;
  eingetragen: string;
  /** Läuft die Übertragung? Dann startet ein Ja sie neu. */
  laeuft: boolean;
}

/** Stand der TP-Datei-Automatik (Rust: `commands::TpFindenStatus`). */
export interface TpFindenStatus {
  frage: TpFrageSicht | null;
  /** Dateiname einer still übernommenen Datei, bis der Hinweis weggeklickt ist. */
  gewechselt: string | null;
  stand: number;
}

/** Ergebnis einer beantworteten Rückfrage (Rust: `commands::TpFindenAntwort`). */
export interface TpFindenAntwort {
  config: AppConfig;
  neustart: boolean;
}

/** Ergebnis der Suche nach der in BTP geöffneten Datei (Rust: `tp_finden::TpSuche`). */
export type TpSuche =
  | { art: "gefunden"; pfad: string; name: string; info: TpFileInfo }
  | { art: "vorpruefung"; name: string; info: TpFileInfo }
  | { art: "btp_nicht_gestartet" }
  | { art: "kein_turnier_offen" }
  | { art: "kein_zugriff" }
  | { art: "haenger" }
  | { art: "mehrere" }
  | { art: "netzlaufwerk"; name: string }
  | { art: "nicht_lokal" }
  | { art: "nicht_verfuegbar" }
  | { art: "laeuft_schon" };

/** Urteil über einen gewählten Pfad (Rust: `badhub::tp_upload::TpFileInfo`). */
export type TpFileInfo =
  /** `guid` = Turnier-Kennung aus der Datei (`Settings.LinkCode`), kanonisch;
   *  null, wenn die Datei keine, eine leere oder mehrere nennt. */
  | { art: "erkannt"; groesse: number; anzeige: string; guid: string | null }
  | { art: "keine_tp_datei" }
  | { art: "zu_gross"; groesse: number }
  | { art: "nicht_gefunden" };

/** Stand des letzten Uploads (Rust: `commands::TpUploadStatus`). `ergebnis` ist
 *  der fertige Dashboard-Text; `laeuft` sperrt den Knopf. */
export interface TpUploadStatus {
  laeuft: boolean;
  zeitpunkt_ms: number | null;
  groesse: number | null;
  ergebnis: string | null;
  /** Wer `ergebnis` zuletzt geschrieben hat (Stufe 2). */
  quelle: "knopf" | "takt" | null;
  /** Takt-Zustand (Rust: `tp_takt::TaktZustand`, geflattet): nächster Termin,
   *  letzte Schnell-Prüfung, Halt-Grund. `naechster_ms` null = Takt inaktiv. */
  naechster_ms: number | null;
  geprueft_ms: number | null;
  angehalten: string | null;
  /** Warum der nächste Termin vorgezogen ist („neue Spiele“, „Paarung“); null = Takt. */
  ereignis_grund: string | null;
}

/** Schiedsrichtermanagement — globale Schalter (Rust: config::OfficialsConfig).
 *  Turnier-Spezifisches (Reihenfolge, Pausen, Sperrlisten) liegt bewusst NICHT
 *  hier, sondern in einer turniergebundenen Datei (ADR 0022). */
export interface OfficialsConfig {
  /** Mit Schiedsrichtern spielen? Aus = keine SR/AR-Elemente irgendwo. */
  enabled: boolean;
  /** Automatische Rotation für Schiedsrichter? */
  rotation_sr: boolean;
  /** Automatische Rotation für Aufschlagrichter? */
  rotation_ar: boolean;
  /** Einteilungsprinzip (ADR 0079); fehlt bei älteren Turnier-PCs. */
  rotation_mode?: RotationMode;
}

/** Einteilungsprinzip der Rotation (Rust: config::RotationMode). */
export type RotationMode = "getrennt" | "abwechselnd" | "rollenwechsel";

/** Einstellungen der automatischen Feldvergabe (Rust: config::AutoAssignConfig). */
export interface AutoAssignConfig {
  /** Automatische Feldvergabe aktiv? */
  enabled: boolean;
  /** Wartezeit in Minuten, die ein Feld frei sein muss, bevor automatisch belegt wird. */
  wait_minutes: number;
  /** Mindest-Pause eines Spielers nach seinem letzten Spiel (Minuten), bevor er
   *  wieder aufgerufen wird. 0 = Wert aus BTP (Setting 1303) übernehmen. */
  pause_minutes: number;
  /** Aktive Halle (BTP-Location-Name) für Mehr-Hallen-Turniere mit nur einer
   *  bespielten Halle pro Tag. Gesetzt = Auto-Vergabe nur dort, ohne manuellen
   *  „in Vorbereitung"-Aufruf. Leer = alle Hallen. */
  active_hall: string;
  /** Mehr-Hallen ohne aktive Halle: Die Halle aus „Disziplinen je Halle"
   *  ersetzt den Vorbereitungs-Aufruf (Spiel wird ohne Aufruf in seiner
   *  Halle vergeben). Aus = Aufruf bleibt Pflicht. */
  rule_hall_replaces_call?: boolean;
}

/** Einstellungen des Hallen-Check-Ins (Rust: config::CheckinConfig, ADR 0009).
 *
 *  Anfangszeiten, Anmeldeschlüsse und Check-In-Stände liegen bewusst NICHT
 *  hier, sondern bei badhub unter der Turnier-GUID — lokal steht nur, welches
 *  Turnier gerade läuft. */
export interface CheckinConfig {
  /** Hallen-Check-In für dieses Turnier aktiv? */
  enabled: boolean;
  /** turnier.de-Turnier-GUID (36 Zeichen) aus der Turnier-URL
   *  `turnier.de/tournament/<GUID>/matches`. Leer = nicht eingerichtet.
   *  BTP liefert sie nicht mit, sie wird einmalig eingetragen. */
  tournament_uuid: string;
  /** Bis zu wie vielen fehlenden Spielern nennt die Ansage Namen? Darüber
   *  wird nur die Anzahl angesagt. */
  missing_names_max: number;
}

/** Ist der Check-In gerade benutzbar (Rust: badhub::checkin_state::Availability)?
 *
 *  `unsupported` und `offline` sind **keine Fehler**: das Feature ist additiv,
 *  das Turnier läuft ohne es unverändert weiter (AK-C3, C4). Nur `rejected`
 *  verlangt eine Handlung — Passwort oder Turnier-Kennung stimmen nicht. */
export type CheckinAvailability =
  | "ready"
  | "offline"
  | "unsupported"
  | "rejected";

/** Ein Spieler in einer Klasse, aus Sicht der Turnierleitung.
 *
 *  Trägt mehr als die öffentliche Seite: `query` („bitte zur Turnierleitung")
 *  und `locked` verlassen badhub nach außen nie. */
export interface CheckinPlayer {
  player_id: number;
  entry_id: number;
  first: string;
  last: string;
  club: string | null;
  nationality: string | null;
  /** `open` · `checked_in` · `query` · `withdrawn` (abgemeldet, seit badhub-Migration 157) */
  state: string;
  /** `self` · `partner` · `official` — wodurch der Check-In zustande kam. */
  source: string | null;
  /** Von der Turnierleitung zurückgesetzt: Selbst-Check-In gesperrt. */
  locked: boolean;
  checked_in_at: string | null;
  /** Setzplatz der Meldung im Hauptfeld („1", „3/4"), aus dem BTP-Stand
   *  ergänzt (Spec setzplaetze-anzeigen). Fehlt bei ungesetzten Meldungen. */
  seed?: string | null;
}

/** Eine Spielklasse mit Check-In-Fenster und Meldungen. */
export interface CheckinClass {
  event_id: number;
  name: string;
  discipline: string;
  starts_at: string | null;
  closes_at: string | null;
  /** Öffnungszeitpunkt des Fensters — **von badhub berechnet**. */
  opens_at: string | null;
  /** `unscheduled` · `pending` · `open` · `closed` · `live`. Serverseitig in
   *  Europe/Berlin bestimmt; die Uhr dieses Rechners geht nicht ein. */
  state: string;
  is_live: boolean;
  gemeldet: number;
  eingecheckt: number;
  players: CheckinPlayer[];
}

/** Was die Check-In-Seite anzeigt (Rust: badhub::checkin_state::CheckinView). */
export interface CheckinView {
  availability: CheckinAvailability;
  tournament_name: string;
  classes: CheckinClass[];
  /** Klartext für die Oberfläche, wenn etwas zu sagen ist. */
  message: string;
  /** Öffentliche Check-In-Seite (`<basis>/checkin/<GUID>`) — vom Backend
   *  gebaut (eine Wahrheit); leer, wenn nicht eingerichtet. */
  public_url: string;
  /** Druckbarer QR-Aushang (`…/aushang`) zum selben Turnier. */
  poster_url: string;
  /** Kiosk-Ansicht für das Check-In-Gerät in der Halle (`…/halle`). */
  hall_url: string;
  /** Zeitplan mit allen Anfangszeiten (`…/zeitplan`). */
  schedule_url: string;
}

/** Einstellungen der Court-Monitor-Anzeige (Rust: config::CourtMonitorConfig). */
export type NamenDavor = "flagge" | "logo" | "ohne";
export type NamenDarunter = "verein" | "nation" | "ohne";

export interface CourtMonitorConfig {
  /** Court-Monitor eingerichtet/aktiv? Steuert nur die Sichtbarkeit der
   *  Monitor-Adressen – die Anzeige-Seite ist immer erreichbar. */
  enabled: boolean;
  /** Wechsel-Intervall der Werbebilder im Leerlauf (Sekunden). */
  ad_interval_s: number;
  /** Disziplin in der Kopfzeile anzeigen? */
  show_discipline: boolean;
  /** Runde in der Fußzeile anzeigen? */
  show_round: boolean;
  /** Spielnummer in der Fußzeile anzeigen? */
  show_match_number: boolean;
  /** Pausen-Countdown (Retro-Klappanzeige) anzeigen? */
  show_timer: boolean;
  /** Spieldauer (Minuten, mit Stoppuhr-Symbol) in der Kopfzeile anzeigen? */
  show_match_clock: boolean;
  /** Werbung im Leerlauf anzeigen? Aus → neutrale Leerlauf-Seite. */
  show_ads: boolean;
  /**
   * @deprecated Seit ADR 0068 wählt man die Darstellung je Gerät (Stil an der
   * Zuweisung). Bleibt lesbar und wird unverändert durchgereicht.
   */
  layout: string;
  /**
   * Platz vor dem Namen am Feld-Monitor (ADR 0070). Standard `flagge`.
   * Bestimmt zugleich, ob Nation bzw. Verein den Server Richtung Anzeige
   * verlassen.
   */
  name_davor: NamenDavor;
  /** Platz unter dem Namen am Feld-Monitor (ADR 0070). Standard `ohne`. */
  name_darunter: NamenDarunter;
  /** Flagge in der Stream-Einblendung — unabhängig von den Plätzen. Standard an. */
  stream_nations: boolean;
  /** Verein in der Stream-Einblendung. Standard aus. */
  stream_clubs: boolean;
  /**
   * @deprecated Seit ADR 0049 wird die Kombi-Ausrichtung **je Gerät** gewählt
   * (`monitor-combo-dir.json`, Command `monitor_combo_dirs`). Dieses Feld ist
   * nur noch die Quelle der einmaligen Migration und verschwindet in einer
   * späteren Version. Nicht mehr schreiben, kein Bedienelement.
   */
  combo_vertical?: boolean;
  /**
   * Darf eine Anzeige mit gesundem Push-Kanal ihren Sicherheits-Abruf auf
   * vier Sekunden verlangsamen? Standard aus; bewusst nur über die
   * `config.json` zu setzen, deshalb ohne Bedienelement im Assistenten —
   * er reicht das Feld nur unverändert durch.
   */
  push_fallback_slow: boolean;
}

/** Ein Werbebild mit optionalem Anzeige-Label (Rust: commands::CourtAd).
 *  `label === ""` bedeutet "noch kein Anzeigename gesetzt" – die UI
 *  rendert dann den Dateinamen als Fallback. */
export interface CourtAd {
  file: string;
  label: string;
  /** Hintergrundfarbe `#rrggbb` des Leerlauf-Vollbilds hinter diesem Bild
   *  (Spec werbung-hintergrund-und-feld). Vorgabe `#000000`. */
  bg: string;
  /** true, wenn über der Werbung die Feldbezeichnung erscheinen soll. */
  show_court: boolean;
  /** true, wenn das Bild zusätzlich klein in der oberen Leiste der
   *  Anzeigeseiten (neben dem Turnierlogo) erscheinen soll. */
  in_bar: boolean;
  /** true, wenn das Bild in der Stream-Werbung (OBS) erscheinen darf
   *  (Spec stream-werbung). */
  in_stream: boolean;
}

/** Was ein Court-Monitor-Gerät anzeigen soll – Feld, Info-Anzeige oder
 *  Werbung (Rust: relay_proto::MonitorTarget). */
export type MonitorTarget =
  | {
      kind: "court";
      court_id: number;
      /** Darstellung (ADR 0068); fehlt = Standard. */
      stil?: string;
    }
  | { kind: "court_tafel"; court_id: number }
  | { kind: "info_overview"; hall?: string | null }
  | { kind: "info_preparation" }
  /** Begegnung eines Punktspiels: alle Spiele und der Gesamtstand
   *  (Spec punktspiel-monitoransicht). */
  | { kind: "info_begegnung" }
  /** Hallenspieltag (ADR 0110): eine bestimmte Begegnung, zwei nebeneinander,
   *  alle kompakt. */
  | { kind: "info_begegnung_nr"; position: number }
  | { kind: "info_begegnungen"; positionen: number[] }
  | { kind: "info_spieltag" }
  | { kind: "info_winners"; rank?: number | null }
  | { kind: "ad_rotation" }
  | { kind: "ad_single"; file: string }
  | { kind: "court_combo"; court_ids: number[] }
  | {
      kind: "info_spielfolge";
      hall?: string | null;
      /** "oben" (Standard) · "spalten" · "liste" */
      anordnung?: string | null;
      /** Kommende Spiele 1–60; fehlt = 19. */
      anzahl?: number | null;
    };

/** Kombi-Ausrichtung je Monitor-Gerät (Rust: tablet::monitor::ComboDirStore).
 *  `devices[deviceId] === true` heißt „Felder nebeneinander"; `last` ist die
 *  zuletzt gewählte Ausrichtung als Vorbelegung für ein neues Kombi-Gerät. */
export interface ComboDirView {
  devices: Record<string, boolean>;
  last: boolean;
}

/** Ein platzierter Spieler im Podium (Rust: tablet::winners::WinnerPlayer). */
export interface WinnerPlayer {
  name: string;
  /** Vorname(n) und Nachname getrennt — fürs zweizeilige Rendern im Sieger-Monitor. */
  first: string;
  last: string;
  club: string | null;
}

/** Eine Platzierung im Podium (Rust: tablet::winners::Placement). */
export interface Placement {
  rank: number;
  players: WinnerPlayer[];
  walkover: boolean;
}

/** Podium einer ausgespielten Disziplin (Rust: tablet::winners::DisciplineResult). */
export interface DisciplineResult {
  draw_id: number;
  draw_name: string;
  discipline: string;
  podium: Placement[];
  finished_at: number | null;
}

/** Steuer-Ansicht der Siegerehrung (Rust: commands::WinnersView). */
export interface WinnersView {
  disciplines: DisciplineResult[];
  /** Draw-ID der aktuell gezeigten Disziplin, oder null. */
  selected: number | null;
}

/** Ein Court-Monitor-Gerät (Rust: relay_proto::MonitorDeviceInfo). */
export interface MonitorDeviceInfo {
  /** Stabile Geräte-ID (UUID, vom Monitor selbst erzeugt). */
  id: string;
  /** Kurz-Code, wie ihn der TV anzeigt. */
  code: string;
  /** CourtID des zugewiesenen Felds (Identität), oder null bei
   *  unzugewiesen ODER Info-Target (dann steht der Typ in `target`). */
  courtId: number | null;
  /** Feldname (Anzeige) des zugewiesenen Felds, oder null. */
  court: string | null;
  /** Vollständige Zuweisung (Feld oder Info-Display) – null wenn das
   *  Gerät noch keinem Target zugewiesen ist. */
  target: MonitorTarget | null;
  /** Hat sich das Gerät zuletzt gemeldet? */
  online: boolean;
  /** Vom Operator explizit gewählte Halle (Hallenname); überschreibt die aus
   *  dem Feld abgeleitete Halle. null = keine explizite Wahl. */
  hall: string | null;
  /** Kombi-Ausrichtung — nur in der Liste des Slave-PCs (ADR 0112). */
  comboVertical?: boolean;
}

/** Was der Slave-PC mit einem Monitor seiner Halle tut (Rust:
 *  relay_proto::MonitorAuftrag, ADR 0112). */
export type MonitorAuftrag =
  | { art: "zuweisen"; target: MonitorTarget | null; comboVertical: boolean | null }
  | { art: "befehl"; kind: "identify" | "reload" };

/** Eine Disziplin/Konkurrenz/Stufe→Halle-Regel (Rust: config::DisciplineHallRule).
 *  `discipline` = snake_case-Schlüssel (`mens_singles` …) oder `"*"` =
 *  Standard-Halle. `event_name` allein = ganze Konkurrenz („HD-A"); mit
 *  `draw_name` = genau diese Stufe; beides leer = ganze Disziplin.
 *  `hall` = BTP-Location-Name. */
export interface DisciplineHallRule {
  discipline: string;
  event_name?: string;
  draw_name: string;
  hall: string;
}

/** Eine Auslosung/Klasse des Turniers (Rust: commands::DrawInfo). */
export interface DrawInfo {
  discipline: string;
  /** Konkurrenz (BTP-Event); leer, wenn unbekannt. */
  event_name: string;
  draw_name: string;
}

/** Präsenz einer fernen Halle / Cloud-Slave (Rust: relay_proto::SlaveInfo). */
export interface SlaveInfo {
  id: string;
  hall: string;
  online: boolean;
  lastSeenMs: number;
}

/** Kurzlebiger 8-stelliger Telefon-Kopplungscode des Masters
 *  (Rust: relay_proto::PairingCode, ADR 0004). */
export interface PairingCode {
  code: string;
  expiresInS: number;
}

/** Ein Feld der Cloud-Feldliste (Rust: relay_proto::CourtBrief). */
export interface CourtBrief {
  id: number;
  label: string;
  hall: string;
}

/** Geräte-Anschluss der fernen Halle (Rust: commands::SlaveDeviceInfo).
 *  `relay_base` = `https://badhub.de/bts-relay/<master_ns>`; je Feld baut die
 *  UI daraus Tablet-QR (`<relay_base>/qr/<id>`) und Monitor-Link
 *  (`<relay_base>/court/<id>/display`). */
export interface SlaveDeviceInfo {
  relay_base: string;
  /** Alle im Turnier erkannten Hallennamen (aus der Relay-Feldliste) — Optionen
   *  für die Hallen-Auswahl auf dem Cloud-Slave (der kein BTP hat). Die gewählte
   *  Halle liest die UI aus der Config (`announce_hall`). */
  all_halls: string[];
  courts: CourtBrief[];
}

/** Ein Feld im Cloud-Ansage-Status (Rust: commands::CloudAnnounceCourt). */
export interface CloudAnnounceCourt {
  court_id: number;
  court: string;
  discipline: string;
  /** Klassen-Kürzel („A", „B", …) für „Herreneinzel A"; leer = keins. */
  class_label: string;
  team1: string[];
  team2: string[];
  team1_nationalities: string[];
  team2_nationalities: string[];
  match_id: number;
  /** Zähltafelbediener; ob er angesagt wird, entscheidet seit ADR 0040 der
   *  Schalter `announce.announce_scorekeeper`. */
  scorekeeper: string[];
  scorekeeper_assigned: boolean;
  /** Schiedsrichter des laufenden Spiels — damit die ferne Halle sie
   *  mitansagen kann. Leer ohne Schiedsrichter-Betrieb. */
  sr: string[];
  /** Aufschlagrichter, gleiche Herkunft. */
  ar: string[];
}

/** Ein aufgerufenes Spiel im Cloud-Ansage-Status (Rust: commands::CloudPrepared).
 *  Grundlage der Slave-Spielübersicht + des Nachrufs am Slave (Cluster C
 *  Stufe 2). */
export interface CloudPrepared {
  match_id: number;
  hall: string;
  discipline: string;
  class_label: string;
  round_name: string;
  team1: string[];
  team2: string[];
  team1_nationalities: string[];
  team2_nationalities: string[];
  called_at_ms: number;
}

/** Ein Ansage-Auftrag für den Cloud-Slave (Rust: commands::CloudAnnounceJob):
 *  derselbe Auftrag wie im Hallennetz plus der Meetingpoint-Satz, den nur der
 *  Turnier-PC kennt. */
export type CloudAnnounceJob = AnnounceJob & {
  meetingpoint_ansage: { de: string; en: string } | null;
};

/** Cloud-Ansage-Status für den fernen Slave (Rust: commands::CloudAnnounce). */
export interface CloudAnnounce {
  courts: CloudAnnounceCourt[];
  freetext: { id: number; hall: string; text: string }[];
  /** Aufgerufene Spiele der eigenen Halle (Slave-Spielübersicht + Nachruf,
   *  Cluster C Stufe 2); leer bei altem Relay/Master oder ohne Aufrufe. */
  prepared: CloudPrepared[];
  /** Ansage-Aufträge der Halle (Spec `ansage-ferne-halle`); leer bei altem
   *  Relay oder ohne `jobsSince`. */
  jobs?: CloudAnnounceJob[];
  /** Stimme der vom Master geerbten Azure-Config (ADR 0003); `null`, wenn
   *  keine Vererbung aktiv ist. Der Key selbst bleibt im Rust-Backend. */
  azure_voice: string | null;
  /** Vom Master geerbte Stimme je Disziplin (Disziplin-Kürzel → Stimme);
   *  leer ohne Vererbung/Zuordnung → Slave nutzt die Standard-Stimme. */
  azure_discipline_voices?: Record<string, string>;
  /** Vom Master geerbter Sprachdienst; `null` ohne Vererbung. */
  azure_dienst?: string | null;
}

/** Turnier-Kennzahlen fürs Dashboard (Rust: commands::TournamentStats).
 *  `null`, solange kein Snapshot vorliegt (Liveticker nicht gestartet). */
export interface TournamentStats {
  tournament_name: string;
  n_disciplines: number;
  n_players: number;
  matches_total: number;
  matches_finished: number;
  matches_running: number;
  n_courts: number;
  halls: string[];
}

/** Eine manuelle Freitext-Ansage (Rust: tablet::state::FreetextItem).
 *  `hall` = Ziel-Halle (leer = alle Hallen); `id` fortlaufend (Dedup). */
export interface FreetextItem {
  id: number;
  hall: string;
  text: string;
}

/** Ein gekoppeltes Turnierleitungs-Gerät — **ohne** seinen Zugang.
 *  Der verlässt die Konfiguration nur einmal: im QR-Code beim Koppeln. */
export interface TlDeviceInfo {
  id: string;
  label: string;
  hall: string;
  created_at_ms: number;
}

/** Zustand der Turnierleitungs-Oberfläche für die Geräteverwaltung. */
export interface TlWebInfo {
  enabled: boolean;
  devices: TlDeviceInfo[];
  /** Wie viele Kopplungen die Liste fasst. */
  max_devices: number;
  /** Wie viele Geräte die Seite **gleichzeitig** offen haben können — die
   *  spürbare Grenze. Alte Kopplungen zählen in der Liste mit, blockieren
   *  aber keinen Platz. */
  max_online: number;
}

/** Ein Weg, auf dem ein Gerät die Oberfläche erreicht. */
export interface TlEntrance {
  /** Was dransteht („Im Hallennetz" / „Über das Internet"). */
  label: string;
  /** Adresse mit Zugang im Fragment (`#t=…`) — Fragmente gehen nie an einen
   *  Server, der Zugang steht also in keinem Zugriffsprotokoll. */
  url: string;
  /** Derselbe Inhalt als QR-Code (SVG-Quelltext). */
  qr_svg: string;
}

/** Was ein frisch gekoppeltes Gerät zum Anmelden braucht. */
export interface TlPairing {
  id: string;
  /** Alle Wege — im LAN-und-Cloud-Betrieb zwei, und beide werden gebraucht:
   *  Fällt das Internet aus, muss der Weg über das Hallennetz bleiben. */
  entrances: TlEntrance[];
}

/** Ein Ansage-Auftrag der Turnierleitungs-Seite (Rust:
 *  `tablet::state::AnnounceJob`).
 *
 *  Trägt bewusst **keinen** fertigen Text: Worte, Gong, Stimme und
 *  Namenskorrektur entstehen hier am Ansage-Gerät, mit demselben Code wie bei
 *  einem Aufruf aus der Desktop-App. Sonst klänge derselbe Aufruf verschieden,
 *  je nachdem, wer ihn ausgelöst hat. */
export type AnnounceJob = {
  id: number;
  /** Ziel-Halle (leer = alle Hallen). */
  hall: string;
  createdAtMs: number;
} & (
  | {
      kind: "court_call";
      courtId: number;
      matchId: number;
      /** 2 oder 3 — gezählt am Turnier-PC, nicht hier. */
      stage: number;
      /** Welche Partei gemeint ist — Vorbild `prep_call`. Bei `team1`/
       *  `team2` nennt die Ansage nur diese eine Partei. Der Turnier-PC
       *  setzt das Feld immer (Rust-Default `both`); optional bleibt es
       *  hier nur für Aufträge aus einer älteren Fassung. */
      side?: "both" | "team1" | "team2";
    }
  | {
      /** Nur die Besetzung ansagen (Schiedsrichter/Aufschlagrichter). */
      kind: "officials";
      courtId: number;
    }
  | {
      /** Nachruf an die Zähltafelbedienung eines Felds („… bitte als
       *  Tabletbedienung melden"). **Kein Spieler-Aufruf** — der Host führt
       *  dafür einen eigenen Zähler, die Aufruf-Stufe der Spieler bleibt
       *  stehen (Spec `tl-sicht-feinschliff` Punkt 2). */
      kind: "scorekeeper_call";
      courtId: number;
      matchId: number;
      /** 1, 2 oder 3 — gezählt am Turnier-PC. */
      stage: number;
    }
  | {
      kind: "prep_call";
      matchId: number;
      side: "both" | "team1" | "team2";
      /** 2 oder 3 — gezählt am Turnier-PC, damit der Nachruf aus der Seite
       *  und der aus der Desktop-Oberfläche gleich staffeln. */
      stage: number;
    }
  | {
      /** „Feld X. Bitte mit dem Spielen beginnen." — die Aufforderung an ein
       *  besetztes Feld, auf dem noch kein Punkt gefallen ist. Ausdrücklich
       *  **kein** Aufruf: Sie zählt keine Aufruf-Stufe hoch (Spec
       *  `tl-sicht-feinschliff` A3.3). */
      kind: "start_play";
      courtId: number;
      matchId: number;
    }
  | {
      /** Erst-Ansage „neues Spiel auf dem Feld" — entsteht im Kern beim
       *  Vergleich der Feldbelegung (Spec `ansage-im-browser`, E2, ADR 0064).
       *  Nur der Master liefert sie aus; ein LAN-Ansage-Slave erkennt neue
       *  Spiele selbst (`MatchAnnouncer`). */
      kind: "court_assigned";
      courtId: number;
      matchId: number;
    }
  | {
      /** Die Aufruf-Automatik des Meetingpoints hat ein Spiel gerufen —
       *  gesprochen wie ein Vorbereitungs-Aufruf. */
      kind: "meetingpoint_call";
      /** Besetzung fertig vom Turnier-PC (ADR 0080); fehlt bei älteren. */
      sr?: string[];
      ar?: string[];
      matchId: number;
    }
  | {
      /** Nachruf an die Fehlenden einer gerufenen Partie. Trägt die Namen
       *  (wer fehlt, weiß nur der Turnier-PC). */
      kind: "meetingpoint_missing";
      matchId: number;
      names: string[];
    }
);

export interface AppConfig {
  /** Turnierquelle; fehlt sie, gilt BTP. */
  quelle?: QuelleArt;
  /** Vom Kern gepflegt (Kopplung), vom Assistenten nur gelesen. */
  badhub_turnier?: BadhubTurnierConfig;
  /** Ordner der Notfall-Sicherung eines badhub-Turniers (leer = aus, Paket S2). */
  badhub_notfall_ordner?: string;
  /** Vom Kern gepflegt (Kopplung eines Punktspiels), vom Assistenten nur gelesen. */
  punktspiel?: PunktspielConfig;
  btp: BtpConfig;
  badhub: BadhubConfig;
  /** Diagnose-Logs automatisch an badhub.de hochladen. Bei einer
   *  Neuinstallation **an** (Rust: `AppConfig::neu_installation`); im
   *  Assistenten abwählbar (Opt-out). */
  upload_logs: boolean;
  /** Zufällige, dauerhafte Installations-ID (Frontend erzeugt sie). */
  install_id: string;
  /** turnier.de-Turnier-GUID (kanonisch, Pflicht für den Liveticker-Push;
   *  Rust: AppConfig.tournament_uuid, ADR 0054). Wird in `checkin.tournament_uuid`
   *  gespiegelt — beide aus EINEM Eingabefeld. */
  tournament_uuid: string;
  /** Verbindungsart für die Tablets: LAN (lokal) oder Cloud (über badhub.de). */
  connection_mode: ConnectionMode;
  /** Ansage-Slave-Modus (Mehr-Hallen): nur BTP lesen + eigene Halle ansagen,
   *  kein Liveticker-Push/Auto-Vergabe/Tablet-Server. Zweiter Rechner in der
   *  anderen Halle, der nur Ansagen macht (es gibt genau einen Master). */
  slave_mode: boolean;
  /** „BTP nur lesen“ (Spec btp-nur-lesen): kein Schreibweg nach BTP. Fehlt = aus. */
  btp_nur_lesen?: boolean;
  /** Cloud-Ansage-Slave (Mehr-Hallen über Cloud): Kopplungs-Code/Namespace des
   *  Masters. Gesetzt + slave_mode → Hallen-Matches/Freitext kommen aus dem
   *  Cloud-Relay statt BTP. Leer = klassischer LAN-Slave. */
  master_namespace: string;
  /** Trägt der Slave-PC die Geräte seiner Halle selbst (ADR 0048/0112)?
   *  Geschrieben nur über `GlobalTeil.slave_mux_enabled`. */
  slave_mux?: { enabled: boolean };
  /** Einstellungen der gesprochenen Feld-Ansagen. */
  announce: AnnounceConfig;
  /** Hochwertige Cloud-Ansage über Azure Neural TTS (opt-in). */
  azure_tts: AzureTtsConfig;
  /** Einstellungen der Court-Monitor-Anzeige (TV am Spielfeld). */
  court_monitor: CourtMonitorConfig;
  /** Einstellungen des Aufruf-Timers (1./2./3. Aufruf). */
  call_timer: CallTimerConfig;
  /** Startzeit-Prognose in der TL-Sicht (Spec spielzeiten-prognose). */
  prediction: PredictionConfig;
  /** Zähltafelbediener-Verwaltung (ADR 0007). */
  scorekeeper: ScorekeeperConfig;
  /** Druck der Schiedsrichterzettel (Spec schiedsrichterzettel-autodruck). */
  print: PrintConfig;
  /** TP-Datei an badhub (Spec tp-datei-upload). */
  tp_upload: TpUploadConfig;
  /** Einstellungen der automatischen Feldvergabe. */
  auto_assign: AutoAssignConfig;
  /** Hallen-Check-In (ADR 0009). */
  checkin: CheckinConfig;
  /** Schiedsrichtermanagement (globale Schalter). */
  officials: OfficialsConfig;
  /** Meetingpoint (Spec `meetingpoint-spielbereit`); alles standardmäßig aus.
   *  Optional: ältere gespeicherte Stände kennen das Feld nicht. */
  meetingpoint?: MeetingpointConfig;
  /** Disziplin/Klasse→Halle-Regeln (Mehr-Hallen): schränken die Feldvergabe
   *  ein (manuell + automatisch). Leer = keine Einschränkung. */
  discipline_hall_rules: DisciplineHallRule[];
  /** Vom Operator gesperrte Felder (CourtIDs) – keine Auto-Vergabe. */
  locked_courts: number[];
  /** PIN fürs Einstellungs-Menü am Zähltablett (Feldwechsel ohne QR).
   *  Nur Ziffern, Default „0000". Reiner Bedien-Schutz, keine Sicherheitsgrenze. */
  tablet_settings_pin: string;
  /** Turnierlogo für den badhub-Liveticker (#live-logo). Upload, da BTP keins
   *  liefert. Leere `data` = kein Logo. */
  tournament_logo: LogoConfig;
  /** Turnierleitungs-Oberfläche im Browser (ADR 0010/0011). Opt-in, Default aus. */
  tl_web: TlWebConfig;
  /** Raster-Anordnung der Felder je Halle (Felderübersicht + TL-Web). Leer =
   *  Fließ-Darstellung ohne festes Raster. */
  hall_layouts: HallLayoutConfig[];
  /** Turnierweite Anzeige-Optionen (Vereinsname/-logo in TL-Web + Tablet).
   *  Zentral, nicht je Gerät. */
  display: DisplayConfig;
  /** „Bälle am Tablet zählen" (Spec tablet-ballzaehler): Zähler am
   *  Zähl-Tablet, Zahl mit dem Ergebnis nach BTP. Standard aus. */
  shuttle_counter?: boolean;
  /** Richtzeit der Behandlungspause in **Sekunden** (Spec
   *  verletzungsunterbrechung): danach wird die Uhr am Tablet rot und zählt
   *  weiter. Standard 300, der Rust-Kern klemmt auf 60–1800. */
  injury_guide_seconds?: number;
}

/** Turnierweite Anzeige-Schalter für Spielernamen (Rust: config::DisplayConfig).
 *  Vereinsname und -logo sind wie die Nationalität bewusst zuschaltbare,
 *  standardmäßig ausgeschaltete Anzeige-Felder. */
export interface DisplayConfig {
  show_club_names: boolean;
  show_club_logos: boolean;
}

/** Ecke, in der die Feld-Nummerierung beginnt — aus Sicht der Turnierleitung
 *  auf die Halle geschaut (Rust: `config::LayoutOrigin`). */
export type LayoutOrigin = "bottom_left" | "bottom_right" | "top_left" | "top_right";

/** Anordnung der Felder einer Halle als Raster (Rust: `config::HallLayoutConfig`).
 *  Host-Einstellung: Alle Geräte zeigen dasselbe Raster. */
export interface HallLayoutConfig {
  hall: string;
  columns: number;
  origin: LayoutOrigin;
  /** Richtungswechsel je Reihe (bzw. je Spalte bei `vertical`) — Schlangen-
   *  Nummerierung, wie Hallen mit 1-2-3 / 6-5-4 zählen. */
  serpentine: boolean;
  /** Spaltenweise statt reihenweise nummerieren (Feld 1 an der Start-Ecke,
   *  Feld 2 in derselben Spalte weiter weg von der Start-Reihe). */
  vertical: boolean;
}

/** Palette + effektive Farbe je Halle für den Picker der Felderübersicht
 *  (Rust: `hall_colors::HallColorsView`, Spec hallen-farben). */
export interface HallColorsView {
  /** Die kuratierten ~10 Palettentöne (Hex, lowercase). */
  palette: string[];
  /** Je Halle die effektive Farbe; leer bei Ein-Hallen-Turnieren. */
  halls: HallColorInfo[];
}

export interface HallColorInfo {
  hall: string;
  color: string;
  /** true = persistierte Übersteuerung (der Picker bietet „Automatisch"
   *  als Rückweg an). */
  overridden: boolean;
}

/** Ein gekoppeltes Turnierleitungs-Gerät (ADR 0011). */
export interface TlDevice {
  /** Stabile Kennung – erscheint im Protokoll, damit nachvollziehbar bleibt,
   *  wer was ausgelöst hat. */
  id: string;
  /** Der Zugang. Vom Turnier-PC ausgestellt, damit die `install_id` den
   *  Master nicht verlässt. Nie protokollieren, nie exportieren. */
  token: string;
  /** Anzeigename in der Geräteliste („Tablet Meeting Point"). */
  label: string;
  created_at_ms: number;
  /** Optionale Bindung an eine Halle. Leer = keine Einschränkung. */
  hall: string;
}

/** Turnierleitungs-Oberfläche (ADR 0010/0011). Der Schalter ist zugleich die
 *  Sicherung des schreibenden Cloud-Pfads: ohne ihn pusht der Turnier-PC keine
 *  Tokens, und der Relay lässt niemanden herein. */
export interface TlWebConfig {
  enabled: boolean;
  /** Gekoppelte Geräte. Eintrag entfernen = Zugang entziehen. */
  devices: TlDevice[];
  /** Panel-Profile der TL-Web-Seite (Rust: `config::TlPanelProfile`).
   *  Gepflegt wird ausschließlich in `tl.html` (ADR 0024) — hier nur die
   *  Felder, die die Desktop-App selbst liest. */
  profiles?: TlPanelProfileMirror[];
}

/** Schmaler Spiegel eines TL-Web-Panel-Profils für die Desktop-App. */
export interface TlPanelProfileMirror {
  id: string;
  name: string;
  display?: {
    /** Aufrufe am Feld beliebig oft (Feldtest 17.08.2026) — die Desktop-
     *  Felderübersicht richtet ihren Aufruf-Knopf danach aus. */
    unlimited_court_calls?: boolean;
  };
}

/** Turnierlogo (Base64) für badhubs #live-logo. */
export interface LogoConfig {
  /** Base64-Bilddaten ohne `data:`-Präfix. Leer = kein Logo. */
  data: string;
  /** MIME-Typ, z. B. "image/png". */
  mime: string;
  /** CSS-Hintergrundfarbe hinter dem Logo (leer = badhub-Standard). */
  background_color: string;
  /** Logo kommt aus badhub (Turnier-Einstellungen) — badhub ist Master, hier nicht änderbar. */
  von_badhub?: boolean;
  /** Prüfsumme des übernommenen badhub-Logos (nur vom Rust-Kern gesetzt). */
  badhub_md5?: string;
}

/** Stand des Update-Ablaufs (Rust: update::UpdateInfo, Spec
 *  `update-im-turnierbetrieb`). Das Paket wird nach dem Prüfen sofort
 *  geladen; `ready` heißt: Einbau auf Knopfdruck oder beim Beenden. */
export interface UpdateInfo {
  phase:
    | "idle"
    | "checking"
    | "downloading"
    | "ready"
    | "installing"
    | "current"
    | "error";
  /** Angebotene Version (ab `downloading`). */
  version: string | null;
  /** „Was ist neu" aus dem Manifest. */
  notes: string | null;
  /** Fehlertext (nur `error`). */
  message: string | null;
  /** Felder, auf denen gerade ein Spiel steht. */
  occupied_courts: number;
  /** Läuft die Übertragung? */
  sync_running: boolean;
  /** Einbau beim Beenden vorgemerkt? */
  install_on_exit: boolean;
  /** Version dieser App. */
  app_version: string;
  /** Stand der Geräte-Seiten (Spec `hotfix-ohne-neustart`). */
  seiten: SeitenInfo;
  /** Kernwechsel ohne Installer: Stand und Meldung nach einem Wechsel. */
  kern: KernInfo;
}

/** Stand des Kernwechsels ohne Installer (Rust: kern_tausch::KernInfo). */
export interface KernInfo {
  /** `bereit` = die neue Programmdatei liegt geprüft daneben. */
  tausch: "aus" | "laedt" | "bereit" | "nicht_moeglich" | "wechselt";
  /** Version, zu der gewechselt werden kann. */
  version: string | null;
  /** Bei `bereit`: Führt nach dem Wechsel ein Weg zurück? */
  rueckweg: boolean;
  /** Bei `nicht_moeglich`: warum (nur zur Diagnose). */
  grund: string | null;
  /** Einmalige Meldung nach einem Wechsel. */
  meldung: "keine" | "gewechselt" | "zurueckgefallen" | "zurueckgenommen";
  /** `gewechselt`: von welcher Version. `zurueckgefallen`: welche nicht
   *  anlief. `zurueckgenommen`: welche zurückgenommen wurde. */
  meldung_version: string | null;
  meldung_grund: string | null;
  /** Vorversion neben dem Programm, zu der ein Rückweg führen könnte. */
  zurueck_version: string | null;
  /** `false` = sie kann die heutigen Daten nicht lesen: Knopf aus. */
  zurueck_erlaubt: boolean;
  /** Zurückgenommene Versionen — werden nicht erneut angeboten. */
  zurueckgenommen: string[];
}

/** Stand der Geräte-Seiten (Rust: seiten_angebot::SeitenInfo). Ein
 *  Seiten-Paket ersetzt Tablet-, Monitor- und TL-Seite ohne Neustart. */
export interface SeitenInfo {
  /** Aktiver Seiten-Stand; 0 = eingebaut. */
  aktive_folge: number;
  /** Folge eines bereitliegenden Pakets. */
  bereit_folge: number | null;
  /** Einmalige Meldung nach Übernahme oder Rückweg. */
  meldung: "keine" | "uebernommen" | "zurueckgenommen";
  meldung_folge: number | null;
  /** Wen ein Tausch an diesem PC erreicht. */
  reichweite: "keine" | "lan" | "lan+cloud";
  /** Dieser PC ist Teil eines Verbunds mehrerer PCs. */
  verbund: boolean;
  /** Grund der letzten Ablehnung (nur Wartungsseite). */
  abgelehnt: string | null;
  /** Gibt es einen Stand, zu dem „Zurück" führt? */
  rueckweg: boolean;
}

export interface SyncStatus {
  running: boolean;
  /**
   * "idle" | "ok" | "warn" | "btp_error" | "push_error".
   * Seit v0.9.381: "warn" auch für eine gestörte oder gedrosselte
   * badhub-Strecke (heilt von selbst), "push_error" nur noch für den Halt
   * (Passwort oder Anmeldewand) — siehe `status_from` in commands.rs.
   */
  kind: string;
  message: string;
  updated_at_ms: number;
}

/** Internet-/Uplink-Status des Turnier-PCs (Rust: commands::InternetStatus). */
export interface InternetStatus {
  /** Ist die badhub-Cloud erreichbar (Internet/LTE aktiv)? */
  online: boolean;
}

/** Lokaler Netzwerk-Status des Turnier-PCs (Rust: commands::WifiStatus). */
export interface WifiStatus {
  /** Im lokalen BTS-Netz (btsaccess-WLAN oder 192.168.16.x am LAN)? */
  bts_network: boolean;
  /** SSID des verbundenen WLAN; null = kein WLAN (z. B. LAN-Kabel). */
  ssid: string | null;
}

/** Disziplin eines Matches (Rust: btp::model::Discipline). */
export type Discipline =
  | "mens_singles"
  | "womens_singles"
  | "mens_doubles"
  | "womens_doubles"
  | "mixed"
  | "unknown";

/** Eine Court-Zeile der Felder-Übersicht (Rust: tablet::state::CourtOverview). */
export interface CourtOverview {
  /** Stabile BTP-CourtID des Felds – die Identität (Feldnamen wiederholen
   *  sich bei Mehr-Hallen-Turnieren, die CourtID nicht). */
  court_id: number;
  /** Feldname (Anzeige), z. B. „1" oder „Feld 3". */
  court: string;
  /** Hallenname (BTP-Location) des Felds – Grundlage der hallenweisen
   *  Gruppierung. Leer bei Ein-Hallen-Turnieren. */
  location: string;
  /** Effektive Hallen-Farbe (Hex, Spec hallen-farben) — null bei
   *  Ein-Hallen-Turnieren oder Feldern ohne Halle. */
  hall_color: string | null;
  /** BTP-Match-ID des aktuellen Spiels (0 = kein Match). */
  match_id: number;
  /** Gibt es zum laufenden Spiel einen Punktverlauf? Nur dann erscheint
   *  der Graph-Knopf an der Kachel (Spec punktverlauf-graph). */
  has_timeline: boolean;
  /** Anzeigename des Matches, z. B. "HE G1"; leer wenn kein Match. */
  match_name: string;
  /** Reine BTP-Runde (z. B. "VF", "HF", "Finale", "Spiel um Platz 3"); leer
   *  wenn keine. Grundlage der K.-o.-Runden-Ansage (ab Viertelfinale). */
  round_name: string;
  /** Disziplin des aktuellen Matches. */
  discipline: Discipline;
  /** Klassen-Kürzel („A", „B", …) für „Herreneinzel A"; leer = keins. */
  class_label: string;
  team1: string[];
  team2: string[];
  /** Nationalitäten parallel zu team1 (leerer String = unbekannt). */
  team1_nationalities: string[];
  team2_nationalities: string[];
  /** Satzstand als [Team1, Team2]-Paare. */
  sets: [number, number][];
  tablet_connected: boolean;
  /** Akkustand des Tablets (Android/Chrome) – null bei iPads/Safari. */
  battery: { percent: number; charging: boolean } | null;
  /** Verletzung/Behandlung läuft an diesem Court. */
  injury: boolean;
  /** Die Turnierleitung wurde an diesen Court gerufen. */
  official_call: boolean;
  /** Aufschlagendes Team (1/2) bzw. Spieler-Index (0/1) – Monitor-Anzeige. */
  serving_team: number | null;
  serving_player: number | null;
  /** Zähltafelbediener: zugewiesener Bediener (bei aktiver Verwaltung) oder
   *  pro-Feld-Hinweis (Verlierer des Vorspiels). Leer, wenn keiner bekannt. */
  scorekeeper: string[];
  /** true, wenn `scorekeeper` aus einer echten Zuweisung stammt (sonst ist es
   *  der pro-Feld-Hinweis). Seit ADR 0040 **nur noch Anzeige-Information**:
   *  Ob angesagt wird, entscheidet `announce.announce_scorekeeper`. */
  scorekeeper_assigned: boolean;
  /** Schiedsrichter des laufenden Spiels (Spec schiedsrichter-management).
   *  Leer, wenn keiner zugewiesen ist oder ohne Schiedsrichter gespielt wird. */
  sr: string[];
  /** Aufschlagrichter des laufenden Spiels. */
  ar: string[];
  /** Konflikt-Kategorie („Verein"/„Person"), wenn ein zugewiesener Official
   *  nicht zum Spiel passt; null = kein Konflikt. Nur die Kategorie — der
   *  Grund bleibt am Turnier-PC. */
  official_warn: string | null;
  /** IDs der wirksamen Besetzung (0 = keiner) — die Auswahl trifft damit die
   *  Person, nicht den Namen (Namensgleichheit kommt vor). */
  sr_id: number;
  ar_id: number;
  /** Feld vom Operator gesperrt (bts-light-seitig) → rot, keine Auto-Vergabe. */
  locked: boolean;
  /** Hinweis zur Sperre eines badhub-Turniers („Siegerehrung bis 13:00“,
   *  „von Hand gesperrt“; Kern 0.27.0). Fehlt bei BTP-Turnieren. */
  lock_info?: string;
  /** Zeitpunkt (Unix-ms) des 1. Aufrufs = seit wann das Spiel auf dem Feld
   *  steht; null = kein Spiel. Grundlage des Aufruf-Timers. */
  on_court_since_ms: number | null;
  /** Wie oft dieses Spiel schon aufgerufen wurde, gezählt am Turnier-PC
   *  (0 = noch nie; mit „Aufrufe unbegrenzt" nach oben offen, sonst
   *  maximal 3 — KEIN `Math.min(…, 3)` daraufsetzen). Damit zeigen diese
   *  Oberfläche und die Turnierleitungs-Seite dieselbe Stufe — auch wenn
   *  die andere gerufen hat. */
  call_stage: number;
  /** Zählformat des aktuellen Matches (Sätze/Zielpunkt/Cap) für die
   *  Satz-/Matchball-Anzeige (Plan 16); 0 = kein Match/unbekannt. */
  best_of: number;
  target_score: number;
  cap_score: number;
}

/** Ein Wartender in der Zähltafelbediener-Warteschlange (Rust:
 *  tablet::state::ScorekeeperEntry, ADR 0007). */
export interface ScorekeeperEntry {
  key: string;
  names: string[];
  /** CourtID des zuletzt gespielten Felds (0 = manuell hinzugefügt). */
  from_court_id: number;
  enqueued_ms: number;
}

/** Tablet-Server-Adresse + Felder-Übersicht (Rust: commands::TabletInfo). */
export interface TabletInfo {
  /** LAN-Adresse des Tablet-Servers; leer, wenn der LAN-Pfad inaktiv ist. */
  server_host: string;
  /**
   * Verschlüsselte LAN-Adresse (`<ip>:8443`, ADR 0047); leer, wenn LAN oder
   * TLS aus ist. Bewusst die IP und nicht `bts-light.local` — Chrome unter
   * Android löst `.local` vielerorts nicht auf, und das sind genau die
   * Geräte, für die der verschlüsselte Weg gebaut wurde.
   */
  server_host_tls?: string;
  /** "lan", "cloud" oder "lan+cloud". */
  mode: ConnectionMode;
  /** Öffentliche Relay-Basis-URL; leer, wenn der Cloud-Pfad inaktiv ist. */
  relay_base: string;
  /** Ist der LAN-Pfad aktiv? Im Doppelmodus sind beide Flags true. */
  lan_enabled: boolean;
  /** Ist der Cloud-Pfad aktiv? */
  cloud_enabled: boolean;
  courts: CourtOverview[];
  /**
   * Hinweis zur Cloud-Verbindung: gesetzt, wenn der Relay diesen PC seit
   * über 30 s abweist, weil ein anderer PC dasselbe Turnier hält.
   */
  cloud_hinweis?: string | null;
  /**
   * Hinweis zum LAN-Server: gesetzt, wenn der Tablet-Port sich nicht öffnen
   * ließ, obwohl die Übertragung läuft.
   */
  lan_hinweis?: string | null;
}

/** Ergebnis des Wiederanlaufs nach einem Update (Rust:
 *  commands::WiederanlaufMeldung). Der Kern startet die Übertragung selbst;
 *  das Fenster erfährt hier nur, ob es geklappt hat. */
export interface WiederanlaufMeldung {
  gestartet: boolean;
  fehler: string | null;
}

/** Ein kampflos wertbares Spiel (Rust: tablet::state::WalkoverCandidate). */
export interface WalkoverCandidate {
  match_id: number;
  draw_id: number;
  planning_id: number;
  /** Runden-/Spielbezeichnung, z. B. "G3". */
  round_name: string;
  /** Anzeigename des Gegners, der den kampflosen Sieg erhielte. */
  opponent: string;
  /** Steht die aufgebende Mannschaft auf Seite 1 des Matches? */
  retired_is_team1: boolean;
}

/** Walkover-Vorschlag nach einer Aufgabe (Rust: commands::WalkoverProposalView). */
export interface WalkoverProposal {
  id: string;
  /** Anzeigename der aufgebenden Mannschaft. */
  retired_team: string;
  /** Disziplin/Auslosung der Aufgabe, z. B. "HE". */
  draw_name: string;
  created_at_ms: number;
  candidates: WalkoverCandidate[];
}

/** Ergebnis einer Walkover-Bestätigung (Rust: commands::WalkoverResult). */
export interface WalkoverResult {
  /** Anzahl erfolgreich nach BTP geschriebener kampfloser Wertungen. */
  written: number;
  /** Fehlermeldungen der nicht geschriebenen Spiele. */
  errors: string[];
}

/** Daten eines ausgesprochenen „in Vorbereitung"-Aufrufs
 *  (Rust: commands::PreparationCallInfo). */
export interface PreparationCallInfo {
  /** LocationID der Halle, für die gerufen wurde; null = hallenunabhängig. */
  location_id: number | null;
  /** Aufgelöster Hallenname; leer, wenn ohne Halle gerufen wurde. */
  hall: string;
  /** Zeitpunkt des Aufrufs (Unix-Millisekunden). */
  called_at_ms: number;
}

/** Ein „in Vorbereitung" ruf-bares Spiel (Rust: commands::PreparationCandidate). */
export interface PreparationCandidate {
  match_id: number;
  /** Anzeigename, z. B. "HE G1". */
  label: string;
  /** Disziplin als snake_case-Schlüssel (`mens_singles`, `mixed`, …;
   *  leer = unbekannt) — für die Ansage lokalisiert das Frontend selbst. */
  discipline: string;
  /** Name der Auslosung/Klasse (BTP `draw_name`, z. B. „HE A") — für die
   *  Disziplin/Klasse→Halle-Regel (welche Felder erlaubt sind). */
  draw_name: string;
  /** Klassen-Kürzel („A", „B", …) für „Herreneinzel A"; leer = keins. */
  class_label: string;
  /** Runden-/Spielbezeichnung (z. B. „G1", „Finale") für die Tabellenanzeige. */
  round_name: string;
  /** Angesetzte Spielzeit (BTP `PlannedTime`) als YYYYMMDDHHMM; null ohne. */
  planned_time: number | null;
  /** Spieler-Namen Team 1 (1 bei Einzel, 2 bei Doppel). */
  team1: string[];
  /** Spieler-Namen Team 2. */
  team2: string[];
  /** Nationalitäten Team 1, parallel zu `team1` (leerer String, wenn
   *  unbekannt) — Grundlage der automatischen DE/EN-Sprachwahl. */
  team1_nationalities: string[];
  /** Nationalitäten Team 2, parallel zu `team2`. */
  team2_nationalities: string[];
  /** Spielnummer (BTP MatchNr), falls vergeben. */
  match_num: number | null;
  /** Aufruf-Daten, falls das Spiel bereits gerufen wurde; sonst null. */
  call: PreparationCallInfo | null;
  /** Von der automatischen Feldvergabe ausgenommen (Spec
   *  `feldvergabe-ausnahme`)? Manuelles Zuweisen bleibt davon unberührt. */
  excluded: boolean;
  /** In welche Halle das Spiel gehört (leer = unbekannt) — Grundlage des
   *  Hallen-Kürzels an der Spielzeile (ADR 0026). */
  hall: string;
  /** Halle aus „Disziplinen je Halle" (leer = keine Regel), im Kern nach
   *  derselben Vorrangfolge wie die Vergabe bestimmt. Bindet auch die
   *  Vergabe von Hand. Fehlt bei älteren Kernen. */
  rule_hall?: string;
  /** Steht dieses Spiel gerade im manuellen Präfix der (einen, globalen)
   *  Reihenfolge? */
  manual: boolean;
  /** Meetingpoint-Stand (nur gerufen + Meetingpoint an). */
  meetingpoint?: MeetingpointStand;
  /** SR/AR eines gerufenen Spiels (ADR 0080); fehlt, wenn niemand. */
  sr?: string[];
  ar?: string[];
}

/** Ein einzucheckender Platz (Rust: relay_proto::MpPlatz). */
export type MpPlatz =
  | { art: "spieler"; seite: 1 | 2; pos: number }
  | { art: "sr" };

/** Meetingpoint-Stand einer gerufenen Partie (Rust: relay_proto::TlMeetingpoint). */
export interface MeetingpointStand {
  team1Present: boolean[];
  team2Present: boolean[];
  srName?: string;
  srPresent: boolean;
  srVorab: boolean;
  ohneSr: boolean;
  srNoetig: boolean;
  bereit: boolean;
  calledAtMs: number;
  auto: boolean;
  fehlend: string[];
}

/** Betriebsart der Aufruf-Automatik (Rust: config::AutoCallMode). */
export type AutoCallMode = "aus" | "fest" | "restzeit";

/** Meetingpoint-Einstellungen (Rust: config::MeetingpointConfig). */
export interface MeetingpointConfig {
  enabled: boolean;
  require_umpire: boolean;
  strict_auto_assign: boolean;
  auto_call: {
    mode: AutoCallMode;
    fixed_per_hall: number;
    horizon_minutes: number;
    buffer: number;
    cap_per_hall: number;
    only_scheduled: boolean;
  };
  missing_warn_enabled: boolean;
  missing_warn_minutes: number;
  missing_announce_enabled: boolean;
  missing_announce_minutes: number;
  field_check_enabled: boolean;
  /** Zusatz am Ende der Vorbereitungs-Ansage (leer = keiner). */
  announce_text_de: string;
  announce_text_en: string;
}

/** Eine Halle des Turniers (Rust: commands::PreparationLocation). */
export interface PreparationLocation {
  id: number;
  name: string;
}

/** Ruf-bare Spiele + Hallen des Turniers (Rust: commands::PreparationView). */
export interface PreparationView {
  candidates: PreparationCandidate[];
  locations: PreparationLocation[];
  /** Zusatz am Ende jeder Vorbereitungs-Ansage; null bei ausgeschaltetem
   *  Meetingpoint (Rust: config::MpAnsageZusatz). */
  meetingpoint_ansage?: { de: string; en: string } | null;
  /** Gerufene umsortierbar (nicht am Ansage-Slave; Spec meetingpoint-reihenfolge). */
  can_reorder_called?: boolean;
}

/** Eine Zeile der „Abgeschlossene Spiele"-Tabelle (Rust: commands::FinishedMatchRow). */
export interface FinishedMatchRow {
  match_id: number;
  draw_name: string;
  round_name: string;
  match_num: number | null;
  /** Angesetzte Spielzeit (YYYYMMDDHHMM), null ohne. */
  planned_time: number | null;
  team1: string[];
  team2: string[];
  /** Sieger-Team (1 oder 2). */
  winner: number;
  /** Satz-Ergebnisse als [Team1, Team2]-Paare. */
  sets: [number, number][];
  /** `normal` · `walkover` · `retired` · `disqualified`. */
  result: string;
  /** Feldname, auf dem gespielt wurde (leer = unzugewiesen). */
  court: string;
  /** Halle (leer bei Ein-Hallen-Turnieren). */
  location: string;
  finished_at: number | null;
  /** Gibt es einen Punktverlauf (Spec punktverlauf-graph)? Papier-
   *  Ergebnisse haben keinen — dann erscheint kein Graph-Knopf. */
  has_timeline: boolean;
}

/** Ein Satz im Punktverlauf (Rust: relay_proto::TimelineSet). */
export interface TimelineSet {
  /** Startstand — 0:0, außer bei Zwischenstand-Einstieg. */
  startA: number;
  startB: number;
  /** Ballwechsel-Gewinner in gespielter Reihenfolge, nur 'A'/'B'. */
  points: string;
}

/** Punktverlauf eines Matches (Rust: relay_proto::MatchTimeline). */
export interface MatchTimeline {
  sets: TimelineSet[];
  /** Aufzeichnung begann mit eingetipptem Zwischenstand. */
  midGame: boolean;
  /** Vorzeitiges Ende (Aufgabe/Disqualifikation). */
  retired: boolean;
  /** Ergebnis abgegeben — es kommen keine Ballwechsel mehr. */
  finished: boolean;
}

/** Ein Schiedsrichter für die Bedienoberfläche (Rust: commands::OfficialView).
 *  Die Inhalte der Sperrlisten sind bewusst nicht dabei — nur ihre Anzahl;
 *  geladen werden sie auf gezielte Anfrage (Personendaten). */
export interface OfficialView {
  id: number;
  /** Anzeigename „Vorname Nachname" aus BTP. */
  name: string;
  /** Position in der Rotationsreihenfolge (0-basiert). */
  position: number;
  paused: boolean;
  /** In bts-light gepflegter Stammverein (BTP liefert am Official keinen). */
  club: string;
  /** Anzahl gesperrter Vereine + Spieler. */
  blocked_count: number;
  /** Feld, auf dem er gerade Dienst tut (null = frei), plus Rolle. */
  on_duty_court_id: number | null;
  on_duty_role: string | null;
  /** Bisherige Einsätze, abgeleitet aus den beendeten Spielen. */
  appearances: number;
  /** Für ein wartendes Spiel eingeteilt (ADR 0078)? */
  reserved: boolean;
  /** Spielnummer der Reservierung (bei mehreren die kleinste), sonst null. */
  reserved_match_num: number | null;
  /** Was die Person übernehmen darf (ADR 0079); fehlt bei älteren. */
  role?: EinsatzRolle;
  /** Position in der AR-Liste (Modus A). */
  position_ar?: number;
  /** Vorschau: nächster Dienst „sr"/„ar" und Runde (0 = als Nächstes). */
  next_role?: "sr" | "ar" | null;
  next_rank?: number | null;
}

/** Einsatzrolle je Official (Rust: officials::Einsatzrolle). */
export type EinsatzRolle = "beides" | "sr" | "ar";

/** Ein abgeleiteter Einsatz fürs Detail-Overlay (Rust: AppearanceView). */
export interface AppearanceView {
  match_id: number;
  /** "sr" oder "ar". */
  role: string;
  match_name: string;
  court: string;
  finished_at: number | null;
}

/** Die Sperrlisten eines Officials (nur auf Anfrage geladen). */
export interface BlocklistView {
  clubs: string[];
  players: number[];
  /** Alle Spieler des Turniers zur Auswahl — niemand kennt PlayerIDs. */
  pick_players: PickPlayer[];
  /** Alle Vereine des Turniers zur Auswahl. */
  pick_clubs: string[];
}

/** Ein Spieler zur Auswahl in der Sperrlisten-Pflege. */
export interface PickPlayer {
  id: number;
  name: string;
  /** Verein — unterscheidet Namensgleiche. */
  club: string;
}

/** Feldweise Schalter: SR-Rotation, AR-Rotation, Zähltafelbediener-Vergabe. */
export interface CourtSwitchesView {
  court_id: number;
  court: string;
  sr: boolean;
  ar: boolean;
  operator: boolean;
}

// ─── Ansage-Seite im Browser (Spec ansage-im-browser) ──────────────────────

/** Wofür ein Ansage-Eintrag steht (Rust: relay_proto::AnsageArt). */
export type AnsageArt =
  | "court_call"
  | "prep_call"
  | "officials"
  | "start_play"
  | "scorekeeper_call"
  | "freetext"
  | "desktop"
  | "court_assigned";

/** Eine fertige Ansage zum Vertonen (Rust: commands::AnsageAuftrag). */
export interface AnsageAuftrag {
  art: AnsageArt;
  hall: string;
  courtId?: number;
  matchId?: number;
  gong?: "match" | "info";
  lang: "de" | "en";
  rate: number;
  segmente: string[];
  ssml?: string;
}

/** Vom Kern beanspruchte Quellen für den Vertoner (Rust: OffeneQuellen). */
export interface AnsageQuellen {
  jobs: AnnounceJob[];
  freitexte: FreetextItem[];
}

/** Zuhörer der Ansage-Seiten (Rust: commands::AnsageHoerer). */
export interface AnsageHoerer {
  hallen: string[];
  doppelbetrieb: string[];
}

/** Adresse der Meetingpoint-Seite (Rust: commands::MeetingpointLink). */
export interface MeetingpointLink {
  /** Leer = Turnier mit nur einer Halle. */
  hall: string;
  kind: "lan" | "lan-tls" | "cloud";
  url: string;
  qr_svg: string;
}

/** Link einer Ansage-Seite (Rust: commands::AnsageLink). */
export interface AnsageLink {
  hall: string;
  url: string;
  url_tls: string;
  qr_svg: string;
}

/** Funktion mit eigenem Ein-/Ausschalter (Rust: config_teile::Funktion).
 *  Die ersten zehn bilden den Schalter-Satz der Vorlagen (ADR 0111). */
export type Funktion =
  | "ansagen"
  | "monitore"
  | "schiedsrichter"
  | "meetingpoint"
  | "feldvergabe"
  | "aufruf_timer"
  | "autodruck"
  | "check_in"
  | "turnierleitung"
  | "zaehltafel"
  | "prognose"
  | "ballzaehler";

/** Globale Einstellungen (Rust: config_teile::GlobalTeil). */
export interface GlobalTeil {
  quelle: QuelleArt;
  badhub_notfall_ordner: string;
  btp: BtpConfig;
  badhub: BadhubConfig;
  upload_logs: boolean;
  tournament_uuid: string;
  connection_mode: ConnectionMode;
  slave_mode: boolean;
  btp_nur_lesen: boolean;
  master_namespace: string;
  slave_mux_enabled: boolean;
  tp_upload: TpUploadConfig;
  tournament_logo: LogoConfig;
}

/** Ein Teil der Konfiguration, den ein Reiter schreibt (Rust:
 *  config_teile::ConfigTeil, ADR 0111). Der Kern mischt ihn in den aktuellen
 *  Stand; was ein Teil nicht nennt, bleibt unberührt. */
export type ConfigTeil =
  | { abschnitt: "schalter"; funktion: Funktion; an: boolean }
  | {
      abschnitt: "feldvergabe";
      wait_minutes: number;
      pause_minutes: number;
      active_hall: string;
    }
  | {
      abschnitt: "disziplinen_halle";
      regeln: DisciplineHallRule[];
      ersetzt_aufruf: boolean;
    }
  | { abschnitt: "prognose"; default_duration_mins: number }
  | {
      abschnitt: "aufruf_timer";
      second_call_minutes: number;
      third_call_minutes: number;
      not_started_minutes: number;
    }
  | ({ abschnitt: "meetingpoint" } & Omit<MeetingpointConfig, "enabled">)
  | {
      abschnitt: "schiedsrichter";
      rotation_sr: boolean;
      rotation_ar: boolean;
      rotation_mode: RotationMode;
    }
  | { abschnitt: "zettel"; printer_name: string; trigger: PrintTrigger }
  | {
      abschnitt: "monitor";
      ad_interval_s: number;
      show_discipline: boolean;
      show_round: boolean;
      show_match_number: boolean;
      show_timer: boolean;
      show_match_clock: boolean;
      show_ads: boolean;
      name_davor: NamenDavor;
      name_darunter: NamenDarunter;
      stream_nations: boolean;
      stream_clubs: boolean;
    }
  | { abschnitt: "vereine"; show_club_names: boolean; show_club_logos: boolean }
  | { abschnitt: "richtzeit"; injury_guide_seconds: number }
  | { abschnitt: "tablet_pin"; pin: string }
  | { abschnitt: "check_in"; missing_names_max: number }
  | ({ abschnitt: "global" } & GlobalTeil);

// ── Vorlagen (Spec einstellungen-entschlacken, `vorlagen.rs`) ────────

export type Vorlage =
  | "zaehl_tablets"
  | "zaehl_tablets_ansage"
  | "grosses_turnier"
  | "punktspiel";

/** Ziel eines Sprungs aus der Vorschau. */
export interface VorlagenSprung {
  view: string;
  abschnitt: string;
}

export interface VorlagenZeile {
  funktion: Funktion;
  name: string;
  alt: boolean;
  neu: boolean;
  /** Wirkt erst nach einem Neustart der Übertragung (Meetingpoint). */
  nach_neustart: boolean;
  /** Warum der Sollwert nicht erreicht wird. */
  grund: string | null;
  sprung: VorlagenSprung | null;
}

export interface VorlagenVorschau {
  vorlage: Vorlage;
  name: string;
  zeilen: VorlagenZeile[];
  hinweise: { text: string; sprung: VorlagenSprung | null }[];
  aendert_etwas: boolean;
  braucht_neustart: boolean;
}
