package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.core.BrushFileReading
import hex.vncvltvred.menrva.core.GalleryCreationDestination
import hex.vncvltvred.menrva.gallery.GalleryPaletteAdmission
import java.util.Collections

/**
 * One admitted Full import, including its suspended filename lookup and whole
 * batch. Only Main claims, cancels and retires the slot; IO observes its own
 * volatile cancellation/progress and never the next operation's fields.
 */
internal class FullImportOwner<R> {
    class Ticket<R> internal constructor() {
        val identity = Any()
        val paletteAdmission = GalleryPaletteAdmission()
        @Volatile var cancelled = false
            private set
        @Volatile var progress = 0f
        @Volatile var copyNoRoom = false
        var destination: GalleryCreationDestination? = null
        val made: MutableList<R> = Collections.synchronizedList(mutableListOf<R>())
        var reading: BrushFileReading? = null
        var notice: Pair<String?, String>? = null
        var card = Any()
            private set

        fun startCard(): Any {
            card = Any()
            progress = 0f
            copyNoRoom = false
            made.clear()
            reading = null
            notice = null
            return card
        }

        internal fun cancel() {
            cancelled = true
            paletteAdmission.cancel()
        }
    }

    private var current: Ticket<R>? = null
    val busy: Boolean get() = current != null

    fun claim(): Ticket<R>? {
        if (current != null) return null
        return Ticket<R>().also { current = it }
    }

    fun owns(ticket: Ticket<R>): Boolean = current === ticket

    fun ownsCard(ticket: Ticket<R>, card: Any): Boolean = owns(ticket) && ticket.card === card

    fun cancel(identity: Any, card: Any): Boolean {
        val ticket = current ?: return false
        if (ticket.identity !== identity || ticket.card !== card || ticket.cancelled) return false
        ticket.cancel()
        return true
    }

    fun finish(ticket: Ticket<R>): Boolean {
        if (current !== ticket) return false
        current = null
        return true
    }
}
