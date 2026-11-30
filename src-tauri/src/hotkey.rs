//! Global hotkeys via a low-level keyboard hook (WH_KEYBOARD_LL). Codes are Windows virtual-key codes.
//!
//! The hook callback only queues the raw key event; a worker thread evaluates the hotkeys. Windows
//! removes hooks that block for too long, so nothing slow may run inside the hook procedure.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, MSG,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub type Capture = std::sync::Arc<Mutex<Option<mpsc::Sender<Vec<u16>>>>>;


/// Diagnostic log next to settings.json. Only hotkey-capture and hotkey-match events are written,
/// never ordinary typing.
pub fn diag(msg: &str) {
    use std::io::Write;
    if let Ok(dir) = std::env::var("APPDATA") {
        let path = std::path::Path::new(&dir).join("dev.voiceo.app").join("hotkey.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let _ = writeln!(f, "{ts} {msg}");
        }
    }
}

const VK_ESCAPE: u16 = 0x1B;
const LLKHF_INJECTED: u32 = 0x10;

/// Raw key events (virtual-key code, pressed) from the hook thread to the worker.
static EVENTS: Mutex<Option<mpsc::Sender<(u16, bool)>>> = Mutex::new(None);

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        // ignore keys Voiceo itself injects (paste, typing, copy)
        if kb.flags.0 & LLKHF_INJECTED == 0 {
            let msg = wparam.0 as u32;
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if down || up {
                if let Some(tx) = EVENTS.lock().ok().and_then(|g| g.clone()) {
                    let _ = tx.send((kb.vkCode as u16, down));
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Starts (once) the hook and the worker. `get_hotkeys` is re-read on every event so settings
/// changes apply instantly. `on_event(idx, true)` = hotkey `idx` pressed, `false` = released.
/// `on_key(vk)` is called for every key press (used to detect Enter). Returns false if the hook failed.
pub fn spawn(
    get_hotkeys: impl Fn() -> Vec<Vec<u16>> + Send + Sync + 'static,
    capture: Capture,
    on_event: impl Fn(usize, bool) + Send + Sync + 'static,
    on_key: impl Fn(u16) + Send + Sync + 'static,
) -> bool {
    static STARTED: AtomicBool = AtomicBool::new(false);
    static HOOK_OK: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return HOOK_OK.load(Ordering::SeqCst);
    }
    let (tx, rx) = mpsc::channel::<(u16, bool)>();
    *EVENTS.lock().unwrap() = Some(tx);

    // hook thread: installs the hook and pumps the messages Windows needs for low-level hooks
    let (ready_tx, ready_rx) = mpsc::channel::<bool>();
    std::thread::spawn(move || unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0);
        let _ = ready_tx.send(hook.is_ok());
        if hook.is_err() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let ok = ready_rx.recv().unwrap_or(false);
    HOOK_OK.store(ok, Ordering::SeqCst);
    if !ok {
        return false;
    }

    // worker: combo detection, capture mode, hold/release events
    std::thread::spawn(move || {
        let mut pressed: HashSet<u16> = HashSet::new();
        let mut captured: HashSet<u16> = HashSet::new();
        let mut active = [false; 2];
        let mut was_capturing = false;
        for (code, down) in rx {
            let capturing = capture.lock().unwrap().is_some();
            if capturing != was_capturing {
                // a capture starts or ends: forget keys and hold states from before, they may have
                // been released unseen (focus change, lock screen), which would block the new hotkey
                pressed.clear();
                captured.clear();
                active = [false; 2];
                was_capturing = capturing;
            }
            // key auto-repeat sends repeated key-down events: only the first one counts
            if down && !pressed.insert(code) {
                continue;
            }
            if !down {
                pressed.remove(&code);
            }

            // capture mode: record the biggest combo until everything is released
            if let Some(tx) = capture.lock().unwrap().as_ref() {
                if down {
                    if code == VK_ESCAPE && captured.is_empty() {
                        // Esc as the first key = switch this hotkey off
                        let _ = tx.send(vec![]);
                        continue;
                    }
                    captured.insert(code);
                } else if !captured.is_empty() && captured.iter().all(|k| !pressed.contains(k)) {
                    let mut codes: Vec<u16> = captured.drain().collect();
                    codes.sort();
                    diag(&format!("capture done {codes:?}"));
                    let _ = tx.send(codes); // all captured keys released: the held combination
                }
                continue;
            }

            if down {
                on_key(code);
            }
            let hotkeys = get_hotkeys();
            for (idx, hk) in hotkeys.iter().enumerate().take(2) {
                let all_down = !hk.is_empty() && hk.iter().all(|k| pressed.contains(k));
                if all_down && !active[idx] {
                    diag(&format!("hotkey {idx} pressed {hk:?}"));
                    active[idx] = true;
                    on_event(idx, true);
                } else if !all_down && active[idx] {
                    active[idx] = false;
                    on_event(idx, false);
                }
            }
        }
    });
    true
}

pub fn wait_capture(capture: &Capture, timeout: Duration) -> Result<Vec<u16>, String> {
    diag("capture start");
    let (tx, rx) = mpsc::channel();
    *capture.lock().unwrap() = Some(tx);
    let res = rx.recv_timeout(timeout);
    diag(&format!("capture end {res:?}"));
    *capture.lock().unwrap() = None;
    res.map_err(|_| "Keine Taste erkannt".to_string())
}

/// Human-readable name of a virtual-key code (German, as used in the UI).
pub fn label(code: u16) -> String {
    let name = match code {
        0x08 => "Rück".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "Feststelltaste".into(),
        0x1B => "Esc".into(),
        0x20 => "Leertaste".into(),
        0x21 => "Bild auf".into(),
        0x22 => "Bild ab".into(),
        0x23 => "Ende".into(),
        0x24 => "Pos1".into(),
        0x25 => "Pfeil links".into(),
        0x26 => "Pfeil oben".into(),
        0x27 => "Pfeil rechts".into(),
        0x28 => "Pfeil unten".into(),
        0x2C => "Druck".into(),
        0x2D => "Einfg".into(),
        0x2E => "Entf".into(),
        0x5B => "Win links".into(),
        0x5C => "Win rechts".into(),
        0x5D => "Menü".into(),
        0x90 => "Num".into(),
        0x91 => "Rollen".into(),
        0xA0 => "Shift links".into(),
        0xA1 => "Shift rechts".into(),
        0xA2 => "Ctrl links".into(),
        0xA3 => "Ctrl rechts".into(),
        0xA4 => "Alt links".into(),
        0xA5 => "Alt Gr".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from(code as u8).to_string(),
        0x60..=0x69 => format!("Num {}", code - 0x60),
        0x70..=0x87 => format!("F{}", code - 0x6F),
        _ => format!("Taste {code}"),
    };
    name
}
