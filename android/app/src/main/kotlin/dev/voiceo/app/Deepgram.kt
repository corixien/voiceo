package dev.voiceo.app

import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** Deepgram Nova-3 speech-to-text. Port of src-tauri/src/deepgram.rs. */
class Deepgram(private val open: (URL) -> HttpURLConnection = { it.openConnection() as HttpURLConnection }) {
    private val base = "https://api.deepgram.com/v1"
    private val maxKeyterms = 50

    private class Resp(val code: Int, val body: String)

    private fun once(path: String, key: String, body: ByteArray?): Resp {
        val c = open(URL(base + path))
        try {
            c.connectTimeout = 8_000
            c.readTimeout = 60_000
            c.setRequestProperty("Authorization", "Token $key")
            if (body != null) {
                c.requestMethod = "POST"
                c.doOutput = true
                c.setRequestProperty("Content-Type", "audio/wav")
                c.setFixedLengthStreamingMode(body.size)
                c.outputStream.use { it.write(body) }
            }
            val code = c.responseCode
            val stream = if (code in 200..299) c.inputStream else c.errorStream
            return Resp(code, stream?.bufferedReader()?.use { it.readText() }.orEmpty())
        } finally {
            c.disconnect()
        }
    }

    private fun message(code: Int, body: String): String {
        val msg = runCatching { JSONObject(body).let { it.optString("err_msg").ifEmpty { it.optString("message") } } }
            .getOrNull().orEmpty().ifEmpty { "unbekannter Fehler" }
        return when (code) {
            401, 403 -> "Deepgram: API-Key ungültig oder ohne Berechtigung"
            429 -> "Deepgram: Rate-Limit erreicht, später erneut ($msg)"
            else -> "Deepgram $code: $msg"
        }
    }

    /** Nova-3 transcription. Dictionary and learned words go in as keyterms; a 400 retries once without them. */
    fun transcribe(key: String, s: JSONObject, wav: ByteArray, terms: List<String>): String {
        if (key.isBlank()) throw Groq.ApiError(0, "Deepgram: kein API-Key gesetzt")
        // Nova-3 monolingual: "multi" produced random languages on short German speech. Auto = German.
        val lang = s.optString("language").let { if (it.isEmpty() || it == "auto") "de" else it }
        val keyterms = terms.map { it.trim() }.filter { it.isNotEmpty() && it.length <= 60 }.take(maxKeyterms)
        fun query(withTerms: Boolean): String {
            val parts = mutableListOf(
                "model=nova-3", "smart_format=true", "punctuate=true",
                "language=" + URLEncoder.encode(lang, "UTF-8"),
            )
            if (withTerms) keyterms.forEach { parts.add("keyterm=" + URLEncoder.encode(it, "UTF-8")) }
            return "/listen?" + parts.joinToString("&")
        }
        var r = once(query(keyterms.isNotEmpty()), key, wav)
        if (r.code == 400 && keyterms.isNotEmpty()) r = once(query(false), key, wav)
        if (r.code !in 200..299) throw Groq.ApiError(r.code, message(r.code, r.body))
        val v = JSONObject(r.body)
        return v.optJSONObject("results")?.optJSONArray("channels")?.optJSONObject(0)
            ?.optJSONArray("alternatives")?.optJSONObject(0)?.optString("transcript").orEmpty().trim()
    }

    /** Checks the key against the projects endpoint; returns the number of projects. */
    fun checkKey(key: String): Int {
        val r = once("/projects", key.trim(), null)
        if (r.code !in 200..299) throw Groq.ApiError(r.code, message(r.code, r.body))
        return JSONObject(r.body).optJSONArray("projects")?.length() ?: 0
    }
}
