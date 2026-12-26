#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod audio;
mod claude;
mod config;
mod deepgram;
mod glossary;
mod groq;
mod hotkey;
mod learn;
mod output;
mod watch;

use config::{HistoryItem, Settings};
use learn::Learned;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

const MIN_RECORDING_MS: u128 = 300;
/// Windows virtual-key code of Enter
const VK_RETURN: u16 = 0x0D;
const OVERLAY_W: f64 = 312.0;
const OVERLAY_H: f64 = 173.0;
/// distance of the overlay from the bottom edge of the work area (logical px)
const OVERLAY_LIFT: f64 = 0.0;

/// The running recording and what happens to its text. Whoever starts it decides; a caller that
/// joins it later changes nothing.
struct Recording {
    recorder: audio::Recorder,
    /// false = the text only goes back to the caller: no typing, no clipboard, no learn watcher
    insert: bool,
}

pub struct AppState {
    settings: Mutex<Settings>,
    dir: PathBuf,
    recorder: Mutex<Option<Recording>>,
    /// held while a recording starts or is cancelled
    starting: Mutex<()>,
    busy: AtomicBool,
    hook: AtomicBool,
    history: Mutex<Vec<HistoryItem>>,
    learned: Mutex<Vec<Learned>>,
    /// corrections waiting for the user's yes/no ("als Regel merken?"); never stored as rules by themselves
    suggestions: Mutex<Vec<(String, String)>>,
    last_text: Mutex<String>,
    /// audio, sample rate and `insert` of a dictation that failed, for "retry" in the tray
    failed: Mutex<Option<(Vec<f32>, u32, bool)>>,
    watcher: Mutex<Option<watch::Watcher>>,
    http: reqwest::blocking::Client,
}

impl AppState {
    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }
    fn learned_path(&self) -> PathBuf {
        self.dir.join("learned.json")
    }
    fn history_path(&self) -> PathBuf {
        self.dir.join("history.json")
    }
}

fn off_runtime<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::spawn(f).join().expect("worker thread")
}

/// Starts the global hotkey hook. Called once at startup.
fn init_input(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let handle = app.clone();
    let h2 = app.clone();
    let ok = hotkey::spawn(
        move || {
            let s = h2.state::<AppState>();
            let s = s.settings.lock().unwrap();
            vec![s.hotkey.clone(), s.learn_hotkey.clone()]
        },
        move |idx, pressed| {
            if idx == 0 {
                on_hotkey(&handle, pressed)
            } else if !pressed {
                let h = handle.clone();
                std::thread::spawn(move || learn_from_selection(&h));
            }
        },
        {
            let h = app.clone();
            move |code| {
                // Enter = message/line submitted: finalize what the user did to the dictated text
                if code == VK_RETURN {
                    if let Some(w) = h.state::<AppState>().watcher.lock().unwrap().as_ref() {
                        w.submit();
                    }
                }
            }
        },
    );
    st.hook.store(ok, Ordering::SeqCst);
    ok
}

fn emit_state(app: &AppHandle, state: &str, message: Option<&str>) {
    let _ = app.emit("voiceo://state", json!({ "state": state, "message": message }));
}

/// Removes the Windows window frame that DWM draws around a frameless window (the blue
/// Windows 10 style border): no border colour and square corners.
#[cfg(windows)]
fn remove_window_frame(w: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER};
    let Ok(raw) = w.hwnd() else { return };
    let hwnd = HWND(raw.0 as _);
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    // The overlay is created with a caption and a thick frame (tao keeps them when decorations
    // are off); those draw the classic Windows frame. Make it a plain popup without them.
    const WS_CAPTION: isize = 0x00C0_0000;
    const WS_THICKFRAME: isize = 0x0004_0000;
    const WS_SYSMENU: isize = 0x0008_0000;
    const WS_MINIMIZEBOX: isize = 0x0002_0000;
    const WS_MAXIMIZEBOX: isize = 0x0001_0000;
    const WS_POPUP: isize = 0x8000_0000u32 as isize;
    const WS_EX_WINDOWEDGE: isize = 0x0000_0100;
    const WS_EX_CLIENTEDGE: isize = 0x0000_0200;
    const WS_EX_DLGMODALFRAME: isize = 0x0000_0001;
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let style = (style & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)) | WS_POPUP;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME));
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const u32 as *const _, 4);
        let round = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
    }
}

/// Bottom edge of the primary screen's work area (above a taskbar docked at the bottom, else the screen edge).
#[cfg(windows)]
fn work_area_bottom() -> Option<(i32, i32, i32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut rect = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    Some((rect.left, rect.right, rect.bottom))
}

/// Places the overlay bottom-centre on the primary screen, on the bottom edge of the work area.
fn show_overlay(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("overlay") {
        if let Ok(Some(m)) = w.primary_monitor() {
            let scale = m.scale_factor();
            let (mp, ms) = (m.position(), m.size());
            let ow = (OVERLAY_W * scale) as i32;
            let oh = (OVERLAY_H * scale) as i32;
            let (left, right, bottom) = work_area_bottom().unwrap_or((mp.x, mp.x + ms.width as i32, mp.y + ms.height as i32));
            let x = left + (right - left - ow) / 2;
            let y = bottom - oh - (OVERLAY_LIFT * scale) as i32;
            let _ = w.set_position(PhysicalPosition::new(x, y));
        }
        // tao may restore the caption style when a window is shown: strip it again each time
        #[cfg(windows)]
        remove_window_frame(&w);
        let _ = w.show();
        #[cfg(windows)]
        remove_window_frame(&w);
    }
}

/// Plays the exit animation (state "idle"), then hides the overlay window.
fn hide_overlay_later(app: &AppHandle, ms: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let st = app.state::<AppState>();
        let free = |st: &AppState| !st.busy.load(Ordering::SeqCst) && st.recorder.lock().unwrap().is_none();
        if !free(&st) {
            return;
        }
        emit_state(&app, "idle", None);
        std::thread::sleep(Duration::from_millis(650));
        if free(&st) {
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.hide();
            }
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Registers or removes Voiceo's entry in the Windows start-up list (started minimized to the tray).
fn apply_autostart(app: &AppHandle, on: bool) {
    let al = app.autolaunch();
    let _ = if on { al.enable() } else { al.disable() };
}

fn start_recording(app: &AppHandle, insert: bool) {
    let st = app.state::<AppState>();
    // One start at a time: opening the microphone takes a moment, and a second start in that window
    // (hotkey and HTTP API) would replace the running recording together with its `insert`.
    let _starting = st.starting.lock().unwrap();
    if st.busy.load(Ordering::SeqCst) || st.recorder.lock().unwrap().is_some() {
        return;
    }
    let s = st.settings.lock().unwrap().clone();
    if s.api_key.trim().is_empty() {
        emit_state(app, "error", Some("Kein Groq API-Key gesetzt"));
        api::finish(Err("Kein Groq API-Key gesetzt".into()));
        if s.overlay {
            show_overlay(app);
            hide_overlay_later(app, 2600);
        }
        return;
    }
    if let Some(w) = st.watcher.lock().unwrap().as_ref() {
        w.flush();
    }
    match audio::start(app.clone(), s.max_seconds, s.input_device.clone(), s.input_gain) {
        Ok(recorder) => {
            *st.recorder.lock().unwrap() = Some(Recording { recorder, insert });
            if s.overlay {
                show_overlay(app);
            }
            emit_state(app, "listening", None);
        }
        Err(e) => {
            emit_state(app, "error", Some(&e));
            api::finish(Err(e.clone()));
            if s.overlay {
                show_overlay(app);
                hide_overlay_later(app, 2600);
            }
        }
    }
}

fn stop_recording(app: &AppHandle) {
    let st = app.state::<AppState>();
    let Some(Recording { recorder: rec, insert }) = st.recorder.lock().unwrap().take() else { return };
    let too_short = rec.started.elapsed().as_millis() < MIN_RECORDING_MS;
    let result = rec.stop();
    if too_short {
        api::finish(Err("Aufnahme zu kurz".into()));
        emit_state(app, "idle", None);
        hide_overlay_later(app, 0);
        return;
    }
    let (samples, rate) = match result {
        Ok(r) => r,
        Err(e) => {
            emit_state(app, "error", Some(&e));
            api::finish(Err(e.clone()));
            hide_overlay_later(app, 2600);
            return;
        }
    };
    process_audio(app, samples, rate, insert);
}

/// Throws the running recording away: nothing is transcribed. False when nothing was recording
/// (a dictation that is already being processed can't be cancelled).
fn cancel_recording(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let running = {
        let _starting = st.starting.lock().unwrap(); // a start still opening the microphone finishes first
        st.recorder.lock().unwrap().take()
    };
    let Some(running) = running else { return false };
    let _ = running.recorder.stop();
    api::finish(Err("Abgebrochen".into()));
    emit_state(app, "idle", None);
    hide_overlay_later(app, 0);
    true
}

fn add_history(app: &AppHandle, raw: String, text: String, t0: Instant) {
    let st = app.state::<AppState>();
    let (mode, limit) = {
        let s = st.settings.lock().unwrap();
        (s.mode.clone(), s.history_limit)
    };
    let item = HistoryItem {
        ts: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        raw,
        text,
        mode,
        ms: t0.elapsed().as_millis() as u64,
    };
    {
        let mut h = st.history.lock().unwrap();
        h.insert(0, item);
        h.truncate(limit.max(1));
        config::save_history(&st.history_path(), &h);
    }
    let _ = app.emit("voiceo://history", ());
}

/// A recording another program made itself (POST /v1/transcribe): the same recognition, cleanup and
/// dictionary as a dictation. No microphone, no overlay, no state events, nothing typed or copied, and a
/// running dictation is not touched. Returns (raw, text).
fn transcribe_recording(app: &AppHandle, samples: Vec<f32>) -> Result<(String, String), String> {
    let st = app.state::<AppState>();
    let s = st.settings.lock().unwrap().clone();
    let t0 = Instant::now();
    let (raw, text, _warn) = groq::quietly(|| recognize(&st, &s, &samples, audio::TARGET_RATE))?;
    *st.last_text.lock().unwrap() = text.clone();
    add_history(app, raw.clone(), text.clone(), t0);
    Ok((raw, text))
}

/// Runs transcription + cleanup + insertion on a worker thread. On transient Groq/network
/// failures the audio is kept so the user can retry from the tray without speaking again.
fn process_audio(app: &AppHandle, samples: Vec<f32>, rate: u32, insert: bool) {
    let st = app.state::<AppState>();
    st.busy.store(true, Ordering::SeqCst);
    emit_state(app, "thinking", None);
    let app = app.clone();
    std::thread::spawn(move || {
        let t0 = Instant::now();
        let backup = samples.clone();
        let res = run_pipeline(&app, samples, rate, insert);
        let st = app.state::<AppState>();
        match res {
            Ok(Some((raw, text, warn))) => {
                add_history(&app, raw.clone(), text.clone(), t0);
                api::finish(Ok((raw, text.clone())));
                st.busy.store(false, Ordering::SeqCst);
                match warn {
                    Some(w) => emit_state(&app, "error", Some(&w)),
                    None => emit_state(&app, "done", Some(&text)),
                }
                hide_overlay_later(&app, 1100);
            }
            Ok(None) => {
                api::finish(Err("Keine Sprache erkannt".into()));
                st.busy.store(false, Ordering::SeqCst);
                emit_state(&app, "idle", None);
                hide_overlay_later(&app, 0);
            }
            Err(e) => {
                eprintln!("pipeline error: {e}");
                st.busy.store(false, Ordering::SeqCst);
                let msg = if groq::is_transient(&e) {
                    *st.failed.lock().unwrap() = Some((backup, rate, insert));
                    "Dienst nicht erreichbar. Tray: Letztes Diktat wiederholen".to_string()
                } else {
                    e
                };
                api::finish(Err(msg.clone()));
                emit_state(&app, "error", Some(&msg));
                hide_overlay_later(&app, 4500);
            }
        }
    });
}

/// Tries the enabled speech-to-text providers in priority order. The first one that answers wins;
/// providers without a key are skipped.
fn transcribe_chain(http: &reqwest::blocking::Client, s: &Settings, wav: Vec<u8>, terms: &[String]) -> Result<String, String> {
    let mut last: Option<String> = None;
    for p in s.stt_order.iter().filter(|p| p.enabled) {
        let res = match p.id.as_str() {
            "groq" if !s.api_key.trim().is_empty() => groq::transcribe(http, s, wav.clone(), terms),
            "deepgram" if !s.deepgram_key.trim().is_empty() => deepgram::transcribe(http, s, wav.clone(), terms),
            _ => continue,
        };
        match res {
            Ok(t) => return Ok(t),
            Err(e) => {
                eprintln!("stt {} failed: {e}", p.id);
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| "Kein Speech-to-Text-Anbieter aktiv (Liste und API-Keys prüfen)".into()))
}

/// Tries the enabled cleanup providers in priority order. Returns the cleaned text (None = keep the
/// raw text) and the last error if every provider failed.
fn cleanup_chain(
    http: &reqwest::blocking::Client,
    s: &Settings,
    system: &str,
    context: &str,
    raw: &str,
    hints: &[(String, String)],
    terms: &[String],
) -> (Option<String>, Option<String>) {
    let mut errs: Vec<String> = vec![];
    for p in s.cleanup_order.iter().filter(|p| p.enabled) {
        let res = match p.id.as_str() {
            "claude" if claude::logged_in() => claude::cleanup(s, system, context, raw),
            "groq" if !s.api_key.trim().is_empty() => groq::cleanup(http, s, raw, hints, terms),
            _ => continue,
        };
        match res {
            Ok(out) => return (out, None), // Ok(None): the model's answer was unusable, keep the raw text
            Err(e) => errs.push(e),
        }
    }
    let err = if errs.is_empty() { None } else { Some(errs.join(" / ")) };
    (None, err)
}

const HALLUCINATIONS: &[&str] = &[
    "untertitel",
    "amara.org",
    "thanks for watching",
    "thank you for watching",
    "danke fürs zuschauen",
    "vielen dank fürs zuschauen",
    "subtitles by",
    "subscribe to",
];

/// Audio -> speech-to-text -> cleanup -> learned corrections. Nothing is delivered or stored.
/// Returns (raw, final text, optional warning).
fn recognize(st: &AppState, s: &Settings, samples: &[f32], rate: u32) -> Result<(String, String, Option<String>), String> {
    let mut pcm = audio::resample(samples, rate);
    let peak = audio::peak(&pcm);
    hotkey::diag(&format!("recorded {:.1}s, peak {peak:.4}", pcm.len() as f32 / 16_000.0));
    if peak < s.silence_threshold {
        return Err("Kein Ton aufgenommen. Mikrofon prüfen".into());
    }
    if s.highpass {
        audio::highpass(&mut pcm);
    }
    if s.trim_silence {
        match audio::vad_soft(&pcm) {
            Some(p) => pcm = p,
            None => return Err("Keine Sprache erkannt".into()),
        }
    }
    if s.normalize {
        audio::normalize(&mut pcm);
    }
    let wav = audio::to_wav(&pcm)?;
    let learned = st.learned.lock().unwrap().clone();
    let mut terms: Vec<String> = vec![];
    for t in learned.iter().map(|l| l.to.clone()).chain(s.dictionary.iter().cloned()) {
        if !terms.contains(&t) {
            terms.push(t);
        }
    }
    terms.reverse(); // newest first: the prompt budget favors recent terms
    let raw = transcribe_chain(&st.http, s, wav, &terms)?;
    hotkey::diag(&format!("transcribed {} chars", raw.chars().count()));
    let lower = raw.to_lowercase();
    if raw.is_empty() || groq::is_prompt_echo(&raw) || (raw.chars().count() < 90 && HALLUCINATIONS.iter().any(|h| lower.contains(h))) {
        return Err("Keine Sprache erkannt".into());
    }

    let words = raw.split_whitespace().count() as u32;
    let mut text = raw.clone();
    let mut warn = None;
    if s.cleanup && s.mode != "raw" && words >= s.min_words_cleanup {
        let hints = glossary::candidates(&raw, &terms);
        // the chat's system prompt is the mode only; hints and terms go with every dictation
        if let Some(system) = groq::build_system(s, &[], &[]) {
            let context = groq::context_block(&hints, &terms);
            let (out, err) = cleanup_chain(&st.http, s, &system, &context, &raw, &hints, &terms);
            match out {
                Some(t) => text = t,
                None => {
                    if let Some(e) = &err {
                        eprintln!("cleanup error: {e}");
                        warn = Some(format!("Cleanup fehlgeschlagen: {e}"));
                    }
                }
            }
        }
    }

    text = learn::apply(&text, &learned);
    Ok((raw, text, warn))
}

/// A dictation: recognize, then deliver. Returns (raw, final text, optional warning). With `insert` false
/// the text is not delivered anywhere.
fn run_pipeline(
    app: &AppHandle,
    samples: Vec<f32>,
    rate: u32,
    insert: bool,
) -> Result<Option<(String, String, Option<String>)>, String> {
    let st = app.state::<AppState>();
    let s = st.settings.lock().unwrap().clone();
    let (raw, text, warn) = recognize(&st, &s, &samples, rate)?;
    *st.last_text.lock().unwrap() = text.clone();

    if !insert {
        return Ok(Some((raw, text, warn)));
    }
    let deliver_warn = output::deliver(&s, &text)?;
    if s.auto_learn {
        if let Some(w) = st.watcher.lock().unwrap().as_ref() {
            w.track(&text);
        }
    }
    Ok(Some((raw, text, deliver_warn.or(warn))))
}

fn on_hotkey(app: &AppHandle, pressed: bool) {
    let st = app.state::<AppState>();
    let mode = st.settings.lock().unwrap().hotkey_mode.clone();
    let recording = st.recorder.lock().unwrap().is_some();
    match (mode.as_str(), pressed) {
        ("toggle", true) => {
            if recording {
                stop_recording(app)
            } else {
                start_recording(app, true)
            }
        }
        ("toggle", false) => {}
        (_, true) => start_recording(app, true),
        (_, false) => stop_recording(app),
    }
}

fn flash(app: &AppHandle, state: &str, msg: &str, ms: u64) {
    if app.state::<AppState>().settings.lock().unwrap().overlay {
        show_overlay(app);
    }
    emit_state(app, state, Some(msg));
    hide_overlay_later(app, ms);
}

/// Compares dictated text with the user's final version; the LLM derives dictionary entries.
/// Returns the number of entries learned.
fn learn_from_edit(app: &AppHandle, original: &str, corrected: &str) -> usize {
    let st = app.state::<AppState>();
    let s = st.settings.lock().unwrap().clone();
    eprintln!("[voiceo] learn: original={original:?} final={corrected:?}");
    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    if norm(original) == norm(corrected) || s.api_key.trim().is_empty() {
        return 0;
    }
    let pairs = match groq::extract_learning(&st.http, &s, original, corrected) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("learn extraction failed: {e}");
            learn::diff_pairs(original, corrected)
        }
    };
    // Automatically learned corrections must not replace short everyday words ("da", "der", "ist"):
    // one edit of a common word would otherwise change it in every dictation.
    let pairs: Vec<(String, String)> = pairs.into_iter().filter(|(from, _)| learn::plausible_auto(from)).collect();
    eprintln!("[voiceo] learn pairs: {pairs:?}");
    if pairs.is_empty() {
        return 0;
    }
    // Nothing is learned yet: the user decides per correction in the small question window.
    {
        let mut waiting = st.suggestions.lock().unwrap();
        for (from, to) in &pairs {
            if !waiting.iter().any(|(f, t)| f == from && t == to) {
                waiting.push((from.clone(), to.clone()));
            }
        }
    }
    open_suggest(app);
    pairs.len()
}

/// Shows the question window ("Als Regel merken?") or brings it to the front with the new items.
fn open_suggest(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("suggest") {
        let _ = app.emit("voiceo://suggestions", ());
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    if let Err(e) = tauri::WebviewWindowBuilder::new(app, "suggest", tauri::WebviewUrl::App("suggest.html".into()))
        .title("Voiceo")
        .inner_size(420.0, 300.0)
        .resizable(false)
        .always_on_top(true)
        .center()
        .focused(true)
        .build()
    {
        eprintln!("suggest window: {e}");
    }
}

#[tauri::command]
fn pending_suggestions(state: State<AppState>) -> Vec<(String, String)> {
    state.suggestions.lock().unwrap().clone()
}

/// Ja: the correction becomes a dictionary rule. Nein: nothing is stored, the same correction may be asked again.
#[tauri::command]
fn answer_suggestion(app: AppHandle, state: State<AppState>, from: String, to: String, yes: bool) -> Vec<(String, String)> {
    let remaining = {
        let mut waiting = state.suggestions.lock().unwrap();
        waiting.retain(|(f, t)| !(f == &from && t == &to));
        waiting.clone()
    };
    if yes {
        let mut l = state.learned.lock().unwrap();
        learn::add(&mut l, from.trim(), to.trim());
        learn::save(&state.learned_path(), &l);
        let _ = app.emit("voiceo://learned", ());
    }
    if remaining.is_empty() {
        if let Some(w) = app.get_webview_window("suggest") {
            let _ = w.close();
        }
    }
    remaining
}

/// Manual learn key: copies the current selection (the user's corrected text) and learns from it.
fn learn_from_selection(app: &AppHandle) {
    let st = app.state::<AppState>();
    let last = st.last_text.lock().unwrap().clone();
    if last.is_empty() {
        return flash(app, "error", "Noch kein Diktat zum Lernen", 2000);
    }
    if let Err(e) = output::copy_selection() {
        return flash(app, "error", &e, 2400);
    }
    std::thread::sleep(Duration::from_millis(220));
    let corrected = match output::clipboard_text() {
        Ok(t) => t.trim().to_string(),
        Err(e) => return flash(app, "error", &e, 2400),
    };
    if learn_from_edit(app, &last, &corrected) == 0 {
        return flash(app, "error", "Keine Korrektur erkannt. Text markieren, dann Lern-Taste", 2600);
    }
    *st.last_text.lock().unwrap() = corrected;
}

// ---------- commands ----------

#[tauri::command]
fn get_learned(state: State<AppState>) -> Vec<Learned> {
    state.learned.lock().unwrap().clone()
}

#[tauri::command]
fn add_learned(state: State<AppState>, from: String, to: String) -> Vec<Learned> {
    let mut l = state.learned.lock().unwrap();
    learn::add(&mut l, from.trim(), to.trim());
    learn::save(&state.learned_path(), &l);
    l.clone()
}

#[tauri::command]
fn delete_learned(state: State<AppState>, from: String, to: String) -> Vec<Learned> {
    let mut l = state.learned.lock().unwrap();
    l.retain(|x| !(x.from == from && x.to == to));
    learn::save(&state.learned_path(), &l);
    l.clone()
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<(), String> {
    settings.save(&state.settings_path())?;
    apply_autostart(&app, settings.autostart);
    *state.settings.lock().unwrap() = settings;
    Ok(())
}

#[tauri::command]
fn key_labels(codes: Vec<u16>) -> Vec<String> {
    codes.into_iter().map(hotkey::label).collect()
}

#[tauri::command(async)]
fn test_api(state: State<AppState>, key: String) -> Result<String, String> {
    let http = state.http.clone();
    let key = key.trim().to_string();
    let n = off_runtime(move || groq::check_key(&http, &key))?;
    Ok(n.to_string())
}

#[tauri::command]
fn test_deepgram(state: State<AppState>, key: String) -> Result<String, String> {
    let http = state.http.clone();
    let key = key.trim().to_string();
    let n = off_runtime(move || deepgram::check_key(&http, &key))?;
    Ok(n.to_string())
}

#[tauri::command]
fn claude_status() -> bool {
    claude::logged_in()
}

#[tauri::command]
fn claude_login() -> Result<(), String> {
    claude::login()
}

#[tauri::command]
fn list_inputs() -> Vec<String> {
    audio::list_inputs()
}

#[tauri::command]
fn get_history(state: State<AppState>) -> Vec<HistoryItem> {
    state.history.lock().unwrap().clone()
}

#[tauri::command]
fn clear_history(state: State<AppState>) {
    let mut h = state.history.lock().unwrap();
    h.clear();
    config::save_history(&state.history_path(), &h);
}

#[tauri::command]
fn system_status(state: State<AppState>) -> serde_json::Value {
    json!({
        "hook": state.hook.load(Ordering::SeqCst),
        "learn": state.watcher.lock().unwrap().is_some(),
        "api_key": !state.settings.lock().unwrap().api_key.trim().is_empty(),
        "deepgram_key": !state.settings.lock().unwrap().deepgram_key.trim().is_empty(),
        "claude": claude::logged_in(),
    })
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            let settings = Settings::load(&dir.join("settings.json"));
            let history = config::load_history(&dir.join("history.json"));
            let mut learned = learn::load(&dir.join("learned.json"));
            let mut settings = settings;
            if !settings.dictionary.is_empty() {
                // the old "custom terms" list now lives in the corrections list as plain terms
                for term in std::mem::take(&mut settings.dictionary) {
                    learn::add(&mut learned, "", &term);
                }
                learn::save(&dir.join("learned.json"), &learned);
                let _ = settings.save(&dir.join("settings.json"));
            }
            let has_key = !settings.api_key.trim().is_empty();
            let autostart = settings.autostart;
            let auto_learn = settings.auto_learn;
            app.manage(AppState {
                settings: Mutex::new(settings),
                dir,
                recorder: Mutex::new(None),
                starting: Mutex::new(()),
                busy: AtomicBool::new(false),
                hook: AtomicBool::new(false),
                history: Mutex::new(history),
                learned: Mutex::new(learned),
                suggestions: Mutex::new(Vec::new()),
                last_text: Mutex::new(String::new()),
                failed: Mutex::new(None),
                watcher: Mutex::new(None),
                http: groq::client(),
            });
            // Windows are created here (not from tauri.conf.json) so the app state exists before the
            // first page asks for settings.
            for wc in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(app, wc)?.build()?;
            }

            let handle = app.handle().clone();
            {
                let st = app.state::<AppState>();
                let s = st.settings.lock().unwrap();
                if s.api_enabled {
                    api::start(handle.clone(), s.api_port);
                }
            }
            apply_autostart(&handle, autostart);
            init_input(&handle);
            audio::warm_up();
            // installed: resource folder; development: the source tree
            let script = app
                .path()
                .resource_dir()
                .map(|d| d.join("sidecar").join("cleanup.mjs"))
                .ok()
                .filter(|p| p.exists())
                .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sidecar").join("cleanup.mjs"));
            claude::set_script(script);

            // Explicit window icon: the taskbar button otherwise shows no icon
            if let Some(w) = app.get_webview_window("main") {
                if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/icon.png")) {
                    let _ = w.set_icon(icon);
                }
            }

            // Overlay: transparent, never focused, click-through
            if let Some(w) = app.get_webview_window("overlay") {
                let _ = w.set_ignore_cursor_events(true);
                remove_window_frame(&w);
            }

            {
                let h = app.handle().clone();
                let _ = groq::NOTIFY.set(Box::new(move |msg| emit_state(&h, "thinking", Some(msg))));
            }

            // Learning from edits (UI Automation)
            if auto_learn {
                let h = app.handle().clone();
                let watcher = watch::spawn(move |orig, fin| {
                    let h = h.clone();
                    std::thread::spawn(move || {
                        learn_from_edit(&h, &orig, &fin);
                    });
                });
                *app.state::<AppState>().watcher.lock().unwrap() = watcher;
            }

            // Started by Windows (autostart) = minimized to the tray. Without an API key the
            // settings window is shown anyway, so the user can enter it.
            let minimized = std::env::args().any(|a| a == "--minimized");
            if !(minimized && has_key) {
                show_main(&handle);
            }

            // tray
            let show = MenuItem::with_id(app, "show", "Einstellungen", true, None::<&str>)?;
            let retry = MenuItem::with_id(app, "retry", "Letztes Diktat wiederholen", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &retry, &quit])?;
            TrayIconBuilder::new()
                .icon(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
                .tooltip("Voiceo")
                .menu(&menu)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "show" => show_main(app),
                    "retry" => {
                        let st = app.state::<AppState>();
                        let failed = st.failed.lock().unwrap().take();
                        if let Some((samples, rate, insert)) = failed {
                            if st.settings.lock().unwrap().overlay {
                                show_overlay(app);
                            }
                            process_audio(app, samples, rate, insert);
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            key_labels,
            test_api,
            test_deepgram,
            claude_status,
            claude_login,
            get_history,
            clear_history,
            system_status,
            get_learned,
            add_learned,
            delete_learned,
            pending_suggestions,
            answer_suggestion,
            list_inputs
        ])
        .run(tauri::generate_context!())
        .expect("error while running voiceo");
}
