package dev.voiceo.app

import android.content.Context

/** audio -> Whisper -> cleanup -> learned replacements. Port of run_pipeline in src-tauri/src/main.rs. */
object Pipeline {
    class Out(val raw: String, val text: String, val warn: String?)

    /** Returns null when there was nothing worth inserting (silence, hallucination). Throws Groq.ApiError. */
    fun run(ctx: Context, store: Store, groq: Groq, samples: FloatArray): Out? {
        val s = store.settings()
        val pcm = samples.copyOf()
        if (Dsp.peak(pcm) < s.optDouble("silence_threshold", 0.01)) return null
        if (s.optBoolean("highpass")) Dsp.highpass(pcm)
        var audio = pcm
        if (s.optBoolean("trim_silence", true)) audio = Dsp.vadSoft(pcm) ?: return null
        if (s.optBoolean("normalize")) Dsp.normalize(audio)
        val wav = Dsp.toWav(audio)

        val learned = store.learnedItems()
        val terms = LinkedHashSet<String>().apply { learned.forEach { add(it.to) }; s.strs("dictionary").forEach { add(it) } }.toList().reversed()

        val raw = transcribeChain(s, wav, terms, groq)
        val lower = raw.lowercase()
        if (raw.isEmpty() || Groq.isPromptEcho(raw) || (raw.length < 90 && Groq.HALLUCINATIONS.any { lower.contains(it) })) return null

        var text = raw
        var warn: String? = null
        val words = raw.trim().split(Regex("\\s+")).size
        if (s.optBoolean("cleanup", true) && s.optString("mode") != "raw" && words >= s.optInt("min_words_cleanup", 3)) {
            val hints = Glossary.candidates(ctx, raw, terms)
            val (out, err) = cleanupChain(ctx, s, raw, hints, terms, groq)
            if (out != null) text = out
            if (err != null) warn = "Cleanup fehlgeschlagen: $err"
        }
        text = Learn.apply(text, learned)
        return Out(raw, text, warn)
    }

    /** Enabled speech-to-text providers in priority order; the first that answers wins. Providers without a key are skipped. */
    private fun transcribeChain(s: org.json.JSONObject, wav: ByteArray, terms: List<String>, groq: Groq): String {
        var last: Exception? = null
        for ((id, enabled) in s.providers("stt_order")) {
            if (!enabled) continue
            try {
                when (id) {
                    "groq" -> if (s.optString("api_key").isNotBlank()) return groq.transcribe(s, wav, terms)
                    "deepgram" -> if (s.optString("deepgram_key").isNotBlank()) return Deepgram().transcribe(s.optString("deepgram_key"), s, wav, terms)
                }
            } catch (e: Groq.ApiError) {
                last = e
            }
        }
        throw last ?: Groq.ApiError(0, "Kein Speech-to-Text-Anbieter aktiv (Liste und API-Keys prüfen)")
    }

    /** Returns (cleaned text or null for "keep the raw text", last error when every provider failed). */
    private fun cleanupChain(ctx: Context, s: org.json.JSONObject, raw: String, hints: List<Pair<String, String>>, terms: List<String>, groq: Groq): Pair<String?, String?> {
        val system = groq.systemPrompt(s, hints, terms) ?: return null to null
        val errs = mutableListOf<String>()
        for ((id, enabled) in s.providers("cleanup_order")) {
            if (!enabled) continue
            try {
                when (id) {
                    "claude" -> if (s.optString("claude_token").isNotBlank() && Linux.claudeInstalled(ctx)) {
                        return ClaudeCode.cleanup(ctx, s, system, raw) to null
                    }
                    "groq" -> if (s.optString("api_key").isNotBlank()) return groq.cleanup(s, raw, hints, terms) to null
                }
            } catch (e: Groq.ApiError) {
                errs.add(e.message ?: "unbekannter Fehler")
            }
        }
        return null to errs.takeIf { it.isNotEmpty() }?.joinToString(" / ")
    }
}
