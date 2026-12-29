package hex.vncvltvred.menrva.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TextNavigationTest {
    @Test
    fun tapsAreTheOnlyCommitOrHistoryActions() {
        for ((count, expected) in listOf(
            1 to TextBackgroundTap.COMMIT, 2 to TextBackgroundTap.UNDO,
            3 to TextBackgroundTap.REDO, 4 to TextBackgroundTap.REDO,
        )) {
            val touch = TextNavigation(10, 8f)
            assertFalse(touch.observe(count, 0f, 20))
            assertEquals(TextBackgroundTap.NONE, touch.finish())
            assertFalse(touch.observe(0, 5f, 100))
            assertEquals(expected, touch.finish())
        }
    }

    @Test
    fun navigationSurvivesPointerChangesAndNeverCommitsOrUndoes() {
        val touch = TextNavigation(10, 8f)
        assertTrue(touch.observe(1, 9f, 20))
        assertFalse(touch.observe(2, 9f, 30))
        assertTrue(touch.observe(2, 10f, 40))
        assertFalse(touch.observe(3, 10f, 50))
        assertFalse(touch.observe(3, 11f, 60))
        assertFalse(touch.observe(1, 0f, 70))
        assertTrue(touch.observe(1, 0f, 80))
        assertFalse(touch.observe(0, 0f, 90))
        assertEquals(TextBackgroundTap.NONE, touch.finish())
    }

    @Test
    fun aHoldCancellationAndInvalidMovementNeverCommit() {
        val hold = TextNavigation(10, 8f)
        assertFalse(hold.observe(0, 0f, 311))
        assertEquals(TextBackgroundTap.NONE, hold.finish())
        val cancelled = TextNavigation(10, 8f)
        cancelled.cancel()
        assertFalse(cancelled.observe(0, 0f, 50))
        assertEquals(TextBackgroundTap.NONE, cancelled.finish())
        val invalid = TextNavigation(10, 8f)
        assertFalse(invalid.observe(1, Float.NaN, 20))
        assertFalse(invalid.observe(0, 0f, 30))
        assertEquals(TextBackgroundTap.NONE, invalid.finish())
    }
    @Test
    fun ownershipNeverRetargetsAnActiveManipulationOrNavigation() {
        val pending = TextContactOwner.TENTATIVE
        assertEquals(pending, textContactOwner(pending, false, false))
        val manipulation = textContactOwner(pending, false, true)
        assertEquals(TextContactOwner.MANIPULATION, manipulation)
        val navigation = textContactOwner(pending, true, true)
        assertEquals(TextContactOwner.NAVIGATION, navigation)
        assertEquals(navigation, textContactOwner(navigation, false, true))
        val frozen = textContactOwner(manipulation, true, true)
        assertEquals(TextContactOwner.FROZEN, frozen)
        assertEquals(frozen, textContactOwner(frozen, false, true))
    }
}
