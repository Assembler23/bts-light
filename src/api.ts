// Typsichere Wrapper um die Tauri-Commands (src-tauri/src/commands.rs).

import { invoke } from "@tauri-apps/api/core";
import type {
  ConfigTeil,
  QuelleArt,
  Vorlage,
  VorlagenVorschau,
  EinsatzRolle,
  AnnounceJob,
  AnsageAuftrag,
  AnsageHoerer,
  AnsageLink,
  MeetingpointLink,
  AnsageQuellen,
  AppConfig,
  BadhubKopplung,
  PunktspielKopplung,
  PunktspielBegegnung,
  BadhubAbgleich,
  StandbyLage,
  BadhubTurnierConfig,
  CheckinView,
  CloudAnnounce,
  CourtAd,
  DrawInfo,
  FinishedMatchRow,
  MatchTimeline,
  UpdateInfo,
  FreetextItem,
  HallColorsView,
  HallLayoutConfig,
  ComboDirView,
  MonitorAuftrag,
  MonitorDeviceInfo,
  MonitorTarget,
  NameOverride,
  PairingCode,
  PreparationView,
  ScorekeeperEntry,
  OfficialView,
  AppearanceView,
  BlocklistView,
  CourtSwitchesView,
  InternetStatus,
  SlaveInfo,
  SlaveDeviceInfo,
  SyncStatus,
  TabletInfo,
  TlPairing,
  TlWebInfo,
  TournamentStats,
  TpFileInfo,
  TpFindenAntwort,
  TpFindenStatus,
  TpSuche,
  TpUploadStatus,
  WalkoverProposal,
  WalkoverResult,
  WiederanlaufMeldung,
  WifiStatus,
  WinnersView,
  MpPlatz,
  DienstPruefung,
  VerbrauchZeile,
} from "./types";

export const loadConfig = (): Promise<AppConfig> => invoke("load_config");

export const saveConfig = (config: AppConfig): Promise<void> =>
  invoke("save_config", { config });

/** Schreibt Teile der Konfiguration, ohne die Übertragung neu zu starten
 *  (ADR 0111). Liefert den neuen Stand — die Seite übernimmt ihn per
 *  `onConfigSaved`, sonst schickte sie später einen veralteten zurück. */
export const configTeileSetzen = (teile: ConfigTeil[]): Promise<AppConfig> =>
  invoke("config_teile_setzen", { teile });

/** Vorschau einer Vorlage (Spec einstellungen-entschlacken): ändert nichts. */
export const vorlageVorschau = (
  vorlage: Vorlage,
  quelle?: QuelleArt,
): Promise<VorlagenVorschau> => invoke("vorlage_vorschau", { vorlage, quelle: quelle ?? null });

/** Wendet eine Vorlage an (setzt nur die zehn Funktionsschalter). */
export const vorlageAnwenden = (
  vorlage: Vorlage,
): Promise<{ config: AppConfig; vorschau: VorlagenVorschau }> =>
  invoke("vorlage_anwenden", { vorlage });

/** Koppelt diesen PC mit dem Code aus badhub an ein badhub-Turnier und lädt
 *  das Turnierpaket (Quelle badhub, Paket L2). */
export const badhubKoppeln = (
  code: string,
  geraetName: string,
): Promise<BadhubKopplung> =>
  invoke("badhub_koppeln", { code, geraetName });

/** Koppelt diesen PC mit dem Code aus Mein Badhub an ein Punktspiel
 *  (Live-Scoring für Punktspiele, Quelle punktspiel). */
export const punktspielKoppeln = (
  code: string,
  geraetName: string,
): Promise<PunktspielKopplung> =>
  invoke("punktspiel_koppeln", { code, geraetName });

/** Begegnungen des laufenden Punktspiels bzw. Hallenspieltags (ADR 0110). */
export const punktspielBegegnungen = (): Promise<PunktspielBegegnung[]> =>
  invoke("punktspiel_begegnungen");

/** Abgleich mit badhub (Paket L3): Lease, wartende Ereignisse, Knöpfe.
 *  `null` bei BTP oder ohne geladenes badhub-Turnier. */
export const badhubAbgleich = (): Promise<BadhubAbgleich | null> =>
  invoke("badhub_abgleich");

/** „Turnier beenden / Steuerung an badhub zurückgeben" — nur mit leerer
 *  Outbox; löscht danach den Personenauszug. */
export const badhubTurnierBeenden = (): Promise<string> =>
  invoke("badhub_turnier_beenden");

/** „Steuerung wieder übernehmen" nach Rückgabe oder Rückholung. */
export const badhubSteuerungUebernehmen = (): Promise<string> =>
  invoke("badhub_steuerung_uebernehmen");

/** Lage des Standby-PCs (Paket S2), `null` am Hauptrechner oder bei BTP. */
export const badhubStandbyLage = (): Promise<StandbyLage | null> =>
  invoke("badhub_standby_lage");

/** Notfall-Sicherung (`notfall-<uuid>.btsk`) einlesen. */
export const badhubSicherungEinlesen = (pfad: string): Promise<string> =>
  invoke("badhub_sicherung_einlesen", { pfad });

/** „Hauptrechner ausgefallen – Turnier übernehmen“ (Paket S2). */
export const badhubStandbyUebernehmen = (): Promise<string> =>
  invoke("badhub_standby_uebernehmen");

/** Slave-Schlüssel des Turnier-PCs für LAN-Ansage-Slaves (badhub-Turnier). */
export const badhubSlaveSchluessel = (): Promise<string | null> =>
  invoke("badhub_slave_schluessel");

/** Slave-Schlüssel am Ansage-Slave eintragen (vom Turnier-PC abgelesen). */
export const badhubSlaveSchluesselSetzen = (schluessel: string): Promise<void> =>
  invoke("badhub_slave_schluessel_setzen", { schluessel });

/** Das gekoppelte badhub-Turnier, `null` ohne Kopplung. */
export const badhubTurnierInfo = (): Promise<BadhubTurnierConfig | null> =>
  invoke("badhub_turnier_info");

/** Testet die BTP-Verbindung, liefert bei Erfolg den Turniernamen. */
export const testBtp = (
  host: string,
  port: number,
  password: string | null,
): Promise<string> => invoke("test_btp", { host, port, password });

/** Synthetisiert eine Ansage per Azure Neural TTS; liefert MP3 als Base64.
 *  Wirft, wenn Azure aus/fehlerhaft ist → Aufrufer fällt auf Web Speech zurück. */
export const azureTtsSpeak = (ssml: string): Promise<string> =>
  invoke("azure_tts_speak", { ssml });

/** „Dienste prüfen": winzige Probe an jeden eingerichteten Sprachdienst
 *  (gespeicherter Stand). Kostet je Dienst ein paar Zeichen. */
export const ttsDienstePruefen = (): Promise<DienstPruefung[]> =>
  invoke("tts_dienste_pruefen");

/** Zeichenzähler der Cloud-Stimmen, letzte 14 Tage, neuester Tag zuerst.
 *  Nur Zahlen je Tag und Dienst (dieser PC). */
export const ttsVerbrauch = (): Promise<VerbrauchZeile[]> => invoke("tts_verbrauch");

/** Sprachmodelle, die OpenRouter gerade anbietet (öffentliche Liste, ohne
 *  Schlüssel). `null`, wenn nicht abrufbar (offline) — dann nichts ausgrauen. */
export const openrouterModelle = (): Promise<string[] | null> => invoke("openrouter_modelle");

// ─── Ansage-Ton aus dem Kern (Spec ansage-ausgabegeraet, ADR 0065) ───────
// Fehler kommen als "<code>: <Text>" (Codes in io/tonWeg.mjs).

/** Ergebnis eines abgespielten Stücks. */
export interface Abspielbericht {
  abgebrochen: boolean;
  neuGeoeffnet: number;
  /** Worüber gespielt wurde: Windows-Standard, gewähltes Gerät oder — weil
   *  das gewählte fehlte — Ersatz über den Standard. */
  geraet: "standard" | "gewaehlt" | "ersatz";
}

/** Ausgabe für die Anzeige auf der Seite Ansagen. */
export interface AusgabeInfo {
  /** false = kein Kern-Weg (Linux) — dann spielt das Programmfenster. */
  unterstuetzt: boolean;
  /** Name des Windows-Standardgeräts; nur zur Anzeige, nie ins Log. */
  standard: string | null;
  /** Name des gewählten Geräts; `null` = Windows-Standard. */
  gewaehlt: string | null;
  /** false = das gewählte Gerät ist gerade nicht angeschlossen. */
  verfuegbar: boolean;
}

/** Ein aktives Ausgabegerät für die Auswahl „Ansage über". */
export interface GeraetInfo {
  id: string;
  name: string;
}

export interface StimmeInfo {
  name: string;
  sprache: string;
}

/** Spielt PCM16 mono (little endian) über den Kern; kehrt nach dem Ende
 *  zurück. Raw-IPC: die Samples gehen ohne Base64/JSON über die Brücke. */
export const ansagePcmSpielen = (
  pcm: Int16Array,
  rate: number,
  art: "gong" | "sprache",
): Promise<Abspielbericht> =>
  invoke("ansage_pcm_spielen", new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength), {
    headers: { "x-rate": String(rate), "x-art": art },
  });

/** Windows-Stimme im Kern: synthetisieren und abspielen. */
export const ansageStimmeSpielen = (
  segmente: string[],
  lang: "de" | "en",
  voice: string,
  rate: number,
): Promise<Abspielbericht> =>
  invoke("ansage_stimme_spielen", { segmente, lang, voice, rate });

/** `hart`: Frist abgelaufen — der Kern gibt zusätzlich seinen Audio-Thread
 *  auf, damit ein hängender Treiberaufruf die folgenden Ansagen nicht bremst. */
export const ansageAbbrechen = (hart = false): Promise<void> =>
  invoke("ansage_abbrechen", { hart });

export const ansageAusgabe = (): Promise<AusgabeInfo> => invoke("ansage_ausgabe");

export const ansageStimmen = (): Promise<StimmeInfo[]> => invoke("ansage_stimmen");

export const ansageGeraete = (): Promise<GeraetInfo[]> => invoke("ansage_geraete");

/** Gerät für die Ansage wählen (leere `id` = Windows-Standard). Eigener
 *  Command statt save_config: Das Feld gehört dem PC und ist dort gegen
 *  alte Stände aus anderen Formularen geschützt. */
export const ansageAusgabeSetzen = (id: string, name: string): Promise<AppConfig> =>
  invoke("ansage_ausgabe_setzen", { id, name });

export const startSync = (): Promise<void> => invoke("start_sync");

export const stopSync = (): Promise<void> => invoke("stop_sync");

// ── Update im Turnierbetrieb (Spec `update-im-turnierbetrieb`) ──
// Der ganze Ablauf lebt im Rust-Kern (R1); das Frontend stößt an und liest.

/** Auf ein Update prüfen und es sofort im Hintergrund laden. Kehrt sofort
 *  zurück — der Fortschritt kommt über `updateInfo`. */
export const updateCheck = (): Promise<void> => invoke("update_check");

export const updateInfo = (): Promise<UpdateInfo> => invoke("update_info");

/** Geladenes Update jetzt einbauen: sichert den Live-Stand, merkt sich, ob
 *  die Übertragung lief (Wiederanlauf), und startet den Installer — die App
 *  endet darin und kommt als neue Version zurück. */
export const updateInstallNow = (): Promise<void> => invoke("update_install_now");

/** Einbau beim Beenden vormerken bzw. die Vormerkung lösen. */
export const updateSetInstallOnExit = (an: boolean): Promise<void> =>
  invoke("update_set_install_on_exit", { an });

// ── Hotfix ohne Neustart (Spec `hotfix-ohne-neustart`) ──

/** Im Hintergrund nach einem Seiten-Paket suchen und es vorladen. Kehrt
 *  sofort zurück; übernommen wird nur per Klick. */
export const seitenSuchen = (): Promise<void> => invoke("seiten_suchen");

/** Das bereitliegende Seiten-Paket übernehmen: Tablet-, Monitor- und
 *  TL-Seite wechseln sofort, keine Verbindung reißt ab. */
export const seitenUebernehmen = (): Promise<void> => invoke("seiten_uebernehmen");

/** Zurück zum vorigen Seiten-Stand; der zurückgenommene wird nicht erneut
 *  angeboten. */
export const seitenZurueck = (): Promise<void> => invoke("seiten_zurueck");

/** Wechsel auf die vorgeladene Version ohne Installer: Programmdatei
 *  tauschen, Übertragung anhalten, App beenden — ein Wächter startet die
 *  neue Version und stellt diese wieder her, falls sie nicht anläuft. */
export const kernWechseln = (): Promise<void> => invoke("kern_wechseln");

/** Zurück zur Vorversion: derselbe Ablauf mit vertauschten Rollen. Die
 *  laufende Version wird danach nicht erneut angeboten. */
export const kernZurueck = (): Promise<void> => invoke("kern_zurueck");

/** Die einmalige Meldung im Update-Banner schließen. */
export const updateMeldungWeg = (welche: "seiten" | "kern"): Promise<void> =>
  invoke("update_meldung_weg", { welche });

/** Ergebnis des Wiederanlaufs nach einem Update abholen (einmalig beim
 *  Start). Den Start selbst hat der Rust-Kern schon erledigt; hier steht
 *  nur, ob er lief und — falls nicht — warum. */
export const takeWiederanlauf = (): Promise<WiederanlaufMeldung> =>
  invoke("take_wiederanlauf");

export const getStatus = (): Promise<SyncStatus> => invoke("get_status");

/** Aktuelles WLAN (SSID) des Turnier-PCs für die Kopfzeile. */
export const wifiStatus = (): Promise<WifiStatus> => invoke("wifi_status");

/** Internet-/Uplink-Status (badhub-Cloud erreichbar?) für die Kopfzeile. */
export const internetStatus = (): Promise<InternetStatus> =>
  invoke("internet_status");

/** Öffnet die Live-Seite im Browser. display: null | "monitor" | "next". */
export const openLiveView = (display: string | null): Promise<void> =>
  invoke("open_live_view", { display });

/** Tablet-Server-Adresse + Felder-Übersicht für die Turnierleitung. */
export const tabletOverview = (): Promise<TabletInfo> =>
  invoke("tablet_overview");

/** Weist ein Match einem Feld zu (schreibt nach BTP). */
export const assignCourt = (matchId: number, courtId: number): Promise<void> =>
  invoke("assign_court", { matchId, courtId });

/** Gibt ein Feld frei (schreibt nach BTP). */
export const freeCourt = (courtId: number): Promise<void> =>
  invoke("free_court", { courtId });

/** Feld sperren/entsperren (bts-light-seitig, persistiert in Config). */
export const setCourtLocked = (
  courtId: number,
  locked: boolean,
): Promise<void> => invoke("set_court_locked", { courtId, locked });

/** Spiel von der automatischen Feldvergabe ausnehmen/wieder aufnehmen (Spec
 *  `feldvergabe-ausnahme`) — betrifft nie manuelles Zuweisen. */
export const autoAssignExclude = (
  matchId: number,
  excluded: boolean,
): Promise<void> => invoke("auto_assign_exclude", { matchId, excluded });

/** Ein noch nicht gerufenes Spiel vor ein anderes ziehen (Spec
 *  `spielliste-manuelle-reihenfolge`, ADR 0023) — die Halle wird
 *  serverseitig aus dem Match abgeleitet. `beforeMatchId = null` heißt
 *  „ans Ende des aktuell sichtbaren Präfix-Blocks". */
export const queueReorder = (
  matchId: number,
  beforeMatchId: number | null,
): Promise<void> => invoke("queue_reorder", { matchId, beforeMatchId });

/** Ein gerufenes Spiel in der Aufruf-Reihenfolge vor ein anderes gerufenes
 *  Spiel derselben Halle ziehen (Spec `meetingpoint-reihenfolge`, ADR 0077);
 *  `beforeMatchId = null` heißt „ans Ende der Gerufenen". Fehler (andere
 *  Halle, nicht mehr gerufen) kommen als Ablehnung zurück. */
export const calledReorder = (
  matchId: number,
  beforeMatchId: number | null,
): Promise<void> => invoke("called_reorder", { matchId, beforeMatchId });

/** Verwirft die manuelle Spielreihenfolge ALLER Hallen auf einmal (globaler
 *  Reset-Knopf, Spec `spielliste-manuelle-reihenfolge`). */
export const queueOrderReset = (): Promise<void> => invoke("queue_order_reset");

/** Öffnet das Log-Verzeichnis im Datei-Manager. */
export const openLogDir = (): Promise<void> => invoke("open_log_dir");

/** Master-Identität exportieren (ADR 0006): JSON-Bündel (install_id +
 *  Einstellungen, OHNE Passwörter) für den Umzug auf einen neuen Turnier-PC. */
export const exportIdentity = (): Promise<string> => invoke("export_identity");

/** Master-Identität importieren (ADR 0006): übernimmt install_id + Einstellungen
 *  aus dem Bündel; die lokal gesetzten Passwörter bleiben. Liefert die neue Config. */
export const importIdentity = (bundle: string): Promise<AppConfig> =>
  invoke("import_identity", { bundle });

/** Installierte App-Version (Rust: CARGO_PKG_VERSION). */
export const appVersion = (): Promise<string> => invoke("app_version");

/** Öffnet eine URL im Standardbrowser. Der Rust-Kern lässt nur zu: `https`,
 *  `http` auf localhost/127.0.0.1/bts-light.local sowie `http` auf den
 *  eigenen LAN-Tablet-Server (`open_url_erlaubt`); sonst lehnt das Promise ab. */
export const openExternal = (url: string): Promise<void> =>
  invoke("open_external", { url });

/** Offene Walkover-Vorschläge nach Aufgaben (Aufgabe → restliche Spiele). */
export const walkoverProposals = (): Promise<WalkoverProposal[]> =>
  invoke("walkover_proposals");

/** Wertet die ausgewählten Spiele kampflos (Walkover) nach BTP. */
export const confirmWalkover = (
  proposalId: string,
  matchIds: number[],
): Promise<WalkoverResult> =>
  invoke("confirm_walkover", { proposalId, matchIds });

/**
 * Ergebnis eines Spiels aus der Turnierleitung eintragen (Backend-
 * Finalisierung): `sets` als [[team1, team2], …]. Reguläres Ergebnis;
 * serverseitig R5-validiert. Steht das Spiel noch auf einem Feld, wird es
 * im selben Zug freigegeben.
 *
 * `shuttles` (optional, 0–99): verbrauchte Bälle. Ohne Angabe bleibt der
 * Wert, den BTP hat; bei ausgeschaltetem Ballzähler zählt die Angabe nicht.
 */
export const enterResult = (
  matchId: number,
  sets: [number, number][],
  shuttles?: number,
): Promise<void> =>
  invoke("enter_result", { matchId, sets, shuttles: shuttles ?? null });

/**
 * Disqualifikation aus der Turnierleitung (P3, BTP-ScoreStatus 3): `loserTeam`
 * (1 oder 2) wird disqualifiziert, der Gegner gewinnt. Bereits gespielte `sets`
 * bleiben erhalten (Disqualifikation kann mitten im Spiel fallen).
 */
export const disqualifyMatch = (
  matchId: number,
  loserTeam: 1 | 2,
  sets: [number, number][],
): Promise<void> => invoke("disqualify_match", { matchId, loserTeam, sets });

/** Verwirft einen Walkover-Vorschlag, ohne ihn umzusetzen. */
export const dismissWalkover = (proposalId: string): Promise<void> =>
  invoke("dismiss_walkover", { proposalId });

/** Ruf-bare Spiele + Hallen des Turniers für den „In Vorbereitung"-Tab. */
export const preparationCandidates = (): Promise<PreparationView> =>
  invoke("preparation_candidates");

/** Abgeschlossene Spiele (mit Sieger) für die Spielübersicht-Tabelle. */
export const finishedMatches = (): Promise<FinishedMatchRow[]> =>
  invoke("finished_matches");

/** Punktverlauf eines Matches (null = kein Verlauf aufgezeichnet). */
/** Schiedsrichterzettel als fertiges HTML (Spec schiedsrichterzettel-druck,
 *  ADR 0039). Mehrere Kennungen ergeben einen Stapeldruck. `null` = zu
 *  keinem der Spiele liegt eine Aufzeichnung vor.
 *
 *  `vorab: true` liefert den **Vorabzettel** eines noch ausstehenden
 *  Spiels: Kopf gefüllt, Raster leer, von Hand zu führen (Spec
 *  schiedsrichterzettel-autodruck). Nur dann gibt es auch ohne
 *  Aufzeichnung ein Blatt. */
export const matchScoresheetHtml = (
  matchIds: number[],
  vorab = false,
): Promise<string | null> => invoke("match_scoresheet_html", { matchIds, vorab });

/** Aushang mit den QR-Codes zu Teilnehmerliste und Liveticker als fertiges
 *  A4-HTML (docs/aushang.md). Wirft mit sprechendem Text, wenn die
 *  öffentliche Live-Seite des Turniers fehlt. */
export const aushangHtml = (): Promise<string> => invoke("aushang_html");

/** Die im System eingerichteten Drucker (Spec
 *  schiedsrichterzettel-autodruck, ADR 0042). Der leere Eintrag
 *  „Standarddrucker" steht nicht in der Liste — er ist die Bedeutung des
 *  leeren Namens in der Konfiguration. */
export const printerList = (): Promise<string[]> => invoke("printer_list");

/** Zettel **still** an den eingestellten Drucker geben — ohne Dialog.
 *  Derselbe Weg, den der Autodruck geht. */
export const printScoresheet = (
  matchIds: number[],
  vorab = false,
): Promise<void> => invoke("print_scoresheet", { matchIds, vorab });

/** Offene Warnung des Zettel-Autodrucks (`null` = alles in Ordnung).
 *  Ein Drucker, der schweigt, darf nicht stumm scheitern. */
export const printWarning = (): Promise<string | null> =>
  invoke("print_warning");

/** Warnung wegklicken. */
export const clearPrintWarning = (): Promise<void> =>
  invoke("clear_print_warning");

/** Zustand der automatischen Feldvergabe. `paused` ist nur `true`, wenn
 *  die Automatik auch eingeschaltet ist. */
export interface AutoAssignStatus {
  enabled: boolean;
  paused: boolean;
}

export const autoAssignStatus = (): Promise<AutoAssignStatus> =>
  invoke("auto_assign_status");

/** Automatik pausieren (`true`) oder fortsetzen (`false`) — derselbe
 *  dauerhafte Weg wie im TL-Web (Config + Laufzeit-Zustand). */
export const setAutoAssignPaused = (paused: boolean): Promise<void> =>
  invoke("set_auto_assign_paused", { paused });

export const matchTimeline = (matchId: number): Promise<MatchTimeline | null> =>
  invoke("match_timeline", { matchId });

/** Auslosungen (Disziplin + draw_name) des Turniers — für die Disziplin→Halle-Einstellung. */
export const tournamentDraws = (): Promise<DrawInfo[]> =>
  invoke("tournament_draws");

/** Turnier-Kennzahlen fürs Dashboard (null ohne Snapshot). */
export const tournamentStats = (): Promise<TournamentStats | null> =>
  invoke("tournament_stats");

/** Cloud-Ansage-Slave: Hallen-Matches + neue Freitexte aus dem Master-Relay. */
/** `jobsSince`: Cursor der Ansage-Aufträge (Spec `ansage-ferne-halle`);
 *  `ansage`: spricht dieses Gerät Aufträge (zählt dann am Master als
 *  Ansage-Gerät seiner Halle). */
export const cloudAnnounceState = (
  since: number,
  jobsSince?: number,
  ansage?: boolean,
): Promise<CloudAnnounce> =>
  invoke("cloud_announce_state", { since, jobsSince, ansage });

/** Master: ferne Hallen (Cloud-Slaves) samt Online-Status. */
export const cloudSlaves = (): Promise<SlaveInfo[]> => invoke("cloud_slaves");

/** Master: kurzlebigen 8-stelligen Telefon-Kopplungscode erzeugen (ADR 0004).
 *  Braucht laufenden Cloud-Modus; 1 Stunde gültig. */
export const pairingCode = (): Promise<PairingCode> => invoke("pairing_code");

/** Slave: Telefon-Code gegen den vollen Master-Kopplungs-Code einlösen. */
export const resolvePairingCode = (code: string): Promise<string> =>
  invoke("resolve_pairing_code", { code });

/** Slave: Relay-Basis + Felder der eigenen Halle für den Geräte-Anschluss
 *  (Tablet-QR + Monitor-Link je Feld). Leer, wenn kein Cloud-Slave. */
export const slaveDevices = (): Promise<SlaveDeviceInfo> =>
  invoke("slave_devices");

/** Slave: Monitore, die sich über die Cloud melden (ADR 0112). */
export const slaveMonitore = (): Promise<MonitorDeviceInfo[]> =>
  invoke("slave_monitore");

/** Slave: Monitor zuweisen oder fernbedienen. Der Turnier-PC prüft und
 *  schreibt; lehnt er ab, kommt seine Begründung als Fehler zurück. */
export const slaveMonitorAuftrag = (
  deviceId: string,
  auftrag: MonitorAuftrag,
): Promise<void> => invoke("slave_monitor_auftrag", { deviceId, auftrag });

/** Geteiltes Aussprache-Wörterbuch von badhub laden (offline: aus Cache). */
export const fetchPronunciations = (): Promise<NameOverride[]> =>
  invoke("fetch_pronunciations");

/** Eigene Aussprache-Korrekturen mit der Community-DB teilen (opt-in). */
export const sharePronunciations = (entries: NameOverride[]): Promise<number> =>
  invoke("share_pronunciations", { entries });

/** Check-In-Stand aus badhub holen (Hallen-Check-In, Schnitt C).
 *
 *  Wirft **nie**: fehlendes Internet und ein badhub ohne den Check-In-Kanal
 *  kommen als `availability` zurück, damit die Seite einen Hinweis zeigen kann
 *  statt einer Fehlermeldung (AK-C3, C4). */
export const checkinState = (): Promise<CheckinView> => invoke("checkin_state");

/** Einen Spieler von Hand setzen (`check_in`), zurücksetzen (`reset`, sperrt
 *  den Selbst-Check-In) oder entsperren (`unlock`). */
export const checkinSetPlayer = (
  eventId: number,
  playerId: number,
  action: "check_in" | "reset" | "unlock",
): Promise<void> =>
  invoke("checkin_set_player", { eventId, playerId, action });

/** Anfangszeit und Anmeldeschluss einer Klasse ändern. `null` löscht den Wert.
 *  Der Wert landet sofort in badhub — bts-light hält keine eigene Kopie. */
export const checkinSetTimes = (
  eventId: number,
  startsAt: string | null,
  closesAt: string | null,
): Promise<void> => invoke("checkin_set_times", { eventId, startsAt, closesAt });

/** Ansagetext für eine Klasse bauen: `deadline` („Noch N Minuten bis
 *  Anmeldeschluss …") oder `missing` (die Fehlenden). `null` heißt: es gibt
 *  nichts anzusagen. Der Stand wird dafür frisch geholt. */
export const checkinAnnouncement = (
  eventId: number,
  kind: "deadline" | "missing",
): Promise<string | null> =>
  invoke("checkin_announcement", { eventId, kind });

/** Master: eine Freitext-Ansage ablegen (Halle leer = alle). Liefert die ID. */
export const publishFreetext = (hall: string, text: string): Promise<number> =>
  invoke("publish_freetext", { hall, text });

/** Neue Freitext-Ansagen (id > since) für die eigene Halle (Master: lokal,
 *  Slave: vom Master geholt). */
export const pendingFreetext = (since: number): Promise<FreetextItem[]> =>
  invoke("pending_freetext", { since });

/** Vertoner der Ansage-Seiten: beansprucht neue TL-Aufträge und Freitexte,
 *  deren Halle gerade eine Seite hört (jede Quelle genau einmal). */
export const ansageOffeneQuellen = (): Promise<AnsageQuellen> =>
  invoke("ansage_offene_quellen");

/** Eine fertige Ansage für die Ansage-Seiten vertonen und ablegen. `null`,
 *  wenn nichts abgelegt wurde (Schalter aus, niemand hört zu). */
export const ansageVertonen = (auftrag: AnsageAuftrag): Promise<number | null> =>
  invoke("ansage_vertonen", { auftrag });

/** Wo gerade Ansage-Seiten zuhören — und wo zugleich ein PC spricht. */
export const ansageHoerer = (): Promise<AnsageHoerer> => invoke("ansage_hoerer");

/** Links (und QR) der Ansage-Seite je Halle. */
export const ansageLink = (): Promise<AnsageLink[]> => invoke("ansage_link");

/** Adressen der Meetingpoint-Seite je Halle (leer, solange er aus ist). */
export const meetingpointLinks = (): Promise<MeetingpointLink[]> =>
  invoke("meetingpoint_links");

/** Neue Ansage-Aufträge der Turnierleitung (id > since) für die eigene Halle.
 *  Die Seite selbst spricht nie — sie beauftragt, gesprochen wird hier. */
export const pendingAnnounceJobs = (since: number): Promise<AnnounceJob[]> =>
  invoke("pending_announce_jobs", { since });

/** Meldet dem Turnier-PC, welche Aufruf-Stufe gerade angesagt wurde — damit
 *  Desktop und Turnierleitungs-Seite dieselbe Zahl führen. Gemeldet wird die
 *  **gesprochene** Stufe, nicht „noch einmal": Die Oberfläche weiß genau, was
 *  sie gesagt hat. */
export const noteCourtCall = (
  courtId: number,
  matchId: number,
  stage: number,
): Promise<number> => invoke("note_court_call", { courtId, matchId, stage });

/** Zustand der Turnierleitungs-Oberfläche samt gekoppelter Geräte. */
export const tlWebInfo = (): Promise<TlWebInfo> => invoke("tl_web_info");

/** Koppelt ein Gerät und liefert die Zugänge **plus die neue
 *  Konfiguration**. Letztere muss die App übernehmen: Bliebe ihre Kopie
 *  veraltet, schickte der nächste Speichervorgang aus den Einstellungen den
 *  alten `tl_web`-Stand zurück — und löschte alle Kopplungen.
 *
 *  Kennung und Zugang erzeugt die Oberfläche selbst — derselbe Weg wie bei
 *  der `install_id`. */
export const tlDeviceAdd = (
  label: string,
  hall: string,
): Promise<[TlPairing, AppConfig]> =>
  invoke("tl_device_add", {
    id: `tl-${crypto.randomUUID().slice(0, 8)}`,
    token: crypto.randomUUID(),
    label,
    hall,
  });

/** Entzieht einem Gerät den Zugang; liefert die neue Konfiguration. */
export const tlDeviceRemove = (id: string): Promise<AppConfig> =>
  invoke("tl_device_remove", { id });

/** Schaltet die Oberfläche an oder ab (Geräte bleiben); liefert die neue
 *  Konfiguration. */
export const tlWebSetEnabled = (enabled: boolean): Promise<AppConfig> =>
  invoke("tl_web_set_enabled", { enabled });

/** Öffnet die Turnierleitungs-Oberfläche im Browser dieses PCs — ohne
 *  Koppeln. Legt beim ersten Mal den Zugang „Dieser PC" an; nur dann kommt
 *  die neue Konfiguration zurück (sonst `null`). Die Adresse selbst bleibt
 *  im Kern: Der Zugang darin gehört nicht in die Oberfläche. */
export const tlWebOpenLocal = (): Promise<AppConfig | null> =>
  invoke("tl_web_open_local");

/** Legt die Raster-Anordnung einer Halle fest (oder ersetzt sie); liefert
 *  die neue Konfiguration. */
export const setHallLayout = (layout: HallLayoutConfig): Promise<AppConfig> =>
  invoke("set_hall_layout", { layout });

/** Entfernt die Anordnung einer Halle — zurück zur Fließ-Darstellung;
 *  liefert die neue Konfiguration. */
export const removeHallLayout = (hall: string): Promise<AppConfig> =>
  invoke("remove_hall_layout", { hall });

/** Übersteuert die Farbe einer Halle (Palettenton, Spec hallen-farben);
 *  liefert die neue Konfiguration. */
export const setHallColor = (
  hall: string,
  color: string,
): Promise<AppConfig> => invoke("set_hall_color", { hall, color });

/** Entfernt die Farb-Übersteuerung einer Halle — zurück zur Auto-Palette;
 *  liefert die neue Konfiguration. */
export const removeHallColor = (hall: string): Promise<AppConfig> =>
  invoke("remove_hall_color", { hall });

/** Palette + effektive Farbe je Halle für den Picker der Felderübersicht. */
export const hallColorsView = (): Promise<HallColorsView> =>
  invoke("hall_colors_view");

/** Ruft die ausgewählten Spiele „in Vorbereitung" (optional je Halle). */
export const callPreparation = (
  matchIds: number[],
  locationId: number | null,
): Promise<void> => invoke("call_preparation", { matchIds, locationId });

/** Meetingpoint: einen Platz einer gerufenen Partie von Hand ein- oder
 *  auschecken (Korrektur am Turnier-PC). */
export const meetingpointSet = (
  matchId: number,
  platz: MpPlatz,
  present: boolean,
): Promise<void> => invoke("meetingpoint_set", { matchId, platz, present });

/** Nimmt den „in Vorbereitung"-Aufruf eines Spiels zurück. */
export const retractPreparation = (matchId: number): Promise<void> =>
  invoke("retract_preparation", { matchId });

/** Zähltafelbediener-Warteschlange (FIFO) — Verlierer regulär beendeter Spiele
 *  (ADR 0007). */
export const scorekeeperQueue = (): Promise<ScorekeeperEntry[]> =>
  invoke("scorekeeper_queue");

/** Einen Wartenden aus der Zähltafelbediener-Schlange entfernen. */
export const removeScorekeeper = (key: string): Promise<void> =>
  invoke("remove_scorekeeper", { key });

/** Einen Wartenden an den Anfang der Schlange ziehen (als Nächsten dran). */
export const advanceScorekeeper = (key: string): Promise<void> =>
  invoke("advance_scorekeeper", { key });

/** Manuell einen Zähltafelbediener hinzufügen. */
export const addScorekeeper = (names: string[]): Promise<void> =>
  invoke("add_scorekeeper", { names });

/** Podien aller ausgespielten Disziplinen + aktuell gewählte Disziplin. */
export const winnersOverview = (): Promise<WinnersView> =>
  invoke("winners_overview");

/** Wählt die auf dem Sieger-Monitor gezeigte Disziplin (null = nichts). */
export const setWinnersSelection = (drawId: number | null): Promise<void> =>
  invoke("set_winners_selection", { drawId });

/** Übernimmt ein gewähltes Werbebild in das Court-Monitor-Verzeichnis. */
export const addCourtAd = (path: string): Promise<string> =>
  invoke("add_court_ad", { path });

/** Entfernt ein Werbebild aus dem Court-Monitor-Verzeichnis. */
export const removeCourtAd = (file: string): Promise<void> =>
  invoke("remove_court_ad", { file });

/** Listet die hinterlegten Court-Monitor-Werbebilder samt optionalem
 *  Anzeige-Label. Ein leeres Label bedeutet "noch kein Name vergeben". */
export const listCourtAds = (): Promise<CourtAd[]> => invoke("list_court_ads");

/** Setzt (oder löscht bei leerem Label) den Anzeigenamen eines Werbebilds. */
export const setCourtAdLabel = (file: string, label: string): Promise<void> =>
  invoke("set_court_ad_label", { file, label });

/** Markiert ein Werbebild als „auch klein in der Leiste zeigen" (oder entfernt
 *  die Markierung). Die Leiste zeigt genau die markierten Bilder. */
export const setCourtAdBar = (file: string, inBar: boolean): Promise<void> =>
  invoke("set_court_ad_bar", { file, inBar });

/** Gibt ein Werbebild für die Stream-Werbung (OBS-Ebene `/stream/werbung`)
 *  frei oder nimmt es heraus. Kein badhub-Push (Spec stream-werbung). */
export const setCourtAdStream = (file: string, inStream: boolean): Promise<void> =>
  invoke("set_court_ad_stream", { file, inStream });

/** Setzt den Anzeige-Stil eines Werbebilds für das Leerlauf-Vollbild:
 *  Hintergrundfarbe (`#rrggbb`) und ob die Feldbezeichnung mit erscheint.
 *  Löst — anders als `setCourtAdBar` — keinen badhub-Push aus. */
export const setCourtAdStyle = (
  file: string,
  bg: string,
  showCourt: boolean,
): Promise<void> => invoke("set_court_ad_style", { file, bg, showCourt });

/** Liest eine gewählte Logo-Datei und liefert sie Base64-kodiert + MIME zurück
 *  (zum Ablegen in config.tournament_logo). */
export const readTournamentLogo = (
  path: string,
): Promise<{ data: string; mime: string }> =>
  invoke("read_tournament_logo", { path });

/** Liefert die Court-Monitor-Geräte für die Verwaltungsseite. */
export const monitorDevices = (): Promise<MonitorDeviceInfo[]> =>
  invoke("monitor_devices");

/** Weist ein Monitor-Gerät einem Target zu — entweder einem Feld oder
 *  einer Hallen-weiten Info-Anzeige. `null` = Zuweisung aufheben.
 *
 *  `comboVertical` setzt zugleich die Kombi-Ausrichtung des Geräts
 *  (`true` = Felder nebeneinander). Weggelassen heißt **unverändert** — nur
 *  so überlebt sie ein erneutes Auswählen derselben Kombi-Option und einen
 *  zwischenzeitlichen Wechsel auf ein Einzelfeld (ADR 0049). */
export const assignMonitor = (
  deviceId: string,
  target: MonitorTarget | null,
  comboVertical?: boolean,
): Promise<void> =>
  invoke("assign_monitor", { deviceId, target, comboVertical: comboVertical ?? null });

/** Kombi-Ausrichtung je Gerät plus die zuletzt gewählte als Vorbelegung. */
export const monitorComboDirs = (): Promise<ComboDirView> =>
  invoke("monitor_combo_dirs");

/** Legt für ein Monitor-Gerät explizit eine Halle fest (Hallenname) oder hebt
 *  sie auf (`null`). Für Geräte ohne Feld (Info/Werbung/Kombi/unzugewiesen). */
export const setMonitorHall = (
  deviceId: string,
  hall: string | null,
): Promise<void> => invoke("set_monitor_hall", { deviceId, hall });

/** Schickt einem Monitor-Gerät einen Fernbefehl. */
export const monitorCommand = (
  deviceId: string,
  kind: "reload" | "identify",
): Promise<void> => invoke("monitor_command", { deviceId, kind });

/** Fernseher an einem Pi-Monitor, wie der Pi ihn über HDMI-CEC meldet. */
export interface TvSicht {
  zustand: "an" | "standby" | "unbekannt";
  /** Zuletzt gegebener Schaltbefehl (verfällt beim Neustart des Pi). */
  soll: "an" | "aus" | null;
}

/** Fernseher aller Pi-Monitore, die sich gerade melden (Geräte-ID → Sicht).
 *  Leer bei älteren SD-Karten und bei Monitoren über die Cloud. */
export const monitorTvStatus = (): Promise<Record<string, TvSicht>> =>
  invoke("monitor_tv_status");

/** Schaltet die Fernseher der genannten Monitore an oder aus. Liefert, wie
 *  viele Geräte den Befehl bekommen haben. */
export const monitorTvSet = (
  deviceIds: string[],
  on: boolean,
): Promise<number> => invoke("monitor_tv_set", { deviceIds, on });

/** Entfernt ein offline Monitor-Gerät aus der Liste (Online wird vom
 *  Backend abgelehnt). */
export const forgetMonitorDevice = (deviceId: string): Promise<void> =>
  invoke("forget_monitor_device", { deviceId });

// ───────────── Schiedsrichter (Spec schiedsrichter-management) ─────────────

/** Die Schiedsrichterliste des Turniers in Rotationsreihenfolge, angereichert
 *  um Pausen, Stammverein, aktuellen Dienst und Einsatz-Zähler. */
export const officialsRoster = (): Promise<OfficialView[]> =>
  invoke("officials_roster");

/** Weist einem Spiel einen Schiedsrichter (`"sr"`) oder Aufschlagrichter
 *  (`"ar"`) zu. Liefert die Konflikt-Kategorie, falls einer besteht — die
 *  Zuweisung wird trotzdem ausgeführt (die Turnierleitung entscheidet). */
export const officialAssign = (
  matchId: number,
  role: "sr" | "ar",
  officialId: number,
): Promise<string | null> =>
  invoke("official_assign", { matchId, role, officialId });

/** Löst die Zuweisung eines Spiels. */
export const officialClear = (
  matchId: number,
  role: "sr" | "ar",
): Promise<void> => invoke("official_clear", { matchId, role });

/** Pausiert einen Schiedsrichter oder aktiviert ihn wieder. */
export const officialPause = (
  officialId: number,
  paused: boolean,
): Promise<void> => invoke("official_pause", { officialId, paused });

/** Zieht einen Schiedsrichter in der Reihenfolge vor einen anderen
 *  (`beforeOfficialId = null` ⇒ ans Ende). */
export const officialReorder = (
  officialId: number,
  beforeOfficialId: number | null,
  /** „ar" = AR-Liste in Modus A (ADR 0079); sonst die Hauptliste. */
  list?: "ar",
): Promise<void> =>
  invoke("official_reorder", { officialId, beforeOfficialId, list: list ?? null });

/** Pflegt den Stammverein (BTP liefert am Official keinen). */
export const officialSetClub = (
  officialId: number,
  club: string,
): Promise<void> => invoke("official_set_club", { officialId, club });

/** Rolle eines Officials setzen (ADR 0079): „beides", nur SR, nur AR. */
export const officialSetRole = (
  officialId: number,
  role: EinsatzRolle,
): Promise<void> => invoke("official_set_role", { officialId, role });

/** Lädt die Sperrlisten eines Schiedsrichters — gezielt auf Anfrage, damit
 *  diese Personendaten nicht in jeder Listen-Abfrage mitreisen. */
export const officialBlocklists = (
  officialId: number,
): Promise<BlocklistView> => invoke("official_blocklists", { officialId });

/** Setzt die Sperrlisten eines Schiedsrichters (ersetzt beide Listen). */
export const officialSetBlocklists = (
  officialId: number,
  clubs: string[],
  players: number[],
): Promise<void> =>
  invoke("official_set_blocklists", { officialId, clubs, players });

/** Die Einsätze eines Schiedsrichters im Detail (Spiel, Rolle, Feld, Ende). */
export const officialAppearances = (
  officialId: number,
): Promise<AppearanceView[]> => invoke("official_appearances", { officialId });

/** Feldweise Schalter (SR-Rotation, AR-Rotation, Bediener-Vergabe). */
export const officialsCourtSwitches = (): Promise<CourtSwitchesView[]> =>
  invoke("officials_court_switches");

/** Setzt die feldweisen Schalter eines Felds. */
export const officialsSetCourtSwitches = (
  courtId: number,
  sr: boolean,
  ar: boolean,
  operator: boolean,
): Promise<void> =>
  invoke("officials_set_court_switches", { courtId, sr, ar, operator });

// ── TP-Datei an badhub (Spec tp-datei-upload, L1) ───────────────────────────

/** Urteil über einen im Dialog gewählten Pfad (Rust: badhub::tp_upload::tp_file_check). */
export const tpFileCheck = (path: string): Promise<TpFileInfo> =>
  invoke("tp_file_check", { path });

/** Sucht die in BTP geöffnete Turnierdatei (Rust: tp_finden::suche). `host` und
 *  `slave` sind die Eingaben des Setup-Formulars, nicht der gespeicherte Stand. */
export const tpDateiFinden = (host: string, slave: boolean): Promise<TpSuche> =>
  invoke("tp_datei_finden", { host, slave });

/** Offene Rückfrage der TP-Datei-Automatik und Schreibzähler der Config. */
export const tpFindenStatus = (): Promise<TpFindenStatus> => invoke("tp_finden_status");

/** Ein Durchgang der Automatik sofort (beim App-Start, nach dem Laden der Config). */
export const tpFindenPruefen = (): Promise<TpFindenStatus> => invoke("tp_finden_pruefen");

/** Antwort auf die Rückfrage. `neustart` = Übertragung stoppen und starten. */
export const tpFindenAntwort = (ja: boolean): Promise<TpFindenAntwort> =>
  invoke("tp_finden_antwort", { ja });

/** Hinweis „TP-Datei gewechselt" ausblenden. */
export const tpFindenHinweisWeg = (): Promise<void> => invoke("tp_finden_hinweis_weg");

/** Knopf „TP-Datei an badhub senden": prüft die Vorbedingungen synchron (Fehler
 *  = Text), startet sonst den Upload im Rust-Kern und liefert sofort „läuft". */
export const tpUploadNow = (): Promise<TpUploadStatus> => invoke("tp_upload_now");

/** Aktueller Stand des Uploads; das Dashboard pollt alle 5 s, solange `laeuft`. */
export const tpUploadStatus = (): Promise<TpUploadStatus> =>
  invoke("tp_upload_status");
