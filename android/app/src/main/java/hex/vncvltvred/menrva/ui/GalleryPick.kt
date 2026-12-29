package hex.vncvltvred.menrva.ui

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

internal enum class GalleryPickKind { Files, Photo }

/** A captured but unreadable destination is still a captured choice, never the current folder. */
internal class GalleryPickDestination<D : Any>(private var value: D?, private val release: (D) -> Unit) : AutoCloseable {
    fun take(): D? = value.also { value = null }
    fun current(): D? = value
    override fun close() { take()?.let(release) }
}

/** The unique registry key and exact opened Gallery destination travel together. */
internal class GalleryPickRequest<D : Any>(val kind: GalleryPickKind, private var destination: GalleryPickDestination<D>?) : AutoCloseable {
    val key = "menrva-gallery-pick-${UUID.randomUUID()}"
    var launched = false
        private set

    fun startOnce(): Boolean {
        if (launched) return false
        launched = true
        return true
    }

    fun takeDestination(): GalleryPickDestination<D>? = destination.also { destination = null }

    override fun close() {
        takeDestination()?.close()
    }
}

/** Main-thread owner survives Activity recreation, not permanent ViewModel teardown. */
internal class GalleryPickCoordinator<D : Any>(private val release: (D) -> Unit) {
    var pending by mutableStateOf<GalleryPickRequest<D>?>(null)
        private set

    fun begin(kind: GalleryPickKind, capture: () -> D?): GalleryPickRequest<D>? {
        if (pending != null) return null
        return GalleryPickRequest(kind, GalleryPickDestination(capture(), release)).also { pending = it }
    }

    fun accept(request: GalleryPickRequest<D>): Boolean {
        if (pending !== request || !request.launched) return false
        pending = null
        return true
    }

    fun retire(request: GalleryPickRequest<D>): Boolean {
        if (pending !== request) return false
        pending = null
        request.close()
        return true
    }

    fun abandon() { pending?.let(::retire) }
}

private fun <D : Any, I, O> registerGalleryResult(
    registry: ActivityResultRegistry,
    picks: GalleryPickCoordinator<D>,
    request: GalleryPickRequest<D>,
    contract: ActivityResultContract<I, O>,
    input: I,
    completed: (O) -> Unit,
): ActivityResultLauncher<I> {
    val launcher = registry.register(request.key, contract) { result ->
        if (picks.accept(request)) {
            try {
                completed(result)
            } finally {
                request.close()
            }
        }
    }
    try {
        // Registration can synchronously deliver a result restored by the Activity.
        if (picks.pending === request && request.startOnce()) launcher.launch(input)
    } catch (e: Exception) {
        launcher.unregister()
        throw e
    }
    return launcher
}

internal fun <D : Any> registerGalleryPick(
    registry: ActivityResultRegistry,
    picks: GalleryPickCoordinator<D>,
    request: GalleryPickRequest<D>,
    completed: (GalleryPickRequest<D>, List<Uri>) -> Unit,
): ActivityResultLauncher<*> = when (request.kind) {
    GalleryPickKind.Files -> registerGalleryResult(registry, picks, request, ActivityResultContracts.OpenMultipleDocuments(), arrayOf("*/*")) {
        if (it.isNotEmpty()) completed(request, it)
    }
    GalleryPickKind.Photo -> registerGalleryResult(
        registry, picks, request, ActivityResultContracts.PickVisualMedia(),
        PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly),
    ) {
        it?.let { uri -> completed(request, listOf(uri)) }
    }
}

@Composable
internal fun <D : Any> GalleryPickHost(
    picks: GalleryPickCoordinator<D>,
    completed: (GalleryPickRequest<D>, List<Uri>) -> Unit,
    failed: (GalleryPickKind) -> Unit,
) {
    val request = picks.pending ?: return
    val registry = LocalActivityResultRegistryOwner.current?.activityResultRegistry
    val onCompleted by rememberUpdatedState(completed)
    val onFailed by rememberUpdatedState(failed)
    DisposableEffect(registry, request) {
        var registration: ActivityResultLauncher<*>? = null
        if (registry == null) {
            if (picks.retire(request)) onFailed(request.kind)
        } else {
            try {
                registration = registerGalleryPick(registry, picks, request) { owner, uris -> onCompleted(owner, uris) }
            } catch (_: Exception) {
                if (picks.retire(request)) onFailed(request.kind)
            }
        }
        onDispose { registration?.unregister() }
    }
}
