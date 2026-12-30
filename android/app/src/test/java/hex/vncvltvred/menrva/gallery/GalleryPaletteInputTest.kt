package hex.vncvltvred.menrva.gallery

import hex.vncvltvred.menrva.canvas.FullImportOwner
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
import kotlinx.coroutines.CancellationException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Real archive bytes and exclusive staged-source ownership, with a changing provider substitute. */
class GalleryPaletteInputTest {
    @get:Rule val temporary = TemporaryFolder()

    private fun zip(name: String, value: String): ByteArray = ByteArrayOutputStream().also { bytes ->
        ZipOutputStream(bytes).use { out ->
            out.putNextEntry(ZipEntry(name))
            out.write(value.toByteArray())
            out.closeEntry()
        }
    }.toByteArray()

    @Test
    fun renamedZipClassifierAndTransferredPaletteReadShareTheSameCapturedBytes() {
        val palette = zip("Swatches.json", """{"name":"First","swatches":[]}""")
        val replacement = zip("artwork.json", """{"name":"Other"}""")
        var opens = 0
        var closes = 0
        val selected = captureGallerySource(
            temporary.root,
            open = {
                val bytes = if (opens++ == 0) palette else replacement
                object : ByteArrayInputStream(bytes) {
                    override fun read(b: ByteArray, off: Int, len: Int): Int = super.read(b, off, minOf(1, len))
                    override fun close() { closes++; super.close() }
                }
            },
            kind = { fullGalleryCaptureKind("renamed.download", it) },
        )!!
        val staged = selected.fileForRead()!!
        assertEquals(1, opens)
        assertEquals(1, closes)
        assertArrayEquals(palette.copyOf(4), selected.head)
        assertArrayEquals(palette, staged.readBytes())
        ZipFile(staged).use { archive ->
            assertTrue(archive.getEntry("Swatches.json") != null)
            assertNull(archive.getEntry("artwork.json"))
        }
        val transfer = selected.takeStage()!!
        assertNull(selected.takeStage())
        selected.close()
        assertTrue(staged.isFile)
        assertArrayEquals(palette, transfer.swatchesBytes())
        transfer.close()
        assertFalse(staged.exists())
        assertTrue(temporary.root.list().orEmpty().isEmpty())
        assertEquals(1, opens)
        assertEquals(1, closes)
    }

    @Test
    fun foreignPaletteCopiesItsExactPrefixAndNonArchiveReadsHeaderOnly() {
        val foreign = "ASEFactual swatch bytes".toByteArray()
        val captured = captureGallerySource(temporary.root, { ByteArrayInputStream(foreign) }, {
            fullGalleryCaptureKind("different.name", it)
        })!!
        captured.use {
            assertArrayEquals(foreign.copyOf(4), it.head)
            it.takeStage()!!.use { stage -> assertArrayEquals(foreign, stage.swatchesBytes()) }
        }
        var bytesRead = 0
        var closes = 0
        val picture = captureGallerySource(temporary.root, {
            object : ByteArrayInputStream(byteArrayOf(8, 7, 6, 5, 4, 3, 2, 1)) {
                override fun read(b: ByteArray, off: Int, len: Int): Int = super.read(b, off, len).also { if (it > 0) bytesRead += it }
                override fun close() { closes++; super.close() }
            }
        }, { fullGalleryCaptureKind("photo.png", it) })!!
        picture.use {
            assertNull(it.fileForRead())
            assertNull(it.takeStage())
            assertEquals(4, bytesRead)
            assertEquals(1, closes)
        }
        assertTrue(temporary.root.list().orEmpty().isEmpty())
    }

    @Test
    fun canceledCopyAndProviderCloseFailureDoNotLeakOrPublishStage() {
        val bytes = zip("Swatches.json", "{}")
        val outsider = File(temporary.root, "unrelated").apply { writeText("keep") }
        var closes = 0
        fun open(failClose: Boolean) = object : ByteArrayInputStream(bytes) {
            override fun close() {
                closes++
                if (failClose) throw IOException("provider close failed")
                super.close()
            }
        }
        assertThrows(CancellationException::class.java) {
            captureGallerySource(temporary.root, { open(false) }, { GalleryCaptureKind.Archive }, progress = { throw CancellationException() })
        }
        assertEquals(1, closes)
        assertEquals(listOf("unrelated"), temporary.root.list().orEmpty().toList())
        assertThrows(IOException::class.java) {
            captureGallerySource(temporary.root, { open(true) }, { GalleryCaptureKind.Archive })
        }
        assertEquals(2, closes)
        assertEquals(listOf("unrelated"), temporary.root.list().orEmpty().toList())
        assertEquals("keep", outsider.readText())
    }

    @Test
    fun cancelRetiresOnlyItsOwnAdmissionAndActualHostsTransferTheirStage() {
        val old = GalleryPaletteAdmission()
        val next = GalleryPaletteAdmission()
        assertTrue(old.active())
        old.cancel()
        assertFalse(old.active())
        assertTrue(next.active())
        val root = "src/main/java/hex/vncvltvred/menrva"
        val full = File("$root/canvas/CanvasViewModel.kt").readText()
        val mini = File("../../mini/android/ui/src/main/java/hex/vncvltvred/menrva/mini/MiniViewModel.kt").readText()
        val shared = File("$root/gallery/InstallationPalettes.kt").readText()
        val capture = File("$root/gallery/GalleryPaletteInput.kt").readText()
        val owner = FullImportOwner<Unit>()
        val ticket = requireNotNull(owner.claim())
        val previousCard = ticket.startCard()
        val card = ticket.startCard()
        assertFalse(owner.cancel(ticket.identity, previousCard))
        assertFalse(owner.cancel(Any(), card))
        assertTrue(ticket.paletteAdmission.active())
        assertTrue(owner.cancel(ticket.identity, card))
        assertFalse(ticket.paletteAdmission.active())
        assertFalse(owner.cancel(ticket.identity, card))
        assertTrue(full.contains("if (importOwner.cancel(shown.owner, shown.card)) importShown = null"))
        assertTrue(full.contains("val admission = operation.paletteAdmission"))
        assertTrue(full.contains("paletteStore.importStagedSwatches(stage, name, first = false, admit = admission::active)"))
        assertTrue(mini.contains("palettes.importStagedFile(stage, result.name).await()"))
        assertTrue(mini.contains("ZipKind.Swatches -> return selected?.takeStage()"))
        assertTrue(shared.contains("prepared(first, admit)"))
        assertTrue(shared.contains("job.invokeOnCompletion { source.close() }"))
        assertTrue(capture.contains("if (capture == GalleryCaptureKind.Archive) Long.MAX_VALUE else PALETTE_SWATCH_FILE_MAX"))
    }
}
