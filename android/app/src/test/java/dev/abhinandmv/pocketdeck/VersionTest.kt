package dev.abhinandmv.pocketdeck

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VersionTest {
    @Test
    fun comparesVersions() {
        assertTrue(isNewer("0.2.0", "0.1.9"))
        assertTrue(isNewer("0.10.0", "0.9.0"))
        assertFalse(isNewer("0.1.0", "0.1.0"))
        assertFalse(isNewer("0.1.0", "0.2.0"))
        assertFalse(isNewer("0.2.0", "garbage"))
        assertFalse(isNewer("0.2", "0.1.0"))
    }
}
