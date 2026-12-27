package hex.vncvltvred.menrva.ui

import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.contract.ActivityResultContract
import androidx.core.app.ActivityOptionsCompat
import androidx.core.content.FileProvider
import androidx.test.core.app.ApplicationProvider
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class CameraCaptureRegistryTest {
    @Test
    fun actualTakePictureRegistryRoutesRecreatedAndDuplicateResultsByExactRequestKey() {
        val cache = Files.createTempDirectory("camera-registry-").toFile()
        val launches = mutableListOf<Pair<Int, Any?>>()
        val registry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
                launches += requestCode to input
            }
        }
        try {
            val coordinator = CameraCaptureCoordinator()
            val session = Any()
            val accepted = mutableListOf<CameraCaptureRequest>()
            fun register(request: CameraCaptureRequest) =
                registerCameraCapture(registry, request, Uri.fromFile(request.temp.file), { coordinator.pending === request }) { taken ->
                    if (coordinator.take(request)) {
                        if (taken) accepted += request else request.temp.release()
                    }
                }

            val first = checkNotNull(coordinator.begin(cache, session, "/art", CameraPurpose.PrivateInsert))
            val old = register(first)
            assertEquals(1, launches.size)
            first.temp.file.writeText("camera wrote A")
            val firstCode = launches.single().first
            old.unregister() // Activity recreation while the camera is away
            registry.dispatchResult(firstCode, Activity.RESULT_OK, Intent())
            assertTrue(accepted.isEmpty())
            val restored = register(first)
            assertEquals(1, launches.size) // an actual pending callback, not another camera launch
            assertEquals(listOf(first), accepted)
            assertNull(coordinator.pending)
            val second = checkNotNull(coordinator.begin(cache, session, "/art", CameraPurpose.Palette))
            val next = register(second)
            assertEquals(2, launches.size)
            assertNotEquals(firstCode, launches.last().first)
            registry.dispatchResult(firstCode, Activity.RESULT_OK, Intent())
            assertTrue(coordinator.pending === second)
            restored.unregister()
            registry.dispatchResult(launches.last().first, Activity.RESULT_CANCELED, Intent())
            assertNull(coordinator.pending)
            assertEquals(listOf(first), accepted)
            assertFalse(second.temp.file.exists())
            assertEquals("camera wrote A", first.temp.file.readText())
            first.temp.release()
            next.unregister()
        } finally {
            cache.deleteRecursively()
        }
    }

    @Test
    fun actualFullAndMiniProvidersExposeDedicatedCapturePathOnlyByItsNewAlias() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val capture = CameraTempCapture.reserve(context.cacheDir)
        try {
            for (suffix in listOf(".files", ".minishare")) {
                val uri = FileProvider.getUriForFile(context, context.packageName + suffix, capture.file)
                assertEquals(context.packageName + suffix, uri.authority)
                assertEquals("camera-captures", uri.pathSegments.first())
                assertEquals("photo.jpg", uri.lastPathSegment)
            }
        } finally {
            capture.release()
        }
    }
}
