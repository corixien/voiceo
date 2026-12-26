package dev.voiceo.app

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.os.Bundle
import android.os.ParcelFileDescriptor
import androidx.core.os.BundleCompat
import java.io.ByteArrayOutputStream
import java.io.InputStream

/**
 * Speech to text for other apps that record and show the audio themselves (docs/integration.md):
 * ContentResolver.call on content://dev.voiceo.app.transcribe. The same recognition, cleanup and dictionary
 * as a dictation, but no activity, overlay, microphone, broadcast, insertion or clipboard: the text only
 * goes back to the caller. Only the apps in [CALLERS] may use it, because every call spends the user's quota.
 */
class TranscribeProvider : ContentProvider() {
    private val store by lazy { Store(context!!) }

    override fun onCreate() = true

    /** Blocks until the answer is there (callers must not call it on their main thread). */
    override fun call(method: String, arg: String?, extras: Bundle?): Bundle {
        // the system checks callingPackage against the caller's UID
        if (callingPackage !in CALLERS) return failure("Diese App darf Voiceo nicht nutzen")
        return when (method) {
            "ping" -> Bundle().apply {
                putBoolean("ok", true)
                putStringArray("features", arrayOf("transcribe"))
            }
            "transcribe" -> try {
                transcribe(extras)
            } catch (e: Exception) {
                failure(e.message ?: e.javaClass.simpleName)
            }
            else -> failure("Unbekannte Methode: $method")
        }
    }

    private fun transcribe(extras: Bundle?): Bundle {
        val file = extras?.let { BundleCompat.getParcelable(it, "audio", ParcelFileDescriptor::class.java) }
            ?: return failure("Extra \"audio\" fehlt (ParcelFileDescriptor auf eine WAV-Datei)")
        val wav = ParcelFileDescriptor.AutoCloseInputStream(file).use { readAtMost(it, MAX_BYTES) }
            ?: return failure("Die Aufnahme darf höchstens 10 MB groß sein")
        val ctx = context!!
        val started = System.currentTimeMillis()
        val out = Pipeline.run(ctx, store, Groq(ctx), Dsp.fromWav(wav)) ?: return failure("Keine Sprache erkannt")
        val s = store.settings()
        store.addHistory(out.raw, out.text, s.optString("mode"), System.currentTimeMillis() - started, s.optInt("history_limit", 100))
        return Bundle().apply {
            putBoolean("ok", true)
            putString("text", out.text)
            putString("raw", out.raw)
        }
    }

    private fun failure(message: String) = Bundle().apply {
        putBoolean("ok", false)
        putString("error", message)
    }

    // only call() is offered
    override fun query(uri: Uri, projection: Array<String>?, selection: String?, selectionArgs: Array<String>?, sortOrder: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<String>?) = 0

    companion object {
        const val MAX_BYTES = 10 * 1024 * 1024
        val CALLERS = setOf("app.eddie.assistant")
    }
}

/** The whole stream, or null when it is longer than [max] bytes. */
fun readAtMost(input: InputStream, max: Int): ByteArray? {
    val out = ByteArrayOutputStream()
    val chunk = ByteArray(64 * 1024)
    while (true) {
        val n = input.read(chunk)
        if (n < 0) return out.toByteArray()
        if (out.size() + n > max) return null
        out.write(chunk, 0, n)
    }
}
