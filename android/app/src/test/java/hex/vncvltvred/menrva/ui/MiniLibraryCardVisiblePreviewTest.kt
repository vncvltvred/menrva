package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.BrushInfo
import hex.vncvltvred.menrva.core.BrushLibraryInfo
import hex.vncvltvred.menrva.core.BrushSetInfo
import hex.vncvltvred.menrva.mini.LibraryBrushPreviewTurns
import hex.vncvltvred.menrva.mini.LibraryCardSize
import hex.vncvltvred.menrva.mini.LibraryCards
import hex.vncvltvred.menrva.mini.cardBrushColumnVisible
import hex.vncvltvred.menrva.mini.visibleLibraryBrushPreview
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

class MiniLibraryCardBrushStripTest {
    @Test
    fun onlyPositiveClippedBrushStripIntersectionAdmitsAPreview() {
        // An inset-aware viewport [-8, 222) and two measured mdpi cards.
        assertTrue(cardBrushColumnVisible(0, 177, 83, 85, -8, 222))
        assertFalse(cardBrushColumnVisible(181, 177, 83, 85, -8, 222))
        // Exact contact is not a visible pixel; either partial strip is.
        assertFalse(cardBrushColumnVisible(139, 177, 83, 85, -8, 222))
        assertTrue(cardBrushColumnVisible(138, 177, 83, 85, -8, 222))
        assertFalse(cardBrushColumnVisible(-176, 177, 83, 85, -8, 222))
        assertTrue(cardBrushColumnVisible(-175, 177, 83, 85, -8, 222))
        // A constrained item's actual width clips its brush strip.
        assertFalse(cardBrushColumnVisible(0, 80, 83, 85, -8, 222))
        assertFalse(cardBrushColumnVisible(0, 177, 83, 85, 10, 10))
    }
}

/** The actual Mini horizontal list, with its measured card geometry and
 * the shared production visible-preview producer. Stub only native pixels
 * to count which cards can reach the producer. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w400dp-h700dp-mdpi")
class MiniLibraryCardVisiblePreviewTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private data class Receipt(val library: ULong, val source: Int)
    private fun card(id: ULong): BrushLibraryInfo {
        val brush = BrushInfo(0u, 0u, "Same brush", 0uL)
        return BrushLibraryInfo("Library $id", false, listOf(BrushSetInfo("Set", listOf(brush), 0u, 0u)), id)
    }

    private val libraries = mutableStateOf((1..240).map { card(it.toULong()) })
    private val requested = mutableStateOf<Pair<Int, Int>?>(null)
    private val revision = mutableIntStateOf(0)
    private var source = 0
    private val reads = mutableListOf<Receipt>()
    private val sizes = mutableListOf<Pair<UInt, UInt>>()
    private lateinit var scroll: LazyListState

    private fun show() {
        val turns = LibraryBrushPreviewTurns(dispatcher = Dispatchers.Unconfined)
        compose.setContent {
            val state = rememberLazyListState()
            SideEffect { scroll = state }
            LaunchedEffect(requested.value) {
                requested.value?.let { state.scrollToItem(it.first, it.second) }
            }
            // Two cards, the second visible only through its left-column
            // sliver at rest. True card dimensions, horizontal inset/gap.
            LibraryCards(libraries.value, state, Modifier.size(230.dp, LibraryCardSize.Height).testTag("mini-cards")) { lib, visible ->
                val brush = lib.sets[0].brushes[0]
                val picture = visibleLibraryBrushPreview(
                    visible, lib.id, brush, revision.intValue, 96u to 29u,
                    prepare = { Receipt(lib.id, source) },
                    current = { it.library == lib.id && it.source == source },
                    draw = { receipt, pixels ->
                        reads += receipt
                        sizes += pixels
                        "picture ${receipt.library}:${receipt.source}"
                    },
                    turns = turns,
                )
                Box(Modifier.size(LibraryCardSize.Width, LibraryCardSize.Height)) {
                    Text(picture ?: lib.name, Modifier.offset(x = if (picture == null) 0.dp else LibraryCardSize.BrushX))
                }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun partialSetsOnlyCardsAndOffscreenCardsNeverProduceNativeReads() {
        show()
        compose.runOnIdle {
            assertEquals(listOf(1L, 2L), scroll.layoutInfo.visibleItemsInfo.map { it.key })
            assertEquals(listOf(Receipt(1uL, 0)), reads)
        }
        compose.onNodeWithText("picture 1:0").assertIsDisplayed()

        compose.onNodeWithTag("mini-cards").performScrollToIndex(100)
        compose.waitForIdle()
        compose.runOnIdle {
            assertTrue(reads.any { it.library == 101uL })
            assertFalse(reads.any { it.library == 50uL })
            assertTrue(reads.size < 8)
            assertEquals(setOf(96u to 29u), sizes.toSet())
        }
    }

    @Test
    fun horizontalAnchorSurvivesInsertionAndOnlyTheCurrentVisibleTokensRefresh() {
        show()
        compose.runOnIdle { requested.value = 1 to 47 }
        compose.waitForIdle()
        val anchored = compose.runOnIdle {
            libraries.value[scroll.firstVisibleItemIndex].id to scroll.firstVisibleItemScrollOffset
        }
        assertEquals(2uL to 47, anchored)
        compose.runOnIdle {
            libraries.value = listOf(card(500uL)) + libraries.value
        }
        compose.waitForIdle()
        compose.runOnIdle {
            assertEquals(anchored, libraries.value[scroll.firstVisibleItemIndex].id to scroll.firstVisibleItemScrollOffset)
            assertFalse(reads.any { it.library == 500uL })
            source++
            revision.intValue++
        }
        compose.waitForIdle()
        compose.onNodeWithText("picture 2:1").assertIsDisplayed()
        compose.runOnIdle {
            assertTrue(reads.any { it.library == 2uL && it.source == 1 })
            assertFalse(reads.any { it.library == 500uL })
            assertEquals(setOf(96u to 29u), sizes.toSet())
        }
    }
}
