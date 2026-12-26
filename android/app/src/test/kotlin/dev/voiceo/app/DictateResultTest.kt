package dev.voiceo.app

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DictateResultTest {
    @Test fun aCleanDictationAlwaysReturnsItsText() {
        assertTrue(callerGetsText(insert = true, text = "Hallo", error = null))
        assertTrue(callerGetsText(insert = false, text = "Hallo", error = null))
    }

    @Test fun aWarningOnlyFailsCallersThatWantTheTextInserted() {
        assertFalse(callerGetsText(insert = true, text = "Hallo", error = "Kein Textfeld aktiv: in Zwischenablage kopiert"))
        assertTrue(callerGetsText(insert = false, text = "Hallo", error = "Kein Textfeld aktiv: in Zwischenablage kopiert"))
        assertTrue(callerGetsText(insert = false, text = "Hallo", error = "Cleanup fehlgeschlagen: Zeitüberschreitung"))
    }

    @Test fun withoutTextThereIsNothingToReturn() {
        assertFalse(callerGetsText(insert = false, text = null, error = "Abgebrochen"))
        assertFalse(callerGetsText(insert = true, text = null, error = "Keine Sprache erkannt"))
    }
}
