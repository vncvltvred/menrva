package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Both Android Canvas Info views use this actual signing recognizer. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class CanvasSignatureGestureTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Test
    fun explicitClearWhileHeldCannotBeUndoneByThatOldFinger() {
        val draft = CanvasSignatureDraft(emptyList())
        compose.setContent {
            Box(Modifier.size(250.dp, 100.dp).testTag("signature").signing(draft))
        }
        compose.runOnIdle { assertNull(draft.edit()) }
        val box = compose.onNodeWithTag("signature")
        box.performTouchInput {
            down(center)
            moveTo(center + Offset(30f, 10f))
        }
        compose.runOnIdle {
            assertTrue((draft.edit()?.single()?.size ?: 0) >= 4)
            draft.clear()
            assertEquals(emptyList<List<Float>>(), draft.edit())
        }
        compose.waitForIdle()
        box.performTouchInput {
            moveTo(center + Offset(50f, 15f))
            up()
        }
        compose.runOnIdle { assertEquals(emptyList<List<Float>>(), draft.edit()) }
        box.performTouchInput {
            down(center)
            moveTo(center + Offset(20f, 10f))
            up()
        }
        compose.runOnIdle {
            assertEquals(1, draft.edit()?.size)
            assertTrue((draft.edit()?.single()?.size ?: 0) >= 4)
        }
    }
}
