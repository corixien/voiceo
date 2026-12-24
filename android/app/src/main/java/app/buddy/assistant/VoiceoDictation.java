package app.buddy.assistant;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import java.io.ByteArrayOutputStream;

import dev.voiceo.app.AssistantPipeline;

/**
 * The assistant's mic through Voiceo's chain (speech-to-text list, then cleanup list): record until the user
 * sends or pauses, then one pass over the whole recording. Shaped like Parakeet's engine.
 */
final class VoiceoDictation {
    private static final Handler main = new Handler(Looper.getMainLooper());
    private static final int PULL = 6400;
    /** Held while the worker checks it's still the current recording and reads the microphone. */
    private static final Object PULLING = new Object();
    private static volatile Voice.Listener listener;
    private static volatile boolean finishing;

    private VoiceoDictation() {
    }

    static boolean active() {
        return listener != null;
    }

    /** Start listening; an error message, or null when started. Main thread. */
    static String listen(Context c, Voice.Listener l) {
        final Context app = c.getApplicationContext();
        synchronized (PULLING) {
            listener = l;
        }
        finishing = false;
        l.onPartial("");
        final EndOfSpeech eos = new EndOfSpeech(Prefs.voicePauseMs(app));
        MicServer.levels = v -> main.post(() -> {
            if (listener != l || finishing) return;
            l.onLevel(v);
            if (eos.feed(v) && !Voice.held) finish(); // the user paused: send (not while the mic is held or locked)
        });
        if (!MicServer.startCapture(app)) {
            listener = null;
            MicServer.levels = null;
            return app.getString(R.string.dictation_mic_failed);
        }
        l.onStatus(null);
        new Thread(() -> work(app, l), "voiceo-listen").start();
        return null;
    }

    private static void work(Context app, Voice.Listener l) {
        ByteArrayOutputStream pcm = new ByteArrayOutputStream();
        try {
            int empty = 0;
            while (true) {
                byte[] b;
                synchronized (PULLING) {
                    if (listener != l) return; // cancelled: nothing is sent
                    b = MicServer.pull(PULL);
                }
                if (b.length > 0) {
                    empty = 0;
                    pcm.write(b, 0, b.length);
                    continue;
                }
                // the microphone stopped (the user finished): a last chunk may still be on its way
                if (!MicServer.recording() && ++empty > 3) break;
                Thread.sleep(40);
            }
            final String text = AssistantPipeline.run(app, pcm.toByteArray());
            main.post(() -> end(app, l, text, null));
        } catch (InterruptedException e) {
            main.post(() -> end(app, l, null, null));
        } catch (Exception e) {
            main.post(() -> end(app, l, null, e.getMessage()));
        }
    }

    /** The user is done: the microphone stops, and the recording is turned into text. Main thread. */
    static void finish() {
        Voice.Listener l = listener;
        if (l == null || finishing) return;
        finishing = true;
        final MicServer.Capture k = MicServer.current();
        main.postDelayed(() -> { // a quarter second more: often tapped on the last syllable
            if (k != null) k.stop();
        }, 250);
        l.onStatus(BuddyApp.str(R.string.dictation_transcribing));
    }

    /** Stop without a result. Main thread. */
    static void cancel() {
        Voice.Listener l;
        synchronized (PULLING) {
            l = listener;
            listener = null;
        }
        finishing = false;
        MicServer.levels = null;
        MicServer.endCapture();
        if (l != null) l.onEnd(null);
    }

    private static void end(Context app, Voice.Listener l, String text, String error) {
        if (listener != l) return; // (cancelled: it was told already)
        listener = null;
        finishing = false;
        MicServer.levels = null;
        MicServer.endCapture();
        if (text != null && !text.isEmpty()) l.onFinal(text);
        else l.onEnd(error != null ? error : app.getString(R.string.dictation_no_speech));
    }
}
