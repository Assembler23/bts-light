import { useEffect, useRef } from "react";
import { cloudAnnounceState } from "../api";
import { azureOption, inheritedAzureOption } from "../io/azureAnnounce";
import { dienstName } from "../io/sprachdienst.mjs";
import {
  playAnnouncement,
  playFreeText,
  playPrepared,
  resolveAnnouncementLanguage,
} from "../io/announcer";
import { jobZuAnsage, type AnsageQuelle } from "../io/announceJobs";
import { aufnehmen, neuesBuch, offenLassen } from "../io/fernAuftraege.mjs";
import { setInheritedAzureVoice } from "../state/azureStatus";
import { setPreparedGames } from "../state/preparedGames";
import type {
  AnnounceConfig,
  AzureTtsConfig,
  CloudAnnounce,
  CloudAnnounceJob,
  Discipline,
} from "../types";

/**
 * Die Quelle für Ansage-Aufträge am Cloud-Slave (Spec `ansage-ferne-halle`):
 * Felder und gerufene Spiele aus dem Relay-Stand dieses Abrufs, der
 * Meetingpoint-Satz aus dem Auftrag selbst — der Slave hat kein BTP.
 */
function fernQuelle(state: CloudAnnounce, job: CloudAnnounceJob): AnsageQuelle {
  return {
    feld: async (courtId) => {
      const c = state.courts.find((x) => x.court_id === courtId);
      if (!c) return null;
      return {
        court: c.court,
        match_id: c.match_id,
        discipline: (c.discipline || "unknown") as Discipline,
        class_label: c.class_label,
        team1: c.team1,
        team2: c.team2,
        team1_nationalities: c.team1_nationalities,
        team2_nationalities: c.team2_nationalities,
        // Die Runde reist nicht im Relay-Stand mit (siehe Spec, Grenzen).
        round_name: "",
        scorekeeper: c.scorekeeper,
        sr: c.sr,
        ar: c.ar,
      };
    },
    vorbereitung: async () => ({
      candidates: state.prepared.map((p) => ({
        match_id: p.match_id,
        discipline: p.discipline,
        class_label: p.class_label,
        team1: p.team1,
        team2: p.team2,
        team1_nationalities: p.team1_nationalities,
        team2_nationalities: p.team2_nationalities,
        call: { hall: p.hall },
      })),
      meetingpoint_ansage: job.meetingpoint_ansage,
    }),
  };
}

const POLL_MS = 3000;

/**
 * Cloud-Ansage-Slave (Mehr-Hallen über Cloud, B1a): Statt BTP zu lesen, holt
 * diese Instanz die Matches ihrer Halle + neue Freitexte aus dem Cloud-Relay
 * des Masters (`cloud_announce_state`) und sagt sie lokal an. Aktiv nur, wenn
 * die App als Cloud-Slave konfiguriert ist (slave_mode + master_namespace);
 * sonst liefert der Command leere Listen und hier passiert nichts.
 *
 * Erste Runde = Baseline: bereits laufende Matches / alte Freitexte werden
 * NICHT nachträglich angesagt (wie beim lokalen MatchAnnouncer).
 */
export function CloudAnnounceSlave({
  announce,
  azureTts,
}: {
  announce: AnnounceConfig;
  azureTts?: AzureTtsConfig;
}) {
  const cfgRef = useRef(announce);
  cfgRef.current = announce;
  const azureRef = useRef(azureTts);
  azureRef.current = azureTts;
  // CourtID → zuletzt gesehene Match-ID (für die Neu-Erkennung).
  const lastMatch = useRef<Map<number, number>>(new Map());
  const lastFreetextId = useRef(0);
  const baseline = useRef(false);
  // Ansage-Aufträge der Turnierleitung (Spec `ansage-ferne-halle`): Cursor,
  // Bestandsaufnahme und Warten auf ein noch unbekanntes Spiel.
  const auftraege = useRef(neuesBuch<CloudAnnounceJob>());

  useEffect(() => {
    let alive = true;
    let unterwegs = false;
    const tick = () => {
      // Höchstens ein Abruf zur Zeit: Auf langsamer Leitung (Frist 8 s, Takt
      // 3 s) stapelten sich sonst Abrufe mit demselben Cursor.
      if (unterwegs) return;
      unterwegs = true;
      const anBeimAbruf = cfgRef.current.enabled;
      cloudAnnounceState(lastFreetextId.current, auftraege.current.letzteId, anBeimAbruf)
        .then(async (state) => {
          if (!alive) return;
          const cfg = cfgRef.current;
          // Vererbungs-Status für die Ansage-Einstellungen publizieren
          // („vom Master geerbt ✓"). Null = keine Vererbung (kein Slave,
          // Azure am Master aus oder alter Relay).
          // Bei ElevenLabs/OpenAI/Gemini ist die Azure-Stimme leer → Dienst
          // zeigen statt „nicht geerbt".
          setInheritedAzureVoice(
            state.azure_voice == null
              ? null
              : state.azure_voice || dienstName(state.azure_dienst),
          );
          // Aufgerufene Spiele der eigenen Halle für die Ansagen-Seite
          // (Cluster C Stufe 2) veröffentlichen — ein Poll, zwei Verbraucher.
          setPreparedGames(state.prepared);
          // Höchste Freitext-ID merken (Items sind bereits nur neue).
          if (state.freetext.length > 0) {
            lastFreetextId.current = state.freetext.reduce(
              (m, it) => Math.max(m, it.id),
              lastFreetextId.current,
            );
          }
          // Erste Runde nur als Baseline: aktuellen Stand merken, nichts ansagen.
          if (!baseline.current || !cfg.enabled) {
            // Erste Runde bzw. Ansagen aus: Stand nachführen, damit nach dem
            // Start/Aktivieren nicht alle laufenden Spiele nachträglich
            // angesagt werden. Die Aufträge nehmen dieselbe Bestandsaufnahme
            // vor (bzw. werden bei „aus" nur überlesen).
            for (const c of state.courts)
              lastMatch.current.set(c.court_id, c.match_id);
            baseline.current = true;
            aufnehmen(
              auftraege.current,
              state.jobs ?? [],
              cfg.announce_hall,
              cfg.enabled,
              Date.now(),
            );
            return;
          }
          const lang = cfg.language_mode === "en" ? "en" : "de";
          const voiceURI =
            (lang === "de" ? cfg.voice_de : cfg.voice_en) || undefined;
          // Azure: vollständige lokale Config gewinnt, sonst die vom Master
          // geerbte (ADR 0003) — der Rust-Command wendet dieselbe Vorrangregel
          // auf Key/Region an.
          const azure =
            azureOption(azureRef.current) ??
            inheritedAzureOption(
              state.azure_voice,
              state.azure_discipline_voices,
              state.azure_dienst,
            );
          // Neue Feld-Belegungen ansagen.
          for (const c of state.courts) {
            const prev = lastMatch.current.get(c.court_id);
            lastMatch.current.set(c.court_id, c.match_id);
            if (c.match_id <= 0 || c.match_id === prev) continue;
            const announceLang = resolveAnnouncementLanguage(
              [...c.team1_nationalities, ...c.team2_nationalities],
              cfg.language_mode,
            );
            void playAnnouncement(
              {
                courtLabel: c.court,
                discipline: c.discipline as Discipline,
                className: c.class_label,
                teamANames: c.team1,
                teamBNames: c.team2,
                // Bedienung und Schiedsrichter am Schalter (ADR 0040), nicht
                // mehr an der Herkunft des Namens. Die Namen reisen im
                // `MatchBrief` bis hierher — die ferne Halle sagt damit
                // dasselbe an wie der Master.
                scorekeeperNames:
                  cfg.announce_scorekeeper !== false ? c.scorekeeper : undefined,
                umpireNames: cfg.announce_umpire !== false ? c.sr : undefined,
                serviceJudgeNames:
                  cfg.announce_umpire !== false ? c.ar : undefined,
              },
              announceLang,
              {
                rate: cfg.rate,
                voiceURI:
                  (announceLang === "de" ? cfg.voice_de : cfg.voice_en) ||
                  undefined,
                gong: cfg.gong,
                nameOverrides: cfg.name_overrides,
                nameOverridesEnabled: cfg.name_overrides_enabled,
                azure,
              },
            );
          }
          // Neue Freitexte ansagen.
          for (const it of state.freetext) {
            void playFreeText(it.text, lang, {
              rate: cfg.rate,
              voiceURI,
              gong: cfg.gong,
              azure,
            });
          }
          await auftraegeSprechen(state, azure);
        })
        .catch(() => {})
        .finally(() => {
          unterwegs = false;
        });
    };
    /**
     * Ansage-Aufträge der Turnierleitung sprechen (Spec `ansage-ferne-halle`)
     * — mit derselben Übersetzung wie am Turnier-PC (`jobZuAnsage`), nur
     * gegen den Relay-Stand aufgelöst. Ein Auftrag, dessen Spiel hier noch
     * nicht bekannt ist, wartet kurz auf den nächsten Abruf.
     */
    const auftraegeSprechen = async (
      state: CloudAnnounce,
      azure: ReturnType<typeof azureOption>,
    ) => {
      const cfg = cfgRef.current;
      const buch = auftraege.current;
      const jetzt = Date.now();
      const zuSprechen = aufnehmen(
        buch,
        state.jobs ?? [],
        cfg.announce_hall,
        cfg.enabled,
        jetzt,
      );
      for (const job of zuSprechen) {
        if (!alive) return;
        const r = await jobZuAnsage(job, cfg, { geerbt: azure }, fernQuelle(state, job)).catch(
          () => null,
        );
        if (!r) {
          offenLassen(buch, job, jetzt);
          continue;
        }
        void playPrepared(r.ansage, azure);
      }
    };

    tick();
    const id = window.setInterval(tick, POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  return null;
}
