/**
 * Gehört ein Monitor in die Liste des Slave-PCs (ADR 0112)?
 *
 * Der Relay kennt die Halle eines Geräts nicht, nur sein Ziel. Gezeigt wird,
 * was sich über die Cloud meldet und nicht erkennbar zu einer anderen Halle
 * gehört: Ein Gerät ohne Feldbezug (unzugewiesen, Übersicht, Werbung) bleibt
 * sichtbar — sonst ließe sich gerade ein neuer Monitor nicht zuordnen.
 *
 * @param {{ online: boolean, target?: { kind: string, court_id?: number, court_ids?: number[] } | null }} geraet
 * @param {{ court_id: number }[]} felder Felder der eigenen Halle
 */
export function gehoertZurHalle(geraet, felder) {
  if (!geraet.online) return false;
  const t = geraet.target;
  const ids = t?.kind === "court_combo" ? t.court_ids ?? [] : t?.court_id != null ? [t.court_id] : [];
  // Felder noch nicht geladen: lieber zeigen als leer behaupten.
  if (ids.length === 0 || felder.length === 0) return true;
  return ids.some((id) => felder.some((f) => f.court_id === id));
}
