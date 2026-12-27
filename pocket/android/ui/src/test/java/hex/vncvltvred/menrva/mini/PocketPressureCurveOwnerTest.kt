package hex.vncvltvred.menrva.mini

import androidx.compose.ui.geometry.Offset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The actual graph admission and setter gate, independent of recomposition. */
class PocketPressureCurveOwnerTest {
    @Test
    fun staleContactCannotReadOrWriteAnotherPartOrReturnToItsOriginalPart() {
        val owner = TaperPartOwner()
        val a = listOf(Offset.Zero, Offset(0.5f, 0.4f), Offset(1f, 1f))
        val b = listOf(Offset(0f, 0.2f), Offset(0.4f, 0.8f), Offset(1f, 0.9f))
        val moved = listOf(Offset.Zero, Offset(0.6f, 0.3f), Offset(1f, 1f))
        var second = false
        var primary = a
        var other = b
        var reads = 0
        var writes = 0
        fun read(): List<Offset> {
            reads++
            return if (second) other else primary
        }
        fun change(held: Any, before: List<Offset>, after: List<Offset>) =
            owner.moveCurve(held, before, after) {
                writes++
                if (second) other = it else primary = it
            }
        fun select(wanted: Boolean) {
            owner.changingPart(second, wanted)
            second = wanted
        }

        val first = owner.receipt
        assertTrue(owner.admitsCurve(first, a, ::read))
        assertTrue(change(first, a, moved))
        assertEquals(moved, primary)
        assertFalse(change(first, moved, moved))
        assertEquals(1, reads)
        assertEquals(1, writes)
        select(true)
        val next = owner.receipt
        assertFalse(owner.admitsCurve(first, a, ::read))
        assertEquals(1, reads)
        assertFalse(change(first, moved, a))
        assertEquals(b, other)
        assertTrue(owner.admitsCurve(next, b, ::read))
        select(false)
        assertFalse(change(first, moved, a))
        assertFalse(change(next, b, a))
        assertEquals(1, writes)
        val fresh = owner.receipt
        assertFalse(owner.admitsCurve(fresh, a, ::read))
        assertTrue(owner.admitsCurve(fresh, moved, ::read))
        owner.revoke()
        assertFalse(change(fresh, moved, a))
        assertEquals(moved, primary)
        assertEquals(b, other)
    }

    @Test
    fun curveChangeWhileReadingCannotAdmitTheOldContact() {
        val owner = TaperPartOwner()
        val held = owner.receipt
        val points = listOf(Offset.Zero, Offset(1f, 1f))
        assertFalse(owner.admitsCurve(held, points) { owner.revoke(); points })
        assertFalse(owner.admitsCurve(owner.receipt, listOf(Offset.Zero)) { error("unusable curve read") })
    }
}
