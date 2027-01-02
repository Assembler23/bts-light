// OpenAI Realtime (`gpt-realtime-2.1-mini`) als Vorlese-Stimme der Ansage.
//
// Warum: OpenAI schaltet `gpt-4o-mini-tts` am 06.01.2027 ab; der Nachfolger
// läuft nur über die Realtime-Schnittstelle (WebSocket), nicht über
// `/v1/audio/speech`. Der alte Weg (`openai_tts.rs`) bleibt daneben wählbar,
// bis der neue im Turnier gehört wurde.
//
// Ablauf je Ansage-Teil: eine eigene Verbindung, `session.update` (Stimme,
// Tempo, Format), ein `response.create` mit dem Text, dann
// die Audiostücke (`response.output_audio.delta`, base64, PCM 24 kHz) bis
// `response.done`.
//
// Das Modell ist ein Gesprächsmodell und liest **nicht garantiert** wörtlich.
// Deshalb vergleichen wir das mitgelieferte Transkript mit dem Text: Weicht es
// ab, wird einmal neu erzeugt (wenn die Zeit reicht); weicht auch das ab, gilt
// die Vertonung als gescheitert und die Ersatzstimme spricht — ein erfundener
// Aufruf in der Halle ist schlimmer als eine schlichtere Stimme.

use crate::tts_text::netz::{Klasse, TtsFehler};
use crate::tts_text::TtsText;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

/// Modell-ID des neuen Wegs (zugleich Wert in `config::dienst_art`).
pub const MODELL: &str = "gpt-realtime-2.1-mini";

/// Deckel gegen eine Gegenstelle, die nicht aufhört zu senden: 60 s PCM.
const MAX_PCM: usize = 24_000 * 2 * 60;

/// Stimmen, die Realtime kennt (Stand 31.12.2026).
const STIMMEN: &[&str] = &[
    "alloy", "ash", "ballad", "coral", "echo", "sage", "shimmer", "verse", "marin", "cedar",
];

/// Stimme für Realtime: Die Stimmen des alten Wegs, die es dort nicht gibt,
/// bekommen einen ähnlichen Ersatz — so geht das Umschalten ohne neue Wahl.
pub fn stimme(voice: &str) -> &str {
    match voice {
        v if STIMMEN.contains(&v) => v,
        "nova" => "marin",
        "onyx" | "fable" => "cedar",
        _ => "marin",
    }
}

/// Vorleseanweisung: wörtlich, nichts dazu, Hallensprecher-Ton.
/// Das Tempo steht in `audio.output.speed`, nicht im Text.
pub fn anweisung(t: &TtsText) -> String {
    if t.sprache == "en" {
        "You are the hall announcer at a badminton tournament. Read the supplied text aloud \
         exactly as written, word for word, in English. Do not answer, comment or add \
         anything. Speak clearly and calmly. Pronounce player names the way they are said in \
         their language of origin."
            .to_string()
    } else {
        "Du bist Hallensprecher bei einem Badmintonturnier. Lies den gelieferten Text exakt \
         so vor, wie er dasteht, Wort für Wort, auf Deutsch. Antworte nicht, kommentiere \
         nicht, füge nichts hinzu. Sprich klar und ruhig. Sprich Spielernamen so aus, wie man \
         sie in ihrer Herkunftssprache sagt."
            .to_string()
    }
}

/// Tempo für `audio.output.speed` (erlaubt 0,25–1,5).
pub fn tempo(t: &TtsText) -> f32 {
    t.speed.clamp(0.25, 1.5)
}

fn session_update(voice: &str, t: &TtsText) -> serde_json::Value {
    serde_json::json!({
        "type": "session.update",
        "session": {
            "type": "realtime",
            "output_modalities": ["audio"],
            "instructions": anweisung(t),
            "audio": { "output": {
                "format": { "type": "audio/pcm", "rate": crate::tts_teile::RATE },
                "voice": stimme(voice),
                "speed": tempo(t),
            }},
        }
    })
}

fn response_create(t: &TtsText) -> serde_json::Value {
    serde_json::json!({
        "type": "response.create",
        "response": {
            "output_modalities": ["audio"],
            "instructions": anweisung(t),
            "input": [{
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": t.text }],
            }],
        }
    })
}

/// Zustand beim Lesen der Server-Ereignisse. Rein und testbar.
#[derive(Default, Debug)]
struct Empfang {
    pcm: Vec<u8>,
    transkript: String,
}

/// Ausgang eines Server-Ereignisses.
#[derive(Debug, PartialEq)]
enum Schritt {
    Weiter,
    Fertig,
}

impl Empfang {
    fn ereignis(&mut self, text: &str) -> Result<Schritt, TtsFehler> {
        let v: serde_json::Value = serde_json::from_str(text)
            .map_err(|_| TtsFehler::inhalt("OpenAI Realtime: unlesbares Ereignis"))?;
        match v["type"].as_str().unwrap_or("") {
            "response.output_audio.delta" => {
                let stueck = base64::engine::general_purpose::STANDARD
                    .decode(v["delta"].as_str().unwrap_or(""))
                    .map_err(|_| TtsFehler::inhalt("OpenAI Realtime: unlesbares Audio"))?;
                if self.pcm.len() + stueck.len() > MAX_PCM {
                    return Err(TtsFehler::inhalt("OpenAI Realtime: Audio zu lang"));
                }
                self.pcm.extend_from_slice(&stueck);
                Ok(Schritt::Weiter)
            }
            "response.output_audio_transcript.delta" => {
                if self.transkript.len() < 4096 {
                    self.transkript.push_str(v["delta"].as_str().unwrap_or(""));
                }
                Ok(Schritt::Weiter)
            }
            "response.done" => {
                let status = v["response"]["status"].as_str().unwrap_or("");
                if status == "completed" {
                    Ok(Schritt::Fertig)
                } else {
                    Err(TtsFehler::inhalt(format!(
                        "OpenAI Realtime: Antwort nicht vollständig ({})",
                        kennwort(status)
                    )))
                }
            }
            "error" => Err(fehler_ereignis(&v["error"])),
            _ => Ok(Schritt::Weiter),
        }
    }
}

/// Nur feste Wörter in die Anzeige — der Fehlertext des Dienstes bleibt in
/// der Rohmeldung.
fn kennwort(s: &str) -> &str {
    if s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        s
    } else {
        "?"
    }
}

fn fehler_ereignis(e: &serde_json::Value) -> TtsFehler {
    let code = e["code"].as_str().unwrap_or("");
    let typ = e["type"].as_str().unwrap_or("");
    let roh: String = e["message"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(200)
        .collect();
    let mut f = match (typ, code) {
        (_, "rate_limit_exceeded" | "insufficient_quota") | ("rate_limit_error", _) => {
            TtsFehler::aus_status("OpenAI Realtime", 429, "")
        }
        (_, "invalid_api_key") | ("authentication_error" | "permission_error", _) => {
            TtsFehler::aus_status("OpenAI Realtime", 401, "")
        }
        ("server_error", _) => TtsFehler::aus_status("OpenAI Realtime", 500, ""),
        _ => TtsFehler::inhalt(format!(
            "OpenAI Realtime: Anfrage abgelehnt ({})",
            kennwort(code)
        )),
    };
    f.meldung = format!("OpenAI Realtime {typ}/{code}: {roh}");
    f
}

/// Grob gefaltete Wörter: klein, nur Buchstaben und Ziffern.
fn woerter(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect()
}

/// Hat das Modell vorgelesen statt umformuliert oder geantwortet? Mindestens
/// 80 % der Wörter des Textes stehen im Transkript, und das Transkript ist
/// nicht viel länger. Zahlen zählen nicht mit („3" darf als „drei" kommen).
/// Ohne Transkript kein Urteil (gilt als wörtlich).
pub fn wortgetreu(text: &str, transkript: &str) -> bool {
    let alle = woerter(text);
    let soll: Vec<&String> = alle
        .iter()
        .filter(|w| !w.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let ist = woerter(transkript);
    if ist.is_empty() || soll.is_empty() {
        return true;
    }
    let treffer = soll.iter().filter(|w| ist.contains(w)).count();
    treffer * 5 >= soll.len() * 4 && ist.len() <= alle.len() * 3 / 2 + 2
}

/// Eine Vertonung über eine Verbindung: (PCM, Transkript).
async fn einmal(url: &str, key: &str, voice: &str, t: &TtsText) -> Result<Empfang, TtsFehler> {
    let mut anfrage = url
        .into_client_request()
        .map_err(|_| TtsFehler::inhalt("OpenAI Realtime: ungültige Adresse"))?;
    let kopf = format!("Bearer {key}")
        .parse()
        .map_err(|_| TtsFehler::inhalt("OpenAI Realtime: ungültiger Schlüssel"))?;
    anfrage.headers_mut().insert("Authorization", kopf);
    anfrage
        .headers_mut()
        .insert("User-Agent", "bts-light".parse().expect("fester Wert"));
    let (mut ws, _) = match tokio::time::timeout(
        crate::tts_text::netz::VERBINDUNGSFRIST,
        tokio_tungstenite::connect_async(anfrage),
    )
    .await
    {
        Err(_) => {
            return Err(netz_fehler(
                "verbindung",
                "keine Verbindung zum Sprachdienst",
            ))
        }
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(resp))) => {
            let body: String = resp
                .body()
                .as_deref()
                .map(|b| String::from_utf8_lossy(b).chars().take(200).collect())
                .unwrap_or_default();
            return Err(TtsFehler::aus_status(
                "OpenAI Realtime",
                resp.status().as_u16(),
                &body,
            ));
        }
        Ok(Err(e)) => {
            let mut f = netz_fehler("verbindung", "keine Verbindung zum Sprachdienst");
            f.meldung = format!("OpenAI Realtime: {e}");
            return Err(f);
        }
        Ok(Ok(v)) => v,
    };
    for ev in [session_update(voice, t), response_create(t)] {
        ws.send(Message::text(ev.to_string()))
            .await
            .map_err(|_| netz_fehler("anfrage", "Anfrage an den Sprachdienst gescheitert"))?;
    }
    let mut empfang = Empfang::default();
    let ergebnis = tokio::time::timeout(crate::tts_text::netz::ANFRAGE_FRIST, async {
        while let Some(msg) = ws.next().await {
            match msg {
                Ok(Message::Text(text)) => {
                    if empfang.ereignis(&text)? == Schritt::Fertig {
                        return Ok(());
                    }
                }
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        Err(netz_fehler(
            "antwort",
            "Antwort des Sprachdienstes abgerissen",
        ))
    })
    .await;
    let _ = ws.close(None).await;
    match ergebnis {
        Err(_) => Err(TtsFehler::frist("OpenAI Realtime")),
        Ok(Err(e)) => Err(e),
        Ok(Ok(())) if empfang.pcm.is_empty() => {
            Err(TtsFehler::inhalt("OpenAI Realtime lieferte leeres Audio"))
        }
        Ok(Ok(())) => Ok(empfang),
    }
}

fn netz_fehler(kennwort: &'static str, text: &str) -> TtsFehler {
    let mut f = TtsFehler::inhalt(format!("OpenAI Realtime: {text}"));
    f.klasse = Klasse::Netz;
    f.kennwort = kennwort;
    f
}

/// Ein zweiter Versuch nur, wenn der erste schneller war als das — sonst
/// risse die harte Frist des Aufrufers (`GEMINI_FRIST`, 10 s) beide ab.
const ZWEITER_VERSUCH_BIS: std::time::Duration = std::time::Duration::from_secs(4);

/// Vertont den Text zu WAV 24 kHz. Weicht das Transkript ab, ein zweiter
/// Versuch; weicht auch der ab (oder reicht die Zeit nicht), ein Fehler.
pub async fn vertonen_ueber(
    url: &str,
    key: &str,
    voice: &str,
    t: &TtsText,
) -> Result<Vec<u8>, TtsFehler> {
    let start = std::time::Instant::now();
    let erst = einmal(url, key, voice, t).await?;
    if wortgetreu(&t.text, &erst.transkript) {
        return Ok(wav(&erst.pcm));
    }
    if start.elapsed() < ZWEITER_VERSUCH_BIS {
        tracing::warn!("OpenAI Realtime: Vorlesen wich vom Text ab, zweiter Versuch");
        // Nicht als „verbindung" melden: Darauf begänne der Aufrufer ganz von
        // vorn und bezahlte den ersten Lauf noch einmal.
        let zweit = einmal(url, key, voice, t).await.map_err(|mut f| {
            if f.kennwort == "verbindung" {
                f.kennwort = "anfrage";
            }
            f
        })?;
        if wortgetreu(&t.text, &zweit.transkript) {
            return Ok(wav(&zweit.pcm));
        }
    }
    tracing::warn!("OpenAI Realtime: Vorlesen wich vom Text ab, Ersatzstimme spricht");
    Err(TtsFehler::inhalt(
        "OpenAI Realtime: Vorlesen wich vom Text ab",
    ))
}

fn wav(pcm: &[u8]) -> Vec<u8> {
    crate::tts_teile::wav_aus_pcm16(pcm, crate::tts_teile::RATE)
}

/// Adresse des Dienstes.
pub fn url() -> String {
    format!(
        "wss://{}/v1/realtime?model={MODELL}",
        crate::openai_tts::HOST
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str, speed: f32) -> TtsText {
        TtsText {
            text: text.into(),
            speed,
            sprache: "de",
        }
    }

    fn delta(pcm: &[u8]) -> String {
        serde_json::json!({
            "type": "response.output_audio.delta",
            "delta": base64::engine::general_purpose::STANDARD.encode(pcm),
        })
        .to_string()
    }

    #[test]
    fn alte_stimmen_bekommen_einen_ersatz() {
        assert_eq!(stimme("coral"), "coral");
        assert_eq!(stimme("marin"), "marin");
        assert_eq!(stimme("nova"), "marin");
        assert_eq!(stimme("onyx"), "cedar");
        assert_eq!(stimme("quatsch"), "marin");
    }

    #[test]
    fn anfrage_traegt_text_stimme_tempo_und_format() {
        let s = session_update("onyx", &t("Feld 3", 0.8));
        assert_eq!(s["session"]["audio"]["output"]["voice"], "cedar");
        assert_eq!(s["session"]["audio"]["output"]["format"]["rate"], 24_000);
        assert!((s["session"]["audio"]["output"]["speed"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        assert_eq!(
            session_update("coral", &t("x", 3.0))["session"]["audio"]["output"]["speed"],
            1.5
        );
        let r = response_create(&t("Feld 3", 1.0));
        assert_eq!(r["response"]["input"][0]["content"][0]["text"], "Feld 3");
        assert!(r["response"]["instructions"]
            .as_str()
            .unwrap()
            .contains("Wort für Wort"));
    }

    #[test]
    fn empfang_sammelt_audio_und_transkript_bis_done() {
        let mut e = Empfang::default();
        assert_eq!(e.ereignis(&delta(&[1, 0, 2, 0])).unwrap(), Schritt::Weiter);
        e.ereignis(r#"{"type":"response.output_audio_transcript.delta","delta":"Feld "}"#)
            .unwrap();
        e.ereignis(r#"{"type":"response.output_audio_transcript.delta","delta":"3"}"#)
            .unwrap();
        assert_eq!(e.ereignis(&delta(&[3, 0])).unwrap(), Schritt::Weiter);
        assert_eq!(
            e.ereignis(r#"{"type":"response.done","response":{"status":"completed"}}"#)
                .unwrap(),
            Schritt::Fertig
        );
        assert_eq!(e.pcm, vec![1, 0, 2, 0, 3, 0]);
        assert_eq!(e.transkript, "Feld 3");
    }

    #[test]
    fn unvollstaendige_antwort_und_fehler_werden_eingeordnet() {
        let mut e = Empfang::default();
        let f = e
            .ereignis(r#"{"type":"response.done","response":{"status":"incomplete"}}"#)
            .unwrap_err();
        assert!(f.to_string().contains("incomplete"));
        let f = e
            .ereignis(r#"{"type":"error","error":{"type":"invalid_request_error","code":"invalid_api_key","message":"sk-geheim"}}"#)
            .unwrap_err();
        assert_eq!(f.klasse, Klasse::Zugang);
        assert!(
            !f.to_string().contains("sk-geheim"),
            "Antworttext nie in die Anzeige"
        );
        let f = e
            .ereignis(r#"{"type":"error","error":{"type":"x","code":"rate_limit_exceeded"}}"#)
            .unwrap_err();
        assert_eq!(f.klasse, Klasse::Drossel);
    }

    #[test]
    fn audio_ist_gedeckelt() {
        let mut e = Empfang {
            pcm: vec![0; MAX_PCM - 1],
            ..Default::default()
        };
        assert!(e.ereignis(&delta(&[0, 0])).is_err());
    }

    #[test]
    fn wortgetreu_erkennt_umformulieren_und_antworten() {
        let text = "Feld 3. Herreneinzel, Viertelfinale. Zhang Yue gegen Lukas Nguyen.";
        assert!(wortgetreu(
            text,
            "Feld 3. Herreneinzel, Viertelfinale. Zhang Yue gegen Lukas Nguyen."
        ));
        assert!(wortgetreu(
            text,
            "feld drei herreneinzel viertelfinale zhang yue gegen lukas nguyen"
        ));
        assert!(!wortgetreu(
            text,
            "Gerne! Hier ist die Ansage für das nächste Spiel auf Feld drei."
        ));
        assert!(!wortgetreu(
            text,
            "Feld 3. Herreneinzel, Viertelfinale. Zhang Yue gegen Lukas Nguyen. Viel Erfolg euch \
             beiden und eine schöne Partie, wir freuen uns auf ein spannendes Spiel!"
        ));
        assert!(wortgetreu(text, ""), "ohne Transkript kein Urteil");
        assert!(
            wortgetreu("Feld 3", "Feld drei"),
            "Zahl als Wort ist kein Abweichen"
        );
        assert!(!wortgetreu(
            "Halbfinale",
            "Gerne, das mache ich doch sehr gern"
        ));
    }

    // ---- Ende-zu-Ende gegen einen nachgestellten Dienst --------------------

    use tokio::net::TcpListener;

    /// Nachgestellter Realtime-Dienst: prüft den Schlüssel und spielt je
    /// Verbindung die Antwort aus `antworten` (Transkript) ab.
    async fn dienst(
        antworten: Vec<&'static str>,
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "ws://{}/v1/realtime?model={MODELL}",
            l.local_addr().unwrap()
        );
        let zaehler = std::sync::Arc::new(AtomicUsize::new(0));
        let z = zaehler.clone();
        tokio::spawn(async move {
            for transkript in antworten {
                let (tcp, _) = l.accept().await.unwrap();
                z.fetch_add(1, Ordering::SeqCst);
                #[allow(clippy::result_large_err)]
                let pruefe = |req: &tokio_tungstenite::tungstenite::handshake::server::Request,
                              resp| {
                    if req.headers().get("Authorization").map(|v| v.as_bytes())
                        == Some(b"Bearer sk-test")
                    {
                        Ok(resp)
                    } else {
                        let mut r = tokio_tungstenite::tungstenite::http::Response::new(None);
                        *r.status_mut() =
                            tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
                        Err(r)
                    }
                };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tcp, pruefe).await else {
                    continue;
                };
                // session.update + response.create abwarten.
                let mut typen = vec![];
                while typen.len() < 2 {
                    if let Some(Ok(Message::Text(t))) = ws.next().await {
                        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
                        typen.push(v["type"].as_str().unwrap().to_string());
                    }
                }
                assert_eq!(typen, ["session.update", "response.create"]);
                for ev in [
                    delta(&[1, 0, 2, 0]),
                    serde_json::json!({"type":"response.output_audio_transcript.delta","delta": transkript}).to_string(),
                    r#"{"type":"response.done","response":{"status":"completed"}}"#.to_string(),
                ] {
                    ws.send(Message::text(ev)).await.unwrap();
                }
                let _ = ws.next().await;
            }
        });
        (url, zaehler)
    }

    #[tokio::test]
    async fn woertlich_gelesen_eine_verbindung_und_cachebar() {
        let (url, n) = dienst(vec!["Feld 3, Zhang gegen Nguyen"]).await;
        let wav = vertonen_ueber(&url, "sk-test", "coral", &TEXT)
            .await
            .unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 4);
        assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    static TEXT: std::sync::LazyLock<TtsText> =
        std::sync::LazyLock::new(|| t("Feld 3, Zhang gegen Nguyen", 1.0));

    #[tokio::test]
    async fn abweichung_zweiter_versuch_dann_ersatzstimme() {
        let (url, n) = dienst(vec!["Gerne, hier die Ansage", "Klar, mache ich sofort"]).await;
        let f = vertonen_ueber(&url, "sk-test", "coral", &TEXT)
            .await
            .unwrap_err();
        assert_eq!(f.klasse, Klasse::Inhalt);
        assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn zweiter_versuch_kann_retten() {
        let (url, n) = dienst(vec!["Gerne, hier die Ansage", "Feld 3, Zhang gegen Nguyen"]).await;
        assert!(vertonen_ueber(&url, "sk-test", "coral", &TEXT)
            .await
            .is_ok());
        assert_eq!(n.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn falscher_schluessel_ist_zugangsfehler() {
        let (url, _) = dienst(vec!["x"]).await;
        let f = vertonen_ueber(&url, "sk-falsch", "coral", &t("Feld 3", 1.0))
            .await
            .unwrap_err();
        assert_eq!(f.klasse, Klasse::Zugang);
    }

    #[tokio::test]
    async fn niemand_da_ist_netzfehler() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/", l.local_addr().unwrap());
        drop(l);
        let f = vertonen_ueber(&url, "sk-test", "coral", &t("Feld 3", 1.0))
            .await
            .unwrap_err();
        assert_eq!(f.klasse, Klasse::Netz);
    }
}

/// Messwerkzeug: `OPENAI_TEST_KEY=sk-… cargo test --lib openai_realtime_echt -- --ignored --nocapture`
/// Legt die Hörprobe unter `$TMPDIR/openai-realtime-probe.wav` ab.
#[cfg(test)]
mod echt {
    #[tokio::test]
    #[ignore]
    async fn openai_realtime_echt() {
        let key = std::env::var("OPENAI_TEST_KEY").expect("OPENAI_TEST_KEY setzen");
        let t = crate::tts_text::TtsText {
            text: "Feld 3. Herreneinzel, Viertelfinale. Zhang Yue gegen Lukas Nguyen.".into(),
            speed: 1.0,
            sprache: "de",
        };
        let wav = super::vertonen_ueber(&super::url(), &key, "marin", &t)
            .await
            .unwrap();
        let ziel = std::env::temp_dir().join("openai-realtime-probe.wav");
        std::fs::write(&ziel, &wav).unwrap();
        println!("{} Bytes", wav.len());
        assert!(wav.len() > 10_000);
    }
}
