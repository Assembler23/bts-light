// Schrittfolge des Einrichtungsassistenten (src/io/assistentSchritte.mjs,
// Spec einstellungen-entschlacken, Kriterium E2 und Abschnitt
// „Einrichtungsassistent“).
import { readFileSync } from "node:fs";
import {
  ARTEN,
  istVorlage,
  naechster,
  quelleFuerArt,
  quellenFuer,
  schritte,
  startSchritt,
  verbindungsVorschlag,
  voriger,
} from "../src/io/assistentSchritte.mjs";

let failures = 0;
function ok(name, ist, soll) {
  const a = JSON.stringify(ist);
  const b = JSON.stringify(soll);
  if (a !== b) {
    failures++;
    console.error(`✗ ${name}: ${a} ≠ ${b}`);
  } else {
    console.log(`✓ ${name}`);
  }
}

// E2: Zähl-Tablets mit BTP in höchstens fünf Schritten.
ok("Zähl-Tablets: fünf Schritte", schritte("zaehl_tablets").length <= 5, true);
for (const art of ARTEN) {
  ok(`${art}: höchstens fünf Schritte`, schritte(art).length <= 5, true);
  ok(`${art}: beginnt mit der Art`, schritte(art)[0], "art");
}
ok("Ansage-PC: kurzer Weg ohne Vorlagen", schritte("ansage_pc"), ["art", "ansage_pc"]);
ok("Ansage-PC ist keine Vorlage", istVorlage("ansage_pc"), false);
ok("Ohne Vorlage ist keine Vorlage", istVorlage("ohne"), false);
ok("Großes Turnier ist eine Vorlage", istVorlage("grosses_turnier"), true);

// Start: frisch → Art; Passwort da, nur GUID fehlt → Liveticker.
ok("frische Installation", startSchritt({ hatPasswort: false, guidFehlt: true, slave: false }), "art");
ok("nur Kennung fehlt", startSchritt({ hatPasswort: true, guidFehlt: true, slave: false }), "liveticker");
ok("Ansage-PC ohne Kennung", startSchritt({ hatPasswort: true, guidFehlt: true, slave: true }), "art");
ok("alles da (erneuter Aufruf)", startSchritt({ hatPasswort: true, guidFehlt: false, slave: false }), "art");

// Quelle × Art (wie Vorlage::passt_zur_quelle im Kern).
ok("Punktspiel legt die Quelle fest", quellenFuer("punktspiel"), ["punktspiel"]);
ok("Turnier-Vorlagen: BTP oder badhub", quellenFuer("zaehl_tablets"), ["btp", "badhub"]);
ok("Ohne Vorlage: alle Quellen", quellenFuer("ohne"), ["btp", "badhub", "punktspiel"]);
ok("unpassende Quelle → erste passende", quelleFuerArt("grosses_turnier", "punktspiel"), "btp");
ok("passende Quelle bleibt", quelleFuerArt("zaehl_tablets", "badhub"), "badhub");
ok("Punktspiel erzwingt Punktspiel", quelleFuerArt("punktspiel", "btp"), "punktspiel");

// Verbindungsvorschlag; LAN + Cloud bleibt.
ok("BTP → LAN", verbindungsVorschlag("btp", { lan: false, cloud: true }), { lan: true, cloud: false });
ok("badhub → Cloud", verbindungsVorschlag("badhub", { lan: true, cloud: false }), { lan: false, cloud: true });
ok("LAN + Cloud bleibt", verbindungsVorschlag("btp", { lan: true, cloud: true }), { lan: true, cloud: true });

// Blättern.
const f = schritte("zaehl_tablets");
ok("weiter von Art", naechster(f, "art"), "quelle");
ok("am Ende kein weiter", naechster(f, "fertig"), null);
ok("zurück vom Liveticker", voriger(f, "liveticker"), "quelle");
ok("am Anfang kein zurück", voriger(f, "art"), null);

// Drift: Die Vorlagen-ids stimmen mit dem Kern überein.
const kern = readFileSync("src-tauri/src/vorlagen.rs", "utf8");
for (const id of ARTEN.filter(istVorlage)) {
  const variante = id
    .split("_")
    .map((t) => t[0].toUpperCase() + t.slice(1))
    .join("");
  ok(`Vorlage ${id} gibt es im Kern (${variante})`, kern.includes(`    ${variante},`), true);
}

if (failures > 0) {
  console.error(`${failures} Fehler`);
  process.exit(1);
}
