package dev.voiceo.app

import android.content.Context
import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Claude cleanup through Claude Code inside Voiceo's own Linux (see [Linux]). Same behaviour as the desktop:
 * one Claude Code process keeps a chat open, every dictation is one more message in it, and a new chat starts
 * after `chat_rotate_after` dictations, after `chat_rotate_words` words, or when the cleanup prompt changed.
 * Authentication: the Claude subscription token (`claude setup-token`), never an API key.
 */
object ClaudeCode {
    private const val ISOLATION_NOTE = "\n\nEach user message is a separate dictation. Do not use, repeat or refer to " +
        "earlier dictations; treat every <transcript> on its own. Only the newest transcript is edited."

    private val lock = Any()
    private var session: Session? = null
    private var sessionKey = ""
    private var dictations = 0
    private var words = 0

    private class Session(ctx: Context, model: String) {
        private val proc: Process
        private val lines = LinkedBlockingQueue<String>()
        private val eof = "\u0000EOF"

        init {
            // the token and the prompt are read by the shell inside Linux, not passed on the command line
            proc = Linux.builder(
                ctx, "/bin/sh", "-c",
                "export CLAUDE_CODE_OAUTH_TOKEN=\"\$(cat /root/.voiceo/token)\"; " +
                    "exec claude -p --input-format stream-json --output-format stream-json --verbose " +
                    "--no-session-persistence --tools \"\" --model \"\$1\" --system-prompt \"\$(cat /root/.voiceo/system.txt)\"",
                "claude", model,
            ).start()
            thread(isDaemon = true) {
                // closing the process ends this read with an IOException: that is the normal end, not a crash
                try {
                    BufferedReader(InputStreamReader(proc.inputStream, Charsets.UTF_8)).forEachLine { lines.add(it) }
                } catch (_: java.io.IOException) {
                }
                lines.add(eof)
            }
        }

        /** Sends one dictation and waits for Claude's answer (its `result` line). */
        fun ask(prompt: String, timeoutSec: Long): String {
            val msg = JSONObject()
                .put("type", "user")
                .put("message", JSONObject().put("role", "user").put("content", prompt))
            proc.outputStream.write((msg.toString() + "\n").toByteArray(Charsets.UTF_8))
            proc.outputStream.flush()
            val deadline = System.currentTimeMillis() + timeoutSec * 1000
            while (true) {
                val left = deadline - System.currentTimeMillis()
                if (left <= 0) throw IllegalStateException("Claude antwortet nicht (Zeitüberschreitung)")
                val line = lines.poll(left, TimeUnit.MILLISECONDS) ?: continue
                if (line == eof) throw IllegalStateException("Claude Code wurde beendet: ${lastStderr()}")
                val j = runCatching { JSONObject(line) }.getOrNull() ?: continue
                if (j.optString("type") != "result") continue
                if (j.optBoolean("is_error") || j.optString("subtype") != "success") {
                    throw IllegalStateException(j.optString("result").ifEmpty { j.optString("subtype", "Fehler") })
                }
                return j.optString("result")
            }
        }

        val alive: Boolean get() = proc.isAlive

        fun close() {
            runCatching { proc.outputStream.close() }
            proc.destroy()
        }

        private fun lastStderr(): String = "Claude Code beendet. Token und Anmeldung prüfen (Einstellungen)"
    }

    /**
     * Starts the Claude Code process before the answer is needed (called when recording starts), so the
     * cold start of Linux and Claude Code happens while the user is still speaking.
     */
    fun prewarm(ctx: Context, s: JSONObject, system: String) {
        if (s.optString("claude_token").isBlank() || !Linux.claudeInstalled(ctx)) return
        runCatching { synchronized(lock) { ensureSession(ctx, s, system + ISOLATION_NOTE, 0) } }
    }

    /** The session (one Claude Code process) for this model and mode; rotated when the chat is too long. */
    private fun ensureSession(ctx: Context, s: JSONObject, fullSystem: String, wordCount: Int): Session {
        val token = s.optString("claude_token").trim()
        if (token.isEmpty()) throw IllegalStateException("Claude-Token fehlt (Einstellungen)")
        val model = s.optString("claude_model", "claude-haiku-5-5")
        val key = "$model\u0000$fullSystem"
        val current = session
        val rotate = current == null || !current.alive || sessionKey != key ||
            (wordCount > 0 && (dictations >= s.optInt("chat_rotate_after", 20) ||
                words + wordCount > s.optInt("chat_rotate_words", 1500)))
        if (rotate) {
            current?.close()
            session = null
            Linux.writeSecrets(ctx, token, fullSystem)
            session = Session(ctx, model)
            sessionKey = key
            dictations = 0
            words = 0
        }
        return session!!
    }

    /**
     * Cleans up `text`. `system` is the mode prompt (stable for the whole chat); `context` carries the
     * per-dictation hints and known terms, so they do not restart the chat. Null = keep the raw text.
     */
    fun cleanup(ctx: Context, s: JSONObject, system: String, context: String, text: String): String? {
        val wordCount = text.trim().split(Regex("\\s+")).size
        synchronized(lock) {
            val fullSystem = system + ISOLATION_NOTE
            val answer = try {
                val sess = ensureSession(ctx, s, fullSystem, wordCount)
                val user = (if (context.isNotBlank()) "<context>\n$context\n</context>\n" else "") + "<transcript>\n$text\n</transcript>"
                sess.ask(user, 90)
            } catch (e: Exception) {
                // the process is unusable after an error: the next dictation starts a new chat
                session?.close(); session = null
                throw e
            }
            val cleaned = cleanOutput(answer, text) ?: return null
            dictations += 1
            words += wordCount
            return cleaned
        }
    }

    /** One short question to check that Linux, Claude Code and the token work. Returns Claude's reply. */
    fun check(ctx: Context, token: String, model: String): String {
        if (token.trim().isEmpty()) throw IllegalStateException("Claude-Token fehlt")
        Linux.writeSecrets(ctx, token.trim(), "Answer with exactly one word.")
        val one = Session(ctx, model)
        try {
            return one.ask("Say ok.", 120)
        } finally {
            one.close()
        }
    }

    private fun cleanOutput(raw: String, text: String): String? {
        var out = raw
        val a = out.indexOf("<think>"); val b = out.indexOf("</think>")
        if (a in 0 until b) out = out.removeRange(a, b + 8)
        out = out.replace("<transcript>", "").replace("</transcript>", "").trim()
        if (out.isEmpty() || out.length > text.length * 3 + 80) return null
        return out
    }
}
