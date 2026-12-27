package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.ui.CanvasInfoDiskState
import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketCanvasInfoDiskTest {
    @Test
    fun statisticsStartsOnlyOnItsOwnPageAndRetiresTheEarlierAppearance() {
        val root = Files.createTempDirectory("mini-statistics-").toFile()
        try {
            File(root, "artwork.json").writeBytes(ByteArray(17))
            val state = CanvasInfoDiskState(root.path)
            assertNull(state.request)
            state.select(true)
            val first = checkNotNull(state.request)
            assertEquals(17L, checkNotNull(first.measure()))
            state.select(false)
            assertFalse(state.publish(first, 17L, owns = true))
            File(root, "new").writeBytes(ByteArray(23))
            state.select(true)
            val second = checkNotNull(state.request)
            assertNull(state.bytes)
            assertTrue(state.publish(second, second.measure(), owns = true))
            assertEquals(40L, checkNotNull(state.bytes))
            val page = File("src/main/java/hex/vncvltvred/menrva/mini/PocketCanvasInfo.kt").readText()
            assertTrue(page.contains("statistics.select(next == InfoPage.Statistics)"))
            assertTrue(page.contains("if (page == InfoPage.Video) vm.lapseFacts() else null"))
            assertFalse(page.contains("walkTopDown()"))
        } finally {
            root.deleteRecursively()
        }
    }
}
