package io.github.artcraftandroid.procraft.ui

import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.core.MaterialCustodyStatus
import io.github.artcraftandroid.procraft.core.MaterialOwnerKind
import io.github.artcraftandroid.procraft.core.MaterialRecoveryNotice

/** Actual admitted store state, not a mobile paint capability or chemistry. */
internal fun materialCustodyRows(status: MaterialCustodyStatus): List<Pair<String, String>> = buildList {
    val kind = when (status.kind) {
        MaterialOwnerKind.WAITING -> tr("Waiting for canvas")
        MaterialOwnerKind.ORDINARY -> tr("No admitted material")
        MaterialOwnerKind.RELIEF -> tr("Stored relief")
        MaterialOwnerKind.VIRTUAL_WET -> tr("Stored virtual wet material")
        MaterialOwnerKind.BOUND_SPECTRAL -> tr("Stored spectral palette")
        MaterialOwnerKind.BOUND_AGED -> tr("Stored spectral age model")
        MaterialOwnerKind.INVALID_BINDING -> tr("Invalid material binding")
    }
    add(tr("Selected layer material") to kind)
    status.revision?.let { add(tr("Material revision") to it.toString()) }
    if (status.currentMaterialRefused) add(tr("Saved material for layer") to tr("Not restored"))
    if (status.unavailableLayers > 0u) add(tr("Unrestored material layers") to status.unavailableLayers.toString())
    if (status.historyRefused) add(tr("Material history") to tr("Not restored"))
}

/** One-shot mobile notification; the original wet-material warning is separate. */
internal fun materialRecoveryWords(notice: MaterialRecoveryNotice): String = buildList {
    if (notice.unavailableLayers > 0u) add(tr("Saved material data could not be restored. The saved visible artwork is separate; editable material is unavailable. Keep a backup before resaving."))
    if (notice.historyRefused) add(tr("Material undo history was not restored. Check the current material status in Canvas Info."))
}.joinToString("\n\n")
