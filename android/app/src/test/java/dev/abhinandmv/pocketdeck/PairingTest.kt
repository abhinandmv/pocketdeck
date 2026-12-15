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

    @Test
    fun believesForgottenOnlyFromTheComputerInUse() {
        val macId = mac.take(16)
        // Over Wi-Fi the socket is pinned to the computer in use.
        assertTrue(Pairing.believesForgotten(Link.WIFI, macId, macId, null, qrPending = false))
        // ...unless a QR code's computer is being tried, or it names another computer.
        assertFalse(Pairing.believesForgotten(Link.WIFI, macId, macId, null, qrPending = true))
        assertFalse(Pairing.believesForgotten(Link.WIFI, macId, windows.take(16), null, qrPending = false))
        // Over USB only with the cable in that computer, as adb said.
        assertTrue(Pairing.believesForgotten(Link.USB, macId, macId, mac, qrPending = false))
        assertFalse(Pairing.believesForgotten(Link.USB, macId, macId, windows, qrPending = false))
        assertFalse(Pairing.believesForgotten(Link.USB, macId, macId, null, qrPending = false))
    }
}
