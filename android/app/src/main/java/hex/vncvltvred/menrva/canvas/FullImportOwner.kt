package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.core.BrushFileReading
import hex.vncvltvred.menrva.gallery.GalleryPaletteAdmission
import java.io.File
import java.util.Collections

/**
 * One admitted Full import, including its suspended filename lookup and whole
 * batch. Only Main claims, cancels and retires the slot; IO observes its own
 * volatile cancellation/progress and never the next operation's fields.
 */
internal class FullImportOwner {
    class Ticket internal constructor() {
        val identity = Any()
        val paletteAdmission = GalleryPaletteAdmission()
        @Volatile var cancelled = false
            private set
        @Volatile var progress = 0f
        @Volatile var copyNoRoom = false
        val made: MutableList<File> = Collections.synchronizedList(mutableListOf<File>())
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

    private var current: Ticket? = null
    val busy: Boolean get() = current != null

    fun claim(): Ticket? {
        if (current != null) return null
        return Ticket().also { current = it }
    }

    fun owns(ticket: Ticket): Boolean = current === ticket

    fun ownsCard(ticket: Ticket, card: Any): Boolean = owns(ticket) && ticket.card === card

    fun cancel(identity: Any, card: Any): Boolean {
        val ticket = current ?: return false
        if (ticket.identity !== identity || ticket.card !== card || ticket.cancelled) return false
        ticket.cancel()
        return true
    }

    fun finish(ticket: Ticket): Boolean {
        if (current !== ticket) return false
        current = null
        return true
    }
}
