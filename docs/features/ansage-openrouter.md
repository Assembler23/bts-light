# Spec: OpenRouter als zusätzlicher Sprachdienst der Ansage

Stand: 30.11.2026 · Status: **umgesetzt im PR, Review und Freigabe durch Tilo offen**

Erweitert [ansage-elevenlabs.md](ansage-elevenlabs.md). Die dortigen Regeln
(Namen roh, eigene Korrekturen, Ausweichweg, Cache, Vererbung) gelten
unverändert. Diese Spec beschreibt nur, was OpenRouter zusätzlich braucht.

## Ziel

Die Turnierleitung soll mit **einem** OpenRouter-Schlüssel mehrere
Sprachmodelle nutzen können, statt für jeden Anbieter ein eigenes Konto
anzulegen. Drei Fragen soll das beantworten:

1. **Latenz:** Wie schnell kommt eine Ansage über OpenRouter, verglichen mit
   dem direkten Zugang?
2. **Kosten:** Alle Gebühren laufen an einer Stelle auf (OpenRouter-Konto)
   und lassen sich dort auswerten. Kommt das günstiger?
3. **Hörtest:** Weitere Modelle ausprobieren, ohne ein weiteres Konto
   anzulegen. Zuerst Microsoft MAI-Voice, das deutsche Stimmen hat.

## Harte Bedingung

**OpenRouter ist nur eine zusätzliche Option.** Bestehende Dienste, Werte,
Schlüssel und Voreinstellungen bleiben unverändert. Standard bleibt Azure.
Ein OpenRouter-Schlüssel macht keinen direkten Dienst vollständig, und ein
direkter Schlüssel macht keinen OpenRouter-Dienst vollständig.

## Entscheidungen

| # | Frage | Entscheidung |
|---|---|---|
| O1 | Wie wählt man es? | Weitere Einträge in der vorhandenen Auswahl **Sprachdienst**, alle mit dem Präfix „OpenRouter:". Werte `openrouter_eleven_v2`/`_v3`/`_v4`/`_flash`, `openrouter_gemini_38_flash`/`_lite`, `openrouter_mai_voice`. Keine freie Modell-Eingabe: Jedes Modell braucht eigene Parameter (siehe O4). |
| O2 | Welche Modelle? | Die OpenRouter-Gegenstücke der direkten Dienste (ElevenLabs v2, v3, v4, Flash v2.5 sowie Gemini 3.8 Flash und Flash-Lite) und dazu **Microsoft MAI-Voice 2.1** mit deutschen Stimmen. OpenAI `gpt-4o-mini-tts` und Azure gibt es bei OpenRouter nicht (Abfrage der Modell-Liste vom 30.11.2026). Fish Audio und Voxtral sind bewusst nicht dabei: Fish Audio veröffentlicht keine Stimmenliste, Voxtral hat keine deutsche Stimme. |
| O3 | Schlüssel und Stimme | Ein Feld `openrouter_key`. Die Stimme wird **je Modell-Familie** in `openrouter_voices` abgelegt (`elevenlabs` → „sarah", `google` → „Kore", `microsoft` → „de-DE-Mia:MAI-Voice-2.1"). Fehlt ein Eintrag, gilt die Voreinstellung der Familie. Grund: Die Stimmen der Anbieter passen nicht untereinander, und ein Wechsel zwischen den Familien soll keine ungültige Stimme hinterlassen. |
| O4 | Parameter je Familie | ElevenLabs: `speed` auf 0,7–1,2 begrenzt, bei v4 gar nicht gesendet (OpenRouter führt ihn dort nicht). MAI-Voice: `speed` auf 0,5–2,0 begrenzt. Gemini: immer `wav` (kein MP3 bei OpenRouter), Ton und Tempo als `instructions` mit demselben Text wie beim direkten Gemini-Zugang. Pausen werden bei allen Modellen als Satzpunkt gesetzt. |
| O5 | Frist | Die harte Frist ist bei OpenRouter für **alle** Modelle die lange Gemini-Frist (10 s statt 4 s, Frontend 10,5 s). Durch den Umweg soll ein Hörtest nicht zu früh auf die Ersatzstimme springen. Wenn die Messung zeigt, dass ElevenLabs über OpenRouter unter 4 s bleibt, kann die Frist wieder kürzer werden. |
| O6 | Kosten auswerten | Der vorhandene Zeichenzähler zählt je Dienst-Wert, OpenRouter erscheint also getrennt. Die tatsächlichen Kosten stehen im OpenRouter-Konto (Activity, je Schlüssel). Laut OpenRouter gibt es keinen Aufschlag auf den Anbieterpreis. Bewusst nicht gebaut: das Abfragen der Kosten je Anfrage über die Generations-API. |
| O7 | Datenschutz | Spielernamen gehen an OpenRouter (USA) und von dort an den Anbieter des Modells, wie bei den direkten Diensten erst nach aktiver Auswahl. Im Hinweis steht, dass man im OpenRouter-Konto Anbieter ausschließen kann, die Eingaben speichern. Die App setzt kein `provider.data_collection: "deny"`, weil ungeprüft ist, ob die Modelle dann noch erreichbar sind (siehe Offen). |
| O8 | Vererbung an ferne Hallen | `AzureTtsShare` bekommt `openrouter_key` und `openrouter_voices` (beide `serde(default)`). Gesendet werden sie nur, wenn ein OpenRouter-Dienst gewählt ist (`azure_share_aus`). Ein alter Slave oder ein alter Relay kennt die Felder nicht, dann spricht der Slave mit seiner Ersatzstimme. |
| O9 | Export | `identity_bundle` leert `openrouter_key` wie die übrigen Schlüssel, und `apply_imported_identity` behält den Schlüssel des PCs. |

## Umsetzung

- `src-tauri/src/openrouter_tts.rs` (neu): `vertonen`/`aus_cache` nach dem
  Muster von `openai_tts.rs`; `POST https://openrouter.ai/api/v1/audio/speech`,
  Bearer-Schlüssel, Antwort als rohe Audio-Bytes. Der Request-Körper kommt
  aus der reinen Funktion `anfrage` (getestet). Der Cache-Schlüssel ist
  `openrouter|<Sprache>|<Körper>` und enthält nie den API-Schlüssel. Er
  kollidiert also nicht mit dem direkten Zugang.
- `config.rs`: `DienstArt::OpenRouter(modell)`, die sieben Werte in `DIENSTE`
  und `dienst_art`, Felder `openrouter_key`/`openrouter_voices`,
  `openrouter_familie`, `openrouter_standard_stimme`.
- `commands.rs`: `TtsZiel::OpenRouter` mit allen Armen, `tts_ziel` mit
  OpenRouter-Zugang, Export und Import, Frist (O5).
- `relay-proto` `AzureTtsShare` und `relay_client.rs` `azure_share_aus` (O8).
- Frontend: `io/sprachdienst.mjs` (Liste mit `modell`, `openrouterFamilie`,
  Schlüsselfeld), `io/tonWeg.mjs` (Frist), `AnnounceSettings.tsx` (Schlüssel,
  Stimmen je Familie, Hinweise), `types.ts`.
- `release/datenformat.json`: neuer Abdruck. Die Grenze bleibt, weil ältere
  Versionen einen unbekannten Dienst als Azure lesen.

## Akzeptanzkriterien

1. Ohne Eingriff ändert sich nichts: Standard Azure, alle bisherigen Werte und
   Schlüssel wirken wie vorher (Tests `altes_azure_json_ohne_dienst_bleibt_azure`,
   `alte_config_ohne_openrouter_felder_bleibt_lesbar`).
2. Ein OpenRouter-Dienst ist nur mit `openrouter_key` vollständig, ein
   direkter Dienst nie durch ihn (Rust `openrouter_schluessel_ist_getrennt_von_den_direkten`,
   JS `test-sprachdienst.mjs`).
3. Die Modell-IDs in JS und Rust sind deckungsgleich (Drift-Test).
4. Der Request je Familie enthält nur die dokumentierten Parameter (Tests in
   `openrouter_tts.rs`).
5. Der Schlüssel taucht weder im Identitäts-Export noch im Seiten-Feed auf, und
   die Share trägt ihn nur bei gewähltem OpenRouter-Dienst.
6. Bei einem Fehler (falscher Schlüssel, kein Guthaben, offline) spricht die
   Ersatzstimme, der Banner nennt den Grund, und „Dienste prüfen" ordnet ihn ein.
7. „Dienste prüfen" zeigt je OpenRouter-Modell Erfolg und Antwortzeit. Das ist
   der Latenzvergleich zum direkten Zugang.

## Offen (mit echtem Schlüssel prüfen)

Messwerkzeug: `OPENROUTER_TEST_KEY=… cargo test --lib openrouter_echt -- --ignored --nocapture`
vertont eine Probe mit jedem Modell in MP3 und WAV und druckt die Dauer.

- **Nie gegen den echten Dienst gelaufen.** Modell-IDs, Stimmennamen und
  Parameter stammen von den OpenRouter-Modellseiten (30.11.2026).
- **PCM-Abtastrate** für „Ansage in Teilen" (ElevenLabs, MAI). Angenommen sind
  24 kHz wie bei OpenAI. Stimmt das nicht, klingen die Teile zu hoch oder zu
  tief.
- Ob die **eigenen ElevenLabs-Stimmen-IDs** über OpenRouter gehen. Die Auswahl
  bietet nur die Namen der OpenRouter-Liste an, eine ID lässt sich über
  „Andere Stimme …" ausprobieren.
- Ob `provider.data_collection: "deny"` die Modelle erreichbar lässt. Falls ja,
  könnte die App es fest mitsenden.
- Latenz und Kosten je Turniertag im Vergleich zum direkten Zugang.

## Nicht im Umfang

Freie Modell-Eingabe, Kostenabfrage je Anfrage, eigene Stimmen je Disziplin,
Stimmen-Klonen und ein automatischer Wechsel auf den direkten Zugang bei einer
OpenRouter-Störung.
