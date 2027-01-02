// Suchindex der Einstellungen (Spec einstellungen-entschlacken, ADR 0111).
//
// Seit die Einstellungen bei den Reitern ihrer Funktion wohnen, findet das
// Suchfeld unter „Einstellungen" jeden Abschnitt reiterübergreifend. Jeder
// Eintrag nennt Reiter (`view`), Sprungziel (`id` = DOM-id des Abschnitts),
// Überschrift und die Beschriftungen seiner Felder. Ein Drift-Test
// (`scripts/test-einstellungs-index.mjs`) hält die Liste mit den Seiten im
// Gleichschritt: jede id steht samt Überschrift in einer Seite, jede
// Abschnittsüberschrift hat einen Eintrag.

/** Reiter mit Einstellungs-Abschnitten, wie die Seitenleiste sie nennt. */
export const REITER_NAME = {
  settings: "Einstellungen",
  spielbetrieb: "Spielbetrieb",
  tablets: "Tablets",
  announce: "Ansagen",
  officials: "Schiedsrichter",
  monitors: "Monitore",
  checkin: "Check-In",
};

/** Alle Abschnitte. `frueher` = Überschrift auf der alten Einstellungsseite,
 *  falls sie anders lautete — auch danach wird gesucht. `unterreiter` =
 *  Unterreiter der Seite, der für den Sprung offen sein muss. */
export const ABSCHNITTE = [
  // ── Einstellungen (das ganze Programm) ──────────────────────────────
  {
    id: "section-rolle",
    view: "settings",
    titel: "Rolle dieses PCs",
    frueher: ["Ansage-Slave-Modus (zweite Halle)"],
    begriffe: ["Ansage-Slave", "zweite Halle", "Master-Kopplungs-Code", "Telefon-Code", "Ansage-PC", "ferne Halle", "Geräte dieser Halle"],
  },
  {
    id: "section-liveticker",
    view: "settings",
    titel: "Liveticker-Ziel",
    frueher: ["1 · Liveticker-Ziel", "3 · Badhub-Zugang"],
    begriffe: ["Verband", "Turnier-GUID", "Turnier-Kennung", "turnier.de", "Testsystem", "Badhub-Zugang", "Passwort"],
  },
  {
    id: "section-logo",
    view: "settings",
    titel: "Turnierlogo (optional)",
    begriffe: ["Logo", "Hintergrundfarbe"],
  },
  {
    id: "section-quelle",
    view: "settings",
    titel: "Turnierquelle",
    begriffe: ["BTP", "badhub-Turnier", "Punktspiel", "Kopplungscode", "Notfall-Sicherung"],
  },
  {
    id: "section-btp",
    view: "settings",
    titel: "BTP-Verbindung",
    frueher: ["2 · BTP-Verbindung"],
    begriffe: ["Host", "Port", "BTP-Passwort", "Verbindung testen", "BTP nur lesen"],
  },
  {
    id: "section-tp-datei",
    view: "settings",
    titel: "TP-Datei (Turnierdatenbank)",
    begriffe: ["Turnierdatei", "automatisch senden", "Takt", "in BTP suchen"],
  },
  {
    id: "section-tablet-verbindung",
    view: "settings",
    titel: "Tablet-Verbindung",
    begriffe: ["LAN", "Cloud", "WLAN", "Firewall"],
  },
  {
    id: "section-diagnose",
    view: "settings",
    titel: "Diagnose",
    begriffe: ["Diagnose-Logs", "Fehlerberichte"],
  },
  // ── Spielbetrieb ────────────────────────────────────────────────────
  {
    id: "section-feldvergabe",
    view: "spielbetrieb",
    titel: "Automatische Feldvergabe",
    begriffe: ["Wartezeit", "Pause nach Spielende", "Aktive Halle", "Tages-Halle"],
  },
  {
    id: "section-disziplinen",
    view: "spielbetrieb",
    titel: "Disziplinen je Halle",
    begriffe: [
      "Halle",
      "Klasse",
      "Regel",
      "ohne Vorbereitungs-Aufruf",
      "feste Halle",
      "Standard-Halle",
      "Ausnahme",
      "Konkurrenz",
    ],
  },
  {
    id: "section-prognose",
    view: "spielbetrieb",
    titel: "Startzeit-Prognose",
    begriffe: ["Spieldauer", "Prognose anzeigen"],
  },
  {
    id: "section-aufruf-timer",
    view: "spielbetrieb",
    titel: "Aufruf-Timer",
    begriffe: ["2. Aufruf", "3. Aufruf", "letzter Aufruf", "Feld färbt sich rot", "überfällig"],
  },
  {
    id: "section-meetingpoint",
    view: "spielbetrieb",
    titel: "Meetingpoint",
    begriffe: ["spielbereit", "einchecken", "automatisch rufen", "Vorbereitungs-Ansage", "Fehlende"],
  },
  // ── Tablets ─────────────────────────────────────────────────────────
  {
    id: "section-tablet-pin",
    view: "tablets",
    unterreiter: "einstellungen",
    titel: "Tablet-Einstellungs-PIN",
    begriffe: ["PIN", "Zahnrad"],
  },
  {
    id: "section-zaehltafel",
    view: "tablets",
    unterreiter: "einstellungen",
    titel: "Zähltafelbediener",
    begriffe: ["Verlierer", "Warteschlange"],
  },
  {
    id: "section-vereine",
    view: "tablets",
    unterreiter: "einstellungen",
    titel: "Vereine anzeigen",
    begriffe: ["Vereinsnamen", "Vereinslogos", "Wappen"],
  },
  {
    id: "section-ballzaehler",
    view: "tablets",
    unterreiter: "einstellungen",
    titel: "Ballzähler",
    begriffe: ["Bälle", "Federbälle"],
  },
  {
    id: "section-behandlungspause",
    view: "tablets",
    unterreiter: "einstellungen",
    titel: "Behandlungspause",
    begriffe: ["Richtzeit", "Verletzung"],
  },
  // ── Ansagen, Schiedsrichter, Monitore, Check-In ─────────────────────
  {
    id: "section-ansagen",
    view: "announce",
    titel: "Ansagen",
    begriffe: ["Sprachansagen", "Ansagen aktivieren", "Gong", "Stimme", "Halle nennen"],
  },
  {
    id: "section-schiedsrichter",
    view: "officials",
    titel: "Schiedsrichter",
    begriffe: ["Aufschlagrichter", "Schiedsrichter-Betrieb", "SR", "AR"],
  },
  {
    id: "section-schiedsrichter-rotation",
    view: "officials",
    ersatz: "section-schiedsrichter",
    titel: "Rotation",
    begriffe: ["automatisch rotieren", "Einteilungsprinzip", "Abwechselnd", "Rollenwechsel", "Getrennte Listen"],
  },
  {
    id: "section-zetteldruck",
    view: "officials",
    titel: "Schiedsrichterzettel",
    begriffe: ["Drucker", "automatisch drucken", "Autodruck", "Druckzeitpunkt"],
  },
  {
    id: "section-court-monitor",
    view: "monitors",
    ersatz: "section-monitore",
    titel: "Court-Monitor",
    begriffe: ["Werbung", "Werbebilder", "Wechsel-Intervall", "Vor dem Namen", "Unter dem Namen", "Stream", "Flagge"],
  },
  {
    id: "section-check-in",
    view: "checkin",
    titel: "Hallen-Check-In",
    begriffe: ["Anwesenheit", "QR-Aushang"],
  },
  {
    id: "section-check-in-ansage",
    view: "checkin",
    ersatz: "section-check-in",
    titel: "Ansage „Es fehlen noch“",
    begriffe: ["fehlende Spieler", "Namen vorlesen"],
  },
];

/** Klein, ohne Umlaute/ß, ohne Satzzeichen — „Überschrift" und „uberschrift"
 *  finden sich gegenseitig. */
export function normalisiere(text) {
  return String(text ?? "")
    .toLowerCase()
    .replace(/ä/g, "a")
    .replace(/ö/g, "o")
    .replace(/ü/g, "u")
    .replace(/ß/g, "ss")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

/** Treffer zu einer Eingabe, beste zuerst: Überschrift (auch die frühere)
 *  vor Feldbeschriftung. Jedes Wort der Eingabe muss vorkommen. */
export function suche(eingabe, abschnitte = ABSCHNITTE) {
  const woerter = normalisiere(eingabe).split(" ").filter((w) => w !== "");
  if (woerter.length === 0) return [];
  const treffer = [];
  abschnitte.forEach((a, reihe) => {
    const kopf = normalisiere([a.titel, ...(a.frueher ?? [])].join(" "));
    const alles = `${kopf} ${normalisiere((a.begriffe ?? []).join(" "))}`;
    if (!woerter.every((w) => alles.includes(w))) return;
    const rang = woerter.every((w) => kopf.includes(w)) ? 0 : 1;
    treffer.push({ abschnitt: a, rang, reihe });
  });
  treffer.sort((x, y) => x.rang - y.rang || x.reihe - y.reihe);
  return treffer.map((t) => t.abschnitt);
}

/** Abschnitte, die von der Einstellungsseite in einen Reiter umgezogen sind —
 *  für die befristeten Wegweiser. */
export function umgezogene(abschnitte = ABSCHNITTE) {
  return abschnitte.filter((a) => a.view !== "settings");
}
