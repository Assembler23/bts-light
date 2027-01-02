// Gesprochene Feld-Ansage beim Aufruf eines Spiels auf einen Court.
//
// Browser-nativ: Web Audio API für den Gong + SpeechSynthesisUtterance fürs
// TTS. Keine externen Dienste, keine Daten verlassen das Gerät. Portiert aus
// badhub-tournament (src/io/announcer.ts) und an das bts-light-Ansageformat
// angepasst: Gong → Feld → Disziplin → Paarung → Feld.
//
// WebView2 (Windows) startet den AudioContext oft erst nach einer
// Nutzergeste — der Test-Knopf in den Einstellungen und ein einmaliger
// globaler Klick-Listener schalten das Audio für die Session frei.

import type { AnnounceLanguageMode, Discipline, NameOverride } from "../types";
import { reportAzureFallback } from "../state/azureStatus";
import {
  ansageAbbrechen,
  ansagePcmSpielen,
  ansageStimmeSpielen,
} from "../api";
import {
  loeseAusgabeProblem,
  loeseGeraetFehlt,
  meldeAusgabeProblem,
} from "../state/ansageAusgabe";
import {
  bannerFuer,
  mitFrist,
  vertonenMitFrist,
  vertonungFristMs,
  pcmFristMs,
  stimmeFristMs,
  abschnitteTeilen,
} from "./tonWeg.mjs";
import { GONG_BREATH_MS, gongResolveRace } from "./gongTiming.mjs";
import { gongPlanen } from "./gongKlang.mjs";
import { resolveNameCorrection } from "./nameCorrection.mjs";
import { besetzungMitFeld, besetzungSegmente } from "./prepBesetzung.mjs";
import { voiceForDiscipline } from "./disciplineVoice.mjs";
import { disziplinName } from "./disziplinName.mjs";
import { klasseSsml, klasseText } from "./klasseSprechen.mjs";
import { ssmlDokument } from "./ssmlRahmen.mjs";
import { dienstArt } from "./sprachdienst.mjs";
import { startPlaySegments } from "./startPlayText.mjs";
import { scorekeeperCallSegments } from "./scorekeeperCallText.mjs";
import { BASE_NAME_OVERRIDES } from "./nameOverrideBase";
import { detectNameLang, transliterateToken } from "./transliterate";
import type { NameLang } from "./transliterate";

export type AnnounceLang = "de" | "en";

export interface AnnounceMatchInput {
  /** Court-Label wie BTP es liefert, z. B. "1", "Feld 2", "Center Court". */
  courtLabel: string;
  /** Disziplin des Matches. */
  discipline: Discipline;
  /** Spieler-Namen Team A (1 bei Einzel, 2 bei Doppel/Mixed). */
  teamANames: string[];
  /** Spieler-Namen Team B. */
  teamBNames: string[];
  /** Reine BTP-Runde (z. B. "VF", "Finale"). Wird AB Viertelfinale vor der
   *  Paarung mitangesagt; frühere Runden/Gruppen werden nicht angesagt. */
  roundName?: string;
  /** Klassen-Kürzel („A", „B", „U15" …) — wird direkt hinter der Disziplin
   *  angesagt („Herreneinzel A"). Leer/fehlend = keine Klasse. Gruppen-
   *  namen gehören hier NICHT hinein (Nutzer-Vorgabe: nie „Gruppe 3"). */
  className?: string;
  /** Zugewiesener Zähltafelbediener (ADR 0007) — wird am Ende als
   *  „Tabletbedienung: {Name}." angesagt. Leer/fehlend = nicht ansagen. */
  scorekeeperNames?: string[];
  /** Schiedsrichter und Aufschlagrichter (Spec schiedsrichter-management) —
   *  werden nach der Tabletbedienung als „Schiedsrichter: {Name}." bzw.
   *  „Aufschlagrichter: {Name}." angesagt. Leer/fehlend = nicht ansagen. */
  umpireNames?: string[];
  serviceJudgeNames?: string[];
  /** Nur die Besetzung ansagen (manueller Knopf „SR/AR ansagen"): Feld,
   *  Schiedsrichter, Aufschlagrichter — ohne Disziplin und Paarung. */
  officialsOnly?: boolean;
  /** Nur zum Spielbeginn auffordern („Feld 3. Bitte mit dem Spielen
   *  beginnen."): Feld + Aufforderung, ohne Paarung und ohne Stufenwort.
   *  Sie ist kein Aufruf — gerufen wurde längst, die Spieler stehen da
   *  (Spec `tl-sicht-feinschliff`, Punkt 3). Hat Vorrang vor
   *  `officialsOnly`, beide zugleich ergäben keinen sinnvollen Satz. */
  startPlayOnly?: boolean;
  /** Nur die Zähltafelbedienung nachrufen („Feld 3. Meier, bitte als
   *  Tabletbedienung melden."): Feld, ggf. Stufenwort, Namen aus
   *  `scorekeeperNames` — ohne Disziplin und Paarung. Hat Vorrang vor
   *  `officialsOnly`; beide zugleich ergäben keinen sinnvollen Satz. */
  scorekeeperOnly?: boolean;
  /** Aufruf-Stufe: 1 = normaler (erster) Aufruf, 2 = „Zweiter Aufruf",
   *  3 = „Dritter und letzter Aufruf". Ab Stufe 2 wird das Label als eigenes
   *  Segment hinter Disziplin/Runde vor die Paarung gesetzt. Default 1. */
  callStage?: 1 | 2 | 3;
}

export interface AnnounceOptions {
  /** Sprech-Geschwindigkeit; fällt sonst auf DEFAULT_SPEECH_RATE zurück. */
  rate?: number;
  /** Voice-URI der gewünschten Stimme; sonst OS-Default für die Sprache. */
  voiceURI?: string;
  /** Gong vor der Ansage abspielen? Fehlt das Feld, erklingt er; der Standard der Einstellung ist seit v0.9.428 aus. */
  gong?: boolean;
  /** Phonetische Aussprache-Korrekturen des Nutzers (Vorrang vor der Basis). */
  nameOverrides?: NameOverride[];
  /** Aussprache-Korrekturen anwenden? Default true (Basis + Nutzer-Einträge). */
  nameOverridesEnabled?: boolean;
  /** Halle im Aufruf nennen („Bitte in Halle 2.", „… zum Meetingpoint in
   *  Halle 2.")? Fehlt das Feld, wird sie genannt. Aus, wenn die Disziplinen
   *  ohnehin auf die Hallen verteilt sind und die Halle nur aufhält. */
  hallNennen?: boolean;
  /** Hochwertige Azure-Ansage: ganze Ansage als SSML synthetisieren + abspielen.
   *  `synthesize(ssml)` liefert MP3 als Base64; wirft bei Fehler → Fallback auf
   *  Web Speech. Fehlt das Feld, läuft alles wie bisher (Web Speech). */
  azure?: {
    voice: string;
    /** Optionale Stimme je Disziplin (Disziplin-Kürzel → Azure-Stimme); leer
     *  für eine Disziplin → `voice`. Frei pro Disziplin wählbar. */
    disciplineVoices?: Record<string, string>;
    synthesize: (ssml: string) => Promise<string>;
    /** Gewählter Dienst (`"azure"`, `"elevenlabs_v2"`, …). Bestimmt nur, welche
     *  Namens-Korrekturen ins SSML gehen; vertont wird im Kern. Fehlt → Azure. */
    dienst?: string;
  };
}

// Löst auf, sobald der Gong WIRKLICH ausgeklungen ist: am echten Audio-Ende
// (`onended` des zuletzt stoppenden Oszillators) statt auf einer festen
// Wall-Clock-Uhr. Startet der AudioContext in WebView2 verzögert, verschiebt
// sich das Ende real mit — die Sprache setzt dann nicht mehr in den
// Gong-Nachklang ein (Tilo-Befund 19.07.: „Gong überlappt das erste Wort").
// Die Race-/Fallback-Logik selbst liegt testbar in `gongTiming.mjs`; hier wird
// sie nur an den echten OscillatorNode + die Audio-Uhr gekoppelt.
function gongFinished(
  ctx: AudioContext,
  lastOsc: OscillatorNode,
  scheduledEndSec: number,
): Promise<void> {
  // Fallback-Frist etwas nach dem geplanten Audio-Ende, falls `onended` in
  // WebView2 ausnahmsweise ausbleibt (die Ansage-Queue darf nie hängen).
  const fallbackMs =
    Math.max(0, (scheduledEndSec - ctx.currentTime) * 1000) + 250;
  return gongResolveRace({
    subscribeEnded: (cb) => {
      lastOsc.onended = cb;
    },
    fallbackMs,
    breathMs: GONG_BREATH_MS,
  });
}

// Synthesizer-Gong über Web Audio (Klang aus `gongKlang.mjs`, den auch die
// Ansage-Seite im Browser nutzt). Liefert eine Promise, die resolved, wenn
// der Gong durchgespielt ist — damit die Sprache erst danach startet.
async function playGong(
  ctx: AudioContext,
  kind: "match" | "info" = "match",
): Promise<void> {
  const { letzter, endeSec } = gongPlanen(ctx, kind);
  return gongFinished(ctx, letzter, endeSec);
}

// Reusable AudioContext — Browser-Limit von 1–6 contexts pro Tab; einer reicht.
let cachedCtx: AudioContext | null = null;
function getAudioContext(): AudioContext {
  if (cachedCtx == null) {
    cachedCtx = new (
      window.AudioContext ||
      (window as unknown as { webkitAudioContext: typeof AudioContext })
        .webkitAudioContext
    )();
  }
  return cachedCtx;
}

// Schaltet das Audio frei (WebView2/Browser starten den AudioContext nur
// nach einer Nutzergeste). Bei jedem echten Klick im Fenster aufrufbar.
export function unlockAudio(): void {
  try {
    const ctx = getAudioContext();
    if (ctx.state === "suspended") void ctx.resume();
  } catch {
    // AudioContext nicht verfügbar – ignorieren.
  }
}

// Spielt ein Base64-MP3 (von Azure TTS) über den AudioContext und löst auf,
// wenn es fertig ist. Wirft bei ungültigem Audio (→ Aufrufer-Fallback).
// Aktuell laufende Azure-Audioquelle — damit cancelAnnouncements() sie stoppen
// kann (Web-Audio-Pendant zu speechSynthesis.cancel()).
let activeAzureSrc: AudioBufferSourceNode | null = null;

async function playMp3Base64(b64: string): Promise<void> {
  const ctx = getAudioContext();
  if (ctx.state === "suspended") {
    try {
      await ctx.resume();
    } catch {
      /* ignore */
    }
  }
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  const buf = await ctx.decodeAudioData(bytes.buffer);
  await new Promise<void>((resolve) => {
    const src = ctx.createBufferSource();
    activeAzureSrc = src;
    src.buffer = buf;
    src.connect(ctx.destination);
    src.onended = () => {
      if (activeAzureSrc === src) activeAzureSrc = null;
      resolve();
    };
    src.start();
  });
}

// ─── Ton aus dem Kern (Spec ansage-ausgabegeraet, ADR 0065) ─────────────
//
// Gong und Stimme spielt der Rust-Kern über Windows (WASAPI) und löst das
// Ausgabegerät für JEDES Stück neu auf — so folgt die Ansage einer
// eingesteckten Klinke oder USB-Box. Ein dauerhaft offener Ausgabestrom wie
// der gecachte AudioContext oben bleibt nach dem Abziehen still (gemessen
// 31.10.2026, Senior-Cup). Das Fenster rechnet nur noch: Gong rendern,
// Azure-MP3 dekodieren. Scheitert der Kern, springt der alte Weg über das
// Programmfenster ein — sichtbar per Banner (io/tonWeg.mjs entscheidet).

// Notfall-Schalter „Alter Abspielweg" (D10, befristet): alles wie bis
// v0.9.317. Gesetzt aus App.tsx, weil io/ die Konfiguration nicht liest.
let legacyOutput = false;
export function setLegacyOutput(an: boolean): void {
  legacyOutput = an;
}

type KernAusgang = "ok" | "abgebrochen" | "rueckfall";

// Wartet auf einen Kern-Aufruf (mit Frist) und meldet den Ausgang an das
// Ausgabe-Banner. „rueckfall" heißt: Aufrufer spielt über den alten Weg.
// `loest`: Nur ein gelungenes Sprach-Stück löst das Banner — sonst blendete
// ein gelungener Gong das Banner „keine Windows-Stimme" bei jeder Ansage
// kurz aus und wieder ein.
async function imKern(
  aufruf: Promise<{ abgebrochen: boolean; geraet?: string }>,
  fristMs: number,
  loest: boolean,
): Promise<KernAusgang> {
  const r = await mitFrist(aufruf, fristMs);
  if (r.ok) {
    if (r.wert.abgebrochen) return "abgebrochen";
    // Gewähltes Gerät fehlte, der Kern spielte über den Windows-Standard
    // (PR 2): kein Fehler, aber sichtbar. Das Banner löst sich, sobald das
    // Gerät zurück ist (AnsageAusgabeBanner fragt nach).
    if (r.wert.geraet === "ersatz") meldeAusgabeProblem("geraet_fehlt");
    // Lief das Stück über das gewählte Gerät oder ist keins mehr gewählt,
    // fehlt auch nichts mehr.
    else loeseGeraetFehlt();
    if (loest) loeseAusgabeProblem();
    return "ok";
  }
  if (r.code === "abgebrochen") return "abgebrochen";
  // Hängt der Kern, das Stück dort beenden UND den Audio-Thread aufgeben —
  // sonst klänge es nach, und alle folgenden Stücke warteten hinter einem
  // hängenden Treiberaufruf bis zu ihrer eigenen Frist.
  if (r.code === "frist") void ansageAbbrechen(true).catch(() => {});
  const banner = bannerFuer(r.code);
  if (banner) meldeAusgabeProblem(banner);
  return "rueckfall";
}

// Float-Samples (−1…1) aus Web Audio → PCM16 für den Kern.
function zuPcm16(f: Float32Array): Int16Array {
  const out = new Int16Array(f.length);
  for (let i = 0; i < f.length; i++) {
    const v = Math.max(-1, Math.min(1, f[i]));
    out[i] = v < 0 ? v * 0x8000 : v * 0x7fff;
  }
  return out;
}

// Der Gong wird je Art EINMAL offline gerendert — derselbe Klang wie im
// AudioContext (gongKlang.mjs), aber ohne Ausgabegerät.
const GONG_RATE = 48000;
const GONG_SEKUNDEN = 1.3;
const gongCache = new Map<"match" | "info", Promise<Int16Array>>();

function gongPcm(kind: "match" | "info"): Promise<Int16Array> {
  let p = gongCache.get(kind);
  if (!p) {
    p = (async () => {
      const ctx = new OfflineAudioContext(
        1,
        Math.ceil(GONG_SEKUNDEN * GONG_RATE),
        GONG_RATE,
      );
      gongPlanen(ctx, kind);
      const buf = await ctx.startRendering();
      // Stille nach dem Ausklingen abschneiden — sonst käme sie zur
      // Atempause vor der Stimme noch hinzu.
      const f = buf.getChannelData(0);
      let ende = f.length;
      while (ende > 0 && Math.abs(f[ende - 1]) < 1e-4) ende--;
      return zuPcm16(f.subarray(0, ende));
    })();
    // Ein gescheitertes Rendern nicht für immer merken.
    p.catch(() => gongCache.delete(kind));
    gongCache.set(kind, p);
  }
  return p;
}

const pause = (ms: number) =>
  new Promise<void>((r) => window.setTimeout(r, ms));

// Azure liefert MP3 mit 24 kHz; das Fenster dekodiert, der Kern spielt.
const AZURE_RATE = 24000;

async function dekodiereMp3(b64: string): Promise<Int16Array> {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  const ctx = new OfflineAudioContext(1, 1, AZURE_RATE);
  const buf = await ctx.decodeAudioData(bytes.buffer);
  return zuPcm16(buf.getChannelData(0));
}

// Spielt eine Azure-Antwort: über den Kern, sonst (sichtbar) über das
// Programmfenster. Wirft nur, wenn das Audio selbst kaputt ist — dann
// übernimmt beim Aufrufer die Windows-Stimme.
async function spieleAzure(b64: string, gen: number): Promise<void> {
  if (legacyOutput) {
    await playMp3Base64(b64);
    return;
  }
  const pcm = await dekodiereMp3(b64);
  // Während des Dekodierens abgebrochen (Ansagen aus) → nicht mehr spielen.
  if (gen !== announceGen) return;
  const aus = await imKern(
    ansagePcmSpielen(pcm, AZURE_RATE, "sprache"),
    pcmFristMs(pcm.length, AZURE_RATE),
    true,
  );
  if (aus === "rueckfall") await playMp3Base64(b64);
}

// Höchstlänge eines Abschnitts im Kern (`MAX_ANSAGE_SEGMENT_LEN`).
const MAX_KERN_ABSCHNITT = 1000;

// Spricht Segmente mit der Windows-Stimme im Kern (E3, ADR 0066); fehlt sie
// oder scheitert der Kern, spricht die Browser-Stimme wie bisher.
async function sprich(
  segments: string[],
  lang: AnnounceLang,
  rate: number,
  voiceURI?: string,
): Promise<void> {
  if (!legacyOutput) {
    // Der Kern nimmt je Abschnitt höchstens 1000 Zeichen — längere
    // Freitexte teilen statt still kappen.
    const teile = abschnitteTeilen(segments, MAX_KERN_ABSCHNITT);
    const r = clampRate(rate);
    const aus = await imKern(
      ansageStimmeSpielen(teile, lang, voiceURI ?? "", r),
      stimmeFristMs(teile, r),
      true,
    );
    if (aus !== "rueckfall") return;
  }
  await speakSegments(segments, lang, rate, voiceURI);
}

// ─── Globale Ansage-Warteschlange ────────────────────────────────────────
// ALLE Ansagen (Feld-Auto-Ansage, manuelle Ansage, Vorbereitung) laufen
// strikt nacheinander durch DIESE eine Kette — so kann nie ein Gong starten,
// während eine vorige Ansage noch spricht (Feld-Bug 2026-06-14). Eine
// „Generation" entwertet noch wartende Aufgaben, wenn abgebrochen wird.
let announceQueue: Promise<void> = Promise.resolve();
let announceGen = 0;

function enqueueAnnouncement(task: () => Promise<void>): Promise<void> {
  const gen = announceGen;
  const run = announceQueue.then(() =>
    gen === announceGen ? task() : undefined,
  );
  // Kette auch nach einem Fehler weiterlaufen lassen.
  announceQueue = run.then(
    () => {},
    () => {},
  );
  return run;
}

// Spielt (optional) den Gong und wartet, bis er ausgeklungen ist. `kind`
// unterscheidet Spielaufruf (Standard) von Info/Freitext (anderer Klang).
async function maybeGong(
  gong: boolean | undefined,
  kind: "match" | "info" = "match",
  gen: number = announceGen,
): Promise<void> {
  if (gong === false) return;
  if (!legacyOutput) {
    try {
      const pcm = await gongPcm(kind);
      // Während des ersten Renderns abgebrochen → keinen Gong mehr.
      if (gen !== announceGen) return;
      const aus = await imKern(
        ansagePcmSpielen(pcm, GONG_RATE, "gong"),
        pcmFristMs(pcm.length, GONG_RATE),
        false,
      );
      if (aus === "abgebrochen") return;
      if (aus === "ok") {
        await pause(GONG_BREATH_MS);
        return;
      }
    } catch {
      // Rendern gescheitert → alter Weg unten.
    }
  }
  try {
    const ctx = getAudioContext();
    if (ctx.state === "suspended") {
      try {
        await ctx.resume();
      } catch {
        // ignore
      }
    }
    await playGong(ctx, kind);
  } catch {
    // Gong fehlgeschlagen → trotzdem sprechen.
  }
}

// Sprech-Geschwindigkeit. Browser-Default ist 1.0 (oft zu schnell für eine
// Hallen-Durchsage). 0.8 ist ein guter Mittelweg.
export const DEFAULT_SPEECH_RATE = 0.8;

function clampRate(rate: number | undefined): number {
  if (rate == null || !Number.isFinite(rate)) return DEFAULT_SPEECH_RATE;
  // Unter 0.5 wird es unverständlich tieftönend, über 1.5 hetzt es.
  if (rate < 0.5) return 0.5;
  if (rate > 1.5) return 1.5;
  return rate;
}

// Spricht EIN Segment und löst auf, wenn es FERTIG gesprochen ist (`onend`).
// Wichtig fürs strikt sequenzielle Abspielen: nur so kann die nächste Ansage
// (und ihr Gong) erst nach dem Sprechende der vorigen starten. Fallback-Timeout,
// falls `onend` in WebView2 mal nicht feuert — dann hängt die Queue nicht.
function speakSegment(
  text: string,
  lang: AnnounceLang,
  rate: number,
  voiceURI?: string,
): Promise<void> {
  return new Promise((resolve) => {
    if (typeof window.speechSynthesis === "undefined" || !text.trim()) {
      resolve();
      return;
    }
    const u = new SpeechSynthesisUtterance(text.trim());
    u.lang = lang === "de" ? "de-DE" : "en-US";
    u.rate = clampRate(rate);
    u.pitch = 1;
    u.volume = 1;
    if (voiceURI) {
      const voices = window.speechSynthesis.getVoices();
      // Gespeichert ist der Windows-Name („Microsoft Katja") oder eine
      // alte Browser-voiceURI („Microsoft Katja - German (Germany)").
      const match =
        voices.find((v) => v.voiceURI === voiceURI) ??
        voices.find((v) => v.name.split(" - ")[0] === voiceURI);
      if (match) u.voice = match;
    }
    let done = false;
    let timer = 0;
    const finish = () => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      resolve();
    };
    u.onend = finish;
    u.onerror = finish;
    // Großzügige Obergrenze; `onend` feuert im Normalfall vorher.
    timer = window.setTimeout(finish, 2000 + text.trim().length * 140);
    window.speechSynthesis.speak(u);
  });
}

// Spricht mehrere Segmente nacheinander, jeweils bis zum Sprechende.
async function speakSegments(
  segments: string[],
  lang: AnnounceLang,
  rate: number,
  voiceURI?: string,
): Promise<void> {
  for (const seg of segments) {
    await speakSegment(seg, lang, rate, voiceURI);
  }
}

// Browser-TTS spricht "Feld 1" gern als "Feld erste" (Ordinal-Heuristik).
// Kleine Zahlen daher als Wort ausschreiben.
const NUMBER_WORDS_DE = [
  "",
  "eins",
  "zwei",
  "drei",
  "vier",
  "fünf",
  "sechs",
  "sieben",
  "acht",
  "neun",
  "zehn",
  "elf",
  "zwölf",
  "dreizehn",
  "vierzehn",
  "fünfzehn",
  "sechzehn",
  "siebzehn",
  "achtzehn",
  "neunzehn",
  "zwanzig",
];
const NUMBER_WORDS_EN = [
  "",
  "one",
  "two",
  "three",
  "four",
  "five",
  "six",
  "seven",
  "eight",
  "nine",
  "ten",
  "eleven",
  "twelve",
  "thirteen",
  "fourteen",
  "fifteen",
  "sixteen",
  "seventeen",
  "eighteen",
  "nineteen",
  "twenty",
];

function numberWord(n: number, lang: AnnounceLang): string {
  if (!Number.isFinite(n) || n < 1) return String(n);
  const idx = Math.floor(n);
  const list = lang === "de" ? NUMBER_WORDS_DE : NUMBER_WORDS_EN;
  return idx < list.length ? list[idx] : String(idx);
}

// BTP-Court-Labels sind frei benennbar ("1", "Feld 2", "Center Court").
// Endet das Label auf einer Zahl, sprechen wir "Feld <Zahlwort>"; sonst das
// Label wörtlich (kein "Feld Center Court").
function resolveCourtPhrase(label: string, lang: AnnounceLang): string {
  const trimmed = label.trim();
  const m = trimmed.match(/(\d{1,3})\s*$/);
  if (m) {
    const word = numberWord(Number(m[1]), lang);
    return lang === "de" ? `Feld ${word}` : `Court ${word}`;
  }
  return trimmed;
}

// Jugendklassen („U15") heißen Jungen-/Mädchen-Disziplin — die Tabelle
// teilt sich die Ansage mit TL-Web und Monitor (disziplinName.mjs).
function disciplineWord(d: Discipline, className: string | undefined, lang: AnnounceLang): string {
  return disziplinName(d, className)[lang] ?? "";
}

// Disziplin + Klassen-Kürzel („Herreneinzel A") — die Klasse kommt direkt
// hinter die Disziplin (Turnier-Wunsch 17.07.2026). Ohne erkannte Disziplin
// wird auch keine Klasse angesagt (ein nacktes „A." wäre unverständlich).
// Exportiert, damit die Slave-Spielübersicht (Cluster C Stufe 2) dieselbe
// Beschriftung anzeigt, die auch angesagt wird.
export function disciplineWithClass(
  d: Discipline,
  className: string | undefined,
  lang: AnnounceLang,
): string {
  const disc = disciplineWord(d, className, lang);
  const cls = (className || "").trim();
  return disc && cls ? `${disc} ${cls}` : disc;
}

// Dasselbe zum SPRECHEN: Die Klasse wird abgesetzt, sonst klingt es wie
// „Herreneinzela" (klasseSprechen.mjs). Ohne Disziplin keine Klasse.
function disciplineSpoken(
  d: Discipline,
  className: string | undefined,
  lang: AnnounceLang,
): string {
  return klasseText(disciplineWord(d, className, lang), className);
}

// SSML-Fassung (bereits escapt) mit echter Pause vor der Klasse.
function disciplineSsml(
  d: Discipline,
  className: string | undefined,
  lang: AnnounceLang,
): string {
  return klasseSsml(disciplineWord(d, className, lang), className);
}

// Schlüssel-Normalisierung fürs Matching: Diakritika UND fremde Sonderbuchstaben
// falten, damit z. B. „Nguyên"/„Nguyen", „Yıldız"/„Yildiz", „García"/„Garcia"
// alle denselben Wörterbuch-Eintrag treffen. NFD + Entfernen kombinierender
// Marken deckt ê,é,ä,ñ,ş,ç,ğ … ab; eigenständige Buchstaben (ı,ø,ł,đ) explizit.
function normalizeName(s: string): string {
  return s
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[ıİ]/g, "i")
    .replace(/[øØ]/g, "o")
    .replace(/[łŁ]/g, "l")
    .replace(/[đĐ]/g, "d")
    .trim()
    .toLowerCase();
}

// Baut die Lookup-Map (normalisierter Schlüssel → gesprochene Form): zuerst das
// mitgelieferte Basis-Wörterbuch, dann die Nutzer-Einträge — Letztere
// ÜBERSCHREIBEN die Basis bei gleichem Schlüssel (Nutzer hat Vorrang). Ist die
// Korrektur ausgeschaltet (`enabled === false`), bleibt die Map leer → Namen
// werden 1:1 vorgelesen.
// Geteiltes Wörterbuch (crowd-sourced, von badhub geladen). Liegt zwischen
// Basis-Wörterbuch (niedrigste Priorität) und Nutzer-Tabelle (höchste). Wird
// beim Start/periodisch via `setSharedOverrides` aktualisiert; offline bleibt
// der zuletzt geladene Stand erhalten (Rust-Cache liefert ihn nach).
let sharedOverrides: NameOverride[] = [];

/** Setzt das geteilte Aussprache-Wörterbuch (von der Community-DB). */
export function setSharedOverrides(list: NameOverride[]): void {
  sharedOverrides = Array.isArray(list) ? list : [];
}

function buildOverrideMap(
  userOverrides: NameOverride[] | undefined,
  enabled: boolean,
): Map<string, string> {
  const map = new Map<string, string>();
  if (!enabled) return map;
  // Reihenfolge = Priorität (späterer Eintrag überschreibt): Basis < geteilt <
  // Nutzer. So gewinnen eigene Korrekturen, dann die Community, dann die Basis.
  for (const o of [
    ...BASE_NAME_OVERRIDES,
    ...sharedOverrides,
    ...(userOverrides ?? []),
  ]) {
    const key = normalizeName(o.name);
    const say = (o.say ?? "").trim();
    if (key && say) map.set(key, say);
  }
  return map;
}

// Wendet die Aussprache-Korrektur auf EINEN Spielernamen an. Reihenfolge je
// Name/Token: 1) exakter Voll-Name-Treffer im Wörterbuch/Tabelle, sonst pro
// Wort: 2) Wörterbuch-/Tabellen-Treffer, 3) Regel-Engine (nur wenn der Name per
// markantem chinesischem/vietnamesischem Nachnamen erkannt wurde), 4) sonst
// unverändert. Whitespace bleibt erhalten. `engine=false` (Korrektur aus) →
// Name 1:1.
function applyOverride(
  name: string,
  map: Map<string, string>,
  engine: boolean,
): string {
  if (!engine && map.size === 0) return name;
  const full = map.get(normalizeName(name));
  if (full) return full;
  // Sprache aus den markanten Nachnamen ableiten (nur für die Regel-Engine).
  const lang = engine
    ? detectNameLang(name.split(/\s+/).filter(Boolean))
    : null;
  return name
    .split(/(\s+)/)
    .map((tok) => {
      if (!/\S/.test(tok)) return tok; // Whitespace unverändert
      // Für den Lookup an Wort-Rändern hängende Satzzeichen ignorieren.
      const stripped = tok.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
      const hit = map.get(normalizeName(stripped));
      if (hit) return hit; // Wörterbuch/Tabelle gewinnt
      if (lang && stripped) return transliterateToken(stripped, lang); // Regel-Engine
      return tok;
    })
    .join("");
}

function joinNames(
  names: string[],
  lang: AnnounceLang,
  overrides: Map<string, string>,
  engine: boolean,
): string {
  const clean = names
    .map((n) => applyOverride(n, overrides, engine).trim())
    .filter((n) => n.length > 0);
  if (clean.length === 0) return "";
  if (clean.length === 1) return clean[0];
  const connector = lang === "de" ? " und " : " and ";
  return clean.slice(0, -1).join(", ") + connector + clean[clean.length - 1];
}

// Liefert das anzusagende Runden-Label — NUR ab Viertelfinale (Viertel-/Halb-
// finale, Finale, Spiel um Platz 3). Frühere Runden, Gruppen, Achtelfinale →
// `null` (nicht ansagen). `roundName` ist die rohe BTP-Runde (z. B. "VF", "HF",
// "Finale", "Spiel um Platz 3", aber auch "G1", "Achtelfinale", "1. Runde").
export function knockoutRoundLabel(
  roundName: string | undefined,
  lang: AnnounceLang,
): string | null {
  const r = (roundName ?? "")
    .toLowerCase()
    .replace(/[.\-_/]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (!r) return null;
  const k = r.replace(/\s/g, "");
  // Frühe Runden / Gruppen / Achtelfinale explizit NICHT ansagen.
  // (1) Substring-Treffer (dürfen irgendwo in k stehen):
  if (
    /(achtel|sechzehntel|runde[0-9]|round[0-9]|roundof|gruppe|group|pool|quali|vorrunde)/.test(
      k,
    )
  ) {
    return null;
  }
  // (2) Anker-Treffer (nur am Stringanfang relevant, z. B. "G1", "Pos 5-8"):
  if (/^(g[0-9]|pos)/.test(k)) {
    return null;
  }
  if (/(umplatz3|platz3|3platz|bronze|thirdplace|3rdplace|^3rd)/.test(k)) {
    return lang === "de" ? "Spiel um Platz 3" : "Third place match";
  }
  if (/(viertelfinale|quarterfinal|^vf$|^qf$)/.test(k)) {
    return lang === "de" ? "Viertelfinale" : "Quarterfinal";
  }
  if (/(halbfinale|semifinale|semifinal|^hf$|^sf$)/.test(k)) {
    return lang === "de" ? "Halbfinale" : "Semifinal";
  }
  if (/(^finale$|^final$|^f$|endspiel)/.test(k)) {
    return lang === "de" ? "Finale" : "Final";
  }
  return null;
}

// Baut die Ansage als Liste kurzer Segmente: Gong → Feld → Disziplin →
// (Runde ab Viertelfinale) → Paarung → Feld. Jedes Segment ist eine eigene
// Utterance — Browser-TTS spricht kurze Stücke deutlich klarer.
export function buildAnnouncementSegments(
  input: AnnounceMatchInput,
  lang: AnnounceLang,
  nameOverrides?: NameOverride[],
  nameOverridesEnabled = true,
): string[] {
  const overrides = buildOverrideMap(nameOverrides, nameOverridesEnabled);
  const court = resolveCourtPhrase(input.courtLabel, lang);
  const teamA = joinNames(
    input.teamANames,
    lang,
    overrides,
    nameOverridesEnabled,
  );
  const teamB = joinNames(
    input.teamBNames,
    lang,
    overrides,
    nameOverridesEnabled,
  );
  const versus = lang === "de" ? "gegen" : "versus";
  const disc = disciplineSpoken(input.discipline, input.className, lang);
  const round = knockoutRoundLabel(input.roundName, lang);

  const segments: string[] = [`${court}.`];
  // Nachruf an die Bedienung: Feld, Stufenwort, Namen — sonst nichts. Steht
  // VOR dem Besetzungs-Gatter, weil beide Sonderansagen die reguläre
  // Paarung überspringen (Spec `tl-sicht-feinschliff`, Punkt 2).
  if (input.scorekeeperOnly) {
    return scorekeeperCallSegments(
      court,
      input.scorekeeperNames ?? [],
      (input.callStage ?? 1) as 1 | 2 | 3,
      lang,
    );
  }
  // „Bitte mit dem Spielen beginnen": nur Feld + Aufforderung, ohne
  // Paarung und ohne Stufenwort. Steht VOR dem Besetzungs-Gatter, weil
  // beide Sonderansagen die reguläre Paarung überspringen und diese hier
  // auch keine Namen anhängt (Spec `tl-sicht-feinschliff`, Punkt 3).
  if (input.startPlayOnly) {
    return startPlaySegments(court, lang);
  }
  // Manueller Knopf „SR/AR ansagen": nur Feld + Besetzung. Eine
  // nachträgliche Zuweisung soll nicht die ganze Paarung erneut aufrufen —
  // das Spiel läuft ja schon (Spec Nr. 8).
  if (input.officialsOnly) {
    return segments.concat(officialSegmentsMitFeld(input, lang, court));
  }
  if (disc) segments.push(`${disc}.`);
  // Runde ab Viertelfinale vor der Paarung ansagen (wertet die Ansage auf).
  if (round) segments.push(`${round}.`);
  // Aufruf-Stufe (2./3. Aufruf) als eigenes Segment vor der Paarung.
  const stage = callStageLabel(input.callStage, lang);
  if (stage) segments.push(`${stage}.`);
  if (teamA) segments.push(`${teamA}.`);
  if (teamB) segments.push(`${versus} ${teamB}.`);
  segments.push(`${court}.`);
  // Zähltafelbediener am Ende (ADR 0007), wie im Original-BTS. Namen ohne
  // Aussprache-Korrektur (es sind die Bediener, keine Spieler-Ansage).
  const sk = (input.scorekeeperNames ?? [])
    .map((n) => n.trim())
    .filter(Boolean);
  if (sk.length > 0) {
    const label = lang === "de" ? "Tabletbedienung" : "Scoreboard operator";
    segments.push(`${label}: ${sk.join(" / ")}.`);
  }
  // Schiedsrichter/Aufschlagrichter nach der Bedienung (Spec Nr. 8). Namen
  // ohne Aussprache-Korrektur, wie bei der Bedienung: Das ist eine
  // Zuständigkeits-Ansage, keine Spieler-Vorstellung. Mit Besetzung folgt
  // das Feld noch einmal — die Ansage endet immer mit dem Feld.
  for (const seg of officialSegmentsMitFeld(input, lang, court)) {
    segments.push(seg);
  }
  return segments;
}

/** Die SR/AR-Segmente — eine Quelle für Segment- und SSML-Bauer, damit
 *  beide Wege dasselbe sagen (sie werden getrennt zusammengesetzt). */
function officialSegments(
  input: { umpireNames?: string[]; serviceJudgeNames?: string[] },
  lang: AnnounceLang,
): string[] {
  return besetzungSegmente(input.umpireNames, input.serviceJudgeNames, lang);
}

/** Wie `officialSegments`, aber für die Feld-Ansage: Mit Besetzung steht
 *  danach noch einmal das Feld (`court` = rohe, unescapte Feld-Phrase). */
function officialSegmentsMitFeld(
  input: { umpireNames?: string[]; serviceJudgeNames?: string[] },
  lang: AnnounceLang,
  court: string,
): string[] {
  return besetzungMitFeld(
    input.umpireNames,
    input.serviceJudgeNames,
    lang,
    court,
  );
}

// ─── Azure-SSML (hochwertige Ansage am Stück) ────────────────────────────
function xmlEscape(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&apos;");
}

// IPA-Lookup-Map (normalisierter Name → IPA-Phoneme) für den Azure-Pfad.
// Quelle: geteiltes Wörterbuch (Lexikon/Community) + Nutzer-Tabelle; das
// mitgelieferte Basis-Wörterbuch hat kein IPA. Leer, wenn Korrektur aus.
function buildIpaMap(
  userOverrides: NameOverride[] | undefined,
  enabled: boolean,
): Map<string, string> {
  const map = new Map<string, string>();
  if (!enabled) return map;
  for (const o of [...sharedOverrides, ...(userOverrides ?? [])]) {
    const ipa = (o.ipa ?? "").trim();
    const key = normalizeName(o.name);
    if (key && ipa) map.set(key, ipa);
  }
  return map;
}

// Nur die eigenen Ersatzschreibweisen aus der Nutzer-Tabelle — ohne Basis-
// Wörterbuch und ohne geteilte Community-Korrekturen (Spec `ansage-elevenlabs`,
// E2): Die sind für deutsche Stimmen gemacht und verschlechtern die
// mehrsprachigen Stimmen der übrigen Dienste eher.
function buildUserOnlyOverrideMap(
  userOverrides: NameOverride[] | undefined,
  enabled: boolean,
): Map<string, string> {
  const map = new Map<string, string>();
  if (!enabled) return map;
  for (const o of userOverrides ?? []) {
    const key = normalizeName(o.name);
    const say = (o.say ?? "").trim();
    if (key && say) map.set(key, say);
  }
  return map;
}

// Die drei Korrektur-Maps fürs Cloud-SSML (IPA, Sprache, Ersatzschreibweise).
// Azure: alles wie bisher. ElevenLabs/OpenAI/Gemini: Name roh, nur eigene
// Schreibweisen (kein IPA — sie kennen `<phoneme>` nicht; kein erzwungenes
// `<lang>`).
function ssmlKorrekturen(
  opts: AnnounceOptions,
  enabled: boolean,
): [Map<string, string>, Map<string, string>, Map<string, string>] {
  if (dienstArt(opts.azure?.dienst) !== "azure") {
    return [new Map(), new Map(), buildUserOnlyOverrideMap(opts.nameOverrides, enabled)];
  }
  return [
    buildIpaMap(opts.nameOverrides, enabled),
    buildLangOverrideMap(opts.nameOverrides, enabled),
    buildOverrideMap(opts.nameOverrides, enabled),
  ];
}

// Manuelle Sprach-Korrektur (normalisierter Voll-Name → `lang`-Wert: ""=auto
// ausgelassen, "de"=deutscher Default erzwingen, sonst NameLang). Nur aus der
// Nutzer-Tabelle (bewusste Einzelfall-Korrektur). Leer, wenn Korrektur aus.
function buildLangOverrideMap(
  userOverrides: NameOverride[] | undefined,
  enabled: boolean,
): Map<string, string> {
  const map = new Map<string, string>();
  if (!enabled) return map;
  for (const o of userOverrides ?? []) {
    const lang = (o.lang ?? "").trim();
    const key = normalizeName(o.name);
    if (key && lang) map.set(key, lang);
  }
  return map;
}

// Ein Wort als Azure-`<phoneme>` mit IPA aussprechen (präziseste Korrektur).
function phonemeSsml(text: string, ipa: string): string {
  return `<phoneme alphabet="ipa" ph="${xmlEscape(ipa)}">${xmlEscape(text)}</phoneme>`;
}

// Erkannte Herkunftssprache → Azure-Locale für den `<lang>`-Tag.
const LANG_LOCALE: Record<NameLang, string> = {
  cn: "zh-CN",
  vn: "vi-VN",
  es: "es-ES",
  fr: "fr-FR",
  pl: "pl-PL",
  tr: "tr-TR",
  ms: "ms-MY",
  in: "en-IN",
};

// Fallback ohne IPA: Namen in seiner erkannten Sprache als `<lang>`-Span hüllen,
// damit die mehrsprachige Azure-Stimme ihn nativ spricht. Nur bei eindeutiger
// Erkennung (`detectNameLang`) — sonst roh (deutscher Default).
function langWrapSsml(name: string): string {
  // Für die Erkennung an Wort-Rändern hängende Satzzeichen entfernen (sonst
  // verfehlt der Wörterbuch-Lookup, z. B. „Garcia," → „garcia,").
  const toks = name
    .split(/\s+/)
    .map((t) => t.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, ""))
    .filter(Boolean);
  const l = detectNameLang(toks);
  const tag = l ? LANG_LOCALE[l] : null;
  return tag
    ? `<lang xml:lang="${tag}">${xmlEscape(name)}</lang>`
    : xmlEscape(name);
}

// Einen Spielernamen für Azure aufbereiten. Rangfolge je Name/Wort:
//   1) manuelle Sprach-Korrektur (Voll-Name) → `<lang>` bzw. deutscher Default;
//   2) Korrektur (Voll-Name): IPA → `<phoneme>`, sonst `say`-Ersatzschreibweise
//      als Text (`resolveNameCorrection` legt die Rangfolge fest);
//   3) sonst wortweise dieselbe Korrektur, Rest mit `<lang>`-Erkennung —
//      NUR wenn dieser Name wirklich einen Treffer hat;
//   4) ohne jeden Treffer: ganzer Name über die `<lang>`-Erkennung (bessere
//      Erkennung als wortweise, daher der Sonderfall).
//
// Wichtig: Die phonetische Ersatzschreibweise (`say`) wirkt hierüber jetzt auch
// auf dem Azure-Pfad — bis dahin war sie nur der Web-Speech-Stimme bekannt.
function nameSsml(
  name: string,
  ipaMap?: Map<string, string>,
  langMap?: Map<string, string>,
  sayMap?: Map<string, string>,
): string {
  // 1) Manuelle Sprach-Korrektur (Voll-Name) hat Vorrang: "de" = deutscher
  //    Default (kein Tag), sonst die erzwungene Sprache als `<lang>`.
  const lo = langMap?.get(normalizeName(name));
  if (lo) {
    if (lo === "de") return xmlEscape(name);
    const loc = LANG_LOCALE[lo as NameLang];
    if (loc) return `<lang xml:lang="${loc}">${xmlEscape(name)}</lang>`;
  }
  // 2) Korrektur für den ganzen Namen (IPA schlägt `say`).
  const full = resolveNameCorrection(normalizeName(name), ipaMap, sayMap);
  if (full) {
    return full.kind === "ipa" ? phonemeSsml(name, full.value) : xmlEscape(full.value);
  }
  // 3) Wortweise — nur wenn mindestens ein Wort dieses Namens einen Treffer hat
  //    (sonst würde die schlechtere wortweise Sprach-Erkennung greifen).
  const stripEnds = (t: string) =>
    t.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
  const tokens = name.split(/(\s+)/);
  const hasHit = tokens.some((tok) => {
    if (!/\S/.test(tok)) return false;
    const key = normalizeName(stripEnds(tok));
    return Boolean(ipaMap?.has(key) || sayMap?.has(key));
  });
  if (hasHit) {
    return tokens
      .map((tok) => {
        if (!/\S/.test(tok)) return tok; // Whitespace unverändert
        const stripped = stripEnds(tok);
        const hit = resolveNameCorrection(normalizeName(stripped), ipaMap, sayMap);
        if (hit?.kind === "ipa") return phonemeSsml(tok, hit.value);
        if (hit?.kind === "say") return xmlEscape(hit.value);
        return langWrapSsml(tok);
      })
      .join("");
  }
  // 4) Reine `<lang>`-Erkennung über den ganzen Namen.
  return langWrapSsml(name);
}

function joinNamesSsml(
  names: string[],
  lang: AnnounceLang,
  ipaMap?: Map<string, string>,
  langMap?: Map<string, string>,
  sayMap?: Map<string, string>,
): string {
  const clean = names.map((n) => n.trim()).filter((n) => n.length > 0);
  if (clean.length === 0) return "";
  if (clean.length === 1) return nameSsml(clean[0], ipaMap, langMap, sayMap);
  const connector = lang === "de" ? " und " : " and ";
  return (
    clean
      .slice(0, -1)
      .map((n) => nameSsml(n, ipaMap, langMap, sayMap))
      .join(", ") +
    connector +
    nameSsml(clean[clean.length - 1], ipaMap, langMap, sayMap)
  );
}

// Baut die ganze Feld-Ansage als EIN SSML für Azure: deutscher/englischer
// Rahmen (Feld/Disziplin/Runde/„gegen") + Namen je in ihrer erkannten Sprache.
export function buildAnnouncementSsml(
  input: AnnounceMatchInput,
  lang: AnnounceLang,
  voice: string,
  ipaMap?: Map<string, string>,
  langMap?: Map<string, string>,
  sayMap?: Map<string, string>,
  /** Tempo 0,5–1,5 wie am Regler; wirkt per `<prosody>` auch bei Azure. */
  rate?: number,
): string {
  const court = xmlEscape(resolveCourtPhrase(input.courtLabel, lang));
  const disc = disciplineSsml(input.discipline, input.className, lang);
  const round = knockoutRoundLabel(input.roundName, lang);
  const versus = lang === "de" ? "gegen" : "versus";
  const teamA = joinNamesSsml(input.teamANames, lang, ipaMap, langMap, sayMap);
  const teamB = joinNamesSsml(input.teamBNames, lang, ipaMap, langMap, sayMap);

  const parts: string[] = [`${court}.`];
  // Dieselben Segmente wie im Web-Speech-Pfad (`scorekeeperCallSegments`),
  // gebaut aus der ROHEN Feld-Phrase und danach escapt — `court` oben ist
  // bereits escapt, das gäbe sonst eine doppelte Maskierung.
  if (input.scorekeeperOnly) {
    const teile = scorekeeperCallSegments(
      resolveCourtPhrase(input.courtLabel, lang),
      input.scorekeeperNames ?? [],
      (input.callStage ?? 1) as 1 | 2 | 3,
      lang,
    ).map(xmlEscape);
    // Nichts zu sagen (nur Leerraum-Namen): leeres SSML statt eines
    // `<speak>`-Rahmens ohne Inhalt — den schickte der Azure-Pfad sonst
    // ab, während der Web-Speech-Pfad sauber schweigt.
    if (teile.length === 0) return "";
    return ssmlDokument(lang, voice, teile, rate);
  }
  // Dieselben Segmente wie im Web-Speech-Pfad (`startPlaySegments`), damit
  // beide Wege Wort für Wort dasselbe sagen. Gebaut wird aus der ROHEN
  // Feld-Phrase und danach escapt — `court` oben ist bereits escapt, das
  // gäbe sonst eine doppelte Maskierung.
  if (input.startPlayOnly) {
    const teile = startPlaySegments(
      resolveCourtPhrase(input.courtLabel, lang),
      lang,
    ).map(xmlEscape);
    return ssmlDokument(lang, voice, teile, rate);
  }
  // Rohe Feld-Phrase für den Feld-Abschluss nach der Besetzung — `court`
  // oben ist schon escapt, die Segmente werden unten einzeln escapt.
  const courtRoh = resolveCourtPhrase(input.courtLabel, lang);
  if (input.officialsOnly) {
    for (const seg of officialSegmentsMitFeld(input, lang, courtRoh)) {
      parts.push(xmlEscape(seg));
    }
    return ssmlDokument(lang, voice, parts, rate);
  }
  if (disc) parts.push(`${disc}.`);
  if (round) parts.push(`${xmlEscape(round)}.`);
  const stageLabel = callStageLabel(input.callStage, lang);
  if (stageLabel) parts.push(`${xmlEscape(stageLabel)}.`);
  if (teamA) parts.push(`${teamA}.`);
  if (teamB) parts.push(`${versus} ${teamB}.`);
  parts.push(`${court}.`);
  const sk = (input.scorekeeperNames ?? [])
    .map((n) => n.trim())
    .filter(Boolean);
  if (sk.length > 0) {
    const label = lang === "de" ? "Tabletbedienung" : "Scoreboard operator";
    parts.push(`${xmlEscape(label)}: ${xmlEscape(sk.join(" / "))}.`);
  }
  // Dieselben Segmente wie im Web-Speech-Pfad (`officialSegments`), damit
  // beide Wege Wort für Wort dasselbe ansagen — inklusive Feld am Schluss.
  for (const seg of officialSegmentsMitFeld(input, lang, courtRoh)) {
    parts.push(xmlEscape(seg));
  }

  return ssmlDokument(lang, voice, parts, rate);
}

// ─── Vorbereiten und Abspielen ───────────────────────────────────────────
//
// Eine Ansage entsteht in zwei Schritten: `prepare*` baut Text, SSML und die
// Gong-Wahl (rein, ohne Ton), `playPrepared` spielt sie ab. Getrennt, weil
// dieselbe fertige Ansage auch an die Ansage-Seiten im Browser geht (Spec
// `ansage-im-browser`): Dort vertont der Kern das SSML, die Seite spielt ab
// — und klingt damit wie der Lautsprecher am Turnier-PC.

/** Eine fertig gebaute Ansage. */
export interface PreparedAnnouncement {
  /** Gong davor: Spielaufruf, Info/Freitext oder keiner. */
  gong: "match" | "info" | null;
  lang: AnnounceLang;
  rate: number;
  voiceURI?: string;
  /** Korrigierter Text in Sprech-Abschnitten (Web Speech, Rückfall). */
  segments: string[];
  /** Azure-SSML — nur, wenn Azure eingerichtet ist. */
  ssml?: string;
}

function gongWahl(
  gong: boolean | undefined,
  kind: "match" | "info",
): PreparedAnnouncement["gong"] {
  return gong === false ? null : kind;
}

/** Baut eine Spiel-/Feld-Ansage (Gong + Feld + Disziplin + Paarung …). */
export function prepareAnnouncement(
  input: AnnounceMatchInput,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): PreparedAnnouncement {
  const enabled = opts.nameOverridesEnabled ?? true;
  let ssml: string | undefined;
  if (opts.azure) {
    // Stimme je Disziplin (optional): Herren-/Damen-Disziplinen können
    // unterschiedliche Stimmen bekommen; sonst die Standard-Stimme.
    const voice = voiceForDiscipline(
      opts.azure.voice,
      opts.azure.disciplineVoices,
      input.discipline,
    );
    // Scheitert der SSML-Bau, bleibt es — wie früher — beim Web-Speech-
    // Weg, sichtbar über den Azure-Hinweis.
    try {
      ssml = buildAnnouncementSsml(
        input,
        lang,
        voice,
        ...ssmlKorrekturen(opts, enabled),
        // Gleiches Standardtempo wie der Web-Speech-Weg (0,8), auch ohne `rate`.
        clampRate(opts.rate),
      );
    } catch (e) {
      reportAzureFallback(e);
    }
  }
  return {
    gong: gongWahl(opts.gong, "match"),
    lang,
    rate: clampRate(opts.rate),
    voiceURI: opts.voiceURI,
    segments: buildAnnouncementSegments(
      input,
      lang,
      opts.nameOverrides,
      enabled,
    ),
    ssml,
  };
}

/** Baut eine Freitext-Ansage (Text 1:1, anderer Gong). `null` bei leerem Text. */
export function prepareFreeText(
  text: string,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): PreparedAnnouncement | null {
  const t = (text || "").trim();
  if (!t) return null;
  let ssml: string | undefined;
  if (opts.azure) {
    ssml = ssmlDokument(lang, opts.azure.voice, [xmlEscape(t)], clampRate(opts.rate));
  }
  return {
    // Freitext = kein Spielaufruf → anderer (aufsteigender) Gong.
    gong: gongWahl(opts.gong, "info"),
    lang,
    rate: clampRate(opts.rate),
    voiceURI: opts.voiceURI,
    segments: [t],
    ssml,
  };
}

/**
 * Nachruf an die Fehlenden einer gerufenen Partie (Meetingpoint, Spec
 * `meetingpoint-spielbereit`): „<Namen>. Bitte zum Meetingpoint in <Halle>."
 * Die Namen kommen fertig vom Turnier-PC (wer fehlt, weiß nur er); die
 * Aussprache-Korrektur greift hier wie bei jedem Aufruf.
 *
 * Mit Meetingpoint-Zusatz (`zusatz`, der einstellbare Satz der
 * Vorbereitungs-Ansage) lautet das Ziel „Bitte in <Halle>. <Zusatz>" — so
 * hören die Fehlenden dieselbe Ortsangabe wie beim Aufruf. Ohne Zusatz
 * bleibt es beim festen „Bitte zum Meetingpoint in <Halle>."
 */
export function prepareMeetingpointMissing(
  names: string[],
  hall: string | undefined,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
  zusatz?: string,
): PreparedAnnouncement | null {
  const liste = (names || []).map((n) => n.trim()).filter(Boolean);
  if (liste.length === 0) return null;
  const enabled = opts.nameOverridesEnabled ?? true;
  const h = opts.hallNennen === false ? "" : (hall || "").trim();
  const z = (zusatz || "").trim();
  const ziel = z
    ? `${h ? (lang === "de" ? `Bitte in ${h}. ` : `Please report to ${h}. `) : ""}${z}`
    : lang === "de"
      ? `Bitte zum Meetingpoint${h ? ` in ${h}` : ""}.`
      : `Please report to the meeting point${h ? ` in ${h}` : ""}.`;
  const namen = joinNames(liste, lang, buildOverrideMap(opts.nameOverrides, enabled), enabled);
  let ssml: string | undefined;
  if (opts.azure) {
    try {
      const namenSsml = joinNamesSsml(
        liste,
        lang,
        ...ssmlKorrekturen(opts, enabled),
      );
      ssml = ssmlDokument(
        lang,
        opts.azure.voice,
        [`${namenSsml}.`, xmlEscape(ziel)],
        clampRate(opts.rate),
      );
    } catch (e) {
      reportAzureFallback(e);
    }
  }
  return {
    gong: gongWahl(opts.gong, "match"),
    lang,
    rate: clampRate(opts.rate),
    voiceURI: opts.voiceURI,
    segments: [`${namen}.`, ziel],
    ssml,
  };
}

/** Baut eine Vorbereitungs-Ansage (ohne Feld, ggf. mit Halle). */
export function preparePreparationAnnouncement(
  input: AnnouncePreparationInput,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): PreparedAnnouncement {
  const enabled = opts.nameOverridesEnabled ?? true;
  // Schalter „Halle in der Ansage nennen": aus → Aufruf ohne „Bitte in …".
  // Hier an der einen Stelle, durch die jeder Vorbereitungs-Aufruf läuft.
  if (opts.hallNennen === false) input = { ...input, hall: undefined };
  let ssml: string | undefined;
  if (opts.azure) {
    const voice = voiceForDiscipline(
      opts.azure.voice,
      opts.azure.disciplineVoices,
      input.discipline,
    );
    // Scheitert der SSML-Bau, bleibt es — wie früher — beim Web-Speech-
    // Weg, sichtbar über den Azure-Hinweis.
    try {
      ssml = buildPreparationSsml(
        input,
        lang,
        voice,
        ...ssmlKorrekturen(opts, enabled),
        // Gleiches Standardtempo wie der Web-Speech-Weg (0,8), auch ohne `rate`.
        clampRate(opts.rate),
      );
    } catch (e) {
      reportAzureFallback(e);
    }
  }
  return {
    gong: gongWahl(opts.gong, "match"),
    lang,
    rate: clampRate(opts.rate),
    voiceURI: opts.voiceURI,
    segments: buildPreparationSegments(
      input,
      lang,
      opts.nameOverrides,
      enabled,
    ),
    ssml,
  };
}

/**
 * Spielt eine fertige Ansage am eigenen Lautsprecher ab: Gong, dann Azure
 * (wenn `synthesize` da ist und SSML gebaut wurde), sonst Web Speech. Strikt
 * nacheinander über die eine Warteschlange. Wirft NICHT bei fehlendem
 * SpeechSynthesis-Support, läuft dann nur als Gong durch.
 */
export function playPrepared(
  p: PreparedAnnouncement,
  azure?: Pick<NonNullable<AnnounceOptions["azure"]>, "synthesize" | "dienst">,
): Promise<void> {
  const synthesize = azure?.synthesize;
  // Gemini, OpenRouter und OpenAI Realtime haben im Kern eine längere harte Frist — die Sicherung folgt ihr.
  const fristMs = vertonungFristMs(dienstArt(azure?.dienst), azure?.dienst);
  return enqueueAnnouncement(async () => {
    // Abgebrochen (Ansagen aus) → nach dem Gong nicht mehr weitersprechen.
    const gen = announceGen;
    if (p.gong) await maybeGong(true, p.gong, gen);
    if (gen !== announceGen) return;
    // Hochwertiger Azure-Weg (ganze Ansage am Stück); bei Fehler → Windows-Stimme.
    if (synthesize && p.ssml) {
      try {
        // Spec `ansage-offline-stimme` K10: Der Kern bricht nach der harten
        // Frist selbst ab; hier nur die Sicherung, falls er nicht antwortet.
        const b64 = await vertonenMitFrist(synthesize(p.ssml), {}, fristMs);
        // Während der Azure-Abfrage abgebrochen → keine Nachzügler.
        if (gen !== announceGen) return;
        await spieleAzure(b64, gen);
        return;
      } catch (e) {
        // Azure aus/Netzfehler/kaputtes Audio → Windows-Stimme unten, aber
        // sichtbar (Banner), damit der Rückfall nicht stumm passiert.
        reportAzureFallback(e);
      }
    }
    if (gen !== announceGen) return;
    await sprich(p.segments, p.lang, p.rate, p.voiceURI);
  });
}

// Spielt Gong + spricht die Ansage. Wirft NICHT bei fehlendem
// SpeechSynthesis-Support, läuft dann nur als Gong durch.
export function playAnnouncement(
  input: AnnounceMatchInput,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): Promise<void> {
  return playPrepared(
    prepareAnnouncement(input, lang, opts),
    opts.azure,
  );
}

// Spielt Gong + spricht einen FREIEN Text (manuelle Ansage). Azure, wenn
// konfiguriert (Text 1:1 in SSML), sonst Web Speech. Strikt sequenziell über
// dieselbe Warteschlange wie die Spiel-Ansagen.
export function playFreeText(
  text: string,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): Promise<void> {
  const p = prepareFreeText(text, lang, opts);
  return p ? playPrepared(p, opts.azure) : Promise.resolve();
}

// Test-Ansage für die Einstellungen — feste Beispieldaten, damit der Klang
// vor dem Turnier prüfbar ist (und der Klick das WebView2-Audio entsperrt).
export async function playTestAnnouncement(
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): Promise<void> {
  await playAnnouncement(
    {
      courtLabel: "2",
      discipline: "mens_doubles",
      // Beispiel-Klasse, damit der Test das neue Format hörbar macht.
      className: "A",
      teamANames: ["Anna Müller", "Bert Klein"],
      teamBNames: ["Clara Wolf", "Dirk Stein"],
    },
    lang,
    opts,
  );
}

// Spricht NUR einen einzelnen Text (Name) – ohne Gong, ohne Feld/Disziplin.
// Für den Test-Knopf je Aussprache-Korrektur in den Einstellungen: man hört
// sofort, wie die eingetragene Ersatz-Schreibweise klingt, und justiert nach.
export function playNameTest(
  text: string,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): Promise<void> {
  // Derselbe Weg wie die echte Ansage — sonst klänge der Test anders.
  return enqueueAnnouncement(() =>
    sprich([text.trim()], lang, clampRate(opts.rate), opts.voiceURI),
  );
}

// Stoppt alle laufenden Ansagen UND verwirft noch wartende — z. B. wenn die
// Ansagen abgeschaltet werden. `announceGen` hochzählen entwertet bereits
// eingereihte Aufgaben (sie werden übersprungen statt noch abgespielt).
export function cancelAnnouncements(): void {
  announceGen++;
  announceQueue = Promise.resolve();
  // Laufendes Azure-Audio stoppen (Pendant zu speechSynthesis.cancel()).
  try {
    activeAzureSrc?.stop();
  } catch {
    /* bereits beendet */
  }
  activeAzureSrc = null;
  if (typeof window.speechSynthesis !== "undefined") {
    window.speechSynthesis.cancel();
  }
  // Ton im Kern stoppen; unter Linux ein No-op.
  void ansageAbbrechen().catch(() => {});
}

// ─── Vorbereitungs-Ansage ────────────────────────────────────────────────
//
// Eigene Variante für „Spiele in Vorbereitung". Anders als die Feld-Ansage
// trägt sie keinen Court — der Aufruf gilt einem Hallen-Display, nicht
// einem Spielfeld. Stattdessen optional die Halle, in die gerufen wurde.

export interface AnnouncePreparationInput {
  /** Disziplin des Matches. */
  discipline: Discipline;
  /** Spieler-Namen Team A (1 bei Einzel, 2 bei Doppel/Mixed). */
  teamANames: string[];
  /** Spieler-Namen Team B. */
  teamBNames: string[];
  /** Halle, in die gerufen wurde (BTP-`Location`-Name). Leer/undefined =
   *  hallenunabhängiger Aufruf (Ein-Hallen-Turnier). */
  hall?: string;
  /** Klassen-Kürzel („A", „B", …) — direkt hinter der Disziplin angesagt. */
  className?: string;
  /** Reine BTP-Runde; wird ab Viertelfinale vor der Paarung mitangesagt. */
  roundName?: string;
  /** Aufruf-Stufe: 1 = erster Aufruf („In Vorbereitung"), 2 = „Zweiter
   *  Aufruf", 3 = „Dritter und letzter Aufruf". Bei 2/3 wird meist nur die
   *  fehlende Partei genannt (teamBNames leer lassen). Default 1. */
  callStage?: 1 | 2 | 3;
  /** Zusatz ganz am Ende, in jeder Stufe — bei eingeschaltetem Meetingpoint
   *  „Bitte zum Meetingpoint gehen." oder der eigene Text der
   *  Turnierleitung (`mpAnsageZusatz`). Leer/undefined = kein Zusatz. */
  meetingpointText?: string;
  /** Schiedsrichter und Aufschlagrichter (ADR 0080) — nur beim
   *  Erst-Aufruf, nach „Bitte in {Halle}." und vor dem Meetingpoint-Zusatz.
   *  Leer/fehlend = nicht ansagen. */
  umpireNames?: string[];
  serviceJudgeNames?: string[];
}

/** Der Meetingpoint-Zusatz in der Ansagesprache aus der Vorbereitungs-Sicht
 *  des Turnier-PCs; `undefined`, wenn der Meetingpoint aus ist oder der Text
 *  leer. */
export function mpAnsageZusatz(
  view: { meetingpoint_ansage?: { de: string; en: string } | null } | null | undefined,
  lang: AnnounceLang,
): string | undefined {
  const z = view?.meetingpoint_ansage;
  const text = (lang === "de" ? z?.de : z?.en)?.trim();
  return text ? text : undefined;
}

// Führt-Präfix je Aufruf-Stufe (an Tilos BTS angelehnt). null = Stufe 1
// (normaler „In Vorbereitung"-Aufruf). Ab Stufe 2 leitet der Text mit
// „Zweiter/Dritter … Aufruf für:" ein, danach folgen die Partei-Namen.
function callStagePrefix(
  stage: 1 | 2 | 3 | undefined,
  lang: AnnounceLang,
): string | null {
  if (stage === 3) {
    return lang === "de"
      ? "Dritter und letzter Aufruf für:"
      : "Third and final call for:";
  }
  if (stage === 2) {
    return lang === "de" ? "Zweiter Aufruf für:" : "Second call for:";
  }
  return null;
}

// Stufen-Label als eigenständiges Ansage-Segment (ohne „für:") für die
// gestaffelte FELD-Ansage: „Zweiter Aufruf." / „Dritter und letzter Aufruf.".
// Stufe 1 (normaler Erstaufruf) → null (kein Zusatz).
function callStageLabel(
  stage: 1 | 2 | 3 | undefined,
  lang: AnnounceLang,
): string | null {
  if (stage === 3) {
    return lang === "de" ? "Dritter und letzter Aufruf" : "Third and final call";
  }
  if (stage === 2) {
    return lang === "de" ? "Zweiter Aufruf" : "Second call";
  }
  return null;
}

// Baut die Vorbereitungs-Ansage als Liste kurzer Segmente: „In
// Vorbereitung" → Disziplin → Paarung → (Halle). Jedes Segment ist eine
// eigene Utterance, das macht natürliche Pausen wie bei der Feld-Ansage.
export function buildPreparationSegments(
  input: AnnouncePreparationInput,
  lang: AnnounceLang,
  nameOverrides?: NameOverride[],
  nameOverridesEnabled = true,
): string[] {
  const overrides = buildOverrideMap(nameOverrides, nameOverridesEnabled);
  const teamA = joinNames(
    input.teamANames,
    lang,
    overrides,
    nameOverridesEnabled,
  );
  const teamB = joinNames(
    input.teamBNames,
    lang,
    overrides,
    nameOverridesEnabled,
  );
  const versus = lang === "de" ? "gegen" : "versus";
  const disc = disciplineSpoken(input.discipline, input.className, lang);
  const round = knockoutRoundLabel(input.roundName, lang);
  const hall = (input.hall || "").trim();
  const zusatz = (input.meetingpointText || "").trim();
  const stagePrefix = callStagePrefix(input.callStage, lang);

  // Wiederholungsaufruf (Stufe 2/3): terse „Zweiter/Dritter Aufruf für:
  // {Partei}. Bitte in {Halle}." — kein „In Vorbereitung", keine Disziplin
  // (wie Tilos gezielter Zweitaufruf; genannt wird nur die fehlende Partei).
  if (stagePrefix) {
    const segments: string[] = [stagePrefix];
    if (teamA && teamB) {
      segments.push(`${teamA}.`);
      segments.push(`${versus} ${teamB}.`);
    } else if (teamA) {
      segments.push(`${teamA}.`);
    }
    if (hall) {
      segments.push(
        lang === "de" ? `Bitte in ${hall}.` : `Please report to ${hall}.`,
      );
    }
    if (zusatz) segments.push(zusatz);
    return segments;
  }

  const segments: string[] = [
    lang === "de" ? "In Vorbereitung." : "Preparation call.",
  ];
  if (disc) segments.push(`${disc}.`);
  if (round) segments.push(`${round}.`);
  // Beide Teams oder nur Team A — ein Solo-„gegen TeamB" ohne Subjekt
  // wäre grammatikalisch kaputt; in dem Fall lieber gar keine Paarung.
  if (teamA && teamB) {
    segments.push(`${teamA}.`);
    segments.push(`${versus} ${teamB}.`);
  } else if (teamA) {
    segments.push(`${teamA}.`);
  }
  if (hall) {
    segments.push(
      lang === "de" ? `Bitte in ${hall}.` : `Please report to ${hall}.`,
    );
  }
  for (const seg of officialSegments(input, lang)) segments.push(seg);
  if (zusatz) segments.push(zusatz);
  return segments;
}

// Vorbereitungs-Ansage als EIN SSML für Azure (Namen je in ihrer Sprache).
export function buildPreparationSsml(
  input: AnnouncePreparationInput,
  lang: AnnounceLang,
  voice: string,
  ipaMap?: Map<string, string>,
  langMap?: Map<string, string>,
  sayMap?: Map<string, string>,
  /** Tempo 0,5–1,5 wie am Regler; wirkt per `<prosody>` auch bei Azure. */
  rate?: number,
): string {
  const disc = disciplineSsml(input.discipline, input.className, lang);
  const round = knockoutRoundLabel(input.roundName, lang);
  const versus = lang === "de" ? "gegen" : "versus";
  const teamA = joinNamesSsml(input.teamANames, lang, ipaMap, langMap, sayMap);
  const teamB = joinNamesSsml(input.teamBNames, lang, ipaMap, langMap, sayMap);
  const hall = xmlEscape((input.hall || "").trim());
  const zusatz = xmlEscape((input.meetingpointText || "").trim());
  const stagePrefix = callStagePrefix(input.callStage, lang);

  let parts: string[];
  if (stagePrefix) {
    // Wiederholungsaufruf (Stufe 2/3) — terse, nur die genannte Partei.
    parts = [xmlEscape(stagePrefix)];
    if (teamA && teamB) {
      parts.push(`${teamA}.`);
      parts.push(`${versus} ${teamB}.`);
    } else if (teamA) {
      parts.push(`${teamA}.`);
    }
    if (hall) {
      parts.push(
        lang === "de" ? `Bitte in ${hall}.` : `Please report to ${hall}.`,
      );
    }
  } else {
    parts = [lang === "de" ? "In Vorbereitung." : "Preparation call."];
    if (disc) parts.push(`${disc}.`);
    if (round) parts.push(`${xmlEscape(round)}.`);
    if (teamA && teamB) {
      parts.push(`${teamA}.`);
      parts.push(`${versus} ${teamB}.`);
    } else if (teamA) {
      parts.push(`${teamA}.`);
    }
    if (hall) {
      parts.push(
        lang === "de" ? `Bitte in ${hall}.` : `Please report to ${hall}.`,
      );
    }
    for (const seg of officialSegments(input, lang)) parts.push(xmlEscape(seg));
  }
  if (zusatz) parts.push(zusatz);
  return ssmlDokument(lang, voice, parts, rate);
}

// Spielt Gong + spricht die Vorbereitungs-Ansage. Wirft NICHT bei
// fehlendem SpeechSynthesis-Support, läuft dann nur als Gong durch.
export function playPreparationAnnouncement(
  input: AnnouncePreparationInput,
  lang: AnnounceLang,
  opts: AnnounceOptions = {},
): Promise<void> {
  return playPrepared(
    preparePreparationAnnouncement(input, lang, opts),
    opts.azure,
  );
}

// Auto-Sprachwahl anhand der Nationalitäten: Englisch, sobald mindestens
// die Hälfte der Spieler international ist (Nationalität gesetzt und
// ≠ GER). Wird von Feld-Ansage und Vorbereitungs-Ansage geteilt.
export function resolveAnnouncementLanguage(
  nationalities: string[],
  mode: AnnounceLanguageMode,
): AnnounceLang {
  if (mode === "de" || mode === "en") return mode;
  if (nationalities.length === 0) return "de";
  const international = nationalities.filter((n) => {
    const code = n.trim().toUpperCase();
    return code !== "" && code !== "GER";
  }).length;
  return international * 2 >= nationalities.length ? "en" : "de";
}
