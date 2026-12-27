// Ansage-Aufträge am Cloud-Ansage-Slave abholen (Spec `ansage-ferne-halle`).
//
// Reine Buchführung, ohne Ton und ohne Netz, damit sie sich prüfen lässt
// (scripts/test-fern-auftraege.mjs):
//
// - **Cursor:** Das Relay liefert nur Aufträge mit `id > letzteId`.
// - **Bestandsaufnahme:** Die erste Antwort nach dem Start, nach dem
//   Einschalten der Ansagen und nach einem Wechsel der Ansage-Halle wird nur
//   gemerkt, nicht gesprochen. Sonst holte der Slave die Aufrufe der letzten
//   Minute nach — dieselbe Regel wie beim Sprecher am Turnier-PC.
// - **Warten auf das Spiel:** Ein Auftrag, den der Slave noch nicht auflösen
//   kann (das gerufene Spiel ist noch nicht in seiner Liste), bleibt bis zu
//   WARTEN_MS offen und wird bei jedem Abruf erneut versucht.

/** So lange wartet ein noch nicht auflösbarer Auftrag. */
export const WARTEN_MS = 10_000;

export function neuesBuch() {
  return { letzteId: 0, baseline: false, halle: null, offen: [] };
}

/**
 * Nimmt die Aufträge eines Abrufs auf und liefert die, die jetzt zu
 * sprechen sind (noch offene zuerst, dann neue; jeder höchstens einmal).
 *
 * @param buch   Zustand aus `neuesBuch()`, wird fortgeschrieben.
 * @param jobs   Aufträge der Antwort (mit `id`).
 * @param halle  eingestellte Ansage-Halle dieses Geräts.
 * @param an     Ansagen eingeschaltet?
 * @param jetzt  Uhrzeit in ms.
 */
export function aufnehmen(buch, jobs, halle, an, jetzt) {
  // Nur was über dem bisherigen Cursor liegt, ist neu. Eine verspätete oder
  // überlappende Antwort (langsame Leitung: zwei Abrufe mit demselben
  // Cursor unterwegs) brächte sonst denselben Auftrag ein zweites Mal —
  // die Halle hörte den Aufruf doppelt (Review 27.12.2026).
  const vorher = buch.letzteId;
  for (const j of jobs) buch.letzteId = Math.max(buch.letzteId, j.id);
  const h = (halle || "").trim();
  if (!an) {
    // Aus: nichts sprechen, nichts offen halten — und beim Einschalten
    // neu Bestand aufnehmen.
    buch.baseline = false;
    buch.offen = [];
    return [];
  }
  if (!buch.baseline || buch.halle !== h) {
    buch.baseline = true;
    buch.halle = h;
    buch.offen = [];
    return [];
  }
  const offen = buch.offen.filter((o) => jetzt - o.seit < WARTEN_MS);
  const bekannt = new Set(offen.map((o) => o.job.id));
  buch.offen = [];
  const neu = jobs.filter((j) => j.id > vorher && !bekannt.has(j.id));
  return [...offen.map((o) => o.job), ...neu];
}

/**
 * Merkt einen Auftrag, der sich gerade nicht auflösen ließ, für den nächsten
 * Abruf vor — höchstens bis WARTEN_MS nach dem ersten Versuch.
 */
export function offenLassen(buch, job, jetzt) {
  if (buch.offen.some((o) => o.job.id === job.id)) return;
  const seit = buch.offenSeit?.get(job.id) ?? jetzt;
  if (jetzt - seit >= WARTEN_MS) return;
  if (!buch.offenSeit) buch.offenSeit = new Map();
  buch.offenSeit.set(job.id, seit);
  // Kleine Obergrenze: Mehr als eine Handvoll wartender Aufrufe gibt es nicht.
  if (buch.offenSeit.size > 64) {
    const aelteste = [...buch.offenSeit.keys()].slice(0, buch.offenSeit.size - 64);
    for (const k of aelteste) buch.offenSeit.delete(k);
  }
  buch.offen.push({ job, seit });
}
