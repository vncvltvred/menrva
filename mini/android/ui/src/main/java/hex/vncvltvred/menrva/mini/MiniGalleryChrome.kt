package hex.vncvltvred.menrva.mini

import android.content.res.Resources
import android.os.Build
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** Only the gallery's navigation controls; Mini's neutral artwork surround and its
 * measured canvas/sheet palette stay under the original MiniTheme.
 */
internal fun miniGalleryScheme(
    sdk: Int,
    pluginMayOwnAccent: Boolean,
    dynamic: () -> ColorScheme?,
): ColorScheme? = if (sdk >= 31 && !pluginMayOwnAccent) dynamic() else null

@Composable
internal fun miniGalleryScheme(light: Boolean, pluginMayOwnAccent: Boolean): ColorScheme? {
    val context = LocalContext.current
    // Read configuration so a new resource configuration resolves fresh system tones.
    val configuration = LocalConfiguration.current
    return remember(context, configuration, light, pluginMayOwnAccent) {
        miniGalleryScheme(Build.VERSION.SDK_INT, pluginMayOwnAccent) {
            // Keep the platform API guard visible to Android lint as well.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                try {
                    if (light) dynamicLightColorScheme(context) else dynamicDarkColorScheme(context)
                } catch (_: Resources.NotFoundException) {
                    null
                }
            } else null
        }
    }
}

internal data class MiniGalleryChrome(
    val toolbar: Color,
    val toolbarInk: Color,
    val action: Color,
    val actionInk: Color,
) {
    companion object {
        fun from(scheme: ColorScheme, selecting: Boolean) = if (selecting) {
            MiniGalleryChrome(scheme.secondaryContainer, scheme.onSecondaryContainer, scheme.primary, scheme.onPrimary)
        } else {
            MiniGalleryChrome(scheme.surfaceContainerHigh, scheme.onSurface, scheme.primaryContainer, scheme.onPrimaryContainer)
        }
    }
}

/** On a narrow phone spend the free width on the gap/margin, not on shrinking
 * the six 48dp navigation targets. Keep the measured spacing whenever it fits.
 */
internal data class MiniGalleryChromeSpacing(val trailing: Dp, val gap: Dp)

internal fun miniGalleryChromeSpacing(width: Dp, safeRight: Dp, toolCount: Int): MiniGalleryChromeSpacing? {
    val free = width - safeRight - (48 * (toolCount + 1) + 4).dp
    // The measured legacy strip is still available for an exceptionally
    // narrow split window. Do not promise native targets that cannot fit.
    if (free < 0.dp) return null
    val trailing = minOf(26.dp, free * (26f / 45f))
    return MiniGalleryChromeSpacing(safeRight + trailing, minOf(19.dp, free - trailing))
}

@Composable
internal fun MaterialMiniGalleryToolbar(
    scheme: ColorScheme,
    chrome: MiniGalleryChrome,
    content: @Composable RowScope.() -> Unit,
) {
    MaterialTheme(colorScheme = scheme, typography = MiniTypography) {
        Surface(
            modifier = Modifier.height(48.dp),
            shape = RoundedCornerShape(24.dp),
            color = chrome.toolbar,
            contentColor = chrome.toolbarInk,
            shadowElevation = 3.dp,
        ) {
            Row(Modifier.padding(horizontal = 2.dp), verticalAlignment = Alignment.CenterVertically, content = content)
        }
    }
}

@Composable
internal fun MaterialMiniGalleryTool(
    icon: ImageVector,
    label: String,
    chrome: MiniGalleryChrome,
    greyed: Boolean,
    modifier: Modifier,
    act: () -> Unit,
) {
    IconButton(
        onClick = act,
        modifier = modifier,
        enabled = !greyed,
        colors = IconButtonDefaults.iconButtonColors(
            contentColor = chrome.toolbarInk,
            disabledContentColor = chrome.toolbarInk.copy(alpha = 0.38f),
        ),
    ) { Icon(icon, label, Modifier.size(24.dp)) }
}

@Composable
internal fun MaterialMiniGalleryAction(
    scheme: ColorScheme,
    chrome: MiniGalleryChrome,
    icon: ImageVector,
    label: String,
    act: () -> Unit,
) {
    MaterialTheme(colorScheme = scheme, typography = MiniTypography) {
        FilledIconButton(
            onClick = act,
            modifier = Modifier.size(48.dp),
            shape = RoundedCornerShape(16.dp),
            colors = IconButtonDefaults.filledIconButtonColors(containerColor = chrome.action, contentColor = chrome.actionInk),
        ) { Icon(icon, label, Modifier.size(24.dp)) }
    }
}
