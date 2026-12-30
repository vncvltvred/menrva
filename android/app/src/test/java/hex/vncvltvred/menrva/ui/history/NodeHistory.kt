package hex.vncvltvred.menrva.ui.history

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.performTouchInput as composePerformTouchInput
import kotlin.math.roundToInt

/**
 * Compose UI test 1.13.1 documents node-local history but forwards it directly to
 * the root dispatcher. Match the injector's clipped origin for these fixed test boxes.
 * Remove this adapter when the offset packet test passes with the AndroidX import.
 */
internal fun SemanticsNodeInteraction.performTouchInput(
    block: TouchInjectionScope.() -> Unit,
): SemanticsNodeInteraction {
    val target = fetchSemanticsNode()
    val bounds = target.boundsInRoot
    return composePerformTouchInput {
        // Reading visibleSize makes Compose capture its own bounds before the batch.
        check(visibleSize.width == bounds.width.roundToInt() && visibleSize.height == bounds.height.roundToInt() &&
            target.layoutInfo.isAttached && target.boundsInRoot == bounds) { "Touch target moved or detached" }
        block(NodeHistoryScope(this, bounds.topLeft))
    }
}

@OptIn(ExperimentalTestApi::class)
private class NodeHistoryScope(
    private val actual: TouchInjectionScope,
    private val origin: Offset,
) : TouchInjectionScope by actual {
    // Delegating this default method would invoke the uncorrected overload on actual.
    override fun moveWithHistory(
        relativeHistoricalTimes: List<Long>,
        historicalCoordinates: List<Offset>,
        delayMillis: Long,
    ) = moveWithHistoryMultiPointer(relativeHistoricalTimes, listOf(historicalCoordinates), delayMillis)

    override fun moveWithHistoryMultiPointer(
        relativeHistoricalTimes: List<Long>,
        historicalCoordinates: List<List<Offset>>,
        delayMillis: Long,
    ) = actual.moveWithHistoryMultiPointer(
        relativeHistoricalTimes,
        historicalCoordinates.map { samples -> samples.map { if (it.isValid()) it + origin else it } },
        delayMillis,
    )
}
