package hex.vncvltvred.menrva.gallery

import hex.vncvltvred.menrva.canvas.paletteFromSelectedSource
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.nio.file.Files
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Actual exclusive staging and the same production swatch-to-picture decision helper. */
class PaletteSourceStageTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test
    fun theSameCapturedSourceFeedsBothDecisionsAndIntentionalRepeatsOpenAgain() = runBlocking<Unit> {
        val cache = temporary.root
        val first = byteArrayOf(1, 2, 3, 4)
        val second = byteArrayOf(7, 8, 9)
        var opens = 0
        val open = { ByteArrayInputStream(if (opens++ == 0) first else second) }
        val stage = PaletteSource.capture(cache, open)!!
        stage.use {
            val output = paletteFromSelectedSource(
                stage,
                swatches = { captured -> assertArrayEquals(first, captured.swatchesBytes()); null },
                picture = { captured -> assertArrayEquals(first, captured.swatchesBytes()); "first" },
            )
            assertEquals("first", output)
            assertEquals(1, opens)
        }
        assertTrue(cache.list().orEmpty().isEmpty())
        PaletteSource.capture(cache, open)!!.use {
            assertArrayEquals(second, it.swatchesBytes())
            assertEquals(2, opens)
        }
        assertTrue(cache.list().orEmpty().isEmpty())
    }

    @Test
    fun nullPartialOversizedAndCanceledSourceLeaveNoStageOrForeignDamage() {
        val cache = temporary.root
        val foreign = File(cache, "unrelated").apply { writeText("keep") }
        fun clean() = assertEquals(listOf("unrelated"), cache.list().orEmpty().toList())
        assertNull(PaletteSource.capture(cache, { null }))
        clean()
        var closed = false
        val broken = object : InputStream() {
            var count = 0
            override fun read(): Int = if (count++ < 3) 42 else throw IOException("partial read")
            override fun read(bytes: ByteArray, offset: Int, len: Int): Int {
                if (count > 0) throw IOException("partial read")
                bytes[offset] = 42
                count++
                return 1
            }
            override fun close() { closed = true }
        }
        assertThrows(IOException::class.java) { PaletteSource.capture(cache, { broken }) }
        assertTrue(closed)
        clean()
        assertThrows(PaletteSourceTooLarge::class.java) {
            PaletteSource.capture(cache, { ByteArrayInputStream(ByteArray(9)) }, maxBytes = 8L)
        }
        clean()
        PaletteSource.capture(cache, { ByteArrayInputStream(ByteArray(8) { 42 }) }, maxBytes = 8L)!!.use {
            assertArrayEquals(ByteArray(8) { 42 }, it.swatchesBytes())
        }
        clean()
        var checks = 0
        assertThrows(CancellationException::class.java) {
            PaletteSource.capture(cache, { ByteArrayInputStream(ByteArray(100)) }, {
                if (++checks == 3) throw CancellationException()
            })
        }
        clean()
        assertEquals("keep", foreign.readText())
    }

    @Test
    fun replacedPrivateLeafIsRefusedAndNeverRemovedByOldOwner() {
        val cache = temporary.root
        val stage = PaletteSource.capture(cache, { ByteArrayInputStream(byteArrayOf(1, 2, 3)) })!!
        val dir = cache.listFiles()!!.single()
        val leaf = File(dir, "source")
        val retained = File(dir, "retained")
        Files.move(leaf.toPath(), retained.toPath())
        leaf.writeBytes(byteArrayOf(8, 9, 10))
        // If file keys are available, an equal length alone cannot admit a replaced stage.
        val old = Files.readAttributes(retained.toPath(), java.nio.file.attribute.BasicFileAttributes::class.java)
        val replacement = Files.readAttributes(leaf.toPath(), java.nio.file.attribute.BasicFileAttributes::class.java)
        org.junit.Assume.assumeTrue(old.fileKey() != null && replacement.fileKey() != null)
        assertNull(stage.swatchesBytes())
        stage.close()
        stage.close()
        assertArrayEquals(byteArrayOf(8, 9, 10), leaf.readBytes())
        assertArrayEquals(byteArrayOf(1, 2, 3), retained.readBytes())
        assertFalse(dir.list().orEmpty().isEmpty())
    }
}
