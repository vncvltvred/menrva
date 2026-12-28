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
        assertTrue(start.indexOf("val destination = creationDestination()") < start.indexOf("start(then, failed)"))
        assertTrue(start.contains("reserveNewSession(destination, make)"))
        assertTrue(start.contains("destination.destroy()"))
        assertTrue(vm.contains("startNew(then = { timeLapse.setSettings("))
        assertTrue(vm.contains("fun newCanvas(screenWidth: Int, screenHeight: Int) = startNew"))
        assertTrue(vm.contains("fun newKindCanvas(kind: String, screenWidth: Int, screenHeight: Int) = startNew"))
        assertTrue(vm.contains("fun newCanvas(preset: CanvasPreset) = startNew"))
        assertTrue(vm.contains("fun importPhoto(uri: android.net.Uri) = startNew"))
        val batch = vm.substringAfter("fun importFiles(").substringBefore("private class BroughtIn")
        assertTrue(batch.indexOf("val destination = creationDestination()") < batch.indexOf("viewModelScope.launch"))
        assertTrue(batch.contains("importFilesCaptured(context, uris, from, said, destination)"))
        assertTrue(batch.contains("bringIn(context, uri, destination)"))
        assertTrue(batch.contains("destination?.destroy()"))
        val bringIn = vm.substringAfter("private fun bringIn(").substringBefore("fun importBrushFile(")
        assertTrue(bringIn.contains("store.reserveNewArtwork(owner)"))
        assertTrue(bringIn.indexOf("FileKind.Palette") < bringIn.indexOf("store.reserveNewArtwork(owner)"))
        assertFalse(vm.contains("store.newFolder("))
        assertFalse(bringIn.contains("openStack"))
    }
}
