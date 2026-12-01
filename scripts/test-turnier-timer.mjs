// Timer des Turniers („Spiel nach Zeit“) auf allen Anzeigen
// (src/io/turnierTimer.mjs): Lage und Text, Ton nur beim Übergang, Schalter
// je Gerät, das Zusammenspiel der Anzeige mit Attrappen — und die
// Inline-Kopien von Code und Gestaltung in monitor, tafel, overview und
// combo wortgleich.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import {
  turnierTimerLage, turnierTimerKennung, turnierTimerSignal,
  turnierTimerTonWahl, turnierTimerAnzeige, TURNIER_TIMER_TON_KEY,
} from "../src/io/turnierTimer.mjs";

let failures = 0;
function ok(name, got, want) {
  const g = JSON.stringify(got), w = JSON.stringify(want);
  if (g !== w) { console.error(`✗ ${name}: erwartet ${w}, war ${g}`); failures++; }
  else console.log(`✓ ${name}`);
}

// ── Lage ────────────────────────────────────────────────────────────────
const J = 1_800_000_000_000;
ok("ohne Timer", turnierTimerLage(null, J), null);
ok("kaputter Timer", turnierTimerLage({ paused: false }, J), null);
const laeuft = turnierTimerLage({ minutes: 20, title: "Runde 3", endsAtMs: J + 754_200 }, J);
ok("läuft: Text aufgerundet", [laeuft.zustand, laeuft.text, laeuft.titel, laeuft.status], ["laeuft", "12:35", "Runde 3", ""]);
ok("über eine Stunde", turnierTimerLage({ endsAtMs: J + 3_725_000 }, J).text, "1:02:05");
ok("knapp ab 60 s", turnierTimerLage({ endsAtMs: J + 60_000 }, J).zustand, "knapp");
ok("61 s noch nicht knapp", turnierTimerLage({ endsAtMs: J + 61_000 }, J).zustand, "laeuft");
const ende = turnierTimerLage({ endsAtMs: J - 5_000 }, J);
ok("Abpfiff: nie negativ", [ende.zustand, ende.text, ende.status], ["ende", "0:00", "Abpfiff"]);
const steht = turnierTimerLage({ paused: true, restS: 75.9 }, J);
ok("angehalten", [steht.zustand, steht.text, steht.status], ["pause", "1:15", "Angehalten"]);
ok("angehalten bei 0 = Abpfiff", turnierTimerLage({ paused: true, restS: 0 }, J).zustand, "ende");
ok("Kennung leer ohne Lage", turnierTimerKennung(null), "");
ok("Kennung", turnierTimerKennung(laeuft), "laeuft|12:35|Runde 3");

// ── Signal nur beim Übergang ────────────────────────────────────────────
const L = (zustand) => ({ zustand });
ok("Laden in der letzten Minute: still", turnierTimerSignal(null, L("knapp")), null);
ok("Laden nach Abpfiff: still", turnierTimerSignal(null, L("ende")), null);
ok("1 Minute: Vorwarnung", turnierTimerSignal(L("laeuft"), L("knapp")), "vorwarnung");
ok("knapp → knapp: still", turnierTimerSignal(L("knapp"), L("knapp")), null);
ok("knapp → ende: Abpfiff", turnierTimerSignal(L("knapp"), L("ende")), "abpfiff");
ok("läuft → ende (Sprung): Abpfiff", turnierTimerSignal(L("laeuft"), L("ende")), "abpfiff");
ok("angehalten → knapp (Fortsetzen): still", turnierTimerSignal(L("pause"), L("knapp")), null);
ok("angehalten → ende: still", turnierTimerSignal(L("pause"), L("ende")), null);
ok("ende → ende: still", turnierTimerSignal(L("ende"), L("ende")), null);
ok("Timer weg: still", turnierTimerSignal(L("knapp"), null), null);

// ── Schalter je Gerät ───────────────────────────────────────────────────
function speicher(start) {
  const m = new Map(Object.entries(start || {}));
  return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => m.set(k, v), m };
}
{
  const s = speicher();
  ok("Standard: aus", turnierTimerTonWahl("", s), false);
  ok("?timerton=1: an", turnierTimerTonWahl("?timerton=1", s), true);
  ok("gemerkt", s.m.get(TURNIER_TIMER_TON_KEY), "1");
  ok("nach Umleitung ohne Parameter: weiter an", turnierTimerTonWahl("?device=x", s), true);
  ok("?timerton=0: aus und gemerkt", [turnierTimerTonWahl("?timerton=0", s), turnierTimerTonWahl("", s)], [false, false]);
  ok("Unsinn zählt nicht", turnierTimerTonWahl("?timerton=ja", speicher()), false);
  const kaputt = { getItem() { throw new Error("gesperrt"); }, setItem() { throw new Error("gesperrt"); } };
  ok("gesperrter Speicher: Parameter gilt trotzdem", turnierTimerTonWahl("?timerton=1", kaputt), true);
  ok("gesperrter Speicher ohne Parameter: aus", turnierTimerTonWahl("", kaputt), false);
}

// ── Anzeige mit Attrappen ───────────────────────────────────────────────
function attrappen(search, start) {
  const toene = [];
  const hoerer = [];
  class AC {
    constructor() { this.state = "running"; this.currentTime = 0; this.destination = {}; }
    resume() {}
    createOscillator() {
      return { type: "", frequency: {}, connect() {}, start(a) { toene.push(a); }, stop() {} };
    }
    createGain() {
      return { gain: { setValueAtTime() {}, linearRampToValueAtTime() {} }, connect() {} };
    }
  }
  const welt = { location: { search }, localStorage: speicher(start), AudioContext: AC };
  function el() {
    const klassen = new Set(["turnier-timer", "turnier-timer-frei"]);
    return {
      classList: { add: (k) => klassen.add(k), remove: (k) => klassen.delete(k) },
      get className() { return [...klassen].join(" "); },
      kinder: [], set textContent(v) { this.kinder = v ? [v] : []; },
      get textContent() { return this.kinder.map((k) => (typeof k === "string" ? k : k.textContent)).join(" "); },
      appendChild(k) { this.kinder.push(k); },
    };
  }
  const dokument = {
    createElement() { return { className: "", textContent: "" }; },
    addEventListener(art) { hoerer.push(art); },
  };
  return { welt, dokument, el, toene, hoerer };
}
{
  let jetzt = J;
  const a = attrappen("?timerton=1");
  const chip = a.el();
  const zeigen = turnierTimerAnzeige({ elemente: () => [chip, null], jetzt: () => jetzt, welt: a.welt, dokument: a.dokument });
  ok("Ton an: Geste gibt frei", a.hoerer, ["pointerdown", "keydown"]);
  const t = { minutes: 2, title: "Runde 1", endsAtMs: J + 61_000 };
  zeigen(t);
  ok("Chip gezeichnet", [chip.className, chip.textContent], ["turnier-timer turnier-timer-frei laeuft", "Runde 1 1:01"]);
  ok("kein Ton beim ersten Bild", a.toene.length, 0);
  jetzt = J + 1_000;
  zeigen(t);
  ok("Vorwarnung: zwei Töne", [chip.className, a.toene.length], ["turnier-timer turnier-timer-frei knapp", 2]);
  jetzt = J + 61_000;
  zeigen(t);
  ok("Abpfiff: drei Töne dazu", [chip.className, chip.textContent, a.toene.length], ["turnier-timer turnier-timer-frei ende", "Runde 1 0:00 Abpfiff", 5]);
  zeigen(t);
  ok("Abpfiff nur einmal", a.toene.length, 5);
  zeigen(null);
  ok("Timer weg: Chip leer", [chip.className, chip.textContent], ["turnier-timer turnier-timer-frei", ""]);
}
{
  let jetzt = J;
  const a = attrappen("");
  const chip = a.el();
  const zeigen = turnierTimerAnzeige({ elemente: () => [chip], jetzt: () => jetzt, welt: a.welt, dokument: a.dokument });
  const t = { endsAtMs: J + 1_000 };
  zeigen(t); jetzt = J + 1_000; zeigen(t);
  ok("Ton aus (Standard): kein Ton, keine Hörer", [a.toene.length, a.hoerer.length, chip.className], [0, 0, "turnier-timer turnier-timer-frei ende"]);
}
{
  // Ohne AudioContext (alter Browser): Anzeige läuft, nichts wirft.
  let jetzt = J;
  const a = attrappen("?timerton=1");
  delete a.welt.AudioContext;
  const chip = a.el();
  const zeigen = turnierTimerAnzeige({ elemente: () => [chip], jetzt: () => jetzt, welt: a.welt, dokument: a.dokument });
  const t = { endsAtMs: J + 1_000 };
  zeigen(t); jetzt = J + 2_000; zeigen(t);
  ok("ohne AudioContext: Anzeige trotzdem", chip.className, "turnier-timer turnier-timer-frei ende");
}

// ── Inline-Kopien ───────────────────────────────────────────────────────
{
  const hier = dirname(fileURLToPath(import.meta.url));
  const assets = join(hier, "..", "src-tauri", "assets");
  const seiten = ["monitor.html", "tafel.html", "overview.html", "combo.html"];
  const modul = readFileSync(join(hier, "..", "src", "io", "turnierTimer.mjs"), "utf8");
  const erwartet = modul.split("\n\n").slice(1).join("\n\n").replace(/^export /gm, "").trim();
  const js = /\/\* <turnierTimer\.mjs> \*\/\n([\s\S]*?)\n\/\* <\/turnierTimer\.mjs> \*\//;
  const css = /\/\* <turnier-timer\.css> \*\/\n([\s\S]*?)\n\/\* <\/turnier-timer\.css> \*\//;
  const cssMonitor = readFileSync(join(assets, "monitor.html"), "utf8").match(css);
  ok("monitor.html trägt die Gestaltung", !!cssMonitor, true);
  for (const seite of seiten) {
    const html = readFileSync(join(assets, seite), "utf8");
    const m = html.match(js);
    ok(`${seite} trägt turnierTimer.mjs wortgleich`, !!m && m[1].trim() === erwartet, true);
    const c = html.match(css);
    ok(`${seite} trägt die Timer-Gestaltung wortgleich`, !!c && !!cssMonitor && c[1] === cssMonitor[1], true);
    ok(`${seite} startet die Timer-Anzeige`, /turnierTimerAnzeige\(\{/.test(html) && /setInterval\(function \(\) \{ turnierTimerZeigen\(/.test(html), true);
    ok(`${seite} hat einen Platz für den Timer`, /class="turnier-timer[^"]*" id="turnier-timer(-frei)?"/.test(html), true);
  }
}

if (failures) { console.error(`\n${failures} Fehler`); process.exit(1); }
console.log("\nalle Timer-Prüfungen grün");
