package hex.vncvltvred.menrva.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class TextStyleScopeTest {
    @Test
    fun distinguishesWholeRangeCaretAndReversedSelection() {
        assertEquals(TextStyleScope.WHOLE, textStyleScope(0, 0, 0))
        assertEquals(TextStyleScope.WHOLE, textStyleScope(6, 0, 6))
        assertEquals(TextStyleScope.WHOLE, textStyleScope(6, 6, 0))
        assertEquals(TextStyleScope.SELECTION, textStyleScope(6, 1, 4))
        assertEquals(TextStyleScope.SELECTION, textStyleScope(6, 4, 1))
        assertEquals(TextStyleScope.TYPING, textStyleScope(6, 2, 2))
        assertEquals(TextStyleScope.TYPING, textStyleScope(6, -1, -1))
        assertEquals(TextStyleScope.TYPING, textStyleScope(6, 8, 9))
    }

    @Test
    fun unicodeFieldUsesUtf16UnitsForWholeText() {
        val text = "A😀日本語"
        assertEquals(TextStyleScope.WHOLE, textStyleScope(text.length, 0, text.length))
        assertEquals(TextStyleScope.SELECTION, textStyleScope(text.length, 1, 3))
        assertEquals(TextStyleScope.TYPING, textStyleScope(text.length, 3, 3))
    }
}
