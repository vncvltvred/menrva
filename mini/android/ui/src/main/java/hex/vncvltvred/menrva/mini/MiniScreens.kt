package hex.vncvltvred.menrva.mini

import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import hex.vncvltvred.menrva.tr
import hex.vncvltvred.menrva.core.GalleryArtwork
import hex.vncvltvred.menrva.core.GalleryEntry
import java.io.File
import kotlinx.coroutines.launch

/** What Mini shows: the gallery, or the artwork in [Canvas.dir] open on the canvas. */
sealed interface MiniScreen {
    data object Gallery : MiniScreen

    data class Canvas(val dir: String) : MiniScreen
}

/** Where back goes from [screen]: from the canvas to the gallery; null from the gallery (the app goes). */
fun backFrom(screen: MiniScreen): MiniScreen? = when (screen) {
    MiniScreen.Gallery -> null
    is MiniScreen.Canvas -> MiniScreen.Gallery
}

/**
 * An artwork as the gallery lists it, or a stack ([stack]) of [artworks] (in its order, the first on
 * top): a stack is named as it is and sized as its top artwork. A stack emptied stays, holding none.
 */
data class GalleryItem(
    val dir: String,
    val name: String,
    val width: Int,
    val height: Int,
    val modifiedMs: Long,
    val artworks: List<GalleryItem> = emptyList(),
    val stack: Boolean = false,
    val generatedUntitled: Boolean = false,
) {
    // Exact native projection, assigned only while constructing a published
    // UI row. It is not part of the visual data-class equality contract.
    internal var nativeEntry: GalleryEntry? = null

    val displayName: String get() = if (!isStack && generatedUntitled) tr("Untitled Artwork") else name

    val thumbnail: File get() = File(dir, "thumbnail.png")

    val isStack: Boolean get() = stack || artworks.isNotEmpty()
}

/** The native listing's actual inventory status, not an inference that an
 * unreadable or empty-looking stack is physically missing. */
internal data class MiniGalleryPage(
    val rows: List<GalleryItem>,
    val complete: Boolean,
    val emptyStack: Boolean = false,
    val missingStack: Boolean = false,
)

/** Main-owned publication. Each request owns its exact visit, even on
 * returning to A after B. Only the captured folder goes to the native worker. */
internal class MiniGalleryListingOwner {
    class Request(val visit: Any, val folder: String?)

    sealed interface Outcome {
        data class Show(val rows: List<GalleryItem>, val incomplete: Boolean) : Outcome
        data object Unreadable : Outcome
        data object ReturnToRoot : Outcome
    }

    private var pending: Request? = null

    fun begin(visit: Any, folder: String?, screen: MiniScreen, session: Any?): Request? {
        if (screen != MiniScreen.Gallery || session != null) return null
        return Request(visit, folder).also { pending = it }
    }

    fun invalidate() {
        pending = null
    }

    fun finish(
        request: Request, visit: Any, folder: String?, screen: MiniScreen, session: Any?, page: MiniGalleryPage?,
    ): Outcome? {
        if (pending !== request || request.visit !== visit || request.folder != folder ||
            screen != MiniScreen.Gallery || session != null
        ) return null
        pending = null
        if (page == null) return Outcome.Unreadable
        if (folder != null && page.rows.isEmpty() && page.missingStack) return Outcome.ReturnToRoot
        // Mini keeps a genuinely empty stack open. A complete inventory can
        // still project no rows if a child header was unreadable.
        val uncertainEmpty = folder != null && page.rows.isEmpty() && !page.emptyStack
        return Outcome.Show(page.rows, !page.complete || uncertainEmpty)
    }
}

/** The gallery's (or a stack's) [entries] in their order: an artwork a cell, a stack one cell too. */
fun galleryItems(entries: List<GalleryEntry>): List<GalleryItem> = entries.map { e ->
    when (e) {
        is GalleryEntry.Artwork -> item(e.artwork)
        is GalleryEntry.Stack -> e.artworks.map(::item).let { inside ->
            val top = inside.firstOrNull()
            GalleryItem(e.dir, e.name, top?.width ?: 1, top?.height ?: 1, inside.maxOfOrNull { it.modifiedMs } ?: 0L, inside, stack = true)
                .also { it.nativeEntry = e }
        }
    }
}

private fun item(a: GalleryArtwork) = GalleryItem(a.dir, a.name, a.width.toInt(), a.height.toInt(), a.modifiedMs, generatedUntitled = a.generatedUntitled)
    .also { it.nativeEntry = GalleryEntry.Artwork(a) }

/** One UI owner and independent accepted native-call leases. Retiring the
 * UI owner refuses new leases; existing workers keep the actual native
 * handle until they finish, even when their Gallery has been replaced. */
internal class MiniGalleryReceipt<T>(val native: T, private val discard: (T) -> Unit) {
    private var owner = true
    private var references = 1

    fun borrow(): MiniGalleryLease<T>? = synchronized(this) {
        if (!owner) null else {
            references++
            MiniGalleryLease(this)
        }
    }

    fun retire() {
        val last = synchronized(this) {
            if (!owner) return
            owner = false
            --references == 0
        }
        if (last) discard(native)
    }

    internal fun returned() {
        val last = synchronized(this) { --references == 0 }
        if (last) discard(native)
    }
}

internal class MiniGalleryLease<T> internal constructor(private val receipt: MiniGalleryReceipt<T>) {
    private val returned = java.util.concurrent.atomic.AtomicBoolean(false)
    val native: T get() = receipt.native

    fun close() {
        if (returned.compareAndSet(false, true)) receipt.returned()
    }
}

/** A tint owns exactly one examined card. Taking it transfers that same
 * offer into a sprung stack; clearing an old offer cannot retire its
 * replacement or the one already transferred out of this slot. */
internal class MiniGalleryTintSlot<T : Any>(private val discard: (T) -> Unit) {
    var current by androidx.compose.runtime.mutableStateOf<T?>(null, androidx.compose.runtime.referentialEqualityPolicy())
        private set

    fun show(offer: T) {
        if (current === offer) return
        clear()
        current = offer
    }

    fun take(offer: T): T? {
        if (current !== offer) return null
        current = null
        return offer
    }

    fun clear(offer: T? = current) {
        if (offer != null && take(offer) != null) discard(offer)
    }
}

/** A drop accepts the held row and, where relevant, the aimed/sprung
 * target together before any UI gesture can retire either native owner. */
internal class MiniGalleryDragLeases<T> private constructor(
    private val held: MiniGalleryLease<T>, private val target: MiniGalleryLease<T>?,
) {
    fun close() {
        held.close()
        target?.close()
    }

    fun launchIn(scope: kotlinx.coroutines.CoroutineScope, work: suspend (T, T?) -> Unit): kotlinx.coroutines.Job =
        scope.launch { work(held.native, target?.native) }.also { job -> job.invokeOnCompletion { close() } }

    companion object {
        fun <T> borrow(held: MiniGalleryReceipt<T>, target: MiniGalleryReceipt<T>?): MiniGalleryDragLeases<T>? {
            val source = held.borrow() ?: return null
            val destination = target?.borrow()
            if (target != null && destination == null) {
                source.close()
                return null
            }
            return MiniGalleryDragLeases(source, destination)
        }
    }
}

internal class MiniGalleryPicked<T>(val item: GalleryItem, native: T, discard: (T) -> Unit) {
    private val receipt = MiniGalleryReceipt(native, discard)
    val native: T get() = receipt.native

    fun borrow(): MiniGalleryBorrowed<T>? = receipt.borrow()?.let { MiniGalleryBorrowed(item, it) }
    fun retire() = receipt.retire()
}

internal class MiniGalleryBorrowed<T>(val item: GalleryItem, private val lease: MiniGalleryLease<T>) {
    val native: T get() = lease.native
    fun close() = lease.close()
}

/** Acquire the whole set before starting a job. A partly retired set never
 * starts work, and Job completion also handles cancellation before entry. */
internal class MiniGalleryPickBatch<T> private constructor(val rows: List<MiniGalleryBorrowed<T>>) {
    fun close() = rows.forEach { it.close() }

    fun launchIn(scope: kotlinx.coroutines.CoroutineScope, work: suspend (List<MiniGalleryBorrowed<T>>) -> Unit): kotlinx.coroutines.Job =
        scope.launch { work(rows) }.also { job -> job.invokeOnCompletion { close() } }

    companion object {
        fun <T> borrow(picks: List<MiniGalleryPicked<T>>): MiniGalleryPickBatch<T>? {
            if (picks.isEmpty()) return null
            val rows = mutableListOf<MiniGalleryBorrowed<T>>()
            for (pick in picks) {
                val row = pick.borrow()
                if (row == null) {
                    rows.forEach { it.close() }
                    return null
                }
                rows += row
            }
            return MiniGalleryPickBatch(rows)
        }
    }
}

/** A single swiped row can be awaiting a Share choice or delete confirmation.
 * The shown popup and its composing Gallery both own the exact offer. */
internal class MiniGallerySwipeOwner<T> {
    private data class Offer<T>(val shown: Any, val host: Any, val picks: List<MiniGalleryPicked<T>>)
    private var offer: Offer<T>? = null

    val shown: Any? get() = offer?.shown

    fun shownBy(host: Any): Any? = offer?.takeIf { it.host === host }?.shown

    fun hold(shown: Any, host: Any, picks: List<MiniGalleryPicked<T>>) {
        clear()
        offer = Offer(shown, host, picks)
    }

    fun retire(shown: Any?) {
        if (shown != null && offer?.shown === shown) clear()
    }

    fun clear() {
        val held = offer
        offer = null
        held?.picks?.forEach { it.retire() }
    }

    fun dispatch(shown: Any, choice: () -> Unit) {
        val held = offer?.takeIf { it.shown === shown }
        if (held != null) offer = null
        try {
            choice()
        } finally {
            held?.picks?.forEach { it.retire() }
        }
    }
}

/** Selection is owned by one exact listing. Pending native reviews cannot
 * add a row after it was toggled again, Select closed, or the list retired. */
internal class MiniGallerySelection<T>(private val discard: (T) -> Unit) {
    var picks by androidx.compose.runtime.mutableStateOf<List<MiniGalleryPicked<T>>>(emptyList())
        private set
    private val pending = mutableMapOf<String, Any>()

    fun toggle(item: GalleryItem, review: ((T?) -> Unit) -> Unit) {
        if (pending.remove(item.dir) != null) return
        picks.firstOrNull { it.item === item }?.let { retired ->
            picks = picks.filterNot { it === retired }
            retired.retire()
            return
        }
        val ticket = Any()
        pending[item.dir] = ticket
        review { native ->
            if (pending[item.dir] !== ticket) {
                native?.let(discard)
            } else {
                pending.remove(item.dir)
                if (native != null) picks = picks + MiniGalleryPicked(item, native, discard)
            }
        }
    }

    fun owns(chosen: List<MiniGalleryPicked<T>>): Boolean = picks === chosen

    fun clear() {
        pending.clear()
        val retired = picks
        picks = emptyList()
        retired.forEach { it.retire() }
    }
}

/** A stack's line under its name, as the phone writes it: "2 artworks". */
fun stackCount(n: Int): String = if (n == 1) "1 artwork" else tr("{0} artworks", n)

/** The artworks [dirs] picked among [items] stand for: a stack's are its artworks, in its order. */
fun artworksOf(items: List<GalleryItem>, dirs: Collection<String>): List<GalleryItem> =
    items.filter { it.dir in dirs }.flatMap { if (it.isStack) it.artworks else listOf(it) }

/**
 * A new canvas the size of a [width] × [height] pixel screen, upright (the narrow side across) in
 * either turn, at least 1 × 1.
 */
fun screenCanvas(width: Int, height: Int): Pair<Int, Int> =
    minOf(width, height).coerceAtLeast(1) to maxOf(width, height).coerceAtLeast(1)

/**
 * The Deleting card's lines while the gallery's artworks go: the artwork [name] going and how far
 * the delete has come ([done], 0..1). It shows at least [SHOWN_MS] (seen 0.4 s after Delete).
 */
data class Deleting(val name: String, val done: Float) {
    companion object {
        const val SHOWN_MS = 700L
    }
}
