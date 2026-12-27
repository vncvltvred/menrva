package hex.vncvltvred.menrva.canvas

/**
 * An admitted mutation belongs to the global palette store. Its visible state must reconcile even
 * after the camera's originating canvas is left; a refused read still belongs only to that origin.
 */
internal fun settlePalettePicture(added: Boolean, ownsFailure: Boolean, refresh: () -> Unit, unread: () -> Unit) {
    if (added) refresh()
    else if (ownsFailure) unread()
}
