// Die wählbaren Sprachdienste der Ansage (Spec `ansage-elevenlabs`).
//
// Spiegelt Rust `config::dienst_art`; `scripts/test-sprachdienst.mjs` hält
// beide Listen deckungsgleich. Unbekannte Werte gelten — wie im Kern — als
// Azure, damit Frontend und Kern nie verschiedene Dienste annehmen.

/** Wert → Anzeigename + Anbieter, in der Reihenfolge der Auswahl. */
export const DIENSTE = [
  { wert: "azure", name: "Azure", art: "azure" },
  { wert: "elevenlabs_v2", name: "ElevenLabs v2 (multilingual)", art: "elevenlabs" },
  { wert: "elevenlabs_v3", name: "ElevenLabs v3", art: "elevenlabs" },
  { wert: "elevenlabs_v4", name: "ElevenLabs v4", art: "elevenlabs" },
  { wert: "elevenlabs_flash", name: "ElevenLabs Flash v2.5 (günstiger)", art: "elevenlabs" },
  { wert: "openai", name: "OpenAI (gpt-4o-mini-tts, endet 06.01.2027)", art: "openai" },
  { wert: "openai_realtime", name: "OpenAI Realtime (gpt-realtime-2.1-mini)", art: "openai" },
  { wert: "gemini_38_flash", name: "Gemini 3.8 Flash TTS", art: "gemini" },
  { wert: "gemini_38_lite", name: "Gemini 3.8 Flash-Lite TTS (günstiger)", art: "gemini" },
  // Zusätzlich über OpenRouter (Spec `ansage-openrouter`): ein Schlüssel für
  // alle Modelle. `modell` = OpenRouter-Modell-ID (Spiegel von Rust).
  { wert: "openrouter_eleven_v2", name: "OpenRouter: ElevenLabs v2 (multilingual)", art: "openrouter", modell: "elevenlabs/eleven-multilingual-v2" },
  { wert: "openrouter_eleven_v3", name: "OpenRouter: ElevenLabs v3", art: "openrouter", modell: "elevenlabs/eleven-v3" },
  { wert: "openrouter_eleven_v4", name: "OpenRouter: ElevenLabs v4", art: "openrouter", modell: "elevenlabs/eleven-v4" },
  { wert: "openrouter_eleven_flash", name: "OpenRouter: ElevenLabs Flash v2.5 (günstiger)", art: "openrouter", modell: "elevenlabs/eleven-flash-v2.5" },
  { wert: "openrouter_gemini_38_flash", name: "OpenRouter: Gemini 3.8 Flash TTS", art: "openrouter", modell: "google/gemini-3.8-flash-tts" },
  { wert: "openrouter_gemini_38_lite", name: "OpenRouter: Gemini 3.8 Flash-Lite TTS (günstiger)", art: "openrouter", modell: "google/gemini-3.8-flash-lite-tts" },
  { wert: "openrouter_mai_voice", name: "OpenRouter: Microsoft MAI-Voice 2.1", art: "openrouter", modell: "microsoft/mai-voice-2.1" },
];

/** Alte Werte → Nachfolger (Spiegel von Rust `config::dienst_normalisiert`):
 *  Gemini 2.5 schaltet Google am 17.11.2026 ab. */
const NACHFOLGER = { gemini_flash: "gemini_38_flash", gemini_pro: "gemini_38_flash" };

/** Dienst-Wert mit alten Werten auf ihren Nachfolger gehoben. */
export function dienstNormalisiert(dienst) {
  return NACHFOLGER[dienst] ?? dienst;
}

/** Anbieter zu einem `dienst`-Wert; unbekannt/leer → "azure". */
export function dienstArt(dienst) {
  const w = dienstNormalisiert(dienst);
  return DIENSTE.find((d) => d.wert === w)?.art ?? "azure";
}

/** Anzeigename; unbekannt → "Azure". */
export function dienstName(dienst) {
  const w = dienstNormalisiert(dienst);
  return DIENSTE.find((d) => d.wert === w)?.name ?? "Azure";
}

/** Schlüssel-Feld der Config je Anbieter. */
const SCHLUESSEL = {
  elevenlabs: "elevenlabs_key",
  openai: "openai_key",
  gemini: "gemini_key",
  openrouter: "openrouter_key",
};

/**
 * Modell-Familie eines OpenRouter-Dienstes (`elevenlabs` | `google` |
 * `microsoft`), sonst "". Spiegel von Rust `config::openrouter_familie`;
 * Schlüssel von `openrouter_voices`.
 */
export function openrouterFamilie(dienst) {
  const w = dienstNormalisiert(dienst);
  const m = DIENSTE.find((d) => d.wert === w)?.modell ?? "";
  return m.split("/")[0] ?? "";
}

/**
 * Ist ein Dienst gerade wählbar? Nur OpenRouter-Dienste können ausfallen:
 * Fehlt ihr Modell in der Liste `verfuegbar` (IDs von OpenRouter), ist er es
 * nicht. `verfuegbar` null/undefined (Liste nicht abrufbar) → alles wählbar.
 */
export function dienstVerfuegbar(dienst, verfuegbar) {
  const w = dienstNormalisiert(dienst);
  const d = DIENSTE.find((x) => x.wert === w);
  if (!d || d.art !== "openrouter" || !Array.isArray(verfuegbar)) return true;
  return verfuegbar.includes(d.modell);
}

/**
 * Ist der GEWÄHLTE Dienst vollständig eingerichtet? Spiegel von Rust
 * `AzureTtsConfig::vollstaendig`; `enabled` gilt für alle Dienste.
 */
export function cloudStimmeVollstaendig(az) {
  if (!az || !az.enabled) return false;
  const art = dienstArt(az.dienst);
  if (art === "azure") return Boolean(az.key?.trim() && az.region?.trim());
  return Boolean(az[SCHLUESSEL[art]]?.trim());
}
