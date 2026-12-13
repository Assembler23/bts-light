// Einstellungen des Reiters „Check-In“ (Spec einstellungen-entschlacken).
import { Users } from "lucide-react";
import type { AppConfig } from "../../types";
import { zahlAusFeld } from "../../io/einstellungTeile.mjs";
import { Abschnitt, SectionHeader, SpeichernZeile, WirkHinweis } from "./bausteine";
import { useFormular, useTeilSpeichern } from "./teilSpeichern";

export function CheckinAbschnitt({
  config,
  onConfigSaved,
}: {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
}) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const f = useFormular(config, (c) => ({
    max: String(c.checkin?.missing_names_max ?? 8),
  }));
  return (
    <Abschnitt id="section-check-in-ansage">
      <SectionHeader icon={Users}>Ansage „Es fehlen noch“</SectionHeader>
      <label className="flex flex-col gap-1 text-sm text-slate-600">
        <span>Namen in der „Es fehlen noch"-Ansage</span>
        <input
          type="number"
          min={0}
          max={50}
          className="w-24 rounded-lg border border-slate-300 px-3 py-2"
          value={f.werte.max}
          onChange={(e) => f.setze({ max: e.currentTarget.value })}
        />
        <span className="text-xs text-slate-500">
          Bis zu so vielen fehlenden Spielern werden die Namen vorgelesen.
          Darüber sagt die Ansage nur die Anzahl — sonst läuft sie kurz nach
          Öffnung des Check-Ins minutenlang.
        </span>
      </label>
      <SpeichernZeile
        dirty={f.dirty}
        lage={lage}
        onSpeichern={async () => {
          const neu = await speichern([
            { abschnitt: "check_in", missing_names_max: zahlAusFeld(f.werte.max, 8) },
          ]);
          if (neu) f.uebernehmen(neu);
        }}
        onVerwerfen={f.verwerfen}
      />
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}
