package hex.vncvltvred.menrva

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.OutputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Faults at each real transaction boundary, against actual opened source files. */
class PendingGalleryWriteTest {
    @get:Rule val folder = TemporaryFolder()
    private val bytes = ByteArray(131_079) { (it * 37).toByte() }
    private val failures = mutableListOf<GalleryWriteStep>()
    private val removed = mutableListOf<String>()
    private val events = mutableListOf<String>()
    private val row = "new-pending-81"

    private fun source() = folder.newFile("export.png").apply { writeBytes(bytes) }
    private fun save(
        source: File,
        insert: () -> String? = { events += "insert"; row },
        open: (String) -> OutputStream? = { events += "open"; ByteArrayOutputStream() },
        verify: (String, Long) -> Unit = { _, _ -> events += "verify" },
        publish: (String) -> Int = { events += "publish"; 1 },
        removePending: (String) -> Int = { removed += it; 1 },
    ): Boolean = writePendingGalleryItem(
        { source.inputStream() }, insert, open, verify, publish, removePending,
        { step, _ -> failures += step },
    )

    @Test
    fun wholeRealFileAndBothClosesPrecedeVerificationAndPublication() {
        val input = source()
        val dest = folder.newFile("pending")
        val closed = mutableListOf<String>()
        assertTrue(writePendingGalleryItem(
            from = {
                object : java.io.FileInputStream(input) {
                    override fun close() { super.close(); if ("source" !in closed) closed += "source" }
                }
            },
            insert = { assertTrue(closed.isEmpty()); row },
            open = { actual ->
                assertEquals(row, actual)
                object : java.io.FileOutputStream(dest) {
                    override fun close() { super.close(); if ("destination" !in closed) closed += "destination" }
                }
            },
            verify = { actual, expected ->
                assertEquals(row, actual)
                assertEquals(listOf("destination", "source"), closed)
                assertEquals(bytes.size.toLong(), expected)
                assertArrayEquals(bytes, dest.readBytes())
                events += "verify"
            },
            publish = { actual ->
                assertEquals(row, actual)
                assertEquals(listOf("verify"), events)
                events += "publish"
                1
            },
            removePending = { removed += it; 1 },
            failed = { step, _ -> failures += step },
        ))
        assertEquals(listOf("verify", "publish"), events)
        assertTrue(removed.isEmpty())
        assertTrue(failures.isEmpty())
        assertArrayEquals(bytes, input.readBytes())
    }

    @Test
    fun missingEmptyAndNullInsertCannotOpenOrDeleteAnyRow() {
        val file = source()
        assertTrue(file.delete())
        assertFalse(save(file))
        assertEquals(listOf(GalleryWriteStep.SOURCE), failures)
        file.writeBytes(byteArrayOf())
        assertFalse(save(file))
        assertTrue(events.isEmpty())
        file.writeBytes(bytes)
        assertFalse(save(file, insert = { null }))
        assertEquals(GalleryWriteStep.INSERT, failures.last())
        assertTrue(events.isEmpty())
        assertTrue(removed.isEmpty())
    }

    @Test
    fun nullDescriptorAndShortOrGrowingSourceOnlyCleanOwnedInsertion() {
        val input = source()
        assertFalse(save(input, open = { null }))
        assertEquals(GalleryWriteStep.OPEN, failures.last())
        assertFalse(save(input, insert = {
            input.outputStream().use { it.write(bytes, 0, 7) }
            row
        }))
        assertEquals(GalleryWriteStep.COPY, failures.last())
        input.writeBytes(bytes)
        assertFalse(save(input, insert = {
            input.appendBytes(byteArrayOf(8))
            row
        }))
        assertEquals(GalleryWriteStep.COPY, failures.last())
        assertFalse(events.contains("verify"))
        assertFalse(events.contains("publish"))
        assertEquals(listOf(row, row, row), removed)
    }

    @Test
    fun writeCloseAndVerificationFailuresCannotPublish() {
        val input = source()
        assertFalse(save(input, open = {
            object : OutputStream() {
                override fun write(b: Int) { throw IOException("storage full") }
            }
        }))
        assertEquals(GalleryWriteStep.COPY, failures.last())
        assertFalse(save(input, open = {
            object : ByteArrayOutputStream() {
                override fun close() { throw IOException("close failed") }
            }
        }))
        assertEquals(GalleryWriteStep.CLOSE, failures.last())
        assertFalse(save(input, verify = { _, _ -> throw IOException("size mismatch") }))
        assertEquals(GalleryWriteStep.VERIFY, failures.last())
        assertFalse(events.contains("publish"))
        assertEquals(listOf(row, row, row), removed)
        assertArrayEquals(bytes, input.readBytes())
    }

    @Test
    fun aLostPublicationResponseNeverDeletesAnAlreadyPublishedItem() {
        val input = source()
        assertFalse(save(input, publish = { 0 }))
        assertEquals(GalleryWriteStep.PUBLISH, failures.last())
        assertEquals(listOf(row), removed)
        var pending = true
        var published = false
        assertFalse(save(input, publish = {
            pending = false
            published = true
            throw IOException("response lost")
        }, removePending = { actual ->
            assertEquals(row, actual)
            // The actual adapter supplies IS_PENDING=1 to its exact URI deletion.
            if (pending) { published = false; 1 } else 0
        }))
        assertTrue(published)
        assertFalse(pending)
        assertEquals(listOf(GalleryWriteStep.PUBLISH, GalleryWriteStep.CLEANUP), failures.takeLast(2))
        assertArrayEquals(bytes, input.readBytes())
    }

    @Test
    fun onlyActualKnownNameExhaustionGetsAnotherInsertionAttempt() {
        var calls = 0
        val refusal = IllegalStateException("Media provider unavailable")
        val error = runCatching { underAFreeName<String>("a.png", "date") { calls++; throw refusal } }.exceptionOrNull()
        assertEquals(refusal, error)
        assertEquals(1, calls)
        assertEquals("a date.png", underAFreeName("a.png", "date") {
            if (it == "a.png") throw IllegalStateException("Failed to build unique file: a.png")
            it
        })
        assertEquals("Couldn't save to Gallery\nTry Save to device → Downloads.", galleryFallback("Couldn't save to Gallery", 1))
        assertEquals("Saved 1 of 2 to Gallery\nTry Save to device and choose a folder.", galleryFallback("Saved 1 of 2 to Gallery", 2))
    }
}
