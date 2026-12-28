package hex.vncvltvred.menrva.gallery

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import java.io.DataInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.StandardOpenOption
import java.nio.file.attribute.BasicFileAttributes
import java.nio.file.attribute.FileTime
import java.util.concurrent.atomic.AtomicBoolean

/** Bound the encoded admission separately from the existing decoded-pixel budget. */
internal const val PALETTE_SOURCE_MAX = 512L shl 20
internal const val PALETTE_SWATCH_FILE_MAX = 64L shl 20

internal class PaletteSourceTooLarge : IOException()

/**
 * One selected URI's captured bytes in an exclusive, app-private cache directory. No provider
 * handle or original filename is used for either of the later decoders. Never sweep the cache:
 * this owner can release only its own staged leaf and empty directory.
 */
internal class PaletteSource private constructor(
    private val directory: Path,
    private val directoryKey: Any?,
) : AutoCloseable {
    private val path = directory.resolve("source")
    private var ownsLeaf = false
    private val closed = AtomicBoolean(false)
    private var leafKey: Any? = null
    private var modified: FileTime? = null
    var length: Long = 0
        private set

    private fun info(at: Path): BasicFileAttributes? = runCatching {
        Files.readAttributes(at, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
    }.getOrNull()

    private fun ownsDirectory(): Boolean = info(directory)?.let {
        it.isDirectory && !it.isSymbolicLink && (directoryKey == null || directoryKey == it.fileKey())
    } == true

    private fun leafInfo(): BasicFileAttributes? = if (ownsLeaf && ownsDirectory()) {
        info(path)?.takeIf { it.isRegularFile && !it.isSymbolicLink && (leafKey == null || leafKey == it.fileKey()) }
    } else null

    private fun whole(): Boolean = leafInfo()?.let {
        modified != null && it.lastModifiedTime() == modified && it.size() == length
    } == true

    /** Borrow the already-required Gallery archive for format classification or another decoder. */
    fun fileForRead(): File? = path.toFile().takeIf { whole() }

    /** A bounded, exact-length swatches payload; never read more bytes if the staged leaf changed. */
    fun swatchesBytes(): ByteArray? {
        if (length > PALETTE_SWATCH_FILE_MAX) throw PaletteSourceTooLarge()
        if (!whole()) return null
        val bytes = ByteArray(length.toInt())
        DataInputStream(Files.newInputStream(path)).use { input ->
            input.readFully(bytes)
            if (input.read() != -1) return null
        }
        return bytes.takeIf { whole() }
    }

    /** Bounds and sRGB pixels are decoded from the same private staged original. */
    fun picture(): Bitmap? {
        if (!whole()) return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path.toString(), bounds)?.recycle()
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0 || !whole()) return null
        val options = BitmapFactory.Options().apply {
            inSampleSize = paletteSampleSize(bounds.outWidth, bounds.outHeight)
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
        }
        val bitmap = BitmapFactory.decodeFile(path.toString(), options) ?: return null
        if (!whole()) {
            bitmap.recycle()
            return null
        }
        if (bitmap.width.toLong() * bitmap.height > PALETTE_PICTURE_MOST) {
            bitmap.recycle()
            throw PaletteSourceTooLarge()
        }
        return bitmap
    }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        if (leafInfo() != null) runCatching { Files.deleteIfExists(path) }
        if (ownsDirectory()) runCatching { Files.deleteIfExists(directory) }
        ownsLeaf = false
    }

    companion object {
        /**
         * Open the selected provider exactly once. A null, interrupted, oversized, or partially
         * read source never becomes a completed stage. The check also permits cooperative
         * cancellation between reads; a provider blocked inside its own read must still return.
         */
        fun capture(
            cache: File,
            open: () -> InputStream?,
            check: () -> Unit = {},
            maxBytes: Long = PALETTE_SOURCE_MAX,
            progress: (Long) -> Unit = {},
        ): PaletteSource? {
            require(maxBytes > 0)
            check()
            val directory = Files.createTempDirectory(cache.toPath(), "palette-source-")
            val dirInfo = try {
                Files.readAttributes(directory, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            } catch (e: Exception) {
                runCatching { Files.deleteIfExists(directory) }
                throw e
            }
            if (!dirInfo.isDirectory || dirInfo.isSymbolicLink) return null
            val source = PaletteSource(directory, dirInfo.fileKey())
            var complete = false
            try {
                val input = open() ?: return null
                input.use {
                    Files.newOutputStream(source.path, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE).use { output ->
                        val leaf = source.info(source.path)?.takeIf { it.isRegularFile && !it.isSymbolicLink } ?: return null
                        source.leafKey = leaf.fileKey()
                        source.ownsLeaf = true
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            check()
                            val count = input.read(buffer)
                            if (count < 0) break
                            val n = if (count == 0) {
                                val one = input.read()
                                if (one < 0) break
                                buffer[0] = one.toByte()
                                1
                            } else count
                            if (n.toLong() > maxBytes - source.length) throw PaletteSourceTooLarge()
                            output.write(buffer, 0, n)
                            source.length += n
                            progress(source.length)
                        }
                    }
                }
                check()
                val leaf = source.leafInfo()?.takeIf { it.size() == source.length } ?: return null
                if (source.length == 0L) return null
                source.modified = leaf.lastModifiedTime()
                complete = true
                return source
            } finally {
                if (!complete) source.close()
            }
        }
    }
}
