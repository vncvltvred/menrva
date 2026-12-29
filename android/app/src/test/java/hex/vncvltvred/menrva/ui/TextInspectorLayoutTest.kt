package hex.vncvltvred.menrva.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TextInspectorLayoutTest {
    @Test
    fun compactAndExpandedKeepCanvasExposedAcrossWindowSizes() {
        for (width in listOf(240f, 320f, 393f, 600f, 899f, 900f, 1200f, 2400f)) {
            for (height in listOf(100f, 240f, 320f, 393f, 600f, 800f, 1200f, 2400f)) {
                val compact = textInspectorHeight(width, height, false)
                val expanded = textInspectorHeight(width, height, true)
                val reserve = minOf(96f, height * 0.28f)
                assertTrue(compact > 0f && compact <= expanded)
                assertTrue(expanded <= height - reserve)
                assertTrue(compact <= 340f)
                assertTrue(expanded <= if (width >= 900f) 521f else 561f)
            }
        }
    }

    @Test
    fun phonePortraitOpensCompactAndCanExpandWithoutCoveringCanvas() {
        assertEquals(340f, textInspectorHeight(393f, 852f, false), 0.001f)
        assertEquals(561f, textInspectorHeight(393f, 852f, true), 0.001f)
        assertTrue(textInspectorHeight(852f, 393f, true) < 393f)
    }

    @Test
    fun invalidWindowNeverProducesInvalidLayoutHeight() {
        for (bad in listOf(0f, -1f, Float.NaN, Float.NEGATIVE_INFINITY, Float.POSITIVE_INFINITY)) {
            assertEquals(0f, textInspectorHeight(bad, 800f, false), 0f)
            assertEquals(0f, textInspectorHeight(400f, bad, true), 0f)
        }
    }
}
