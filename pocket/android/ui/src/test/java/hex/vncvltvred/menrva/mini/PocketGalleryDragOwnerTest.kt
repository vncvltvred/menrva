package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketGalleryDragOwnerTest {
    private fun row(dir: String, stack: Boolean = false) = GalleryItem(dir, dir, 64, 32, 1L, stack = stack)

    @Test
    fun onlyActualInitialPointerAndAValidUnconsumedReleaseCanOwnTheDrag() {
        val contact = GalleryDragContact(7L, 100L, Any(), Any())
        assertTrue(contact.accepts(7L, 150L, previousPressed = true, consumed = false, sameKind = true, valid = true))
        assertFalse(contact.accepts(8L, 150L, true, false, true, true))
        assertFalse(contact.accepts(7L, 150L, true, true, true, true)) // synthetic cancel
        assertFalse(contact.accepts(7L, 150L, false, false, true, true))
        assertFalse(contact.accepts(7L, 99L, true, false, true, true))
        assertFalse(contact.accepts(7L, 150L, true, false, false, true))
        assertFalse(contact.accepts(7L, 150L, true, false, true, false))
    }

    @Test
    fun onlyTheExactSpringVisitCanRetainTheHeldRootArtworkAcrossNewRows() {
        val root = Any()
        val rootRows = Any()
        val spring = Any()
        val contact = GalleryDragContact(7L, 1L, root, rootRows)
        val stack = row("/g/stack", true)
        val samePath = row("/g/stack", true)
        assertEquals(stack, samePath)
        assertTrue(contact.admitsRoute(root, rootRows, null, null, null))
        assertFalse(contact.admitsRoute(root, Any(), null, null, null))
        assertFalse(contact.admitsRoute(spring, Any(), null, null, stack))
        assertTrue(contact.admitsRoute(spring, Any(), spring, stack, stack))
        assertFalse(contact.admitsRoute(spring, Any(), spring, stack, samePath))
        assertFalse(contact.admitsRoute(Any(), Any(), spring, stack, stack))
        assertFalse(contact.admitsRoute(root, rootRows, spring, stack, null))
    }

    @Test
    fun actualRootDragLooksOnlyAtItsSingleContactAndNativeReviewedGap() {
        val base = "src/main/java/hex/vncvltvred/menrva/mini"
        val ui = java.io.File("$base/PocketGalleryScreen.kt").readText()
        val vm = java.io.File("$base/PocketViewModel.kt").readText()
        assertTrue(ui.contains("val ch = relevant.singleOrNull()"))
        assertTrue(ui.contains("ch.id.value, ch.uptimeMillis, ch.previousPressed, ch.isConsumed"))
        assertTrue(ui.contains("if (moved && d.source != null) finishDrop"))
        assertTrue(ui.contains("vm.moveReviewedGallery(held, gap.before, gap.after, d.spring?.receipt)"))
        assertTrue(vm.contains("store.moveMobileGalleryDrag(held, left, right, spring)"))
        assertFalse(vm.contains("store.moveEntry("))
        assertFalse(vm.contains("store.putOnto("))
    }

    @Test
    fun visibleGapRetainsExactNeighborsExcludingHeldRowAndNeverInventsPositionalFallback() {
        val a = row("/g/a")
        val b = row("/g/b")
        val c = row("/g/c")
        val gap = galleryVisibleGap(c.dir, listOf(a, b, c), 1)!!
        assertSame(a, gap.before)
        assertSame(b, gap.after)
        assertNull(galleryVisibleGap(c.dir, listOf(a, b, c), -1))
        assertNull(galleryVisibleGap(c.dir, listOf(a, b, c), 3))
        assertSame(b, galleryVisibleGap(c.dir, listOf(a, b), 2)!!.before)
        assertEquals(GalleryVisibleGap(null, null), galleryVisibleGap(c.dir, emptyList(), 0))
    }
}
