package hex.vncvltvred.menrva.gallery

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.atomic.AtomicBoolean

internal enum class GalleryCaptureKind { HeaderOnly, Palette, Archive }

/** Explicit Cancel, not mere disappearance of the origin Activity, retires an accepted palette. */
internal class GalleryPaletteAdmission {
    private val cancelled = AtomicBoolean(false)
    fun cancel() { cancelled.set(true) }
    fun active(): Boolean = !cancelled.get()
}

/** The prefix actually observed, plus the very same stream's completed stage when needed. */
internal class GallerySelectedSource(val head: ByteArray, private var stage: PaletteSource?) : AutoCloseable {
    fun fileForRead(): File? = stage?.fileForRead()
    fun takeStage(): PaletteSource? = stage.also { stage = null }
    override fun close() {
        stage?.close()
        stage = null
    }
}

internal fun galleryZipHead(head: ByteArray): Boolean =
    head.size >= 2 && head[0] == 'P'.code.toByte() && head[1] == 'K'.code.toByte()

internal fun galleryForeignPalette(name: String?, head: ByteArray): Boolean =
    head.size >= 4 && String(head, 0, 4, Charsets.US_ASCII) == "ASEF" || name?.endsWith(".aco", ignoreCase = true) == true

/** Full's existing precedence: a ZIP must be classified by its contents even under another name. */
internal fun fullGalleryCaptureKind(name: String?, head: ByteArray): GalleryCaptureKind = when {
    galleryZipHead(head) -> GalleryCaptureKind.Archive
    galleryForeignPalette(name, head) -> GalleryCaptureKind.Palette
    else -> GalleryCaptureKind.HeaderOnly
}

private fun prefix(input: InputStream, check: () -> Unit): ByteArray {
    val bytes = ByteArray(4)
    var count = 0
    while (count < bytes.size) {
        check()
        val n = input.read(bytes, count, bytes.size - count)
        if (n < 0) break
        if (n == 0) {
            val one = input.read()
            if (one < 0) break
            bytes[count++] = one.toByte()
        } else count += n
    }
    return bytes.copyOf(count)
}

/**
 * The provider is opened once. For a known palette or a ZIP requiring classification, put back
 * the exact prefix and stream the remainder into the existing exclusive stage. The ZIP may
 * instead be a large artwork/model/brush package: do not impose the palette source-size ceiling
 * on that archive. Only a later recognized swatch reader admits its bounded encoded bytes.
 */
internal fun captureGallerySource(
    cache: File,
    open: () -> InputStream?,
    kind: (ByteArray) -> GalleryCaptureKind,
    check: () -> Unit = {},
    progress: (Long) -> Unit = {},
): GallerySelectedSource? {
    var stage: PaletteSource? = null
    try {
        check()
        val input = open() ?: return null
        val result = input.use {
            val head = prefix(input, check)
            val capture = kind(head)
            if (capture != GalleryCaptureKind.HeaderOnly) {
                // The outer use alone closes the actual provider handle, including close failure
                // after a completed copy. Replay its exact prefix, then continue the same stream.
                val combined = object : InputStream() {
                    private var at = 0
                    override fun read(): Int = if (at < head.size) head[at++].toInt() and 0xFF else input.read()
                    override fun read(bytes: ByteArray, offset: Int, len: Int): Int {
                        if (len == 0) return 0
                        if (at == head.size) return input.read(bytes, offset, len)
                        val n = minOf(len, head.size - at)
                        head.copyInto(bytes, offset, at, at + n)
                        at += n
                        return n
                    }
                    override fun close() = Unit
                }
                stage = PaletteSource.capture(
                    cache, { combined },
                    check, if (capture == GalleryCaptureKind.Archive) Long.MAX_VALUE else PALETTE_SWATCH_FILE_MAX,
                    progress,
                ) ?: throw IOException("gallery source could not be staged") // i18n: literal — internal source diagnosis.
            }
            GallerySelectedSource(head, stage)
        }
        stage = null // result owns it now
        return result
    } finally {
        stage?.close()
    }
}
