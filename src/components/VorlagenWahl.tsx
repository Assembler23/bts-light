// Vorlagen für typische Turniere (Spec einstellungen-entschlacken, ADR 0111).
//
// Eine Vorlage schaltet die zehn Funktionen eines Turniertyps auf einen
// Schlag ein und aus — einmal, nach einer Vorschau. Danach ist sie vergessen;
// jeder Schalter bleibt in seinem Reiter frei änderbar. Was erlaubt ist
// (Quelle × Vorlage, Ansage-PC, Pflichtangaben), entscheidet der Kern
// (`vorlagen.rs`); hier wird nur angezeigt und bestätigt.
import { useEffect, useId, useRef, useState } from "react";
import { AlertTriangle, ArrowRight, LayoutTemplate, X } from "lucide-react";
import { getStatus, vorlageAnwenden, vorlageVorschau } from "../api";
import { uebertragungNeuStarten } from "../pages/einstellungen/teilSpeichern";
import type { AppConfig, Vorlage, VorlagenVorschau } from "../types";
import type { NavView } from "./SideNav";

/** Karten der Vorlagen. Namen wortgleich mit `Vorlage::name` im Kern. */
export const VORLAGEN: { id: Vorlage; name: string; text: string }[] = [
  {
    id: "zaehl_tablets",
    name: "Zähl-Tablets",
    text: "Tablets zählen am Feld, die Turnierleitung arbeitet im Browser. Ohne Ansage und Schiedsrichter.",
  },
  {
    id: "zaehl_tablets_ansage",
    name: "Zähl-Tablets und Ansage",
    text: "Wie Zähl-Tablets, dazu Sprachansagen und der Aufruf-Timer.",
  },
  {
    id: "grosses_turnier",
    name: "Großes Turnier",
    text: "Schiedsrichter, Meetingpoint, Ansagen, Monitore, automatische Feldvergabe und Zettel-Druck.",
  },
  {
    id: "punktspiel",
    name: "Punktspiel",
    text: "Ein Ligaspiel aus badhub: Monitore mit der Begegnungs-Ansicht, sonst schlank.",
  },
];

/** Welche Vorlagen passen zur Quelle? Am Ansage-PC keine. Spiegelt
 *  `Vorlage::passt_zur_quelle` — der Kern lehnt Unpassendes ohnehin ab. */
export function passendeVorlagen(config: AppConfig) {
  if (config.slave_mode) return [];
  const ps = config.quelle === "punktspiel";
  return VORLAGEN.filter((v) => (v.id === "punktspiel") === ps);
}

type Navigieren = (view: NavView, abschnitt?: string) => void;

/** Die Zeilen einer Vorschau: alt → neu, „aus“ rot, Gründe und Hinweise.
 *  Auch im Einrichtungsassistenten (Zusammenfassung) verwendet. */
export function VorschauTabelle({
  vorschau,
  onSprung,
}: {
  vorschau: VorlagenVorschau;
  onSprung?: (view: string, abschnitt: string) => void;
}) {
  return (
    <>
      <table className="w-full text-sm">
        <tbody>
          {vorschau.zeilen.map((z) => {
            const anders = z.alt !== z.neu;
            return (
              <tr key={z.funktion} className="border-t border-slate-100 align-top">
                <td className="py-1.5 pr-2">
                  {z.name}
                  {z.nach_neustart && anders && (
                    <span className="block text-xs text-slate-500">
                      wirkt nach Neustart der Übertragung
                    </span>
                  )}
                  {z.grund && (
                    <span className="block text-xs text-amber-700">
                      {z.grund}
                      {z.sprung && onSprung && (
                        <button
                          type="button"
                          onClick={() => onSprung(z.sprung!.view, z.sprung!.abschnitt)}
                          className="ml-1 inline-flex items-center gap-0.5 font-medium underline"
                        >
                          hin <ArrowRight size={12} />
                        </button>
                      )}
                    </span>
                  )}
                </td>
                <td className="whitespace-nowrap py-1.5 text-right">
                  {anders ? (
                    <>
                      <span className="text-slate-400">{z.alt ? "an" : "aus"} → </span>
                      <span
                        className={
                          z.neu ? "font-medium text-emerald-700" : "font-medium text-red-700"
                        }
                      >
                        {z.neu ? "an" : "aus"}
                      </span>
                    </>
                  ) : (
                    <span className="text-slate-400">bleibt {z.neu ? "an" : "aus"}</span>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {vorschau.hinweise.map((h) => (
        <p key={h.text} className="text-xs text-slate-600">
          {h.text}
          {h.sprung && onSprung && (
            <button
              type="button"
              onClick={() => onSprung(h.sprung!.view, h.sprung!.abschnitt)}
              className="ml-1 font-medium underline"
            >
              hin
            </button>
          )}
        </p>
      ))}
    </>
  );
}

export function VorlagenWahl({
  config,
  onConfigSaved,
  onNavigate,
}: {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
  onNavigate?: Navigieren;
}) {
  const [vorschau, setVorschau] = useState<VorlagenVorschau | null>(null);
  const [laedt, setLaedt] = useState(false);
  const [laeuft, setLaeuft] = useState(false);
  const [uebertragung, setUebertragung] = useState(false);
  const [fehler, setFehler] = useState("");
  const [meldung, setMeldung] = useState("");
  const titelId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);
  /** Karte, die den Dialog geöffnet hat — bekommt den Fokus zurück. */
  const ausloeser = useRef<HTMLButtonElement | null>(null);

  // Fokus in den Dialog, Escape schließt (außer während des Anwendens).
  useEffect(() => {
    if (!vorschau) return;
    dialogRef.current?.querySelector<HTMLElement>("[data-erster]")?.focus();
    const taste = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !laeuft) schliessen();
    };
    window.addEventListener("keydown", taste);
    return () => window.removeEventListener("keydown", taste);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [vorschau, laeuft]);

  const liste = passendeVorlagen(config);
  if (liste.length === 0) return null;

  function schliessen() {
    setVorschau(null);
    ausloeser.current?.focus();
  }

  async function oeffnen(v: Vorlage, knopf: HTMLButtonElement) {
    if (laedt) return;
    ausloeser.current = knopf;
    setLaedt(true);
    setFehler("");
    setMeldung("");
    try {
      const [vs, st] = await Promise.all([vorlageVorschau(v), getStatus()]);
      setUebertragung(st.running);
      setVorschau(vs);
    } catch (e) {
      setFehler(String(e));
    } finally {
      setLaedt(false);
    }
  }

  async function anwenden() {
    if (!vorschau) return;
    setLaeuft(true);
    setFehler("");
    let ergebnis;
    try {
      ergebnis = await vorlageAnwenden(vorschau.vorlage);
    } catch (e) {
      setFehler(String(e));
      setLaeuft(false);
      return;
    }
    // Ab hier ist die Vorlage gespeichert: Dialog schließen, Ergebnis außen.
    onConfigSaved(ergebnis.config);
    schliessen();
    let text = `Vorlage „${ergebnis.vorschau.name}“ angewendet.`;
    // Entschieden wird nach der Vorschau, die beim Anwenden galt.
    if (ergebnis.vorschau.braucht_neustart) {
      try {
        if (await uebertragungNeuStarten()) {
          text += " Die Übertragung wurde neu gestartet (Meetingpoint).";
        }
      } catch (e) {
        setFehler(
          `${text} Der Neustart der Übertragung ist fehlgeschlagen – bitte oben stoppen und wieder starten. (${String(e)})`,
        );
        setLaeuft(false);
        return;
      }
    }
    setMeldung(text);
    setLaeuft(false);
  }

  function springen(view: string, abschnitt: string) {
    setVorschau(null);
    onNavigate?.(view as NavView, abschnitt);
  }

  return (
    <section
      id="section-vorlagen"
      className="flex flex-col gap-3 rounded-2xl border border-slate-200 bg-white p-5 shadow-sm"
    >
      <h2 className="flex items-center gap-2 text-base font-semibold text-slate-800">
        <LayoutTemplate size={18} className="text-slate-500" />
        Vorlagen
      </h2>
      <p className="text-sm text-slate-500">
        Schaltet die passenden Funktionen für einen Turniertyp auf einmal ein und
        aus. Du siehst vorher, was sich ändert. Zugänge, Verbindung und
        Detailwerte bleiben, wie sie sind.
      </p>
      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {liste.map((v) => (
          <button
            key={v.id}
            type="button"
            disabled={laedt || laeuft}
            onClick={(e) => void oeffnen(v.id, e.currentTarget)}
            className="flex flex-col items-start gap-1 rounded-xl border border-slate-200 px-4 py-3
                       text-left hover:border-sky-400 hover:bg-sky-50 disabled:opacity-60"
          >
            <span className="font-medium text-slate-800">{v.name}</span>
            <span className="text-xs text-slate-500">{v.text}</span>
          </button>
        ))}
      </div>
      {meldung && <p className="text-sm text-emerald-700">{meldung}</p>}
      {fehler && !vorschau && <p className="text-sm text-red-700">{fehler}</p>}

      {vorschau && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4">
          <div
            ref={dialogRef}
            role="dialog"
            aria-modal="true"
            aria-labelledby={titelId}
            className="flex max-h-full w-full max-w-lg flex-col gap-3 overflow-y-auto rounded-2xl bg-white p-5 shadow-xl"
          >
            <div className="flex items-center justify-between">
              <h3 id={titelId} className="text-base font-semibold">
                Vorlage „{vorschau.name}“
              </h3>
              <button
                type="button"
                onClick={schliessen}
                disabled={laeuft}
                aria-label="Schließen"
                className="rounded p-1 text-slate-400 hover:bg-slate-100 disabled:opacity-50"
              >
                <X size={18} />
              </button>
            </div>
            {uebertragung && vorschau.aendert_etwas && (
              <p className="flex items-start gap-2 rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900">
                <AlertTriangle size={16} className="mt-0.5 shrink-0" />
                Das Turnier läuft — ausgeschaltete Funktionen stoppen sofort.
              </p>
            )}
            {!vorschau.aendert_etwas && (
              <p className="text-sm text-slate-600">
                Alles ist schon so eingestellt — die Vorlage ändert nichts.
              </p>
            )}
            <VorschauTabelle vorschau={vorschau} onSprung={springen} />
            {fehler && <p className="text-sm text-red-700">{fehler}</p>}
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={schliessen}
                disabled={laeuft}
                data-erster={vorschau.aendert_etwas ? undefined : ""}
                className="rounded-lg border border-slate-300 px-4 py-1.5 text-sm hover:bg-slate-50
                           disabled:opacity-50"
              >
                Abbrechen
              </button>
              <button
                type="button"
                disabled={laeuft || !vorschau.aendert_etwas}
                onClick={() => void anwenden()}
                data-erster={vorschau.aendert_etwas ? "" : undefined}
                className="rounded-lg bg-sky-600 px-4 py-1.5 text-sm font-medium text-white
                           hover:bg-sky-700 disabled:opacity-50"
              >
                {vorschau.braucht_neustart ? "Anwenden & neu starten" : "Anwenden"}
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
