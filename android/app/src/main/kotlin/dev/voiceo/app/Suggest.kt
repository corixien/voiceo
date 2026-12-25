package dev.voiceo.app

/**
 * "Als Regel merken?": a correction the user made after a dictation is asked about, never stored by itself.
 * The question is shown by VoiceoAccessibilityService.enqueueLearn as a drop-down bubble (suggest-android.html).
 * Desktop twin: the question window in src-tauri (suggest.html, answer_suggestion).
 */
object Suggest {
    // same rule as src-tauri/src/learn.rs: short everyday words are never learned automatically
    private val COMMON = setOf(
        "da", "der", "die", "das", "ist", "und", "ein", "eine", "nicht", "mit", "auf", "für", "von", "zu",
        "im", "am", "es", "so", "wie", "ich", "du", "er", "sie", "wir", "ihr", "man", "auch", "noch", "oder",
        "aber", "dann", "dass", "wenn", "the", "and", "is", "to", "of", "in", "a", "it", "on", "an", "or",
    )

    fun plausible(from: String): Boolean {
        val f = from.trim()
        return f.length >= 2 && f.lowercase() !in COMMON
    }
}
