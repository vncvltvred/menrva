package hex.vncvltvred.menrva.gallery

import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The actual shared publication, with a controlled native backend and no JNI/device dependency. */
class InstallationPaletteOwnerTest {
    private fun palette(name: String) = Palette(name, List(PALETTE_SLOTS) { null })

    @Test
    fun acceptedOperationSurvivesOriginCancellationAndPublishesCoherentDestination() = runBlocking<Unit> {
        val process = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val origin = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val registry = PaletteInstallations<PalettePublication>()
            val kept = mutableListOf(palette("Existing"))
            var active = 0
            var opens = 0
            fun open() = PalettePublication(process, {
                opens++
                PaletteSnapshot(kept.map { it.copy() }, active)
            }, { false })
            val full = registry.forFile("/installed/files/palettes.json", ::open)
            val gate = CompletableDeferred<Unit>()
            val accepted = full.scope.async {
                gate.await()
                full.change(PaletteInsertion.Front) {
                    kept.add(0, palette("Imported"))
                    active = 0
                }
            }
            val waiting = origin.launch { accepted.await() }
            origin.cancel()
            waiting.join()
            val mini = registry.forFile("/installed/files/palettes.json") { error("reopened shared file") }
            assertSame(full, mini)
            assertEquals(listOf("Existing"), mini.snapshot.rows.map { it.name })
            val old = mini.snapshot.rows[0]
            gate.complete(Unit)
            accepted.await()
            assertEquals(listOf("Imported", "Existing"), mini.snapshot.rows.map { it.name })
            assertEquals(0, mini.snapshot.active)
            assertSame(old, mini.snapshot.rows[1])
            assertEquals(1, publishedPaletteIndex(mini.snapshot.rows, 0, old))
            assertEquals(2, opens)
            val separate = registry.forFile("/another-install/files/palettes.json") {
                PalettePublication(process, { PaletteSnapshot(listOf(palette("Separate")), 0) }, { false })
            }
            assertNotSame(full, separate)
            assertEquals(listOf("Separate"), separate.snapshot.rows.map { it.name })
        } finally {
            origin.cancel()
            process.cancel()
        }
    }

    @Test
    fun pendingWarningReachesNextPresenterAndDeliberateDuplicatesStayDistinct() = runBlocking<Unit> {
        val kept = mutableListOf(palette("Same"))
        var fail = false
        val owner = PalettePublication(this, { PaletteSnapshot(kept.map { it.copy() }, 0) }, {
            val had = fail
            fail = false
            had
        })
        val firstWindow = Any()
        val secondWindow = Any()
        val seen = mutableListOf<PaletteNotice>()
        owner.present(firstWindow) { error("origin dismissed") }
        owner.dismiss(firstWindow)
        val old = owner.snapshot.rows.single()
        owner.change(PaletteInsertion.Front) {
            kept.add(0, palette("Same"))
            fail = true
        }
        assertEquals(owner.snapshot.rows[0], owner.snapshot.rows[1])
        assertNotSame(owner.snapshot.rows[0], owner.snapshot.rows[1])
        assertSame(old, owner.snapshot.rows[1])
        assertEquals(1, publishedPaletteIndex(owner.snapshot.rows, 0, old))
        assertNull(publishedPaletteIndex(owner.snapshot.rows, 0, palette("Same")))
        owner.present(secondWindow) { seen += it }
        assertEquals(listOf(PaletteNotice.NotKept), seen)
        owner.dismiss(firstWindow) // a late old stop cannot remove the new interface
        owner.change(PaletteInsertion.Append) { kept.add(palette("Same")) }
        assertSame(old, owner.snapshot.rows[1])
        owner.report(PaletteNotice.FileUnread)
        assertEquals(listOf(PaletteNotice.NotKept, PaletteNotice.FileUnread), seen)
        owner.dismiss(secondWindow)
    }

    @Test
    fun actualFullMiniAndModuleUseOneProcessOwnerWithNoWorkerMutation() {
        val root = "src/main/java/hex/vncvltvred/menrva"
        val shared = File("$root/gallery/InstallationPalettes.kt").readText()
        val full = File("$root/canvas/CanvasViewModel.kt").readText()
        val mini = File("../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini/PocketPalettes.kt").readText()
        val gradle = File("../../pocket/android/ui/build.gradle.kts").readText()
        assertTrue(full.contains("InstallationPalettes.forApp(app)"))
        assertTrue(mini.contains("InstallationPalettes.forApp(app)"))
        assertTrue(!full.contains("Palettes.open(") && !mini.contains("Palettes.open("))
        assertTrue(shared.contains("CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)"))
        assertTrue(shared.contains("preparing.withLock"))
        assertTrue(shared.contains("if (first) store.commitPreparedFirst(p) else store.commitPreparedAppend(p)"))
        assertTrue(shared.contains("fun importStagedSwatches("))
        assertTrue(shared.contains("prepared(first, admit)"))
        assertTrue(shared.contains("job.invokeOnCompletion { source.close() }"))
        assertTrue(shared.contains("fun miniFromFile(uri: Uri, added: () -> Unit) = publication.scope.launch"))
        assertEquals(1, Regex("openInputStream\\(uri\\)").findAll(shared).count())
        assertTrue(shared.contains("paletteFromSelectedSource(source, { swatches(it) }, { picture(it) })"))
        assertTrue(gradle.contains("hex/vncvltvred/menrva/gallery/InstallationPalettes.kt"))
        assertTrue(gradle.contains("hex/vncvltvred/menrva/gallery/PaletteSource.kt"))
        assertTrue(gradle.contains("hex/vncvltvred/menrva/gallery/GalleryPaletteInput.kt"))
        assertTrue(gradle.contains("hex/vncvltvred/menrva/canvas/PaletteFileImport.kt"))
        assertTrue(full.contains("val palettes: List<Palette> get() = paletteSnapshot.rows"))
        assertTrue(mini.contains("val palettes: List<Palette> get() = snapshot.rows"))
    }
}
