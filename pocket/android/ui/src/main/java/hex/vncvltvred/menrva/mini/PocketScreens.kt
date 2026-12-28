package hex.vncvltvred.menrva.mini

import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import hex.vncvltvred.menrva.tr
import hex.vncvltvred.menrva.core.GalleryArtwork
import hex.vncvltvred.menrva.core.GalleryEntry
import java.io.File

/** What Pocket shows: the gallery, or the artwork in [Canvas.dir] open on the canvas. */
sealed interface PocketScreen {
    data object Gallery : PocketScreen

    data class Canvas(val dir: String) : PocketScreen
}

/** Where back goes from [screen]: from the canvas to the gallery; null from the gallery (the app goes). */
fun backFrom(screen: PocketScreen): PocketScreen? = when (screen) {
    PocketScreen.Gallery -> null
    is PocketScreen.Canvas -> PocketScreen.Gallery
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
internal data class PocketGalleryPage(
    val rows: List<GalleryItem>,
    val complete: Boolean,
    val emptyStack: Boolean = false,
    val missingStack: Boolean = false,
)

/** Main-owned publication. Each request owns its exact visit, even on
 * returning to A after B. Only the captured folder goes to the native worker. */
internal class PocketGalleryListingOwner {
    class Request(val visit: Any, val folder: String?)

    sealed interface Outcome {
        data class Show(val rows: List<GalleryItem>, val incomplete: Boolean) : Outcome
        data object Unreadable : Outcome
        data object ReturnToRoot : Outcome
    }

    private var pending: Request? = null

    fun begin(visit: Any, folder: String?, screen: PocketScreen, session: Any?): Request? {
        if (screen != PocketScreen.Gallery || session != null) return null
        return Request(visit, folder).also { pending = it }
    }

    fun invalidate() {
        pending = null
    }

    fun finish(
        request: Request, visit: Any, folder: String?, screen: PocketScreen, session: Any?, page: PocketGalleryPage?,
    ): Outcome? {
        if (pending !== request || request.visit !== visit || request.folder != folder ||
            screen != PocketScreen.Gallery || session != null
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

internal data class PocketGalleryPicked<T>(val item: GalleryItem, val native: T)

/** Selection is owned by one exact listing. Pending native reviews cannot
 * add a row after it was toggled again, Select closed, or the list retired. */
internal class PocketGallerySelection<T>(private val discard: (T) -> Unit) {
    var picks by androidx.compose.runtime.mutableStateOf<List<PocketGalleryPicked<T>>>(emptyList())
        private set
    private val pending = mutableMapOf<String, Any>()

    fun toggle(item: GalleryItem, review: ((T?) -> Unit) -> Unit) {
        if (pending.remove(item.dir) != null) return
        if (picks.any { it.item === item }) {
            picks = picks.filterNot { it.item === item }
            return
        }
        val ticket = Any()
        pending[item.dir] = ticket
        review { native ->
            if (pending[item.dir] !== ticket) {
                native?.let(discard)
            } else {
                pending.remove(item.dir)
                if (native != null) picks = picks + PocketGalleryPicked(item, native)
            }
        }
    }

    fun owns(chosen: List<PocketGalleryPicked<T>>): Boolean = picks === chosen

    fun clear() {
        pending.clear()
        picks = emptyList()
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
