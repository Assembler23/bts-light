// OpenRouter (`/api/v1/audio/speech`) als zusätzlicher Sprachdienst der
// Ansage (Spec `ansage-openrouter`). Ein Schlüssel für mehrere Modelle; die
// direkten Dienste (ElevenLabs, OpenAI, Gemini) bleiben unverändert daneben.
//
// Die Schnittstelle ist OpenAI-kompatibel: `model`, `input`, `voice`,
// `response_format`, dazu je Modell `speed` oder `instructions`. Was ein
// Modell versteht, steht auf seiner OpenRouter-Seite; ein unbekannter
// Parameter kann einen 400 auslösen, deshalb schickt `anfrage` je Familie
// nur das Dokumentierte (Stand 30.11.2026).

use crate::config::openrouter_familie;
use crate::tts_text::netz::{self, TtsFehler};
use crate::tts_text::{ssml_zu_text, Format, Pausen, TtsText};
use std::path::Path;

/// Host des Dienstes — zugleich der Schlüssel des Ausfall-Merkers.
pub const HOST: &str = "openrouter.ai";

/// Gesamtfrist der einzelnen Anfrage. Im Ansage-Weg greift vorher die harte
/// Frist des Kerns.
const ANFRAGE_FRIST: std::time::Duration = std::time::Duration::from_secs(20);

/// Liefert das Modell immer WAV? (Gemini kennt laut OpenRouter nur `pcm` und
/// `wav`, kein MP3.)
fn immer_wav(modell: &str) -> bool {
    openrouter_familie(modell) == "google"
}

/// Tempo-Spanne, die das Modell annimmt; `None` = kein `speed` senden.
/// ElevenLabs v4 nennt auf OpenRouter keinen `speed`-Parameter.
fn tempo_spanne(modell: &str) -> Option<(f32, f32)> {
    match openrouter_familie(modell) {
        "elevenlabs" if modell != "elevenlabs/eleven-v4" => Some((0.7, 1.2)),
        "microsoft" => Some((0.5, 2.0)),
        _ => None,
    }
}

/// Request-Körper. Rein & testbar.
fn anfrage(modell: &str, voice: &str, t: &TtsText, format: Format) -> serde_json::Value {
    let mut body = serde_json::json!({
        "model": modell,
        "voice": voice,
        "input": t.text,
        // `pcm` = rohes 16-bit-PCM; wird unten zu WAV.
        "response_format": if immer_wav(modell) {
            "wav"
        } else {
            match format {
                Format::Mp3 => "mp3",
                Format::Wav24 => "pcm",
            }
        },
        // Datenschutz: nur Anbieter, die Eingaben (die Spielernamen) weder
        // speichern noch auswerten. Gemessen 30.11.2026: alle Modelle der
        // Auswahl bleiben damit erreichbar.
        "provider": { "data_collection": "deny" },
    });
    if let Some((min, max)) = tempo_spanne(modell) {
        body["speed"] = serde_json::json!(t.speed.clamp(min, max));
    }
    if immer_wav(modell) {
        // Gemini liest den Text wörtlich vor; Ton und Tempo gehören in die
        // Anweisung — dieselbe wie beim direkten Gemini-Zugang.
        body["instructions"] = serde_json::json!(crate::gemini_tts::stil(t));
    }
    body
}

fn cache_schluessel(voice: &str, modell: &str, t: &TtsText, format: Format) -> String {
    let body = anfrage(modell, voice, t, format);
    // Der Körper enthält Modell, Stimme, Text, Tempo und Format — genau das,
    // was das Audio bestimmt. Den Schlüssel nie.
    format!("openrouter|{}|{body}", t.sprache)
}

/// Stimmen-Namen bei OpenRouter enthalten auch `-`, `:` und `.`
/// („de-DE-Mia:MAI-Voice-2.1"); sie landen nur im JSON-Körper.
pub fn stimme_gueltig(voice: &str) -> bool {
    !voice.is_empty()
        && voice.len() <= 64
        && voice
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '.' | '_'))
}

/// MIME-Typ des Audios, das [`vertonen`] für dieses Modell liefert.
pub fn mime_fuer(modell: &str, format: Format) -> &'static str {
    if immer_wav(modell) {
        return "audio/wav";
    }
    match format {
        Format::Mp3 => "audio/mpeg",
        Format::Wav24 => "audio/wav",
    }
}

/// Nur der Blick in den Plattencache, ohne Netz — für die Ansage bei
/// gesetztem Ausfall-Merker.
pub fn aus_cache(
    voice: &str,
    modell: &str,
    ssml: &str,
    cache_dir: &Path,
    format: Format,
) -> Option<Vec<u8>> {
    let t = ssml_zu_text(ssml, Pausen::Satzzeichen);
    netz::cache_holen(cache_dir, &cache_schluessel(voice, modell, &t, format))
}

/// Antwort-Bytes → Audio im erwarteten Format. `content_type` ist der
/// Header der Antwort (bei PCM z. B. `audio/pcm;rate=24000`). Rein & testbar.
fn audio_aus_antwort(
    modell: &str,
    format: Format,
    content_type: &str,
    bytes: Vec<u8>,
) -> Result<Vec<u8>, TtsFehler> {
    if bytes.is_empty() {
        return Err(TtsFehler::inhalt("OpenRouter lieferte leeres Audio"));
    }
    if immer_wav(modell) {
        if bytes.starts_with(b"RIFF") {
            if bytes.len() <= 44 {
                return Err(TtsFehler::inhalt("OpenRouter lieferte leeres Audio"));
            }
            return Ok(bytes);
        }
        // Kommt doch rohes PCM, wird es WAV (Gemini: 24 kHz).
        return Ok(crate::tts_teile::wav_aus_pcm16(
            &bytes,
            crate::tts_teile::RATE,
        ));
    }
    match format {
        Format::Mp3 => Ok(bytes),
        // Gemessen 30.11.2026: OpenRouter liefert PCM mit 24 kHz und sagt das
        // im Header. Die Teile einer Ansage müssen dieselbe Rate haben; eine
        // andere klänge zu hoch oder zu tief — dann lieber die Ersatzstimme.
        Format::Wav24 => {
            let rate = crate::gemini_tts::rate_aus_mime(content_type);
            if rate != crate::tts_teile::RATE {
                return Err(TtsFehler::inhalt(format!(
                    "OpenRouter lieferte PCM mit {rate} Hz statt {} Hz",
                    crate::tts_teile::RATE
                )));
            }
            Ok(crate::tts_teile::wav_aus_pcm16(&bytes, rate))
        }
    }
}

/// Vertont; mit `cache_dir` über den Plattencache, ohne nur im Speicher.
pub async fn vertonen(
    key: &str,
    voice: &str,
    modell: &str,
    ssml: &str,
    cache_dir: Option<&Path>,
    format: Format,
) -> Result<(Vec<u8>, bool), TtsFehler> {
    let t = ssml_zu_text(ssml, Pausen::Satzzeichen);
    let schluessel = cache_schluessel(voice, modell, &t, format);
    if let Some(bytes) = cache_dir.and_then(|d| netz::cache_holen(d, &schluessel)) {
        return Ok((bytes, true));
    }
    if !stimme_gueltig(voice) {
        return Err(TtsFehler::inhalt("OpenRouter: ungültige Stimme"));
    }
    if t.text.is_empty() {
        return Err(TtsFehler::inhalt("OpenRouter: leerer Ansagetext"));
    }
    let resp = netz::client()?
        .post(format!("https://{HOST}/api/v1/audio/speech"))
        .timeout(ANFRAGE_FRIST)
        .bearer_auth(key)
        // Kennzeichnung der App bei OpenRouter (optional, ohne Personenbezug).
        .header("X-Title", "bts-light")
        .header("User-Agent", "bts-light")
        .json(&anfrage(modell, voice, &t, format))
        .send()
        .await
        .map_err(|e| TtsFehler::anfrage("OpenRouter", "OpenRouter-Anfrage", &e))?;
    if !resp.status().is_success() {
        return Err(netz::status_fehler("OpenRouter", resp).await);
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| TtsFehler::antwort("OpenRouter", "OpenRouter-Antwort", &e))?
        .to_vec();
    let bytes = audio_aus_antwort(modell, format, &content_type, bytes)?;
    if let Some(d) = cache_dir {
        netz::cache_ablegen(d, &schluessel, &bytes);
    }
    Ok((bytes, false))
}

/// Öffentliche Liste der Sprachmodelle bei OpenRouter (ohne Schlüssel).
const MODELLE_URL: &str = "https://openrouter.ai/api/v1/models?output_modalities=speech";

/// Modell-IDs aus der Antwort der Modell-Liste (`data[].id`). Rein & testbar.
fn modelle_aus_liste(json: &serde_json::Value) -> Vec<String> {
    json["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().map(str::to_string))
        .collect()
}

/// Welche Sprachmodelle bietet OpenRouter gerade an? Kostenlos und ohne
/// Schlüssel; die Auswahl graut damit Modelle aus, die es nicht mehr gibt.
/// Fehler (offline) → `Err`; dann bleibt die Auswahl unverändert.
pub async fn verfuegbare_modelle() -> Result<Vec<String>, TtsFehler> {
    let resp = netz::client()?
        .get(MODELLE_URL)
        .timeout(std::time::Duration::from_secs(5))
        .header("User-Agent", "bts-light")
        .send()
        .await
        .map_err(|e| TtsFehler::anfrage("OpenRouter", "OpenRouter-Modellliste", &e))?;
    if !resp.status().is_success() {
        return Err(netz::status_fehler("OpenRouter", resp).await);
    }
    let roh = resp
        .bytes()
        .await
        .map_err(|e| TtsFehler::antwort("OpenRouter", "OpenRouter-Modellliste", &e))?;
    let json: serde_json::Value = serde_json::from_slice(&roh)
        .map_err(|_| TtsFehler::inhalt("OpenRouter: Modellliste nicht lesbar"))?;
    let liste = modelle_aus_liste(&json);
    if liste.is_empty() {
        // Eine leere Liste ist eher ein Fehler der Schnittstelle als „alles
        // weg" — dann lieber nichts ausgrauen.
        return Err(TtsFehler::inhalt("OpenRouter: leere Modellliste"));
    }
    Ok(liste)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modellliste_liest_die_ids() {
        let j = serde_json::json!({ "data": [
            { "id": "elevenlabs/eleven-v3", "name": "x" },
            { "name": "ohne id" },
            { "id": "google/gemini-3.8-flash-tts" }
        ]});
        assert_eq!(
            modelle_aus_liste(&j),
            ["elevenlabs/eleven-v3", "google/gemini-3.8-flash-tts"]
        );
        assert!(modelle_aus_liste(&serde_json::json!({})).is_empty());
    }

    fn t(speed: f32) -> TtsText {
        TtsText {
            text: "Feld 3. Anna gegen Bo.".into(),
            speed,
            sprache: "de",
        }
    }

    #[test]
    fn elevenlabs_bekommt_mp3_und_begrenztes_tempo() {
        let a = anfrage("elevenlabs/eleven-v3", "sarah", &t(0.5), Format::Mp3);
        assert_eq!(a["model"], "elevenlabs/eleven-v3");
        assert_eq!(a["voice"], "sarah");
        assert_eq!(a["input"], "Feld 3. Anna gegen Bo.");
        assert_eq!(a["response_format"], "mp3");
        assert_eq!(a["speed"].as_f64().unwrap() as f32, 0.7);
        assert!(a.get("instructions").is_none());
    }

    #[test]
    fn jede_anfrage_verbietet_datensammlung() {
        for m in [
            "elevenlabs/eleven-v3",
            "google/gemini-3.8-flash-tts",
            "microsoft/mai-voice-2.1",
        ] {
            let a = anfrage(m, "x", &t(1.0), Format::Mp3);
            assert_eq!(a["provider"]["data_collection"], "deny", "{m}");
        }
    }

    #[test]
    fn eleven_v4_bekommt_kein_tempo() {
        let a = anfrage("elevenlabs/eleven-v4", "sarah", &t(0.8), Format::Mp3);
        assert!(a.get("speed").is_none());
        assert_eq!(mime_fuer("elevenlabs/eleven-v4", Format::Mp3), "audio/mpeg");
        assert_eq!(
            mime_fuer("elevenlabs/eleven-v4", Format::Wav24),
            "audio/wav"
        );
    }

    #[test]
    fn v2_und_flash_bekommen_das_tempo_begrenzt() {
        for m in [
            "elevenlabs/eleven-multilingual-v2",
            "elevenlabs/eleven-flash-v2.5",
        ] {
            let a = anfrage(m, "sarah", &t(1.5), Format::Mp3);
            assert_eq!(a["speed"].as_f64().unwrap() as f32, 1.2, "{m}");
            assert_eq!(a["response_format"], "mp3");
        }
    }

    #[test]
    fn mai_tempo_wird_auf_seine_spanne_begrenzt() {
        let m = "microsoft/mai-voice-2.1";
        let v = "de-DE-Mia:MAI-Voice-2.1";
        assert_eq!(
            anfrage(m, v, &t(0.2), Format::Mp3)["speed"]
                .as_f64()
                .unwrap() as f32,
            0.5
        );
        assert_eq!(
            anfrage(m, v, &t(3.0), Format::Mp3)["speed"]
                .as_f64()
                .unwrap() as f32,
            2.0
        );
        assert_eq!(
            anfrage(m, v, &t(0.8), Format::Mp3)["speed"]
                .as_f64()
                .unwrap() as f32,
            0.8
        );
    }

    /// `aus_cache` findet, was `vertonen` abgelegt hätte (gleicher Schlüssel).
    #[test]
    fn plattencache_findet_den_eintrag_wieder() {
        let dir = tempfile::tempdir().unwrap();
        let ssml =
            r#"<speak version="1.0" xml:lang="de-DE"><voice name="x">Feld 3</voice></speak>"#;
        let m = "elevenlabs/eleven-v3";
        let tt = ssml_zu_text(ssml, Pausen::Satzzeichen);
        netz::cache_ablegen(
            dir.path(),
            &cache_schluessel("sarah", m, &tt, Format::Mp3),
            b"mp3",
        );
        assert_eq!(
            aus_cache("sarah", m, ssml, dir.path(), Format::Mp3).as_deref(),
            Some(&b"mp3"[..])
        );
        assert!(aus_cache("george", m, ssml, dir.path(), Format::Mp3).is_none());
        assert!(aus_cache("sarah", m, ssml, dir.path(), Format::Wav24).is_none());
    }

    #[test]
    fn gemini_bekommt_immer_wav_und_die_anweisung_statt_tempo() {
        for f in [Format::Mp3, Format::Wav24] {
            let a = anfrage("google/gemini-3.8-flash-tts", "Kore", &t(0.8), f);
            assert_eq!(a["response_format"], "wav");
            assert!(a.get("speed").is_none());
            let s = a["instructions"].as_str().unwrap();
            assert!(s.contains("German") && s.contains("slowly"), "{s}");
            // Der Text bleibt wörtlich — keine Anweisung darin.
            assert_eq!(a["input"], "Feld 3. Anna gegen Bo.");
        }
        assert_eq!(
            mime_fuer("google/gemini-3.8-flash-tts", Format::Mp3),
            "audio/wav"
        );
    }

    #[test]
    fn teile_fragen_pcm_an() {
        let a = anfrage(
            "microsoft/mai-voice-2.1",
            "de-DE-Mia:MAI-Voice-2.1",
            &t(1.0),
            Format::Wav24,
        );
        assert_eq!(a["response_format"], "pcm");
        assert_eq!(a["speed"].as_f64().unwrap() as f32, 1.0);
        assert_eq!(
            mime_fuer("microsoft/mai-voice-2.1", Format::Wav24),
            "audio/wav"
        );
    }

    #[test]
    fn stimmen_mit_doppelpunkt_sind_erlaubt_anderes_nicht() {
        assert!(stimme_gueltig("de-DE-Mia:MAI-Voice-2.1"));
        assert!(stimme_gueltig("sarah"));
        assert!(stimme_gueltig("Kore"));
        assert!(!stimme_gueltig(""));
        assert!(!stimme_gueltig("a b"));
        assert!(!stimme_gueltig("\"}"));
        assert!(!stimme_gueltig(&"x".repeat(65)));
    }

    #[test]
    fn cache_schluessel_unterscheidet_modell_stimme_tempo_format() {
        let a = cache_schluessel("sarah", "elevenlabs/eleven-v3", &t(1.0), Format::Mp3);
        assert_ne!(
            a,
            cache_schluessel("george", "elevenlabs/eleven-v3", &t(1.0), Format::Mp3)
        );
        assert_ne!(
            a,
            cache_schluessel("sarah", "elevenlabs/eleven-v2", &t(1.0), Format::Mp3)
        );
        assert_ne!(
            a,
            cache_schluessel("sarah", "elevenlabs/eleven-v3", &t(0.8), Format::Mp3)
        );
        assert_ne!(
            a,
            cache_schluessel("sarah", "elevenlabs/eleven-v3", &t(1.0), Format::Wav24)
        );
        // Nie derselbe Eintrag wie beim direkten Zugang.
        assert!(a.starts_with("openrouter|"));
    }

    #[test]
    fn antwort_wird_ins_erwartete_format_gebracht() {
        assert!(
            audio_aus_antwort("elevenlabs/eleven-v3", Format::Mp3, "audio/mpeg", vec![]).is_err()
        );
        let mp3 = vec![0xFF, 0xFB, 1, 2];
        assert_eq!(
            audio_aus_antwort(
                "elevenlabs/eleven-v3",
                Format::Mp3,
                "audio/mpeg",
                mp3.clone()
            )
            .unwrap(),
            mp3
        );
        let pcm: Vec<u8> = [0i16, 1000, -1000, 0]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let wav = audio_aus_antwort(
            "elevenlabs/eleven-v3",
            Format::Wav24,
            "audio/pcm;rate=24000;channels=1",
            pcm.clone(),
        )
        .unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + pcm.len());
        // Ohne Rate im Header gilt 24 kHz; eine andere Rate ist ein Fehler.
        let e = "elevenlabs/eleven-v3";
        assert!(audio_aus_antwort(e, Format::Wav24, "audio/pcm", pcm.clone()).is_ok());
        assert!(audio_aus_antwort(e, Format::Wav24, "audio/pcm;rate=16000", pcm.clone()).is_err());
        // Gemini: WAV unverändert, PCM wird WAV, leeres WAV ist ein Fehler.
        let g = "google/gemini-3.8-flash-tts";
        assert_eq!(
            audio_aus_antwort(g, Format::Mp3, "audio/wav", wav.clone()).unwrap(),
            wav
        );
        assert_eq!(
            &audio_aus_antwort(g, Format::Mp3, "", pcm).unwrap()[..4],
            b"RIFF"
        );
        assert!(audio_aus_antwort(g, Format::Mp3, "audio/wav", b"RIFF".to_vec()).is_err());
    }
}

/// Messwerkzeug: `OPENROUTER_TEST_KEY=sk-or-… cargo test --lib openrouter_echt -- --ignored --nocapture`
/// — vertont eine Probe-Ansage mit jedem OpenRouter-Modell und druckt die Dauer.
#[cfg(test)]
mod echt {
    #[tokio::test]
    #[ignore]
    async fn openrouter_echt() {
        use crate::config::{
            dienst_art, openrouter_familie, openrouter_standard_stimme, DienstArt, DIENSTE,
        };
        let key = std::env::var("OPENROUTER_TEST_KEY").expect("OPENROUTER_TEST_KEY setzen");
        let ssml = r#"<speak version="1.0" xml:lang="de-DE"><voice name="x"><prosody rate="-20%">Feld 3</prosody><break time="350ms"/>Zhang Yue gegen Nguyen</voice></speak>"#;
        for d in DIENSTE {
            let DienstArt::OpenRouter(modell) = dienst_art(d) else {
                continue;
            };
            let stimme = openrouter_standard_stimme(openrouter_familie(modell));
            let liste = super::verfuegbare_modelle().await.unwrap();
            assert!(
                liste.iter().any(|m| m == modell),
                "{modell} nicht in der Liste"
            );
            for format in [crate::tts_text::Format::Mp3, crate::tts_text::Format::Wav24] {
                let start = std::time::Instant::now();
                let erg = super::vertonen(&key, stimme, modell, ssml, None, format).await;
                println!(
                    "{modell} {format:?}: {:?} in {} ms",
                    erg.as_ref()
                        .map(|(b, _)| b.len())
                        .map_err(|e| e.meldung.clone()),
                    start.elapsed().as_millis()
                );
                assert!(erg.unwrap().0.len() > 1000);
            }
        }
    }
}
