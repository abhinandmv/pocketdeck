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
        assertFalse(shouldShowAmbient(auto.copy(mode = DisplayMode.DECK_ONLY), 100 * min, 0, 0))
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
        // A tap doesn't bring the Keys back while it's away, in any mode.
        assertTrue(shouldShowAmbient(auto, now = 60_000, lastTouch = 30_000, awaySince = 10_000))
        assertTrue(shouldShowAmbient(auto.copy(mode = DisplayMode.DECK_ONLY), now = 60_000, lastTouch = 30_000, awaySince = 10_000))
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

    @Test
    fun takesOnlyTheNineSpots() {
        val now = AmbientSettings()
        assertEquals(Spot.BOTTOM_LEFT, now.clockAt)
        val moved = now.merged(null, null, null, null, null, null, "topRight", "bottom")
        assertEquals(Spot.TOP_RIGHT, moved.clockAt)
        assertEquals(Spot.BOTTOM, moved.musicAt)
        assertEquals("unknown spot kept as it was", moved, moved.merged(null, null, null, null, null, null, "middle", ""))
        assertEquals(9, Spot.entries.map { it.wire }.toSet().size)
    }

    @Test
    fun takesOnlySizesInTensFrom50To200() {
        val now = AmbientSettings()
        val sized = now.merged(null, null, null, null, null, null, null, null, 150, 70)
        assertEquals(150, sized.clockScale)
        assertEquals(70, sized.musicScale)
        assertEquals(false, now.merged(null, null, null, null, null, null, null, null, null, null, false).musicControls)
        assertEquals("not sent: kept", true, now.merged(null, null, null, null, null, null, null, null, null, null, null).musicControls)
        for (bad in listOf(40, 210, 155, -1)) assertEquals("$bad kept as it was", 150, sized.merged(null, null, null, null, null, null, null, null, bad, null).clockScale)
    }

    @Test
    fun overlayIsTheClockAndMusicSwitches() {
        val d = AmbientSettings()
        assertEquals("today's phones keep their clock and no card", Overlay.CLOCK, d.overlay)
        assertEquals(Overlay.BOTH, d.merged(null, null, null, null, null, true).overlay)
        assertEquals(Overlay.MUSIC, d.merged(null, null, null, false, null, true).overlay)
        assertEquals(Overlay.NOTHING, d.merged(null, null, null, false, null, false).overlay)
        // Every pair of switches is exactly one choice.
        assertEquals(4, Overlay.entries.map { it.clock to it.music }.toSet().size)
    }

    @Test
    fun progressMovesOnOnlyWhilePlaying() {
        val t = NowPlaying("spotify", "Perfect", "Ed Sheeran", 263_400, 115_000, playing = true, shuffle = false, repeat = "off", id = "1", receivedAt = 1_000)
        assertEquals(117_000, t.positionAt(3_000))
        assertEquals("never past the end", 263_400, t.positionAt(10_000_000))
        assertEquals(115_000, t.copy(playing = false).positionAt(3_000))
        assertEquals(listOf("shuffle", "previous", "playpause", "next", "repeat"), NowPlaying.CONTROLS)
    }
}
