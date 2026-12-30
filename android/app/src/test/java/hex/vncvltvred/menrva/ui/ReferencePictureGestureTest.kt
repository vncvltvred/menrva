package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import hex.vncvltvred.menrva.ui.history.performTouchInput
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The actual pointer recognizer now shared by both edition Reference windows. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w420dp-h800dp")
class ReferencePictureGestureTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val calls = mutableListOf<Pair<String, String>>()
    private val spreads = mutableListOf<Pair<String, Float>>()
    private var consumeUp = false
    private val editions = listOf("full", "mini")

    private fun show() = compose.setContent {
        Column {
            for (edition in editions) {
                Box(Modifier.size(240.dp).pointerInput(Unit) {
                    awaitPointerEventScope {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            if (consumeUp) event.changes.filter { it.previousPressed && !it.pressed }.forEach { it.consume() }
                        }
                    }
                }) {
                    Box(Modifier.size(240.dp).testTag(edition).pointerInput(Unit) {
                        detectReferencePictureGestures(
                            onTap = { calls += edition to "tap" },
                            onFit = { calls += edition to "fit" },
                        ) {
                            ReferencePictureActions(
                                holdMs = Long.MAX_VALUE,
                                move = { _, _, spread -> spreads += edition to spread },
                            )
                        }
                    })
                }
            }
        }
    }

    @Test
    fun bothEditionRoutesFitOnlyOnTheSecondGenuineReleaseNotCancelOrConsumedUp() {
        show()
        for (edition in editions) {
            val node = compose.onNodeWithTag(edition)
            fun firstAndSecondDown() = node.performTouchInput {
                advanceEventTime(500L)
                down(center)
                advanceEventTime(20L)
                up()
                advanceEventTime(100L)
                down(center)
            }
            firstAndSecondDown()
            compose.runOnIdle { assertTrue(calls.none { it.first == edition }) }
            node.performTouchInput { cancel() }
            compose.runOnIdle { assertTrue(calls.none { it.first == edition }) }

            firstAndSecondDown()
            compose.runOnIdle {
                assertTrue(calls.none { it.first == edition })
                consumeUp = true
            }
            node.performTouchInput { up() }
            compose.runOnIdle {
                assertTrue(calls.none { it.first == edition })
                consumeUp = false
            }

            firstAndSecondDown()
            compose.runOnIdle { assertTrue(calls.none { it.first == edition }) }
            node.performTouchInput { up() }
            compose.runOnIdle {
                assertEquals(listOf("fit"), calls.filter { it.first == edition }.map { it.second })
            }
        }
    }

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun bothEditionRoutesKeepSingleTapAndAllowSecondDragOrPinchInsteadOfFit() {
        show()
        for (edition in editions) {
            val node = compose.onNodeWithTag(edition)
            node.performTouchInput {
                down(center)
                up()
            }
            compose.mainClock.advanceTimeBy(600L)
            compose.waitForIdle()
            compose.runOnIdle {
                assertEquals(listOf("tap"), calls.filter { it.first == edition }.map { it.second })
            }

            node.performTouchInput {
                advanceEventTime(500L)
                down(center)
                up()
                advanceEventTime(100L)
                down(center)
                // These native historical positions crossed slop even though the latest is back.
                moveWithHistory(
                    relativeHistoricalTimes = listOf(-10L, -5L),
                    historicalCoordinates = listOf(center + Offset(this.width * 0.25f, 0f), center),
                    delayMillis = 30L,
                )
                moveTo(center + Offset(this.width * 0.20f, 0f))
                up()
            }
            compose.runOnIdle {
                assertEquals(listOf("tap", "tap"), calls.filter { it.first == edition }.map { it.second })
                assertTrue(spreads.any { it.first == edition })
                spreads.clear()
            }

            node.performTouchInput {
                advanceEventTime(500L)
                down(center)
                up()
                advanceEventTime(100L)
                down(0, center)
                down(1, center + Offset(this.width * 0.15f, 0f))
                updatePointerTo(0, center - Offset(this.width * 0.15f, 0f))
                updatePointerTo(1, center + Offset(this.width * 0.30f, 0f))
                move()
                up(1)
                up(0)
            }
            compose.runOnIdle {
                assertEquals(listOf("tap", "tap", "tap"), calls.filter { it.first == edition }.map { it.second })
                assertTrue("ordinary pinch still sends its spread", spreads.any { it.first == edition && it.second > 1f })
                spreads.clear()
            }
        }
    }

    @Test
    fun completedCandidateRequiresPlatformGapNearbyContactAndSamePointerKind() {
        val first = ReferenceTap(100, 125, Offset.Zero, PointerType.Touch)
        fun pair(gap: Long, at: Offset = Offset.Zero, type: PointerType = PointerType.Touch) =
            first.canPair(125 + gap, at, type, 40, 300, 10f)
        assertFalse(pair(39))
        assertTrue(pair(40))
        assertTrue(pair(300, Offset(20f, 0f)))
        assertFalse(pair(301))
        assertFalse(pair(100, Offset(20.01f, 0f)))
        assertFalse(pair(100, type = PointerType.Stylus))
        assertFalse(pair(100, Offset.Unspecified))
        assertFalse(ReferenceTap(100, 401, Offset.Zero, PointerType.Touch).short(300))
    }

    @Test
    fun actualFullAndMiniReferenceOwnersDispatchTheSharedRecognizer() {
        val full = File("src/main/java/hex/vncvltvred/menrva/ui/ReferenceUi.kt").readText()
        val mini = File("../../mini/android/ui/src/main/java/hex/vncvltvred/menrva/mini/MiniReference.kt").readText()
        for (source in listOf(full, mini)) {
            val adapter = source.substringAfter("private suspend fun PointerInputScope.pictureGestures(")
            assertTrue(adapter.contains("detectReferencePictureGestures("))
            assertTrue(adapter.contains("onTap = { if (owns()) w.toggleBars() }"))
            assertTrue(adapter.contains("onFit = { if (owns()) w.fit() }"))
            assertTrue(adapter.contains("move = if (sizes != null) { before, after, spread -> w.pinch(sizes, before, after, spread) }"))
            assertFalse(adapter.contains("awaitFirstDown("))
        }
        val module = File("../../mini/android/ui/build.gradle.kts").readText()
        assertTrue(module.contains("hex/vncvltvred/menrva/ui/ReferenceGestures.kt"))
    }
}
