// Auswahl des Liveticker-Ziels als Aufklappliste mit Verbandslogo.
//
// Ersetzt die elf untereinanderstehenden Kacheln. Ein natives <select> kann
// keine Bilder zeigen, deshalb eine eigene Liste nach dem Listbox-Muster:
// Pfeiltasten, Pos1/Ende, Enter/Leertaste wählen, Escape schließt; Klick
// daneben schließt ebenfalls. Die Logos stammen von badhub.de und sind
// eingebaut, damit sie auch in einer Halle ohne Internet erscheinen.
import { useEffect, useId, useRef, useState } from "react";
import { Check, ChevronDown, KeyRound } from "lucide-react";
import { PRESETS, verbandsLogo } from "../presets";

/** Kennung der Option „Anderes Turnier (manuell)“ — wie im Einrichtungsbildschirm. */
export const MANUELL = "manual";

const MANUELL_TITEL = "Anderes Turnier (manuell)";
const MANUELL_TEXT = "Badhub-URL und Passwort selbst eintragen";

type Option = { id: string; titel: string; text: string };

function Marke({ id, gross }: { id: string; gross?: boolean }) {
  const logo = verbandsLogo(id);
  const groesse = gross ? "h-10 w-10" : "h-8 w-8";
  return (
    <span
      className={`flex ${groesse} shrink-0 items-center justify-center overflow-hidden rounded-lg
                  border border-slate-200 bg-white p-0.5`}
    >
      {logo ? (
        <img src={logo} alt="" className="max-h-full max-w-full object-contain" />
      ) : (
        <KeyRound size={16} className="text-slate-500" />
      )}
    </span>
  );
}

export function VerbandWahl({
  wert,
  onWahl,
  adresse,
}: {
  /** Gewählte Preset-Kennung oder `MANUELL`. */
  wert: string;
  onWahl: (id: string) => void;
  /** Live-Adresse je Verband (folgt dem Testsystem-Schalter). */
  adresse: (id: string) => string;
}) {
  const optionen: Option[] = [
    ...PRESETS.map((p) => ({ id: p.id, titel: p.label, text: adresse(p.id) })),
    { id: MANUELL, titel: MANUELL_TITEL, text: MANUELL_TEXT },
  ];
  // Unbekannte Kennung: neutral anzeigen statt still einen Verband vorzutäuschen.
  const gewaehlt = optionen.find((o) => o.id === wert) ?? {
    id: "",
    titel: "Bitte Verband wählen",
    text: "",
  };
  const [offen, setOffen] = useState(false);
  const [markiert, setMarkiert] = useState(0);
  const listeId = useId();
  const knopfId = `${listeId}-knopf`;
  const huelle = useRef<HTMLDivElement>(null);
  const knopf = useRef<HTMLButtonElement>(null);
  const liste = useRef<HTMLUListElement>(null);

  // Klick außerhalb schließt die Liste.
  useEffect(() => {
    if (!offen) return;
    const weg = (e: PointerEvent) => {
      if (!huelle.current?.contains(e.target as Node)) setOffen(false);
    };
    document.addEventListener("pointerdown", weg);
    return () => document.removeEventListener("pointerdown", weg);
  }, [offen]);

  // Markierte Zeile sichtbar halten.
  useEffect(() => {
    if (!offen) return;
    liste.current
      ?.querySelector<HTMLElement>(`[data-index="${markiert}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [offen, markiert]);

  function oeffnen() {
    setMarkiert(Math.max(0, optionen.findIndex((o) => o.id === gewaehlt.id)));
    setOffen(true);
    // Fokus in die Liste, damit die Pfeiltasten dort wirken.
    requestAnimationFrame(() => liste.current?.focus());
  }

  function waehle(i: number) {
    onWahl(optionen[i].id);
    setOffen(false);
    knopf.current?.focus();
  }

  function taste(e: React.KeyboardEvent) {
    const letzte = optionen.length - 1;
    const ziel: Record<string, number> = {
      ArrowDown: Math.min(letzte, markiert + 1),
      ArrowUp: Math.max(0, markiert - 1),
      Home: 0,
      End: letzte,
    };
    if (e.key in ziel) {
      e.preventDefault();
      setMarkiert(ziel[e.key]);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      waehle(markiert);
    } else if (e.key === "Escape") {
      e.preventDefault();
      setOffen(false);
      knopf.current?.focus();
    } else if (e.key === "Tab") {
      e.preventDefault();
      setOffen(false);
      knopf.current?.focus();
    }
  }

  return (
    <div ref={huelle} className="relative min-w-0 flex-1">
      <button
        ref={knopf}
        id={knopfId}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={offen}
        aria-controls={offen ? listeId : undefined}
        onClick={() => (offen ? setOffen(false) : oeffnen())}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            oeffnen();
          }
        }}
        className="flex w-full items-center gap-3 rounded-xl border border-slate-800 bg-white px-3 py-2.5
                   text-left shadow-sm transition-colors hover:bg-slate-50"
      >
        <Marke id={gewaehlt.id} gross />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-medium">{gewaehlt.titel}</span>
          <span className="block truncate text-xs text-slate-500">{gewaehlt.text}</span>
        </span>
        <ChevronDown
          size={18}
          className={`shrink-0 text-slate-500 transition-transform ${offen ? "rotate-180" : ""}`}
        />
      </button>

      {offen && (
        <ul
          ref={liste}
          id={listeId}
          role="listbox"
          tabIndex={-1}
          aria-labelledby={knopfId}
          aria-activedescendant={`${listeId}-${markiert}`}
          onKeyDown={taste}
          className="absolute left-0 right-0 top-full z-30 mt-1 max-h-96 overflow-y-auto rounded-xl border
                     border-slate-200 bg-white p-1 shadow-lg outline-none"
        >
          {optionen.map((o, i) => {
            const aktiv = o.id === gewaehlt.id;
            return (
              <li
                key={o.id}
                id={`${listeId}-${i}`}
                data-index={i}
                role="option"
                aria-selected={aktiv}
                onPointerEnter={() => setMarkiert(i)}
                onClick={() => waehle(i)}
                className={`flex cursor-pointer items-center gap-3 rounded-lg px-2 py-1.5 ${
                  i === markiert ? "bg-slate-100" : ""
                } ${o.id === MANUELL ? "mt-1 border-t border-slate-100 pt-2" : ""}`}
              >
                <Marke id={o.id} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm">{o.titel}</span>
                  <span className="block truncate text-xs text-slate-500">{o.text}</span>
                </span>
                {aktiv && <Check size={16} className="shrink-0 text-slate-700" />}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
