package hex.vncvltvred.menrva.ui

import android.content.res.Resources
import android.os.Build
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

/**
 * Only the Full Gallery's navigation and selection headers. The neutral field and the artwork
 * itself (including a transparent thumbnail's backing) are deliberately outside this palette.
 */
internal data class GalleryHeaderChrome(
    val surface: Color,
    val title: Color,
    val activeTitle: Color,
    val capsule: Color,
    val capsuleEdge: Color,
    val capsuleInk: Color,
    val selectedCapsuleInk: Color,
    val disabledInk: Color,
    val newFill: Color,
    val newInk: Color,
    val newEdge: Color,
    val doneFill: Color,
    val doneInk: Color,
) {
    companion object {
        fun select(
            legacy: GalleryHeaderChrome,
            dynamic: ColorScheme?,
            pluginAccent: Color?,
        ): GalleryHeaderChrome {
            // Plugins own the original interface accent and may choose a colour that does not
            // contrast with wallpaper-derived surfaces.
            if (dynamic == null || pluginAccent != null) return legacy
            return GalleryHeaderChrome(
                surface = dynamic.surface,
                title = dynamic.onSurface,
                activeTitle = dynamic.primary,
                capsule = dynamic.surfaceContainerHigh,
                capsuleEdge = dynamic.outlineVariant,
                capsuleInk = dynamic.onSurface,
                selectedCapsuleInk = dynamic.onSurface,
                disabledInk = dynamic.onSurface.copy(alpha = 0.38f),
                newFill = dynamic.primaryContainer,
                newInk = dynamic.onPrimaryContainer,
                newEdge = Color.Transparent,
                doneFill = dynamic.primary,
                doneInk = dynamic.onPrimary,
            )
        }
    }
}

/** Wallpaper colors are shared by the Full Gallery chrome only. */
@Composable
private fun galleryChromeScheme(pluginAccent: Color?): ColorScheme? {
    val context = LocalContext.current
    // Gallery follows the user's existing interface preference, not a new system-only preference.
    val light = Pc.light
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && pluginAccent == null) {
        try {
            if (light) dynamicLightColorScheme(context) else dynamicDarkColorScheme(context)
        } catch (_: Resources.NotFoundException) {
            null
        }
    } else null
}

@Composable
internal fun galleryHeaderChrome(): GalleryHeaderChrome {
    val pluginAccent = Pc.accentGiven
    val dynamic = galleryChromeScheme(pluginAccent)
    val legacy = GalleryHeaderChrome(
        surface = Color.Transparent,
        title = Pc.GalleryTitle,
        activeTitle = Pc.Accent,
        capsule = Pc.Capsule,
        capsuleEdge = Pc.CapsuleEdge,
        capsuleInk = Pc.GalleryText,
        selectedCapsuleInk = Pc.GalleryTitle,
        disabledInk = Pc.GallerySize,
        newFill = Pc.Capsule,
        newInk = Pc.GalleryText,
        newEdge = Pc.CapsuleEdge,
        doneFill = Pc.tinted(Color(0xFF0190FF)),
        doneInk = Color.White,
    )
    return GalleryHeaderChrome.select(legacy, dynamic, pluginAccent)
}

/** The Full Gallery overflow's card, arrow, and rows; not the canvas's own popovers. */
internal data class GalleryMoreChrome(
    val surface: Color,
    val rowGroup: Color,
    val titleInk: Color,
    val rowInk: Color,
    val disabledInk: Color,
    val separator: Color,
) {
    companion object {
        fun select(
            legacy: GalleryMoreChrome,
            dynamic: ColorScheme?,
            pluginAccent: Color?,
        ): GalleryMoreChrome {
            if (dynamic == null || pluginAccent != null) return legacy
            return GalleryMoreChrome(
                surface = dynamic.surfaceContainerHigh,
                rowGroup = dynamic.surfaceContainerHighest,
                titleInk = dynamic.onSurface,
                rowInk = dynamic.onSurface,
                disabledInk = dynamic.onSurface.copy(alpha = 0.38f),
                separator = dynamic.outlineVariant,
            )
        }
    }
}

@Composable
internal fun galleryMoreChrome(): GalleryMoreChrome {
    val pluginAccent = Pc.accentGiven
    val dynamic = galleryChromeScheme(pluginAccent)
    val legacy = GalleryMoreChrome(
        surface = Pc.GalleryPopover,
        rowGroup = Pc.ActionsGroup,
        titleInk = Pc.PanelTitle,
        rowInk = Pc.PanelTitle,
        disabledInk = Pc.ActionsDisabled,
        separator = Pc.ActionsSeparator,
    )
    return GalleryMoreChrome.select(legacy, dynamic, pluginAccent)
}
