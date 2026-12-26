package hex.vncvltvred.menrva.canvas

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** Fault injection into the exact production replacement transaction, not a second algorithm. */
class SystemFolderReplacementTest {
    private val name = "Dragon.procraft"
    private val token = "8b93785a-5d65-4e1e-a7af-8fd9425a78a9"
    private val original = byteArrayOf(1, 2, 3, 4)
    private val source = byteArrayOf(11, 22, 33, 44, 55)
    private class ProcessStopped : Error()
    private class FakeFolder(val source: ByteArray) : ReplacementFolder<String> {
        data class Node(val id: String, var name: String, var bytes: ByteArray,
            val file: Boolean = true, val canRename: Boolean = true, var modified: Long = 11)
        val files = linkedMapOf<String, Node>()
        val deleted = mutableListOf<String>()
        var next = 1
        var renamed = 0
        var created = 0
        var revokeAfter: Int? = null
        var crashAfter: Int? = null
        var missingRename = setOf<Int>()
        var noSource = false
        var noDestination = false
        var shortCopy = false
        var closeFailure = false
        var corruptAfterPlacement = false
        var returnForeignCreate: String? = null
        var changeOnFill: String? = null
        var revoked = false

        fun add(name: String, bytes: ByteArray, file: Boolean = true, rename: Boolean = true): String {
            val id = "doc-${next++}"
            files[id] = Node(id, name, bytes.copyOf(), file, rename)
            return id
        }
        fun named(name: String): Node? = files.values.singleOrNull { it.name == name }
        fun marker(suffix: String) = files.values.singleOrNull { it.name.endsWith(suffix) }
        private fun reachable() { if (revoked) throw SecurityException("permission revoked") }
        private fun node(id: String) = files[id] ?: throw IOException("missing")
        override fun entries(): List<ReplacementItem<String>> {
            reachable()
            return files.values.map { ReplacementItem(it.id, it.name, it.bytes.size.toLong(), it.modified, it.file, it.canRename) }
        }
        override fun create(name: String): String? {
            reachable(); created++
            return returnForeignCreate ?: add(name, byteArrayOf())
        }
        override fun fill(id: String): WholeFingerprint {
            reachable()
            if (noSource || noDestination) throw IOException("null provider stream")
            val expected = fingerprint(ByteArrayInputStream(source))
            node(id).bytes = if (shortCopy) source.copyOf(source.size - 1) else source.copyOf()
            node(id).modified++
            if (closeFailure) throw IOException("provider close failed")
            changeOnFill?.let { node(it).bytes = byteArrayOf(9, 9, 9, 9) } // even same size/mtime
            return expected
        }
        override fun measure(id: String): WholeFingerprint {
            reachable(); return fingerprint(ByteArrayInputStream(node(id).bytes))
        }
        override fun rename(id: String, name: String): String? {
            reachable(); renamed++
            if (renamed in missingRename) return null
            if (files.values.any { it.name.equals(name, ignoreCase = true) }) return null
            val old = node(id)
            if (!old.canRename) return null
            // As providers may do: genuine distinct returned document ID after rename.
            files.remove(id)
            val moved = add(name, old.bytes, old.file, old.canRename)
            if (corruptAfterPlacement && renamed == 2) node(moved).bytes = byteArrayOf(8)
            if (crashAfter == renamed) throw ProcessStopped()
            if (revokeAfter == renamed) { revoked = true; throw SecurityException("permission revoked after rename") }
            return moved
        }
        override fun delete(id: String): Boolean {
            reachable()
            val gone = files.remove(id) ?: return false
            deleted += gone.name
            return true
        }
    }
    private fun put(f: FakeFolder, hidden: Boolean = true) = SystemFolderReplacement.put(f, name, hidden, token)
    private fun initial(): FakeFolder = FakeFolder(source).also { it.add(name, original) }

    @Test fun completeReplacementUsesReturnedIdentityAndKeepsUnrelatedFiles() {
        for (hidden in listOf(true, false)) {
            val f = initial()
            f.add("Other.procraft.replaced", byteArrayOf(99))
            val placed = put(f, hidden)
            assertEquals(f.named(name)!!.id, placed.id)
            assertArrayEquals(source, f.named(name)!!.bytes)
            assertArrayEquals(byteArrayOf(99), f.named("Other.procraft.replaced")!!.bytes)
            assertEquals(1, f.deleted.size)
            assertTrue(f.deleted.single().endsWith(".replaced"))
            assertEquals(2, f.files.size)
            assertEquals(2, f.renamed)
        }
        val fresh = FakeFolder(source)
        assertArrayEquals(source, fresh.files[put(fresh).id]!!.bytes)
        assertEquals(1, fresh.renamed)
        assertTrue(fresh.deleted.isEmpty())
    }

    @Test fun legacyOrphansAreNeverAdoptedOrDeletedEvenWhenOriginalNameIsMissing() {
        for (hidden in listOf(true, false)) {
            for (hasOriginal in listOf(true, false)) {
                val f = FakeFolder(source)
                if (hasOriginal) f.add(name, byteArrayOf(6))
                val aside = (if (hidden) "." else "") + "$name.replaced"
                val partial = (if (hidden) "." else "") + "$name.partial"
                f.add(aside, original); f.add(partial, byteArrayOf(2))
                val e = assertThrows(ReplacementRefused::class.java) { put(f, hidden) }
                assertEquals(aside, e.recoveryName)
                assertArrayEquals(original, f.named(aside)!!.bytes)
                assertArrayEquals(byteArrayOf(2), f.named(partial)!!.bytes)
                assertEquals(0, f.created); assertTrue(f.deleted.isEmpty())
            }
        }
    }

    @Test fun revokeOrProcessStopAfterEachExternalRenameLeavesOriginalForRetry() {
        for (crash in listOf(false, true)) {
            for (after in listOf(1, 2)) {
                val f = initial()
                if (crash) {
                    f.crashAfter = after
                    assertThrows(ProcessStopped::class.java) { put(f) }
                } else {
                    f.revokeAfter = after
                    assertThrows(SecurityException::class.java) { put(f) }
                }
                assertArrayEquals(original, f.marker(".replaced")!!.bytes)
                if (after == 1) assertNull(f.named(name))
                else assertArrayEquals(source, f.named(name)!!.bytes)
                assertTrue(f.deleted.isEmpty())
                // A later process no longer owns temporary names. Refuse rather than deleting
                // the only original or mistaking a completed new file for established ownership.
                f.revoked = false; f.revokeAfter = null; f.crashAfter = null
                val count = f.created
                val rejected = assertThrows(ReplacementRefused::class.java) { put(f) }
                assertEquals(f.marker(".replaced")!!.name,rejected.recoveryName)
                assertEquals(count, f.created)
                assertArrayEquals(original, f.marker(".replaced")!!.bytes)
                assertTrue(f.deleted.isEmpty())
            }
        }
    }

    @Test fun failedPlacementRestoresOnlyVerifiedOriginalAndFailedRestoreRemainsRecoverable() {
        val f = initial(); f.missingRename = setOf(2)
        assertThrows(ReplacementRefused::class.java) { put(f) }
        assertArrayEquals(original, f.named(name)!!.bytes)
        assertEquals(1, f.files.size)
        f.missingRename = emptySet()
        assertArrayEquals(source, f.files[put(f).id]!!.bytes)

        val g = initial(); g.missingRename = setOf(2,3)
        assertThrows(ReplacementRefused::class.java) { put(g) }
        assertNull(g.named(name))
        assertArrayEquals(original,g.marker(".replaced")!!.bytes)
        g.missingRename = emptySet()
        assertThrows(ReplacementRefused::class.java) { put(g) }
        assertArrayEquals(original,g.marker(".replaced")!!.bytes)
        // Equivalent to explicit outside-of-app recovery by the person; no stale name was
        // adopted by the transaction. Once recovered, the next independently requested write works.
        val recover = g.marker(".replaced")!!
        g.rename(recover.id,name)
        assertArrayEquals(original,g.named(name)!!.bytes)
        assertArrayEquals(source,g.files[put(g).id]!!.bytes)
    }

    @Test fun absentStreamsShortCopyNoRenameAndChangedSourceNeverTouchTheOriginal() {
        for (fault in 0..4) {
            val f = if (fault == 4) FakeFolder(source).also { it.add(name, original, rename = false) } else initial()
            when(fault) { 0 -> f.noSource = true; 1 -> f.noDestination = true; 2 -> f.shortCopy = true; 3 -> f.closeFailure = true; else -> Unit }
            assertThrows(IOException::class.java) { put(f) }
            assertArrayEquals(original, f.named(name)!!.bytes)
            assertEquals(0, f.renamed)
            assertEquals(1,f.files.size)
            assertFalse(f.deleted.any { it.endsWith(".replaced") })
        }
        val changed = initial(); changed.changeOnFill = changed.named(name)!!.id
        assertThrows(ReplacementRefused::class.java) { put(changed) }
        assertArrayEquals(byteArrayOf(9,9,9,9),changed.named(name)!!.bytes)
        assertEquals(0, changed.renamed)

        val corrupt = initial(); corrupt.corruptAfterPlacement = true
        assertThrows(ReplacementRefused::class.java) { put(corrupt) }
        assertArrayEquals(original,corrupt.marker(".replaced")!!.bytes)
        assertArrayEquals(byteArrayOf(8),corrupt.named(name)!!.bytes)
        assertTrue(corrupt.deleted.isEmpty())
    }

    @Test fun foreignIdsCaseAliasesAndDirectoriesAreNeverOverwritten() {
        val foreign = initial()
        foreign.returnForeignCreate = foreign.add("notes.txt", byteArrayOf(77))
        assertThrows(ReplacementRefused::class.java) { put(foreign) }
        assertArrayEquals(byteArrayOf(77),foreign.named("notes.txt")!!.bytes)
        assertArrayEquals(original,foreign.named(name)!!.bytes)
        assertTrue(foreign.deleted.isEmpty())
        for (case in listOf(name.uppercase(),name)) {
            val f = FakeFolder(source); f.add(case, byteArrayOf(42), file = case != name)
            assertThrows(ReplacementRefused::class.java) { put(f) }
            assertEquals(0,f.created)
            assertArrayEquals(byteArrayOf(42),f.named(case)!!.bytes)
        }
    }

    @Test fun actualStreamFingerprintRejectsShortLimitNoProgressAndOutputFailure() {
        val output = ByteArrayOutputStream()
        val actual = fingerprint(ByteArrayInputStream(source),output,source.size.toLong())
        assertArrayEquals(source,output.toByteArray())
        assertEquals(fingerprint(ByteArrayInputStream(source)),actual)
        assertThrows(IOException::class.java) { fingerprint(ByteArrayInputStream(source),maximum=2) }
        val stuck = object : InputStream() {
            override fun read() = 0
            override fun read(b: ByteArray, off: Int, len: Int) = 0
        }
        assertThrows(IOException::class.java) { fingerprint(stuck) }
        val failing = object : java.io.OutputStream() {
            override fun write(b: Int) { throw IOException("destination failed") }
        }
        assertThrows(IOException::class.java) { fingerprint(ByteArrayInputStream(source),failing) }
    }
}
