package hex.vncvltvred.menrva.gallery

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Color
import hex.vncvltvred.menrva.canvas.paletteFromSelectedSource
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Actual Android BitmapFactory and production pixel extraction on the one captured source. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PaletteSourceBitmapTest {
    @get:Rule val temporary = TemporaryFolder()

    private fun png(width: Int, height: Int, colors: IntArray): ByteArray {
        val bitmap = Bitmap.createBitmap(colors, width, height, Bitmap.Config.ARGB_8888)
        return try {
            ByteArrayOutputStream().also { assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }.toByteArray()
        } finally {
            bitmap.recycle()
        }
    }

    @Test
    fun refusedSwatchesAndPictureBoundsPixelsUseFirstProviderImageOnly() = runBlocking<Unit> {
        val pixels = intArrayOf(Color.RED, Color.GREEN, Color.BLUE, Color.YELLOW, Color.CYAN, Color.MAGENTA)
        val first = png(3, 2, pixels)
        val changed = png(1, 4, IntArray(4) { Color.WHITE })
        var opens = 0
        val source = PaletteSource.capture(temporary.root, {
            ByteArrayInputStream(if (opens++ == 0) first else changed)
        })!!
        source.use {
            val result = paletteFromSelectedSource(
                source,
                swatches = { captured -> assertArrayEquals(first, captured.swatchesBytes()); null },
                picture = { it.picture() },
            )!!
            try {
                assertEquals(3, result.width)
                assertEquals(2, result.height)
                val argb = paletteArgb(result)
                val actual = java.nio.ByteBuffer.wrap(argb).asIntBuffer()
                val colors = IntArray(pixels.size).also { actual.get(it) }
                assertArrayEquals(pixels, colors)
                assertEquals(1, opens)
            } finally {
                result.recycle()
            }
        }
        assertTrue(temporary.root.list().orEmpty().isEmpty())
    }
}
