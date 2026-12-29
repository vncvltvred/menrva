package hex.vncvltvred.menrva.gallery

import android.content.ClipData
import android.content.ClipDescription
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Point
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.view.View
import hex.vncvltvred.menrva.canvas.CanvasViewModel
import hex.vncvltvred.menrva.core.CanvasSession
import java.io.File

/**
 * Every external drag has a process-owned address, a reviewed saved source
 * and a private export job. Legacy path-derived addresses are refused; they
 * cannot acquire a new artwork just because the old URI was retained.
 */
class DragProvider : ContentProvider() {
    override fun onCreate() = true

    override fun getType(uri: Uri): String? = offers.resolve(uri.pathSegments)?.let { mime(uri.pathSegments[2]) }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? {
        val offer = offers.resolve(uri.pathSegments) ?: return null
        val segments = uri.pathSegments
        val size = offer.value.size(segments[2])
        return MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)).apply {
            addRow(arrayOf<Any?>(segments[3], size))
        }
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor? {
        if (mode != "r") return null
        val ctx = context ?: return null
        val offer = offers.resolve(uri.pathSegments) ?: return null
        val segments = uri.pathSegments
        return runCatching { offer.value.open(ctx, segments[2], segments[3]) }.getOrNull()
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0

    companion object {
        private val extensions = mapOf(CanvasViewModel.OWN_LABEL to CanvasViewModel.OWN_EXTENSION, "PSD" to "psd", "JPEG" to "jpg", "PNG" to "png", "TIFF" to "tif")
        private val offers = DragExportAddresses<DragExportOffer>(onRetire = { it.retire() })

        fun mime(format: String): String = when (format) {
            "PSD" -> "image/vnd.adobe.photoshop"
            "JPEG" -> "image/jpeg"
            "PNG" -> "image/png"
            "TIFF" -> "image/tiff"
            else -> "application/octet-stream"
        }

        internal fun begin(ctx: Context, store: ArtworkStore, a: Artwork, formats: List<String>): Pair<String, List<Uri>>? {
            val base = hex.vncvltvred.menrva.core.exportFileName(a.name, false)
            val names = formats.associateWith { format ->
                val extension = extensions[format] ?: return null
                "$base.$extension"
            }
            if (names.isEmpty() || names.values.any { File(it).name != it || it.isEmpty() }) return null
            val review = runCatching { store.captureOpen(a) }.getOrNull() ?: return null
            val offer = try {
                offers.issue(names) { token -> DragExportOffer(token, store, review, names.keys) }
            } catch (_: Exception) {
                review.destroy()
                return null
            }
            val uris = formats.map { format ->
                Uri.Builder().scheme("content").authority(ctx.packageName + ".drag")
                    .appendPath("v2").appendPath(offer.token).appendPath(format)
                    .appendPath(checkNotNull(names[format])).build()
            }
            offer.value.scheduleExpiry { offers.retire(offer.token) }
            return offer.token to uris
        }

        internal fun retire(token: String) { offers.retire(token) }
    }
}

/**
 * Writes the artwork saved in [dir] to [out] as [format] (one of [CanvasViewModel.DRAG_FORMATS], or
 * of the gallery's still [CanvasViewModel.SHARE_FORMATS]): null once written, else why not. Each
 * way it ends is said in the log, with the step it got to and how long it took (an artwork that
 * couldn't be written was left out of a share without a word). [opened] hears the artwork as it is
 * opened just for this, so a Cancel reaches it, and null as it is closed; [going] stops it by
 * saying false; [videos] follows its time-lapse's videos being made (a package's).
 */
fun exportArtwork(
    dir: File,
    format: String,
    out: File,
    pdfQuality: Int = 100,
    opened: (CanvasSession?) -> Unit = {},
    going: () -> Boolean = { true },
    videos: hex.vncvltvred.menrva.canvas.VideosMade = hex.vncvltvred.menrva.canvas.VideosMade(),
): String? {
    val started = android.os.SystemClock.uptimeMillis()
    var step = "opening it"
    val why: String? = try {
        // (a model's artwork whole, as sharing it open does: a package would leave the model out)
        if (format == CanvasViewModel.OWN_LABEL && hex.vncvltvred.menrva.core.shareModelArtwork(dir.path, out.path)) null
        else CanvasSession.openToRead(dir.path).use { s ->
            // (made ready first: a Cancel from here stops it)
            s.resetExportProgress()
            opened(s)
            try {
                step = "making its canvas"
                if (!going()) return@use STOPPED
                if (!s.prepareOffscreen()) return@use "its canvas couldn't be made (the line before says why)"
                step = "writing it"
                when (format) {
                    // ours and the other app's are the same package
                    CanvasViewModel.OWN_LABEL, CanvasViewModel.PACKAGE_LABEL -> {
                        step = "making its time-lapse's videos"
                        val lapse = videos.made(hex.vncvltvred.menrva.canvas.TimeLapse(dir), going) ?: return@use STOPPED
                        step = "writing it"
                        s.exportPackage(out.path, System.nanoTime().toULong(), lapse)
                    }
                    "PDF" -> s.exportPdf(out.path, false, pdfQuality.toUByte())
                    "PSD" -> s.exportPsd(out.path)
                    "TIFF" -> s.exportTiff(out.path)
                    "PNG" -> s.exportPng(out.path)
                    "JPEG" -> s.exportJpeg(out.path)
                    else -> return@use "$format isn't a format an artwork is written in"
                }
                null
            } finally {
                opened(null)
            }
        }
    } catch (e: Exception) {
        e.message ?: e.toString()
    }
    val ms = android.os.SystemClock.uptimeMillis() - started
    when (why) {
        null -> hex.vncvltvred.menrva.AppLog.i("ProCraft", "an artwork written as $format from the gallery in $ms ms (${out.length()} bytes)")
        STOPPED -> hex.vncvltvred.menrva.AppLog.i("ProCraft", "an artwork being written as $format from the gallery stopped by Cancel after $ms ms, $step")
        else -> hex.vncvltvred.menrva.AppLog.w("ProCraft", "an artwork couldn't be written as $format from the gallery (after $ms ms, $step): $why")
    }
    return why
}

/** What [exportArtwork] says when Cancel stopped it. */
private const val STOPPED = "stopped by Cancel"

/** What the gallery's own drags carry, so it can tell them from another app's. */
class GalleryDrag(val entry: GalleryEntry, internal val exportToken: String? = null)

/** How opaque a dragged artwork's (or stack's) picture is. */
private const val DRAG_PICTURE_ALPHA = 204

/**
 * Starts dragging artwork [a] (in the gallery owned by [store]) from [view]: out to other apps in the
 * preferred file format (and the preferred picture format too when that file isn't a picture),
 * and within the gallery. Its picture is the thumbnail at [width] x [height] pixels, a little
 * see-through, held at [touch] (from its top left).
 */
fun startArtworkDrag(view: View, a: Artwork, store: ArtworkStore, width: Int, height: Int, touch: Point): Boolean {
    val ctx = view.context
    val prefs = ctx.getSharedPreferences("interface", Context.MODE_PRIVATE)
    val file = CanvasViewModel.DRAG_FORMATS.getOrElse(prefs.getInt(CanvasViewModel.DRAG_FORMAT, 0)) { "ProCraft" }
    val image = CanvasViewModel.DRAG_IMAGE_FORMATS.getOrElse(prefs.getInt(CanvasViewModel.DRAG_IMAGE_FORMAT, 0)) { "JPEG" }
    val formats = if (file in CanvasViewModel.DRAG_IMAGE_FORMATS) listOf(file) else listOf(file, image)
    val (token, uris) = DragProvider.begin(ctx, store, a, formats) ?: return false
    val clip = ClipData(ClipDescription(a.name, formats.map(DragProvider::mime).toTypedArray()), ClipData.Item(uris.first()))
    uris.drop(1).forEach { clip.addItem(ClipData.Item(it)) }
    // opaque, so the picture keeps its own alpha rather than the system's
    val flags = View.DRAG_FLAG_GLOBAL or View.DRAG_FLAG_GLOBAL_URI_READ or View.DRAG_FLAG_OPAQUE
    val started = runCatching { view.startDragAndDrop(clip, dragPicture(view, a.thumbnail, width, height, touch), GalleryDrag(a, token), flags) }.getOrDefault(false)
    if (!started) DragProvider.retire(token)
    return started
}

/** Starts dragging stack [s] from [view], within the gallery only; its picture as an artwork's is, its top artwork's. */
fun startStackDrag(view: View, s: Stack, width: Int, height: Int, touch: Point): Boolean {
    val top = s.artworks.firstOrNull() ?: return false
    return view.startDragAndDrop(null, dragPicture(view, top.thumbnail, width, height, touch), GalleryDrag(s), View.DRAG_FLAG_OPAQUE)
}

/** A dragged thing's picture: [thumbnail] at [width] x [height] pixels on white with rounded corners, a little see-through, held at [touch]. */
private fun dragPicture(view: View, thumbnail: File, width: Int, height: Int, touch: Point): View.DragShadowBuilder {
    val thumb = BitmapFactory.decodeFile(thumbnail.path)
    val w = width.coerceAtLeast(1)
    val h = height.coerceAtLeast(1)
    val r = 8f * view.resources.displayMetrics.density
    return object : View.DragShadowBuilder(view) {
        override fun onProvideShadowMetrics(size: Point, at: Point) {
            size.set(w, h)
            at.set(touch.x.coerceIn(0, w - 1), touch.y.coerceIn(0, h - 1))
        }

        override fun onDrawShadow(canvas: android.graphics.Canvas) {
            val frame = android.graphics.RectF(0f, 0f, w.toFloat(), h.toFloat())
            val layer = canvas.saveLayerAlpha(frame, DRAG_PICTURE_ALPHA)
            canvas.clipPath(android.graphics.Path().apply { addRoundRect(frame, r, r, android.graphics.Path.Direction.CW) })
            canvas.drawColor(android.graphics.Color.WHITE)
            thumb?.let { canvas.drawBitmap(it, null, frame, android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)) }
            canvas.restoreToCount(layer)
        }
    }
}
