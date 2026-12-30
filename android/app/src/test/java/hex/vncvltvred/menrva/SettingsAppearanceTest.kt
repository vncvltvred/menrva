package hex.vncvltvred.menrva

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsAppearanceTest {
    @Test
    fun noDynamicSchemePreservesEveryOriginalRole() {
        val appearance = SettingsAppearance.select(null, null)
        assertNull(appearance.scheme)
        assertEquals(Color(0xFF000000), appearance.background)
        assertEquals(Color(0xFF1C1C1E), appearance.group)
        assertEquals(Color(0xFFFFFFFF), appearance.ink)
        assertEquals(Color(0xFF8E8E93), appearance.dim)
        assertEquals(Color(0xFF38383A), appearance.line)
        assertEquals(Color(0xFF38383A), appearance.controlTrack)
        assertEquals(Color(0xFF0A84FF), appearance.accent)
    }

    @Test
    fun explicitPluginAccentKeepsOriginalAppearanceEvenWithDynamicScheme() {
        val accent = Color(0x80772299)
        val appearance = SettingsAppearance.select(lightColorScheme(), accent)
        val fallback = SettingsAppearance.select(null, null)
        assertEquals(fallback.copy(accent = accent.copy(alpha = 1f)), appearance)
    }

    @Test
    fun bothDynamicSchemesKeepTheirSemanticForegroundAndSurfaceRoles() {
        for (scheme in listOf(lightColorScheme(), darkColorScheme())) {
            val appearance = SettingsAppearance.select(scheme, null)
            assertSame(scheme, appearance.scheme)
            assertEquals(scheme.surface, appearance.background)
            assertEquals(scheme.surfaceContainer, appearance.group)
            assertEquals(scheme.onSurface, appearance.ink)
            assertEquals(scheme.onSurfaceVariant, appearance.dim)
            assertEquals(scheme.outlineVariant, appearance.line)
            assertEquals(scheme.outline, appearance.controlTrack)
            assertEquals(scheme.primary, appearance.accent)
        }
    }

    @Test
    fun defaultMaterialThemesKeepTextAndControlTrackLegible() {
        fun contrast(a: Color, b: Color): Float {
            val l = listOf(a.luminance(), b.luminance()).sorted()
            return (l[1] + 0.05f) / (l[0] + 0.05f)
        }
        for (scheme in listOf(lightColorScheme(), darkColorScheme())) {
            val a = SettingsAppearance.select(scheme, null)
            for (surface in listOf(a.background, a.group)) {
                assertTrue(contrast(a.ink, surface) >= 4.5f)
                assertTrue(contrast(a.dim, surface) >= 4.5f)
                assertTrue(contrast(a.accent, surface) >= 4.5f)
            }
            assertTrue(contrast(a.controlTrack, a.group) >= 3f)
        }
    }
}
