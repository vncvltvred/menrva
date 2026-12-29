package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.core.CanvasSessionInterface

internal enum class LibraryRenameResult { Unchanged, Renamed, Refused }

/** Commit the exact presented library, not the active slot at a delayed IME callback. */
internal fun renameReviewedLibrary(session: CanvasSessionInterface, id: ULong, expected: String, typed: String): LibraryRenameResult {
    val name = typed.trim()
    if (name.isBlank() || name == expected) return LibraryRenameResult.Unchanged
    val current = runCatching { session.brushLibraries().singleOrNull { it.current } }.getOrNull()
    if (current == null || current.id != id || current.name != expected) return LibraryRenameResult.Refused
    return if (runCatching { session.renameBrushLibraryById(id, name) }.getOrDefault(false)) {
        LibraryRenameResult.Renamed
    } else {
        LibraryRenameResult.Refused
    }
}
