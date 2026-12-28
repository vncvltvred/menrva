package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import hex.vncvltvred.menrva.canvas.paletteFromSelectedSource
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * The accepted-operation dispatcher and an actual retained ViewModel across disposal/recreation of the
 * panel. The controlled native-call substitute pauses after mutation but before the visible refresh.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class FullPaletteFileImportOwnerTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    class Model : ViewModel() {
        private val kept = mutableListOf<String>()
        val committed = CompletableDeferred<Unit>()
        val finish = CompletableDeferred<Unit>()
        var visible by mutableStateOf(emptyList<String>())
            private set
        var calls = 0
            private set
        var fallback = 0
            private set

        fun accept(source: String) = viewModelScope.launch {
            paletteFromSelectedSource(
                source,
                swatches = {
                    calls++
                    kept += it
                    committed.complete(Unit)
                    finish.await()
                    visible = kept.toList()
                    true
                },
                picture = { fallback++; true },
            )
        }
    }

    @Test
    fun acceptedSwatchesFinishAndRefreshRecreatedPanelWithoutDuplicate() {
        val owner = ViewModelProvider(compose.activity)[Model::class.java]
        var shown by mutableStateOf(true)
        var disposed = false
        compose.setContent {
            if (shown) {
                DisposableEffect(Unit) { onDispose { disposed = true } }
                Column {
                    Button(onClick = { owner.accept("Studio ink") }) { Text("Import") }
                    Text("Palettes: ${owner.visible.joinToString().ifEmpty { "empty" }}")
                }
            }
        }
        compose.onNodeWithText("Import").performClick()
        compose.waitUntil(5_000) { owner.committed.isCompleted }
        compose.runOnIdle {
            assertEquals(1, owner.calls)
            assertTrue(owner.visible.isEmpty())
            shown = false
        }
        compose.waitForIdle()
        compose.runOnIdle {
            assertTrue(disposed)
            shown = true
        }
        compose.waitForIdle()
        compose.onNodeWithText("Palettes: empty").assertExists()
        owner.finish.complete(Unit)
        compose.waitUntil(5_000) { owner.visible == listOf("Studio ink") }
        compose.onNodeWithText("Palettes: Studio ink").assertExists()
        compose.runOnIdle {
            assertEquals(1, owner.calls)
            assertEquals(0, owner.fallback)
        }
    }

    @Test
    fun eachAcceptedSourceHasOneDecisionAndOnlyRefusalsTryImage() = runBlocking<Unit> {
        val reads = mutableListOf<String>()
        val pictures = mutableListOf<String>()
        for (source in listOf("swatches", "image", "swatches")) {
            paletteFromSelectedSource(
                source,
                swatches = { reads += it; if (it == "swatches") true else null },
                picture = { pictures += it; true },
            )
        }
        assertEquals(listOf("swatches", "image", "swatches"), reads)
        assertEquals(listOf("image"), pictures)
    }

    @Test
    fun realPickerDispatchesDirectlyToTheRetainedModelAndRefreshesTheNativeStore() {
        val root = "src/main/java/hex/vncvltvred/menrva"
        val panel = File("$root/ui/ColorPanel.kt").readText().substringAfter("private fun NewPaletteButton(").substringBefore("private fun SwatchGrid(")
        val model = File("$root/canvas/CanvasViewModel.kt").readText()
        assertTrue(panel.contains("vm.requestPalettePick(PalettePickKind.File)"))
        assertFalse(panel.contains("rememberLauncherForActivityResult"))
        assertFalse(panel.contains("rememberCoroutineScope"))
        val appRoot = File("$root/ui/AppRoot.kt").readText()
        assertTrue(appRoot.contains("PalettePickHost(vm.palettePicks, vm::paletteFromFile, vm::paletteFromImage"))
        assertFalse(panel.contains("importSwatches("))
        val accepted = model.substringAfter("fun paletteFromFile(").substringBefore("private fun fileName(")
        assertTrue(accepted.contains("paletteStore.fullFromFile(uri)"))
        assertFalse(accepted.contains("viewModelScope"))
        assertTrue(model.contains("paletteStore.importStagedSwatches(stage, name, first = false, admit = admission::active).await()"))
        assertTrue(model.contains("val stage = selected.takeStage()"))
        val shared = File("$root/gallery/InstallationPalettes.kt").readText()
        assertTrue(shared.contains("fun fullFromFile(uri: Uri) = publication.scope.launch"))
        assertTrue(shared.contains("readSource(uri, first = false, kind = PaletteSourceKind.FileOrPicture)"))
        assertTrue(shared.contains("paletteFromSelectedSource(source, { swatches(it) }, { picture(it) })"))
        assertTrue(shared.contains("PaletteSource.capture(app.cacheDir, { app.contentResolver.openInputStream(uri) }"))
    }
}
