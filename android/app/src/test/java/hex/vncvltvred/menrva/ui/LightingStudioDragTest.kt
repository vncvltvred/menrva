package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import hex.vncvltvred.menrva.ui.history.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

class LightingStudioDragTest {
    @Test
    fun thresholdReplaysOnlyTheUnsentDisplacementAndStillMeasuresTheWholePath() {
        val from = Offset(40f, 50f)
        val drag = LightingStudioDrag(from, 8f)
        assertNull(drag.advance(from + Offset(3f, 1f)))
        assertNull(drag.advance(from + Offset(6f, 2f)))
        assertTrue(drag.tap)
        assertEquals(Offset(9f, 3f), drag.advance(from + Offset(9f, 3f)))
        assertFalse(drag.tap)
        assertEquals(Offset(3f, 1f), drag.advance(from + Offset(12f, 4f)))
        assertNull(drag.advance(from + Offset(12f, 4f)))
        assertEquals(Offset(12f, 4f), LightingStudioDrag(from, 8f).advance(from + Offset(12f, 4f)))

        // Still a drag when the pre-threshold path travelled away and back.
        val loop = LightingStudioDrag(from, 8f)
        assertNull(loop.advance(from + Offset(5f, 0f)))
        assertNull(loop.advance(from))
        assertFalse(loop.tap)
        assertEquals(Offset(1f, 0f), loop.advance(from + Offset(1f, 0f)))
        loop.suppress()
        assertNull(loop.advance(from + Offset(50f, 0f)))
        assertFalse(loop.tap)

        // The system's slop is supplied in pixels, not a hard-coded number of dp.
        val dense = LightingStudioDrag(from, 20f)
        assertNull(dense.advance(from + Offset(15f, 5f)))
        assertTrue(dense.tap)
        assertEquals(Offset(16f, 5f), dense.advance(from + Offset(16f, 5f)))
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class LightingStudioDragTouchTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val moves = mutableListOf<Offset>()
    private val zooms = mutableListOf<Float>()
    private var taps = 0

    private fun show() {
        compose.setContent {
            Box(Modifier.fillMaxSize().testTag("lighting").pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    if (trackLightingStudioDrag(down, 8f, { moves += it }, { zooms += it })) taps++
                }
            })
        }
        compose.waitForIdle()
    }

    private data class Heard(val moves: List<Offset>, val zooms: List<Float>, val taps: Int)

    private fun touch(block: TouchInjectionScope.() -> Unit): Heard {
        compose.onNodeWithTag("lighting").performTouchInput(block)
        return compose.runOnIdle {
            Heard(moves.toList(), zooms.toList(), taps).also { moves.clear(); zooms.clear(); taps = 0 }
        }
    }

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun actualGestureRetainsFineBatchedAndReleaseOnlyDisplacement() {
        show()
        val coarse = touch {
            val start = center
            down(start)
            updatePointerTo(0, start + Offset(12f, 4f))
            up()
        }
        assertEquals(Heard(listOf(Offset(12f, 4f)), emptyList(), 0), coarse)
        val fine = touch {
            val start = center
            down(start)
            moveTo(start + Offset(3f, 1f))
            moveTo(start + Offset(6f, 2f))
            moveTo(start + Offset(9f, 3f))
            updatePointerTo(0, start + Offset(12f, 4f))
            up()
        }
        val expected = Heard(listOf(Offset(9f, 3f), Offset(3f, 1f)), emptyList(), 0)
        assertEquals(expected, fine)
        val batched = touch {
            val start = center
            down(start)
            updatePointerTo(0, start + Offset(12f, 4f))
            moveWithHistory(
                relativeHistoricalTimes = listOf(-12L, -8L, -4L),
                historicalCoordinates = listOf(start + Offset(3f, 1f), start + Offset(6f, 2f), start + Offset(9f, 3f)),
                delayMillis = 16L,
            )
            up()
        }
        assertEquals(expected, batched)

        val click = touch {
            val start = center
            down(start)
            updatePointerTo(0, start + Offset(6f, 2f))
            up()
        }
        assertEquals(Heard(emptyList(), emptyList(), 1), click)
        val looped = touch {
            val start = center
            down(start)
            updatePointerTo(0, start)
            moveWithHistory(listOf(-8L), listOf(start + Offset(5f, 0f)), delayMillis = 16L)
            up()
        }
        assertEquals(Heard(emptyList(), emptyList(), 0), looped)
    }

    @Test
    fun actualCancelledTouchAndPinchCannotOpenOrReviveTheOriginalGrab() {
        show()
        val cancelled = touch {
            val start = center
            down(start)
            moveTo(start + Offset(3f, 0f))
            cancel()
        }
        assertEquals(Heard(emptyList(), emptyList(), 0), cancelled)
        val pinched = touch {
            val start = center
            down(0, start)
            moveTo(0, start + Offset(3f, 0f))
            down(1, start + Offset(30f, 0f))
            moveTo(1, start + Offset(60f, 0f))
            up(1)
            moveTo(0, start + Offset(12f, 0f))
            up(0)
        }
        assertEquals(emptyList<Offset>(), pinched.moves)
        assertEquals(0, pinched.taps)
        assertTrue(pinched.zooms.any { it > 1f })
    }
}
