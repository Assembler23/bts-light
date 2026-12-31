// Tests für src/io/hallenRegeln.mjs + Drift gegen Rust `config::STANDARD_HALLE`.
// Aufruf: node scripts/test-hallen-regeln.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  GANZE,
  STANDARD,
  aufteilen,
  belegteWerte,
  ersteFreie,
  gleichStandard,
  regelAusWert,
  regelGruppen,
  regelName,
  regelWert,
  zusammenfuegen,
} from "../src/io/hallenRegeln.mjs";

let n = 0;
function pruefe(name, f) {
  f();
  n++;
  console.log("✓", name);
}

// Wie im Screenshot vom 31.12.2026: HD-A mit Gruppen, HE-A und XD-A einstufig.
const draws = [
  { discipline: "mens_doubles", event_name: "HD-A", draw_name: "Gruppe A" },
  { discipline: "mens_doubles", event_name: "HD-A", draw_name: "Gruppe B" },
  { discipline: "mens_doubles", event_name: "HD-A", draw_name: "HD-A" },
  { discipline: "mens_singles", event_name: "HE-A", draw_name: "Gruppe A" },
  { discipline: "mens_singles", event_name: "HE-A", draw_name: "HE-A" },
  { discipline: "mixed", event_name: "XD-A", draw_name: "XD-A" },
  { discipline: "mixed", event_name: "", draw_name: "Altlast" },
];

pruefe("je Disziplin eine Gruppe, Stufen nur bei mehrstufigen Konkurrenzen", () => {
  const g = regelGruppen(draws);
  assert.deepEqual(
    g.map((x) => x.titel),
    ["Herrendoppel (HD)", "Herreneinzel (HE)", "Mixed (MX)"],
  );
  assert.deepEqual(g[0].optionen.map((o) => o.label), [
    "Alle HD – ganze Disziplin",
    "HD-A – ganze Konkurrenz",
    "HD-A · Gruppe A",
    "HD-A · Gruppe B",
    "HD-A · HD-A",
  ]);
  // XD-A hat nur eine Stufe → keine eigene Stufen-Zeile; Draw ohne Konkurrenz bleibt wählbar.
  assert.deepEqual(g[2].optionen.map((o) => o.label), [
    "Alle MX – ganze Disziplin",
    "XD-A – ganze Konkurrenz",
    "Altlast",
  ]);
});

pruefe("Wert ↔ Regel verlustfrei, auch mit Doppelpunkt im Namen", () => {
  const r = { discipline: "mixed", event_name: "XD: A", draw_name: "Gr: 1" };
  assert.deepEqual(regelAusWert(regelWert(r)), r);
  assert.equal(regelWert({ discipline: "mixed" }), regelWert({ discipline: "mixed", event_name: "", draw_name: "" }));
});

pruefe("belegte Werte ohne die eigene Zeile, erste freie Option", () => {
  const g = regelGruppen(draws);
  const regeln = [
    { discipline: "mens_doubles", event_name: "", draw_name: "", hall: "1" },
    { discipline: "mens_doubles", event_name: "HD-A", draw_name: GANZE, hall: "2" },
  ];
  const b = belegteWerte(regeln, 0);
  assert.ok(!b.has(regelWert(regeln[0])));
  assert.ok(b.has(regelWert(regeln[1])));
  assert.equal(ersteFreie(g, regeln), g[0].optionen[2].wert);
  const alle = g.flatMap((x) => x.optionen).map((o) => ({ ...regelAusWert(o.wert), hall: "x" }));
  assert.equal(ersteFreie(g, alle), null);
});

pruefe("Standard-Halle getrennt und wieder zusammengefügt", () => {
  const alle = [
    { discipline: STANDARD, event_name: "", draw_name: "", hall: "Halle 1" },
    { discipline: "mixed", event_name: "", draw_name: "", hall: "Halle 2" },
  ];
  const { standard, ausnahmen } = aufteilen(alle);
  assert.equal(standard, "Halle 1");
  assert.equal(ausnahmen.length, 1);
  assert.deepEqual(zusammenfuegen(standard, ausnahmen), alle);
  assert.deepEqual(zusammenfuegen(" ", ausnahmen), ausnahmen);
  assert.equal(aufteilen(ausnahmen).standard, "");
});

pruefe("Namen auch für Regeln, die nicht mehr in der Liste stehen", () => {
  assert.equal(regelName({ discipline: "mens_doubles", event_name: "HD-A", draw_name: "Gruppe A" }), "HD-A · Gruppe A");
  assert.equal(regelName({ discipline: "mens_doubles", event_name: "HD-A", draw_name: "" }), "HD-A – ganze Konkurrenz");
  assert.equal(regelName({ discipline: "mens_doubles", event_name: "HD-A", draw_name: GANZE }), "HD-A – ganze Konkurrenz");
  assert.equal(regelName({ discipline: "mens_doubles", draw_name: "Gruppe A" }), "Gruppe A (HD, alle Konkurrenzen)");
  assert.equal(regelName({ discipline: "mixed" }), "Alle MX – ganze Disziplin");
});

pruefe("Disziplin-Regel mit Standard-Halle ist überflüssig", () => {
  assert.ok(gleichStandard({ discipline: "mixed", hall: "halle 1" }, "Halle 1"));
  assert.ok(!gleichStandard({ discipline: "mixed", event_name: "XD-A", hall: "Halle 1" }, "Halle 1"));
  assert.ok(!gleichStandard({ discipline: "mixed", hall: "Halle 2" }, "Halle 1"));
  assert.ok(!gleichStandard({ discipline: "mixed", hall: "Halle 1" }, ""));
});

pruefe("Konkurrenz-Option trägt die Marke für ältere Versionen", () => {
  const ko = regelGruppen(draws)[0].optionen[1];
  assert.equal(regelAusWert(ko.wert).draw_name, GANZE);
});

pruefe("Marken decken sich mit Rust", () => {
  const rs = readFileSync(new URL("../src-tauri/src/config.rs", import.meta.url), "utf8");
  assert.ok(rs.includes(`pub const STANDARD_HALLE: &str = "${STANDARD}";`), "Rust STANDARD_HALLE weicht ab");
  assert.ok(rs.includes(`pub const GANZE_KONKURRENZ: &str = "${GANZE}";`), "Rust GANZE_KONKURRENZ weicht ab");
});

console.log(`\n${n} Prüfungen bestanden`);
