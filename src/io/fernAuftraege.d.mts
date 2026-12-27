export const WARTEN_MS: number;
export interface AuftragsBuch<J extends { id: number }> {
  letzteId: number;
  baseline: boolean;
  halle: string | null;
  offen: { job: J; seit: number }[];
  offenSeit?: Map<number, number>;
}
export function neuesBuch<J extends { id: number }>(): AuftragsBuch<J>;
export function aufnehmen<J extends { id: number }>(
  buch: AuftragsBuch<J>,
  jobs: J[],
  halle: string | null | undefined,
  an: boolean,
  jetzt: number,
): J[];
export function offenLassen<J extends { id: number }>(
  buch: AuftragsBuch<J>,
  job: J,
  jetzt: number,
): void;
