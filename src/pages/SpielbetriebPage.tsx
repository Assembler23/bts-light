// Reiter „Spielbetrieb“ (Spec einstellungen-entschlacken): wie Spiele aufs
// Feld kommen und wie die Spieler dorthin finden. Die Abschnitte standen
// früher auf der Einstellungsseite; jeder speichert nur seinen eigenen Teil.
import { useEffect, useState } from "react";
import { Workflow } from "lucide-react";
import { tabletOverview, tournamentDraws } from "../api";
import type { AppConfig, DrawInfo } from "../types";
import {
  AufrufTimerAbschnitt,
  DisziplinenAbschnitt,
  FeldvergabeAbschnitt,
  MeetingpointAbschnitt,
  PrognoseAbschnitt,
} from "./einstellungen/SpielbetriebAbschnitte";

export function SpielbetriebPage({
  config,
  onConfigSaved,
  onSprung,
}: {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
  onSprung: (view: "officials" | "announce", abschnitt: string) => void;
}) {
  // Hallen und Auslosungen des laufenden Turniers — für „Disziplinen je
  // Halle". Wiederholt geladen: Die Seite kann vor der BTP-Verbindung offen
  // sein, die Auswahl erscheint dann nach, ohne die Seite neu zu öffnen.
  const [halls, setHalls] = useState<string[]>([]);
  const [draws, setDraws] = useState<DrawInfo[]>([]);
  useEffect(() => {
    let active = true;
    const load = () => {
      tabletOverview()
        .then((info) => {
          if (!active) return;
          setHalls(
            [
              ...new Set(
                (info.courts ?? []).map((c) => c.location).filter((l) => l !== ""),
              ),
            ].sort((a, b) => a.localeCompare(b, "de")),
          );
        })
        .catch(() => {});
      tournamentDraws()
        .then((d) => {
          if (active) setDraws(d);
        })
        .catch(() => {});
    };
    load();
    const id = setInterval(load, 15000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, []);

  const props = { config, onConfigSaved };
  return (
    <main className="mx-auto flex min-h-full max-w-2xl flex-col gap-5 p-6 text-slate-800">
      <header className="flex items-center gap-3">
        <Workflow className="h-7 w-7 text-slate-400" />
        <div className="flex-1">
          <h1 className="text-2xl font-semibold leading-tight">Spielbetrieb</h1>
          <p className="text-sm text-slate-500">
            Wie Spiele aufs Feld kommen, wann sie voraussichtlich starten und wie
            die Spieler zum Feld finden.
          </p>
        </div>
      </header>
      <FeldvergabeAbschnitt {...props} />
      <DisziplinenAbschnitt {...props} halls={halls} draws={draws} />
      <PrognoseAbschnitt {...props} />
      <AufrufTimerAbschnitt {...props} />
      <MeetingpointAbschnitt {...props} onSprung={onSprung} />
    </main>
  );
}
