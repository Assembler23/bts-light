// Typdeklaration für die Umrechnungen der Einstellungs-Formulare.
export declare function zahlAusFeld(text: string, ersatz: number): number;
export declare function minutenAusFeld(text: string, ersatz: number): number;
export declare function richtzeitSekunden(text: string): number;
export declare function richtzeitMinuten(sekunden: number | undefined): string;
export declare function pinEingabe(text: string): string;
