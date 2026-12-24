# Buddy in Voiceo-Android: Protokoll (24.12.2026)

## Gebaut
- Buddy 3.0.0 (Commit e064944) liegt unter `android/buddy/`, die nativen Quellen unter `android/native/`, Lizenz in `android/buddy/LICENSE`, `NOTICE` im Repo-Stamm, Quellenzeile in der App.
- Eine App: applicationId `dev.voiceo.app`, Java-Namespace `app.buddy.assistant`, sichtbarer Name Voiceo, Maskottchen als Icon und Bubble-Gesicht.
- Start: Voiceos Einstellungen. Der Assistent öffnet sich über die Karte "Assistent".
- Diktat im Assistenten: neue Engine "Voiceo" (`VoiceoDictation.java`), Standard sobald ein Groq- oder Deepgram-Key gesetzt ist, sonst der Recognizer des Handys.
- Cleanup mit Claude: `claude -p` im Linux-Container mit Abo-Login (`VoiceoBuddy.java`).
- CI baut proot und die übrigen `.so`-Dateien mit dem NDK (`android/native/build.sh`) und führt die Tests aus.

## Entscheidungen
| Entscheidung | Begründung |
|---|---|
| Nur die volle Edition (`main`, `full`, `screen`, `fdroid/Flavor`) übernommen, ohne `mcp-app`, `play`, `pair` | Auftrag erlaubt Vereinfachung; diese Teile sind andere Apps |
| `fdroid`-Flavor statt `github` | Buddys Selbst-Update würde sonst Buddy-Releases anbieten |
| `linux/` und `third_party/` nur einmal, direkt unter `assets/` (echte Kopien statt Symlinks), Zeilenenden LF | Keine doppelten Dateien; Skripte laufen im Linux-Container, CRLF würde sie brechen |
| minSdk 30, targetSdk 36 | Buddys Anforderungen |
| Die Anthropic-Key-Zeile bleibt, als Ersatz wenn Claude im Assistenten nicht angemeldet ist | Der Abo-Weg hat Vorrang (kein Key nötig); Testpunkt 3 verlangt die Zeile |
| Claude im Container: jedes Diktat ein eigener Aufruf | Die Chat-Rotation gilt nur für den API-Weg |
| Buddys Agent-Prompts im Java-Code nennen sich teils noch "Buddy" | Umbenannt sind Ressourcen und Prompt-Dateien; String-Literale sind teils Protokoll (z. B. JS-Schnittstelle `Buddy`) |
| `-PdevSuffix` baut `dev.voiceo.app.dev` | Test am Handy, ohne die installierte App oder ihre Daten anzufassen |
| Gearbeitet in einem git-Worktree | Eine zweite Sitzung arbeitete gleichzeitig im Hauptordner |

## Getestet
- `:app:testDebugUnitTest`: 19 Tests grün (Ports, Deepgram, Claude, Anbieterkette).
- `:app:assembleDebug`: ohne Fehler.
- Oberfläche im Browser mit Mock: Desktop zeigt die Claude-Anmeldung, Android Claude- und Anthropic-Zeile; Reihenfolge und An/Aus werden gespeichert.
- Handy (SM-S916B, Android 16): `dev.voiceo.app.dev` installiert, startet, Assistent-Onboarding öffnet, kein Absturz.

- Release `android-v0.4.1` (CI): Tests grün, native Bibliotheken in der APK, unsigniert. `android-v0.4.0` scheiterte an den fehlenden `libandroid-shmem`-Quellen (im lokalen Buddy-Klon nicht ausgecheckt).
- proot aus dem Release läuft auf dem Handy (`libproot.so --version` 5.1.107.102, aus `dev.voiceo.app.dev` mit diesen Bibliotheken).

## Nicht geprüft
- Echtes Diktat (Voiceo-Engine, Overlay, Einfügen, Lernen) mit echten Keys.
- Claude-Cleanup im Container: braucht Einrichtung und Anmeldung im Assistenten; Dauer pro Diktat unbekannt.
- Linux-Umgebung, Handysteuerung, Routinen, MCP am Handy. Ein lokaler Windows-Build enthält die `.so`-Dateien nicht, die baut die CI.

## Neuer Release-Schlüssel (24.12.2026)
- Zertifikat SHA-256 `42c943ca1f56e9b5ce09fad22185fc7b4259586fdb4b700595cb4e82c2cd7098`, Secrets im Repo gesetzt.
- `android-v0.4.2` ist damit signiert (versionCode 11). Installation erst nach bestätigter Deinstallation der alten App.

## Zwei Schlüssel (Stand 24.12.2026, 13:15)
- Installiert ist `android-v0.4.2` mit Zertifikat `42c943ca…7098` (`~/.voiceo-android/release.jks`).
- Danach wurden die vier Secrets mit einem zweiten Schlüssel überschrieben; `android-v0.4.3` (`ecc3bb84…77f0`) lässt sich deshalb nicht darüber installieren.
- Lösung: `android/scripts/new-release-key.ps1` erneut ausführen (verwendet den ersten Schlüssel), dann neuer Tag.

## Offen
- Der alte Release-Schlüssel ist verloren (Aussage des Nutzers, 24.12.2026). Neuen Schlüssel legt der Nutzer mit `android/scripts/new-release-key.ps1` an; danach neuer Tag. Vor der Installation muss die alte App deinstalliert werden (lokale Daten gehen verloren, vorher bestätigen lassen).
- Die Test-App `dev.voiceo.app.dev` liegt noch auf dem Handy (entfernen: `adb uninstall dev.voiceo.app.dev`).
- **Release-Signatur fehlt.** Im Repo sind keine Secrets, deshalb baut der Workflow eine unsignierte APK, die sich nicht über die installierte `dev.voiceo.app` installieren lässt. Der alte Schlüssel lag unter `~/.config/voiceo-android/` (Linux) und ist auf diesem Rechner nicht vorhanden. Er muss zum Zertifikat `ca05397a…06ce08` passen.
- Die separate App `app.buddy.assistant` ist noch installiert; ihre Daten werden nicht übernommen.
- Neue Berechtigungen (u. a. Standort, Kalender, Benachrichtigungszugriff, zweite Bedienungshilfe) und `usesCleartextTraffic` kommen aus Buddy.
