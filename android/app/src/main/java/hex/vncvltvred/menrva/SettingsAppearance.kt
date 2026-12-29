package hex.vncvltvred.menrva

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/** Colours for Advanced Settings only, not artwork, the canvas interface, or a plugin's palette. */
internal data class SettingsAppearance(
    val background: Color,
    val group: Color,
    val ink: Color,
    val dim: Color,
    val line: Color,
    val controlTrack: Color,
    val accent: Color,
    val scheme: ColorScheme? = null,
) {
    companion object {
        fun select(dynamic: ColorScheme?, pluginAccent: Color?): SettingsAppearance {
            // Preserve the old dark appearance and the plugin's explicit accent together.
            // An arbitrary plugin accent need not be legible on wallpaper-derived surfaces.
            if (dynamic == null || pluginAccent != null) {
                return SettingsAppearance(
                    background = Color(0xFF000000),
                    group = Color(0xFF1C1C1E),
                    ink = Color(0xFFFFFFFF),
                    dim = Color(0xFF8E8E93),
                    line = Color(0xFF38383A),
                    controlTrack = Color(0xFF38383A),
                    accent = pluginAccent?.copy(alpha = 1f) ?: Color(0xFF0A84FF),
                )
            }
            return SettingsAppearance(
                background = dynamic.surface,
                group = dynamic.surfaceContainer,
                ink = dynamic.onSurface,
                dim = dynamic.onSurfaceVariant,
                line = dynamic.outlineVariant,
                controlTrack = dynamic.outline,
                accent = dynamic.primary,
                scheme = dynamic,
            )
        }
    }
}

internal val LocalSettingsAppearance = staticCompositionLocalOf { SettingsAppearance.select(null, null) }
