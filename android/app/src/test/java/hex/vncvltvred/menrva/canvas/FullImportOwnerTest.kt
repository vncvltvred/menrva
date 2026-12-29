package hex.vncvltvred.menrva.canvas

import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class FullImportOwnerTest {
    @Test
    fun filenameLookupOwnsAdmissionAndOldCardCannotCancelOrFinishFreshImport() {
        val owner = FullImportOwner<File>()
        val a = owner.claim()!!
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val worker = thread {
            entered.countDown()
            check(release.await(5, TimeUnit.SECONDS))
            a.progress = 0.8f
        }
        assertTrue(entered.await(5, TimeUnit.SECONDS))
        // Before any card or filename exists, B cannot launch its provider lookup.
        assertNull(owner.claim())
        assertTrue(owner.busy)
        release.countDown()
        worker.join()
        val aCard = a.startCard()
        a.made += File("accepted-a")
        a.progress = 1f
        assertTrue(owner.finish(a))

        val b = owner.claim()!!
        val bCard = b.startCard()
        b.made += File("pending-b")
        b.progress = 0.25f
        assertFalse(owner.cancel(a.identity, aCard))
        assertFalse(owner.finish(a))
        assertTrue(owner.ownsCard(b, bCard))
        assertEquals(0.25f, b.progress, 0f)
        assertTrue(owner.cancel(b.identity, bCard))
        assertTrue(b.cancelled)
        assertFalse(b.paletteAdmission.active())
        assertFalse(a.cancelled)
        assertTrue(a.paletteAdmission.active())
        assertEquals(listOf(File("accepted-a")), a.made)
        assertEquals(listOf(File("pending-b")), b.made)
        assertEquals(1f, a.progress, 0f)
        // No new operation while B still finishes or cleans up.
        assertNull(owner.claim())
        assertTrue(owner.finish(b))
        assertFalse(owner.busy)
    }

    @Test
    fun consecutiveCardsInOneBatchCannotShareAnOldCancelOrProgress() {
        val owner = FullImportOwner<File>()
        val batch = owner.claim()!!
        val first = batch.startCard()
        batch.progress = 1f
        batch.copyNoRoom = true
        batch.made += File("first-file")
        val next = batch.startCard()
        assertFalse(owner.ownsCard(batch, first))
        assertSame(next, batch.card)
        assertEquals(0f, batch.progress, 0f)
        assertFalse(batch.copyNoRoom)
        assertTrue(batch.made.isEmpty())
        assertFalse(owner.cancel(batch.identity, first))
        assertTrue(owner.cancel(batch.identity, next))
        assertTrue(batch.cancelled)
        assertTrue(owner.finish(batch))
    }

    @Test
    fun actualFullEntrypointsClaimBeforeMetadataAndCardsCarryExactCancel() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = File("$base/canvas/CanvasViewModel.kt").readText()
        val alert = File("$base/ui/AlertUi.kt").readText()
        val launch = vm.substringAfter("private fun launchImport(").substringBefore("private fun finishImport")
        assertTrue(launch.indexOf("importOwner.claim()") < launch.indexOf("viewModelScope.launch"))
        for (entry in listOf("fun importFile(", "private fun importFilesAt(", "fun importBrushes(")) {
            val body = vm.substringAfter(entry).substringBefore("\n    }")
            assertTrue(body.indexOf("launchImport") >= 0)
            assertTrue(body.indexOf("launchImport") < body.indexOf("withContext(Dispatchers.IO)"))
        }
        assertTrue(vm.contains("importOwner.cancel(shown.owner, shown.card)"))
        assertTrue(vm.contains("importOwner.ownsCard(operation, card)"))
        assertTrue(alert.contains("key(card[0])"))
        assertTrue(alert.contains("shown?.let(onCancel)"))
        assertFalse(vm.contains("private var importCancelled"))
        assertFalse(vm.contains("private val importMade"))
    }

    @Test
    fun fullImportCleanupAndOpeningUseTheOriginalNativeReservation() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = File("$base/canvas/CanvasViewModel.kt").readText()
        val store = File("$base/gallery/ArtworkStore.kt").readText()
        val launch = vm.substringAfter("private fun launchImport(").substringBefore("private fun finishImport")
        assertTrue(launch.indexOf("importOwner.claim()") < launch.indexOf("store.captureImportDestination(galleryDir)"))
        assertTrue(launch.indexOf("store.captureImportDestination(galleryDir)") < launch.indexOf("viewModelScope.launch"))
        val card = vm.substringAfter("private suspend fun withImportCard(").substringBefore("private suspend fun openImported(")
        assertTrue(card.contains("withContext(NonCancellable + Dispatchers.IO)"))
        assertTrue(card.contains("it.releaseReservation()"))
        assertTrue(card.contains("it.takePublication()"))
        assertFalse(card.contains("store.discard"))
        val codecs = vm.substringAfter("private suspend fun importOne(").substringBefore("private fun noRoom(fullBefore:")
        assertFalse(codecs.contains("store.discard(dir)"))
        assertFalse(codecs.contains("ArtworkFile.read("))
        assertTrue(vm.contains("reservation.unpackLegacy(zipFile)"))
        assertTrue(vm.contains("reservation.currentPath() != null"))
        assertTrue(store.contains("core.discardNewArtworkReservation(owner)"))
        assertTrue(store.contains("core.captureReservedImportOpen(owner)"))
        val open = vm.substringAfter("private suspend fun openImported(").substringBefore("\n    }")
        assertTrue(open.contains("store.reviewedArtwork(review)"))
        assertTrue(open.contains("openArtwork(a, reviewed = review)"))
        assertFalse(open.contains("absolutePath"))
    }
}
