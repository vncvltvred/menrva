package hex.vncvltvred.menrva.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.setValue

/** The visible tab and its opacity, kept together through an interrupted transition. */
internal class ActionsTabPresentation(initialTab: Int) {
    var shownTab by mutableIntStateOf(initialTab)
        private set
    val rowsShown = Animatable(1f)

    suspend fun show(tab: Int) {
        if (shownTab != tab) {
            rowsShown.animateTo(0f, Motion.actionsTabOut())
            shownTab = tab
        }
        // Returning to the still-visible tab can interrupt its fade-out. It must fade
        // back to full opacity even though there is no new tab to replace it with.
        if (rowsShown.value != 1f) rowsShown.animateTo(1f, Motion.actionsTabIn())
    }
}

@Composable
internal fun rememberActionsTabPresentation(tab: Int): ActionsTabPresentation {
    val presentation = remember { ActionsTabPresentation(tab) }
    LaunchedEffect(tab) { presentation.show(tab) }
    return presentation
}

/** On a model, the first four tabs have different rows; Prefs and Help are shared. */
internal fun actionsTabRowsKey(tab: Int, model: Boolean): String =
    if (model && tab in 0..3) "model:$tab" else "canvas:$tab"

/**
 * Scroll state belongs to the shown rows, not the header's latest requested tab or a numeric
 * index shared by different 2D/model content. Only the row subtree changes ownership; the tab
 * bar, page transition and controls' action routing stay as they were.
 */
@Composable
internal fun ActionsTabRows(
    holder: SaveableStateHolder,
    shownTab: Int,
    model: Boolean,
    content: @Composable (ScrollState) -> Unit,
) {
    holder.SaveableStateProvider(actionsTabRowsKey(shownTab, model)) {
        content(rememberScrollState())
    }
}
