package hex.vncvltvred.menrva.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import hex.vncvltvred.menrva.core.GalleryAction
import hex.vncvltvred.menrva.tr

/** The actual title row's overflow belongs to one layout and Gallery visit. */
internal data class GalleryMoreRoute(
    val navigation: Any, val stackName: String?, val selecting: Boolean, val actions: List<GalleryAction>,
    val width: Dp, val height: Dp, val anchorX: Dp, val headerDrop: Dp, val windowSize: IntSize,
)

/** One open request; a pointer or semantics callback from a previous request cannot act again. */
internal class GalleryMoreMenuOwner {
    var request by mutableStateOf<Any?>(null)
        private set
    private var retired = false

    fun toggle(current: Boolean) {
        if (!retired && current) request = if (request == null) Any() else null
    }

    fun dismiss(wanted: Any?) {
        if (wanted != null && request === wanted) request = null
    }

    fun take(wanted: Any?, current: Boolean): Boolean {
        if (retired || wanted == null || request !== wanted) return false
        request = null
        return current
    }

    fun retire() {
        retired = true
        request = null
    }
}

@Composable
internal fun rememberGalleryMoreMenuOwner(route: GalleryMoreRoute, available: Boolean): GalleryMoreMenuOwner {
    val owner = remember(route, available) { GalleryMoreMenuOwner() }
    DisposableEffect(owner) { onDispose { owner.retire() } }
    return owner
}

/** A row of More's list: its name, whether it can act now (else greyed), and what it does. */
internal class MoreRow(val label: String, val enabled: Boolean, val onClick: () -> Unit)

/**
 * The real scrim and card share the same admitted request. A changed route removes both, rather
 * than fading an empty or displaced card over the next route. A normal close retains its look
 * while yielding touches and actions immediately.
 */
@Composable
internal fun GalleryMoreMenu(
    owner: GalleryMoreMenuOwner,
    available: Boolean,
    current: () -> Boolean,
    modifier: Modifier,
    arrowX: Dp,
    rows: @Composable () -> List<MoreRow>,
) {
    key(owner) {
        val request = owner.request.takeIf { available }
        val open = request != null
        BackHandler(open) { owner.dismiss(request) }
        if (open) {
            Box(Modifier.fillMaxSize().pointerInput(request) { detectTapGestures { owner.dismiss(request) } })
        }
        MenuPresence(open, TransformOrigin(arrowX / 250.dp, 0f)) { look ->
            MoreOptions(modifier.then(look), arrowX, rows(), interactive = open) { row ->
                if (row.enabled && owner.take(request, current())) row.onClick()
            }
        }
    }
}

/**
 * More's list, of what the title row has no room for: selecting, Preview, Stack (two or more;
 * none in a stack) and Duplicate, and in a narrow window Share and Delete too; else Import and
 * Photo, and in a narrow window Select too.
 */
@Composable
private fun MoreOptions(
    modifier: Modifier,
    arrowX: Dp,
    rows: List<MoreRow>,
    interactive: Boolean,
    onPick: (MoreRow) -> Unit,
) {
    val chrome = galleryMoreChrome()
    val semantics = if (interactive) Modifier else Modifier.clearAndSetSemantics {}
    Popover(250.dp, arrowX, modifier.then(semantics), fill = chrome.surface, takingPresses = interactive) {
        Text(tr("More Options"), color = chrome.titleInk, fontSize = 24.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 24.dp, top = 14.dp, bottom = 12.dp))
        Column(Modifier.padding(start = 10.dp, end = 10.dp, bottom = 12.dp).clip(RoundedCornerShape(18.dp)).background(chrome.rowGroup)) {
            for ((i, row) in rows.withIndex()) {
                if (i > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(chrome.separator))
                val touch = if (interactive) Modifier.clickable(enabled = row.enabled) { onPick(row) } else Modifier
                Box(Modifier.fillMaxWidth().height(44.dp).then(touch).padding(start = 16.dp), contentAlignment = Alignment.CenterStart) {
                    Text(row.label, color = if (row.enabled) chrome.rowInk else chrome.disabledInk, fontSize = 17.sp)
                }
            }
        }
    }
}
