package hex.vncvltvred.menrva.canvas

import java.io.Closeable
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/**
 * A direct CreateDocument handoff is not a general replacement transaction. Keep the app's original
 * read-only, stage it privately, and write ONLY a verified new empty regular document. Refuse
 * providers that cannot supply a stable, distinct, seekable identity. Never open a truncating mode.
 * All Android descriptor operations are in PluginFileHands; this is their actual transfer order.
 */
internal object PluginFileSave {
    data class Stamp(
        val device: Long, val inode: Long, val size: Long, val modified: Long, val changed: Long,
        val regular: Boolean,
    ) {
        val known: Boolean get() = regular && device != 0L && inode != 0L && size >= 0L
        fun sameFile(other: Stamp): Boolean =
            known && other.known && device == other.device && inode == other.inode
    }

    data class Document(
        val authority: String, val id: String, val provider: String, val size: Long, val writable: Boolean,
    )

    interface Reader : Closeable {
        fun stamp(): Stamp
        fun rewind()
        /** -1 at EOF, as for InputStream. */
        fun read(bytes: ByteArray): Int
    }

    interface Writer : Reader {
        fun write(bytes: ByteArray, offset: Int, count: Int): Int
        fun sync()
    }

    private fun need(ok: Boolean, reason: String) {
        if (!ok) throw IOException(reason)
    }

    private fun witness(reader: Reader, size: Long, consume: (ByteArray, Int) -> Unit = { _, _ -> }): ByteArray {
        val digest = MessageDigest.getInstance("SHA-256")
        val bytes = ByteArray(64 * 1024)
        var left = size
        while (true) {
            val n = reader.read(bytes)
            if (n == -1) break
            need(n > 0 && n <= bytes.size && n.toLong() <= left, "file changed size or made no read progress")
            digest.update(bytes, 0, n)
            consume(bytes, n)
            left -= n.toLong()
        }
        need(left == 0L, "short read")
        return digest.digest()
    }

    /** No prior nonempty destination is touched. A failed write of the newly created document may
     * leave it partial; the caller reports false, keeps the original, and does not delete a URI. */
    fun transfer(
        stage: File,
        openSource: () -> Reader?,
        sourceNow: () -> Stamp,
        stageNow: () -> Stamp,
        openStage: () -> Reader?,
        describe: () -> Document?,
        openRead: () -> Reader?,
        openWrite: () -> Writer?,
    ) {
        val input = openSource() ?: throw IOException("source is unavailable")
        val (original, placeholder, digest) = input.use { source ->
            val original = source.stamp()
            val placeholder = stageNow()
            need(original.known && sourceNow() == original, "source identity is unavailable or changed")
            need(placeholder.known && placeholder.size == 0L && !placeholder.sameFile(original), "bad private stage")
            source.rewind()
            val digest = stage.outputStream().use { local ->
                val hash = witness(source, original.size) { buffer, count -> local.write(buffer, 0, count) }
                local.flush()
                local.fd.sync()
                hash
            }
            need(source.stamp() == original && sourceNow() == original, "source changed while staging")
            Triple(original, placeholder, digest)
        } // source read and close must complete before even consulting the provider

        // Keep the original inode alive across the provider opens; no read/write access to it.
        val guard = openSource() ?: throw IOException("source disappeared after staging")
        guard.use { source ->
            need(source.stamp() == original && sourceNow() == original, "source changed after staging")
            val staged = openStage() ?: throw IOException("private stage is unavailable")
            staged.use { copy ->
                val stagedStamp = copy.stamp()
                need(stagedStamp.sameFile(placeholder) && stagedStamp.size == original.size && stageNow() == stagedStamp,
                    "private stage changed")
                copy.rewind()
                need(witness(copy, original.size).contentEquals(digest), "private stage verification failed")

                val document = describe() ?: throw IOException("destination is not a verified document")
                need(document.authority.isNotBlank() && document.id.isNotBlank() && document.provider.isNotBlank() && document.writable && document.size == 0L,
                    "destination must be a new empty writable document")

                val read = openRead() ?: throw IOException("destination cannot be opened read-only")
                read.use { before ->
                    val target = before.stamp()
                    need(target.known && target.size == 0L && !target.sameFile(original) && !target.sameFile(stagedStamp),
                        "destination is not a distinct empty regular file")
                    before.rewind()
                    witness(before, 0L)
                    copy.rewind()
                    need(describe() == document && before.stamp() == target && source.stamp() == original && sourceNow() == original && stageNow() == stagedStamp,
                        "identity changed before opening destination")

                    // Opening read/write is not truncation. Check the actual opened descriptor,
                    // never write to it on an alias/metadata/seek failure or an unverified proxy.
                    val write = openWrite() ?: throw IOException("destination has no non-truncating read/write descriptor")
                    write.use { out ->
                        val opened = out.stamp()
                        need(opened == target && before.stamp() == target && describe() == document &&
                            source.stamp() == original && sourceNow() == original && stageNow() == stagedStamp, "destination or source changed")
                        out.rewind()
                        witness(out, 0L)
                        out.rewind()
                        need(out.stamp() == target && before.stamp() == target && source.stamp() == original &&
                            sourceNow() == original && stageNow() == stagedStamp, "destination or source changed before writing")
                        val copied = witness(copy, original.size) { buffer, count ->
                            var at = 0
                            while (at < count) {
                                val n = out.write(buffer, at, count - at)
                                need(n > 0 && n <= count - at, "destination made no valid write progress")
                                at += n
                            }
                        }
                        need(copied.contentEquals(digest) && copy.stamp() == stagedStamp, "private stage changed while copying")
                        out.sync()
                        val written = out.stamp()
                        need(written.sameFile(target) && written.size == original.size, "destination size or identity changed")
                        out.rewind()
                        need(witness(out, original.size).contentEquals(digest), "destination verification failed")
                    } // successful close is part of the transfer

                    val final = describe() ?: throw IOException("destination disappeared after close")
                    need(final.authority == document.authority && final.id == document.id && final.provider == document.provider && final.size == original.size &&
                        before.stamp().sameFile(target), "destination changed after close")
                    val reopened = openRead() ?: throw IOException("destination cannot be verified after close")
                    reopened.use { after ->
                        val current = after.stamp()
                        need(current.sameFile(target) && current.size == original.size, "destination identity changed after close")
                        after.rewind()
                        need(witness(after, original.size).contentEquals(digest) && after.stamp() == current,
                            "destination verification after close failed")
                    }
                }
            }
        }
    }
}
