// Sprung zu einem Abschnitt nach einem Reiterwechsel (Spec
// einstellungen-entschlacken): Suchtreffer, Wegweiser und Dashboard-Knöpfe
// öffnen einen Reiter und rollen zum Abschnitt. Die Seite rendert erst nach
// dem Wechsel (und lädt teils nach) — deshalb wird kurz nach dem Element
// gesucht, statt einmal zu greifen und zu verfehlen.

const HERVOR_KLASSEN = ["ring-2", "ring-amber-400", "ring-offset-2"];
const SUCHDAUER_MS = 3000;
const HERVOR_MS = 2000;

/** Rollt zum Element mit der id und hebt es etwa zwei Sekunden hervor.
 *  Fehlt der Abschnitt (Funktion aus), nimmt der Sprung `ersatz` — die
 *  Einschalt-Seite —, statt still nichts zu tun.
 *  Gibt eine Abbruch-Funktion zurück (für den Effekt-Aufräumer). */
export function springeZuAbschnitt(id: string, ersatz?: string): () => void {
  let aus = false;
  let suchTimer = 0;
  let hervorTimer = 0;
  const start = Date.now();
  const versuch = () => {
    if (aus) return;
    const el =
      document.getElementById(id) ??
      // Die Einschalt-Seite steht sofort da; erst nach einer kurzen Weile
      // auf sie ausweichen, damit ein nachladender Abschnitt gewinnt.
      (ersatz && Date.now() - start > 400 ? document.getElementById(ersatz) : null);
    if (!el) {
      if (Date.now() - start < SUCHDAUER_MS) suchTimer = window.setTimeout(versuch, 80);
      return;
    }
    el.scrollIntoView({ behavior: "smooth", block: "start" });
    el.classList.add(...HERVOR_KLASSEN);
    hervorTimer = window.setTimeout(() => el.classList.remove(...HERVOR_KLASSEN), HERVOR_MS);
  };
  suchTimer = window.setTimeout(versuch, 0);
  return () => {
    aus = true;
    window.clearTimeout(suchTimer);
    window.clearTimeout(hervorTimer);
    document.getElementById(id)?.classList.remove(...HERVOR_KLASSEN);
    if (ersatz) document.getElementById(ersatz)?.classList.remove(...HERVOR_KLASSEN);
  };
}
