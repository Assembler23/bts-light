export type DienstArt = "azure" | "elevenlabs" | "openai" | "gemini" | "openrouter";
/** Wählbare Sprachdienste in Anzeige-Reihenfolge. */
export const DIENSTE: ReadonlyArray<{ wert: string; name: string; art: DienstArt; modell?: string }>;
/** Modell-Familie eines OpenRouter-Dienstes („elevenlabs“, „google“, „microsoft“), sonst "". */
export function openrouterFamilie(dienst: string | undefined | null): string;
/** Dienst-Wert mit alten Werten (Gemini 2.5) auf ihren Nachfolger gehoben. */
export function dienstNormalisiert(dienst: string | undefined | null): string | undefined | null;
/** Anbieter zu einem `dienst`-Wert; unbekannt/leer → "azure". */
export function dienstArt(dienst: string | undefined | null): DienstArt;
/** Anzeigename; unbekannt → "Azure". */
export function dienstName(dienst: string | undefined | null): string;
/** Ist ein Dienst gerade wählbar? (OpenRouter-Modell in der Liste; null → ja) */
export function dienstVerfuegbar(dienst: string | undefined | null, verfuegbar: string[] | null | undefined): boolean;
/** Ist der gewählte Dienst vollständig eingerichtet? */
export function cloudStimmeVollstaendig(az: {
  enabled: boolean;
  dienst?: string;
  key?: string;
  region?: string;
  elevenlabs_key?: string;
  openai_key?: string;
  gemini_key?: string;
  openrouter_key?: string;
} | undefined | null): boolean;
