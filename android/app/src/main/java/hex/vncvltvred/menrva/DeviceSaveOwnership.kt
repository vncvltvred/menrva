package hex.vncvltvred.menrva

import android.content.ContentResolver
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.system.Os
import android.system.OsConstants
import android.system.StructStat
import java.io.File
import java.io.FileInputStream
import java.io.IOException

/**
 * Exact opened-file witness (not a path's current display name). The cache can be reclaimed or a
 * later export can reuse a filename; neither becomes the source of an already-open picker.
 */
internal class DeviceSaveSource private constructor(val path: String, private val receipt: LongArray) {
    val name: String get() = File(path).name
    val bytes: Long get() = receipt[2]

    fun stillAvailable(): Boolean = runCatching { matches(Os.lstat(path)) }.getOrDefault(false)

    fun open(): FileInputStream {
        val input = File(path).inputStream()
        try {
            if (!matches(Os.fstat(input.fd))) throw IOException("The selected export has changed")
            return input
        } catch (error: Exception) {
            input.close()
            throw error
        }
    }

    fun matches(stat: StructStat): Boolean =
        OsConstants.S_ISREG(stat.st_mode) && receipt.contentEquals(sourceReceipt(stat))

    fun aliases(stat: StructStat): Boolean = receipt[0] == stat.st_dev && receipt[1] == stat.st_ino

    fun fields(): LongArray = receipt.copyOf()

    companion object {
        private fun sourceReceipt(stat: StructStat): LongArray = longArrayOf(
            stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime,
            if (Build.VERSION.SDK_INT >= 27) stat.st_mtim.tv_nsec else -1L,
            stat.st_ctime, if (Build.VERSION.SDK_INT >= 27) stat.st_ctim.tv_nsec else -1L,
        )

        internal const val FIELD_COUNT = 7

        fun capture(file: File): DeviceSaveSource? = runCatching {
            val stat = Os.lstat(file.absolutePath)
            if (!OsConstants.S_ISREG(stat.st_mode) || stat.st_ino == 0L || stat.st_size < 0L) null
            else DeviceSaveSource(file.absolutePath, sourceReceipt(stat))
        }.getOrNull()

        fun restore(path: String, fields: LongArray): DeviceSaveSource? =
            if (!File(path).isAbsolute || fields.size != FIELD_COUNT || fields[1] == 0L || fields[2] < 0L) null
            else DeviceSaveSource(path, fields.copyOf())
    }
}

/** Immutable membership and MIME for the actual picker launch. Never re-capture on restore. */
internal data class DeviceSavePlan(val sources: List<DeviceSaveSource>, val requested: Int, val mime: String) {
    val single: Boolean get() = sources.size == 1

    fun stillAvailable(): DeviceSavePlan = copy(sources = sources.filter { it.stillAvailable() })

    fun toBundle(): Bundle = Bundle().apply {
        putStringArray("paths", sources.map { it.path }.toTypedArray())
        putLongArray("receipts", sources.flatMap { it.fields().toList() }.toLongArray())
        putInt("requested", requested)
        putString("mime", mime)
    }

    companion object {
        fun capture(files: List<File>, mime: String): DeviceSavePlan =
            DeviceSavePlan(files.mapNotNull { DeviceSaveSource.capture(it) }, files.size, mime)

        fun restore(bundle: Bundle?): DeviceSavePlan? = runCatching {
            val paths = bundle?.getStringArray("paths") ?: return@runCatching null
            val receipts = bundle.getLongArray("receipts") ?: return@runCatching null
            val mime = bundle.getString("mime")?.takeIf { it.isNotBlank() } ?: return@runCatching null
            val requested = bundle.getInt("requested")
            val count = DeviceSaveSource.FIELD_COUNT
            if (receipts.size % count != 0 || paths.size != receipts.size / count ||
                requested < paths.size || requested <= 0 || paths.isEmpty()) return@runCatching null
            val sources = paths.mapIndexed { index, path ->
                DeviceSaveSource.restore(path, receipts.copyOfRange(index * count, (index + 1) * count))
                    ?: return@runCatching null
            }
            DeviceSavePlan(sources, requested, mime)
        }.getOrNull()
    }
}

private data class DestinationIdentity(val device: Long, val inode: Long) {
    fun matches(stat: StructStat): Boolean =
        OsConstants.S_ISREG(stat.st_mode) && device == stat.st_dev && inode == stat.st_ino
}

/**
 * No "wt" against a picker result: open nontruncating, admit a distinct regular empty file on its
 * exact descriptor, and stream only the opened original. Cloud/virtual providers that cannot
 * prove an empty distinct file are refused. This is a new-file export, not unsafe replacement
 * of their existing document. Only a newly created tree child may authorize cleanup by URI.
 */
internal fun saveDeviceSource(
    resolver: ContentResolver,
    source: DeviceSaveSource,
    destination: () -> Uri?,
    createdHere: Boolean,
    failed: (Throwable) -> Unit = { AppLog.e("ProCraft", "writing ${source.name} (${source.bytes} bytes) to the device", it) },
): Boolean {
    var target: Uri? = null
    var owner: DestinationIdentity? = null
    try {
        source.open().use { input ->
            val uri = destination() ?: throw IOException("No new document was returned")
            if (uri.scheme != "content") throw IOException("Unexpected document URI")
            target = uri
            val descriptor = resolver.openFileDescriptor(uri, "rw")
                ?: throw IOException("No nontruncating document descriptor")
            // AutoCloseOutputStream owns the PFD from here, including error paths.
            ParcelFileDescriptor.AutoCloseOutputStream(descriptor).use { output ->
                val fd = output.fd
                val stat = Os.fstat(fd)
                if (!OsConstants.S_ISREG(stat.st_mode) || stat.st_ino == 0L ||
                    stat.st_size != 0L || source.aliases(stat))
                    throw IOException("Destination is not a proven separate empty file; choose a new file")
                owner = DestinationIdentity(stat.st_dev, stat.st_ino)
                try {
                    if (source.bytes == 0L) {
                        if (input.read() != -1) throw IOException("The selected export changed size")
                    } else copyExportExactly(input, output, source.bytes)
                    output.flush()
                    if (!source.matches(Os.fstat(input.fd))) throw IOException("The selected export changed while being copied")
                    if (Os.fstat(fd).st_size != source.bytes) throw IOException("Saved document size was not verified")
                } catch (error: Exception) {
                    // It was empty on this same still-open descriptor before our write. Try to
                    // restore that state; a failed rollback is reported, not disguised as success.
                    runCatching { Os.ftruncate(fd, 0L) }.onFailure(failed)
                    throw error
                }
            }
        }
        return true
    } catch (error: Exception) {
        failed(error)
        val item = target
        val original = owner
        if (createdHere && item != null && original != null) {
            // A fresh child returned by our create call, not an arbitrary zero-sized picker URI.
            // Recheck its identity before deletion, even when publishing/closing failed.
            runCatching {
                val same = resolver.openFileDescriptor(item, "r")?.use { original.matches(Os.fstat(it.fileDescriptor)) } == true
                if (!same || !DocumentsContract.deleteDocument(resolver, item))
                    throw IOException("New document cleanup unconfirmed")
            }.onFailure(failed)
        }
        return false
    }
}
