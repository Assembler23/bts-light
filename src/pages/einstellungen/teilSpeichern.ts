// Speichern einzelner Config-Teile aus einem Reiter (ADR 0111).
//
// Ein Reiter schreibt nur seinen eigenen Teil über `config_teile_setzen`; der
// Kern mischt ihn in den aktuellen Stand. Die Übertragung startet dabei nicht
// neu — außer ein Abschnitt verlangt es ausdrücklich (Meetingpoint).
import { useEffect, useId, useState } from "react";
import { configTeileSetzen, getStatus, startSync, stopSync } from "../../api";
import type { AppConfig, ConfigTeil } from "../../types";

export type SpeicherLage =
  | { art: "ruhe" }
  | { art: "laeuft" }
  | { art: "ok"; text: string }
  | { art: "fehler"; text: string };

/** Startet die Übertragung neu, wenn sie läuft. Gibt zurück, ob sie lief. */
export async function uebertragungNeuStarten(): Promise<boolean> {
  const status = await getStatus();
  if (!status.running) return false;
  await stopSync();
  // Der alte Tablet-Server braucht einen Moment, bis der Port frei ist.
  await new Promise((r) => setTimeout(r, 400));
  await startSync();
  return true;
}

/** Speichert Teile und meldet die neue Config an die App. */
export function useTeilSpeichern(onConfigSaved: (c: AppConfig) => void) {
  const [lage, setLage] = useState<SpeicherLage>({ art: "ruhe" });

  // Die Erfolgsmeldung verschwindet nach drei Sekunden — ein später
  // hinzukommender Helfer soll keinen alten „Gespeichert"-Hinweis fehldeuten.
  useEffect(() => {
    if (lage.art !== "ok") return;
    const id = window.setTimeout(() => setLage({ art: "ruhe" }), 3000);
    return () => window.clearTimeout(id);
  }, [lage]);

  async function speichern(
    teile: ConfigTeil[],
    optionen: { neustart?: boolean } = {},
  ): Promise<AppConfig | null> {
    setLage({ art: "laeuft" });
    try {
      const neu = await configTeileSetzen(teile);
      onConfigSaved(neu);
      let text = "Gespeichert.";
      if (optionen.neustart) {
        const lief = await uebertragungNeuStarten();
        if (lief) text = "Gespeichert – Übertragung neu gestartet.";
      }
      setLage({ art: "ok", text });
      return neu;
    } catch (e) {
      setLage({ art: "fehler", text: String(e) });
      return null;
    }
  }

  return { lage, speichern };
}

/** Formularstand mit Grundlinie aus der Config.
 *
 *  Ändert sich der Teil in der Config von außen (anderer Reiter, TL-Web,
 *  Vorlage) und das Formular ist unverändert, übernimmt es den neuen Wert —
 *  sonst schriebe ein späteres Speichern den alten Stand zurück. Ist es
 *  geändert, bleibt die Eingabe stehen. */
export function useFormular<T>(config: AppConfig, aus: (c: AppConfig) => T) {
  const basisNeu = aus(config);
  const basisText = JSON.stringify(basisNeu);
  const [stand, setStand] = useState(() => ({
    basis: basisText,
    werte: basisNeu,
  }));
  const dirty = JSON.stringify(stand.werte) !== stand.basis;
  if (stand.basis !== basisText && !dirty) {
    // Muster „Zustand beim Rendern anpassen": kein zusätzlicher Effekt-Lauf.
    setStand({ basis: basisText, werte: basisNeu });
  }
  useUngespeichert(dirty);

  return {
    werte: stand.werte,
    dirty,
    setze: (teil: Partial<T>) =>
      setStand((s) => ({ ...s, werte: { ...s.werte, ...teil } })),
    /** Nach dem Speichern: neue Grundlinie aus der gespeicherten Config. */
    uebernehmen: (neu: AppConfig) => {
      const w = aus(neu);
      setStand({ basis: JSON.stringify(w), werte: w });
    },
    verwerfen: () =>
      setStand((s) => ({ basis: s.basis, werte: JSON.parse(s.basis) as T })),
  };
}

// ── Ungespeicherte Eingaben ────────────────────────────────────────────
// Ein Formular mit ungespeicherten Zahl-/Textfeldern meldet sich hier an.
// `App.tsx` fragt vor jedem Reiterwechsel nach (Rückfrage in der Seite).

const offen = new Set<string>();

/** Gibt es irgendwo ungespeicherte Eingaben? */
export function hatUngespeichertes(): boolean {
  return offen.size > 0;
}

/** Meldet den Zustand eines Formulars an; beim Verlassen der Seite
 *  (Unmount) wird er wieder abgemeldet. */
export function useUngespeichert(dirty: boolean) {
  const id = useId();
  useEffect(() => {
    if (dirty) offen.add(id);
    else offen.delete(id);
    return () => {
      offen.delete(id);
    };
  }, [dirty, id]);
}
