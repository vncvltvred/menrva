package hex.vncvltvred.menrva.mini

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketGalleryCreationDestinationTest {
    @Test
    fun everyArtworkCreationAndWholeImportBatchOwnOneCapturedNativeDestination() {
        val base = "src/main/java/hex/vncvltvred/menrva/mini"
        val vm = java.io.File("$base/PocketViewModel.kt").readText()
        val capture = vm.substringAfter("private fun creationDestination()").substringBefore("private fun reserveNewSession")
        assertTrue(capture.contains("store.captureNewArtworkDestination(openStack?.dir)"))
        val start = vm.substringAfter("private fun startNew(").substringBefore("/** The open artwork")
        assertTrue(start.indexOf("val destination = if (picked != null) picked.take() else creationDestination()") < start.indexOf("start(then, failed, settled"))
        assertTrue(start.contains("reserveNewSession(destination, make)"))
        assertTrue(start.contains("settled = { destination.destroy() }"))
        assertTrue(vm.contains("startNew(then = { timeLapse.setSettings("))
        assertTrue(vm.contains("fun newCanvas(screenWidth: Int, screenHeight: Int) = startNew"))
        assertTrue(vm.contains("fun newKindCanvas(kind: String, screenWidth: Int, screenHeight: Int) = startNew"))
        assertTrue(vm.contains("fun newCanvas(preset: CanvasPreset) = startNew"))
        assertTrue(vm.contains("fun importPhoto(uri: android.net.Uri) = importPhotoAt"))
        assertTrue(vm.substringAfter("private fun importPhotoAt(").substringBefore("fun importFiles(").contains("picked = picked"))
        val batch = vm.substringAfter("private fun importFilesAt(").substringBefore("private class BroughtIn")
        assertTrue(batch.indexOf("val destination = if (picked != null) picked.take() else creationDestination()") < batch.indexOf("viewModelScope.launch"))
        assertTrue(batch.contains("importFilesCaptured(context, uris, from, said, destination)"))
        assertTrue(batch.contains("bringIn(context, uri, destination) { work.ensureActive() }"))
        assertTrue(batch.contains("destination?.destroy()"))
        val bringIn = vm.substringAfter("private fun bringIn(").substringBefore("fun importBrushFile(")
        assertTrue(bringIn.contains("store.reserveNewArtworkForImport(owner)"))
        assertTrue(bringIn.indexOf("FileKind.Palette") < bringIn.indexOf("store.reserveNewArtworkForImport(owner)"))
        assertTrue(bringIn.contains("store.reservedNewArtworkPath(reservation)"))
        assertTrue(bringIn.contains("store.unpackReservedModelArtwork(reservation, zip.path)"))
        assertFalse(bringIn.contains("unpackModelArtwork(zip.path, dir)"))
        assertTrue(bringIn.contains("if (!ok) runCatching { store.discardNewArtworkReservation(reservation) }"))
        assertTrue(bringIn.contains("reservation.destroy()"))
        assertFalse(bringIn.contains("store.discard(dir)"))
        assertFalse(vm.contains("store.newFolder("))
        assertFalse(bringIn.contains("openStack"))
    }
}
