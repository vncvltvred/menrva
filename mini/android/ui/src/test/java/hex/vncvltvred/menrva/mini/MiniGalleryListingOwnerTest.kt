package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.tr
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MiniGalleryListingOwnerTest {
    private val gallery = MiniScreen.Gallery
    private fun picture(dir: String) = GalleryItem(dir, "Same name", 64, 48, 1000L)
    private fun page(vararg rows: GalleryItem) = MiniGalleryPage(rows.toList(), complete = true)

    @Test
    fun delayedAThenBThenSameAAndRepeatedReturnsCannotReplaceTheCurrentVisit() = runBlocking {
        val owner = MiniGalleryListingOwner()
        val firstA = Any()
        val middleB = Any()
        val finalA = Any()
        val former = owner.begin(firstA, "/g/A", gallery, null)!!
        val formerResults = CompletableDeferred<MiniGalleryPage>()
        val oldB = owner.begin(middleB, "/g/B", gallery, null)!!
        val oldBResults = CompletableDeferred<MiniGalleryPage>()
        val newest = owner.begin(finalA, "/g/A", gallery, null)!!
        val now = picture("/g/A/current")
        val formerReturn = async { owner.finish(former, finalA, "/g/A", gallery, null, formerResults.await()) }
        val oldBReturn = async { owner.finish(oldB, finalA, "/g/A", gallery, null, oldBResults.await()) }

        assertEquals(MiniGalleryListingOwner.Outcome.Show(listOf(now), false),
            owner.finish(newest, finalA, "/g/A", gallery, null, page(now)))
        // Even a missing-stack result from the former A must not silently
        // leave the newly visited A. B must not replace its rows either.
        oldBResults.complete(page(picture("/g/B/foreign")))
        formerResults.complete(MiniGalleryPage(emptyList(), complete = false, missingStack = true))
        assertNull(oldBReturn.await())
        assertNull(formerReturn.await())
        assertNull(owner.finish(newest, finalA, "/g/A", gallery, null, page(now)))
    }

    @Test
    fun mutationCompletionMustCaptureTheThenVisibleFolderAndRetireItsEarlierRead() {
        val owner = MiniGalleryListingOwner()
        val a = Any()
        val b = Any()
        val beforeMutation = owner.begin(a, "/g/A", gallery, null)!!
        // Accepted mutation was in A, but B is now showing. Completion
        // starts the current B listing, not another read of A.
        val pendingB = owner.begin(b, "/g/B", gallery, null)!!
        val afterMutation = owner.begin(b, "/g/B", gallery, null)!!
        assertEquals("/g/B", afterMutation.folder)
        val visible = picture("/g/B/new")
        assertEquals(MiniGalleryListingOwner.Outcome.Show(listOf(visible), false),
            owner.finish(afterMutation, b, "/g/B", gallery, null, page(visible)))
        assertNull(owner.finish(beforeMutation, b, "/g/B", gallery, null, page(picture("/g/A/stale"))))
        assertNull(owner.finish(pendingB, b, "/g/B", gallery, null, page(picture("/g/B/stale"))))
    }

    @Test
    fun trueEmptyMiniStackStaysWhileOnlyVerifiedMissingStackReturnsRoot() {
        val owner = MiniGalleryListingOwner()
        val visit = Any()
        fun finish(page: MiniGalleryPage?, folder: String? = "/g/A"): MiniGalleryListingOwner.Outcome? =
            owner.finish(owner.begin(visit, folder, gallery, null)!!, visit, folder, gallery, null, page)

        assertEquals(MiniGalleryListingOwner.Outcome.Show(emptyList(), false),
            finish(MiniGalleryPage(emptyList(), complete = true, emptyStack = true)))
        assertEquals(MiniGalleryListingOwner.Outcome.ReturnToRoot,
            finish(MiniGalleryPage(emptyList(), complete = false, missingStack = true)))
        assertEquals(MiniGalleryListingOwner.Outcome.Show(emptyList(), true),
            finish(MiniGalleryPage(emptyList(), complete = false)))
        assertEquals(MiniGalleryListingOwner.Outcome.Show(emptyList(), true), finish(page()))
        assertEquals(MiniGalleryListingOwner.Outcome.Unreadable, finish(null))
        val actual = picture("/g/A/valid")
        assertEquals(MiniGalleryListingOwner.Outcome.Show(listOf(actual), true),
            finish(MiniGalleryPage(listOf(actual), complete = false)))
        assertEquals(MiniGalleryListingOwner.Outcome.Show(emptyList(), false), finish(page(), null))
    }

    @Test
    fun canvasAndRetainedOldVisitCannotAcceptBackgroundPublicationEvenAtTheSameFolder() {
        val owner = MiniGalleryListingOwner()
        val visit = Any()
        val canvas = MiniScreen.Canvas("/g/A/artwork")
        val session = Any()
        val old = owner.begin(visit, "/g/A", gallery, null)!!
        assertNull(owner.begin(visit, "/g/A", canvas, session))
        assertNull(owner.finish(old, visit, "/g/A", canvas, session, page(picture("/g/A/old"))))
        owner.invalidate()
        val returned = Any()
        assertNull(owner.finish(old, returned, "/g/A", gallery, null, page(picture("/g/A/old"))))
        val next = owner.begin(returned, "/g/A", gallery, null)!!
        assertTrue(owner.finish(next, returned, "/g/A", gallery, null, page()) is MiniGalleryListingOwner.Outcome.Show)
    }

    @Test
    fun selectModeNeedsOnlyEmptinessEvenOnIncompleteAndStackListings() {
        val flags = listOf(false, true)
        for (selecting in flags) for (stack in flags) for (incomplete in flags) {
            for (had in listOf(0, 1, 5000)) for (empty in flags) {
                val lastGone = had > 0 && empty && !incomplete && !stack
                assertEquals(selecting && !lastGone,
                    selectionModeAfterListing(selecting, had, empty, stack, incomplete))
            }
        }
    }

    @Test
    fun incompleteInventoryDoesNotAssertLastArtworkDeletedButDropsInvisiblePicks() {
        assertEquals(true to emptySet<String>(),
            selectionAfterListing(true, setOf("a"), 1, emptyList(), inStack = false, incomplete = true))
        assertEquals(false to emptySet<String>(),
            selectionAfterListing(true, setOf("a"), 1, emptyList(), inStack = false, incomplete = false))
        assertEquals(true to emptySet<String>(),
            selectionAfterListing(true, setOf("a"), 1, emptyList(), inStack = true, incomplete = false))
        assertEquals(true to setOf("b"),
            selectionAfterListing(true, setOf("a", "b"), 2, listOf("b"), inStack = false, incomplete = true))
        assertEquals(tr("Reading…"), galleryListingWords(pending = true, incomplete = true))
        assertEquals(tr("the folder can't be read"), galleryListingWords(pending = false, incomplete = true))
        assertNull(galleryListingWords(pending = false, incomplete = false))
    }

    @Test
    fun actualMiniRoutesUseOnlyOneNativeCapturedReadAndCurrentPublishedRowOwner() {
        val base = "src/main/java/hex/vncvltvred/menrva/mini"
        val vm = File("$base/MiniViewModel.kt").readText()
        val ui = File("$base/MiniGalleryScreen.kt").readText()
        assertEquals(1, Regex("store\\.listWithStatus\\(request\\.folder\\)").findAll(vm).count())
        assertFalse(vm.contains("private fun listed()"))
        assertFalse(vm.contains("File(stack.dir).isDirectory"))
        assertEquals(7, Regex("refreshAfterGalleryMutation\\(\\)").findAll(vm).count()) // definition, import, each reviewed mutation and refusal, drag
        assertTrue(vm.contains("val request = beginGalleryListing() ?: return\n        viewModelScope.launch { readGalleryListing(request) }"))
        assertTrue(vm.contains("invalidateGalleryListing()\n            galleryVisit = Any()\n            session = made.first"))
        assertTrue(vm.contains("publishGalleryItems(stack?.artworks.orEmpty())"))
        assertTrue(ui.contains("pointerInput(rowOwner, item.dir, selecting, look.menu)"))
        assertTrue(ui.contains("vm.ownsGalleryRow(rowsOwner, item)"))
        assertTrue(ui.contains("val finishDrop by rememberUpdatedState"))
        assertTrue(ui.contains("finishDrop(d.copy(at = at, moved = true))"))
    }
}
