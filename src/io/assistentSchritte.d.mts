// Typdeklaration der Schrittfolge des Einrichtungsassistenten.
import type { QuelleArt, Vorlage } from "../types";

export type AssistentArt = Vorlage | "ohne" | "ansage_pc";
export type AssistentSchritt =
  | "art"
  | "quelle"
  | "liveticker"
  | "tablets"
  | "fertig"
  | "ansage_pc";

export declare const ARTEN: AssistentArt[];
export declare function istVorlage(art: AssistentArt): art is Vorlage;
export declare function schritte(art: AssistentArt): AssistentSchritt[];
export declare function startSchritt(lage: {
  hatPasswort: boolean;
  guidFehlt: boolean;
  slave: boolean;
}): AssistentSchritt;
export declare function quellenFuer(art: AssistentArt): QuelleArt[];
export declare function quelleFuerArt(art: AssistentArt, quelle: QuelleArt): QuelleArt;
export declare function verbindungsVorschlag(
  quelle: QuelleArt,
  jetzt: { lan: boolean; cloud: boolean },
): { lan: boolean; cloud: boolean };
export declare function naechster(
  folge: AssistentSchritt[],
  aktuell: AssistentSchritt,
): AssistentSchritt | null;
export declare function voriger(
  folge: AssistentSchritt[],
  aktuell: AssistentSchritt,
): AssistentSchritt | null;
