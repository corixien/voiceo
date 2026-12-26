package dev.voiceo.app

import android.app.Activity
import android.app.KeyguardManager
import android.content.Intent
import android.os.Bundle
import android.view.MotionEvent
import android.view.WindowManager

/**
 * Interface for other apps (docs/integration.md).
 *
 *  - `dev.voiceo.action.DICTATE` (startActivityForResult): starts a dictation, or joins the running one.
 *    The result is RESULT_OK with extra "text" when the dictation is done, or RESULT_CANCELED with
 *    extra "error". Boolean extra "insert" (default true): false = the text only goes back to the
 *    caller, Voiceo neither inserts nor copies it.
 *  - `dev.voiceo.action.STOP` (startActivity): ends the running dictation, as the button does.
 *  - `dev.voiceo.action.CANCEL` (startActivity): throws the recording away without transcribing it.
 *
 * Shows no screen of its own (transparent), so the calling app stays visible; it works over the lock
 * screen too. While it is open the caller gets no touches, so with insert=false or on the lock screen
 * a tap anywhere ends the dictation.
 */
class DictateActivity : Activity() {
    private var answered = false
    private var startPending = false
    private var startedHere = false
    private var insert = true

    private val listener = object : Dictation.Listener {
        override fun onResult(text: String?, error: String?) {
            if (callerGetsText(insert, text, error)) answer(RESULT_OK, Intent().putExtra(Dictation.EXTRA_TEXT, text))
            else answer(RESULT_CANCELED, Intent().putExtra(Dictation.EXTRA_ERROR, error ?: "Fehler"))
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setShowWhenLocked(true)
        Dictation.init(this)
        if (control(intent)) {
            finish()
            overridePendingTransition(0, 0)
            return
        }
        if (!Dictation.hasMic(this)) {
            answer(RESULT_CANCELED, Intent().putExtra(Dictation.EXTRA_ERROR, "Mikrofon-Berechtigung fehlt"))
            return
        }
        insert = intent.getBooleanExtra(Dictation.EXTRA_INSERT, true)
        // a screen that times out would end this activity (noHistory) and the caller would lose the text
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        Dictation.listeners.add(listener)
        startPending = true
    }

    /** Started only now: the microphone service needs a visible activity, also over the lock screen. */
    override fun onPostResume() {
        super.onPostResume()
        if (!startPending) return
        startPending = false
        if (Dictation.active) return // join the running one; it keeps its own "insert"
        startedHere = true
        runCatching { Dictation.start(this, insert) }.onFailure {
            answer(RESULT_CANCELED, Intent().putExtra(Dictation.EXTRA_ERROR, "Aufnahme konnte nicht starten: ${it.message}"))
        }
    }

    /** There is only one instance: STOP and CANCEL sent while it waits arrive here. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        control(intent)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.action == MotionEvent.ACTION_UP &&
            (!insert || getSystemService(KeyguardManager::class.java).isKeyguardLocked)
        ) Dictation.stop(this)
        return true
    }

    /** Back: with insert=false nobody else wants the text, so the recording does not go on. */
    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        if (!insert && startedHere) Dictation.cancel(this)
        @Suppress("DEPRECATION")
        super.onBackPressed()
    }

    /** STOP and CANCEL. False for every other intent. */
    private fun control(intent: Intent): Boolean {
        when (intent.action) {
            ACTION_STOP -> Dictation.stop(this)
            ACTION_CANCEL -> Dictation.cancel(this)
            else -> return false
        }
        return true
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
        const val ACTION_CANCEL = "dev.voiceo.action.CANCEL"
    }
}
