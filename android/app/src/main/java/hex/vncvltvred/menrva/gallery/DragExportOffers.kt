package hex.vncvltvred.menrva.gallery

import android.content.Context
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.system.Os
import android.system.OsConstants
import android.system.StructStat
import hex.vncvltvred.menrva.core.GalleryDragExportSnapshot
import hex.vncvltvred.menrva.core.GalleryMobileOpen
import java.io.File
import java.nio.file.Files
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

private const val DRAG_EXPORT_LIFETIME_MS = 15 * 60 * 1000L

/** The URI is a capability for a specific issued offer, never a Gallery path.
 * A process restart or bounded retention expiration refuses old addresses. */
internal class DragExportAddresses<T : Any>(
    private val onRetire: (T) -> Unit,
    private val now: () -> Long = SystemClock::elapsedRealtime,
    private val nonce: String = UUID.randomUUID().toString(),
    private val maximum: Int = 16,
    private val lifetimeMs: Long = DRAG_EXPORT_LIFETIME_MS,
) {
    internal class Offer<T>(val token: String, val names: Map<String, String>, val created: Long, val value: T)
    private val offers = LinkedHashMap<String, Offer<T>>()
    private var sequence = 0L

    init { require(maximum > 0 && lifetimeMs > 0) }

    private fun expire(at: Long, removed: MutableList<T>) {
        val iter = offers.values.iterator()
        while (iter.hasNext()) {
            val offer = iter.next()
            if (at - offer.created > lifetimeMs) {
                removed += offer.value
                iter.remove()
            }
        }
    }

    fun issue(names: Map<String, String>, make: (String) -> T): Offer<T> {
        val removed = mutableListOf<T>()
        val issued = synchronized(offers) {
            val at = now()
            expire(at, removed)
            while (offers.size >= maximum) {
                val first = offers.entries.iterator()
                removed += first.next().value.value
                first.remove()
            }
            val token = "$nonce-${++sequence}"
            Offer(token, names.toMap(), at, make(token)).also { offers[token] = it }
        }
        removed.forEach(onRetire)
        return issued
    }

    fun resolve(segments: List<String>): Offer<T>? {
        if (segments.size != 4 || segments[0] != "v2") return null
        val removed = mutableListOf<T>()
        val found = synchronized(offers) {
            expire(now(), removed)
            offers[segments[1]]?.takeIf { it.names[segments[2]] == segments[3] }
        }
        removed.forEach(onRetire)
        return found
    }

    fun retire(token: String) {
        val removed = synchronized(offers) { offers.remove(token) }
        removed?.value?.let(onRetire)
    }
}

private data class DragDirectoryStamp(val device: Long, val inode: Long)

private fun dragDirectoryStamp(file: File): DragDirectoryStamp? = runCatching {
    val stat = Os.lstat(file.path)
    if (!OsConstants.S_ISDIR(stat.st_mode) || stat.st_ino == 0L) null
    else DragDirectoryStamp(stat.st_dev, stat.st_ino)
}.getOrNull()

private data class DragFileStamp(val device: Long, val inode: Long, val size: Long, val mtime: Long, val ctime: Long)

private fun dragFileStamp(stat: StructStat): DragFileStamp? =
    if (!OsConstants.S_ISREG(stat.st_mode) || stat.st_ino == 0L) null
    else DragFileStamp(stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime, stat.st_ctime)

private fun dragFileStamp(file: File): DragFileStamp? = runCatching { dragFileStamp(Os.lstat(file.path)) }.getOrNull()

/** The exact completed private output, not a cached timestamp or filename. */
internal class DragExportFile private constructor(
    private val file: File,
    private val directory: DragDirectoryStamp,
    private val original: DragFileStamp,
    private val retirement: GalleryFileRetirement?,
) {
    private fun owned(): Boolean {
        val parent = file.parentFile ?: return false
        return dragDirectoryStamp(parent) == directory && dragFileStamp(file) == original
    }

    fun size(): Long? = original.size.takeIf { owned() }

    fun open(): ParcelFileDescriptor? {
        if (!owned()) return null
        val fd = runCatching { ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY) }.getOrNull() ?: return null
        val actual = runCatching { dragFileStamp(Os.fstat(fd.fileDescriptor)) }.getOrNull()
        if (actual == original && owned()) return fd
        runCatching { fd.close() }
        return null
    }

    fun abandon() {
        val parent = file.parentFile ?: return
        if (retirement?.delete(::owned) == true && dragDirectoryStamp(parent) == directory) parent.delete()
    }

    companion object {
        fun capture(file: File): DragExportFile? {
            val parent = file.parentFile ?: return null
            val directory = dragDirectoryStamp(parent) ?: return null
            val stamp = dragFileStamp(file) ?: return null
            val retirement = GalleryFileRetirement.capture(file)
            return DragExportFile(file, directory, stamp, retirement).takeIf { it.owned() }
        }
    }
}

/** A native snapshot is taken only for an external read. Multiple formats
 * reuse it, and any time-lapse video packing is confined to that copy. */
internal class DragExportOffer(
    private val token: String,
    private val store: ArtworkStore,
    private val review: GalleryMobileOpen,
    private val formats: Set<String>,
) {
    private val lock = Any()
    private val retired = AtomicBoolean(false)
    private val expiryLock = Any()
    private var expiry: ScheduledFuture<*>? = null
    private var snapshot: GalleryDragExportSnapshot? = null
    private var attempted = false
    private val outputs = ConcurrentHashMap<String, DragExportFile>()

    fun size(format: String): Long? = if (retired.get()) null else outputs[format]?.size()

    fun scheduleExpiry(expire: () -> Unit) {
        synchronized(expiryLock) {
            if (!retired.get()) expiry = expirations.schedule({ expire() }, DRAG_EXPORT_LIFETIME_MS + 1, TimeUnit.MILLISECONDS)
        }
    }

    fun open(context: Context, format: String, name: String): ParcelFileDescriptor? = synchronized(lock) {
        if (retired.get()) return@synchronized null
        outputs[format]?.let { return@synchronized it.open() }
        val cached = runCatching {
            val root = File(context.cacheDir, "drags-v2")
            if (!root.isDirectory && !root.mkdirs()) return@synchronized null
            root.canonicalFile
        }.getOrNull() ?: return@synchronized null
        if (!attempted) {
            attempted = true
            snapshot = runCatching { store.stageDragExport(review, File(cached, "source-$token"), hex.vncvltvred.menrva.canvas.CanvasViewModel.OWN_LABEL in formats) }.getOrNull()
        }
        val source = snapshot?.path()?.let(::File) ?: return@synchronized null
        if (retired.get()) return@synchronized null
        val folder = runCatching { Files.createTempDirectory(cached.toPath(), "output-").toFile() }.getOrNull() ?: return@synchronized null
        val directory = dragDirectoryStamp(folder) ?: return@synchronized null
        val file = File(folder, name)
        if (file.parentFile != folder || file.exists()) return@synchronized null
        val failure = exportArtwork(source, format, file, going = { !retired.get() })
        if (dragDirectoryStamp(folder) != directory) return@synchronized null
        if (failure != null) {
            // No recursive cleanup or ownership claim over an uncertain
            // failed export. An empty exclusive directory can be retired.
            folder.delete()
            return@synchronized null
        }
        val made = DragExportFile.capture(file) ?: return@synchronized null
        if (retired.get() || snapshot?.path() == null) {
            made.abandon()
            return@synchronized null
        }
        outputs[format] = made
        val fd = made.open()
        // A single-format drag never holds a full source copy after its
        // first completed output. Once all offered formats are complete,
        // their immutable exact files alone are enough for retained URIs.
        if (outputs.keys.containsAll(formats)) {
            val done = snapshot
            snapshot = null
            cleanup.execute { done?.destroy() }
        }
        fd
    }

    /** Do not block the drag UI on a native render that is winding down. */
    fun retire() {
        if (!retired.compareAndSet(false, true)) return
        synchronized(expiryLock) {
            expiry?.cancel(false)
            expiry = null
        }
        cleanup.execute {
            synchronized(lock) {
                try {
                    outputs.values.forEach { runCatching { it.abandon() } }
                    outputs.clear()
                    snapshot?.destroy()
                    snapshot = null
                } finally {
                    review.destroy()
                }
            }
        }
    }

    private companion object {
        val cleanup = Executors.newSingleThreadExecutor()
        val expirations = ScheduledThreadPoolExecutor(1).apply { removeOnCancelPolicy = true }
    }
}
