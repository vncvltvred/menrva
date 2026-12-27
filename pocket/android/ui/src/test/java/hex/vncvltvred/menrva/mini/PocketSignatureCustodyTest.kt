package hex.vncvltvred.menrva.mini

import androidx.compose.ui.geometry.Offset
import hex.vncvltvred.menrva.ui.CanvasSignatureDraft
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Exercises the shared draft copied into the independent Mini library's real source set. */
class PocketSignatureCustodyTest {
    @Test
    fun miniLibraryRetainsUntouchedSignatureAndExplicitClearIntent() {
        val draft = CanvasSignatureDraft(emptyList())
        assertNull(draft.edit())
        val held = checkNotNull(draft.begin(draft.receipt, Offset(0.2f, 0.3f)))
        assertEquals(listOf(listOf(0.2f, 0.3f)), draft.edit())
        draft.clear()
        assertFalse(draft.append(held, Offset(0.7f, 0.8f)))
        assertEquals(emptyList<List<Float>>(), draft.edit())

        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/PocketViewModel.kt").readText()
        val keep = vm.substringAfter("internal fun keepCanvasInfo(").substringBefore("\n    /** The cluster")
        assertTrue(keep.contains("if (!ownsCanvasInfo(owner)) return false"))
        assertTrue(keep.contains("signature: List<List<Float>>?"))
        assertTrue(keep.contains("val dir = owner.folder"))
        assertTrue(keep.contains("if (dir != null && (photo != null || signature != null))"))
        assertTrue(keep.contains("writeSignatureEdit(dir, signature)"))
        assertFalse(keep.contains("writeSignature(dir, signature)"))
    }
}
