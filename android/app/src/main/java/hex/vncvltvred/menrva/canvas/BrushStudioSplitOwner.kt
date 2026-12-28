package hex.vncvltvred.menrva.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue

/** An Uncombine question belongs to a visit of the actual native studio brush. */
internal class BrushStudioSplitOwner<S : Any> {
    class Visit<S : Any> internal constructor(val canvas: S, val library: ULong, val brush: ULong)
    class Question<S : Any> internal constructor(val visit: Visit<S>) {
        internal var admitted = false
        internal var completed = false
    }

    var visit by mutableStateOf<Visit<S>?>(null, referentialEqualityPolicy())
        private set
    var question by mutableStateOf<Question<S>?>(null, referentialEqualityPolicy())
        private set

    fun begin(canvas: S, library: ULong, brush: ULong?) {
        retire()
        if (library != 0uL && brush != null && brush != 0uL) visit = Visit(canvas, library, brush)
    }

    fun retire() {
        question = null
        visit = null
    }

    fun ask(visit: Visit<S>) {
        if (this.visit === visit) question = Question(visit)
    }

    fun cancel(question: Question<S>) {
        if (this.question === question) this.question = null
    }

    private fun matches(question: Question<S>, canvas: S?, library: ULong): Boolean =
        visit === question.visit && question.visit.canvas === canvas && question.visit.library == library

    fun admit(question: Question<S>, canvas: S?, library: ULong): Boolean {
        if (this.question !== question) return false
        this.question = null
        if (!matches(question, canvas, library)) return false
        question.admitted = true
        return true
    }

    fun execute(question: Question<S>, canvas: S?, library: ULong, split: (Visit<S>) -> Boolean): Boolean {
        if (!question.admitted || question.completed) return false
        question.completed = true
        if (!matches(question, canvas, library)) return false
        if (!split(question.visit)) return false
        retire()
        return true
    }
}
