package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class LibraryCardPinchTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private var ids by mutableStateOf(listOf(11uL, 22uL))
    private var visit by mutableStateOf<Any>(Any())
    private val opened = mutableListOf<ULong>()
    private var shown: ULong? = null

    private fun cards() {
        compose.setContent {
            val owner = visit
            val bounds = remember(owner) { HashMap<ULong, Rect>() }
            var origin by remember(owner) { mutableStateOf(Offset.Zero) }
            Row(
                Modifier.width(240.dp).height(120.dp).testTag("cards")
                    .onGloballyPositioned { origin = it.positionInWindow() }
                    .libraryCardPinch(
                        owner, { origin }, { visit === owner },
                        cardAt = { at -> bounds.entries.singleOrNull { it.value.contains(at) }?.key },
                        contains = { ids.contains(it) },
                        onShown = { id, _ -> shown = id },
                        onOpen = { opened += it },
                    ),
            ) {
                for (id in ids) key(id) {
                    DisposableEffect(id, owner) { onDispose { bounds.remove(id) } }
                    Box(Modifier.size(80.dp, 120.dp).onGloballyPositioned { bounds[id] = it.boundsInWindow() })
                }
            }
        }
    }

    private fun begin(x: Float = .5f) {
        compose.onNodeWithTag("cards").performTouchInput {
            val at = Offset(this.width * x, this.height * .5f)
            down(0, at - Offset(0f, this.height * .1f))
            down(1, at + Offset(0f, this.height * .1f))
        }
        compose.waitForIdle()
    }

    private fun spread(x: Float = .5f) {
        compose.onNodeWithTag("cards").performTouchInput {
            val at = Offset(this.width * x, this.height * .5f)
            updatePointerTo(0, at - Offset(0f, this.height * .3f))
            updatePointerTo(1, at + Offset(0f, this.height * .3f))
            move()
        }
        compose.waitForIdle()
    }

    private fun release() {
        compose.onNodeWithTag("cards").performTouchInput { up(1); up(0) }
        compose.waitForIdle()
    }

    @Test
    fun insertedDuplicateDoesNotTakeThePinchedCardsOriginalPosition() {
        cards()
        begin()
        compose.runOnIdle {
            assertEquals(22uL, shown)
            ids = listOf(11uL, 99uL, 22uL)
        }
        spread()
        release()
        compose.runOnIdle {
            assertEquals(listOf(22uL), opened)
            assertNull(shown)
        }
    }

    @Test
    fun disappearedCardOrRetiredVisitCannotOpenTheNewOccupant() {
        cards()
        begin()
        compose.runOnIdle { ids = listOf(11uL, 99uL) }
        spread()
        release()
        compose.runOnIdle {
            assertTrue(opened.isEmpty())
            ids = listOf(11uL, 22uL)
        }
        begin()
        spread()
        compose.runOnIdle { visit = Any() }
        compose.waitForIdle()
        compose.runOnIdle { visit = Any() }
        release()
        compose.runOnIdle { assertTrue(opened.isEmpty()) }

        begin()
        spread()
        release()
        compose.runOnIdle { assertEquals(listOf(22uL), opened) }
    }

    @Test
    fun emptyStartAndCanceledPinchCannotAcquireAnotherCard() {
        cards()
        begin(.83f)
        spread(.5f)
        release()
        compose.runOnIdle { assertTrue(opened.isEmpty()) }
        begin()
        spread()
        compose.onNodeWithTag("cards").performTouchInput { cancel() }
        compose.waitForIdle()
        compose.runOnIdle {
            assertTrue(opened.isEmpty())
            assertNull(shown)
        }
        begin()
        spread()
        release()
        compose.runOnIdle { assertEquals(listOf(22uL), opened) }
    }

    @Test
    fun thresholdIsStrictAndCurrentIdentityRemainsRequired() {
        val exists: (ULong) -> Boolean = { it == 22uL }
        assertNull(libraryCardPinchTarget(22uL, 2f, true, exists))
        assertEquals(22uL, libraryCardPinchTarget(22uL, Math.nextUp(2f), true, exists))
        assertNull(libraryCardPinchTarget(22uL, 3f, false, exists))
        assertNull(libraryCardPinchTarget(99uL, 3f, true, exists))
        assertNull(libraryCardPinchTarget(null, 3f, true, exists))
    }

    @Test
    fun actualGridAndViewModelUseStableCardAndVisitRatherThanNumericalSlot() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val ui = File("$base/ui/BrushLibrary.kt").readText().substringAfter("private fun LibrariesPanel(").substringBefore("private fun LibraryCard(")
        val vm = File("$base/canvas/CanvasViewModel.kt").readText()
        assertTrue(ui.contains("vm.session === session && vm.libraryCardsVisit === visit"))
        assertTrue(ui.contains("items(libraries.size, key = { libraries[it].id.toString() })"))
        assertTrue(ui.contains("cardBounds[id]?.first === placement"))
        assertTrue(ui.contains("contains = { id -> vm.brushLibraries.any { it.id == id } }"))
        assertTrue(ui.contains("onOpen = vm::openLibrary"))
        assertFalse(ui.contains("vm.brushLibraries.getOrNull(card)"))
        assertTrue(vm.substringAfter("var panel: Panel").substringBefore("var floatingColorsAt").contains("libraryCardsVisit = Any()"))
        assertTrue(vm.substringAfter("var showingLibraries: Boolean").substringBefore("var renamingLibrary").contains("libraryCardsVisit = Any()"))
    }
}
