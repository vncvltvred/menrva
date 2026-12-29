package hex.vncvltvred.menrva.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Color
import android.system.Os
import androidx.activity.ComponentActivity
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import hex.vncvltvred.menrva.HostFileIdentityShadow
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Real Android saved PNG witness, shared cache owner and actual Compose state adapter. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GalleryThumbnailOwnerTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)
    @get:Rule val temporary = TemporaryFolder()

    private fun key(path: String = "/root/stack/art", version: Int = 1) = GalleryThumbnailKey(path, 1000L, version)
    private fun stamp(seed: Long) = GalleryThumbnailStamp(1L to 2L, listOf(3L, 4L), listOf(seed))

    private class Pending(
        val key: GalleryThumbnailKey,
        val captured: (GalleryThumbnailStamp?) -> Unit,
    ) {
        val result = CompletableDeferred<GalleryThumbnailFrame<String>?>()
    }

    private fun owner(scope: CoroutineScope, reads: MutableList<Pending>) = GalleryThumbnailCache<String>(scope) { wanted, captured ->
        val request = Pending(wanted, captured)
        reads += request
        // Deliberately model a native read that may finish after cancellation.
        withContext(NonCancellable) { request.result.await() }
    }

    @Test
    fun sameRevisionKeepsAcceptedPixelsOnlyUntilTheLatestConfirmedReplacementOrFailure() = runBlocking<Unit> {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val reads = mutableListOf<Pending>()
        val cache = owner(scope, reads)
        val a = key()
        val red = GalleryThumbnailFrame(stamp(10L), "red")
        try {
            val front = cache.acquire(a)
            val stackBack = cache.acquire(a)
            assertSame(front, stackBack)
            assertEquals(1, reads.size)
            reads.last().captured(red.stamp)
            reads.last().result.complete(red)
            front.job?.join()
            assertEquals(red, front.frame.value)
            assertEquals("red", cache.cached(a))
            cache.release(front)
            cache.release(stackBack)

            // An exact same-revision request may continue to display its accepted image.
            val retry = cache.acquire(a)
            assertEquals(red, retry.frame.value)
            reads.last().captured(red.stamp)
            assertEquals(red, retry.frame.value)
            // A failed current decode is not another successful old picture.
            reads.last().result.complete(null)
            retry.job?.join()
            assertNull(retry.frame.value)
            assertNull(cache.cached(a))
            cache.release(retry)

            val restored = cache.acquire(a)
            assertNull(restored.frame.value)
            reads.last().captured(red.stamp)
            reads.last().result.complete(red)
            restored.job?.join()
            cache.release(restored)

            // Same listed path and time, but a newly captured actual PNG file identity.
            val changed = cache.acquire(a)
            assertEquals(red, changed.frame.value)
            reads.last().captured(stamp(11L))
            assertNull(changed.frame.value)
            assertNull(cache.cached(a))
            reads.last().result.complete(null)
            changed.job?.join()
            assertNull(changed.frame.value)
            cache.release(changed)
        } finally {
            reads.forEach { it.result.complete(null) }
            scope.cancel()
        }
    }

    @Test
    fun lateAbandonedReadCannotOverwriteCurrentSlotOrAnotherGallerySession() = runBlocking<Unit> {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val reads = mutableListOf<Pending>()
        val cache = owner(scope, reads)
        val a = key()
        val other = key("/other/stack/art")
        val replacement = key(version = 2)
        try {
            val abandoned = cache.acquire(a)
            val old = reads.single()
            old.captured(stamp(10L))
            cache.release(abandoned)
            val b = cache.acquire(other)
            val returned = cache.acquire(a)
            assertNotSame(abandoned, returned)
            val newest = reads.last()
            newest.captured(stamp(11L))
            newest.result.complete(GalleryThumbnailFrame(stamp(11L), "blue"))
            returned.job?.join()
            old.captured(stamp(10L))
            old.result.complete(GalleryThumbnailFrame(stamp(10L), "old red"))
            abandoned.job?.join()
            assertEquals("blue", cache.cached(a))
            assertEquals("blue", returned.frame.value?.picture)
            assertNull(b.frame.value)

            val nextVersion = cache.acquire(replacement)
            assertNull(nextVersion.frame.value)
            reads.last().captured(null)
            reads.last().result.complete(null)
            nextVersion.job?.join()
            assertNull(nextVersion.frame.value)
            assertNull(cache.cached(replacement))
            val separate = owner(scope, reads)
            assertNull(separate.cached(a)) // the new ViewModel does not inherit the old session.
            cache.release(nextVersion)
            cache.release(returned)
            cache.release(b)
        } finally {
            reads.forEach { it.result.complete(null) }
            scope.cancel()
        }
    }

    @Test
    fun actualComposeReplacementStartsBlankAndFailedSavedReadNeverReturnsPriorCard() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        val reads = mutableListOf<Pending>()
        val cache = owner(scope, reads)
        val a = key()
        val wanted = mutableStateOf(a)
        try {
            compose.setContent {
                Text(rememberGalleryThumbnail(cache, wanted.value) ?: "empty")
            }
            compose.runOnIdle {
                val first = reads.single()
                first.captured(stamp(10L))
                first.result.complete(GalleryThumbnailFrame(stamp(10L), "red"))
            }
            compose.onNodeWithText("red").assertIsDisplayed()
            compose.runOnIdle { wanted.value = key(version = 2) }
            compose.onNodeWithText("empty").assertIsDisplayed()
            compose.runOnIdle {
                val latest = reads.last()
                assertEquals(wanted.value, latest.key)
                latest.captured(stamp(11L))
                latest.result.complete(null)
            }
            compose.onNodeWithText("empty").assertIsDisplayed()
            compose.onNodeWithText("red").assertDoesNotExist()
        } finally {
            compose.runOnIdle {
                reads.forEach { it.result.complete(null) }
                scope.cancel()
            }
        }
    }

    private fun png(path: File, color: Int) {
        val bitmap = Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888)
        try {
            bitmap.eraseColor(color)
            path.outputStream().use { assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
        } finally {
            bitmap.recycle()
        }
    }

    @Test
    @Config(shadows = [HostFileIdentityShadow::class])
    fun actualOpenedPngRejectsEqualMtimeReplacementAndMalformedLatestSource() = runBlocking<Unit> {
        val dir = temporary.newFolder("artwork")
        val marker = File(dir, "artwork.json").apply { writeText("""{"document":{"width":2,"height":2}}""") }
        val thumb = File(dir, "thumbnail.png")
        png(thumb, Color.RED)
        val k = GalleryThumbnailKey(dir.absolutePath, marker.lastModified(), 1)
        val actualDirectory = Os.lstat(dir.path)
        val actualPng = Os.lstat(thumb.path)
        assertTrue(actualDirectory.st_ino != 0L && actualPng.st_ino != 0L)
        val first = checkNotNull(GalleryThumbnailSource.capture(k))
        assertEquals(actualDirectory.st_dev to actualDirectory.st_ino, first.stamp.directory)
        assertEquals(actualPng.st_dev to actualPng.st_ino, first.stamp.png[0] to first.stamp.png[1])
        assertEquals(Color.RED, checkNotNull(first.decode()).picture.asAndroidBitmap().getPixel(0, 0))

        val next = File(dir, "replacement.png")
        png(next, Color.BLUE)
        assertTrue(next.setLastModified(thumb.lastModified()))
        Files.move(next.toPath(), thumb.toPath(), StandardCopyOption.REPLACE_EXISTING)
        val replacement = checkNotNull(GalleryThumbnailSource.capture(k))
        assertNotEquals(first.stamp, replacement.stamp)
        assertNotEquals(first.stamp.png[0] to first.stamp.png[1], replacement.stamp.png[0] to replacement.stamp.png[1])
        assertNull(first.decode()) // never open a new file under the retired old receipt.
        var seen: GalleryThumbnailStamp? = null
        val real = readGalleryThumbnail(k) { seen = it }
        assertEquals(replacement.stamp, seen)
        assertEquals(Color.BLUE, checkNotNull(real).picture.asAndroidBitmap().getPixel(0, 0))

        thumb.writeBytes(byteArrayOf(0, 1, 2))
        assertNull(readGalleryThumbnail(k) { seen = it })
        assertNotEquals(replacement.stamp, seen)
        assertTrue(marker.setLastModified(k.modifiedMs + 2000))
        assertNull(GalleryThumbnailSource.capture(k))
    }

    @Test
    fun actualGalleryCardsAndSavedSessionUseTheSameRevisionOwner() {
        val gallery = File("src/main/java/hex/vncvltvred/menrva/ui/GalleryScreen.kt").readText()
        val vm = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        assertTrue(gallery.contains("LocalGalleryThumbnails provides vm.galleryThumbnails"))
        assertTrue(gallery.contains("GalleryThumbnailKey(a.dir.absolutePath, a.modified, version)"))
        assertEquals(3, Regex("val image = galleryThumbnail\\(a, version\\)").findAll(gallery).count())
        assertTrue(gallery.contains("val image = galleryThumbnail(o.artwork, version)"))
        assertTrue(!gallery.contains("ThumbnailsShown"))
        assertTrue(!vm.contains("showThumbnailMeanwhile("))
        assertTrue(vm.contains("galleryThumbnails = GalleryThumbnailCache(viewModelScope, ::readGalleryThumbnail)"))
        val leaving = vm.substringAfter("private fun leave(s: CanvasSession, dir: File?").substringBefore("/** Artworks left")
        assertTrue(leaving.indexOf("if (saved) galleryVersion++") in 0 until leaving.indexOf("screen = Screen.GALLERY"))
        assertTrue(leaving.contains("galleryZoom = cell?.let"))
    }
}
