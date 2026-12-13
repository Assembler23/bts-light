import { useEffect, useState } from "react";
import {
  Battery,
  BatteryCharging,
  BatteryWarning,
  Check,
  Cloud,
  Copy,
  ExternalLink,
  Info,
  LayoutGrid,
  Megaphone,
  QrCode,
  Settings2,
  ShieldCheck,
  Tablet,
  Wifi,
} from "lucide-react";
import { meetingpointLinks, openExternal, tabletOverview } from "../api";
import { HallFilter } from "../components/HallFilter";
import type {
  AnnounceConfig,
  AppConfig,
  AzureTtsConfig,
  CourtOverview,
  MeetingpointLink,
  TabletInfo,
} from "../types";
import { PreparationPanel } from "./PreparationPanel";
import { TabletEinstellungen } from "./einstellungen/TabletAbschnitte";

interface Props {
  /** Ansage-Einstellungen — werden an den „In Vorbereitung"-Tab
   *  durchgereicht, der je gerufenem Spiel eine Hallen-Ansage anbietet. */
  announce: AnnounceConfig;
  azureTts?: AzureTtsConfig;
  /** Für den Unterreiter „Einstellungen“ (Spec einstellungen-entschlacken). */
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
  /** Unterreiter beim Öffnen — ein Suchtreffer springt direkt dorthin. */
  startTab?: TabletTab;
}

type TabletTab = "overview" | "preparation" | "qr" | "einstellungen";

/** Eine adressierbare Verbindung eines Felds: ein Verbindungsweg mit
 *  Court-URL und QR-URL. Im Doppelmodus hat ein Feld zwei davon. */
interface CourtAddress {
  /** Verbindungsweg – steuert Badge und Icon. */
  kind: "lan" | "lan-tls" | "cloud";
  /** Adresse, die am Spielfeld im Browser geöffnet wird. */
  courtUrl: string;
  /** URL des QR-Code-Bilds. */
  qrUrl: string;
}

/**
 * Tablet-Spielzettel-Seite mit drei Tabs: „Übersicht" zeigt den Live-Stand
 * aller Felder (Tablet-Verbindung, Akku) für die Turnierleitung;
 * „In Vorbereitung" ruft eingeplante Spiele in die Vorbereitung;
 * „QR-Codes" die Adressen/QR-Codes zum Einrichten der Tablets. Pollt
 * den Tablet-Server alle 2 s.
 */
export function TabletPanel({
  announce,
  azureTts,
  config,
  onConfigSaved,
  startTab,
}: Props) {
  const [info, setInfo] = useState<TabletInfo | null>(null);
  // Die groß angezeigte QR-Zoom-Ansicht: Feld + die angetippte Adresse
  // (im Doppelmodus hat ein Feld LAN und Cloud).
  const [zoom, setZoom] = useState<{
    court: CourtOverview;
    address: CourtAddress;
  } | null>(null);
  const [tab, setTab] = useState<TabletTab>(startTab ?? "overview");
  useEffect(() => {
    if (startTab) setTab(startTab);
  }, [startTab]);
  // Hallen-Filter (null = alle) für Übersicht + QR-Codes.
  const [hallFilter, setHallFilter] = useState<string | null>(null);
  // Adressen der Meetingpoint-Seite (leer, solange der Meetingpoint aus ist).
  const [mpLinks, setMpLinks] = useState<MeetingpointLink[]>([]);
  const [mpZoom, setMpZoom] = useState<MeetingpointLink | null>(null);

  useEffect(() => {
    let active = true;
    const tick = () => {
      tabletOverview()
        .then((i) => {
          if (active) setInfo(i);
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

  // Meetingpoint-Adressen nur, solange der QR-Reiter offen ist — der Kern
  // rechnet dafür QR-Codes je Halle und Weg.
  useEffect(() => {
    if (tab !== "qr") return;
    let active = true;
    const laden = () => {
      meetingpointLinks()
        .then((l) => {
          if (active) setMpLinks(l);
        })
        .catch(() => {});
    };
    laden();
    const id = setInterval(laden, 5000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [tab]);

  const host = info?.server_host ?? "";
  const hostTls = info?.server_host_tls ?? "";
  const relayBase = info?.relay_base ?? "";
  // LAN und Cloud sind unabhängig schaltbar – im Doppelmodus beide aktiv.
  // Fallback bei noch nicht geladenem `info`: LAN, wie bisher.
  const lanEnabled = info?.lan_enabled ?? true;
  const cloudEnabled = info?.cloud_enabled ?? false;
  // Reiner Cloud-Modus → der LAN-spezifische Firewall-Hinweis entfällt.
  const cloudOnly = cloudEnabled && !lanEnabled;
  const courts = info?.courts ?? [];
  // Pro Feld die Liste seiner Verbindungs-Adressen (CourtID-basiert). Im
  // Einzelmodus genau ein Eintrag – die Seite rendert dann wie zuvor.
  const courtAddresses = (courtId: number): CourtAddress[] => {
    const list: CourtAddress[] = [];
    if (lanEnabled) {
      list.push({
        kind: "lan",
        courtUrl: `http://${host}/court/${courtId}`,
        qrUrl: `http://${host}/qr/${courtId}`,
      });
      // Verschlüsselter Weg ZUSÄTZLICH, nicht statt (ADR 0047). Der
      // Klartext-Weg bleibt die Vorgabe: Ein Wechsel der Adresse ist ein
      // Origin-Wechsel, und das Tablet hält sein noch nicht bestätigtes
      // Ergebnis im localStorage der alten Origin. Umstellen daher nur
      // zwischen Turnieren.
      if (hostTls) {
        list.push({
          kind: "lan-tls",
          courtUrl: `https://${hostTls}/court/${courtId}`,
          qrUrl: `http://${host}/qr/${courtId}?tls=1`,
        });
      }
    }
    if (cloudEnabled) {
      list.push({
        kind: "cloud",
        courtUrl: `${relayBase}/court/${courtId}`,
        qrUrl: `${relayBase}/qr/${courtId}`,
      });
    }
    return list;
  };
  // Mehrere Adressen je Feld – dann eine Spalte, damit sie nebeneinander
  // Platz haben. Genau eine Adresse: zweispaltig wie bisher.
  //
  // Zählt die tatsächlichen Adressen statt „LAN und Cloud", seit der
  // verschlüsselte Weg (ADR 0047) dazukam: Auch LAN allein liefert damit
  // zwei QR-Codes je Feld, und die sehen einander zum Verwechseln ähnlich.
  const mehrereAdressen = courts.some(
    (c) => courtAddresses(c.court_id).length > 1,
  );

  // Hallenweise Gruppierung: je Halle eine Gruppe mit Überschrift. Felder
  // ohne Halle – Ein-Hallen-Turnier oder (im Mehr-Hallen-Fall) nicht
  // zugeordnete Felder – landen in einer Gruppe ohne Überschrift. Ein-
  // Hallen-Turniere sehen damit aus wie ein flaches Raster, unverändert.
  const courtGroups = groupByHall(courts);
  // Hallen des Turniers (für den Filter) + bei aktivem Filter nur die gewählte.
  const allHalls = [
    ...new Set(courts.map((c) => c.location).filter((l) => l !== "")),
  ].sort((a, b) => a.localeCompare(b, "de"));
  const visibleGroups =
    hallFilter === null
      ? courtGroups
      : courtGroups.filter((g) => g.location === hallFilter);

  return (
    <main className="mx-auto flex min-h-full max-w-4xl flex-col gap-5 p-6 text-slate-800">
      <header className="flex items-center gap-3">
        <div className="flex-1">
          <h1 className="text-2xl font-semibold leading-tight">
            Tablet-Spielzettel
          </h1>
          <p className="text-sm text-slate-500">
            {courts.length > 0
              ? `${courts.length} Spielfelder`
              : "Einrichtung & Felder-Übersicht"}
          </p>
        </div>
        <ModeBadge lanEnabled={lanEnabled} cloudEnabled={cloudEnabled} />
      </header>

      {/* Tab-Leiste: Übersicht, Vorbereitung, QR-Codes, Einstellungen. Steht
          auch ohne geladene Felder da — die Einstellungen brauchen keine. */}
      <div className="flex gap-1 border-b border-slate-200">
        <button
          onClick={() => setTab("overview")}
          className={`-mb-px inline-flex items-center gap-1.5 border-b-2 px-3.5
                      py-2 text-sm font-medium transition-colors ${
                        tab === "overview"
                          ? "border-slate-800 text-slate-800"
                          : "border-transparent text-slate-500 hover:text-slate-700"
                      }`}
        >
          <LayoutGrid size={15} />
          Übersicht
        </button>
        <button
          onClick={() => setTab("preparation")}
          className={`-mb-px inline-flex items-center gap-1.5 border-b-2 px-3.5
                      py-2 text-sm font-medium transition-colors ${
                        tab === "preparation"
                          ? "border-slate-800 text-slate-800"
                          : "border-transparent text-slate-500 hover:text-slate-700"
                      }`}
        >
          <Megaphone size={15} />
          In Vorbereitung
        </button>
        <button
          onClick={() => setTab("qr")}
          className={`-mb-px inline-flex items-center gap-1.5 border-b-2 px-3.5
                      py-2 text-sm font-medium transition-colors ${
                        tab === "qr"
                          ? "border-slate-800 text-slate-800"
                          : "border-transparent text-slate-500 hover:text-slate-700"
                      }`}
        >
          <QrCode size={15} />
          QR-Codes
        </button>
        <button
          onClick={() => setTab("einstellungen")}
          className={`-mb-px inline-flex items-center gap-1.5 border-b-2 px-3.5
                      py-2 text-sm font-medium transition-colors ${
                        tab === "einstellungen"
                          ? "border-slate-800 text-slate-800"
                          : "border-transparent text-slate-500 hover:text-slate-700"
                      }`}
        >
          <Settings2 size={15} />
          Einstellungen
        </button>
      </div>

      {tab === "einstellungen" ? (
        <TabletEinstellungen config={config} onConfigSaved={onConfigSaved} />
      ) : courts.length === 0 ? (
        <p className="rounded-xl border border-slate-200 bg-white p-5 text-sm text-slate-500 shadow-sm">
          Noch keine Spielfelder geladen. Starte den Liveticker (BTP muss
          verbunden sein) – danach erscheinen hier die Tablet-Adressen für
          alle Felder. Die Zahl der Tablets ist nicht begrenzt.
        </p>
      ) : (
        <>
          {/* Hallen-Filter – gilt für Übersicht und QR-Codes (nicht Vorbereitung). */}
          {tab !== "preparation" && (
            <HallFilter
              halls={allHalls}
              value={hallFilter}
              onChange={setHallFilter}
            />
          )}

          {tab === "overview" && (
            <section className="flex flex-col gap-2">
              <p className="text-xs text-slate-500">
                Live-Stand aller Felder mit Tablet-Verbindung und Akkustand.
              </p>
              {visibleGroups.map((g) => {
                const online = g.courts.filter((c) => c.tablet_connected).length;
                return (
                  <div key={g.location} className="flex flex-col gap-2">
                    <HallHeading
                      name={g.location}
                      summary={`${online}/${g.courts.length} Tablets verbunden`}
                    />
                    <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                      {g.courts.map((c) => (
                        <CourtCard key={c.court_id} court={c} />
                      ))}
                    </div>
                  </div>
                );
              })}
            </section>
          )}

          {tab === "preparation" && (
            <PreparationPanel announce={announce} azureTts={azureTts} />
          )}

          {tab === "qr" && (
            <section className="flex flex-col gap-3">
              {/* Firewall-Hinweis – nur sinnvoll, solange überhaupt ein
                  LAN-Weg aktiv ist (reiner Cloud-Modus = kein Hinweis). */}
              {!cloudOnly && (
                <div className="flex gap-2.5 rounded-xl border border-amber-200 bg-amber-50 p-3.5 text-sm text-amber-900">
                  <Info size={18} className="mt-0.5 shrink-0 text-amber-500" />
                  <p>
                    <span className="font-medium">
                      Bekommen die Tablets keine Verbindung?
                    </span>{" "}
                    Auf IT-verwalteten Turnier-PCs blockiert die Firewall oft
                    den Zugriff im lokalen Netz. Dann in den Einstellungen die
                    Tablet-Verbindung auf{" "}
                    <span className="font-medium">
                      „Über badhub.de (Cloud)"
                    </span>{" "}
                    umstellen – das funktioniert auch hinter gesperrten
                    Firewalls.
                  </p>
                </div>
              )}
              <p className="text-xs text-slate-500">
                Am Spielfeld die Adresse im Browser öffnen oder den QR-Code
                scannen (auf den QR tippen zeigt ihn groß).{" "}
                {mehrereAdressen
                  ? "Je Feld stehen LAN- und Cloud-Adresse bereit – die passende für die jeweilige Halle wählen."
                  : cloudOnly
                    ? "Tablet und PC brauchen je eine Internet-Verbindung – kein gemeinsames WLAN nötig."
                    : "Tablet und dieser PC müssen im selben WLAN sein."}
              </p>
              {mpLinks.length > 0 && (
                <MeetingpointLinks
                  links={mpLinks.filter(
                    (l) => hallFilter === null || l.hall === "" || l.hall === hallFilter,
                  )}
                  mehrereWege={new Set(mpLinks.map((l) => l.kind)).size > 1}
                  onZoom={setMpZoom}
                />
              )}
              {visibleGroups.map((g) => (
                <div key={g.location} className="flex flex-col gap-2">
                  <HallHeading name={g.location} />
                  <div
                    className={`grid grid-cols-1 gap-2 ${
                      mehrereAdressen ? "" : "sm:grid-cols-2"
                    }`}
                  >
                    {g.courts.map((c) => (
                      <QrCard
                        key={c.court_id}
                        court={c}
                        addresses={courtAddresses(c.court_id)}
                        onZoom={(address) => setZoom({ court: c, address })}
                      />
                    ))}
                  </div>
                </div>
              ))}
            </section>
          )}
        </>
      )}

      {mpZoom !== null && (
        <div
          onClick={() => setMpZoom(null)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-6"
        >
          <div className="flex flex-col items-center rounded-xl bg-white p-6 text-center">
            <div
              className="bg-white [&>svg]:h-full [&>svg]:w-full"
              style={{ width: "min(72vw, 72vh)", height: "min(72vw, 72vh)" }}
              // Der QR-Code kommt als SVG aus dem Kern.
              dangerouslySetInnerHTML={{ __html: mpZoom.qr_svg }}
            />
            <div className="mt-3 flex items-center gap-2 text-lg font-semibold">
              Meetingpoint{mpZoom.hall ? ` · ${mpZoom.hall}` : ""}
              <AddressBadge kind={mpZoom.kind} />
            </div>
            <div className="mt-1 max-w-[20rem] text-sm">
              <AddressLink url={mpZoom.url} umbruch />
            </div>
            <div className="mt-3 text-xs text-slate-400">
              Zum Schließen tippen
            </div>
          </div>
        </div>
      )}

      {zoom !== null && (
        <div
          onClick={() => setZoom(null)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-6"
        >
          <div className="flex flex-col items-center rounded-xl bg-white p-6 text-center">
            <img
              src={zoom.address.qrUrl}
              alt=""
              className="bg-white"
              style={{ width: "min(72vw, 72vh)", height: "min(72vw, 72vh)" }}
            />
            <div className="mt-3 flex items-center gap-2 text-lg font-semibold">
              {zoom.court.court}
              {mehrereAdressen && <AddressBadge kind={zoom.address.kind} />}
            </div>
            <div className="mt-1 max-w-[20rem] text-sm">
              <AddressLink url={zoom.address.courtUrl} umbruch />
            </div>
            <div className="mt-3 text-xs text-slate-400">
              Zum Schließen tippen
            </div>
          </div>
        </div>
      )}
    </main>
  );
}

/**
 * Gruppiert die Felder hallenweise: eine Gruppe je distinktem `location`-Wert
 * (in Erst-Vorkommens-Reihenfolge). Felder ohne Halle landen in einer Gruppe
 * mit leerem Namen, die ans Ende sortiert wird – so geht kein Feld verloren.
 * Bei einem Ein-Hallen-Turnier entsteht genau diese eine namenlose Gruppe,
 * der Aufrufer rendert sie ohne Überschrift wie ein flaches Raster.
 */
function groupByHall(
  courts: CourtOverview[],
): { location: string; courts: CourtOverview[] }[] {
  const groups: { location: string; courts: CourtOverview[] }[] = [];
  for (const c of courts) {
    const loc = c.location || "";
    let g = groups.find((x) => x.location === loc);
    if (!g) {
      g = { location: loc, courts: [] };
      groups.push(g);
    }
    g.courts.push(c);
  }
  // Gruppe ohne Halle ans Ende (stabile Sortierung lässt die Hallen-
  // Reihenfolge sonst unangetastet).
  groups.sort((a, b) => Number(a.location === "") - Number(b.location === ""));
  return groups;
}

/** Hallen-Überschrift über einer Feld-Gruppe; ohne Hallenname (leer) nichts.
 *  `summary` zeigt optional eine Kurz-Zusammenfassung (z. B. Tablets online). */
function HallHeading({ name, summary }: { name: string; summary?: string }) {
  if (!name) return null;
  return (
    <div className="mt-1 flex items-baseline justify-between gap-2">
      <h3 className="text-sm font-semibold text-slate-600">{name}</h3>
      {summary && <span className="text-xs text-slate-400">{summary}</span>}
    </div>
  );
}

/**
 * Eine QR-Code-Karte für ein Feld. `addresses` ist die Liste der
 * Verbindungswege: im Einzelmodus ein Eintrag (rendert exakt wie zuvor),
 * im Doppelmodus zwei – dann je Weg ein QR-Code mit „LAN"-/„Cloud"-Badge.
 */
function QrCard({
  court,
  addresses,
  onZoom,
}: {
  court: CourtOverview;
  addresses: CourtAddress[];
  onZoom: (address: CourtAddress) => void;
}) {
  const both = addresses.length > 1;
  return (
    <div className="flex flex-col gap-2 rounded-lg border border-slate-200 bg-white p-2 shadow-sm">
      <div className="truncate px-1 text-sm font-medium">{court.court}</div>
      {addresses.map((addr) => (
        <div key={addr.kind} className="flex items-center gap-3">
          <button
            onClick={() => onZoom(addr)}
            title="QR-Code groß anzeigen"
            className="shrink-0 rounded bg-white"
          >
            <img
              src={addr.qrUrl}
              alt=""
              width={64}
              height={64}
              className="block"
            />
          </button>
          <div className="min-w-0 flex-1">
            {both && <AddressBadge kind={addr.kind} />}
            <div className="truncate text-xs">
              <AddressLink url={addr.courtUrl} />
            </div>
          </div>
          <CopyUrlButton url={addr.courtUrl} />
        </div>
      ))}
    </div>
  );
}

/**
 * Adressen der Meetingpoint-Seite (Spec `meetingpoint-spielbereit`): je Halle
 * und Verbindungsweg ein QR-Code zum Scannen am Meetingpoint-Gerät. Die
 * Seite ist zum Einchecken da — deshalb der Hinweis, die Adresse nicht
 * auszuhängen (ADR 0074).
 */
function MeetingpointLinks({
  links,
  mehrereWege,
  onZoom,
}: {
  links: MeetingpointLink[];
  mehrereWege: boolean;
  onZoom: (link: MeetingpointLink) => void;
}) {
  return (
    <div className="flex flex-col gap-2 rounded-lg border border-sky-200 bg-sky-50/40 p-2">
      <h3 className="px-1 text-sm font-semibold text-slate-600">
        Meetingpoint-Seite
      </h3>
      <p className="px-1 text-xs text-slate-500">
        Am Meetingpoint-Tablet oder Touch-Bildschirm öffnen: Dort checken sich
        die gerufenen Spieler ein. Die Adresse nicht aushängen — wer sie kennt,
        kann ein- und auschecken.
      </p>
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {links.map((l) => (
          <div
            key={`${l.hall}|${l.kind}`}
            className="flex items-center gap-3 rounded-lg border border-slate-200 bg-white p-2 shadow-sm"
          >
            <button
              onClick={() => onZoom(l)}
              title="QR-Code groß anzeigen"
              // Das SVG aus dem Kern hat feste 220 px — ohne die `[&>svg]`-Regel
              // ragte es aus dem kleinen Knopf heraus.
              className="h-16 w-16 shrink-0 overflow-hidden rounded bg-white [&>svg]:h-full [&>svg]:w-full"
              // Der QR-Code kommt als SVG aus dem Kern.
              dangerouslySetInnerHTML={{ __html: l.qr_svg }}
            />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5">
                {l.hall && (
                  <span className="truncate text-sm font-medium">{l.hall}</span>
                )}
                {mehrereWege && <AddressBadge kind={l.kind} />}
              </div>
              <div className="truncate text-xs">
                <AddressLink url={l.url} />
              </div>
            </div>
            <CopyUrlButton url={l.url} />
          </div>
        ))}
      </div>
    </div>
  );
}

/** Kleines Badge zur Kennzeichnung eines Verbindungswegs. */
function AddressBadge({ kind }: { kind: "lan" | "lan-tls" | "cloud" }) {
  const stil =
    kind === "cloud"
      ? "bg-sky-100 text-sky-700"
      : kind === "lan-tls"
        ? "bg-emerald-100 text-emerald-700"
        : "bg-slate-200 text-slate-600";
  return (
    <span
      className={`mb-0.5 inline-flex items-center gap-1 rounded-full px-2 py-0.5
                  text-[10px] font-medium ${stil}`}
      // Der Zusatznutzen ist erklärungsbedürftig: Nur über den
      // verschlüsselten Weg meldet ein Tablet seinen Akkustand (Secure
      // Context), und dafür ist einmalig die Zertifikatswarnung zu
      // bestätigen.
      title={
        kind === "lan-tls"
          ? "Verschlüsselt — einmalig die Zertifikatswarnung bestätigen; danach zeigt das Tablet seinen Akkustand"
          : undefined
      }
    >
      {kind === "cloud" ? (
        <Cloud size={11} />
      ) : kind === "lan-tls" ? (
        <ShieldCheck size={11} />
      ) : (
        <Wifi size={11} />
      )}
      {kind === "cloud" ? "Cloud" : kind === "lan-tls" ? "LAN 🔒" : "LAN"}
    </span>
  );
}

/**
 * Verbindungsart-Badge im Seitenkopf. Zeigt im Doppelmodus „LAN + Cloud",
 * sonst genau einen Weg – wie bisher.
 */
function ModeBadge({
  lanEnabled,
  cloudEnabled,
}: {
  lanEnabled: boolean;
  cloudEnabled: boolean;
}) {
  const both = lanEnabled && cloudEnabled;
  const cloudOnly = cloudEnabled && !lanEnabled;
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1
                  text-xs font-medium ${
                    cloudOnly
                      ? "bg-sky-100 text-sky-700"
                      : "bg-slate-200 text-slate-600"
                  }`}
      title={
        both
          ? "Doppelmodus: Tablets verbinden per LAN und über badhub.de"
          : cloudOnly
            ? "Cloud-Modus: Tablets verbinden über badhub.de"
            : "LAN-Modus: Tablets verbinden im lokalen Netz"
      }
    >
      {cloudOnly ? <Cloud size={14} /> : <Wifi size={14} />}
      {both ? "LAN + Cloud" : cloudOnly ? "Cloud" : "LAN"}
    </span>
  );
}

function CourtCard({ court }: { court: CourtOverview }) {
  const team1 = court.team1.join(" / ") || "—";
  const team2 = court.team2.join(" / ") || "—";
  const hasMatch = court.match_name !== "" || court.team1.length > 0;
  const cardClass = court.injury
    ? "border-rose-400 bg-rose-50"
    : court.official_call
      ? "border-amber-400 bg-amber-50"
      : "border-slate-200 bg-white";

  return (
    <div className={`rounded-lg border p-3 shadow-sm ${cardClass}`}>
      {(court.injury || court.official_call) && (
        <div className="mb-1 flex flex-wrap gap-x-3 text-xs font-semibold">
          {court.injury && (
            <span className="text-rose-700">✚ Verletzung / Behandlung</span>
          )}
          {court.official_call && (
            <span className="text-amber-700">📣 Turnierleitung gerufen</span>
          )}
        </div>
      )}
      <div className="flex items-center justify-between gap-2">
        <span className="truncate font-medium">{court.court}</span>
        <span className="flex shrink-0 items-center gap-2 text-xs text-slate-500">
          {court.battery && <BatteryBadge battery={court.battery} />}
          <span className="flex items-center gap-1.5">
            <span
              className={`h-2 w-2 rounded-full ${
                court.tablet_connected ? "bg-emerald-500" : "bg-slate-300"
              }`}
            />
            {court.tablet_connected ? "Tablet" : "kein Tablet"}
          </span>
        </span>
      </div>
      {hasMatch ? (
        <>
          {court.match_name !== "" && (
            <div className="mt-0.5 truncate text-xs text-slate-500">
              {court.match_name}
            </div>
          )}
          <div className="mt-1 flex justify-between gap-3 text-sm">
            <span className="min-w-0 truncate">{team1}</span>
            <span className="shrink-0 font-mono font-semibold tabular-nums">
              {court.sets.map((s) => s[0]).join("  ")}
            </span>
          </div>
          <div className="flex justify-between gap-3 text-sm">
            <span className="min-w-0 truncate">{team2}</span>
            <span className="shrink-0 font-mono font-semibold tabular-nums">
              {court.sets.map((s) => s[1]).join("  ")}
            </span>
          </div>
          {court.scorekeeper.length > 0 && (
            <div
              className="mt-1 flex items-center gap-1 truncate text-xs text-slate-400"
              title="Zähltafelbediener (Verlierer des Vorspiels)"
            >
              <Tablet size={12} className="shrink-0" />
              <span className="truncate">{court.scorekeeper.join(" / ")}</span>
            </div>
          )}
        </>
      ) : (
        <div className="mt-1 text-sm text-slate-400">frei</div>
      )}
    </div>
  );
}

/** Tablet-Adresse als Link: öffnet sie im Standardbrowser des Turnier-PCs
 *  (R1: über den Rust-Öffner, der nur https, Loopback und den eigenen
 *  LAN-Server zulässt). `stopPropagation`, damit der Klick in der
 *  QR-Vergrößerung das Overlay nicht schließt. `umbruch`: ganze Adresse
 *  zeigen (Vergrößerung) statt abzuschneiden (Liste). Lehnt der Kern ab —
 *  etwa weil der PC gerade eine andere IP hat als die angezeigte —, steht
 *  der Grund kurz unter dem Link statt eines stummen Klicks. */
function AddressLink({ url, umbruch = false }: { url: string; umbruch?: boolean }) {
  const [fehler, setFehler] = useState("");
  return (
    <span className="inline-flex max-w-full flex-col items-start">
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          setFehler("");
          openExternal(url).catch((err) => {
            setFehler(String(err));
            setTimeout(() => setFehler(""), 4000);
          });
        }}
        title="Im Browser öffnen"
        className="inline-flex max-w-full items-center gap-1 text-left text-slate-500
                   underline decoration-slate-300 underline-offset-2 transition-colors
                   hover:text-sky-700 hover:decoration-sky-400"
      >
        <span className={umbruch ? "break-all" : "truncate"}>{url}</span>
        <ExternalLink size={12} className="shrink-0" />
      </button>
      {fehler && <span className="text-xs text-rose-600">{fehler}</span>}
    </span>
  );
}

/** Kleiner Button, der eine Tablet-Adresse in die Zwischenablage kopiert. */
function CopyUrlButton({ url }: { url: string }) {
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

/** Akkustand-Anzeige eines Tablets (nur Android/Chrome liefern ihn). */
function BatteryBadge({
  battery,
}: {
  battery: { percent: number; charging: boolean };
}) {
  const { percent, charging } = battery;
  const color =
    percent < 20
      ? "text-rose-600"
      : percent < 50
        ? "text-amber-600"
        : "text-slate-500";
  const Icon = charging
    ? BatteryCharging
    : percent < 20
      ? BatteryWarning
      : Battery;
  return (
    <span
      className={`flex items-center gap-1 tabular-nums ${color}`}
      title={charging ? "Tablet-Akku (lädt)" : "Tablet-Akku"}
    >
      <Icon size={14} />
      {percent}%
    </span>
  );
}
