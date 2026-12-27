package hex.vncvltvred.menrva.mini

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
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

/** Real Mini taper pointer input against two in-memory parts; no native brush/session is opened. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w390dp-h844dp")
class MiniTaperPartGestureTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()
    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private class Part(val linked: Boolean, from: Float, to: Float) {
        var start by mutableFloatStateOf(from)
        var end by mutableFloatStateOf(to)
    }

    private val first = Part(true, 0.2f, 0.2f)
    private val other = Part(false, 0.3f, 0.7f)
    private val owner = TaperPartOwner()
    private var second by mutableStateOf(false)
    private val writes = mutableListOf<Pair<Boolean, Boolean>>()

    private fun select(wanted: Boolean) {
        owner.changingPart(second, wanted)
        second = wanted
    }

    private fun atStart(v: Float): Offset = with(compose.density) {
        Offset((TaperSize.X + taperLineFromEnd(v)).toPx(), (TaperSize.Top + TaperSize.Height / 2).toPx())
    }

    @Test
    fun heldTaperDragIsCancelledByPartSwitchAndCannotResumeAfterReturning() {
        compose.setContent {
            Box(Modifier.size(300.dp, 90.dp).testTag("taper")) {
                val drawn = if (second) other else first
                TaperBarRow(drawn.start, drawn.end, owner) { held, start, v ->
                    owner.move(held, start, drawn.linked, v) { firstEnd, value ->
                        // Like the native setter, write whichever part is active at invocation,
                        // not the one the old lambda drew. The epoch must protect this dispatch.
                        val active = if (second) other else first
                        writes += second to firstEnd
                        val before = if (firstEnd) active.start else active.end
                        if (firstEnd) active.start = value else active.end = value
                        before != value
                    }
                }
            }
        }
        val row = compose.onNodeWithTag("taper")
        val from = atStart(0.2f)
        val distance = with(compose.density) { 48.dp.toPx() }
        row.performTouchInput {
            down(from)
            moveTo(from + Offset(distance, 0f))
        }
        compose.waitForIdle()
        lateinit var before: Pair<Float, Float>
        compose.runOnIdle {
            assertTrue("primary drag crossed slop", first.start > 0.2f)
            assertEquals(first.start, first.end, 0f)
            assertTrue(writes.isNotEmpty() && writes.chunked(2).all { it == listOf(false to true, false to false) })
            before = first.start to first.end
            writes.clear()
            select(true)
        }
        compose.waitForIdle()
        // The initiating finger is still down, but can no longer write B.
        row.performTouchInput { moveTo(from + Offset(distance * 1.4f, 0f)) }
        compose.runOnIdle {
            assertEquals(0.3f, other.start, 0f)
            assertEquals(0.7f, other.end, 0f)
            assertTrue(writes.isEmpty())
            select(false)
        }
        compose.waitForIdle()
        row.performTouchInput {
            moveTo(from + Offset(distance * 1.8f, 0f))
            up()
        }
        compose.runOnIdle {
            assertEquals(before, first.start to first.end)
            assertTrue(writes.isEmpty())
            select(true)
        }
        compose.waitForIdle()
        // A new initiating contact on B is legal and moves its unlinked start only.
        val fresh = atStart(0.3f)
        row.performTouchInput {
            down(fresh)
            moveTo(fresh + Offset(distance, 0f))
            up()
        }
        compose.runOnIdle {
            assertTrue("fresh secondary drag crossed slop", other.start > 0.3f)
            assertEquals(0.7f, other.end, 0f)
            assertEquals(before, first.start to first.end)
            assertTrue(writes.isNotEmpty() && writes.all { it == (true to true) })
        }
    }
}
