# Prompt: Buddy in Voiceo-Android zusammenführen

Du arbeitest im Repo `C:\Users\Mateo\code\voiceo` (GitHub: `corixien/voiceo`, Branch `main`). Arbeite selbstständig bis alles fertig, getestet, committet, gepusht und auf dem Handy installiert ist. Bleib nicht stehen, ohne zu sagen, warum. Entscheidungen, die du selbst triffst, trägst du in `docs/buddy-merge-log.md` ein.

## Ziel

Eine einzige Android-App, **Voiceo**, die:

1. den gesamten Code von **Buddy** enthält (Repo `https://github.com/ghorbelhamdi/buddy-android`, Lizenz Apache-2.0). Buddy ist ein Chat-Assistent, der Claude Code, Codex u. a. im Linux-Container auf dem Handy betreibt, mit Bedienungshilfe, MCP-Server, Teams, Routinen usw.,
2. das Buddy-Icon durch das **Voiceo-Maskottchen** ersetzt (Vorlage: `src/mascot.js`, Icons in `android/app/src/main/res/mipmap-*`),
3. Spracheingabe über die **Voiceo-Pipeline** macht: Aufnahme, dann Speech-to-Text per sortierbarer Anbieterliste (Deepgram Nova-3 und Groq Whisper, Reihenfolge und An/Aus wie am Desktop), dann Cleanup per sortierbarer Liste (Claude, dann Groq),
4. die bestehende Voiceo-Android-Logik behält: Overlay, Einfügen, Lernen von Korrekturen, Glossar, Verlauf, Tastatur-Button, Quick-Settings-Kachel.

## Ausgangslage (bereits erledigt, nicht neu bauen)

- `android/` ist die bestehende Voiceo-Android-App (Kotlin, `dev.voiceo.app`). Sie hat Groq, Deepgram (`Deepgram.kt`), Claude über die API (`Claude.kt`, Anthropic-Key), `Pipeline.kt` mit den Provider-Ketten, `Store.kt` mit den Standardwerten. Sie nutzt die gemeinsame Oberfläche aus `src/` über `android/app/src/main/assets/android-shim.js`.
- Desktop (`src-tauri/`, `src/`) nutzt Claude über den Agent SDK mit dem Abo-Login (`~/.claude`), ohne API-Key. Am Handy gibt es kein Node.js, daher dort die API.
- Buddy liegt bereits geklont unter `C:\Users\Mateo\code\buddy-android-src` mit den Submodulen (`third_party/proot`, `third_party/libandroid-shmem`). Die Lizenzdatei ist Apache-2.0.
- Auf dem Handy (`adb` Seriennummer `R5CW60TH73W`, Samsung SM-S916B, Android 16, arm64) sind installiert: `dev.voiceo.app` (Release-signiert, mit höherem versionCode) und `app.buddy.assistant` (Buddy).
- Der Release-Workflow `.github/workflows/android-release.yml` läuft bei Tags `android-v*`. Er braucht die Repo-Secrets `VOICEO_KEYSTORE_B64`, `VOICEO_KEYSTORE_PASSWORD`, `VOICEO_KEY_ALIAS`, `VOICEO_KEY_PASSWORD`. Im Repo sind **keine Secrets hinterlegt**, deshalb entstehen unsignierte APKs. Das ist die erste Blockade, siehe unten.

## Entscheidungen, die du getroffen hast (nicht neu fragen)

- Die Android-App bleibt **Voiceo**, applicationId `dev.voiceo.app`. Das Handy-Update läuft nur über denselben Schlüssel.
- Buddys Paket `app.buddy.assistant` darf intern bleiben (Java-Namespace), damit ein späterer Upstream-Sync möglich ist. Nach außen heißt die App Voiceo.
- Claude am Handy: über den Buddy-Weg (Claude Code im Container mit Abo-Login), **kein API-Key**. Falls das nicht machbar ist, Groq als einziger Cleanup-Anbieter und das klar in der Abschlussmeldung schreiben.
- Die Spracheingabe von Buddy (Android SpeechRecognizer bzw. Parakeet/sherpa) wird durch die Voiceo-Kette ersetzt, wo diktiert wird. Der Parakeet-Weg kann als zusätzliche Option bleiben, ist aber nicht Pflicht.
- Lizenz: Buddys `LICENSE` (Apache-2.0) und ein `NOTICE` mit Hinweis auf Buddy bleiben im Repo. In der App gibt es eine Zeile mit Quellenangabe.

## Technische Hinweise (aus Erfahrung, bitte beachten)

1. **Symlinks**: Buddy hat Git-Symlinks in `app/src/main/assets/` (`linux` und `third_party`). Auf Windows ohne Entwicklermodus kommen sie als Textdateien an, und das Gradle-Skript bricht ab (`assets-pick file ... is missing`). Ersetze sie im Repo durch echte Kopien der Ordner `linux/` und `third_party/`.
2. **Native Bibliotheken**: `native/build.sh` baut proot und die STT-Bibliothek und braucht Bash plus NDK. Auf Windows ist das fragil. Falls es lokal nicht läuft, baue die nativen Teile in einem Linux-Container oder in der CI (ubuntu) und lege die `.so`-Dateien unter `jniLibs/arm64-v8a` ab. Dokumentiere den Weg in der README.
3. **Gradle**: Buddy hat eine eigene Editionsliste (`tools/editions.list`) und mehrere Module (`app`, `mcp-app`). Vereinfache sie auf das, was Voiceo braucht. Die `mcp`-Edition ist optional. Nutze JDK 17 bis 25 und das vorhandene Android-SDK (`ANDROID_HOME`, Platform 36/37, build-tools).
4. **Voiceo-Android-Gradle** (`android/app/build.gradle.kts`) nutzt `compileSdk 37`, `minSdk 29`, `assets.directories.add("../../src")` für die gemeinsame Oberfläche. Diese Einstellungen musst du mit Buddys Anforderungen zusammenführen. Buddys Mindest-SDK liegt für die volle Version bei 30.
5. **Versionscode**: Das Handy hat bereits `versionCode 7`. Der Release-Workflow setzt `VOICEO_VERSION_CODE=$GITHUB_RUN_NUMBER`, das ist hoch genug. Für lokale Debug-Builds setze `VOICEO_VERSION_CODE` höher als 7, sonst schlägt die Installation mit Downgrade fehl.
6. **Signatur**: `adb install -r` schlägt fehl, wenn die Signatur nicht zur installierten App passt (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`). Installiere deshalb nur signierte Releases mit dem Schlüssel aus den Secrets.
7. **Keine Geheimnisse ins Repo**: keine Keys, keine Keystores, keine `local.properties` mit Pfaden zu Keys. Prüfe mit `git status` und `git diff --cached` vor jedem Commit.

## Tests (alle müssen grün sein, bevor du pushst)

1. `cd android && ./gradlew :app:testDebugUnitTest` (JVM-Tests, inklusive `PortsTest`). Ergänze Tests für `Deepgram` (Anfrage-Aufbau, Keyterms, 400-Fallback), `Claude` (Rotation nach N Diktaten und nach Wörtern, Bereinigung von `<think>`) und `Pipeline`-Ketten (Reihenfolge, Deaktivieren, Überspringen ohne Key). Mit einem fake `HttpURLConnection` oder einer lokalen Funktion, die die Anfrage baut, ohne Netz.
2. `./gradlew :app:assembleDebug` muss ohne Fehler durchlaufen.
3. Oberfläche: Die gemeinsame `src/index.html` testest du in einem Browser mit Tauri-Mock (siehe `docs/` oder baue einen kleinen Mock wie in `scratchpad`). Prüfe die Listen (Reihenfolge, An/Aus, Hinweistexte) und dass auf Android die Anthropic-Zeile und auf dem Desktop die Claude-Anmeldung sichtbar ist.
4. **Handy**: Install über den Release-Workflow (Tag `android-vX.Y.Z`, danach `gh release download` und `adb -s R5CW60TH73W install -r <apk>`). Prüfe danach mit `adb shell pidof dev.voiceo.app` und `adb logcat -d | grep -i -E "voiceo|buddy|FATAL"`, dass die App startet und nicht abstürzt. Ein Screenshot per `adb shell screencap -p` ist Beweis genug.
5. Ein echtes Diktat am Handy kannst du nicht automatisch auslösen. Teste die Pipeline deshalb mit einer WAV-Datei über einen Test-Einstiegspunkt in einem Debug-Build, oder markiere den Punkt klar als "nicht geprüft" in der Abschlussmeldung.

## Stopp-Regeln (wichtig)

Frag nur, wenn es nicht anders geht. Das sind die einzigen Fälle:

- Ein Secret oder ein Schlüssel fehlt und kann nur der Nutzer setzen (siehe unten).
- Die alte App `dev.voiceo.app` auf dem Handy muss deinstalliert werden, weil die Signatur nicht passt. Das löscht lokale App-Daten. **Erst fragen.**
- Etwas Destruktives: Daten löschen, Git-Historie umschreiben, `--force` pushen. **Nicht tun.**

Alles andere entscheidest du selbst. Dokumentiere jede Entscheidung mit Begründung in `docs/buddy-merge-log.md`.

## Bekannte Blockade 1: Release-Keystore fehlt

Der Release-Workflow hat keine Secrets. Das musst du als Nutzer tun, nicht der Agent:

1. GitHub-Repo `corixien/voiceo` → Settings → Secrets and variables → Actions → New repository secret.
2. Die Namen: `VOICEO_KEYSTORE_B64` (Base64 der `.jks`-Datei), `VOICEO_KEYSTORE_PASSWORD`, `VOICEO_KEY_ALIAS`, `VOICEO_KEY_PASSWORD`.

Solange das fehlt, schreibe in die Log-Datei, dass nur unsignierte APKs entstehen, und baue alles bis zur Installation. Wenn die Secrets da sind, starte einen neuen Tag-Release und installiere.

## Abschluss

Am Ende:

1. Alles committen und pushen (kleine, saubere Commits, Branch `main`, keine Force-Pushes).
2. Einen Tag `android-vX.Y.Z` setzen, Release abwarten, APK auf das Handy installieren, Start prüfen.
3. `docs/buddy-merge-log.md` vervollständigen: was gebaut wurde, was getestet wurde, was nicht getestet wurde, offene Punkte, Entscheidungen.
4. Eine kurze Abschlussmeldung auf Deutsch: was funktioniert, was nicht, was der Nutzer selbst tun muss.
