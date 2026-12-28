package hex.vncvltvred.menrva.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue

/** Exact Main-owned row route and one-use native shared-layer offer. */
internal class SharedLayerDeleteOwner<S : Any, R : Any>(private val discard: (R) -> Unit) {
    class Target<S : Any> internal constructor(val canvas: S, val part: Int, val channel: Int, internal val visit: Any)
    class Question<S : Any, R : Any>(val target: Target<S>, val name: String, val review: R) {
        val identity = Any()
    }

    private var visit = Any()
    var question by mutableStateOf<Question<S, R>?>(null, referentialEqualityPolicy())
        private set

    fun target(canvas: S, part: Int, channel: Int): Target<S> = Target(canvas, part, channel, visit)

    fun accepts(target: Target<S>, canvas: S?, part: Int, channel: Int): Boolean =
        target.visit === visit && target.canvas === canvas && target.part == part && target.channel == channel

    fun ask(target: Target<S>, name: String, review: R): Question<S, R> {
        clear()
        return Question(target, name, review).also { question = it }
    }

    private fun clear() {
        val retired = question
        question = null
        retired?.review?.let(discard)
    }

    fun retire() {
        visit = Any()
        clear()
    }

    fun consume(question: Question<S, R>, canvas: S?, part: Int, channel: Int): Question<S, R>? {
        if (this.question !== question) return null
        this.question = null
        if (accepts(question.target, canvas, part, channel)) return question
        discard(question.review)
        return null
    }
}
