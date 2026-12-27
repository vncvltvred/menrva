package hex.vncvltvred.menrva.ui

import androidx.compose.ui.geometry.Offset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CanvasSignatureDraftTest {
    @Test
    fun anEmptyOrUnavailableReadDoesNotBecomeAClearUntilAsked() {
        val unavailable = CanvasSignatureDraft(emptyList())
        assertTrue(unavailable.strokes.isEmpty())
        assertNull(unavailable.edit())
        unavailable.clear()
        assertEquals(emptyList<List<Float>>(), unavailable.edit())

        val saved = listOf(listOf(Offset(0.2f, 0.3f), Offset(0.5f, 0.7f)))
        val loaded = CanvasSignatureDraft(saved)
        assertEquals(saved, loaded.strokes)
        assertNull(loaded.edit())
        val stroke = checkNotNull(loaded.begin(loaded.receipt, Offset(0.1f, 0.4f)))
        assertTrue(loaded.append(stroke, Offset(0.8f, 0.9f)))
        val detached = loaded.edit()
        assertEquals(listOf(listOf(0.2f, 0.3f, 0.5f, 0.7f), listOf(0.1f, 0.4f, 0.8f, 0.9f)), detached)
        loaded.clear()
        assertEquals(emptyList<List<Float>>(), loaded.edit())
        assertFalse(loaded.append(stroke, Offset.Zero))
        assertEquals(emptyList<List<Float>>(), loaded.edit())
        assertEquals(2, detached?.size)
        assertNull(loaded.begin(stroke.receipt, Offset.Zero))
    }

    @Test
    fun staleSessionFolderOrReopenedVisitCannotApproveTheOldDraft() {
        val session = Any()
        val visit = Any()
        val owner = CanvasInfoOwner(session, "/gallery/first", visit)
        assertTrue(owner.matches(session, "/gallery/first", visit, true))
        assertFalse(owner.matches(session, "/gallery/first", visit, false))
        assertFalse(owner.matches(Any(), "/gallery/first", visit, true))
        assertFalse(owner.matches(session, "/gallery/second", visit, true))
        assertFalse(owner.matches(session, "/gallery/first", Any(), true))
        assertFalse(owner.matches(null, "/gallery/first", visit, true))
    }
}
