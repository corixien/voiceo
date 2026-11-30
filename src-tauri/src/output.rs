//! Getting text into the active window: clipboard, Ctrl+V / Ctrl+C and simulated typing (SendInput).
use crate::config::Settings;
use std::mem::size_of;
use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    VIRTUAL_KEY, VK_CONTROL, VK_RETURN, VK_SHIFT, VK_TAB,
};

const VK_C: u16 = 0x43;
const VK_V: u16 = 0x56;

fn input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Tastatureingabe von Windows abgelehnt".into())
    }
}

fn key(vk: u16, down: bool) -> Result<(), String> {
    let flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    send(&[input(vk, 0, flags)])?;
    std::thread::sleep(Duration::from_millis(4));
    Ok(())
}

fn tap(vk: u16) -> Result<(), String> {
    key(vk, true)?;
    key(vk, false)
}

/// Presses Ctrl (and Shift) + `vk`, e.g. Ctrl+V.
fn combo(vk: u16, shift: bool) -> Result<(), String> {
    key(VK_CONTROL.0, true)?;
    if shift {
        key(VK_SHIFT.0, true)?;
    }
    tap(vk)?;
    if shift {
        key(VK_SHIFT.0, false)?;
    }
    key(VK_CONTROL.0, false)
}

/// Types `text` as Unicode keystrokes, so it does not depend on the keyboard layout.
pub fn type_text(text: &str) -> Result<(), String> {
    for c in text.chars() {
        match c {
            '\n' | '\r' => {}
            '\t' => tap(VK_TAB.0)?,
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units).iter() {
                    send(&[input(0, *unit, KEYEVENTF_UNICODE), input(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)])?;
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
        if c == '\n' {
            tap(VK_RETURN.0)?;
        }
    }
    Ok(())
}

pub fn set_clipboard(text: &str) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut cb| cb.set_text(text.to_string()))
        .map_err(|e| format!("Zwischenablage: {e}"))
}

pub fn clear_clipboard() {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.clear();
    }
}

pub fn clipboard_text() -> Result<String, String> {
    arboard::Clipboard::new()
        .and_then(|mut cb| cb.get_text())
        .map_err(|e| format!("Zwischenablage lesen: {e}"))
}

/// Ctrl+C in the focused window (used by the manual learn key).
pub fn copy_selection() -> Result<(), String> {
    combo(VK_C, false)
}

/// Copies and/or inserts `text` according to settings. Returns a warning string on partial failure.
/// With "keep in clipboard" off, the clipboard is cleared again after inserting.
pub fn deliver(s: &Settings, text: &str) -> Result<Option<String>, String> {
    let keep = s.copy_to_clipboard;
    let mut typed = false;
    if s.auto_insert && s.insert_method == "type" {
        type_text(text)?;
        typed = true;
    }
    let paste = s.auto_insert && !typed;
    if keep || paste {
        set_clipboard(text)?;
    }
    if paste {
        std::thread::sleep(Duration::from_millis(60));
        combo(VK_V, s.paste_shortcut == "ctrl+shift+v")?;
    }
    if !keep && paste {
        std::thread::sleep(Duration::from_millis(350)); // let the target app read the clipboard first
        clear_clipboard();
    }
    Ok(None)
}
