package hex.vncvltvred.menrva.mini

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Mini and Full must prepare without mutation, then commit the exact token on their shared owner. */
class MiniPalettePreparedOwnerTest {
    @Test
    fun everyNewPaletteRouteUsesTheExactAtomicFrontTransaction() {
        val source = File("src/main/java/hex/vncvltvred/menrva/mini/PocketPalettes.kt").readText()
        val owner = source.substringAfter("class PocketPaletteStore(").substringBefore("const val NEW_PALETTE_PLACE")
        assertTrue(owner.contains("InstallationPalettes.forApp(app)"))
        assertTrue(owner.contains("if (store.addNamedFirst(NEW_PALETTE_NAME)) madeFirst()"))
        assertTrue(owner.contains("store.miniFromFile(uri, addedCallback())"))
        assertTrue(owner.contains("store.miniFromStage(source, name, addedCallback())"))
        assertTrue(owner.contains("store.fromPicture(uri, first = true, added = addedCallback())"))
        assertTrue(owner.contains("store.fromPhoto(bitmap, addedCallback())"))
        assertTrue(source.contains("vm.requestPalettePick(PalettePickKind.CameraPreview)"))
        assertFalse(source.contains("rememberLauncherForActivityResult"))
        val root = File("src/main/java/hex/vncvltvred/menrva/mini/PocketRoot.kt").readText()
        assertTrue(root.contains("PalettePickHost("))
        assertTrue(root.contains("file = { vm.palettes.importFile(it) }"))
        assertTrue(root.contains("preview = { vm.palettes.fromPhoto(it) }"))
        assertFalse(owner.contains("Palettes.open("))
        assertFalse(owner.contains("store.movePalette("))
        assertFalse(owner.contains("store.list().size - 1"))
        val shared = File("../../../android/app/src/main/java/hex/vncvltvred/menrva/gallery/InstallationPalettes.kt").readText()
        val preparing = shared.substringAfter("private suspend fun prepared(").substringBefore("private fun fileName(")
        val prepare = preparing.indexOf("withContext(Dispatchers.IO)")
        val commit = preparing.indexOf("store.commitPreparedFirst(p)")
        val cleanup = preparing.indexOf("draft?.destroy()")
        assertTrue(prepare >= 0 && commit > prepare && cleanup > commit)
        assertTrue(shared.contains("settled(readSource(uri, first = true, kind = PaletteSourceKind.Swatches), PaletteNotice.FileUnread, added)"))
        assertTrue(shared.contains("val read = prepared(first = true) {"))
        assertTrue(shared.contains("store.preparePaletteArgb(paletteArgb(bitmap))"))
        assertTrue(shared.contains("s.swatchesBytes()?.let { bytes -> runCatching { store.preparePaletteFile(bytes, name) }.getOrNull() }"))
        val vm = File("src/main/java/hex/vncvltvred/menrva/mini/PocketViewModel.kt").readText()
        assertTrue(vm.contains("PocketPaletteStore(viewModelScope, app)"))
    }
}
