// Tests der Seitenlogik der Hallenspieltag-Ansichten (src/io/spieltagAnsicht.mjs)
// und der Inline-Kopien in src-tauri/assets/spieltag.html.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  MAX_PAAR_ZEILEN, ansichtAusPfad, aufDemFeld, basisAusPfad, kurzName, paarMass, waehle,
} from "../src/io/spieltagAnsicht.mjs";

let geprueft = 0;
const ok = (text) => { geprueft++; console.log(`ok  ${text}`); };

assert.equal(kurzName("Hans Heim"), "H. Heim");
assert.equal(kurzName("Anna-Lena von Berg"), "A. von Berg");
assert.equal(kurzName("***"), "***");
assert.equal(kurzName("Heim"), "Heim");
assert.equal(kurzName("  "), "");
assert.equal(kurzName(null), "");
assert.equal(kurzName("Ömer Yıldız"), "Ö. Yıldız");
ok("Namen werden für die schmale Spalte verkürzt, Anonymisierte bleiben ***");

assert.deepEqual(ansichtAusPfad("/info/begegnungen/1,2"), { art: "paar", positionen: [1, 2] });
assert.deepEqual(ansichtAusPfad("/bts-relay/ns/info/begegnungen/3,1/"), { art: "paar", positionen: [3, 1] });
assert.deepEqual(ansichtAusPfad("/info/begegnungen/2"), { art: "paar", positionen: [2] });
assert.deepEqual(ansichtAusPfad("/info/spieltag"), { art: "alle" });
assert.equal(ansichtAusPfad("/info/begegnungen/5,6"), null);
assert.equal(ansichtAusPfad("/info/begegnungen/1,2,3"), null);
assert.equal(ansichtAusPfad("/info/begegnung"), null);
assert.equal(basisAusPfad("/bts-relay/ns/info/begegnungen/1,2"), "/bts-relay/ns/");
assert.equal(basisAusPfad("/info/spieltag"), "/");
ok("Ansicht und Basis aus der Adresse");

const a = { position: 1, heim: "A" }, b = { position: 2, heim: "B" };
assert.deepEqual(waehle([b, a], [1, 2]), [a, b]);
assert.deepEqual(waehle([a], [1, 2]), [a, null]);
assert.deepEqual(waehle(null, [1]), [null]);
ok("Begegnungen nach Position gewählt, Fehlende als null");

const anz = { spiele: [
  { nr: 101, zustand: "beendet" },
  { nr: 102, zustand: "laeuft", feld: 2 },
  { nr: 103, zustand: "wird_uebermittelt", feld: 1 },
  { nr: 104, zustand: "offen" },
] };
assert.deepEqual(aufDemFeld(anz).map((z) => z.nr), [103, 102]);
assert.deepEqual(aufDemFeld(null), []);
ok("Kompakt: nur Spiele auf dem Feld, nach Feld");

for (const n of [1, 6, 8, 10, 16]) {
  const m = paarMass(800, n);
  const zeilen = Math.max(6, Math.min(MAX_PAAR_ZEILEN, n));
  const summe = m.zeile * zeilen + m.abstand * (zeilen - 1);
  assert.ok(Math.abs(summe - 800) < 0.001, `Höhe bei ${n}: ${summe}`);
  assert.ok(m.name * 1.14 * 2 <= m.zeile, `Doppelnamen passen bei ${n}`);
}
// 2 × 8 Spiele auf 1080p (Kopf ~ 22 %): Namen mindestens 20 px.
assert.ok(paarMass(1080 * 0.76, 8).name >= 20);
ok("Doppelansicht: Zeilen teilen sich die Höhe, Doppelnamen passen");

// ── Inline-Kopien in spieltag.html ──
const hier = dirname(fileURLToPath(import.meta.url));
const block = (text, marke, datei, einzug) => {
  const m = text.match(new RegExp(`// >>> ${marke}\\n([\\s\\S]*?)\\n *// <<< ${marke}`));
  assert.ok(m, `${datei}: Marken ${marke} fehlen`);
  return einzug ? m[1].split("\n").map((z) => z.replace(/^ {2}/, "")).join("\n") : m[1];
};
const seite = readFileSync(join(hier, "..", "src-tauri", "assets", "spieltag.html"), "utf8");
for (const [marke, datei] of [["spieltagAnsicht", "spieltagAnsicht.mjs"], ["begegnungAnsicht", "begegnungAnsicht.mjs"]]) {
  const modul = readFileSync(join(hier, "..", "src", "io", datei), "utf8");
  assert.equal(block(seite, marke, "spieltag.html", true), block(modul, marke, datei, false).replace(/^export /gm, ""),
    `Inline-Kopie ${marke} weicht vom Modul ab`);
}
ok("spieltag.html trägt beide Kopien wortgleich");

const skript = seite.slice(seite.indexOf("<script>"));
assert.ok(!/innerHTML|insertAdjacentHTML|document\.write/.test(skript), "kein HTML aus Daten");
assert.match(seite, /Diese Ansicht gibt es nur bei Punktspielen\./);
assert.match(skript, /info\/spieltag\/state/);
assert.match(skript, /info\/club-logo\?id=/);
assert.match(skript, /'If-None-Match'/);
ok("Seite: Text statt HTML, Hinweis, Stand-Route, Logo per ID, Marke");

console.log(`OK — ${geprueft} Prüfungen`);
