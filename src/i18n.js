// UI strings. Keys are used via data-i18n / data-i18n-ph in HTML and t() in JS.
window.I18N = {
  de: {
    tagline: "Sprich. Es erscheint.",
    "nav.general": "Allgemein", "nav.output": "Ausgabe", "nav.modes": "Modi", "nav.dict": "Wörterbuch", "nav.history": "Verlauf", "nav.advanced": "Erweitert",
    ready: "Bereit", incomplete: "Setup unvollständig", checking: "Prüfe…",

    "general.sub": "Hotkey, Mikrofon, Groq.",
    "groq": "Groq", "apikey": "API-Key", "apikey.hint": "Bleibt lokal.", "test": "Testen", "testing": "Teste…",
    "apikeys": "API-Keys", "deepgram.hint": "Nova-3 für Transkription.", "anthropic.hint": "Claude für die Nachbearbeitung.",
    "stt.list": "Transkription · Reihenfolge", "stt.list.hint": "Oben wird zuerst versucht. Fällt ein Anbieter aus, kommt der nächste dran. Ziehen oder Pfeile nutzen.",
    "cleanup.list": "Nachbearbeitung · Reihenfolge", "cleanup.list.hint": "Claude ist der Standard, Groq springt bei Ausfall ein. Anbieter ohne Key werden übersprungen.",
    "up": "nach oben", "down": "nach unten", "nokey": "kein API-Key", "prio.ready": "bereit",
    "claude.model": "Claude-Modell", "chatrot": "Chat neu starten nach", "chatrot.hint": "Anzahl Diktate in einem Claude-Chat. 0 = jedes Diktat eigener Chat.", "chatrot.words": "… oder nach so vielen Wörtern",
    "connected": "Verbunden, {n} Modelle",
    "dictation": "Diktat", "hotkey": "Hotkey", "hotkey.hint": "Beliebig viele Tasten. Esc = aus.", "change": "Ändern", "press": "Taste drücken…", "off": "aus",
        "behavior": "Verhalten", "hold": "Halten", "toggle": "Umschalten",
    "mic": "Mikrofon", "mic.default": "Eingebautes Mikrofon (automatisch)",
    "dictlang": "Diktat-Sprache", "lang.auto": "Automatisch (DE/EN)",
    "overlay": "Overlay",
    "system": "System",
    "chk.key": "API-Key", "chk.key.ok": "Gesetzt", "chk.key.bad": "Fehlt",
    "chk.hotkey": "Globaler Hotkey", "chk.hotkey.ok": "Aktiv", "chk.hotkey.bad": "Nicht aktiv",
    "chk.insert": "Einfügen", "chk.insert.ok": "Bereit (Tastatureingabe)",
    "chk.learn": "Auto-Lernen", "chk.learn.ok": "Bereit (UI Automation)", "chk.learn.bad": "Nicht aktiv",
    "autostart": "Mit Windows starten", "autostart.hint": "Startet minimiert im Infobereich.",

    "output.sub": "Was mit dem Text passiert.",
    "autoinsert": "Automatisch einfügen", "method": "Methode", "paste": "Einfügen", "type": "Tippen",
    "shortcut": "Einfüge-Kürzel", "keepclip": "In Zwischenablage behalten", "keepclip.hint": "Aus = nach dem Einfügen gelöscht.",

    "modes.sub": "Wie der Text aufbereitet wird.",
    "cleanup": "Nachbearbeitung",
    "mode.raw": "Roh", "mode.raw.d": "Nur Whisper",
    "mode.clean": "Sauber", "mode.clean.d": "Textnah",
    "mode.message": "Nachricht", "mode.message.d": "Locker",
    "mode.email": "E-Mail", "mode.email.d": "Formell",
    "mode.prompt": "Prompt", "mode.prompt.d": "Für KI",
    "mode.notes": "Notizen", "mode.notes.d": "Stichpunkte",
    "mode.custom": "Eigener", "mode.custom.d": "Dein Prompt",
    "customprompt": "Eigener Prompt", "customprompt.ph": "z. B. Als Jira-Ticket formulieren.",

    "dict.sub": "Aus deinen Korrekturen gelernt.",
    "learning": "Lernen", "autolearn": "Automatisch lernen", "autolearn.hint": "Beobachtet das Feld nach dem Einfügen.",
    "hotkey.timeout": "Keine Taste erkannt. Klick auf Ändern, dann Taste(n) drücken.", "learnkey": "Lern-Taste", "learnkey.hint": "Text markieren, Tasten drücken. Esc = aus.", "learned": "Korrekturen & Begriffe",
    "learned.empty": "Noch nichts gelernt.", "nomatch": "Keine Treffer.", "times": "{n}× gelernt", "wrong": "falsch (optional)", "right": "richtig / Begriff", "search": "Suchen…", "term": "Begriff", "add": "Hinzufügen", "remove": "Entfernen",

    "history.sub": "Letzte Diktate.", "clear": "Löschen", "history.empty": "Noch keine Diktate.", "copy": "Kopieren", "copied": "Kopiert", "raw": "Roh",

    "advanced.sub": "Modelle und Feintuning.",
    "appearance": "Darstellung", "theme": "Design", "theme.system": "System", "theme.dark": "Dunkel", "theme.light": "Hell",
    "font": "Schrift", "font.anthropic": "Anthropic Sans", "font.lexend": "Lexend Deca", "font.system": "System",
    "uilang": "Sprache der App",
    "models": "Modelle", "stt": "Transkription", "llm": "Nachbearbeitung",
    "audio": "Audio", "highpass": "Rumpelfilter", "normalize": "Lautstärke angleichen", "trim": "Stille kürzen",
    "gain": "Eingangsverstärkung", "gain.hint": "1 = aus, 1.5 = ca. +3,5 dB, 3 = ca. +10 dB.", "silence": "Stille-Schwelle", "maxlen": "Max. Länge (s)",
    "quality": "Qualität", "sttTemp": "Whisper-Temperatur", "llmTemp": "Cleanup-Temperatur", "minWords": "Cleanup ab Wörtern",
    "whisperctx": "Whisper-Kontext", "histsize": "Verlauf-Größe",

    saved: "Gespeichert", error: "Fehler",
    "ov.done": "Eingefügt",
  },
  en: {
    tagline: "Speak. It appears.",
    "nav.general": "General", "nav.output": "Output", "nav.modes": "Modes", "nav.dict": "Dictionary", "nav.history": "History", "nav.advanced": "Advanced",
    ready: "Ready", incomplete: "Setup incomplete", checking: "Checking…",

    "general.sub": "Hotkey, microphone, Groq.",
    "groq": "Groq", "apikey": "API key", "apikey.hint": "Stays local.", "test": "Test", "testing": "Testing…",
    "apikeys": "API keys", "deepgram.hint": "Nova-3 for transcription.", "anthropic.hint": "Claude for cleanup.",
    "stt.list": "Transcription · order", "stt.list.hint": "The top entry is tried first. If a provider fails, the next one is used. Drag or use the arrows.",
    "cleanup.list": "Cleanup · order", "cleanup.list.hint": "Claude is the default, Groq takes over on failure. Providers without a key are skipped.",
    "up": "move up", "down": "move down", "nokey": "no API key", "prio.ready": "ready",
    "claude.model": "Claude model", "chatrot": "Start new chat after", "chatrot.hint": "Dictations per Claude chat. 0 = every dictation gets its own chat.", "chatrot.words": "… or after this many words",
    "connected": "Connected, {n} models",
    "dictation": "Dictation", "hotkey": "Hotkey", "hotkey.hint": "Any number of keys. Esc = off.", "change": "Change", "press": "Press a key…", "off": "off",
        "behavior": "Behavior", "hold": "Hold", "toggle": "Toggle",
    "mic": "Microphone", "mic.default": "Built-in microphone (automatic)",
    "dictlang": "Dictation language", "lang.auto": "Automatic (DE/EN)",
    "overlay": "Overlay",
    "system": "System",
    "chk.key": "API key", "chk.key.ok": "Set", "chk.key.bad": "Missing",
    "chk.hotkey": "Global hotkey", "chk.hotkey.ok": "Active", "chk.hotkey.bad": "Inactive",
    "chk.insert": "Insert", "chk.insert.ok": "Ready (keyboard input)",
    "chk.learn": "Auto-learn", "chk.learn.ok": "Ready (UI Automation)", "chk.learn.bad": "Inactive",
    "autostart": "Start with Windows", "autostart.hint": "Starts minimized in the tray.",

    "output.sub": "What happens to the text.",
    "autoinsert": "Insert automatically", "method": "Method", "paste": "Paste", "type": "Type",
    "shortcut": "Paste shortcut", "keepclip": "Keep in clipboard", "keepclip.hint": "Off = cleared after pasting.",

    "modes.sub": "How the text is polished.",
    "cleanup": "Cleanup",
    "mode.raw": "Raw", "mode.raw.d": "Whisper only",
    "mode.clean": "Clean", "mode.clean.d": "Close to spoken",
    "mode.message": "Message", "mode.message.d": "Casual",
    "mode.email": "Email", "mode.email.d": "Formal",
    "mode.prompt": "Prompt", "mode.prompt.d": "For AI",
    "mode.notes": "Notes", "mode.notes.d": "Bullets",
    "mode.custom": "Custom", "mode.custom.d": "Your prompt",
    "customprompt": "Custom prompt", "customprompt.ph": "e.g. Write it as a Jira ticket.",

    "dict.sub": "Learned from your corrections.",
    "learning": "Learning", "autolearn": "Learn automatically", "autolearn.hint": "Watches the field after pasting.",
    "hotkey.timeout": "No key detected. Click Change, then press the key(s).", "learnkey": "Learn key", "learnkey.hint": "Select text, press the keys. Esc = off.", "learned": "Corrections & terms",
    "learned.empty": "Nothing learned yet.", "nomatch": "No matches.", "times": "learned {n}×", "wrong": "wrong (optional)", "right": "right / term", "search": "Search…", "term": "Term", "add": "Add", "remove": "Remove",

    "history.sub": "Recent dictations.", "clear": "Clear", "history.empty": "No dictations yet.", "copy": "Copy", "copied": "Copied", "raw": "Raw",

    "advanced.sub": "Models and fine-tuning.",
    "appearance": "Appearance", "theme": "Theme", "theme.system": "System", "theme.dark": "Dark", "theme.light": "Light",
    "font": "Font", "font.anthropic": "Anthropic Sans", "font.lexend": "Lexend Deca", "font.system": "System",
    "uilang": "App language",
    "models": "Models", "stt": "Transcription", "llm": "Cleanup",
    "audio": "Audio", "highpass": "Rumble filter", "normalize": "Level audio", "trim": "Trim silence",
    "gain": "Input gain", "gain.hint": "1 = off, 1.5 = about +3.5 dB, 3 = about +10 dB.", "silence": "Silence threshold", "maxlen": "Max length (s)",
    "quality": "Quality", "sttTemp": "Whisper temperature", "llmTemp": "Cleanup temperature", "minWords": "Cleanup from words",
    "whisperctx": "Whisper context", "histsize": "History size",

    saved: "Saved", error: "Error",
    "ov.done": "Inserted",
  },
};
window.LANG = "de";
window.t = (k, vars) => {
  let s = (window.I18N[window.LANG] || {})[k] ?? window.I18N.de[k] ?? k;
  if (vars) for (const [a, b] of Object.entries(vars)) s = s.replace(`{${a}}`, b);
  return s;
};
