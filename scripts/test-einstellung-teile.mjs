// Testet die Umrechnungen der Einstellungs-Formulare (src/io/einstellungTeile.mjs).
import {
  pinEingabe,
  richtzeitMinuten,
  richtzeitSekunden,
  zahlAusFeld,
  minutenAusFeld,
} from "../src/io/einstellungTeile.mjs";

let failures = 0;
function ok(name, got, want) {
  if (got !== want) {
    failures++;
    console.error(`✗ ${name}: erwartet ${JSON.stringify(want)}, bekam ${JSON.stringify(got)}`);
  } else {
    console.log(`✓ ${name}`);
  }
}

ok("Zahl aus Feld", zahlAusFeld("12", 1), 12);
ok("leeres Feld → Ersatz", zahlAusFeld("  ", 7), 7);
ok("Unsinn → Ersatz", zahlAusFeld("abc", 3), 3);
ok("gerundet", zahlAusFeld("2.6", 0), 3);
ok("0 bleibt 0", zahlAusFeld("0", 5), 0);
ok("negativ → Ersatz (serde lehnt u32 < 0 ab)", zahlAusFeld("-3", 8), 8);
ok("Minuten behalten Bruchteile", minutenAusFeld("1.5", 2), 1.5);
ok("Minuten mit Komma", minutenAusFeld("0,5", 2), 0.5);
ok("Minuten negativ → Ersatz", minutenAusFeld("-1", 2), 2);
ok("Minuten leer → Ersatz", minutenAusFeld("", 4), 4);
ok("Richtzeit leer → 5 min", richtzeitSekunden(""), 300);
ok("Richtzeit 0 → 1 min", richtzeitSekunden("0"), 60);
ok("Richtzeit 45 → 30 min", richtzeitSekunden("45"), 1800);
ok("Richtzeit 3 → 180 s", richtzeitSekunden("3"), 180);
ok("Sekunden → Minuten", richtzeitMinuten(240), "4");
ok("Sekunden fehlen → 5", richtzeitMinuten(undefined), "5");
ok("PIN nur Ziffern", pinEingabe("12a3-4"), "1234");
ok("PIN höchstens 8", pinEingabe("1234567890"), "12345678");

if (failures > 0) {
  console.error(`${failures} Fehler`);
  process.exit(1);
}
