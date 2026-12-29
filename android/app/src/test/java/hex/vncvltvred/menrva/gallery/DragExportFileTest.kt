package hex.vncvltvred.menrva.gallery

import android.app.Application
import android.os.ParcelFileDescriptor
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class DragExportFileTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test
    fun retainedDescriptorReadsItsOwnBytesAndReplacementLeafIsNotOpenedOrDeleted() {
        val redDir = temporary.newFolder("red")
        val blueDir = temporary.newFolder("blue")
        val red = File(redDir, "Same title.png").also { it.writeText("red!") }
        val blue = File(blueDir, "Same title.png").also { it.writeText("blue") }
        red.setLastModified(1_700_000_000_000L)
        blue.setLastModified(1_700_000_000_000L)
        val redOwner = checkNotNull(DragExportFile.capture(red))
        val blueOwner = checkNotNull(DragExportFile.capture(blue))
        val opened = checkNotNull(redOwner.open())
        val removed = File(temporary.root, "retired-red")
        check(red.renameTo(removed))
        red.writeText("new!")
        assertNull(redOwner.open())
        redOwner.abandon()
        assertEquals("new!", red.readText())
        ParcelFileDescriptor.AutoCloseInputStream(opened).use { assertEquals("red!", it.readBytes().decodeToString()) }
        ParcelFileDescriptor.AutoCloseInputStream(checkNotNull(blueOwner.open())).use {
            assertEquals("blue", it.readBytes().decodeToString())
        }
        blueOwner.abandon()
        assertFalse(blue.exists())
        assertEquals("red!", removed.readText())
    }
}
