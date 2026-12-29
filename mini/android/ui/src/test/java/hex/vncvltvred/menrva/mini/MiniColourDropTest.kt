package hex.vncvltvred.menrva.mini

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.CanvasSessionInterface
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test
import java.lang.reflect.Proxy

class MiniColourDropTest {
    private val calls = mutableListOf<String>()
    private var accepted = true
    private var finishing = true
    private val session = Proxy.newProxyInstance(
        CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java),
    ) { _, method, args ->
        calls += method.name
        when (method.name) {
            // Simulate a transformed artwork with a right edge well inside the window.
            "pourLands" -> (args[0] as Float) < 800f
            "pourDrop" -> {
                assertEquals(listOf(600f, 300f, 18 / 255f, 52 / 255f, 86 / 255f, 0.7f), args.toList())
                accepted
            }
            "pourEnd" -> {
                assertEquals(listOf(true, null), args.toList())
                null
            }
            "pourFinishing" -> finishing.also { finishing = false }
            else -> error(method.name)
        }
    } as CanvasSessionInterface

    private val seed = Offset(600f, 300f)
    private fun drag() = MiniColourDrop().apply {
        area = DropArea(Edges(5f, 10f, 990f, 480f), listOf(Edges(20f, 10f, 260f, 106f)), 1000f, false)
        held = true
        dot = seed
        threshold = 0.7f
    }

    @Test fun screenEdgesAndMirroredLandscapeControlsAreExcluded() {
        val origin = clusterOrigin(true, 24.dp, 0.dp)
        val bars = barEdges(origin, true, sideSliderSpots(844.dp, 390.dp, true, 24.dp, false, true))
            .map { it.scaled(2f) }
        val safe = Edges(48f, 0f, 1660f, 750f)
        val ltr = DropArea(safe, bars, 1688f, false)
        val rtl = DropArea(safe, bars, 1688f, true)
        assertFalse(ltr.accepts(80f, 48f))
        assertTrue(rtl.accepts(80f, 48f))
        assertFalse(rtl.accepts(1600f, 48f))
        assertFalse(ltr.accepts(50f, 300f))
        assertFalse(rtl.accepts(1638f, 300f))
        assertTrue(ltr.accepts(48f, 0f))
        assertFalse(ltr.accepts(1660f, 0f))
        assertFalse(rtl.accepts(800f, 750f))
        assertFalse(ltr.accepts(Float.NaN, 0f))
    }

    @Test fun additionalPointerDrainsThroughLastUpAndReleasesTheNextGesture() {
        val held = drag()
        assertFalse(held.suppress(false, 1, true))
        assertTrue(held.suppress(false, 2, true))
        assertTrue(held.suppress(false, 1, true))
        assertTrue(held.suppress(false, 1, false))
        assertNull(held.release(session, seed, true))
        assertFalse(held.suppress(false, 1, true))
        assertTrue(calls.isEmpty())
    }

    @Test fun inputDuringFinishingCannotResumeAsAStroke() {
        val finished = MiniColourDrop()
        assertTrue(finished.suppress(true, 1, true))
        assertTrue(finished.suppress(false, 1, false))
        assertFalse(finished.suppress(false, 1, true))
    }

    @Test fun noDropOnTapCancelOrLateUp() {
        assertNull(drag().apply { dot = null }.release(session, seed, true))
        val cancelled = drag()
        cancelled.cancel()
        assertNull(cancelled.release(session, seed, true))
        assertNull(drag().release(session, seed, false))
        assertNull(cancelled.threshold)
        assertFalse(cancelled.held)
        assertTrue(calls.isEmpty())
    }

    @Test fun aRestedDropNeedsBothFingerAndSeedOnExposedArtwork() {
        assertNull(drag().release(session, Offset(20f, 20f), true))
        assertTrue(calls.isEmpty())
        assertNull(drag().release(session, Offset(800f, 300f), true))
        assertNull(drag().apply { dot = Offset(800f, 300f) }.release(session, seed, true))
        val held = drag()
        assertEquals(seed, held.release(session, Offset(799f, 300f), true))
        assertNull(held.release(session, seed, true))
        assertTrue(calls.all { it == "pourLands" })
    }

    @Test fun commitOnceAndWaitForNativeFinishing() = runBlocking {
        assertTrue(pourColour(session, seed, 0x123456, 0.7f))
        assertEquals(listOf("pourDrop", "pourEnd", "pourFinishing", "pourFinishing"), calls)
    }

    @Test fun refusedFillHasNoUndoStep() = runBlocking {
        accepted = false
        assertFalse(pourColour(session, seed, 0x123456, 0.7f))
        assertEquals(listOf("pourDrop"), calls)
    }
}
