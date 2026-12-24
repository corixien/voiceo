# Voiceo für andere Apps

Andere Programme können Voiceo nutzen, um zu diktieren, und den Pegel für eine Anzeige mitlesen.
Die Einstellungen (Groq, Deepgram, Cleanup, Wörterbuch) gelten dabei automatisch, Voiceo leitet
die Aufnahme dorthin. Die Schnittstelle ist lokal: am PC nur für `127.0.0.1`, am Handy nur für
Apps auf demselben Gerät.

## Am PC (Windows)

Voiceo lauscht auf `http://127.0.0.1:17431` (Port in den Einstellungen unter „Schnittstelle für andere Apps“).
Eine Änderung wirkt nach einem Neustart von Voiceo.

| Weg | Was passiert |
|---|---|
| `GET /v1/status` | `{"app":"voiceo","version":"…","state":"idle"}`. `state` ist `idle`, `listening` oder `thinking`. |
| `GET /v1/events` | Server-Sent Events. `event: state` mit `{state, message}`, `event: audio` mit `{rms, bands}` (etwa 50-mal pro Sekunde, während das Mikrofon an ist). `bands` sind 16 Frequenzbänder von 0 bis 1, für Balken oder Kreise. |
| `POST /v1/dictate` | Startet ein Diktat, oder wartet auf das laufende. Antwort, sobald es endet: `{"ok":true,"text":"…","raw":"…"}` oder `{"ok":false,"error":"…"}`. Zeitlimit 3 Minuten. |
| `POST /v1/stop` | Beendet das laufende Diktat (wie das Loslassen der Taste). |

Die Antworten haben bewusst keine CORS-Header: Eine Webseite im Browser kann sie nicht lesen.

### Beispiel (PowerShell)

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:17431/v1/dictate
```

### Beispiel (JavaScript, Node 18+)

```js
const r = await fetch("http://127.0.0.1:17431/v1/dictate", { method: "POST" });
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
| `startActivityForResult` mit Aktion `dev.voiceo.action.DICTATE` | Startet das Diktat (oder wartet auf das laufende). Ergebnis: `RESULT_OK` mit Extra `text`, oder `RESULT_CANCELED` mit Extra `error`. |
| `startActivity` mit Aktion `dev.voiceo.action.STOP` | Beendet das laufende Diktat. |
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
die App sollte das abfangen (`resolveActivity`).

## Grenzen

- Die Schnittstelle ist nur lokal. Es gibt keine Anmeldung: wer auf dem PC oder Handy Zugriff hat, kann diktieren lassen.
- Audio wird nicht herausgegeben, nur der Pegel und die Frequenzbänder. Der Text kommt nur an den Aufrufer, der das Diktat gestartet hat.
- Am Handy sind Pegel und Status nur sichtbar, solange Voiceo läuft (ein Diktat läuft im Vordergrund-Dienst).
