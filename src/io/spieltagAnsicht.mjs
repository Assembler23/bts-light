/** Monitoransichten des Hallenspieltags (bts-light ADR 0110, Spec
 *  `docs/features/hallenspieltag.md`): zwei Begegnungen nebeneinander
 *  (`/info/begegnungen/<n>,<m>`) und alle Begegnungen kompakt
 *  (`/info/spieltag`).
 *
 *  Reine Logik der Seite `assets/spieltag.html`. Gezählt und gemischt wird
 *  NICHT hier, sondern im Kern (`relay_proto::spieltag_anzeige`) — die Seite
 *  zeigt nur, was die Stand-Route liefert.
 *
 *  Kanonische Fassung. `spieltag.html` trägt zwischen den Marken
 *  `>>> spieltagAnsicht` und `<<< spieltagAnsicht` eine wortgleiche Kopie
 *  ohne `export` (die Assets durchlaufen keinen Build). Deshalb bewusst in
 *  ES5 geschrieben. `scripts/test-spieltag-ansicht.mjs` prüft die Gleichheit.
 */

// >>> spieltagAnsicht
/** So viele Spiele zeigt eine Spalte der Doppelansicht höchstens. */
export var MAX_PAAR_ZEILEN = 10;
/** Höchstzahl der Begegnungen eines Hallenspieltags. */
export var MAX_BEGEGNUNGEN = 4;

/** Verkürzter Name für die schmale Spalte: „Vorname Nachname“ wird zu
 *  „V. Nachname“. Ein einzelnes Wort (auch „***“ einer anonymisierten
 *  Person) bleibt, wie es ist. */
export function kurzName(name) {
  var woerter = String(name == null ? "" : name).trim().split(/\s+/);
  if (woerter.length < 2 || !woerter[0]) return woerter.join(" ");
  var erster = woerter[0].charAt(0);
  // Nur ein Buchstabe wird zum Kürzel; „***“ oder Zahlen bleiben stehen.
  if (erster.toLowerCase() === erster.toUpperCase()) return woerter.join(" ");
  return erster + ". " + woerter.slice(1).join(" ");
}

/** Welche Ansicht die Adresse meint: `{ art: "paar", positionen: [n, m] }`
 *  für `/info/begegnungen/<n>,<m>` (eine Nummer allein geht auch),
 *  `{ art: "alle" }` für `/info/spieltag`, sonst `null`. */
export function ansichtAusPfad(pfad) {
  var p = String(pfad || "");
  var m = p.match(/info\/begegnungen\/([1-9](?:,[1-9])?)\/?$/);
  if (m) {
    var liste = m[1].split(",").map(Number).filter(function (n) {
      return n >= 1 && n <= MAX_BEGEGNUNGEN;
    });
    return liste.length ? { art: "paar", positionen: liste } : null;
  }
  if (/info\/spieltag\/?$/.test(p)) return { art: "alle" };
  return null;
}

/** Basis-Pfad vor der Ansicht: LAN "/", Cloud "/bts-relay/{ns}/". */
export function basisAusPfad(pfad) {
  return String(pfad || "").replace(/info\/(begegnungen\/[0-9,]+|spieltag)\/?$/, "");
}

/** Die Anzeigen zu den gewünschten Positionen, in dieser Reihenfolge. Fehlt
 *  eine Begegnung (Spieltag kleiner als gedacht), steht dort `null`. */
export function waehle(begegnungen, positionen) {
  var liste = Array.isArray(begegnungen) ? begegnungen : [];
  return (Array.isArray(positionen) ? positionen : []).map(function (p) {
    for (var i = 0; i < liste.length; i++) {
      if (liste[i] && Number(liste[i].position) === p) return liste[i];
    }
    return null;
  });
}

/** Die Spiele, die gerade auf einem Feld stehen (laufend oder „wird
 *  übermittelt“), nach Feld geordnet — für die kompakte Ansicht. */
export function aufDemFeld(anzeige) {
  var spiele = anzeige && Array.isArray(anzeige.spiele) ? anzeige.spiele : [];
  return spiele.filter(function (z) {
    return z && (z.zustand === "laeuft" || z.zustand === "wird_uebermittelt");
  }).sort(function (a, b) {
    return (Number(a.feld) || 99) - (Number(b.feld) || 99);
  });
}

/** Zeilenhöhe und Schrift einer Spalte der Doppelansicht in Pixeln — wie
 *  `zeilenMass` der Begegnungsansicht, aber für die halbe Breite: Die
 *  Namen sind verkürzt und stehen im Doppel übereinander. Gerechnet wird mit
 *  mindestens sechs Zeilen. */
export function paarMass(hoehe, anzahl) {
  var n = Math.max(6, Math.min(MAX_PAAR_ZEILEN, Math.floor(anzahl) || 0));
  var h = Math.max(0, Number(hoehe) || 0);
  var abstand = h * 0.01;
  var zeile = Math.max(0, (h - abstand * (n - 1)) / n);
  return { zeile: zeile, abstand: abstand, name: zeile * 0.3, satz: zeile * 0.38 };
}
// <<< spieltagAnsicht
