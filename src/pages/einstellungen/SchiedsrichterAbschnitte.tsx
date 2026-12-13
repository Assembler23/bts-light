// Einstellungen im Reiter „Schiedsrichter“ (Spec einstellungen-entschlacken):
// Rotation und Zettel-Druck. Der Zettel-Abschnitt steht auch bei
// ausgeschaltetem Schiedsrichter-Betrieb da — von Hand drucken geht immer.
import { useState } from "react";
import { Gavel, Info, Printer } from "lucide-react";
import { printerList } from "../../api";
import type { AppConfig, PrintTrigger, RotationMode } from "../../types";
import {
  Abschnitt,
  Haken,
  SectionHeader,
  SpeicherMeldung,
  WirkHinweis,
} from "./bausteine";
import { useTeilSpeichern } from "./teilSpeichern";

interface Props {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
}

/** Rotation der Schiedsrichter — nur sichtbar, wenn der Betrieb an ist. */
export function RotationAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const o = config.officials;
  const stand = {
    rotation_sr: o?.rotation_sr ?? false,
    rotation_ar: o?.rotation_ar ?? false,
    rotation_mode: (o?.rotation_mode ?? "abwechselnd") as RotationMode,
  };
  const setze = (teil: Partial<typeof stand>) =>
    void speichern([{ abschnitt: "schiedsrichter", ...stand, ...teil }]);
  const busy = lage.art === "laeuft";

  return (
    <Abschnitt id="section-schiedsrichter-rotation">
      <SectionHeader icon={Gavel}>Rotation</SectionHeader>
      <Haken checked={stand.rotation_sr} disabled={busy} onChange={(v) => setze({ rotation_sr: v })}>
        Schiedsrichter automatisch rotieren
      </Haken>
      <Haken checked={stand.rotation_ar} disabled={busy} onChange={(v) => setze({ rotation_ar: v })}>
        Aufschlagrichter automatisch rotieren
      </Haken>
      <p className="text-xs text-slate-500">
        Die Rotation bestückt neu belegte Felder mit dem nächsten freien
        Schiedsrichter aus der Reihenfolge; pausierte, im Einsatz befindliche
        und Schiedsrichter mit Vereins-/Personen-Konflikt werden übersprungen.
      </p>
      <fieldset className="flex flex-col gap-1.5" disabled={busy}>
        <legend className="mb-1 text-sm font-medium text-slate-700">
          Einteilungsprinzip
        </legend>
        {(
          [
            [
              "abwechselnd",
              "Abwechselnd",
              "Eine Liste: Der erste Freie wird Schiedsrichter, der nächste Aufschlagrichter.",
            ],
            [
              "rollenwechsel",
              "Rollenwechsel",
              "Eine Liste: Jeder bekommt den Dienst, den er im letzten Spiel nicht hatte.",
            ],
            [
              "getrennt",
              "Getrennte Listen",
              "Eigene Reihenfolge für Schiedsrichter und für Aufschlagrichter.",
            ],
          ] as const
        ).map(([wert, titel, text]) => (
          <label key={wert} className="flex items-start gap-2 text-sm text-slate-600">
            <input
              type="radio"
              name="rotation-mode"
              className="mt-1"
              checked={stand.rotation_mode === wert}
              onChange={() => setze({ rotation_mode: wert })}
            />
            <span>
              <span className="font-medium text-slate-700">{titel}</span>
              <span className="block text-xs text-slate-500">{text}</span>
            </span>
          </label>
        ))}
        <p className="text-xs text-slate-500">
          Wer nur Schiedsrichter oder nur Aufschlagrichter machen darf, stellst du
          in der Schiedsrichter-Liste unten ein — die Automatik hält sich daran.
        </p>
        {stand.rotation_mode !== "abwechselnd" &&
          stand.rotation_sr !== stand.rotation_ar && (
            <p className="flex items-start gap-1.5 text-xs text-amber-700">
              <Info size={14} className="mt-0.5 shrink-0" />
              {stand.rotation_mode === "getrennt"
                ? `Nur die ${stand.rotation_sr ? "Schiedsrichter" : "Aufschlagrichter"}-Rotation ist an: Wer „nur ${stand.rotation_sr ? "AR" : "SR"}" ist, wird nie automatisch eingesetzt.`
                : "Nur eine Rotation ist an: Wer zuletzt diesen Dienst hatte, wird übersprungen, solange ein anderer frei ist."}
            </p>
          )}
      </fieldset>
      <SpeicherMeldung lage={lage} />
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}

/** Zettel-Druck: Autodruck, Zeitpunkt, Drucker. Immer sichtbar. */
export function ZettelAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const p = config.print;
  const auto = p?.auto_enabled ?? false;
  const trigger: PrintTrigger = p?.trigger === "aufruf" ? "aufruf" : "feldvergabe";
  const printerName = p?.printer_name ?? "";
  const srAn = config.officials?.enabled ?? false;
  const [printers, setPrinters] = useState<string[]>([]);
  const [printProbe, setPrintProbe] = useState<string | null>(null);
  const busy = lage.art === "laeuft";

  const setzeZettel = (teil: { printer_name?: string; trigger?: PrintTrigger }) =>
    void speichern([
      { abschnitt: "zettel", printer_name: printerName, trigger, ...teil },
    ]);

  return (
    <Abschnitt id="section-zetteldruck">
      <SectionHeader icon={Printer}>Schiedsrichterzettel</SectionHeader>
      <p className="text-xs text-slate-500">
        Zettel lassen sich jederzeit von Hand drucken — in der Spielübersicht und
        im Tab „In Vorbereitung". Zusätzlich kann BTS Light den Zettel
        selbsttätig ausdrucken — wenn ein Spiel auf ein Feld kommt oder schon
        beim Aufruf in die Vorbereitung.
      </p>
      <Haken
        checked={auto}
        disabled={busy}
        onChange={(v) =>
          void speichern([{ abschnitt: "schalter", funktion: "autodruck", an: v }])
        }
      >
        Zettel automatisch drucken
      </Haken>
      {/* Druckzeitpunkt (ADR 0082). Ohne Schiedsrichter-Betrieb gibt es
          nichts zu wählen. */}
      <fieldset
        disabled={!auto || !srAn || busy}
        className="ml-6 flex flex-col gap-1 text-sm text-slate-600 disabled:opacity-50"
      >
        <legend className="mb-1">Drucken:</legend>
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name="print-trigger"
            checked={trigger === "feldvergabe"}
            onChange={() => setzeZettel({ trigger: "feldvergabe" })}
          />
          bei der Feldvergabe
        </label>
        <label className="flex items-start gap-2">
          <input
            type="radio"
            name="print-trigger"
            className="mt-1"
            checked={trigger === "aufruf"}
            onChange={() => setzeZettel({ trigger: "aufruf" })}
          />
          <span>
            schon beim Aufruf in die Vorbereitung
            <span className="block text-xs text-slate-500">
              Nachdruck, wenn sich der Schiedsrichter vor der Feldvergabe
              ändert. Wird er entfernt, gibt es eine Warnung.
            </span>
          </span>
        </label>
      </fieldset>
      {auto && !srAn && (
        <p className="flex items-start gap-1.5 text-xs text-amber-700">
          <Info size={14} className="mt-0.5 shrink-0" />
          <span>
            Gedruckt wird nur für Spiele, denen ein <strong>Schiedsrichter</strong>{" "}
            zugeordnet ist. Solange der Schiedsrichter-Betrieb oben aus ist, kennt
            BTS Light keinen — dann druckt die Automatik nie.
          </span>
        </p>
      )}
      <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4">
        <label className="flex flex-col gap-1 text-sm text-slate-600">
          Drucker
          <select
            value={printerName}
            disabled={busy}
            onChange={(e) => setzeZettel({ printer_name: e.currentTarget.value })}
            className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5
                       text-sm text-slate-700"
          >
            <option value="">Windows-Standarddrucker</option>
            {/* Ein früher eingestellter Drucker, den Windows gerade nicht
                meldet (aus, abgezogen), bleibt wählbar — sonst fiele die
                Einstellung still auf „Standard" zurück. */}
            {(printers.includes(printerName) || printerName === ""
              ? printers
              : [printerName, ...printers]
            ).map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
        <div className="flex items-center gap-3">
          <button
            type="button"
            onClick={() => {
              setPrintProbe("läuft");
              printerList()
                .then((liste) => {
                  setPrinters(liste);
                  setPrintProbe(
                    liste.length > 0
                      ? `${liste.length} Drucker gefunden.`
                      : "Windows meldet keinen Drucker.",
                  );
                })
                .catch(() => setPrintProbe("Druckerliste nicht lesbar."));
            }}
            className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm
                       font-medium text-slate-700 hover:bg-slate-50"
          >
            Drucker suchen
          </button>
          {printProbe && <span className="text-xs text-slate-500">{printProbe}</span>}
        </div>
        <p className="text-xs text-slate-500">
          Der Zettel wird <strong>A4 quer</strong> gedruckt — das stellt BTS Light
          selbst ein. Gedruckt wird ohne Dialog auf dem Rechner, auf dem BTS Light
          läuft; ein Drucker in einer anderen Halle muss dort als
          Netzwerkdrucker eingerichtet sein.
        </p>
      </div>
      <SpeicherMeldung lage={lage} />
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}
