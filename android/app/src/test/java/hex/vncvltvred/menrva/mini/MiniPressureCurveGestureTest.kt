package hex.vncvltvred.menrva.mini

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.ui.ActivityKnown
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The real Mini curve recognizer, with two in-memory brush parts instead of a native session. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w390dp-h844dp")
class MiniPressureCurveGestureTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val original = listOf(Offset.Zero, Offset(0.5f, 0.5f), Offset(1f, 1f))
    private val secondary = listOf(Offset(0f, 0.1f), Offset(0.4f, 0.7f), Offset(1f, 0.9f))
    private var primary by mutableStateOf(original)
    private var other by mutableStateOf(secondary)
    private val owner = TaperPartOwner()
    private var second by mutableStateOf(false)
    private var consumeUp = false
    private val writes = mutableListOf<Boolean>()

    private fun select(wanted: Boolean) {
        owner.changingPart(second, wanted)
        second = wanted
    }

    private fun at(p: Offset): Offset = with(compose.density) {
        Offset(SourceSize.CurveSquare.toPx() * p.x, SourceSize.CurveTop.toPx() + SourceSize.CurveSquare.toPx() * (1f - p.y))
    }

    private fun show() = compose.setContent {
        Box(Modifier.size(300.dp, 285.dp).testTag("curve").pointerInput(Unit) {
            awaitPointerEventScope {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    if (consumeUp) event.changes.filter { it.previousPressed && !it.pressed }.forEach { it.consume() }
                }
            }
        }) {
            val drawn = if (second) other else primary
            PressureCurveGraph(drawn, listOf(0f, 0.5f, 1f), owner, { if (second) other else primary }) { held, before, after ->
                owner.moveCurve(held, before, after) {
                    writes += second
                    if (second) other = it else primary = it
                }
            }
        }
    }

    @Test
    fun heldCurveDragDoesNotWriteAnotherPartOrResumeAfterReturning() {
        show()
        val row = compose.onNodeWithTag("curve")
        val from = at(original[1])
        val firstMove = at(Offset(0.65f, 0.35f))
        val secondMove = at(Offset(0.75f, 0.25f))
        val lastMove = at(Offset(0.8f, 0.2f))
        val secondaryFrom = at(secondary[1])
        val secondaryMove = at(Offset(0.55f, 0.5f))
        row.performTouchInput {
            down(from)
            moveTo(firstMove)
        }
        compose.waitForIdle()
        lateinit var before: List<Offset>
        compose.runOnIdle {
            assertTrue(primary[1].x > original[1].x)
            assertTrue(primary[1].y < original[1].y)
            assertEquals(original.first(), primary.first())
            assertEquals(original.last(), primary.last())
            assertTrue(writes.isNotEmpty() && writes.all { !it })
            before = primary
            writes.clear()
            select(true)
        }
        compose.waitForIdle()
        row.performTouchInput { moveTo(secondMove) }
        compose.runOnIdle {
            assertEquals(secondary, other)
            assertTrue(writes.isEmpty())
            select(false)
        }
        compose.waitForIdle()
        row.performTouchInput {
            moveTo(lastMove)
            up()
        }
        compose.runOnIdle {
            assertEquals(before, primary)
            assertTrue(writes.isEmpty())
            select(true)
        }
        compose.waitForIdle()
        row.performTouchInput {
            down(secondaryFrom)
            moveTo(secondaryMove)
            up()
        }
        compose.runOnIdle {
            assertTrue(other[1].x > secondary[1].x)
            assertTrue(other[1].y < secondary[1].y)
            assertEquals(before, primary)
            assertTrue(writes.isNotEmpty() && writes.all { it })
        }
    }

    @Test
    fun staleOrConsumedReleaseIsNotATapDeleteButFreshContactRemainsLegal() {
        show()
        val row = compose.onNodeWithTag("curve")
        val from = at(original[1])
        val newNode = at(Offset(0.45f, 0.6f))
        row.performTouchInput { down(from) }
        compose.runOnIdle {
            select(true)
            select(false)
        }
        compose.waitForIdle()
        row.performTouchInput { up() }
        compose.runOnIdle {
            assertEquals(original, primary)
            assertEquals(secondary, other)
            assertTrue(writes.isEmpty())
            consumeUp = true
        }
        row.performTouchInput {
            down(from)
            up()
        }
        compose.runOnIdle {
            assertEquals(original, primary)
            assertTrue(writes.isEmpty())
            consumeUp = false
        }
        row.performTouchInput {
            down(from)
            up()
        }
        compose.runOnIdle {
            assertEquals(listOf(original.first(), original.last()), primary)
            assertEquals(listOf(false), writes)
            assertEquals(secondary, other)
            writes.clear()
        }
        // A tap elsewhere still adds an interior node in the selected curve.
        row.performTouchInput {
            down(newNode)
            up()
        }
        compose.runOnIdle {
            assertEquals(3, primary.size)
            assertTrue(primary[1].x > primary.first().x && primary[1].x < primary.last().x)
            assertEquals(listOf(false), writes)
        }
    }
}
