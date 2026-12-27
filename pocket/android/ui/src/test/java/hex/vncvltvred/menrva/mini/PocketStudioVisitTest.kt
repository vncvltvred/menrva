package hex.vncvltvred.menrva.mini

import hex.vncvltvred.menrva.core.CanvasSessionInterface
import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The actual retained visit owner, with a recording native-studio boundary. No renderer/JNI. */
class PocketStudioVisitTest {
    private class Host {
        val names = mutableMapOf(7uL to "Ink", 8uL to "Pencil")
        var toolBrush = 7uL
        private var held: ULong? = null
        val calls = mutableListOf<String>()
        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            val name = m.name.substringBefore('-')
            calls += name + args.orEmpty().joinToString(", ", "(", ")")
            when (name) {
                "newBrushById" -> {
                    toolBrush = 42uL
                    names[toolBrush] = "Untitled Brush"
                    toolBrush
                }
                "studioBegin" -> {
                    if (held == null) held = toolBrush
                    names.getValue(held!!)
                }
                "setStudioName" -> {
                    val renamed = args!![0] as String
                    names[held!!] = renamed
                    renamed
                }
                "studioEnd" -> {
                    check(held != null)
                    held = null
                    null
                }
                "deleteBrushById" -> names.remove((args!![0] as Number).toLong().toULong()) != null
                else -> error("unexpected native call: $name")
            }
        } as CanvasSessionInterface
    }

    @Test
    fun recreatingTheViewLeavesItsDraftAndNewBrushInTheSameVisitUntilDone() {
        val host = Host()
        val adding = LibraryAdding()
        val visits = StudioVisits(adding)
        assertTrue(adding.newBrush(host.session, 5uL, { error(it) }) {})
        val opened = visits.begin(host.session)!!
        opened.typedName.value = " Wet Ink "
        val before = host.calls.toList()

        // The new view receives the same visit. Even another open attempt
        // cannot reset the native studio or commit the unfinished text.
        assertSame(opened, visits.current(host.session))
        assertSame(opened, visits.begin(host.session))
        assertEquals(before, host.calls)
        assertEquals(" Wet Ink ", opened.typedName.value)
        assertEquals("Untitled Brush", host.names[42uL])
        assertEquals(42uL, adding.studioNew)

        // A tool change must not rename the brush currently in use instead
        // of the studio's original native owner.
        host.toolBrush = 8uL
        val held = opened.taperOwner.receipt
        host.calls.clear()
        assertTrue(visits.finish(opened, StudioExit.Done))
        assertFalse(opened.taperOwner.current(held))
        assertEquals(listOf("setStudioName(Wet Ink)", "studioEnd(true)"), host.calls)
        assertEquals("Wet Ink", host.names[42uL])
        assertEquals("Pencil", host.names[8uL])
        assertNull(adding.studioNew)
        assertFalse(visits.finish(opened, StudioExit.Done))
        assertNull(visits.current(host.session))
    }

    @Test
    fun normalPanelCloseKeepsNameButCancelAndTeardownCannotApproveOne() {
        val host = Host()
        val adding = LibraryAdding()
        val visits = StudioVisits(adding)
        val ordinary = visits.begin(host.session)!!
        ordinary.typedName.value = "Back closes this"
        host.calls.clear()
        assertTrue(visits.finish(ordinary, StudioExit.PanelClose))
        assertEquals(listOf("setStudioName(Back closes this)", "studioEnd(true)"), host.calls)
        assertEquals("Back closes this", host.names[7uL])

        assertTrue(adding.newBrush(host.session, 5uL, { error(it) }) {})
        val cancelled = visits.begin(host.session)!!
        cancelled.typedName.value = "Don't keep this new brush"
        host.calls.clear()
        assertTrue(visits.finish(cancelled, StudioExit.Cancel))
        assertEquals(listOf("studioEnd(false)", "deleteBrushById(42)"), host.calls)
        assertFalse(42uL in host.names)
        assertNull(adding.studioNew)

        host.toolBrush = 7uL
        val interrupted = visits.begin(host.session)!!
        interrupted.typedName.value = "Unapproved draft"
        host.calls.clear()
        assertTrue(visits.finish(interrupted, StudioExit.Teardown))
        // Settings still close and keep as they were; no name is sent.
        assertEquals(listOf("studioEnd(true)"), host.calls)
        assertEquals("Back closes this", host.names[7uL])
    }

    @Test
    fun staleVisitOrForeignSessionCannotCloseTheActiveOne() {
        val a = Host()
        val b = Host()
        val visits = StudioVisits(LibraryAdding())
        val old = visits.begin(a.session)!!
        assertNull(visits.begin(b.session))
        assertTrue(b.calls.isEmpty())
        assertTrue(visits.finish(old, StudioExit.Cancel))
        val fresh = visits.begin(b.session)!!
        fresh.typedName.value = "Still typing"
        val before = b.calls.toList()
        assertFalse(visits.finish(old, StudioExit.PanelClose))
        assertSame(fresh, visits.current(b.session))
        assertEquals(before, b.calls)
        assertTrue(visits.finish(fresh, StudioExit.Cancel))
    }
}
