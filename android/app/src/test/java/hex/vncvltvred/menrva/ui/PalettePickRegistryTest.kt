package hex.vncvltvred.menrva.ui

import android.app.Activity
import android.app.Application
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Bundle
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.contract.ActivityResultContract
import androidx.core.app.ActivityOptionsCompat
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Actual AndroidX result contracts and a recreated registry, not a fabricated callback. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PalettePickRegistryTest {
    private class Registry : ActivityResultRegistry() {
        val launches = mutableListOf<Pair<Int, Any?>>()
        var fail = false
        override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
            if (fail) throw IllegalStateException("picker unavailable")
            launches += requestCode to input
        }
    }

    @Test
    fun recreatedRegistryDeliversOriginalFileOnceWithoutRelaunchAndCancellationRetiresPhoto() {
        val picks = PalettePickCoordinator()
        val original = Registry()
        val files = mutableListOf<Uri>()
        val photos = mutableListOf<Uri>()
        val uri = Uri.parse("content://source/first")
        val first = checkNotNull(picks.begin(PalettePickKind.File))
        assertNull(picks.begin(PalettePickKind.Photos))
        val launcher = registerPalettePick(original, picks, first, { files += it }, { photos += it }, {})
        val code = original.launches.single().first
        assertArrayOfOpenDocumentTypes(original.launches.single().second)
        // Configuration recreation: ViewModel/token survives, registry state remaps the same request code.
        val state = Bundle()
        original.onSaveInstanceState(state)
        launcher.unregister()
        val recreated = Registry()
        recreated.onRestoreInstanceState(state)
        assertTrue(recreated.dispatchResult(code, Activity.RESULT_OK, Intent().setData(uri)))
        assertTrue(files.isEmpty())
        val restored = registerPalettePick(recreated, picks, first, { files += it }, { photos += it }, {})
        assertEquals(listOf(uri), files)
        assertTrue(recreated.launches.isEmpty())
        assertNull(picks.pending)
        recreated.dispatchResult(code, Activity.RESULT_OK, Intent().setData(Uri.parse("content://source/duplicate")))
        assertEquals(listOf(uri), files)
        restored.unregister()

        val second = checkNotNull(picks.begin(PalettePickKind.Photos))
        assertNotEquals(first.key, second.key)
        val secondLauncher = registerPalettePick(recreated, picks, second, { files += it }, { photos += it }, {})
        val secondCode = recreated.launches.single().first
        assertNotEquals(code, secondCode)
        recreated.dispatchResult(code, Activity.RESULT_OK, Intent().setData(uri))
        assertSame(second, picks.pending)
        recreated.dispatchResult(secondCode, Activity.RESULT_CANCELED, Intent())
        assertNull(picks.pending)
        assertTrue(photos.isEmpty())
        secondLauncher.unregister()
    }

    @Test
    fun abandonedAndFailedRequestsCannotAdoptOldPayloadOrRetireNewPicker() {
        val picks = PalettePickCoordinator()
        val registry = Registry()
        val files = mutableListOf<Uri>()
        val old = checkNotNull(picks.begin(PalettePickKind.File))
        val oldLauncher = registerPalettePick(registry, picks, old, { files += it }, {}, {})
        val oldCode = registry.launches.single().first
        picks.abandon() // permanent ViewModel teardown, not a configuration change
        val next = checkNotNull(picks.begin(PalettePickKind.File))
        assertFalse(picks.retire(old))
        assertSame(next, picks.pending)
        val nextLauncher = registerPalettePick(registry, picks, next, { files += it }, {}, {})
        registry.dispatchResult(oldCode, Activity.RESULT_OK, Intent().setData(Uri.parse("content://source/abandoned")))
        assertTrue(files.isEmpty())
        assertSame(next, picks.pending)
        val uri = Uri.parse("content://source/new")
        registry.dispatchResult(registry.launches.last().first, Activity.RESULT_OK, Intent().setData(uri))
        assertEquals(listOf(uri), files)
        assertNull(picks.pending)
        nextLauncher.unregister()
        oldLauncher.unregister()

        val failure = checkNotNull(picks.begin(PalettePickKind.Photos))
        registry.fail = true
        assertThrows(IllegalStateException::class.java) { registerPalettePick(registry, picks, failure, {}, {}, {}) }
        assertTrue(picks.retire(failure))
        assertNull(picks.pending)
        assertFalse(picks.retire(failure))
    }

    @Test
    fun restoredRegistryWithoutRetainedViewModelDoesNotAdoptOrphanedResult() {
        val oldOwner = PalettePickCoordinator()
        val oldRegistry = Registry()
        val old = checkNotNull(oldOwner.begin(PalettePickKind.File))
        val oldRegistration = registerPalettePick(oldRegistry, oldOwner, old, {}, {}, {})
        val oldCode = oldRegistry.launches.single().first
        val saved = Bundle()
        oldRegistry.onSaveInstanceState(saved)
        oldRegistration.unregister()
        val newOwner = PalettePickCoordinator()
        val newRegistry = Registry()
        newRegistry.onRestoreInstanceState(saved)
        val accepted = mutableListOf<Uri>()
        assertNull(newOwner.pending)
        // The platform can restore old key/request-code state even though the owner did not survive.
        newRegistry.dispatchResult(oldCode, Activity.RESULT_OK, Intent().setData(Uri.parse("content://source/orphan")))
        val explicitNew = checkNotNull(newOwner.begin(PalettePickKind.File))
        assertNotEquals(old.key, explicitNew.key)
        val registration = registerPalettePick(newRegistry, newOwner, explicitNew, { accepted += it }, {}, {})
        assertTrue(accepted.isEmpty())
        val newUri = Uri.parse("content://source/user-selected-again")
        newRegistry.dispatchResult(newRegistry.launches.single().first, Activity.RESULT_OK, Intent().setData(newUri))
        assertEquals(listOf(newUri), accepted)
        assertNull(newOwner.pending)
        registration.unregister()
    }

    @Test
    fun miniPreviewContractDeliversTheExactAcceptedBitmapOnce() {
        val picks = PalettePickCoordinator()
        val registry = Registry()
        val preview = mutableListOf<Bitmap>()
        val camera = checkNotNull(picks.begin(PalettePickKind.CameraPreview))
        val registration = registerPalettePick(registry, picks, camera, {}, {}, { preview += it })
        val bitmap = Bitmap.createBitmap(3, 2, Bitmap.Config.ARGB_8888)
        try {
            val code = registry.launches.single().first
            assertNull(registry.launches.single().second)
            registry.dispatchResult(code, Activity.RESULT_OK, Intent().putExtra("data", bitmap))
            assertEquals(1, preview.size)
            assertEquals(3, preview.single().width)
            assertEquals(2, preview.single().height)
            assertNull(picks.pending)
            registry.dispatchResult(code, Activity.RESULT_OK, Intent().putExtra("data", bitmap))
            assertEquals(1, preview.size)
            assertFalse(preview.single().isRecycled)
        } finally {
            registration.unregister()
            bitmap.recycle()
        }
    }

    @Test
    fun actualPanelsUseRetainedRootPickersAndPermanentTeardownRetiresTokens() {
        val root = "src/main/java/hex/vncvltvred/menrva"
        val vm = File("$root/canvas/CanvasViewModel.kt").readText()
        val fullRoot = File("$root/ui/AppRoot.kt").readText()
        val panel = File("$root/ui/ColorPanel.kt").readText().substringAfter("private fun NewPaletteButton(").substringBefore("private fun SwatchGrid(")
        val miniRoot = File("../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini/PocketRoot.kt").readText()
        val miniVm = File("../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini/PocketViewModel.kt").readText()
        val miniPanel = File("../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini/PocketPalettes.kt").readText()
        assertTrue(fullRoot.contains("PalettePickHost(vm.palettePicks, vm::paletteFromFile, vm::paletteFromImage"))
        assertTrue(miniRoot.contains("PalettePickHost("))
        assertTrue(miniRoot.contains("preview = { vm.palettes.fromPhoto(it) }"))
        assertTrue(panel.contains("vm.requestPalettePick(PalettePickKind.File)"))
        assertTrue(panel.contains("vm.requestPalettePick(PalettePickKind.Photos)"))
        assertTrue(miniPanel.contains("vm.requestPalettePick(PalettePickKind.CameraPreview)"))
        assertFalse(panel.contains("rememberLauncherForActivityResult"))
        assertFalse(miniPanel.contains("rememberLauncherForActivityResult"))
        for (source in listOf(vm, miniVm)) {
            assertTrue(source.contains("internal val palettePicks = PalettePickCoordinator()"))
            assertTrue(source.substringAfter("override fun onCleared()").contains("palettePicks.abandon()"))
        }
    }

    private fun assertArrayOfOpenDocumentTypes(value: Any?) {
        assertTrue(value is Array<*>)
        assertEquals(listOf("*/*"), (value as Array<*>).toList())
    }
}
