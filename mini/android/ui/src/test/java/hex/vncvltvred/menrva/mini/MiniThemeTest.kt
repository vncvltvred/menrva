package hex.vncvltvred.menrva.mini

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MiniThemeTest {
    private val tabletTheme = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/ui/Theme.kt")

    /** The tablet theme's dark value for its colour [name] (the first of `pick(dark, light)`). */
    private fun tabletDark(source: String, name: String): Long {
        val m = Regex("""val $name: Color get\(\) = pick\(0x([0-9A-Fa-f]{8}), 0x[0-9A-Fa-f]{8}\)""").find(source)
            ?: error("the tablet theme has no $name")
        return m.groupValues[1].toLong(16)
    }

    private fun hex(c: Color) = "%08X".format(c.toArgb())

    @Test
    fun theInterfaceIsDarkUnlessTheLightInterfaceIsOn() {
        assertEquals(MiniDark, miniColors(false))
        assertEquals(MiniLight, miniColors(true))
        assertFalse(MiniDark.light)
        assertTrue(MiniLight.light)
    }

    @Test
    fun everyDarkColourIsTheTabletsOwnDarkColour() {
        val source = tabletTheme.readText()
        val dark = MiniDark.named()
        val unnamed = dark.keys - DarkFromTablet.keys - DarkFromPhone.keys - setOf("accent", "onAccent")
        assertTrue("dark colours not taken from the tablet: $unnamed", unnamed.isEmpty())
        for ((mini, tablet) in DarkFromTablet) {
            assertEquals("$mini (the tablet's $tablet)", "%08X".format(tabletDark(source, tablet)), hex(dark.getValue(mini)))
        }
        // the gallery's words (one or two levels off the tablet's) and the see-through side bar as the phone's dark interface draws them
        for ((mini, argb) in DarkFromPhone) assertEquals(mini, "%08X".format(argb), hex(dark.getValue(mini)))
        assertTrue((DarkFromPhone.keys intersect DarkFromTablet.keys).isEmpty())
        // the tablet's accent (its blue, which a plugin may tint)
        assertTrue(source.contains("val Accent: Color get() = tinted(Color(0xFF0076FD))"))
        assertEquals("FF0076FD", hex(MiniDark.accent))
    }

    @Test
    fun theLightColoursAreTheMeasuredOnes() {
        val measured = mapOf(
            "gallery" to "FFEFEFEF", "galleryTitle" to "FF000000", "galleryName" to "FF353535", "gallerySize" to "FF656665",
            "capsule" to "FFF8F8F8", "capsuleEdge" to "FFDADADA", "glyph" to "FF323232", "glyphDim" to "FF686968", "capsuleWell" to "FFFAFAFA",
            "accent" to "FF0A8BFD", "sliderTrack" to "FFFAFAFA", "sliderThumb" to "FFFEFEFE", "message" to "FFEBEBEB",
            "messageText" to "FF222222", "sheet" to "FFFBFBFB", "layersSheet" to "FFF8F8F8", "coloursSheet" to "FFF6F6F6",
            "row" to "FFEEEEEE", "layerRow" to "FFE9E9E9", "rowText" to "FF565756", "tabSelected" to "FFD0D0D0",
            "field" to "FFF3F3F3", "thumb" to "FFDBDBDB", "title" to "FF000000", "popup" to "FFF5F9FB",
        )
        val light = MiniLight.named()
        for ((name, value) in measured) assertEquals(name, value, hex(light.getValue(name)))
    }

    /** WCAG contrast of [a] over [b]. */
    private fun contrast(a: Color, b: Color): Float {
        val (hi, lo) = listOf(a.luminance(), b.luminance()).sortedDescending()
        return (hi + 0.05f) / (lo + 0.05f)
    }

    @Test
    fun bothThemesKeepTheirWordsAndGlyphsReadable() {
        for (t in listOf(MiniDark, MiniLight)) {
            val which = if (t.light) "light" else "dark"
            assertTrue("$which title on a sheet", contrast(t.title, t.sheet) >= 4.5f)
            assertTrue("$which gallery title", contrast(t.galleryTitle, t.gallery) >= 4.5f)
            assertTrue("$which names in the gallery", contrast(t.galleryName, t.gallery) >= 4.5f)
            assertTrue("$which rows' words", contrast(t.rowText, t.row) >= 3f)
            assertTrue("$which tools' glyphs", contrast(t.glyph, t.capsule) >= 4.5f)
            assertTrue("$which white on the accent", contrast(t.onAccent, t.accent) >= 3f)
            assertTrue("$which message", contrast(t.messageText, t.message) >= 3f)
        }
        // the two really differ where they show most
        for (name in listOf("gallery", "sheet", "capsule", "glyph", "title")) {
            assertNotEquals(name, MiniDark.named()[name], MiniLight.named()[name])
        }
        assertTrue(MiniDark.gallery.luminance() < 0.1f && MiniLight.gallery.luminance() > 0.8f)
    }
}
