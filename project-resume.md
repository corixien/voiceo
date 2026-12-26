# Project Resume

> Instruction for Claude: read this whole file first. Then read every file under "Must read before any change". Do not modify anything until you have fully understood the project. Keep this file updated as you work (see "Maintenance rules").

Last updated: 2026-12-26

## 1. What this project is
Voiceo: voice dictation for Windows 10/11 on Tauri 2 (Rust backend, plain HTML/JS frontend). Hold a hotkey, speak, text is inserted at the cursor. Groq Whisper large-v3 transcribes, an LLM cleans up (punctuation, fillers, modes). Overlay bubble with spectrum bars and the Voi mascot (transparent, click-through, never takes focus). Learns from user corrections via UI Automation. Repo `corixien/voiceo` (public), branch `main`, push directly to `main`, no PRs. User speaks German, informal, mixed with English tech words; UI is DE/EN.

The desktop app was ported from Linux (Fedora/KDE, Wayland) to Windows on 2026-11-30. All Linux-only code (evdev, uinput, gtk-layer-shell, wl-clipboard, AT-SPI, polkit/udev setup, PipeWire, kxkbrc) was removed. Git history before that commit still has the Linux version.

## 2. Must read before any change
1. `README.md` - setup, features.
2. `src-tauri/src/main.rs` - app wiring, pipeline (`process_audio`, `run_pipeline`), commands, tray, autostart, overlay placement.
3. `src-tauri/src/groq.rs` - Whisper + cleanup calls, prompts, `send_retry` backoff, model fallback.
4. `src-tauri/src/audio.rs` (capture via cpal/WASAPI, VAD, filters), `hotkey.rs` (low-level keyboard hook), `output.rs` (clipboard, SendInput paste/typing).
5. `src-tauri/src/learn.rs`, `glossary.rs`, `watch.rs` - corrections list, term hints, UI Automation watcher.
6. `src/app.js`, `src/i18n.js`, `src/index.html`, `src/overlay.html`, `src/mascot.js` - UI.
7. `tools/eval/README.md` and `tools/eval/*.py` - the quality "backtest" harness.

## 3. How to navigate
- `src-tauri/` Rust crate; `config.rs` settings (`%APPDATA%\dev.voiceo.app\settings.json`, also `learned.json`, `history.json`); `data/curated.txt`, `data/auto.txt` glossary; `data/prompt_base.txt` shared with Android.
- `src-tauri/src/bin/denoise.rs` is a dev tool (RNNoise via `nnnoiseless`) used only for evaluation; `default-run = "voiceo"` in Cargo.toml.
- Flow: hotkey (WH_KEYBOARD_LL, virtual-key codes) -> record (default WASAPI input, or the device named in settings) -> resample 16k -> optional highpass/normalize -> `vad_soft` -> Whisper (primer prompt) -> LLM cleanup -> learned replacements -> insert (SendInput Unicode typing, or clipboard + Ctrl+V) -> UI Automation watch.
- Windows-specific crates: `windows` (hook, SendInput, UI Automation), `arboard` (clipboard), `tauri-plugin-autostart` (Run key, `--minimized`), `tauri-plugin-single-instance`.
- UI strings only via `data-i18n` keys in `src/i18n.js` (de/en).

## 4. Commands
Run from the repo root (PowerShell). Rust is in `%USERPROFILE%\.cargo\bin`, MSVC Build Tools are required.
- `npm install`
- `npx tauri dev` (dev run), `npx tauri build` (release + NSIS installer in `src-tauri\target\release\bundle\nsis\`).
- `cd src-tauri; cargo check`
- Eval harness: see `tools/eval/README.md`.
- Settings live in `%APPDATA%\dev.voiceo.app\settings.json`. Never print that file (it contains the API key).

## 4b. Android app (`android/`)
Native Kotlin (no Compose, no NDK, AGP 9.4.1, Gradle 9.8.1, JDK 25 ok, minSdk 29, target 35), package `dev.voiceo.app`. Pieces: `Store` (settings/learned/history JSON, same keys as desktop), `Groq` (port of groq.rs incl. retry; loads `prompt_base.txt` from shared assets, `DEFAULT_VOCAB`/`PRIMER`/mode prompts are duplicated from groq.rs: keep in sync), `Glossary`/`Learn`/`Dsp` (ports of glossary.rs, learn.rs, audio.rs incl. `vad_soft`), `Pipeline`, `Dictation` (process-wide state + listeners), `DictationService` (microphone foreground service: record, pipeline, insert), `VoiceoAccessibilityService` (overlay window of type accessibility-overlay with a WebView, text insertion by ACTION_PASTE with SET_TEXT fallback, edit watcher = port of the former AT-SPI helper, accessibility button), `MainActivity` (WebView with shared `src/index.html`, `android-shim.js` maps Tauri `invoke`/`listen` to `VoiceoBridge`, `mobile.css` = phone layout), `TriggerActivity` (invisible; reached by the launcher shortcut), `DictateTileService`, `KeyboardButton` (key-sized Voi button as accessibility overlay above the IME window; tap = toggle dictation, drag when unlocked; settings `kb_button`, `kb_button_size` dp, `kb_button_locked`, `kb_button_x` fraction, `kb_button_y` dp above keyboard).
- Shared with desktop via Gradle asset dirs: `src/` (UI, mascot, fonts) and `src-tauri/data/` (glossary, `prompt_base.txt` which `groq.rs` also `include_str!`s).
- Build/test: `cd android && ./gradlew :app:testDebugUnitTest :app:assembleDebug`. Release signing: `source ~/.config/voiceo-android/keystore.env` (key never in repo; back it up, losing it breaks updates), `VOICEO_VERSION_NAME/CODE`, `:app:assembleRelease` (on 2026-12-26 `keystore.env` was missing on the PC, so no signed APK could be built locally; CI can). Publish: `gh release create android-vX.Y.Z --prerelease <apk>`, then ALWAYS `gh release download` it and compare sha256 with the local file. CI: `.github/workflows/android-release.yml`.
- Sideloaded APKs hit Android's "restricted settings" for accessibility services: user must allow it (`android/scripts/enable-a11y.sh`). Latest release tag android-v0.5.18 (2026-12-25; does not have `insert`/`cancel`/`transcribe` yet). Older: 0.2.0 (signed v2+v3, cert SHA-256 ca05397a...06ce08, must stay identical). Audio callbacks must be posted to the main thread before touching WebViews.
- Desktop UI hook: `app.js refreshStatus` uses `window.platformChecks` when present (Android only).

Interface options (2026-12-25, details in `docs/integration.md`): `insert=false` (HTTP body / intent extra) returns the text without inserting, copying or learning; `POST /v1/cancel` / `dev.voiceo.action.CANCEL` drop a recording untranscribed; `DictateActivity` works over the lock screen.

Transcribe only (2026-12-26): the caller records and shows the audio itself, Voiceo only recognizes. Desktop `POST /v1/transcribe` (WAV body, PCM16 mono 16 kHz, max 10 MB, `Content-Type: audio/wav`), Android exported ContentProvider `dev.voiceo.app.transcribe` (`TranscribeProvider.kt`, `call("ping"|"transcribe")`). Eddie (the user's assistant, repo `eddie-assistant`) uses Voiceo as speech input and is built against exactly this contract (`docs/integration.md`): do not change names or types without changing Eddie.

The Android app is Voiceo only (no Buddy). Claude cleanup runs in its own Alpine Linux (proot, `android/app/src/main/jniLibs/arm64-v8a/`) with Claude Code installed at first setup (`Linux.kt`, `ClaudeCode.kt`). Native libs are extracted via `packaging.jniLibs.useLegacyPackaging` (not the manifest attribute, AGP refuses that). Integration for other apps: desktop HTTP API on 127.0.0.1 (`api.rs`, `docs/integration.md`) and Android intents `dev.voiceo.action.DICTATE` / `STOP` (`DictateActivity.kt`).

New release key since 2026-12-24 (old one lost): cert SHA-256 `42c943ca...cd7098`, keystore on the user's PC in `~/.voiceo-android/release.jks`, repo secrets set; CI signs releases. The older cert fingerprint above is obsolete.

## 5. Invariants and gotchas
- Overlay must never take focus (`focusable: false`, `focus: false` in tauri.conf.json) and is click-through (`set_ignore_cursor_events(true)`).
- Hotkey hook callback must stay fast: it only queues the key event; the worker thread evaluates combos. Windows drops low-level hooks that block too long.
- Keys Voiceo injects itself (paste, typing, copy) carry `LLKHF_INJECTED` and are ignored by the hook.
- Hotkeys are Windows virtual-key codes (right Ctrl = 0xA3). Esc as first key while capturing switches that hotkey off.
- Clipboard: when "keep in clipboard" is off, the clipboard is cleared 350 ms after pasting.
- Autostart: `save_settings` (re)writes the Run key according to `autostart`; Windows starts the app with `--minimized`. Minimized start hides the window only if an API key is set, otherwise the settings window opens.
- Single instance: a second start only brings the existing window to the front.
- Groq free tier: Whisper 20 requests/min; chat models 8000 tokens/min and ~1000 requests/day per model. `gpt-oss-120b` is the tightest.
- `src-tauri/target/` is large and gitignored; safe to `cargo clean`.
- Never print `settings.json` contents (API key). Remove test entries from the user's `learned.json`/`history.json` after tests.

- `insert` is fixed when a recording starts (`Recording.insert` in main.rs, `DictationService.insert`); joining callers never change it. A retry keeps it.
- The transcribe path never emits state events or the STATE broadcast (`groq::quietly` silences retry texts), never opens the mic or overlay, never types or copies; it only writes history. Keep `audio::from_wav` and `Dsp.fromWav` in step. `Content-Type: audio/wav` is required on the desktop on purpose: it forces a CORS preflight, so web pages can't use it.
- Every way a dictation can end on Android must call `Dictation.result` exactly once, or a waiting `DictateActivity` hangs. Delayed "idle" goes through `Dictation.idleAfter` so it can't hit a newer dictation.
- `DictateActivity` is `singleInstance`: STOP/CANCEL sent while it waits arrive in `onNewIntent`. It starts the microphone service in `onPostResume` (needs a visible activity). It covers the caller, so a tap stops when `insert=false` or locked.

## 6. Current state
Windows port done (2026-11-30): hotkey hook, SendInput insertion, arboard clipboard, UI Automation learning, overlay placement on the primary screen, autostart minimized, single instance, NSIS installer. The Linux code is gone. Not yet verified in this session: learning via UI Automation in real apps, overlay look on the user's monitor setup, Groq round trip with the user's own key on Android.

Backtest results (word error rate, lower is better; 48 TTS utterances, clean + noisy) from the Linux era, configuration ported to Rust: tuning set end-to-end old 12.1, new 4.7; hold-out set old 9.8, new 5.7. `llm_model=qwen/qwen3.8-27b`, `BASE_PROMPT` = P1 (`tools/eval/prompts.py`).

2026-12-25, `insert`/`cancel`/lock screen: `cargo check`, `cargo test`, Android unit tests and `assembleDebug` pass. NOT run with a microphone or on the phone.

2026-12-26, transcribe: `cargo test` (14) and Android unit tests (13) pass, `assembleDebug` passes. Desktop: one real round trip with a synthetic TTS WAV through the route and the user's configuration worked (about 2 s). NOT run: the installed app, the Android provider on a device or emulator (none set up).

## 7. Next steps
0. Transcribe on the phone: install a build with it, then `ping` and `transcribe` from Eddie (first call after a pause, with Claude cleanup). Note the provider is open to every app and spends the configured keys.
   Test with mic. PC (new build): `dictate` with `{"insert":false}` with a text editor focused (nothing typed, clipboard unchanged), without body (types as before), joined onto a hotkey dictation, `cancel`. Phone (install a build with these changes first): DICTATE from Eddie with `insert=false` and default; tap/notification stop; STOP and CANCEL intents; over the lock screen (does the microphone service start, is the result delivered, screen stays on); "nothing spoken" returns RESULT_CANCELED.
1. Test the installed app end to end: dictation in Notepad, a browser text field, and an Electron app; check that learning picks up an edit.
2. Offline language packs (user asked): not implemented. Option: `whisper-rs` + downloadable ggml model as offline fallback when Groq is rate-limited. Ask the user before building it.
3. Android: test on the phone once the user allows it (see 4b), fix what breaks, then publish stable release.
4. P4 (8 examples) vs P1 on the tuning set only (hold-out is spent).

## Maintenance rules
Update this file when structure, commands, invariants or state change. Bump "Last updated".
