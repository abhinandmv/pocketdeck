package dev.abhinandmv.pocketdeck

import java.io.File
import java.io.InputStream
import java.security.MessageDigest

/**
 * The Deck's Media library (see CONTEXT.md): the Ambient media the Agent has sent it, plus the
 * Ambient selection (what Ambient shows). Media that stops being shown is deleted soon after. Files are stored as
 * `<sha256>.<ext>`, so the same picture or video is kept once whichever way it arrived.
 * Plain JVM code (no Android), so it's unit-tested on the computer.
 */
class MediaLibrary(
    private val dir: File,
    private val selection: SelectionStore,
    /** Free space where the library lives; adding stops while it's below [SPACE_MARGIN]. */
    private val freeBytes: () -> Long = { dir.usableSpace },
) {
    data class Item(val file: File) {
        val name: String get() = file.name
        val sha256: String get() = file.nameWithoutExtension
        val ext: String get() = file.extension
        val size: Long get() = file.length()
        val isVideo: Boolean get() = ext in MediaReceiver.VIDEOS
    }

    /** Where the selection (a list of item names) is kept: SharedPreferences on the phone. */
    interface SelectionStore {
        fun load(): List<String>
        fun save(names: List<String>)

        /** Every name a selection still wants, including other computers' (#41): these are never pruned. */
        fun kept(): Set<String> = load().toSet()
    }

    init {
        dir.mkdirs()
    }

    /** Everything in the library, oldest first. */
    @Synchronized
    fun items(): List<Item> = dir.listFiles { f -> f.isFile && isLibraryName(f.name) }
        ?.sortedWith(compareBy({ it.lastModified() }, { it.name }))
        ?.map(::Item)
        ?: emptyList()

    /** The Ambient selection, in library order. Items deleted since are dropped. */
    @Synchronized
    fun selected(): List<Item> {
        val names = selection.load().toSet()
        return items().filter { it.name in names }
    }

    @Synchronized
    fun select(names: Collection<String>) {
        val known = items().map { it.name }.toSet()
        selection.save(names.filter { it in known }.distinct())
    }

    /**
     * Deletes media the selection no longer shows, so files the PC stopped showing don't pile up.
     * Files newer than [keepAfter] (ms since 1970) stay: they may be for a selection still on its
     * way. Returns how many were deleted.
     */
    @Synchronized
    fun pruneUnselected(keepAfter: Long): Int {
        val shown = selection.kept()
        val old = items().filter { it.name !in shown && it.file.lastModified() < keepAfter }
        old.forEach { it.file.delete() }
        return old.size
    }

    /** Copies a file in (hashing as it goes), or finds the copy already there. */
    @Synchronized
    fun add(input: InputStream, ext: String): Item {
        require(ext in MediaReceiver.IMAGES || ext in MediaReceiver.VIDEOS) { "Only pictures and videos can be shown." }
        checkSpace(0)
        val temp = File(dir, ".adding.tmp")
        val digest = MessageDigest.getInstance("SHA-256")
        try {
            temp.outputStream().use { out ->
                val buffer = ByteArray(64 * 1024)
                var total = 0L
                while (true) {
                    val n = input.read(buffer)
                    if (n < 0) break
                    total += n
                    require(total <= MediaReceiver.MAX_FILE_BYTES) { "A file is bigger than 500 MB." }
                    if (total % (16L * 1024 * 1024) < n) checkSpace(0) // every 16 MB or so
                    digest.update(buffer, 0, n)
                    out.write(buffer, 0, n)
                }
            }
            return keep(temp, digest.digest().toHex(), ext)
        } finally {
            temp.delete()
        }
    }

    /** Takes a file the transfer from the Agent has already checked against [sha256]. */
    @Synchronized
    fun addVerified(file: File, sha256: String, ext: String): Item {
        require(Pairing.isHex(sha256, 64) && (ext in MediaReceiver.IMAGES || ext in MediaReceiver.VIDEOS))
        return keep(file, sha256, ext)
    }

    @Synchronized
    fun delete(name: String) {
        if (!isLibraryName(name)) return
        File(dir, name).delete()
        selection.save(selection.load().filter { it != name })
    }

    fun totalBytes(): Long = items().sumOf { it.size }

    /** Refuses new media while the phone is nearly full, so the library never fills it up. */
    fun checkSpace(incoming: Long) {
        check(freeBytes() - incoming >= SPACE_MARGIN) { "The phone is nearly out of space." }
    }

    /**
     * One-off: moves media from before the library (a plain folder of files) in, and ticks it,
     * so updating the app keeps what Ambient was showing.
     */
    @Synchronized
    fun migrateFrom(old: File) {
        val files = old.listFiles()?.filter { it.isFile }?.sortedBy { it.name } ?: return
        val added = files.mapNotNull { f ->
            runCatching { f.inputStream().use { add(it, f.extension.lowercase()) } }.getOrNull()
        }
        select(selection.load() + added.map { it.name })
        old.deleteRecursively()
    }

    private fun keep(source: File, sha256: String, ext: String): Item {
        val target = File(dir, "$sha256.$ext")
        if (!target.exists()) {
            val newest = items().maxOfOrNull { it.file.lastModified() } ?: 0L
            if (!source.renameTo(target)) source.copyTo(target)
            // The library lists by modification time: keep the order things were added even when
            // several arrive within the same second (some filesystems only keep whole seconds).
            target.setLastModified(maxOf(System.currentTimeMillis(), newest + 1_000))
        }
        return Item(target)
    }

    private fun isLibraryName(name: String): Boolean {
        val sha = name.substringBefore('.')
        val ext = name.substringAfter('.', "")
        return Pairing.isHex(sha, 64) && (ext in MediaReceiver.IMAGES || ext in MediaReceiver.VIDEOS)
    }

    companion object {
        /** Keep this much free, so Ambient media never fills the phone. */
        const val SPACE_MARGIN = 200L * 1024 * 1024
    }
}
