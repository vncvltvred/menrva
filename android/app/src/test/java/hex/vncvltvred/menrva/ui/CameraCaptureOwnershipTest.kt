package hex.vncvltvred.menrva.ui

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CameraCaptureOwnershipTest {
    @Test
    fun cancelKeepsOrdinaryExportsAndLateResultCannotClaimNewRequest() {
        val cache = Files.createTempDirectory("camera-custody-").toFile()
        try {
            val previous = listOf("exports/camera.jpg", "exports/palette-camera.jpg", "shared/camera/photo.jpg").map { name ->
                File(cache, name).also { it.parentFile!!.mkdirs(); it.writeText(name) }
            }
            val owner = CameraCaptureCoordinator()
            val session = Any()
            val first = checkNotNull(owner.begin(cache, session, "/original", CameraPurpose.PrivateInsert))
            assertEquals(CameraPurpose.PrivateInsert, first.purpose)
            assertTrue(first.matches(session, "/original", true))
            assertFalse(first.matches(Any(), "/original", true))
            assertFalse(first.matches(session, "/other", true))
            assertFalse(first.matches(session, "/original", false))
            assertTrue(first.temp.file.relativeTo(cache).invariantSeparatorsPath.startsWith("camera-captures/"))
            assertFalse(first.temp.hasPicture())
            assertNull(owner.begin(cache, session, "/original", CameraPurpose.Palette))
            first.temp.file.writeText("photo canceled by camera")
            assertTrue(first.temp.hasPicture())
            assertTrue(owner.take(first)) // canceled result ends exactly that request
            first.temp.release()
            assertFalse(first.temp.file.exists())
            previous.forEach { assertEquals(it.relativeTo(cache).invariantSeparatorsPath, it.readText()) }

            val second = checkNotNull(owner.begin(cache, session, "/original", CameraPurpose.Palette))
            assertNotEquals(first.key, second.key)
            assertNotEquals(first.temp.file, second.temp.file)
            second.temp.file.writeText("another photo")
            assertFalse(owner.take(first))
            assertTrue(owner.pending === second)
            assertEquals("another photo", second.temp.file.readText())
            assertTrue(owner.take(second))
            assertFalse(owner.take(second))
            assertTrue(second.temp.hasPicture()) // owned through actual decoder completion
            second.temp.release()
            assertFalse(second.temp.file.exists())
        } finally {
            cache.deleteRecursively()
        }
    }

    @Test
    fun staleReplacedDirectoryAndLaunchedAbandonDoNotDeleteAnotherFile() {
        val cache = Files.createTempDirectory("camera-owner-").toFile()
        try {
            val owned = CameraTempCapture.reserve(cache)
            val dir = owned.file.parentFile!!
            val moved = File(dir.parentFile, "old-owned")
            org.junit.Assert.assertNotNull(Files.readAttributes(dir.toPath(), java.nio.file.attribute.BasicFileAttributes::class.java).fileKey())
            Files.move(dir.toPath(), moved.toPath())
            dir.mkdir()
            owned.file.writeText("foreign replacement")
            assertFalse(owned.hasPicture())
            owned.release()
            assertEquals("foreign replacement", owned.file.readText())

            val coordinator = CameraCaptureCoordinator()
            val fresh = checkNotNull(coordinator.begin(cache, Any(), "/art", CameraPurpose.Insert))
            coordinator.abandon()
            assertFalse(fresh.temp.file.exists()) // not yet handed to a camera
            val launched = checkNotNull(coordinator.begin(cache, Any(), "/art", CameraPurpose.Insert))
            assertTrue(launched.startOnce())
            assertFalse(launched.startOnce())
            coordinator.abandon()
            assertTrue(launched.temp.file.exists()) // an external writer might still have it
            assertNull(coordinator.pending)
            launched.temp.release() // fixture camera is finished
        } finally {
            cache.deleteRecursively()
        }
    }
}
