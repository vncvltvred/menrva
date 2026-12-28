package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketGallerySelectionTest {
    private fun row(name: String = "A") = GalleryItem("/gallery/a", name, 32, 32, 1L)

    @Test
    fun delayedToggleCannotResurrectAnOldPickAfterDeselectionAndReselection() {
        val dropped = mutableListOf<Any>()
        val selection = PocketGallerySelection<Any> { dropped += it }
        val item = row()
        val replies = mutableListOf<(Any?) -> Unit>()
        selection.toggle(item) { replies += it }
        selection.toggle(item) { error("second tap cancels the first review") }
        selection.toggle(item) { replies += it }
        val old = Any()
        val fresh = Any()
        replies[0](old)
        assertTrue(selection.picks.isEmpty())
        assertEquals(listOf(old), dropped)
        replies[1](fresh)
        val chosen = selection.picks
        assertSame(fresh, chosen.single().native)
        assertSame(item, chosen.single().item)
        assertTrue(selection.owns(chosen))
        selection.clear()
        assertFalse(selection.owns(chosen))
    }

    @Test
    fun clearingSelectAndNewEqualLookingListingDoNotAcquireOldRows() {
        val dropped = mutableListOf<Any>()
        val first = PocketGallerySelection<Any> { dropped += it }
        val second = PocketGallerySelection<Any> { dropped += it }
        val old = row()
        val replacement = row()
        assertEquals(old, replacement)
        assertNotSame(old, replacement)
        lateinit var reply: (Any?) -> Unit
        first.toggle(old) { reply = it }
        first.clear()
        val native = Any()
        reply(native)
        assertTrue(first.picks.isEmpty())
        assertEquals(listOf(native), dropped)
        val newReceipt = Any()
        second.toggle(replacement) { it(newReceipt) }
        assertSame(replacement, second.picks.single().item)
        assertSame(newReceipt, second.picks.single().native)
    }
}
