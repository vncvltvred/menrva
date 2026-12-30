package hex.vncvltvred.menrva.mini

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Dp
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

/** The actual Mini Canvas Info rail and rows viewport, with explicit unobscured window insets. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w390dp-h844dp")
class MiniCanvasInfoReachTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private fun Dp.px(): Float = with(compose.density) { toPx() }

    private fun SemanticsNodeInteraction.fullyBetween(top: Float, bottom: Float) {
        val node = fetchSemanticsNode()
        assertTrue("top ${node.positionInRoot.y} < $top", node.positionInRoot.y >= top - 1.5f)
        assertTrue("bottom ${node.positionInRoot.y + node.size.height} > $bottom", node.positionInRoot.y + node.size.height <= bottom + 1.5f)
        assertTrue("clipped height ${node.boundsInRoot.height} of ${node.size.height}", node.boundsInRoot.height >= node.size.height - 1.5f)
    }

    @Test
    fun shortWindowCanScrollEveryTabAndThePageIndependently() {
        var page by mutableStateOf(InfoPage.About)
        compose.setContent {
            MiniTheme(light = false) {
                val top = with(LocalDensity.current) { 24.dp.roundToPx() }
                val bottom = with(LocalDensity.current) { 40.dp.roundToPx() }
                Box(Modifier.size(360.dp, 240.dp)) {
                    CanvasInfoRail(InfoDark, page, { page = it }, WindowInsets(0, top, 0, bottom))
                    CanvasInfoRowsViewport(24.dp, WindowInsets(0, 0, 0, bottom)) {
                        Spacer(Modifier.height(370.dp))
                        Box(Modifier.size(40.dp).testTag("last-row"))
                    }
                }
            }
        }
        val first = compose.onNodeWithContentDescription(InfoPage.About.label)
        val railTop = with(compose.density) { 24.dp.roundToPx().toFloat() }
        first.assertIsSelected().fullyBetween(24.dp.px(), 200.dp.px())
        // A partially clipped first target can never be fully revealed at scroll zero.
        assertTrue(first.fetchSemanticsNode().positionInRoot.y >= railTop)
        // Selecting the last rail cell requires actual semantics scrolling on this short viewport.
        val last = compose.onNodeWithContentDescription(InfoPage.Statistics.label)
        last.performScrollTo().performClick()
        compose.waitForIdle()
        last.assertIsSelected().fullyBetween(24.dp.px(), 200.dp.px())
        compose.onNodeWithTag("last-row").performScrollTo().fullyBetween((24.dp + InfoSize.RowsTop).px() - 8.dp.px(), 200.dp.px())
        last.fullyBetween(24.dp.px(), 200.dp.px())
        assertEquals(InfoPage.Statistics, page)
        first.performScrollTo().performClick()
        first.assertIsSelected().fullyBetween(24.dp.px(), 200.dp.px())
        assertTrue(first.fetchSemanticsNode().positionInRoot.y >= railTop)
        assertEquals(InfoPage.About, page)
    }

    @Test
    fun selectedTabRemainsReachableAsKeyboardInsetsShrinkAndReturn() {
        var bottomDp by mutableIntStateOf(24)
        var page by mutableStateOf(InfoPage.Statistics)
        compose.setContent {
            MiniTheme(light = true) {
                val top = with(LocalDensity.current) { 24.dp.roundToPx() }
                val bottom = with(LocalDensity.current) { bottomDp.dp.roundToPx() }
                Box(Modifier.size(390.dp, 420.dp)) {
                    CanvasInfoRail(InfoLight, page, { page = it }, WindowInsets(0, top, 0, bottom))
                }
            }
        }
        val last = compose.onNodeWithContentDescription(InfoPage.Statistics.label)
        last.assertIsSelected().fullyBetween(24.dp.px(), 396.dp.px())
        assertEquals(infoCellTop(InfoPage.Statistics.ordinal, 24.dp).px(), last.fetchSemanticsNode().positionInRoot.y, 1.5f)
        // The same measured inset input as the actual IME, without claiming a device keyboard run.
        compose.runOnIdle { bottomDp = 240 }
        compose.waitForIdle()
        last.assertIsSelected().fullyBetween(24.dp.px(), 180.dp.px())
        assertEquals(InfoPage.Statistics, page)
        compose.runOnIdle { bottomDp = 24 }
        compose.waitForIdle()
        last.assertIsSelected().fullyBetween(24.dp.px(), 396.dp.px())
        assertEquals(InfoPage.Statistics, page)
    }
}
