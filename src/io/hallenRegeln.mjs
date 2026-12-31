// Auswahlliste der Hallen-Regeln („Disziplinen je Halle").
//
// Spiegelt die Vorrangfolge im Kern (`config::allowed_hall_for`):
// Stufe einer Konkurrenz → Stufe (alte Regel ohne Konkurrenz) → Konkurrenz →
// Disziplin → Standard-Halle. Rein, damit `scripts/test-hallen-regeln.mjs`
// es ohne Browser prüfen kann.

/** `discipline`-Wert der Standard-Halle (Rust `config::STANDARD_HALLE`). */
export const STANDARD = "*";

/** `draw_name` einer Regel für die ganze Konkurrenz (Rust
 *  `config::GANZE_KONKURRENZ`) — ältere Versionen übergehen sie so. */
export const GANZE = "*";

const KURZ = {
  mens_singles: "HE",
  womens_singles: "DE",
  mens_doubles: "HD",
  womens_doubles: "DD",
  mixed: "MX",
};
const LANG = {
  mens_singles: "Herreneinzel",
  womens_singles: "Dameneinzel",
  mens_doubles: "Herrendoppel",
  womens_doubles: "Damendoppel",
  mixed: "Mixed",
};

export const disziplinKurz = (d) => KURZ[d] ?? d ?? "?";
const disziplinLang = (d) => (LANG[d] ? `${LANG[d]} (${KURZ[d]})` : d || "Ohne Disziplin");

/** Wert einer Option aus einer Regel — eindeutig, auch bei Doppelpunkten im Namen. */
export function regelWert(r) {
  return JSON.stringify([r.discipline ?? "", r.event_name ?? "", r.draw_name ?? ""]);
}

/** Regel-Felder aus einem Options-Wert (Halle bleibt beim Aufrufer). */
export function regelAusWert(wert) {
  const [discipline, event_name, draw_name] = JSON.parse(wert);
  return { discipline, event_name, draw_name };
}

/** Lesbarer Name einer Regel, auch wenn sie in der Liste fehlt (altes Turnier). */
export function regelName(r) {
  const d = disziplinKurz(r.discipline);
  if (r.event_name && (!r.draw_name || r.draw_name === GANZE)) {
    return `${r.event_name} – ganze Konkurrenz`;
  }
  if (r.event_name) return `${r.event_name} · ${r.draw_name}`;
  if (r.draw_name) return `${r.draw_name} (${d}, alle Konkurrenzen)`;
  return `Alle ${d} – ganze Disziplin`;
}

/**
 * Gruppen für `<optgroup>`: je Disziplin „ganze Disziplin", je Konkurrenz
 * „ganze Konkurrenz" und — nur wenn die Konkurrenz mehr als eine Stufe hat —
 * jede Stufe einzeln. Draws ohne bekannte Konkurrenz erscheinen als Stufe
 * der Disziplin (wie bisher).
 * @param {{discipline:string, event_name?:string, draw_name:string}[]} draws
 */
export function regelGruppen(draws) {
  const disziplinen = [...new Set(draws.map((d) => d.discipline))];
  return disziplinen.map((disc) => {
    const eigene = draws.filter((d) => d.discipline === disc);
    const optionen = [
      {
        wert: regelWert({ discipline: disc }),
        label: `Alle ${disziplinKurz(disc)} – ganze Disziplin`,
        ebene: 0,
      },
    ];
    const events = [...new Set(eigene.map((d) => d.event_name ?? "").filter(Boolean))].sort();
    for (const ev of events) {
      optionen.push({
        wert: regelWert({ discipline: disc, event_name: ev, draw_name: GANZE }),
        label: `${ev} – ganze Konkurrenz`,
        ebene: 1,
      });
      const stufen = [
        ...new Set(eigene.filter((d) => d.event_name === ev).map((d) => d.draw_name).filter(Boolean)),
      ].sort();
      if (stufen.length > 1) {
        for (const st of stufen) {
          optionen.push({
            wert: regelWert({ discipline: disc, event_name: ev, draw_name: st }),
            label: `${ev} · ${st}`,
            ebene: 2,
          });
        }
      }
    }
    const ohneEvent = [
      ...new Set(eigene.filter((d) => !d.event_name && d.draw_name).map((d) => d.draw_name)),
    ].sort();
    for (const st of ohneEvent) {
      optionen.push({
        wert: regelWert({ discipline: disc, draw_name: st }),
        label: st,
        ebene: 1,
      });
    }
    return { disziplin: disc, titel: disziplinLang(disc), optionen };
  });
}

/** Werte, die schon eine ANDERE Zeile als `i` belegt. */
export function belegteWerte(regeln, i) {
  return new Set(regeln.filter((_, j) => j !== i).map(regelWert));
}

/** Erste noch freie Option für eine neue Zeile (oder `null`). */
export function ersteFreie(gruppen, regeln) {
  const belegt = new Set(regeln.map(regelWert));
  for (const g of gruppen) {
    for (const o of g.optionen) if (!belegt.has(o.wert)) return o.wert;
  }
  return null;
}

/** Trennt die Standard-Halle von den Ausnahmen. */
export function aufteilen(alle) {
  const std = alle.find((r) => r.discipline === STANDARD);
  return {
    standard: std?.hall ?? "",
    ausnahmen: alle.filter((r) => r.discipline !== STANDARD),
  };
}

/** Fügt Standard-Halle und Ausnahmen für das Speichern zusammen. */
export function zusammenfuegen(standard, ausnahmen) {
  const s = (standard ?? "").trim();
  return [...(s ? [{ discipline: STANDARD, event_name: "", draw_name: "", hall: s }] : []), ...ausnahmen];
}

/** Halle einer Regel ohne Wirkung, weil sie der Standard-Halle gleicht? */
export function gleichStandard(regel, standard) {
  return (
    !!standard &&
    !!regel.hall &&
    regel.hall.trim().toLowerCase() === standard.trim().toLowerCase() &&
    !regel.event_name &&
    !regel.draw_name
  );
}
