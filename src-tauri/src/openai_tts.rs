// OpenAI (`/v1/audio/speech`) als Sprachdienst der Ansage (Spec
// `ansage-elevenlabs`, Erweiterung 03.11.2026).
//
// Kein SSML: Pausen werden Satzzeichen. `gpt-4o-mini-tts` ignoriert den
// `speed`-Parameter, nimmt aber eine Sprechanweisung (`instructions`) — dort
// stehen Ton und Tempo.

use crate::tts_text::netz::{self, TtsFehler};
use crate::tts_text::{ssml_zu_text, Format, Pausen, TtsText};
use std::path::Path;

/// Sprechanweisung je Ansagesprache; das Tempo wird angehängt.
fn anweisung(t: &TtsText) -> String {
    let (grund, langsam, schnell) = if t.sprache == "en" {
        (
            "You are the hall announcer at a badminton tournament. Speak clearly, calmly and \
             distinctly. Pronounce player names the way they are said in their language of origin.",
            " Speak somewhat slower than normal.",
            " Speak somewhat faster than normal.",
        )
    } else {
        (
            "Du bist Hallensprecher bei einem Badmintonturnier. Sprich Deutsch, klar, ruhig und \
             deutlich. Sprich Spielernamen so aus, wie man sie in ihrer Herkunftssprache sagt.",
            " Sprich etwas langsamer als normal.",
            " Sprich etwas schneller als normal.",
        )
    };
    let mut s = grund.to_string();
    if t.speed < 0.95 {
        s.push_str(langsam);
    } else if t.speed > 1.05 {
        s.push_str(schnell);
    }
    s
}

fn cache_schluessel(voice: &str, modell: &str, t: &TtsText, format: Format) -> String {
    if ist_realtime(modell) {
        // Eigener Zweig: Realtime sendet das genaue Tempo und eine eigene
        // Anweisung — beides gehört in den Schlüssel.
        return format!(
            "openai|{modell}|{voice}|{}|{}|{:.2}|{}|wav24",
            t.sprache,
            crate::openai_realtime::anweisung(t),
            crate::openai_realtime::tempo(t),
            t.text
        );
    }
    let f = match format {
        Format::Mp3 => "",
        Format::Wav24 => "|wav24",
    };
    format!(
        "openai|{modell}|{voice}|{}|{}|{}{f}",
        t.sprache,
        anweisung(t),
        t.text
    )
}

/// Host des Dienstes — zugleich der Schlüssel des Ausfall-Merkers.
pub const HOST: &str = "api.openai.com";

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
    let (voice, format) = realtime_angleichen(voice, modell, format);
    netz::cache_holen(cache_dir, &cache_schluessel(voice, modell, &t, format))
}

/// Der neue Weg (Realtime) liefert immer WAV und kennt nicht jede Stimme
/// des alten — Cache-Schlüssel und Anfrage nehmen die angeglichenen Werte.
fn realtime_angleichen<'a>(voice: &'a str, modell: &str, format: Format) -> (&'a str, Format) {
    if ist_realtime(modell) {
        (crate::openai_realtime::stimme(voice), Format::Wav24)
    } else {
        (voice, format)
    }
}

/// `true` für das Realtime-Modell (seit v0.9.496, Nachfolger von
/// `gpt-4o-mini-tts`, das OpenAI am 06.01.2027 abschaltet).
pub fn ist_realtime(modell: &str) -> bool {
    modell == crate::openai_realtime::MODELL
}

/// MIME-Typ des Ergebnisses.
pub fn mime_fuer(modell: &str, format: Format) -> &'static str {
    match realtime_angleichen("", modell, format).1 {
        Format::Mp3 => "audio/mpeg",
        Format::Wav24 => "audio/wav",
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
    let (voice, format) = realtime_angleichen(voice, modell, format);
    let schluessel = cache_schluessel(voice, modell, &t, format);
    if let Some(bytes) = cache_dir.and_then(|d| netz::cache_holen(d, &schluessel)) {
        return Ok((bytes, true));
    }
    if !netz::stimme_gueltig(voice) {
        return Err(TtsFehler::inhalt("OpenAI: ungültige Stimme"));
    }
    if t.text.is_empty() {
        return Err(TtsFehler::inhalt("OpenAI: leerer Ansagetext"));
    }
    if ist_realtime(modell) {
        let wav =
            crate::openai_realtime::vertonen_ueber(&crate::openai_realtime::url(), key, voice, &t)
                .await?;
        if let Some(d) = cache_dir {
            netz::cache_ablegen(d, &schluessel, &wav);
        }
        return Ok((wav, false));
    }
    let body = serde_json::json!({
        "model": modell,
        "voice": voice,
        "input": t.text,
        "instructions": anweisung(&t),
        // `pcm` = rohes 24-kHz-PCM; wird unten zu WAV.
        "response_format": match format {
            Format::Mp3 => "mp3",
            Format::Wav24 => "pcm",
        },
    });
    let resp = netz::client()?
        .post(format!("https://{HOST}/v1/audio/speech"))
        .timeout(netz::ANFRAGE_FRIST)
        .bearer_auth(key)
        .header("User-Agent", "bts-light")
        .json(&body)
        .send()
        .await
        .map_err(|e| TtsFehler::anfrage("OpenAI", "OpenAI-Anfrage", &e))?;
    if !resp.status().is_success() {
        return Err(netz::status_fehler("OpenAI", resp).await);
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| TtsFehler::antwort("OpenAI", "OpenAI-Antwort", &e))?
        .to_vec();
    if bytes.is_empty() {
        return Err(TtsFehler::inhalt("OpenAI lieferte leeres Audio"));
    }
    let bytes = match format {
        Format::Mp3 => bytes,
        Format::Wav24 => crate::tts_teile::wav_aus_pcm16(&bytes, crate::tts_teile::RATE),
    };
    if let Some(d) = cache_dir {
        netz::cache_ablegen(d, &schluessel, &bytes);
    }
    Ok((bytes, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(speed: f32, sprache: &'static str) -> TtsText {
        TtsText {
            text: "Feld 3.".into(),
            speed,
            sprache,
        }
    }

    #[test]
    fn tempo_steht_in_der_anweisung() {
        assert!(anweisung(&t(0.8, "de")).ends_with("langsamer als normal."));
        assert!(anweisung(&t(1.2, "de")).ends_with("schneller als normal."));
        assert!(!anweisung(&t(1.0, "de")).contains("als normal"));
        assert!(anweisung(&t(0.8, "en")).contains("slower"));
    }

    #[test]
    fn cache_schluessel_kennt_tempo_und_stimme() {
        let a = cache_schluessel("coral", "m", &t(0.8, "de"), Format::Mp3);
        assert_ne!(
            a,
            cache_schluessel("coral", "m", &t(1.0, "de"), Format::Mp3)
        );
        assert_ne!(a, cache_schluessel("nova", "m", &t(0.8, "de"), Format::Mp3));
        assert_ne!(
            a,
            cache_schluessel("coral", "m", &t(0.8, "de"), Format::Wav24)
        );
    }

    #[test]
    fn realtime_liefert_immer_wav_und_gleicht_die_stimme_an() {
        let rt = crate::openai_realtime::MODELL;
        assert_eq!(mime_fuer(rt, Format::Mp3), "audio/wav");
        assert_eq!(mime_fuer("gpt-4o-mini-tts", Format::Mp3), "audio/mpeg");
        assert_eq!(
            realtime_angleichen("nova", rt, Format::Mp3),
            ("marin", Format::Wav24)
        );
        assert_eq!(
            realtime_angleichen("nova", "gpt-4o-mini-tts", Format::Mp3),
            ("nova", Format::Mp3)
        );
    }

    #[test]
    fn realtime_schluessel_kennt_das_genaue_tempo() {
        let rt = crate::openai_realtime::MODELL;
        let a = cache_schluessel("marin", rt, &t(0.8, "de"), Format::Wav24);
        assert_ne!(
            a,
            cache_schluessel("marin", rt, &t(0.9, "de"), Format::Wav24)
        );
        assert_ne!(
            a,
            cache_schluessel("marin", "gpt-4o-mini-tts", &t(0.8, "de"), Format::Wav24)
        );
    }
}

/// Messwerkzeug: `OPENAI_TEST_KEY=sk-… cargo test --lib openai_echt -- --ignored`
#[cfg(test)]
mod echt {
    #[tokio::test]
    #[ignore]
    async fn openai_echt() {
        let key = std::env::var("OPENAI_TEST_KEY").expect("OPENAI_TEST_KEY setzen");
        let ssml = r#"<speak version="1.0" xml:lang="de-DE"><voice name="x"><prosody rate="-20%">Feld 3</prosody><break time="350ms"/>Zhang Yue gegen Nguyen</voice></speak>"#;
        let mp3 = super::vertonen(
            &key,
            crate::config::OPENAI_STANDARD_STIMME,
            "gpt-4o-mini-tts",
            ssml,
            None,
            crate::tts_text::Format::Mp3,
        )
        .await
        .unwrap()
        .0;
        assert!(mp3.len() > 1000);
    }
}
