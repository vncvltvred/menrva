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
        val origin = image.indexOf("if (camera != null && session !== camera.origin) return@runCatching false")
        val mutation = image.indexOf("paletteStore.addFromArgb(pixels)")
        val settlement = image.indexOf("settlePalettePicture(added, camera == null || ownsCameraCapture(camera), ::refreshPalettes)")
        assertTrue(origin >= 0 && mutation > origin && settlement > mutation)
        val camera = source.substringAfter("internal fun cameraResult(").substringBefore("private suspend fun insertPictureNow(")
        assertTrue(camera.contains("if (!taken || !ownsCameraCapture(request))"))
        assertTrue(camera.contains("paletteFromImageNow(uri, request)"))
        assertTrue(camera.contains("reading.invokeOnCompletion { request.temp.release() }"))
    }

}
