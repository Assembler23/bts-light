import { useEffect, useMemo, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  GripVertical,
  Megaphone,
  Printer,
  RotateCcw,
  Volume2,
  X,
} from "lucide-react";
import { ScoresheetOverlay } from "../components/ScoresheetOverlay";
import {
  callPreparation,
  calledReorder,
  hallColorsView,
  meetingpointSet,
  officialClear,
  preparationCandidates,
  queueOrderReset,
  queueReorder,
  retractPreparation,
} from "../api";
import { mpAnsageZusatz, resolveAnnouncementLanguage } from "../io/announcer";
import { vorbereitungAnsagen } from "../io/ansageTeilen";
import { azureOption } from "../io/azureAnnounce";
import { rufZielKnopf, rufZielZug } from "../io/gerufeneReihe.mjs";
import { useDragReorder } from "../state/useDragReorder";
import type {
  AnnounceConfig,
  AzureTtsConfig,
  Discipline,
  MpPlatz,
  PreparationCandidate,
  PreparationLocation,
} from "../types";

interface Props {
  /** Ansage-Einstellungen aus der App-Konfiguration. Bei `enabled=false`
   *  wird kein „Ansage"-Knopf gezeigt. */
  announce: AnnounceConfig;
  azureTts?: AzureTtsConfig;
}

/**
 * Tab „In Vorbereitung" der Tablet-Seite. Die Turnierleitung wählt
 * eingeplante Spiele aus und „ruft sie in die Vorbereitung" – optional je
 * Halle. Der Aufruf bekommt einen Zeitstempel, der im Liveticker-Payload
 * mitgeht; der `display=next`-Monitor hebt gerufene Spiele dann hervor
 * („In Vorbereitung · seit X Min"). BTP kennt keinen Vorbereitungs-Zustand
 * – bts-light verwaltet ihn selbst. Pollt die Kandidaten alle 4 s.
 *
 * Je gerufenem Spiel gibt es einen „Ansage"-Knopf, der eine gesprochene
 * Hallen-Ansage auslöst (sofern Ansagen aktiviert sind) – analog zur
 * Feld-Ansage beim Court-Aufruf, aber ohne Feld, dafür mit Halle.
 */
export function PreparationPanel({ announce, azureTts }: Props) {
  const [candidates, setCandidates] = useState<PreparationCandidate[]>([]);
  const [locations, setLocations] = useState<PreparationLocation[]>([]);
  const [checked, setChecked] = useState<Set<number>>(new Set());
  // Gewählte Halle für den Aufruf (LocationID); null = ohne Halle.
  const [hallId, setHallId] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  // Zweitaufruf je Partei (Plan 1): Schlüssel `${match_id}:a|b` → zuletzt
  // gesagte Stufe. Erster Nachruf = 2 („Zweiter Aufruf"), weitere = 3
  // („Dritter und letzter Aufruf"). Nur im Master-Fenster, kein Server-State.
  const [callStages, setCallStages] = useState<Map<string, 2 | 3>>(new Map());
  // Meetingpoint-Zusatz der Vorbereitungs-Ansage (null = Meetingpoint aus).
  const [mpAnsage, setMpAnsage] = useState<{ de: string; en: string } | null>(null);
  // Gerufene umsortierbar? (nicht am Ansage-Slave, Spec meetingpoint-reihenfolge)
  const [canReorderCalled, setCanReorderCalled] = useState(false);
  /** Offener Vorabzettel (Spec `schiedsrichterzettel-autodruck`): die
   *  ausgewählten Spiele und ihre Überschrift. `null` = zu. */
  const [vorabZettel, setVorabZettel] = useState<{
    matchIds: number[];
    titel: string;
  } | null>(null);

  useEffect(() => {
    let alive = true;
    const tick = () => {
      preparationCandidates()
        .then((v) => {
          if (!alive) return;
          setCandidates(v.candidates);
          setLocations(v.locations);
          setMpAnsage(v.meetingpoint_ansage ?? null);
        })
        .catch(() => {});
    };
    tick();
    const id = setInterval(tick, 4000);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);

  // Erst ab zwei Hallen ist die Hallen-Auswahl sinnvoll (Mehr-Hallen-
  // Turnier). Bei einem Ein-Hallen-Turnier wird ohne Halle gerufen.
  const multiHall = locations.length >= 2;

  // Zeigt der Spielplan die gewählte Halle nach einer BTP-Topologie-
  // Änderung nicht mehr, die Auswahl verwerfen – die Vorauswahl unten
  // greift dann neu.
  useEffect(() => {
    if (hallId !== null && !locations.some((l) => l.id === hallId)) {
      setHallId(null);
    }
  }, [locations, hallId]);

  // Bei einem Mehr-Hallen-Turnier eine sinnvolle Vorauswahl treffen.
  useEffect(() => {
    if (multiHall && hallId === null && locations.length > 0) {
      setHallId(locations[0].id);
    }
  }, [multiHall, hallId, locations]);

  // Noch nicht gerufene Kandidaten (auswählbar) und bereits gerufene.
  const open = useMemo(
    () => candidates.filter((c) => c.call === null),
    [candidates],
  );
  const called = useMemo(
    () => candidates.filter((c) => c.call !== null),
    [candidates],
  );

  // Hallenname → Farbe (Spec hallen-farben): einmal je Hallen-Topologie
  // laden — Farbwechsel passieren auf der Felderübersicht, das nächste
  // Öffnen/Umbauen dieses Panels zieht nach. Leer bei einer Halle.
  // Schlüssel statt `locations` als Dependency: der 4-s-Poll liefert jedes
  // Mal eine neue Array-Referenz, die Topologie ändert sich aber fast nie
  // (Review 2026-08-16 — sonst ein IPC-Aufruf je Poll).
  const [hallColor, setHallColor] = useState<Map<string, string>>(new Map());
  const locKey = locations.map((l) => l.id).join(",");
  useEffect(() => {
    hallColorsView()
      .then((v) =>
        setHallColor(
          new Map(v.halls.map((h) => [h.hall.trim().toLowerCase(), h.color])),
        ),
      )
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [locKey]);

  // Hallenname → Kürzel für die Anzeige in der Spielzeile (ADR 0026: eine
  // Liste statt Hallen-Abschnitten, die Halle steht dafür an der Zeile).
  // So kurz wie möglich, aber eindeutig: das kürzeste Präfix (2…12 Zeichen),
  // unter dem sich alle Hallen des Turniers noch unterscheiden — sonst der
  // volle Name. Eine Abkürzung, unter der zwei Hallen gleich aussehen, wäre
  // schlimmer als ein langer Name. (Logik aus `tl.html::hallenKuerzel`.)
  const hallShort = useMemo(() => {
    const names = locations.map((l) => l.name);
    const map = new Map<string, string>();
    for (let n = 2; n <= 12; n++) {
      const shorts = names.map((s) => s.trim().slice(0, n));
      if (new Set(shorts).size === names.length) {
        names.forEach((name, i) => map.set(name, shorts[i]));
        return map;
      }
    }
    for (const name of names) map.set(name, name);
    return map;
  }, [locations]);

  // Auswahl auf noch offene Kandidaten beschränken (gerufene rausfiltern).
  useEffect(() => {
    setChecked((prev) => {
      const openIds = new Set(open.map((c) => c.match_id));
      const next = new Set([...prev].filter((id) => openIds.has(id)));
      return next.size === prev.size ? prev : next;
    });
  }, [open]);

  const toggle = (id: number) => {
    setChecked((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const refresh = () =>
    preparationCandidates()
      .then((v) => {
        setCandidates(v.candidates);
        setLocations(v.locations);
        setMpAnsage(v.meetingpoint_ansage ?? null);
        setCanReorderCalled(v.can_reorder_called ?? false);
      })
      .catch(() => {});

  // Ein noch nicht gerufenes Spiel vor ein anderes ziehen (Spec
  // `spielliste-manuelle-reihenfolge`) — die Reihenfolge ist eine einzige
  // globale Liste (ADR 0026), übertragen wird nur (id, beforeId).
  const reorderOpen = (matchId: number, beforeMatchId: number | null) => {
    queueReorder(matchId, beforeMatchId)
      .then(refresh)
      .catch(() => {});
  };

  const resetQueueOrder = () => {
    queueOrderReset()
      .then(refresh)
      .catch(() => {});
  };

  // Eine einzige ziehbare Liste in der Reihenfolge, die der Host liefert
  // (R2: der Host ist die Wahrheit — hier wird weder sortiert noch
  // gruppiert). Der Hook darf genau einmal aufgerufen werden; mit der
  // globalen Reihenfolge reicht dieser eine Aufruf für die ganze Liste.
  const { order: openOrder, registerRow, dragHandleProps } = useDragReorder(
    open,
    (c) => c.match_id,
    reorderOpen,
  );

  // Gerufene Spiele: eigene Reihenfolge (wer zuerst gerufen ist, kommt
  // zuerst aufs Feld, ADR 0077), umsortierbar nur innerhalb derselben
  // Aufruf-Halle. Das Ziel bestimmt dieselbe Funktion wie im TL-Web.
  const rufListe = useMemo(
    () => called.map((c) => ({ match_id: c.match_id, prep_call: { hall: c.call?.hall ?? "" } })),
    [called],
  );
  const sendeRufZug = (matchId: number, ziel: number | null | undefined) => {
    if (ziel === undefined) {
      refresh();
      return;
    }
    calledReorder(matchId, ziel)
      .catch(() => {})
      .finally(refresh);
  };
  const {
    order: calledOrder,
    registerRow: registerCalledRow,
    dragHandleProps: calledHandleProps,
  } = useDragReorder(called, (c) => c.match_id, (id, beforeId) =>
    sendeRufZug(id, rufZielZug(rufListe, id, beforeId)),
  );

  const callSelected = async () => {
    if (checked.size === 0) return;
    setBusy(true);
    try {
      await callPreparation([...checked], multiHall ? hallId : null);
      setChecked(new Set());
      await refresh();
    } catch {
      /* Fehler ignorieren – der nächste Poll korrigiert die Anzeige */
    } finally {
      setBusy(false);
    }
  };

  const retract = async (matchId: number) => {
    setBusy(true);
    // Nachruf-Zähler dieses Spiels vergessen: wird es später erneut gerufen,
    // beginnt der Nachruf wieder bei „Zweiter Aufruf" (statt am alten Stand
    // hängen zu bleiben). Räumt zugleich die Map auf.
    setCallStages((m) => {
      const n = new Map(m);
      n.delete(`${matchId}:a`);
      n.delete(`${matchId}:b`);
      return n;
    });
    try {
      await retractPreparation(matchId);
      await refresh();
    } catch {
      /* ignorieren */
    } finally {
      setBusy(false);
    }
  };

  // Meetingpoint: Platz von Hand ein-/auschecken (Korrektur, Spec
  // `meetingpoint-spielbereit`).
  const setMeetingpoint = async (matchId: number, platz: MpPlatz, present: boolean) => {
    setBusy(true);
    try {
      await meetingpointSet(matchId, platz, present);
      await refresh();
    } catch {
      /* Fehler zeigt der nächste Abruf (Stand bleibt unverändert) */
    } finally {
      setBusy(false);
    }
  };

  // „Ohne Schiedsrichter" (Meetingpoint mit SR-Pflicht): löst den SR des
  // gerufenen Spiels ausdrücklich — dann zählen nur noch die Spieler.
  const ohneSchiedsrichter = async (matchId: number) => {
    setBusy(true);
    try {
      await officialClear(matchId, "sr");
      await refresh();
    } catch (e) {
      // Seit v0.9.354 kann der Turnier-PC ablehnen (Spiel inzwischen
      // beendet oder nicht mehr im Turnierstand) — das muss man sehen.
      window.alert(String(e));
    } finally {
      setBusy(false);
    }
  };

  // Spielt die Vorbereitungs-Ansage für ein gerufenes Spiel: Halle aus dem
  // Aufruf, Sprache automatisch oder per Konfiguration. Der Knopf-Klick
  // selbst ist die User-Geste, mit der WebView2 den AudioContext entsperrt
  // — ein separater unlockAudio()-Aufruf ist hier nicht nötig.
  const announceCandidate = (c: PreparationCandidate) => {
    const lang = resolveAnnouncementLanguage(
      [...c.team1_nationalities, ...c.team2_nationalities],
      announce.language_mode,
    );
    vorbereitungAnsagen(
      {
        discipline: (c.discipline || "unknown") as Discipline,
        className: c.class_label,
        teamANames: c.team1,
        teamBNames: c.team2,
        hall: c.call?.hall || undefined,
        meetingpointText: mpAnsageZusatz({ meetingpoint_ansage: mpAnsage }, lang),
        // Der Knopf ist ausdrücklich gedrückt — er nennt die Besetzung wie
        // der automatische Erst-Aufruf (ADR 0080, Schalter ADR 0040).
        umpireNames: announce.announce_umpire !== false ? c.sr : undefined,
        serviceJudgeNames: announce.announce_umpire !== false ? c.ar : undefined,
      },
      lang,
      {
        rate: announce.rate,
        voiceURI: lang === "de" ? announce.voice_de : announce.voice_en,
        gong: announce.gong,
        nameOverrides: announce.name_overrides,
        nameOverridesEnabled: announce.name_overrides_enabled,
        hallNennen: announce.announce_hall_name !== false,
        azure: azureOption(azureTts),
      },
    );
  };

  // Gezielter Zweit-/Drittaufruf NUR einer Partei (die noch fehlt) — nennt
  // wie bei Tilo nur diese eine Seite. Erster Nachruf = „Zweiter Aufruf",
  // jeder weitere = „Dritter und letzter Aufruf".
  const secondCall = (c: PreparationCandidate, side: "a" | "b") => {
    const key = `${c.match_id}:${side}`;
    const stage: 2 | 3 = callStages.get(key) ? 3 : 2;
    setCallStages((m) => new Map(m).set(key, stage));
    const names = side === "a" ? c.team1 : c.team2;
    const nats = side === "a" ? c.team1_nationalities : c.team2_nationalities;
    const lang = resolveAnnouncementLanguage(nats, announce.language_mode);
    vorbereitungAnsagen(
      {
        discipline: (c.discipline || "unknown") as Discipline,
        className: c.class_label,
        teamANames: names,
        teamBNames: [], // nur die fehlende Partei ansagen
        hall: c.call?.hall || undefined,
        callStage: stage,
        meetingpointText: mpAnsageZusatz({ meetingpoint_ansage: mpAnsage }, lang),
      },
      lang,
      {
        rate: announce.rate,
        voiceURI: lang === "de" ? announce.voice_de : announce.voice_en,
        gong: announce.gong,
        nameOverrides: announce.name_overrides,
        nameOverridesEnabled: announce.name_overrides_enabled,
        hallNennen: announce.announce_hall_name !== false,
        azure: azureOption(azureTts),
      },
    );
  };

  const hallName = multiHall
    ? (locations.find((l) => l.id === hallId)?.name ?? "")
    : "";
  const callLabel = busy
    ? "Wird aufgerufen …"
    : multiHall && hallName
      ? `In ${hallName} aufrufen`
      : "Aufrufen";

  return (
    <section className="flex flex-col gap-3">
      <p className="text-xs text-slate-500">
        Eingeplante Spiele „in die Vorbereitung" rufen – sie werden auf der
        Aufruf-Anzeige (display=next) hervorgehoben. BTP kennt keinen
        Vorbereitungs-Zustand; bts-light verwaltet ihn selbst.
      </p>

      {/* Offene Kandidaten mit Auswahl-Checkboxen. */}
      {open.length === 0 ? (
        <p className="rounded-xl border border-slate-200 bg-white p-4 text-sm text-slate-500 shadow-sm">
          Keine eingeplanten Spiele zum Aufrufen. Sobald Paarungen feststehen
          und noch nicht auf einem Feld laufen, erscheinen sie hier.
        </p>
      ) : (
        <div className="flex flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4 shadow-sm">
          {/* Reset-Knopf: verwirft die manuelle Reihenfolge komplett (Spec
              `spielliste-manuelle-reihenfolge`) — nur sichtbar, solange
              irgendein Spiel manuell einsortiert ist. */}
          {candidates.some((c) => c.manual) && (
            <div className="flex justify-end">
              <button
                onClick={resetQueueOrder}
                title="Verwirft die manuelle Sortierung — danach gilt wieder BTPs eigene Reihenfolge"
                className="inline-flex items-center gap-1 rounded-md px-1.5 py-1 text-xs
                           font-medium text-slate-500 transition-colors hover:bg-slate-100
                           hover:text-slate-700"
              >
                <RotateCcw size={13} />
                Reihenfolge zurücksetzen
              </button>
            </div>
          )}
          {/* Eine durchgehende Liste (ADR 0026), ziehbar per
              `useDragReorder` — gleiche Bausteine wie im `OfficialsPanel`. */}
          <ul className="flex flex-col gap-1.5">
            {openOrder.map((c) => (
              <li
                key={c.match_id}
                ref={(el) => registerRow(c.match_id, el)}
                className="flex items-center gap-1.5 rounded-lg border border-slate-200
                           px-1.5 py-1 transition-colors hover:bg-slate-50"
              >
                <span
                  {...dragHandleProps(c.match_id)}
                  tabIndex={0}
                  role="button"
                  title="Zum Umsortieren greifen oder mit Pfeiltasten verschieben"
                  aria-label={`${c.label || "Spiel"} in der Reihenfolge verschieben — ziehen oder Pfeiltasten`}
                  className="cursor-grab touch-none rounded text-slate-400 outline-none
                             focus-visible:ring-2 focus-visible:ring-sky-400 active:cursor-grabbing"
                >
                  <GripVertical size={16} />
                </span>
                <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 py-1">
                  <input
                    type="checkbox"
                    checked={checked.has(c.match_id)}
                    onChange={() => toggle(c.match_id)}
                    className="size-4 accent-sky-600"
                  />
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="text-sm">
                      {/* Hallen-Kürzel statt Hallen-Überschrift; nur bei
                          mehreren Hallen sinnvoll. Spiele ohne Hallen-
                          zuordnung tragen an derselben Stelle „ohne" in
                          Warnfarbe — sie kämen bei Aufruf-Pflicht auf kein
                          Feld, das darf nicht unsichtbar sein. */}
                      {multiHall &&
                        (c.hall ? (
                          <span
                            title={c.hall}
                            className="mr-1.5 inline-flex items-center gap-1 rounded bg-slate-100 px-1 py-0.5
                                       text-[11px] font-semibold text-slate-500"
                          >
                            {/* Hallen-Farbmarke — Zusatz-Kennung, das
                                Kürzel bleibt immer stehen. */}
                            {hallColor.get(c.hall.trim().toLowerCase()) && (
                              <span
                                aria-hidden
                                className="inline-block h-2 w-2 shrink-0 rounded-full"
                                style={{
                                  backgroundColor: hallColor.get(
                                    c.hall.trim().toLowerCase(),
                                  ),
                                }}
                              />
                            )}
                            {hallShort.get(c.hall) ?? c.hall}
                          </span>
                        ) : (
                          <span
                            title="Ohne Hallenzuordnung"
                            className="mr-1.5 rounded bg-amber-50 px-1 py-0.5 text-[11px]
                                       font-semibold text-amber-700"
                          >
                            ohne
                          </span>
                        ))}
                      <span className="font-medium">{c.label || "Spiel"}</span>
                      {c.match_num !== null && (
                        <span className="text-slate-400">
                          {" "}
                          · Nr. {c.match_num}
                        </span>
                      )}
                      {c.manual && (
                        <ArrowUpDown
                          size={12}
                          className="ml-1.5 inline text-sky-600"
                          aria-label="Manuell in die Spielreihenfolge einsortiert"
                        />
                      )}
                    </span>
                    <span className="truncate text-xs text-slate-500">
                      {c.team1.length > 0 ? c.team1.join(" / ") : "—"}{" "}
                      <span className="text-slate-400">gegen</span>{" "}
                      {c.team2.length > 0 ? c.team2.join(" / ") : "—"}
                    </span>
                  </span>
                </label>
              </li>
            ))}
          </ul>

          {/* Aufruf-Zeile: Hallen-Auswahl (nur Mehr-Hallen) + Button. */}
          <div className="mt-1 flex items-center justify-end gap-2">
            {multiHall && (
              <select
                value={hallId ?? ""}
                onChange={(e) => setHallId(Number(e.target.value))}
                className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5
                           text-sm text-slate-700"
              >
                {locations.map((l) => (
                  <option key={l.id} value={l.id}>
                    {l.name}
                  </option>
                ))}
              </select>
            )}
            {/* Vorabzettel für die ausgewählten Spiele: der Bogen zum
                Mitgeben, bevor gespielt wird. Bewusst an der Auswahl und
                nicht als „alles drucken" — wer eine ganze Runde will,
                wählt sie aus. Der Deckel (40 Blatt je Auftrag) liegt im
                Kern; hier wird deshalb gar nicht erst mehr angeboten. */}
            <button
              onClick={() => {
                const ids = candidates
                  .filter((c) => checked.has(c.match_id))
                  .map((c) => c.match_id)
                  .slice(0, 40);
                if (ids.length === 0) return;
                setVorabZettel({
                  matchIds: ids,
                  titel:
                    ids.length === 1
                      ? (candidates.find((c) => c.match_id === ids[0])?.label ??
                        "Spiel")
                      : `${ids.length} Spiele`,
                });
              }}
              disabled={busy || checked.size === 0}
              title="Leere Schiedsrichterzettel für die ausgewählten Spiele drucken"
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300
                         bg-white px-3 py-1.5 text-sm font-medium text-slate-700
                         transition-colors hover:bg-slate-50 disabled:opacity-50"
            >
              <Printer size={15} />
              Zettel
            </button>
            <button
              onClick={callSelected}
              disabled={busy || checked.size === 0}
              className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5
                         text-sm font-medium text-white transition-colors
                         hover:bg-sky-700 disabled:opacity-50"
            >
              <Megaphone size={15} />
              {callLabel}
            </button>
          </div>
        </div>
      )}

      {/* Bereits gerufene Spiele. */}
      {called.length > 0 && (
        <div className="flex flex-col gap-2">
          <h3 className="mt-1 text-sm font-semibold text-slate-600">
            In Vorbereitung
          </h3>
          <ul className="flex flex-col gap-1.5">
            {calledOrder.map((c) => (
              <li
                key={c.match_id}
                ref={(el) => registerCalledRow(c.match_id, el)}
                className="flex items-center gap-3 rounded-lg border border-sky-200
                           bg-sky-50 px-3 py-2"
              >
                {canReorderCalled && (
                  <span className="flex shrink-0 items-center gap-0.5">
                    <span
                      {...calledHandleProps(c.match_id)}
                      tabIndex={0}
                      role="button"
                      title="Reihenfolge der Gerufenen ändern — ziehen oder Pfeiltasten"
                      aria-label={`${c.label || "Spiel"} in der Reihenfolge der Gerufenen verschieben`}
                      className="cursor-grab touch-none rounded text-sky-400 outline-none
                                 focus-visible:ring-2 focus-visible:ring-sky-400 active:cursor-grabbing"
                    >
                      <GripVertical size={16} />
                    </span>
                    <span className="flex flex-col">
                      <button
                        onClick={() => sendeRufZug(c.match_id, rufZielKnopf(rufListe, c.match_id, "up"))}
                        disabled={rufZielKnopf(rufListe, c.match_id, "up") === undefined}
                        title="Eine Position nach oben"
                        aria-label="Eine Position nach oben"
                        className="rounded text-sky-700 hover:bg-sky-100 disabled:opacity-30"
                      >
                        <ArrowUp size={13} />
                      </button>
                      <button
                        onClick={() => sendeRufZug(c.match_id, rufZielKnopf(rufListe, c.match_id, "down"))}
                        disabled={rufZielKnopf(rufListe, c.match_id, "down") === undefined}
                        title="Eine Position nach unten"
                        aria-label="Eine Position nach unten"
                        className="rounded text-sky-700 hover:bg-sky-100 disabled:opacity-30"
                      >
                        <ArrowDown size={13} />
                      </button>
                    </span>
                  </span>
                )}
                <Megaphone size={16} className="shrink-0 text-sky-600" />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="text-sm">
                    <span className="font-medium">{c.label || "Spiel"}</span>
                    {c.call?.hall && (
                      <span className="text-slate-500"> · {c.call.hall}</span>
                    )}
                  </span>
                  <span className="truncate text-xs text-slate-500">
                    {c.team1.length > 0 ? c.team1.join(" / ") : "—"}{" "}
                    <span className="text-slate-400">gegen</span>{" "}
                    {c.team2.length > 0 ? c.team2.join(" / ") : "—"}
                  </span>
                  {((c.sr?.length ?? 0) > 0 || (c.ar?.length ?? 0) > 0) && (
                    <span className="truncate text-xs text-sky-800">
                      {[
                        (c.sr?.length ?? 0) > 0 ? `SR: ${c.sr!.join(" / ")}` : "",
                        (c.ar?.length ?? 0) > 0 ? `AR: ${c.ar!.join(" / ")}` : "",
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </span>
                  )}
                  {c.meetingpoint && (
                    <MeetingpointZeile
                      c={c}
                      busy={busy}
                      onSet={(platz, present) => setMeetingpoint(c.match_id, platz, present)}
                      onOhneSr={() => ohneSchiedsrichter(c.match_id)}
                    />
                  )}
                </span>
                {c.call && (
                  <span className="shrink-0 text-xs text-sky-700">
                    {sinceLabel(c.call.called_at_ms)}
                  </span>
                )}
                {announce.enabled && (
                  <button
                    onClick={() => announceCandidate(c)}
                    disabled={busy}
                    title="Hallen-Ansage abspielen"
                    className="inline-flex shrink-0 items-center gap-1 rounded-md px-1.5
                               py-1 text-xs font-medium text-sky-700 transition-colors
                               hover:bg-sky-100 disabled:opacity-50"
                  >
                    <Volume2 size={14} />
                    Ansage
                  </button>
                )}
                {/* Gezielter Zweit-/Drittaufruf je Partei: nennt nur die
                    genannte Seite (die noch fehlt). */}
                {announce.enabled &&
                  (["a", "b"] as const).map((side) => {
                    const team = side === "a" ? c.team1 : c.team2;
                    if (team.length === 0) return null;
                    const nextStage = callStages.get(`${c.match_id}:${side}`)
                      ? 3
                      : 2;
                    const shortName =
                      team[0].trim().split(" ").filter(Boolean).slice(-1)[0] ||
                      team[0];
                    return (
                      <button
                        key={side}
                        onClick={() => secondCall(c, side)}
                        disabled={busy}
                        title={`${nextStage === 3 ? "Dritter und letzter" : "Zweiter"} Aufruf für ${team.join(" / ")}`}
                        className="inline-flex shrink-0 items-center gap-1 rounded-md
                                   bg-amber-100 px-1.5 py-1 text-xs font-medium text-amber-800
                                   transition-colors hover:bg-amber-200 disabled:opacity-50"
                      >
                        {side === "a" ? "◂" : "▸"} {nextStage}. Ruf {shortName}
                      </button>
                    );
                  })}
                <button
                  onClick={() => retract(c.match_id)}
                  disabled={busy}
                  title="Aufruf zurücknehmen"
                  className="inline-flex shrink-0 items-center gap-1 rounded-md px-1.5
                             py-1 text-xs font-medium text-slate-500 transition-colors
                             hover:bg-slate-200 hover:text-slate-700 disabled:opacity-50"
                >
                  <X size={14} />
                  Aufruf zurücknehmen
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      {vorabZettel && (
        <ScoresheetOverlay
          key={vorabZettel.matchIds.join(",")}
          matchIds={vorabZettel.matchIds}
          titel={vorabZettel.titel}
          vorab
          onClose={() => setVorabZettel(null)}
        />
      )}
    </section>
  );
}

/** „vor X Min." (bzw. „gerade eben") seit dem Aufruf-Zeitstempel. */
function sinceLabel(calledAtMs: number): string {
  const mins = Math.floor((Date.now() - calledAtMs) / 60000);
  if (mins <= 0) return "gerade eben";
  return `vor ${mins} Min.`;
}

/** Meetingpoint-Stand einer gerufenen Partie: je Person ein Knopf (antippen =
 *  von Hand ein-/auschecken), dazu „spielbereit" bzw. wer fehlt. */
function MeetingpointZeile({
  c,
  busy,
  onSet,
  onOhneSr,
}: {
  c: PreparationCandidate;
  busy: boolean;
  onSet: (platz: MpPlatz, present: boolean) => void;
  onOhneSr: () => void;
}) {
  const mp = c.meetingpoint!;
  const chips: { key: string; name: string; da: boolean; platz: MpPlatz }[] = [];
  mp.team1Present.forEach((da, i) =>
    chips.push({ key: `1${i}`, name: c.team1[i] ?? "?", da, platz: { art: "spieler", seite: 1, pos: i } }),
  );
  mp.team2Present.forEach((da, i) =>
    chips.push({ key: `2${i}`, name: c.team2[i] ?? "?", da, platz: { art: "spieler", seite: 2, pos: i } }),
  );
  if (mp.srName) {
    chips.push({
      key: "sr",
      name: `${mp.srName} (SR)`,
      da: mp.srPresent,
      platz: { art: "sr" },
    });
  }
  return (
    <span className="mt-1 flex flex-wrap items-center gap-1">
      {mp.bereit ? (
        <span className="rounded bg-emerald-600 px-1.5 py-0.5 text-[11px] font-semibold text-white">
          spielbereit
        </span>
      ) : (
        <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[11px] font-semibold text-amber-800">
          Meetingpoint
        </span>
      )}
      {chips.map((ch) => (
        <button
          key={ch.key}
          onClick={() => onSet(ch.platz, !ch.da)}
          disabled={busy}
          title={ch.da ? "Auschecken" : "Von Hand einchecken"}
          className={
            "rounded-md border px-1.5 py-0.5 text-[11px] transition-colors disabled:opacity-50 " +
            (ch.da
              ? "border-emerald-500 bg-emerald-50 text-emerald-800"
              : "border-slate-300 bg-white text-slate-600 hover:bg-slate-50")
          }
        >
          {ch.da ? "✓ " : "○ "}
          {ch.name}
        </button>
      ))}
      {mp.ohneSr && <span className="text-[11px] text-slate-500">ohne Schiedsrichter</span>}
      {mp.srNoetig && !mp.ohneSr && (
        <button
          onClick={onOhneSr}
          disabled={busy}
          title="Diese Partie ohne Schiedsrichter spielen lassen"
          className="rounded-md border border-slate-300 bg-white px-1.5 py-0.5 text-[11px] text-slate-600 hover:bg-slate-50 disabled:opacity-50"
        >
          Ohne Schiedsrichter
        </button>
      )}
    </span>
  );
}
