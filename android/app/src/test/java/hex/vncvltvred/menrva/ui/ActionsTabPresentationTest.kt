package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The actual Full Actions presentation, route-scoped saveable rows, and scroll modifier. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w640dp-h800dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ActionsTabPresentationTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val tab = mutableIntStateOf(3)
    private val model = mutableStateOf(false)
    private lateinit var presentation: ActionsTabPresentation
    private lateinit var rowsScroll: ScrollState
    private lateinit var rowsVisit: Any

    /** Use a constrained viewport so that both Video and 3D have independently scrollable rows. */
    private fun show() {
        compose.mainClock.autoAdvance = false
        compose.setContent {
            val shown = rememberActionsTabPresentation(tab.intValue)
            val scrolls = rememberSaveableStateHolder()
            val at = shown.shownTab
            val onModel = model.value
            val title = when (at) {
                0 -> "Short tab"
                3 -> if (onModel) "3D rows" else "Video rows"
                4 -> "Prefs rows"
                else -> "Other rows"
            }
            ActionsTabRows(scrolls, at, onModel) { scroll ->
                val visit = remember { Any() }
                SideEffect {
                    presentation = shown
                    rowsScroll = scroll
                    rowsVisit = visit
                }
                Column(Modifier.size(160.dp, 120.dp).kineticVerticalScroll(scroll).graphicsLayer { alpha = shown.rowsShown.value }) {
                    Text(title)
                    repeat(if (at == 0) 1 else 12) {
                        Box(Modifier.height(36.dp))
                    }
                }
            }
        }
        advance(64L)
    }

    @After
    fun resumeClock() {
        compose.mainClock.autoAdvance = true
    }

    private fun advance(ms: Long) {
        compose.mainClock.advanceTimeBy(ms)
        compose.waitForIdle()
    }

    private fun select(index: Int) = compose.runOnUiThread {
        tab.intValue = index
        Snapshot.sendApplyNotifications()
    }

    private fun modelOpen(on: Boolean) = compose.runOnUiThread {
        model.value = on
        Snapshot.sendApplyNotifications()
    }

    private fun scrollTo(px: Int) {
        compose.runOnIdle {
            assertTrue("fixture can scroll to $px", rowsScroll.maxValue >= px)
            rowsScroll.dispatchRawDelta((px - rowsScroll.value).toFloat())
            assertEquals(px, rowsScroll.value)
        }
        advance(32L)
    }

    private fun assertScroll(px: Int) = compose.runOnIdle { assertEquals(px, rowsScroll.value) }

    @Test
    fun reversingAfter48msRestoresFullOpacityOfStillShownRowsWithoutRemountingThem() {
        show()
        val oldVisit = rowsVisit
        val oldScroll = rowsScroll
        scrollTo(72)
        select(4)
        advance(48L)
        compose.runOnIdle {
            assertEquals(3, presentation.shownTab)
            assertTrue("genuine partial fade: ${presentation.rowsShown.value}", presentation.rowsShown.value > 0f && presentation.rowsShown.value < 1f)
        }
        select(3)
        advance(320L)
        compose.runOnIdle {
            assertEquals(3, presentation.shownTab)
            assertEquals(1f, presentation.rowsShown.value, 0f)
            assertSame(oldVisit, rowsVisit)
            assertSame(oldScroll, rowsScroll)
            assertEquals(72, rowsScroll.value)
        }
    }

    @Test
    fun aNewTabDuringFadeInCannotLeaveAnIntermediateTabDimOrReplaceTheLatestRequest() {
        show()
        select(4)
        advance(160L)
        compose.runOnIdle {
            assertEquals(4, presentation.shownTab)
            assertTrue("Prefs still fading in", presentation.rowsShown.value >= 0f && presentation.rowsShown.value < 1f)
        }
        select(2)
        advance(48L)
        select(3)
        advance(400L)
        compose.runOnIdle {
            assertEquals(3, presentation.shownTab)
            assertEquals(1f, presentation.rowsShown.value, 0f)
        }
    }

    @Test
    fun videoAndModelRowsAtIndexThreeKeepIndependentScrollAcrossShortTabsAndReturningVisits() {
        show()
        compose.onNodeWithText("Video rows").assertIsDisplayed()
        scrollTo(96)
        val video = rowsScroll
        modelOpen(true)
        advance(64L)
        compose.onNodeWithText("3D rows").assertIsDisplayed()
        assertScroll(0)
        assertNotSame(video, rowsScroll)
        scrollTo(174)
        val threeD = rowsScroll

        modelOpen(false)
        advance(64L)
        assertScroll(96)
        assertNotSame(threeD, rowsScroll)
        select(0)
        advance(400L)
        compose.onNodeWithText("Short tab").assertIsDisplayed()
        compose.runOnIdle {
            assertEquals(0, rowsScroll.value)
            assertEquals(0, rowsScroll.maxValue)
        }
        select(3)
        advance(400L)
        assertScroll(96)
        modelOpen(true)
        advance(64L)
        assertScroll(174)
    }

    @Test
    fun sharedPrefsRowsRetainTheSameMountedRowsAndScrollOwnerWhenModelFlagChanges() {
        show()
        select(4)
        advance(400L)
        scrollTo(80)
        val old = rowsScroll
        val visit = rowsVisit
        modelOpen(true)
        advance(64L)
        compose.runOnIdle {
            assertEquals(4, presentation.shownTab)
            assertEquals(1f, presentation.rowsShown.value, 0f)
            assertSame(old, rowsScroll)
            assertSame(visit, rowsVisit)
            assertEquals(80, rowsScroll.value)
        }
        for (index in 0..3) assertTrue(actionsTabRowsKey(index, false) != actionsTabRowsKey(index, true))
        for (index in 4..5) assertEquals(actionsTabRowsKey(index, false), actionsTabRowsKey(index, true))
    }

    @Test
    fun actualActionsPanelUsesPresentationAndScrollOwnerOfTheShownRows() {
        val panel = File("src/main/java/hex/vncvltvred/menrva/ui/ActionsPanel.kt").readText()
        assertTrue(panel.contains("val tabPresentation = rememberActionsTabPresentation(vm.actionsTab)"))
        assertTrue(panel.contains("val shownTab = tabPresentation.shownTab"))
        assertTrue(panel.contains("val rowsShown = tabPresentation.rowsShown"))
        assertTrue(panel.contains("ActionsTabRows(rowScrolls, shownTab, model) { scroll ->"))
        val rows = panel.substringAfter("ActionsTabRows(rowScrolls, shownTab, model) { scroll ->").substringBefore("// the time-lapse in full")
        assertTrue(rows.contains("kineticVerticalScroll(scroll)"))
        assertTrue(rows.contains("graphicsLayer { alpha = rowsShown.value }"))
        assertTrue(rows.contains("if (shownTab == 1 && !model) PluginCanvasRows(vm)"))
        assertTrue(panel.contains("if (model && shownTab <= 3) modelGroups(vm, shownTab"))
        assertTrue(panel.contains("if (shownTab == PLUGINS_TAB) {\n                    PluginList(vm, Modifier.graphicsLayer { alpha = rowsShown.value }"))
    }
}
