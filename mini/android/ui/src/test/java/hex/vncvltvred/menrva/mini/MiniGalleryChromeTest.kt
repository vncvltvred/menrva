package hex.vncvltvred.menrva.mini

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class MiniGalleryChromeTest {
    @Test
    fun olderHostsAndPossiblePluginAccentsNeverReadWallpaperColors() {
        for (sdk in 26..30) {
            assertNull(miniGalleryScheme(sdk, false) { error("Unsupported resource access") })
        }
        for (sdk in 26..37) {
            assertNull(miniGalleryScheme(sdk, true) { error("Plugin-owned appearance") })
        }
    }

    @Test
    fun supportedHostUsesExactSuppliedSchemeOrRetainsLegacyWhenUnavailable() {
        val scheme = lightColorScheme()
        for (sdk in 31..37) {
            var reads = 0
            assertSame(scheme, miniGalleryScheme(sdk, false) { reads++; scheme })
            assertEquals(1, reads)
            assertNull(miniGalleryScheme(sdk, false) { null })
        }
    }

    @Test
    fun browseAndSelectionUsePairedSemanticRolesWithoutChangingTheInputScheme() {
        val scheme = lightColorScheme(
            surfaceContainerHigh = Color(0xFFEEE0CF),
            onSurface = Color(0xFF202020),
            primaryContainer = Color(0xFF9FDFAC),
            onPrimaryContainer = Color(0xFF123411),
            secondaryContainer = Color(0xFFCAEBFF),
            onSecondaryContainer = Color(0xFF073748),
            primary = Color(0xFF472A00),
            onPrimary = Color.White,
        )
        assertEquals(
            MiniGalleryChrome(scheme.surfaceContainerHigh, scheme.onSurface, scheme.primaryContainer, scheme.onPrimaryContainer),
            MiniGalleryChrome.from(scheme, false),
        )
        assertEquals(
            MiniGalleryChrome(scheme.secondaryContainer, scheme.onSecondaryContainer, scheme.primary, scheme.onPrimary),
            MiniGalleryChrome.from(scheme, true),
        )
        assertEquals(Color(0xFFEEE0CF), scheme.surfaceContainerHigh)
        assertEquals(Color(0xFF472A00), scheme.primary)
    }

    @Test
    fun compactChromeKeepsTheWholeTargetStripAndRespectsTheRightInset() {
        assertEquals(MiniGalleryChromeSpacing(26.dp, 19.dp), miniGalleryChromeSpacing(390.dp, 0.dp, 5))
        assertEquals(MiniGalleryChromeSpacing(36.dp, 19.dp), miniGalleryChromeSpacing(390.dp, 10.dp, 5))
        for (width in 320..430) {
            for (safeRight in 0..16) {
                for (tools in 3..5) {
                    val spacing = checkNotNull(miniGalleryChromeSpacing(width.dp, safeRight.dp, tools))
                    assertTrue(spacing.trailing >= safeRight.dp)
                    assertTrue(spacing.gap >= 0.dp)
                    val used = spacing.trailing + spacing.gap + (48 * (tools + 1) + 4).dp
                    assertTrue(used.value <= width + 0.001f)
                }
            }
        }
    }

    @Test
    fun tooNarrowOrInsetConstrainedHostsRefuseNativeSpacingInsteadOfShrinkingTargets() {
        assertNull(miniGalleryChromeSpacing(291.dp, 0.dp, 5))
        assertNull(miniGalleryChromeSpacing(320.dp, 29.dp, 5))
        assertNull(miniGalleryChromeSpacing(200.dp, 5.dp, 3))
        assertEquals(MiniGalleryChromeSpacing(0.dp, 0.dp), miniGalleryChromeSpacing(292.dp, 0.dp, 5))
        assertEquals(MiniGalleryChromeSpacing(28.dp, 0.dp), miniGalleryChromeSpacing(320.dp, 28.dp, 5))
        // Even browse can fail if the real viewport is too constrained.
        assertNull(miniGalleryChromeSpacing(196.dp, 1.dp, 3))
    }

    @Test
    fun normalAndSelectionIconRolesContrastInDefaultLightAndDarkSchemes() {
        fun contrast(a: Color, b: Color): Float {
            val one = a.luminance()
            val two = b.luminance()
            return (maxOf(one, two) + 0.05f) / (minOf(one, two) + 0.05f)
        }
        for (scheme in listOf(lightColorScheme(), darkColorScheme())) {
            for (selecting in listOf(false, true)) {
                val chrome = MiniGalleryChrome.from(scheme, selecting)
                assertTrue(contrast(chrome.toolbar, chrome.toolbarInk) >= 4.5f)
                assertTrue(contrast(chrome.action, chrome.actionInk) >= 4.5f)
            }
        }
    }
}
