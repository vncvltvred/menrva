package hex.vncvltvred.menrva.gallery

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File

/** A distinct accepted Gallery listing, even when all displayed data compare equal. */
internal class GallerySelectionListing(entries: List<GalleryEntry>) {
    val identity = Any()
    val entries = entries.toList()
    private val byDir = this.entries.associateBy { it.dir }

    fun owns(entry: GalleryEntry): Boolean = byDir.size == entries.size && byDir[entry.dir] === entry
}

/** An explicit reviewed selection, in the displayed listing's order (a stack's captured children). */
internal class GallerySelectionRequest(
    private val listingIdentity: Any, val visit: Any, val revision: Any, entries: List<GalleryEntry>,
) {
    val entries = entries.toList()
    val artworks = this.entries.flatMap { entry ->
        when (entry) {
            is Artwork -> listOf(entry)
            is Stack -> entry.artworks
        }
    }

    fun matches(current: GallerySelectionListing): Boolean =
        listingIdentity === current.identity && entries.isNotEmpty() && entries.all(current::owns)
}

/** Main-thread UI owner: the picked rows are actual objects, not names to resolve in a later listing. */
internal class GallerySelectionOwner {
    private var listing: GallerySelectionListing? = null
    private val selected = mutableStateMapOf<File, GalleryEntry>()
    var visit by mutableStateOf<Any?>(null)
        private set
    var revision by mutableStateOf(Any())
        private set

    fun begin(current: GallerySelectionListing) {
        listing = current
        selected.clear()
        visit = Any()
        revision = Any()
    }

    fun end() {
        listing = null
        selected.clear()
        visit = null
        revision = Any()
    }

    /** Keep Select available but require new taps after an accepted listing replacement. */
    fun reconcile(current: GallerySelectionListing): Boolean {
        if (listing == null || listing === current) return false
        val wasSelected = selected.isNotEmpty()
        begin(current)
        return wasSelected
    }

    fun chosen(shown: GallerySelectionListing, entry: GalleryEntry): Boolean =
        listing === shown && selected[entry.dir] === entry

    fun toggle(shown: GallerySelectionListing, entry: GalleryEntry, shownVisit: Any?, current: GallerySelectionListing): Boolean {
        if (shown !== current || listing !== shown || visit == null || visit !== shownVisit || !shown.owns(entry)) return false
        if (selected[entry.dir] === entry) selected.remove(entry.dir) else selected[entry.dir] = entry
        revision = Any()
        return true
    }

    fun capture(current: GallerySelectionListing): GallerySelectionRequest? {
        val active = visit ?: return null
        if (listing !== current || selected.isEmpty()) return null
        val ordered = current.entries.filter { selected[it.dir] === it }
        if (ordered.size != selected.size) return null
        return GallerySelectionRequest(current.identity, active, revision, ordered)
    }

    fun accepts(request: GallerySelectionRequest, current: GallerySelectionListing): Boolean =
        listing === current && visit === request.visit && revision === request.revision && request.matches(current)
}
