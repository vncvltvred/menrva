package hex.vncvltvred.menrva.ui

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class GalleryHeaderChromeTest {
    // Distinct original roles: a fallback must preserve the entire supplied appearance.
    private fun legacy(light: Boolean, plugin: Color? = null): GalleryHeaderChrome {
        fun pick(dark: Long, day: Long) = Color(if (light) day else dark)
        return GalleryHeaderChrome(
            surface = Color.Transparent,
            title = pick(0xFFF0F0F0, 0xFF3C3C3C),
            activeTitle = plugin ?: Color(0xFF0076FD),
            capsule = pick(0xFF1C1C1C, 0xF0F7F7F7),
            capsuleEdge = pick(0xFF393939, 0x0F000000),
            capsuleInk = pick(0xFFAAAAAA, 0xFF595959),
            selectedCapsuleInk = pick(0xFFF0F0F0, 0xFF3C3C3C),
            disabledInk = pick(0xFF666666, 0xFF6A6A6A),
            newFill = pick(0xFF1C1C1C, 0xF0F7F7F7),
            newInk = pick(0xFFAAAAAA, 0xFF595959),
            newEdge = pick(0xFF393939, 0x0F000000),
            doneFill = plugin ?: Color(0xFF0190FF),
            doneInk = Color.White,
        )
    }

    @Test
    fun noDynamicPaletteReturnsTheEntireOldHeaderInBothInterfaceLooks() {
        for (light in listOf(false, true)) {
            val old = legacy(light)
            assertSame(old, GalleryHeaderChrome.select(old, null, null))
        }
    }

    @Test
    fun explicitPluginAccentOwnsBothActiveControlsAndLegacySurfaces() {
        val plugin = Color(0xFF872799)
        for (light in listOf(false, true)) {
            val old = legacy(light, plugin)
            assertSame(old, GalleryHeaderChrome.select(old, lightColorScheme(), plugin))
            assertSame(old, GalleryHeaderChrome.select(old, darkColorScheme(), plugin))
        }
    }

    @Test
    fun dynamicHeadersUsePairedMaterialRolesAndDistinguishPrimaryActions() {
        for ((light, scheme) in listOf(true to lightColorScheme(), false to darkColorScheme())) {
            val chrome = GalleryHeaderChrome.select(legacy(light), scheme, null)
            assertEquals(scheme.surface, chrome.surface)
            assertEquals(scheme.onSurface, chrome.title)
            assertEquals(scheme.primary, chrome.activeTitle)
            assertEquals(scheme.surfaceContainerHigh, chrome.capsule)
            assertEquals(scheme.outlineVariant, chrome.capsuleEdge)
            assertEquals(scheme.onSurface, chrome.capsuleInk)
            assertEquals(scheme.onSurface, chrome.selectedCapsuleInk)
            assertEquals(scheme.onSurface.copy(alpha = 0.38f), chrome.disabledInk)
            assertEquals(scheme.primaryContainer, chrome.newFill)
            assertEquals(scheme.onPrimaryContainer, chrome.newInk)
            assertEquals(Color.Transparent, chrome.newEdge)
            assertEquals(scheme.primary, chrome.doneFill)
            assertEquals(scheme.onPrimary, chrome.doneInk)
        }
    }

    @Test
    fun enabledHeaderTextAndPrimaryIconsRemainLegibleInBothDefaultSchemes() {
        fun contrast(a: Color, b: Color): Float {
            val values = listOf(a.luminance(), b.luminance()).sorted()
            return (values[1] + 0.05f) / (values[0] + 0.05f)
        }
        for ((light, scheme) in listOf(true to lightColorScheme(), false to darkColorScheme())) {
            val chrome = GalleryHeaderChrome.select(legacy(light), scheme, null)
            assertTrue(contrast(chrome.title, chrome.surface) >= 4.5f)
            assertTrue(contrast(chrome.activeTitle, chrome.surface) >= 4.5f)
            assertTrue(contrast(chrome.capsuleInk, chrome.capsule) >= 4.5f)
            assertTrue(contrast(chrome.selectedCapsuleInk, chrome.capsule) >= 4.5f)
            assertTrue(contrast(chrome.newInk, chrome.newFill) >= 3f)
            assertTrue(contrast(chrome.doneInk, chrome.doneFill) >= 3f)
        }
    }
}
