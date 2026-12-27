package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.core.TextAlignment
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Actions › Add's first card: what each row asks the phone for, where the camera writes, and the text it adds. */
class PocketActionsAddTest {
    @Test
    fun eachRowAsksForItsOwnPickerOrTheCamera() {
        assertEquals(listOf("Insert a file", "Insert a photo", "Take a photo", "Add text"), ADD_ROWS.map { it.first })
        assertEquals(AddAsk.Document, addAsk("Insert a file"))
        // the round button in the header goes by the same name: the photo picker too
        assertEquals(AddAsk.Photos, addAsk("Insert a photo"))
        assertEquals(AddAsk.Camera, addAsk("Take a photo"))
        assertEquals(AddAsk.Text, addAsk("Add text"))
        assertEquals("each its own", ADD_ROWS.size, ADD_ROWS.map { it.second }.toSet().size)
        assertNull(addAsk("Paste"))
        // the document picker offers pictures and videos (a video's frames come in as frames)
        assertEquals(listOf("image/*", "video/*"), ADD_FILE_TYPES)
    }

    @Test
    fun eachCameraRequestUsesItsOwnFileOutsideTheShareFolder() {
        val cache = java.nio.file.Files.createTempDirectory("mini-camera-").toFile()
        try {
            val previous = File(cache, "shared/camera/photo.jpg").also {
                it.parentFile!!.mkdirs()
                it.writeText("previous artwork")
            }
            val first = hex.vncvltvred.menrva.ui.CameraTempCapture.reserve(cache)
            val second = hex.vncvltvred.menrva.ui.CameraTempCapture.reserve(cache)
            assertTrue(first.file.relativeTo(cache).invariantSeparatorsPath.startsWith("camera-captures/"))
            assertTrue(second.file.relativeTo(cache).invariantSeparatorsPath.startsWith("camera-captures/"))
            org.junit.Assert.assertNotEquals(first.file, second.file)
            first.file.writeText("captured")
            first.release()
            second.release()
            assertEquals("previous artwork", previous.readText())
            // Both providers retain their ordinary paths and expose the isolated cache.
            val paths = File("src/main/res/xml/pocket_share_paths.xml").readText()
            assertTrue(paths, paths.contains("path=\"shared/\"") && paths.contains("path=\"camera-captures/\""))
            val manifest = File("src/main/AndroidManifest.xml").readText()
            assertTrue("the provider's authority", manifest.contains("\${applicationId}.minishare"))
        } finally {
            cache.deleteRecursively()
        }
    }

    @Test
    fun aVideoIsKnownByItsTypeOrNameAndGivesFramesAtTheRate() {
        assertTrue(isVideo("video/mp4", null))
        assertTrue(isVideo("VIDEO/quicktime", "x"))
        assertTrue(isVideo(null, "clip.MOV"))
        assertTrue(isVideo("application/octet-stream", "walk.mp4"))
        assertFalse(isVideo("image/gif", "dance.gif"))
        assertFalse(isVideo("image/png", "photo.png"))
        assertFalse(isVideo(null, null))
        // two seconds at 15 a second: 30 frames, 1/15 s apart from the start
        val times = videoFrameTimes(2000L, 15)
        assertEquals(30, times.size)
        assertEquals(0L, times.first())
        assertEquals(66_666L, times[1])
        assertEquals(29 * 1_000_000L / 15, times.last())
        // a very short or unknown length still gives its first frame
        assertEquals(listOf(0L), videoFrameTimes(0L, 15))
        assertEquals(listOf(0L), videoFrameTimes(-5L, 24))
        // a long one stops at the most (an hour at 60 a second)
        assertEquals(VIDEO_MOST_FRAMES, videoFrameTimes(3_600_000L, 60).size)
        // a rate out of range is kept within 1..60
        assertEquals(3, videoFrameTimes(3000L, 0).size)
        assertEquals(60, videoFrameTimes(1000L, 500).size)
        assertEquals(15, VIDEO_FPS)
    }

    @Test
    fun newTextIsSmallerOnThePhoneAsMeasured() {
        // the tablet's 64-point letters and 488.4-point box, made the phone's 40.6 and 310 (shot 63)
        assertEquals(40.6f, 64f * NEW_TEXT_SCALE, 0.1f)
        assertEquals(310f, 488.448f * NEW_TEXT_SCALE, 0.5f)
    }

    @Test
    fun aGifIsKnownByItsTypeOrName() {
        assertTrue(isGif("image/gif", null))
        assertTrue(isGif(null, "dance.GIF"))
        assertFalse(isGif("image/png", "photo.png"))
        assertFalse(isGif(null, null))
        // read smaller than a new artwork's picture: it is fitted to the canvas
        assertTrue(INSERT_MOST_SIDE in 1..PICTURE_MOST_SIDE)
    }

    @Test
    fun newTextIsAMediumSansInTheColourInUse() {
        val faces = listOf(Triple("Regular", 400, false), Triple("Medium Italic", 500, true), Triple("Medium", 500, false), Triple("Bold", 700, false))
        assertEquals("Medium", mediumStyle(faces))
        // the upright one nearest 500, or any when none is upright
        assertEquals("Bold", mediumStyle(listOf(Triple("Black", 900, false), Triple("Bold", 700, false))))
        assertEquals("Italic", mediumStyle(listOf(Triple("Italic", 400, true))))
        assertEquals("Medium", mediumStyle(emptyList()))
        val t = newTextInfo(listOf(1f, 0.5f, 0.25f), "Medium")
        assertEquals("Text", t.text)
        assertEquals("sans-serif", t.font)
        assertEquals("Medium", t.style)
        assertEquals(TextAlignment.CENTER, t.align)
        assertEquals(listOf(1f, 0.5f, 0.25f), listOf(t.r, t.g, t.b))
        assertEquals(1f, t.opacity, 0f)
        // sized by the core for the screen
        assertEquals(0f, t.size, 0f)
        assertEquals(listOf(0f, 0f, 0f), newTextInfo(emptyList(), "Medium").let { listOf(it.r, it.g, it.b) })
    }
}
