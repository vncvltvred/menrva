package io.github.artcraftandroid.procraft.ui

import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.core.GradientInfo
import io.github.artcraftandroid.procraft.core.gradientPreviewRow
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Actual stored Rust codes (not the toolkit's RGB interpolation setting). */
internal fun gradientInterpolationLabel(mode: UInt): String = when (mode) {
    0u -> tr("Encoded RGB")
    1u -> tr("Linear light")
    2u -> tr("OKLab (sRGB)")
    3u -> tr("OKLab (Display P3)")
    else -> tr("Unknown interpolation")
}

/** The exact encoded samples returned by the shared Rust gradient owner.
 * Nonlegacy preview refuses malformed/overbudget input rather than showing
 * the old stop interpolation as though it matched. Legacy uses its original
 * platform strip. Call with remember(actual GradientInfo), not per pixel. */
internal fun nativeGradientSamples(g: GradientInfo): List<UInt>? =
    if (g.interpolation == 0u) null else gradientPreviewRow(g)?.takeIf { it.size == 257 }

/** Keep the actual encoded P3 sample in P3 for the platform's display
 * conversion. These are not calibrated screen colors or pigment quantities. */
internal fun gradientEncodedColor(rgb: UInt, mode: UInt): Color {
    if (mode != 3u) return Color(0xFF000000L or (rgb and 0xFFFFFFu).toLong())
    return Color(
        red = ((rgb shr 16) and 255u).toFloat() / 255f,
        green = ((rgb shr 8) and 255u).toFloat() / 255f,
        blue = (rgb and 255u).toFloat() / 255f,
        alpha = 1f,
        colorSpace = ColorSpaces.DisplayP3,
    )
}

/** Exact original sample positions; native gradients interpolate only the
 * display strip between these dense samples. Stops/paint are never changed. */
internal fun sampledGradientStops(row: List<UInt>?, mode: UInt, from: Float, to: Float): List<Pair<Float, Color>> =
    if (row == null || row.size != 257) emptyList()
    else row.mapIndexed { i, rgb -> (from + i.toFloat() / 256f * (to - from)) to gradientEncodedColor(rgb, mode) }

@Composable
internal fun GradientInterpolationSelector(
    mode: UInt,
    onPick: (UInt) -> Unit,
    modifier: Modifier = Modifier,
    ink: Color = Color.Unspecified,
    previewAvailable: Boolean = true,
) {
    var choosing by remember { mutableStateOf(false) }
    Box(modifier) {
        Text(
            if (!previewAvailable && mode != 0u) tr("Preview unavailable") else gradientInterpolationLabel(mode),
            color = ink, fontSize = 12.sp, maxLines = 1,
            modifier = Modifier.clickable { choosing = true }.padding(horizontal = 4.dp, vertical = 4.dp),
        )
        DropdownMenu(expanded = choosing, onDismissRequest = { choosing = false }) {
            for (code in listOf(0u, 1u, 2u, 3u)) {
                DropdownMenuItem(
                    text = { Text((if (code == mode) "✓ " else "") + gradientInterpolationLabel(code)) },
                    onClick = { choosing = false; onPick(code) },
                )
            }
        }
    }
}
