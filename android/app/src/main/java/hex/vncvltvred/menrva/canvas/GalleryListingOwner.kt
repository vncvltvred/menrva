package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.gallery.GalleryEntry
import hex.vncvltvred.menrva.gallery.GalleryListingResult
import java.io.File

/**
 * Owns the latest Full Gallery list on Main. A retained request captures the actual container
 * and screen/session before IO; path equality alone cannot distinguish navigation A -> B -> A.
 */
internal class GalleryListingOwner {
    class Request(
        val folder: File, val inStack: Boolean, val screen: Screen, val session: Any?,
    )

    sealed interface Outcome {
        data class Show(val entries: List<GalleryEntry>, val incomplete: Boolean) : Outcome
        data object Unreadable : Outcome
        data object ReturnToRoot : Outcome
    }

    private var pending: Request? = null

    fun begin(folder: File, inStack: Boolean, screen: Screen, session: Any?): Request =
        Request(folder, inStack, screen, session).also { pending = it }

    fun invalidate() {
        pending = null
    }

    fun finish(
        request: Request, folder: File, inStack: Boolean, screen: Screen, session: Any?,
        listing: GalleryListingResult?,
    ): Outcome? {
        if (pending !== request || request.folder != folder || request.inStack != inStack ||
            request.screen != screen || request.session !== session
        ) return null
        pending = null
        if (listing == null) return Outcome.Unreadable
        if (inStack && listing.entries.isEmpty() && (listing.emptyStack || listing.missingStack)) {
            return Outcome.ReturnToRoot
        }
        // A complete inventory may still have an unreadable child project. An empty projection
        // without the separate verified-empty or missing-stack receipt is not a navigation command.
        val uncertainEmpty = inStack && listing.entries.isEmpty()
        return Outcome.Show(listing.entries, !listing.complete || uncertainEmpty)
    }
}
