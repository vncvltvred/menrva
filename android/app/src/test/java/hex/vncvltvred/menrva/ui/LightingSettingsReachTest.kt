package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.ModelLight
import hex.vncvltvred.menrva.forgetLanguage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

class LightingSettingsPlacementTest {
    @Test
    fun extremeLogicalBoundsAndArrowNeverExceedTheAvailableFrame() {
        val extreme = lightSettingsPlace(110.dp, 90.dp, 20.dp, 220.dp, 180.dp)!!
        assertEquals(196.dp, extreme.width)
        assertEquals(63.dp, extreme.tall)
        assertEquals(93.dp, extreme.top)
        assertEquals(12.dp, extreme.left)
        assertTrue(extreme.scrollTitle)
        assertFalse(extreme.above)

        for ((w, h) in listOf(600.dp to 600.dp, 400.dp to 400.dp, 300.dp to 240.dp, 130.dp to 170.dp)) {
            for (x in listOf((-20).dp, w / 2, w + 20.dp)) {
                for (y in listOf((-10).dp, 95.dp, h / 2, h - 20.dp, h + 10.dp)) {
                    val p = lightSettingsPlace(x, y, 18.dp, w, h)!!
                    assertTrue(p.left >= 12.dp)
                    assertTrue(p.top >= 93.dp)
                    assertTrue(p.left + p.width <= w - 12.dp)
                    assertTrue(p.top + p.tall + Pc.ArrowHeight <= h - 12.dp)
                    assertTrue(p.width in 80.dp..280.dp)
                    assertTrue(p.tall in 44.dp..347.dp)
                    assertTrue(p.arrowX in 28.dp..(p.width - 28.dp))
                }
            }
        }
        assertNull(lightSettingsPlace(50.dp, 85.dp, 0.dp, 100.dp, 170.dp))
        assertNull(lightSettingsPlace(50.dp, 85.dp, 0.dp, 400.dp, 155.dp))
        assertNull(lightSettingsPlace(Float.NaN.dp, 85.dp, 0.dp, 400.dp, 411.dp))
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w600dp-h800dp")
class LightingSettingsReachTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private val opened = mutableStateOf(true)
    private val calls = mutableListOf<String>()
    private val light = ModelLight(0f, 0f, 0f, 0.23f, 0.41f, 0.67f)

    private fun show(w: Dp, h: Dp, y: Dp): LightSettingsPlacement {
        val p = lightSettingsPlace(w / 2, y, 20.dp, w, h)!!
        compose.setContent {
            Box(Modifier.size(w, h).testTag("lighting-frame")) {
                Box(Modifier.matchParentSize().clickable { calls += "underlying" })
                if (opened.value) {
                    LightSettings(
                        light, w / 2, y, 20.dp, w, h,
                        onChange = { calls += "slider" },
                        onDelete = { calls += "delete" },
                        onDuplicate = { calls += "duplicate" },
                        onDone = { calls += "closed"; opened.value = false },
                        modifier = Modifier.testTag("lighting-settings"),
                    )
                }
            }
        }
        compose.waitForIdle()
        assertFrame(p)
        return p
    }

    private fun assertFrame(p: LightSettingsPlacement) {
        val host = compose.onNodeWithTag("lighting-frame").fetchSemanticsNode()
        val panel = compose.onNodeWithTag("lighting-settings").fetchSemanticsNode()
        with(compose.density) {
            assertEquals(p.left.toPx(), panel.positionInRoot.x - host.positionInRoot.x, 1f)
            assertEquals(p.top.toPx(), panel.positionInRoot.y - host.positionInRoot.y, 1f)
            assertEquals(p.width.toPx(), panel.size.width.toFloat(), 1f)
            assertEquals((p.tall + Pc.ArrowHeight).toPx(), panel.size.height.toFloat(), 1f)
        }
    }

    private fun revealAndTouch(label: String, p: LightSettingsPlacement, titleScrolls: Boolean) {
        val action = compose.onNodeWithText(label)
        // Uses the actual Compose accessibility scroll action on production scroll content,
        // then a real touch at its measured, fully visible native row (not performClick).
        action.performScrollTo().assertIsDisplayed()
        compose.waitForIdle()
        val host = compose.onNodeWithTag("lighting-frame").fetchSemanticsNode()
        val node = action.fetchSemanticsNode()
        val bounds = node.boundsInRoot
        with(compose.density) {
            val bodyTop = host.positionInRoot.y + (p.top + if (p.above) 0.dp else Pc.ArrowHeight).toPx()
            val bodyBottom = bodyTop + p.tall.toPx()
            assertTrue(bounds.top >= bodyTop - 1f)
            assertTrue(bounds.bottom <= bodyBottom + 1f)
            assertTrue(bounds.height >= 44.dp.toPx() - 1f)
            assertTrue(bounds.left >= host.positionInRoot.x + p.left.toPx() - 1f)
            assertTrue(bounds.right <= host.positionInRoot.x + (p.left + p.width).toPx() + 1f)
        }
        if (titleScrolls) compose.onNodeWithText("Light Settings").assertIsNotDisplayed()
        else compose.onNodeWithText("Light Settings").assertIsDisplayed()
        action.performTouchInput { click(center) }
        compose.waitForIdle()
        compose.onNodeWithTag("lighting-settings").assertDoesNotExist()
    }

    @Test
    fun actualExtremelyShortAndNarrowSettingsScrollsItsTitleAndEachFullAction() {
        val p = show(220.dp, 180.dp, 90.dp)
        compose.onNodeWithText("Duplicate").assertIsNotDisplayed()
        revealAndTouch("Duplicate", p, titleScrolls = true)
        assertEquals(listOf("duplicate", "closed"), calls)
        compose.runOnIdle { opened.value = true }
        compose.waitForIdle()
        assertFrame(p)
        compose.onNodeWithText("Light Settings").assertIsDisplayed()
        compose.onNodeWithText("Delete").assertIsNotDisplayed()
        revealAndTouch("Delete", p, titleScrolls = true)
        assertEquals(listOf("duplicate", "closed", "delete", "closed"), calls)
    }

    @Test
    fun ordinaryConstrainedSettingsKeepsItsHeadingAndNativeActionBehavior() {
        val p = show(500.dp, 411.dp, 200.dp)
        assertFalse(p.scrollTitle)
        compose.onNodeWithText("Duplicate").assertIsNotDisplayed()
        revealAndTouch("Duplicate", p, titleScrolls = false)
        assertEquals(listOf("duplicate", "closed"), calls)
    }
}
