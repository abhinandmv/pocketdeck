package dev.abhinandmv.pocketdeck

import java.io.File
import java.io.OutputStream
import java.security.MessageDigest

/**
 * Receives an Ambient media set from the Agent (see docs/protocol.md): after `mediaBegin` the
 * files arrive in order as binary pieces, each checked against its size and SHA-256. Files go to
 * [incoming]; nothing replaces the current set until every file has arrived intact.
 * Plain JVM code (no Android), so it's unit-tested on the computer.
 */
class MediaReceiver(
    private val incoming: File,
    /** Why there's no room for this many bytes, or null if there is. */
    private val canStore: (Long) -> String? = { null },
    /** Percent of the transfer received, on each whole-percent change; null when it's over. */
    private val onProgress: (Int?) -> Unit = {},
) {
    data class Expected(val ext: String, val size: Long, val sha256: String)

    /** A file that arrived intact: [expected]'s checksum matches it. */
    data class Received(val file: File, val expected: Expected)

    private var transfer: String? = null
    private var files: List<Expected> = emptyList()
    private var index = 0
    private var written = 0L
    private var out: OutputStream? = null
    private var digest: MessageDigest? = null
    private var received = 0L
    private var shown = -1

    /** Why the current transfer is being refused, if it is. Pieces after a failure are ignored. */
    var error: String? = null
        private set

    @Synchronized
    fun begin(transfer: String, files: List<Expected>) {
        abort()
        this.transfer = transfer
        this.files = files
        index = 0 // each transfer starts at its first file, however many came before on this connection
        error = check(files) ?: canStore(files.sumOf { it.size })
        if (error != null) return
        received = 0
        report()
        incoming.mkdirs()
        openNext()
    }

    @Synchronized
    fun chunk(bytes: ByteArray) {
        if (transfer == null || error != null) return
        val file = files.getOrNull(index) ?: return fail("More data arrived than was announced.")
        if (written + bytes.size > file.size) return fail("A file was bigger than announced.")
        runCatching { out!!.write(bytes) }.onFailure { return fail("Couldn't save the media: ${it.message}") }
        digest!!.update(bytes)
        written += bytes.size
        received += bytes.size
        report()
        if (written == file.size) finishFile()
    }

    /**
     * The verified files, ready to go into the library (call [abort] afterwards to clear up), or
     * why the transfer failed.
     */
    @Synchronized
    fun end(transfer: String): Result<List<Received>> {
        val result = when {
            transfer != this.transfer -> Result.failure(IllegalStateException("That isn't the transfer in progress."))
            error != null -> Result.failure(IllegalStateException(error))
            index < files.size -> Result.failure(IllegalStateException("Some of the media didn't arrive."))
            else -> Result.success(files.mapIndexed { i, e -> Received(File(incoming, "%03d.%s".format(i, e.ext)), e) })
        }
        out?.close()
        out = null
        this.transfer = null
        idle()
        if (result.isFailure) incoming.deleteRecursively()
        return result
    }

    /** Drops a transfer that won't finish (the Link went away); the current set is untouched. */
    @Synchronized
    fun abort() {
        closeQuietly()
        transfer = null
        error = null
        idle()
        incoming.deleteRecursively()
    }

    private fun openNext() {
        val file = files.getOrNull(index) ?: return
        written = 0
        digest = MessageDigest.getInstance("SHA-256")
        out = File(incoming, "%03d.%s".format(index, file.ext)).outputStream()
        if (file.size == 0L) finishFile() // an empty file is complete as soon as it's opened
    }

    /** Closing after a failure: the transfer is already lost, so a second error adds nothing. */
    private fun closeQuietly() {
        try {
            out?.close()
        } catch (e: java.io.IOException) {
            // ignored on purpose
        }
        out = null
    }

    private fun finishFile() {
        out?.close()
        out = null
        val got = digest!!.digest().toHex()
        if (got != files[index].sha256) return fail("A file was damaged on the way (checksum mismatch).")
        index++
        openNext()
    }

    private fun report() {
        val total = files.sumOf { it.size }
        val percent = if (total == 0L) 100 else (received * 100 / total).toInt()
        if (percent != shown) {
            shown = percent
            onProgress(percent)
        }
    }

    private fun idle() {
        if (shown != -1) onProgress(null)
        shown = -1
    }

    private fun fail(why: String) {
        error = why
        closeQuietly()
    }

    companion object {
        const val MAX_FILES = 50
        const val MAX_FILE_BYTES = 500L * 1024 * 1024
        val IMAGES = setOf("jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp")
        val VIDEOS = setOf("mp4", "webm", "mkv", "3gp", "mov", "m4v")

        /** The phone names files itself, so only the extension, size and checksum are trusted. */
        fun check(files: List<Expected>): String? = when {
            files.isEmpty() || files.size > MAX_FILES -> "Send between 1 and $MAX_FILES files."
            files.any { it.ext !in IMAGES && it.ext !in VIDEOS } -> "Only pictures and videos can be shown."
            files.any { it.size !in 0..MAX_FILE_BYTES } -> "A file is bigger than 500 MB."
            files.any { !Pairing.isHex(it.sha256, 64) } -> "A file arrived without a valid checksum."
            else -> null
        }
    }
}
