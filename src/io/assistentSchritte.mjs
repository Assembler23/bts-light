// Schrittfolge des Einrichtungsassistenten (Spec einstellungen-entschlacken,
// Abschnitt „Einrichtungsassistent“). Rein und ohne React — testbar mit
// scripts/test-assistent-schritte.mjs.
//
// Haupt-PC: Art → Turnierquelle → Liveticker → Tablets → Zusammenfassung
// (fünf Schritte, Kriterium E2). Zusätzlicher Ansage-PC: Art → Kopplung mit
// dem Turnier-PC, keine Vorlagen.

/** Wählbare Arten im ersten Schritt. Die ersten vier sind Vorlagen (ids wie
 *  `Vorlage` im Kern), dann „Ohne Vorlage“ und der Ansage-PC. */
export const ARTEN = [
  "zaehl_tablets",
  "zaehl_tablets_ansage",
  "grosses_turnier",
  "punktspiel",
  "ohne",
  "ansage_pc",
];

/** Ist die Art eine Vorlage, die am Ende angewendet wird? */
export function istVorlage(art) {
  return art !== "ohne" && art !== "ansage_pc" && ARTEN.includes(art);
}

/** Schrittfolge zur gewählten Art. */
export function schritte(art) {
  if (art === "ansage_pc") return ["art", "ansage_pc"];
  return ["art", "quelle", "liveticker", "tablets", "fertig"];
}

/** Mit welchem Schritt öffnet der Assistent? Ist das Passwort schon da und
 *  fehlt nur die Turnier-Kennung (neues Turnier), direkt der Liveticker-
 *  Schritt mit dem Kennungsfeld — nicht der ganze Assistent. */
export function startSchritt({ hatPasswort, guidFehlt, slave }) {
  return hatPasswort && guidFehlt && !slave ? "liveticker" : "art";
}

/** Welche Turnierquellen passen zur Art? „Punktspiel“ legt die Quelle fest;
 *  die Turnier-Vorlagen gehen mit BTP oder badhub-Turnier (wie
 *  `Vorlage::passt_zur_quelle` im Kern). */
export function quellenFuer(art) {
  if (art === "punktspiel") return ["punktspiel"];
  if (istVorlage(art)) return ["btp", "badhub"];
  return ["btp", "badhub", "punktspiel"];
}

/** Passt die gespeicherte Quelle nicht zur Art, die erste passende. */
export function quelleFuerArt(art, quelle) {
  const erlaubt = quellenFuer(art);
  return erlaubt.includes(quelle) ? quelle : erlaubt[0];
}

/** Vorschlag für den Verbindungsweg der Tablets beim Wechsel der Quelle:
 *  BTP → LAN, badhub-Turnier und Punktspiel → Cloud. Ein bestehendes
 *  „LAN + Cloud“ bleibt erhalten. */
export function verbindungsVorschlag(quelle, { lan, cloud }) {
  if (lan && cloud) return { lan: true, cloud: true };
  return quelle === "btp" ? { lan: true, cloud: false } : { lan: false, cloud: true };
}

/** Nächster bzw. voriger Schritt (null am Rand). */
export function naechster(folge, aktuell) {
  const i = folge.indexOf(aktuell);
  return i >= 0 && i < folge.length - 1 ? folge[i + 1] : null;
}
export function voriger(folge, aktuell) {
  const i = folge.indexOf(aktuell);
  return i > 0 ? folge[i - 1] : null;
}
