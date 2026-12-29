package hex.vncvltvred.menrva.canvas

/** Native deletion success and the actual active-library identity are separate facts. */
internal data class LibraryWorkRefresh(val active: Boolean, val keep: Boolean)

internal fun libraryWorkRefresh(ok: Boolean, changed: Boolean, switched: Boolean): LibraryWorkRefresh =
    LibraryWorkRefresh(active = switched || ok && changed, keep = ok && changed)
