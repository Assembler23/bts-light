// Timer des Turniers („Spiel nach Zeit“, badhub-Turniere mit Kern ab 0.24.0)
// auf allen Anzeigen: Feldmonitor, Zähltafel, Court-Übersicht und Kombi.
// Der Stand (`turnierTimer`) trägt entweder das Ende (läuft, Uhr des
// Servers) oder die eingefrorene Restzeit (angehalten); herunter zählt die
// Seite selbst gegen die Server-Uhr. Dieselbe Regel wie auf der Timer-Seite
// von badhub: Rest nie negativ, 0 = Abpfiff; letzte Minute „knapp“.
//
// Dazu der Signalton: kurz bei einer Minute Rest, lang beim Abpfiff — nur
// beim Übergang (nie beim Laden der Seite) und nur, wenn er an diesem Gerät
// eingeschaltet ist (`?timerton=1`, im Gerät gemerkt; `?timerton=0` schaltet
// ab). Standard: aus. Der Browser gibt Ton erst nach einer Geste oder mit der
// Autoplay-Freigabe der Pi-Einrichtung frei.
//
// Inline-Kopie (ohne `export`, ab der ersten Leerzeile) zwischen den Markern
// `<turnierTimer.mjs>` in `assets/monitor.html`, `tafel.html`,
// `overview.html` und `combo.html`; `scripts/test-turnier-timer.mjs` hält
// alle vier wortgleich. Bewusst ES5-Stil (var/function) wie die Seiten.

/** Wo sich das Gerät den Signalton merkt (localStorage). */
export var TURNIER_TIMER_TON_KEY = "bts-turnier-timer-ton";

/** Lage des Timers zum Zeitpunkt `nowMs` (Server-Uhr) — `null` ohne
 *  (brauchbaren) Timer. `zustand`: laeuft | knapp | pause | ende. */
export function turnierTimerLage(t, nowMs) {
  if (!t || typeof t !== "object") return null;
  var rest;
  if (t.paused) {
    if (typeof t.restS !== "number") return null;
    rest = Math.max(0, Math.floor(t.restS));
  } else {
    if (typeof t.endsAtMs !== "number") return null;
    rest = Math.max(0, Math.ceil((t.endsAtMs - nowMs) / 1000));
  }
  var zustand = rest === 0 ? "ende" : (t.paused ? "pause" : (rest <= 60 ? "knapp" : "laeuft"));
  var h = Math.floor(rest / 3600), m = Math.floor(rest / 60) % 60, sek = rest % 60;
  var zz = function (n) { return (n < 10 ? "0" : "") + n; };
  return {
    zustand: zustand,
    rest: rest,
    text: h > 0 ? h + ":" + zz(m) + ":" + zz(sek) : m + ":" + zz(sek),
    status: zustand === "ende" ? "Abpfiff" : (zustand === "pause" ? "Angehalten" : ""),
    titel: typeof t.title === "string" ? t.title : ""
  };
}

/** Kennung einer Lage: gezeichnet wird nur, wenn sie sich ändert. */
export function turnierTimerKennung(lage) {
  return lage ? [lage.zustand, lage.text, lage.titel].join("|") : "";
}

/** Welcher Ton beim Übergang von `vorher` zu `lage` fällig ist: `abpfiff`,
 *  `vorwarnung` (eine Minute Rest) oder `null`. Ohne vorige Lage (Seite eben
 *  geladen) nie — ein Neuladen in der letzten Minute soll nicht tuten. */
export function turnierTimerSignal(vorher, lage) {
  if (!vorher || !lage) return null;
  var lief = vorher.zustand === "laeuft" || vorher.zustand === "knapp";
  if (lage.zustand === "ende" && lief) return "abpfiff";
  if (lage.zustand === "knapp" && vorher.zustand === "laeuft") return "vorwarnung";
  return null;
}

/** Signalton an diesem Gerät? `?timerton=1|0` schaltet und wird gemerkt
 *  (überlebt so jede Umleitung auf eine andere Anzeige); sonst gilt der
 *  gemerkte Wert, ohne ihn: aus. `speicher` = localStorage oder Attrappe. */
export function turnierTimerTonWahl(search, speicher) {
  var wert = null;
  try { wert = new URLSearchParams(search || "").get("timerton"); } catch (e) { wert = null; }
  if (wert === "1" || wert === "0") {
    try { if (speicher) speicher.setItem(TURNIER_TIMER_TON_KEY, wert); } catch (e) {}
    return wert === "1";
  }
  try { return !!speicher && speicher.getItem(TURNIER_TIMER_TON_KEY) === "1"; } catch (e) { return false; }
}

/** Töne je Signal: [Frequenz Hz, Beginn s, Dauer s]. Vorwarnung zwei kurze,
 *  Abpfiff drei lange (wie eine Pfeife). */
export var TURNIER_TIMER_TOENE = {
  vorwarnung: [[880, 0, 0.18], [880, 0.3, 0.18]],
  abpfiff: [[1046, 0, 0.5], [1046, 0.7, 0.5], [1046, 1.4, 1.1]]
};

/** Zustände als CSS-Klassen am Chip. */
export var TURNIER_TIMER_ZUSTAENDE = ["laeuft", "knapp", "pause", "ende"];

/** Zeichnet die Lage in ein Element (Chip). Nur `textContent` — der Titel
 *  kommt von der Turnierleitung. Die übrigen Klassen des Elements (etwa die
 *  Einblendung `turnier-timer-frei`) bleiben stehen. */
export function turnierTimerZeichnen(el, lage, dokument) {
  if (!el) return;
  el.textContent = "";
  TURNIER_TIMER_ZUSTAENDE.forEach(function (z) { el.classList.remove(z); });
  if (!lage) return;
  el.classList.add(lage.zustand);
  function teil(klasse, text) {
    if (!text) return;
    var sp = dokument.createElement("span");
    if (klasse) sp.className = klasse;
    sp.textContent = text;
    el.appendChild(sp);
  }
  teil("tt-titel", lage.titel);
  teil("", lage.text);
  teil("tt-status", lage.status);
}

/**
 * Die Timer-Anzeige einer Seite. `opt`: `{ elemente: function () → [el…],
 * jetzt: function () → Server-ms, welt: window, dokument: document }`.
 * Liefert eine Funktion, die die Seite mit dem jeweils letzten
 * `turnierTimer` aufruft (eigener Takt, auch ohne Spiel auf dem Feld). Sie
 * zeichnet bei geänderter Lage und spielt beim Übergang den Ton, falls er
 * an diesem Gerät eingeschaltet ist.
 */
export function turnierTimerAnzeige(opt) {
  var welt = opt.welt || {};
  var speicher = null;
  try { speicher = welt.localStorage || null; } catch (e) { speicher = null; }
  var tonAn = turnierTimerTonWahl(welt.location && welt.location.search, speicher);
  var ctx = null;
  function kontext() {
    if (ctx) return ctx;
    var AC = welt.AudioContext || welt.webkitAudioContext;
    if (!AC) return null;
    try { ctx = new AC(); } catch (e) { ctx = null; }
    return ctx;
  }
  function freischalten() {
    var c = kontext();
    if (c && c.state === "suspended" && c.resume) { try { c.resume(); } catch (e) {} }
  }
  function spielen(art) {
    var c = kontext();
    var toene = TURNIER_TIMER_TOENE[art];
    if (!c || !toene) return;
    if (c.state === "suspended" && c.resume) { try { c.resume(); } catch (e) {} }
    var t0 = c.currentTime + 0.05;
    toene.forEach(function (ton) {
      var osz = c.createOscillator(), g = c.createGain();
      osz.type = "square";
      osz.frequency.value = ton[0];
      var a = t0 + ton[1], b = a + ton[2];
      g.gain.setValueAtTime(0, a);
      g.gain.linearRampToValueAtTime(0.25, a + 0.02);
      g.gain.setValueAtTime(0.25, b - 0.04);
      g.gain.linearRampToValueAtTime(0, b);
      osz.connect(g);
      g.connect(c.destination);
      osz.start(a);
      osz.stop(b + 0.02);
    });
  }
  if (tonAn && opt.dokument && opt.dokument.addEventListener) {
    // Kein Knopf am TV — aber jede zufällige Geste gibt den Ton frei.
    ["pointerdown", "keydown"].forEach(function (art) {
      opt.dokument.addEventListener(art, freischalten, { passive: true });
    });
    freischalten();
  }
  var gezeigt = "", vorher = null;
  function anzeigen(timer) {
    var lage = turnierTimerLage(timer, opt.jetzt());
    var signal = turnierTimerSignal(vorher, lage);
    vorher = lage;
    if (signal && tonAn) spielen(signal);
    var kennung = turnierTimerKennung(lage);
    if (kennung === gezeigt) return lage;
    gezeigt = kennung;
    (opt.elemente() || []).forEach(function (el) { turnierTimerZeichnen(el, lage, opt.dokument); });
    return lage;
  }
  anzeigen.tonAn = function () { return tonAn; };
  return anzeigen;
}
