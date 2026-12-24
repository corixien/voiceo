# Voiceo

Voice dictation for Windows powered by Groq. Hold a hotkey, speak, text appears at your cursor.

- Whisper large-v3 on Groq for transcription, then an LLM cleanup (punctuation, fillers, modes)
- Overlay bubble with reactive spectrum bars and the Voi mascot (transparent, click-through, never takes focus)
- Learns from your corrections: a searchable list of corrections and terms, filled automatically from edits you make after dictating (UI Automation) or by hand
- Global hotkey via a low-level keyboard hook (any key combination, Esc = off), insertion by clipboard paste (Ctrl+V) or simulated keystrokes (SendInput, layout independent)
- Retries Groq rate limits and network errors automatically; a failed dictation can be repeated from the tray without speaking again
- Starts with Windows, minimized to the tray
- German and English UI, themes, font choice

## Setup (Windows 10/11)

Requirements: [Node.js](https://nodejs.org), [Rust](https://rustup.rs) (MSVC toolchain) and the Visual Studio Build Tools with the "Desktop development with C++" workload. WebView2 is already part of Windows 10/11.

```powershell
npm install
cd src-tauri\sidecar; npm install; cd ..\..
npm run tauri build
```

The `sidecar` folder holds the Claude cleanup worker (Claude Agent SDK). It needs its own `npm install` and is bundled into the installer. Claude cleanup runs it with Node.js, so Node.js must be on the PATH of the installed app too.

The build produces an installer in `src-tauri\target\release\bundle\nsis\`. Run it once; Voiceo then starts with Windows, minimized to the tray. Open it from the tray icon to enter your API keys: Groq (free at console.groq.com), optional Deepgram (Nova-3) and Anthropic (Claude cleanup) and check the status list on the General page.

Development: `npm run tauri dev`.

Pick a rarely used hotkey (default: right Ctrl). Combinations like Ctrl+Alt+Space are often claimed by other programs.

## Android

`android/` is a native Kotlin app with the same pipeline (Groq Whisper, LLM cleanup, learned corrections, glossary), the same settings UI (`src/` runs in a WebView) and the same Voi mascot. The bubble pops out of the camera cutout. Builds are published as APKs under GitHub Releases (tags `android-v*`).

- Enable the **Voiceo accessibility service** once (Settings, Accessibility): it draws the overlay, inserts the text into the focused field and watches that field to learn your corrections.
- Start/stop a dictation with the key-sized Voi button above the keyboard (position, size and lock in Settings), the Quick Settings tile, the launcher shortcut or the accessibility button. Tap once to start, again to insert.
- Sideloaded APKs are blocked by Android's "restricted settings" for accessibility services. Lift it over adb: `android/scripts/enable-a11y.sh dev.voiceo.app dev.voiceo.app.VoiceoAccessibilityService`.
- With "keep in clipboard" off, text is inserted with ACTION_SET_TEXT and the clipboard is never touched (keyboard clipboard histories would record a paste).
- Build: `cd android && ./gradlew :app:assembleDebug` (JDK 17-25, Android SDK in `local.properties`). Releases are signed with `VOICEO_KEYSTORE*` env vars.

## Learning in other apps

Learning reads the text field Voiceo inserted into through Windows UI Automation. Standard edit controls, browsers and Electron apps (Claude Desktop, VS Code, ...) expose their text this way. Password fields are never read.

## Quality tooling

`tools/eval` contains a backtesting harness: synthetic speech with ground truth, run through the same preprocessing, Whisper and cleanup steps, scored by word error rate. See `tools/eval/README.md`.

## Notes

Groq free tier limits apply (Whisper 20 requests per minute, chat models 8000 tokens per minute). `project-resume.md` holds the current development state for new sessions.

## Android: Assistent (Buddy)

Die Android-App enthält [Buddy](https://github.com/ghorbelhamdi/buddy-android) (Apache-2.0, siehe `NOTICE`) unter `android/buddy/`.
Bauen: `cd android && ./gradlew :app:testDebugUnitTest :app:assembleDebug` (JDK 17 bis 25, Android-SDK 37). Mit `-PdevSuffix` installiert sich der Debug-Build neben der Release-App.

Die nativen Bibliotheken (proot für die Linux-Umgebung) baut `android/native/build.sh` mit dem NDK; der Release-Workflow macht das auf Ubuntu.
Lokal unter Linux: `ANDROID_NDK_HOME=<ndk> bash android/native/build.sh`. Ohne diese Dateien startet die App, die Linux-Umgebung des Assistenten aber nicht.
