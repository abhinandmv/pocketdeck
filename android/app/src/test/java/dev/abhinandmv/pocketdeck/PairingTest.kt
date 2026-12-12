package dev.abhinandmv.pocketdeck

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingTest {
    private val mac = "a".repeat(64)
    private val windows = "b".repeat(64)

    @Test
    fun trustsOnlyTheCertificateThatCameAnotherWay() {
        // Plugged into Windows: adb said Windows, so Windows' answer is trusted even though the phone knows the Mac.
        assertTrue(Pairing.accepts(windows, windows))
        // Something else answering on the USB port can't name its own certificate.
        assertFalse(Pairing.accepts(windows, mac))
        // Nothing came over adb or in a QR code: trust nothing.
        assertFalse(Pairing.accepts(null, mac))
    }
}
