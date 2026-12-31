// Abschnitte des Reiters „Spielbetrieb“ (Spec einstellungen-entschlacken):
// Feldvergabe, Disziplinen je Halle, Startzeit-Prognose, Aufruf-Timer,
// Meetingpoint. Früher auf der Einstellungsseite (`SetupWizard.tsx`).
import { Info, LayoutGrid, MapPin, Timer, X } from "lucide-react";
import type {
  AppConfig,
  AutoCallMode,
  DisciplineHallRule,
  DrawInfo,
} from "../../types";
import { minutenAusFeld, zahlAusFeld } from "../../io/einstellungTeile.mjs";
import {
  aufteilen,
  belegteWerte,
  ersteFreie,
  gleichStandard,
  regelAusWert,
  regelGruppen,
  regelName,
  regelWert,
  zusammenfuegen,
} from "../../io/hallenRegeln.mjs";
import {
  Abschnitt,
  Field,
  Haken,
  SectionHeader,
  SpeicherMeldung,
  SpeichernZeile,
  WirkHinweis,
} from "./bausteine";
import { useFormular, useTeilSpeichern } from "./teilSpeichern";

interface Props {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
}

/** Vorgaben des Meetingpoint-Zusatzes (wie `config.rs` `MP_ANSAGE_*`). */
const MP_ANSAGE_DE = "Bitte zum Meetingpoint gehen.";
const MP_ANSAGE_EN = "Please proceed to the meeting point.";

// ── Automatische Feldvergabe ───────────────────────────────────────────
export function FeldvergabeAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const aa = config.auto_assign;
  const f = useFormular(config, (c) => ({
    wait: String(c.auto_assign?.wait_minutes ?? 1),
    pause: String(c.auto_assign?.pause_minutes ?? 0),
    halle: c.auto_assign?.active_hall ?? "",
  }));
  const an = aa?.enabled ?? false;

  async function werteSpeichern() {
    const neu = await speichern([
      {
        abschnitt: "feldvergabe",
        wait_minutes: minutenAusFeld(f.werte.wait, 1),
        pause_minutes: minutenAusFeld(f.werte.pause, 0),
        active_hall: f.werte.halle.trim(),
      },
    ]);
    if (neu) f.uebernehmen(neu);
  }

  return (
    <Abschnitt id="section-feldvergabe">
      <SectionHeader icon={LayoutGrid}>Automatische Feldvergabe</SectionHeader>
      <p className="text-xs text-slate-500">
        Belegt freie Felder automatisch mit dem nächsten spielbereiten Spiel – in
        der Reihenfolge der BTP-Ansetzung (Zeitplan von oben nach unten), und
        überspringt Spiele, deren Spieler gerade spielen oder noch Pause haben.
        Schreibt die Zuweisung nach BTP (wie das Ziehen in der Spielübersicht).
        Gesperrte Felder bleiben frei.
      </p>
      <Haken
        checked={an}
        disabled={lage.art === "laeuft"}
        onChange={(v) =>
          void speichern([{ abschnitt: "schalter", funktion: "feldvergabe", an: v }])
        }
      >
        Automatische Feldvergabe aktivieren
      </Haken>
      {an && (
        <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4">
          <Field
            label="Wartezeit, bis ein freies Feld belegt wird (Minuten)"
            value={f.werte.wait}
            onChange={(v) => f.setze({ wait: v })}
            type="number"
          />
          <p className="text-xs text-slate-500">
            Verhindert, dass ein Feld sofort in der kurzen Lücke zwischen zwei
            Spielen belegt wird. 0 = sofort.{" "}
            {config.locked_courts.length > 0 && (
              <>Aktuell gesperrte Felder werden nicht automatisch belegt.</>
            )}
          </p>
          <Field
            label="Pause nach Spielende je Spieler (Minuten)"
            value={f.werte.pause}
            onChange={(v) => f.setze({ pause: v })}
            type="number"
          />
          <p className="text-xs text-slate-500">
            Ein Spieler wird erst nach dieser Pause wieder automatisch
            aufgerufen. <strong>0 = Wert aus BTP übernehmen</strong> (BTP-
            Einstellung „Pause", Setting 1303). Unabhängig davon wird niemand
            aufgerufen, der gerade auf einem anderen Feld spielt.
          </p>
          <Field
            label="Aktive Halle (Tages-Halle, leer = alle)"
            value={f.werte.halle}
            onChange={(v) => f.setze({ halle: v })}
            placeholder="z. B. Halle A"
          />
          <p className="text-xs text-slate-500">
            Nur für <strong>Mehr-Hallen-Turniere</strong>, bei denen an einem Tag
            nur in <strong>einer</strong> Halle gespielt wird (z. B. eine Datei
            für zwei Tage). Trägst du hier den Hallennamen ein (wie in BTP),
            verteilt die Auto-Vergabe nur auf diese Halle —{" "}
            <strong>ohne</strong> dass du Spiele erst „in Vorbereitung" rufen
            musst. Leer lassen bei Ein-Hallen-Turnieren.
          </p>
          <p className="flex items-start gap-1.5 text-xs text-amber-700">
            <Info size={14} className="mt-0.5 shrink-0" />
            Mehr-Hallen OHNE gesetzte aktive Halle: es werden nur Spiele
            verteilt, die du für die jeweilige Halle „in Vorbereitung" gerufen
            hast.
          </p>
          <SpeichernZeile
            dirty={f.dirty}
            lage={lage}
            onSpeichern={() => void werteSpeichern()}
            onVerwerfen={f.verwerfen}
          />
        </div>
      )}
      {!an && <SpeicherMeldung lage={lage} />}
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}

// ── Disziplinen je Halle ───────────────────────────────────────────────
export function DisziplinenAbschnitt({
  config,
  onConfigSaved,
  halls,
  draws,
}: Props & { halls: string[]; draws: DrawInfo[] }) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const f = useFormular(config, (c) => {
    const { standard, ausnahmen } = aufteilen(c.discipline_hall_rules ?? []);
    return {
      standard: standard as string,
      regeln: ausnahmen as DisciplineHallRule[],
      ersetztAufruf: c.auto_assign?.rule_hall_replaces_call ?? false,
    };
  });
  const regeln = f.werte.regeln;
  const standard = f.werte.standard;
  const setRegeln = (r: DisciplineHallRule[]) => f.setze({ regeln: r });

  // Nur sichtbar bei ≥ 2 Hallen oder wenn schon Regeln bestehen. Die
  // Überschrift steht aber immer da, damit die Suche ein Ziel hat.
  const sichtbar = halls.length >= 2 || regeln.length > 0 || !!standard;

  const gruppen = regelGruppen(draws);
  const bekannt = new Set(gruppen.flatMap((g) => g.optionen.map((o) => o.wert)));
  const hallOptionsFor = (cur: string) =>
    cur && !halls.includes(cur) ? [...halls, cur] : halls;
  const neueZeile = ersteFreie(gruppen, regeln);

  async function werteSpeichern() {
    const neu = await speichern([
      {
        abschnitt: "disziplinen_halle",
        regeln: zusammenfuegen(standard, regeln),
        ersetzt_aufruf: f.werte.ersetztAufruf,
      },
    ]);
    if (neu) f.uebernehmen(neu);
  }

  return (
    <Abschnitt id="section-disziplinen">
      <SectionHeader icon={LayoutGrid}>Disziplinen je Halle</SectionHeader>
      {!sichtbar ? (
        <p className="text-xs text-slate-500">
          Nur bei Turnieren mit mehreren Hallen: Sobald das Turnier zwei oder
          mehr Hallen hat, legst du hier fest, welche Disziplinen in welcher
          Halle gespielt werden.
        </p>
      ) : (
        <>
          <p className="text-xs text-slate-500">
            Lege fest, in welcher Halle gespielt wird. Spiele dürfen dann nur in
            ihre Halle vergeben werden — manuell wie automatisch. Am
            einfachsten: eine <strong>Standard-Halle</strong> für alles und
            darunter nur die <strong>Ausnahmen</strong>. Es gilt immer die
            genaueste Angabe: Stufe vor Konkurrenz vor Disziplin vor
            Standard-Halle.
          </p>
          <div className="mt-1 flex flex-col gap-2 rounded-xl border border-slate-200 bg-slate-50 p-4">
            <label className="flex flex-wrap items-center gap-2 text-sm">
              <span className="font-medium text-slate-700">Standard-Halle</span>
              <select
                value={standard}
                onChange={(e) => f.setze({ standard: e.currentTarget.value })}
                className="rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
              >
                <option value="">Keine – Spiele ohne Regel überall erlaubt</option>
                {hallOptionsFor(standard).map((h) => (
                  <option key={h} value={h}>
                    {h}
                  </option>
                ))}
              </select>
            </label>
            <p className="text-xs text-slate-500">
              Gilt für jedes Spiel, für das unten keine Ausnahme steht. Jedes
              Spiel ist dann fest an seine Halle gebunden: Die automatische
              Hallen-Vorverteilung und Zuweisungen in eine andere Halle greifen
              nicht mehr.
            </p>
            {standard && halls.length > 0 && !halls.includes(standard) && (
              <p className="text-xs text-amber-700">
                „{standard}“ kennt BTP nicht als Halle — so wird kein Spiel
                vergeben. Bitte eine Halle aus der Liste wählen.
              </p>
            )}

            <p className="mt-2 text-sm font-medium text-slate-700">
              {standard ? "Ausnahmen" : "Regeln"}
            </p>
            {regeln.length === 0 && (
              <p className="text-xs text-slate-400">
                {standard
                  ? `Keine Ausnahme – alle Spiele in ${standard}.`
                  : "Noch keine Regel."}
              </p>
            )}
            {regeln.map((rule, i) => {
              const wert = regelWert(rule);
              const belegt = belegteWerte(regeln, i);
              const doppelt = belegt.has(wert);
              const ueberfluessig = gleichStandard(rule, standard);
              return (
                <div key={i} className="flex flex-col gap-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <select
                      value={wert}
                      onChange={(e) => {
                        const neu = regelAusWert(e.currentTarget.value);
                        setRegeln(regeln.map((r, j) => (j === i ? { ...r, ...neu } : r)));
                      }}
                      className="min-w-0 flex-1 rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
                    >
                      {!bekannt.has(wert) && (
                        <option value={wert}>{regelName(rule)}</option>
                      )}
                      {gruppen.map((g) => (
                        <optgroup key={g.disziplin} label={g.titel}>
                          {g.optionen.map((o) => (
                            <option
                              key={o.wert}
                              value={o.wert}
                              disabled={belegt.has(o.wert)}
                            >
                              {"\u2003".repeat(o.ebene)}
                              {o.label}
                              {belegt.has(o.wert) ? " (schon vergeben)" : ""}
                            </option>
                          ))}
                        </optgroup>
                      ))}
                    </select>
                    <span className="text-slate-400">→</span>
                    <select
                      value={rule.hall}
                      onChange={(e) => {
                        const v = e.currentTarget.value;
                        setRegeln(regeln.map((r, j) => (j === i ? { ...r, hall: v } : r)));
                      }}
                      className="rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm"
                    >
                      <option value="">Halle wählen …</option>
                      {hallOptionsFor(rule.hall).map((h) => (
                        <option key={h} value={h}>
                          {h}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      onClick={() => setRegeln(regeln.filter((_, j) => j !== i))}
                      title="Regel entfernen"
                      className="rounded-lg border border-slate-300 px-2 py-1.5 text-sm text-slate-500 hover:bg-slate-100"
                    >
                      ✕
                    </button>
                  </div>
                  {doppelt && (
                    <p className="text-xs text-amber-700">
                      Diese Auswahl steht schon in einer anderen Zeile — nur die
                      erste zählt.
                    </p>
                  )}
                  {rule.hall && halls.length > 0 && !halls.includes(rule.hall) && (
                    <p className="text-xs text-amber-700">
                      „{rule.hall}“ kennt BTP nicht als Halle — diese Spiele
                      werden so nicht vergeben.
                    </p>
                  )}
                  {ueberfluessig && (
                    <p className="text-xs text-slate-500">
                      Gleich der Standard-Halle — diese Zeile ändert nichts.
                    </p>
                  )}
                </div>
              );
            })}
            <button
              type="button"
              disabled={!neueZeile}
              title={
                neueZeile
                  ? undefined
                  : gruppen.length === 0
                    ? "Erst mit BTP verbinden – dann stehen die Konkurrenzen zur Wahl."
                    : "Für jede Auswahl steht schon eine Zeile."
              }
              onClick={() =>
                neueZeile &&
                setRegeln([...regeln, { ...regelAusWert(neueZeile), hall: "" }])
              }
              className="mt-1 inline-flex w-fit items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-600 hover:bg-slate-100 disabled:opacity-50"
            >
              {standard ? "+ Ausnahme hinzufügen" : "+ Regel hinzufügen"}
            </button>
            <div className="mt-2 flex flex-col gap-1">
              <Haken
                checked={f.werte.ersetztAufruf}
                onChange={(an) => f.setze({ ersetztAufruf: an })}
              >
                Spiele mit fester Halle ohne Vorbereitungs-Aufruf vergeben
              </Haken>
              <p className="pl-6 text-xs text-slate-500">
                Für Turniere, in denen jede Disziplin fest in einer Halle
                spielt: Die automatische Feldvergabe belegt dann ein Spiel mit
                Regel (oder Standard-Halle) direkt in seiner Halle. Ohne Häkchen
                muss jedes Spiel vorher „in Vorbereitung“ für seine Halle
                gerufen werden. Wirkt nur, wenn keine aktive Halle gesetzt ist.
              </p>
            </div>
            <SpeichernZeile
              dirty={f.dirty}
              lage={lage}
              onSpeichern={() => void werteSpeichern()}
              onVerwerfen={f.verwerfen}
            />
          </div>
          <p className="text-[11px] text-slate-400">
            Unvollständige Zeilen (ohne Halle) werden beim Speichern weggelassen.
          </p>
        </>
      )}
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}

// ── Startzeit-Prognose ─────────────────────────────────────────────────
export function PrognoseAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const an = config.prediction?.enabled ?? true;
  const f = useFormular(config, (c) => ({
    dauer: String(c.prediction?.default_duration_mins ?? 25),
  }));

  async function werteSpeichern() {
    const neu = await speichern([
      { abschnitt: "prognose", default_duration_mins: minutenAusFeld(f.werte.dauer, 25) },
    ]);
    if (neu) f.uebernehmen(neu);
  }

  return (
    <Abschnitt id="section-prognose">
      <SectionHeader icon={Timer}>Startzeit-Prognose</SectionHeader>
      <p className="text-xs text-slate-500">
        Die Turnierleitungs-Oberfläche zeigt an jedem wartenden Spiel, wann es
        voraussichtlich aufgerufen wird — berechnet aus den gemessenen
        Spielzeiten dieses Turniers (je Klasse und Disziplin), den freien
        Feldern und der Spielreihenfolge.
      </p>
      <Haken
        checked={an}
        disabled={lage.art === "laeuft"}
        onChange={(v) =>
          void speichern([{ abschnitt: "schalter", funktion: "prognose", an: v }])
        }
      >
        Prognose anzeigen
      </Haken>
      {an && (
        <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4">
          <Field
            label="Angenommene Spieldauer ohne Messwerte (Minuten)"
            value={f.werte.dauer}
            onChange={(v) => f.setze({ dauer: v })}
            type="number"
          />
          <p className="text-xs text-slate-500">
            Gilt nur, solange eine Klasse noch keine drei gemessenen Spiele hat
            — solche Prognosen zeigt die Spielliste als „~hh:mm". Danach rechnet
            bts-light automatisch mit den echten Zeiten.
          </p>
          <SpeichernZeile
            dirty={f.dirty}
            lage={lage}
            onSpeichern={() => void werteSpeichern()}
            onVerwerfen={f.verwerfen}
          />
        </div>
      )}
      {!an && <SpeicherMeldung lage={lage} />}
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}

// ── Aufruf-Timer ───────────────────────────────────────────────────────
export function AufrufTimerAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const an = config.call_timer?.enabled ?? false;
  const f = useFormular(config, (c) => ({
    zweiter: String(c.call_timer?.second_call_minutes ?? 2),
    dritter: String(c.call_timer?.third_call_minutes ?? 4),
    rot: String(c.call_timer?.not_started_minutes ?? 5),
  }));

  async function werteSpeichern() {
    const neu = await speichern([
      {
        abschnitt: "aufruf_timer",
        second_call_minutes: minutenAusFeld(f.werte.zweiter, 2),
        third_call_minutes: minutenAusFeld(f.werte.dritter, 4),
        not_started_minutes: minutenAusFeld(f.werte.rot, 5),
      },
    ]);
    if (neu) f.uebernehmen(neu);
  }

  return (
    <Abschnitt id="section-aufruf-timer">
      <SectionHeader icon={Timer}>Aufruf-Timer</SectionHeader>
      <p className="text-xs text-slate-500">
        Der Aufruf aufs Feld ist der <strong>1. Aufruf</strong>. bts-light zeigt
        dann je belegtem Feld eine hochzählende Uhr und meldet ab den
        eingestellten Minuten den <strong>2.</strong> und{" "}
        <strong>3./letzten</strong> Aufruf als fällig. Wirkt auch ohne Ansagen —
        in der Spielübersicht und in der Turnierleitungs-Oberfläche.
      </p>
      <Haken
        checked={an}
        disabled={lage.art === "laeuft"}
        onChange={(v) =>
          void speichern([{ abschnitt: "schalter", funktion: "aufruf_timer", an: v }])
        }
      >
        Aufruf-Timer aktivieren
      </Haken>
      <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4">
        {an && (
          <>
            <Field
              label="2. Aufruf nach (Minuten)"
              value={f.werte.zweiter}
              onChange={(v) => f.setze({ zweiter: v })}
              type="number"
            />
            <Field
              label="3./letzter Aufruf nach (Minuten)"
              value={f.werte.dritter}
              onChange={(v) => f.setze({ dritter: v })}
              type="number"
            />
            <p className="text-xs text-slate-500">
              Minuten ab dem 1. Aufruf. Beispiel: 2 und 4 → der 2. Aufruf wird
              nach 2 Minuten fällig, der letzte nach 4.
            </p>
            {Number(f.werte.dritter) <= Number(f.werte.zweiter) && (
              <p className="flex items-start gap-1.5 text-xs text-amber-700">
                <X size={14} className="mt-0.5 shrink-0" />
                Der 3. Aufruf sollte nach dem 2. liegen — beim Speichern wird er
                sonst automatisch angehoben.
              </p>
            )}
          </>
        )}
        {/* Bewusst unabhängig vom Schalter: Die Einfärbung ist eine Anzeige,
            kein Aufruf-Automatismus — sie hilft auch ohne Aufruf-Timer. */}
        <Field
          label="Feld färbt sich rot, wenn nach (Minuten) noch kein Punkt gefallen ist"
          value={f.werte.rot}
          onChange={(v) => f.setze({ rot: v })}
          type="number"
        />
        <p className="text-xs text-slate-500">
          Gilt für die <strong>Turnierleitungs-Oberfläche</strong>: Dort ist
          jedes Feld nach seinem Zustand eingefärbt — aufgerufen, überfällig, im
          Spiel, beendet. „Überfällig" heißt: aufgerufen, aber nach dieser Zeit
          ist noch kein einziger Punkt gefallen.
        </p>
        <SpeichernZeile
          dirty={f.dirty}
          lage={lage}
          onSpeichern={() => void werteSpeichern()}
          onVerwerfen={f.verwerfen}
        />
      </div>
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}

// ── Meetingpoint ───────────────────────────────────────────────────────
/** Formularwerte des Meetingpoints (Zahlen als Text). */
function mpAus(c: AppConfig) {
  const m = c.meetingpoint;
  return {
    requireUmpire: m?.require_umpire ?? false,
    strict: m?.strict_auto_assign ?? false,
    mode: (m?.auto_call?.mode ?? "aus") as AutoCallMode,
    fixed: String(m?.auto_call?.fixed_per_hall ?? 2),
    horizon: String(m?.auto_call?.horizon_minutes ?? 10),
    buffer: String(m?.auto_call?.buffer ?? 1),
    cap: String(m?.auto_call?.cap_per_hall ?? 4),
    nurAngesetzt: m?.auto_call?.only_scheduled ?? false,
    warn: m?.missing_warn_enabled ?? false,
    warnMin: String(m?.missing_warn_minutes ?? 5),
    announce: m?.missing_announce_enabled ?? false,
    announceMin: String(m?.missing_announce_minutes ?? 5),
    fieldCheck: m?.field_check_enabled ?? false,
    textDe: m?.announce_text_de ?? MP_ANSAGE_DE,
    textEn: m?.announce_text_en ?? MP_ANSAGE_EN,
  };
}

/** Der Meetingpoint speichert mit Neustart der Übertragung: Tablet und
 *  TL-Web lesen ihn sofort, die Feldvergabe erst nach dem Neustart — ohne
 *  Neustart liefen beide auseinander (ADR 0111). Deshalb sind hier auch die
 *  Häkchen Formularwerte mit Knopf, nicht sofort gespeichert. */
export function MeetingpointAbschnitt({
  config,
  onConfigSaved,
  onSprung,
}: Props & { onSprung: (view: "officials" | "announce", abschnitt: string) => void }) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const an = config.meetingpoint?.enabled ?? false;
  const f = useFormular(config, mpAus);
  const w = f.werte;
  const srAn = config.officials?.enabled ?? false;
  const ansagenAn = config.announce.enabled;

  const zahl = (v: string, ersatz: number) => zahlAusFeld(v, ersatz);

  async function werteSpeichern() {
    const neu = await speichern(
      [
        {
          abschnitt: "meetingpoint",
          require_umpire: w.requireUmpire,
          strict_auto_assign: w.strict,
          auto_call: {
            mode: w.mode,
            fixed_per_hall: zahl(w.fixed, 2),
            horizon_minutes: zahl(w.horizon, 10),
            buffer: zahl(w.buffer, 1),
            cap_per_hall: zahl(w.cap, 4),
            only_scheduled: w.nurAngesetzt,
          },
          missing_warn_enabled: w.warn,
          missing_warn_minutes: zahl(w.warnMin, 5),
          missing_announce_enabled: w.announce,
          missing_announce_minutes: zahl(w.announceMin, 5),
          field_check_enabled: w.fieldCheck,
          announce_text_de: w.textDe,
          announce_text_en: w.textEn,
        },
      ],
      { neustart: true },
    );
    if (neu) f.uebernehmen(neu);
  }

  const zahlFeld = (label: string, wert: string, setze: (v: string) => void) => (
    <label className="flex items-center gap-2 text-sm text-slate-600">
      {label}
      <input
        type="number"
        min={0}
        value={wert}
        onChange={(e) => setze(e.currentTarget.value)}
        className="w-16 rounded-md border border-slate-300 bg-white px-2 py-1 text-sm"
      />
    </label>
  );

  return (
    <Abschnitt id="section-meetingpoint">
      <SectionHeader icon={MapPin}>Meetingpoint</SectionHeader>
      <p className="text-xs text-slate-500">
        Zum Meetingpoint gerufene Partien checken sich an einem Tablet oder
        Touch-Bildschirm einzeln ein. Adresse und QR-Code je Halle stehen danach
        unter Tablets → QR-Codes. Die Turnierleitung sieht, wer da ist, und
        bringt spielbereite Partien aufs Feld. Der Zähltafelbediener checkt
        nicht ein.
      </p>
      <Haken
        checked={an}
        disabled={lage.art === "laeuft" || f.dirty}
        onChange={(v) =>
          void speichern(
            [{ abschnitt: "schalter", funktion: "meetingpoint", an: v }],
            { neustart: true },
          )
        }
      >
        Meetingpoint verwenden
      </Haken>
      {an && (
        <div className="mt-1 flex flex-col gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4">
          <Haken checked={w.requireUmpire} onChange={(v) => f.setze({ requireUmpire: v })}>
            Schiedsrichter muss für „spielbereit“ eingecheckt sein
          </Haken>
          <p className="text-xs text-slate-500">
            Gilt nur mit Schiedsrichtern und Rotation: Eine gerufene Partie
            bekommt dann schon beim Aufruf vorläufig einen freien
            Schiedsrichter. Fehlen Schiedsrichter, lässt sich eine Partie einzeln
            auf „ohne Schiedsrichter“ setzen.
          </p>
          {w.requireUmpire && !srAn && (
            <p className="flex items-start gap-1.5 text-xs text-amber-700">
              <Info size={14} className="mt-0.5 shrink-0" />
              <span>
                Der Schiedsrichter-Betrieb ist aus.{" "}
                <button
                  type="button"
                  onClick={() => onSprung("officials", "section-schiedsrichter")}
                  className="underline"
                >
                  Zum Reiter Schiedsrichter
                </button>
              </span>
            </p>
          )}
          <Haken checked={w.strict} onChange={(v) => f.setze({ strict: v })}>
            Automatische Feldvergabe nur für spielbereite Partien
          </Haken>
          <p className="text-xs text-slate-500">
            Dann bekommen nur eingecheckte Partien automatisch ein Feld — Spiele,
            die niemand zum Meetingpoint ruft, bleiben liegen. Von Hand lässt
            sich weiterhin jedes Spiel vergeben. Steht ein Feld frei, ohne dass
            eine Partie bereit ist, warnt die Turnierleitungs-Seite.
          </p>
          <label className="flex items-center gap-2 text-sm text-slate-600">
            Partien automatisch zum Meetingpoint rufen
            <select
              value={w.mode}
              onChange={(e) => f.setze({ mode: e.currentTarget.value as AutoCallMode })}
              className="rounded-md border border-slate-300 bg-white px-2 py-1 text-sm"
            >
              <option value="aus">aus</option>
              <option value="fest">feste Anzahl je Halle</option>
              <option value="restzeit">nach Restzeit der laufenden Spiele</option>
            </select>
          </label>
          {w.mode !== "aus" && (
            <div className="flex flex-wrap gap-x-5 gap-y-2 pl-1">
              {w.mode === "fest" &&
                zahlFeld("Partien je Halle", w.fixed, (v) => f.setze({ fixed: v }))}
              {w.mode === "restzeit" && (
                <>
                  {zahlFeld("Felder frei in (Min.)", w.horizon, (v) => f.setze({ horizon: v }))}
                  {zahlFeld("Puffer (Partien)", w.buffer, (v) => f.setze({ buffer: v }))}
                </>
              )}
              {zahlFeld("höchstens je Halle", w.cap, (v) => f.setze({ cap: v }))}
              <div className="w-full">
                <Haken
                  checked={w.nurAngesetzt}
                  onChange={(v) => f.setze({ nurAngesetzt: v })}
                >
                  Nur angesetzte Spiele automatisch rufen
                </Haken>
              </div>
            </div>
          )}
          <Haken checked={w.warn} onChange={(v) => f.setze({ warn: v })}>
            Warnung, wenn eine Partie nicht vollständig erscheint
          </Haken>
          {w.warn && zahlFeld("nach Minuten", w.warnMin, (v) => f.setze({ warnMin: v }))}
          <Haken checked={w.announce} onChange={(v) => f.setze({ announce: v })}>
            Fehlende automatisch zum Meetingpoint ansagen (einmal)
          </Haken>
          {w.announce &&
            zahlFeld("nach Minuten", w.announceMin, (v) => f.setze({ announceMin: v }))}
          {w.announce && !ansagenAn && (
            <p className="flex items-start gap-1.5 text-xs text-amber-700">
              <Info size={14} className="mt-0.5 shrink-0" />
              <span>
                Die Ansagen sind aus — dann wird nichts gesprochen.{" "}
                <button
                  type="button"
                  onClick={() => onSprung("announce", "section-ansagen")}
                  className="underline"
                >
                  Zum Reiter Ansagen
                </button>
              </span>
            </p>
          )}
          <Haken checked={w.fieldCheck} onChange={(v) => f.setze({ fieldCheck: v })}>
            Anwesenheit zusätzlich am Zähl-Tablet bestätigen lassen
          </Haken>
          <div className="flex flex-col gap-1">
            <span className="text-sm text-slate-600">
              Zusatz in der Vorbereitungs-Ansage
            </span>
            <p className="text-xs text-slate-500">
              Wird am Ende jedes Aufrufs in die Vorbereitung gesprochen (auch beim
              zweiten und dritten Aufruf). Hier lässt sich der Ort genauer nennen,
              z. B. „Bitte zum Meetingpoint neben der Tribüne gehen.“ Leer lassen
              = kein Zusatz.
            </p>
            <label className="flex items-center gap-2 text-sm text-slate-600">
              <span className="w-16 shrink-0">Deutsch</span>
              <input
                type="text"
                maxLength={200}
                value={w.textDe}
                onChange={(e) => f.setze({ textDe: e.currentTarget.value })}
                className="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-sm"
              />
            </label>
            <label className="flex items-center gap-2 text-sm text-slate-600">
              <span className="w-16 shrink-0">Englisch</span>
              <input
                type="text"
                maxLength={200}
                value={w.textEn}
                onChange={(e) => f.setze({ textEn: e.currentTarget.value })}
                className="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-sm"
              />
            </label>
            {(w.textDe !== MP_ANSAGE_DE || w.textEn !== MP_ANSAGE_EN) && (
              <button
                type="button"
                onClick={() => f.setze({ textDe: MP_ANSAGE_DE, textEn: MP_ANSAGE_EN })}
                className="self-start text-xs text-sky-700 hover:underline"
              >
                Vorgabe wiederherstellen
              </button>
            )}
          </div>
          <SpeichernZeile
            dirty={f.dirty}
            lage={lage}
            neustart
            onSpeichern={() => void werteSpeichern()}
            onVerwerfen={f.verwerfen}
          />
        </div>
      )}
      {!an && <SpeicherMeldung lage={lage} />}
      <WirkHinweis art="neustart" />
    </Abschnitt>
  );
}
