package hex.vncvltvred.menrva.mini

import android.os.SystemClock
import android.view.MotionEvent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.Blocked
import hex.vncvltvred.menrva.core.CanvasSession
import hex.vncvltvred.menrva.core.CanvasSessionInterface
import hex.vncvltvred.menrva.core.ColourDrag
import hex.vncvltvred.menrva.tr
import kotlin.math.roundToInt

/** Physical canvas pixels. Layout offsets mirror in RTL; motion coordinates never do. */
internal class DropArea(val safe: Edges, val covers: List<Edges>, val width: Float, val rtl: Boolean) {
    fun accepts(x: Float, y: Float): Boolean {
        if (!(x >= safe.left && x < safe.right && y >= safe.top && y < safe.bottom)) return false
        return covers.none {
            val left = if (rtl) width - it.right else it.left
            val right = if (rtl) width - it.left else it.right
            x >= left && x < right && y >= it.top && y < it.bottom
        }
    }
}

/** One composition and its actual AndroidView own the gesture. No artwork edit until a genuine up. */
internal class MiniColourDrop {
    var canvas: LayoutCoordinates? = null
    var button: LayoutCoordinates? = null
    var area: DropArea? = null
    var held = false
    var dot by mutableStateOf<Offset?>(null)
    var rgb = 0
    var threshold by mutableStateOf<Float?>(null)

    fun cancel() {
        held = false
        dot = null
        threshold = null
    }

    // Keep consuming after the first finger lifts. A remaining finger cannot become a stroke.
    private var draining = false
    fun suppress(pouring: Boolean, count: Int, pressed: Boolean): Boolean {
        if (pouring || held && count > 1) {
            cancel()
            draining = true
        }
        return draining.also { if (!pressed) draining = false }
    }

    fun point(local: Offset): Offset? {
        val view = canvas?.takeIf { it.isAttached } ?: return null
        val from = button?.takeIf { it.isAttached } ?: return null
        return view.localPositionOf(from, local).takeIf { it.x.isFinite() && it.y.isFinite() }
    }

    fun lands(s: CanvasSessionInterface, p: Offset) = area?.accepts(p.x, p.y) == true && s.pourLands(p.x, p.y)

    /** A resting dot owns the seed, but lifting away from the artwork still cancels. */
    fun release(s: CanvasSessionInterface, finger: Offset, up: Boolean): Offset? {
        val target = dot.takeIf { held && up }
        cancel()
        return target?.takeIf { lands(s, finger) && (it == finger || lands(s, it)) }
    }
}

@Composable
internal fun BoxWithConstraintsScope.DropTargets(vm: MiniViewModel, drop: MiniColourDrop, bars: List<Edges>) {
    val d = LocalDensity.current
    val dir = LocalLayoutDirection.current
    val w = maxWidth.value * d.density
    val h = maxHeight.value * d.density
    val insets = WindowInsets.safeDrawing
    val safe = Edges(insets.getLeft(d, dir).toFloat(), insets.getTop(d).toFloat(),
        w - insets.getRight(d, dir), h - insets.getBottom(d))
    val room = maxHeight - footButtons()
    val covers = bars.toMutableList()
    fun cover(f: CardFrame) {
        covers += Edges(f.x.value, f.y.value, (f.x + f.width).value, (f.y + f.height).value).scaled(d.density)
    }
    if (vm.animation != null) cover(assistBarFrame(maxWidth, room))
    if (quickShapeBarShape(vm.quickShape, vm.quickShapeHeld) != null) cover(quickShapeFrame(maxWidth, maxHeight))
    for (ref in vm.references) if (ref.on) {
        val at = ref.at ?: referenceFirstPlace(room.value, ref.tall)
        cover(CardFrame(at.x.dp, at.y.dp, ref.shown.width.dp, ref.tall.dp))
    }
    SideEffect { drop.area = DropArea(safe, covers, w, dir == LayoutDirection.Rtl) }
}

/** A second landing can hit the sibling AndroidView. Intercept it before the view starts a stroke. */
internal fun Modifier.guardDrop(vm: MiniViewModel, drop: MiniColourDrop) = pointerInput(drop) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val count = event.motionEvent?.pointerCount ?: event.changes.size
            if (drop.suppress(vm.pouring, count, event.changes.any { it.pressed })) {
                event.changes.forEach { it.consume() }
            }
        }
    }
}

/** Leave taps and keyboard activation to clickable. Win the cluster's vertical swipe only on this slot. */
@Composable
internal fun Modifier.dropColour(vm: MiniViewModel, s: CanvasSession, drop: MiniColourDrop): Modifier {
    val label = tr("Colors")
    return semantics {
        contentDescription = label
        role = Role.Button
    }.onGloballyPositioned { drop.button = it }
        .pointerInput(drop, LocalDensity.current.density, vm.inFront) {
            awaitEachGesture {
                val down = awaitFirstDown(pass = PointerEventPass.Initial)
                if (!vm.canDrop(s) || currentEvent.motionEvent?.actionMasked != MotionEvent.ACTION_DOWN) return@awaitEachGesture
                drop.held = true
                val scale = density
                val pen = down.type == PointerType.Stylus || down.type == PointerType.Eraser
                var drag: ColourDrag? = null
                try {
                    while (drop.held) {
                        val due = drag?.restDue()?.toLong()
                        val event = if (due == null) awaitPointerEvent(PointerEventPass.Initial)
                        else withTimeoutOrNull((due - SystemClock.uptimeMillis()).coerceAtLeast(1L)) {
                            awaitPointerEvent(PointerEventPass.Initial)
                        }
                        if (!drop.held || !vm.canDrop(s)) break
                        if (event == null) {
                            val p = drop.dot ?: break
                            val active = drag ?: break
                            if (active.rest(SystemClock.uptimeMillis().toDouble(), drop.lands(s, p))) {
                                drop.threshold = active.now().threshold
                            }
                            continue
                        }
                        val c = event.changes.singleOrNull()?.takeIf { it.id == down.id && !it.isConsumed } ?: break
                        val motion = event.motionEvent
                        if (motion == null || motion.actionMasked == MotionEvent.ACTION_CANCEL ||
                            motion.flags and MotionEvent.FLAG_CANCELED != 0
                        ) {
                            c.consume()
                            break
                        }
                        val p = drop.point(c.position) ?: break
                        if (drag == null) {
                            if ((c.position - down.position).getDistance() <= viewConfiguration.touchSlop) {
                                if (!c.pressed) break
                                continue
                            }
                            c.consume()
                            if (!c.pressed) break
                            vm.open(null)
                            drop.rgb = rgbOf(s.color())
                            drag = ColourDrag(p.x / scale, p.y / scale, c.uptimeMillis.toDouble(), pen, vm.dropThreshold())
                            drop.dot = p
                            continue
                        }
                        c.consume()
                        if (vm.panel != null) break
                        val step = drag.moved(p.x / scale, p.y / scale, c.uptimeMillis.toDouble())
                        val target = if (step.resting) Offset(step.dotX * scale, step.dotY * scale) else p
                        drop.dot = target
                        if (step.resting) drop.threshold = step.threshold
                        if (!c.pressed) {
                            drop.release(s, p, c.previousPressed && motion.actionMasked == MotionEvent.ACTION_UP)?.let {
                                vm.dropColour(s, it, drop.rgb, step.threshold)
                            }
                            break
                        }
                    }
                } finally {
                    drop.cancel()
                    drag?.close()
                }
            }
        }
}

@Composable
internal fun DropMarker(drop: MiniColourDrop) {
    val p = drop.dot ?: return
    Canvas(Modifier.fillMaxSize()) {
        val r = 15.dp.toPx()
        drawCircle(Color.Black, r + 2.dp.toPx(), p)
        drawCircle(rgbColour(drop.rgb), r, p)
        drawCircle(Color.White, r, p, style = Stroke(1.5.dp.toPx()))
    }
    val value = drop.threshold
    MessageBar(tr("ColorDrop") to (value?.let { tr("Threshold {0}%", (it * 100).roundToInt()) } ?: ""),
        Modifier.fillMaxWidth().statusBarsPadding())
}

internal suspend fun pourColour(
    s: CanvasSessionInterface, at: Offset, rgb: Int, threshold: Float,
): Boolean {
    val r = ((rgb shr 16) and 255) / 255f
    val g = ((rgb shr 8) and 255) / 255f
    val b = (rgb and 255) / 255f
    if (!s.pourDrop(at.x, at.y, r, g, b, threshold)) return false
    s.pourEnd(true, null)
    while (s.pourFinishing()) kotlinx.coroutines.delay(16)
    return true
}

internal fun dropBlocked(reason: Blocked): String = when (reason) {
    Blocked.LOCKED -> tr("Layer is locked")
    Blocked.HIDDEN -> tr("Layer is hidden")
    Blocked.EMPTY_GROUP -> tr("Group is empty")
    Blocked.MESH_HIDDEN -> tr("Mesh is hidden")
    Blocked.MESH_LOCKED -> tr("Mesh is locked")
    Blocked.GROUP_HIDDEN -> tr("Group is hidden")
    Blocked.GROUP -> tr("Group is selected")
    Blocked.SEVERAL -> tr("Several layers are chosen")
    Blocked.ALPHA_LOCKED -> tr("Alpha Lock is on")
}
