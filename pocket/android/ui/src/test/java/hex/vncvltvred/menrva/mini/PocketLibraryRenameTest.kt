package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.core.BrushLibraryInfo
import hex.vncvltvred.menrva.core.CanvasSessionInterface
import java.io.File
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PocketLibraryRenameTest {
    private var active = 11uL
    private var name = "A"
    private var canWrite = false
    private val attempts = mutableListOf<Pair<ULong, String>>()

    private val native = Proxy.newProxyInstance(
        CanvasSessionInterface::class.java.classLoader,
        arrayOf(CanvasSessionInterface::class.java),
    ) { _, method, args ->
        when (method.name.substringBefore('-')) {
            "brushLibraries" -> listOf(
                BrushLibraryInfo(name, active == 11uL, emptyList(), 11uL),
                BrushLibraryInfo("Other", active == 22uL, emptyList(), 22uL),
            )
            "renameBrushLibraryById" -> {
                val called = args.orEmpty()
                val id = (called[0] as? Long)?.toULong() ?: called[0] as ULong
                val typed = called[1] as String
                attempts += id to typed
                if (canWrite && id == 11uL) name = typed
                canWrite
            }
            else -> error("Unexpected call: ${method.name}")
        }
    } as CanvasSessionInterface

    @Test
    fun actualReviewHelperReportsFailureAndIdenticalRetryIsNotSkipped() {
        assertEquals(LibraryRenameResult.Refused, renameReviewedLibrary(native, 11uL, "A", " B "))
        assertEquals("A", name)
        assertEquals(listOf(11uL to "B"), attempts)
        assertEquals(LibraryRenameResult.Refused, renameReviewedLibrary(native, 11uL, "A", "B"))
        canWrite = true
        assertEquals(LibraryRenameResult.Renamed, renameReviewedLibrary(native, 11uL, "A", "B"))
        assertEquals("B", name)
        assertEquals(listOf(11uL to "B", 11uL to "B", 11uL to "B"), attempts)
        assertEquals(LibraryRenameResult.Unchanged, renameReviewedLibrary(native, 11uL, "B", "B"))
        assertEquals(3, attempts.size)
    }

    @Test
    fun changedLibraryOrNameAndUnchangedDraftCannotWriteAnotherSource() {
        active = 22uL
        canWrite = true
        assertEquals(LibraryRenameResult.Refused, renameReviewedLibrary(native, 11uL, "A", "B"))
        active = 11uL
        name = "External"
        assertEquals(LibraryRenameResult.Refused, renameReviewedLibrary(native, 11uL, "A", "B"))
        assertEquals(LibraryRenameResult.Unchanged, renameReviewedLibrary(native, 11uL, "A", " A "))
        assertTrue(attempts.isEmpty())
        assertEquals("External", name)
    }

    @Test
    fun actualMiniTitleCallbackChecksCapturedDraftAndOnlyRefreshesDurableResult() {
        val base = "src/main/java/hex/vncvltvred/menrva/mini"
        val ui = File("$base/PocketBrushes.kt").readText().substringAfter("private fun LibraryPage(").substringBefore("private class LibraryRenameDraft")
        val vm = File("$base/PocketViewModel.kt").readText().substringAfter("internal fun renameLibrary(").substringBefore("/** The plugins:")
        assertTrue(ui.contains("renaming === draft"))
        assertTrue(ui.contains("vm.renameLibrary(session, draft.id, draft.name, name)"))
        assertFalse(ui.contains("session.renameBrushLibraryById("))
        assertTrue(vm.contains("session !== s"))
        assertTrue(vm.contains("LibraryRenameResult.Refused"))
        assertTrue(vm.contains("tell(tr(\"The library couldn't be renamed.\"))"))
        assertFalse(vm.contains("keepBrushes"))
        assertFalse(vm.contains("libraryChanged()"))
    }
}
