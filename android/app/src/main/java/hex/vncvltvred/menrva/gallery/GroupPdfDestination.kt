package hex.vncvltvred.menrva.gallery

import android.system.Os
import android.system.OsConstants
import java.io.File
import java.util.UUID

/** A group PDF has its real filename, but never shares a leaf with a prior operation.
 * File.mkdir's successful exclusive creation is the only admission; collision retries
 * never reuse or recursively clear a previous folder. */
internal fun reserveGroupPdfDirectory(root: File, nextId: () -> UUID = UUID::randomUUID): File? {
    if (!root.isDirectory) return null
    repeat(32) {
        val candidate = File(root, "group-pdf-${nextId()}")
        if (candidate.mkdir()) return candidate
        if (!candidate.exists()) return null
    }
    return null
}

/** An actual completed group publication, not a reusable name. A late cancellation
 * may release only this regular file and then its empty private folder. */
internal class GroupPdfOwned private constructor(private val file: File, private val expected: Stamp) {
    private data class Stamp(val device: Long, val inode: Long, val size: Long, val mtime: Long, val ctime: Long)

    fun stillOwned(): Boolean = stamp(file) == expected

    fun abandon() {
        if (stillOwned()) {
            // unlink cannot recursively remove a directory, and only the
            // verified finished file belongs to this share operation.
            runCatching { Os.unlink(file.path) }.onSuccess { file.parentFile?.delete() }
        }
    }

    companion object {
        private fun stamp(file: File): Stamp? = runCatching {
            val stat = Os.lstat(file.path)
            if (!OsConstants.S_ISREG(stat.st_mode) || stat.st_ino == 0L) null
            else Stamp(stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime, stat.st_ctime)
        }.getOrNull()

        fun capture(file: File): GroupPdfOwned? = stamp(file)?.let { GroupPdfOwned(file, it) }
    }
}
