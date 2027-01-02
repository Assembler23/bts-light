import { useEffect, useRef, useState } from "react";
import { Tv } from "lucide-react";
import { slaveDevices, slaveMonitorAuftrag, slaveMonitore } from "../api";
import { DeviceRow, type FeldWahl } from "../pages/CourtMonitorPanel";
import { gehoertZurHalle } from "../io/slaveMonitore.mjs";
import type { MonitorAuftrag, MonitorDeviceInfo } from "../types";

const POLL_MS = 3000;

/**
 * Monitore der fernen Halle am Slave-PC zuordnen (ADR 0112).
 *
 * Der Turnier-PC bleibt die einzige Wahrheit: Jede Änderung geht über den
 * Relay zu ihm, er prüft und speichert. Die Liste zeigt deshalb nach einem
 * Klick erst dann das neue Ziel, wenn es von dort zurückkommt.
 */
export function SlaveMonitorePanel({ halle }: { halle: string }) {
  const [monitore, setMonitore] = useState<MonitorDeviceInfo[]>([]);
  const [alleFelder, setAlleFelder] = useState<FeldWahl[]>([]);
  const [ladeFehler, setLadeFehler] = useState("");
  const [fehler, setFehler] = useState("");
  const [laeuft, setLaeuft] = useState(false);
  const lebt = useRef(true);

  const laden = () => {
    slaveMonitore()
      .then((m) => {
        if (!lebt.current) return;
        setMonitore(m);
        setLadeFehler("");
      })
      .catch((e) => lebt.current && setLadeFehler(String(e)));
    slaveDevices()
      .then(
        (d) =>
          lebt.current &&
          setAlleFelder(
            d.courts.map((c) => ({ court_id: c.id, court: c.label, location: c.hall })),
          ),
      )
      .catch(() => {});
  };
  useEffect(() => {
    lebt.current = true;
    laden();
    const id = window.setInterval(laden, POLL_MS);
    return () => {
      lebt.current = false;
      window.clearInterval(id);
    };
  }, []);

  async function sende(geraet: string, auftrag: MonitorAuftrag) {
    setLaeuft(true);
    setFehler("");
    try {
      await slaveMonitorAuftrag(geraet, auftrag);
      laden();
    } catch (e) {
      if (lebt.current) setFehler(String(e));
    } finally {
      if (lebt.current) setLaeuft(false);
    }
  }

  // Ohne gewählte Halle fordert das Feld darüber die Auswahl ein.
  if (halle === "") return null;
  const eigene = monitore.filter((m) => gehoertZurHalle(m, alleFelder));

  return (
    <section className="flex flex-col gap-3 rounded-xl border border-violet-300 bg-violet-50 p-5 shadow-sm">
      <div className="flex items-center gap-2 font-medium text-violet-900">
        <Tv size={18} className="shrink-0" />
        Monitore dieser Halle
        {laeuft && <span className="text-xs font-normal text-violet-700">speichere …</span>}
      </div>
      {(fehler || ladeFehler) && (
        <p role="alert" className="rounded-lg bg-rose-50 px-3 py-2 text-sm text-rose-800">
          {fehler || ladeFehler}
        </p>
      )}
      {eigene.length === 0 ? (
        <p className="text-sm text-violet-800">
          Noch kein Monitor gemeldet. Sobald ein Monitor im Netz dieses PCs
          läuft, erscheint er hier mit dem Code, den der TV zeigt.
        </p>
      ) : (
        <div className={`flex flex-col gap-2 ${laeuft ? "pointer-events-none opacity-60" : ""}`}>
          {eigene.map((m) => (
            <DeviceRow
              key={m.id}
              fern
              device={m}
              courts={alleFelder}
              ads={[]}
              allHalls={[]}
              punktspiel={false}
              begegnungen={[]}
              comboVertical={m.comboVertical}
              comboLast={false}
              onAssign={(target, comboVertical) =>
                void sende(m.id, {
                  art: "zuweisen",
                  target,
                  comboVertical: comboVertical ?? null,
                })
              }
              onSetHall={() => {}}
              onIdentify={() => void sende(m.id, { art: "befehl", kind: "identify" })}
              onReload={() => void sende(m.id, { art: "befehl", kind: "reload" })}
              tv={undefined}
              tvUnterwegs={false}
              onTv={() => {}}
            />
          ))}
        </div>
      )}
    </section>
  );
}
