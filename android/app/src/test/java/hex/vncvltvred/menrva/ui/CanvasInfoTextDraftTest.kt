package hex.vncvltvred.menrva.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CanvasInfoTextDraftTest {
    @Test
    fun supplementaryCombiningAndJoinedTextReachesTheScalarBudgetIntact() {
        val draft = CanvasInfoTextDraft("")
        for (text in listOf(
            " ".repeat(2) + "a".repeat(255) + "🦉x",
            "b".repeat(254) + "e\u0301x",
            "c".repeat(253) + "👩\u200D🔬x",
            "d".repeat(254) + "👩\u200D🔬",
            "x".repeat(255) + " y",
        )) {
            draft.change(text)
            assertEquals(text, draft.text)
            assertEquals(text, draft.edit())
        }
        val kept = draft.text
        draft.change("a".repeat(255) + '\uD83E')
        assertEquals(kept, draft.text)
        draft.change("\uDC00tail")
        assertEquals(kept, draft.text)
        draft.change("a\uD83E" + "tail")
        assertEquals(kept, draft.text)
    }

    @Test
    fun untouchedLongLegacyTextAndExactCombiningRepresentationRemainSeparateFromClear() {
        val legacy = "\u00A0" + "🦉".repeat(300) + "  "
        val author = CanvasInfoTextDraft(legacy)
        val name = CanvasInfoTextDraft("e\u0301")
        assertEquals(legacy, author.text)
        assertNull(author.edit())
        assertNull(name.edit())
        name.change("é")
        assertEquals("é", name.edit())
        assertNull(author.edit())
        author.change("")
        assertEquals("", author.edit())
        author.change(legacy)
        assertNull(author.edit())
        assertEquals(legacy, author.text)
        name.change("e\u0301")
        assertNull(name.edit())
    }
}
