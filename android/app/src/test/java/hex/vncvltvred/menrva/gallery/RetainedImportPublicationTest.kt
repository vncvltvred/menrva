package hex.vncvltvred.menrva.gallery

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class RetainedImportPublicationTest {
    private class Manifest {
        var released = 0
    }

    @Test
    fun firstManifestReplacementIsRefusedInsteadOfRecapturingTheSameDirectory() {
        val a = Manifest()
        val b = Manifest()
        var current = a
        var captures = 0
        val owner = RetainedImportPublication(
            capture = { captures++; current },
            current = { it === current },
            release = { it.released++ },
        )
        assertSame(a, owner.review())
        current = b
        assertFalse(owner.confirm())
        assertNull(owner.review())
        assertNull(owner.take())
        assertEquals(1, captures)
        owner.close()
        owner.close()
        assertEquals(1, a.released)
        assertEquals(0, b.released)
    }

    @Test
    fun actualConfirmedReceiptTransfersOnceAndIncompletePackageCannotAutoOpen() {
        val a = Manifest()
        var captures = 0
        val accepted = RetainedImportPublication(
            capture = { captures++; a },
            current = { true },
            release = { it.released++ },
        )
        assertSame(a, accepted.review())
        assertTrue(accepted.confirm())
        assertSame(a, accepted.take())
        assertNull(accepted.take())
        assertFalse(accepted.confirm())
        accepted.close()
        assertEquals(1, captures)
        assertEquals(0, a.released)
        // The new owner closes its transferred native receipt.
        a.released++

        val b = Manifest()
        val incomplete = RetainedImportPublication(capture = { b }, current = { true }, release = { it.released++ })
        assertSame(b, incomplete.review())
        assertNull(incomplete.take())
        incomplete.close()
        assertEquals(1, b.released)
    }

    @Test
    fun unsuccessfulReviewDoesNotBecomeAnUnrelatedLaterDocument() {
        val a = Manifest()
        var current: Manifest? = null
        var captures = 0
        val owner = RetainedImportPublication(
            capture = { captures++; current },
            current = { it === current },
            release = { it.released++ },
        )
        assertNull(owner.review())
        current = a
        assertFalse(owner.confirm())
        assertNull(owner.take())
        owner.close()
        assertEquals(1, captures)
        assertEquals(0, a.released)
    }

    @Test
    fun actualPackageBorrowConfirmTransferAndOpenUseOneReviewedManifest() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val store = File("$base/gallery/ArtworkStore.kt").readText()
        val vm = File("$base/canvas/CanvasViewModel.kt").readText()
        val pack = vm.substringAfter("private fun importPackage(").substringBefore("The open artwork as a layered package")
        val open = vm.substringAfter("private suspend fun openImported(").substringBefore("\n    }")
        assertTrue(pack.contains("val published = reservation.reviewPublished()"))
        assertTrue(pack.contains("reservation.recordPublished()"))
        assertTrue(pack.contains("store.reviewedOpenCurrent(published)"))
        assertFalse(pack.contains("published.destroy()"))
        assertFalse(pack.contains("captureReservedImportOpen"))
        assertTrue(store.contains("capture = { core.captureReservedImportOpen(owner) }"))
        assertTrue(store.contains("publication.confirm()"))
        assertTrue(store.contains("publication.take()"))
        assertTrue(store.contains("publication.close()"))
        assertTrue(open.contains("store.reviewedOpenCurrent(review)"))
        assertTrue(open.contains("openArtwork(a, reviewed = review)"))
    }
}
