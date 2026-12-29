package hex.vncvltvred.menrva.ui

/** Inspector height in logical dp; preserve a useful exposed canvas on short windows. */
internal fun textInspectorHeight(width: Float, height: Float, expanded: Boolean): Float {
    if (!width.isFinite() || !height.isFinite() || width <= 0f || height <= 0f) return 0f
    val ceiling = if (width >= 900f) 521f else 561f
    val room = (height - minOf(96f, height * 0.28f)).coerceAtLeast(0f)
    val desired = if (expanded) minOf(ceiling, height * 0.78f) else minOf(340f, height * 0.46f)
    return desired.coerceAtLeast(minOf(220f, room)).coerceAtMost(room)
}
