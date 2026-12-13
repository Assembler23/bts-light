// Drift-Test des Suchindex der Einstellungen (src/io/einstellungsIndex.mjs,
// Spec einstellungen-entschlacken, Kriterium E3).
//
// Prüft dreierlei:
// 1. Jeder Index-Eintrag steht als `id="…"` samt Überschrift in einer Seite —
//    sonst springt ein Suchtreffer ins Leere.
// 2. Jede Abschnitts-id in den Einstellungs-Dateien hat einen Eintrag — sonst
//    findet die Suche einen neuen Abschnitt nicht.
// 3. Die 23 Überschriften der alten Einstellungsseite (eingefroren) liefern
//    weiterhin einen Treffer — Umsteiger suchen mit den alten Wörtern.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import {
  ABSCHNITTE,
  normalisiere,
  suche,
  umgezogene,
} from "../src/io/einstellungsIndex.mjs";

let failures = 0;
function ok(name, bedingung, detail = "") {
  if (!bedingung) {
    failures++;
    console.error(`✗ ${name}${detail ? ` — ${detail}` : ""}`);
  } else {
    console.log(`✓ ${name}`);
  }
}

function dateien(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) return dateien(p);
    return p.endsWith(".tsx") ? [p] : [];
  });
}
const quellen = [...dateien("src/pages"), ...dateien("src/components")].map((p) => ({
  p,
  text: readFileSync(p, "utf8"),
}));

// 1. Jeder Eintrag hat eine Seite mit id und Überschrift.
for (const a of ABSCHNITTE) {
  const datei = quellen.find((q) => q.text.includes(`id="${a.id}"`));
  ok(`id ${a.id} steht in einer Seite`, !!datei);
  if (!datei) continue;
  // Überschrift: wörtlich, oder (Einschaltseite) als titel="…".
  const ueberschrift =
    datei.text.includes(`>${a.titel}<`) || datei.text.includes(`titel="${a.titel}`) ||
    datei.text.includes(`>${a.titel}\n`) || datei.text.includes(a.titel);
  ok(`Überschrift „${a.titel}" steht in ${datei.p}`, ueberschrift);
}

// 1b. Ein Ersatz-Sprungziel (Einschalt-Seite) muss es ebenfalls geben.
for (const a of ABSCHNITTE.filter((x) => x.ersatz)) {
  ok(
    `Ersatz ${a.ersatz} für ${a.id} steht in einer Seite`,
    quellen.some((q) => q.text.includes(`id="${a.ersatz}"`)),
  );
}

// 2. Jede Abschnitts-id der Einstellungs-Dateien hat einen Eintrag.
const ids = new Set(ABSCHNITTE.map((a) => a.id));
const einstellungsDateien = quellen.filter(
  (q) =>
    q.p.includes("pages/einstellungen/") ||
    q.p.endsWith("SetupWizard.tsx") ||
    q.p.endsWith("Einschaltseite.tsx"),
);
for (const q of einstellungsDateien) {
  for (const m of q.text.matchAll(/<Abschnitt id="([^"]+)"|<section id="(section-[^"]+)"/g)) {
    const id = m[1] ?? m[2];
    ok(`Abschnitt ${id} (${q.p}) hat einen Index-Eintrag`, ids.has(id));
  }
}
ok("ids sind eindeutig", ids.size === ABSCHNITTE.length);

// 3. Eingefrorene Überschriften der alten Einstellungsseite (vor v0.9.487).
const ALTE_UEBERSCHRIFTEN = [
  "Ansage-Slave-Modus (zweite Halle)",
  "1 · Liveticker-Ziel",
  "Turnierlogo (optional)",
  "Turnierquelle",
  "2 · BTP-Verbindung",
  "TP-Datei (Turnierdatenbank)",
  "3 · Badhub-Zugang",
  "Tablet-Verbindung",
  "Automatische Feldvergabe",
  "Disziplinen je Halle",
  "Startzeit-Prognose",
  "Ansagen",
  "Aufruf-Timer",
  "Meetingpoint",
  "Schiedsrichter",
  "Zähltafelbediener",
  "Schiedsrichterzettel",
  "Court-Monitor",
  "Vereine anzeigen",
  "Ballzähler",
  "Behandlungspause",
  "Hallen-Check-In",
  "Diagnose",
];
ok("23 alte Überschriften", ALTE_UEBERSCHRIFTEN.length === 23);
for (const t of ALTE_UEBERSCHRIFTEN) {
  const treffer = suche(t);
  ok(`Suche „${t}" findet etwas`, treffer.length > 0);
  // Der erste Treffer ist ein Abschnitt, dessen (frühere) Überschrift passt.
  const erster = treffer[0];
  const kopf = erster
    ? normalisiere([erster.titel, ...(erster.frueher ?? [])].join(" "))
    : "";
  ok(`„${t}" trifft zuerst die passende Überschrift`, kopf.includes(normalisiere(t)), erster?.titel);
}

// Normalisierung und Suche.
ok("Umlaute egal", normalisiere("Überschrift") === normalisiere("uberschrift"));
ok("ß egal", normalisiere("Größe") === "grosse");
ok("Suche zahltafel findet Zähltafelbediener", suche("zahltafel")[0]?.id === "section-zaehltafel");
ok("Suche Werbung findet Court-Monitor", suche("werbung")[0]?.id === "section-court-monitor");
ok("Suche drucker findet Zettel", suche("drucker")[0]?.id === "section-zetteldruck");
ok("leere Suche → nichts", suche("   ").length === 0);
ok("Unsinn → nichts", suche("xyzzy").length === 0);
ok("Wegweiser nennen nur umgezogene", umgezogene().every((a) => a.view !== "settings"));
ok(
  "unter Einstellungen höchstens 8 Abschnitte (E1)",
  ABSCHNITTE.filter((a) => a.view === "settings").length <= 8,
);

if (failures > 0) {
  console.error(`${failures} Fehler`);
  process.exit(1);
}
