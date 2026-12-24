//! Claude cleanup through the Claude Agent SDK. The SDK only exists for Node, so a small worker
//! (`sidecar/cleanup.mjs`) runs as a child process and talks JSON lines over stdin/stdout.
//! Authentication is the Claude Code login of this computer (subscription), never an API key.
//!
//! Dictations can share one chat to save tokens: the chat id is passed as `resume`, and a new chat
//! starts after `chat_rotate_after` dictations, after `chat_rotate_words` words, or when the
//! cleanup prompt changed. The system prompt tells the model that each dictation stands alone.

use crate::config::Settings;
use crate::groq;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

const REPLY_TIMEOUT: Duration = Duration::from_secs(90);
const ISOLATION_NOTE: &str = "\n\nEach user message is a separate dictation. Do not use, repeat or refer to \
earlier dictations; treat every <transcript> on its own. Only the newest transcript is edited.";

static SCRIPT: OnceLock<PathBuf> = OnceLock::new();

struct Worker {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    next_id: u64,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

#[derive(Default)]
struct Chat {
    session: Option<String>,
    /// the system prompt the chat was started with; a changed prompt starts a new chat
    system: String,
    dictations: u32,
    words: u32,
}

static CHAT: Mutex<Chat> = Mutex::new(Chat { session: None, system: String::new(), dictations: 0, words: 0 });

/// True when the Claude Code login exists on this computer (`claude` login writes ~/.claude/.credentials.json).
pub fn logged_in() -> bool {
    std::env::var("USERPROFILE")
        .map(|h| PathBuf::from(h).join(".claude").join(".credentials.json").is_file())
        .unwrap_or(false)
}

/// Opens a console with Claude Code; the user types /login there and finishes the browser sign-in.
pub fn login() -> Result<(), String> {
    let script = SCRIPT.get().ok_or("Claude-Worker nicht eingerichtet")?;
    let cli = script
        .parent()
        .ok_or("Sidecar-Pfad ungültig")?
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-agent-sdk")
        .join("cli.js");
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", "start", "Claude-Anmeldung", "cmd", "/K", "node"])
        .arg(&cli);
    if let Some(bash) = ["C:\\Program Files\\Git\\bin\\bash.exe", "C:\\Program Files (x86)\\Git\\bin\\bash.exe"]
        .iter()
        .map(PathBuf::from)
        .chain(std::env::var("USERPROFILE").ok().map(|h| PathBuf::from(h).join("scoop/apps/git/current/bin/bash.exe")))
        .find(|p| p.is_file())
    {
        cmd.env("CLAUDE_CODE_GIT_BASH_PATH", bash);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Anmeldung konnte nicht gestartet werden: {e}"))
}

/// Sets where `cleanup.mjs` lives (the app's resource folder when installed, else the source tree).
pub fn set_script(path: PathBuf) {
    let _ = SCRIPT.set(path);
}

fn spawn(script: &Path) -> Result<Worker, String> {
    let mut cmd = Command::new("node");
    cmd.arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Claude-Cleanup braucht Node.js ({e}). Bitte Node.js installieren"))?;
    let stdin = child.stdin.take().ok_or("Claude-Worker ohne stdin")?;
    let stdout = child.stdout.take().ok_or("Claude-Worker ohne stdout")?;
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Ok(Worker { child, stdin, lines: rx, next_id: 1 })
}

/// Sends one request and waits for its reply. Any failure kills the worker (it is respawned next time).
fn request(slot: &mut Option<Worker>, mut req: Value) -> Result<Value, String> {
    if slot.is_none() {
        let script = SCRIPT.get().ok_or("Claude-Worker nicht eingerichtet")?;
        *slot = Some(spawn(script)?);
    }
    let w = slot.as_mut().expect("worker");
    let id = w.next_id;
    w.next_id += 1;
    req["id"] = json!(id);
    let result = (|| {
        writeln!(w.stdin, "{req}").map_err(|e| format!("Claude-Worker: {e}"))?;
        w.stdin.flush().map_err(|e| format!("Claude-Worker: {e}"))?;
        loop {
            let line = w.lines.recv_timeout(REPLY_TIMEOUT).map_err(|_| "Claude antwortet nicht (Zeitüberschreitung)".to_string())?;
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if v["id"].as_u64() == Some(id) {
                return Ok(v);
            }
        }
    })();
    if result.is_err() {
        if let Some(mut dead) = slot.take() {
            let _ = dead.child.kill();
            let _ = dead.child.wait();
        }
    }
    result
}

fn friendly(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("429") || l.contains("rate limit") {
        "Claude: Limit erreicht, später erneut".into()
    } else if l.contains("login") || l.contains("not logged in") || l.contains("authenticat") {
        "Claude: nicht angemeldet (Einstellungen: Bei Claude anmelden)".into()
    } else if l.contains("exited with code") || l.contains("git-bash") {
        "Claude: Start fehlgeschlagen (Git for Windows und Anmeldung prüfen)".into()
    } else {
        format!("Claude: {e}")
    }
}

/// Cleans up `text` with Claude. Ok(None) = keep the raw text (empty or runaway answer).
pub fn cleanup(s: &Settings, system: &str, text: &str) -> Result<Option<String>, String> {
    let system = format!("{system}{ISOLATION_NOTE}");
    let words = text.split_whitespace().count() as u32;
    let prompt = format!("<transcript>\n{text}\n</transcript>");

    let mut chat = CHAT.lock().unwrap();
    let mut worker = WORKER.lock().unwrap();
    let rotate = chat.session.is_none()
        || chat.system != system
        || chat.dictations >= s.chat_rotate_after
        || chat.words + words > s.chat_rotate_words;
    if rotate {
        *chat = Chat { system: system.clone(), ..Chat::default() };
    }

    let mut req = json!({
        "model": s.claude_model,
        "system": system,
        "prompt": prompt,
        "resume": chat.session.clone(),
    });
    let mut reply = request(&mut worker, req.clone())?;
    // the stored chat may be gone (e.g. deleted by the SDK): start a fresh one once
    if reply["ok"].as_bool() != Some(true) && req["resume"].is_string() {
        eprintln!("claude: resume failed, starting a new chat");
        *chat = Chat { system: system.clone(), ..Chat::default() };
        req["resume"] = Value::Null;
        reply = request(&mut worker, req)?;
    }
    if reply["ok"].as_bool() != Some(true) {
        let err = reply["error"].as_str().unwrap_or("unbekannter Fehler");
        return Err(friendly(err));
    }

    chat.session = reply["session"].as_str().map(String::from).or(chat.session.clone());
    chat.dictations += 1;
    chat.words += words;
    let out = reply["text"].as_str().unwrap_or("");
    Ok(groq::sanitize(out, text))
}
