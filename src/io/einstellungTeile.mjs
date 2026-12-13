// Umrechnungen der Einstellungs-Formulare (Spec einstellungen-entschlacken).
//
// Die Formulare halten Zahlen als Text (so lässt sich ein Feld leeren). Vor
// dem Speichern wird daraus eine Zahl. Die endgültige Normalisierung (Ersatz-
// werte, Mindestwerte, 3. nach 2. Aufruf …) macht der Kern in
// `config_teile.rs` — hier nur, was ein Feld in eine Zahl verwandelt.

/** Feldtext → ganze Zahl ≥ 0 (für `u32`-Felder). Leer, keine Zahl oder
 *  negativ → `ersatz`. Gerundet. Ein negativer Wert würde sonst das ganze
 *  Speichern scheitern lassen (serde lehnt ihn ab). */
export function zahlAusFeld(text, ersatz) {
  const n = minutenAusFeld(text, ersatz);
  return Math.round(n);
}

/** Feldtext → Kommazahl ≥ 0 (für `f64`-Minutenfelder, „1,5" erlaubt). Leer,
 *  keine Zahl oder negativ → `ersatz`. Nicht gerundet — der Kern nimmt
 *  Bruchteile, und ein gespeichertes 1.5 darf beim Speichern eines
 *  Nachbarfelds nicht still zu 2 werden. */
export function minutenAusFeld(text, ersatz) {
  const t = String(text ?? "").trim().replace(",", ".");
  const n = Number(t);
  return t === "" || !Number.isFinite(n) || n < 0 ? ersatz : n;
}

/** Richtzeit-Feld (Minuten) → Sekunden: leer oder keine Zahl → 5 min, sonst
 *  auf 1–30 min geklemmt — wie der Hinweis am Feld es ankündigt. */
export function richtzeitSekunden(text) {
  const min = zahlAusFeld(text, 5);
  return Math.min(30, Math.max(1, min)) * 60;
}

/** Sekunden der Richtzeit → Minuten fürs Feld (mindestens 1). */
export function richtzeitMinuten(sekunden) {
  return String(Math.max(1, Math.round((sekunden ?? 300) / 60)));
}

/** Tablet-PIN beim Tippen: nur Ziffern, höchstens 8. */
export function pinEingabe(text) {
  return String(text ?? "").replace(/\D/g, "").slice(0, 8);
}
