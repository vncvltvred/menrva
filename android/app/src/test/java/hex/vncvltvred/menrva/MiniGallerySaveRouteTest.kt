package hex.vncvltvred.menrva

import android.app.Application
import android.content.ClipData
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.LabeledIntent
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File
import java.util.UUID
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class MiniGallerySaveRouteTest {
    /** Both actual Mini export surfaces use this provider and the same chooser. A real
     * app-owned private save Activity is offered, and its ordinary media URI fallback
     * remains valid when an OEM chooser drops the explicit extras.
     */
    @Test
    fun realHostChoiceAndOwnMiniUrisSurviveDroppedChooserExtras() {
        val app = RuntimeEnvironment.getApplication()
        val shared = File(app.cacheDir, "shared")
        val folder = File(shared, "gallery-route-test-${UUID.randomUUID()}").also { assertTrue(it.mkdirs()) }
        try {
            val files = listOf("art 1.png", "art 2.png").map { File(folder, it).also { f -> f.writeBytes(byteArrayOf(-119, 80, 78, 71)) } }
            // Actual installed manifest provider + root mapping, not an invented file URI.
            val uris = ArrayList(files.map { FileProvider.getUriForFile(app, app.packageName + ".minishare", it) })
            val send = Intent(Intent.ACTION_SEND_MULTIPLE).setType("image/png")
                .putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            send.clipData = ClipData.newRawUri("art", uris[0]).apply { addItem(ClipData.Item(uris[1])) }
            val choice = checkNotNull(GallerySaveContract.miniChoice(app, send, files, "image/png"))
            assertTrue(choice is LabeledIntent)
            assertEquals(app.packageName, choice.component?.packageName)
            assertEquals(GallerySaveContract.ACTIVITY, choice.component?.className)
            assertEquals("image/png", choice.getStringExtra(GallerySaveContract.MIME))
            assertArrayEquals(files.map { it.canonicalPath }.toTypedArray(), askedPaths(app, choice, GallerySaveContract.PATHS))
            assertTrue(choice.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)
            // Some OEM choosers return only original SEND_MULTIPLE + its clip, no app extra paths.
            assertArrayEquals(files.map { it.canonicalPath }.toTypedArray(), askedPaths(app, send, GallerySaveContract.PATHS))
            assertArrayEquals(files.map { it.canonicalPath }.toTypedArray(), askedPaths(app, Intent(send).putExtra(GallerySaveContract.PATHS, emptyArray<String>()), GallerySaveContract.PATHS))
            val wrong = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(
                Intent.EXTRA_STREAM, Uri.parse("content://outside.authority/shared/${folder.name}/art%201.png"),
            )
            assertTrue(askedPaths(app, wrong, GallerySaveContract.PATHS).isEmpty())
            val escape = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(
                Intent.EXTRA_STREAM, Uri.parse("content://${app.packageName}.minishare/shared/../exports/foreign.png"),
            )
            assertTrue(askedPaths(app, escape, GallerySaveContract.PATHS).isEmpty())
            val wrongRoot = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(
                Intent.EXTRA_STREAM, Uri.parse("content://${app.packageName}.minishare/exports/foreign.png"),
            )
            assertTrue(askedPaths(app, wrongRoot, GallerySaveContract.PATHS).isEmpty())
            assertNull(GallerySaveContract.miniChoice(app, send, files, "application/pdf"))
            assertNull(GallerySaveContract.miniChoice(app, send, files, "*/*"))
            val external = File(app.cacheDir, "outside-${UUID.randomUUID()}.png").also { it.writeText("unrelated") }
            try {
                assertNull(GallerySaveContract.miniChoice(app, send, listOf(external), "image/png"))
            } finally { external.delete() }
            val otherHost = object : ContextWrapper(app) {
                override fun getPackageName(): String = "no.such.mini.host"
            }
            assertNull(GallerySaveContract.miniChoice(otherHost, send, files, "image/png"))
        } finally { folder.deleteRecursively() }
    }

    @Test
    fun existingFullAndMiniDestinationMimePoliciesAreIdentical() {
        for (type in listOf("image/png", "image/jpeg", "image/gif", "image/webp", "video/mp4", "image/tiff", "application/pdf", "image/svg+xml", "*/*")) {
            assertEquals(type, savesToGallery(type), GallerySaveContract.supports(type))
        }
        assertTrue(GallerySaveContract.supports("image/png"))
        assertTrue(GallerySaveContract.supports("video/mp4"))
        assertFalse(GallerySaveContract.supports("image/tiff"))
    }

    @Test
    fun bothMiniGalleryAndEditorShareThroughTheSameChooserOwner() {
        val root = File("../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini")
        assertTrue(File(root, "PocketViewModel.kt").readText().contains("shareFiles(context, files)"))
        assertTrue(File(root, "PocketExport.kt").readText().contains("shareFiles(app, files, mime)"))
        assertTrue(File(root, "PocketShare.kt").readText().contains("GallerySaveContract.miniChoice(context, send, files, type)"))
    }
}
