package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import hex.vncvltvred.menrva.ui.history.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class DiscSnapTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Test
    fun firstTapMustBeShortStationaryAndActuallyLifted() {
        assertTrue(discTapArmsSnap(false, false, false, true, 100, 400, 300))
        assertFalse(discTapArmsSnap(false, false, false, true, 100, 401, 300))
        assertFalse(discTapArmsSnap(false, false, false, false, 100, 200, 300))
        assertFalse(discTapArmsSnap(false, true, false, true, 100, 200, 300))
        assertFalse(discTapArmsSnap(true, false, false, true, 100, 200, 300))
        assertFalse(discTapArmsSnap(false, false, true, true, 100, 200, 300))
        assertFalse(discTapArmsSnap(false, false, false, true, 200, 100, 300))
    }

    @Test
    fun gapDistanceAndPlatformMinimumAllMatter() {
        fun snapped(gap: Long, minimum: Long = 40L, distance: Float = 15f) =
            discDoubleTapSnaps(100L, 100L + gap, minimum, 300L, distance, 10f)
        assertFalse(snapped(0))
        assertFalse(snapped(20))
        assertFalse(snapped(50))
        assertTrue(snapped(51))
        assertTrue(snapped(120))
        assertTrue(snapped(300))
        assertFalse(snapped(301))
        assertFalse(snapped(-1))
        assertFalse(snapped(90, minimum = 90))
        assertTrue(snapped(91, minimum = 90))
        assertTrue(snapped(100, distance = 20f))
        assertFalse(snapped(100, distance = 20.001f))
        assertFalse(snapped(100, distance = Float.NaN))
    }

    @Test
    fun secondTouchUnlocksOnlyWhenItBecomesADragAndCannotArmAnotherSnap() {
        val taps = DiscSnapTaps()
        val at = Offset(10f, 10f)
        fun begin(ms: Long, ring: Boolean = false) = taps.begin(at, ms, ring, 10f, 40L, 300L)
        val short = begin(100L)
        taps.finish(short, 130L, true, 300L)
        val deliberate = begin(230L)
        assertTrue(deliberate.snapped)
        deliberate.observe(at + Offset(3f, 0f))
        assertTrue(deliberate.snapped)
        deliberate.observe(at + Offset(11f, 0f))
        assertFalse(deliberate.snapped)
        assertTrue(deliberate.moved)
        deliberate.observe(at)
        assertFalse(deliberate.snapped)
        taps.finish(deliberate, 250L, true, 300L)
        assertFalse(begin(350L).snapped)
        val ring = begin(400L, ring = true)
        taps.finish(ring, 430L, true, 300L)
        assertFalse(begin(540L).snapped)
        val cancelled = begin(600L)
        taps.finish(cancelled, 630L, false, 300L)
        assertFalse(begin(740L).snapped)
    }

    /** Actual common Compose pointer path, used by BOTH colour-disc owners. */
    @Test
    fun deliberateDoubleTapSnapsButPenDropoutsAndContinuedDragFollowThePointer() {
        val picks = mutableListOf<Pair<Offset, Boolean>>()
        compose.setContent {
            Box(Modifier.size(300.dp).testTag("disc").pointerInput(Unit) {
                val taps = DiscSnapTaps()
                awaitEachGesture {
                    val down = awaitPickerDown(size.width / 2f)
                    if (down == null) {
                        taps.clear()
                        return@awaitEachGesture
                    }
                    trackDiscTouch(taps, down, onRing = false) { p, snap -> picks.add(p to snap) }
                }
            })
        }
        val node = compose.onNodeWithTag("disc")
        node.performTouchInput {
            down(center)
            advanceEventTime(450L) // long slow/stationary drag
            moveTo(center + Offset(1f, 0f))
            up()
            advanceEventTime(20L)
            down(center + Offset(1f, 0f))
            moveTo(center + Offset(2f, 0f))
            up()
            advanceEventTime(400L)
            down(center)
            advanceEventTime(20L)
            up()
            advanceEventTime(20L) // fast dropout even after a short touch
            down(center)
            up()
        }
        compose.waitForIdle()
        assertTrue(picks.isNotEmpty())
        assertTrue("dropouts never snap", picks.none { it.second })

        picks.clear()
        node.performTouchInput {
            advanceEventTime(400L)
            down(center)
            advanceEventTime(20L)
            up()
            advanceEventTime(100L)
            down(center)
            moveTo(center + Offset(this.width * 0.25f, 0f)) // drag releases deliberate snap
            up()
        }
        compose.waitForIdle()
        assertEquals(1, picks.count { it.second })
        assertFalse("the continuation is unsnapped", picks.last().second)
        assertTrue(picks.last().first.x > picks.first().first.x)
    }

    /** Native batched event through the real shared Compose picker. A motion can
     * exceed slop in historical samples and return to its starting position
     * before the event is dispatched. That is still a drag. */
    @OptIn(ExperimentalTestApi::class)
    @Test
    fun coalescedOutAndBackMotionIsNotATapAndReleasesAnAlreadySnappedDrag() {
        val picks = mutableListOf<Pair<Offset, Boolean>>()
        var historicalSamples = 0
        compose.setContent {
            Box(Modifier.size(300.dp).pointerInput(Unit) {
                // Positive evidence that the real Android injection delivered history.
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        historicalSamples += event.changes.sumOf { it.historical.size }
                    }
                }
            }) {
                Box(Modifier.size(300.dp).testTag("disc").pointerInput(Unit) {
                    val taps = DiscSnapTaps()
                    awaitEachGesture {
                        val down = awaitPickerDown(size.width / 2f)
                        if (down == null) {
                            taps.clear()
                            return@awaitEachGesture
                        }
                        trackDiscTouch(taps, down, onRing = false) { p, snap -> picks.add(p to snap) }
                    }
                })
            }
        }
        val node = compose.onNodeWithTag("disc")
        node.performTouchInput {
            down(center)
            // The dispatch position stays center; only the real event history leaves
            // the slop region. Without history this looks like a short stationary tap.
            moveWithHistory(
                relativeHistoricalTimes = listOf(-10L, -5L),
                historicalCoordinates = listOf(center + Offset(this.width * 0.25f, 0f), center),
                delayMillis = 30L,
            )
            up()
            advanceEventTime(100L)
            down(center)
            up()
        }
        compose.waitForIdle()
        assertTrue("the pointer event really carried intermediate samples", historicalSamples >= 2)
        assertTrue(picks.isNotEmpty())
        assertTrue("an out-and-back drag cannot arm the later snap", picks.none { it.second })

        val firstHistory = historicalSamples
        picks.clear()
        node.performTouchInput {
            advanceEventTime(400L)
            down(center)
            advanceEventTime(20L)
            up()
            advanceEventTime(100L)
            down(center)
            // A legitimate second tap did snap. This batched excursion now
            // crosses slop, though the newest position is back inside it.
            moveWithHistory(
                relativeHistoricalTimes = listOf(-10L, -5L),
                historicalCoordinates = listOf(center + Offset(this.width * 0.25f, 0f), center),
                delayMillis = 30L,
            )
            up()
        }
        compose.waitForIdle()
        assertTrue(historicalSamples >= firstHistory + 2)
        assertEquals(1, picks.count { it.second })
        assertFalse("the snapped second contact becomes an ordinary drag on the batched event", picks.last().second)
        assertEquals("do not replay historical colour updates", picks.first().first, picks.last().first)

        val secondHistory = historicalSamples
        picks.clear()
        node.performTouchInput {
            advanceEventTime(400L)
            down(center)
            moveWithHistory(
                relativeHistoricalTimes = listOf(-5L),
                historicalCoordinates = listOf(center + Offset(1f, 0f)),
                delayMillis = 20L,
            )
            up()
            advanceEventTime(100L)
            down(center)
            up()
        }
        compose.waitForIdle()
        assertTrue(historicalSamples > secondHistory)
        assertEquals("genuine short taps with history within slop still snap", 1, picks.count { it.second })
        assertTrue(picks.last().second)
    }

    /** Cancellation and an actual multi-pointer event still leave no tap receipt. */
    @Test
    fun consumedUpAndPinchRemainDisarmedBeforeANewTouch() {
        val picks = mutableListOf<Pair<Offset, Boolean>>()
        var cancelled = false
        var pinches = 0
        compose.setContent {
            Box(Modifier.size(300.dp).pointerInput(Unit) {
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        if (!cancelled) {
                            event.changes.firstOrNull { it.previousPressed && !it.pressed }?.let {
                                it.consume()
                                cancelled = true
                            }
                        }
                    }
                }
            }) {
                Box(Modifier.size(300.dp).testTag("disc").pointerInput(Unit) {
                    val taps = DiscSnapTaps()
                    awaitEachGesture {
                        val down = awaitPickerDown(size.width / 2f)
                        if (down == null) {
                            taps.clear()
                            return@awaitEachGesture
                        }
                        val pinch = trackDiscTouch(taps, down, onRing = false) { p, snap -> picks.add(p to snap) }
                        if (pinch != null) {
                            pinches++
                            pinch.changes.forEach { it.consume() }
                            // The actual picker delegates the rest to discPinch.
                            while (currentEvent.changes.any { it.pressed }) {
                                awaitPointerEvent().changes.forEach { it.consume() }
                            }
                        }
                    }
                })
            }
        }
        val node = compose.onNodeWithTag("disc")
        node.performTouchInput {
            down(center)
            advanceEventTime(20L)
            up() // consumed in Initial pass, no genuine first tap
            advanceEventTime(100L)
            down(center)
            up()
        }
        compose.waitForIdle()
        assertTrue(cancelled)
        assertTrue(picks.none { it.second })

        picks.clear()
        node.performTouchInput {
            advanceEventTime(400L)
            down(0, center)
            advanceEventTime(20L)
            down(1, center + Offset(this.width * 0.20f, 0f))
            advanceEventTime(20L)
            up(1)
            up(0)
            advanceEventTime(100L)
            down(center)
            up()
        }
        compose.waitForIdle()
        assertEquals(1, pinches)
        assertTrue("a pinch cannot leave a first tap", picks.none { it.second })

        picks.clear()
        node.performTouchInput {
            advanceEventTime(400L)
            down(center)
            advanceEventTime(20L)
            up()
            advanceEventTime(100L)
            down(center)
            up()
        }
        compose.waitForIdle()
        assertEquals("deliberate single-pointer taps still work after cancellation and pinch", 1, picks.count { it.second })
    }

    @Test
    fun bothColourDiscOwnersUseTheSameActualSnapAndDragPath() {
        val panel = File("src/main/java/hex/vncvltvred/menrva/ui/ColorPanel.kt").readText()
        assertEquals(2, Regex("""trackDiscTouch\(taps, down, onRing, ::send\)""").findAll(panel).count())
        assertEquals(2, Regex("""val taps = DiscSnapTaps\(\)""").findAll(panel).count())
    }
}
