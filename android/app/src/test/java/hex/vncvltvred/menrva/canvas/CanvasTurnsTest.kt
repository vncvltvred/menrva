package hex.vncvltvred.menrva.canvas

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A brush chosen or the studio opened while something holds the canvas (an autosave held it ten
 * seconds on a tablet): the app's thread goes on at once, and what was asked is done in order once
 * the canvas is free.
 */
class CanvasTurnsTest {
    private val app = Executors.newSingleThreadExecutor { Thread(it, "app") }
    private val scope = CoroutineScope(SupervisorJob() + app.asCoroutineDispatcher())
    private val turns = CanvasTurns(scope)
    private val canvas = ReentrantLock()
    private val done = mutableListOf<String>()

    @After
    fun end() {
        scope.cancel()
        app.shutdownNow()
    }

    private fun free() = canvas.tryLock(20, TimeUnit.MILLISECONDS).also { if (it) canvas.unlock() }

    private fun take(name: String, also: () -> Unit = {}) = turns.take(::free, { canvas.withLock { } }) {
        done += name
        also()
    }

    /** [f] on the app's thread: how long it took there (ms). */
    private fun onApp(f: () -> Unit): Long = app.submit<Long> {
        val began = System.nanoTime()
        f()
        (System.nanoTime() - began) / 1_000_000
    }.get(5, TimeUnit.SECONDS)

    private fun doneBy(count: Int): List<String> {
        val until = System.nanoTime() + 5_000_000_000
        while (System.nanoTime() < until) {
            val now = app.submit<List<String>> { done.toList() }.get()
            if (now.size >= count) return now
            Thread.sleep(5)
        }
        return app.submit<List<String>> { done.toList() }.get()
    }

    @Test
    fun withTheCanvasFreeItIsDoneAtOnce() {
        onApp {
            take("choose")
            assertEquals(listOf("choose"), done)
        }
    }

    @Test
    fun queuedBulkBrushDeleteNeverTargetsOrClearsASelectionMadeWhileCanvasIsHeld() {
        val selection = BrushDeleteSelectionOwner<Any>()
        val session = Any()
        val library = 7uL
        val stored = mutableListOf(11uL, 22uL, 33uL)
        var outcome: BrushDeleteSelectionOwner.Outcome? = null
        fun remove(ids: List<ULong>): Boolean {
            if (!ids.all { it in stored }) return false
            stored.removeAll(ids)
            return true
        }

        val held = CountDownLatch(1)
        val release = CountDownLatch(1)
        val holder = thread {
            canvas.withLock {
                held.countDown()
                check(release.await(5, TimeUnit.SECONDS))
            }
        }
        assertTrue(held.await(5, TimeUnit.SECONDS))
        try {
            onApp {
                selection.toggle(11uL)
                selection.toggle(22uL)
                val question = selection.ask(session, library)!!
                assertTrue(selection.admit(question, session, library))
                take("delete A+B") {
                    outcome = selection.execute(question, session, library, ::remove)
                }
                assertNull(outcome)
            }
            onApp {
                selection.clear()
                selection.toggle(33uL)
                assertEquals(listOf(33uL), selection.picks)
            }
        } finally {
            release.countDown()
        }
        holder.join()
        assertEquals(listOf("delete A+B"), doneBy(1))
        onApp {
            assertEquals(BrushDeleteSelectionOwner.Outcome.Retired, outcome)
            assertEquals(listOf(11uL, 22uL, 33uL), stored)
            assertEquals(listOf(33uL), selection.picks)

            selection.clear()
            selection.toggle(11uL)
            selection.toggle(22uL)
            val fresh = selection.ask(session, library)!!
            assertTrue(selection.admit(fresh, session, library))
            take("fresh delete A+B") {
                outcome = selection.execute(fresh, session, library, ::remove)
            }
            assertEquals(BrushDeleteSelectionOwner.Outcome.Deleted, outcome)
            assertEquals(listOf(33uL), stored)
            assertTrue(selection.picks.isEmpty())
            assertEquals(BrushDeleteSelectionOwner.Outcome.Retired, selection.execute(fresh, session, library, ::remove))
        }
    }

    @Test
    fun repeatedIdsAfterSelectionChangeAndWrongLibraryOrSessionCannotInheritQuestion() {
        onApp {
            val selection = BrushDeleteSelectionOwner<Any>()
            val canvasA = Any()
            val canvasB = Any()
            selection.toggle(11uL)
            selection.toggle(22uL)
            val old = selection.ask(canvasA, 7uL)!!
            selection.clear()
            selection.toggle(11uL)
            selection.toggle(22uL)
            val current = selection.ask(canvasA, 7uL)!!
            selection.cancel(old)
            assertSame(current, selection.question)
            assertFalse(selection.admit(old, canvasA, 7uL))
            assertTrue(selection.admit(current, canvasA, 7uL))
            selection.toggle(33uL)
            selection.toggle(33uL)
            assertEquals(listOf(11uL, 22uL), selection.picks)
            assertEquals(BrushDeleteSelectionOwner.Outcome.Retired,
                selection.execute(current, canvasA, 7uL) { error("old visit must not remove") })
            val otherLibrary = selection.ask(canvasA, 7uL)!!
            assertTrue(selection.admit(otherLibrary, canvasA, 7uL))
            assertEquals(BrushDeleteSelectionOwner.Outcome.Retired,
                selection.execute(otherLibrary, canvasA, 8uL) { error("another library must not remove") })
            val otherCanvas = selection.ask(canvasA, 7uL)!!
            assertFalse(selection.admit(otherCanvas, canvasB, 7uL))
            assertEquals(listOf(11uL, 22uL), selection.picks)
        }
    }

    @Test
    fun actualBrushLibraryUsesConfirmedIdsAndNeverReReadsSelectionInsideQueuedDelete() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = java.io.File("$base/canvas/CanvasViewModel.kt").readText()
        val panel = java.io.File("$base/ui/BrushLibrary.kt").readText()
        val delete = vm.substringAfter("internal fun deletePickedBrushes(").substringBefore("\n    }")
        assertTrue(delete.contains("brushDeleteSelection.admit(question, session, libraryInUse)"))
        assertTrue(delete.contains("whenCanvasFree"))
        assertTrue(delete.contains("brushDeleteSelection.execute(question, session, libraryInUse)"))
        assertTrue(delete.contains("question.canvas.deleteBrushesInLibraryById(question.library, ids)"))
        assertFalse(delete.contains("pickedBrushes.toList()"))
        assertFalse(panel.contains("vm.pickedBrushes.clear()"))
        assertTrue(panel.contains("vm.askPickedBrushDeletion()"))
        assertTrue(panel.contains("onAction = { vm.deletePickedBrushes(it) }"))
    }

    @Test
    fun withTheCanvasHeldTheAppGoesOnAndEachIsDoneInOrderOnceItIsFree() {
        val held = CountDownLatch(1)
        val holder = thread {
            canvas.withLock {
                held.countDown()
                Thread.sleep(600)
            }
        }
        held.await()
        val took = onApp {
            take("choose")
            take("open") { take("within") }
            take("name")
        }
        assertTrue("the app's thread was held up $took ms", took < 300)
        assertEquals("nothing is done while it is held", emptyList<String>(), app.submit<List<String>> { done.toList() }.get())
        holder.join()
        val order = doneBy(4)
        assertEquals(listOf("choose", "open", "name", "within"), order)
        // free again: done at once, as ever
        onApp {
            take("after")
            assertEquals("after", done.last())
        }
    }
}
