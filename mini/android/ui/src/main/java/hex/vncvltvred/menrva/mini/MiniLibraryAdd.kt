package hex.vncvltvred.menrva.mini

import androidx.compose.runtime.mutableStateOf
import hex.vncvltvred.menrva.core.CanvasSessionInterface
import hex.vncvltvred.menrva.tr
import hex.vncvltvred.menrva.ui.PcIcons
import kotlinx.coroutines.delay

/**
 * The library page's "+" menu (glass, from its round button), as the tablet's library "+" has it:
 * Create new brush and Create new set, a gap, then Import from Files. A library with no sets yet
 * has nowhere to put a brush, so it offers a set first.
 */
fun libraryAddMenu(hasSets: Boolean, newBrush: () -> Unit, newSet: () -> Unit, import: () -> Unit): List<List<MenuItem>> = listOf(
    listOfNotNull(
        MenuItem(tr("Create new brush"), PcIcons.MenuNewBrush, act = newBrush).takeIf { hasSets },
        MenuItem(tr("Create new set"), PcIcons.MenuNewSet, act = newSet),
    ),
    listOf(MenuItem(tr("Import from Files"), PcIcons.MenuFolder, act = import)),
)

/** The set the library page shows: the one [asked] for (a set just made), else the brush in use's [current], kept among the [sets]. */
fun libraryShownSet(asked: Int?, current: Int, sets: Int): Int = (asked ?: current).coerceIn(0, (sets - 1).coerceAtLeast(0))

/**
 * What the library page's "+" makes. A new brush goes at the top of the set shown, is chosen and
 * opens in the brush studio, where Cancel throws it away again and Done keeps it, as the tablet's
 * does; a new set goes at the top of the library and is shown. A brush that can't be made says why.
 */
class LibraryAdding {
    /** The brush just made that the studio is open on (its number), if it is on one: Cancel throws it away. */
    var studioNew: ULong? = null
        private set

    /** A set just made, for the library page to show once it reads the library again. */
    private var shownNext: Int? = null

    /**
     * A new brush at the top of set [set] (its number) of [session]'s library, chosen, then [open]
     * (the studio on it). False, with [tell] saying why, if there is no such set to put it in.
     */
    fun newBrush(session: CanvasSessionInterface, set: ULong?, tell: (String) -> Unit, open: () -> Unit): Boolean {
        val made = set?.let { session.newBrushById(it) }
        if (made == null) {
            tell(tr("Make a set with +, then brushes in it."))
            return false
        }
        studioNew = made
        open()
        return true
    }

    /** A new empty set at the top of [session]'s library, shown next. */
    fun newSet(session: CanvasSessionInterface) {
        shownNext = session.newBrushSet().toInt()
    }

    /** The set asked to be shown, once: none after. */
    fun takeShown(): Int? = shownNext.also { shownNext = null }

    /** The studio closed, [keep] (Done) or not (Cancel): a brush just made and cancelled goes again. */
    fun studioClosed(session: CanvasSessionInterface, keep: Boolean) {
        if (!keep) studioNew?.let { session.deleteBrushById(it) }
        studioNew = null
    }
}

/**
 * Waits while something holds a brush by its place in the library ([held]: the brush studio, a question about deleting one).
 * Brushes read from a file go in above the others and move them: joined with the studio open, its Cancel put the brush back
 * in its old place, over another set's brush. Free twice in a row: the studio ends a frame after its panel goes.
 */
suspend fun untilPlacesFree(held: () -> Boolean) {
    var free = 0
    while (true) {
        free = if (held()) 0 else free + 1
        if (free == 2) return
        delay(PLACES_FREE_MS)
    }
}

/** How often [untilPlacesFree] looks. */
private const val PLACES_FREE_MS = 100L

/** A native studio visit belongs to the retained model, not one composition of its view. */
internal class StudioVisit(val session: CanvasSessionInterface, val name: String) {
    val typedName = mutableStateOf(name)
    val taperOwner = TaperPartOwner()
}

/** Back/another panel keeps the edits as before. Teardown cannot approve a still-typed name. */
internal enum class StudioExit(val keep: Boolean, val approveName: Boolean) {
    Done(true, true),
    Cancel(false, false),
    PanelClose(true, true),
    Teardown(true, false),
}

/** One explicit panel visit; reattaching its view neither opens nor ends the native studio. */
internal class StudioVisits(private val adding: LibraryAdding) {
    private var active: StudioVisit? = null

    fun current(session: CanvasSessionInterface?): StudioVisit? = active?.takeIf { it.session === session }

    fun begin(session: CanvasSessionInterface): StudioVisit? {
        active?.let { return it.takeIf { visit -> visit.session === session } }
        return StudioVisit(session, session.studioBegin()).also { active = it }
    }

    fun finish(visit: StudioVisit, exit: StudioExit): Boolean {
        if (active !== visit) return false
        active = null
        visit.taperOwner.revoke()
        endStudio(visit, adding, exit)
        return true
    }
}

/**
 * Publish an approved name while the exact native studio owner is still held.
 * In particular, changing tools must not rename the newly selected brush.
 */
private fun endStudio(visit: StudioVisit, adding: LibraryAdding, exit: StudioExit) {
    val session = visit.session
    val renamed = visit.typedName.value.trim()
    try {
        if (exit.approveName && renamed.isNotEmpty() && renamed != visit.name.trim()) {
            session.setStudioName(renamed)
        }
    } finally {
        session.studioEnd(exit.keep)
        // a brush just made and cancelled goes again
        adding.studioClosed(session, exit.keep)
    }
}
