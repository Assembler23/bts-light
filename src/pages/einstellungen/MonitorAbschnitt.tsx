// Abschnitt „Court-Monitor“ im Reiter Monitore (Spec
// einstellungen-entschlacken): Werbebilder, Wechsel-Intervall und was die
// Feld-Monitore zeigen. Früher auf der Einstellungsseite. Werbebilder werden
// wie bisher sofort geschrieben; jedes Häkchen speichert sofort.
import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Monitor, Trash2 } from "lucide-react";
import {
  addCourtAd,
  listCourtAds,
  removeCourtAd,
  setCourtAdBar,
  setCourtAdLabel,
  setCourtAdStream,
  setCourtAdStyle,
} from "../../api";
import { MonitorPreview } from "../../components/MonitorPreview";
import type {
  AppConfig,
  ConfigTeil,
  CourtAd,
  NamenDarunter,
  NamenDavor,
} from "../../types";
import {
  Abschnitt,
  Haken,
  SectionHeader,
  SpeicherMeldung,
  WirkHinweis,
} from "./bausteine";
import { useTeilSpeichern } from "./teilSpeichern";

/** Schriftfarbe für die **Vorschau** der Werbe-Hintergrundfarbe.
 *
 *  Bewusst ein Spiegel von `tablet/monitor.rs::schriftfarbe` (relative
 *  Luminanz nach WCAG) und keine zweite Wahrheit: Was die Anzeigen wirklich
 *  bekommen, rechnet der Host und schickt es mit (ADR 0041). Hier geht es nur
 *  darum, dass die Vorschau nicht lügt.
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

type MonitorTeil = Omit<Extract<ConfigTeil, { abschnitt: "monitor" }>, "abschnitt">;

function monitorStand(c: AppConfig): MonitorTeil {
  const cm = c.court_monitor;
  return {
    ad_interval_s: cm.ad_interval_s,
    show_discipline: cm.show_discipline,
    show_round: cm.show_round,
    show_match_number: cm.show_match_number,
    show_timer: cm.show_timer,
    show_match_clock: cm.show_match_clock,
    show_ads: cm.show_ads,
    // `??`: Eine Config von vor den Plätzen zeigt die Flaggen weiter (ADR 0070).
    name_davor: cm.name_davor ?? "flagge",
    name_darunter: cm.name_darunter ?? "ohne",
    stream_nations: cm.stream_nations ?? true,
    stream_clubs: cm.stream_clubs ?? false,
  };
}

export function MonitorAbschnitt({
  config,
  onConfigSaved,
}: {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
}) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const stand = monitorStand(config);
  const setze = (teil: Partial<MonitorTeil>) =>
    void speichern([{ abschnitt: "monitor", ...stand, ...teil }]);
  // Der Regler zeigt beim Ziehen den eigenen Wert und speichert beim Loslassen.
  const [intervall, setIntervall] = useState(stand.ad_interval_s);
  useEffect(() => setIntervall(stand.ad_interval_s), [stand.ad_interval_s]);
  const intervallSpeichern = () => {
    if (intervall !== stand.ad_interval_s) setze({ ad_interval_s: intervall });
  };

  const [ads, setAds] = useState<CourtAd[]>([]);
  const [adError, setAdError] = useState("");
  useEffect(() => {
    listCourtAds()
      .then(setAds)
      .catch(() => {});
  }, []);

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
   *  Schreibvorgang, damit die Anzeige nichts behauptet, das nirgends steht. */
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

  const busy = lage.art === "laeuft";

  return (
    <Abschnitt id="section-court-monitor">
      <SectionHeader icon={Monitor}>Court-Monitor</SectionHeader>
      <p className="text-xs text-slate-500">
        TV-Anzeige am Spielfeld (Raspberry Pi): Werbung im Leerlauf, die
        Match-Ansicht sobald ein Spiel aufs Feld kommt. Das Turnierlogo stellst
        du unter Einstellungen › Turnierlogo ein.
      </p>
      <div className="flex flex-col gap-4">
        {/* Werbebilder */}
        <div className="flex flex-col gap-2">
          <span className="text-sm font-medium text-slate-600">Werbebilder</span>
          <Haken checked={stand.show_ads} disabled={busy} onChange={(v) => setze({ show_ads: v })}>
            Werbung im Leerlauf anzeigen
          </Haken>
          <p className="text-xs text-slate-500">
            {stand.show_ads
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
            Wechsel-Intervall: {intervall} s
          </span>
          <input
            type="range"
            min={3}
            max={30}
            step={1}
            value={intervall}
            disabled={busy}
            onChange={(e) => setIntervall(Number(e.currentTarget.value))}
            onPointerUp={intervallSpeichern}
            onKeyUp={intervallSpeichern}
            onBlur={intervallSpeichern}
            className="w-full"
          />
        </label>

        {/* Anzeige-Optionen */}
        <div className="flex flex-col gap-1.5">
          <span className="text-sm font-medium text-slate-600">Anzeige</span>
          {/* Live-Vorschau: aktualisiert sich mit jedem Häkchen. */}
          <MonitorPreview
            showDiscipline={stand.show_discipline}
            showRound={stand.show_round}
            showMatchNumber={stand.show_match_number}
            showTimer={stand.show_timer}
            showMatchClock={stand.show_match_clock}
          />
          <p className="mb-1 text-xs text-slate-500">
            Vorschau – ändert sich mit den Häkchen. Der Pausen-Countdown
            erscheint am Monitor nur während einer Spielpause.
          </p>
          <Haken checked={stand.show_discipline} disabled={busy} onChange={(v) => setze({ show_discipline: v })}>
            Disziplin in der Kopfzeile
          </Haken>
          <Haken checked={stand.show_round} disabled={busy} onChange={(v) => setze({ show_round: v })}>
            Runde in der Fußzeile
          </Haken>
          <Haken checked={stand.show_match_number} disabled={busy} onChange={(v) => setze({ show_match_number: v })}>
            Spielnummer in der Fußzeile
          </Haken>
          <Haken checked={stand.show_match_clock} disabled={busy} onChange={(v) => setze({ show_match_clock: v })}>
            Spieldauer in der Kopfzeile (Stoppuhr)
          </Haken>
          <Haken checked={stand.show_timer} disabled={busy} onChange={(v) => setze({ show_timer: v })}>
            Pausen-Countdown (Retro-Klappanzeige)
          </Haken>
          {/* Plätze am Namen (ADR 0070): Was kein Platz nutzt, verlässt den
              Server gar nicht — auch Tafel, Übersicht und Kombi bekommen
              Nation bzw. Verein nur, wenn hier ein Platz sie zeigt. */}
          <label className="flex items-center gap-2 text-sm text-slate-600">
            <span className="w-36 shrink-0">Vor dem Namen</span>
            <select
              value={stand.name_davor}
              disabled={busy}
              onChange={(e) => setze({ name_davor: e.currentTarget.value as NamenDavor })}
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
              value={stand.name_darunter}
              disabled={busy}
              onChange={(e) =>
                setze({ name_darunter: e.currentTarget.value as NamenDarunter })
              }
              className="min-w-0 flex-1 rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
            >
              <option value="verein">Vereinsname</option>
              <option value="nation">Nation (Text)</option>
              <option value="ohne">ohne</option>
            </select>
          </label>
          {/* Stream-Einblendung (OBS): eigene Schalter, serverseitig
              gefiltert (ADR 0069/0070). */}
          <Haken checked={stand.stream_nations} disabled={busy} onChange={(v) => setze({ stream_nations: v })}>
            Stream-Einblendung: Flagge zeigen
          </Haken>
          <Haken checked={stand.stream_clubs} disabled={busy} onChange={(v) => setze({ stream_clubs: v })}>
            Stream-Einblendung: Verein zeigen
          </Haken>
        </div>
      </div>
      <SpeicherMeldung lage={lage} />
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}
