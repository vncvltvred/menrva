package hex.vncvltvred.menrva.gallery

import android.system.Os
import android.system.OsConstants
import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.SecureDirectoryStream
import java.nio.file.attribute.BasicFileAttributeView
import java.nio.file.attribute.BasicFileAttributes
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

/** Public API 26 file-only deletion relative to the actual opened directory.
 * Capture both keys with the original output, and refuse cleanup if the
 * provider has no stable keys or secure directory stream. Os.remove and
 * File.delete are not file-only operations. This is a private output owner,
 * not a compare-and-unlink primitive against adversarial same-process races. */
internal class GalleryFileRetirement private constructor(
    private val file: File,
    private val directoryKey: Any,
    private val fileKey: Any,
) {
    fun delete(stillOwned: () -> Boolean): Boolean = runCatching {
        val parent = file.parentFile ?: return false
        val leaf = file.toPath().fileName ?: return false
        if (leaf.isAbsolute || leaf.nameCount != 1 || leaf.toString() in setOf(".", "..")) return false
        if (!stillOwned()) return false
        Files.newDirectoryStream(parent.toPath()).use { stream ->
            val secure = stream as? SecureDirectoryStream<Path> ?: return false
            val directory = secure.getFileAttributeView(BasicFileAttributeView::class.java)?.readAttributes() ?: return false
            val actual = secure.getFileAttributeView(leaf, BasicFileAttributeView::class.java, LinkOption.NOFOLLOW_LINKS)?.readAttributes() ?: return false
            if (!directory.isDirectory || directory.fileKey() != directoryKey ||
                !actual.isRegularFile || actual.fileKey() != fileKey || !stillOwned()) return false
            secure.deleteFile(leaf)
            true
        }
    }.getOrDefault(false)

    companion object {
        fun capture(file: File): GalleryFileRetirement? = runCatching {
            val parent = file.parentFile ?: return null
            val directory = Files.readAttributes(parent.toPath(), BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            val leaf = Files.readAttributes(file.toPath(), BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            if (!directory.isDirectory || !leaf.isRegularFile) return null
            GalleryFileRetirement(file, directory.fileKey() ?: return null, leaf.fileKey() ?: return null)
        }.getOrNull()
    }
}

/** An actual completed group publication, not a reusable name. A late cancellation
 * may release only this regular file and then its empty private folder. */
internal class GroupPdfOwned private constructor(
    private val file: File,
    private val directory: DirectoryStamp,
    private val expected: Stamp,
    private val retirement: GalleryFileRetirement?,
) {
    private data class DirectoryStamp(val device: Long, val inode: Long)
    private data class Stamp(val device: Long, val inode: Long, val size: Long, val mtime: Long, val ctime: Long)

    fun stillOwned(): Boolean {
        val parent = file.parentFile ?: return false
        return directoryStamp(parent) == directory && stamp(file) == expected
    }

    fun abandon() {
        val parent = file.parentFile ?: return
        if (retirement?.delete(::stillOwned) == true && directoryStamp(parent) == directory) parent.delete()
    }

    companion object {
        private fun directoryStamp(file: File): DirectoryStamp? = runCatching {
            val stat = Os.lstat(file.path)
            if (!OsConstants.S_ISDIR(stat.st_mode) || stat.st_ino == 0L) null
            else DirectoryStamp(stat.st_dev, stat.st_ino)
        }.getOrNull()

        private fun stamp(file: File): Stamp? = runCatching {
            val stat = Os.lstat(file.path)
            if (!OsConstants.S_ISREG(stat.st_mode) || stat.st_ino == 0L) null
            else Stamp(stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime, stat.st_ctime)
        }.getOrNull()

        fun capture(file: File): GroupPdfOwned? {
            val parent = file.parentFile ?: return null
            val directory = directoryStamp(parent) ?: return null
            val stamp = stamp(file) ?: return null
            val retirement = GalleryFileRetirement.capture(file)
            return GroupPdfOwned(file, directory, stamp, retirement).takeIf { it.stillOwned() }
        }
    }
}
