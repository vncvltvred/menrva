package hex.vncvltvred.menrva.gallery

import java.io.File
import java.util.UUID
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class GroupPdfDestinationTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test fun repeatedGroupNamesAndCollisionsNeverReuseAnOwnedDirectory() {
        val root = temporary.newFolder()
        val occupied = UUID.randomUUID()
        val firstId = UUID.randomUUID()
        val secondId = UUID.randomUUID()
        val collision = File(root, "group-pdf-$occupied")
        assertTrue(collision.mkdir())
        File(collision, "sentinel").writeText("not ours")
        val ids = listOf(occupied, firstId).iterator()
        val a = checkNotNull(reserveGroupPdfDirectory(root) { ids.next() })
        val b = checkNotNull(reserveGroupPdfDirectory(root) { secondId })
        val first = File(a, "Study.pdf").also { it.writeText("first owner") }
        val second = File(b, "Study.pdf").also { it.writeText("second owner") }
        assertNotEquals(first.path, second.path)
        assertEquals("first owner", first.readText())
        assertEquals("second owner", second.readText())
        assertEquals("not ours", File(collision, "sentinel").readText())
        assertNull(reserveGroupPdfDirectory(root) { occupied })
        assertEquals("not ours", File(collision, "sentinel").readText())
    }
}
