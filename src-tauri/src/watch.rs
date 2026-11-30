//! Learns from edits: after Voiceo inserted a text, watch the focused text field (UI Automation)
//! and report the user's final version of that passage once they are done with it.
//!
//! Finalizing happens when the focus leaves the field, the user presses Enter (see main.rs),
//! the field stays unchanged for a while, or a new dictation starts.
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationValuePattern,
    UIA_TextPatternId, UIA_ValuePatternId,
};

const IDLE_FINALIZE: Duration = Duration::from_secs(45);
const BIND_TIMEOUT: Duration = Duration::from_secs(6);
const TICK: Duration = Duration::from_millis(500);
const CONTEXT_CHARS: usize = 30;

enum Cmd {
    Track(String),
    Flush,
    Submit,
}

pub struct Watcher {
    tx: Sender<Cmd>,
}

impl Watcher {
    /// A new dictation was inserted: start looking for it in the focused field.
    pub fn track(&self, text: &str) {
        let _ = self.tx.send(Cmd::Track(text.to_string()));
    }
    pub fn flush(&self) {
        let _ = self.tx.send(Cmd::Flush);
    }
    /// Enter was pressed: the message/line is done, finalize what the user did to it.
    pub fn submit(&self) {
        let _ = self.tx.send(Cmd::Submit);
    }
}

struct Track {
    original: String,
    element: IUIAutomationElement,
    prefix: String,
    suffix: String,
    region: String,
    changed: Instant,
}

/// `on_final(original, final_text)` is called from the watcher thread.
pub fn spawn(on_final: impl Fn(String, String) + Send + 'static) -> Option<Watcher> {
    let (tx, rx) = mpsc::channel::<Cmd>();
    let (ready_tx, ready_rx) = mpsc::channel::<bool>();
    std::thread::spawn(move || {
        let automation = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        };
        let Some(automation) = automation else {
            let _ = ready_tx.send(false);
            return;
        };
        let _ = ready_tx.send(true);
        run(&automation, rx, on_final);
    });
    if ready_rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false) {
        Some(Watcher { tx })
    } else {
        None
    }
}

fn run(automation: &IUIAutomation, rx: Receiver<Cmd>, on_final: impl Fn(String, String)) {
    let mut pending: Option<(String, Instant)> = None;
    let mut track: Option<Track> = None;
    let finalize = |track: &mut Option<Track>, on_final: &dyn Fn(String, String)| {
        if let Some(tr) = track.take() {
            if !same_text(&tr.region, &tr.original) && !tr.region.trim().is_empty() {
                on_final(tr.original, tr.region.trim().to_string());
            }
        }
    };
    loop {
        match rx.recv_timeout(TICK) {
            Ok(Cmd::Track(text)) => {
                finalize(&mut track, &on_final);
                pending = Some((text, Instant::now()));
                try_bind(automation, &mut pending, &mut track);
            }
            Ok(Cmd::Flush) => finalize(&mut track, &on_final),
            Ok(Cmd::Submit) => {
                finalize(&mut track, &on_final);
                pending = None;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        if let Some((_, since)) = &pending {
            if since.elapsed() > BIND_TIMEOUT {
                pending = None;
            }
        }
        if pending.is_some() {
            try_bind(automation, &mut pending, &mut track);
        }
        if let Some(tr) = track.as_mut() {
            let focused = unsafe { automation.GetFocusedElement().ok() };
            let same_field = focused
                .as_ref()
                .map(|f| unsafe { automation.CompareElements(f, &tr.element).map(|b| b.as_bool()).unwrap_or(false) })
                .unwrap_or(false);
            if !same_field {
                finalize(&mut track, &on_final);
                continue;
            }
            match element_text(&tr.element) {
                None => {
                    if tr.changed.elapsed() > Duration::from_secs(1) {
                        finalize(&mut track, &on_final);
                    }
                }
                Some(text) => {
                    if let Some(region) = extract(&text, &tr.prefix, &tr.suffix) {
                        if region != tr.region {
                            tr.region = region;
                            tr.changed = Instant::now();
                        }
                    }
                    if tr.changed.elapsed() > IDLE_FINALIZE {
                        finalize(&mut track, &on_final);
                    }
                }
            }
        }
    }
}

/// Looks for the pending dictation in the focused field and starts tracking it there.
fn try_bind(automation: &IUIAutomation, pending: &mut Option<(String, Instant)>, track: &mut Option<Track>) {
    let Some((orig, _)) = pending.as_ref() else { return };
    let Some(element) = (unsafe { automation.GetFocusedElement().ok() }) else { return };
    let Some(text) = element_text(&element) else { return };
    let Some(idx) = text.rfind(orig.as_str()) else { return };
    let before = &text[..idx];
    let after = &text[idx + orig.len()..];
    *track = Some(Track {
        original: orig.clone(),
        element,
        prefix: last_chars(before, CONTEXT_CHARS),
        suffix: after.chars().take(CONTEXT_CHARS).collect(),
        region: orig.clone(),
        changed: Instant::now(),
    });
    *pending = None;
}

fn last_chars(s: &str, n: usize) -> String {
    let mut out: Vec<char> = s.chars().rev().take(n).collect();
    out.reverse();
    out.into_iter().collect()
}

fn same_text(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Current version of the dictated passage inside the full field text.
fn extract(text: &str, prefix: &str, suffix: &str) -> Option<String> {
    let start = if prefix.is_empty() {
        0
    } else {
        text.rfind(prefix)? + prefix.len()
    };
    let end = if suffix.is_empty() {
        text.len()
    } else {
        start + text.get(start..)?.find(suffix)?
    };
    text.get(start..end).map(str::to_string)
}

/// Full text of a field: ValuePattern (edit fields), else TextPattern (rich text, browsers).
/// Password fields are never read.
fn element_text(element: &IUIAutomationElement) -> Option<String> {
    unsafe {
        if element.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(true) {
            return None;
        }
        if let Ok(p) = element.GetCurrentPattern(UIA_ValuePatternId) {
            if let Ok(vp) = p.cast::<IUIAutomationValuePattern>() {
                if let Ok(v) = vp.CurrentValue() {
                    return Some(v.to_string());
                }
            }
        }
        if let Ok(p) = element.GetCurrentPattern(UIA_TextPatternId) {
            if let Ok(tp) = p.cast::<IUIAutomationTextPattern>() {
                if let Ok(range) = tp.DocumentRange() {
                    if let Ok(t) = range.GetText(-1) {
                        return Some(t.to_string());
                    }
                }
            }
        }
    }
    None
}
