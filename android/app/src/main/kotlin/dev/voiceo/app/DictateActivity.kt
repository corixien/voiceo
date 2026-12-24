package dev.voiceo.app

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Interface for other apps (docs/integration.md).
 *
 *  - `dev.voiceo.action.DICTATE` (startActivityForResult): starts a dictation, or joins the running one.
 *    The result is RESULT_OK with extra "text" when the dictation is done, or RESULT_CANCELED with
 *    extra "error". The dictation ends when the user stops it or another app sends STOP.
 *  - `dev.voiceo.action.STOP` (startActivity): ends the running dictation, as the button does.
 *
 * Shows no screen of its own (transparent), so the calling app stays in front.
 */
class DictateActivity : Activity() {
    private var answered = false

    private val listener = object : Dictation.Listener {
        override fun onState(state: String, message: String?) {
            when (state) {
                "done" -> answer(RESULT_OK, Intent().putExtra(Dictation.EXTRA_TEXT, message ?: ""))
                "error" -> answer(RESULT_CANCELED, Intent().putExtra(Dictation.EXTRA_ERROR, message ?: "Fehler"))
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Dictation.init(this)
        if (intent.action == ACTION_STOP) {
            Dictation.stop(this)
            finish()
            overridePendingTransition(0, 0)
            return
        }
        if (!Dictation.hasMic(this)) {
            answer(RESULT_CANCELED, Intent().putExtra(Dictation.EXTRA_ERROR, "Mikrofon-Berechtigung fehlt"))
            return
        }
        Dictation.listeners.add(listener)
        if (Dictation.state == "idle") Dictation.start(this)
    }

    private fun answer(code: Int, data: Intent) {
        if (answered) return
        answered = true
        Dictation.listeners.remove(listener)
        setResult(code, data)
        finish()
        overridePendingTransition(0, 0)
    }

    override fun onDestroy() {
        Dictation.listeners.remove(listener)
        super.onDestroy()
    }

    companion object {
        const val ACTION_DICTATE = "dev.voiceo.action.DICTATE"
        const val ACTION_STOP = "dev.voiceo.action.STOP"
    }
}
