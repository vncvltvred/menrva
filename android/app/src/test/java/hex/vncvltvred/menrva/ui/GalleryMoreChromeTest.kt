package hex.vncvltvred.menrva.ui

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class GalleryMoreChromeTest {
    private fun legacy(light: Boolean): GalleryMoreChrome {
        fun pick(dark: Long, day: Long) = Color(if (light) day else dark)
        return GalleryMoreChrome(
            surface = pick(0xFF212121, 0xFFE6E6E6),
            rowGroup = pick(0x420C0C0C, 0xFFE8E8E8),
            titleInk = pick(0xFFC7C7C7, 0xFF393939),
            rowInk = pick(0xFFC7C7C7, 0xFF393939),
            disabledInk = pick(0xFF5E5E5E, 0xFFABABAB),
            separator = pick(0x06FFFFFF, 0xFFE2E2E2),
        )
    }

    @Test
    fun missingDynamicColorsRetainAllOldMoreRolesInBothLooks() {
        for (light in listOf(false, true)) {
            val old = legacy(light)
            assertSame(old, GalleryMoreChrome.select(old, null, null))
        }
    }

    @Test
    fun aPluginAccentRetainsTheSameOldMoreSurfaceAndRowColors() {
        for (light in listOf(false, true)) {
            val old = legacy(light)
            val plugin = Color(0xFF8129AB)
            assertSame(old, GalleryMoreChrome.select(old, lightColorScheme(), plugin))
            assertSame(old, GalleryMoreChrome.select(old, darkColorScheme(), plugin))
        }
    }

    @Test
    fun dynamicCardAndRowColorsMatchMaterialContainerAndInkRoles() {
        for ((light, scheme) in listOf(true to lightColorScheme(), false to darkColorScheme())) {
            val chrome = GalleryMoreChrome.select(legacy(light), scheme, null)
            assertEquals(scheme.surfaceContainerHigh, chrome.surface)
            assertEquals(scheme.surfaceContainerHighest, chrome.rowGroup)
            assertEquals(scheme.onSurface, chrome.titleInk)
            assertEquals(scheme.onSurface, chrome.rowInk)
            assertEquals(scheme.onSurface.copy(alpha = 0.38f), chrome.disabledInk)
            assertEquals(scheme.outlineVariant, chrome.separator)
        }
    }

    @Test
    fun titleAndEnabledRowsHaveLegibleInkOnBothDefaultMaterialSurfaces() {
        fun contrast(a: Color, b: Color): Float {
            val values = listOf(a.luminance(), b.luminance()).sorted()
            return (values[1] + 0.05f) / (values[0] + 0.05f)
        }
        for ((light, scheme) in listOf(true to lightColorScheme(), false to darkColorScheme())) {
            val chrome = GalleryMoreChrome.select(legacy(light), scheme, null)
            assertTrue(contrast(chrome.titleInk, chrome.surface) >= 4.5f)
            assertTrue(contrast(chrome.rowInk, chrome.rowGroup) >= 4.5f)
            assertTrue(chrome.disabledInk.alpha < chrome.rowInk.alpha)
        }
    }
}
