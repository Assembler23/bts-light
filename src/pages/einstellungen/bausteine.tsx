// Gemeinsame Bausteine der Einstellungs-Abschnitte in den Reitern
// (Spec einstellungen-entschlacken). Optik wie auf der Einstellungsseite.
import type { LucideIcon } from "lucide-react";
import { Check, Info, RotateCw, X } from "lucide-react";
import type { ReactNode } from "react";
import type { SpeicherLage } from "./teilSpeichern";

/** Abschnitts-Überschrift mit Icon. */
export function SectionHeader({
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

/** Ein Einstellungs-Abschnitt als Karte. Die `id` ist das Sprungziel der
 *  Suche und der Wegweiser (`src/io/einstellungsIndex.mjs`). */
export function Abschnitt({
  id,
  children,
}: {
  id: string;
  children: ReactNode;
}) {
  return (
    <section
      id={id}
      className="flex scroll-mt-6 flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4
                 shadow-sm transition-shadow"
    >
      {children}
    </section>
  );
}

/** Wann eine Änderung wirkt — steht an jedem Abschnitt (Kriterium E4). */
export function WirkHinweis({
  art,
}: {
  art: "sofort" | "neustart" | "zuweisung";
}) {
  const text =
    art === "sofort"
      ? "Wirkt sofort."
      : art === "neustart"
        ? "Wirkt nach Neustart der Übertragung — Speichern startet sie neu."
        : "Wirkt sofort; ein Tablet übernimmt die Änderung mit der nächsten Spielzuweisung.";
  return (
    <p className="flex items-center gap-1.5 text-[11px] text-slate-400">
      {art === "neustart" ? <RotateCw size={12} /> : <Info size={12} />}
      {text}
    </p>
  );
}

/** Häkchen mit Beschriftung. */
export function Haken({
  checked,
  onChange,
  disabled,
  children,
}: {
  checked: boolean;
  onChange: (an: boolean) => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <label
      className={`flex items-center gap-2 text-sm text-slate-600 ${
        disabled ? "opacity-50" : ""
      }`}
    >
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(e) => onChange(e.currentTarget.checked)}
      />
      {children}
    </label>
  );
}

/** Ein beschriftetes Eingabefeld. */
export function Field(props: {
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

/** Rückmeldung des letzten Speicherns. */
export function SpeicherMeldung({ lage }: { lage: SpeicherLage }) {
  if (lage.art === "fehler") {
    return (
      <p className="flex items-start gap-1.5 text-xs text-rose-700">
        <X size={14} className="mt-0.5 shrink-0" />
        {lage.text}
      </p>
    );
  }
  if (lage.art === "ok") {
    return (
      <p className="flex items-center gap-1.5 text-xs text-emerald-700">
        <Check size={14} /> {lage.text}
      </p>
    );
  }
  if (lage.art === "laeuft") {
    return <p className="text-xs text-slate-400">Wird gespeichert …</p>;
  }
  return null;
}

/** Knopfzeile für Zahl- und Textfelder eines Abschnitts. */
export function SpeichernZeile({
  dirty,
  lage,
  onSpeichern,
  onVerwerfen,
  neustart,
}: {
  dirty: boolean;
  lage: SpeicherLage;
  onSpeichern: () => void;
  onVerwerfen: () => void;
  neustart?: boolean;
}) {
  return (
    <div className="flex flex-wrap items-center gap-2 pt-1">
      <button
        type="button"
        onClick={onSpeichern}
        disabled={!dirty || lage.art === "laeuft"}
        className="rounded-lg bg-slate-800 px-3.5 py-1.5 text-sm font-medium text-white
                   transition-colors hover:bg-slate-900 disabled:opacity-40"
      >
        {neustart ? "Speichern & neu starten" : "Speichern"}
      </button>
      {dirty && (
        <button
          type="button"
          onClick={onVerwerfen}
          className="rounded-lg border border-slate-300 px-3 py-1.5 text-sm text-slate-600
                     hover:bg-slate-50"
        >
          Verwerfen
        </button>
      )}
      <SpeicherMeldung lage={lage} />
    </div>
  );
}
