package hex.vncvltvred.menrva.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Imported text is an untouched source, not an edited name. Keep the well-formed draft whole:
 * the core trims first, then admits 256 Unicode scalars on Done. UTF-16 slicing here could
 * drop a surrogate half, or trimming a clipped prefix could change what the core would keep.
 */
internal class CanvasInfoTextDraft(private val original: String) {
    var text by mutableStateOf(original)
        private set

    fun change(value: String) {
        if (validScalars(value)) text = value
    }

    /** Null is untouched; an empty explicit author is still a clear. */
    fun edit(): String? = text.takeUnless { it == original }

    private fun validScalars(value: String): Boolean {
        var i = 0
        while (i < value.length) {
            val unit = value[i++]
            when (unit) {
                in '\uD800'..'\uDBFF' -> {
                    if (i == value.length || value[i] !in '\uDC00'..'\uDFFF') return false
                    i++
                }
                in '\uDC00'..'\uDFFF' -> return false
            }
        }
        return true
    }
}
