package hex.vncvltvred.menrva.mini

import androidx.compose.runtime.Composable
import androidx.compose.runtime.key

/** The panel open over the canvas. */
@Composable
fun PocketPanel(vm: PocketViewModel, panel: Panel) {
    val session = vm.session ?: return
    when (panel) {
        Panel.Brushes -> BrushLibrarySheet(vm, session) // screen:brushes
        Panel.Studio -> {
            val visit = vm.studioVisit(session) ?: return
            key(visit) { BrushStudio(vm, session, visit) } // screen:brushes
        }
        Panel.Colours -> ColoursSheet(vm, session) // screen:colours
        Panel.Layers -> LayersSheet(vm, session) // screen:colours
        Panel.Adjustments -> AdjustmentsSheet(vm, session) // screen:tools
        Panel.Selection -> SelectionSheet(vm, session) // screen:tools
        Panel.Transform -> TransformSheet(vm, session) // screen:tools
        Panel.Actions -> ActionsSheet(vm, session) // screen:tools
    }
}
