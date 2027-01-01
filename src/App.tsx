import { useEffect, useState } from "react";
import {
  cloudSlaves,
  fetchPronunciations,
  getStatus,
  internetStatus,
  loadConfig,
  saveConfig,
  startSync,
  stopSync,
  takeWiederanlauf,
  wifiStatus,
} from "./api";
import { setLegacyOutput, setSharedOverrides } from "./io/announcer";
import { wirksameTurnierGuid } from "./tournamentGuid";
import { AlertBanner } from "./components/AlertBanner";
import { AzureFallbackBanner } from "./components/AzureFallbackBanner";
import { AnsageAusgabeBanner } from "./components/AnsageAusgabeBanner";
import { PrintWarningBanner } from "./components/PrintWarningBanner";
import { TpFundBanner } from "./components/TpFundBanner";
import { AutoAssignPauseBanner } from "./components/AutoAssignPauseBanner";
import { SlaveConnectBanner } from "./components/SlaveConnectBanner";
import { AppShell } from "./components/AppShell";
import { Footer } from "./components/Footer";
import { CloudAnnounceSlave } from "./components/CloudAnnounceSlave";
import { FreetextAnnouncer } from "./components/FreetextAnnouncer";
import { AnnounceJobPlayer } from "./components/AnnounceJobPlayer";
import { AnsageVertoner } from "./components/AnsageVertoner";
import { MatchAnnouncer } from "./components/MatchAnnouncer";
import type { NavView } from "./components/SideNav";
import { springeZuAbschnitt } from "./io/sprung";
import { ABSCHNITTE } from "./io/einstellungsIndex.mjs";
import { SpielbetriebPage } from "./pages/SpielbetriebPage";
import { hatUngespeichertes } from "./pages/einstellungen/teilSpeichern";
import { UpdateBanner, UpdateProvider } from "./components/UpdateBanner";
import { WalkoverPanel } from "./components/WalkoverPanel";
import { AnnouncePage } from "./pages/AnnouncePage";
import { CourtMonitorPanel } from "./pages/CourtMonitorPanel";
import { Dashboard } from "./pages/Dashboard";
import { FieldOverviewPage } from "./pages/FieldOverviewPage";
import { MaintenancePage } from "./pages/MaintenancePage";
import { SetupWizard } from "./pages/SetupWizard";
import { TabletPanel } from "./pages/TabletPanel";
import { TlWebPanel } from "./pages/TlWebPanel";
import { CheckinPanel } from "./pages/CheckinPanel";
import { OfficialsPanel } from "./pages/OfficialsPanel";
import { WinnersPage } from "./pages/WinnersPage";
import type {
  AppConfig,
  InternetStatus,
  SlaveInfo,
  SyncStatus,
  WifiStatus,
} from "./types";

// "loading"/"wizard" sind Sonderzustände ohne Shell; alles andere sind die
// über die Seitenleiste erreichbaren Bereiche (NavView).
type View = "loading" | "wizard" | NavView;

function defaultConfig(): AppConfig {
  return {
    btp: { host: "127.0.0.1", port: 9901, password: null },
    badhub: {
      url: "https://badhub.de/api/live_update.php",
      password: "",
      live_url: "",
    },
    // Neuinstallation: Diagnose-Logs sind AN (Opt-out im Assistenten) —
    // spiegelt AppConfig::neu_installation() in Rust. Greift nur, solange
    // load_config() noch nicht geantwortet hat; die Wahrheit kommt von dort.
    upload_logs: true,
    install_id: "",
    tournament_uuid: "",
    connection_mode: "lan",
    slave_mode: false,
    master_namespace: "",
    announce: {
      enabled: false,
      language_mode: "auto",
      voice_de: "",
      voice_en: "",
      rate: 0.8,
      gong: false,
      name_overrides: [],
      name_overrides_enabled: true,
      announce_hall: "",
      saved_announcements: [],
      share_corrections: false,
      announce_scorekeeper: true,
      announce_umpire: true,
      announce_hall_name: true,
      page_audio: false,
      legacy_output: false,
      output_device: "",
      output_device_name: "",
    },
    azure_tts: {
      enabled: false,
      region: "",
      key: "",
      voice: "de-DE-SeraphinaMultilingualNeural",
    },
    court_monitor: {
      enabled: false,
      ad_interval_s: 10,
      show_discipline: true,
      show_round: true,
      show_match_number: true,
      show_timer: true,
      show_match_clock: true,
      show_ads: true,
      layout: "split",
      push_fallback_slow: false,
      name_davor: "flagge",
      name_darunter: "ohne",
      stream_nations: true,
      stream_clubs: false,
    },
    call_timer: {
      enabled: false,
      second_call_minutes: 2,
      third_call_minutes: 4,
      not_started_minutes: 5,
    },
    // Startzeit-Prognose: standardmäßig an (wie der Rust-Default) — reine
    // Anzeige in TL-Web, kein Schreibpfad.
    prediction: {
      enabled: true,
      default_duration_mins: 25,
    },
    scorekeeper: {
      enabled: false,
      break_seconds: 300,
    },
    tp_upload: {
      path: "",
      tournament_uuid: "",
      auto_enabled: false,
      auto_minutes: 15,
      ereignis_enabled: true,
      ereignis_minuten: 5,
      finden_automatisch: true,
      stand: 0,
    },
    print: {
      auto_enabled: false,
      printer_name: "",
    },
    auto_assign: {
      enabled: false,
      wait_minutes: 1,
      pause_minutes: 0,
      active_hall: "",
    },
    checkin: {
      enabled: false,
      tournament_uuid: "",
      missing_names_max: 8,
    },
    // Schiedsrichtermanagement: standardmäßig aus (wie der Rust-Default).
    officials: {
      enabled: false,
      rotation_sr: false,
      rotation_ar: false,
    },
    // Meetingpoint: alles aus (wie der Rust-Default).
    meetingpoint: {
      enabled: false,
      require_umpire: false,
      strict_auto_assign: false,
      auto_call: { mode: "aus", fixed_per_hall: 2, horizon_minutes: 10, buffer: 1, cap_per_hall: 4, only_scheduled: false },
      missing_warn_enabled: false,
      missing_warn_minutes: 5,
      missing_announce_enabled: false,
      missing_announce_minutes: 5,
      field_check_enabled: false,
      announce_text_de: "Bitte zum Meetingpoint gehen.",
      announce_text_en: "Please proceed to the meeting point.",
    },
    discipline_hall_rules: [],
    locked_courts: [],
    tablet_settings_pin: "0000",
    tournament_logo: { data: "", mime: "", background_color: "" },
    // Turnierleitungs-Oberfläche: aus, ohne gekoppelte Geräte (ADR 0010).
    tl_web: { enabled: false, devices: [] },
    // Hallen-Raster: leer = Fließ-Darstellung, wird auf der Felderübersicht gepflegt.
    hall_layouts: [],
    // Vereins-Anzeige (turnierweit): standardmäßig aus.
    display: { show_club_names: false, show_club_logos: false },
  };
}

function App() {
  const [view, setView] = useState<View>("loading");
  const [config, setConfig] = useState<AppConfig>(defaultConfig());
  // Abschnitt, zu dem nach einem Reiterwechsel gesprungen wird (Suchtreffer,
  // Wegweiser, Dashboard-Knopf). `n` zählt, damit derselbe Sprung zweimal
  // hintereinander wieder greift.
  const [sprung, setSprung] = useState<{ abschnitt: string; n: number } | null>(
    null,
  );
  // Offene Rückfrage „Ungespeicherte Änderungen verwerfen?“ — das Ziel des
  // Wechsels, der auf die Antwort wartet.
  // Einrichtungsassistent per Knopf aus den Einstellungen geöffnet (nicht
  // beim ersten Start): dann gibt es „Abbrechen“ zurück zu den Einstellungen.
  const [assistentErneut, setAssistentErneut] = useState(false);
  const [rueckfrage, setRueckfrage] = useState<{
    view: NavView;
    abschnitt?: string;
    /** Ziel ist der Einrichtungsassistent statt eines Reiters. */
    assistent?: boolean;
  } | null>(null);
  // Live-Status zentral – geteilt von Kopfzeile (Start/Stopp) und Status-Seite.
  const [status, setStatus] = useState<SyncStatus | null>(null);
  // WLAN des PCs für die Kopfzeile (zeigt, ob er im btsaccess-Netz hängt).
  const [wifi, setWifi] = useState<WifiStatus | null>(null);
  // Internet-/Uplink-Status (LTE/Cloud erreichbar?) für die Kopfzeile.
  const [internet, setInternet] = useState<InternetStatus | null>(null);
  // Ferne Hallen (Cloud-Slaves) für die Kopfzeilen-Anzeige am Master.
  const [slaves, setSlaves] = useState<SlaveInfo[]>([]);
  // Erst nach dem ersten echten cloudSlaves-Ergebnis wahr — Gate für den
  // SlaveConnectBanner, damit dessen Baseline nicht der leere Anfangszustand ist.
  const [slavesLoaded, setSlavesLoaded] = useState(false);
  const [busy, setBusy] = useState(false);
  // Fehlertext des letzten Start-/Stopp-Versuchs (z. B. „Turnier-GUID fehlt“) —
  // ohne diesen State verpufft ein Fehler von `start_sync` (C1): der Button
  // hört einfach auf zu laden, ohne dass die Turnierleitung erfährt, warum.
  const [runError, setRunError] = useState("");

  // Notfall-Schalter „Alter Abspielweg" an den Announcer weiterreichen
  // (io/ ist kein React-Code und liest die Konfiguration nicht selbst).
  useEffect(() => {
    setLegacyOutput(config.announce.legacy_output === true);
  }, [config.announce.legacy_output]);

  useEffect(() => {
    loadConfig()
      .then((c) => {
        // Installations-ID einmalig erzeugen – sie ordnet hochgeladene
        // Diagnose-Logs einer Installation zu.
        if (!c.install_id) {
          c = { ...c, install_id: crypto.randomUUID() };
          void saveConfig(c);
        }
        setConfig(c);
        // Ist bereits ein Badhub-Passwort hinterlegt UND (im Master-Betrieb)
        // eine gültige Turnier-GUID gesetzt, gilt die App als eingerichtet
        // und zeigt direkt das Dashboard. Ohne die GUID würde „Starten“ erst
        // beim Klick scheitern (ADR 0054, C1) — der Assistent führt stattdessen
        // sofort zum fehlenden Feld. Ein Ansage-Slave braucht keine GUID.
        // Quelle badhub: die GUID kommt aus der Kopplung (wirksameTurnierGuid).
        const brauchtGuid = !c.slave_mode && wirksameTurnierGuid(c) === "";
        const eingerichtet = Boolean(c.badhub.password) && !brauchtGuid;
        setView(eingerichtet ? "dashboard" : "wizard");
        // Wiederanlauf nach einem Update: Den Start übernimmt seit
        // v0.9.434 der Rust-Kern schon beim Programmstart (Spec
        // hotfix-ohne-neustart, E7). Hier wird nur das Ergebnis abgeholt.
        void wiederAnlaufen();
      })
      .catch(() => setView("wizard"));
  }, []);

  /** Ergebnis des Wiederanlaufs im Kern abholen: Status auffrischen, wenn
   *  er gestartet hat; den Grund zeigen, wenn er nicht starten konnte. */
  async function wiederAnlaufen() {
    try {
      const ergebnis = await takeWiederanlauf();
      if (ergebnis.fehler) setRunError(ergebnis.fehler);
      if (ergebnis.gestartet) setStatus(await getStatus());
    } catch (e) {
      setRunError(String(e));
    }
  }

  // Geteiltes Aussprache-Wörterbuch laden: einmal beim Start (nach dem
  // Config-Load, damit die Badhub-URL steht) und danach alle 30 Min, solange
  // Internet da ist. Offline liefert der Rust-Cache den letzten Stand. Der
  // 30-Min-Takt (früher 3 h) sorgt zusammen mit dem 15-Min-Server-Job + dem
  // 5-Min-Edge-Cache dafür, dass Auto-Aussprachen eines laufenden Turniers
  // zeitnah ankommen (nicht erst Stunden später).
  useEffect(() => {
    let active = true;
    const refresh = () => {
      fetchPronunciations()
        .then((list) => {
          if (active) setSharedOverrides(list);
        })
        .catch(() => {});
    };
    // Kurzer Versatz, damit load_config den Rust-State zuerst gesetzt hat.
    // Danach eine Warm-up-Phase: der Turnier-Push stößt serverseitig die
    // Auto-Aussprache für die gerade geladenen Namen an (ADR 0008); die kurzen
    // Nachlade-Zeitpunkte holen das Ergebnis binnen weniger Minuten ans Feld,
    // statt bis zum nächsten 30-Min-Poll zu warten. Danach steady alle 30 Min.
    const warmupMs = [1500, 2 * 60 * 1000, 7 * 60 * 1000, 15 * 60 * 1000];
    const timers = warmupMs.map((ms) => window.setTimeout(refresh, ms));
    const id = window.setInterval(refresh, 30 * 60 * 1000);
    return () => {
      active = false;
      timers.forEach((t) => window.clearTimeout(t));
      window.clearInterval(id);
    };
  }, []);

  // Status zentral pollen, sobald die App eingerichtet ist (nicht im
  // Wizard/Loading – dort läuft noch kein Sync).
  useEffect(() => {
    if (view === "loading" || view === "wizard") return;
    let active = true;
    const tick = () => {
      getStatus()
        .then((s) => {
          if (active) setStatus(s);
        })
        .catch(() => {});
    };
    tick();
    const id = setInterval(tick, 2000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [view]);

  // WLAN seltener pollen (15 s) – die SSID wechselt selten, und jeder Aufruf
  // startet auf dem PC einen kurzen netsh-Prozess.
  useEffect(() => {
    if (view === "loading" || view === "wizard") return;
    let active = true;
    // Überlappende Aufrufe vermeiden: hängt das WLAN-Tool ausnahmsweise, darf
    // der 15-s-Tick keine weiteren Aufrufe nachschieben.
    let inflight = false;
    const tick = () => {
      if (inflight) return;
      inflight = true;
      wifiStatus()
        .then((w) => {
          if (active) setWifi(w);
        })
        .catch(() => {})
        .finally(() => {
          inflight = false;
        });
    };
    tick();
    const id = setInterval(tick, 15000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [view]);

  // Internet/Uplink alle 30 s prüfen (HEAD auf badhub.de) – seltener, weil es
  // einen echten Netz-Roundtrip macht und über LTE Daten kostet.
  useEffect(() => {
    if (view === "loading" || view === "wizard") return;
    let active = true;
    let inflight = false;
    const tick = () => {
      if (inflight) return;
      inflight = true;
      internetStatus()
        .then((s) => {
          if (active) setInternet(s);
        })
        .catch(() => {})
        .finally(() => {
          inflight = false;
        });
    };
    tick();
    const id = setInterval(tick, 30000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [view]);

  // Ferne Hallen (Cloud-Slaves) alle 5 s prüfen – für die Kopfzeilen-Anzeige.
  // Der Command liefert leer, wenn dieser PC kein Cloud-Master ist (kein
  // Aufwand bei Einzelhallen).
  useEffect(() => {
    if (view === "loading" || view === "wizard") return;
    let active = true;
    const tick = () => {
      cloudSlaves()
        .then((s) => {
          if (!active) return;
          setSlaves(s);
          // Erst nach dem ersten ECHTEN Poll-Ergebnis darf der
          // SlaveConnectBanner seine Baseline ziehen — sonst gälte der
          // leere Anfangszustand als Baseline und bereits verbundene
          // Hallen würden beim App-Start fälschlich als „neu verbunden"
          // gemeldet (Review-Befund).
          setSlavesLoaded(true);
        })
        .catch(() => {});
    };
    tick();
    const id = setInterval(tick, 5000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [view]);

  /** Übertragung stoppen und starten — nach einem bestätigten Wechsel der
   *  Turnier-Kennung durch die TP-Datei-Automatik (der Sync liest seine
   *  Config nur beim Start). Derselbe Weg wie beim Speichern im Setup, mit
   *  derselben Pause, damit der alte Tablet-Server den Port freigibt. */
  async function neustartUebertragung() {
    setBusy(true);
    setRunError("");
    try {
      await stopSync();
      await new Promise((r) => setTimeout(r, 400));
      await startSync();
      setStatus(await getStatus());
    } catch (e) {
      setRunError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function toggleRun() {
    if (!status) return;
    setBusy(true);
    setRunError("");
    try {
      if (status.running) {
        await stopSync();
      } else {
        await startSync();
      }
      setStatus(await getStatus());
    } catch (e) {
      // start_sync scheitert u. a. ohne Turnier-GUID (`pruefe_startbedingungen`,
      // ADR 0054) — ohne diesen Fang blieb der Fehler unsichtbar (C1).
      setRunError(String(e));
    } finally {
      setBusy(false);
    }
  }

  // Navigation aus Seitenleiste, Suche, Wegweisern und Dashboard. Hat ein
  // Reiter ungespeicherte Zahl-/Textfelder, fragt die Seite erst nach
  // (Spec einstellungen-entschlacken) — kein Browser-Dialog.
  function navigate(next: NavView, abschnitt?: string) {
    if (hatUngespeichertes()) {
      setRueckfrage({ view: next, abschnitt });
      return;
    }
    wechseln(next, abschnitt);
  }
  /** Einrichtungsassistent erneut öffnen — mit derselben Rückfrage wie
   *  jeder Reiterwechsel, wenn noch etwas ungespeichert ist. */
  function assistentOeffnen(bestaetigt = false) {
    if (!bestaetigt && hatUngespeichertes()) {
      setRueckfrage({ view: "settings", assistent: true });
      return;
    }
    setRueckfrage(null);
    setAssistentErneut(true);
    setView("wizard");
  }
  function wechseln(next: NavView, abschnitt?: string) {
    setRueckfrage(null);
    setSprung(abschnitt ? { abschnitt, n: Date.now() } : null);
    setView(next);
  }
  useEffect(() => {
    if (!sprung) return;
    const eintrag = ABSCHNITTE.find((a) => a.id === sprung.abschnitt);
    return springeZuAbschnitt(sprung.abschnitt, eintrag?.ersatz);
  }, [sprung]);
  // Unterreiter der Tablet-Seite, der für einen Sprung offen sein muss.
  const tabletTab = sprung
    ? ABSCHNITTE.find((a) => a.id === sprung.abschnitt)?.unterreiter
    : undefined;

  if (view === "loading") {
    return (
      <div className="flex h-full flex-col bg-slate-50">
        <main className="flex flex-1 items-center justify-center text-slate-400">
          Lädt …
        </main>
      </div>
    );
  }

  // Erst-Einrichtung: Wizard im Vollbild, ohne Shell.
  if (view === "wizard") {
    return (
      <UpdateProvider>
        <div className="flex h-full flex-col bg-slate-50">
          <UpdateBanner />
          <AlertBanner />
          <AzureFallbackBanner />
          <AnsageAusgabeBanner />
          <PrintWarningBanner />
          <div className="min-h-0 flex-1 overflow-auto">
            <SetupWizard
              // Neu einhängen bei jedem Aufruf: Der Assistent liest die
              // Werte beim Öffnen aus der Config.
              key={assistentErneut ? "erneut" : "erst"}
              initialConfig={config}
              onDone={(c) => {
                setConfig(c);
                setAssistentErneut(false);
                setView("dashboard");
              }}
              onAbbrechen={
                assistentErneut
                  ? () => {
                      setAssistentErneut(false);
                      setView("settings");
                    }
                  : undefined
              }
            />
          </div>
          <Footer />
          <MatchAnnouncer
            announce={config.announce}
            azureTts={config.azure_tts}
            erkennen={config.slave_mode}
          />
          {/* Auch während der Einrichtung: Am Master kommt die Erst-Ansage
              seit E2 als Auftrag aus dem Kern (Spec `ansage-im-browser`) —
              wer mitten im Turnier Einstellungen ändert, soll die
              Feldaufrufe weiter hören, wie bisher beim MatchAnnouncer. */}
          {!config.slave_mode && (
            <AnnounceJobPlayer
              announce={config.announce}
              azureTts={config.azure_tts}
            />
          )}
        </div>
      </UpdateProvider>
    );
  }

  function activePage(v: NavView) {
    switch (v) {
      case "dashboard":
        return (
          <Dashboard
            config={config}
            status={status}
            onNavigate={navigate}
            onConfigSaved={(c) => setConfig(c)}
          />
        );
      case "fields":
        return (
          <FieldOverviewPage
            callTimer={config.call_timer}
            announce={config.announce}
            azureTts={config.azure_tts}
            disciplineHallRules={config.discipline_hall_rules}
            manageScorekeepers={config.scorekeeper?.enabled ?? false}
            unlimitedCalls={(config.tl_web?.profiles ?? []).some(
              (p) => p.display?.unlimited_court_calls,
            )}
            hallLayouts={config.hall_layouts}
            running={status?.running ?? false}
            slaveMode={config.slave_mode}
            onConfigSaved={(c) => setConfig(c)}
          />
        );
      case "spielbetrieb":
        return (
          <SpielbetriebPage
            config={config}
            onConfigSaved={(c) => setConfig(c)}
            onSprung={(v, abschnitt) => navigate(v, abschnitt)}
          />
        );
      case "tablets":
        return (
          <TabletPanel
            announce={config.announce}
            azureTts={config.azure_tts}
            config={config}
            onConfigSaved={(c) => setConfig(c)}
            startTab={tabletTab === "einstellungen" ? "einstellungen" : undefined}
          />
        );
      case "tlweb":
        // Die neue Konfiguration muss hier ankommen: Bliebe die Kopie der App
        // veraltet, schriebe der nächste Speichervorgang aus den
        // Einstellungen den alten `tl_web`-Stand zurück — und löschte alle
        // Kopplungen, deren Zugänge niemand wiederherstellen kann.
        return <TlWebPanel onConfigSaved={(c) => setConfig(c)} />;
      case "checkin":
        // Die Check-In-Liste pollt badhub und schreibt direkt dorthin durch
        // (AK-C13); `onConfigSaved` braucht nur der Einschalter oben.
        return (
          <CheckinPanel
            announce={config.announce}
            config={config}
            onConfigSaved={(c) => setConfig(c)}
            onSprung={(abschnitt) => navigate("settings", abschnitt)}
          />
        );
      case "officials":
        // Der Roster kommt über Commands; `onConfigSaved` brauchen
        // Einschalter, Rotation und Zettel (Teil-Schreiben, ADR 0111).
        return (
          <OfficialsPanel
            enabled={config.officials?.enabled ?? false}
            rotationMode={config.officials?.rotation_mode}
            announce={config.announce}
            azureTts={config.azure_tts}
            config={config}
            onConfigSaved={(c) => setConfig(c)}
          />
        );
      case "announce":
        return (
          <AnnouncePage
            announce={config.announce}
            callTimer={config.call_timer}
            azureTts={config.azure_tts}
            config={config}
            onConfigSaved={(c) => setConfig(c)}
          />
        );
      case "monitors":
        return (
          <CourtMonitorPanel config={config} onConfigSaved={(c) => setConfig(c)} />
        );
      case "winners":
        return <WinnersPage config={config} onConfigSaved={(c) => setConfig(c)} />;
      case "settings":
        // SetupWizard liest seine Felder einmalig aus initialConfig und
        // schreibt beim Speichern nur noch den globalen Teil (ADR 0111) —
        // was andere Reiter inzwischen geändert haben, bleibt unberührt.
        return (
          <SetupWizard
            mode="settings"
            onNavigate={navigate}
            initialConfig={config}
            onDone={(c) => setConfig(c)}
            onConfigSaved={(c) => setConfig(c)}
            onAssistent={() => assistentOeffnen()}
          />
        );
      case "maintenance":
        return <MaintenancePage />;
      default: {
        // Erzwingt zur Compile-Zeit, dass jeder NavView-Fall behandelt ist.
        const _exhaustive: never = v;
        return _exhaustive;
      }
    }
  }

  return (
    <UpdateProvider>
      <div className="flex h-full flex-col bg-slate-50">
        <UpdateBanner />
        <AlertBanner />
        <AzureFallbackBanner />
        <AnsageAusgabeBanner />
        <PrintWarningBanner />
        <TpFundBanner
          // Hier ist die Config geladen (Lade- und Assistenten-Ansicht kehren
          // vorher zurück). Der Slave hat weder Datei noch Upload.
          bereit={!config.slave_mode}
          stand={config.tp_upload.stand ?? 0}
          onConfig={(c) => setConfig(c)}
          onNeustart={neustartUebertragung}
        />
        <AutoAssignPauseBanner />
        {runError && (
          <div className="bg-rose-600 px-4 py-2 text-sm font-medium text-white">
            Übertragung nicht gestartet: {runError}
          </div>
        )}
        {slavesLoaded && <SlaveConnectBanner slaves={slaves} />}
        {rueckfrage && (
          // Rückfrage in der Seite statt Browser-Dialog: ein Reiter hat
          // ungespeicherte Zahl- oder Textfelder.
          <div
            role="alertdialog"
            aria-label="Ungespeicherte Änderungen"
            className="flex flex-wrap items-center gap-3 bg-amber-100 px-4 py-2 text-sm text-amber-900"
          >
            <span className="flex-1 font-medium">
              Ungespeicherte Änderungen verwerfen?
            </span>
            <button
              type="button"
              onClick={() =>
                rueckfrage.assistent
                  ? assistentOeffnen(true)
                  : wechseln(rueckfrage.view, rueckfrage.abschnitt)
              }
              className="rounded-lg bg-amber-700 px-3 py-1 text-white hover:bg-amber-800"
            >
              Verwerfen
            </button>
            <button
              type="button"
              onClick={() => setRueckfrage(null)}
              className="rounded-lg border border-amber-400 bg-white px-3 py-1 hover:bg-amber-50"
            >
              Zurück
            </button>
          </div>
        )}
        <AppShell
          current={view}
          config={config}
          status={status}
          wifi={wifi}
          internet={internet}
          slaves={slaves}
          busy={busy}
          onToggleRun={toggleRun}
          onNavigate={navigate}
          onConfigSaved={(c) => setConfig(c)}
        >
          {activePage(view)}
        </AppShell>
        <Footer />
        <WalkoverPanel />
        {/* Neue Feldbelegungen erkennt der MatchAnnouncer nur noch am
            Ansage-Slave; am Master entsteht die Erst-Ansage im Kern und
            kommt über den AnnounceJobPlayer (Spec `ansage-im-browser`, E2). */}
        <MatchAnnouncer
          announce={config.announce}
          azureTts={config.azure_tts}
          erkennen={config.slave_mode}
        />
        <FreetextAnnouncer
          announce={config.announce}
          azureTts={config.azure_tts}
        />
        <AnnounceJobPlayer
          announce={config.announce}
          azureTts={config.azure_tts}
        />
        <AnsageVertoner
          announce={config.announce}
          azureTts={config.azure_tts}
          slave={config.slave_mode}
        />
        <CloudAnnounceSlave
          announce={config.announce}
          azureTts={config.azure_tts}
        />
      </div>
    </UpdateProvider>
  );
}

export default App;
