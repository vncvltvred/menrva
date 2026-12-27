package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.ui.STUDIO_TABS
import hex.vncvltvred.menrva.ui.Shown as FullShown
import hex.vncvltvred.menrva.ui.StudioControl as FullControl
import org.junit.Assert.assertEquals
import org.junit.Test

/** Both real interfaces compile into the app; compare their actual label functions, not another formula. */
class MiniStudioUnitParityTest {
    @Test
    fun miniSizeScatterAndPreviewScaleMatchFullAcrossNormalizedTravel() {
        val mini = POCKET_STUDIO.flatMap { it.sections }.flatMap { it.rows }
            .filterIsInstance<StudioRow.Slider>().associateBy { it.key }
        val full = STUDIO_TABS.flatMap { it.sections }.flatMap { it.controls }
            .filterIsInstance<FullControl.Slider>().associateBy { it.key }
        // Full's formatter is deliberately private. This test-only JVM lookup leaves its
        // production visibility and behavior alone; no JNI, renderer or brush is opened.
        val formatFull = Class.forName("hex.vncvltvred.menrva.ui.BrushStudioKt").getDeclaredMethod(
            "shownValue", Float::class.javaPrimitiveType!!, FullShown::class.java, Float::class.javaPrimitiveType!!,
        ).apply { isAccessible = true }
        val places = listOf(0f, 0.002f, 0.015f, 0.25f, 0.5f, 0.75f, 0.998f, 1f)
        val caps = listOf(1f, 4f, 7.13f, 16f)
        for (key in listOf("scatter", "preview_pressure_scale", "max_size", "min_size")) {
            val fullRow = full.getValue(key)
            val miniRow = mini.getValue(key)
            assertEquals(fullRow.shown.name, miniRow.shown.name.uppercase())
            for (most in caps) for (place in places) {
                val expected = formatFull.invoke(null, place, fullRow.shown, most) as String
                val observed = studioSliderText(miniRow, mapOf(key to place, "most_size" to most))
                assertEquals("$key at $place, cap $most", expected, observed)
            }
        }
    }
}
