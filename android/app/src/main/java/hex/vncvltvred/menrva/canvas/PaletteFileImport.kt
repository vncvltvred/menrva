package hex.vncvltvred.menrva.canvas

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The retained owner's one accepted file: only a refused swatch parse tries the picture route. */
internal fun <T> launchPaletteFileImport(
    owner: CoroutineScope,
    source: T,
    swatches: suspend (T) -> Boolean,
    picture: suspend (T) -> Unit,
): Job = owner.launch {
    if (!swatches(source)) picture(source)
}
