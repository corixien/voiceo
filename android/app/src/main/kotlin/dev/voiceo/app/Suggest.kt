package dev.voiceo.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build

/**
 * "Als Regel merken?": a correction the user made after a dictation is asked about, never stored by itself.
 * Ja stores it as a dictionary rule, Nein stores nothing and the same correction may be asked again.
 * Desktop twin: the question window in src-tauri (suggest.html, answer_suggestion).
 */
object Suggest {
    const val CHANNEL = "suggest"
    const val ACTION = "dev.voiceo.action.SUGGEST"
    const val EXTRA_FROM = "from"
    const val EXTRA_TO = "to"
    const val EXTRA_YES = "yes"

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

    fun notificationId(from: String, to: String): Int = (from + "\u0000" + to).hashCode()

    fun ask(ctx: Context, from: String, to: String, de: Boolean) {
        val nm = ctx.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, if (de) "Lernen" else "Learning", NotificationManager.IMPORTANCE_DEFAULT))
        }
        val id = notificationId(from, to)
        val title = if (de) "Als Regel merken?" else "Remember as a rule?"
        val hint = if (de) "Du hast einen Text nachbearbeitet. Soll Voiceo diese Änderung künftig automatisch machen?"
            else "You edited a dictated text. Should Voiceo make this change automatically from now on?"
        fun action(yes: Boolean): Notification.Action {
            val label = if (yes) (if (de) "Ja" else "Yes") else (if (de) "Nein" else "No")
            val intent = Intent(ctx, SuggestReceiver::class.java).setAction(ACTION)
                .putExtra(EXTRA_FROM, from).putExtra(EXTRA_TO, to).putExtra(EXTRA_YES, yes)
            val pi = PendingIntent.getBroadcast(ctx, id + if (yes) 1 else 2, intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            return Notification.Action.Builder(0, label, pi).build()
        }
        val n = Notification.Builder(ctx, CHANNEL)
            .setSmallIcon(R.drawable.ic_mic)
            .setContentTitle(title)
            .setContentText("$from → $to")
            .setStyle(Notification.BigTextStyle().bigText("$from → $to\n$hint"))
            .addAction(action(true))
            .addAction(action(false))
            .setAutoCancel(true)
            .build()
        nm.notify(id, n)
    }
}

/** Answers from the question notification. Ja stores the rule; both answers clear the notification. */
class SuggestReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        val from = intent.getStringExtra(Suggest.EXTRA_FROM) ?: return
        val to = intent.getStringExtra(Suggest.EXTRA_TO) ?: return
        if (intent.getBooleanExtra(Suggest.EXTRA_YES, false)) Store(ctx).addLearned(from, to)
        ctx.getSystemService(NotificationManager::class.java).cancel(Suggest.notificationId(from, to))
    }
}
