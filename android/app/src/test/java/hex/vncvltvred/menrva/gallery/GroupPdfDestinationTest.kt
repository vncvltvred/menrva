package hex.vncvltvred.menrva.gallery

import java.io.File
import java.nio.file.Files
import java.nio.file.SecureDirectoryStream
import java.util.UUID
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class GroupPdfDestinationTest {
    @get:Rule val temporary = TemporaryFolder()

    @Test fun publicFileOnlyRetirementLeavesOtherFilesAndRefusesUncertainLeaf() {
        val folder = temporary.newFolder()
        val file = File(folder, "Study.pdf").also { it.writeText("original") }
        val sentinel = File(folder, "other").also { it.writeText("not ours") }
        val owner = GalleryFileRetirement.capture(file)
        val secure = Files.newDirectoryStream(folder.toPath()).use { it is SecureDirectoryStream<*> }
        if (secure && owner != null) {
            assertTrue(owner.delete { true })
            assertFalse(file.exists())
        } else {
            assertFalse(owner?.delete { true } ?: false)
            assertEquals("original", file.readText())
        }
        assertEquals("not ours", sentinel.readText())

        val second = File(folder, "another.pdf").also { it.writeText("original") }
        val secondOwner = GalleryFileRetirement.capture(second)
        assertTrue(second.renameTo(File(folder, "old.pdf")))
        assertTrue(second.mkdir())
        assertFalse(secondOwner?.delete { true } ?: false)
        assertTrue(second.isDirectory)
        assertEquals("original", File(folder, "old.pdf").readText())
    }

    @Test fun retirementCannotDeleteThroughAReplacedDirectoryEvenWithTheSameLeafInode() {
        val root = temporary.newFolder()
        val folder = File(root, "owned").also { assertTrue(it.mkdir()) }
        val leaf = File(folder, "Study.pdf").also { it.writeText("original") }
        val owner = GalleryFileRetirement.capture(leaf)
        val moved = File(root, "moved")
        assertTrue(folder.renameTo(moved))
        assertTrue(folder.mkdir())
        val original = File(moved, "Study.pdf")
        Files.createLink(leaf.toPath(), original.toPath())
        assertFalse(owner?.delete { true } ?: false)
        assertEquals("original", leaf.readText())
        assertEquals("original", original.readText())
    }

    @Test fun retirementChecksCallerOwnershipAgainAndPreservesSymlinkTarget() {
        val folder = temporary.newFolder()
        val file = File(folder, "Study.pdf").also { it.writeText("original") }
        val owner = GalleryFileRetirement.capture(file)
        var checks = 0
        assertFalse(owner?.delete { ++checks == 1 } ?: false)
        assertEquals("original", file.readText())
        val original = File(folder, "original.pdf")
        assertTrue(file.renameTo(original))
        Files.createSymbolicLink(file.toPath(), original.toPath())
        assertFalse(owner?.delete { true } ?: false)
        assertTrue(Files.isSymbolicLink(file.toPath()))
        assertEquals("original", original.readText())
    }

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
