package dev.abhinandmv.pocketdeck

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.File
import java.nio.file.Files

class MediaLibraryTest {
    private val root: File = Files.createTempDirectory("pocketdeck-lib").toFile()
    private val saved = mutableListOf<String>()
    private val store = object : MediaLibrary.SelectionStore {
        override fun load() = saved.toList()
        override fun save(names: List<String>) {
            saved.clear()
            saved.addAll(names)
        }
    }
    private val lib = MediaLibrary(File(root, "library"), store, freeBytes = { Long.MAX_VALUE })

    private fun add(text: String, ext: String = "png") = lib.add(text.byteInputStream(), ext)

    @Test
    fun keepsEachFileOnceWhicheverWayItArrives() {
        val a = add("sunset")
        val again = add("sunset")
        assertEquals(a.name, again.name)
        assertEquals(1, lib.items().size)

        // The same bytes arriving from the Agent (already checked) don't make a second copy.
        val received = File(root, "000.png").apply { writeText("sunset") }
        assertEquals(a.name, lib.addVerified(received, a.sha256, "png").name)
        assertEquals(1, lib.items().size)

        add("mountains", "mp4")
        assertEquals(2, lib.items().size)
        assertTrue(lib.items()[1].isVideo)
        assertEquals("sunset".length + "mountains".length.toLong(), lib.totalBytes())
    }

    @Test
    fun pruneDeletesOnlyOldUnshownMedia() {
        val shown = add("shown")
        val old = add("old")
        val fresh = add("fresh")
        old.file.setLastModified(1_000_000)
        shown.file.setLastModified(1_000_000)
        lib.select(listOf(shown.name))

        // Only "fresh" is newer than the cut-off: it may be for a selection still on its way.
        assertEquals(1, lib.pruneUnselected(keepAfter = 2_000_000))
        assertEquals(listOf(shown.name, fresh.name).sorted(), lib.items().map { it.name }.sorted())
        assertEquals(listOf(shown.name), lib.selected().map { it.name })
    }

    @Test
    fun pruneKeepsWhatAnotherComputerChose() {
        // #41: the Mac's live wallpaper stays while the PC's choice is shown, so switching back needs no resend.
        val other = mutableSetOf<String>()
        val perComputer = object : MediaLibrary.SelectionStore by store {
            override fun kept() = saved.toSet() + other
        }
        val lib = MediaLibrary(File(root, "library"), perComputer, freeBytes = { Long.MAX_VALUE })
        val macs = lib.add("mac wallpaper".byteInputStream(), "mp4")
        val pcs = lib.add("pc wallpaper".byteInputStream(), "png")
        listOf(macs, pcs).forEach { it.file.setLastModified(1_000_000) }
        other += macs.name
        lib.select(listOf(pcs.name))

        assertEquals(0, lib.pruneUnselected(keepAfter = 2_000_000))
        assertEquals(listOf(pcs.name), lib.selected().map { it.name })
        // Once no computer wants it (that computer forgotten), it goes.
        other.clear()
        assertEquals(1, lib.pruneUnselected(keepAfter = 2_000_000))
        assertEquals(listOf(pcs.name), lib.items().map { it.name })
    }

    @Test
    fun selectionFollowsSelectAndDeletes() {
        val a = add("one")
        val b = add("two")
        assertTrue("nothing ticked yet: Ambient shows the clock", lib.selected().isEmpty())

        lib.select(listOf(b.name, a.name))
        assertEquals("library order, not select order", listOf(a.name, b.name), lib.selected().map { it.name })

        lib.select(listOf(b.name))
        assertEquals(listOf(b.name), lib.selected().map { it.name })

        lib.delete(b.name)
        assertFalse(b.file.exists())
        assertTrue(lib.selected().isEmpty())
        assertEquals(listOf(a.name), lib.items().map { it.name })

        lib.select(listOf(a.name, "not-in-library.png"))
        assertEquals(listOf(a.name), saved)
    }

    @Test
    fun listsInTheOrderThingsWereAdded() {
        // Added within the same instant: the order must still be the adding order, not the hash order.
        val names = (1..12).map { add("item $it").name }
        assertEquals(names, lib.items().map { it.name })
    }

    @Test
    fun refusesWhatItCantShowOrHasNoRoomFor() {
        try {
            add("x", "exe")
            fail("exe accepted")
        } catch (_: IllegalArgumentException) {
        }
        val full = MediaLibrary(File(root, "full"), store, freeBytes = { MediaLibrary.SPACE_MARGIN - 1 })
        try {
            full.add("x".byteInputStream(), "png")
            fail("added to a full phone")
        } catch (e: IllegalStateException) {
            assertTrue(e.message!!.contains("out of space"))
        }
        assertTrue(full.items().isEmpty())
    }

    @Test
    fun updatingKeepsWhatAmbientWasShowing() {
        val old = File(root, "ambient").apply { mkdirs() }
        File(old, "000.png").writeText("old picture")
        File(old, "001.mp4").writeText("old video")
        lib.migrateFrom(old)
        assertFalse(old.exists())
        assertEquals(2, lib.items().size)
        assertEquals(2, lib.selected().size)
        lib.migrateFrom(old) // nothing left to move: a no-op
        assertEquals(2, lib.items().size)
    }
}
