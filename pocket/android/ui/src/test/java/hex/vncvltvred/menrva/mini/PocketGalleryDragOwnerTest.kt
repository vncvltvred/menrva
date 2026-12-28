package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.runBlocking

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
        assertTrue(vm.contains("store.moveMobileGalleryDrag(source, left, right, target)"))
        assertTrue(vm.contains("store.putMobileGalleryDragOnto(source, aimed)"))
        assertTrue(vm.contains("PocketGalleryDragLeases.borrow(held, target)"))
        assertTrue(vm.contains("leases.launchIn(viewModelScope)"))
        assertTrue(vm.contains("pending.getAndSet(null)?.destroy()"))
        assertTrue(vm.contains("val review = row.borrow() ?: return false"))
        assertTrue(ui.contains("tints.take(offer)"))
        assertTrue(ui.contains("tints.clear(offer)"))
        assertTrue(ui.contains("d.retireNativeOwners()"))
        assertFalse(vm.contains("store.moveEntry("))
        assertFalse(vm.contains("store.putOnto("))
    }

    @Test
    fun repeatedCancelledDragsAndRetiredTintsDisposeEachOwnerOnce() {
        val dropped = mutableListOf<Any>()
        val tints = PocketGalleryTintSlot<PocketGalleryReceipt<Any>> { it.retire() }
        val expected = mutableListOf<Any>()
        repeat(100) {
            val held = Any()
            val aim = Any()
            val source = PocketGalleryReceipt(held) { dropped += it }
            val tint = PocketGalleryReceipt(aim) { dropped += it }
            tints.show(tint)
            tints.clear(tint)
            source.retire()
            tints.clear(tint)
            source.retire()
            expected += aim
            expected += held
        }
        assertEquals(expected, dropped)
        assertNull(tints.current)
    }

    @Test
    fun onlyExactCurrentTintCanTransferIntoSpringAndOldCleanupCannotRetireIt() {
        val dropped = mutableListOf<Any>()
        val tints = PocketGalleryTintSlot<PocketGalleryReceipt<Any>> { it.retire() }
        val a = Any()
        val b = Any()
        val first = PocketGalleryReceipt(a) { dropped += it }
        val second = PocketGalleryReceipt(b) { dropped += it }
        tints.show(first)
        tints.show(second)
        assertEquals(listOf(a), dropped)
        tints.clear(first)
        assertSame(second, tints.current)
        assertNull(tints.take(first))
        val sprung = tints.take(second)!!
        assertSame(second, sprung)
        tints.clear(second)
        assertNull(tints.current)
        assertEquals(listOf(a), dropped)
        sprung.retire()
        assertEquals(listOf(a, b), dropped)
    }

    @Test
    fun acceptedDropKeepsHeldAndSprungRowsThroughCancellationAndBlockingNativeWork() = runBlocking<Unit> {
        val dropped = java.util.Collections.synchronizedList(mutableListOf<Any>())
        val a = Any()
        val b = Any()
        val held = PocketGalleryReceipt(a) { dropped += it }
        val sprung = PocketGalleryReceipt(b) { dropped += it }
        val leases = PocketGalleryDragLeases.borrow(held, sprung)!!
        val entered = CompletableDeferred<Unit>()
        val release = java.util.concurrent.CountDownLatch(1)
        val job = leases.launchIn(this) { source, target ->
            kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                assertSame(a, source)
                assertSame(b, target)
                entered.complete(Unit)
                assertTrue(release.await(5, java.util.concurrent.TimeUnit.SECONDS))
                assertSame(a, source)
                assertSame(b, target)
            }
        }
        entered.await()
        try {
            job.cancel()
            held.retire()
            sprung.retire()
            assertNull(PocketGalleryDragLeases.borrow(held, sprung))
            assertTrue(dropped.isEmpty())
        } finally {
            release.countDown()
        }
        job.join()
        assertEquals(listOf(a, b), dropped.toList())
        leases.close()
        assertEquals(listOf(a, b), dropped.toList())
    }

    @Test
    fun missingTargetRejectsWholeDropAndCancellationBeforeEntryStillRetiresSource() = runBlocking<Unit> {
        val dropped = mutableListOf<Any>()
        val a = Any()
        val b = Any()
        val held = PocketGalleryReceipt(a) { dropped += it }
        val target = PocketGalleryReceipt(b) { dropped += it }
        target.retire()
        assertNull(PocketGalleryDragLeases.borrow(held, target))
        assertEquals(listOf(b), dropped)
        val leases = PocketGalleryDragLeases.borrow(held, null)!!
        val scope = CoroutineScope(Job().apply { cancel() })
        val job = leases.launchIn(scope) { _, _ -> error("cancelled drop must not start") }
        held.retire()
        job.join()
        assertEquals(listOf(b, a), dropped)
    }

    @Test
    fun nativeSpringCheckRetainsItsBorrowAfterPointerRetiresTint() {
        val dropped = mutableListOf<Any>()
        val native = Any()
        val receipt = PocketGalleryReceipt(native) { dropped += it }
        val tints = PocketGalleryTintSlot<PocketGalleryReceipt<Any>> { it.retire() }
        tints.show(receipt)
        val read = receipt.borrow()!!
        tints.clear(receipt)
        assertNull(tints.take(receipt))
        assertNull(receipt.borrow())
        assertSame(native, read.native)
        assertTrue(dropped.isEmpty())
        read.close()
        assertEquals(listOf(native), dropped)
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
