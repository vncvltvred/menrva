package hex.vncvltvred.menrva.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue

/** Selection, displayed confirmation and deferred execution are three
 * separate times. Only the original session/library/selection may commit. */
internal class BrushDeleteSelectionOwner<S : Any> {
    class Question<S : Any> internal constructor(
        val canvas: S, val library: ULong, val ids: List<ULong>, internal val generation: Any,
    ) {
        val identity = Any()
        internal var admitted = false
        internal var completed = false
    }

    enum class Outcome { Retired, Failed, Deleted }

    private var generation = Any()
    private val selected = mutableStateListOf<ULong>()
    val picks: List<ULong> get() = selected
    var question by mutableStateOf<Question<S>?>(null, referentialEqualityPolicy())
        private set

    private fun changed() {
        generation = Any()
        question = null
    }

    fun toggle(id: ULong) {
        changed()
        if (!selected.remove(id)) selected.add(id)
    }

    fun clear() {
        changed()
        selected.clear()
    }

    fun ask(canvas: S, library: ULong): Question<S>? {
        if (library == 0uL || selected.isEmpty()) return null
        return Question(canvas, library, selected.toList(), generation).also { question = it }
    }

    fun cancel(question: Question<S>) {
        if (this.question === question) this.question = null
    }

    private fun matches(question: Question<S>, canvas: S?, library: ULong): Boolean =
        question.canvas === canvas && question.library == library && question.generation === generation && question.ids == selected

    fun admit(question: Question<S>, canvas: S?, library: ULong): Boolean {
        if (this.question !== question) return false
        this.question = null
        if (!matches(question, canvas, library)) return false
        question.admitted = true
        return true
    }

    fun execute(question: Question<S>, canvas: S?, library: ULong, remove: (List<ULong>) -> Boolean): Outcome {
        if (!question.admitted || question.completed) return Outcome.Retired
        question.completed = true
        if (!matches(question, canvas, library)) return Outcome.Retired
        if (!remove(question.ids)) return Outcome.Failed
        clear()
        return Outcome.Deleted
    }
}
