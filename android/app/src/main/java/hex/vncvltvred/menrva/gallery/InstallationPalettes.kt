package hex.vncvltvred.menrva.gallery

import android.app.Application
import android.graphics.Bitmap
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue
import hex.vncvltvred.menrva.canvas.paletteFromSelectedSource
import hex.vncvltvred.menrva.core.Palettes
import hex.vncvltvred.menrva.core.PreparedPalette
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** One process owner per installation's file, not per Activity or ViewModel. */
internal class PaletteInstallations<T> {
    private val owners = mutableMapOf<String, T>()

    @Synchronized
    fun forFile(path: String, open: () -> T): T = owners.getOrPut(path, open)
}

/** The rows and their active index always come from the same Main-thread publication. */
internal class PaletteSnapshot(val rows: List<Palette>, val active: Int, val rowsEpoch: ULong)

internal enum class PaletteNotice { NotKept, FileUnread, PictureUnread, PhotoEmpty, TooLarge }

internal enum class PaletteRead { Added, Unread, TooLarge }
private enum class PaletteSourceKind { Swatches, Picture, FileOrPicture }

internal enum class PaletteInsertion { None, Front, Append }

/** Resolve only the actual published row; equal swatches can be separate deliberate imports. */
internal fun publishedPaletteIndex(rows: List<Palette>, preferred: Int, was: Palette?): Int? = when {
    was == null -> null
    rows.getOrNull(preferred) === was -> preferred
    else -> rows.indexOfFirst { it === was }.takeIf { it >= 0 }
}

/**
 * The retained UI publication and its process-lifetime work. Only Main may change or present it.
 * No Activity is retained after it leaves; a warning that meets neither interface waits for one.
 */
internal class PalettePublication(
    val scope: CoroutineScope,
    private val read: () -> PaletteSnapshot,
    private val failed: () -> Boolean,
) {
    var snapshot by mutableStateOf(read(), referentialEqualityPolicy())
        private set
    private val presenters = linkedMapOf<Any, (List<PaletteNotice>) -> Unit>()
    private val notices = linkedSetOf<PaletteNotice>()

    fun refresh(changed: Boolean = false, insertion: PaletteInsertion = PaletteInsertion.None) {
        val previous = snapshot
        var next = read()
        // The native row epoch distinguishes a default-only choice from a replaced/merged list,
        // even when its displayed rows look equal. Only one known local insertion may also carry
        // exact previous objects to new positions; a foreign row adoption advances the epoch again.
        val oneLocalChange = next.rowsEpoch == previous.rowsEpoch + 1UL
        if (next.rowsEpoch == previous.rowsEpoch && next.rows == previous.rows) {
            next = PaletteSnapshot(previous.rows, next.active, next.rowsEpoch)
        } else if (oneLocalChange && insertion == PaletteInsertion.Front &&
            next.rows.size == previous.rows.size + 1 && next.rows.drop(1) == previous.rows
        ) {
            next = PaletteSnapshot(listOf(next.rows.first()) + previous.rows, next.active, next.rowsEpoch)
        } else if (oneLocalChange && insertion == PaletteInsertion.Append &&
            next.rows.size > previous.rows.size && next.rows.take(previous.rows.size) == previous.rows
        ) {
            next = PaletteSnapshot(previous.rows + next.rows.drop(previous.rows.size), next.active, next.rowsEpoch)
        }
        if (changed || next.rowsEpoch != previous.rowsEpoch || next.rows != previous.rows || next.active != previous.active) {
            snapshot = next
        }
        if (failed()) report(PaletteNotice.NotKept)
    }

    fun <T> change(insertion: PaletteInsertion = PaletteInsertion.None, write: () -> T): T {
        val result = write()
        refresh(changed = true, insertion = insertion)
        return result
    }

    fun present(owner: Any, show: (List<PaletteNotice>) -> Unit) {
        presenters.remove(owner)
        presenters[owner] = show
        refresh()
        deliver()
    }

    fun dismiss(owner: Any) {
        presenters.remove(owner)
        deliver()
    }

    fun report(notice: PaletteNotice) {
        notices += notice
        deliver()
    }

    private fun deliver() {
        val show = presenters.values.lastOrNull() ?: return
        if (notices.isEmpty()) return
        val pending = notices.toList()
        notices.clear()
        show(pending)
    }
}

/**
 * The shared palette library in this installed app. Full and Mini switch Activities, not files.
 * Decode on IO, then serialize the short native mutation and the list/default publication on Main.
 * An accepted global import does not belong to the ViewModel that happened to pick its source.
 */
internal class InstallationPalettes private constructor(private val app: Application, path: String) {
    private val store = Palettes.open(path)
    private val publication = PalettePublication(
        CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate),
        read = {
            val native = store.mobilePaletteSnapshot()
            val rows = native.rows.map { p -> Palette(p.name, List(PALETTE_SLOTS) { i -> p.colors.getOrNull(i)?.toInt() }) }
            PaletteSnapshot(rows, native.active.toInt(), native.rowsEpoch)
        },
        failed = { store.takeFailure() != null },
    )
    private val preparing = Mutex()

    val snapshot: PaletteSnapshot get() = publication.snapshot

    fun present(owner: Any, show: (List<PaletteNotice>) -> Unit) = publication.present(owner, show)
    fun dismiss(owner: Any) = publication.dismiss(owner)
    fun takeUnread(): String? = store.takeUnread()

    fun add() = publication.change(PaletteInsertion.Append) { store.add() }
    fun addNamedFirst(name: String): Boolean = publication.change(PaletteInsertion.Front) { store.addNamedFirst(name) }
    fun restoreExamples() = publication.change(PaletteInsertion.Append) { store.restoreExamples() }
    fun rename(i: Int, name: String) = publication.change { store.rename(i.toUInt(), name) }
    fun duplicate(i: Int) = publication.change { store.duplicate(i.toUInt()) }
    fun delete(i: Int) = publication.change { store.delete(i.toUInt()) }
    fun chooseDefault(i: Int) = publication.change { store.chooseDefault(i.toUInt()) }
    fun setSwatch(i: Int, slot: Int, rgb: Int?) = publication.change { store.setSwatch(i.toUInt(), slot.toUInt(), rgb?.toUInt()) }

    /** Resolve the small swatches payload before the sharing coroutine can suspend or its index move. */
    fun swatchesFile(i: Int, was: Palette): ByteArray? =
        publishedPaletteIndex(snapshot.rows, i, was)?.let { store.swatchesFile(it.toUInt()) }

    private suspend fun prepared(first: Boolean, admit: () -> Boolean = { true }, read: suspend () -> PreparedPalette?): PaletteRead =
        preparing.withLock {
            if (!admit()) return@withLock PaletteRead.Unread
            var draft: PreparedPalette? = null
            var tooLarge = false
            try {
                withContext(Dispatchers.IO) {
                    draft = try {
                        read()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: PaletteSourceTooLarge) {
                        tooLarge = true
                        null
                    } catch (_: Throwable) {
                        null
                    }
                }
                // No suspension from admission to publication. A camera tied to an old canvas
                // cannot commit after leaving it; ordinary global picker imports have no canvas owner.
                if (!admit()) return@withLock PaletteRead.Unread
                if (tooLarge) return@withLock PaletteRead.TooLarge
                val p = draft ?: return@withLock PaletteRead.Unread
                val added = publication.change(if (first) PaletteInsertion.Front else PaletteInsertion.Append) {
                    if (first) store.commitPreparedFirst(p) else store.commitPreparedAppend(p)
                }
                if (added) PaletteRead.Added else PaletteRead.Unread
            } finally {
                draft?.destroy()
            }
        }

    private fun fileName(uri: Uri): String? = runCatching {
        app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }
    }.getOrNull()

    private fun picture(source: PaletteSource): PreparedPalette? {
        val bitmap = source.picture() ?: return null
        return try {
            store.preparePaletteArgb(paletteArgb(bitmap))
        } finally {
            bitmap.recycle()
        }
    }

    /** One accepted URI, one provider open; classification and both picture reads use this same stage. */
    private suspend fun readSource(
        uri: Uri,
        first: Boolean,
        kind: PaletteSourceKind,
        admit: () -> Boolean = { true },
    ): PaletteRead = prepared(first, admit) {
        val context = currentCoroutineContext()
        val source = PaletteSource.capture(app.cacheDir, { app.contentResolver.openInputStream(uri) }, { context.ensureActive() })
            ?: return@prepared null
        source.use {
            val name = if (kind == PaletteSourceKind.Picture) null else fileName(uri)
            context.ensureActive()
            fun swatches(s: PaletteSource): PreparedPalette? =
                s.swatchesBytes()?.let { bytes -> runCatching { store.preparePaletteFile(bytes, name) }.getOrNull() }
            when (kind) {
                PaletteSourceKind.Swatches -> swatches(source)
                PaletteSourceKind.Picture -> picture(source)
                PaletteSourceKind.FileOrPicture -> {
                    if (source.length > PALETTE_SWATCH_FILE_MAX) {
                        // A large image does not need its encoded file held in JNI memory merely
                        // to rule out a swatch package. A large non-image is explicitly refused.
                        picture(source) ?: throw PaletteSourceTooLarge()
                    } else {
                        paletteFromSelectedSource(source, { swatches(it) }, { picture(it) })
                    }
                }
            }
        }
    }

    private fun settled(read: PaletteRead, unread: PaletteNotice, added: () -> Unit = {}) {
        when (read) {
            PaletteRead.Added -> added()
            PaletteRead.Unread -> publication.report(unread)
            PaletteRead.TooLarge -> publication.report(PaletteNotice.TooLarge)
        }
    }

    /**
     * A palette already classified by Gallery: ownership of its exact stage transfers here.
     * Neither a later provider open nor a second archive copy is needed. A caller can cease
     * awaiting it; explicit admission retirement is checked again before publication.
     */
    fun importStagedSwatches(
        source: PaletteSource,
        name: String?,
        first: Boolean,
        admit: () -> Boolean = { true },
        after: (PaletteRead) -> Unit = {},
    ): kotlinx.coroutines.Deferred<PaletteRead> {
        val job = try {
            publication.scope.async {
                val read = try {
                    prepared(first, admit) {
                        source.swatchesBytes()?.let { bytes -> runCatching { store.preparePaletteFile(bytes, name) }.getOrNull() }
                    }
                } finally {
                    withContext(NonCancellable + Dispatchers.IO) { source.close() }
                }
                read.also(after)
            }
        } catch (e: Throwable) {
            source.close()
            throw e
        }
        // Even if a canceled scope never entered the job, its admitted stage is released.
        job.invokeOnCompletion { source.close() }
        return job
    }

    fun miniFromStage(source: PaletteSource, name: String?, added: () -> Unit) =
        importStagedSwatches(source, name, first = true, after = { settled(it, PaletteNotice.FileUnread, added) })

    /** Full's New from file: only a refused swatch parse of the captured source tries its image. */
    fun fullFromFile(uri: Uri) = publication.scope.launch {
        settled(readSource(uri, first = false, kind = PaletteSourceKind.FileOrPicture), PaletteNotice.PictureUnread)
    }

    /** Mini's New from file: its actual prepared row becomes the first and active palette. */
    fun miniFromFile(uri: Uri, added: () -> Unit) = publication.scope.launch {
        settled(readSource(uri, first = true, kind = PaletteSourceKind.Swatches), PaletteNotice.FileUnread, added)
    }

    fun fromPicture(uri: Uri, first: Boolean, added: () -> Unit = {}) = publication.scope.launch {
        settled(readSource(uri, first, PaletteSourceKind.Picture), PaletteNotice.PictureUnread, added)
    }

    fun fromPhoto(bitmap: Bitmap, added: () -> Unit) = publication.scope.launch {
        val read = prepared(first = true) {
            if (bitmap.width.toLong() * bitmap.height > PALETTE_PICTURE_MOST) throw PaletteSourceTooLarge()
            store.preparePaletteArgb(paletteArgb(bitmap))
        }
        settled(read, PaletteNotice.PhotoEmpty, added)
    }

    /** Full camera capture still belongs to its initiating canvas and temporary-file lifetime. */
    suspend fun cameraPicture(uri: Uri, admit: () -> Boolean): PaletteRead =
        readSource(uri, first = false, kind = PaletteSourceKind.Picture, admit = admit)

    companion object {
        private val installations = PaletteInstallations<InstallationPalettes>()

        fun forApp(app: Application): InstallationPalettes {
            val path = File(app.filesDir, "palettes.json").absolutePath
            return installations.forFile(path) { InstallationPalettes(app, path) }
        }
    }
}
