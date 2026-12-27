package hex.vncvltvred.menrva.ui

import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange

/**
 * How far from its square's middle a disc picker takes a touch (pixels): to the ring's outer edge ([ringOuter]), as it
 * shows pinched ([zoom]: the ring shrinks a little past the disc's own size), or as far as the disc grown over it
 * reaches ([discEdge]).
 */
internal fun pickerReach(ringOuter: Float, discEdge: Float, zoom: Float): Float = maxOf(ringOuter * minOf(zoom, 1f), discEdge)

/**
 * A disc picker's first touch, if it lands within [reach] (pixels) of its square's middle: the ring's or the disc's,
 * taken. One further out, in the square's corners round the ring, is left to the list the picker lies in, so a drag
 * from there scrolls it, and none comes back. On a short screen (a phone) the panel's list scrolls and is mostly the
 * disc: the square took every touch, and a scroll could start only from a few points beside it.
 */
internal suspend fun AwaitPointerEventScope.awaitPickerDown(reach: Float): PointerInputChange? {
    val down = awaitFirstDown()
    val centre = Offset(size.width / 2f, size.height / 2f)
    if ((down.position - centre).getDistance() > reach) return null
    down.consume()
    return down
}

/** A deliberate first tap must have lifted, stayed within slop and been short.
 * A slow/stationary pen drag dropping contact does not arm the next touch.
 */
internal fun discTapArmsSnap(
    onRing: Boolean, moved: Boolean, wasSnapped: Boolean, released: Boolean,
    downMs: Long, upMs: Long, timeoutMs: Long,
): Boolean = !onRing && !moved && !wasSnapped && released &&
    downMs >= 0L && upMs >= downMs && timeoutMs >= 0L && upMs - downMs <= timeoutMs

/** A pen's near-instant contact dropout is not a valid double-tap interval.
 * Respect the platform minimum, with a strictly greater-than-50ms floor.
 */
internal fun discDoubleTapSnaps(
    firstUpMs: Long, secondDownMs: Long, minimumMs: Long, timeoutMs: Long,
    distance: Float, slop: Float,
): Boolean = firstUpMs >= 0L && secondDownMs >= firstUpMs &&
    secondDownMs - firstUpMs > maxOf(minimumMs, 50L) &&
    secondDownMs - firstUpMs <= timeoutMs &&
    distance.isFinite() && slop.isFinite() && distance >= 0f && slop >= 0f && distance <= slop * 2f

/** Shared state for HSB and all model discs. A former tap belongs to the next
 * touch attempt only; a rejected corner, ring, consumed touch or pinch clears it.
 */
internal class DiscSnapTaps {
    private data class Tap(val at: Offset, val upMs: Long)
    private var previous: Tap? = null

    class Touch(
        val down: Offset, val downMs: Long, val onRing: Boolean,
        val wasSnapped: Boolean, private val slop: Float,
    ) {
        var moved = false
            private set

        val snapped: Boolean get() = wasSnapped && !moved

        fun observe(at: Offset) {
            if (!moved && (at - down).getDistance() > slop) moved = true
        }
    }

    fun clear() { previous = null }

    fun begin(at: Offset, downMs: Long, onRing: Boolean, slop: Float, minimumMs: Long, timeoutMs: Long): Touch {
        val old = previous
        clear() // only one chance to use the earlier tap
        val snap = !onRing && old != null &&
            discDoubleTapSnaps(old.upMs, downMs, minimumMs, timeoutMs, (at - old.at).getDistance(), slop)
        return Touch(at, downMs, onRing, snap, slop)
    }

    fun finish(touch: Touch, upMs: Long, released: Boolean, timeoutMs: Long) {
        previous = if (discTapArmsSnap(touch.onRing, touch.moved, touch.wasSnapped, released, touch.downMs, upMs, timeoutMs))
            Tap(touch.down, upMs)
        else null
    }
}

/**
 * The one-pointer disc path shared by both actual pickers. A deliberate second
 * tap snaps once; if that touch turns into a drag, resume unsnapped tracking on
 * the very event crossing slop. A terminal/missing/consumed touch cannot arm a
 * tap unless its own actual up occurred. Return a two-finger event to the
 * caller for its existing hue/model-specific pinch rollback.
 */
internal suspend fun AwaitPointerEventScope.trackDiscTouch(
    taps: DiscSnapTaps,
    down: PointerInputChange,
    onRing: Boolean,
    send: (Offset, Boolean) -> Unit,
): androidx.compose.ui.input.pointer.PointerEvent? {
    val timeout = viewConfiguration.doubleTapTimeoutMillis
    val touch = taps.begin(down.position, down.uptimeMillis, onRing, viewConfiguration.touchSlop,
        viewConfiguration.doubleTapMinTimeMillis, timeout)
    send(down.position, touch.snapped)
    while (true) {
        val event = awaitPointerEvent()
        if (event.changes.count { it.pressed } >= 2) {
            taps.clear()
            return event
        }
        val ch = event.changes.firstOrNull { it.id == down.id }
        if (ch == null || ch.isConsumed) {
            taps.clear()
            return null
        }
        val wasSnapped = touch.snapped
        // A coalesced pointer event can travel out past slop and return to its last
        // position before dispatch. Such a contact was a drag, not a fresh tap.
        // History changes only the gesture classification; keep one live colour
        // update at the current position, not one for every old sample.
        for (sample in ch.historical) {
            if (touch.moved) break
            touch.observe(sample.position)
        }
        touch.observe(ch.position)
        if (!ch.pressed) {
            if (ch.previousPressed) {
                // Include terminal motion, also when a batched excursion returned
                // to the previous position but released a deliberate snap.
                if (touch.moved && (wasSnapped || ch.position != ch.previousPosition)) send(ch.position, false)
                taps.finish(touch, ch.uptimeMillis, released = true, timeoutMs = timeout)
            } else taps.clear()
            return null
        }
        if (!touch.snapped) send(ch.position, false)
        ch.consume()
    }
}
