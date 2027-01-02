import { useEffect, useState } from "react";
import {
  Check,
  Cloud,
  Copy,
  ExternalLink,
  Eye,
  EyeOff,
  Globe,
  Info,
  LayoutGrid,
  Power,
  RefreshCw,
  Search,
  Tv,
  Wifi,
  X,
} from "lucide-react";
import {
  assignMonitor,
  forgetMonitorDevice,
  listCourtAds,
  monitorCommand,
  monitorComboDirs,
  punktspielBegegnungen,
  monitorDevices,
  monitorTvSet,
  monitorTvStatus,
  openExternal,
  setMonitorHall,
  tabletOverview,
  type TvSicht,
} from "../api";
import { HallFilter } from "../components/HallFilter";
import { linkMitGuid } from "../io/liveLink.mjs";
import { stilAusWert, zielMitStil, type Stil } from "../io/monitorStil.mjs";
import { MAX_FELDER } from "../io/streamAnsicht.mjs";
import {
  streamLink,
  streamWerbungLink,
  type StreamWerbungOptionen,
} from "../io/streamLink.mjs";
import { wirksameTurnierGuid } from "../tournamentGuid";
import { MonitoreEinschalten } from "../components/MonitoreEinschalten";
import { MonitorAbschnitt } from "./einstellungen/MonitorAbschnitt";
import { useTeilSpeichern } from "./einstellungen/teilSpeichern";
import type {
  AppConfig,
  ComboDirView,
  CourtAd,
  CourtOverview,
  MonitorDeviceInfo,
  MonitorTarget,
  TabletInfo,
  PunktspielBegegnung,
} from "../types";

// ─── String ↔ MonitorTarget-Konvertierung fürs <select> ──────────────────
// <option value="…"> muss ein String sein. Schlüssel:
//   ""                       → keine Zuweisung
//   "court:<id>"             → MonitorTarget::Court { court_id }
//   "tafel:<id>"             → MonitorTarget::CourtTafel { court_id }
//   "info_overview"          → MonitorTarget::InfoOverview (alle Hallen)
//   "info_overview:<halle>"  → InfoOverview, fest auf eine Halle
//   "info_preparation"       → MonitorTarget::InfoPreparation
//   "info_begegnung"         → MonitorTarget::InfoBegegnung (nur Punktspiel)
//   "info_begegnung_nr:<n>"  → InfoBegegnungNr (Hallenspieltag, ADR 0110)
//   "info_begegnungen:<n>,<m>" → InfoBegegnungen (zwei nebeneinander)
//   "info_spieltag"          → InfoSpieltag (alle Begegnungen kompakt)
//   "info_winners"           → MonitorTarget::InfoWinners (ganzes Podium)
//   "info_winners:1|2|3"     → InfoWinners, nur dieser Rang (ein TV je Platz)
//   "ad_rotation"            → MonitorTarget::AdRotation
//   "ad_single:<dateiname>"  → MonitorTarget::AdSingle { file }
//   "combo:1,2,3"            → MonitorTarget::CourtCombo { court_ids }
//   "__combo_edit__"         → öffnet den Kombi-Dialog (kein echtes Target)
//   "info_spielfolge"        → MonitorTarget::InfoSpielfolge (alle Hallen)
//   "info_spielfolge:<halle>"→ InfoSpielfolge, fest auf eine Halle
//                              (Anordnung/Anzahl: eigene Felder daneben)

function targetToValue(t: MonitorTarget | null): string {
  if (!t) return "";
  if (t.kind === "court") return `court:${t.court_id}`;
  if (t.kind === "court_tafel") return `tafel:${t.court_id}`;
  if (t.kind === "info_overview" && t.hall) return `info_overview:${t.hall}`;
  if (t.kind === "info_winners" && t.rank) return `info_winners:${t.rank}`;
  if (t.kind === "ad_single") return `ad_single:${t.file}`;
  if (t.kind === "court_combo") return `combo:${t.court_ids.join(",")}`;
  if (t.kind === "info_spielfolge" && t.hall) return `info_spielfolge:${t.hall}`;
  if (t.kind === "info_begegnung_nr") return `info_begegnung_nr:${t.position}`;
  if (t.kind === "info_begegnungen") return `info_begegnungen:${t.positionen.join(",")}`;
  return t.kind;
}

function valueToTarget(v: string): MonitorTarget | null {
  if (v === "") return null;
  if (v === "info_overview") return { kind: "info_overview" };
  if (v.startsWith("info_overview:")) {
    const hall = v.slice("info_overview:".length);
    if (hall.length > 0) return { kind: "info_overview", hall };
  }
  if (v === "info_preparation") return { kind: "info_preparation" };
  if (v === "info_begegnung") return { kind: "info_begegnung" };
  if (v === "info_spieltag") return { kind: "info_spieltag" };
  if (v.startsWith("info_begegnung_nr:")) {
    const position = Number(v.slice("info_begegnung_nr:".length));
    if (position >= 1 && position <= 4) return { kind: "info_begegnung_nr", position };
  }
  if (v.startsWith("info_begegnungen:")) {
    const positionen = v
      .slice("info_begegnungen:".length)
      .split(",")
      .map((x) => Number(x))
      .filter((n) => n >= 1 && n <= 4);
    if (positionen.length > 0) return { kind: "info_begegnungen", positionen };
  }
  if (v === "info_spielfolge") return { kind: "info_spielfolge" };
  if (v.startsWith("info_spielfolge:")) {
    const hall = v.slice("info_spielfolge:".length);
    if (hall.length > 0) return { kind: "info_spielfolge", hall };
  }
  if (v === "info_winners") return { kind: "info_winners" };
  if (v.startsWith("info_winners:")) {
    const rank = Number(v.slice("info_winners:".length));
    if (rank === 1 || rank === 2 || rank === 3) return { kind: "info_winners", rank };
  }
  if (v === "ad_rotation") return { kind: "ad_rotation" };
  if (v.startsWith("court:")) {
    const id = Number(v.slice("court:".length));
    if (Number.isFinite(id)) return { kind: "court", court_id: id };
  }
  if (v.startsWith("tafel:")) {
    const id = Number(v.slice("tafel:".length));
    if (Number.isFinite(id)) return { kind: "court_tafel", court_id: id };
  }
  if (v.startsWith("ad_single:")) {
    const file = v.slice("ad_single:".length);
    if (file.length > 0) return { kind: "ad_single", file };
  }
  if (v.startsWith("combo:")) {
    const ids = v
      .slice("combo:".length)
      .split(",")
      .map((s) => Number(s))
      .filter((n) => Number.isFinite(n));
    if (ids.length > 0) return { kind: "court_combo", court_ids: ids };
  }
  return null;
}

/** Feste Adressen der Begegnungs-Ansichten: mit einer Begegnung nur
 *  `/info/begegnung`, im Hallenspieltag (ADR 0110) je Begegnung, je Paar
 *  und „alle kompakt“. */
export function spieltagPfade(
  begegnungen: PunktspielBegegnung[],
): { pfad: string; text: string }[] {
  if (begegnungen.length < 2) return [{ pfad: "/info/begegnung", text: "Begegnung" }];
  const pfade = begegnungen.map((b) => ({
    pfad: `/info/begegnung/${b.position}`,
    text: `Begegnung ${b.position} – ${b.name}`,
  }));
  begegnungen.forEach((a, i) =>
    begegnungen.slice(i + 1).forEach((b) =>
      pfade.push({
        pfad: `/info/begegnungen/${a.position},${b.position}`,
        text: `Begegnungen ${a.position} + ${b.position} nebeneinander`,
      }),
    ),
  );
  pfade.push({ pfad: "/info/spieltag", text: "Alle Begegnungen kompakt" });
  return pfade;
}

/** Anzeigen, die der Slave-PC selbst zuweisen darf (ADR 0112). */
const FERNE_ZIELE = new Set<MonitorTarget["kind"]>([
  "court",
  "court_tafel",
  "court_combo",
  "info_overview",
  "info_preparation",
  "ad_rotation",
]);

// ─── Spielfolge-Anzeige (Spec spielfolge-anzeige) ────────────────────────
const SPIELFOLGE_ANZAHL_STANDARD = 19;
const SPIELFOLGE_ANZAHL_MAX = 60;
const SPIELFOLGE_ANORDNUNGEN: { wert: string; text: string }[] = [
  { wert: "oben", text: "Laufende oben, Warteliste darunter" },
  { wert: "spalten", text: "Zwei Spalten" },
  { wert: "liste", text: "Eine durchgehende Liste" },
];

// ─── Monitor-Stile (ADR 0068) ────────────────────────────────────────────
// Beschriftungen stehen im Handbuch (docs/court-monitor.md, pruef-Anker).
const STIL_OPTIONEN: { wert: Stil; text: string }[] = [
  { wert: "standard", text: "Standard" },
  { wert: "international", text: "International" },
  { wert: "riesen", text: "Riesen-Stand" },
  { wert: "spieler", text: "Nur Spieler" },
  { wert: "hell", text: "Hell" },
  { wert: "stand", text: "Nur Stand" },
];

// ─── Sortier-/Gruppier-Logik der Geräteliste ────────────────────────────
// Eine fertig sortierte Anzeige-Struktur: Online-Block (ggf. nach Hallen
// unterteilt) + Offline-Block unter einer Trennlinie. Innerhalb jeder
// Sektion ist nach Typ + Feldnummer sortiert.

interface DeviceGroup {
  /** Hallenname; leer wenn keine/Einzelhalle bzw. Info-/unzugewiesene Geräte. */
  hall: string;
  devices: MonitorDeviceInfo[];
}
interface GroupedDevices {
  online: DeviceGroup[];
  offline: DeviceGroup[];
  /** Hallennamen anzeigen? Nur bei ≥2 distinkten, nicht-leeren Hallen. */
  showHalls: boolean;
}

/** Typ-Rang fürs Sortieren: Feld < Kombi < Info/Werbung < unzugewiesen. */
function targetRank(t: MonitorTarget | null): number {
  if (!t) return 3;
  if (t.kind === "court" || t.kind === "court_tafel") return 0;
  if (t.kind === "court_combo") return 1;
  return 2; // info_overview / info_preparation / ad_*
}

/** Feld-Sortierschlüssel: numerischer Anteil des Feldnamens (Feld 1 zuerst);
 *  ohne Zahl ans Ende. */
function fieldSortKey(name: string | null): number {
  if (!name) return Number.MAX_SAFE_INTEGER;
  const m = name.match(/\d+/);
  return m ? parseInt(m[0], 10) : Number.MAX_SAFE_INTEGER;
}

function groupDevicesForDisplay(
  devices: MonitorDeviceInfo[],
  courts: CourtOverview[],
): GroupedDevices {
  const courtById = new Map(courts.map((c) => [c.court_id, c]));
  // Halle eines Geräts: explizit gewählte Halle hat Vorrang; sonst aus dem
  // zugewiesenen Feld abgeleitet. Info-/Werbe-/Kombi-/unzugewiesene Geräte
  // ohne explizite Wahl haben keine eindeutige Halle.
  const hallOf = (d: MonitorDeviceInfo): string => {
    if (d.hall) return d.hall;
    const cid =
      d.target?.kind === "court"
        ? d.target.court_id
        : d.courtId !== null
          ? d.courtId
          : null;
    if (cid === null) return "";
    return courtById.get(cid)?.location ?? "";
  };

  const distinctHalls = new Set(
    devices.map(hallOf).filter((h) => h !== ""),
  );
  const showHalls = distinctHalls.size >= 2;

  const sortWithin = (a: MonitorDeviceInfo, b: MonitorDeviceInfo): number => {
    const r = targetRank(a.target) - targetRank(b.target);
    if (r !== 0) return r;
    const f = fieldSortKey(a.court) - fieldSortKey(b.court);
    if (f !== 0) return f;
    return a.code.localeCompare(b.code);
  };

  const buildGroups = (list: MonitorDeviceInfo[]): DeviceGroup[] => {
    if (!showHalls) {
      return list.length ? [{ hall: "", devices: [...list].sort(sortWithin) }] : [];
    }
    // Nach Halle bündeln; Geräte ohne Halle (Info/Kombi/unzugewiesen)
    // landen in einer Rest-Gruppe am Ende.
    const byHall = new Map<string, MonitorDeviceInfo[]>();
    for (const d of list) {
      const h = hallOf(d);
      if (!byHall.has(h)) byHall.set(h, []);
      byHall.get(h)!.push(d);
    }
    const halls = [...byHall.keys()].sort((a, b) => {
      if (a === "") return 1; // Rest-Gruppe ans Ende
      if (b === "") return -1;
      return a.localeCompare(b, "de");
    });
    return halls.map((h) => ({ hall: h, devices: byHall.get(h)!.sort(sortWithin) }));
  };

  return {
    online: buildGroups(devices.filter((d) => d.online)),
    offline: buildGroups(devices.filter((d) => !d.online)),
    showHalls,
  };
}

/**
 * Court-Monitore-Seite: oben die eine Einrichtungs-Adresse für alle
 * Raspberry Pis, darunter die Geräteliste mit Online-Status, Feld-
 * Zuweisung und Fernbefehlen. Pollt im 2-s-Takt.
 */
export function CourtMonitorPanel({
  config,
  onConfigSaved,
}: {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
}) {
  const [devices, setDevices] = useState<MonitorDeviceInfo[]>([]);
  const [info, setInfo] = useState<TabletInfo | null>(null);
  // Begegnungen des Hallenspieltags (ADR 0110) — leer ohne Punktspiel.
  const [begegnungen, setBegegnungen] = useState<PunktspielBegegnung[]>([]);
  // Werbebild-Liste fuer das "Werbung"-optgroup. Polling im selben Takt
  // wie die Geraeteliste, damit das Dropdown sich live aktualisiert,
  // wenn der Operator parallel in den Einstellungen ein Bild
  // hinzufuegt oder entfernt.
  const [ads, setAds] = useState<CourtAd[]>([]);
  // Hallen-Filter: null = alle Hallen.
  const [hallFilter, setHallFilter] = useState<string | null>(null);
  // Offline-Geräte ausblenden (nur aus der Ansicht – Zuweisungen bleiben).
  const [hideOffline, setHideOffline] = useState(false);
  // Fernseher der Pi-Monitore (HDMI-CEC): Geräte-ID → Zustand. Nur Pis, deren
  // CEC-Dienst sich gerade meldet — sonst gibt es nichts zu schalten.
  const [tvs, setTvs] = useState<Record<string, TvSicht>>({});
  // Rückfrage vor „Alle TVs aus" (in der Seite, kein natives Fenster).
  const [alleAusFragt, setAlleAusFragt] = useState(false);
  // Eben geschaltete Fernseher: Geräte-ID → gewünschter Zustand + Frist. Der
  // Pi holt den Befehl erst bei seiner nächsten Abfrage; bis der Fernseher
  // ihn meldet (oder die Frist abläuft), zeigt der Knopf „wird geschaltet".
  const [tvUnterwegs, setTvUnterwegs] = useState<
    Record<string, { an: boolean; bis: number }>
  >({});
  // Kombi-Ausrichtung je Gerät + zuletzt gewählte als Vorbelegung (ADR 0049).
  const [comboDirs, setComboDirs] = useState<ComboDirView>({
    devices: {},
    last: false,
  });

  useEffect(() => {
    let active = true;
    const tick = () => {
      monitorDevices()
        .then((d) => {
          if (active) setDevices(d);
        })
        .catch(() => {});
      monitorTvStatus()
        .then((t) => {
          if (active) setTvs(t);
        })
        .catch(() => {});
      tabletOverview()
        .then((i) => {
          if (active) setInfo(i);
        })
        .catch(() => {});
      listCourtAds()
        .then((a) => {
          if (active) setAds(a);
        })
        .catch(() => {});
      monitorComboDirs()
        .then((c) => {
          if (active) setComboDirs(c);
        })
        .catch(() => {});
      punktspielBegegnungen()
        .then((b) => {
          if (active) setBegegnungen(b);
        })
        .catch(() => {});
    };
    tick();
    const id = setInterval(tick, 2000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, []);

  // LAN und Cloud sind unabhängig schaltbar – im Doppelmodus beide aktiv.
  const lanEnabled = info?.lan_enabled ?? true;
  const cloudEnabled = info?.cloud_enabled ?? false;
  const cloudOnly = cloudEnabled && !lanEnabled;
  const bothModes = lanEnabled && cloudEnabled;
  // Im LAN-Pfad der feste mDNS-Name (muss zu MDNS_HOST + TABLET_PORT im
  // Rust-Kern passen) – so braucht es keine feste IP. Die IP-Adresse dient
  // nur als Rückfall, falls der Name im Netz nicht aufgelöst wird.
  const lanMonitorUrl = "http://bts-light.local:8088/monitor";
  const cloudMonitorUrl = `${info?.relay_base ?? ""}/monitor`;
  const fallbackUrl =
    lanEnabled && info?.server_host ? `http://${info.server_host}/monitor` : "";
  // Felder mit Identität (CourtID) und Anzeigename – die Zuweisung nutzt
  // die CourtID, das <select> zeigt den Namen.
  const courts: CourtOverview[] = info?.courts ?? [];

  // Geräte für die Anzeige sortieren + gruppieren:
  //  - online zuerst, offline darunter (Trennlinie)
  //  - je Block nach Halle gruppiert (nur wenn ≥2 Hallen)
  //  - innerhalb: Felder (nach Feld-Nr.) → Kombi-Felder → Info/Werbung →
  //    unzugewiesen
  const grouped = groupDevicesForDisplay(devices, courts);
  // Alle Hallen des Turniers (für Filter + Zuweisungs-Dropdown), aus den
  // Feld-Standorten. Erst ab 2 Hallen relevant.
  const allHalls = [
    ...new Set(courts.map((c) => c.location).filter((l) => l !== "")),
  ].sort((a, b) => a.localeCompare(b, "de"));

  // ── Court-Übersicht (Hallen-Display) ────────────────────────────────────
  // Online-Ansicht = öffentlicher badhub-Liveticker (übers Internet teilbar),
  // aus dem konfigurierten Verband (live_url) + display=monitor. badhub/live
  // unterstützt denselben ?halle=-Filter wie die lokale Übersicht → je Halle
  // ein eigener Online-Link. Pro-Halle lokal = bts-light-Übersicht je Halle.
  const liveUrl = (config.badhub.live_url || "").trim();
  // Turnier-GUID VOR display=/halle= anhängen (ADR 0054, I3) — sonst zeigt
  // der Online-Link bei zwei parallelen Turnieren desselben Verbands auf den
  // falschen Stand, weil badhub sonst nur den Verbands-Schlüssel kennt.
  // Bei Quelle badhub die GUID der Kopplung (wie der Liveticker-Push).
  const guid = wirksameTurnierGuid(config);
  const liveUrlMitGuid = linkMitGuid(liveUrl, guid);
  const onlineOverviewUrl = liveUrlMitGuid
    ? liveUrlMitGuid + (liveUrlMitGuid.includes("?") ? "&" : "?") + "display=monitor"
    : "";
  const onlineHallUrl = (hall: string) =>
    `${onlineOverviewUrl}&halle=${encodeURIComponent(hall)}`;
  const overviewLan = "http://bts-light.local:8088/info/overview";
  const overviewPreview = "http://localhost:8088/info/overview";
  const hallOverviewUrl = (hall: string) =>
    `${overviewLan}?halle=${encodeURIComponent(hall)}`;
  const hallPreviewUrl = (hall: string) =>
    `${overviewPreview}?halle=${encodeURIComponent(hall)}`;
  // Bei aktivem Hallen-Filter nur die passende Hallen-Gruppe zeigen.
  const byFilter = (groups: typeof grouped.online) =>
    hallFilter === null ? groups : groups.filter((g) => g.hall === hallFilter);
  const showOnline = byFilter(grouped.online);
  const showOffline = byFilter(grouped.offline);

  // Schaltbare Fernseher der gerade gezeigten Geräte (Hallen-Filter gilt).
  // Mit „Offline ausblenden" zählen die versteckten Geräte nicht mit – „alle"
  // heißt: alle, die man gerade sieht.
  const schaltbareTvs = (hideOffline ? showOnline : [...showOnline, ...showOffline])
    .flatMap((g) => g.devices)
    .map((d) => d.id)
    .filter((id) => tvs[id] !== undefined);

  async function schalteTvs(ids: string[], an: boolean) {
    try {
      await monitorTvSet(ids, an);
      const bis = Date.now() + 20_000;
      setTvUnterwegs((alt) => {
        const neu = { ...alt };
        for (const id of ids) neu[id] = { an, bis };
        return neu;
      });
      setTvs(await monitorTvStatus());
    } catch {
      // Der nächste Takt zeigt den wahren Stand.
    }
  }

  async function refresh() {
    try {
      setDevices(await monitorDevices());
      setComboDirs(await monitorComboDirs());
    } catch {
      /* ignorieren – nächster Poll versucht es erneut */
    }
  }

  async function setHall(deviceId: string, hall: string | null) {
    try {
      await setMonitorHall(deviceId, hall);
      await refresh();
    } catch {
      /* ignorieren */
    }
  }

  async function assign(
    deviceId: string,
    target: MonitorTarget | null,
    comboVertical?: boolean,
  ) {
    try {
      await assignMonitor(deviceId, target, comboVertical);
      await refresh();
    } catch {
      /* ignorieren */
    }
  }

  async function forget(deviceId: string) {
    try {
      await forgetMonitorDevice(deviceId);
      await refresh();
    } catch {
      /* Online-Geräte werden vom Backend abgelehnt — still ignorieren */
    }
  }

  // Einschalter für Monitore und Siegerehrung (Spec einstellungen-entschlacken):
  // ein gemeinsamer Schalter, früher ein Häkchen auf der Einstellungsseite.
  const schalter = useTeilSpeichern(onConfigSaved);
  const einschalt = (
    <MonitoreEinschalten
      config={config}
      laeuft={schalter.lage.art === "laeuft"}
      fehler={schalter.lage.art === "fehler" ? schalter.lage.text : undefined}
      onSchalten={(an) =>
        void schalter.speichern([{ abschnitt: "schalter", funktion: "monitore", an }])
      }
    />
  );
  if (!config.court_monitor.enabled) {
    return (
      <main className="mx-auto flex min-h-full max-w-4xl flex-col gap-5 p-6 text-slate-800">
        <header>
          <h1 className="text-2xl font-semibold leading-tight">Court-Monitore</h1>
        </header>
        {einschalt}
      </main>
    );
  }

  return (
    <main className="mx-auto flex min-h-full max-w-4xl flex-col gap-5 p-6 text-slate-800">
      <header className="flex items-center gap-3">
        <div className="flex-1">
          <h1 className="text-2xl font-semibold leading-tight">Court-Monitore</h1>
          <p className="text-sm text-slate-500">
            {devices.length > 0
              ? `${devices.length} ${devices.length === 1 ? "Gerät" : "Geräte"}`
              : "TV-Anzeigen am Spielfeld"}
          </p>
        </div>
        <span
          className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs
                      font-medium ${
                        cloudOnly
                          ? "bg-sky-100 text-sky-700"
                          : "bg-slate-200 text-slate-600"
                      }`}
        >
          {cloudOnly ? <Cloud size={14} /> : <Wifi size={14} />}
          {bothModes ? "LAN + Cloud" : cloudOnly ? "Cloud" : "LAN"}
        </span>
      </header>

      {einschalt}

      {/* Einrichtungs-Adresse(n) für alle Pis */}
      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-semibold text-slate-700">
          Einrichtung am Raspberry Pi
        </h2>
        <p className="text-xs text-slate-500">
          {bothModes
            ? "Je nach Halle die LAN- oder die Cloud-Adresse im Chromium-Kiosk öffnen. Das Gerät zeigt dann einen Code; ordne es unten einem Feld zu."
            : "Alle Monitore bekommen "}
          {!bothModes && (
            <>
              <span className="font-medium">dieselbe</span> Adresse – im
              Chromium-Kiosk öffnen. Das Gerät zeigt dann einen Code; ordne es
              unten einem Feld zu.
            </>
          )}
        </p>
        {/* Im Doppelmodus beide Adressen mit Badge, sonst genau eine –
            das Layout bleibt im Einzelmodus unverändert. */}
        {lanEnabled && (
          <MonitorAddressRow
            url={lanMonitorUrl}
            kind="lan"
            showBadge={bothModes}
          />
        )}
        {cloudEnabled && (
          <MonitorAddressRow
            url={cloudMonitorUrl}
            kind="cloud"
            showBadge={bothModes}
          />
        )}
        {fallbackUrl && (
          <p className="text-xs text-slate-400">
            Falls der Name <code>bts-light.local</code> im Netz nicht
            gefunden wird, alternativ:{" "}
            <code className="text-slate-500">{fallbackUrl}</code>
          </p>
        )}
      </section>

      {/* Court-Übersicht (Hallen-Display): Online-Liveticker + lokale Links,
          bei mehreren Hallen automatisch je Halle einer. */}
      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-semibold text-slate-700">
          Court-Übersicht (Hallen-Display)
        </h2>
        <p className="text-xs text-slate-500">
          {allHalls.length >= 2
            ? "Pro Halle ein eigener Übersichts-Monitor (lokal). Ohne Hallen-Auswahl wechselt die lokale Übersicht automatisch durch die Hallen. Die Online-Ansicht ist der öffentliche Liveticker."
            : "Übersicht aller Felder. Die Online-Ansicht ist der öffentliche Liveticker, die lokale Adresse für einen Hallen-TV."}
        </p>
        {onlineOverviewUrl && (
          <OverviewLinkRow
            label={
              allHalls.length >= 2
                ? "Online – alle Hallen"
                : "Online-Ansicht (öffentlich)"
            }
            kind="online"
            url={onlineOverviewUrl}
            openUrl={onlineOverviewUrl}
          />
        )}
        {/* Bei mehreren Hallen je Halle ein eigener Online-Link (badhub/live
            unterstützt ?halle=). */}
        {onlineOverviewUrl &&
          allHalls.length >= 2 &&
          allHalls.map((hall) => (
            <OverviewLinkRow
              key={`on:${hall}`}
              label={`Online – ${hall}`}
              kind="online"
              url={onlineHallUrl(hall)}
              openUrl={onlineHallUrl(hall)}
            />
          ))}
        {/* Lokale Gesamt-Übersicht (alle Hallen / rotiert bei mehreren). */}
        <OverviewLinkRow
          label={allHalls.length >= 2 ? "Lokal – alle Hallen (rotiert)" : "Lokal – Übersicht"}
          kind="local"
          url={overviewLan}
          openUrl={overviewPreview}
        />
        {/* Bei mehreren Hallen automatisch je Halle ein fester Link. */}
        {allHalls.length >= 2 &&
          allHalls.map((hall) => (
            <OverviewLinkRow
              key={hall}
              label={`Lokal – ${hall}`}
              kind="hall"
              url={hallOverviewUrl(hall)}
              openUrl={hallPreviewUrl(hall)}
            />
          ))}
        <p className="text-xs text-slate-400">
          Die angezeigte <code>bts-light.local</code>-Adresse ist für die
          Hallen-TVs zum Kopieren. „Öffnen" zeigt die Vorschau hier am
          Turnier-PC (über <code>localhost</code>).
        </p>
      </section>

      {/* Begegnung (nur Punktspiel): alle Spiele und der Gesamtstand auf
          einem Bildschirm. Feste Adressen für TVs ohne Geräte-Zuweisung. */}
      {config.quelle === "punktspiel" && (
        <section className="flex flex-col gap-2">
          <h2 className="text-sm font-semibold text-slate-700">
            Begegnung (Punktspiel)
          </h2>
          <p className="text-xs text-slate-500">
            Alle Spiele der Begegnung mit Gesamtstand und Vereinslogos auf
            einem Bildschirm. Einem Monitor oben als „Begegnung (Punktspiel)"
            zuweisen oder die Adresse direkt am TV öffnen.
          </p>
          {spieltagPfade(begegnungen).map(({ pfad, text }) => (
            <div key={pfad} className="flex flex-col gap-1">
              {begegnungen.length >= 2 && (
                <span className="text-xs font-medium text-slate-600">{text}</span>
              )}
              {lanEnabled && (
                <OverviewLinkRow
                  label="Hallennetz (LAN)"
                  kind="local"
                  url={`http://bts-light.local:8088${pfad}`}
                  openUrl={`http://localhost:8088${pfad}`}
                />
              )}
              {cloudEnabled && info?.relay_base && (
                <OverviewLinkRow
                  label="Internet (Cloud)"
                  kind="online"
                  url={`${info.relay_base}${pfad}`}
                  openUrl={`${info.relay_base}${pfad}`}
                />
              )}
            </div>
          ))}
        </section>
      )}

      <StreamBaukasten
        courts={courts}
        lanEnabled={lanEnabled}
        cloudEnabled={cloudEnabled}
        relayBase={info?.relay_base ?? ""}
      />
      <StreamWerbungBaukasten
        lanEnabled={lanEnabled}
        cloudEnabled={cloudEnabled}
        relayBase={info?.relay_base ?? ""}
      />

      {/* Geräteliste */}
      <section className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-slate-700">Geräte</h2>
          <div className="flex flex-wrap items-center gap-2">
            <HallFilter
              halls={allHalls}
              value={hallFilter}
              onChange={setHallFilter}
            />
            {/* Offline-TVs aus der Ansicht nehmen – Zuweisungen bleiben, ein
                wieder pollendes Gerät taucht automatisch erneut auf. */}
            {/* Fernseher schalten (HDMI-CEC über den Pi) – nur sichtbar, wenn
                sich mindestens ein Pi mit CEC-Abfrage meldet. */}
            {schaltbareTvs.length > 0 &&
              (alleAusFragt ? (
                <span className="inline-flex items-center gap-1.5 rounded-full bg-rose-50 px-3 py-1 text-sm text-rose-700">
                  {schaltbareTvs.length === 1
                    ? "1 Fernseher ausschalten?"
                    : `${schaltbareTvs.length} Fernseher ausschalten?`}
                  <button
                    onClick={() => {
                      setAlleAusFragt(false);
                      void schalteTvs(schaltbareTvs, false);
                    }}
                    className="rounded-full bg-rose-600 px-2.5 py-0.5 font-medium text-white hover:bg-rose-700"
                  >
                    Ausschalten
                  </button>
                  <button
                    onClick={() => setAlleAusFragt(false)}
                    className="rounded-full px-2 py-0.5 font-medium hover:bg-rose-100"
                  >
                    Abbrechen
                  </button>
                </span>
              ) : (
                <>
                  <button
                    onClick={() => void schalteTvs(schaltbareTvs, true)}
                    title="Alle Fernseher der gezeigten Monitore einschalten"
                    className="inline-flex items-center gap-1.5 rounded-full bg-slate-100 px-3 py-1
                               text-sm font-medium text-slate-600 transition-colors hover:bg-slate-200"
                  >
                    <Power size={14} />
                    Alle TVs an
                  </button>
                  <button
                    onClick={() => setAlleAusFragt(true)}
                    title="Alle Fernseher der gezeigten Monitore ausschalten"
                    className="inline-flex items-center gap-1.5 rounded-full bg-slate-100 px-3 py-1
                               text-sm font-medium text-slate-600 transition-colors hover:bg-slate-200"
                  >
                    <Power size={14} />
                    Alle TVs aus
                  </button>
                </>
              ))}
            <button
              onClick={() => setHideOffline((v) => !v)}
              aria-pressed={hideOffline}
              title="Offline-Monitore aus der Liste ausblenden (Zuweisung bleibt erhalten)"
              className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-sm font-medium
                          transition-colors ${
                            hideOffline
                              ? "bg-slate-800 text-white"
                              : "bg-slate-100 text-slate-600 hover:bg-slate-200"
                          }`}
            >
              {hideOffline ? <EyeOff size={14} /> : <Eye size={14} />}
              Offline ausblenden
            </button>
          </div>
        </div>
        {devices.length === 0 ? (
          <div className="flex gap-2.5 rounded-xl border border-slate-200 bg-white p-4 text-sm text-slate-500 shadow-sm">
            <Info size={18} className="mt-0.5 shrink-0 text-slate-400" />
            <p>
              Noch keine Monitore gemeldet. Richte einen Raspberry Pi mit der
              Adresse oben ein – sobald er die Seite öffnet, erscheint er hier.
            </p>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {/* Online-Geräte, nach Halle gruppiert + nach Feld sortiert. */}
            {showOnline.map((g) => (
              <div key={`on-${g.hall || "_"}`} className="flex flex-col gap-2">
                {grouped.showHalls && g.hall && (
                  <h3 className="mt-1 text-xs font-bold uppercase tracking-wide text-slate-500">
                    {g.hall}
                  </h3>
                )}
                {g.devices.map((d) => (
                  <DeviceRow
                    key={d.id}
                    device={d}
                    courts={courts}
                    ads={ads}
                    allHalls={allHalls}
                    punktspiel={config.quelle === "punktspiel"}
                    begegnungen={begegnungen}
                    comboVertical={comboDirs.devices[d.id]}
                    comboLast={comboDirs.last}
                    onAssign={(target, comboVertical) =>
                      void assign(d.id, target, comboVertical)
                    }
                    onSetHall={(hall) => void setHall(d.id, hall)}
                    tv={tvs[d.id]}
                    tvUnterwegs={
                      tvUnterwegs[d.id] !== undefined &&
                      tvUnterwegs[d.id].bis > Date.now() &&
                      tvs[d.id] !== undefined &&
                      (tvs[d.id].zustand === "an") !== tvUnterwegs[d.id].an
                    }
                    onTv={(an) => void schalteTvs([d.id], an)}
                    onIdentify={() => void monitorCommand(d.id, "identify")}
                    onReload={() => void monitorCommand(d.id, "reload")}
                  />
                ))}
              </div>
            ))}

            {/* Offline-Geräte: unter einer Trennlinie, gleiche Sortierung.
                Mit „Offline ausblenden" komplett ausgeblendet. */}
            {!hideOffline && showOffline.some((g) => g.devices.length > 0) && (
              <div className="mt-2 flex items-center gap-2">
                <div className="h-px flex-1 bg-slate-200" />
                <span className="text-xs font-medium text-slate-400">
                  offline
                </span>
                <div className="h-px flex-1 bg-slate-200" />
              </div>
            )}
            {!hideOffline &&
              showOffline.map((g) => (
              <div key={`off-${g.hall || "_"}`} className="flex flex-col gap-2 opacity-60">
                {grouped.showHalls && g.hall && (
                  <h3 className="mt-1 text-xs font-bold uppercase tracking-wide text-slate-400">
                    {g.hall}
                  </h3>
                )}
                {g.devices.map((d) => (
                  <DeviceRow
                    key={d.id}
                    device={d}
                    courts={courts}
                    ads={ads}
                    allHalls={allHalls}
                    punktspiel={config.quelle === "punktspiel"}
                    begegnungen={begegnungen}
                    comboVertical={comboDirs.devices[d.id]}
                    comboLast={comboDirs.last}
                    onAssign={(target, comboVertical) =>
                      void assign(d.id, target, comboVertical)
                    }
                    onSetHall={(hall) => void setHall(d.id, hall)}
                    tv={tvs[d.id]}
                    tvUnterwegs={
                      tvUnterwegs[d.id] !== undefined &&
                      tvUnterwegs[d.id].bis > Date.now() &&
                      tvs[d.id] !== undefined &&
                      (tvs[d.id].zustand === "an") !== tvUnterwegs[d.id].an
                    }
                    onTv={(an) => void schalteTvs([d.id], an)}
                    onIdentify={() => void monitorCommand(d.id, "identify")}
                    onReload={() => void monitorCommand(d.id, "reload")}
                    onForget={() => void forget(d.id)}
                  />
                ))}
              </div>
            ))}

            {/* Hallen-Filter aktiv, aber (noch) kein Gerät in dieser Halle –
                z. B. zu Turnierbeginn, bevor Geräte zugeordnet sind. */}
            {hallFilter !== null &&
              showOnline.length === 0 &&
              showOffline.length === 0 && (
                <p className="rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-400">
                  Keine Geräte in „{hallFilter}". Über „Alle" siehst du alle
                  Geräte; die Halle lässt sich je Gerät rechts einstellen.
                </p>
              )}

            {/* „Offline ausblenden" aktiv, aber kein Online-Gerät sichtbar. */}
            {hideOffline && showOnline.every((g) => g.devices.length === 0) && (
              <p className="rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-400">
                Keine Online-Monitore. „Offline ausblenden" deaktivieren, um die
                offline gemeldeten Geräte (mit Zuweisung) zu sehen.
              </p>
            )}
          </div>
        )}
      </section>
      {/* Einstellungen der Feld-Monitore — früher auf der Einstellungsseite. */}
      <MonitorAbschnitt config={config} onConfigSaved={onConfigSaved} />
    </main>
  );
}

/** Ein Feld, wie es die Geräteauswahl braucht — der Slave-PC kennt keine
 *  volle Feld-Übersicht. */
export type FeldWahl = Pick<CourtOverview, "court_id" | "court" | "location">;

/** Eine Zeile der Geräteliste. Auch am Slave-PC verwendet (`fern`, ADR 0112). */
export function DeviceRow({
  fern = false,
  device,
  courts,
  ads,
  allHalls,
  punktspiel,
  begegnungen,
  comboVertical,
  comboLast,
  onAssign,
  onSetHall,
  onIdentify,
  onReload,
  onForget,
  tv,
  tvUnterwegs,
  onTv,
}: {
  /** Zeile am Slave-PC: nur Anzeigen, die der Turnier-PC der fernen Halle
   *  erlaubt (Gegenstück: `ziel_pruefen` in monitor_auftrag.rs). */
  fern?: boolean;
  device: MonitorDeviceInfo;
  courts: FeldWahl[];
  ads: CourtAd[];
  /** Alle Hallen des Turniers – für das Hallen-Dropdown (ab 2 Hallen). */
  allHalls: string[];
  /** Turnierquelle ist ein Punktspiel — nur dann ist die Ansicht
   *  „Begegnung“ wählbar. */
  punktspiel: boolean;
  /** Begegnungen des Hallenspieltags (ADR 0110); ab zwei gibt es die Ziele
   *  „Begegnung n“, „zwei nebeneinander“ und „alle kompakt“. */
  begegnungen: PunktspielBegegnung[];
  /** Kombi-Ausrichtung dieses Geräts (true = Felder nebeneinander).
   *  `undefined` = für dieses Gerät wurde noch nie eine gewählt. */
  comboVertical: boolean | undefined;
  /** Zuletzt gewählte Ausrichtung — Vorbelegung für ein neues Kombi-Gerät. */
  comboLast: boolean;
  onAssign: (target: MonitorTarget | null, comboVertical?: boolean) => void;
  /** Explizite Halle setzen (Name) oder aufheben (null). */
  onSetHall: (hall: string | null) => void;
  onIdentify: () => void;
  onReload: () => void;
  /** Nur für offline Geräte gesetzt — entfernt das Gerät aus der Liste. */
  onForget?: () => void;
  /** Fernseher an diesem Pi (HDMI-CEC). `undefined` = nicht schaltbar
   *  (kein Pi, ältere SD-Karte, Monitor über die Cloud). */
  tv: TvSicht | undefined;
  /** Ein Schaltbefehl ist unterwegs und noch nicht am Fernseher angekommen. */
  tvUnterwegs: boolean;
  onTv: (an: boolean) => void;
}) {
  // Optionen des <select>: value = String-Schlüssel ("" = keine,
  // "court:<id>", "info_overview", "info_preparation"), Text = Anzeige.
  // Falls einem Gerät ein Feld zugewiesen ist, das nicht (mehr) in der
  // Court-Liste steht, trotzdem als Option führen.
  const fieldOptions: { id: number; label: string; location: string }[] =
    courts.map((c) => ({
      id: c.court_id,
      label: c.court,
      location: c.location,
    }));
  if (
    device.courtId !== null &&
    !fieldOptions.some((o) => o.id === device.courtId)
  ) {
    fieldOptions.unshift({
      id: device.courtId,
      label: device.court ?? `Feld ${device.courtId}`,
      location: "",
    });
  }
  // Mehr-Hallen-Turnier (≥2 distinkte, nicht-leere Hallennamen): die
  // <option>s pro Halle in <optgroup> bündeln. Sonst flache Liste.
  const hallNames = [
    ...new Set(fieldOptions.map((o) => o.location).filter((l) => l !== "")),
  ];
  const grouped = hallNames.length >= 2;

  // Aktueller String-Wert für das <select> (eindeutiger Schlüssel).
  const currentValue = targetToValue(device.target);

  // Kombi-Dialog (mehrere Felder auf einem TV).
  const [comboOpen, setComboOpen] = useState(false);

  function onChange(value: string) {
    if (value === "__combo_edit__") {
      setComboOpen(true);
      return; // kein echtes Target — Dialog übernimmt
    }
    // Ein Feldwechsel behält den Stil (ADR 0068); jedes andere Ziel kennt
    // keinen. Würde `valueToTarget` allein entscheiden, fiele der Stil bei
    // jedem Feldwechsel still auf Standard zurück (Falle aus ADR 0049).
    const ziel = valueToTarget(value);
    // Hallenwechsel einer Spielfolge behält Anordnung und Anzahl.
    if (ziel?.kind === "info_spielfolge" && device.target?.kind === "info_spielfolge") {
      onAssign({
        ...ziel,
        anordnung: device.target.anordnung ?? null,
        anzahl: device.target.anzahl ?? null,
      });
      return;
    }
    onAssign(zielMitStil(ziel, aktuellerStil));
  }

  // Spielfolge-Einstellungen (Spec spielfolge-anzeige): reisen im Ziel mit.
  const spielfolge = device.target?.kind === "info_spielfolge" ? device.target : null;
  const [anzahlEingabe, setAnzahlEingabe] = useState<string>(
    String(spielfolge?.anzahl ?? SPIELFOLGE_ANZAHL_STANDARD),
  );
  useEffect(() => {
    setAnzahlEingabe(String(spielfolge?.anzahl ?? SPIELFOLGE_ANZAHL_STANDARD));
  }, [spielfolge?.anzahl]);
  function setzeSpielfolge(aenderung: { anordnung?: string; anzahl?: number }) {
    if (!spielfolge) return;
    onAssign({ ...spielfolge, ...aenderung });
  }
  function anzahlUebernehmen() {
    if (!spielfolge) return;
    const n = Math.round(Number(anzahlEingabe));
    if (!Number.isFinite(n)) {
      setAnzahlEingabe(String(spielfolge.anzahl ?? SPIELFOLGE_ANZAHL_STANDARD));
      return;
    }
    const geklemmt = Math.min(SPIELFOLGE_ANZAHL_MAX, Math.max(1, n));
    setAnzahlEingabe(String(geklemmt));
    if (geklemmt !== (spielfolge.anzahl ?? SPIELFOLGE_ANZAHL_STANDARD)) {
      setzeSpielfolge({ anzahl: geklemmt });
    }
  }

  // Darstellung des Feld-Monitors — eigenes Auswahlfeld, nicht Teil des
  // Options-Schlüssels `court:<id>`.
  const aktuellerStil: Stil =
    device.target?.kind === "court" ? stilAusWert(device.target.stil) : "standard";
  function onStil(stil: string) {
    if (device.target?.kind !== "court") return;
    onAssign(zielMitStil(device.target, stil));
  }

  // Label der aktuellen Kombi-Zuweisung (für die Dropdown-Option).
  const comboCourtIds =
    device.target?.kind === "court_combo" ? device.target.court_ids : null;
  const comboLabel = comboCourtIds
    ? "Kombi: " +
      comboCourtIds
        .map((id) => fieldOptions.find((o) => o.id === id)?.label ?? id)
        .join(" + ")
    : null;

  return (
    <div className="flex flex-wrap items-center gap-3 rounded-lg border border-slate-200 bg-white p-3 shadow-sm">
      <span
        className={`h-2.5 w-2.5 shrink-0 rounded-full ${
          device.online ? "bg-emerald-500" : "bg-slate-300"
        }`}
        title={device.online ? "Online" : "Offline"}
      />
      <span className="font-mono text-base font-bold tracking-wider">
        {device.code}
      </span>
      <span className="text-xs text-slate-400">
        {device.online ? "online" : "offline"}
      </span>

      <select
        value={currentValue}
        onChange={(e) => onChange(e.currentTarget.value)}
        className="ml-auto rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm
                   focus:border-slate-500 focus:outline-none"
      >
        <option value="">— keine Zuweisung —</option>
        {grouped ? (
          <>
            {hallNames.map((hall) => (
              <optgroup key={hall} label={hall}>
                {fieldOptions
                  .filter((o) => o.location === hall)
                  .map((o) => (
                    <option key={o.id} value={`court:${o.id}`}>
                      {o.label}
                    </option>
                  ))}
              </optgroup>
            ))}
            {/* Felder ohne auflösbare Halle (z. B. nach Turnierwechsel)
                bleiben ohne <optgroup> erhalten, damit keine Zuweisung
                aus der Liste verschwindet. */}
            {fieldOptions
              .filter((o) => o.location === "")
              .map((o) => (
                <option key={o.id} value={`court:${o.id}`}>
                  {o.label}
                </option>
              ))}
          </>
        ) : (
          fieldOptions.map((o) => (
            <option key={o.id} value={`court:${o.id}`}>
              {o.label}
            </option>
          ))
        )}
        {/* Zähltafel (Spec zaehltafel-anzeige-huelle): nur Punktzahlen, kein
            Name — für ein Tablet am Netz oder einen TV, der die Tafel
            zeigen soll. Eine Option je Feld, gleiche Feldliste wie oben. */}
        <optgroup label="Zähltafel">
          {fieldOptions.map((o) => (
            <option key={`tafel:${o.id}`} value={`tafel:${o.id}`}>
              Zähltafel – {o.label}
            </option>
          ))}
        </optgroup>
        {/* Info-Monitore: Hallen-weite Read-Only-Anzeigen ohne Feld-Bezug.
            Bei ≥2 Hallen automatisch je Halle eine Court-Übersicht-Option,
            damit man einen Pi fest an eine Halle binden kann. */}
        <optgroup label="Informationen">
          <option value="info_overview">
            {grouped || fern ? "Court-Übersicht – alle Hallen" : "Court-Übersicht"}
          </option>
          {/* Der Slave-PC kennt nur die Felder seiner Halle — die eigene Halle
              steht deshalb eigens hier, sonst wechselte der TV durch alle. */}
          {fern && hallNames.length === 1 && (
            <option value={`info_overview:${hallNames[0]}`}>
              Court-Übersicht – {hallNames[0]}
            </option>
          )}
          {/* Fällt die Hallenzahl später unter 2 (Turnierwechsel), fehlt die
              passende Option und das <select> zeigt leer — die Zuweisung
              bleibt aber im Backend erhalten (wie bei entfernten ad_single-
              Dateien); der Pi zeigt dann wieder alle Hallen. */}
          {grouped &&
            hallNames.map((hall) => (
              <option key={`ov:${hall}`} value={`info_overview:${hall}`}>
                Court-Übersicht – {hall}
              </option>
            ))}
          <option value="info_preparation">In Vorbereitung</option>
          {/* Begegnung: nur bei einem Punktspiel wählbar. Steht ein Gerät
              noch vom letzten Spieltag darauf, bleibt die Zuweisung sichtbar
              (ausgegraut); der Bildschirm zeigt dann einen Hinweis. */}
          {(punktspiel || device.target?.kind === "info_begegnung") &&
            begegnungen.length < 2 && (
              <option value="info_begegnung" disabled={!punktspiel}>
                Begegnung (Punktspiel)
              </option>
            )}
          {!fern && (
            <>
              <option value="info_winners">Siegerehrung – ganzes Podium</option>
              <option value="info_winners:1">Siegerehrung – nur Platz 1</option>
              <option value="info_winners:2">Siegerehrung – nur Platz 2</option>
              <option value="info_winners:3">Siegerehrung – nur Platz 3</option>
            </>
          )}
        </optgroup>
        {/* Hallenspieltag (ADR 0110): je Begegnung, je zwei nebeneinander,
            alle kompakt. Erst ab zwei Begegnungen. */}
        {punktspiel && begegnungen.length >= 2 && (
          <optgroup label="Hallenspieltag">
            {begegnungen.map((b) => (
              <option key={`beg:${b.position}`} value={`info_begegnung_nr:${b.position}`}>
                Begegnung {b.position} – {b.name}
              </option>
            ))}
            {begegnungen.flatMap((a, i) =>
              begegnungen.slice(i + 1).map((b) => (
                <option
                  key={`paar:${a.position},${b.position}`}
                  value={`info_begegnungen:${a.position},${b.position}`}
                >
                  Begegnungen {a.position} + {b.position} nebeneinander
                </option>
              )),
            )}
            <option value="info_spieltag">Alle Begegnungen kompakt</option>
          </optgroup>
        )}
        {/* Spielfolge: laufende + kommende Spiele (nur LAN — im Cloud zeigt
            das Gerät die Kopplungsseite). */}
        {!fern && (
          <optgroup label="Spielfolge (nur LAN)">
            <option value="info_spielfolge">
              {grouped ? "Spielfolge – alle Hallen" : "Spielfolge"}
            </option>
            {grouped &&
              hallNames.map((hall) => (
                <option key={`sf:${hall}`} value={`info_spielfolge:${hall}`}>
                  Spielfolge – {hall}
                </option>
              ))}
          </optgroup>
        )}
        {/* Werbe-Anzeige: rotierend oder Einzelbild. Wenn keine Werbe-
            bilder hinterlegt sind, ist die Gruppe deaktiviert (das HTML
            erlaubt `disabled` auf optgroup). Eine bereits zugewiesene
            ad_single-Datei taucht zusätzlich oben mit auf, damit die
            Auswahl sichtbar bleibt, selbst wenn die Datei zwischenzeitlich
            aus dem Pool entfernt wurde. */}
        {/* Der Slave-PC kennt die Bilder des Turnier-PCs nicht — dort gibt es
            nur die Rotation. */}
        <optgroup label="Werbung" disabled={!fern && ads.length === 0}>
          {fern ? (
            <option value="ad_rotation">Rotierend</option>
          ) : ads.length === 0 ? (
            <option value="" disabled>
              — keine Werbebilder hinterlegt —
            </option>
          ) : (
            <>
              <option value="ad_rotation">
                Rotierend ({ads.length}{" "}
                {ads.length === 1 ? "Bild" : "Bilder"})
              </option>
              {ads.map((ad) => (
                <option key={ad.file} value={`ad_single:${ad.file}`}>
                  {ad.label || ad.file}
                </option>
              ))}
              {/* Falls die gerade zugewiesene Datei nicht (mehr) im Pool
                  steckt, dennoch als Option aufnehmen — sonst rutschte die
                  Auswahl unsichtbar aus dem Dropdown. */}
              {(() => {
                const t = device.target;
                if (
                  t?.kind === "ad_single" &&
                  !ads.some((a) => a.file === t.file)
                ) {
                  return (
                    <option
                      value={`ad_single:${t.file}`}
                    >{`${t.file} (nicht mehr im Pool)`}</option>
                  );
                }
                return null;
              })()}
            </>
          )}
        </optgroup>
        {/* Am Turnier-PC gewählte Anzeige, die es hier nicht zur Wahl gibt:
            zeigen statt leer stehen lassen. */}
        {fern && device.target && !FERNE_ZIELE.has(device.target.kind) && (
          <option value={currentValue} disabled>
            Am Turnier-PC gewählte Anzeige
          </option>
        )}
        {/* Kombi-Anzeige: mehrere Felder auf einem TV. Die aktuelle
            Kombi-Auswahl wird als eigene (selektierte) Option gezeigt;
            „Felder wählen…" öffnet den Dialog. Mind. 2 Felder nötig. */}
        <optgroup label="Kombi-Anzeige" disabled={fieldOptions.length < 2}>
          {comboLabel && (
            <option value={currentValue}>{comboLabel}</option>
          )}
          <option value="__combo_edit__">
            {comboLabel ? "Felder ändern…" : "Felder wählen…"}
          </option>
        </optgroup>
      </select>

      {/* Darstellung (Spec monitor-stile-und-stream, ADR 0068) — nur bei
          einem Feld-Ziel. Wirkt ohne Neuladen, in LAN und Cloud. */}
      {device.target?.kind === "court" && (
        <label className="flex items-center gap-1.5 text-sm text-slate-600">
          Stil
          <select
            value={aktuellerStil}
            onChange={(e) => onStil(e.currentTarget.value)}
            className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm
                       focus:border-slate-500 focus:outline-none"
          >
            {STIL_OPTIONEN.map((o) => (
              <option key={o.wert} value={o.wert}>
                {o.text}
              </option>
            ))}
          </select>
        </label>
      )}

      {spielfolge && (
        <>
          <label className="flex items-center gap-1.5 text-sm text-slate-600">
            Anordnung
            <select
              value={spielfolge.anordnung ?? "oben"}
              onChange={(e) => setzeSpielfolge({ anordnung: e.currentTarget.value })}
              className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm
                         focus:border-slate-500 focus:outline-none"
            >
              {SPIELFOLGE_ANORDNUNGEN.map((o) => (
                <option key={o.wert} value={o.wert}>
                  {o.text}
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-center gap-1.5 text-sm text-slate-600">
            Kommende Spiele
            <input
              type="number"
              min={1}
              max={SPIELFOLGE_ANZAHL_MAX}
              value={anzahlEingabe}
              onChange={(e) => setAnzahlEingabe(e.currentTarget.value)}
              onBlur={anzahlUebernehmen}
              onKeyDown={(e) => {
                if (e.key === "Enter") anzahlUebernehmen();
              }}
              className="w-20 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm
                         focus:border-slate-500 focus:outline-none"
            />
          </label>
        </>
      )}

      {/* Explizite Halle (nur Mehr-Hallen-Turnier): überschreibt die aus dem
          Feld abgeleitete Halle – für Geräte ohne Feld (Info/Werbung/Kombi/
          unzugewiesen) die einzige Möglichkeit, sie einer Halle zuzuordnen. */}
      {allHalls.length >= 2 && (
        <select
          value={device.hall ?? ""}
          onChange={(e) => onSetHall(e.currentTarget.value || null)}
          title="Halle dieses Monitors (überschreibt die Halle des Felds)"
          className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm
                     text-slate-700 focus:border-slate-500 focus:outline-none"
        >
          <option value="">Halle: automatisch</option>
          {allHalls.map((h) => (
            <option key={h} value={h}>
              {h}
            </option>
          ))}
        </select>
      )}

      {/* Fernseher schalten: Der Knopf bietet das Gegenteil des gemeldeten
          Zustands an. Antwortet der TV nicht (ohne Strom, CEC am TV aus),
          bleibt nur „einschalten" sinnvoll. */}
      {tv && (
        <button
          onClick={() => onTv(tv.zustand !== "an")}
          disabled={tvUnterwegs}
          title={
            tvUnterwegs
              ? "Befehl ist unterwegs – der Pi holt ihn in wenigen Sekunden ab"
              : tv.zustand === "an"
              ? "Fernseher ist an – ausschalten"
              : tv.zustand === "standby"
                ? "Fernseher ist im Standby – einschalten"
                : "Fernseher antwortet nicht (ohne Strom oder HDMI-CEC am TV aus) – einschalten versuchen"
          }
          className={`inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-sm font-medium
                      transition-colors disabled:cursor-wait disabled:opacity-60 ${
                        tv.zustand === "an"
                          ? "bg-emerald-50 text-emerald-700 hover:bg-emerald-100"
                          : "bg-slate-100 text-slate-500 hover:bg-slate-200"
                      }`}
        >
          <Power size={15} />
          {tvUnterwegs
            ? "TV …"
            : tv.zustand === "an"
            ? "TV an"
            : tv.zustand === "standby"
              ? "TV aus"
              : "TV ?"}
        </button>
      )}
      <button
        onClick={onIdentify}
        title="Code + Feld groß am Monitor einblenden"
        className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-2.5 py-1.5
                   text-sm font-medium text-slate-700 transition-colors hover:bg-slate-200"
      >
        <Search size={15} />
        Identifizieren
      </button>
      <button
        onClick={onReload}
        title="Monitor-Seite neu laden"
        className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-2.5 py-1.5
                   text-sm font-medium text-slate-700 transition-colors hover:bg-slate-200"
      >
        <RefreshCw size={15} />
        Neu laden
      </button>
      {/* X nur bei offline Geräten — entfernt sie aus der Liste. */}
      {onForget && (
        <button
          onClick={onForget}
          title="Offline-Gerät aus der Liste entfernen"
          className="inline-flex items-center justify-center rounded-lg bg-slate-100 p-1.5
                     text-slate-400 transition-colors hover:bg-rose-50 hover:text-rose-600"
        >
          <X size={15} />
        </button>
      )}

      {comboOpen && (
        <ComboDialog
          fields={fieldOptions}
          initial={comboCourtIds ?? []}
          initialVertical={comboVertical ?? comboLast}
          onCancel={() => setComboOpen(false)}
          onConfirm={(ids, vertical) => {
            setComboOpen(false);
            onAssign({ kind: "court_combo", court_ids: ids }, vertical);
          }}
        />
      )}
    </div>
  );
}

/**
 * Modaler Dialog zur Auswahl von 2-3 Feldern für die Kombi-Anzeige.
 * `fields` sind die wählbaren Felder, `initial` die aktuell gewählten
 * CourtIDs. Die Auswahl-Reihenfolge bestimmt die Band-Reihenfolge auf
 * dem TV; max. 3 Felder (mehr wird auf 16:9 unleserlich).
 */
function ComboDialog({
  fields,
  initial,
  initialVertical,
  onCancel,
  onConfirm,
}: {
  fields: { id: number; label: string; location: string }[];
  initial: number[];
  /** Vorbelegung der Ausrichtung: bei einem bestehenden Kombi-Gerät dessen
   *  eigene, sonst die zuletzt gewählte (ADR 0049). */
  initialVertical: boolean;
  onCancel: () => void;
  onConfirm: (ids: number[], vertical: boolean) => void;
}) {
  const MAX = 3;
  // Auswahl als geordnete Liste (Reihenfolge = Band-Reihenfolge).
  const [selected, setSelected] = useState<number[]>(initial);
  // Felder nebeneinander (Hochformat je Feld) statt übereinander?
  const [vertical, setVertical] = useState<boolean>(initialVertical);

  function toggle(id: number) {
    setSelected((prev) => {
      if (prev.includes(id)) return prev.filter((x) => x !== id);
      if (prev.length >= MAX) return prev; // Cap: nicht mehr als 3
      return [...prev, id];
    });
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
      onClick={onCancel}
    >
      <div
        className="w-full max-w-md rounded-xl bg-white p-5 shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <h3 className="text-lg font-semibold text-slate-800">
          Kombi-Anzeige — Felder wählen
        </h3>
        <p className="mt-1 text-sm text-slate-500">
          Wähle 2–3 Felder und wie sie auf dem Bildschirm stehen sollen
          (Reihenfolge = Auswahl-Reihenfolge).
        </p>

        <div className="mt-3 flex max-h-72 flex-col gap-1 overflow-y-auto">
          {fields.map((f) => {
            const pos = selected.indexOf(f.id);
            const checked = pos >= 0;
            const atCap = !checked && selected.length >= MAX;
            return (
              <label
                key={f.id}
                className={`flex items-center gap-2.5 rounded-lg border px-3 py-2 text-sm ${
                  checked
                    ? "border-slate-400 bg-slate-50"
                    : "border-slate-200"
                } ${atCap ? "opacity-40" : "cursor-pointer"}`}
              >
                <input
                  type="checkbox"
                  checked={checked}
                  disabled={atCap}
                  onChange={() => toggle(f.id)}
                />
                <span className="flex-1 text-slate-700">
                  {f.label}
                  {f.location ? (
                    <span className="text-slate-400"> · {f.location}</span>
                  ) : null}
                </span>
                {checked && (
                  <span className="rounded bg-slate-700 px-1.5 text-xs font-bold text-white">
                    {pos + 1}
                  </span>
                )}
              </label>
            );
          })}
        </div>

        <fieldset className="mt-4">
          <legend className="text-sm font-medium text-slate-700">
            Ausrichtung
          </legend>
          <div className="mt-1.5 flex flex-col gap-1">
            {[
              {
                wert: false,
                text: "Felder übereinander",
                hilfe: "Ein breites Band je Feld — für einen TV über oder neben den Feldern.",
              },
              {
                wert: true,
                text: "Felder nebeneinander",
                hilfe: "Ein hohes Band je Feld — für einen TV zwischen den Feldern.",
              },
            ].map((o) => (
              <label
                key={String(o.wert)}
                className={`flex cursor-pointer items-start gap-2.5 rounded-lg border px-3 py-2 text-sm ${
                  vertical === o.wert
                    ? "border-slate-400 bg-slate-50"
                    : "border-slate-200"
                }`}
              >
                <input
                  type="radio"
                  className="mt-0.5"
                  name="kombi-ausrichtung"
                  checked={vertical === o.wert}
                  onChange={() => setVertical(o.wert)}
                />
                <span className="flex-1">
                  <span className="text-slate-700">{o.text}</span>
                  <span className="block text-xs text-slate-400">{o.hilfe}</span>
                </span>
              </label>
            ))}
          </div>
        </fieldset>

        <div className="mt-4 flex items-center justify-between">
          <span className="text-xs text-slate-400">
            {selected.length} / {MAX} gewählt
          </span>
          <div className="flex gap-2">
            <button
              onClick={onCancel}
              className="rounded-lg bg-slate-100 px-3.5 py-1.5 text-sm font-medium
                         text-slate-700 transition-colors hover:bg-slate-200"
            >
              Abbrechen
            </button>
            <button
              onClick={() => onConfirm(selected, vertical)}
              disabled={selected.length < 2}
              className="rounded-lg bg-slate-800 px-3.5 py-1.5 text-sm font-medium
                         text-white transition-colors hover:bg-slate-900
                         disabled:cursor-not-allowed disabled:opacity-40"
            >
              Übernehmen
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

/**
 * Eine Monitor-Einrichtungs-Adresse: Icon, Adresse, Kopier-Button und –
 * im Doppelmodus (`showBadge`) – ein „LAN"-/„Cloud"-Badge. Einzelmodus:
 * `showBadge=false`, die Zeile sieht aus wie zuvor.
 */
function MonitorAddressRow({
  url,
  kind,
  showBadge,
}: {
  url: string;
  kind: "lan" | "cloud";
  showBadge: boolean;
}) {
  const cloud = kind === "cloud";
  return (
    <div className="flex items-center gap-3 rounded-lg border border-slate-200 bg-white p-2.5 shadow-sm">
      <Tv size={18} className="shrink-0 text-slate-400" />
      {showBadge && (
        <span
          className={`inline-flex shrink-0 items-center gap-1 rounded-full px-2
                      py-0.5 text-[10px] font-medium ${
                        cloud
                          ? "bg-sky-100 text-sky-700"
                          : "bg-slate-200 text-slate-600"
                      }`}
        >
          {cloud ? <Cloud size={11} /> : <Wifi size={11} />}
          {cloud ? "Cloud" : "LAN"}
        </span>
      )}
      <code className="min-w-0 flex-1 truncate text-sm">{url}</code>
      <CopyButton url={url} />
    </div>
  );
}

/**
 * Baukasten für die OBS-Adresse der Stream-Einblendung (ADR 0069): bis zu
 * drei Felder und die drei Abschalter wählen, fertige Adresse kopieren. Die
 * Seite selbst hat keine Einstellungen — alles steckt in der Adresse.
 */
function StreamBaukasten({
  courts,
  lanEnabled,
  cloudEnabled,
  relayBase,
}: {
  courts: CourtOverview[];
  lanEnabled: boolean;
  cloudEnabled: boolean;
  relayBase: string;
}) {
  const [felder, setFelder] = useState<number[]>([]);
  const [nation, setNation] = useState(true);
  const [verein, setVerein] = useState(true);
  const [logo, setLogo] = useState(true);
  // Reihenfolge der Auswahl = Reihenfolge in der Leiste.
  function umschalten(id: number) {
    setFelder((alt) =>
      alt.includes(id)
        ? alt.filter((x) => x !== id)
        : alt.length >= MAX_FELDER
          ? alt
          : [...alt, id],
    );
  }
  const opt = { nation, verein, logo };
  const lan = streamLink("http://bts-light.local:8088", felder, opt);
  const vorschau = streamLink("http://localhost:8088", felder, opt);
  const cloud = relayBase ? streamLink(relayBase, felder, opt) : "";
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-sm font-semibold text-slate-700">
        Stream-Einblendung (OBS)
      </h2>
      <p className="text-xs text-slate-500">
        Score-Leiste ohne Hintergrund für eine OBS-Browserquelle. Bis zu drei
        Felder wählen — die Reihenfolge der Auswahl ist die Reihenfolge in der
        Leiste. Größe und Lage legt man in OBS fest.
      </p>
      <div className="flex flex-wrap gap-1.5">
        {courts.map((c) => {
          const an = felder.includes(c.court_id);
          const voll = !an && felder.length >= MAX_FELDER;
          return (
            <button
              key={c.court_id}
              onClick={() => umschalten(c.court_id)}
              disabled={voll}
              className={`rounded-md border px-2.5 py-1 text-sm transition-colors ${
                an
                  ? "border-amber-400 bg-amber-100 font-semibold text-amber-900"
                  : "border-slate-200 bg-white text-slate-600 hover:bg-slate-50 disabled:opacity-40"
              }`}
            >
              {an ? `${felder.indexOf(c.court_id) + 1}. ` : ""}
              {c.court}
              {c.location ? ` · ${c.location}` : ""}
            </button>
          );
        })}
      </div>
      <div className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-slate-600">
        <label className="flex items-center gap-1.5">
          <input type="checkbox" checked={nation} onChange={(e) => setNation(e.currentTarget.checked)} />
          Flagge
        </label>
        <label className="flex items-center gap-1.5">
          <input type="checkbox" checked={verein} onChange={(e) => setVerein(e.currentTarget.checked)} />
          Verein
        </label>
        <label className="flex items-center gap-1.5">
          <input type="checkbox" checked={logo} onChange={(e) => setLogo(e.currentTarget.checked)} />
          Turnierlogo
        </label>
      </div>
      {felder.length === 0 ? (
        <p className="text-xs text-slate-400">Erst ein Feld wählen.</p>
      ) : (
        <>
          {lanEnabled && (
            <OverviewLinkRow label="Hallennetz (LAN)" kind="local" url={lan} openUrl={vorschau} />
          )}
          {cloudEnabled && cloud && (
            <OverviewLinkRow label="Über die Cloud" kind="online" url={cloud} openUrl={cloud} />
          )}
        </>
      )}
      <p className="text-xs text-slate-400">
        Ob Flagge und Verein überhaupt mitkommen, legen die Häkchen
        „Stream-Einblendung" im Setup fest — die Häkchen hier können nur
        ausblenden. Läuft OBS auf diesem
        PC, geht auch <code>localhost</code> statt <code>bts-light.local</code>.
      </p>
    </section>
  );
}

/**
 * Baukasten der Stream-Werbung (Spec stream-werbung, ADR 0092): Darstellung,
 * Hintergrund und — beim Band — Tempo wählen, Adresse kopieren. Welche Bilder
 * erscheinen, steuert allein das Häkchen „Stream" je Werbebild im Setup.
 */
function StreamWerbungBaukasten({
  lanEnabled,
  cloudEnabled,
  relayBase,
}: {
  lanEnabled: boolean;
  cloudEnabled: boolean;
  relayBase: string;
}) {
  const [modus, setModus] = useState<NonNullable<StreamWerbungOptionen["modus"]>>("rotation");
  const [hintergrund, setHintergrund] =
    useState<NonNullable<StreamWerbungOptionen["hintergrund"]>>("transparent");
  const [tempo, setTempo] = useState<NonNullable<StreamWerbungOptionen["tempo"]>>("mittel");
  const opt = { modus, hintergrund, tempo };
  const lan = streamWerbungLink("http://bts-light.local:8088", opt);
  const vorschau = streamWerbungLink("http://localhost:8088", opt);
  const cloud = relayBase ? streamWerbungLink(relayBase, opt) : "";
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-sm font-semibold text-slate-700">Stream-Werbung (OBS)</h2>
      <p className="text-xs text-slate-500">
        Sponsoren ohne Hintergrund für eine eigene OBS-Browserquelle. Es
        erscheinen nur Werbebilder mit dem Häkchen „Stream" im Setup. Größe
        und Lage legt man in OBS fest.
      </p>
      <Segmente
        titel="Darstellung"
        wert={modus}
        setzen={setModus}
        optionen={[
          ["rotation", "Rotierend"],
          ["reihe", "Nebeneinander"],
          ["band", "Laufband"],
        ]}
      />
      <Segmente
        titel="Hintergrund"
        wert={hintergrund}
        setzen={setHintergrund}
        optionen={[
          ["transparent", "Transparent"],
          ["kachel", "Kachel in Bildfarbe"],
        ]}
      />
      {modus === "band" && (
        <Segmente
          titel="Tempo"
          wert={tempo}
          setzen={setTempo}
          optionen={[
            ["langsam", "Langsam"],
            ["mittel", "Mittel"],
            ["schnell", "Schnell"],
          ]}
        />
      )}
      {lanEnabled && (
        <OverviewLinkRow label="Hallennetz (LAN)" kind="local" url={lan} openUrl={vorschau} />
      )}
      {cloudEnabled && cloud && (
        <OverviewLinkRow label="Über die Cloud" kind="online" url={cloud} openUrl={cloud} />
      )}
      <p className="text-xs text-slate-400">
        Ohne angehakte Bilder bleibt die Ebene leer. Über die Cloud kommt ein
        neues Häkchen nach rund einer Minute im Stream an.
      </p>
    </section>
  );
}

/** Eine Reihe Segment-Knöpfe mit Beschriftung (Stream-Werbung). */
function Segmente<T extends string>({
  titel,
  wert,
  setzen,
  optionen,
}: {
  titel: string;
  wert: T;
  setzen: (w: T) => void;
  optionen: [T, string][];
}) {
  return (
    <div className="flex flex-wrap items-center gap-1.5 text-sm">
      <span className="w-24 text-xs text-slate-500">{titel}</span>
      {optionen.map(([w, text]) => (
        <button
          key={w}
          onClick={() => setzen(w)}
          className={`rounded-md border px-2.5 py-1 transition-colors ${
            w === wert
              ? "border-amber-400 bg-amber-100 font-semibold text-amber-900"
              : "border-slate-200 bg-white text-slate-600 hover:bg-slate-50"
          }`}
        >
          {text}
        </button>
      ))}
    </div>
  );
}

/**
 * Eine Zeile der Court-Übersicht-Links: Icon je Art (Online/Lokal/Halle),
 * Label, die kopierbare Adresse und ein „Öffnen"-Button (Vorschau am PC bzw.
 * der öffentliche Liveticker im Browser).
 */
function OverviewLinkRow({
  label,
  kind,
  url,
  openUrl,
}: {
  label: string;
  kind: "online" | "local" | "hall";
  url: string;
  openUrl: string;
}) {
  const Icon = kind === "online" ? Globe : kind === "hall" ? LayoutGrid : Tv;
  return (
    <div className="flex items-center gap-3 rounded-lg border border-slate-200 bg-white p-2.5 shadow-sm">
      <Icon size={18} className="shrink-0 text-slate-400" />
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-xs font-medium text-slate-600">
          {label}
        </span>
        <code className="truncate text-sm text-slate-800">{url}</code>
      </div>
      <button
        onClick={() => void openExternal(openUrl)}
        title="Im Browser öffnen"
        className="shrink-0 rounded-md p-1.5 text-slate-400 transition-colors
                   hover:bg-slate-100 hover:text-slate-700"
      >
        <ExternalLink size={16} />
      </button>
      <CopyButton url={url} />
    </div>
  );
}

/** Kleiner Button, der die Monitor-Adresse in die Zwischenablage kopiert. */
function CopyButton({ url }: { url: string }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      /* Zwischenablage nicht verfügbar – ignorieren */
    }
  }
  return (
    <button
      onClick={copy}
      title="Adresse kopieren"
      className="shrink-0 rounded-md p-1.5 text-slate-400 transition-colors
                 hover:bg-slate-100 hover:text-slate-700"
    >
      {copied ? (
        <Check size={16} className="text-emerald-600" />
      ) : (
        <Copy size={16} />
      )}
    </button>
  );
}
