package hex.vncvltvred.menrva.ui

import android.graphics.BitmapFactory
import android.system.Os
import android.system.OsConstants
import android.util.LruCache
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import hex.vncvltvred.menrva.DeviceSaveSource
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The native listing's exact source folder and revision, in one gallery/ViewModel. */
internal data class GalleryThumbnailKey(val artworkDir: String, val modifiedMs: Long, val galleryVersion: Int)

internal data class GalleryThumbnailStamp(
    val directory: Pair<Long, Long>,
    val marker: List<Long>,
    val png: List<Long>,
)

internal data class GalleryThumbnailFrame<Picture : Any>(val stamp: GalleryThumbnailStamp, val picture: Picture)

/** The one actual opened PNG and its original artwork source. No second path-based decode. */
internal class GalleryThumbnailSource private constructor(
    private val directory: File,
    private val marker: DeviceSaveSource,
    private val png: DeviceSaveSource,
    val stamp: GalleryThumbnailStamp,
) {
    private fun stillAvailable(): Boolean =
        directoryIdentity(directory) == stamp.directory && marker.stillAvailable() && png.stillAvailable()

    fun decode(): GalleryThumbnailFrame<ImageBitmap>? = runCatching {
        if (!stillAvailable()) return@runCatching null
        png.open().use { input ->
            val bitmap = BitmapFactory.decodeFileDescriptor(input.fd) ?: return@use null
            var kept = false
            try {
                if (!png.matches(Os.fstat(input.fd)) || !stillAvailable()) return@use null
                val picture = bitmap.asImageBitmap()
                kept = true
                GalleryThumbnailFrame(stamp, picture)
            } finally {
                if (!kept) bitmap.recycle()
            }
        }
    }.getOrNull()

    companion object {
        private fun directoryIdentity(dir: File): Pair<Long, Long>? = runCatching {
            val stat = Os.lstat(dir.absolutePath)
            if (OsConstants.S_ISDIR(stat.st_mode) && stat.st_ino != 0L) stat.st_dev to stat.st_ino else null
        }.getOrNull()

        fun capture(key: GalleryThumbnailKey): GalleryThumbnailSource? {
            val dir = File(key.artworkDir)
            val directory = directoryIdentity(dir) ?: return null
            val markerFile = File(dir, "artwork.json")
            val marker = DeviceSaveSource.capture(markerFile) ?: return null
            // The native Gallery listing reads this marker's modification time in epoch millis.
            if (markerFile.lastModified().coerceAtLeast(0L) != key.modifiedMs) return null
            val png = DeviceSaveSource.capture(File(dir, "thumbnail.png")) ?: return null
            val stamp = GalleryThumbnailStamp(directory, marker.fields().toList(), png.fields().toList())
            val source = GalleryThumbnailSource(dir, marker, png, stamp)
            return source.takeIf { it.stillAvailable() }
        }
    }
}

/** Capture and decode on IO. The caller learns a confirmed replacement before its decode starts. */
internal suspend fun readGalleryThumbnail(
    key: GalleryThumbnailKey, captured: (GalleryThumbnailStamp?) -> Unit,
): GalleryThumbnailFrame<ImageBitmap>? {
    val source = withContext(Dispatchers.IO) { GalleryThumbnailSource.capture(key) }
    captured(source?.stamp)
    return withContext(Dispatchers.IO) { source?.decode() }
}

/**
 * A ViewModel's bounded cache of completed, saved thumbnail receipts. Visible cards sharing an
 * exact revision share one live read. A slot is leased while its callers display it; abandoning
 * it retires publication even if its synchronous native decode has not actually stopped.
 *
 * All admission and publication occur on Main. The reader calls captured on that same owner.
 */
internal class GalleryThumbnailCache<Picture : Any>(
    private val scope: CoroutineScope,
    private val read: suspend (GalleryThumbnailKey, (GalleryThumbnailStamp?) -> Unit) -> GalleryThumbnailFrame<Picture>?,
) {
    internal class Slot<Picture : Any>(
        val key: GalleryThumbnailKey, cached: GalleryThumbnailFrame<Picture>?,
    ) {
        val frame = mutableStateOf(cached, referentialEqualityPolicy())
        var users = 1
        var job: Job? = null
    }

    private val kept = LruCache<GalleryThumbnailKey, GalleryThumbnailFrame<Picture>>(64)
    private val active = mutableMapOf<GalleryThumbnailKey, Slot<Picture>>()

    fun cached(key: GalleryThumbnailKey): Picture? = kept.get(key)?.picture

    fun acquire(key: GalleryThumbnailKey): Slot<Picture> {
        active[key]?.let {
            it.users++
            return it
        }
        val slot = Slot(key, kept.get(key))
        active[key] = slot
        slot.job = scope.launch {
            var observed: GalleryThumbnailStamp? = null
            val result = try {
                read(key) { stamp ->
                    if (active[key] === slot) {
                        observed = stamp
                        // Preserve an already accepted picture only while it could still be
                        // this same saved PNG. A known replacement expires it before decode.
                        if (slot.frame.value?.stamp != stamp) {
                            kept.remove(key)
                            slot.frame.value = null
                        }
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
            if (active[key] === slot) {
                val accepted = result?.takeIf { it.stamp == observed }
                if (accepted == null) kept.remove(key) else kept.put(key, accepted)
                // A current failed read is an empty frame, not the old image retroactively
                // relabelled as the replacement.
                slot.frame.value = accepted
            }
        }
        return slot
    }

    fun release(slot: Slot<Picture>) {
        slot.users--
        if (slot.users == 0 && active[slot.key] === slot) {
            active.remove(slot.key)
            slot.job?.cancel()
        }
    }
}

/** Compose's state is itself keyed: even the first frame of a different artwork/save has no
 * previous composition slot's picture. The exact source lease is released on task cancellation. */
@Composable
internal fun <Picture : Any> rememberGalleryThumbnail(cache: GalleryThumbnailCache<Picture>, key: GalleryThumbnailKey): Picture? {
    val initial = remember(cache, key) { cache.cached(key) }
    var lease by remember(cache, key) {
        mutableStateOf<GalleryThumbnailCache.Slot<Picture>?>(null, referentialEqualityPolicy())
    }
    LaunchedEffect(cache, key) {
        val slot = cache.acquire(key)
        lease = slot
        try {
            awaitCancellation()
        } finally {
            cache.release(slot)
        }
    }
    // Observe the shared accepted frame directly, including a current null. Never resurrect
    // the initial cache value once the exact live lease has settled or retired it.
    val current = lease
    return if (current == null) initial else current.frame.value?.picture
}
