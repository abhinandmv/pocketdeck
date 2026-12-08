package dev.abhinandmv.pocketdeck

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AmbientTest {
    private val auto = AmbientSettings(mode = DisplayMode.AUTO, idleMinutes = 5)
    private val min = 60_000L

    @Test
    fun fixedModesIgnoreTimers() {
        assertFalse(shouldShowAmbient(auto.copy(mode = DisplayMode.DECK_ONLY), 100 * min, 0, 1))
        assertTrue(shouldShowAmbient(auto.copy(mode = DisplayMode.AMBIENT_ONLY), 0, 0, 0))
    }

    @Test
    fun autoWaitsForTheIdleTime() {
        assertFalse(shouldShowAmbient(auto, now = 4 * min, lastTouch = 0, awaySince = 0))
        assertTrue(shouldShowAmbient(auto, now = 5 * min, lastTouch = 0, awaySince = 0))
    }

    @Test
    fun autoGoesAmbientWhenTheComputerIsAway() {
        // Away for 5 s: still within the grace for a USB↔Wi-Fi switch.
        assertFalse(shouldShowAmbient(auto, now = 15_000, lastTouch = 1_000, awaySince = 10_000))
        // Away for 10 s and untouched since: Ambient.
        assertTrue(shouldShowAmbient(auto, now = 20_000, lastTouch = 1_000, awaySince = 10_000))
        // Tapped after it went away: Keys stay until the idle time runs out.
        assertFalse(shouldShowAmbient(auto, now = 60_000, lastTouch = 30_000, awaySince = 10_000))
        assertTrue(shouldShowAmbient(auto, now = 30_000 + 5 * min, lastTouch = 30_000, awaySince = 10_000))
    }

    @Test
    fun takesOnlyValidSettingsFromTheAgent() {
        val now = AmbientSettings(mode = DisplayMode.AUTO, idleMinutes = 5, rotateSeconds = 60, clock = true)
        assertEquals(
            AmbientSettings(DisplayMode.AMBIENT_ONLY, idleMinutes = 10, rotateSeconds = 0, clock = false),
            now.merged("ambientOnly", 10, 0, false),
        )
        // Unknown mode, an idle time the phone doesn't offer, a negative interval: all kept as they were.
        assertEquals(now, now.merged("sometimes", 7, -1, null))
        assertEquals(now.copy(mode = DisplayMode.DECK_ONLY), now.merged("keysOnly", null, null, null))
    }

    @Test
    fun takesOnlyKnownClockStyles() {
        val now = AmbientSettings()
        assertEquals(ClockStyle.THIN, now.clockStyle)
        assertEquals(ClockStyle.SERIF, now.merged(null, null, null, null, "serif").clockStyle)
        assertEquals("unknown style kept as it was", ClockStyle.THIN, now.merged(null, null, null, null, "comic").clockStyle)
        // Every style has a distinct name on the wire.
        assertEquals(ClockStyle.entries.size, ClockStyle.entries.map { it.wire }.toSet().size)
    }
}
