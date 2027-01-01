// Schalter „Halle in der Ansage nennen" (announce_hall_name, v0.9.498).
//
// Prüft den echten Aufruf-Baukasten aus src/io/announcer.ts: Er wird mit
// rolldown (dem Bündler von Vite) gebündelt (die TS-Datei lässt sich von Node nicht direkt laden)
// und mit und ohne Schalter aufgerufen. Geprüft wird beides, was gesprochen
// wird: die Segmente (Windows-/Browser-Stimme) und das SSML (Cloud-Stimme).
//
// Ausführen: node scripts/test-ansage-halle.mjs
import { build } from "rolldown";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = mkdtempSync(join(tmpdir(), "ansage-halle-"));
const out = join(dir, "announcer.mjs");
await build({
  input: "src/io/announcer.ts",
  platform: "node",
  logLevel: "silent",
  output: { file: out, format: "esm" },
});
const a = await import(pathToFileURL(out).href);
rmSync(dir, { recursive: true, force: true });

let fehler = 0;
function pruefe(label, bedingung) {
  console.log((bedingung ? "  ok   " : "  FAIL ") + label);
  if (!bedingung) fehler++;
}

const eingabe = {
  discipline: "mens_doubles",
  className: "A",
  teamANames: ["Müller", "Meier"],
  teamBNames: ["Schmidt", "Schulz"],
  hall: "Halle 2",
};
const azure = { voice: "de-DE-FlorianMultilingualNeural", synthesize: async () => "" };
const text = (p) => p.segments.join(" ") + " " + (p.ssml ?? "");

console.log("=== Vorbereitungs-Aufruf ===");
{
  const mit = a.preparePreparationAnnouncement(eingabe, "de", { azure });
  pruefe("ohne Schalter: Halle genannt", /Bitte in Halle 2\./.test(mit.segments.join(" ")));
  pruefe("ohne Schalter: Halle im SSML", /Bitte in Halle 2\./.test(mit.ssml ?? ""));
  const an = a.preparePreparationAnnouncement(eingabe, "de", { azure, hallNennen: true });
  pruefe("Schalter an: Halle genannt", /Halle 2/.test(text(an)));
  const aus = a.preparePreparationAnnouncement(eingabe, "de", { azure, hallNennen: false });
  pruefe("Schalter aus: keine Halle in Segmenten", !/Halle/.test(aus.segments.join(" ")));
  pruefe("Schalter aus: keine Halle im SSML", !!aus.ssml && !/Halle/.test(aus.ssml));
  pruefe("Schalter aus: Paarung bleibt", /Schmidt/.test(aus.segments.join(" ")));
  pruefe("Eingabe des Aufrufers bleibt unverändert", eingabe.hall === "Halle 2");
  const nach = a.preparePreparationAnnouncement(
    { ...eingabe, teamBNames: [], callStage: 2 },
    "en",
    { hallNennen: false },
  );
  pruefe("Nachruf englisch ohne Halle", !/Halle|report to/.test(nach.segments.join(" ")));
}

console.log("=== Meetingpoint-Nachruf ===");
{
  const mit = a.prepareMeetingpointMissing(["Müller"], "Halle 2", "de", { azure });
  pruefe("ohne Schalter: „zum Meetingpoint in Halle 2“", /Meetingpoint in Halle 2\./.test(text(mit)));
  const aus = a.prepareMeetingpointMissing(["Müller"], "Halle 2", "de", { azure, hallNennen: false });
  pruefe("Schalter aus: „Bitte zum Meetingpoint.“", aus.segments.includes("Bitte zum Meetingpoint."));
  pruefe("Schalter aus: keine Halle im SSML", !/Halle/.test(aus.ssml ?? ""));
  const zusatz = a.prepareMeetingpointMissing(
    ["Müller"], "Halle 2", "de", { hallNennen: false }, "Bitte zur Tribüne gehen.",
  );
  pruefe("mit Zusatz: nur der Zusatz", zusatz.segments[1] === "Bitte zur Tribüne gehen.");
}

console.log("=== Jeder Aufruf-Weg reicht den Schalter weiter ===");
{
  // Die Optionen werden an mehreren Stellen von Hand gebaut. Ein neuer Weg
  // ohne `hallNennen` nennte die Halle still weiter — deshalb hier gezählt:
  // Wo die Aussprache-Korrekturen aus der Einstellung kommen, muss auch der
  // Hallen-Schalter stehen.
  for (const datei of [
    "src/io/announceCourt.ts", // ansageOptionen: Auftrags-Player + Cloud-Slave
    "src/pages/PreparationPanel.tsx",
    "src/pages/AnnouncePage.tsx",
  ]) {
    const q = readFileSync(datei, "utf8");
    const korrektur = (q.match(/nameOverridesEnabled: announce\.name_overrides_enabled/g) ?? []).length;
    const halle = (q.match(/hallNennen: announce\.announce_hall_name !== false/g) ?? []).length;
    pruefe(`${datei}: ${halle} von ${korrektur} Optionen mit Schalter`, korrektur > 0 && halle === korrektur);
  }
  const jobs = readFileSync("src/io/announceJobs.ts", "utf8");
  pruefe(
    "announceJobs baut Aufrufe nur über ansageOptionen",
    !/nameOverridesEnabled:/.test(jobs) && /ansageOptionen\(cfg/.test(jobs),
  );
}

if (fehler) {
  console.error(`\n${fehler} Prüfung(en) fehlgeschlagen`);
  process.exit(1);
}
console.log("\nalle Prüfungen bestanden");
