// Typdeklaration für die Auswahlliste der Hallen-Regeln.
import type { DisciplineHallRule, DrawInfo } from "../types";

type RegelTeil = Pick<DisciplineHallRule, "discipline" | "event_name" | "draw_name">;
export interface RegelOption {
  wert: string;
  label: string;
  /** 0 = Disziplin, 1 = Konkurrenz, 2 = Stufe (Einrückung). */
  ebene: number;
}
export interface RegelGruppe {
  disziplin: string;
  titel: string;
  optionen: RegelOption[];
}
export declare const STANDARD: string;
export declare const GANZE: string;
export declare function disziplinKurz(d: string): string;
export declare function regelWert(r: Partial<RegelTeil>): string;
export declare function regelAusWert(wert: string): Required<RegelTeil>;
export declare function regelName(r: Partial<RegelTeil>): string;
export declare function regelGruppen(draws: DrawInfo[]): RegelGruppe[];
export declare function belegteWerte(regeln: DisciplineHallRule[], i: number): Set<string>;
export declare function ersteFreie(gruppen: RegelGruppe[], regeln: DisciplineHallRule[]): string | null;
export declare function aufteilen(alle: DisciplineHallRule[]): {
  standard: string;
  ausnahmen: DisciplineHallRule[];
};
export declare function zusammenfuegen(
  standard: string,
  ausnahmen: DisciplineHallRule[],
): DisciplineHallRule[];
export declare function gleichStandard(regel: DisciplineHallRule, standard: string): boolean;
