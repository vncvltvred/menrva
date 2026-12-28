package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.BrushInfo
import hex.vncvltvred.menrva.mini.LibraryBrushPreviewTurns
import hex.vncvltvred.menrva.mini.LibraryBrushResults
import hex.vncvltvred.menrva.mini.PocketSize
import hex.vncvltvred.menrva.mini.searched
import hex.vncvltvred.menrva.mini.visibleLibraryBrushPreview
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The actual lazy results and visible producer used by the Mini page.
 * Stub only the native picture read to count exact viewport requests;
 * full native pixel/source parity has a separate Rust fixture. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w400dp-h700dp-mdpi")
class MiniBrushVisiblePreviewTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private data class Receipt(val id: ULong, val source: Int)
    private data class Admission(val id: ULong, val visible: Set<Any>)
    private val rows = (0 until 1200).map { i ->
        BrushInfo((i / 60).toUInt(), (i % 60).toUInt(), if (i == 10 || i == 910) "Needle ${i + 1}" else "Brush ${i + 1}", (i + 1).toULong())
    }
    private val query = mutableStateOf("")
    private val revision = mutableIntStateOf(0)
    private var source = 0
    private val admissions = mutableListOf<Admission>()
    private val reads = mutableListOf<Receipt>()
    private val requestedPixels = mutableListOf<Pair<UInt, UInt>>()
    private lateinit var scroll: LazyListState

    private fun show() {
        val owner = Any()
        // The fake read is immediate; actual concurrency/cancellation of
        // blocking work is controlled by LibraryBrushPreviewTurnsTest.
        val turns = LibraryBrushPreviewTurns(dispatcher = Dispatchers.Unconfined)
        compose.setContent {
            val state = rememberLazyListState()
            SideEffect { scroll = state }
            val listed = remember(query.value) { searched(rows, query.value) { it.name } }
            LibraryBrushResults(listed, state, Modifier.size(210.dp, PocketSize.BrushPitch * 2).testTag("mini-brush-results")) { brush, visible ->
                val picture = visibleLibraryBrushPreview(
                    visible, owner, brush, revision.intValue, 192u to 64u,
                    prepare = {
                        admissions += Admission(it.id, state.layoutInfo.visibleItemsInfo.map { item -> item.key }.toSet())
                        Receipt(it.id, source)
                    },
                    current = { it.source == source },
                    draw = { receipt, pixels ->
                        reads += receipt
                        requestedPixels += pixels
                        "picture ${receipt.id}:${receipt.source}"
                    },
                    turns = turns,
                )
                Box(Modifier.fillMaxWidth().height(PocketSize.BrushPitch)) {
                    Text(picture ?: brush.name)
                }
            }
        }
        compose.waitForIdle()
    }

    @Test
    fun thousandsOfMatchesPrepareOnlyVisibleRowsAndRetainUnchangedPicturesAcrossRefresh() {
        show()
        compose.runOnIdle {
            assertTrue(reads.isNotEmpty())
            assertTrue("two-row viewport, not 1,200 eager producers", reads.size <= 3)
            assertTrue(admissions.all { it.id.toLong() in it.visible })
            assertEquals(setOf(192u to 64u), requestedPixels.toSet())
        }
        val before = compose.runOnIdle { reads.size }
        compose.runOnIdle { revision.intValue++ }
        compose.waitForIdle()
        compose.runOnIdle { assertEquals(before, reads.size) }

        compose.onNodeWithTag("mini-brush-results").performScrollToIndex(600)
        compose.waitForIdle()
        compose.runOnIdle {
            val actual = scroll.layoutInfo.visibleItemsInfo.map { it.key }.toSet()
            assertTrue(actual.contains(601L))
            assertTrue(reads.any { it.id == 601uL })
            assertTrue(admissions.all { it.id.toLong() in it.visible })
            assertTrue(reads.size < rows.size / 10)
        }
        compose.onNodeWithText("picture 601:0").assertIsDisplayed()
    }

    @Test
    fun searchKeepsOrderAndAChangedSourceNeverRetainsItsOldPicture() {
        show()
        compose.runOnIdle { query.value = " needle " }
        compose.waitForIdle()
        compose.runOnIdle {
            assertEquals(listOf(11L, 911L), scroll.layoutInfo.visibleItemsInfo.map { it.key })
            assertTrue(admissions.all { it.id.toLong() in it.visible })
        }
        compose.onNodeWithText("picture 11:0").assertIsDisplayed()
        compose.onNodeWithText("picture 911:0").assertIsDisplayed()
        compose.runOnIdle { source++; revision.intValue++ }
        compose.waitForIdle()
        compose.onNodeWithText("picture 11:1").assertIsDisplayed()
        compose.onNodeWithText("picture 911:1").assertIsDisplayed()
        compose.runOnIdle {
            assertTrue(reads.any { it.id == 11uL && it.source == 1 })
            assertTrue(reads.any { it.id == 911uL && it.source == 1 })
            assertEquals(setOf(192u to 64u), requestedPixels.toSet())
        }
    }
}

class LibraryBrushPreviewTurnsTest {
    @Test
    fun anInvisibleQueuedReadCancelsAndAnAdmittedBlockingReadNeverReleasesItsTurnEarly() = runBlocking {
        val turns = LibraryBrushPreviewTurns()
        val entered = CountDownLatch(2)
        val release = CountDownLatch(1)
        val active = AtomicInteger()
        val peak = AtomicInteger()
        val oldReads = AtomicInteger()
        val queuedReads = AtomicInteger()
        val latestReads = AtomicInteger()

        fun blockingRead() {
            val now = active.incrementAndGet()
            peak.updateAndGet { maxOf(it, now) }
            oldReads.incrementAndGet()
            entered.countDown()
            try {
                assertTrue(release.await(10, TimeUnit.SECONDS))
            } finally {
                active.decrementAndGet()
            }
        }

        val first = launch { turns.read { blockingRead() } }
        val second = launch { turns.read { blockingRead() } }
        try {
            assertTrue(withContext(Dispatchers.IO) { entered.await(10, TimeUnit.SECONDS) })
            val invisible = launch(start = CoroutineStart.UNDISPATCHED) { turns.read { queuedReads.incrementAndGet() } }
            invisible.cancelAndJoin()
            // Native calls already entered are blocking. Cancelling this
            // coroutine cannot pretend its physical call has stopped.
            first.cancel()
            val latest = launch(start = CoroutineStart.UNDISPATCHED) {
                turns.read {
                    val now = active.incrementAndGet()
                    peak.updateAndGet { maxOf(it, now) }
                    latestReads.incrementAndGet()
                    active.decrementAndGet()
                }
            }
            assertEquals(2, oldReads.get())
            assertEquals(0, queuedReads.get())
            assertEquals(0, latestReads.get())
            release.countDown()
            first.join()
            second.join()
            latest.join()
            assertEquals(0, queuedReads.get())
            assertEquals(1, latestReads.get())
            assertEquals(2, peak.get())
        } finally {
            release.countDown()
        }
    }
}
