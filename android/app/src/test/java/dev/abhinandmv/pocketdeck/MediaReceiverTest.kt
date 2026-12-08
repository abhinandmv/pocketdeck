package dev.abhinandmv.pocketdeck

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.security.MessageDigest

class MediaReceiverTest {
    private val dir: File = Files.createTempDirectory("pocketdeck").toFile()
    private val incoming = File(dir, "incoming")

    private fun sha(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).toHex()
    private fun expect(ext: String, bytes: ByteArray) = MediaReceiver.Expected(ext, bytes.size.toLong(), sha(bytes))

    @Test
    fun receivesFilesInPiecesAndInOrder() {
        val picture = ByteArray(700) { it.toByte() }
        val video = "not really a video".toByteArray()
        val r = MediaReceiver(incoming)
        r.begin("t1", listOf(expect("png", picture), expect("mp4", ByteArray(0)), expect("mp4", video)))
        picture.toList().chunked(256).forEach { r.chunk(it.toByteArray()) }
        r.chunk(video)
        val done = r.end("t1").getOrThrow()
        assertEquals(listOf("000.png", "001.mp4", "002.mp4"), done.map { it.file.name })
        assertTrue(done[0].file.readBytes().contentEquals(picture))
        assertEquals(sha(picture), done[0].expected.sha256)
    }

    @Test
    fun reportsReceiveProgressThenIdle() {
        val seen = mutableListOf<Int?>()
        val r = MediaReceiver(incoming, onProgress = { seen.add(it) })
        val a = ByteArray(300) { 1 }
        val b = ByteArray(100) { 2 }
        r.begin("t", listOf(expect("png", a), expect("png", b)))
        a.toList().chunked(100).forEach { r.chunk(it.toByteArray()) }
        r.chunk(b)
        r.end("t").getOrThrow()
        assertEquals(listOf(0, 25, 50, 75, 100, null), seen)

        // Cut off (the Link dropped): the sheet stops showing it.
        seen.clear()
        r.begin("t2", listOf(expect("png", a)))
        r.abort()
        assertEquals(listOf(0, null), seen)
    }

    @Test
    fun takesASecondTransferOnTheSameConnection() {
        // One receiver lives as long as the connection: each transfer must start from its first file.
        val r = MediaReceiver(incoming)
        val first = "first".toByteArray()
        r.begin("t1", listOf(expect("png", first)))
        r.chunk(first)
        r.end("t1").getOrThrow()
        r.abort()

        val second = "second".toByteArray()
        r.begin("t2", listOf(expect("png", second)))
        r.chunk(second)
        val done = r.end("t2").getOrThrow()
        assertTrue(done[0].file.readBytes().contentEquals(second))
    }

    @Test
    fun refusesDamagedOrOversizedData() {
        val bytes = "hello".toByteArray()
        val damaged = MediaReceiver(incoming)
        damaged.begin("t", listOf(expect("png", bytes)))
        damaged.chunk("HELLO".toByteArray())
        assertTrue(damaged.end("t").isFailure)
        assertFalse("nothing left behind", incoming.exists())

        val tooMuch = MediaReceiver(incoming)
        tooMuch.begin("t", listOf(expect("png", bytes)))
        tooMuch.chunk("hello!".toByteArray())
        assertNotNull(tooMuch.error)
        assertTrue(tooMuch.end("t").isFailure)

        val short = MediaReceiver(incoming)
        short.begin("t", listOf(expect("png", bytes)))
        short.chunk("hel".toByteArray())
        assertTrue("a missing piece fails", short.end("t").isFailure)
    }

    @Test
    fun refusesSetsThePhoneHasNoRoomFor() {
        val r = MediaReceiver(incoming, canStore = { bytes -> if (bytes > 10) "The phone is nearly out of space." else null })
        r.begin("t", listOf(expect("mp4", ByteArray(11))))
        assertEquals("The phone is nearly out of space.", r.error)
        assertTrue(r.end("t").isFailure)
    }

    @Test
    fun refusesWhatItCantShow() {
        val ok = expect("png", ByteArray(1))
        assertNotNull(MediaReceiver.check(emptyList()))
        assertNotNull(MediaReceiver.check(listOf(ok.copy(ext = "exe"))))
        assertNotNull(MediaReceiver.check(listOf(ok.copy(size = MediaReceiver.MAX_FILE_BYTES + 1))))
        assertNotNull(MediaReceiver.check(listOf(ok.copy(sha256 = "nope"))))
        assertEquals(null, MediaReceiver.check(listOf(ok)))
        assertTrue(MediaReceiver(incoming).end("never-begun").isFailure)
    }
}
