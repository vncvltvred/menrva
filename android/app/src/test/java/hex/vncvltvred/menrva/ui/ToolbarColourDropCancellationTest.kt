package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Actual common pointer coroutine used by the Full toolbar's colour drag. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ToolbarColourDropCancellationTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val calls = mutableListOf<String>()
    private val present = mutableStateOf(true)

    private fun show(consumeUp: Boolean = false) = compose.setContent {
        Box(Modifier.size(280.dp).pointerInput(consumeUp) {
            if (consumeUp) awaitPointerEventScope {
                while (true) {
                    awaitPointerEvent(PointerEventPass.Initial).changes
                        .filter { it.previousPressed && !it.pressed }.forEach { it.consume() }
                }
            }
        }) {
            if (present.value) Box(Modifier.size(240.dp).testTag("swatch").pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    calls += "start"
                    followColourDrop(down, origin = { Offset.Zero }, due = { null }, rest = {},
                        move = { _, _ -> calls += "move" }, release = { calls += "release" },
                        cancel = { calls += "cancel" })
                }
            })
        }
    }

    @Test
    fun movingOrHidingToolbarDuringPointerDragCancelsOnceWithoutDrop() {
        show()
        val swatch = compose.onNodeWithTag("swatch")
        swatch.performTouchInput {
            down(center)
            moveTo(center + Offset(25f, 60f))
        }
        compose.waitForIdle()
        assertTrue("active drag", "move" in calls)
        compose.runOnIdle { present.value = false }
        compose.waitForIdle()
        assertEquals(1, calls.count { it == "cancel" })
        assertEquals(0, calls.count { it == "release" })
    }

    @Test
    fun consumedTerminalUpIsCancellationNotAnIntentionalDrop() {
        show(consumeUp = true)
        compose.onNodeWithTag("swatch").performTouchInput {
            down(center)
            moveTo(center + Offset(25f, 60f))
            up()
        }
        compose.waitForIdle()
        assertEquals(1, calls.count { it == "cancel" })
        assertEquals(0, calls.count { it == "release" })
    }

    @Test
    fun genuineTerminalUpDropsExactlyOnceAndDoesNotCancel() {
        show()
        compose.onNodeWithTag("swatch").performTouchInput {
            down(center)
            moveTo(center + Offset(25f, 60f))
            up()
        }
        compose.waitForIdle()
        assertEquals(1, calls.count { it == "release" })
        assertEquals(0, calls.count { it == "cancel" })
    }
}
