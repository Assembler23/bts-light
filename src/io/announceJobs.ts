// Ein Ansage-Auftrag der Turnierleitung → eine fertige Ansage.
//
// Eine Stelle für zwei Verbraucher: den Lautsprecher am PC
// (`AnnounceJobPlayer`) und den Vertoner der Ansage-Seiten im Browser
// (`AnsageVertoner`, Spec `ansage-im-browser`). So klingt ein TL-Aufruf auf
// der Seite Wort für Wort wie am PC.
//
// Der Auftrag trägt bewusst keine Namen (Struktur statt Text) — sie kommen
// frisch aus dem aktuellen Feld-Stand bzw. der Kandidatenliste. Steht dort
// inzwischen ein anderes Spiel, wäre der Aufruf falsch: dann `null`.
import { besetzungAusAuftrag } from "./prepBesetzung.mjs";
import { preparationCandidates, tabletOverview } from "../api";
import {
  courtAnsage,
  officialsAnsage,
  scorekeeperAnsage,
  startPlayAnsage,
  ansageOptionen,
  type AnsageFeld,
  type AzureWahl,
} from "./announceCourt";
import {
  prepareMeetingpointMissing,
  preparePreparationAnnouncement,
  mpAnsageZusatz,
  resolveAnnouncementLanguage,
  type PreparedAnnouncement,
} from "./announcer";
import type { AnsageZiel } from "./ansageTeilen";
import type {
  AnnounceConfig,
  AnnounceJob,
  Discipline,
  PreparationCandidate,
} from "../types";

export interface JobAnsage {
  ansage: PreparedAnnouncement;
  ziel: AnsageZiel;
}

/** Ein Feld, gegen das ein Auftrag aufgelöst wird. */
export type QuellenFeld = AnsageFeld & { match_id: number };

/** Ein gerufenes Spiel, gegen das ein Vorbereitungs-Auftrag aufgelöst wird. */
export type QuellenKandidat = Pick<
  PreparationCandidate,
  | "match_id"
  | "discipline"
  | "class_label"
  | "team1"
  | "team2"
  | "team1_nationalities"
  | "team2_nationalities"
> & { call: { hall: string } | null };

/**
 * Woher ein Auftrag seine Namen bekommt (Spec `ansage-ferne-halle`). Am
 * Turnier-PC und an den Ansage-Seiten aus dem eigenen Stand; am Cloud-Slave
 * aus dem, was das Relay liefert.
 */
export interface AnsageQuelle {
  feld(courtId: number): Promise<QuellenFeld | null>;
  vorbereitung(): Promise<{
    candidates: QuellenKandidat[];
    meetingpoint_ansage?: { de: string; en: string } | null;
  } | null>;
}

/** Der eigene Stand dieses Rechners (Turnier-PC, LAN-Slave). */
export const lokaleQuelle: AnsageQuelle = {
  feld: async (courtId) => {
    const info = await tabletOverview().catch(() => null);
    return info?.courts.find((c) => c.court_id === courtId) ?? null;
  },
  vorbereitung: () => preparationCandidates().catch(() => null),
};

/** Übersetzt einen Auftrag; `null` = schweigen. */
export async function jobZuAnsage(
  job: AnnounceJob,
  cfg: AnnounceConfig,
  azureTts?: AzureWahl,
  quelle: AnsageQuelle = lokaleQuelle,
): Promise<JobAnsage | null> {
  if (job.kind === "court_call") {
    const court = await quelle.feld(job.courtId);
    // Nichts mehr auf dem Feld oder inzwischen ein anderes Spiel: Der
    // Aufruf wäre falsch, also lieber gar keiner.
    if (!court || court.match_id !== job.matchId) return null;
    // Ab dem vierten Aufruf (Option „Aufrufe unbegrenzt") die schlichte
    // Feld-Ansage ohne Stufenwort — „Dritter und letzter Aufruf" noch
    // einmal wäre gelogen, und eine „vierte" Stufe gibt es im Sprachbild
    // der Halle nicht.
    const stage = job.stage >= 4 ? 1 : job.stage >= 3 ? 3 : 2;
    // Fehlt die Partei (Auftrag aus einer älteren Fassung), gilt „beide".
    return {
      ansage: courtAnsage(court, cfg, azureTts, stage, job.side ?? "both"),
      ziel: { art: "court_call", hall: job.hall, courtId: job.courtId, matchId: job.matchId },
    };
  }

  if (job.kind === "court_assigned") {
    // Erst-Ansage aus dem Kern (E2): genau die Ansage, die bisher der
    // MatchAnnouncer baute — Stufe 1, beide Parteien, SR/AR und Bedienung
    // gemäß Schaltern (`courtAnsage`). Steht inzwischen ein anderes Spiel
    // auf dem Feld, schweigt sie.
    const court = await quelle.feld(job.courtId);
    if (!court || court.match_id !== job.matchId) return null;
    return {
      ansage: courtAnsage(court, cfg, azureTts, 1, "both"),
      ziel: {
        art: "court_assigned",
        hall: job.hall,
        courtId: job.courtId,
        matchId: job.matchId,
      },
    };
  }

  if (job.kind === "officials") {
    // Nur die Besetzung: Namen stehen im aktuellen Feld-Stand.
    const court = await quelle.feld(job.courtId);
    if (!court) return null;
    const ansage = officialsAnsage(court, cfg, azureTts);
    return ansage
      ? { ansage, ziel: { art: "officials", hall: job.hall, courtId: job.courtId } }
      : null;
  }

  if (job.kind === "start_play") {
    // „Bitte mit dem Spielen beginnen": wie beim Feld-Aufruf gegen den
    // aktuellen Stand geprüft — sonst ginge die Aufforderung an die Falschen.
    const court = await quelle.feld(job.courtId);
    if (!court || court.match_id !== job.matchId) return null;
    return {
      ansage: startPlayAnsage(court, cfg, azureTts),
      ziel: { art: "start_play", hall: job.hall, courtId: job.courtId, matchId: job.matchId },
    };
  }

  if (job.kind === "scorekeeper_call") {
    // Der zugewiesene Bediener steht im aktuellen Feld-Stand; steht dort
    // inzwischen ein anderes Spiel, ist der Nachruf gegenstandslos.
    const court = await quelle.feld(job.courtId);
    if (!court || court.match_id !== job.matchId) return null;
    const ansage = scorekeeperAnsage(
      court,
      court.scorekeeper ?? [],
      (job.stage >= 3 ? 3 : job.stage >= 2 ? 2 : 1) as 1 | 2 | 3,
      cfg,
      azureTts,
    );
    return ansage
      ? {
          ansage,
          ziel: { art: "scorekeeper_call", hall: job.hall, courtId: job.courtId, matchId: job.matchId },
        }
      : null;
  }

  if (job.kind === "meetingpoint_missing") {
    // Namen kommen fertig vom Turnier-PC; die Sprache folgt der Einstellung
    // (keine Nationalitäten im Auftrag).
    const lang = resolveAnnouncementLanguage([], cfg.language_mode);
    // Der einstellbare Meetingpoint-Satz kommt vom Turnier-PC mit der
    // Vorbereitungs-Sicht; ohne sie bleibt es beim festen Text.
    const view = await quelle.vorbereitung();
    const ansage = prepareMeetingpointMissing(
      job.names,
      job.hall || undefined,
      lang,
      ansageOptionen(cfg, lang, azureTts),
      mpAnsageZusatz(view, lang),
    );
    return ansage ? { ansage, ziel: { art: "prep_call", hall: job.hall } } : null;
  }

  if (job.kind !== "prep_call" && job.kind !== "meetingpoint_call") {
    // Ansageart aus einem neueren Turnier-PC, die dieser Stand nicht kennt:
    // schweigen. Ohne diese Weiche fiele sie unten in den
    // Vorbereitungs-Zweig und die Halle hörte einen FALSCHEN Aufruf —
    // schlimmer als gar keiner.
    return null;
  }

  // Vorbereitungs-Aufruf: Kandidatenliste hat Namen, Disziplin und die
  // Halle des Aufrufs.
  const view = await quelle.vorbereitung();
  const c = view?.candidates.find((x) => x.match_id === job.matchId);
  if (!c) return null;
  const side = job.kind === "prep_call" ? job.side : "both";
  const beideParteien = side === "both";
  const ersteParteiGemeint = side !== "team2";
  const namen = beideParteien ? c.team1 : ersteParteiGemeint ? c.team1 : c.team2;
  const nats = beideParteien
    ? [...c.team1_nationalities, ...c.team2_nationalities]
    : ersteParteiGemeint
      ? c.team1_nationalities
      : c.team2_nationalities;
  const lang = resolveAnnouncementLanguage(nats, cfg.language_mode);
  const ansage = preparePreparationAnnouncement(
    {
      discipline: (c.discipline || "unknown") as Discipline,
      className: c.class_label,
      teamANames: namen,
      // Bei einer einzelnen Partei bleibt die andere ungenannt — genau
      // wie beim Nachruf aus der Desktop-App.
      teamBNames: beideParteien ? c.team2 : [],
      hall: c.call?.hall || undefined,
      // Die Staffelung 2 → 3 zählt der Turnier-PC: Wer dreimal gerufen
      // wird und dreimal „Zweiter Aufruf" hört, erfährt nie, dass es der
      // letzte vor der kampflosen Wertung war.
      // Ein automatischer Meetingpoint-Aufruf ist ein ERSTER Aufruf
      // („In Vorbereitung …"), kein Nachruf.
      callStage: job.kind === "meetingpoint_call" ? 1 : job.stage >= 3 ? 3 : 2,
      meetingpointText: mpAnsageZusatz(view, lang),
      // Besetzung fertig vom Turnier-PC (ADR 0080) — nur beim Erst-Aufruf
      // und nach dem Besetzungs-Schalter dieses Geräts.
      ...besetzungAusAuftrag(job, cfg.announce_umpire !== false),
    },
    lang,
    ansageOptionen(cfg, lang, azureTts),
  );
  // Kein `matchId`: Ein Spiel in Vorbereitung steht auf keinem Feld, die
  // Belegungs-Kontrolle der Seite griffe ins Leere.
  return { ansage, ziel: { art: "prep_call", hall: job.hall } };
}
