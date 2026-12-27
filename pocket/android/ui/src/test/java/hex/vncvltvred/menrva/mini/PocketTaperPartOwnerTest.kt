package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The actual gesture write gate, including the interval before Compose replaces an old pointer callback. */
class PocketTaperPartOwnerTest {
    @Test
    fun linkedPrimaryDragCannotWriteUnlinkedSecondaryOrResurrectOnReturningPrimary() {
        val owner = TaperPartOwner()
        var second = false
        val primary = mutableListOf(0.2f, 0.2f)
        val secondary = mutableListOf(0.3f, 0.7f)
        val writes = mutableListOf<Pair<Boolean, Boolean>>()
        fun move(held: Any, start: Boolean, v: Float) = owner.move(held, start, !second, v) { first, value ->
            writes += second to first
            val part = if (second) secondary else primary
            val at = if (first) 0 else 1
            (part[at] != value).also { part[at] = value }
        }
        fun show(wanted: Boolean) {
            owner.changingPart(second, wanted)
            second = wanted
        }

        val fromA = owner.receipt
        assertTrue(move(fromA, true, 0.4f))
        assertEquals(listOf(0.4f, 0.4f), primary)
        assertEquals(listOf(false to true, false to false), writes)
        // A tap on the part already shown is not a new owner.
        show(false)
        assertTrue(owner.current(fromA))
        writes.clear()

        show(true)
        val fromB = owner.receipt
        assertFalse(move(fromA, true, 0.8f))
        assertEquals(emptyList<Pair<Boolean, Boolean>>(), writes)
        assertEquals(listOf(0.3f, 0.7f), secondary)
        assertTrue(move(fromB, false, 0.5f))
        assertEquals(listOf(0.3f, 0.5f), secondary)
        assertEquals(listOf(true to false), writes)
        writes.clear()

        show(false)
        assertFalse(move(fromA, true, 0.9f))
        assertFalse(move(fromB, false, 0.9f))
        assertEquals(listOf(0.4f, 0.4f), primary)
        assertEquals(emptyList<Pair<Boolean, Boolean>>(), writes)
        val freshA = owner.receipt
        assertTrue(move(freshA, false, 0.6f))
        assertEquals(listOf(false to true, false to false), writes)
        assertEquals(listOf(0.6f, 0.6f), primary)
        owner.revoke() // close/dispose
        assertFalse(move(freshA, true, 0.1f))
        assertEquals(listOf(0.6f, 0.6f), primary)
    }

    @Test
    fun linkedWritesKeepTheirOrderAndReportOnlyEffectiveChange() {
        val owner = TaperPartOwner()
        val held = owner.receipt
        val writes = mutableListOf<Boolean>()
        // A changed first endpoint never short-circuits the linked second.
        assertTrue(owner.move(held, true, true, 0.2f) { first, _ -> writes += first; first })
        assertEquals(listOf(true, false), writes)
        writes.clear()
        assertFalse(owner.move(held, false, true, 0.2f) { first, _ -> writes += first; false })
        assertEquals(listOf(true, false), writes)
        writes.clear()
        // A new owner before the second write cannot inherit that endpoint.
        assertTrue(owner.move(held, true, true, 0.2f) { first, _ ->
            writes += first
            owner.revoke()
            true
        })
        assertEquals(listOf(true), writes)
    }
}
