package hex.vncvltvred.menrva.canvas

/** Main-thread request ownership for one material tray visit. A fresh request is never equal to an old one. */
internal class MaterialThumbnailOwner {
    class Request internal constructor(val session: Any, val part: Int, val layer: ULong)

    private var requested: Request? = null

    fun begin(session: Any, part: Int, layer: ULong): Request =
        Request(session, part, layer).also { requested = it }

    fun revoke() {
        requested = null
    }

    fun accepts(request: Request, session: Any?, part: Int, layer: ULong?): Boolean =
        requested === request && request.session === session && request.part == part && request.layer == layer
}
