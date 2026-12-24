package dev.voiceo.app

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL

/** A connection that answers from memory and keeps what was sent. */
private class Fake(url: URL, private val status: Int, private val answer: String) : HttpURLConnection(url) {
    val sent = ByteArrayOutputStream()
    override fun connect() {}
    override fun disconnect() {}
    override fun usingProxy() = false
    override fun getOutputStream(): OutputStream = sent
    override fun getResponseCode() = status
    override fun getInputStream() = answer.byteInputStream()
    override fun getErrorStream() = answer.byteInputStream()
}

/** Hands out the given answers in order and records every request. */
private class Server(vararg answers: Pair<Int, String>) {
    private val queue = ArrayDeque(answers.toList())
    val calls = mutableListOf<Fake>()
    val open: (URL) -> HttpURLConnection = { url ->
        val (status, body) = queue.removeFirst()
        Fake(url, status, body).also { calls.add(it) }
    }
}

private val TRANSCRIPT = """{"results":{"channels":[{"alternatives":[{"transcript":" Hallo Welt "}]}]}}"""

class DeepgramTest {
    @Test fun buildsTheRequestWithKeyterms() {
        val server = Server(200 to TRANSCRIPT)
        val text = Deepgram(server.open).transcribe("k1", JSONObject().put("language", "auto"), byteArrayOf(1, 2, 3), listOf("Claude Code", " ", "x".repeat(61)))
        assertEquals("Hallo Welt", text)
        val c = server.calls.single()
        assertEquals("Token k1", c.getRequestProperty("Authorization"))
        assertEquals("audio/wav", c.getRequestProperty("Content-Type"))
        assertEquals("POST", c.requestMethod)
        assertArrayEquals(byteArrayOf(1, 2, 3), c.sent.toByteArray())
        val q = c.url.query
        assertTrue(q, q.contains("model=nova-3") && q.contains("language=de"))
        assertEquals(1, Regex("keyterm=").findAll(q).count()) // blank and over-long terms are left out
        assertTrue(q, q.contains("keyterm=Claude+Code"))
    }

    @Test fun retriesOnceWithoutKeytermsOnA400() {
        val server = Server(400 to """{"err_msg":"bad keyterm"}""", 200 to TRANSCRIPT)
        assertEquals("Hallo Welt", Deepgram(server.open).transcribe("k", JSONObject(), ByteArray(1), listOf("Voiceo")))
        assertEquals(2, server.calls.size)
        assertTrue(server.calls[0].url.query.contains("keyterm="))
        assertFalse(server.calls[1].url.query.contains("keyterm="))
    }

    @Test fun reportsAnInvalidKey() {
        val server = Server(401 to "{}")
        val e = runCatching { Deepgram(server.open).transcribe("k", JSONObject(), ByteArray(1), emptyList()) }.exceptionOrNull()
        assertTrue(e is Groq.ApiError && e.message!!.contains("API-Key"))
    }
}

class ClaudeTest {
    @Before fun freshChat() = Claude.reset()

    private fun answer(text: String) = 200 to JSONObject().put("content", JSONArray().put(JSONObject().put("type", "text").put("text", text))).toString()

    private fun settings(after: Int = 20, words: Int = 1500) =
        JSONObject().put("anthropic_key", "k").put("chat_rotate_after", after).put("chat_rotate_words", words)

    /** Runs the dictations and returns how many messages each request carried. */
    private fun sizes(s: JSONObject, vararg texts: String): List<Int> {
        val server = Server(*Array(texts.size) { answer("Sauber.") })
        val claude = Claude(server.open)
        texts.forEach { assertEquals("Sauber.", claude.cleanup(s, "Prompt", it)) }
        return server.calls.map { JSONObject(it.sent.toString("UTF-8")).getJSONArray("messages").length() }
    }

    @Test fun newChatAfterNDictations() =
        assertEquals(listOf(1, 3, 1), sizes(settings(after = 2), "eins zwei drei", "vier fünf sechs", "sieben acht neun"))

    @Test fun newChatAfterTheWordBudget() =
        assertEquals(listOf(1, 3, 1), sizes(settings(words = 6), "eins zwei drei", "vier fünf sechs", "sieben"))

    @Test fun stripsThinkingAndTags() {
        assertEquals("Hallo Welt.", Claude.cleanOutput("<think>hm</think>\n<transcript>Hallo Welt.</transcript>", "hallo welt"))
    }

    @Test fun keepsTheRawTextForEmptyOrRunawayAnswers() {
        assertNull(Claude.cleanOutput("<think>nur gedacht</think>", "hallo"))
        assertNull(Claude.cleanOutput("a".repeat(500), "hallo"))
    }
}

class ChainTest {
    private val order = listOf("claude" to true, "groq" to true)

    @Test fun takesTheFirstInOrder() {
        assertEquals("claude", Chain.first(order, { true }) { it }.value)
        assertEquals("groq", Chain.first(order.reversed(), { true }) { it }.value)
    }

    @Test fun skipsDisabledAndProvidersWithoutAKey() {
        assertEquals("groq", Chain.first(listOf("claude" to false, "groq" to true), { true }) { it }.value)
        assertEquals("groq", Chain.first(order, { it != "claude" }) { it }.value)
        assertFalse(Chain.first(order, { false }) { it }.answered)
    }

    @Test fun handsOverWhenOneFails() {
        val r = Chain.first(order, { true }) { if (it == "claude") throw IllegalStateException("aus") else it }
        assertEquals("groq", r.value)
        assertEquals(listOf("aus"), r.errors.map { it.message })
    }

    @Test fun anAnswerOfNothingStillCounts() {
        val r = Chain.first<String?>(order, { true }) { null }
        assertTrue(r.answered)
    }

    @Test fun readsPcm16() =
        assertArrayEquals(floatArrayOf(0.5f, -0.5f), AssistantPipeline.samples(byteArrayOf(0, 0x40, 0, 0xC0.toByte())), 1e-4f)
}
