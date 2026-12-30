package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.gallery.Artwork
import hex.vncvltvred.menrva.gallery.GalleryEntry
import hex.vncvltvred.menrva.gallery.GalleryListingResult
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The actual Full Gallery publication owner with controlled native reply ordering. */
class GalleryListingOwnerTest {
    private val root = File("/gallery")
    private val a = File(root, "stack-a")
    private val b = File(root, "stack-b")
    private fun row(folder: File, name: String = "art") = Artwork(File(folder, name), name, 64, 48, 1000)
    private fun complete(vararg rows: GalleryEntry) = GalleryListingResult(rows.toList(), true, false, false)
    private val empty = GalleryListingResult(emptyList(), true, true, false)
    private val missing = GalleryListingResult(emptyList(), false, false, true)
    private val incomplete = GalleryListingResult(emptyList(), false, false, false)

    @Test
    fun lateEmptyAAndOldBDoNotCloseOrReplaceNewestReturnedA() = runBlocking<Unit> {
        val owner = GalleryListingOwner()
        val first = owner.begin(a, true, Screen.GALLERY, null)
        val former = CompletableDeferred<GalleryListingResult>()
        val inFlightA = async {
            owner.finish(first, a, true, Screen.GALLERY, null, former.await())
        }
        val second = owner.begin(b, true, Screen.GALLERY, null)
        val oldB = CompletableDeferred<GalleryListingResult>()
        val inFlightB = async {
            owner.finish(second, a, true, Screen.GALLERY, null, oldB.await())
        }
        val returned = owner.begin(a, true, Screen.GALLERY, null)
        val actual = row(a)
        assertEquals(
            GalleryListingOwner.Outcome.Show(listOf(actual), false),
            owner.finish(returned, a, true, Screen.GALLERY, null, complete(actual)),
        )
        former.complete(empty)
        oldB.complete(complete(row(b)))
        assertNull(inFlightA.await())
        assertNull(inFlightB.await())
        assertNull(owner.finish(returned, a, true, Screen.GALLERY, null, missing))
    }

    @Test
    fun recoveryRefreshAndOptimisticMoveRetireOutstandingReadsWithoutChangingDestination() {
        val owner = GalleryListingOwner()
        val recovering = owner.begin(a, true, Screen.GALLERY, null)
        owner.invalidate()
        val navigatingToB = owner.begin(b, true, Screen.GALLERY, null)
        // Recovery's refresh is issued for what the person is viewing now, not the old A.
        val recovered = owner.begin(b, true, Screen.GALLERY, null)
        assertNull(owner.finish(recovering, b, true, Screen.GALLERY, null, empty))
        assertNull(owner.finish(navigatingToB, b, true, Screen.GALLERY, null, missing))
        val current = row(b, "recovered")
        val shown = owner.finish(recovered, b, true, Screen.GALLERY, null, complete(current))
        assertEquals(GalleryListingOwner.Outcome.Show(listOf(current), false), shown)

        val beforeMove = owner.begin(b, true, Screen.GALLERY, null)
        owner.invalidate()
        val moved = row(b, "moved")
        val afterMove = owner.begin(b, true, Screen.GALLERY, null)
        assertNull(owner.finish(beforeMove, b, true, Screen.GALLERY, null, complete(current)))
        assertEquals(
            GalleryListingOwner.Outcome.Show(listOf(moved, current), false),
            owner.finish(afterMove, b, true, Screen.GALLERY, null, complete(moved, current)),
        )
    }

    @Test
    fun onlyVerifiedEmptyOrMissingCurrentStackReturnsToRoot() {
        val owner = GalleryListingOwner()
        fun finish(folder: File, inStack: Boolean, result: GalleryListingResult?) =
            owner.finish(owner.begin(folder, inStack, Screen.GALLERY, null), folder, inStack, Screen.GALLERY, null, result)
        assertEquals(GalleryListingOwner.Outcome.Show(emptyList(), true), finish(a, true, incomplete))
        // An inventory can be complete despite damaged artwork headers, so visible empty alone
        // is not proof of an actually emptied stack.
        assertEquals(GalleryListingOwner.Outcome.Show(emptyList(), true), finish(a, true, complete()))
        assertEquals(GalleryListingOwner.Outcome.Unreadable, finish(a, true, null))
        assertEquals(GalleryListingOwner.Outcome.ReturnToRoot, finish(a, true, empty))
        assertEquals(GalleryListingOwner.Outcome.ReturnToRoot, finish(a, true, missing))
        assertEquals(GalleryListingOwner.Outcome.Show(emptyList(), false), finish(root, false, complete()))
        val visible = row(b)
        val partial = incomplete.copy(entries = listOf(visible))
        assertEquals(GalleryListingOwner.Outcome.Show(listOf(visible), true), finish(b, true, partial))
    }

    @Test
    fun editorAndClosedGalleryVisitsCannotAcceptForeignSessionOrRetiredListing() {
        val owner = GalleryListingOwner()
        val former = owner.begin(root, false, Screen.GALLERY, null)
        owner.invalidate() // the actual start of an editor retires the former Gallery visit
        val canvas = Any()
        val other = Any()
        val editorRead = owner.begin(root, false, Screen.CANVAS, canvas)
        assertSame(canvas, editorRead.session)
        assertNull(owner.finish(editorRead, root, false, Screen.CANVAS, other, complete(row(root))))
        owner.invalidate() // leaving the actual editor retires this same-folder read, too
        val closed = owner.begin(root, false, Screen.GALLERY, null)
        assertNull(owner.finish(former, root, false, Screen.GALLERY, null, complete(row(root))))
        assertNull(owner.finish(editorRead, root, false, Screen.GALLERY, null, complete(row(root))))
        assertTrue(owner.finish(closed, root, false, Screen.GALLERY, null, complete(row(root))) is GalleryListingOwner.Outcome.Show)
    }

    @Test
    fun actualFullListingRoutesUseTheOwnerAndNeverAutoOpenByBasename() {
        val model = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val adapter = File("src/main/java/hex/vncvltvred/menrva/gallery/ArtworkStore.kt").readText()
        val ui = File("src/main/java/hex/vncvltvred/menrva/ui/GalleryScreen.kt").readText()
        assertEquals(1, Regex("store.listWithStatus\\(request.folder\\)").findAll(model).count())
        assertTrue(!model.contains("store.list("))
        assertTrue(model.contains("galleryListingOwner.finish(request, galleryDir, openStack != null, screen, session, listing)"))
        val imported = model.substringAfter("private suspend fun openImported(review: GalleryMobileOpen) {", "")
            .substringBefore("\n    }", "")
        assertTrue(imported.contains("val entries = readGalleryListing(beginGalleryListing()) ?: return"))
        // A replacement can have the same path. Require both membership and the reviewed publication.
        val reviewedOpen = listOf(
            "val a = store.reviewedArtwork(review)",
            "if (entries.filterIsInstance<Artwork>().none { it == a }) return",
            "if (!store.reviewedOpenCurrent(review)) return",
            "transferred = true",
            "openArtwork(a, reviewed = review)",
        )
        assertTrue(imported.lineSequence().map { it.trim() }.windowed(reviewedOpen.size).contains(reviewedOpen))
        assertTrue(imported.contains("if (!transferred) review.destroy()"))
        assertTrue(model.contains("val earlyListing = if (saved) beginGalleryListing() else null"))
        assertTrue(model.contains("readGalleryListing(it)"))
        assertTrue(model.contains("publishGalleryEntries(s?.artworks.orEmpty())"))
        assertTrue(model.contains("galleryEntries.any { it === s }"))
        assertTrue(model.contains("val into = galleryDir\n        invalidateGalleryListing()"))
        assertTrue(model.contains("invalidateGalleryListing()\n        withContext(Dispatchers.IO) { store.recoverLost() }"))
        assertTrue(adapter.contains("listing.complete, listing.emptyStack, listing.missingStack"))
        assertTrue(ui.contains("current && vm.galleryListingPending"))
        assertTrue(ui.contains("current && vm.galleryListingIncomplete"))
    }
}
