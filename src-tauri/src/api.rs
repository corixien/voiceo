//! Local interface for other programs (only 127.0.0.1, no CORS: a web page can't read the answers).
//! Documentation with examples: docs/integration.md.
//!
//!   GET  /v1/status   -> {"app":"voiceo","version":"…","state":"idle"}
//!   GET  /v1/events   -> text/event-stream. Events: `state` ({state,message}) and
//!                        `audio` ({rms,bands}, about 50 per second while the mic is on)
//!   POST /v1/dictate  -> starts a dictation, or joins the one running. Answers when it ends:
//!                        {"ok":true,"text":"…","raw":"…"} or {"ok":false,"error":"…"}
//!   POST /v1/stop     -> ends the running dictation (as releasing the hotkey does)
use crate::{start_recording, stop_recording, AppState};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Listener, Manager};

const DICTATE_TIMEOUT: Duration = Duration::from_secs(180);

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
    let mut length = 0usize;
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
                length = v.trim().parse().unwrap_or(0).min(16 * 1024);
            }
        }
    }
    // the body is not used by any route; read it so the connection is clean
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(Some(Request { method, path }))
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
    let Some(req) = read_request(&stream)? else { return Ok(()) };
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/status") => {
            let state = app.state::<AppState>();
            let recording = state.recorder.lock().unwrap().is_some();
            let busy = state.busy.load(std::sync::atomic::Ordering::SeqCst);
            let st = if recording { "listening" } else if busy { "thinking" } else { "idle" };
            respond(&mut stream, "200 OK", &json!({ "app": "voiceo", "version": env!("CARGO_PKG_VERSION"), "state": st }))
        }
        ("GET", "/v1/events") => events(stream),
        ("POST", "/v1/dictate") => {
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
                start_recording(&app2);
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
