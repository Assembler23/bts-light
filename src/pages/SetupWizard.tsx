import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  Check,
  Cloud,
  Database,
  Gavel,
  Image,
  Info,
  KeyRound,
  LayoutGrid,
  type LucideIcon,
  Monitor,
  Printer,
  Server,
  Stethoscope,
  Target,
  Timer,
  Trash2,
  Users,
  Volume2,
  Wifi,
  X,
  MapPin,
} from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  addCourtAd,
  badhubKoppeln,
  punktspielKoppeln,
  badhubSlaveSchluesselSetzen,
  listCourtAds,
  readTournamentLogo,
  removeCourtAd,
  setCourtAdBar,
  setCourtAdStream,
  setCourtAdStyle,
  setCourtAdLabel,
  saveConfig,
  startSync,
  stopSync,
  pairingCode,
  printerList,
  resolvePairingCode,
  tabletOverview,
  testBtp,
  tournamentDraws,
  tpDateiFinden,
  tpFileCheck,
} from "../api";
import { tpInfoText, tpSucheText, tpWahl } from "../io/tpWahl.mjs";
import { CopyBadgeButton } from "../components/CopyBadgeButton";
import { MonitorPreview } from "../components/MonitorPreview";
import {
  badhubUrlFuer,
  badhubZielFuer,
  istTestsystem,
  istUmschaltbar,
} from "../io/badhubZiel.mjs";
import { PRESETS, findPreset, findPresetFor } from "../presets";
import {
  extractTournamentGuid,
  isTournamentGuid,
  shortTournamentGuid,
} from "../tournamentGuid";
import type {
  RotationMode,
  AppConfig,
  BadhubKopplung,
  PunktspielConfig,
  PunktspielKopplung,
  BadhubTurnierConfig,
  QuelleArt,
  AutoCallMode,
  ConnectionMode,
  CourtAd,
  DisciplineHallRule,
  DrawInfo,
  NamenDarunter,
  NamenDavor,
  PrintTrigger,
  TpFileInfo,
} from "../types";

interface Props {
  initialConfig: AppConfig;
  onDone: (config: AppConfig) => void;
  /** "wizard" = Erst-Einrichtung (Vollbild, „Speichern & starten").
   *  "settings" = jederzeit erreichbare Einstellungen-Seite. */
  mode?: "wizard" | "settings";
  /** Abschnitt, zu dem beim Öffnen gescrollt wird (Sprung aus einem
   *  ausgegrauten Menüpunkt der Seitenleiste). */
  focus?: "ansagen" | "court-monitor" | "check-in" | "schiedsrichter" | "tp-datei";
}

type TestState =
  | { kind: "idle" }
  | { kind: "testing" }
  | { kind: "ok"; tournament: string }
  | { kind: "error"; message: string };

/** Vorgaben des Meetingpoint-Zusatzes (wie `config.rs` `MP_ANSAGE_*`). */
const MP_ANSAGE_DE = "Bitte zum Meetingpoint gehen.";
const MP_ANSAGE_EN = "Please proceed to the meeting point.";
const MANUAL = "manual";

/** Die Gruppen der Einstellungsseite — Reihenfolge = Reihenfolge auf der
 *  Seite. Die Abschnitte darin behalten ihre `section-*`-Sprungziele. */
const EINSTELLUNGS_GRUPPEN: {
  id: string;
  titel: string;
  /** Kurzform für die Sprungleiste — sechs Knöpfe passen so ohne Scrollen. */
  kurz: string;
  beschreibung: string;
}[] = [
  { id: "grundlagen", kurz: "Verbindung", titel: "Turnier & Verbindung", beschreibung: "Liveticker, BTP, badhub und wie die Tablets den Turnier-PC erreichen." },
  { id: "feldvergabe", kurz: "Feldvergabe", titel: "Feldvergabe & Planung", beschreibung: "Wie Spiele aufs Feld kommen und wann sie voraussichtlich starten." },
  { id: "aufruf", kurz: "Aufruf & Ansage", titel: "Aufruf, Ansage & Meetingpoint", beschreibung: "Was in der Halle gesprochen wird und wie Spieler zum Feld finden." },
  { id: "personal", kurz: "SR & Zähltafel", titel: "Schiedsrichter & Zähltafel", beschreibung: "Wer pfeift, wer zählt und welche Zettel gedruckt werden." },
  { id: "anzeigen", kurz: "Anzeigen & Check-In", titel: "Anzeigen & Check-In", beschreibung: "Monitore, Vereinsnamen und die Anmeldung in der Halle." },
  { id: "diagnose", kurz: "Diagnose", titel: "Diagnose", beschreibung: "Fehlerberichte an badhub." },
];

/** Sprungleiste oben: je Gruppe ein Knopf, bleibt beim Scrollen stehen.
 *  Knöpfe statt `#`-Links, damit die Adresse der App unberührt bleibt. */
function EinstellungsNavigation({
  gruppen,
}: {
  gruppen: { id: string; kurz: string; titel: string }[];
}) {
  return (
    <nav
      aria-label="Bereiche der Einstellungen"
      // Festes Raster (3 × 2) statt waagerechtem Scrollen: Alle Bereiche sind
      // auf einen Blick da, und die Leiste ist immer gleich hoch — darauf
      // ist `scroll-mt-24` der Sprungziele abgestimmt.
      className="sticky top-0 z-10 -mx-6 grid grid-cols-3 gap-1.5 border-b border-slate-200
                 bg-white/95 px-6 py-2 backdrop-blur"
    >
      {gruppen.map((g) => (
        <button
          key={g.id}
          type="button"
          title={g.titel}
          onClick={() =>
            document
              .getElementById(`gruppe-${g.id}`)
              ?.scrollIntoView({ behavior: "smooth", block: "start" })
          }
          className="truncate rounded-full border border-slate-200 bg-white px-2 py-1 text-xs
                     font-medium text-slate-600 transition-colors hover:border-slate-300
                     hover:bg-slate-100"
        >
          {g.kurz}
        </button>
      ))}
    </nav>
  );
}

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

/** Schriftfarbe für die **Vorschau** der Werbe-Hintergrundfarbe.
 *
 *  Bewusst ein Spiegel von `tablet/monitor.rs::schriftfarbe` (relative
 *  Luminanz nach WCAG) und keine zweite Wahrheit: Was die Anzeigen wirklich
 *  bekommen, rechnet der Host und schickt es mit (ADR 0041). Hier geht es nur
 *  darum, dass die Vorschau im Einrichtungsfenster nicht lügt.
 */
function adSchriftfarbe(bg: string): string {
  if (!/^#[0-9a-f]{6}$/.test(bg)) return "#ffffff";
  const kanal = (i: number) => {
    const roh = parseInt(bg.slice(i, i + 2), 16) / 255;
    return roh <= 0.04045 ? roh / 12.92 : Math.pow((roh + 0.055) / 1.055, 2.4);
  };
  const luminanz = 0.2126 * kanal(1) + 0.7152 * kanal(3) + 0.0722 * kanal(5);
  return luminanz > 0.179 ? "#111111" : "#ffffff";
}


/** Richtzeit-Feld (Minuten, Text) → Sekunden fürs Speichern: leer oder keine
 *  Zahl → Standard 5 min, sonst auf 1–30 min geklemmt — wie der Hinweis am
 *  Feld es ankündigt (eine 0 wird also 1 min, nicht 5). */
function richtzeitSekunden(feld: string): number {
  const n = Number(feld);
  const min = feld.trim() === "" || !Number.isFinite(n) ? 5 : Math.round(n);
  return Math.min(30, Math.max(1, min)) * 60;
}

export function SetupWizard({
  initialConfig,
  onDone,
  mode = "wizard",
  focus,
}: Props) {
  const isSettings = mode === "settings";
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
  const [tabletPin, setTabletPin] = useState(
    initialConfig.tablet_settings_pin ?? "0000",
  );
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
  // Ansage-Modul: hier nur an/aus. Alle Detail-Einstellungen (Stimmen, Azure,
  // Halle, Aussprache …) liegen auf der Ansagen-Seite (AnnounceSettings).
  const [annEnabled, setAnnEnabled] = useState(initialConfig.announce.enabled);
  // Robustheit: ändert sich die Config von außen (z. B. Speichern auf der
  // Ansagen-Seite), den Schalter nachziehen — sonst könnte ein späteres
  // Speichern hier einen veralteten Stand zurückschreiben.
  useEffect(() => {
    setAnnEnabled(initialConfig.announce.enabled);
  }, [initialConfig.announce.enabled]);
  // Aufruf-Timer (1./2./3. Aufruf) – Schwellen in Minuten.
  const ct = initialConfig.call_timer;
  const [ctEnabled, setCtEnabled] = useState(ct?.enabled ?? false);
  const [ctSecond, setCtSecond] = useState(
    String(ct?.second_call_minutes ?? 2),
  );
  const [ctThird, setCtThird] = useState(String(ct?.third_call_minutes ?? 4));
  // Schwelle für die rote Feldkachel auf der Turnierleitungs-Seite.
  const [ctNotStarted, setCtNotStarted] = useState(
    String(ct?.not_started_minutes ?? 5),
  );
  // Startzeit-Prognose (Spec spielzeiten-prognose): Anzeige in TL-Web +
  // Startwert, solange noch keine Spielzeiten gemessen sind.
  const pred = initialConfig.prediction;
  const [predEnabled, setPredEnabled] = useState(pred?.enabled ?? true);
  const [predDefault, setPredDefault] = useState(
    String(pred?.default_duration_mins ?? 25),
  );
  // Zähltafelbediener-Verwaltung (ADR 0007): Verlierer-Warteschlange führen.
  const [skEnabled, setSkEnabled] = useState(
    initialConfig.scorekeeper?.enabled ?? false,
  );
  // Zettel-Druck (Spec schiedsrichterzettel-autodruck): Autodruck bei der
  // Feldvergabe und der Zieldrucker. Leerer Name = Windows-Standarddrucker.
  const [printAuto, setPrintAuto] = useState(
    initialConfig.print?.auto_enabled ?? false,
  );
  // Druckzeitpunkt (Spec zettel-druck-bei-aufruf): ohne Angabe Feldvergabe.
  const [printTrigger, setPrintTrigger] = useState<PrintTrigger>(
    initialConfig.print?.trigger === "aufruf" ? "aufruf" : "feldvergabe",
  );
  const [printerName, setPrinterName] = useState(
    initialConfig.print?.printer_name ?? "",
  );
  const [printers, setPrinters] = useState<string[]>([]);
  const [printProbe, setPrintProbe] = useState<string | null>(null);
  // Schiedsrichtermanagement: globale Schalter (Details in der Spielübersicht).
  const off = initialConfig.officials;
  const [offEnabled, setOffEnabled] = useState(off?.enabled ?? false);
  const [offRotationSr, setOffRotationSr] = useState(off?.rotation_sr ?? false);
  const [offRotationAr, setOffRotationAr] = useState(off?.rotation_ar ?? false);
  const [offRotationMode, setOffRotationMode] = useState<RotationMode>(
    off?.rotation_mode ?? "abwechselnd",
  );
  // Meetingpoint (Spec meetingpoint-spielbereit): alles standardmäßig aus.
  const mpc = initialConfig.meetingpoint;
  const [mpEnabled, setMpEnabled] = useState(mpc?.enabled ?? false);
  const [mpRequireUmpire, setMpRequireUmpire] = useState(mpc?.require_umpire ?? false);
  const [mpStrict, setMpStrict] = useState(mpc?.strict_auto_assign ?? false);
  const [mpMode, setMpMode] = useState<AutoCallMode>(mpc?.auto_call?.mode ?? "aus");
  const [mpFixed, setMpFixed] = useState(String(mpc?.auto_call?.fixed_per_hall ?? 2));
  const [mpHorizon, setMpHorizon] = useState(String(mpc?.auto_call?.horizon_minutes ?? 10));
  const [mpBuffer, setMpBuffer] = useState(String(mpc?.auto_call?.buffer ?? 1));
  const [mpCap, setMpCap] = useState(String(mpc?.auto_call?.cap_per_hall ?? 4));
  const [mpNurAngesetzt, setMpNurAngesetzt] = useState(mpc?.auto_call?.only_scheduled ?? false);
  const [mpWarn, setMpWarn] = useState(mpc?.missing_warn_enabled ?? false);
  const [mpWarnMin, setMpWarnMin] = useState(String(mpc?.missing_warn_minutes ?? 5));
  const [mpAnnounce, setMpAnnounce] = useState(mpc?.missing_announce_enabled ?? false);
  const [mpAnnounceMin, setMpAnnounceMin] = useState(String(mpc?.missing_announce_minutes ?? 5));
  const [mpFieldCheck, setMpFieldCheck] = useState(mpc?.field_check_enabled ?? false);
  const [mpTextDe, setMpTextDe] = useState(mpc?.announce_text_de ?? MP_ANSAGE_DE);
  const [mpTextEn, setMpTextEn] = useState(mpc?.announce_text_en ?? MP_ANSAGE_EN);
  // Automatische Feldvergabe.
  const aa = initialConfig.auto_assign;
  const [aaEnabled, setAaEnabled] = useState(aa?.enabled ?? false);
  const [aaWait, setAaWait] = useState(String(aa?.wait_minutes ?? 1));
  const [aaPause, setAaPause] = useState(String(aa?.pause_minutes ?? 0));
  const [aaActiveHall, setAaActiveHall] = useState(aa?.active_hall ?? "");
  // Hallen-Check-In (ADR 0009): Spieler bestätigen ihre Anwesenheit selbst.
  const ci = initialConfig.checkin;
  const [ciEnabled, setCiEnabled] = useState(ci?.enabled ?? false);
  const [ciMissingMax, setCiMissingMax] = useState(
    String(ci?.missing_names_max ?? 8),
  );
  const cm = initialConfig.court_monitor;
  const [cmEnabled, setCmEnabled] = useState(cm.enabled);
  const [cmInterval, setCmInterval] = useState(cm.ad_interval_s);
  const [cmDiscipline, setCmDiscipline] = useState(cm.show_discipline);
  const [cmRound, setCmRound] = useState(cm.show_round);
  const [cmMatchNumber, setCmMatchNumber] = useState(cm.show_match_number);
  const [cmTimer, setCmTimer] = useState(cm.show_timer);
  const [cmMatchClock, setCmMatchClock] = useState(cm.show_match_clock);
  const [cmAds, setCmAds] = useState(cm.show_ads);
  // Plätze vor/unter dem Namen (ADR 0070). `??`: Eine Config von vor den
  // Plätzen zeigt die Flaggen weiter.
  const [cmDavor, setCmDavor] = useState<NamenDavor>(cm.name_davor ?? "flagge");
  const [cmDarunter, setCmDarunter] = useState<NamenDarunter>(
    cm.name_darunter ?? "ohne",
  );
  // Stream-Einblendung: eigene Schalter, unabhängig von den Plätzen.
  const [cmStreamNation, setCmStreamNation] = useState(cm.stream_nations ?? true);
  const [cmStreamVerein, setCmStreamVerein] = useState(cm.stream_clubs ?? false);
  // Turnierweite Vereins-Anzeige (TL-Web + Tablet). Zentral, nicht je Gerät.
  const disp = initialConfig.display ?? {
    show_club_names: false,
    show_club_logos: false,
  };
  const [showClubNames, setShowClubNames] = useState(disp.show_club_names);
  const [showClubLogos, setShowClubLogos] = useState(disp.show_club_logos);
  // Ballzähler am Zähl-Tablet (Spec tablet-ballzaehler). Standard aus.
  const [shuttleCounter, setShuttleCounter] = useState(
    initialConfig.shuttle_counter ?? false,
  );
  // Richtzeit der Behandlungspause (Spec verletzungsunterbrechung): im Feld
  // in Minuten, gespeichert in Sekunden. Der Rust-Kern klemmt auf 1–30 min.
  const [richtzeitMin, setRichtzeitMin] = useState(
    String(Math.max(1, Math.round((initialConfig.injury_guide_seconds ?? 300) / 60))),
  );
  const [ads, setAds] = useState<CourtAd[]>([]);
  const [adError, setAdError] = useState("");
  const [test, setTest] = useState<TestState>({ kind: "idle" });
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [saved, setSaved] = useState(false);

  // Hinterlegte Werbebilder beim Öffnen laden.
  useEffect(() => {
    listCourtAds()
      .then(setAds)
      .catch(() => {});
  }, []);

  // Sprung aus einem ausgegrauten Menüpunkt: zum passenden Abschnitt scrollen.
  useEffect(() => {
    if (!focus) return;
    const el = document.getElementById(`section-${focus}`);
    if (el) el.scrollIntoView({ behavior: "smooth", block: "start" });
  }, [focus]);

  // Hallen des laufenden Turniers (für die „Ansagen nur für Halle X"-Auswahl bei
  // Mehr-Hallen-Turnieren). Aus der Felder-Übersicht abgeleitet; leer, solange
  // keine Turnierdatei verbunden ist.
  const [halls, setHalls] = useState<string[]>([]);
  // Auslosungen des Turniers (für die Disziplin/Klasse→Halle-Tabelle).
  const [draws, setDraws] = useState<DrawInfo[]>([]);
  // Disziplin/Klasse→Halle-Regeln (Mehr-Hallen-Vergabe-Constraint).
  const [disciplineHallRules, setDisciplineHallRules] = useState<
    DisciplineHallRule[]
  >(initialConfig.discipline_hall_rules ?? []);
  useEffect(() => {
    let active = true;
    // Wiederholt laden: die Wizard-Seite kann VOR der BTP-Verbindung offen sein
    // (dann sind Hallen/Auslosungen noch leer) — so erscheint die Auswahl nach,
    // sobald die Turnierdatei verbunden ist, ohne den Wizard neu zu öffnen.
    const load = () => {
      tabletOverview()
        .then((info) => {
          if (!active) return;
          setHalls(
            [
              ...new Set(
                (info.courts ?? [])
                  .map((c) => c.location)
                  .filter((l) => l !== ""),
              ),
            ].sort((a, b) => a.localeCompare(b, "de")),
          );
        })
        .catch(() => {});
      tournamentDraws()
        .then((d) => {
          if (active) setDraws(d);
        })
        .catch(() => {});
    };
    load();
    const id = setInterval(load, 15000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, []);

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

  function buildConfig(): AppConfig {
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
      install_id: initialConfig.install_id,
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
      // Hier wird nur der Modul-Schalter gepflegt; alle Detail-Einstellungen
      // (Stimmen, Azure, Halle …) leben auf der Ansagen-Seite und bleiben hier
      // unverändert erhalten.
      announce: {
        ...initialConfig.announce,
        enabled: annEnabled,
      },
      azure_tts: initialConfig.azure_tts,
      court_monitor: {
        // Erst der gespeicherte Stand, dann die Felder des Assistenten:
        // `push_fallback_slow` hat bewusst kein Bedienelement (nur
        // `config.json`) und wäre beim Speichern sonst stillschweigend auf
        // „aus" zurückgefallen. Ebenso `combo_vertical` — es ist seit ADR 0049
        // nur noch die Quelle der einmaligen Migration und darf hier NICHT
        // ausgeschrieben werden, sonst kippte es für Installationen, die noch
        // nicht aktualisiert haben, auf „aus". Der Spread hält auch künftige
        // solche Felder.
        ...initialConfig.court_monitor,
        enabled: cmEnabled,
        ad_interval_s: cmInterval,
        show_discipline: cmDiscipline,
        show_round: cmRound,
        show_match_number: cmMatchNumber,
        show_timer: cmTimer,
        show_match_clock: cmMatchClock,
        show_ads: cmAds,
        // `layout` reist über den Spread unverändert mit (veraltet, ADR 0068).
        name_davor: cmDavor,
        name_darunter: cmDarunter,
        stream_nations: cmStreamNation,
        stream_clubs: cmStreamVerein,
      },
      // Schwellen robust auflösen: ungültige/leere Eingabe → Standard; und der
      // 3. Aufruf muss nach dem 2. liegen (sonst übersprünge die Anzeige den
      // 2. Aufruf). Bei Fehlkonfig wird der 3. auf 2. + 1 Min angehoben.
      call_timer: (() => {
        const second = Number(ctSecond) > 0 ? Number(ctSecond) : 2;
        const thirdRaw = Number(ctThird) > 0 ? Number(ctThird) : 4;
        return {
          enabled: ctEnabled,
          second_call_minutes: second,
          third_call_minutes: thirdRaw > second ? thirdRaw : second + 1,
          not_started_minutes:
            Number(ctNotStarted) > 0 ? Number(ctNotStarted) : 5,
        };
      })(),
      // Startzeit-Prognose: ungültige/leere Dauer → Standard 25 Minuten.
      prediction: {
        enabled: predEnabled,
        default_duration_mins:
          Number(predDefault) > 0 ? Number(predDefault) : 25,
      },
      scorekeeper: {
        enabled: skEnabled,
        break_seconds: initialConfig.scorekeeper?.break_seconds ?? 300,
      },
      print: {
        auto_enabled: printAuto,
        printer_name: printerName.trim(),
        trigger: printTrigger,
      },
      officials: {
        enabled: offEnabled,
        rotation_sr: offRotationSr,
        rotation_ar: offRotationAr,
        rotation_mode: offRotationMode,
      },
      meetingpoint: (() => {
        // Leere/ungültige Eingaben fallen auf den Standard zurück.
        const zahl = (v: string, fallback: number, min = 0) => {
          const n = Math.round(Number(v));
          return Number.isFinite(n) && n >= min ? n : fallback;
        };
        return {
          enabled: mpEnabled,
          require_umpire: mpRequireUmpire,
          strict_auto_assign: mpStrict,
          auto_call: {
            mode: mpMode,
            fixed_per_hall: zahl(mpFixed, 2),
            horizon_minutes: zahl(mpHorizon, 10),
            buffer: zahl(mpBuffer, 1),
            cap_per_hall: zahl(mpCap, 4, 1),
            only_scheduled: mpNurAngesetzt,
          },
          missing_warn_enabled: mpWarn,
          missing_warn_minutes: zahl(mpWarnMin, 5, 1),
          missing_announce_enabled: mpAnnounce,
          missing_announce_minutes: zahl(mpAnnounceMin, 5, 1),
          field_check_enabled: mpFieldCheck,
          announce_text_de: mpTextDe.trim(),
          announce_text_en: mpTextEn.trim(),
        };
      })(),
      auto_assign: {
        enabled: aaEnabled,
        // Negative/leere Eingabe abfangen; 0 ist erlaubt (sofort belegen).
        wait_minutes: Number(aaWait) >= 0 ? Number(aaWait) : 1,
        // Spieler-Pause nach Spielende; 0 = aus BTP (Setting 1303).
        pause_minutes: Number(aaPause) >= 0 ? Number(aaPause) : 0,
        // Aktive Halle (Tages-Halle) für Mehr-Hallen-Turniere; leer = alle.
        active_hall: aaActiveHall.trim(),
      },
      // Disziplin/Klasse→Halle-Regeln: nur vollständige Zeilen speichern.
      discipline_hall_rules: disciplineHallRules.filter(
        (r) =>
          r.hall.trim() !== "" && (r.discipline !== "" || r.draw_name !== ""),
      ),
      // Sperrliste unverändert durchreichen – wird im Wizard nicht editiert.
      locked_courts: initialConfig.locked_courts ?? [],
      checkin: {
        // Ohne gültige Turnier-Kennung bleibt der Check-In aus — sonst stünde
        // er als „aktiv" im Dashboard, ohne dass badhub je etwas erhielte.
        enabled: ciEnabled && (quelleBadhubGuid !== null || isTournamentGuid(tournamentGuid)),
        tournament_uuid: extractTournamentGuid(tournamentGuid),
        // Negative/leere Eingabe abfangen; 0 ist erlaubt (nie Namen nennen).
        missing_names_max:
          Number(ciMissingMax) >= 0 ? Number(ciMissingMax) : 8,
      },
      // Tablet-Einstellungs-PIN: nur Ziffern, leer → Default „0000".
      tablet_settings_pin: tabletPin.replace(/\D/g, "").slice(0, 8) || "0000",
      tournament_logo: {
        data: logoData,
        mime: logoMime,
        background_color: logoBg.trim(),
        // Vom Kern gepflegt (Logo aus badhub); der Kern schützt beides ohnehin beim Speichern
        von_badhub: logoVonBadhub,
        badhub_md5: initialConfig.tournament_logo?.badhub_md5 ?? "",
      },
      // Turnierleitungs-Oberfläche unverändert durchreichen – hier nicht
      // editiert. WICHTIG: Dieses Objekt wird Feld für Feld gebaut, nicht
      // aus `initialConfig` gespreizt. Was hier fehlt, fehlt im gesendeten
      // JSON, und der Rust-Default greift – hier hieße das: alle gekoppelten
      // Geräte verlieren beim nächsten Speichern ihren Zugang.
      tl_web: initialConfig.tl_web ?? { enabled: false, devices: [] },
      // Hallen-Raster unverändert durchreichen – wird auf der Felderübersicht
      // gepflegt, nicht hier. Der Host schützt das Feld ohnehin beim Speichern
      // (`keep_host_managed_fields`), aber ein leeres Array wäre trotzdem
      // falsch beim allerersten Speichern vor dem ersten Laden.
      hall_layouts: initialConfig.hall_layouts ?? [],
      display: {
        show_club_names: showClubNames,
        show_club_logos: showClubLogos,
      },
      // Muss hier stehen: Was im gesendeten JSON fehlt, fällt beim Speichern
      // auf den Rust-Default zurück — der Zähler ginge still wieder aus.
      shuttle_counter: shuttleCounter,
      // Ebenso: fehlte sie, fiele die Richtzeit beim Speichern auf 5 min.
      injury_guide_seconds: richtzeitSekunden(richtzeitMin),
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

  /** Lässt den Nutzer Werbebilder wählen und übernimmt sie sofort. */
  async function pickAds() {
    setAdError("");
    try {
      const sel = await open({
        multiple: true,
        filters: [
          { name: "Bilder", extensions: ["jpg", "jpeg", "png", "webp", "gif"] },
        ],
      });
      if (!sel) return;
      const paths = Array.isArray(sel) ? sel : [sel];
      for (const p of paths) {
        await addCourtAd(p);
      }
      setAds(await listCourtAds());
    } catch (e) {
      setAdError(String(e));
    }
  }

  /** Holt die Bildliste frisch von der Platte — nach einem fehlgeschlagenen
   *  Schreibvorgang, damit die Anzeige nicht optimistisch etwas behauptet,
   *  das nirgends gespeichert ist. */
  async function ladeAds() {
    try {
      setAds(await listCourtAds());
    } catch (e) {
      setAdError(String(e));
    }
  }

  /** Entfernt ein hinterlegtes Werbebild. */
  async function deleteAd(file: string) {
    setAdError("");
    try {
      await removeCourtAd(file);
      setAds(await listCourtAds());
    } catch (e) {
      setAdError(String(e));
    }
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

  async function saveAndStart() {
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
      const config = { ...buildConfig(), master_namespace: resolvedNamespace };
      await saveConfig(config);
      // Sync sauber neu starten, damit ein geänderter Modus (LAN/Cloud)
      // sicher übernommen wird – ein laufender Sync würde sonst weiterlaufen.
      // Kurze Pause, damit der alte Tablet-Server den Port freigibt, bevor
      // der neue ihn bindet.
      await stopSync();
      await new Promise((r) => setTimeout(r, 400));
      await startSync();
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
      setSaveError(String(e));
      setSaving(false);
    }
  }

  // ── Disziplin/Klasse→Halle: abgeleitete Auswahl-Optionen ──────────────
  const DISC_LABEL: Record<string, string> = {
    mens_singles: "HE",
    womens_singles: "DE",
    mens_doubles: "HD",
    womens_doubles: "DD",
    mixed: "MX",
  };
  const disciplineLabel = (d: string) => DISC_LABEL[d] ?? d ?? "?";
  const categoriesPresent = [...new Set(draws.map((d) => d.discipline))];
  const scopeOptions = [
    ...categoriesPresent.map((d) => ({
      value: `cat:${d}`,
      label: `Alle ${disciplineLabel(d)}`,
    })),
    ...draws
      .filter((d) => d.draw_name)
      .map((d) => ({
        value: `draw:${d.discipline}:${d.draw_name}`,
        label: `${d.draw_name}`,
      })),
  ];
  const hallOptionsFor = (cur: string) =>
    cur && !halls.includes(cur) ? [...halls, cur] : halls;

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
              ? "Verband, BTP-Verbindung, Tablets, Ansagen und Monitore anpassen."
              : "Verbinde dein Turnier (BTP) mit dem Badhub-Liveticker."}
          </p>
        </div>
      </header>

      <EinstellungsNavigation gruppen={EINSTELLUNGS_GRUPPEN} />

      <Gruppe id="grundlagen">
        {/* Ansage-Slave-Modus: macht diese Instanz zum reinen Ansage-Rechner für
            eine zweite Halle (nur BTP lesen + ansagen). */}
        <section className="rounded-xl border border-violet-300 bg-violet-50 p-4">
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
                kein Liveticker). Die <strong>Tablets und TVs</strong> dieser
                Halle hängen <strong>direkt über die Cloud</strong> am Master —
                ihre QR-Codes/Links erscheinen nach dem Koppeln auf dem{" "}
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

        {/* Schritt 1: Verband / Ziel */}
        <section className="flex flex-col gap-2">
          <SectionHeader icon={Target}>1 · Liveticker-Ziel</SectionHeader>
          {PRESETS.map((preset) => {
            // Die Kacheln zeigen die Adresse des gewählten Systems, damit beim
            // Testbetrieb sichtbar ist, wohin wirklich gesendet wird.
            const liveUrl = badhubUrlFuer(preset.badhub.live_url, testAktiv);
            return (
              <div key={preset.id} className="flex items-stretch gap-2">
                <div className="min-w-0 flex-1">
                  <ChoiceCard
                    icon={Target}
                    title={preset.label}
                    description={liveUrl}
                    active={presetId === preset.id}
                    onClick={() => waehleZiel(preset.id)}
                  />
                </div>
                <CopyBadgeButton liveUrl={liveUrl} />
              </div>
            );
          })}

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

          <ChoiceCard
            icon={KeyRound}
            title="Anderes Turnier (manuell)"
            description="Badhub-URL und Passwort selbst eintragen"
            active={isManual}
            onClick={() => waehleZiel(MANUAL)}
          />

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

        {/* Turnierlogo (badhub-Liveticker) */}
        <section className="flex flex-col gap-2">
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

        {/* Turnierquelle (Paket L2): BTP wie bisher oder ein in badhub
            organisiertes Turnier. Am Slave nur bei schon gewähltem badhub-Turnier
            (Standby-PC, Paket S2) — ein BTP-Slave sieht den Abschnitt wie bisher nicht. */}
        {(!slaveMode || quelle === "badhub") && (
          <section id="section-quelle" className="flex flex-col gap-3 scroll-mt-24">
            <SectionHeader icon={Database}>Turnierquelle</SectionHeader>
            <div className="grid gap-2 sm:grid-cols-3">
              <ChoiceCard
                icon={Server}
                title="BTP"
                description="Das Turnier läuft im Badminton Tournament Planner."
                active={quelle === "btp"}
                onClick={() => setQuelle("btp")}
              />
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
              {!slaveMode && (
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
        {quelle === "btp" && (
        <section className="flex flex-col gap-3">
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
        {!slaveMode && quelle === "btp" && (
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
        {isManual && (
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
        <section className="flex flex-col gap-2">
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
          <div className="mt-1">
            <Field
              label="Tablet-Einstellungs-PIN"
              value={tabletPin}
              onChange={(v) => setTabletPin(v.replace(/\D/g, "").slice(0, 8))}
              placeholder="0000"
              type="tel"
            />
            <p className="mt-1 text-xs text-slate-500">
              Schützt das Zahnrad-Menü am Zähltablett (Feld wechseln ohne QR). Nur
              Ziffern. Reiner Bedien-Schutz – die echte Kiosk-Sperre macht der
              Kiosk-Browser (eigener Exit-PIN).
            </p>
          </div>
        </section>
      </Gruppe>

      <Gruppe id="feldvergabe">
        {/* Automatische Feldvergabe */}
        <section className="flex flex-col gap-2">
          <SectionHeader icon={LayoutGrid}>
            Automatische Feldvergabe
          </SectionHeader>
          <p className="text-xs text-slate-500">
            Belegt freie Felder automatisch mit dem nächsten spielbereiten Spiel –
            in der Reihenfolge der BTP-Ansetzung (Zeitplan von oben nach unten),
            und überspringt Spiele, deren Spieler gerade spielen oder noch Pause
            haben. Schreibt die Zuweisung nach BTP (wie das Ziehen in der
            Spielübersicht). Gesperrte Felder bleiben frei.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={aaEnabled}
              onChange={(e) => setAaEnabled(e.currentTarget.checked)}
            />
            Automatische Feldvergabe aktivieren
          </label>

          {aaEnabled && (
            <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
              <Field
                label="Wartezeit, bis ein freies Feld belegt wird (Minuten)"
                value={aaWait}
                onChange={setAaWait}
                type="number"
              />
              <p className="text-xs text-slate-500">
                Verhindert, dass ein Feld sofort in der kurzen Lücke zwischen zwei
                Spielen belegt wird. 0 = sofort.{" "}
                {initialConfig.locked_courts.length > 0 && (
                  <>Aktuell gesperrte Felder werden nicht automatisch belegt.</>
                )}
              </p>
              <Field
                label="Pause nach Spielende je Spieler (Minuten)"
                value={aaPause}
                onChange={setAaPause}
                type="number"
              />
              <p className="text-xs text-slate-500">
                Ein Spieler wird erst nach dieser Pause wieder automatisch
                aufgerufen. <strong>0 = Wert aus BTP übernehmen</strong> (BTP-
                Einstellung „Pause", Setting 1303). Unabhängig davon wird niemand
                aufgerufen, der gerade auf einem anderen Feld spielt.
              </p>
              <Field
                label="Aktive Halle (Tages-Halle, leer = alle)"
                value={aaActiveHall}
                onChange={setAaActiveHall}
                placeholder="z. B. Halle A"
              />
              <p className="text-xs text-slate-500">
                Nur für <strong>Mehr-Hallen-Turniere</strong>, bei denen an einem
                Tag nur in <strong>einer</strong> Halle gespielt wird (z. B. eine
                Datei für zwei Tage). Trägst du hier den Hallennamen ein (wie in
                BTP), verteilt die Auto-Vergabe nur auf diese Halle —{" "}
                <strong>ohne</strong> dass du Spiele erst „in Vorbereitung" rufen
                musst. Leer lassen bei Ein-Hallen-Turnieren.
              </p>
              <p className="flex items-start gap-1.5 text-xs text-amber-700">
                <Info size={14} className="mt-0.5 shrink-0" />
                Mehr-Hallen OHNE gesetzte aktive Halle: es werden nur Spiele
                verteilt, die du für die jeweilige Halle „in Vorbereitung" gerufen
                hast.
              </p>
            </div>
          )}
        </section>

        {/* Disziplinen je Halle (Mehr-Hallen-Vergabe-Constraint). Nur sichtbar bei
            ≥2 Hallen oder wenn bereits Regeln bestehen. */}
        {(halls.length >= 2 || disciplineHallRules.length > 0) && (
          <section className="flex flex-col gap-2">
            <SectionHeader icon={LayoutGrid}>Disziplinen je Halle</SectionHeader>
            <p className="text-xs text-slate-500">
              Lege fest, welche Disziplinen/Klassen in welcher Halle gespielt
              werden. Spiele dürfen dann nur in ihre Halle vergeben werden —
              manuell wie automatisch. „Alle HE" = Kategorie-Standard; eine
              einzelne Klasse (z. B. „HE A") überschreibt ihn. Ohne Eintrag: keine
              Einschränkung.
            </p>
            <div className="mt-1 flex flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4">
              {disciplineHallRules.length === 0 && (
                <p className="text-xs text-slate-400">Noch keine Regel.</p>
              )}
              {disciplineHallRules.map((rule, i) => {
                const scopeVal = rule.draw_name
                  ? `draw:${rule.discipline}:${rule.draw_name}`
                  : `cat:${rule.discipline}`;
                const scopeKnown = scopeOptions.some((o) => o.value === scopeVal);
                return (
                  <div
                    key={`${scopeVal}-${i}`}
                    className="flex flex-wrap items-center gap-2"
                  >
                    <select
                      value={scopeVal}
                      onChange={(e) => {
                        const v = e.currentTarget.value;
                        setDisciplineHallRules((rs) =>
                          rs.map((r, j) => {
                            if (j !== i) return r;
                            if (v.startsWith("cat:")) {
                              return {
                                ...r,
                                discipline: v.slice(4),
                                draw_name: "",
                              };
                            }
                            const rest = v.slice(5); // nach "draw:"
                            const sep = rest.indexOf(":");
                            return {
                              ...r,
                              discipline: rest.slice(0, sep),
                              draw_name: rest.slice(sep + 1),
                            };
                          }),
                        );
                      }}
                      className="min-w-0 flex-1 rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
                    >
                      {!scopeKnown && (
                        <option value={scopeVal}>
                          {rule.draw_name || disciplineLabel(rule.discipline)}
                        </option>
                      )}
                      {scopeOptions.map((o) => (
                        <option key={o.value} value={o.value}>
                          {o.label}
                        </option>
                      ))}
                    </select>
                    <span className="text-slate-400">→</span>
                    <select
                      value={rule.hall}
                      onChange={(e) => {
                        const v = e.currentTarget.value;
                        setDisciplineHallRules((rs) =>
                          rs.map((r, j) => (j === i ? { ...r, hall: v } : r)),
                        );
                      }}
                      className="rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
                    >
                      <option value="">Halle wählen …</option>
                      {hallOptionsFor(rule.hall).map((h) => (
                        <option key={h} value={h}>
                          {h}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      onClick={() =>
                        setDisciplineHallRules((rs) =>
                          rs.filter((_, j) => j !== i),
                        )
                      }
                      title="Regel entfernen"
                      className="rounded-lg border border-slate-300 px-2 py-1.5 text-sm text-slate-500 hover:bg-slate-100"
                    >
                      ✕
                    </button>
                  </div>
                );
              })}
              <button
                type="button"
                onClick={() =>
                  setDisciplineHallRules((rs) => [
                    ...rs,
                    {
                      discipline: categoriesPresent[0] ?? "",
                      draw_name: "",
                      hall: "",
                    },
                  ])
                }
                className="mt-1 inline-flex w-fit items-center gap-1.5 rounded-lg border border-slate-300 px-3 py-1.5 text-sm text-slate-600 hover:bg-slate-100"
              >
                + Regel hinzufügen
              </button>
            </div>
          </section>
        )}

        {/* Startzeit-Prognose (Spec spielzeiten-prognose) */}
        <section className="flex flex-col gap-2">
          <SectionHeader icon={Timer}>Startzeit-Prognose</SectionHeader>
          <p className="text-xs text-slate-500">
            Die Turnierleitungs-Oberfläche zeigt an jedem wartenden Spiel, wann
            es voraussichtlich aufgerufen wird — berechnet aus den gemessenen
            Spielzeiten dieses Turniers (je Klasse und Disziplin), den freien
            Feldern und der Spielreihenfolge.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={predEnabled}
              onChange={(e) => setPredEnabled(e.currentTarget.checked)}
            />
            Prognose anzeigen
          </label>
          {predEnabled && (
            <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
              <Field
                label="Angenommene Spieldauer ohne Messwerte (Minuten)"
                value={predDefault}
                onChange={setPredDefault}
                type="number"
              />
              <p className="text-xs text-slate-500">
                Gilt nur, solange eine Klasse noch keine drei gemessenen Spiele
                hat — solche Prognosen zeigt die Spielliste als „~hh:mm".
                Danach rechnet bts-light automatisch mit den echten Zeiten.
              </p>
            </div>
          )}
        </section>
      </Gruppe>

      <Gruppe id="aufruf">
        {/* Sprachansagen */}
        <section id="section-ansagen" className="flex flex-col gap-2 scroll-mt-24">
          <SectionHeader icon={Volume2}>Ansagen</SectionHeader>
          <p className="text-xs text-slate-500">
            Das ganze Ansage-Modul: sagt jedes Spiel an, das in BTP auf ein Feld
            gezogen wird (Gong, Feld, Disziplin, Paarung). Hier wird das Modul nur
            <strong> an- oder ausgeschaltet</strong> — ist es aus, gibt es keine
            Ansagen (auch keine Freitext-Ansagen).
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={annEnabled}
              onChange={(e) => setAnnEnabled(e.currentTarget.checked)}
            />
            Ansagen aktivieren
          </label>
          {annEnabled && (
            <p className="text-xs text-slate-500">
              Sprache, Stimmen, Tempo, Gong, Aussprache-Korrekturen, Azure und die
              Halle stellst du auf der Seite <strong>„Ansagen"</strong> ein
              (Menüpunkt links).
            </p>
          )}
        </section>

        {/* Aufruf-Timer (1./2./3. Aufruf) */}
        <section className="flex flex-col gap-2">
          <SectionHeader icon={Timer}>Aufruf-Timer</SectionHeader>
          <p className="text-xs text-slate-500">
            Der Aufruf aufs Feld ist der <strong>1. Aufruf</strong>. bts-light
            zeigt dann je belegtem Feld eine hochzählende Uhr und meldet ab den
            eingestellten Minuten den <strong>2.</strong> und{" "}
            <strong>3./letzten</strong> Aufruf als fällig.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={ctEnabled}
              onChange={(e) => setCtEnabled(e.currentTarget.checked)}
            />
            Aufruf-Timer aktivieren
          </label>

          {ctEnabled && (
            <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
              <Field
                label="2. Aufruf nach (Minuten)"
                value={ctSecond}
                onChange={setCtSecond}
                type="number"
              />
              <Field
                label="3./letzter Aufruf nach (Minuten)"
                value={ctThird}
                onChange={setCtThird}
                type="number"
              />
              <p className="text-xs text-slate-500">
                Minuten ab dem 1. Aufruf. Beispiel: 2 und 4 → der 2. Aufruf wird
                nach 2 Minuten fällig, der letzte nach 4.
              </p>
              {Number(ctThird) <= Number(ctSecond) && (
                <p className="flex items-start gap-1.5 text-xs text-amber-700">
                  <X size={14} className="mt-0.5 shrink-0" />
                  Der 3. Aufruf sollte nach dem 2. liegen — beim Speichern wird er
                  sonst automatisch angehoben.
                </p>
              )}
            </div>
          )}

          {/* Bewusst außerhalb des Schalters oben: Die Einfärbung ist eine
              Anzeige, kein Aufruf-Automatismus — sie hilft auch Turnieren, die
              ohne Aufruf-Timer arbeiten. */}
          <div className="mt-2 flex flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4">
            <Field
              label="Feld färbt sich rot, wenn nach (Minuten) noch kein Punkt gefallen ist"
              value={ctNotStarted}
              onChange={setCtNotStarted}
              type="number"
            />
            <p className="text-xs text-slate-500">
              Gilt für die <strong>Turnierleitungs-Oberfläche</strong>: Dort ist
              jedes Feld nach seinem Zustand eingefärbt — aufgerufen, überfällig,
              im Spiel, beendet. „Überfällig" heißt: aufgerufen, aber nach dieser
              Zeit ist noch kein einziger Punkt gefallen.
            </p>
          </div>
        </section>

        {/* Meetingpoint (Spec meetingpoint-spielbereit) */}
        <section id="section-meetingpoint" className="flex flex-col gap-2 scroll-mt-24">
          <SectionHeader icon={MapPin}>Meetingpoint</SectionHeader>
          <p className="text-xs text-slate-500">
            Zum Meetingpoint gerufene Partien checken sich an einem Tablet oder
            Touch-Bildschirm einzeln ein. Adresse und QR-Code je Halle stehen
            danach unter Tablets → QR-Codes.
            Die Turnierleitung sieht, wer da ist, und bringt spielbereite Partien
            aufs Feld. Der Zähltafelbediener checkt nicht ein.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={mpEnabled}
              onChange={(e) => setMpEnabled(e.currentTarget.checked)}
            />
            Meetingpoint verwenden
          </label>
          {mpEnabled && (
            <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={mpRequireUmpire}
                  onChange={(e) => setMpRequireUmpire(e.currentTarget.checked)}
                />
                Schiedsrichter muss für „spielbereit“ eingecheckt sein
              </label>
              <p className="text-xs text-slate-500">
                Gilt nur mit Schiedsrichtern und Rotation: Eine gerufene Partie
                bekommt dann schon beim Aufruf vorläufig einen freien
                Schiedsrichter. Fehlen Schiedsrichter, lässt sich eine Partie
                einzeln auf „ohne Schiedsrichter“ setzen.
              </p>
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={mpStrict}
                  onChange={(e) => setMpStrict(e.currentTarget.checked)}
                />
                Automatische Feldvergabe nur für spielbereite Partien
              </label>
              <p className="text-xs text-slate-500">
                Dann bekommen nur eingecheckte Partien automatisch ein Feld —
                Spiele, die niemand zum Meetingpoint ruft, bleiben liegen. Von
                Hand lässt sich weiterhin jedes Spiel vergeben. Steht ein Feld
                frei, ohne dass eine Partie bereit ist, warnt die
                Turnierleitungs-Seite.
              </p>
              <label className="flex items-center gap-2 text-sm text-slate-600">
                Partien automatisch zum Meetingpoint rufen
                <select
                  value={mpMode}
                  onChange={(e) => setMpMode(e.currentTarget.value as AutoCallMode)}
                  className="rounded-md border border-slate-300 px-2 py-1 text-sm"
                >
                  <option value="aus">aus</option>
                  <option value="fest">feste Anzahl je Halle</option>
                  <option value="restzeit">nach Restzeit der laufenden Spiele</option>
                </select>
              </label>
              {mpMode !== "aus" && (
                <div className="flex flex-wrap gap-x-5 gap-y-2 pl-1">
                  {mpMode === "fest" && (
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  Partien je Halle
                  <input
                    type="number"
                    min={0}
                    value={mpFixed}
                    onChange={(e) => setMpFixed(e.currentTarget.value)}
                    className="w-16 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
                  )}
                  {mpMode === "restzeit" && (
                    <>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  Felder frei in (Min.)
                  <input
                    type="number"
                    min={0}
                    value={mpHorizon}
                    onChange={(e) => setMpHorizon(e.currentTarget.value)}
                    className="w-16 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  Puffer (Partien)
                  <input
                    type="number"
                    min={0}
                    value={mpBuffer}
                    onChange={(e) => setMpBuffer(e.currentTarget.value)}
                    className="w-16 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
                    </>
                  )}
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  höchstens je Halle
                  <input
                    type="number"
                    min={0}
                    value={mpCap}
                    onChange={(e) => setMpCap(e.currentTarget.value)}
                    className="w-16 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
                <label className="flex w-full items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={mpNurAngesetzt}
                    onChange={(e) => setMpNurAngesetzt(e.currentTarget.checked)}
                  />
                  Nur angesetzte Spiele automatisch rufen
                </label>
                </div>
              )}
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={mpWarn}
                  onChange={(e) => setMpWarn(e.currentTarget.checked)}
                />
                Warnung, wenn eine Partie nicht vollständig erscheint
              </label>
              {mpWarn && (
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  nach Minuten
                  <input
                    type="number"
                    min={0}
                    value={mpWarnMin}
                    onChange={(e) => setMpWarnMin(e.currentTarget.value)}
                    className="w-16 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
              )}
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={mpAnnounce}
                  onChange={(e) => setMpAnnounce(e.currentTarget.checked)}
                />
                Fehlende automatisch zum Meetingpoint ansagen (einmal)
              </label>
              {mpAnnounce && (
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  nach Minuten
                  <input
                    type="number"
                    min={0}
                    value={mpAnnounceMin}
                    onChange={(e) => setMpAnnounceMin(e.currentTarget.value)}
                    className="w-16 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
              )}
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={mpFieldCheck}
                  onChange={(e) => setMpFieldCheck(e.currentTarget.checked)}
                />
                Anwesenheit zusätzlich am Zähl-Tablet bestätigen lassen
              </label>
              <div className="flex flex-col gap-1">
                <span className="text-sm text-slate-600">
                  Zusatz in der Vorbereitungs-Ansage
                </span>
                <p className="text-xs text-slate-500">
                  Wird am Ende jedes Aufrufs in die Vorbereitung gesprochen (auch
                  beim zweiten und dritten Aufruf). Hier lässt sich der Ort genauer
                  nennen, z. B. „Bitte zum Meetingpoint neben der Tribüne gehen.“
                  Leer lassen = kein Zusatz.
                </p>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <span className="w-16 shrink-0">Deutsch</span>
                  <input
                    type="text"
                    maxLength={200}
                    value={mpTextDe}
                    onChange={(e) => setMpTextDe(e.currentTarget.value)}
                    className="min-w-0 flex-1 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <span className="w-16 shrink-0">Englisch</span>
                  <input
                    type="text"
                    maxLength={200}
                    value={mpTextEn}
                    onChange={(e) => setMpTextEn(e.currentTarget.value)}
                    className="min-w-0 flex-1 rounded-md border border-slate-300 px-2 py-1 text-sm"
                  />
                </label>
                {(mpTextDe !== MP_ANSAGE_DE || mpTextEn !== MP_ANSAGE_EN) && (
                  <button
                    type="button"
                    onClick={() => {
                      setMpTextDe(MP_ANSAGE_DE);
                      setMpTextEn(MP_ANSAGE_EN);
                    }}
                    className="self-start text-xs text-sky-700 hover:underline"
                  >
                    Vorgabe wiederherstellen
                  </button>
                )}
              </div>
            </div>
          )}
        </section>
      </Gruppe>

      <Gruppe id="personal">
        {/* Schiedsrichter (SR/AR) */}
        <section id="section-schiedsrichter" className="flex flex-col gap-2 scroll-mt-24">
          <SectionHeader icon={Gavel}>Schiedsrichter</SectionHeader>
          <p className="text-xs text-slate-500">
            Für Turniere mit Schiedsrichtern: BTS Light übernimmt die
            Schiedsrichterliste aus BTP; jedem Spiel lassen sich Schiedsrichter
            (SR) und Aufschlagrichter (AR) zuweisen. Ausgeschaltet erscheint
            nirgends ein SR/AR-Element.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={offEnabled}
              onChange={(e) => setOffEnabled(e.currentTarget.checked)}
            />
            Mit Schiedsrichtern spielen
          </label>

          {offEnabled && (
            <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={offRotationSr}
                  onChange={(e) => setOffRotationSr(e.currentTarget.checked)}
                />
                Schiedsrichter automatisch rotieren
              </label>
              <label className="flex items-center gap-2 text-sm text-slate-600">
                <input
                  type="checkbox"
                  checked={offRotationAr}
                  onChange={(e) => setOffRotationAr(e.currentTarget.checked)}
                />
                Aufschlagrichter automatisch rotieren
              </label>
              <p className="text-xs text-slate-500">
                Die Rotation bestückt neu belegte Felder mit dem nächsten freien
                Schiedsrichter aus der Reihenfolge; pausierte, im Einsatz
                befindliche und Schiedsrichter mit Vereins-/Personen-Konflikt
                werden übersprungen.
              </p>
              <fieldset className="flex flex-col gap-1.5">
                <legend className="mb-1 text-sm font-medium text-slate-700">
                  Einteilungsprinzip
                </legend>
                {(
                  [
                    [
                      "abwechselnd",
                      "Abwechselnd",
                      "Eine Liste: Der erste Freie wird Schiedsrichter, der nächste Aufschlagrichter.",
                    ],
                    [
                      "rollenwechsel",
                      "Rollenwechsel",
                      "Eine Liste: Jeder bekommt den Dienst, den er im letzten Spiel nicht hatte.",
                    ],
                    [
                      "getrennt",
                      "Getrennte Listen",
                      "Eigene Reihenfolge für Schiedsrichter und für Aufschlagrichter.",
                    ],
                  ] as const
                ).map(([wert, titel, text]) => (
                  <label key={wert} className="flex items-start gap-2 text-sm text-slate-600">
                    <input
                      type="radio"
                      name="rotation-mode"
                      className="mt-1"
                      checked={offRotationMode === wert}
                      onChange={() => setOffRotationMode(wert)}
                    />
                    <span>
                      <span className="font-medium text-slate-700">{titel}</span>
                      <span className="block text-xs text-slate-500">{text}</span>
                    </span>
                  </label>
                ))}
                <p className="text-xs text-slate-500">
                  Wer nur Schiedsrichter oder nur Aufschlagrichter machen darf, stellst
                  du in der Schiedsrichter-Liste ein — die Automatik hält sich daran.
                </p>
                {offRotationMode !== "abwechselnd" && offRotationSr !== offRotationAr && (
                  <p className="flex items-start gap-1.5 text-xs text-amber-700">
                    <Info size={14} className="mt-0.5 shrink-0" />
                    {offRotationMode === "getrennt"
                      ? `Nur die ${offRotationSr ? "Schiedsrichter" : "Aufschlagrichter"}-Rotation ist an: Wer „nur ${offRotationSr ? "AR" : "SR"}" ist, wird nie automatisch eingesetzt.`
                      : "Nur eine Rotation ist an: Wer zuletzt diesen Dienst hatte, wird übersprungen, solange ein anderer frei ist."}
                  </p>
                )}
              </fieldset>
            </div>
          )}
        </section>

        {/* Zähltafelbediener */}
        <section className="flex flex-col gap-2">
          <SectionHeader icon={Users}>Zähltafelbediener</SectionHeader>
          <p className="text-xs text-slate-500">
            Wie im Original-BTS: der <strong>Verlierer</strong> eines regulär
            beendeten Spiels kommt in eine Warteschlange und ist als nächster
            Zähltafelbediener dran. Die Reihenfolge siehst und pflegst du in der
            Spielübersicht. (Walkover/Aufgabe erzeugen keinen Eintrag.)
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={skEnabled}
              onChange={(e) => setSkEnabled(e.currentTarget.checked)}
            />
            Zähltafelbediener-Warteschlange führen
          </label>
        </section>

        {/* Schiedsrichterzettel drucken (Spec schiedsrichterzettel-autodruck) */}
        <section
          id="section-zetteldruck"
          className="flex flex-col gap-2 scroll-mt-24"
        >
          <SectionHeader icon={Printer}>Schiedsrichterzettel</SectionHeader>
          <p className="text-xs text-slate-500">
            Zettel lassen sich jederzeit von Hand drucken — in der Spielübersicht
            und im Tab „In Vorbereitung". Zusätzlich kann BTS Light den Zettel
            selbsttätig ausdrucken — wenn ein Spiel auf ein Feld kommt oder
            schon beim Aufruf in die Vorbereitung.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={printAuto}
              onChange={(e) => setPrintAuto(e.currentTarget.checked)}
            />
            Zettel automatisch drucken
          </label>
          {/* Druckzeitpunkt (Spec zettel-druck-bei-aufruf, ADR 0082). Ohne
              Schiedsrichter-Betrieb gibt es nichts zu wählen. */}
          <fieldset
            disabled={!printAuto || !offEnabled}
            className="ml-6 flex flex-col gap-1 text-sm text-slate-600 disabled:opacity-50"
          >
            <legend className="mb-1">Drucken:</legend>
            <label className="flex items-center gap-2">
              <input
                type="radio"
                name="print-trigger"
                checked={printTrigger === "feldvergabe"}
                onChange={() => setPrintTrigger("feldvergabe")}
              />
              bei der Feldvergabe
            </label>
            <label className="flex items-start gap-2">
              <input
                type="radio"
                name="print-trigger"
                className="mt-1"
                checked={printTrigger === "aufruf"}
                onChange={() => setPrintTrigger("aufruf")}
              />
              <span>
                schon beim Aufruf in die Vorbereitung
                <span className="block text-xs text-slate-500">
                  Nachdruck, wenn sich der Schiedsrichter vor der Feldvergabe
                  ändert. Wird er entfernt, gibt es eine Warnung.
                </span>
              </span>
            </label>
          </fieldset>
          {printAuto && !offEnabled && (
            <p className="flex items-start gap-1.5 text-xs text-amber-700">
              <Info size={14} className="mt-0.5 shrink-0" />
              Gedruckt wird nur für Spiele, denen ein <strong>Schiedsrichter</strong>{" "}
              zugeordnet ist. Solange „Mit Schiedsrichtern spielen" oben aus ist,
              kennt BTS Light keinen — dann druckt die Automatik nie.
            </p>
          )}
          <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
            <label className="flex flex-col gap-1 text-sm text-slate-600">
              Drucker
              <select
                value={printerName}
                onChange={(e) => setPrinterName(e.currentTarget.value)}
                className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5
                           text-sm text-slate-700"
              >
                <option value="">Windows-Standarddrucker</option>
                {/* Ein früher eingestellter Drucker, den Windows gerade nicht
                    meldet (aus, abgezogen), bleibt wählbar — sonst fiele die
                    Einstellung beim nächsten Speichern still auf „Standard"
                    zurück. */}
                {(printers.includes(printerName) || printerName === ""
                  ? printers
                  : [printerName, ...printers]
                ).map((p) => (
                  <option key={p} value={p}>
                    {p}
                  </option>
                ))}
              </select>
            </label>
            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={() => {
                  setPrintProbe("läuft");
                  printerList()
                    .then((liste) => {
                      setPrinters(liste);
                      setPrintProbe(
                        liste.length > 0
                          ? `${liste.length} Drucker gefunden.`
                          : "Windows meldet keinen Drucker.",
                      );
                    })
                    .catch(() => setPrintProbe("Druckerliste nicht lesbar."));
                }}
                className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm
                           font-medium text-slate-700 hover:bg-slate-50"
              >
                Drucker suchen
              </button>
              {printProbe && (
                <span className="text-xs text-slate-500">{printProbe}</span>
              )}
            </div>
            <p className="text-xs text-slate-500">
              Der Zettel wird <strong>A4 quer</strong> gedruckt — das stellt BTS
              Light selbst ein. Gedruckt wird ohne Dialog auf dem Rechner, auf dem
              BTS Light läuft; ein Drucker in einer anderen Halle muss dort als
              Netzwerkdrucker eingerichtet sein.
            </p>
          </div>
        </section>
      </Gruppe>

      <Gruppe id="anzeigen">
        {/* Court-Monitor */}
        <section
          id="section-court-monitor"
          className="flex flex-col gap-2 scroll-mt-24"
        >
          <SectionHeader icon={Monitor}>Court-Monitor</SectionHeader>
          <p className="text-xs text-slate-500">
            TV-Anzeige am Spielfeld (Raspberry Pi): Werbung im Leerlauf, die
            Match-Ansicht sobald ein Spiel aufs Feld kommt. Die Monitor-Adressen
            stehen auf der Tablet-Spielzettel-Seite.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={cmEnabled}
              onChange={(e) => setCmEnabled(e.currentTarget.checked)}
            />
            Court-Monitor aktivieren
          </label>

          {cmEnabled && (
            <div className="mt-1 flex flex-col gap-4 rounded-xl border border-slate-200 bg-white p-4">
              {/* Werbebilder */}
              <div className="flex flex-col gap-2">
                <span className="text-sm font-medium text-slate-600">
                  Werbebilder
                </span>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmAds}
                    onChange={(e) => setCmAds(e.currentTarget.checked)}
                  />
                  Werbung im Leerlauf anzeigen
                </label>
                <p className="text-xs text-slate-500">
                  {cmAds
                    ? "Werden im Leerlauf nacheinander gezeigt – ein gemeinsamer Satz für alle Felder."
                    : "Aus: Ein freies Feld zeigt eine neutrale Leerlauf-Seite statt der Werbung."}
                </p>
                {ads.length > 0 && (
                  <ul className="flex flex-col gap-1">
                    {ads.map((ad, i) => (
                      <li
                        key={ad.file}
                        className="flex flex-col gap-1.5 rounded-lg border border-slate-200 px-2.5 py-1.5 text-sm"
                      >
                       <div className="flex items-center gap-2">
                        <input
                          type="text"
                          value={ad.label}
                          placeholder={`Werbebild ${i + 1}`}
                          maxLength={80}
                          onChange={(e) => {
                            // Optimistisch lokal anwenden, damit der Operator
                            // beim Tippen direkt sieht; auf Blur persistieren.
                            const v = e.currentTarget.value;
                            setAds((prev) =>
                              prev.map((a) =>
                                a.file === ad.file ? { ...a, label: v } : a,
                              ),
                            );
                          }}
                          onBlur={(e) => {
                            void setCourtAdLabel(
                              ad.file,
                              e.currentTarget.value.trim(),
                            );
                          }}
                          className="flex-1 min-w-0 rounded border border-transparent bg-transparent
                                     px-1.5 py-0.5 text-sm text-slate-700 placeholder:text-slate-400
                                     focus:border-slate-300 focus:bg-white focus:outline-none"
                        />
                        <label
                          className="flex flex-shrink-0 items-center gap-1 text-xs text-slate-500"
                          title="Auch klein in der oberen Leiste der Anzeigeseiten zeigen (neben dem Turnierlogo)"
                        >
                          <input
                            type="checkbox"
                            checked={ad.in_bar}
                            onChange={(e) => {
                              const on = e.currentTarget.checked;
                              setAds((prev) =>
                                prev.map((a) =>
                                  a.file === ad.file ? { ...a, in_bar: on } : a,
                                ),
                              );
                              void setCourtAdBar(ad.file, on);
                            }}
                          />
                          Leiste
                        </label>
                        <label
                          className="flex flex-shrink-0 items-center gap-1 text-xs text-slate-500"
                          title="In der Stream-Werbung (OBS) zeigen — ohne Häkchen erscheint das Bild nicht im Stream"
                        >
                          <input
                            type="checkbox"
                            checked={ad.in_stream}
                            onChange={(e) => {
                              const on = e.currentTarget.checked;
                              setAds((prev) =>
                                prev.map((a) =>
                                  a.file === ad.file ? { ...a, in_stream: on } : a,
                                ),
                              );
                              void setCourtAdStream(ad.file, on);
                            }}
                          />
                          Stream
                        </label>
                        <button
                          onClick={() => void deleteAd(ad.file)}
                          title="Werbebild entfernen"
                          className="rounded p-1 text-slate-400 transition-colors
                                     hover:bg-rose-50 hover:text-rose-600"
                        >
                          <Trash2 size={15} />
                        </button>
                       </div>
                       {/* Anzeige im Leerlauf-Vollbild (Spec
                           werbung-hintergrund-und-feld): Hintergrundfarbe und
                           Feldbezeichnung je Bild, daneben eine Vorschau — der
                           Turnierleiter soll das Ergebnis vor dem Turnier
                           sehen, nicht erst auf dem Hallenbildschirm. */}
                       <div className="flex flex-wrap items-center gap-3 pl-1 text-xs text-slate-500">
                         <label className="flex items-center gap-1.5" title="Hintergrund hinter diesem Bild im Leerlauf-Vollbild">
                           <input
                             type="color"
                             value={ad.bg || "#000000"}
                             onChange={(e) => {
                               // Nur lokal mitziehen: React bildet `onChange` auf
                               // das `input`-Ereignis ab, das WebView2 waehrend
                               // des Ziehens im Farbdialog fortlaufend feuert.
                               // Jeder Schreibvorgang waere ein volles
                               // Lesen-Aendern-Schreiben der Stil-Datei.
                               const farbe = e.currentTarget.value.toLowerCase();
                               setAds((prev) =>
                                 prev.map((a) =>
                                   a.file === ad.file ? { ...a, bg: farbe } : a,
                                 ),
                               );
                             }}
                             onBlur={(e) => {
                               // Persistiert wird beim Verlassen — wie beim
                               // Label-Feld daneben. Schlaegt es fehl, gewinnt
                               // die Platte: Der optimistische Stand wird
                               // zurueckgeholt, statt eine Farbe anzuzeigen,
                               // die nirgends steht.
                               const farbe = e.currentTarget.value.toLowerCase();
                               void setCourtAdStyle(ad.file, farbe, ad.show_court)
                                 .catch(() => void ladeAds());
                             }}
                             className="h-6 w-8 cursor-pointer rounded border border-slate-300 bg-white p-0.5"
                           />
                           Hintergrund
                         </label>
                         <label
                           className="flex items-center gap-1"
                           title="Feldbezeichnung über der Werbung zeigen — das Bild wird dafür etwas verkleinert"
                         >
                           <input
                             type="checkbox"
                             checked={ad.show_court}
                             onChange={(e) => {
                               const on = e.currentTarget.checked;
                               setAds((prev) =>
                                 prev.map((a) =>
                                   a.file === ad.file ? { ...a, show_court: on } : a,
                                 ),
                               );
                               void setCourtAdStyle(
                                 ad.file,
                                 ad.bg || "#000000",
                                 on,
                               ).catch(() => void ladeAds());
                             }}
                           />
                           Feld zeigen
                         </label>
                         <span
                           className="flex items-center rounded border border-slate-300 px-2 py-0.5"
                           style={{
                             backgroundColor: ad.bg || "#000000",
                             color: adSchriftfarbe(ad.bg || "#000000"),
                           }}
                           title="So sieht die Feldbezeichnung auf dieser Farbe aus"
                         >
                           {ad.show_court ? "Feld 3" : "Vorschau"}
                         </span>
                       </div>
                      </li>
                    ))}
                  </ul>
                )}
                <button
                  onClick={() => void pickAds()}
                  className="self-start rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                             text-slate-700 transition-colors hover:bg-slate-200"
                >
                  Werbebild hinzufügen …
                </button>
                {adError && <p className="text-xs text-rose-700">{adError}</p>}
              </div>

              {/* Wechsel-Intervall */}
              <label className="block">
                <span className="mb-1 block text-sm font-medium text-slate-600">
                  Wechsel-Intervall: {cmInterval} s
                </span>
                <input
                  type="range"
                  min={3}
                  max={30}
                  step={1}
                  value={cmInterval}
                  onChange={(e) => setCmInterval(Number(e.currentTarget.value))}
                  className="w-full"
                />
              </label>

              {/* Anzeige-Optionen */}
              <div className="flex flex-col gap-1.5">
                <span className="text-sm font-medium text-slate-600">
                  Anzeige
                </span>
                {/* Live-Vorschau: aktualisiert sich mit jeder Checkbox. */}
                <MonitorPreview
                  showDiscipline={cmDiscipline}
                  showRound={cmRound}
                  showMatchNumber={cmMatchNumber}
                  showTimer={cmTimer}
                  showMatchClock={cmMatchClock}
                />
                <p className="mb-1 text-xs text-slate-500">
                  Vorschau – ändert sich mit den Häkchen. Der Pausen-Countdown
                  erscheint am Monitor nur während einer Spielpause.
                </p>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmDiscipline}
                    onChange={(e) => setCmDiscipline(e.currentTarget.checked)}
                  />
                  Disziplin in der Kopfzeile
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmRound}
                    onChange={(e) => setCmRound(e.currentTarget.checked)}
                  />
                  Runde in der Fußzeile
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmMatchNumber}
                    onChange={(e) => setCmMatchNumber(e.currentTarget.checked)}
                  />
                  Spielnummer in der Fußzeile
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmMatchClock}
                    onChange={(e) => setCmMatchClock(e.currentTarget.checked)}
                  />
                  Spieldauer in der Kopfzeile (Stoppuhr)
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmTimer}
                    onChange={(e) => setCmTimer(e.currentTarget.checked)}
                  />
                  Pausen-Countdown (Retro-Klappanzeige)
                </label>
                {/* Plätze am Namen (ADR 0070): Die Anordnung gilt am
                    Feld-Monitor. Was kein Platz nutzt, verlässt den Server gar
                    nicht — auch Tafel, Übersicht und Kombi bekommen Nation
                    bzw. Verein nur, wenn hier ein Platz sie zeigt. Den Stil
                    wählt man je Monitor im Court-Monitor-Panel. */}
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <span className="w-36 shrink-0">Vor dem Namen</span>
                  <select
                    value={cmDavor}
                    onChange={(e) => setCmDavor(e.currentTarget.value as NamenDavor)}
                    className="min-w-0 flex-1 rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
                  >
                    <option value="flagge">Nation (Flagge)</option>
                    <option value="logo">Vereinslogo</option>
                    <option value="ohne">ohne</option>
                  </select>
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <span className="w-36 shrink-0">Unter dem Namen</span>
                  <select
                    value={cmDarunter}
                    onChange={(e) =>
                      setCmDarunter(e.currentTarget.value as NamenDarunter)
                    }
                    className="min-w-0 flex-1 rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
                  >
                    <option value="verein">Vereinsname</option>
                    <option value="nation">Nation (Text)</option>
                    <option value="ohne">ohne</option>
                  </select>
                </label>
                {/* Stream-Einblendung (OBS): eigenes Publikum, eigene Schalter —
                    unabhängig von den Plätzen am Feld-Monitor, serverseitig
                    gefiltert (ADR 0069/0070). */}
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmStreamNation}
                    onChange={(e) => setCmStreamNation(e.currentTarget.checked)}
                  />
                  Stream-Einblendung: Flagge zeigen
                </label>
                <label className="flex items-center gap-2 text-sm text-slate-600">
                  <input
                    type="checkbox"
                    checked={cmStreamVerein}
                    onChange={(e) => setCmStreamVerein(e.currentTarget.checked)}
                  />
                  Stream-Einblendung: Verein zeigen
                </label>
              </div>
            </div>
          )}
        </section>

        {/* Vereins-Anzeige (turnierweit, TL-Web + Tablet) */}
        <section
          id="section-vereine"
          className="flex flex-col gap-2 scroll-mt-24"
        >
          <SectionHeader icon={Image}>Vereine anzeigen</SectionHeader>
          <p className="text-xs text-slate-500">
            Zeigt in der <strong>Turnierleitungssicht</strong> und auf dem{" "}
            <strong>Tablet-Spielzettel</strong> optional den Verein zu jedem
            Spieler. Gilt <strong>turnierweit</strong> für alle Geräte, nicht je
            Gerät. Standardmäßig aus. Die Tablets übernehmen die Änderung beim
            nächsten Neuladen.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={showClubNames}
              onChange={(e) => setShowClubNames(e.currentTarget.checked)}
            />
            Vereinsnamen anzeigen
          </label>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={showClubLogos}
              onChange={(e) => setShowClubLogos(e.currentTarget.checked)}
            />
            Vereinslogos anzeigen
          </label>
          <p className="text-xs text-slate-500">
            Die Logos kommen aus dem badhub-Bestand (wie auf der Siegerliste). Zu
            einem Verein ohne hinterlegtes Logo bleibt die Zeile ohne Wappen.
          </p>
        </section>

        {/* Ballzähler am Zähl-Tablet (Spec tablet-ballzaehler) */}
        <section
          id="section-ballzaehler"
          className="flex flex-col gap-2 scroll-mt-24"
        >
          <SectionHeader icon={Target}>Ballzähler</SectionHeader>
          <p className="text-xs text-slate-500">
            Am <strong>Zähl-Tablet</strong> erscheint in der Kopfzeile ein
            Zähler für die verbrauchten Bälle. Die Zahl geht mit dem Ergebnis
            nach <strong>BTP</strong>; die Turnierleitungssicht zeigt sie und
            lässt sie beim Eintragen oder Korrigieren eines Ergebnisses
            angeben. Standardmäßig aus. Die Tablets übernehmen die Änderung
            mit der nächsten Spielzuweisung.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={shuttleCounter}
              onChange={(e) => setShuttleCounter(e.currentTarget.checked)}
            />
            Bälle am Tablet zählen
          </label>
        </section>

        {/* Behandlungspause (Spec verletzungsunterbrechung, ADR 0095) */}
        <section
          id="section-behandlungspause"
          className="flex flex-col gap-2 scroll-mt-24"
        >
          <SectionHeader icon={Stethoscope}>Behandlungspause</SectionHeader>
          <p className="text-xs text-slate-500">
            Nach ✚ am <strong>Zähl-Tablet</strong> zählt eine Uhr die
            Behandlung hoch. Nach der <strong>Richtzeit</strong> wird sie rot
            und zeigt „Richtzeit überschritten", ebenso das Badge in der
            Turnierleitungssicht. Die Richtzeit ist eine Turnier-Vorgabe, keine
            Regel: Die Uhr zählt weiter, die Pause endet nur mit
            „Weiterspielen". Die Tablets übernehmen die Änderung mit der
            nächsten Spielzuweisung.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            Richtzeit
            <input
              type="number"
              min={1}
              max={30}
              step={1}
              value={richtzeitMin}
              onChange={(e) => setRichtzeitMin(e.currentTarget.value)}
              className="w-20 rounded-lg border border-slate-300 px-2 py-1 text-sm"
            />
            Minuten
            {richtzeitMin.trim() !== "" &&
              (Number(richtzeitMin) < 1 || Number(richtzeitMin) > 30) && (
                <span className="text-xs text-amber-700">1 bis 30 — wird angepasst</span>
              )}
          </label>
        </section>

        {/* Hallen-Check-In (ADR 0009). Die id ist der Sprungpunkt aus dem
            ausgegrauten Menüpunkt „Check-In" in der Seitenleiste. */}
        <section id="section-check-in" className="flex flex-col gap-2 scroll-mt-24">
          <SectionHeader icon={Users}>Hallen-Check-In</SectionHeader>
          <p className="text-xs text-slate-500">
            Spieler bestätigen vor Beginn ihrer Spielklasse über eine Webseite
            selbst, dass sie in der Halle sind — du siehst dann schon vor der
            Auslosung, wer fehlt. Die Adresse verteilst du per QR-Aushang in der
            Halle. Braucht Internet; ohne Verbindung läuft das Turnier
            unverändert weiter.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <input
              type="checkbox"
              checked={ciEnabled}
              onChange={(e) => setCiEnabled(e.currentTarget.checked)}
            />
            Hallen-Check-In aktivieren
          </label>

          {ciEnabled && (
            <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4">
              <p className="text-xs text-slate-500">
                Die Turnier-Kennung kommt aus Abschnitt „1 · Liveticker-Ziel".
              </p>

              <label className="flex flex-col gap-1 text-sm text-slate-600">
                <span>Namen in der „Es fehlen noch"-Ansage</span>
                <input
                  type="number"
                  min={0}
                  max={50}
                  className="w-24 rounded-lg border border-slate-300 px-3 py-2"
                  value={ciMissingMax}
                  onChange={(e) => setCiMissingMax(e.currentTarget.value)}
                />
                <span className="text-xs text-slate-500">
                  Bis zu so vielen fehlenden Spielern werden die Namen
                  vorgelesen. Darüber sagt die Ansage nur die Anzahl — sonst
                  läuft sie kurz nach Öffnung des Check-Ins minutenlang.
                </span>
              </label>
            </div>
          )}
        </section>
      </Gruppe>

      <Gruppe id="diagnose">
        {/* Diagnose */}
        <section className="flex flex-col gap-2">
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
            <Check size={16} /> Gespeichert – Liveticker neu gestartet.
          </p>
        )}

        <button
          onClick={saveAndStart}
          disabled={!canSave || saving}
          className="rounded-lg bg-slate-800 px-4 py-2.5 text-sm font-medium text-white
                     transition-colors hover:bg-slate-900 disabled:opacity-50"
        >
          {saving
            ? isSettings
              ? "Wird gespeichert …"
              : "Wird gestartet …"
            : isSettings
              ? "Speichern"
              : "Speichern & Liveticker starten"}
        </button>
      </div>
    </main>
  );
}
