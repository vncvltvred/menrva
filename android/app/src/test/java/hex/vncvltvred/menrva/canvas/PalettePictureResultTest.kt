package hex.vncvltvred.menrva.canvas

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PalettePictureResultTest {
    @Test
    fun committedGlobalPaletteReconcilesEvenAfterCameraOriginIsGone() {
        for (owns in listOf(true, false)) {
            val visible = mutableListOf<String>()
            val kept = listOf("new camera palette")
            var refreshed = 0
            var unread = 0
            settlePalettePicture(added = true, ownsFailure = owns, refresh = {
                refreshed++
                visible.clear()
                visible.addAll(kept)
            }, unread = { unread++ })
            assertEquals(kept, visible)
            assertEquals(1, refreshed)
            assertEquals(0, unread)
        }
    }

    @Test
    fun failedPictureOnlyReportsToTheOriginAndDoesNotRefreshOrRetry() {
        for (owns in listOf(true, false)) {
            var refreshed = 0
            var unread = 0
            settlePalettePicture(added = false, ownsFailure = owns, refresh = { refreshed++ }, unread = { unread++ })
            assertEquals(0, refreshed)
            assertEquals(if (owns) 1 else 0, unread)
        }
    }

    @Test
    fun actualCameraDecoderAdmissionAndCleanupStayOwnedWhileGlobalRefreshSettles() {
        val source = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val image = source.substringAfter("private suspend fun paletteFromImageNow(").substringBefore("private suspend fun importSwatches(")
        assertTrue(image.contains("paletteStore.cameraPicture(uri) { ownsCameraCapture(camera) }"))
        assertTrue(image.contains("if (ownsCameraCapture(camera)) when (read)"))
        val shared = File("src/main/java/hex/vncvltvred/menrva/gallery/InstallationPalettes.kt").readText()
        val prepared = shared.substringAfter("private suspend fun prepared(").substringBefore("private fun fileName(")
        val prepare = prepared.indexOf("withContext(Dispatchers.IO)")
        val origin = prepared.indexOf("if (!admit()) return@withLock PaletteRead.Unread", prepare)
        val mutation = prepared.indexOf("publication.change")
        val cleanup = prepared.indexOf("draft?.destroy()")
        assertTrue(prepare >= 0 && origin > prepare && mutation > origin && cleanup > mutation)
        val camera = source.substringAfter("internal fun cameraResult(").substringBefore("private suspend fun insertPictureNow(")
        assertTrue(camera.contains("if (!taken || !ownsCameraCapture(request))"))
        assertTrue(camera.contains("paletteFromImageNow(uri, request)"))
        assertTrue(camera.contains("reading.invokeOnCompletion { request.temp.release() }"))
    }

}
