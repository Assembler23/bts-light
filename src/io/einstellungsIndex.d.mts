// Typdeklaration für den Suchindex der Einstellungen (einstellungsIndex.mjs).

export type EinstellungsReiter =
  | "settings"
  | "spielbetrieb"
  | "tablets"
  | "announce"
  | "officials"
  | "monitors"
  | "checkin";

export interface EinstellungsAbschnitt {
  /** DOM-id des Abschnitts = Sprungziel. */
  id: string;
  view: EinstellungsReiter;
  /** Unterreiter der Seite, der für den Sprung offen sein muss. */
  unterreiter?: string;
  /** Sprungziel, solange der Abschnitt fehlt (Funktion aus): die
   *  Einschalt-Seite des Reiters. */
  ersatz?: string;
  titel: string;
  /** Frühere Überschrift auf der alten Einstellungsseite. */
  frueher?: string[];
  begriffe?: string[];
}

export declare const REITER_NAME: Record<EinstellungsReiter, string>;
export declare const ABSCHNITTE: EinstellungsAbschnitt[];
export declare function normalisiere(text: string): string;
export declare function suche(
  eingabe: string,
  abschnitte?: EinstellungsAbschnitt[],
): EinstellungsAbschnitt[];
export declare function umgezogene(
  abschnitte?: EinstellungsAbschnitt[],
): EinstellungsAbschnitt[];
