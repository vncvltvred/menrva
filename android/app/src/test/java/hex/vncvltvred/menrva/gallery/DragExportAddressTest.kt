package hex.vncvltvred.menrva.gallery

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class DragExportAddressTest {
    private class Owner(val data: String) {
        var retired = 0
    }

    @Test
    fun sameNamedOffersNeverAliasAndRetirementOrExpirationCannotAcquireAnotherOwner() {
        var now = 0L
        val names = mapOf("PNG" to "Same title.png", "PSD" to "Same title.psd")
        val addresses = DragExportAddresses<Owner>({ it.retired++ }, { now }, "process", 2, 100L)
        val a = addresses.issue(names) { Owner("a-b/red") }
        val b = addresses.issue(names) { Owner("a_b/blue") }
        fun address(offer: DragExportAddresses.Offer<Owner>, format: String) =
            listOf("v2", offer.token, format, names.getValue(format))
        assertNotEquals(a.token, b.token)
        assertSame(a.value, addresses.resolve(address(a, "PNG"))?.value)
        assertSame(b.value, addresses.resolve(address(b, "PNG"))?.value)
        assertSame(a.value, addresses.resolve(address(a, "PSD"))?.value)
        assertNull(addresses.resolve(listOf("PNG", "a-b", "Same title.png")))
        assertNull(addresses.resolve(listOf("v2", a.token, "JPEG", "Same title.jpg")))
        assertNull(addresses.resolve(listOf("v2", a.token, "PNG", "different.png")))

        addresses.retire(a.token)
        assertEquals(1, a.value.retired)
        assertEquals(0, b.value.retired)
        assertNull(addresses.resolve(address(a, "PNG")))
        assertSame(b.value, addresses.resolve(address(b, "PNG"))?.value)
        val next = addresses.issue(names) { Owner("new red") }
        assertNotEquals(a.token, next.token)
        assertNull(addresses.resolve(address(a, "PNG")))
        now = 100
        assertSame(b.value, addresses.resolve(address(b, "PNG"))?.value)
        now = 101
        assertNull(addresses.resolve(address(b, "PNG")))
        assertEquals(1, b.value.retired)
        assertNull(addresses.resolve(address(next, "PNG")))
        assertEquals(1, next.value.retired)
    }

    @Test
    fun boundedBookRetiresOnlyOldOwnerAndNeverReusesItsToken() {
        val names = mapOf("PNG" to "Same title.png")
        val addresses = DragExportAddresses<Owner>({ it.retired++ }, { 0L }, "process", 1, 100L)
        val old = addresses.issue(names) { Owner("old") }
        val fresh = addresses.issue(names) { Owner("fresh") }
        assertEquals(1, old.value.retired)
        assertEquals(0, fresh.value.retired)
        assertNull(addresses.resolve(listOf("v2", old.token, "PNG", names.getValue("PNG"))))
        assertSame(fresh.value, addresses.resolve(listOf("v2", fresh.token, "PNG", names.getValue("PNG")))?.value)
        val restarted = DragExportAddresses<Owner>({ it.retired++ }, { 0L }, "different-process", 1, 100L)
        restarted.issue(names) { Owner("other process") }
        assertNull(restarted.resolve(listOf("v2", fresh.token, "PNG", names.getValue("PNG"))))
    }

    @Test
    fun actualProviderNeverReconstructsAGalleryPathOrUsesTimestampCache() {
        val base = "src/main/java/hex/vncvltvred/menrva/"
        val drag = File(base + "gallery/DragOut.kt").readText()
        val provider = drag.substringBefore("fun exportArtwork(")
        val owner = File(base + "gallery/DragExportOffers.kt").readText()
        val gallery = File(base + "ui/GalleryScreen.kt").readText()
        assertTrue(provider.contains("offers.resolve(uri.pathSegments)"))
        assertTrue(provider.contains("store.captureOpen(a)"))
        assertFalse(provider.contains("lastModified()"))
        assertFalse(provider.contains("segments[1]).canonicalFile"))
        assertTrue(owner.contains("store.stageDragExport(review, File(cached, \"source-\$token\"),"))
        assertTrue(owner.contains("exportArtwork(source, format, file"))
        assertTrue(owner.contains("snapshot?.destroy()"))
        assertTrue(owner.contains("Os.fstat(fd.fileDescriptor)"))
        assertTrue(gallery.contains("listing.owns(a)"))
        assertTrue(gallery.contains("if (!android.result)"))
    }
}
