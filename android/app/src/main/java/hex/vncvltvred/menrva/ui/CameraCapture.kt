package hex.vncvltvred.menrva.ui

import android.net.Uri
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.attribute.BasicFileAttributes
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean

/** The camera can only write to an exclusively reserved leaf, never an ordinary Share export. */
internal class CameraTempCapture private constructor(
    private val directory: File,
    private val key: Any?,
    val file: File,
) {
    private val released = AtomicBoolean(false)

    private fun ownedDirectory(): Boolean {
        val attrs = runCatching {
            Files.readAttributes(directory.toPath(), BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
        }.getOrNull() ?: return false
        return attrs.isDirectory && !attrs.isSymbolicLink && (key == null || key == attrs.fileKey())
    }

    fun hasPicture(): Boolean {
        if (released.get() || !ownedDirectory()) return false
        val attrs = runCatching {
            Files.readAttributes(file.toPath(), BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
        }.getOrNull() ?: return false
        return attrs.isRegularFile && !attrs.isSymbolicLink && attrs.size() > 0L
    }

    /** The camera may still be reading/writing until its result, and the decoder until its job ends.
     * Never sweep a cache folder or recursively delete another file. */
    fun release() {
        if (!released.compareAndSet(false, true) || !ownedDirectory()) return
        runCatching { Files.deleteIfExists(file.toPath()) }
        runCatching { Files.deleteIfExists(directory.toPath()) } // only if empty
    }

    companion object {
        fun reserve(cache: File): CameraTempCapture {
            val root = Files.createDirectories(File(cache, "camera-captures").toPath())
            val rootInfo = Files.readAttributes(root, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            check(rootInfo.isDirectory && !rootInfo.isSymbolicLink) { "not the camera capture folder" } // i18n: literal — internal filesystem assertion
            val directory = Files.createTempDirectory(root, "capture-")
            val info = try {
                Files.readAttributes(directory, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            } catch (e: Exception) {
                runCatching { Files.deleteIfExists(directory) }
                throw e
            }
            check(info.isDirectory && !info.isSymbolicLink) { "not the reserved capture directory" } // i18n: literal — internal filesystem assertion
            val capture = CameraTempCapture(directory.toFile(), info.fileKey(), directory.resolve("photo.jpg").toFile())
            try {
                Files.createFile(capture.file.toPath())
            } catch (e: Exception) {
                // The leaf was not exclusively created by us; never remove a competing file.
                if (capture.ownedDirectory()) runCatching { Files.deleteIfExists(directory) }
                throw e
            }
            return capture
        }
    }
}

internal enum class CameraPurpose { Insert, PrivateInsert, Palette }

/** One exact result key, origin and destination, captured before any external Activity launch. */
internal class CameraCaptureRequest(
    val origin: Any,
    val folder: String?,
    val purpose: CameraPurpose,
    val temp: CameraTempCapture,
) {
    val key = "menrva-camera-${UUID.randomUUID()}"
    var launched = false
        private set

    fun startOnce(): Boolean {
        if (launched) return false
        launched = true
        return true
    }

    fun matches(session: Any?, currentFolder: String?, open: Boolean): Boolean =
        open && origin === session && folder == currentFolder
}

/** Main-thread single flight. Only a matching pending result may hand the capture to a decoder. */
internal class CameraCaptureCoordinator {
    var pending by mutableStateOf<CameraCaptureRequest?>(null)
        private set

    fun begin(cache: File, origin: Any, folder: String?, purpose: CameraPurpose): CameraCaptureRequest? {
        if (pending != null) return null
        val temp = try {
            CameraTempCapture.reserve(cache)
        } catch (_: Exception) {
            return null
        }
        return CameraCaptureRequest(origin, folder, purpose, temp).also { pending = it }
    }

    fun take(request: CameraCaptureRequest): Boolean {
        if (pending !== request) return false
        pending = null
        return true
    }

    fun abandon() {
        val current = pending ?: return
        pending = null
        // If the external camera has the URI, it may still have the file open. A retired
        // process's cache may be evicted, but must not be reused for another capture.
        if (!current.launched) current.temp.release()
    }
}

/** TakePicture returns only a Boolean. The unique registry key supplies its missing identity;
 * re-registration after configuration change receives the pending result without another launch. */
internal fun registerCameraCapture(
    registry: ActivityResultRegistry,
    request: CameraCaptureRequest,
    uri: Uri,
    current: () -> Boolean,
    complete: (Boolean) -> Unit,
): ActivityResultLauncher<Uri> {
    val launcher = registry.register(request.key, ActivityResultContracts.TakePicture()) { taken -> complete(taken) }
    try {
        if (current() && request.startOnce()) launcher.launch(uri)
    } catch (e: Exception) {
        launcher.unregister()
        throw e
    }
    return launcher
}

/** Keep registration at the interface root, not in an Actions or Colours panel that can disappear
 * while the camera is open. A new process with no retained request never adopts an old result. */
@Composable
internal fun CameraCaptureHost(
    captures: CameraCaptureCoordinator,
    authoritySuffix: String,
    completed: (CameraCaptureRequest, Uri, Boolean) -> Unit,
    failed: (CameraCaptureRequest) -> Unit,
) {
    val request = captures.pending ?: return
    val context = LocalContext.current
    val registry = LocalActivityResultRegistryOwner.current?.activityResultRegistry
    val result by rememberUpdatedState(completed)
    val failure by rememberUpdatedState(failed)
    DisposableEffect(registry, request) {
        var registered: ActivityResultLauncher<Uri>? = null
        if (registry == null) {
            failure(request)
        } else {
            try {
                val uri = FileProvider.getUriForFile(context, context.packageName + authoritySuffix, request.temp.file)
                registered = registerCameraCapture(registry, request, uri, { captures.pending === request }) { taken ->
                    result(request, uri, taken)
                }
            } catch (_: Exception) {
                failure(request)
            }
        }
        onDispose { registered?.unregister() }
    }
}
