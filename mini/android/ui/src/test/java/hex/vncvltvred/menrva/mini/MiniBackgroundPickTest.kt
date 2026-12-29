package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.core.CanvasSessionInterface
import org.junit.Assert.*
import org.junit.Test
import java.lang.reflect.Proxy

class MiniBackgroundPickTest {
    private val calls = mutableListOf<List<Any?>>()
    private var accept = true
    private fun session() = Proxy.newProxyInstance(
        CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java),
    ) { _, method, args ->
        // Any write to the visibility flag, active brush colour or palette is a failure.
        assertEquals("setBackgroundColor", method.name)
        calls.add(args.toList())
        accept
    } as CanvasSessionInterface

    private val owner = session()
    private val pick = BackgroundPick(owner, 0xFFFFFF)

    @Test fun anUntouchedPickerMakesNoUndoStep() {
        pick.move(owner, pick.rgb)
        assertFalse(pick.finish(owner))
        assertTrue(calls.isEmpty())
    }

    @Test fun liveChangesFinishOnceOnDoneBackOrTeardown() {
        pick.move(owner, 0xFF0000)
        pick.move(owner, 0xFF0000)
        pick.move(owner, 0x0080FF)
        assertTrue(pick.finish(owner))
        assertFalse(pick.finish(owner))
        pick.move(owner, 0)
        assertEquals(0x0080FF, pick.rgb)
        assertEquals(listOf(
            listOf(1f, 0f, 0f, false),
            listOf(0f, 128 / 255f, 1f, false),
            listOf(0f, 128 / 255f, 1f, true),
        ), calls)
    }

    @Test fun aRefusedSecondPreviewStillEndsTheLastAcceptedEdit() {
        pick.move(owner, 0xFF00FF)
        accept = false
        pick.move(owner, 0)
        assertEquals(0xFF00FF, pick.rgb)
        accept = true
        assertTrue(pick.finish(owner))
        assertEquals(listOf(1f, 0f, 1f, true), calls.last())
    }

    @Test fun replacedOrReleasedSessionCannotReceiveLatePicks() {
        val other = session()
        pick.move(owner, 0)
        pick.move(other, 1)
        pick.move(null, 2)
        assertFalse(pick.finish(other))
        assertFalse(pick.finish(owner))
        assertEquals(1, calls.size)
    }

    @Test fun refusedWriteLeavesTheDisplayedValueAndHistoryAlone() {
        accept = false
        pick.move(owner, 1)
        assertEquals(0xFFFFFF, pick.rgb)
        assertFalse(pick.finish(owner))
        assertEquals(1, calls.size)
    }
}
