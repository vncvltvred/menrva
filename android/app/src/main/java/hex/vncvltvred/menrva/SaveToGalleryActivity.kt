package hex.vncvltvred.menrva

import android.Manifest
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.Executors

/**
 * The share sheet's "Save to Gallery": exported pictures and videos written into the device's
 * shared Pictures/ProCraft and Movies/ProCraft, where gallery apps show them, with no storage
 * permission from Android 10 (through the media store) and leave to write there before. Shows
 * nothing of its own but a short note of how it went, and stays only to ask that leave: the files
 * are written behind it with the app going on (it took every touch, unseen, while a long video
 * was copied, and a turn of the screen meanwhile left it there for good).
 */
class SaveToGalleryActivity : ComponentActivity() {
    private val asked by lazy { askedPaths(this, intent, EXTRA_PATHS) }
    private val files by lazy { asked.map(::File).filter { it.isFile } }
    private val mime by lazy { intent.getStringExtra(EXTRA_MIME) ?: intent.type ?: "image/png" }

    // Android 8 and 9 let an app into the shared folders only with leave to write there
    private val askToWrite = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) {
            save()
        } else {
            Toast.makeText(applicationContext, galleryFallback(tr("Couldn't save to Gallery without storage access"), files.size), Toast.LENGTH_LONG).show()
            finish()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) return
        when {
            files.isEmpty() -> {
                // (gone from the cache since they were shared): said, not a window that closes on nothing
                AppLog.w("ProCraft", "none of the ${asked.size} files to save to the gallery is there any more (${describeAsk(intent)})")
                Toast.makeText(applicationContext, gallerySavedNote(0, asked.size.coerceAtLeast(1)), Toast.LENGTH_LONG).show()
                finish()
            }
            Build.VERSION.SDK_INT < Build.VERSION_CODES.Q &&
                checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED ->
                askToWrite.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            else -> save()
        }
    }

    /** Writes every file off the main thread, saying how it went once they are written; closes at once. */
    private fun save() {
        val app = applicationContext
        // (read here: the activity is gone by the time they are written)
        val (paths, type) = files to mime
        val of = asked.size.coerceAtLeast(paths.size)
        if (of > paths.size) AppLog.w("ProCraft", "${of - paths.size} of the $of files to save to the gallery weren't there any more")
        val video = type.startsWith("video/")
        Executors.newSingleThreadExecutor().execute {
            var firstFailure: GalleryWriteStep? = null
            val saved = paths.count { f ->
                val put = {
                    when {
                        !savesToGallery(type) -> throw IOException("Unsupported Gallery media type: $type")
                        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ->
                            insertGalleryFile(app.contentResolver, f, type, sharedFolder(video), FOLDER) { step ->
                                if (firstFailure == null && step != GalleryWriteStep.CLEANUP) firstFailure = step
                            }
                        else -> copyShared(app, f, type, video)
                    }
                }
                // a file that can't go is said in the log, with why
                runCatching(put)
                    .onFailure { AppLog.e("ProCraft", "saving ${f.name} (${f.length()} bytes, $type) to the gallery", it) }
                    .getOrDefault(false)
                    .also { if (!it) AppLog.w("ProCraft", "${f.name} (${f.length()} bytes, $type) wasn't saved to the gallery") }
            }
            android.os.Handler(android.os.Looper.getMainLooper()).post {
                val note = if (saved == 0 && firstFailure != null)
                    tr("Gallery save failed ({0})", tr(checkNotNull(firstFailure).reason))
                else gallerySavedNote(saved, of)
                Toast.makeText(app, if (saved == of) note else galleryFallback(note, of),
                    if (saved == of) Toast.LENGTH_SHORT else Toast.LENGTH_LONG).show()
            }
        }
        finish()
    }

    /**
     * Android 8 and 9: [file] copied into the shared folder under a name of its own (written beside it
     * first, then put in place whole), then told to the media store so galleries list it.
     */
    @Suppress("DEPRECATION")
    private fun copyShared(app: Context, file: File, mime: String, video: Boolean): Boolean {
        val dir = File(Environment.getExternalStoragePublicDirectory(sharedFolder(video)), FOLDER)
        if (!dir.isDirectory && !dir.mkdirs()) return false
        val target = freeName(dir, file.name)
        val part = File(dir, ".${target.name}.part")
        try {
            file.inputStream().use { input -> part.outputStream().use { input.copyTo(it) } }
            if (!part.renameTo(target)) return false
        } finally {
            part.delete()
        }
        MediaScannerConnection.scanFile(app, arrayOf(target.absolutePath), arrayOf(mime), null)
        return true
    }

    companion object {
        private const val EXTRA_PATHS = GallerySaveContract.PATHS
        private const val EXTRA_MIME = GallerySaveContract.MIME
        private const val FOLDER = "ProCraft"

        @Suppress("DEPRECATION")
        private fun sharedFolder(video: Boolean) = if (video) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES

        /** What the share sheet starts to save [files] (of type [mime]) to the gallery. */
        fun intent(context: Context, files: List<File>, mime: String): Intent =
            Intent(context, SaveToGalleryActivity::class.java)
                .putExtra(EXTRA_PATHS, files.map { it.absolutePath }.toTypedArray())
                .putExtra(EXTRA_MIME, mime)
    }
}

/**
 * Android 10+ owns this fresh, single MediaStore item from insertion through publication.
 * Releasing IS_PENDING is allowed only after source and destination close and the pending file's
 * length can be verified; a failed/ambiguous publication never removes a non-pending item.
 */
@androidx.annotation.RequiresApi(Build.VERSION_CODES.Q)
internal fun insertGalleryFile(
    resolver: ContentResolver,
    file: File,
    mime: String,
    sharedFolder: String,
    album: String,
    onFailure: (GalleryWriteStep) -> Unit = {},
): Boolean {
    val collection = if (mime.startsWith("video/")) MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        else MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
    val stamp = nameStamp()
    val pending = MediaStore.MediaColumns.IS_PENDING
    val pendingWhere = "$pending = ?"
    val pendingArgs = arrayOf("1")
    return writePendingGalleryItem(
        from = { file.inputStream() },
        insert = {
            underAFreeName(file.name, stamp) { name ->
                val values = ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                    put(MediaStore.MediaColumns.MIME_TYPE, mime)
                    put(MediaStore.MediaColumns.RELATIVE_PATH, "$sharedFolder/$album")
                    put(pending, 1)
                }
                resolver.insert(collection, values)?.also { item ->
                    // Never write to or clean up an unexpected collection or foreign URI.
                    if (item.scheme != collection.scheme || item.authority != collection.authority ||
                        item.pathSegments.dropLast(1) != collection.pathSegments ||
                        item.lastPathSegment?.toLongOrNull()?.let { it >= 0L } != true)
                        throw IOException("MediaStore did not return a single inserted item")
                }
            }
        },
        open = { item ->
            resolver.openFileDescriptor(item, "wt")?.let { ParcelFileDescriptor.AutoCloseOutputStream(it) }
        },
        verify = { item, expected ->
            val descriptor = resolver.openFileDescriptor(item, "r") ?: throw IOException("Pending image/video could not be opened for verification")
            descriptor.use {
                if (it.statSize != expected)
                    throw IOException("Pending image/video size is ${it.statSize}; expected $expected bytes")
            }
        },
        publish = { item ->
            underAFreeName(file.name, stamp) { name ->
                val show = ContentValues().apply {
                    if (name != file.name) put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                    put(pending, 0)
                }
                resolver.update(item, show, pendingWhere, pendingArgs)
            }
        },
        removePending = { item -> resolver.delete(item, pendingWhere, pendingArgs) },
        failed = { step, error ->
            onFailure(step)
            AppLog.e("ProCraft", "Gallery save $step: ${file.name} ($mime)", error)
        },
    )
}

/** The actual transaction owner; callbacks model provider behaviour, not a successful write. */
internal enum class GalleryWriteStep(val reason: String) {
    SOURCE("export unavailable"),
    INSERT("couldn't create media item"),
    OPEN("destination unavailable"),
    COPY("write interrupted"),
    CLOSE("couldn't finish writing"),
    VERIFY("size not verified"),
    PUBLISH("couldn't publish"),
    CLEANUP("cleanup unconfirmed"),
}

internal fun <T : Any> writePendingGalleryItem(
    from: () -> FileInputStream,
    insert: () -> T?,
    open: (T) -> OutputStream?,
    verify: (T, Long) -> Unit,
    publish: (T) -> Int,
    removePending: (T) -> Int,
    failed: (GalleryWriteStep, Throwable) -> Unit,
): Boolean {
    var step = GalleryWriteStep.SOURCE
    var inserted: T? = null
    var expected = 0L
    var published = false
    try {
        // Opening the source before creating a row also pins the descriptor for this transfer.
        from().use { input ->
            expected = input.channel.size()
            if (expected <= 0L) throw IOException("Export is empty")
            step = GalleryWriteStep.INSERT
            val item = insert() ?: throw IOException("MediaStore insert returned no item")
            inserted = item
            step = GalleryWriteStep.OPEN
            val output = open(item) ?: throw IOException("MediaStore returned no writable descriptor")
            output.use {
                step = GalleryWriteStep.COPY
                copyExportExactly(input, it, expected)
                it.flush()
                step = GalleryWriteStep.CLOSE
            }
        }
        val item = checkNotNull(inserted)
        step = GalleryWriteStep.VERIFY
        verify(item, expected)
        step = GalleryWriteStep.PUBLISH
        val count = publish(item)
        if (count != 1) throw IOException("MediaStore published $count items; expected one")
        published = true
        return true
    } catch (error: Exception) {
        failed(step, error)
        return false
    } finally {
        if (!published) inserted?.let { item ->
            try {
                // Only the exact returned insertion, still pending. Do not delete a row that
                // may already have been published (e.g. binder lost its update response).
                val count = removePending(item)
                if (count != 1) throw IOException("MediaStore removed $count pending items; cleanup unconfirmed")
            } catch (error: Exception) {
                failed(GalleryWriteStep.CLEANUP, error)
            }
        }
    }
}

/** Bounded streaming copy from a previously opened source: EOF must match its admitted size. */
internal fun copyExportExactly(input: InputStream, output: OutputStream, expected: Long) {
    if (expected <= 0L) throw IOException("Export is empty")
    val buffer = ByteArray(64 * 1024)
    var left = expected
    while (left != 0L) {
        val count = input.read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
        if (count <= 0) throw IOException("Export ended after ${expected - left} of $expected bytes")
        output.write(buffer, 0, count)
        left -= count.toLong()
    }
    if (input.read() != -1) throw IOException("Export changed size while being saved")
}

/**
 * The exported files' paths [intent] asks the share sheet's Save to Gallery or Save to device to
 * save: the list its own choice carries (in [extra]), else the files behind this app's links the
 * intent shares. Some phones' share sheets (a Xiaomi's, #507) start the extra choices with the
 * shared intent itself, their own extras dropped: nothing was saved, every time.
 */
internal fun askedPaths(context: Context, intent: Intent, extra: String): Array<String> {
    runCatching { intent.getStringArrayExtra(extra) }.getOrNull()?.takeIf { it.isNotEmpty() }?.let { return it }
    val links = buildList {
        runCatching { androidx.core.content.IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java) }
            .getOrNull()?.let { add(it) }
        runCatching { androidx.core.content.IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java) }
            .getOrNull()?.let { addAll(it) }
        intent.clipData?.let { clip -> (0 until clip.itemCount).mapNotNullTo(this) { clip.getItemAt(it).uri } }
    }
    val full = context.packageName + ".files"
    val mini = context.packageName + ".minishare"
    val exports = File(context.cacheDir, "exports")
    val shared = File(context.cacheDir, "shared")
    return links.asSequence()
        .filter { it.scheme == "content" }
        .mapNotNull { link ->
            when (link.authority) {
                full -> exportedFile(exports, link.path, "exports")
                mini -> exportedFile(shared, link.path, "shared")
                else -> null
            }?.absolutePath
        }
        .distinct()
        .toList()
        .toTypedArray()
}

/**
 * The exported file in [exports] a link of this app's file provider names by its [path] (decoded,
 * as `Uri.getPath` gives it: `/exports/…` or Mini's `/shared/…`); none outside the matching root.
 */
internal fun exportedFile(exports: File, path: String?, alias: String = "exports"): File? {
    val root = "$alias/"
    val rest = path?.removePrefix("/")?.takeIf { it.startsWith(root) }?.removePrefix(root)
    if (rest.isNullOrEmpty()) return null
    return runCatching {
        if (java.nio.file.Files.isSymbolicLink(exports.toPath())) return@runCatching null
        val directory = exports.canonicalFile
        val actual = File(exports, rest).canonicalFile
        actual.takeIf { it != directory && it.toPath().startsWith(directory.toPath()) }
    }.getOrNull()
}

/** What [intent] carried, for the log when it named nothing to save: its action, type and extras' keys. */
internal fun describeAsk(intent: Intent): String =
    "action ${intent.action}, type ${intent.type}, extras ${runCatching { intent.extras?.keySet()?.sorted() }.getOrNull()}, " +
        "clip items ${intent.clipData?.itemCount ?: 0}"

/**
 * [attempt] with [name], and if the media store has no place left for it with [name] dated: from the
 * 33rd file of one name on (every "Untitled Artwork.png"), it refuses to number another.
 */
internal fun <T> underAFreeName(name: String, stamp: String, attempt: (String) -> T): T = try {
    attempt(name)
} catch (error: IllegalStateException) {
    // AOSP's exhausted unique-name search is not a generic provider/permission failure.
    if (error.message?.startsWith("Failed to build unique file") != true) throw error
    attempt(datedName(name, stamp))
}

/** [name] with [stamp] before its extension. */
internal fun datedName(name: String, stamp: String): String {
    val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
    return "${name.substring(0, dot)} $stamp${name.substring(dot)}"
}

/** Now as a file name takes it: "2026-01-31 09.05.00". */
internal fun nameStamp(): String =
    java.time.LocalDateTime.now().format(java.time.format.DateTimeFormatter.ofPattern("yyyy-MM-dd HH.mm.ss", java.util.Locale.ROOT))

/** What is said once [saved] of [of] files have gone to the gallery. */
internal fun gallerySavedNote(saved: Int, of: Int): String = when {
    saved == of && saved == 1 -> tr("Saved to Gallery")
    saved == of -> tr("{0} saved to Gallery", saved)
    saved == 0 -> tr("Couldn't save to Gallery")
    else -> tr("Saved {0} of {1} to Gallery", saved, of)
}

/**
 * Downloads is an explicit alternative in the system's single-document picker, not a silent
 * second write. Android 11+ may disallow selecting its root with a multi-file tree picker.
 */
internal fun galleryFallback(note: String, count: Int): String = note + "\n" +
    if (count == 1) tr("Try {0} → Downloads.", tr("Save to device"))
    else tr("Try {0} and choose a folder.", tr("Save to device"))

/** Whether files of type [mime] can go to the gallery: the pictures and videos gallery apps show. */
internal fun savesToGallery(mime: String): Boolean = GallerySaveContract.supports(mime)

/** A name in [dir] no file has yet: [name] itself, else with " (2)", " (3)" … before its extension. */
internal fun freeName(dir: File, name: String): File {
    val first = File(dir, name)
    if (!first.exists()) return first
    val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
    val (stem, ext) = name.substring(0, dot) to name.substring(dot)
    return generateSequence(2) { it + 1 }.map { File(dir, "$stem ($it)$ext") }.first { !it.exists() }
}
