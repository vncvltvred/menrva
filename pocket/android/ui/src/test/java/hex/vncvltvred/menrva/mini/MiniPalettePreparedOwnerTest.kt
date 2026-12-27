package hex.vncvltvred.menrva.mini

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The Mini host must prepare without mutation, then commit the exact token next to its UI refresh. */
class MiniPalettePreparedOwnerTest {
    @Test
    fun everyNewPaletteRouteUsesTheExactAtomicFrontTransaction() {
        val source = File("src/main/java/hex/vncvltvred/menrva/mini/PocketPalettes.kt").readText()
        val owner = source.substringAfter("class PocketPaletteStore(").substringBefore("const val NEW_PALETTE_PLACE")
        val preparing = owner.substringAfter("private suspend fun addPreparedFirst(").substringBefore("fun importFile(")
        val prepare = preparing.indexOf("withContext(Dispatchers.IO) { draft = runCatching { read() }.getOrNull() }")
        val commit = preparing.indexOf("store.commitPreparedFirst(p)")
        val refresh = preparing.indexOf("madeFirst()")
        val destroy = preparing.indexOf("draft?.destroy()")
        assertTrue(prepare >= 0 && commit > prepare && refresh > commit && destroy > refresh)
        assertTrue(owner.contains("if (store.addNamedFirst(NEW_PALETTE_NAME)) madeFirst()"))
        assertTrue(owner.substringAfter("fun importFile(").substringBefore("fun fromPicture(").contains("store.preparePaletteFile("))
        assertTrue(owner.substringAfter("fun fromPicture(").substringBefore("fun fromPhoto(").contains("store.preparePaletteArgb("))
        assertTrue(owner.substringAfter("fun fromPhoto(").substringBefore("fun share(").contains("store.preparePaletteArgb("))
        assertFalse(owner.contains("store.movePalette("))
        assertFalse(owner.contains("store.list().size - 1"))
        assertFalse(owner.contains("store.importFile("))
        assertFalse(owner.contains("store.addFromArgb("))
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/PocketViewModel.kt").readText()
        assertTrue(vm.contains("PocketPaletteStore(viewModelScope, app)"))
    }
}
