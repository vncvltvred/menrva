package hex.vncvltvred.menrva.gallery

import hex.vncvltvred.menrva.tr
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

class ArtworkTitleTest {
    @Test fun generatedAndAuthoredTwinsUseDifferentDisplayProjectionOnly() {
        val raw = "未命名作品"
        val authored = Artwork(File("/authored"), raw, 8, 8, 1L)
        val generated = authored.copy(dir = File("/generated"), generatedUntitled = true)
        assertEquals(raw, generated.name)
        assertEquals(raw, authored.name)
        assertEquals(tr("Untitled Artwork"), generated.displayName)
        assertEquals(raw, authored.displayName)
        assertEquals(raw, Stack(File("/stack"), raw, listOf(generated)).displayName)
    }
}
