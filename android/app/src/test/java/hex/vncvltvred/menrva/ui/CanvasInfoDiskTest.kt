package hex.vncvltvred.menrva.ui

import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.attribute.BasicFileAttributes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CanvasInfoDiskTest {
    @Test
    fun countsNestedOwnedFilesOnlyAndRefusesIncompleteOrCancelledWalk() {
        val work = Files.createTempDirectory("canvas-info-disk-")
        val root = Files.createDirectory(work.resolve("art"))
        val nested = Files.createDirectory(root.resolve("frames"))
        val outside = Files.createDirectory(work.resolve("outside"))
        val foreign = root.resolve("foreign")
        val cycle = nested.resolve("cycle")
        try {
            Files.write(root.resolve("artwork.json"), ByteArray(123))
            Files.write(nested.resolve("frame.png"), ByteArray(17))
            Files.write(root.resolve(".kept"), ByteArray(3))
            Files.write(outside.resolve("unrelated"), ByteArray(1000))
            Files.createSymbolicLink(foreign, outside)
            Files.createSymbolicLink(cycle, root)
            val read = CanvasInfoDiskRequest(root.toString())
            assertEquals(143L, checkNotNull(read.measure()))
            assertNull(read.measure(entryLimit = 2))
            assertNull(read.measure(depthLimit = 1))
            var checks = 0
            assertNull(read.measure { ++checks < 4 })
            read.cancel()
            assertNull(read.measure())
            assertFalse(read.accepts(true))
            assertNull(CanvasInfoDiskRequest(foreign.toString()).measure())
            assertNull(CanvasInfoDiskRequest(work.resolve("missing").toString()).measure())
        } finally {
            Files.deleteIfExists(cycle)
            Files.deleteIfExists(foreign)
            work.toFile().deleteRecursively()
        }
    }

    @Test
    fun changedRootAndOldStatisticsAppearanceCannotPublish() {
        val work = Files.createTempDirectory("canvas-info-disk-owner-")
        val root = Files.createDirectory(work.resolve("art"))
        val moved = work.resolve("old")
        try {
            Files.write(root.resolve("a"), ByteArray(12))
            val oldKey = Files.readAttributes(root, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS).fileKey()
            org.junit.Assert.assertNotNull(oldKey)
            val read = CanvasInfoDiskRequest(root.toString())
            var checks = 0
            assertNull(read.measure {
                if (++checks == 3) {
                    Files.move(root, moved)
                    Files.createDirectory(root)
                    Files.write(root.resolve("b"), ByteArray(99))
                }
                true
            })
            assertTrue(Files.exists(moved.resolve("a")))
            assertEquals(99L, checkNotNull(CanvasInfoDiskRequest(root.toString()).measure()))

            val shown = CanvasInfoDiskState(root.toString())
            assertNull(shown.request)
            assertNull(shown.bytes)
            shown.select(true)
            val first = checkNotNull(shown.request)
            assertFalse(shown.publish(first, 12L, owns = false))
            assertTrue(shown.publish(first, 12L, owns = true))
            assertEquals(12L, checkNotNull(shown.bytes))
            shown.select(true)
            assertTrue(shown.request === first) // ordinary recomposition doesn't create work
            shown.select(false)
            assertFalse(first.accepts(true))
            assertNull(shown.bytes)
            shown.select(true)
            val next = checkNotNull(shown.request)
            assertFalse(shown.publish(first, 12L, owns = true))
            assertNull(shown.bytes)
            assertTrue(shown.publish(next, 99L, owns = true))
            assertEquals(99L, checkNotNull(shown.bytes))
        } finally {
            work.toFile().deleteRecursively()
        }
    }
}
