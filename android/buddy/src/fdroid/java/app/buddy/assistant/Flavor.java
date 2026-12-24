package app.buddy.assistant;

/** Voiceo's build of Buddy's F-Droid flavour, used because it has no self-updater (it would offer Buddy's releases). */
final class Flavor {
    static final boolean FDROID = true;
    /** Where this build comes from, for a bug report (CheckActivity). */
    static final String STORE = "Voiceo";

    private Flavor() {
    }
}
