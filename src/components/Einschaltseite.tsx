// Kopf eines Funktions-Reiters mit Ein-/Ausschalter (Spec
// einstellungen-entschlacken). Ist die Funktion aus, zeigt der Reiter nur
// diese Karte mit einer kurzen Erklärung und „Einschalten" — statt wie
// früher ausgegraut in der Seitenleiste zu stehen. Muster: TlWebPanel.
import { Power } from "lucide-react";
import type { ReactNode } from "react";

export function Einschaltseite({
  an,
  titel,
  erklaerung,
  anText,
  onSchalten,
  laeuft,
  fehler,
  gesperrt,
  id,
}: {
  an: boolean;
  /** Name der Funktion, z. B. „Ansagen". */
  titel: string;
  /** Was die Funktion tut — steht da, solange sie aus ist. */
  erklaerung: ReactNode;
  /** Kurzer Satz, solange sie an ist. */
  anText?: ReactNode;
  onSchalten: (an: boolean) => void;
  laeuft?: boolean;
  fehler?: string;
  /** Grund, warum „Einschalten" nicht geht (z. B. fehlende Turnier-Kennung). */
  gesperrt?: ReactNode;
  /** Sprungziel der Suche. */
  id?: string;
}) {
  return (
    <section
      id={id}
      className="flex scroll-mt-6 flex-col gap-3 rounded-xl border border-slate-200 bg-white p-5
                 shadow-sm transition-shadow"
    >
      <div className="flex items-center gap-4">
        <span
          className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-lg ${
            an ? "bg-emerald-100 text-emerald-700" : "bg-slate-100 text-slate-400"
          }`}
        >
          <Power size={18} />
        </span>
        <div className="flex-1">
          <h2 className="font-medium">
            {an ? `${titel}: eingeschaltet` : `${titel}: ausgeschaltet`}
          </h2>
          <div className="text-sm text-slate-500">{an ? anText : erklaerung}</div>
        </div>
        <button
          type="button"
          onClick={() => onSchalten(!an)}
          disabled={laeuft || (!an && !!gesperrt)}
          className={`shrink-0 rounded-lg px-4 py-2 text-sm font-medium disabled:opacity-50 ${
            an
              ? "border border-slate-300 bg-white text-slate-700 hover:bg-slate-50"
              : "bg-slate-900 text-white hover:bg-slate-700"
          }`}
        >
          {an ? "Ausschalten" : "Einschalten"}
        </button>
      </div>
      {!an && gesperrt && (
        <div className="rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-800">
          {gesperrt}
        </div>
      )}
      {fehler && <p className="text-sm text-rose-700">{fehler}</p>}
    </section>
  );
}
