package hex.vncvltvred.menrva.ui

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.unit.IntSize

/** The picture's actual size and native callbacks are captured separately for each contact. */
internal class ReferencePictureActions(
    val holdMs: Long,
    val pickAt: ((Offset, PointerType) -> Unit)? = null,
    val finishPick: () -> Unit = {},
    val move: ((Offset, Offset, Float) -> Unit)? = null,
)

/** A completed, stationary one-pointer contact. The release, not the second down, owns Fit. */
internal data class ReferenceTap(val downMs: Long, val upMs: Long, val at: Offset, val type: PointerType) {
    fun short(timeoutMs: Long): Boolean = downMs >= 0 && upMs >= downMs && upMs - downMs <= timeoutMs

    fun canPair(
        nextMs: Long, nextAt: Offset, nextType: PointerType, minimumMs: Long, timeoutMs: Long, slop: Float,
    ): Boolean = short(timeoutMs) && type == nextType && nextMs >= upMs &&
        nextMs - upMs in minimumMs..timeoutMs && minimumMs >= 0 &&
        slop.isFinite() && slop >= 0 && at.validReferencePoint() && nextAt.validReferencePoint() &&
        (nextAt - at).getDistance() <= slop * 2f
}

private fun Offset.validReferencePoint(): Boolean = this != Offset.Unspecified && x.isFinite() && y.isFinite()

private sealed interface ReferenceContact {
    data class Tap(val tap: ReferenceTap) : ReferenceContact
    data class Move(val fingers: Int) : ReferenceContact
    data object Hold : ReferenceContact
    data object Cancelled : ReferenceContact
}

/** Check ownership before consuming a change, including the actual terminal event and history. */
private suspend fun AwaitPointerEventScope.referenceContact(
    first: PointerInputChange, holdMs: Long, slop: Float,
): ReferenceContact {
    if (first.isConsumed || !first.position.validReferencePoint() || !slop.isFinite() || slop < 0) return ReferenceContact.Cancelled
    val initial = currentEvent.changes.filter { it.pressed || it.previousPressed }
    if (initial.any { it.isConsumed }) return ReferenceContact.Cancelled
    val initialFingers = initial.count { it.pressed }
    first.consume()
    if (initialFingers > 1) {
        initial.forEach { it.consume() }
        return ReferenceContact.Move(initialFingers)
    }
    return withTimeoutOrNull(holdMs) {
        var result: ReferenceContact? = null
        while (result == null) {
            val e = awaitPointerEvent()
            val relevant = e.changes.filter { it.pressed || it.previousPressed }
            val own = relevant.firstOrNull { it.id == first.id }
            if (own == null || !own.previousPressed || own.type != first.type || own.uptimeMillis < first.uptimeMillis ||
                relevant.any { it.isConsumed } || !own.position.validReferencePoint() ||
                own.historical.any { !it.position.validReferencePoint() }
            ) {
                result = ReferenceContact.Cancelled
                continue
            }
            val fingers = relevant.count { it.pressed }
            val moved = relevant.size > 1 || (own.position - first.position).getDistance() > slop ||
                own.historical.any { (it.position - first.position).getDistance() > slop }
            e.changes.forEach { it.consume() }
            if (moved) {
                result = ReferenceContact.Move(fingers)
            } else if (!own.pressed) {
                result = ReferenceContact.Tap(ReferenceTap(first.uptimeMillis, own.uptimeMillis, own.position, own.type))
            }
        }
        result
    } ?: ReferenceContact.Hold
}

/**
 * One Reference picture recognizer for Full and Mini. A lone tap waits for the platform's
 * double-tap interval. The second contact is classified just like the first: a genuine short,
 * nearby release fits once; a drag, pinch or long hold is free to become that ordinary action.
 * A cancellation or disposed recognizer cannot complete a pending pair.
 */
internal suspend fun PointerInputScope.detectReferencePictureGestures(
    onTap: () -> Unit, onFit: () -> Unit, actions: (IntSize) -> ReferencePictureActions,
) {
    awaitEachGesture {
        var down = awaitFirstDown(requireUnconsumed = false)
        var previous: ReferenceTap? = null
        val timeout = viewConfiguration.doubleTapTimeoutMillis
        val slop = viewConfiguration.touchSlop
        while (true) {
            if (down.isConsumed) return@awaitEachGesture
            val paired = previous?.canPair(
                down.uptimeMillis, down.position, down.type, viewConfiguration.doubleTapMinTimeMillis, timeout, slop,
            ) == true
            if (previous != null && !paired) {
                onTap() // the earlier completed contact is an independent single tap
            }
            val contact = actions(size)
            when (val end = referenceContact(down, contact.holdMs, slop)) {
                ReferenceContact.Cancelled -> return@awaitEachGesture
                is ReferenceContact.Tap -> {
                    val short = end.tap.short(timeout)
                    if (paired && short) {
                        onFit()
                        return@awaitEachGesture
                    }
                    if (paired) onTap()
                    if (!short) {
                        onTap()
                        return@awaitEachGesture
                    }
                    previous = end.tap
                    val next = withTimeoutOrNull(timeout) { awaitFirstDown(requireUnconsumed = false) }
                    if (next == null) {
                        onTap()
                        return@awaitEachGesture
                    }
                    down = next
                }
                ReferenceContact.Hold -> {
                    if (paired) onTap()
                    val pick = contact.pickAt ?: return@awaitEachGesture
                    pick(down.position, down.type)
                    while (true) {
                        val e = awaitPointerEvent()
                        e.changes.forEach { it.consume() }
                        val finger = e.changes.firstOrNull { it.id == down.id }
                        if (finger == null || !finger.pressed) break
                        pick(finger.position, down.type)
                    }
                    contact.finishPick()
                    return@awaitEachGesture
                }
                is ReferenceContact.Move -> {
                    if (paired) onTap()
                    followReferenceMovement(end.fingers, contact.move)
                    return@awaitEachGesture
                }
            }
        }
    }
}

/** The window's existing one-finger move and multi-finger centroid/spread calculation. */
private suspend fun AwaitPointerEventScope.followReferenceMovement(
    initialFingers: Int, move: ((Offset, Offset, Float) -> Unit)?,
) {
    var fingers = initialFingers
    while (fingers > 0) {
        val e = awaitPointerEvent()
        e.changes.forEach { it.consume() }
        val down = e.changes.filter { it.pressed }
        fingers = down.size
        val both = down.filter { it.previousPressed }
        if (both.isEmpty() || move == null) continue
        val before = both.fold(Offset.Zero) { a, c -> a + c.previousPosition } / both.size.toFloat()
        val after = both.fold(Offset.Zero) { a, c -> a + c.position } / both.size.toFloat()
        val apartBefore = both.sumOf { (it.previousPosition - before).getDistance().toDouble() }.toFloat()
        val apartAfter = both.sumOf { (it.position - after).getDistance().toDouble() }.toFloat()
        move(before, after, if (apartBefore > 0f) apartAfter / apartBefore else 1f)
    }
}
