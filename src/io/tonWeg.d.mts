// Typdeklaration für die reine Tonweg-Logik (tonWeg.mjs). Wird von
// announcer.ts importiert; die Laufzeit liegt im .mjs, damit Node sie testet.

export type TonFehlerCode =
  | "nicht_unterstuetzt"
  | "kein_geraet"
  | "keine_stimme"
  | "abgebrochen"
  | "ungueltig"
  | "intern";

export type TonBanner =
  | "kein_geraet"
  | "keine_stimme"
  | "rueckfall"
  | "geraet_fehlt";

export declare function fehlerCode(err: unknown): TonFehlerCode;

export declare function bannerFuer(
  code: TonFehlerCode | "frist",
): TonBanner | null;

export declare function pcmFristMs(samples: number, rate: number): number;

export declare function stimmeFristMs(segmente: string[], rate: number): number;

export declare function abschnitteTeilen(segmente: string[], max: number): string[];

export type FristErgebnis<T> =
  | { ok: true; wert: T }
  | { ok: false; code: TonFehlerCode | "frist" };

export declare function mitFrist<T>(
  promise: Promise<T>,
  ms: number,
  uhr?: {
    setTimeoutFn?: (cb: () => void, ms: number) => unknown;
    clearTimeoutFn?: (id: unknown) => void;
  },
): Promise<FristErgebnis<T>>;
export declare const VERTONUNG_FRIST_MS: number;
export declare const VERTONUNG_FRIST_GEMINI_MS: number;
export declare function vertonungFristMs(art: string | undefined, dienst?: string): number;
export declare const VERTONUNG_FRIST_TEXT: string;
export declare function vertonenMitFrist<T>(
  promise: Promise<T>,
  uhr?: { setTimeoutFn?: Function; clearTimeoutFn?: Function },
  fristMs?: number,
): Promise<T>;
