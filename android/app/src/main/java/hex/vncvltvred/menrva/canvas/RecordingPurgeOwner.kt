package hex.vncvltvred.menrva.canvas

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue

/** Main-owned recording target and one-use Purge/Don't Purge question. */
internal class RecordingPurgeOwner<S : Any, R : Any> {
    class Target<S : Any, R : Any>(val canvas: S, val recording: R) {
        fun matches(canvas: S?, recording: R?): Boolean = this.canvas === canvas && this.recording === recording
    }

    class Question<S : Any, R : Any>(val target: Target<S, R>) {
        val identity = Any()
    }

    var question by mutableStateOf<Question<S, R>?>(null, referentialEqualityPolicy())
        private set

    fun ask(target: Target<S, R>): Question<S, R> = Question(target).also { question = it }

    fun retire() {
        question = null
    }

    fun consume(question: Question<S, R>, canvas: S?, recording: R?, stillOff: (R) -> Boolean): R? {
        if (this.question !== question) return null
        this.question = null
        val target = question.target
        return target.recording.takeIf { target.matches(canvas, recording) && stillOff(it) }
    }
}
