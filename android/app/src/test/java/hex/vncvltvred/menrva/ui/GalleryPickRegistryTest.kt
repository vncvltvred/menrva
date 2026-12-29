package hex.vncvltvred.menrva.ui

import android.app.Activity
import android.app.Application
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.contract.ActivityResultContract
import androidx.core.app.ActivityOptionsCompat
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class GalleryPickRegistryTest {
    private class Destination {
        var releases = 0
    }

    private class Registry : ActivityResultRegistry() {
        val launches = mutableListOf<Int>()
        var fail = false

        override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
            if (fail) throw IllegalStateException("picker unavailable")
            launches += requestCode
        }
    }

    @Test
    fun threeFilesAfterGalleryNavigationAndRegistryRecreationKeepTheLaunchDestination() {
        val a = Destination()
        val b = Destination()
        var current = a
        val picks = GalleryPickCoordinator<Destination> { it.releases++ }
        val first = checkNotNull(picks.begin(GalleryPickKind.Files) { current })
        val registry = Registry()
        val accepted = mutableListOf<Pair<Destination?, Uri>>()
        fun completed(request: GalleryPickRequest<Destination>, uris: List<Uri>) {
            val selection = checkNotNull(request.takeDestination())
            val receipt = selection.take()
            selection.close()
            // A retained close continuation transfers the same ownership.
            val carry = GalleryPickDestination(receipt) { it.releases++ }
            try {
                uris.forEach { accepted += carry.current() to it }
            } finally {
                carry.close()
            }
        }
        val launcher = registerGalleryPick(registry, picks, first, ::completed)
        val code = registry.launches.single()
        current = b
        val state = Bundle()
        registry.onSaveInstanceState(state)
        launcher.unregister()
        val recreated = Registry()
        recreated.onRestoreInstanceState(state)
        val uris = (1..3).map { Uri.parse("content://provider/item-$it") }
        val data = ClipData.newRawUri("files", uris.first()).also { clip ->
            uris.drop(1).forEach { clip.addItem(ClipData.Item(it)) }
        }
        assertTrue(recreated.dispatchResult(code, Activity.RESULT_OK, Intent().apply { clipData = data }))
        assertTrue(accepted.isEmpty())
        val restored = registerGalleryPick(recreated, picks, first, ::completed)
        assertEquals(uris.map { a to it }, accepted)
        assertTrue(recreated.launches.isEmpty())
        assertEquals(1, a.releases)
        assertEquals(0, b.releases)
        assertNull(picks.pending)
        recreated.dispatchResult(code, Activity.RESULT_OK, Intent().setData(uris.first()))
        assertEquals(3, accepted.size)
        restored.unregister()
    }

    @Test
    fun cancelFailureAndRetiredResultReleaseOnlyTheirOwnDestination() {
        val a = Destination()
        val b = Destination()
        val picks = GalleryPickCoordinator<Destination> { it.releases++ }
        val registry = Registry()
        val first = checkNotNull(picks.begin(GalleryPickKind.Photo) { a })
        val old = registerGalleryPick(registry, picks, first) { _, _ -> error("retired picker delivered") }
        val oldCode = registry.launches.single()
        picks.abandon()
        assertEquals(1, a.releases)

        val next = checkNotNull(picks.begin(GalleryPickKind.Photo) { b })
        val registration = registerGalleryPick(registry, picks, next) { _, _ -> error("canceled picker delivered") }
        assertFalse(picks.retire(first))
        registry.dispatchResult(oldCode, Activity.RESULT_OK, Intent().setData(Uri.parse("content://provider/old")))
        assertSame(next, picks.pending)
        assertEquals(0, b.releases)
        registry.dispatchResult(registry.launches.last(), Activity.RESULT_CANCELED, Intent())
        assertNull(picks.pending)
        assertEquals(1, b.releases)
        registration.unregister()
        old.unregister()

        val c = Destination()
        val failure = checkNotNull(picks.begin(GalleryPickKind.Files) { c })
        registry.fail = true
        assertThrows(IllegalStateException::class.java) { registerGalleryPick(registry, picks, failure) { _, _ -> } }
        assertTrue(picks.retire(failure))
        assertFalse(picks.retire(failure))
        assertEquals(1, c.releases)
    }

    @Test
    fun missingOriginalContainerDoesNotBecomeCurrentDestinationAndNonArtworkResultCanStillArrive() {
        val picks = GalleryPickCoordinator<Destination> { it.releases++ }
        val missing = checkNotNull(picks.begin(GalleryPickKind.Files) { null })
        val registry = Registry()
        var delivered = false
        val registration = registerGalleryPick(registry, picks, missing) { request, uris ->
            val selection = checkNotNull(request.takeDestination())
            assertNull(selection.take())
            assertEquals(1, uris.size)
            selection.close()
            delivered = true
        }
        registry.dispatchResult(registry.launches.single(), Activity.RESULT_OK, Intent().setData(Uri.parse("content://provider/palette")))
        assertTrue(delivered)
        assertNull(picks.pending)
        registration.unregister()
    }

    @Test
    fun actualGalleryControlsUseRetainedLaunchDestinationAndFullCloseCarriesItWithoutRecapture() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val mini = "../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini"
        val fullRoot = File("$base/ui/AppRoot.kt").readText()
        val miniRoot = File("$mini/PocketRoot.kt").readText()
        val fullUi = File("$base/ui/GalleryScreen.kt").readText()
        val miniUi = File("$mini/PocketGalleryScreen.kt").readText()
        val fullVm = File("$base/canvas/CanvasViewModel.kt").readText()
        val miniVm = File("$mini/PocketViewModel.kt").readText()
        for (source in listOf(fullRoot, miniRoot)) {
            assertTrue(source.contains("GalleryPickHost(vm.galleryPicks, vm::galleryPicked, vm::galleryPickFailed)"))
        }
        for (source in listOf(fullUi, miniUi)) {
            assertTrue(source.contains("vm.requestGalleryPick(GalleryPickKind.Files)"))
            assertTrue(source.contains("vm.requestGalleryPick(GalleryPickKind.Photo)"))
            assertFalse(source.contains("rememberLauncherForActivityResult"))
        }
        val fullRequest = fullVm.substringAfter("internal fun requestGalleryPick(").substringBefore("internal fun galleryPicked(")
        assertTrue(fullRequest.contains("galleryPicks.begin(kind) { runCatching { store.captureImportDestination(galleryDir) }"))
        val miniRequest = miniVm.substringAfter("internal fun requestGalleryPick(").substringBefore("internal fun galleryPicked(")
        assertTrue(miniRequest.contains("galleryPicks.begin(kind) { runCatching { creationDestination() }"))
        val handoff = fullVm.substringAfter("fun afterClose(remaining:").substringBefore("if (session != null)")
        assertTrue(handoff.contains("GalleryPickDestination(operation.destination)"))
        assertTrue(handoff.contains("operation.destination = null"))
        assertTrue(handoff.contains("importFilesAt(remaining, carry)"))
        assertTrue(handoff.contains("continuingImport === carry"))
        assertFalse(handoff.contains("importFiles(remaining)"))
        assertTrue(fullVm.substringAfter("fun stayUnsaved()").substringBefore("fun leaveWithoutSaving()").contains("retireContinuingImport()"))
        for (source in listOf(fullVm, miniVm)) {
            assertTrue(source.substringAfter("override fun onCleared()").contains("galleryPicks.abandon()"))
        }
    }
}
