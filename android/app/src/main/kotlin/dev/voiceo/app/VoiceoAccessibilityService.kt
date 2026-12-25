package dev.voiceo.app

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityButtonController
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.graphics.PixelFormat
import android.os.Build
import android.os.Bundle
import android.os.PersistableBundle
import android.util.Log
import android.view.Gravity
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.webkit.JavascriptInterface
import android.webkit.WebView
import org.json.JSONArray
import org.json.JSONObject

/**
 * The phone-side counterpart of the desktop overlay + paste + AT-SPI watcher:
 * - draws the bubble out of the camera cutout (accessibility overlay window, never takes focus)
 * - inserts the dictated text into the focused field
 * - watches that field afterwards to learn the user's corrections
 * - the accessibility button / shortcut starts and stops dictation
 */
class VoiceoAccessibilityService : AccessibilityService(), Dictation.Listener {
    private lateinit var store: Store
    private lateinit var groq: Groq
    private var web: WebView? = null
    private var overlayAttached = false
    private var pageReady = false
    private val pendingJs = ArrayList<String>()
    private var hideRunnable: Runnable? = null
    private val handler = android.os.Handler(android.os.Looper.getMainLooper())

    // ---------- lifecycle ----------

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        store = Store(this)
        groq = Groq(this)
        Dictation.listeners.add(this)
        buildOverlay()
        refreshButton()
        runCatching {
            accessibilityButtonController.registerAccessibilityButtonCallback(object : AccessibilityButtonController.AccessibilityButtonCallback() {
                override fun onClicked(controller: AccessibilityButtonController) { Dictation.toggle(this@VoiceoAccessibilityService) }
            })
        }
    }

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        Dictation.listeners.remove(this)
        removeButton()
        detachOverlay()
        removeLearn()
        if (instance === this) instance = null
        return super.onUnbind(intent)
    }

    override fun onInterrupt() {}

    // ---------- overlay ----------

    @SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
    private fun buildOverlay() {
        val wv = WebView(this)
        wv.setBackgroundColor(0)
        wv.settings.javaScriptEnabled = true
        wv.settings.allowFileAccess = true
        wv.isVerticalScrollBarEnabled = false
        wv.addJavascriptInterface(object {
            @JavascriptInterface fun ready() { Dictation.post { pageReady = true; pendingJs.forEach { wv.evaluateJavascript(it, null) }; pendingJs.clear() } }
        }, "VoiceoNative")
        wv.loadUrl("file:///android_asset/overlay-android.html")
        web = wv
    }

    private fun js(code: String) {
        val wv = web ?: return
        if (!pageReady) { pendingJs.add(code); return }
        wv.evaluateJavascript(code, null)
    }

    private fun density() = resources.displayMetrics.density

    /** Camera cutout in CSS px: [centerX, centerY, radius]; hole-less devices pop out of the top edge centre. */
    private fun cutout(): DoubleArray {
        val wm = getSystemService(WindowManager::class.java)
        val d = density()
        val bounds = wm.currentWindowMetrics.bounds
        var rect: android.graphics.Rect? = null
        if (Build.VERSION.SDK_INT >= 30) {
            rect = wm.currentWindowMetrics.windowInsets.displayCutout?.boundingRectTop
        }
        if (rect == null || rect.isEmpty) return doubleArrayOf(bounds.width() / d / 2.0, -2.0, 9.0)
        return doubleArrayOf(rect.exactCenterX() / d.toDouble(), rect.exactCenterY() / d.toDouble(), maxOf(rect.width(), rect.height()) / 2.0 / d)
    }

    private fun attachOverlay() {
        val wv = web ?: return
        hideRunnable?.let { handler.removeCallbacks(it) }
        hideRunnable = null
        if (overlayAttached) return
        val lp = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            (OVERLAY_HEIGHT_DP * density()).toInt(),
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS or
                WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
            PixelFormat.TRANSLUCENT,
        )
        lp.gravity = Gravity.TOP or Gravity.START
        lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        lp.setTitle("Voiceo overlay")
        runCatching { getSystemService(WindowManager::class.java).addView(wv, lp); overlayAttached = true }
        val c = cutout()
        val s = store.settings()
        js("VoiceoOverlay.config(${c[0]},${c[1]},${c[2]},${JSONObject.quote(s.optString("font", "lexend"))},${JSONObject.quote(s.optString("ui_lang", "de"))})")
    }

    private fun detachOverlay() {
        val wv = web ?: return
        if (!overlayAttached) return
        runCatching { getSystemService(WindowManager::class.java).removeView(wv) }
        overlayAttached = false
    }

    // ---------- learning question: drops down from the camera like the overlay ----------

    private val learnQueue = ArrayDeque<Pair<String, String>>()
    private var learnWeb: WebView? = null
    private var learnCurrent: Pair<String, String>? = null
    private var learnLang = "de"

    /** Asks about one correction; questions are shown one after another. Nothing is stored unless the user says Ja. */
    fun enqueueLearn(from: String, to: String, de: Boolean) {
        learnLang = if (de) "de" else "en"
        if (learnQueue.any { it.first == from && it.second == to }) return
        learnQueue.addLast(Pair(from, to))
        showNextLearn()
    }

    @SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
    private fun showNextLearn() {
        if (learnWeb != null) return
        val next = learnQueue.firstOrNull() ?: return
        learnCurrent = next
        val wv = WebView(this)
        wv.setBackgroundColor(0)
        wv.settings.javaScriptEnabled = true
        wv.settings.allowFileAccess = true
        wv.isVerticalScrollBarEnabled = false
        wv.addJavascriptInterface(object {
            @JavascriptInterface fun ready() { handler.post { startLearnPage(wv) } }
            @JavascriptInterface fun answer(yes: Boolean) { handler.post { learnAnswered(yes) } }
            @JavascriptInterface fun closed() { handler.post { learnClosed() } }
        }, "VoiceoNative")
        val lp = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            (LEARN_HEIGHT_DP * density()).toInt(),
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS or WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
            PixelFormat.TRANSLUCENT,
        )
        lp.gravity = Gravity.TOP or Gravity.START
        lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        lp.setTitle("Voiceo learning")
        val added = runCatching { getSystemService(WindowManager::class.java).addView(wv, lp) }.isSuccess
        if (!added) {
            Log.w(LOG, "learning window could not be added")
            learnQueue.removeFirstOrNull(); learnCurrent = null
            return
        }
        learnWeb = wv
        wv.loadUrl("file:///android_asset/suggest-android.html")
    }

    private fun startLearnPage(wv: WebView) {
        if (learnWeb !== wv) return
        val (from, to) = learnCurrent ?: return
        val c = cutout()
        wv.evaluateJavascript(
            "VoiceoSuggest.config(${c[0]},${c[1]},${c[2]},${JSONObject.quote(learnLang)});" +
                "VoiceoSuggest.show(${JSONObject.quote(from)},${JSONObject.quote(to)})",
            null,
        )
    }

    private fun learnAnswered(yes: Boolean) {
        val wv = learnWeb ?: return
        val (from, to) = learnCurrent ?: return
        Log.i(LOG, "answer yes=$yes")
        if (yes) Thread { store.addLearned(from, to) }.start()
        wv.evaluateJavascript("VoiceoSuggest.hide()", null)
    }

    private fun learnClosed() {
        val wv = learnWeb ?: return
        learnWeb = null
        runCatching { getSystemService(WindowManager::class.java).removeView(wv) }
        wv.destroy()
        learnQueue.removeFirstOrNull()
        learnCurrent = null
        showNextLearn()
    }

    private fun removeLearn() {
        learnWeb?.let { runCatching { getSystemService(WindowManager::class.java).removeView(it) } }
        learnWeb = null
        learnQueue.clear()
        learnCurrent = null
    }

    override fun onState(state: String, message: String?) {
        kbButton?.state = if (state == "listening" || state == "thinking" || state == "done" || state == "error") state else if (state == "learned") "done" else "idle"
        if (!store.settings().optBoolean("overlay", true)) return
        if (state != "idle") attachOverlay()
        js("VoiceoOverlay.state(${JSONObject.quote(state)},${if (message == null) "null" else JSONObject.quote(message)})")
        if (state == "idle") {
            val r = Runnable { if (Dictation.state == "idle") detachOverlay() }
            hideRunnable = r
            handler.postDelayed(r, 900)
        }
    }

    override fun onAudio(rms: Float, bands: FloatArray) {
        kbButton?.level = rms
        if (!overlayAttached) return
        val arr = JSONArray(); bands.forEach { arr.put(it.toDouble()) }
        js("VoiceoOverlay.audio($rms,$arr)")
    }

    // ---------- keyboard button ----------

    private var kbButton: KeyboardButton? = null
    private var kbParams: WindowManager.LayoutParams? = null

    private fun keyboardTop(): Int? {
        val ws = windows ?: return null
        var top: Int? = null
        val r = android.graphics.Rect()
        for (w in ws) {
            if (w.type != android.view.accessibility.AccessibilityWindowInfo.TYPE_INPUT_METHOD) continue
            w.getBoundsInScreen(r)
            if (r.height() > 0) top = if (top == null) r.top else minOf(top, r.top)
        }
        return top
    }

    private fun removeButton() {
        val b = kbButton ?: return
        runCatching { getSystemService(WindowManager::class.java).removeView(b) }
        kbButton = null; kbParams = null
    }

    /** Shows the key-sized Voi button above the keyboard while one is visible; hides it otherwise. */
    fun refreshButton() {
        val s = store.settings()
        val top = if (s.optBoolean("kb_button", true)) keyboardTop() else null
        if (top == null) { removeButton(); return }
        val d = density()
        val size = (s.optInt("kb_button_size", 44).coerceIn(28, 120) * d).toInt()
        val screen = getSystemService(WindowManager::class.java).currentWindowMetrics.bounds
        val x = (s.optDouble("kb_button_x", 0.9).coerceIn(0.0, 1.0) * (screen.width() - size)).toInt()
        val y = (top - size - s.optDouble("kb_button_y", 6.0) * d).toInt().coerceAtLeast(0)
        val wm = getSystemService(WindowManager::class.java)
        val b = kbButton
        if (b == null) {
            val btn = KeyboardButton(this)
            val lp = WindowManager.LayoutParams(
                size, size, WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
                    WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS or WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
                PixelFormat.TRANSLUCENT,
            )
            lp.gravity = Gravity.TOP or Gravity.START
            lp.x = x; lp.y = y
            lp.setTitle("Voiceo keyboard button")
            btn.state = if (Dictation.state == "idle") "idle" else Dictation.state
            btn.unlocked = !s.optBoolean("kb_button_locked", false)
            btn.setOnTouchListener(buttonTouch())
            if (runCatching { wm.addView(btn, lp) }.isSuccess) { kbButton = btn; kbParams = lp }
        } else {
            val lp = kbParams ?: return
            if (dragging) return
            lp.width = size; lp.height = size; lp.x = x; lp.y = y
            b.unlocked = !s.optBoolean("kb_button_locked", false)
            runCatching { wm.updateViewLayout(b, lp) }
        }
    }

    private var dragging = false

    private fun buttonTouch(): android.view.View.OnTouchListener {
        var downX = 0f; var downY = 0f; var startX = 0; var startY = 0; var moved = false
        return android.view.View.OnTouchListener { v, e ->
            val lp = kbParams ?: return@OnTouchListener false
            val movable = !store.settings().optBoolean("kb_button_locked", false)
            when (e.actionMasked) {
                android.view.MotionEvent.ACTION_DOWN -> { downX = e.rawX; downY = e.rawY; startX = lp.x; startY = lp.y; moved = false; v.animate().scaleX(0.92f).scaleY(0.92f).setDuration(90).start(); true }
                android.view.MotionEvent.ACTION_MOVE -> {
                    val dx = e.rawX - downX; val dy = e.rawY - downY
                    if (movable && (moved || kotlin.math.hypot(dx, dy) > 12 * density())) {
                        moved = true; dragging = true
                        val screen = getSystemService(WindowManager::class.java).currentWindowMetrics.bounds
                        lp.x = (startX + dx).toInt().coerceIn(0, screen.width() - lp.width)
                        lp.y = (startY + dy).toInt().coerceIn(0, screen.height() - lp.height)
                        runCatching { getSystemService(WindowManager::class.java).updateViewLayout(v, lp) }
                    }
                    true
                }
                android.view.MotionEvent.ACTION_UP, android.view.MotionEvent.ACTION_CANCEL -> {
                    v.animate().scaleX(1f).scaleY(1f).setDuration(140).start()
                    if (moved) {
                        val top = keyboardTop() ?: (lp.y + lp.height)
                        val screen = getSystemService(WindowManager::class.java).currentWindowMetrics.bounds
                        store.setButtonPos(lp.x.toDouble() / maxOf(1, screen.width() - lp.width), (top - lp.height - lp.y) / density().toDouble())
                        dragging = false
                    } else if (e.actionMasked == android.view.MotionEvent.ACTION_UP) {
                        v.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP)
                        Dictation.toggle(this@VoiceoAccessibilityService)
                    }
                    true
                }
                else -> false
            }
        }
    }

    // ---------- insertion ----------

    private fun focusedInput(): AccessibilityNodeInfo? {
        val root = rootInActiveWindow ?: return null
        root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.let { if (it.isEditable) return it }
        // some apps do not report input focus: take a focused editable node instead
        val stack = ArrayDeque<AccessibilityNodeInfo>().apply { add(root) }
        var firstEditable: AccessibilityNodeInfo? = null
        while (stack.isNotEmpty()) {
            val n = stack.removeLast()
            if (n.isEditable) { if (n.isFocused) return n; if (firstEditable == null) firstEditable = n }
            for (i in 0 until n.childCount) n.getChild(i)?.let { stack.add(it) }
        }
        return firstEditable?.takeIf { it.isAccessibilityFocused || it.isFocused }
    }

    /** Must run on the main thread. Returns false when no text field is available. */
    fun insertText(text: String, s: JSONObject): Boolean {
        val node = focusedInput() ?: return false
        var ok = false
        val keep = s.optBoolean("copy_to_clipboard")
        // Without "keep in clipboard" the clipboard is not touched at all: keyboards (Samsung, Gboard)
        // record every copy in their clipboard history, so paste-then-restore would still leave the text there.
        if (keep && s.optString("insert_method", "paste") == "paste") ok = pasteInto(node, text, true)
        if (!ok) ok = setTextInto(node, text)
        if (!ok && !keep) ok = pasteInto(node, text, false)
        Log.i(LOG, "insert ok=$ok auto_learn=${s.optBoolean("auto_learn", true)} password=${node.isPassword}")
        if (ok && s.optBoolean("auto_learn", true) && !node.isPassword) startWatch(node, text)
        return ok
    }

    private fun pasteInto(node: AccessibilityNodeInfo, text: String, keep: Boolean): Boolean {
        val cm = getSystemService(ClipboardManager::class.java)
        val prev = cm.primaryClip
        val clip = ClipData.newPlainText("Voiceo", text)
        if (Build.VERSION.SDK_INT >= 33) clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
        cm.setPrimaryClip(clip)
        val ok = node.performAction(AccessibilityNodeInfo.ACTION_PASTE)
        if (!keep) android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
            runCatching { if (prev != null) cm.setPrimaryClip(prev) else cm.clearPrimaryClip() }
        }, 700)
        return ok
    }

    /**
     * Text the user has typed, never the placeholder. Some apps (WhatsApp) show the placeholder as plain text
     * and report no hint, so the usual placeholder words are recognised as well.
     */
    private fun realText(n: AccessibilityNodeInfo): String {
        val t = n.text?.toString().orEmpty()
        val hint = n.hintText?.toString()
        if (n.isShowingHintText || t.isEmpty() || (hint != null && t == hint)) return ""
        if (t.trim().lowercase() in PLACEHOLDERS) return ""
        return t
    }

    private fun setTextInto(node: AccessibilityNodeInfo, text: String): Boolean {
        val cur = realText(node)
        var a = node.textSelectionStart; var b = node.textSelectionEnd
        if (a < 0 || b < 0 || a > cur.length || b > cur.length) { a = cur.length; b = cur.length }
        val start = minOf(a, b); val end = maxOf(a, b)
        val merged = cur.substring(0, start) + text + cur.substring(end)
        val args = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, merged) }
        if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)) return false
        // the text change is applied asynchronously, so the caret has to be moved afterwards (a few tries)
        val caret = start + text.length
        for (delay in longArrayOf(60, 200, 500)) handler.postDelayed({
            if (node.refresh()) node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, Bundle().apply {
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, caret)
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, caret)
            })
        }, delay)
        return true
    }

    // ---------- learning from edits (port of data/atspi_helper.py) ----------

    private class Track(val node: AccessibilityNodeInfo, val original: String) {
        var prefix = ""; var suffix = ""; var region = original; var bound = false
        var changed = System.currentTimeMillis()
    }

    private var track: Track? = null
    private val idleFinalize = Runnable { finalizeTrack("idle") }
    private val goneFinalize = Runnable { finalizeTrack("gone") }

    private fun norm(s: String) = s.trim().split(Regex("\\s+")).joinToString(" ")

    private fun startWatch(node: AccessibilityNodeInfo, original: String) {
        finalizeTrack("new-dictation")
        val t = Track(node, original)
        track = t
        for (delay in longArrayOf(250, 900, 2500)) handler.postDelayed({ if (track === t && !t.bound) tryBind(t) }, delay)
        // no idle timer yet: the user may edit much later; the timer starts with the first edit
        handler.removeCallbacks(idleFinalize)
    }

    private fun nodeText(n: AccessibilityNodeInfo): String? {
        if (!n.refresh()) return null
        return realText(n)
    }

    private fun tryBind(t: Track): Boolean {
        val text = nodeText(t.node) ?: return false
        val idx = text.lastIndexOf(t.original)
        if (idx < 0) return false
        t.prefix = text.substring(maxOf(0, idx - 30), idx)
        t.suffix = text.substring(idx + t.original.length, minOf(text.length, idx + t.original.length + 30))
        t.region = t.original; t.bound = true; t.changed = System.currentTimeMillis()
        return true
    }

    /** Current version of the pasted passage inside the full field text. */
    private fun extract(text: String, t: Track): String? {
        // an emptied field (message sent, or everything deleted) is no version of the passage
        if (text.isBlank()) return null
        var start: Int? = null
        if (t.prefix.isNotEmpty()) { val p = text.lastIndexOf(t.prefix); if (p >= 0) start = p + t.prefix.length } else start = 0
        if (start == null) {
            // prefix edited away: find the longest common run with the original
            val o = t.original
            var best = 0; var bestA = 0; var bestB = 0
            val prev = IntArray(o.length + 1)
            for (i in 1..text.length) {
                var diag = 0
                for (j in 1..o.length) {
                    val tmp = prev[j]
                    prev[j] = if (text[i - 1] == o[j - 1]) diag + 1 else 0
                    if (prev[j] > best) { best = prev[j]; bestA = i - best; bestB = j - best }
                    diag = tmp
                }
            }
            if (best < maxOf(4, o.length / 4)) return null
            start = maxOf(0, bestA - bestB)
        }
        var end: Int? = null
        if (t.suffix.isNotEmpty()) { val e = text.indexOf(t.suffix, start); if (e >= 0) end = e } else end = text.length
        if (end == null) end = minOf(text.length, start + t.original.length + 40)
        return if (end >= start) text.substring(start, end) else null
    }

    private fun finalizeTrack(reason: String) {
        val t = track ?: return
        track = null
        handler.removeCallbacks(idleFinalize); handler.removeCallbacks(goneFinalize)
        val region = t.region.trim()
        Log.i(LOG, "finalize reason=$reason regionLen=${region.length} originalLen=${t.original.length} bound=${t.bound}")
        if (region.isNotEmpty() && norm(region) != norm(t.original)) {
            try { learnFromEdit(t.original, region) } catch (e: Throwable) { Log.e(LOG, "learn failed", e) }
        }
    }

    private fun learnFromEdit(original: String, corrected: String) {
        Log.i(LOG, "learn start")
        val s = store.settings()
        // Every changed word group is asked about. No model call here: a model decided to drop single
        // corrections as "one-off typos", so the question never came. The user decides in the notification.
        val pairs = Learn.diffPairs(original, corrected)
        Log.i(LOG, "pairs=$pairs")
        val ask = pairs.filter { Suggest.plausible(it.first) }
        val de = s.optString("ui_lang", "de") != "en"
        ask.forEach { (from, to) -> enqueueLearn(from, to, de) }
        Log.i(LOG, "asked=${ask.size}")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent) {
        if (event.eventType == AccessibilityEvent.TYPE_WINDOWS_CHANGED || event.eventType == AccessibilityEvent.TYPE_VIEW_FOCUSED) refreshButton()
        val t = track ?: return
        when (event.eventType) {
            AccessibilityEvent.TYPE_VIEW_TEXT_CHANGED -> {
                val src = event.source ?: return
                if (src != t.node) return
                if (!t.bound && !tryBind(t)) return
                val text = nodeText(src) ?: return
                val r = extract(text, t)
                if (r != null) {
                    t.region = r; t.changed = System.currentTimeMillis()
                    handler.removeCallbacks(goneFinalize)
                } else {
                    // field cleared (message sent) or passage gone: keep the last version and finish soon
                    handler.removeCallbacks(goneFinalize); handler.postDelayed(goneFinalize, GONE_FINALIZE_MS)
                }
                // after an edit: the question comes after a short pause (or at once when the message is sent)
                if (norm(t.region) != norm(t.original)) { handler.removeCallbacks(idleFinalize); handler.postDelayed(idleFinalize, IDLE_FINALIZE_MS) }
            }
            AccessibilityEvent.TYPE_VIEW_FOCUSED -> {
                val src = event.source ?: return
                if (src != t.node) finalizeTrack("focus-lost")
            }
        }
    }

    companion object {
        val PLACEHOLDERS = setOf("nachricht", "nachricht eingeben", "nachricht…", "message", "type a message", "message…", "mensaje")

        @Volatile var instance: VoiceoAccessibilityService? = null
        const val OVERLAY_HEIGHT_DP = 220
        const val LEARN_HEIGHT_DP = 250
        // Fallback: the question comes after a pause of this length if the field is still open.
        const val IDLE_FINALIZE_MS = 5_000L
        // The field is emptied when a message is sent: the question comes right after that.
        const val GONE_FINALIZE_MS = 400L
        private const val LOG = "VoiceoLearn"
    }
}
