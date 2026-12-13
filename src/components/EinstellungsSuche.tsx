// Suche und Wegweiser im Kopf der Einstellungen (Spec
// einstellungen-entschlacken). Die Suche findet jede Einstellung über alle
// Reiter; ein Treffer öffnet den Reiter, rollt hin und hebt den Abschnitt
// hervor. Die Wegweiser sind befristet: Sie zeigen Umsteigern, wohin die
// früheren Abschnitte gezogen sind (Entfernen steht in der Roadmap).
import { useState } from "react";
import { ArrowRight, Search, Signpost } from "lucide-react";
import {
  REITER_NAME,
  suche,
  umgezogene,
} from "../io/einstellungsIndex.mjs";
import type { NavView } from "./SideNav";

type Navigieren = (view: NavView, abschnitt?: string) => void;

export function EinstellungsSuche({ onNavigate }: { onNavigate: Navigieren }) {
  const [text, setText] = useState("");
  const treffer = suche(text).slice(0, 8);
  return (
    <div className="sticky top-0 z-10 -mx-6 border-b border-slate-200 bg-white/95 px-6 py-2 backdrop-blur">
      <label className="flex items-center gap-2 rounded-lg border border-slate-300 bg-white px-3 py-1.5">
        <Search size={15} className="shrink-0 text-slate-400" />
        <input
          type="search"
          value={text}
          onChange={(e) => setText(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && treffer[0]) {
              setText("");
              onNavigate(treffer[0].view, treffer[0].id);
            }
            if (e.key === "Escape") setText("");
          }}
          placeholder="Einstellung suchen, z. B. Werbung, Drucker, PIN …"
          aria-label="Einstellung suchen"
          className="min-w-0 flex-1 bg-transparent text-sm focus:outline-none"
        />
      </label>
      {text.trim() !== "" && (
        <ul className="mt-1.5 flex flex-col gap-0.5">
          {treffer.length === 0 && (
            <li className="px-2 py-1 text-xs text-slate-500">Nichts gefunden.</li>
          )}
          {treffer.map((a) => (
            <li key={a.id}>
              <button
                type="button"
                onClick={() => {
                  setText("");
                  onNavigate(a.view, a.id);
                }}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-sm
                           text-slate-700 hover:bg-slate-100"
              >
                <span className="flex-1">{a.titel}</span>
                <span className="text-xs text-slate-400">{REITER_NAME[a.view]}</span>
                <ArrowRight size={14} className="text-slate-400" />
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Befristete Wegweiser: „Ansagen → jetzt im Reiter Ansagen“. */
export function Wegweiser({ onNavigate }: { onNavigate: Navigieren }) {
  const liste = umgezogene();
  return (
    <details className="rounded-2xl border border-sky-200 bg-sky-50 p-4 text-sm text-sky-900">
      <summary className="flex cursor-pointer items-center gap-2 font-medium">
        <Signpost size={16} />
        Neu sortiert: Viele Einstellungen stehen jetzt beim Reiter ihrer Funktion
      </summary>
      <ul className="mt-2 grid grid-cols-1 gap-1 sm:grid-cols-2">
        {liste.map((a) => (
          <li key={a.id}>
            <button
              type="button"
              onClick={() => onNavigate(a.view, a.id)}
              className="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left hover:bg-sky-100"
            >
              <span className="flex-1">{a.titel}</span>
              <span className="text-xs text-sky-700">→ {REITER_NAME[a.view]}</span>
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}
