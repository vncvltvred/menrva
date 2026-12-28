package hex.vncvltvred.menrva.canvas

/** Only a refused swatch parse tries the picture route, on the exact same captured source. */
internal suspend fun <T, R : Any> paletteFromSelectedSource(
    source: T,
    swatches: suspend (T) -> R?,
    picture: suspend (T) -> R?,
): R? = swatches(source) ?: picture(source)
