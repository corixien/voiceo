use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// One entry of a provider priority list. Lists are tried top to bottom; disabled entries are skipped.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Provider {
    /// STT: "groq" | "deepgram"; cleanup: "claude" | "groq"
    pub id: String,
    pub enabled: bool,
}

fn provider(id: &str, enabled: bool) -> Provider {
    Provider { id: id.into(), enabled }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Groq key (Whisper transcription, Groq cleanup, learning)
    pub api_key: String,
    /// Deepgram key (Nova-3 transcription)
    pub deepgram_key: String,
    /// speech-to-text providers in priority order
    pub stt_order: Vec<Provider>,
    /// cleanup providers in priority order
    pub cleanup_order: Vec<Provider>,
    /// Claude model for cleanup
    pub claude_model: String,
    /// start a new Claude chat after this many dictations (0 = every dictation is its own chat)
    pub chat_rotate_after: u32,
    /// start a new Claude chat once the dictated words in it exceed this count
    pub chat_rotate_words: u32,
    /// local interface for other programs (127.0.0.1, see docs/integration.md); restart after a change
    pub api_enabled: bool,
    pub api_port: u16,
    /// Windows virtual-key codes that make up the hotkey
    pub hotkey: Vec<u16>,
    /// "hold" (push-to-talk) or "toggle"
    pub hotkey_mode: String,
    /// virtual-key codes: select corrected text, press this to learn word corrections (empty = off)
    pub learn_hotkey: Vec<u16>,
    /// start Voiceo with Windows (minimized to the tray)
    pub autostart: bool,
    /// "auto" or ISO-639-1 code
    pub language: String,
    pub stt_model: String,
    pub llm_model: String,
    pub cleanup: bool,
    /// raw | clean | message | email | prompt | notes | custom
    pub mode: String,
    pub custom_prompt: String,
    pub dictionary: Vec<String>,
    pub auto_insert: bool,
    /// "paste" (clipboard + Ctrl+V) or "type" (simulated keystrokes)
    pub insert_method: String,
    /// "ctrl+v" or "ctrl+shift+v"
    pub paste_shortcut: String,
    pub copy_to_clipboard: bool,
    pub stt_temperature: f32,
    pub llm_temperature: f32,
    pub min_words_cleanup: u32,
    pub whisper_prompt: String,
    pub overlay: bool,
    pub max_seconds: u32,
    pub silence_threshold: f32,
    pub trim_silence: bool,
    pub history_limit: usize,
    /// "" = default microphone
    pub input_device: String,
    /// linear gain applied to the microphone signal (1.0 = off)
    pub input_gain: f32,
    pub normalize: bool,
    pub highpass: bool,
    /// watch edited text after insertion and learn corrections (needs accessibility)
    pub auto_learn: bool,
    /// "system" | "dark" | "light"
    pub theme: String,
    /// "lexend" | "anthropic" | "system"
    pub font: String,
    /// "de" | "en"
    pub ui_lang: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            deepgram_key: String::new(),
            stt_order: vec![provider("groq", true), provider("deepgram", true)],
            cleanup_order: vec![provider("claude", true), provider("groq", true)],
            claude_model: "claude-haiku-5-5".into(),
            chat_rotate_after: 20,
            chat_rotate_words: 1500,
            api_enabled: true,
            api_port: 17431,
            hotkey: vec![0xA3], // VK_RCONTROL (right Ctrl)
            hotkey_mode: "hold".into(),
            learn_hotkey: vec![],
            autostart: true,
            language: "auto".into(),
            stt_model: "whisper-large-v3".into(),
            llm_model: "qwen/qwen3.8-27b".into(),
            cleanup: true,
            mode: "clean".into(),
            custom_prompt: String::new(),
            dictionary: vec![],
            auto_insert: true,
            insert_method: "paste".into(),
            paste_shortcut: "ctrl+v".into(),
            copy_to_clipboard: true,
            stt_temperature: 0.0,
            llm_temperature: 0.2,
            min_words_cleanup: 3,
            whisper_prompt: String::new(),
            overlay: true,
            max_seconds: 300,
            silence_threshold: 0.01,
            trim_silence: true,
            history_limit: 100,
            input_device: String::new(),
            input_gain: 1.5,
            normalize: true,
            highpass: false,
            auto_learn: true,
            theme: "system".into(),
            font: "lexend".into(),
            ui_lang: "de".into(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut s: Self = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // retired Groq models -> current default
        if s.llm_model.starts_with("llama-") {
            s.llm_model = Self::default().llm_model;
        }
        // provider lists written by older versions: keep the saved order, add new providers at the end
        let d = Self::default();
        s.stt_order = merge_order(s.stt_order, d.stt_order);
        s.cleanup_order = merge_order(s.cleanup_order, d.cleanup_order);
        s
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Keeps the saved entries (dropping unknown ids and duplicates) and appends missing defaults.
fn merge_order(saved: Vec<Provider>, defaults: Vec<Provider>) -> Vec<Provider> {
    let mut out: Vec<Provider> = vec![];
    for p in saved {
        if defaults.iter().any(|d| d.id == p.id) && !out.iter().any(|o| o.id == p.id) {
            out.push(p);
        }
    }
    for d in defaults {
        if !out.iter().any(|o| o.id == d.id) {
            out.push(d);
        }
    }
    out
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HistoryItem {
    pub ts: u64,
    pub raw: String,
    pub text: String,
    pub mode: String,
    pub ms: u64,
}

pub fn load_history(path: &Path) -> Vec<HistoryItem> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_history(path: &Path, items: &[HistoryItem]) {
    if let Ok(json) = serde_json::to_string(items) {
        let _ = fs::write(path, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_order_keeps_saved_order_and_adds_new_providers() {
        let saved = vec![provider("deepgram", false), provider("unknown", true), provider("groq", true)];
        let merged = merge_order(saved, Settings::default().stt_order);
        let ids: Vec<&str> = merged.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["deepgram", "groq"]);
        assert!(!merged[0].enabled);
    }

    #[test]
    fn merge_order_drops_duplicates() {
        let saved = vec![provider("groq", true), provider("groq", false)];
        let merged = merge_order(saved, Settings::default().cleanup_order);
        assert_eq!(merged.iter().filter(|p| p.id == "groq").count(), 1);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn old_settings_file_gets_new_defaults() {
        let s: Settings = serde_json::from_str(r#"{"api_key":"gsk_x","llm_model":"qwen/qwen3.8-27b"}"#).unwrap();
        assert_eq!(s.api_key, "gsk_x");
        // missing fields come from Default: old files get the new provider lists automatically
        assert_eq!(s.stt_order.first().map(|p| p.id.as_str()), Some("groq"));
        assert_eq!(Settings::default().claude_model, "claude-haiku-5-5");
    }
}
