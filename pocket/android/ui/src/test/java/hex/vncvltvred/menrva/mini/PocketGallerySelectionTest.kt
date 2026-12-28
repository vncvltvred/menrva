package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.runBlocking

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
        assertEquals(listOf(old, fresh), dropped)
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
        second.clear()
        assertEquals(listOf(native, newReceipt), dropped)
    }

    @Test
    fun everyAcceptedDeselectAndRetiredListingDisposesExactlyOnce() {
        val dropped = mutableListOf<Any>()
        val selection = PocketGallerySelection<Any> { dropped += it }
        val item = row()
        val expected = (0 until 100).map { Any() }
        expected.forEach { native ->
            selection.toggle(item) { it(native) }
            selection.toggle(item) { error("deselection must not review again") }
            selection.clear()
        }
        assertTrue(selection.picks.isEmpty())
        assertEquals(expected, dropped)
    }

    @Test
    fun acceptedWorkerRetainsExactNativeUntilCompletionAfterSelectionClears() = runBlocking<Unit> {
        val dropped = mutableListOf<Any>()
        val selection = PocketGallerySelection<Any> { dropped += it }
        val native = Any()
        selection.toggle(row()) { it(native) }
        val chosen = selection.picks
        val batch = PocketGalleryPickBatch.borrow(chosen)!!
        val began = CompletableDeferred<Unit>()
        val finish = CompletableDeferred<Unit>()
        val job = batch.launchIn(this) { held ->
            assertSame(native, held.single().native)
            began.complete(Unit)
            finish.await()
            assertSame(native, held.single().native)
        }
        began.await()
        selection.clear()
        assertFalse(selection.owns(chosen))
        assertNull(PocketGalleryPickBatch.borrow(chosen))
        assertTrue(dropped.isEmpty())
        finish.complete(Unit)
        job.join()
        assertEquals(listOf(native), dropped)
        batch.close()
        assertEquals(listOf(native), dropped)
    }

    @Test
    fun canceledBeforeEntryAndPartiallyRetiredBatchReleaseAllBorrowedRows() = runBlocking<Unit> {
        val dropped = mutableListOf<Any>()
        val a = Any()
        val b = Any()
        val first = PocketGalleryPicked(row(), a) { dropped += it }
        val second = PocketGalleryPicked(row("B"), b) { dropped += it }
        second.retire()
        assertNull(PocketGalleryPickBatch.borrow(listOf(first, second)))
        assertEquals(listOf(b), dropped)
        val batch = PocketGalleryPickBatch.borrow(listOf(first))!!
        val scope = CoroutineScope(Job().apply { cancel() })
        val job = batch.launchIn(scope) { error("a cancelled owner must not enter work") }
        first.retire()
        job.join()
        assertEquals(listOf(b, a), dropped)
    }

    @Test
    fun cancelledAcceptedWorkerKeepsReceiptUntilBlockingNativeCallReallyReturns() = runBlocking<Unit> {
        val dropped = mutableListOf<Any>()
        val native = Any()
        val picked = PocketGalleryPicked(row(), native) { dropped += it }
        val batch = PocketGalleryPickBatch.borrow(listOf(picked))!!
        val entered = CompletableDeferred<Unit>()
        val release = java.util.concurrent.CountDownLatch(1)
        val job = batch.launchIn(this) { held ->
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                assertSame(native, held.single().native)
                entered.complete(Unit)
                assertTrue(release.await(5, java.util.concurrent.TimeUnit.SECONDS))
                assertSame(native, held.single().native)
            }
        }
        entered.await()
        try {
            job.cancel()
            picked.retire()
            assertTrue(dropped.isEmpty())
        } finally {
            release.countDown()
        }
        job.join()
        assertEquals(listOf(native), dropped)
    }

    @Test
    fun swipePopupOwnsExactShownOfferUntilDispatchBorrowsOrDismissDisposes() {
        val dropped = mutableListOf<Any>()
        val popup = PocketGallerySwipeOwner<Any>()
        val host = Any()
        val old = Any()
        val a = Any()
        val first = listOf(PocketGalleryPicked(row(), a) { dropped += it })
        popup.hold(old, host, first)
        assertSame(old, popup.shownBy(host))
        assertNull(popup.shownBy(Any()))
        popup.retire(Any())
        assertTrue(dropped.isEmpty())
        lateinit var batch: PocketGalleryPickBatch<Any>
        popup.dispatch(old) {
            // Actual menu/alert dismissal happens before the worker starts.
            popup.retire(old)
            batch = PocketGalleryPickBatch.borrow(first)!!
            assertSame(a, batch.rows.single().native)
        }
        assertNull(popup.shown)
        assertNull(PocketGalleryPickBatch.borrow(first))
        assertTrue(dropped.isEmpty())
        batch.close()
        assertEquals(listOf(a), dropped)

        val shown = Any()
        val b = Any()
        popup.hold(shown, host, listOf(PocketGalleryPicked(row(), b) { dropped += it }))
        popup.retire(old)
        assertSame(shown, popup.shown)
        popup.retire(shown)
        popup.clear()
        assertEquals(listOf(a, b), dropped)
    }

    @Test
    fun actualGalleryDispatchBorrowsAllFiveNativeWorkersBeforeRetiringTheirUi() {
        val base = "src/main/java/hex/vncvltvred/menrva/mini"
        val vm = java.io.File("$base/PocketViewModel.kt").readText()
        val screen = java.io.File("$base/PocketGalleryScreen.kt").readText()
        val menus = java.io.File("$base/PocketMenus.kt").readText()
        for (action in listOf("previewGalleryArtworks", "shareArtworks", "deleteArtworks", "duplicateArtworks", "stackArtworks")) {
            val body = vm.substringAfter("internal fun $action(").substringBefore("\n    }")
            assertTrue(action, body.contains("PocketGalleryPickBatch.borrow("))
            assertTrue(action, body.contains("batch.launchIn(viewModelScope)"))
        }
        assertTrue(vm.contains("pending.getAndSet(null)?.destroy()"))
        assertTrue(screen.contains("DisposableEffect(selection) { onDispose { selection.clear() } }"))
        assertTrue(screen.contains("vm.retireGallerySwipePopup(swipeHost)"))
        assertTrue(menus.contains("if (choose != null) choose(item)"))
        assertTrue(menus.contains("if (choose != null) choose(choice)"))
    }
}
