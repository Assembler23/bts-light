// Monitore am Slave-PC (ADR 0112): Welche Geräte gehören in die Liste, und
// bietet die Zeile dort nur an, was der Turnier-PC auch annimmt?
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { gehoertZurHalle } from "../src/io/slaveMonitore.mjs";

const felder = [{ court_id: 55 }, { court_id: 58 }];
const g = (target, online = true) => gehoertZurHalle({ online, target }, felder);
assert.equal(g(null), true, "neuer Monitor muss zuordenbar sein");
assert.equal(g({ kind: "court", court_id: 55 }), true);
assert.equal(g({ kind: "court_tafel", court_id: 9 }), false, "andere Halle");
assert.equal(g({ kind: "court_combo", court_ids: [55, 58] }), true);
assert.equal(g({ kind: "court_combo", court_ids: [9, 10] }), false);
assert.equal(g({ kind: "info_overview" }), true);
assert.equal(g(null, false), false, "offline: nur der Turnier-PC räumt auf");
assert.equal(
  gehoertZurHalle({ online: true, target: { kind: "court", court_id: 9 } }, []),
  true,
  "ohne Feldliste nichts ausblenden",
);

// Oberfläche und Kern müssen dieselben Anzeigen meinen.
const tsx = readFileSync("src/pages/CourtMonitorPanel.tsx", "utf8");
const liste = tsx.match(/const FERNE_ZIELE = new Set<[^>]*>\(\[([^\]]*)\]/)[1];
const ui = [...liste.matchAll(/"([a-z_]+)"/g)].map((m) => m[1]).sort();
const rs = readFileSync("src-tauri/src/tablet/monitor_auftrag.rs", "utf8");
const pruefung = rs.slice(rs.indexOf("match ziel {"), rs.indexOf("nur am Turnier-PC zuweisen"));
const kern = [...new Set([...pruefung.matchAll(/MonitorTarget::(\w+)/g)].map((m) => m[1]))]
  .map((n) => n.replace(/(?!^)([A-Z])/g, "_$1").toLowerCase())
  .sort();
assert.deepEqual(ui, kern);
console.log("Slave-Monitore: OK");
