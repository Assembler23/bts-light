// Abholen der Ansage-Aufträge am Cloud-Ansage-Slave (src/io/fernAuftraege.mjs,
// Spec `ansage-ferne-halle`): Cursor, Bestandsaufnahme, Warten auf das Spiel.
//
// Ausfuehren: node scripts/test-fern-auftraege.mjs

import { neuesBuch, aufnehmen, offenLassen, WARTEN_MS } from "../src/io/fernAuftraege.mjs";

let fehler = 0;
function pruefe(label, bedingung) {
  console.log((bedingung ? "  ok   " : "  FAIL ") + label);
  if (!bedingung) fehler++;
}
const ids = (v) => JSON.stringify(v.map((j) => j.id));
const j = (id) => ({ id, kind: "court_call" });

console.log("=== Bestandsaufnahme ===");
{
  const b = neuesBuch();
  pruefe("erste Antwort wird nicht gesprochen", ids(aufnehmen(b, [j(1), j(2)], "Halle 2", true, 0)) === "[]");
  pruefe("Cursor steht danach auf der höchsten Nummer", b.letzteId === 2);
  pruefe("danach wird Neues gesprochen", ids(aufnehmen(b, [j(3)], "Halle 2", true, 1)) === "[3]");
  pruefe("leere Antwort lässt den Cursor stehen", ids(aufnehmen(b, [], "Halle 2", true, 2)) === "[]" && b.letzteId === 3);
}

console.log("=== Ansagen aus und Hallenwechsel ===");
{
  const b = neuesBuch();
  aufnehmen(b, [], "A", true, 0);
  pruefe("ausgeschaltet: nichts sprechen", ids(aufnehmen(b, [j(5)], "A", false, 1)) === "[]");
  pruefe("ausgeschaltet: Cursor läuft trotzdem mit", b.letzteId === 5);
  pruefe("nach dem Einschalten zuerst Bestandsaufnahme", ids(aufnehmen(b, [j(6)], "A", true, 2)) === "[]");
  pruefe("dann wieder sprechen", ids(aufnehmen(b, [j(7)], "A", true, 3)) === "[7]");
  pruefe("Hallenwechsel: Bestandsaufnahme", ids(aufnehmen(b, [j(8)], "B", true, 4)) === "[]");
  pruefe("Rand-Leerzeichen sind kein Hallenwechsel", ids(aufnehmen(b, [j(9)], " B ", true, 5)) === "[9]");
}

console.log("=== Warten auf das gerufene Spiel ===");
{
  const b = neuesBuch();
  aufnehmen(b, [], "A", true, 0);
  const versucht = aufnehmen(b, [j(10)], "A", true, 1000);
  pruefe("neuer Auftrag wird versucht", ids(versucht) === "[10]");
  offenLassen(b, j(10), 1000);
  pruefe("unaufgelöst: beim nächsten Abruf erneut, vor Neuem", ids(aufnehmen(b, [j(11)], "A", true, 4000)) === "[10,11]");
  offenLassen(b, j(10), 4000);
  pruefe("doppelt offen gelassen bleibt einmal", b.offen.length === 1);
  pruefe("innerhalb der Frist weiter versucht", ids(aufnehmen(b, [], "A", true, 1000 + WARTEN_MS - 1)) === "[10]");
  offenLassen(b, j(10), 1000 + WARTEN_MS);
  pruefe("nach der Frist aufgegeben", ids(aufnehmen(b, [], "A", true, 1000 + WARTEN_MS + 1)) === "[]");
  pruefe("aufgelöster Auftrag kommt nicht wieder", ids(aufnehmen(b, [], "A", true, 20_000)) === "[]");
}

console.log("=== Überlappende Antworten ===");
{
  const b = neuesBuch();
  aufnehmen(b, [], "A", true, 0);
  // Zwei Abrufe mit demselben Cursor, beide Antworten tragen Auftrag 12.
  pruefe("erste Antwort spricht", ids(aufnehmen(b, [j(12)], "A", true, 1)) === "[12]");
  pruefe("zweite, verspätete Antwort nicht noch einmal", ids(aufnehmen(b, [j(12)], "A", true, 2)) === "[]");
  pruefe("ältere Antwort mit Neuem und Altem: nur das Neue", ids(aufnehmen(b, [j(12), j(13)], "A", true, 3)) === "[13]");
}

console.log("=== Grenze ===");
{
  const b = neuesBuch();
  aufnehmen(b, [], "A", true, 0);
  for (let i = 1; i <= 200; i++) offenLassen(b, j(i), 0);
  pruefe("Merker der Wartezeiten bleibt beschränkt", b.offenSeit.size <= 64);
}

if (fehler) {
  console.error(`\n${fehler} Prüfung(en) fehlgeschlagen`);
  process.exit(1);
}
console.log("\nalle Prüfungen bestanden");
