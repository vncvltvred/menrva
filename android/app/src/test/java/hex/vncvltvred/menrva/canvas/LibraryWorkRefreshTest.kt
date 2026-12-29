package hex.vncvltvred.menrva.canvas

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryWorkRefreshTest {
    @Test
    fun failedRemovalWithChangedNativeActiveIdentityRefreshesWithoutKeeping() {
        assertEquals(LibraryWorkRefresh(active = true, keep = false), libraryWorkRefresh(ok = false, changed = true, switched = true))
        assertEquals(LibraryWorkRefresh(active = true, keep = false), libraryWorkRefresh(ok = false, changed = false, switched = true))
        assertEquals(LibraryWorkRefresh(active = false, keep = false), libraryWorkRefresh(ok = false, changed = true, switched = false))
        assertEquals(LibraryWorkRefresh(active = true, keep = true), libraryWorkRefresh(ok = true, changed = true, switched = true))
        assertEquals(LibraryWorkRefresh(active = false, keep = false), libraryWorkRefresh(ok = true, changed = false, switched = false))
        assertEquals(LibraryWorkRefresh(active = true, keep = false), libraryWorkRefresh(ok = true, changed = false, switched = true))
    }

    @Test
    fun actualCompletionRefreshesBrushSlidersAndRejectsRetiredCardPreviewWithoutRetryWrite() {
        val vm = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val work = vm.substringAfter("private fun libraryWork(").substringBefore("fun openLibrary(")
        assertTrue(work.indexOf("session !== s") < work.indexOf("val actual = s.brushLibraries()"))
        assertTrue(work.contains("it != libraryInUse"))
        assertTrue(work.contains("libraryWorkRefresh(ok, changed, switched)"))
        assertTrue(work.contains("libraryChanged(actualLibraries = actual, keep = refresh.keep)"))
        assertTrue(work.contains("if (!ok) message = failure"))
        assertFalse(work.contains("keepBrushLibrary("))
        val changed = vm.substringAfter("private fun libraryChanged(").substringBefore("fun duplicateBrush(")
        assertTrue(changed.contains("actualLibraries?.firstOrNull { it.current }?.sets"))
        assertTrue(changed.contains("currentBrush = s.currentBrush()"))
        assertTrue(changed.contains("readSliders()"))
        assertTrue(changed.contains("previewRound++"))
        assertTrue(changed.contains("if (keep) keepBrushLibrary(s)"))
        val cards = vm.substringAfter("private fun readLibraries(").substringBefore("private fun libraryWork(")
        assertTrue(cards.contains("cardPreviewRound++"))
        assertTrue(cards.contains("session === s && cardPreviewRound == round"))
    }
}
