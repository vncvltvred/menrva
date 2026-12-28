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
    fun newCreationOpensItsOwnStudioBeforeAQueuedToolChoice() {
        val held = CountDownLatch(1)
        val release = CountDownLatch(1)
        var current = 33uL
        var studio: ULong? = null
        val holder = thread {
            canvas.withLock {
                held.countDown()
                check(release.await(5, TimeUnit.SECONDS))
            }
        }
        assertTrue(held.await(5, TimeUnit.SECONDS))
        try {
            onApp {
                take("create and open A") {
                    // One native create-and-open call owns both results in this turn.
                    current = 11uL
                    studio = 11uL
                }
                take("choose C") { current = 33uL }
                assertNull(studio)
            }
        } finally {
            release.countDown()
        }
        holder.join()
        assertEquals(listOf("create and open A", "choose C"), doneBy(2))
        onApp {
            assertEquals(11uL, studio)
            assertEquals(33uL, current)
        }
        val vm = java.io.File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val create = vm.substringAfter("fun newBrush()").substringBefore("\n    }")
        val close = vm.substringAfter("private fun studioClosed(").substringBefore("\n    }")
        assertTrue(create.contains("s.newBrushStudioInLibraryById(library, set)"))
        assertTrue(create.contains("studioNew = NewStudioBrush(s, library, made.id)"))
        assertTrue(create.contains("showNativeStudio(s, made.name)"))
        assertFalse(create.contains("openStudio()"))
        assertFalse(create.contains("newBrushById(set)"))
        assertTrue(close.contains("new.canvas.discardStudioBrushInLibraryById(new.library, new.id)"))
        assertFalse(close.contains("deleteBrushById"))
    }

    @Test
    fun queuedPairUsesDisplayedPrimaryAndRejectsChangedPrimaryOrPickedVisit() {
        val selection = BrushDeleteSelectionOwner<Any>()
        val session = Any()
        val library = 7uL
        var primary: ULong = 11uL
        var primaryVisit = Any()
        var combined: Pair<ULong, ULong>? = null
        fun combine(first: ULong, second: ULong): Boolean {
            combined = first to second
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
                selection.toggle(22uL)
                // A prior queued Choose C is run before the delayed Combine A+B.
                take("choose C") { primary = 33uL; primaryVisit = Any() }
                val pair = selection.combination(session, library, primary, primaryVisit)!!
                assertTrue(selection.admitCombination(pair, session, library, primary, primaryVisit))
                take("combine A+B") {
                    assertFalse(selection.executeCombination(pair, session, library, primary, primaryVisit, ::combine))
                }
            }
        } finally {
            release.countDown()
        }
        holder.join()
        assertEquals(listOf("choose C", "combine A+B"), doneBy(2))
        onApp {
            assertNull(combined)
            assertEquals(33uL, primary)
            assertEquals(listOf(22uL), selection.picks)
            primary = 11uL
            primaryVisit = Any()
            val stale = selection.combination(session, library, primary, primaryVisit)!!
            assertTrue(selection.admitCombination(stale, session, library, primary, primaryVisit))
            // A→C→A is a new primary visit even with the same picked B.
            primaryVisit = Any()
            assertFalse(selection.executeCombination(stale, session, library, primary, primaryVisit, ::combine))
            val oldPick = selection.combination(session, library, primary, primaryVisit)!!
            assertTrue(selection.admitCombination(oldPick, session, library, primary, primaryVisit))
            // Picked B→none→B is a new selection even with the same primary.
            selection.toggle(22uL)
            selection.toggle(22uL)
            assertFalse(selection.executeCombination(oldPick, session, library, primary, primaryVisit, ::combine))
            assertNull(combined)
            val fresh = selection.combination(session, library, primary, primaryVisit)!!
            assertTrue(selection.admitCombination(fresh, session, library, primary, primaryVisit))
            assertTrue(selection.executeCombination(fresh, session, library, primary, primaryVisit, ::combine))
            assertEquals(11uL to 22uL, combined)
            assertTrue(selection.picks.isEmpty())
            assertFalse(selection.executeCombination(fresh, session, library, primary, primaryVisit, ::combine))
        }
    }

    @Test
    fun studioSplitQuestionCannotCloseOrPartAnotherOrReopenedVisit() {
        onApp {
            val owner = BrushStudioSplitOwner<Any>()
            val canvas = Any()
            val lib = 7uL
            owner.begin(canvas, lib, 11uL)
            owner.ask(owner.visit!!)
            val a = owner.question!!
            assertTrue(owner.admit(a, canvas, lib))
            owner.begin(canvas, lib, 33uL)
            owner.ask(owner.visit!!)
            val c = owner.question!!
            owner.cancel(a)
            assertSame(c, owner.question)
            assertFalse(owner.execute(a, canvas, lib) { error("a retired split must not close C") })
            assertEquals(33uL, owner.visit?.brush)
            assertTrue(owner.admit(c, canvas, lib))
            owner.begin(canvas, lib, 33uL)
            assertFalse(owner.execute(c, canvas, lib) { error("reopened C is a new studio visit") })
            owner.begin(canvas, lib, 11uL)
            owner.ask(owner.visit!!)
            val fresh = owner.question!!
            assertTrue(owner.admit(fresh, canvas, lib))
            var parted: ULong? = null
            assertTrue(owner.execute(fresh, canvas, lib) { parted = it.brush; true })
            assertEquals(11uL, parted)
            assertNull(owner.visit)
            assertFalse(owner.execute(fresh, canvas, lib) { error("one answer was consumed") })
        }
    }

    @Test
    fun actualPairAndStudioCallbacksCarryReviewedNativeOwners() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = java.io.File("$base/canvas/CanvasViewModel.kt").readText()
        val library = java.io.File("$base/ui/BrushLibrary.kt").readText()
        val studio = java.io.File("$base/ui/BrushStudio.kt").readText()
        val combine = vm.substringAfter("internal fun combinePicked(").substringBefore("\n    }")
        val split = vm.substringAfter("internal fun uncombineStudio(").substringBefore("\n    }")
        assertTrue(library.contains("vm.combinePicked(combination)"))
        assertTrue(combine.contains("brushDeleteSelection.admitCombination(pair, session, libraryInUse, currentBrush?.id, currentBrushVisit)"))
        assertTrue(combine.contains("pair.canvas.combineBrushesInLibraryById(pair.library, first, second)"))
        assertFalse(combine.contains("pickedBrushes.singleOrNull()"))
        assertTrue(studio.contains("vm.uncombineStudio(it)"))
        assertTrue(split.contains("studioSplitOwner.admit(question, session, libraryInUse)"))
        assertTrue(split.contains("visit.canvas.uncombineStudioBrushInLibraryById(visit.library, visit.brush)"))
        assertTrue(split.contains("studioClosed(keep = true, nativeClosed = true)"))
        assertFalse(split.contains("currentBrush"))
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
