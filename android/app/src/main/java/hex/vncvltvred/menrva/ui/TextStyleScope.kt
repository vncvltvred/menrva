package hex.vncvltvred.menrva.ui

/** Character-level styling targets, not paragraph-wide alignment or leading. */
internal enum class TextStyleScope { WHOLE, SELECTION, TYPING }

/** Selection is in UTF-16 units, matching the native fields. The core converts to scalar offsets. */
internal fun textStyleScope(length: Int, first: Int, last: Int): TextStyleScope {
    val count = length.coerceAtLeast(0)
    val start = minOf(first, last).coerceIn(0, count)
    val end = maxOf(first, last).coerceIn(0, count)
    return when {
        count == 0 || start == 0 && end == count -> TextStyleScope.WHOLE
        start == end -> TextStyleScope.TYPING
        else -> TextStyleScope.SELECTION
    }
}
