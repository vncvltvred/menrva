package hex.vncvltvred.menrva.canvas

import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Faults exercise the production transfer over real temporary files, not a second save algorithm.
 * The fake provider controls descriptor identities, metadata and I/O faults without Android runtime. */
class PluginFileSaveTest {
    @get:Rule val temp = TemporaryFolder()

    private class Node(val file: File, val dev: Long, val inode: Long) {
        var regular = true
        var changed = 0L
        fun stamp() = PluginFileSave.Stamp(dev, inode, file.length(), file.lastModified(), changed, regular)
        fun bytes() = file.readBytes()
        fun replace(bytes: ByteArray) { file.writeBytes(bytes); changed++ }
    }

    private open class Read(val node: Node) : PluginFileSave.Reader {
        protected val file = RandomAccessFile(node.file, "r")
        var short = false
        var noProgress = false
        var brokenSeek = false
        var closeFails = false
        var readLimit = 11_111
        override fun stamp() = node.stamp()
        override fun rewind() {
            if (brokenSeek) throw IOException("not seekable")
            file.seek(0)
        }
        override fun read(bytes: ByteArray): Int =
            if (short) -1 else if (noProgress) 0 else file.read(bytes, 0, minOf(readLimit, bytes.size))
        override fun close() {
            file.close()
            if (closeFails) throw IOException("read close failed")
        }
    }

    private class Write(private val node: Node) : PluginFileSave.Writer {
        private val file = RandomAccessFile(node.file, "rw") // deliberately not truncated
        var zeroWrite = false
        var syncFails = false
        var closeFails = false
        var corrupt = false
        var afterClose: () -> Unit = {}
        var writeCalls = 0
        var written = 0
        override fun stamp() = node.stamp()
        override fun rewind() { file.seek(0) }
        override fun read(bytes: ByteArray) = file.read(bytes)
        override fun write(bytes: ByteArray, offset: Int, count: Int): Int {
            writeCalls++
            if (zeroWrite && writeCalls > 1) return 0
            val n = minOf(count, 5_003)
            if (corrupt) {
                val bad = bytes.copyOfRange(offset, offset + n)
                bad[0] = (bad[0].toInt() xor 0xff).toByte()
                file.write(bad)
            } else file.write(bytes, offset, n)
            written += n
            return n
        }
        override fun sync() {
            if (syncFails) throw IOException("can't sync")
            file.fd.sync()
        }
        override fun close() {
            file.close()
            afterClose()
            if (closeFails) throw IOException("write close failed")
        }
    }

    private inner class Rig(data: ByteArray, prior: ByteArray = byteArrayOf()) {
        val source = Node(temp.newFile(), 1L, 100L).apply { replace(data) }
        val stage = Node(temp.newFile(), 1L, 101L)
        val target = Node(temp.newFile(), 2L, 200L).apply { replace(prior) }
        var openSource: () -> PluginFileSave.Reader? = { Read(source) }
        var sourceNow: () -> PluginFileSave.Stamp = { source.stamp() }
        var openStage: () -> PluginFileSave.Reader? = { Read(stage) }
        var readFactory: (Int) -> PluginFileSave.Reader? = { Read(target) }
        var writeFactory: () -> Write? = { Write(target) }
        var metadata: (Int) -> PluginFileSave.Document? = { document() }
        var describes = 0
        var reads = 0
        var writes = 0
        var writer: Write? = null

        fun document() = PluginFileSave.Document("provider", "opaque:selected", "package/uid/system", target.file.length(), true)

        fun transfer(): Boolean = runCatching {
            PluginFileSave.transfer(
                stage.file, openSource, sourceNow, { stage.stamp() }, openStage,
                { metadata(++describes) }, { readFactory(++reads) },
                { writes++; writeFactory().also { writer = it } },
            )
        }.isSuccess
    }

    private val payload = ByteArray(200_019) { (it % 251).toByte() }
    private val prior = byteArrayOf(11, 22, 33, 44)

    @Test fun newEmptyDocumentGetsAllStagedBytesThroughPartialReadsAndWrites() {
        for (bytes in listOf(payload, byteArrayOf())) {
            val r = Rig(bytes)
            assertTrue(r.transfer())
            assertArrayEquals(bytes, r.source.bytes())
            assertArrayEquals(bytes, r.stage.bytes())
            assertArrayEquals(bytes, r.target.bytes())
            assertEquals(1, r.writes)
            assertEquals(2, r.reads)
            assertEquals(bytes.size, r.writer!!.written)
            if (bytes.isNotEmpty()) assertTrue(r.writer!!.writeCalls > 1)
        }
    }

    @Test fun sourceReadAndStageFailuresDoNotEvenConsultTheProvider() {
        val missing = Rig(payload).apply { openSource = { null } }
        val short = Rig(payload).apply { openSource = { Read(source).apply { short = true } } }
        val stalled = Rig(payload).apply { openSource = { Read(source).apply { noProgress = true } } }
        val unclosed = Rig(payload).apply { openSource = { Read(source).apply { closeFails = true } } }
        val changed = Rig(payload).apply {
            var checks = 0
            sourceNow = { source.stamp().copy(changed = if (++checks > 1) 9 else source.changed) }
        }
        val stageMissing = Rig(payload).apply { openStage = { null } }
        val stageCorrupt = Rig(payload).apply {
            openStage = { stage.replace(ByteArray(payload.size)); Read(stage) }
        }
        for (r in listOf(missing, short, stalled, unclosed, changed, stageMissing, stageCorrupt)) {
            assertFalse(r.transfer())
            assertEquals(0, r.describes)
            assertEquals(0, r.writes)
            assertArrayEquals(payload, r.source.bytes())
            assertArrayEquals(byteArrayOf(), r.target.bytes())
        }
    }

    @Test fun nonemptyUnknownOrLyingMetadataNeverOpensWritableDestination() {
        val nonempty = Rig(payload, prior)
        val unknown = Rig(payload, prior).apply { metadata = { null } }
        val lie = Rig(payload, prior).apply { metadata = { document().copy(size = 0L) } }
        val unwriteable = Rig(payload, prior).apply { metadata = { document().copy(size = 0L, writable = false) } }
        val blankId = Rig(payload, prior).apply { metadata = { document().copy(id = "", size = 0L) } }
        for (r in listOf(nonempty, unknown, lie, unwriteable, blankId)) {
            assertFalse(r.transfer())
            assertEquals(0, r.writes)
            assertArrayEquals(prior, r.target.bytes())
            assertArrayEquals(payload, r.source.bytes())
        }
    }

    @Test fun evenAnEmptySourceAliasOrUnverifiableReadHandleRefusesBeforeWriteOpen() {
        val alias = Rig(byteArrayOf()).apply { readFactory = { Read(source) } }
        val stageAlias = Rig(byteArrayOf()).apply { readFactory = { Read(stage) } }
        val pipe = Rig(payload).apply { target.regular = false }
        val unknownDevice = Rig(payload).apply {
            readFactory = { Read(Node(target.file, 0L, 200L)) }
        }
        val unknownInode = Rig(payload).apply {
            readFactory = { Read(Node(target.file, 2L, 0L)) }
        }
        val noRead = Rig(payload).apply { readFactory = { null } }
        val noSeek = Rig(payload).apply { readFactory = { Read(target).apply { brokenSeek = true } } }
        val noBackingWitness = Rig(payload).apply {
            readFactory = { object : Read(target) { override fun stamp(): PluginFileSave.Stamp { throw IOException("no backing identity") } } }
        }
        for (r in listOf(alias, stageAlias, pipe, unknownDevice, unknownInode, noRead, noSeek, noBackingWitness)) {
            val original = r.source.bytes()
            assertFalse(r.transfer())
            assertEquals(0, r.writes)
            assertArrayEquals(original, r.source.bytes())
            assertArrayEquals(byteArrayOf(), r.target.bytes())
        }
    }

    @Test fun replacedDocumentIdProviderOrOpenedInodeNeverAcceptsAWrite() {
        val changedId = Rig(payload).apply {
            metadata = { i -> document().copy(id = if (i == 1) "opaque:selected" else "opaque:foreign") }
        }
        val changedProvider = Rig(payload).apply {
            metadata = { i -> document().copy(provider = if (i == 1) "original" else "foreign") }
        }
        val sourceWriteAlias = Rig(payload).apply { writeFactory = { Write(source) } }
        val emptySourceWriteAlias = Rig(byteArrayOf()).apply { writeFactory = { Write(source) } }
        val alternateInode = Rig(payload).apply { writeFactory = { Write(Node(target.file, 2L, 201L)) } }
        val noWrite = Rig(payload).apply { writeFactory = { null } }
        for (r in listOf(changedId, changedProvider, sourceWriteAlias, emptySourceWriteAlias, alternateInode, noWrite)) {
            val original = r.source.bytes()
            assertFalse(r.transfer())
            assertTrue(r.writer == null || r.writer!!.writeCalls == 0)
            assertArrayEquals(original, r.source.bytes())
            assertArrayEquals(byteArrayOf(), r.target.bytes())
        }
    }

    @Test fun aNewDocumentThatGainsPriorBytesBetweenOpensIsNotOverwritten() {
        val r = Rig(payload).apply { writeFactory = { target.replace(prior); Write(target) } }
        assertFalse(r.transfer())
        assertEquals(0, r.writer!!.writeCalls)
        assertArrayEquals(prior, r.target.bytes())
        assertArrayEquals(payload, r.source.bytes())
    }

    @Test fun shortWriteSyncCorruptionOrCloseFailureCannotClaimSaveSuccess() {
        val stalled = Rig(payload).apply { writeFactory = { Write(target).apply { zeroWrite = true } } }
        val sync = Rig(payload).apply { writeFactory = { Write(target).apply { syncFails = true } } }
        val corrupt = Rig(payload).apply { writeFactory = { Write(target).apply { corrupt = true } } }
        val close = Rig(payload).apply { writeFactory = { Write(target).apply { closeFails = true } } }
        val onClose = Rig(payload).apply {
            writeFactory = { Write(target).apply { afterClose = { target.replace(ByteArray(payload.size)) } } }
        }
        val finalId = Rig(payload).apply {
            metadata = { i -> document().copy(id = if (i < 4) "opaque:selected" else "opaque:foreign") }
        }
        val reopenAlias = Rig(payload).apply { readFactory = { i -> Read(if (i == 1) target else source) } }
        for (r in listOf(stalled, sync, corrupt, close, onClose, finalId, reopenAlias)) {
            assertFalse(r.transfer())
            assertTrue(r.writer!!.written > 0)
            assertArrayEquals(payload, r.source.bytes())
        }
    }
}
