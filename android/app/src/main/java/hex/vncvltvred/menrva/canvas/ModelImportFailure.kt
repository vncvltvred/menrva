package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.core.MobileException

/** The core's File reason is already localized, including its operation.
 * Treat it as complete display text; separators and filename contents are not structure.
 * A missing or non-file diagnostic keeps the caller's ordinary localized failure notice.
 */
internal fun modelOpenFailureMessage(error: Throwable?, fallback: String): String =
    (error as? MobileException.File)?.reason?.takeIf { it.isNotBlank() } ?: fallback
