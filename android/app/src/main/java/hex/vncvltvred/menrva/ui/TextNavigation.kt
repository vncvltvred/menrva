package hex.vncvltvred.menrva.ui

/** The outcome of a background touch, distinct from touching or moving editable text. */
internal enum class TextBackgroundTap { NONE, COMMIT, UNDO, REDO }

/**
 * An outside press stays a viewport gesture once moved past the slop, regardless of
 * subsequent pointer changes. This small policy does not depend on Compose or a canvas.
 */
internal class TextNavigation(private val startedAt: Long, private val slop: Float) {
    private var most = 1
    private var previousCount = 1
    private var moved = false
    private var cancelled = false
    private var lastAt = startedAt

    /** Whether this event may apply a pan/pinch using pointers common to both frames. */
    fun observe(count: Int, furthest: Float, at: Long): Boolean {
        if (cancelled) return false
        if (!furthest.isFinite() || count < 0) {
            cancel()
            return false
        }
        most = maxOf(most, count)
        moved = moved || furthest > slop
        lastAt = maxOf(lastAt, at)
        val navigate = moved && count == previousCount && count in 1..2
        previousCount = count
        return navigate
    }

    fun cancel() { cancelled = true }

    /** Only the last release may commit; a move, hold or cancellation is never a tap. */
    fun finish(): TextBackgroundTap = when {
        cancelled || previousCount != 0 || moved || lastAt - startedAt > 300L -> TextBackgroundTap.NONE
        most == 1 -> TextBackgroundTap.COMMIT
        most == 2 -> TextBackgroundTap.UNDO
        else -> TextBackgroundTap.REDO
    }
}

/** A tentative single-contact text press becomes either manipulation or viewport navigation. */
internal enum class TextContactOwner { TENTATIVE, NAVIGATION, MANIPULATION, FROZEN }

internal fun textContactOwner(owner: TextContactOwner, secondFinger: Boolean, pastSlop: Boolean): TextContactOwner =
    when (owner) {
        TextContactOwner.TENTATIVE -> when {
            secondFinger -> TextContactOwner.NAVIGATION
            pastSlop -> TextContactOwner.MANIPULATION
            else -> owner
        }
        TextContactOwner.MANIPULATION -> if (secondFinger) TextContactOwner.FROZEN else owner
        TextContactOwner.NAVIGATION, TextContactOwner.FROZEN -> owner
    }
