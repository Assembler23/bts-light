// Tests für src/io/sprachdienst.mjs + Drift gegen Rust `config::dienst_art`.
// Aufruf: node scripts/test-sprachdienst.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  DIENSTE,
  cloudStimmeVollstaendig,
  dienstArt,
  dienstName,
  dienstNormalisiert,
  dienstVerfuegbar,
  openrouterFamilie,
} from "../src/io/sprachdienst.mjs";

let n = 0;
function pruefe(name, f) {
  f();
  n++;
  console.log("✓", name);
}

pruefe("unbekannt und leer gelten als Azure", () => {
  assert.equal(dienstArt(undefined), "azure");
  assert.equal(dienstArt(""), "azure");
  assert.equal(dienstArt("elevenlabs_v9"), "azure");
  assert.equal(dienstName("quatsch"), "Azure");
});

pruefe("Anbieter je Wert", () => {
  assert.equal(dienstArt("elevenlabs_flash"), "elevenlabs");
  assert.equal(dienstArt("openai"), "openai");
  assert.equal(dienstArt("gemini_38_lite"), "gemini");
});

pruefe("vollständig nur mit dem Schlüssel des gewählten Dienstes", () => {
  const az = { enabled: true, key: "a", region: "we", dienst: "azure" };
  assert.equal(cloudStimmeVollstaendig(az), true);
  assert.equal(cloudStimmeVollstaendig({ ...az, dienst: "openai" }), false);
  assert.equal(cloudStimmeVollstaendig({ ...az, dienst: "openai", openai_key: "x" }), true);
  assert.equal(cloudStimmeVollstaendig({ ...az, dienst: "gemini_38_flash", gemini_key: " " }), false);
  assert.equal(cloudStimmeVollstaendig({ ...az, enabled: false }), false);
});

pruefe("alte Gemini-Werte landen wie im Kern bei 3.8 Flash", () => {
  assert.equal(dienstNormalisiert("gemini_flash"), "gemini_38_flash");
  assert.equal(dienstNormalisiert("gemini_pro"), "gemini_38_flash");
  assert.equal(dienstNormalisiert("openai"), "openai");
  assert.equal(dienstArt("gemini_pro"), "gemini");
  assert.equal(dienstName("gemini_flash"), "Gemini 3.8 Flash TTS");
  const rs = readFileSync(new URL("../src-tauri/src/config.rs", import.meta.url), "utf8");
  assert.ok(
    rs.includes('"gemini_flash" | "gemini_pro" => "gemini_38_flash"'),
    "Rust dienst_normalisiert weicht ab",
  );
});

pruefe("Liste deckt sich mit Rust dienst_art", () => {
  const rs = readFileSync(new URL("../src-tauri/src/config.rs", import.meta.url), "utf8");
  const a = rs.indexOf("pub fn dienst_art");
  const block = rs.slice(a, rs.indexOf("\n}\n", a));
  const rust = [...block.matchAll(/"([a-z0-9_]+)" => DienstArt::(\w+)/g)].map(
    ([, wert, art]) => [wert, art.toLowerCase()],
  );
  assert.ok(rust.length >= 7, "Rust-Liste nicht gefunden");
  const js = DIENSTE.filter((d) => d.wert !== "azure").map((d) => [d.wert, d.art]);
  assert.deepEqual(js, rust);
});

pruefe("OpenRouter braucht nur den OpenRouter-Schlüssel", () => {
  const az = { enabled: true, dienst: "openrouter_eleven_v3", elevenlabs_key: "el" };
  assert.equal(dienstArt(az.dienst), "openrouter");
  assert.equal(cloudStimmeVollstaendig(az), false);
  assert.equal(cloudStimmeVollstaendig({ ...az, openrouter_key: "or" }), true);
  // Umgekehrt macht der OpenRouter-Schlüssel ElevenLabs direkt nicht vollständig.
  assert.equal(cloudStimmeVollstaendig({ enabled: true, dienst: "elevenlabs_v3", openrouter_key: "or" }), false);
});

pruefe("OpenRouter-Familie je Dienst", () => {
  assert.equal(openrouterFamilie("openrouter_eleven_flash"), "elevenlabs");
  assert.equal(openrouterFamilie("openrouter_gemini_38_lite"), "google");
  assert.equal(openrouterFamilie("openrouter_mai_voice"), "microsoft");
  assert.equal(openrouterFamilie("elevenlabs_v3"), "");
  assert.equal(openrouterFamilie(undefined), "");
});

pruefe("OpenRouter-Modelle decken sich mit Rust dienst_art", () => {
  const rs = readFileSync(new URL("../src-tauri/src/config.rs", import.meta.url), "utf8");
  const rust = Object.fromEntries(
    [...rs.matchAll(/"(openrouter_[a-z0-9_]+)" => DienstArt::OpenRouter\("([^"]+)"\)/g)].map(
      ([, wert, modell]) => [wert, modell],
    ),
  );
  const js = Object.fromEntries(
    DIENSTE.filter((d) => d.art === "openrouter").map((d) => [d.wert, d.modell]),
  );
  assert.ok(Object.keys(rust).length >= 7, "Rust-Liste nicht gefunden");
  assert.deepEqual(js, rust);
});

pruefe("erste Stimme je OpenRouter-Familie = Rust-Voreinstellung", () => {
  const tsx = readFileSync(new URL("../src/components/AnnounceSettings.tsx", import.meta.url), "utf8");
  const rs = readFileSync(new URL("../src-tauri/src/config.rs", import.meta.url), "utf8");
  const erste = (familie) => {
    const m = tsx.match(new RegExp(`\\n  ${familie}: \\[\\s*\\["([^"]+)"`));
    return m?.[1];
  };
  const rust = (familie) => rs.match(new RegExp(`"${familie}" => "([^"]+)"`))?.[1];
  assert.equal(erste("elevenlabs"), rust("elevenlabs"));
  assert.equal(erste("microsoft"), rust("microsoft"));
  // Google nutzt die Gemini-Liste, deren erste Stimme „Kore" ist.
  assert.ok(tsx.includes("google: ANBIETER.gemini.stimmen"));
  assert.ok(rs.includes('"google" => GEMINI_STANDARD_STIMME'));
  assert.ok(rs.includes('pub const GEMINI_STANDARD_STIMME: &str = "Kore";'));
});

pruefe("nur verfügbare OpenRouter-Modelle sind wählbar", () => {
  const liste = ["elevenlabs/eleven-v3", "google/gemini-3.8-flash-tts"];
  assert.equal(dienstVerfuegbar("openrouter_eleven_v3", liste), true);
  assert.equal(dienstVerfuegbar("openrouter_eleven_v4", liste), false);
  // Liste unbekannt (offline) → nichts sperren.
  assert.equal(dienstVerfuegbar("openrouter_eleven_v4", null), true);
  // Direkte Dienste hängen nie an der OpenRouter-Liste.
  assert.equal(dienstVerfuegbar("elevenlabs_v4", liste), true);
  assert.equal(dienstVerfuegbar("azure", []), true);
});

console.log(`Alle ${n} grün.`);
