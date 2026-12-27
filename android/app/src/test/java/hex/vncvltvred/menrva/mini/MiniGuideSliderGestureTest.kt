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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.GuideSliderField
import hex.vncvltvred.menrva.core.GuideType
import hex.vncvltvred.menrva.ui.ActivityKnown
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The production guide slider recognizer, with a recording owner instead of a native session. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w390dp-h844dp")
class MiniGuideSliderGestureTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val owner = GuideSliderContacts()
    private var kind by mutableStateOf(GuideType.GRID)
    private var field by mutableStateOf(GuideSliderField.OPACITY)
    private var present by mutableStateOf(true)
    private val writes = mutableListOf<Triple<GuideType, GuideSliderField, Float>>()
    private val finishes = mutableListOf<GuideType>()

    private fun select(wanted: GuideType) {
        if (kind == wanted) return
        if (owner.revoke()) finishes += kind
        kind = wanted
    }

    private fun show() = compose.setContent {
        Box(Modifier.size(280.dp, 70.dp).testTag("guide")) {
            if (present) {
                val input = GuideSliderInput(owner, kind, { contact, value ->
                    if (owner.admits(contact, kind, value)) writes += Triple(contact.kind, contact.field, value)
                }, { contact ->
                    if (owner.owns(contact.receipt) && contact.kind == kind) finishes += contact.kind
                })
                Box(Modifier.size(280.dp, 70.dp).guideSlide(15.dp, 20.dp, input, field))
            }
        }
    }

    @Test
    fun heldSliderCannotEditAnotherGuideKindOrReviveAfterReturning() {
        show()
        val row = compose.onNodeWithTag("guide")
        row.performTouchInput {
            down(center)
            moveTo(center + Offset(40f, 0f))
        }
        compose.runOnIdle {
            assertTrue(writes.size >= 2)
            assertTrue(writes.all { it.first == GuideType.GRID && it.second == GuideSliderField.OPACITY })
            assertTrue(writes.last().third > writes.first().third)
            writes.clear()
            select(GuideType.SYMMETRY)
            assertEquals(listOf(GuideType.GRID), finishes)
        }
        compose.waitForIdle()
        row.performTouchInput { moveTo(center + Offset(55f, 0f)) }
        compose.runOnIdle {
            assertTrue(writes.isEmpty())
            select(GuideType.GRID)
        }
        compose.waitForIdle()
        row.performTouchInput {
            moveTo(center + Offset(75f, 0f))
            up()
        }
        compose.runOnIdle {
            assertTrue(writes.isEmpty())
            assertEquals(listOf(GuideType.GRID), finishes)
            select(GuideType.SYMMETRY)
            field = GuideSliderField.COLOR
        }
        compose.waitForIdle()
        row.performTouchInput {
            down(center)
            moveTo(center + Offset(30f, 0f))
            up()
        }
        compose.runOnIdle {
            assertTrue(writes.isNotEmpty() && writes.all { it.first == GuideType.SYMMETRY && it.second == GuideSliderField.COLOR })
            assertEquals(listOf(GuideType.GRID, GuideType.SYMMETRY), finishes)
        }
    }

    @Test
    fun removingTheSliderEndsItsCurrentGroupOnceWithoutHandingOffTheContact() {
        show()
        val row = compose.onNodeWithTag("guide")
        row.performTouchInput {
            down(center)
            moveTo(center + Offset(40f, 0f))
        }
        compose.runOnIdle {
            assertTrue(writes.isNotEmpty())
            present = false
        }
        compose.waitForIdle()
        compose.runOnIdle {
            assertEquals(listOf(GuideType.GRID), finishes)
            writes.clear()
            field = GuideSliderField.THICKNESS
            present = true
        }
        compose.waitForIdle()
        row.performTouchInput {
            moveTo(center + Offset(60f, 0f))
            up()
        }
        compose.runOnIdle {
            assertTrue(writes.isEmpty())
            assertEquals(listOf(GuideType.GRID), finishes)
        }
        row.performTouchInput {
            down(center)
            up()
        }
        compose.runOnIdle {
            assertEquals(1, writes.size)
            assertEquals(GuideSliderField.THICKNESS, writes.single().second)
            assertEquals(listOf(GuideType.GRID, GuideType.GRID), finishes)
        }
    }
}
