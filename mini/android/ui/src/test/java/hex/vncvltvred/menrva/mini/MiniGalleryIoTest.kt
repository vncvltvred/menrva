package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The gallery's Import, Share and Delete, as the phone names and lays them out. */
class MiniGalleryIoTest {
    @Test
    fun sharedFilesAreNamedAsThePhoneNamesThem() {
        // the artwork's name with spaces as underscores: "Untitled Artwork" goes as Untitled_Artwork
        assertEquals("Untitled_Artwork", sharedArtworkName("Untitled Artwork"))
        assertEquals("Untitled_Artwork", sharedArtworkName("  "))
        assertEquals("Sky_at_dusk", sharedArtworkName("Sky at dusk/"))
        assertEquals(listOf("ProCraft", "PSD", "PDF", "JPEG", "PNG", "TIFF"), GALLERY_SHARE_FORMATS)
        assertEquals(listOf("Menrva", "PSD", "PDF", "JPEG", "PNG", "TIFF"),
            GALLERY_SHARE_FORMATS.map { hex.vncvltvred.menrva.brandFormatLabel(it) })
        assertEquals(listOf("procraft", "psd", "pdf", "jpg", "png", "tiff"), GALLERY_SHARE_FORMATS.map(::shareExtension))
        // two artworks of one name don't overwrite each other
        val first = freeName("Untitled_Artwork", "png", emptySet())
        assertEquals("Untitled_Artwork.png", first)
        assertEquals("Untitled_Artwork-2.png", freeName("Untitled_Artwork", "png", setOf(first)))
    }

    @Test
    fun optionalPackagePreviewUsesTheBoundedNativeWriterAfterSave() {
        val source = java.io.File("src/main/java/hex/vncvltvred/menrva/mini/MiniGalleryIo.kt").readText()
        val route = source.substringAfter("fun importPackage(").substringBefore("}.getOrDefault(false)")
        assertTrue(route.contains("it.save(dir)"))
        assertTrue(route.indexOf("runCatching { keepPackageThumbnail(source.path, dir) }") > route.indexOf("it.save(dir)"))
        assertFalse(route.contains("ZipFile("))
        assertFalse(route.contains("outputStream("))
    }

    @Test
    fun picturesAndPackagesAreToldApart() {
        assertTrue(isPictureFile("photo.JPG", null))
        assertTrue(isPictureFile(null, "image/png"))
        assertFalse(isPictureFile("art.procraft", "application/zip"))
        assertFalse(isPictureFile(null, null))
    }

    @Test
    fun layeredPsdsAreToldApartFromPictures() {
        val psd = "8BPS".toByteArray(Charsets.ISO_8859_1)
        // by its first bytes, even when its type says picture
        assertEquals(ImportKind.Psd, importKind("art.psd", "image/vnd.adobe.photoshop", psd))
        assertEquals(ImportKind.Psd, importKind(null, null, psd + byteArrayOf(0, 1)))
        // by its name only when the bytes couldn't be read
        assertEquals(ImportKind.Psd, importKind("big.PSB", null, null))
        assertEquals(ImportKind.Package, importKind("not.psd", null, byteArrayOf(80, 75, 3, 4)))
        assertEquals(ImportKind.Picture, importKind("photo.png", "image/png", byteArrayOf(-119, 80, 78, 71)))
        assertEquals(ImportKind.Package, importKind("art.procraft", "application/zip", byteArrayOf(80, 75, 3, 4)))
        assertEquals(ImportKind.Package, importKind(null, null, byteArrayOf(56, 66)))
    }

    @Test
    fun galleryDecodingPreservesSmallImagesAndSamplesLargePackagePreviews() {
        assertEquals(1, galleryThumbnailSample(512, 384, 512))
        assertEquals(1, galleryThumbnailSample(32, 1023, 512))
        assertEquals(2, galleryThumbnailSample(1024, 12, 512))
        assertEquals(16, galleryThumbnailSample(127, 8192, 512))
        assertEquals(4, galleryThumbnailSample(8192, 4096, 1920))
        assertEquals(1 shl 30, galleryThumbnailSample(Int.MAX_VALUE, 1, 1))
        assertEquals(null, galleryThumbnailSample(-1, 100, 512))
        assertEquals(null, galleryThumbnailSample(10, 0, 512))
        assertEquals(null, galleryThumbnailSample(10, 10, 0))
    }

    @Test
    fun earlierCopyFromOneSwipedArtworkHasItsOwnConfirmationAndNoSwap() {
        val base = "src/main/java/hex/vncvltvred/menrva/mini"
        val gallery = java.io.File("$base/MiniGalleryScreen.kt").readText()
        assertTrue(gallery.contains("onEarlier = if (item.isStack || selecting || vm.earlierCopyBusy) null"))
        assertTrue(gallery.contains("vm.askEarlierCopy(item)"))
        assertTrue(gallery.contains("listOfNotNull(onEarlier?.let { tr(\"Earlier copy\") to it })"))
        val vm = java.io.File("$base/MiniViewModel.kt").readText()
        val owner = vm.substringAfter("private fun canCopyEarlier(").substringBefore("fun duplicateArtworks(")
        assertTrue(owner.contains("val owner = galleryRowsOwner"))
        assertTrue(owner.contains("ownsGalleryRow(owner, item)"))
        assertTrue(owner.contains("store.captureMobileEarlierCopy(artwork)"))
        assertTrue(owner.contains("onAct = { copyEarlierVersion(owner, item, review) }"))
        assertTrue(owner.contains("store.copyMobileEarlierVersion(review)"))
        assertFalse(owner.contains("restorePreviousVersion("))
        // Four compact buttons fit in the old three-button extent.
        val last = GalleryPress.MenuTop.value - 15f + 3 * 33f + 31f
        val old = GalleryPress.MenuTop.value + 2 * GalleryPress.MenuPitch.value + GalleryPress.MenuButton.value
        assertTrue(last <= old)
    }

    @Test
    fun theDeleteAlertIsTheMeasuredOne() {
        // two stacked capsules 288 × 49 at x 51, y 434 and 494, as for a palette
        val m = MenuSize
        assertEquals(51f, ((390 - m.AlertWidth.value) / 2 + (m.AlertWidth.value - m.AlertButtonWidth.value) / 2), 0.5f)
        assertEquals(434f, (844 - m.AlertHeight.value) / 2 + m.AlertButtonsTop.value, 0.75f)
        assertEquals(494f, (844 - m.AlertHeight.value) / 2 + m.AlertButtonsTop.value + m.AlertButtonPitch.value, 0.75f)
    }
}
