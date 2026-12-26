//! Local interface for other programs (only 127.0.0.1, no CORS: a web page can't read the answers).
//! Documentation with examples: docs/integration.md.
//!
//!   GET  /v1/status   -> {"app":"voiceo","version":"…","state":"idle",
//!                         "features":["insert","cancel","transcribe"]}
//!   GET  /v1/events   -> text/event-stream. Events: `state` ({state,message}) and
//!                        `audio` ({rms,bands}, about 50 per second while the mic is on)
//!   POST /v1/dictate  -> starts a dictation, or joins the one running. Answers when it ends:
//!                        {"ok":true,"text":"…","raw":"…"} or {"ok":false,"error":"…"}
//!                        Optional body {"insert":false}: the text is only returned, not typed or
//!                        pasted. It applies to the dictation this call starts, not to a joined one.
//!   POST /v1/stop     -> ends the running dictation (as releasing the hotkey does)
//!   POST /v1/cancel   -> throws the running recording away: {"ok":true,"cancelled":true|false}
//!   POST /v1/transcribe  body: a WAV the caller recorded (PCM 16 bit, mono, 16 kHz, at most 10 MB),
//!                        Content-Type audio/wav -> {"ok":true,"text":"…","raw":"…"} or {"ok":false,…}.
//!                        No microphone, overlay or events; the text only goes into this answer.
use crate::{audio, cancel_recording, start_recording, stop_recording, transcribe_recording, AppState};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Listener, Manager};

const DICTATE_TIMEOUT: Duration = Duration::from_secs(180);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest request body: a recording for /v1/transcribe, a few options everywhere else.
const MAX_AUDIO: usize = 10 * 1024 * 1024;
const MAX_OPTIONS: usize = 16 * 1024;
/// A refused body is still read up to this size, else the caller sees a reset connection, not the answer.
const MAX_DISCARD: usize = 64 * 1024 * 1024;

/// Open event streams (GET /v1/events), one sender each.
static CLIENTS: Mutex<Vec<Sender<String>>> = Mutex::new(Vec::new());
/// The HTTP caller waiting for the running dictation to end.
static WAITER: Mutex<Option<Sender<Result<(String, String), String>>>> = Mutex::new(None);

/// Called by the app when a dictation ends (text or error). Answers a waiting POST /v1/dictate.
pub fn finish(result: Result<(String, String), String>) {
    if let Some(tx) = WAITER.lock().unwrap().take() {
        let _ = tx.send(result);
    }
}

fn publish(event: &str, data: &str) {
    let msg = format!("event: {event}\ndata: {data}\n\n");
    CLIENTS.lock().unwrap().retain(|tx| tx.send(msg.clone()).is_ok());
}

/// Starts the server on 127.0.0.1:`port` and forwards the app's events to the event streams.
pub fn start(app: AppHandle, port: u16) {
    app.listen("voiceo://state", |e| publish("state", e.payload()));
    app.listen("voiceo://audio", |e| publish("audio", e.payload()));
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("api: 127.0.0.1:{port} not available: {e}");
                return;
            }
        };
        for stream in listener.incoming().flatten() {
            let app = app.clone();
            std::thread::spawn(move || {
                let _ = handle(&app, stream);
            });
        }
    });
}

struct Request {
    method: String,
    path: String,
    content_type: String,
    /// the Content-Length header, if there is one
    length: Option<usize>,
    body: Vec<u8>,
    /// a body without Content-Length (chunked): it is not read
    unread_body: bool,
    /// the body is larger than this path takes: it was thrown away
    too_large: bool,
}

/// The "insert" option of POST /v1/dictate. No body means true. A body that is not understood is an
/// error: silently typing although the caller asked not to would be worse.
fn wants_insert(req: &Request) -> Result<bool, &'static str> {
    if req.unread_body {
        return Err("Der Body braucht Content-Length");
    }
    if req.too_large {
        return Err("Der Body ist zu groß");
    }
    let text = std::str::from_utf8(&req.body).map_err(|_| "Body ist kein UTF-8")?;
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Ok(true);
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(options)) => match options.get("insert") {
            None => Ok(true),
            Some(Value::Bool(insert)) => Ok(*insert),
            Some(_) => Err("\"insert\" muss true oder false sein"),
        },
        _ => Err("Body ist kein JSON-Objekt"),
    }
}

fn read_request(stream: &TcpStream) -> std::io::Result<Option<Request>> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").split('?').next().unwrap_or("").to_string();
    let mut content_type = String::new();
    let mut length = None;
    let mut unread_body = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                length = v.trim().parse::<usize>().ok();
            } else if k.eq_ignore_ascii_case("content-type") {
                content_type = v.trim().to_string();
            } else if k.eq_ignore_ascii_case("transfer-encoding") {
                unread_body = true;
            }
        }
    }
    // the body is read for every route so the connection is clean
    let declared = length.unwrap_or(0);
    let limit = if path == "/v1/transcribe" { MAX_AUDIO } else { MAX_OPTIONS };
    let too_large = declared > limit;
    let mut body = Vec::new();
    if too_large {
        std::io::copy(&mut Read::by_ref(&mut reader).take(declared.min(MAX_DISCARD) as u64), &mut std::io::sink())?;
    } else {
        body = vec![0u8; declared];
        reader.read_exact(&mut body)?;
    }
    Ok(Some(Request { method, path, content_type, length, body, unread_body, too_large }))
}

/// Only audio/wav. This also keeps web pages out: with this type a browser asks the server first
/// (preflight), and that is never granted.
fn is_wav(content_type: &str) -> bool {
    content_type.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("audio/wav")
}

/// POST /v1/transcribe: the status line and the answer. `recognize` turns the samples into (raw, text).
fn transcribe(req: &Request, recognize: impl FnOnce(Vec<f32>) -> Result<(String, String), String>) -> (&'static str, Value) {
    let fail = |code: &'static str, error: &str| -> (&'static str, Value) { (code, json!({ "ok": false, "error": error })) };
    if !is_wav(&req.content_type) {
        return fail("415 Unsupported Media Type", "Content-Type muss audio/wav sein");
    }
    if req.unread_body || req.length.is_none() {
        return fail("411 Length Required", "Der Body braucht Content-Length");
    }
    if req.too_large {
        return fail("413 Content Too Large", "Die Aufnahme darf höchstens 10 MB groß sein");
    }
    let samples = match audio::from_wav(&req.body) {
        Ok(samples) => samples,
        Err(e) => return fail("400 Bad Request", &e),
    };
    match recognize(samples) {
        Ok((raw, text)) => ("200 OK", json!({ "ok": true, "text": text, "raw": raw })),
        Err(e) => fail("200 OK", &e),
    }
}

fn respond(stream: &mut TcpStream, code: &str, body: &Value) -> std::io::Result<()> {
    let text = body.to_string();
    write!(
        stream,
        "HTTP/1.1 {code}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
}

fn handle(app: &AppHandle, mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    let Some(req) = read_request(&stream)? else { return Ok(()) };
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/status") => {
            let state = app.state::<AppState>();
            let recording = state.recorder.lock().unwrap().is_some();
            let busy = state.busy.load(std::sync::atomic::Ordering::SeqCst);
            let st = if recording { "listening" } else if busy { "thinking" } else { "idle" };
            // "features" tells callers what this version understands: an older one ignores "insert"
            respond(
                &mut stream,
                "200 OK",
                &json!({ "app": "voiceo", "version": env!("CARGO_PKG_VERSION"), "state": st, "features": ["insert", "cancel", "transcribe"] }),
            )
        }
        ("POST", "/v1/transcribe") => {
            let (code, body) = transcribe(&req, |samples| transcribe_recording(app, samples));
            respond(&mut stream, code, &body)
        }
        ("GET", "/v1/events") => events(stream),
        ("POST", "/v1/dictate") => {
            let insert = match wants_insert(&req) {
                Ok(insert) => insert,
                Err(e) => return respond(&mut stream, "400 Bad Request", &json!({ "ok": false, "error": e })),
            };
            let (tx, rx): (Sender<_>, Receiver<_>) = mpsc::channel();
            let state = app.state::<AppState>();
            let recording = state.recorder.lock().unwrap().is_some();
            if !recording && state.busy.load(std::sync::atomic::Ordering::SeqCst) {
                return respond(&mut stream, "409 Conflict", &json!({ "ok": false, "error": "Voiceo verarbeitet gerade ein Diktat" }));
            }
            *WAITER.lock().unwrap() = Some(tx);
            if !recording {
                let app2 = app.clone();
                // starts on this thread's behalf; errors come back through finish()
                start_recording(&app2, insert);
                if state.recorder.lock().unwrap().is_none() {
                    // start failed (no key, no microphone): start_recording already reported it
                    if WAITER.lock().unwrap().take().is_some() {
                        return respond(&mut stream, "200 OK", &json!({ "ok": false, "error": "Aufnahme konnte nicht starten" }));
                    }
                }
            }
            let answer = rx.recv_timeout(DICTATE_TIMEOUT);
            let body = match answer {
                Ok(Ok((raw, text))) => json!({ "ok": true, "text": text, "raw": raw }),
                Ok(Err(e)) => json!({ "ok": false, "error": e }),
                Err(_) => json!({ "ok": false, "error": "Zeitüberschreitung" }),
            };
            respond(&mut stream, "200 OK", &body)
        }
        ("POST", "/v1/stop") => {
            stop_recording(app);
            respond(&mut stream, "200 OK", &json!({ "ok": true }))
        }
        ("POST", "/v1/cancel") => {
            let cancelled = cancel_recording(app);
            respond(&mut stream, "200 OK", &json!({ "ok": true, "cancelled": cancelled }))
        }
        _ => respond(&mut stream, "404 Not Found", &json!({ "ok": false, "error": "unbekannter Weg" })),
    }
}

fn events(mut stream: TcpStream) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n"
    )?;
    let (tx, rx) = mpsc::channel::<String>();
    CLIENTS.lock().unwrap().push(tx);
    loop {
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(msg) => stream.write_all(msg.as_bytes())?,
            Err(mpsc::RecvTimeoutError::Timeout) => stream.write_all(b": ping\n\n")?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
        stream.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends `raw` over a real loopback connection, as a client would.
    fn parse(raw: &str) -> Request {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.write_all(raw.as_bytes()).unwrap();
        let (server, _) = listener.accept().unwrap();
        read_request(&server).unwrap().unwrap()
    }

    fn post(body: &str) -> Request {
        parse(&format!("POST /v1/dictate HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()))
    }

    #[test]
    fn inserts_unless_told_otherwise() {
        assert_eq!(wants_insert(&parse("POST /v1/dictate HTTP/1.1\r\n\r\n")), Ok(true));
        assert_eq!(wants_insert(&post("")), Ok(true));
        assert_eq!(wants_insert(&post("{}")), Ok(true));
        assert_eq!(wants_insert(&post("{\"insert\": true}")), Ok(true));
        assert_eq!(wants_insert(&post("{\"insert\": false}")), Ok(false));
        assert_eq!(wants_insert(&post("\u{feff}{\"insert\":false}\r\n")), Ok(false));
    }

    #[test]
    fn a_body_that_is_not_understood_never_inserts() {
        for body in ["{insert: false}", "insert=false", "false", "{\"insert\": \"false\"}"] {
            assert!(wants_insert(&post(body)).is_err(), "{body}");
        }
        let chunked = "POST /v1/dictate HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert!(wants_insert(&parse(chunked)).is_err());
        assert!(wants_insert(&post(&" ".repeat(MAX_OPTIONS + 1))).is_err());
    }

    /// Sends a request with a binary body over loopback, parses it and runs the transcribe route on it.
    fn route(head: &str, body: &[u8]) -> (&'static str, Value) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut bytes = format!("POST /v1/transcribe HTTP/1.1\r\n{head}\r\n").into_bytes();
        bytes.extend_from_slice(body);
        let sender = std::thread::spawn(move || client.write_all(&bytes).map(|_| client));
        let (server, _) = listener.accept().unwrap();
        let req = read_request(&server).unwrap().unwrap();
        drop(sender.join().unwrap().unwrap());
        transcribe(&req, |samples| Ok(("roh".into(), format!("{} Werte", samples.len()))))
    }

    fn headers(content_type: &str, length: usize) -> String {
        format!("Content-Type: {content_type}\r\nContent-Length: {length}\r\n")
    }

    #[test]
    fn transcribes_a_wav_body() {
        let wav = audio::to_wav(&[0.25; 1600]).unwrap();
        let (code, body) = route(&headers("audio/wav", wav.len()), &wav);
        assert_eq!(code, "200 OK");
        assert_eq!(body, json!({ "ok": true, "text": "1600 Werte", "raw": "roh" }));
        // larger than the limit of the other routes
        let long = audio::to_wav(&vec![0.25; 200_000]).unwrap();
        assert_eq!(route(&headers("Audio/WAV; codecs=1", long.len()), &long).1["text"], "200000 Werte");
    }

    #[test]
    fn refuses_what_is_not_a_short_wav_with_a_length() {
        let wav = audio::to_wav(&[0.25; 16]).unwrap();
        for content_type in ["text/plain", "application/octet-stream", ""] {
            assert!(route(&headers(content_type, wav.len()), &wav).0.starts_with("415"), "{content_type}");
        }
        assert!(route("Content-Type: audio/wav\r\n", b"").0.starts_with("411"));
        assert!(route("Content-Type: audio/wav\r\nTransfer-Encoding: chunked\r\n", b"").0.starts_with("411"));
        assert!(route(&headers("audio/wav", 4), b"nope").0.starts_with("400"));
        let big = vec![0u8; MAX_AUDIO + 1];
        let (code, body) = route(&headers("audio/wav", big.len()), &big);
        assert!(code.starts_with("413"));
        assert_eq!(body["ok"], false);
    }
}
