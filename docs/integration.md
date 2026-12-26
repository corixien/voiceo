# Voiceo für andere Apps

Andere Programme können Voiceo auf zwei Arten nutzen: Voiceo nimmt auf (Diktat, mit Pegel für eine
Anzeige zum Mitlesen), oder das Programm nimmt selbst auf und lässt nur
[transkribieren](#eigene-aufnahme-transkribieren). Die Einstellungen (Groq, Deepgram, Cleanup,
Wörterbuch) gelten in beiden Fällen automatisch. Die Schnittstelle ist lokal: am PC nur für
`127.0.0.1`, am Handy nur für Apps auf demselben Gerät.

## Am PC (Windows)

Voiceo lauscht auf `http://127.0.0.1:17431` (Port in den Einstellungen unter „Schnittstelle für andere Apps“).
Eine Änderung wirkt nach einem Neustart von Voiceo.

| Weg | Was passiert |
|---|---|
| `GET /v1/status` | `{"app":"voiceo","version":"…","state":"idle","features":["insert","cancel","transcribe"]}`. `state` ist `idle`, `listening` oder `thinking`. |
| `GET /v1/events` | Server-Sent Events. `event: state` mit `{state, message}`, `event: audio` mit `{rms, bands}` (etwa 50-mal pro Sekunde, während das Mikrofon an ist). `bands` sind 16 Frequenzbänder von 0 bis 1, für Balken oder Kreise. |
| `POST /v1/dictate` | Startet ein Diktat, oder wartet auf das laufende. Antwort, sobald es endet: `{"ok":true,"text":"…","raw":"…"}` oder `{"ok":false,"error":"…"}`. Zeitlimit 3 Minuten. Optionaler Body `{"insert":false}`, siehe unten. |
| `POST /v1/stop` | Beendet das laufende Diktat (wie das Loslassen der Taste). |
| `POST /v1/cancel` | Verwirft die laufende Aufnahme ohne Transkription: `{"ok":true,"cancelled":true}`. Ein wartendes `dictate` bekommt `{"ok":false,"error":"Abgebrochen"}`. Läuft keine Aufnahme (auch: sie wird schon verarbeitet), passiert nichts: `cancelled:false`. |
| `POST /v1/transcribe` | Transkribiert eine WAV-Datei, die der Aufrufer selbst aufgenommen hat, siehe [unten](#eigene-aufnahme-transkribieren). |

Die Antworten haben bewusst keine CORS-Header: Eine Webseite im Browser kann sie nicht lesen.

### Nur den Text holen (`insert`)

Normalerweise tippt Voiceo den Text wie beim Hotkey in das aktive Fenster. Mit dem Body `{"insert":false}`
wird er nur zurückgegeben: kein Tippen, kein Einfügen, keine Zwischenablage, kein Lernen aus Änderungen.
Im Verlauf steht das Diktat trotzdem.

- Die Option gilt für das Diktat, das dieser Aufruf startet. Schließt er sich einem laufenden an (etwa per
  Hotkey), behält dieses sein Verhalten; die Antwort mit dem Text kommt trotzdem.
- Scheitert so ein Diktat am Netz, fügt auch „Letztes Diktat wiederholen“ im Tray nichts ein; der Text steht dann im Verlauf.
- Der Body muss ein JSON-Objekt mit `Content-Length` sein (nicht chunked), sonst `400` und es wird nicht aufgenommen.
  Ohne Body gilt `insert: true`.
- **Ältere Versionen ignorieren den Body und tippen trotzdem.** Deshalb vorher prüfen, ob `features` in
  `/v1/status` den Eintrag `insert` hat.

### Beispiel (PowerShell)

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:17431/v1/dictate
```

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:17431/v1/dictate -Body '{"insert": false}'
```

### Beispiel (JavaScript, Node 18+)

```js
const r = await fetch("http://127.0.0.1:17431/v1/dictate", {
  method: "POST",
  body: JSON.stringify({ insert: false }), // weglassen, um wie beim Hotkey einzufügen
});
const { ok, text, error } = await r.json();

// Pegel mitlesen
const ev = await fetch("http://127.0.0.1:17431/v1/events");
const reader = ev.body.getReader();
// jede Zeile "data: {...}" nach "event: audio" ist ein Pegel-Ereignis
```

## Auf dem Handy (Android)

Voiceo stellt Intents bereit. Die Apps brauchen dafür keine Berechtigung.

| Intent | Was passiert |
|---|---|
| `startActivityForResult` mit Aktion `dev.voiceo.action.DICTATE` | Startet das Diktat (oder wartet auf das laufende). Ergebnis: `RESULT_OK` mit Extra `text`, oder `RESULT_CANCELED` mit Extra `error`. Optionales Boolean-Extra `insert` (Standard `true`), siehe unten. |
| `startActivity` mit Aktion `dev.voiceo.action.STOP` | Beendet das laufende Diktat. |
| `startActivity` mit Aktion `dev.voiceo.action.CANCEL` | Verwirft die laufende Aufnahme ohne Transkription. Ein wartendes `DICTATE` bekommt `RESULT_CANCELED` mit `error` „Abgebrochen“. Wird schon verarbeitet, passiert nichts. |
| Broadcast `dev.voiceo.event.STATE` | Extras `state` (String) und `message` (String). Empfänger müssen sich zur Laufzeit registrieren (`registerReceiver`). |
| Broadcast `dev.voiceo.event.AUDIO` | Extras `rms` (Float) und `bands` (FloatArray, 16 Werte). |

### Beispiel (Kotlin)

```kotlin
private val dictate = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
    if (r.resultCode == RESULT_OK) {
        val text = r.data?.getStringExtra("text").orEmpty()
        // text einfügen
    } else {
        val error = r.data?.getStringExtra("error")
        // Fehler anzeigen
    }
}

fun startDictation() {
    dictate.launch(Intent("dev.voiceo.action.DICTATE").setPackage("dev.voiceo.app"))
}
```

`setPackage` sorgt dafür, dass nur Voiceo die Anfrage bekommt. Ohne Voiceo installiert ist die Aktion nicht auflösbar,
die App sollte das abfangen (`resolveActivity`). Ab Android 11 findet `resolveActivity` Voiceo nur mit
`<queries><package android:name="dev.voiceo.app" /></queries>` im Manifest.

### Nur den Text holen (`insert`)

```kotlin
dictate.launch(Intent("dev.voiceo.action.DICTATE").setPackage("dev.voiceo.app").putExtra("insert", false))
```

- `insert = true` (Standard): Voiceo fügt den Text ins aktive Feld ein. Klappt das nicht (oder schlägt der Cleanup
  fehl), kommt `RESULT_CANCELED` mit dem Grund in `error`.
- `insert = false`: nichts wird eingefügt, kopiert oder beobachtet. Sobald es einen Text gibt, kommt `RESULT_OK`
  (bei fehlgeschlagenem Cleanup mit dem Rohtext).
- Die Option gilt für das Diktat, das dieser Aufruf startet. Schließt er sich einem laufenden an, behält dieses sein Verhalten.
- Ohne Text kommt immer `RESULT_CANCELED` mit `error` (z. B. „Keine Sprache erkannt“, „Aufnahme zu kurz“, „Abgebrochen“).
- **Ältere Versionen ignorieren `insert` und fügen selbst ein.** Ob die installierte Version es kann, zeigt sich daran,
  dass `dev.voiceo.action.CANCEL` auflösbar ist (kam zusammen mit `insert`).

### Während des Diktats

- Das Diktat-Fenster ist durchsichtig, liegt aber über der aufrufenden App: Deren Knöpfe sind solange nicht
  antippbar. Mit `insert = false` oder auf dem Sperrbildschirm **beendet ein Tipp irgendwohin das Diktat**.
  Sonst über die Benachrichtigung („Stopp“), die Schnelleinstellungs-Kachel oder die Seitentaste.
- Zurück schließt das Fenster; mit `insert = false` wird dabei auch die Aufnahme verworfen.
- Über dem Sperrbildschirm ist es benutzbar, wenn die aufrufende App dort selbst sichtbar ist (noch nicht am Gerät geprüft). Der Bildschirm bleibt
  während des Diktats an.

## Eigene Aufnahme transkribieren

Für Programme, die selbst aufnehmen und selbst anzeigen. Voiceo macht nur die Erkennung: gleiches
Modell, gleiche Nachbearbeitung und gleiches Wörterbuch wie bei einem Diktat. Es öffnet kein Mikrofon
und kein Overlay, tippt nichts, fasst die Zwischenablage nicht an, und der Text steht weder in
`/v1/events` noch im Broadcast `STATE`. Er geht nur in die Antwort (und, wie jedes Diktat, in den
Verlauf von Voiceo). Ein gleichzeitig laufendes Diktat bleibt unberührt.

Die Aufnahme ist eine WAV-Datei: **PCM 16 Bit, mono, 16 kHz, höchstens 10 MB** (gut 5 Minuten).
Schlägt nur der Cleanup fehl, kommt der Rohtext mit `ok: true`. Bei Netzproblemen wiederholt Voiceo
still; die Antwort kann dann über eine Minute dauern, das Zeitlimit des Aufrufers sollte dazu passen.

### Am PC

`POST /v1/transcribe` mit `Content-Type: audio/wav` und `Content-Length`, der Body ist die Datei.
Antwort: `{"ok":true,"text":"…","raw":"…"}` oder `{"ok":false,"error":"…"}`. Eine falsche Anfrage
bekommt `400` (kein passendes WAV), `411` (ohne Länge), `413` (zu groß) oder `415` (anderer
Content-Type), scheitert die Erkennung selbst, ist es `200` mit `ok: false`. Ob die installierte
Version das kann, zeigt `transcribe` in `features` von `/v1/status`.

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:17431/v1/transcribe -ContentType audio/wav -InFile aufnahme.wav
```

```js
// aus Node bzw. dem Electron-Hauptprozess; aus einer Webseite blockt der Browser den Aufruf
const r = await fetch("http://127.0.0.1:17431/v1/transcribe", {
  method: "POST",
  headers: { "Content-Type": "audio/wav" },
  body: wav, // Buffer oder Uint8Array
});
const { ok, text, error } = await r.json();
```

### Auf dem Handy

ContentProvider `content://dev.voiceo.app.transcribe`, nur `call`. Nutzen darf ihn nur Eddie (`app.eddie.assistant`), weil jeder
Aufruf dein Groq- bzw. Claude-Kontingent verbraucht; weitere Apps gehören in `TranscribeProvider.CALLERS`.

| Aufruf | Antwort (`Bundle`) |
|---|---|
| `call("ping")` | `ok = true`, `features` = String-Array mit `"transcribe"` (`getStringArray`). |
| `call("transcribe", null, extras)` mit `extras["audio"]` = `ParcelFileDescriptor` auf die WAV-Datei | `ok`, dazu `text` und `raw`, oder `error`. Der Aufruf blockiert, bis die Antwort da ist. |

```kotlin
// nicht im Haupt-Thread: der Aufruf wartet auf die Antwort
val voiceo = Uri.parse("content://dev.voiceo.app.transcribe")
val result = ParcelFileDescriptor.open(wavFile, ParcelFileDescriptor.MODE_READ_ONLY).use { audio ->
    contentResolver.call(voiceo, "transcribe", null, Bundle().apply { putParcelable("audio", audio) })
}
val text = if (result?.getBoolean("ok") == true) result.getString("text") else null
```

Ab Android 11 braucht die aufrufende App `<queries><package android:name="dev.voiceo.app" /></queries>`.
Ohne Voiceo oder mit einer älteren Version ist die Adresse unbekannt, `call` wirft dann
`IllegalArgumentException`. Der erste Aufruf nach längerer Pause kann mit Claude-Cleanup einige
Sekunden länger dauern, weil Claude Code erst starten muss.

## Grenzen

- Die Schnittstelle ist nur lokal. Es gibt keine Anmeldung: wer auf dem PC oder Handy Zugriff hat, kann diktieren lassen.
- Das gilt auch fürs Transkribieren am PC: Jedes Programm kann Audio einschicken und verbraucht dabei die
  eingerichteten API-Zugänge (Groq, Deepgram, Claude). Am Handy darf das nur Eddie.
- Audio wird nicht herausgegeben, nur der Pegel und die Frequenzbänder.
- Der Text eines Diktats ist nicht nur für den Aufrufer sichtbar (anders beim Transkribieren): Der Zustand `done` trägt ihn auch in `/v1/events` (jedes Programm
  am PC) und im Broadcast `dev.voiceo.event.STATE` (jede App am Handy), auch bei `insert: false`.
- Am PC wartet immer nur ein Aufrufer: Kommt ein zweites `dictate` dazu, bekommt es den Text und das erste sofort einen Fehler.
- Am Handy sind Pegel und Status nur sichtbar, solange Voiceo läuft (ein Diktat läuft im Vordergrund-Dienst).
