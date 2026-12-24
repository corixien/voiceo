use crate::config::Settings;
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde_json::Value;

const BASE: &str = "https://api.deepgram.com/v1";
const MAX_KEYTERMS: usize = 50;

fn api_error(resp: reqwest::blocking::Response) -> String {
    let status = resp.status();
    let body: Value = resp.json().unwrap_or(Value::Null);
    let msg = body["err_msg"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or("unbekannter Fehler");
    match status.as_u16() {
        401 | 403 => "Deepgram: API-Key ungültig oder ohne Berechtigung".into(),
        429 => format!("Deepgram: Rate-Limit erreicht, später erneut ({msg})"),
        s => format!("Deepgram {s}: {msg}"),
    }
}

/// Nova-3 transcription of one WAV file. `terms` (dictionary and learned words) are passed as
/// keyterms; if the API rejects them, the request is repeated once without them.
pub fn transcribe(http: &Client, s: &Settings, wav: Vec<u8>, terms: &[String]) -> Result<String, String> {
    let key = s.deepgram_key.trim();
    if key.is_empty() {
        return Err("Deepgram: kein API-Key gesetzt".into());
    }
    // Nova-3 is used monolingual: "multi" let short or quiet German turn into random languages
    // (Arabic, etc.). Auto = German, the main dictation language; English words come through keyterms.
    let lang = if s.language.is_empty() || s.language == "auto" { "de".to_string() } else { s.language.clone() };
    let keyterms: Vec<&str> = terms
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty() && t.chars().count() <= 60)
        .take(MAX_KEYTERMS)
        .collect();

    let send = |with_terms: bool| -> Result<reqwest::blocking::Response, String> {
        let mut q: Vec<(&str, String)> = vec![
            ("model", "nova-3".into()),
            ("smart_format", "true".into()),
            ("punctuate", "true".into()),
            ("language", lang.clone()),
        ];
        if with_terms {
            q.extend(keyterms.iter().map(|t| ("keyterm", t.to_string())));
        }
        http.post(format!("{BASE}/listen"))
            .query(&q)
            .header(AUTHORIZATION, format!("Token {key}"))
            .header(CONTENT_TYPE, "audio/wav")
            .body(wav.clone())
            .send()
            .map_err(|e| format!("Netzwerk: {e}"))
    };

    let mut resp = send(!keyterms.is_empty())?;
    if resp.status().as_u16() == 400 && !keyterms.is_empty() {
        resp = send(false)?;
    }
    if !resp.status().is_success() {
        return Err(api_error(resp));
    }
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    Ok(v["results"]["channels"][0]["alternatives"][0]["transcript"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string())
}

/// Checks the key against the projects endpoint; returns the number of projects.
pub fn check_key(http: &Client, key: &str) -> Result<usize, String> {
    let resp = http
        .get(format!("{BASE}/projects"))
        .header(AUTHORIZATION, format!("Token {}", key.trim()))
        .send()
        .map_err(|e| format!("Netzwerk: {e}"))?;
    if !resp.status().is_success() {
        return Err(api_error(resp));
    }
    let v: Value = resp.json().map_err(|e| e.to_string())?;
    Ok(v["projects"].as_array().map(|a| a.len()).unwrap_or(0))
}
