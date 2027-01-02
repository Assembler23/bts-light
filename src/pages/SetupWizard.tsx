import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Cloud,
  Database,
  Image,
  Info,
  LayoutTemplate,
  Megaphone,
  KeyRound,
  type LucideIcon,
  Server,
  Stethoscope,
  Target,
  Trash2,
  Users,
  Wifi,
  X,
} from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  badhubKoppeln,
  punktspielKoppeln,
  badhubSlaveSchluesselSetzen,
  readTournamentLogo,
  configTeileSetzen,
  startSync,
  stopSync,
  pairingCode,
  resolvePairingCode,
  testBtp,
  tpDateiFinden,
  tpFileCheck,
  getStatus,
  vorlageAnwenden,
  vorlageVorschau,
} from "../api";
import { tpInfoText, tpSucheText, tpWahl } from "../io/tpWahl.mjs";
import { CopyBadgeButton } from "../components/CopyBadgeButton";
import { VerbandWahl } from "../components/VerbandWahl";
import { EinstellungsSuche, Wegweiser } from "../components/EinstellungsSuche";
import { VORLAGEN, VorlagenWahl, VorschauTabelle } from "../components/VorlagenWahl";
import {
  istVorlage,
  naechster,
  quelleFuerArt,
  quellenFuer,
  schritte,
  startSchritt,
  verbindungsVorschlag,
  voriger,
  type AssistentArt,
  type AssistentSchritt,
} from "../io/assistentSchritte.mjs";
import type { NavView } from "../components/SideNav";
import {
  badhubUrlFuer,
  badhubZielFuer,
  istTestsystem,
  istUmschaltbar,
} from "../io/badhubZiel.mjs";
import { findPreset, findPresetFor } from "../presets";
import {
  extractTournamentGuid,
  isTournamentGuid,
  shortTournamentGuid,
  wirksameTurnierGuid,
} from "../tournamentGuid";
import type {
  GlobalTeil,
  AppConfig,
  BadhubKopplung,
  PunktspielConfig,
  PunktspielKopplung,
  BadhubTurnierConfig,
  QuelleArt,
  ConnectionMode,
  TpFileInfo,
  VorlagenVorschau,
} from "../types";

interface Props {
  initialConfig: AppConfig;
  onDone: (config: AppConfig) => void;
  /** "wizard" = Erst-Einrichtung (Vollbild, „Speichern & starten").
   *  "settings" = jederzeit erreichbare Einstellungen-Seite. */
  mode?: "wizard" | "settings";
  /** Reiterwechsel für Suche und Wegweiser (nur in den Einstellungen). */
  onNavigate?: (view: NavView, abschnitt?: string) => void;
  /** Meldet eine von der Vorlage geänderte Config (nur in den Einstellungen). */
  onConfigSaved?: (config: AppConfig) => void;
  /** Einstellungen: öffnet den Einrichtungsassistenten erneut. */
  onAssistent?: () => void;
  /** Assistent, erneut aufgerufen: zurück ohne Speichern. */
  onAbbrechen?: () => void;
}

type TestState =
  | { kind: "idle" }
  | { kind: "testing" }
  | { kind: "ok"; tournament: string }
  | { kind: "error"; message: string };

const MANUAL = "manual";

/** Die Gruppen der Einstellungsseite — seit Spec einstellungen-entschlacken
 *  nur noch, was das ganze Programm betrifft. Alles zu einer Funktion steht
 *  im Reiter der Funktion; die Suche oben findet es. */
const EINSTELLUNGS_GRUPPEN: {
  id: string;
  titel: string;
  beschreibung: string;
}[] = [
  { id: "grundlagen", titel: "Turnier & Verbindung", beschreibung: "Rolle dieses PCs, Liveticker, Turnierquelle, BTP und wie die Tablets den Turnier-PC erreichen." },
  { id: "diagnose", titel: "Diagnose", beschreibung: "Fehlerberichte an badhub." },
];

/** Eine Gruppe der Einstellungsseite: Überschrift, ein Satz, worum es geht,
 *  und darunter ihre Abschnitte, durch Linien getrennt. */
function Gruppe({ id, children }: { id: string; children: ReactNode }) {
  const g = EINSTELLUNGS_GRUPPEN.find((x) => x.id === id);
  return (
    <div
      id={`gruppe-${id}`}
      className="flex scroll-mt-24 flex-col gap-5 rounded-2xl border border-slate-200 bg-white p-4
                 [&>*+*]:border-t [&>*+*]:border-slate-100 [&>*+*]:pt-5"
    >
      <div>
        <h2 className="text-base font-semibold text-slate-800">{g?.titel ?? id}</h2>
        {g?.beschreibung && <p className="text-xs text-slate-500">{g.beschreibung}</p>}
      </div>
      {children}
    </div>
  );
}

/** Abschnitts-Überschrift mit Icon. */
function SectionHeader({
  icon: Icon,
  children,
}: {
  icon: LucideIcon;
  children: ReactNode;
}) {
  return (
    <h3 className="flex items-center gap-2 text-sm font-semibold text-slate-700">
      <Icon size={16} className="text-slate-400" />
      {children}
    </h3>
  );
}

/** Eine Auswahlkachel mit Icon, Titel, Beschreibung und Aktiv-Markierung. */
function ChoiceCard(props: {
  icon: LucideIcon;
  title: string;
  description: string;
  active: boolean;
  onClick: () => void;
}) {
  const Icon = props.icon;
  return (
    <button
      onClick={props.onClick}
      className={`flex w-full items-start gap-3 rounded-xl border px-4 py-3 text-left
                  transition-colors ${
                    props.active
                      ? "border-slate-800 bg-white shadow-sm"
                      : "border-slate-300 bg-white hover:border-slate-400"
                  }`}
    >
      <span
        className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center
                    rounded-lg ${
                      props.active
                        ? "bg-slate-800 text-white"
                        : "bg-slate-100 text-slate-500"
                    }`}
      >
        <Icon size={16} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">{props.title}</span>
        <span className="block text-xs text-slate-500">
          {props.description}
        </span>
      </span>
      {props.active && (
        <Check size={16} className="mt-1 shrink-0 text-slate-800" />
      )}
    </button>
  );
}

/**
 * Eine unabhängig an-/abschaltbare Kachel (Icon, Titel, Beschreibung) –
 * für Verbindungswege, die sich kombinieren lassen. Anders als
 * `ChoiceCard` ist sie ein echter Schalter (eine Checkbox), nicht Teil
 * einer Einfachauswahl.
 */
function ToggleCard(props: {
  icon: LucideIcon;
  title: string;
  description: string;
  active: boolean;
  onToggle: () => void;
}) {
  const Icon = props.icon;
  return (
    <button
      onClick={props.onToggle}
      role="switch"
      aria-checked={props.active}
      className={`flex items-start gap-3 rounded-xl border px-4 py-3 text-left
                  transition-colors ${
                    props.active
                      ? "border-slate-800 bg-white shadow-sm"
                      : "border-slate-300 bg-white hover:border-slate-400"
                  }`}
    >
      <span
        className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center
                    rounded-lg ${
                      props.active
                        ? "bg-slate-800 text-white"
                        : "bg-slate-100 text-slate-500"
                    }`}
      >
        <Icon size={16} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">{props.title}</span>
        <span className="block text-xs text-slate-500">
          {props.description}
        </span>
      </span>
      <span
        className={`mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center
                    rounded border ${
                      props.active
                        ? "border-slate-800 bg-slate-800 text-white"
                        : "border-slate-300 bg-white"
                    }`}
      >
        {props.active && <Check size={14} />}
      </span>
    </button>
  );
}

/** Ein beschriftetes Eingabefeld. */
function Field(props: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  type?: string;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-sm font-medium text-slate-600">
        {props.label}
      </span>
      <input
        type={props.type ?? "text"}
        value={props.value}
        placeholder={props.placeholder}
        onChange={(e) => props.onChange(e.currentTarget.value)}
        className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm
                   focus:border-slate-500 focus:outline-none"
      />
    </label>
  );
}

export function SetupWizard({
  initialConfig,
  onDone,
  mode = "wizard",
  onNavigate,
  onConfigSaved,
  onAssistent,
  onAbbrechen,
}: Props) {
  const isSettings = mode === "settings";
  // ── Einrichtungsassistent (Spec einstellungen-entschlacken) ─────────
  // Im Modus „wizard“ führt die Seite in Schritten; jeder Schritt zeigt nur
  // seine Abschnitte. Frisch installiert ist „Zähl-Tablets“ vorgewählt, beim
  // erneuten Aufruf „Ohne Vorlage“ (nichts wird umgeschaltet).
  const [art, setArt] = useState<AssistentArt>(() =>
    initialConfig.slave_mode
      ? "ansage_pc"
      : initialConfig.badhub.password
        ? "ohne"
        : initialConfig.quelle === "punktspiel"
          ? "punktspiel"
          : "zaehl_tablets",
  );
  const [schritt, setSchritt] = useState<AssistentSchritt>(() =>
    startSchritt({
      hatPasswort: Boolean(initialConfig.badhub.password),
      guidFehlt: wirksameTurnierGuid(initialConfig) === "",
      slave: Boolean(initialConfig.slave_mode),
    }),
  );
  const folge = schritte(art);
  /** Zeigt ein Abschnitt im aktuellen Schritt? In den Einstellungen immer. */
  const zeig = (...s: AssistentSchritt[]) => isSettings || s.includes(schritt);
  /** Vorschau der gewählten Vorlage für die Zusammenfassung. */
  const [assistVorschau, setAssistVorschau] = useState<VorlagenVorschau | null>(null);
  const [assistFehler, setAssistFehler] = useState("");
  const [uebertragungLaeuft, setUebertragungLaeuft] = useState(false);
  // Vorauswahl des Verbands aus der gespeicherten Config ableiten – damit die
  // Einstellungen-Seite das tatsächlich aktive Ziel zeigt (nicht stur BVBB).
  // Systemunabhängig: ein Testturnier behält seine Verbandszuordnung.
  const initialPreset = findPresetFor(initialConfig.badhub);
  const [presetId, setPresetId] = useState(
    initialPreset?.id ?? (initialConfig.badhub.password ? MANUAL : "bvbb"),
  );
  // Produktiv- oder Testsystem? Kein eigenes Config-Feld, sondern aus der
  // gespeicherten Push-URL abgeleitet – zwei Wahrheiten (Flag + URL) driften
  // auseinander, und die stille Variante schriebe Testdaten in den echten
  // Liveticker.
  const [testSystem, setTestSystem] = useState(
    istTestsystem(initialConfig.badhub.url),
  );
  // Turnierquelle (Paket L2): BTP vorausgewählt, wie jede Konfiguration
  // ohne Quellenangabe.
  const [quelle, setQuelle] = useState<QuelleArt>(initialConfig.quelle ?? "btp");
  // LAN-Ansage-Slave eines badhub-Turniers: Schlüssel vom Turnier-PC (Paket L3).
  const [slaveSchluessel, setSlaveSchluessel] = useState("");
  // Notfall-Sicherung eines badhub-Turniers (Paket S2): Vorgabe aus.
  const [notfallOrdner, setNotfallOrdner] = useState(initialConfig.badhub_notfall_ordner ?? "");
  const [slaveSchluesselMeldung, setSlaveSchluesselMeldung] = useState<string | null>(null);
  const [kopplungsCode, setKopplungsCode] = useState("");
  const [geraetName, setGeraetName] = useState(
    initialConfig.badhub_turnier?.geraet_name || "Turnier-PC",
  );
  const [badhubTurnier, setBadhubTurnier] = useState<BadhubTurnierConfig | null>(
    initialConfig.badhub_turnier?.uuid ? initialConfig.badhub_turnier : null,
  );
  const [kopplung, setKopplung] = useState<
    | { kind: "idle" }
    | { kind: "laeuft" }
    | { kind: "ok"; info: BadhubKopplung }
    | { kind: "fehler"; text: string }
  >({ kind: "idle" });
  // Punktspiel aus badhub (Live-Scoring für Punktspiele): eigene Kopplung.
  const [punktspiel, setPunktspiel] = useState<PunktspielConfig | null>(
    initialConfig.punktspiel?.uuid ? initialConfig.punktspiel : null,
  );
  const [punktspielKopplung, setPunktspielKopplung] = useState<
    | { kind: "idle" }
    | { kind: "laeuft" }
    | { kind: "ok"; info: PunktspielKopplung }
    | { kind: "fehler"; text: string }
  >({ kind: "idle" });
  const [host, setHost] = useState(initialConfig.btp.host);
  const [port, setPort] = useState(String(initialConfig.btp.port));
  // „BTP nur lesen“ (Spec btp-nur-lesen): ein anderes Programm führt BTP,
  // bts-light liest nur und schickt den Stand an den Liveticker.
  const [btpNurLesen, setBtpNurLesen] = useState(initialConfig.btp_nur_lesen ?? false);
  const [btpPassword, setBtpPassword] = useState(
    initialConfig.btp.password ?? "",
  );
  const [badhubUrl, setBadhubUrl] = useState(initialConfig.badhub.url);
  const [badhubPassword, setBadhubPassword] = useState(
    initialConfig.badhub.password,
  );
  const [badhubLiveUrl, setBadhubLiveUrl] = useState(
    initialConfig.badhub.live_url,
  );
  // Turnier-GUID von turnier.de (Pflicht, ADR 0054). Vor diesem Feature lebte
  // sie nur im Check-In-Block; der Rust-Lader hat sie bereits nach oben
  // gespiegelt, hier gilt das Wurzelfeld mit Rückfall auf den alten Platz.
  const [tournamentGuid, setTournamentGuid] = useState(
    initialConfig.tournament_uuid || initialConfig.checkin?.tournament_uuid || "",
  );
  // Logo aus badhub übernommen (badhub ist Master): hier nur ansehen, nicht ändern.
  const logoVonBadhub = initialConfig.tournament_logo?.von_badhub === true;
  // Turnierlogo (badhub-Liveticker). BTP liefert keins → Upload.
  const [logoData, setLogoData] = useState(
    initialConfig.tournament_logo?.data ?? "",
  );
  const [logoMime, setLogoMime] = useState(
    initialConfig.tournament_logo?.mime ?? "",
  );
  const [logoBg, setLogoBg] = useState(
    initialConfig.tournament_logo?.background_color ?? "",
  );
  const [logoError, setLogoError] = useState("");
  const [uploadLogs, setUploadLogs] = useState(initialConfig.upload_logs);
  // LAN und Cloud sind unabhängig schaltbar – aus dem gespeicherten
  // connection_mode abgeleitet ("lan+cloud" → beide an).
  const [lanEnabled, setLanEnabled] = useState(
    initialConfig.connection_mode !== "cloud",
  );
  const [cloudEnabled, setCloudEnabled] = useState(
    initialConfig.connection_mode !== "lan",
  );
  // Ansage-Slave-Modus: nur BTP lesen + eigene Halle ansagen.
  const [slaveMode, setSlaveMode] = useState(initialConfig.slave_mode ?? false);
  // TP-Datei an badhub (Spec tp-datei-upload): Pfad + GUID zum Zeitpunkt der
  // Wahl. Die Bindung entsteht beim Wählen; eine spätere GUID-Änderung lässt
  // den Pfad stehen und zeigt „Datei neu wählen" (nichts wird still gelöscht).
  const [tpPath, setTpPath] = useState(initialConfig.tp_upload.path);
  const [tpGuid, setTpGuid] = useState(initialConfig.tp_upload.tournament_uuid);
  // Stufe 2 (Spec tp-takt-upload): Automatik-Schalter + Takt in Minuten. Der
  // Rust-Kern klemmt unter 5; hier nur `min=5` am Feld, gespeichert wird die Eingabe.
  const [tpAuto, setTpAuto] = useState(initialConfig.tp_upload.auto_enabled ?? false);
  const [tpMinutes, setTpMinutes] = useState(
    String(initialConfig.tp_upload.auto_minutes ?? 15),
  );
  // Ereignis-Auslöser (ADR 0062): Schalter + Drossel (Mindestabstand).
  const [tpEreignis, setTpEreignis] = useState(
    initialConfig.tp_upload.ereignis_enabled ?? true,
  );
  const [tpEreignisMinuten, setTpEreignisMinuten] = useState(
    String(initialConfig.tp_upload.ereignis_minuten ?? 5),
  );
  /** Urteil über die GESPEICHERTE Datei (beim Laden geprüft; nach einer Wahl das der neuen). */
  const [tpInfo, setTpInfo] = useState<TpFileInfo | null>(null);
  /** Fehler der LETZTEN Wahl — bezieht sich auf die abgelehnte Datei, nicht auf den Pfad oben. */
  const [tpError, setTpError] = useState("");
  /** Hinweis der letzten Wahl, z. B. „Turnier-Kennung aus der Datei übernommen“. */
  const [tpHinweis, setTpHinweis] = useState("");
  /** Offene Rückfrage: Die Datei nennt eine andere Kennung als das Feld oben
   *  (oder dort steht etwas, das keine Kennung ist, oder die in BTP gefundene
   *  Datei nennt gar keine). Erst nach der Bestätigung wird die Datei
   *  gespeichert und gegebenenfalls die Kennung oben ersetzt. */
  const [tpFrage, setTpFrage] = useState<{
    path: string;
    name: string;
    info: TpFileInfo;
    /** Kennung aus der Datei; "" = die Datei nennt keine. */
    dateiGuid: string;
    /** Kanonische Kennung aus dem Feld oben; "" = Text ohne Kennung. */
    eingetragen: string;
    quelle: "dialog" | "suche";
  } | null>(null);
  // TP-Datei selbst finden (Spec tp-datei-finden, ADR 0096): Schalter, Stand
  // der Suche und ihre Meldung. Ohne Windows gibt es weder Schalter noch Knopf.
  const [tpFinden, setTpFinden] = useState(
    initialConfig.tp_upload.finden_automatisch ?? true,
  );
  const [tpSucheMoeglich, setTpSucheMoeglich] = useState(() =>
    navigator.userAgent.includes("Windows"),
  );
  const [tpSucht, setTpSucht] = useState(false);
  /** Neutrale Meldung der letzten Suche („BTP läuft nicht …", „In BTP gefunden …"). */
  const [tpSuchInfo, setTpSuchInfo] = useState("");
  useEffect(() => {
    // Nacheinander: erst das Urteil über die gespeicherte Datei, dann die
    // Suche — sonst überschriebe das späte Urteil der alten Datei den Fund.
    void (async () => {
      if (tpPath) {
        try {
          setTpInfo(await tpFileCheck(tpPath));
        } catch {
          // Urteil bleibt leer; der Pfad steht weiter da.
        }
      }
      if (tpFinden && tpSucheMoeglich && !slaveMode) await sucheTpDatei(false);
    })();
    // Nur beim Öffnen des Setups.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // Die Bindung an die GUID entsteht beim Wählen. Die Datei nennt ihre Kennung
  // selbst (`Settings.LinkCode`): Ist oben noch keine eingetragen, wird sie von
  // dort übernommen; steht oben eine andere, wird nachgefragt.
  const tpGuidJetzt = extractTournamentGuid(tournamentGuid);
  /** Feld wirklich leer — nur dann wird die Kennung aus der Datei übernommen.
   *  Steht dort eine halbe Adresse oder ein Tippfehler, wird nichts überschrieben. */
  const tpFeldLeer = tournamentGuid.trim() === "";
  /** Gebundene Kennung kanonisch — eine von Hand editierte config.json darf
   *  keinen falschen „gehört zu einem anderen Turnier“-Hinweis auslösen. */
  const tpGuidKanon = extractTournamentGuid(tpGuid);
  /** Stand des Kennungs-Felds für die asynchronen Wege (Dateidialog, Suche):
   *  Sie entscheiden nach dem `await` — mit dem Feld, wie es DANN ist, nicht
   *  wie beim Start. */
  const tpStand = useRef({ eingetragen: tpGuidJetzt, feldLeer: tpFeldLeer });
  tpStand.current = { eingetragen: tpGuidJetzt, feldLeer: tpFeldLeer };
  // Die Automatik hat außerhalb des Setups geschrieben (Schreibzähler
  // gestiegen, ADR 0098): die TP-Felder und die Kennung dieses offenen
  // Formulars nachziehen — sonst zeigte es den alten Stand, und der Kern
  // verwürfe dessen TP-Teil beim Speichern.
  const tpStandGesehen = useRef(initialConfig.tp_upload.stand ?? 0);
  useEffect(() => {
    const stand = initialConfig.tp_upload.stand ?? 0;
    if (stand === tpStandGesehen.current) return;
    tpStandGesehen.current = stand;
    tpLauf.current++;
    setTpPath(initialConfig.tp_upload.path);
    setTpGuid(initialConfig.tp_upload.tournament_uuid);
    setTpFinden(initialConfig.tp_upload.finden_automatisch ?? true);
    setTournamentGuid(initialConfig.tournament_uuid);
    setTpFrage(null);
    setTpError("");
    setTpHinweis("");
    setTpSuchInfo("");
    setTpInfo(null);
    if (initialConfig.tp_upload.path) {
      tpFileCheck(initialConfig.tp_upload.path).then(setTpInfo).catch(() => {});
    }
    // Nur der Zähler löst aus; die übrigen Werte gehören zu genau diesem Stand.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialConfig.tp_upload.stand]);
  /** Zähler der Wahl-/Suchläufe: Ein später Fund darf eine inzwischen
   *  getroffene Handwahl oder eine neuere Suche nicht überschreiben. */
  const tpLauf = useRef(0);
  /** Antwort „Ja“ auf die Rückfrage: Datei speichern und — wenn die Datei eine
   *  Kennung nennt — die Kennung oben ersetzen. Ausdrücklich, nie still. */
  function uebernehmeKennungAusDatei() {
    if (!tpFrage) return;
    const { path, info, dateiGuid, eingetragen, quelle } = tpFrage;
    setTpFrage(null);
    // Auch die bestätigte Handwahl übersteuert die Automatik (AK7).
    if (quelle === "dialog") setTpFinden(false);
    setTpInfo(info);
    setTpPath(path);
    if (dateiGuid === "") {
      // Datei ohne Kennung: nur den Pfad binden, die Kennung oben bleibt.
      setTpGuid(eingetragen);
      return;
    }
    setTournamentGuid(dateiGuid);
    setTpGuid(dateiGuid);
    setTpHinweis(`Turnier-Kennung aus der Datei übernommen: ${dateiGuid}`);
  }
  /** Antwort „Nein“: nichts übernehmen. Kam die Datei aus der Suche, geht die
   *  Automatik aus — sonst fragte sie beim nächsten Öffnen dasselbe wieder. */
  function lehneFrageAb() {
    if (tpFrage?.quelle === "suche") setTpFinden(false);
    setTpFrage(null);
  }
  /** Gemeinsamer Weg für Dateidialog und Suche: Regel aus `tpWahl`. */
  function uebernehmePfad(
    path: string,
    name: string,
    info: TpFileInfo,
    quelle: "dialog" | "suche",
  ) {
    const wahl = tpWahl({ info, name, ...tpStand.current, quelle });
    if (wahl.art === "fehler") {
      // Nicht speichern: der bisherige Pfad samt Urteil bleibt, die Meldung
      // nennt die abgelehnte Datei. Aus der Suche ist das kein Fehler des
      // Nutzers — neutral melden, sonst stünde es bei jedem Öffnen rot da.
      if (quelle === "suche") setTpSuchInfo(wahl.text);
      else setTpError(wahl.text);
      return;
    }
    if (wahl.art === "frage") {
      setTpFrage({
        path,
        name,
        info,
        dateiGuid: wahl.dateiGuid,
        eingetragen: wahl.eingetragen,
        quelle,
      });
      return;
    }
    if (wahl.kennungNeu !== null) {
      setTournamentGuid(wahl.kennungNeu);
      setTpHinweis(`Turnier-Kennung aus der Datei übernommen: ${wahl.kennungNeu}`);
    }
    setTpInfo(info);
    setTpPath(path);
    setTpGuid(wahl.bindung);
    // Wer von Hand wählt, übersteuert die Automatik — bis er sie wieder einschaltet.
    if (quelle === "dialog") setTpFinden(false);
  }
  async function pickTpDatei() {
    setTpError("");
    setTpHinweis("");
    setTpSuchInfo("");
    setTpFrage(null);
    // Eine noch laufende Suche ist damit überholt; ihr „Suche …" endet hier.
    const lauf = ++tpLauf.current;
    setTpSucht(false);
    try {
      const sel = await open({
        multiple: false,
        // Linux-Dialoge filtern groß/klein getrennt; BTP schreibt `.TP`.
        filters: [{ name: "Turnierdatei (BTP)", extensions: ["tp", "TP"] }],
      });
      if (!sel) return;
      const path = Array.isArray(sel) ? sel[0] : sel;
      const name = path.split(/[\\/]/).pop() || path;
      const info = await tpFileCheck(path);
      if (lauf !== tpLauf.current) return;
      uebernehmePfad(path, name, info, "dialog");
    } catch (e) {
      setTpError(String(e));
    }
  }
  /** Sucht die in BTP geöffnete Datei. `vonHand` = Knopf oder Schalter; beim
   *  Öffnen des Setups bleibt ein technischer Fehler still. */
  async function sucheTpDatei(vonHand: boolean) {
    setTpError("");
    setTpHinweis("");
    setTpSuchInfo("");
    setTpFrage(null);
    setTpSucht(true);
    const lauf = ++tpLauf.current;
    try {
      const suche = await tpDateiFinden(host, slaveMode);
      // Inzwischen von Hand gewählt oder neu gesucht: dieser Fund ist überholt.
      if (lauf !== tpLauf.current) return;
      if (suche.art === "nicht_verfuegbar") {
        setTpSucheMoeglich(false);
        return;
      }
      if (suche.art === "gefunden") {
        setTpSuchInfo(`In BTP gefunden: „${suche.name}“`);
        uebernehmePfad(suche.pfad, suche.name, suche.info, "suche");
        return;
      }
      setTpSuchInfo(tpSucheText(suche) ?? "");
    } catch (e) {
      if (vonHand && lauf === tpLauf.current) setTpError(String(e));
    } finally {
      if (lauf === tpLauf.current) setTpSucht(false);
    }
  }
  const tpGuidPasst = tpGuid !== "" && tpGuidJetzt === tpGuid;
  // Cloud-Ansage-Slave: Kopplungs-Code des Masters (leer = LAN-Slave, liest BTP).
  // Slave-PC trägt die Geräte seiner Halle (ADR 0112); fehlt = Vorgabe an.
  const [slaveMux, setSlaveMux] = useState(initialConfig.slave_mux?.enabled ?? true);
  const [masterNamespace, setMasterNamespace] = useState(
    initialConfig.master_namespace ?? "",
  );
  // Telefon-Kopplungscode (ADR 0004): am Master erzeugter 8-steller bzw.
  // Einlöse-Status am Slave.
  const [phoneCode, setPhoneCode] = useState<{
    code?: string;
    err?: string;
  } | null>(null);
  const [redeem, setRedeem] = useState<{
    kind: "busy" | "ok" | "err";
    msg: string;
  } | null>(null);

  // Slave: 8-stellige Telefon-Codes automatisch gegen den vollen
  // Kopplungs-Code einlösen (ADR 0004). Der lange Code bleibt als
  // Direkteingabe möglich (dann passiert hier nichts). Der Sequenz-Zähler
  // verwirft veraltete Antworten: Tippt jemand schnell einen zweiten Code,
  // darf die langsamere erste Antwort das Ergebnis nicht überschreiben
  // (Review-Befund) — gleiche Idee wie die inflight-Guards in App.tsx.
  const redeemSeq = useRef(0);
  function onMasterCodeInput(value: string) {
    setMasterNamespace(value);
    redeemSeq.current += 1; // jede Eingabe entwertet laufende Auflösungen
    const v = value.trim();
    if (!/^\d{8}$/.test(v)) {
      setRedeem(null);
      return;
    }
    const seq = redeemSeq.current;
    setRedeem({ kind: "busy", msg: "Telefon-Code wird eingelöst …" });
    resolvePairingCode(v)
      .then((ns) => {
        if (seq !== redeemSeq.current) return; // veraltete Antwort
        setMasterNamespace(ns);
        setRedeem({
          kind: "ok",
          msg: "Telefon-Code eingelöst ✓ — Kopplungs-Code übernommen.",
        });
      })
      .catch((e) => {
        if (seq !== redeemSeq.current) return;
        setRedeem({ kind: "err", msg: String(e) });
      });
  }
  const [test, setTest] = useState<TestState>({ kind: "idle" });
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [saved, setSaved] = useState(false);

  const isManual = presetId === MANUAL;

  // Im manuellen Modus ist das URL-Feld die Wahrheit: Wer dort von Hand
  // `test.badhub.de` einträgt, soll den Schalter umspringen sehen – und nicht
  // beim Speichern still auf Produktiv zurückgebogen werden.
  const testAktiv = isManual ? istTestsystem(badhubUrl) : testSystem;
  // Eine eigene badhub-Instanz lässt sich nicht umschalten – dann darf der
  // Schalter auch nicht erscheinen und wirkungslos zurückspringen.
  const umschaltbar = !isManual || istUmschaltbar(badhubUrl);

  /** Ziel wählen. Übernimmt dabei den sichtbaren Testsystem-Zustand – sonst
   *  spränge der Schalter beim Wechsel von „manuell" auf einen Verband
   *  zurück auf Produktiv, obwohl der Nutzer nichts daran angefasst hat. */
  function waehleZiel(id: string) {
    setTestSystem(testAktiv);
    setPresetId(id);
    // Das Testsystem-Passwortfeld gehört zum gewählten Verband: beim
    // Wechsel das Token des NEUEN Verbands vorschlagen. Sonst spräche ein
    // HBV-Testlauf mit dem BVBB-Token, und das einzige Anzeichen wäre
    // „Badhub lehnte die Anmeldung ab" beim ersten Push (Review 25.08.2026).
    const gewaehlt = findPreset(id);
    if (gewaehlt) setBadhubPassword(gewaehlt.badhub.password);
  }

  /** Umschalten zwischen Produktiv- und Testsystem. Biegt die manuell
   *  eingetragenen Adressen gleich mit um, damit Feld und Schalter nie
   *  widersprechen. */
  function toggleTestSystem() {
    if (!umschaltbar) return;
    const next = !testAktiv;
    setTestSystem(next);
    setBadhubUrl((u) => badhubUrlFuer(u, next));
    setBadhubLiveUrl((u) => badhubUrlFuer(u, next));
    // Beim Wechsel auf Test das Verbands-Token vorbelegen – ob das
    // Testsystem dasselbe akzeptiert, zeigt erst der erste Push.
    const preset = findPreset(presetId);
    if (next && preset && !badhubPassword.trim()) {
      setBadhubPassword(preset.badhub.password);
    }
  }

  // Die beiden Modus-Schalter zurück auf einen connection_mode abbilden.
  const connectionMode: ConnectionMode =
    lanEnabled && cloudEnabled ? "lan+cloud" : cloudEnabled ? "cloud" : "lan";

  /** Der globale Teil der Config (ADR 0111): Was die Funktions-Reiter
   *  pflegen (Ansagen, Monitore, Spielbetrieb …), schreibt diese Seite nicht
   *  mehr — der Kern mischt den Teil in den aktuellen Stand. */
  function buildGlobal(): GlobalTeil {
    const preset = findPreset(presetId);
    const badhub =
      isManual || !preset
        ? // Manuell: die eingetragenen Adressen gelten unverändert – der
          // Schalter hat sie beim Umlegen bereits mitgezogen.
          {
            url: badhubUrl.trim(),
            password: badhubPassword.trim(),
            live_url: badhubLiveUrl.trim(),
          }
        : // Preset: die hinterlegten Produktiv-Adressen auf das gewählte
          // System umbiegen. Nur im Testbetrieb darf ein abweichendes Token
          // gesetzt werden – produktiv bleibt es immer das Verbands-Token.
          badhubZielFuer(
            {
              ...preset.badhub,
              password: testSystem
                ? badhubPassword.trim() || preset.badhub.password
                : preset.badhub.password,
            },
            testSystem,
          );
    return {
      quelle,
      badhub_notfall_ordner: notfallOrdner.trim(),
      btp: {
        host: host.trim(),
        port: Number(port) || 9901,
        password: btpPassword.trim() ? btpPassword.trim() : null,
      },
      badhub,
      upload_logs: uploadLogs,
      tournament_uuid: extractTournamentGuid(tournamentGuid),
      connection_mode: connectionMode,
      slave_mode: slaveMode,
      btp_nur_lesen: btpNurLesen,
      // Unverändert durchreichen: die Bindung an die GUID entsteht nur in pickTpDatei.
      tp_upload: {
        path: tpPath,
        tournament_uuid: tpGuid,
        auto_enabled: tpAuto,
        // 1–1440: Rust klemmt unter 5; oberhalb von u16 schlüge sonst das ganze Speichern fehl.
        auto_minutes: Math.min(1440, Math.max(1, Math.round(Number(tpMinutes) || 15))),
        finden_automatisch: tpFinden,
        // Schreibzähler unverändert zurück: Hat die Automatik inzwischen
        // geschrieben, erkennt der Kern das Formular daran als veraltet.
        stand: initialConfig.tp_upload.stand ?? 0,
        ereignis_enabled: tpEreignis,
        ereignis_minuten: Math.min(
          1440,
          Math.max(1, Math.round(Number(tpEreignisMinuten) || 5)),
        ),
      },
      master_namespace: masterNamespace.trim(),
      slave_mux_enabled: slaveMux,
      tournament_logo: {
        data: logoData,
        mime: logoMime,
        background_color: logoBg.trim(),
        // Vom Kern gepflegt (Logo aus badhub); der Kern schützt beides ohnehin beim Speichern
        von_badhub: logoVonBadhub,
        badhub_md5: initialConfig.tournament_logo?.badhub_md5 ?? "",
      },
    };
  }

  /** Lässt den Nutzer ein Turnierlogo wählen und übernimmt es (Base64) sofort. */
  async function pickLogo() {
    setLogoError("");
    try {
      const sel = await open({
        multiple: false,
        filters: [
          {
            name: "Bilder",
            extensions: ["png", "jpg", "jpeg", "webp", "gif", "svg"],
          },
        ],
      });
      if (!sel) return;
      const path = Array.isArray(sel) ? sel[0] : sel;
      const { data, mime } = await readTournamentLogo(path);
      setLogoData(data);
      setLogoMime(mime);
    } catch (e) {
      setLogoError(String(e));
    }
  }

  /** Entfernt das hinterlegte Turnierlogo. */
  function clearLogo() {
    setLogoData("");
    setLogoMime("");
    setLogoError("");
  }

  // Bei Quelle badhub mit gekoppeltem Turnier gilt dessen GUID für Liveticker
  // und Check-In (Rust `AppConfig::tournament_uuid_kanonisch`), nicht das Feld
  // „Turnier bei turnier.de“.
  // Dasselbe gilt für ein gekoppeltes Punktspiel: die Kennung der Begegnung.
  const quelleBadhubGuid =
    quelle === "badhub" && badhubTurnier
      ? (badhubTurnier.guid || badhubTurnier.uuid).toUpperCase()
      : quelle === "punktspiel" && punktspiel
        ? punktspiel.uuid.toUpperCase()
        : null;
  const quelleName = quelle === "punktspiel" ? punktspiel?.name : badhubTurnier?.name;

  const canSave =
    host.trim() !== "" &&
    // Quelle badhub braucht ein gekoppeltes Turnier.
    (quelle !== "badhub" || badhubTurnier !== null) &&
    // Quelle Punktspiel braucht ein gekoppeltes Punktspiel.
    (quelle !== "punktspiel" || punktspiel !== null) &&
    (!isManual || (badhubUrl.trim() !== "" && badhubPassword.trim() !== "")) &&
    // Ohne Turnier-GUID kann badhub das Turnier nicht von einem parallelen
    // desselben Verbands unterscheiden (ADR 0054). Ein Ansage-Slave pusht nie;
    // bei Quelle badhub kommt die GUID aus der Kopplung.
    (slaveMode || quelleBadhubGuid !== null || isTournamentGuid(tournamentGuid)) &&
    // Mindestens ein Tablet-Verbindungsweg muss aktiv sein.
    (lanEnabled || cloudEnabled);

  /** Löst den Kopplungscode aus badhub ein und lädt das Turnierpaket. */
  async function koppeln() {
    setKopplung({ kind: "laeuft" });
    try {
      const info = await badhubKoppeln(kopplungsCode.trim(), geraetName.trim());
      setBadhubTurnier(info.turnier);
      // Frisch gekoppelt: Cloud-Weg als Vorgabe an (siehe Quelle-Auswahl).
      if (!slaveMode) setCloudEnabled(true);
      setKopplungsCode("");
      setKopplung({ kind: "ok", info });
    } catch (e) {
      setKopplung({ kind: "fehler", text: String(e) });
    }
  }

  /** Löst den Kopplungscode eines Punktspiels aus Mein Badhub ein. */
  async function punktspielKoppelnStart() {
    setPunktspielKopplung({ kind: "laeuft" });
    try {
      const info = await punktspielKoppeln(kopplungsCode.trim(), geraetName.trim());
      setPunktspiel(info.punktspiel);
      setKopplungsCode("");
      setPunktspielKopplung({ kind: "ok", info });
    } catch (e) {
      setPunktspielKopplung({ kind: "fehler", text: String(e) });
    }
  }

  async function runTest() {
    setTest({ kind: "testing" });
    try {
      const name = await testBtp(
        host.trim(),
        Number(port) || 9901,
        btpPassword.trim() || null,
      );
      setTest({ kind: "ok", tournament: name });
    } catch (e) {
      setTest({ kind: "error", message: String(e) });
    }
  }

  /** Was „Speichern“ noch sperrt, mit dem Schritt, in dem es steht
   *  (dieselben Bedingungen wie `canSave`). */
  const fehlt: string[] = [
    host.trim() === "" && "BTP-Adresse (Turnierquelle)",
    quelle === "badhub" && badhubTurnier === null && "Kopplung mit dem badhub-Turnier (Turnierquelle)",
    quelle === "punktspiel" && punktspiel === null && "Kopplung mit dem Punktspiel (Turnierquelle)",
    isManual &&
      (badhubUrl.trim() === "" || badhubPassword.trim() === "") &&
      "badhub-Adresse und Passwort (Liveticker)",
    !slaveMode &&
      quelleBadhubGuid === null &&
      !isTournamentGuid(tournamentGuid) &&
      "Turnier-Kennung (Liveticker)",
    !lanEnabled && !cloudEnabled && "ein Verbindungsweg für die Tablets (Tablets)",
  ].filter((x): x is string => Boolean(x));

  /** Im Assistenten nur die Quellen, die zur gewählten Art passen. */
  const quelleErlaubt = (q: QuelleArt) => isSettings || quellenFuer(art).includes(q);

  /** Art im ersten Schritt wählen: legt Rolle und passende Quelle fest. */
  function waehleArt(a: AssistentArt) {
    setArt(a);
    setSlaveMode(a === "ansage_pc");
    if (a !== "ansage_pc") {
      const q = quelleFuerArt(a, quelle);
      if (q !== quelle) {
        setKopplungsCode("");
        setQuelle(q);
      }
    }
  }

  function weiter() {
    const n = naechster(folge, schritt);
    if (!n) return;
    // Beim Verlassen der Quelle den Verbindungsweg vorschlagen (BTP → LAN,
    // badhub → Cloud) — nur wenn die Quelle hier geändert wurde, sonst
    // bliebe z. B. ein bewusstes „nur Cloud“ hinter einer Firmen-Firewall
    // nicht stehen. Ein bestehendes „LAN + Cloud“ bleibt ohnehin.
    if (schritt === "quelle" && quelle !== (initialConfig.quelle ?? "btp")) {
      const v = verbindungsVorschlag(quelle, { lan: lanEnabled, cloud: cloudEnabled });
      setLanEnabled(v.lan);
      setCloudEnabled(v.cloud);
    }
    setSchritt(n);
  }

  function zurueck() {
    const v = voriger(folge, schritt);
    if (v) setSchritt(v);
  }

  // Zusammenfassung: Vorschau der Vorlage mit der geplanten Quelle (noch
  // nicht gespeichert) und ob die Übertragung läuft.
  useEffect(() => {
    if (isSettings || schritt !== "fertig") return;
    setAssistFehler("");
    setAssistVorschau(null);
    void getStatus()
      .then((st) => setUebertragungLaeuft(st.running))
      .catch(() => undefined);
    if (!istVorlage(art)) return;
    vorlageVorschau(art, quelle)
      .then(setAssistVorschau)
      .catch((e) => setAssistFehler(String(e)));
  }, [isSettings, schritt, art, quelle]);

  /** `starten = false` (nur im Assistenten): speichern, ohne die Übertragung
   *  zu starten. Lief sie schon, wird sie neu gestartet, damit die Änderungen
   *  greifen — angehalten wird sie dabei nicht. */
  async function saveAndStart(starten = true) {
    // Scheitert im Assistenten die Vorlage nach dem Global-Teil, soll die
    // Meldung sagen, dass Verbindung und Liveticker schon gespeichert sind.
    let globalGespeichert = false;
    let funktionenGesetzt = false;
    setSaving(true);
    setSaveError("");
    setSaved(false);
    try {
      // Steht im Kopplungs-Feld noch ein uneingelöster 8-stelliger
      // Telefon-Code (Auto-Einlösen fehlgeschlagen/übersprungen), hier
      // letztmalig einlösen — sonst würde ein Code statt des echten
      // Namespace gespeichert und der Slave fände den Master nie.
      let resolvedNamespace = masterNamespace.trim();
      if (slaveMode && /^\d{8}$/.test(resolvedNamespace)) {
        resolvedNamespace = await resolvePairingCode(resolvedNamespace);
        setMasterNamespace(resolvedNamespace);
      }
      let config = await configTeileSetzen([
        { abschnitt: "global", ...buildGlobal(), master_namespace: resolvedNamespace },
      ]);
      globalGespeichert = true;
      // Assistent: erst jetzt, mit gespeicherter Quelle und Rolle, die
      // gewählte Vorlage anwenden — bzw. am Ansage-PC die Ansagen ein.
      if (!isSettings && istVorlage(art)) {
        config = (await vorlageAnwenden(art)).config;
      } else if (!isSettings && art === "ansage_pc") {
        config = await configTeileSetzen([
          { abschnitt: "schalter", funktion: "ansagen", an: true },
        ]);
      }
      funktionenGesetzt = true;
      // Sync sauber neu starten, damit ein geänderter Modus (LAN/Cloud)
      // sicher übernommen wird – ein laufender Sync würde sonst weiterlaufen.
      // Kurze Pause, damit der alte Tablet-Server den Port freigibt, bevor
      // der neue ihn bindet.
      const lief = starten
        ? true
        : (await getStatus().catch(() => ({ running: false }))).running;
      if (lief) {
        await stopSync();
        await new Promise((r) => setTimeout(r, 400));
        await startSync();
      }
      onDone(config);
      // In den Einstellungen bleibt die Seite stehen (Navigation via
      // Seitenleiste) – kurze Bestätigung statt Wechsel ins Dashboard.
      // Die Bestätigung nach 3 s ausblenden, damit ein später dazukommender
      // Helfer keinen veralteten „Gespeichert"-Hinweis fehldeutet.
      if (isSettings) {
        setSaved(true);
        setSaving(false);
        window.setTimeout(() => setSaved(false), 3000);
      }
    } catch (e) {
      setSaveError(
        funktionenGesetzt
          ? `Gespeichert, aber die Übertragung ließ sich nicht (neu) starten: ${String(e)}. Starte sie danach oben in der Kopfzeile mit „Starten“.`
          : globalGespeichert && !isSettings
          ? `Verbindung und Liveticker sind gespeichert, aber die Funktionen konnten nicht gesetzt werden: ${String(e)}. Du kannst sie in den Reitern einschalten oder „Speichern“ erneut drücken.`
          : String(e),
      );
      setSaving(false);
    }
  }

  return (
    <main className="mx-auto flex min-h-full max-w-xl flex-col gap-6 p-6 text-slate-800">
      <header className="flex items-center gap-3">
        <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-slate-800 text-lg">
          🏸
        </div>
        <div>
          <h1 className="text-2xl font-semibold leading-tight">
            {isSettings ? "Einstellungen" : "BTS Light einrichten"}
          </h1>
          <p className="text-sm text-slate-500">
            {isSettings
              ? "Was das ganze Programm betrifft: Liveticker, Turnierquelle, BTP und Tablet-Verbindung."
              : "Verbinde dein Turnier (BTP) mit dem Badhub-Liveticker."}
          </p>
        </div>
      </header>

      {!isSettings && (
        <p className="text-xs font-medium uppercase tracking-wide text-slate-500">
          Schritt {folge.indexOf(schritt) + 1} von {folge.length}
        </p>
      )}

      {!isSettings && schritt === "art" && (
        <section className="flex flex-col gap-2">
          <SectionHeader icon={LayoutTemplate}>Was für ein Turnier?</SectionHeader>
          <p className="text-xs text-slate-500">
            Die Wahl schaltet am Ende die passenden Funktionen ein. Alles bleibt
            danach im Reiter der Funktion frei änderbar.
          </p>
          {VORLAGEN.map((v) => (
            <ChoiceCard
              key={v.id}
              icon={LayoutTemplate}
              title={v.name}
              description={v.text}
              active={art === v.id}
              onClick={() => waehleArt(v.id)}
            />
          ))}
          <ChoiceCard
            icon={Check}
            title="Ohne Vorlage"
            description="Nur Liveticker und Verbindung einrichten; Funktionen schaltest du später selbst ein."
            active={art === "ohne"}
            onClick={() => waehleArt("ohne")}
          />
          <ChoiceCard
            icon={Megaphone}
            title="Zusätzlicher Ansage-PC"
            description="Dieser PC sagt nur an (zweite Halle) und hängt am Turnier-PC."
            active={art === "ansage_pc"}
            onClick={() => waehleArt("ansage_pc")}
          />
          {initialConfig.badhub.password && slaveMode !== Boolean(initialConfig.slave_mode) && (
            <p className="rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900">
              {slaveMode
                ? "Achtung: Dieser PC ist bisher der Turnier-PC. Als Ansage-PC steuert er kein Turnier mehr."
                : "Achtung: Dieser PC ist bisher ein Ansage-PC. Mit einer Vorlage wird er zum Turnier-PC."}
            </p>
          )}
        </section>
      )}

      {!isSettings && schritt === "fertig" && (
        <section className="flex flex-col gap-2">
          <SectionHeader icon={Check}>Zusammenfassung</SectionHeader>
          {istVorlage(art) ? (
            <>
              <p className="text-sm text-slate-600">
                Vorlage <strong>{VORLAGEN.find((v) => v.id === art)?.name}</strong>{" "}
                — diese Funktionen werden beim Fertigstellen gesetzt:
              </p>
              {assistVorschau && <VorschauTabelle vorschau={assistVorschau} />}
            </>
          ) : (
            <p className="text-sm text-slate-600">
              Ohne Vorlage — keine Funktion wird umgeschaltet. Einschalten kannst
              du sie später im Reiter der Funktion.
            </p>
          )}
          {assistFehler && <p className="text-sm text-rose-700">{assistFehler}</p>}
          {uebertragungLaeuft && (
            <p className="rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900">
              Die Übertragung läuft — beim Speichern startet sie neu. Tablets
              und Monitore verbinden sich dabei kurz neu.
            </p>
          )}
        </section>
      )}

      {!isSettings && !naechster(folge, schritt) && fehlt.length > 0 && (
        <p className="text-sm text-rose-700">
          Es fehlt noch: {fehlt.join(" · ")} — geh mit „Zurück“ zum Schritt.
        </p>
      )}

      {isSettings && onAssistent && (
        <button
          type="button"
          onClick={onAssistent}
          className="flex items-center gap-2 self-start rounded-lg border border-slate-300 px-3 py-1.5
                     text-sm text-slate-700 hover:bg-slate-50"
        >
          <LayoutTemplate size={15} /> Einrichtungsassistent starten
        </button>
      )}

      {isSettings && onNavigate && (
        <>
          <EinstellungsSuche onNavigate={onNavigate} />
          {onConfigSaved && (
            <VorlagenWahl
              config={initialConfig}
              onConfigSaved={onConfigSaved}
              onNavigate={onNavigate}
            />
          )}
          <Wegweiser onNavigate={onNavigate} />
        </>
      )}

      {isSettings || (schritt !== "art" && schritt !== "fertig") ? (
      <Gruppe id="grundlagen">
        {/* Ansage-Slave-Modus: macht diese Instanz zum reinen Ansage-Rechner für
            eine zweite Halle (nur BTP lesen + ansagen). */}
        {zeig("ansage_pc") && (
        <section id="section-rolle" className="scroll-mt-24 rounded-xl border border-violet-300 bg-violet-50 p-4">
          <label className="flex items-start gap-2.5 text-sm">
            <input
              type="checkbox"
              checked={slaveMode}
              onChange={(e) => setSlaveMode(e.currentTarget.checked)}
              className="mt-0.5"
            />
            <span>
              <span className="font-semibold text-violet-900">
                Ansage-Slave-Modus (zweite Halle)
              </span>
              <span className="mt-1 block text-violet-800">
                Dieser Rechner <strong>sagt nur an</strong> (keine Feldvergabe,
                kein Liveticker) und verbindet die <strong>Tablets und TVs</strong>{" "}
                seiner Halle mit dem Master. QR-Codes, Links und die Monitore
                dieser Halle erscheinen nach dem Koppeln auf dem{" "}
                <strong>Dashboard</strong>. Den Master (mit der laufenden
                BTP-Steuerung) gibt es genau einmal; beliebig viele Slaves dürfen
                mitlaufen. Trage unten den <strong>Master-Kopplungs-Code</strong>{" "}
                ein; die <strong>Halle</strong> wählst du danach auf dem{" "}
                <strong>Dashboard</strong> („Geräte dieser Halle"), die Stimme
                unter „Sprachansagen".
              </span>
            </span>
          </label>

          {/* Geführte Cloud-Kopplung für die ferne Halle (Slave). */}
          {slaveMode && (
            <div className="mt-3 border-t border-violet-200 pt-3">
              <div className="text-sm font-semibold text-violet-900">
                Ferne Halle über Cloud einrichten (kein gemeinsames Netz)
              </div>
              <ol className="mt-1 list-decimal space-y-1 pl-5 text-sm text-violet-800">
                <li>
                  Am <strong>Master</strong> (PC mit BTP) den{" "}
                  <strong>8-stelligen Telefon-Code</strong> erzeugen lassen (dort
                  unten in diesem Feld) und hier eintippen — oder den langen
                  Kopplungs-Code einfügen:
                </li>
              </ol>
              <input
                type="text"
                value={masterNamespace}
                placeholder="Telefon-Code (8 Ziffern) oder langer Kopplungs-Code"
                onChange={(e) => onMasterCodeInput(e.currentTarget.value)}
                className="mt-2 w-full rounded-lg border border-violet-300 bg-white px-3 py-2 text-sm
                           focus:border-violet-500 focus:outline-none"
              />
              {redeem && (
                <p
                  className={`mt-1 text-xs ${
                    redeem.kind === "ok"
                      ? "text-emerald-700"
                      : redeem.kind === "err"
                        ? "text-rose-700"
                        : "text-violet-700"
                  }`}
                >
                  {redeem.msg}
                </p>
              )}
              <ol
                className="mt-1 list-decimal space-y-1 pl-5 text-sm text-violet-800"
                start={2}
              >
                <li>
                  Unter <strong>„Sprachansagen"</strong> die{" "}
                  <strong>Halle</strong> dieser fernen Halle wählen (+ Stimme).
                </li>
                <li>
                  <strong>Internet</strong> muss da sein (LTE/WLAN) — die Ansagen
                  kommen über die Cloud vom Master.
                </li>
              </ol>
              <p className="mt-2 text-xs text-violet-700">
                Feld leer lassen = klassischer <strong>LAN-Slave</strong> (liest
                BTP direkt im selben Netz).
              </p>
              <label className="mt-3 flex items-start gap-2.5 border-t border-violet-200 pt-3 text-sm">
                <input
                  type="checkbox"
                  checked={slaveMux}
                  onChange={(e) => setSlaveMux(e.currentTarget.checked)}
                  className="mt-0.5"
                />
                <span>
                  <span className="font-semibold text-violet-900">
                    Geräte dieser Halle über diesen PC verbinden
                  </span>
                  <span className="mt-1 block text-violet-800">
                    Empfohlen und für Kiosk-Tablets nötig. Der PC muss dann
                    durchlaufen. Ohne Häkchen hängt jedes Gerät einzeln an
                    badhub.de.
                  </span>
                  {slaveMux !== (initialConfig.slave_mux?.enabled ?? true) && (
                    <span className="mt-1 block rounded-lg bg-amber-50 px-3 py-2 text-amber-900">
                      Nur <strong>zwischen zwei Turnieren</strong> umstellen: Die
                      Geräte wechseln ihre Adresse, ein noch nicht übertragenes
                      Ergebnis geht dabei verloren.
                    </span>
                  )}
                </span>
              </label>
            </div>
          )}

          {/* Eigener Kopplungs-Code (am MASTER ablesen, an der fernen Halle
              eintragen). Mit Kopieren-Knopf. */}
          {!slaveMode && (
            <div className="mt-3 flex flex-wrap items-center gap-2 border-t border-violet-200 pt-3">
              {/* Telefon-Code (ADR 0004): 8 Ziffern, 1 Stunde gültig — zum
                  Durchsagen. Braucht laufenden Cloud-Modus (Host verbunden). */}
              <span className="text-sm text-violet-800">
                <strong>Telefon-Code</strong> (für ferne Hallen, 1 Stunde gültig):
              </span>
              {phoneCode?.code ? (
                <span className="select-all rounded bg-white px-2.5 py-1 font-mono text-lg font-bold tracking-wider text-violet-900">
                  {phoneCode.code.slice(0, 4)}&thinsp;{phoneCode.code.slice(4)}
                </span>
              ) : null}
              <button
                type="button"
                onClick={() =>
                  void pairingCode()
                    .then((p) => setPhoneCode({ code: p.code }))
                    .catch((e) => setPhoneCode({ err: String(e) }))
                }
                className="rounded-lg bg-violet-600 px-2.5 py-1 text-xs font-medium text-white
                           transition-colors hover:bg-violet-700"
              >
                {phoneCode?.code ? "Neuen Code erzeugen" : "Code erzeugen"}
              </button>
              {phoneCode?.err && (
                <span className="w-full text-xs text-rose-700">
                  {phoneCode.err}
                </span>
              )}
              <span className="w-full text-xs text-violet-700">
                Der fernen Halle telefonisch durchsagen — sie tippt ihn beim
                Koppeln ein. Der Master braucht dafür <strong>Cloud</strong> (bei
                eigenen LAN-Tablets in dieser Halle: <strong>LAN + Cloud</strong>)
                oben aktiv und gestartet.
              </span>
              <span className="w-full text-xs text-violet-700">
                Alternativ der lange <strong>Kopplungs-Code</strong>:{" "}
                <span className="select-all rounded bg-white px-1.5 py-0.5 font-mono text-xs font-semibold text-violet-900">
                  {initialConfig.install_id || "—"}
                </span>{" "}
                <button
                  type="button"
                  onClick={() =>
                    void navigator.clipboard?.writeText(
                      initialConfig.install_id || "",
                    )
                  }
                  className="rounded bg-violet-100 px-1.5 py-0.5 text-xs font-medium text-violet-800
                             transition-colors hover:bg-violet-200"
                >
                  Kopieren
                </button>
              </span>
            </div>
          )}
        </section>

        )}

        {/* Schritt 1: Verband / Ziel */}
        {zeig("liveticker") && (
        <section id="section-liveticker" className="flex scroll-mt-24 flex-col gap-2">
          <SectionHeader icon={Target}>1 · Liveticker-Ziel</SectionHeader>
          {/* Aufklappliste mit Verbandslogo; die Adressen zeigen das gewählte
              System, damit beim Testbetrieb sichtbar ist, wohin gesendet wird. */}
          <div className="flex items-stretch gap-2">
            <VerbandWahl
              wert={presetId}
              onWahl={waehleZiel}
              adresse={(id) =>
                badhubUrlFuer(findPreset(id)?.badhub.live_url ?? "", testAktiv)
              }
            />
            {!isManual && findPreset(presetId) && (
              <CopyBadgeButton
                liveUrl={badhubUrlFuer(findPreset(presetId)!.badhub.live_url, testAktiv)}
              />
            )}
          </div>

          {quelleBadhubGuid !== null ? (
            <div className="mt-1 flex flex-col gap-1 text-sm text-slate-600">
              <span>Turnier</span>
              <span className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 font-mono text-xs">
                {quelleBadhubGuid}
              </span>
              <span className="text-xs text-slate-500">
                Kommt aus der Kopplung mit „{quelleName}" — der Liveticker
                {quelle === "punktspiel"
                  ? " läuft unter diesem Punktspiel."
                  : " und der Check-In laufen unter diesem badhub-Turnier."}
              </span>
            </div>
          ) : (
          <label className="mt-1 flex flex-col gap-1 text-sm text-slate-600">
            <span>
              Turnier bei turnier.de{" "}
              {!slaveMode && <span className="text-rose-600">*</span>}
            </span>
            <input
              className="rounded-lg border border-slate-300 px-3 py-2 font-mono text-xs"
              placeholder="turnier.de-Adresse einfügen oder Turnier-GUID"
              value={tournamentGuid}
              onChange={(e) => {
                // Aus einer eingefügten Adresse die GUID herausziehen — kopiert
                // wird fast immer die ganze URL aus dem Browser. Nur dann
                // ersetzen: sonst würde jedes Tippen mitten in einer schon
                // gültigen Kennung den Feldinhalt neu setzen.
                const raw = e.currentTarget.value;
                const looksLikeUrl = /[/:]/.test(raw);
                const found = looksLikeUrl ? extractTournamentGuid(raw) : "";
                setTournamentGuid(found || raw);
              }}
            />
            <span className="text-xs text-slate-500">
              Öffne dein Turnier auf turnier.de und füge die Adresse hier ein —
              die Kennung wird automatisch herausgelesen. badhub hält damit dein
              Turnier von anderen des Verbands auseinander, die am selben Tag
              laufen; Aushang und Liveticker-Link zeigen direkt auf dein Turnier.
            </span>
            {tournamentGuid.trim() !== "" && !isTournamentGuid(tournamentGuid) && (
              <span className="text-xs font-medium text-amber-600">
                Das sieht noch nicht nach einer Turnier-Kennung aus. Erwartet
                wird die Adresse deines Turniers bei turnier.de.
              </span>
            )}
            {tournamentGuid.trim() === "" && !slaveMode && (
              <span className="text-xs font-medium text-amber-600">
                Pflichtfeld — ohne Kennung lässt sich die Übertragung nicht
                starten.
              </span>
            )}
          </label>
          )}

          {/* Testsystem: eigenes badhub mit eigener Datenbank. Bewusst hier
              unter dem Ziel und nicht in einer Entwickler-Ecke – wer damit ein
              Turnier fährt, muss es bei jedem Blick auf die Einstellungen
              sehen. */}
          {umschaltbar ? (
            <ToggleCard
              icon={Stethoscope}
              title="Testsystem (test.badhub.de)"
              description="Probelauf ohne Folgen: Liveticker, Check-In, Cloud-Verbindung der Tablets und Diagnose-Logs gehen auf das Testsystem. Die Produktiv-Datenbank bleibt unberührt."
              active={testAktiv}
              onToggle={toggleTestSystem}
            />
          ) : (
            <p className="text-xs text-slate-500">
              Der Testsystem-Schalter gilt nur für Adressen auf badhub.de – eine
              eigene Liveticker-Instanz bleibt unverändert.
            </p>
          )}
          {testAktiv && (
            <div
              className="flex gap-2.5 rounded-xl border border-amber-300 bg-amber-50 p-3.5
                         text-sm text-amber-900"
            >
              <Info
                size={18}
                strokeWidth={2}
                className="mt-0.5 shrink-0 text-amber-600"
              />
              <p>
                Diese Installation sendet an <strong>test.badhub.de</strong>. Auf
                der öffentlichen Live-Seite erscheint <strong>nichts</strong>.
                Braucht das Testsystem ein eigenes Liveticker-Passwort, trage es
                unten ein – sonst meldet der Liveticker „Badhub lehnte die
                Anmeldung ab". Zum Zurückschalten den Schalter wieder ausmachen;
                die Tablet-Cloud-Verbindung folgt beim nächsten Stoppen/Starten.
              </p>
            </div>
          )}
          {testAktiv && !isManual && (
            <Field
              label="Liveticker-Passwort des Testsystems"
              value={badhubPassword}
              onChange={setBadhubPassword}
              type="password"
            />
          )}
        </section>
        )}

        {/* Turnierlogo (badhub-Liveticker) */}

        {isSettings && (
        <section id="section-logo" className="flex scroll-mt-24 flex-col gap-2">
          <SectionHeader icon={Image}>Turnierlogo (optional)</SectionHeader>
          <p className="text-sm text-slate-600">
            Erscheint oben auf der Live-Seite (badhub.de/live). BTP liefert kein
            Logo – lade es hier hoch (PNG, JPG, WEBP, GIF, SVG; max. 2 MB). Ist in
            badhub in den Einstellungen des Turniers ein Logo hinterlegt, gilt
            dieses und bts-light übernimmt es automatisch.
          </p>
          {logoVonBadhub && (
            <p className="rounded-lg bg-sky-50 px-3 py-2 text-sm text-sky-800">
              Dieses Logo kommt aus badhub (Einstellungen des Turniers). Ändern oder
              entfernen kannst du es dort.
            </p>
          )}
          <div className="flex items-center gap-3">
            {logoData ? (
              <img
                src={`data:${logoMime};base64,${logoData}`}
                alt="Turnierlogo-Vorschau"
                className="h-16 w-16 rounded-lg border border-slate-200 object-contain"
                style={{ background: logoBg || "#ffffff" }}
              />
            ) : (
              <div
                className="flex h-16 w-16 items-center justify-center rounded-lg
                           border border-dashed border-slate-300 text-slate-400"
              >
                <Image size={22} />
              </div>
            )}
            {!logoVonBadhub && (
            <div className="flex flex-col gap-1.5">
              <button
                onClick={() => void pickLogo()}
                className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm
                           font-medium text-slate-700 transition-colors hover:bg-slate-200"
              >
                {logoData ? "Logo ersetzen" : "Logo wählen"}
              </button>
              {logoData && (
                <button
                  onClick={clearLogo}
                  className="inline-flex items-center gap-1 self-start text-xs
                             text-rose-700 hover:underline"
                >
                  <Trash2 size={13} /> Entfernen
                </button>
              )}
            </div>
            )}
          </div>
          {logoData && (
            <label className="flex items-center gap-2 text-sm text-slate-700">
              Hintergrundfarbe
              <input
                type="color"
                value={logoBg || "#ffffff"}
                onChange={(e) => setLogoBg(e.target.value)}
                className="h-7 w-10 cursor-pointer rounded border border-slate-200"
              />
              <span className="text-xs text-slate-500">
                für transparente Logos (sonst Standard-Weiß)
              </span>
            </label>
          )}
          {logoError && <p className="text-xs text-rose-700">{logoError}</p>}
        </section>
        )}

        {/* Turnierquelle (Paket L2): BTP wie bisher oder ein in badhub
            organisiertes Turnier. Am Slave nur bei schon gewähltem badhub-Turnier
            (Standby-PC, Paket S2) — ein BTP-Slave sieht den Abschnitt wie bisher nicht. */}

        {zeig("quelle") && (!slaveMode || quelle === "badhub") && (
          <section id="section-quelle" className="flex flex-col gap-3 scroll-mt-24">
            <SectionHeader icon={Database}>Turnierquelle</SectionHeader>
            <div className="grid gap-2 sm:grid-cols-3">
              {quelleErlaubt("btp") && (
              <ChoiceCard
                icon={Server}
                title="BTP"
                description="Das Turnier läuft im Badminton Tournament Planner."
                active={quelle === "btp"}
                onClick={() => setQuelle("btp")}
              />
              )}
              {quelleErlaubt("badhub") && (
              <ChoiceCard
                icon={Cloud}
                title="badhub-Turnier"
                description="Das Turnier ist in badhub organisiert."
                active={quelle === "badhub"}
                onClick={() => {
                  if (quelle !== "badhub") setKopplungsCode("");
                  setQuelle("badhub");
                  // Vorgabe bei einem badhub-Turnier: Cloud-Weg an. Ohne ihn
                  // meldet die Lease keinen Rückweg, und badhub erreicht die
                  // Halle nicht (Eingaben dort enden mit „nicht erreichbar“).
                  if (quelle !== "badhub" && !slaveMode) setCloudEnabled(true);
                }}
              />
              )}
              {!slaveMode && quelleErlaubt("punktspiel") && (
                <ChoiceCard
                  icon={Users}
                  title="Punktspiel"
                  description="Ein Ligaspiel aus badhub live zählen."
                  active={quelle === "punktspiel"}
                  onClick={() => {
                    // Der Code gilt je Quelle: ein für das badhub-Turnier
                    // eingetippter soll nicht hier eingelöst werden.
                    if (quelle !== "punktspiel") setKopplungsCode("");
                    setQuelle("punktspiel");
                  }}
                />
              )}
            </div>
            {quelle === "punktspiel" && (
              <div className="flex flex-col gap-3">
                <p className="text-xs text-slate-500">
                  In <strong>Mein Badhub</strong> unter <strong>Live-Scoring</strong> das Heimspiel
                  öffnen, Felder und Aufstellung eintragen und dort „Kopplungscode erzeugen“
                  wählen. Der Code gilt 10 Minuten und nur einmal.
                </p>
                <Field
                  label="Kopplungscode"
                  value={kopplungsCode}
                  onChange={setKopplungsCode}
                  placeholder="z. B. ABCD-2345"
                />
                <Field
                  label="Name dieses PCs in badhub"
                  value={geraetName}
                  onChange={setGeraetName}
                  placeholder="Turnier-PC"
                />
                <button
                  onClick={() => void punktspielKoppelnStart()}
                  disabled={punktspielKopplung.kind === "laeuft" || kopplungsCode.trim() === ""}
                  className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                             text-slate-700 transition-colors hover:bg-slate-200 disabled:opacity-50"
                >
                  {punktspielKopplung.kind === "laeuft" ? "Kopple …" : "Koppeln"}
                </button>
                {punktspiel && (
                  <p className="flex items-center gap-1.5 text-sm text-emerald-700">
                    <Check size={16} /> Gekoppelt mit „{punktspiel.name}"
                    {punktspielKopplung.kind === "ok" &&
                      ` – ${
                        punktspielKopplung.info.begegnungen > 1
                          ? `${punktspielKopplung.info.begegnungen} Begegnungen, `
                          : ""
                      }${punktspielKopplung.info.spiele} Spiele auf ${punktspielKopplung.info.felder} ${
                        punktspielKopplung.info.felder === 1 ? "Feld" : "Feldern"
                      }`}
                  </p>
                )}
                {punktspielKopplung.kind === "ok" && punktspielKopplung.info.offen > 0 && (
                  <p className="text-xs text-amber-700">
                    Bei {punktspielKopplung.info.offen}{" "}
                    {punktspielKopplung.info.offen === 1 ? "Spiel ist" : "Spielen ist"} die
                    Aufstellung noch nicht vollständig. Sie lässt sich in Mein Badhub nachtragen und
                    erscheint hier nach wenigen Sekunden.
                  </p>
                )}
                {punktspielKopplung.kind === "fehler" && (
                  <p className="flex items-start gap-1.5 text-sm text-rose-700">
                    <X size={16} className="mt-0.5 shrink-0" /> {punktspielKopplung.text}
                  </p>
                )}
                <p className="text-xs text-slate-500">
                  Ergebnisse und Feldvergabe gehen direkt an badhub. Dafür braucht dieser PC
                  während des Spieltags eine Internetverbindung.
                </p>
              </div>
            )}
            {quelle === "badhub" && (
              <div className="flex flex-col gap-3">
                <p className="text-xs text-slate-500">
                  In badhub im Bereich <strong>Turniertag</strong> auf{" "}
                  <strong>„bts-light koppeln"</strong> klicken und den Code hier
                  eintragen. bts-light lädt dann das Turnierpaket und zeigt das
                  Turnier auf Tablets, Monitoren und im TL-Web. Beim Start der
                  Übertragung übernimmt bts-light die <strong>Steuerung</strong>{" "}
                  (Lease): Ergebnisse, Feldvergabe und Schiedsrichter gelten dann
                  sofort in der Halle — auch ohne Internet — und gehen an badhub,
                  sobald Netz da ist.
                </p>
                {slaveMode && (
                  <>
                    <p className="text-xs text-slate-500">
                      Als Ansage-Slave übernimmt dieser PC keine Steuerung, sondern
                      liest den Stand vom Turnier-PC. Diesen PC trotzdem mit einem
                      eigenen Code koppeln (für Namen und Felder).
                    </p>
                    <Field
                      label="Adresse des Turnier-PCs (Master)"
                      value={host}
                      onChange={setHost}
                      placeholder="192.168.0.10"
                    />
                    <Field
                      label="Slave-Schlüssel (steht am Turnier-PC im Dashboard)"
                      value={slaveSchluessel}
                      onChange={setSlaveSchluessel}
                      placeholder="abcd-ef01-…"
                    />
                    <button
                      onClick={() => {
                        badhubSlaveSchluesselSetzen(slaveSchluessel)
                          .then(() => setSlaveSchluesselMeldung("Slave-Schlüssel übernommen."))
                          .catch((e) => setSlaveSchluesselMeldung(String(e)));
                      }}
                      disabled={!badhubTurnier || slaveSchluessel.trim() === ""}
                      className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                                 text-slate-700 transition-colors hover:bg-slate-200 disabled:opacity-50"
                    >
                      Schlüssel übernehmen
                    </button>
                    {slaveSchluesselMeldung && (
                      <p className="text-xs text-slate-600">{slaveSchluesselMeldung}</p>
                    )}
                  </>
                )}
                <Field
                  label="Kopplungscode"
                  value={kopplungsCode}
                  onChange={setKopplungsCode}
                  placeholder="z. B. ABCD-2345"
                />
                <Field
                  label="Name dieses PCs in badhub"
                  value={geraetName}
                  onChange={setGeraetName}
                  placeholder="Turnier-PC"
                />
                <button
                  onClick={() => void koppeln()}
                  disabled={kopplung.kind === "laeuft" || kopplungsCode.trim() === ""}
                  className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                             text-slate-700 transition-colors hover:bg-slate-200 disabled:opacity-50"
                >
                  {kopplung.kind === "laeuft" ? "Kopple …" : "Koppeln"}
                </button>
                {badhubTurnier && (
                  <p className="flex items-center gap-1.5 text-sm text-emerald-700">
                    <Check size={16} /> Gekoppelt mit „{badhubTurnier.name}"
                    {kopplung.kind === "ok" &&
                      ` – ${kopplung.info.konkurrenzen} Konkurrenzen, ${kopplung.info.spiele} Spiele`}
                  </p>
                )}
                {kopplung.kind === "ok" && kopplung.info.kern_hinweis && (
                  <p className="text-xs text-amber-700">{kopplung.info.kern_hinweis}</p>
                )}
                {kopplung.kind === "ok" && kopplung.info.nachlade_hinweis && (
                  <p className="text-xs text-amber-700">{kopplung.info.nachlade_hinweis}</p>
                )}
                {kopplung.kind === "fehler" && (
                  <p className="flex items-start gap-1.5 text-sm text-rose-700">
                    <X size={16} className="mt-0.5 shrink-0" /> {kopplung.text}
                  </p>
                )}
                {slaveMode ? (
                  <p className="text-xs text-slate-500">
                    <strong>Standby:</strong> Ist dieser PC in badhub im Bereich Turniertag als
                    Standby eingetragen, spiegelt er die Eingaben des Turnier-PCs und kann das
                    Turnier übernehmen, wenn der Turnier-PC ausfällt (Knopf im Dashboard).
                  </p>
                ) : (
                  <div className="flex flex-col gap-1.5">
                    <Field
                      label="Ordner für die Notfall-Sicherung (leer = aus)"
                      value={notfallOrdner}
                      onChange={setNotfallOrdner}
                      placeholder="z. B. USB-Stick oder Netzlaufwerk"
                    />
                    <button
                      onClick={() => {
                        open({ directory: true, multiple: false })
                          .then((o) => {
                            if (typeof o === "string") setNotfallOrdner(o);
                          })
                          .catch(() => {});
                      }}
                      className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                                 text-slate-700 transition-colors hover:bg-slate-200"
                    >
                      Ordner wählen
                    </button>
                    <p className="text-xs text-slate-500">
                      bts-light schreibt dort höchstens alle 30 Sekunden und beim Anhalten die Datei
                      <code> notfall-&lt;Turnier&gt;.btsk</code> — nur Eingaben, keine Namen. Ein
                      Standby-PC kann sie einlesen, wenn dieser PC ausfällt.
                    </p>
                  </div>
                )}
              </div>
            )}
          </section>
        )}

        {/* Schritt 2: BTP-Verbindung */}
        {(zeig("quelle") ||
          (!isSettings && schritt === "ansage_pc" && masterNamespace.trim() === "")) &&
          quelle === "btp" && (
        <section id="section-btp" className="flex scroll-mt-24 flex-col gap-3">
          <SectionHeader icon={Server}>2 · BTP-Verbindung</SectionHeader>
          <Field
            label="BTP-Adresse"
            value={host}
            onChange={setHost}
            placeholder="127.0.0.1"
          />
          <Field label="Port" value={port} onChange={setPort} type="number" />
          <Field
            label="BTP-Passwort (falls gesetzt)"
            value={btpPassword}
            onChange={setBtpPassword}
            type="password"
          />
          {/* Die häufigste Stolperfalle beim ersten Start (Feldtest 06.09.2026):
              BTP nimmt erst Verbindungen an, wenn Tournament Planner Network
              eingeschaltet ist. Der Fehlertext sagt es dann auch — aber hier
              steht es, BEVOR jemand rätselt. */}
          <p className="text-xs text-slate-500">
            Voraussetzung in BTP: Menü <strong>Extras → Tournament Planner
            Network…</strong> öffnen und das Häkchen <strong>„Enabled"</strong>{" "}
            setzen. Steht dort ein Passwort, gehört dasselbe in das Feld
            „BTP-Passwort". Ohne diese Einstellung meldet der Test „Verbindung
            verweigert".
          </p>
          <label className="flex items-start gap-2 text-sm text-slate-700">
            <input
              type="checkbox"
              className="mt-0.5"
              checked={btpNurLesen}
              onChange={(e) => setBtpNurLesen(e.currentTarget.checked)}
            />
            <span>
              <strong>BTP nur lesen</strong>
              <span className="block text-xs text-slate-500">
                Für Turniere, in denen ein anderes Programm die Ergebnisse in BTP
                einträgt. bts-light liest nur und schickt den Stand an den
                Liveticker – keine Feldvergabe, keine Ergebnisse, keine Farben und
                keine Schiedsrichter nach BTP. Eingaben an Tablets und im TL-Web
                werden abgelehnt.
              </span>
            </span>
          </label>
          <button
            onClick={runTest}
            disabled={test.kind === "testing" || host.trim() === ""}
            className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                       text-slate-700 transition-colors hover:bg-slate-200 disabled:opacity-50"
          >
            {test.kind === "testing" ? "Teste …" : "Verbindung testen"}
          </button>
          {test.kind === "ok" && (
            <p className="flex items-center gap-1.5 text-sm text-emerald-700">
              <Check size={16} /> BTP gefunden – Turnier „{test.tournament}"
            </p>
          )}
          {test.kind === "error" && (
            <p className="flex items-start gap-1.5 text-sm text-rose-700">
              <X size={16} className="mt-0.5 shrink-0" /> {test.message}
            </p>
          )}
        </section>
        )}

        {/* TP-Datei an badhub (Spec tp-datei-upload, L1): die offene Turnierdatenbank,
            gebunden an die Turnier-GUID zum Zeitpunkt der Wahl. Gesendet wird im
            Dashboard; im Slave-Modus gibt es den Abschnitt nicht (nur der Master lädt hoch). */}
        {isSettings && !slaveMode && quelle === "btp" && (
          <section id="section-tp-datei" className="flex flex-col gap-2 scroll-mt-24">
            <SectionHeader icon={Database}>TP-Datei (Turnierdatenbank)</SectionHeader>
            <p className="text-xs text-slate-500">
              Die offene Turnierdatei von BTP (<code>.tp</code>) lässt sich im Dashboard an
              badhub senden — dort entsteht noch am Turniertag ein vorläufiger Stand mit
              Auslosungen, Gruppen, KO-Bäumen und Spielliste.{" "}
              <strong>Alles aus der Datei wird sichtbar</strong>, Auslosungen also erst
              senden, wenn sie veröffentlicht werden dürfen.
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => void pickTpDatei()}
                className="rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                           text-slate-700 transition-colors hover:bg-slate-200"
              >
                {tpPath ? "Datei neu wählen" : "TP-Datei wählen"}
              </button>
              {tpSucheMoeglich && (
                <button
                  type="button"
                  disabled={tpSucht}
                  onClick={() => void sucheTpDatei(true)}
                  className="rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                             text-slate-700 transition-colors hover:bg-slate-200
                             disabled:opacity-50"
                >
                  {tpSucht ? "Suche …" : "In BTP geöffnete Datei suchen"}
                </button>
              )}
              {tpPath && (
                <button
                  type="button"
                  onClick={() => {
                    setTpPath("");
                    setTpGuid("");
                    setTpInfo(null);
                    setTpError("");
                    setTpHinweis("");
                    setTpFrage(null);
                    setTpSuchInfo("");
                    // Wer die Datei entfernt, will sie nicht gleich wieder
                    // gefunden bekommen.
                    setTpFinden(false);
                    // Ohne Datei keine Automatik — sonst hielte sie beim nächsten
                    // Schritt mit „Keine TP-Datei gewählt“ an (Spec AK 17a).
                    setTpAuto(false);
                  }}
                  className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-sm
                             text-slate-500 transition-colors hover:bg-slate-100"
                >
                  <Trash2 size={14} /> Entfernen
                </button>
              )}
            </div>
            {tpSucheMoeglich && (
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={tpFinden}
                  onChange={(e) => {
                    const an = e.currentTarget.checked;
                    setTpFinden(an);
                    if (an) void sucheTpDatei(true);
                  }}
                />
                TP-Datei automatisch finden
                <span className="text-xs text-slate-500">
                  — bts-light übernimmt die Datei, die in BTP geöffnet ist
                </span>
              </label>
            )}
            {tpSuchInfo && <p className="text-sm text-slate-600">{tpSuchInfo}</p>}
            {tpPath && (
              <p className="break-all font-mono text-xs text-slate-600">{tpPath}</p>
            )}
            {tpFeldLeer && (
              <p className="text-xs text-slate-500">
                Unter „1 · Liveticker-Ziel“ ist noch keine Turnier-Kennung eingetragen —
                beim Wählen übernimmt bts-light die Kennung aus der Datei.
              </p>
            )}
            {tpPath && tpInfo?.art === "erkannt" && (
              <p className="flex items-center gap-1.5 text-sm text-emerald-700">
                <Check size={16} /> {tpInfo.anzeige}
                {/* Nur, wenn die Kennung oben noch die gebundene ist — sonst
                    stünde „passt“ neben „Datei neu wählen“. Nach einer
                    Übernahme sagt es schon der Hinweis darunter. */}
                {tpInfo.guid !== null &&
                  tpInfo.guid === tpGuidKanon &&
                  tpGuidPasst &&
                  !tpHinweis &&
                  " · Turnier-Kennung passt"}
              </p>
            )}
            {tpPath &&
              tpInfo?.art === "erkannt" &&
              tpInfo.guid !== null &&
              tpGuidKanon !== "" &&
              tpInfo.guid !== tpGuidKanon && (
                <p className="text-sm text-amber-700">
                  Die Datei gehört zu Turnier {shortTournamentGuid(tpInfo.guid)}, gebunden
                  ist {shortTournamentGuid(tpGuidKanon)} — Kennung unter „1 ·
                  Liveticker-Ziel“ prüfen oder andere Datei wählen.
                </p>
              )}
            {tpHinweis && (
              <p className="flex items-center gap-1.5 text-sm text-emerald-700">
                <Check size={16} /> {tpHinweis}
              </p>
            )}
            {tpFrage && (
              <div className="flex flex-col gap-2 rounded-xl border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900">
                <p>
                  {tpFrage.dateiGuid === ""
                    ? `„${tpFrage.name}“ nennt keine Turnier-Kennung. Trotzdem für Turnier ${shortTournamentGuid(tpFrage.eingetragen)} verwenden?`
                    : `${
                        tpFrage.eingetragen !== ""
                          ? `„${tpFrage.name}“ gehört zu Turnier ${shortTournamentGuid(tpFrage.dateiGuid)}, oben ist ${shortTournamentGuid(tpFrage.eingetragen)} eingetragen.`
                          : `„${tpFrage.name}“ gehört zu Turnier ${shortTournamentGuid(tpFrage.dateiGuid)}; die Eingabe unter „1 · Liveticker-Ziel“ ist keine Turnier-Kennung.`
                      } Kennung aus der Datei übernehmen? Damit zeigen auch Liveticker, Check-In und Aushang auf dieses Turnier.`}
                  {tpFrage.quelle === "suche" &&
                    " Bei „Nein“ wird die automatische Suche ausgeschaltet."}
                </p>
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    onClick={uebernehmeKennungAusDatei}
                    className="rounded-lg bg-amber-600 px-3 py-1.5 text-sm font-medium text-white
                               transition-colors hover:bg-amber-700"
                  >
                    {tpFrage.dateiGuid === "" ? "Datei verwenden" : "Kennung übernehmen"}
                  </button>
                  <button
                    type="button"
                    onClick={lehneFrageAb}
                    className="rounded-lg px-3 py-1.5 text-sm text-slate-600 transition-colors
                               hover:bg-slate-100"
                  >
                    {tpFrage.quelle === "suche"
                      ? "Nein — Datei nicht übernehmen"
                      : "Abbrechen — Datei nicht speichern"}
                  </button>
                </div>
              </div>
            )}
            {tpPath && tpInfo && tpInfo.art !== "erkannt" && (
              <p className="text-sm text-amber-700">{tpInfoText(tpInfo)}</p>
            )}
            {tpError && (
              <p className="flex items-start gap-1.5 text-sm text-rose-700">
                <X size={16} className="mt-0.5 shrink-0" /> {tpError}
              </p>
            )}
            {tpPath && !tpGuidPasst && (
              <p className="text-sm text-amber-700">
                {tpGuid === ""
                  ? "Datei neu wählen — beim Wählen war noch keine Turnier-Kennung eingetragen."
                  : "Datei neu wählen — die Turnier-GUID hat sich seit der Dateiwahl geändert."}
              </p>
            )}
            {!["127.0.0.1", "localhost"].includes(host.trim().toLowerCase()) && (
              <p className="text-xs text-slate-500">
                Die Datei liegt auf dem BTP-Rechner — Upload nur von dort empfohlen.
              </p>
            )}
            {/* Stufe 2 (Spec tp-takt-upload, ADR 0061): nur mit gewählter Datei. */}
            {tpPath && (
              <div className="mt-1 flex flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4">
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={tpAuto}
                    onChange={(e) => setTpAuto(e.currentTarget.checked)}
                  />
                  Automatisch senden, solange der Liveticker läuft
                </label>
                {tpAuto && (
                  <label className="flex items-center gap-2 text-sm text-slate-600">
                    alle
                    <input
                      type="number"
                      min={5}
                      max={1440}
                      step={1}
                      value={tpMinutes}
                      onChange={(e) => setTpMinutes(e.currentTarget.value)}
                      className="w-20 rounded-lg border border-slate-300 px-2 py-1 text-sm"
                    />
                    Minuten
                    {tpMinutes.trim() !== "" && Number(tpMinutes) < 5 && (
                      <span className="text-xs text-amber-700">mindestens 5 — wird angehoben</span>
                    )}
                  </label>
                )}
                {/* Ereignis-Auslöser (ADR 0062): abschalt- und drosselbar, falls
                    Netz oder badhub zu viel abbekommen — dann bleibt der Takt. */}
                {tpAuto && (
                  <label className="flex items-center gap-2 text-sm text-slate-600">
                    <input
                      type="checkbox"
                      checked={tpEreignis}
                      onChange={(e) => setTpEreignis(e.currentTarget.checked)}
                    />
                    Bei neuen Spielen und Paarungen sofort prüfen
                  </label>
                )}
                {tpAuto && tpEreignis && (
                  <label className="flex items-center gap-2 pl-6 text-sm text-slate-600">
                    höchstens alle
                    <input
                      type="number"
                      min={5}
                      max={1440}
                      step={1}
                      value={tpEreignisMinuten}
                      onChange={(e) => setTpEreignisMinuten(e.currentTarget.value)}
                      className="w-20 rounded-lg border border-slate-300 px-2 py-1 text-sm"
                    />
                    Minuten
                    {tpEreignisMinuten.trim() !== "" && Number(tpEreignisMinuten) < 5 && (
                      <span className="text-xs text-amber-700">mindestens 5 — wird angehoben</span>
                    )}
                  </label>
                )}
                <p className="text-xs text-slate-500">
                  Damit sendet bts-light jede Änderung der Datei von selbst — auch neue
                  Auslosungen, sobald sie in BTP stehen. Ohne laufenden Liveticker passiert
                  nichts; gesendet wird nur, wenn sich die Datei geändert hat.
                </p>
              </div>
            )}
          </section>
        )}

        {/* Schritt 3: Badhub (nur manuell) */}
        {zeig("liveticker") && isManual && (
          <section className="flex flex-col gap-3">
            <SectionHeader icon={KeyRound}>3 · Badhub-Zugang</SectionHeader>
            <div className="flex gap-2.5 rounded-xl border border-sky-200 bg-sky-50 p-3.5 text-sm text-sky-900">
              <Info
                size={18}
                strokeWidth={2}
                className="mt-0.5 shrink-0 text-sky-600"
              />
              <p>
                Für ein <strong>eigenes Turnier</strong> brauchst du einen eigenen
                Zugang. Wende dich vorab an{" "}
                <a
                  href="mailto:info@badhub.de"
                  className="font-medium underline underline-offset-2"
                >
                  info@badhub.de
                </a>{" "}
                — dann bekommst du eine individuelle Liveticker-Adresse und die
                passenden Zugangsdaten (URL&nbsp;+&nbsp;Passwort), die du hier
                einträgst.
              </p>
            </div>
            <Field label="Badhub-URL" value={badhubUrl} onChange={setBadhubUrl} />
            <Field
              label="Badhub-Passwort"
              value={badhubPassword}
              onChange={setBadhubPassword}
              type="password"
            />
            <Field
              label="Live-Seite (URL, optional)"
              value={badhubLiveUrl}
              onChange={setBadhubLiveUrl}
              placeholder="https://badhub.de/live?t=…"
            />
          </section>
        )}

        {/* Tablet-Verbindung */}
        {zeig("tablets") && (
        <section id="section-tablet-verbindung" className="flex scroll-mt-24 flex-col gap-2">
          <SectionHeader icon={Wifi}>Tablet-Verbindung</SectionHeader>
          <p className="text-xs text-slate-500">
            Wie erreichen die Schiedsrichter-Tablets diesen PC? Beide Wege lassen
            sich zusammen aktivieren – etwa für ein Zwei-Hallen-Turnier (eine
            Halle per LAN, die andere über die Cloud). Lässt sich später in den
            Einstellungen umstellen.
          </p>
          <ToggleCard
            icon={Wifi}
            title="LAN – lokales Netz"
            description="Tablets verbinden sich direkt im Hallen-WLAN. Schnell und offline – braucht aber einen freigegebenen Port (Windows-Firewall)."
            active={lanEnabled}
            onToggle={() => setLanEnabled((v) => !v)}
          />
          <ToggleCard
            icon={Cloud}
            title="Über badhub.de – Cloud"
            description="Tablets und PC verbinden sich nur nach außen. Funktioniert auch hinter gesperrten Firmen-Firewalls – Internet vorausgesetzt."
            active={cloudEnabled}
            onToggle={() => setCloudEnabled((v) => !v)}
          />
          {quelle === "badhub" && !slaveMode && !cloudEnabled && (
            <p className="flex items-start gap-1.5 text-xs text-amber-700">
              <X size={14} className="mt-0.5 shrink-0" />
              Ohne den Cloud-Weg kommen Eingaben aus badhub (Ergebnisse,
              Meldungen, Auslosung, Zeitplan) nicht in die Halle – sie werden
              dort abgelehnt, solange dieser PC das Turnier steuert.
            </p>
          )}
          {!lanEnabled && !cloudEnabled && (
            <p className="flex items-start gap-1.5 text-xs text-rose-700">
              <X size={14} className="mt-0.5 shrink-0" />
              Mindestens einen Verbindungsweg aktivieren.
            </p>
          )}
        </section>
        )}
      </Gruppe>
      ) : null}

      {isSettings && (
      <Gruppe id="diagnose">
        {/* Diagnose */}
        <section id="section-diagnose" className="flex scroll-mt-24 flex-col gap-2">
          <SectionHeader icon={Stethoscope}>Diagnose</SectionHeader>
          <label className="flex items-start gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={uploadLogs}
              onChange={(e) => setUploadLogs(e.currentTarget.checked)}
              className="mt-0.5"
            />
            <span>
              Diagnose-Logs automatisch an badhub senden – hilft, Fehler zu finden
              und zu beheben. Enthält nur technische Daten (keine Spielernamen).
              Standardmäßig an; hier jederzeit abwählbar.
            </span>
          </label>
        </section>
      </Gruppe>
      )}

      {/* Speichern-Leiste klebt unten: Wer mitten auf der Seite etwas
          ändert, sieht den Knopf, ohne ans Ende zu scrollen — vergessenes
          Speichern war der häufigste Stolperstein. */}
      <div
        className="sticky bottom-0 z-10 -mx-6 -mb-6 flex flex-col gap-2 border-t border-slate-200
                   bg-white/95 px-6 py-3 backdrop-blur"
      >
        {saveError && <p className="text-sm text-rose-700">{saveError}</p>}
        {saved && isSettings && (
          <p className="flex items-center gap-1.5 text-sm text-emerald-700">
            <Check size={16} /> Gespeichert – Übertragung neu gestartet.
          </p>
        )}

        {!isSettings && (naechster(folge, schritt) || voriger(folge, schritt) || onAbbrechen) && (
          <div className="flex items-center gap-2">
            {onAbbrechen && (
              <button
                type="button"
                onClick={onAbbrechen}
                className="rounded-lg px-3 py-2 text-sm text-slate-600 hover:bg-slate-100"
              >
                Abbrechen
              </button>
            )}
            <span className="flex-1" />
            {voriger(folge, schritt) && (
              <button
                type="button"
                onClick={zurueck}
                className="flex items-center gap-1 rounded-lg border border-slate-300 px-3 py-2 text-sm
                           hover:bg-slate-50"
              >
                <ArrowLeft size={15} /> Zurück
              </button>
            )}
            {naechster(folge, schritt) && (
              <button
                type="button"
                onClick={weiter}
                className="flex items-center gap-1 rounded-lg bg-slate-800 px-4 py-2 text-sm font-medium
                           text-white hover:bg-slate-900"
              >
                Weiter <ArrowRight size={15} />
              </button>
            )}
          </div>
        )}

        {!isSettings && !uebertragungLaeuft && !naechster(folge, schritt) && (
          <button
            type="button"
            onClick={() => void saveAndStart(false)}
            disabled={!canSave || saving}
            className="rounded-lg border border-slate-300 bg-white px-4 py-2.5 text-sm font-medium
                       text-slate-700 transition-colors hover:bg-slate-50 disabled:opacity-50"
          >
            Nur speichern, Liveticker noch nicht starten
          </button>
        )}
        {(isSettings || !naechster(folge, schritt)) && (
        <button
          onClick={() => void saveAndStart()}
          disabled={!canSave || saving}
          className="rounded-lg bg-slate-800 px-4 py-2.5 text-sm font-medium text-white
                     transition-colors hover:bg-slate-900 disabled:opacity-50"
        >
          {saving
            ? isSettings
              ? "Wird gespeichert …"
              : "Wird gestartet …"
            : isSettings || uebertragungLaeuft
              ? "Speichern & neu starten"
              : "Speichern & Liveticker starten"}
        </button>
        )}
      </div>
    </main>
  );
}
