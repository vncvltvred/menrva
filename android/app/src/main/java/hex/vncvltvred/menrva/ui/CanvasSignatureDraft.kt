package hex.vncvltvred.menrva.ui

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import kotlinx.coroutines.sync.Mutex

/** Admitted About writes are ordered across both Android interfaces. */
internal object CanvasAboutWrites {
    val lock = Mutex()
}

/** One open Canvas Info belongs to an exact session, folder and visit, not the currently visible canvas. */
internal class CanvasInfoOwner(private val session: Any, val folder: String?, val visit: Any) {
    fun matches(current: Any?, path: String?, opening: Any, open: Boolean): Boolean =
        open && current === session && folder == path && opening === visit
}

/** An unavailable old signature may look empty. Only an explicit new stroke or clear edits it. */
internal class CanvasSignatureDraft(initial: List<List<Offset>>) {
    private val drawn = mutableStateListOf<List<Offset>>().apply { addAll(initial.map { it.toList() }) }
    val strokes: List<List<Offset>> get() = drawn
    var receipt by mutableStateOf(Any())
        private set
    private var edited = false

    class Contact internal constructor(internal val receipt: Any, internal val index: Int)

    fun begin(held: Any, point: Offset): Contact? {
        if (held !== receipt || !point.x.isFinite() || !point.y.isFinite()) return null
        edited = true
        val contact = Contact(held, drawn.size)
        drawn.add(listOf(point))
        return contact
    }

    fun append(contact: Contact, point: Offset): Boolean {
        if (contact.receipt !== receipt || contact.index !in drawn.indices || !point.x.isFinite() || !point.y.isFinite()) return false
        drawn[contact.index] = drawn[contact.index] + point
        return true
    }

    fun clear() {
        // Clear is intentional even when the old signature was unavailable or empty.
        receipt = Any()
        edited = true
        drawn.clear()
    }

    /** null is untouched; an empty list is an explicit clear. Detached from live drawing state. */
    fun edit(): List<List<Float>>? = if (edited) drawn.map { stroke -> stroke.flatMap { listOf(it.x, it.y) } } else null
}

/** Both Android Canvas Info views use this same recognizer; Clear revokes a held stroke immediately. */
internal fun Modifier.signing(draft: CanvasSignatureDraft): Modifier {
    val receipt = draft.receipt
    return pointerInput(draft, receipt) {
        awaitEachGesture {
            val down = awaitFirstDown()
            if (size.width <= 0 || size.height <= 0) return@awaitEachGesture
            fun normalized(p: Offset) = Offset(p.x / size.width, p.y / size.height)
            val contact = draft.begin(receipt, normalized(down.position)) ?: return@awaitEachGesture
            down.consume()
            while (true) {
                val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                if (!ch.pressed || ch.isConsumed || !draft.append(contact, normalized(ch.position))) break
                ch.consume()
            }
        }
    }
}
