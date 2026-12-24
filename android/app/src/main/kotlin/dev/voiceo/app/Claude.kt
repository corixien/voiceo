package dev.voiceo.app

import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * Claude cleanup through the Messages API. The desktop app uses the Claude Agent SDK; the phone has no
 * Node.js, so this talks to the API directly. Text only: no tools, no skills, no settings files.
 *
 * Dictations can share one chat (the message history) to save tokens. A new chat starts after
 * `chat_rotate_after` dictations, after `chat_rotate_words` words, or when the cleanup prompt changed.
 * The system prompt tells the model that each dictation stands alone.
 */
class Claude(private val open: (URL) -> HttpURLConnection = { it.openConnection() as HttpURLConnection }) {
    companion object {
        internal const val ISOLATION_NOTE = "\n\nEach user message is a separate dictation. Do not use, repeat or refer to " +
            "earlier dictations; treat every <transcript> on its own. Only the newest transcript is edited."

        // one chat for the whole process, shared by every dictation
        private val lock = Any()
        private var history = JSONArray()
        private var chatSystem = ""
        private var dictations = 0
        private var words = 0

        /** Forget the shared chat. */
        internal fun reset() = synchronized(lock) { history = JSONArray(); chatSystem = ""; dictations = 0; words = 0 }

        internal fun cleanOutput(raw: String, text: String): String? {
            var out = raw
            val a = out.indexOf("<think>"); val b = out.indexOf("</think>")
            if (a in 0 until b) out = out.removeRange(a, b + 8)
            out = out.replace("<transcript>", "").replace("</transcript>", "").trim()
            if (out.isEmpty() || out.length > text.length * 3 + 80) return null
            return out
        }
    }

    private val base = "https://api.anthropic.com/v1"

    private fun call(key: String, path: String, body: ByteArray?): Pair<Int, String> {
        val c = open(URL(base + path))
        try {
            c.connectTimeout = 8_000
            c.readTimeout = 60_000
            c.setRequestProperty("x-api-key", key.trim())
            c.setRequestProperty("anthropic-version", "2023-06-01")
            if (body != null) {
                c.requestMethod = "POST"
                c.doOutput = true
                c.setRequestProperty("content-type", "application/json")
                c.setFixedLengthStreamingMode(body.size)
                c.outputStream.use { it.write(body) }
            }
            val code = c.responseCode
            val stream = if (code in 200..299) c.inputStream else c.errorStream
            return code to stream?.bufferedReader()?.use { it.readText() }.orEmpty()
        } finally {
            c.disconnect()
        }
    }

    private fun message(code: Int, body: String): String {
        val msg = runCatching { JSONObject(body).getJSONObject("error").optString("message") }.getOrNull().orEmpty()
            .ifEmpty { "unbekannter Fehler" }
        return when (code) {
            401, 403 -> "Anthropic: API-Key ungültig"
            429 -> "Anthropic: Rate-Limit erreicht, später erneut ($msg)"
            else -> "Anthropic $code: $msg"
        }
    }

    /** Cleans up `text` with Claude. Null = keep the raw text (empty or runaway answer). */
    fun cleanup(s: JSONObject, system: String, text: String): String? {
        val key = s.optString("anthropic_key").trim()
        if (key.isEmpty()) throw Groq.ApiError(0, "Anthropic: kein API-Key gesetzt")
        val wordCount = text.trim().split(Regex("\\s+")).size
        val fullSystem = system + ISOLATION_NOTE

        synchronized(lock) {
            val rotate = history.length() == 0 || chatSystem != fullSystem ||
                dictations >= s.optInt("chat_rotate_after", 20) ||
                words + wordCount > s.optInt("chat_rotate_words", 1500)
            if (rotate) {
                history = JSONArray(); chatSystem = fullSystem; dictations = 0; words = 0
            }
            val user = JSONObject().put("role", "user").put("content", "<transcript>\n$text\n</transcript>")
            val messages = JSONArray(history.toString()).put(user)
            val body = JSONObject()
                .put("model", s.optString("claude_model", "claude-haiku-5-5"))
                .put("max_tokens", 1024)
                .put("temperature", s.optDouble("llm_temperature", 0.2))
                .put("system", fullSystem)
                .put("messages", messages)
                .toString().toByteArray()
            val (code, resp) = call(key, "/messages", body)
            if (code !in 200..299) throw Groq.ApiError(code, message(code, resp))

            val content = JSONObject(resp).optJSONArray("content") ?: JSONArray()
            val out = (0 until content.length()).map { content.getJSONObject(it) }
                .filter { it.optString("type") == "text" }
                .joinToString("") { it.optString("text") }
            val cleaned = cleanOutput(out, text) ?: return null
            // the exchange becomes part of the chat for the next dictation
            history.put(user).put(JSONObject().put("role", "assistant").put("content", cleaned))
            dictations += 1
            words += wordCount
            return cleaned
        }
    }

    /** Checks the key; returns the number of models the key can see. */
    fun checkKey(key: String): Int {
        val (code, body) = call(key, "/models", null)
        if (code !in 200..299) throw Groq.ApiError(code, message(code, body))
        return JSONObject(body).optJSONArray("data")?.length() ?: 0
    }
}
