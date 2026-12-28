package hex.vncvltvred.menrva.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.assertFalse
import org.junit.Test

class GallerySwipeTest {
    @Test
    fun aCellSwipedLeftOpensItsActionsAndRightPutsThemAway() {
        assertEquals(true, swipeOpens(-80f, 10f, selecting = false))
        assertEquals(false, swipeOpens(80f, -10f, selecting = false))
        // mostly down is a scroll; selecting, nothing swipes
        assertNull(swipeOpens(-30f, 60f, selecting = false))
        assertNull(swipeOpens(-80f, 0f, selecting = true))
    }

    @Test
    fun earlierCopyIsSeparateSingleArtworkActionWithExplicitNativeConfirmation() {
        val dir = "src/main/java/hex/vncvltvred/menrva"
        val gallery = java.io.File("$dir/ui/GalleryScreen.kt").readText()
        assertTrue(gallery.contains("if (swiped == a.dir.name && !selecting)"))
        assertTrue(gallery.contains("vm.checkEarlierCopy(listing, a) { question -> earlierCopy = question }"))
        assertTrue(gallery.contains("vm.copyEarlierVersion(question)"))
        assertTrue(gallery.contains("earlierCopy === question"))
        assertTrue(gallery.contains("the current artwork and earlier version stay unchanged"))
        val vm = java.io.File("$dir/canvas/CanvasViewModel.kt").readText()
        val owner = vm.substringAfter("private fun canCopyEarlier(").substringBefore("fun duplicateEntries(")
        assertTrue(owner.contains("session == null && !opening && closingSaves.get() == 0"))
        assertTrue(owner.contains("store.earlierCopyOffer(a)"))
        assertTrue(owner.contains("gallerySelectionListing === listing && listing.owns(a)"))
        assertTrue(owner.contains("store.copyEarlierVersion(question.review)"))
        assertFalse(owner.contains("restorePreviousVersion("))
        val store = java.io.File("$dir/gallery/ArtworkStore.kt").readText()
        assertTrue(store.contains("core.captureMobileEarlierCopy(core(a))"))
        assertTrue(store.contains("core.copyMobileEarlierVersion(review)"))
    }

    @Test
    fun severalPickedAreOnePdfNamedAfterTheirStack() {
        assertEquals("Holiday", galleryShareName("Holiday"))
        assertEquals("Artworks", galleryShareName(null))
    }
}
