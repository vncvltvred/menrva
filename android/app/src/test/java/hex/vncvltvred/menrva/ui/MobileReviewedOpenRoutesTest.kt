package hex.vncvltvred.menrva.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MobileReviewedOpenRoutesTest {
    @Test
    fun ordinaryRecentHandedOverAndInterruptedOpenKeepOneNativeReview() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = java.io.File("$base/canvas/CanvasViewModel.kt").readText()
        val store = java.io.File("$base/gallery/ArtworkStore.kt").readText()
        val ui = java.io.File("$base/ui/GalleryScreen.kt").readText()
        val open = vm.substringAfter("fun openArtwork(").substringBefore("private fun howOpeningEnded(")
        assertTrue(open.contains("store.captureOpen(a)"))
        assertTrue(open.contains("store.reviewedArtwork(review) != a"))
        assertTrue(open.contains("OpeningEndedApp(a, then, end, valid, review)"))
        assertTrue(open.contains("store.openReviewed(review)"))
        assertTrue(open.contains("store.reviewedOpenCurrent(review)"))
        assertFalse(open.contains("CanvasSession.open(a.dir.path)"))
        assertTrue(vm.contains("requestExternalOpen { store.captureRecentOpen() }"))
        assertTrue(vm.contains("requestExternalOpen { store.captureOpenAt(dir) }"))
        assertTrue(vm.contains("externalOpenTicket !== ticket || galleryNavigationVisit !== visit"))
        assertTrue(store.contains("core.openMobileReviewed(review)"))
        assertTrue(ui.contains("reviewed = o.review"))
        assertTrue(ui.contains("vm.openingEndedApp === o"))
    }
}
