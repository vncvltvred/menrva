package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.ui.CanvasInfoTextDraft
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.File

class PocketCanvasInfoTextDraftTest {
    @Test
    fun miniUsesIndependentTextEditsAndRetainsUnchangedImportedAuthor() {
        val legacy = "🦉".repeat(300) + "  "
        val author = CanvasInfoTextDraft(legacy)
        val title = CanvasInfoTextDraft("old")
        val edit = "x".repeat(253) + "👩\u200D🔬z"
        title.change(edit)
        assertEquals(edit, title.edit())
        assertNull(author.edit())
        author.change("")
        assertEquals("", author.edit())

        val page = File("src/main/java/hex/vncvltvred/menrva/mini/PocketCanvasInfo.kt").readText()
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/PocketViewModel.kt").readText()
        val done = vm.substringAfter("internal fun keepCanvasInfo(").substringBefore("\n    /** The cluster")
        org.junit.Assert.assertTrue(page.contains("vm.keepCanvasInfo(owner, name.edit(), author.edit(),"))
        org.junit.Assert.assertTrue(done.contains("if (!ownsCanvasInfo(owner)) return false"))
        org.junit.Assert.assertTrue(done.contains("s.setCanvasInfoTextEdits(name, author)"))
        org.junit.Assert.assertFalse(done.contains("s.setAuthor(author)"))
    }
}
