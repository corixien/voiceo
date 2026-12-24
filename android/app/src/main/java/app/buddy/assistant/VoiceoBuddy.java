package app.buddy.assistant;

import android.content.Context;
import android.content.Intent;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/** What Voiceo's dictation (dev.voiceo.app) uses of the assistant. Public: Buddy's classes are package-private. */
public final class VoiceoBuddy {
    private static final int TIMEOUT_SEC = 40;

    private VoiceoBuddy() {
    }

    /** Claude Code is installed in the assistant's Linux and signed in with the user's plan (no API key). */
    public static boolean claudeReady(Context c) {
        return SetupState.planSignedIn(c, "claude");
    }

    /** One text-only Claude Code call (no tools, nothing saved). Blocking; throws with the reason. */
    public static String claude(Context c, String model, String system, String prompt) throws Exception {
        if (!model.matches("[A-Za-z0-9._:/-]+")) model = "haiku"; // it goes into a shell command
        String id = "voiceo-" + Long.toHexString(System.nanoTime());
        File dir = new File(Linux.root(c), "root/review");
        dir.mkdirs();
        File sys = new File(dir, id + ".sys"), in = new File(dir, id + ".txt");
        try {
            write(sys, system);
            write(in, prompt);
            // stderr is dropped: a warning there must not end up in the dictated text
            String out = Linux.exec(c, "cd /root/review && " + Providers.claudeEnv(c) + "timeout " + TIMEOUT_SEC
                    + " claude -p --model " + model + " --tools '' --strict-mcp-config --no-session-persistence"
                    + " --system-prompt \"$(cat " + id + ".sys)\" < " + id + ".txt 2>/dev/null", TIMEOUT_SEC + 5).trim();
            if (!out.endsWith("[exit 0]")) throw new Exception("Claude: keine Antwort (" + tail(out) + ")");
            return out.substring(0, out.length() - "[exit 0]".length()).trim();
        } finally {
            sys.delete();
            in.delete();
        }
    }

    /** The assistant's main screen (its chats; sign-in and setup are reached from there). */
    public static void openAssistant(Context c) {
        c.startActivity(new Intent(c, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }

    private static String tail(String s) {
        return s.length() > 200 ? s.substring(s.length() - 200) : s;
    }

    private static void write(File f, String s) throws Exception {
        try (FileOutputStream o = new FileOutputStream(f)) {
            o.write(s.getBytes(StandardCharsets.UTF_8));
        }
    }
}
