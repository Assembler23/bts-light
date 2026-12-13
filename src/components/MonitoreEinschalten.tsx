// Gemeinsamer Einschalter von Monitoren und Siegerehrung (Spec
// einstellungen-entschlacken): beide hängen an `court_monitor.enabled`.
import type { AppConfig } from "../types";
import { Einschaltseite } from "./Einschaltseite";

export function MonitoreEinschalten({
  config,
  laeuft,
  fehler,
  onSchalten,
}: {
  config: AppConfig;
  laeuft: boolean;
  fehler?: string;
  onSchalten: (an: boolean) => void;
}) {
  return (
    <Einschaltseite
      id="section-monitore"
      an={config.court_monitor.enabled}
      titel="Monitore und Siegerehrung"
      erklaerung={
        <>
          TV-Anzeigen am Spielfeld und in der Halle (Raspberry Pi, Fernseher,
          Stream): Werbung im Leerlauf, die Match-Ansicht, sobald ein Spiel
          aufs Feld kommt, Übersichten und das Podium der Siegerehrung. Der
          Schalter gilt für beide Reiter, Monitore und Siegerehrung.
        </>
      }
      anText="Monitore und Siegerehrung sind an — der Schalter gilt für beide Reiter."
      laeuft={laeuft}
      fehler={fehler}
      onSchalten={onSchalten}
    />
  );
}
