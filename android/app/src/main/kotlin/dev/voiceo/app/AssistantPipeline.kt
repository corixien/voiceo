package dev.voiceo.app

import android.content.Context

/** Voiceo's pipeline for the assistant's mic: 16 kHz mono PCM16 in, finished text out. */
object AssistantPipeline {
    /** A speech-to-text key is set, so the chain can be used. */
    @JvmStatic
    fun hasKey(ctx: Context): Boolean {
        val s = Store(ctx).settings()
        return s.optString("api_key").isNotBlank() || s.optString("deepgram_key").isNotBlank()
    }

    /** "" when there was nothing worth writing. Blocking; throws with the reason. */
    @JvmStatic
    @Throws(Exception::class)
    fun run(ctx: Context, pcm: ByteArray): String {
        val samples = samples(pcm)
        val store = Store(ctx)
        val start = System.currentTimeMillis()
        val out = Pipeline.run(ctx, store, Groq(ctx), samples) ?: return ""
        val s = store.settings()
        store.addHistory(out.raw, out.text, s.optString("mode"), System.currentTimeMillis() - start, s.optInt("history_limit", 100))
        return out.text
    }

    internal fun samples(pcm: ByteArray) = FloatArray(pcm.size / 2) {
        ((pcm[2 * it].toInt() and 0xff) or (pcm[2 * it + 1].toInt() shl 8)) / 32768f
    }
}
