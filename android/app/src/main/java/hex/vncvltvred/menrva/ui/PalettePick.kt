package hex.vncvltvred.menrva.ui

import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import java.util.UUID

/** The selected source becomes a global palette, rather than a layer of the current canvas. */
internal enum class PalettePickKind { File, Photos, CameraPreview }

/** Registry keys carry the request identity even though these platform results do not. */
internal class PalettePickRequest(val kind: PalettePickKind) {
    val key = "menrva-palette-pick-${UUID.randomUUID()}"
    var launched = false
        private set

    fun startOnce(): Boolean {
        if (launched) return false
        launched = true
        return true
    }
}

/** Main-thread pending picker, retained by the interface ViewModel until its exact result. */
internal class PalettePickCoordinator {
    var pending by mutableStateOf<PalettePickRequest?>(null)
        private set

    fun begin(kind: PalettePickKind): PalettePickRequest? {
        if (pending != null) return null
        return PalettePickRequest(kind).also { pending = it }
    }

    /** A canceled platform result also consumes its exact launched request. */
    fun accept(request: PalettePickRequest): Boolean = request.launched && retire(request)

    /** Registration failure may occur before launch. Never retire a different pending picker. */
    fun retire(request: PalettePickRequest): Boolean {
        if (pending !== request) return false
        pending = null
        return true
    }

    /** A permanently finished interface has no outstanding result to adopt. */
    fun abandon() { pending = null }
}

private fun <I, O> registerPaletteResult(
    registry: ActivityResultRegistry,
    picks: PalettePickCoordinator,
    request: PalettePickRequest,
    contract: ActivityResultContract<I, O>,
    input: I,
    completed: (O) -> Unit,
): ActivityResultLauncher<I> {
    val launcher = registry.register(request.key, contract) { result ->
        if (picks.accept(request)) completed(result)
    }
    try {
        // Registration may synchronously deliver the already pending result during recreation.
        if (picks.pending === request && request.startOnce()) launcher.launch(input)
    } catch (e: Exception) {
        launcher.unregister()
        throw e
    }
    return launcher
}

/** Actual platform contracts, one registration keyed to the retained request's kind. */
internal fun registerPalettePick(
    registry: ActivityResultRegistry,
    picks: PalettePickCoordinator,
    request: PalettePickRequest,
    file: (Uri) -> Unit,
    photos: (Uri) -> Unit,
    preview: (Bitmap) -> Unit,
): ActivityResultLauncher<*> = when (request.kind) {
    PalettePickKind.File -> registerPaletteResult(registry, picks, request, ActivityResultContracts.OpenDocument(), arrayOf("*/*")) {
        it?.let(file)
    }
    PalettePickKind.Photos -> registerPaletteResult(
        registry, picks, request, ActivityResultContracts.PickVisualMedia(),
        PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
    ) {
        it?.let(photos)
    }
    PalettePickKind.CameraPreview -> registerPaletteResult(registry, picks, request, ActivityResultContracts.TakePicturePreview(), null) {
        it?.let(preview)
    }
}

/**
 * Keep the registry registration at the interface root even when the palette panel disappears.
 * A recreated Activity registers the same retained key without relaunching; a new process or
 * permanently finished ViewModel has no retained token with which to adopt an old result.
 */
@Composable
internal fun PalettePickHost(
    picks: PalettePickCoordinator,
    file: (Uri) -> Unit,
    photos: (Uri) -> Unit,
    preview: (Bitmap) -> Unit = {},
    failed: (PalettePickKind) -> Unit,
) {
    val request = picks.pending ?: return
    val registry = LocalActivityResultRegistryOwner.current?.activityResultRegistry
    val onFile by rememberUpdatedState(file)
    val onPhoto by rememberUpdatedState(photos)
    val onPreview by rememberUpdatedState(preview)
    val onFailure by rememberUpdatedState(failed)
    DisposableEffect(registry, request) {
        var registration: ActivityResultLauncher<*>? = null
        if (registry == null) {
            if (picks.retire(request)) onFailure(request.kind)
        } else {
            try {
                registration = registerPalettePick(registry, picks, request, { onFile(it) }, { onPhoto(it) }, { onPreview(it) })
            } catch (_: Exception) {
                if (picks.retire(request)) onFailure(request.kind)
            }
        }
        onDispose { registration?.unregister() }
    }
}
