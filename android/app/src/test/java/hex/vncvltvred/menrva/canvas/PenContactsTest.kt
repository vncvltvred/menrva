package hex.vncvltvred.menrva.canvas

import android.app.Application
import android.view.InputDevice
import android.view.MotionEvent
import hex.vncvltvred.menrva.core.PointerKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PenContactsTest {
    private val source = InputDevice.SOURCE_TOUCHSCREEN or InputDevice.SOURCE_STYLUS
    private val dpi = 287f
    private val big = 40f / 25.4f * dpi

    private fun event(action: Int, time: Long, vararg props: Pair<Int, Int>): MotionEvent {
        val properties = Array(props.size) { i ->
            MotionEvent.PointerProperties().apply { id = props[i].first; toolType = props[i].second }
        }
        val coordinates = Array(props.size) { i ->
            MotionEvent.PointerCoords().apply {
                x = 20f + i * 40f + time / 10f
                y = 50f
                pressure = .4f
                touchMajor = big
                touchMinor = big
            }
        }
        return MotionEvent.obtain(100L, time, action, props.size, properties, coordinates,
            0, 0, 1f, 1f, 7, 0, source, 0)
    }

    private fun kind(e: MotionEvent, i: Int) = pointerKind(e.getToolType(i), e.source)

    @Test
    fun misreportedMoveOfAnAdmittedPenIsNotAnInferredPalm() {
        for (tool in listOf(MotionEvent.TOOL_TYPE_STYLUS, MotionEvent.TOOL_TYPE_ERASER)) {
            val contacts = PenContacts()
            val down = event(MotionEvent.ACTION_DOWN, 100L, 7 to tool)
            try {
                contacts.landed(down, 0, kind(down, 0))
                assertFalse(contacts.palm(down, 0, kind(down, 0), dpi))
            } finally { down.recycle() }
            val move = event(MotionEvent.ACTION_MOVE, 120L, 7 to MotionEvent.TOOL_TYPE_FINGER)
            try {
                assertEquals(PointerKind.FINGER, kind(move, 0))
                // This exact MOVE would cancel all the accepted pen's native paint before the fix.
                assertTrue(palmContact(move.getToolType(0), kind(move, 0), move.getTouchMajor(0), dpi))
                assertFalse(contacts.palm(move, 0, kind(move, 0), dpi))
                assertEquals(.4f, penSamples(move, 0).single().pressure, 0f)
            } finally { move.recycle() }

            val explicit = event(MotionEvent.ACTION_MOVE, 140L, 7 to TOOL_TYPE_PALM)
            try {
                assertTrue("the system's explicit palm classification still takes the contact back",
                    contacts.palm(explicit, 0, kind(explicit, 0), dpi))
            } finally { explicit.recycle() }
            contacts.ended(7)
            val reused = event(MotionEvent.ACTION_DOWN, 160L, 7 to MotionEvent.TOOL_TYPE_FINGER)
            try {
                contacts.landed(reused, 0, kind(reused, 0))
                assertTrue("a reused ID is a new actual finger", contacts.palm(reused, 0, kind(reused, 0), dpi))
            } finally { reused.recycle() }
        }
    }

    @Test
    fun simultaneousFingerPalmRejectionRemainsAndContactIdentityIsNotPointerIndex() {
        val contacts = PenContacts()
        val first = event(MotionEvent.ACTION_DOWN, 100L, 7 to MotionEvent.TOOL_TYPE_STYLUS)
        try { contacts.landed(first, 0, kind(first, 0)) } finally { first.recycle() }
        val another = event(MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), 110L,
            7 to MotionEvent.TOOL_TYPE_STYLUS, 9 to MotionEvent.TOOL_TYPE_FINGER)
        try { contacts.landed(another, 1, kind(another, 1)) } finally { another.recycle() }
        val reordered = event(MotionEvent.ACTION_MOVE, 120L, 9 to MotionEvent.TOOL_TYPE_FINGER, 7 to MotionEvent.TOOL_TYPE_FINGER)
        try {
            assertTrue(contacts.palm(reordered, 0, kind(reordered, 0), dpi))
            assertFalse(contacts.palm(reordered, 1, kind(reordered, 1), dpi))
        } finally { reordered.recycle() }
        val lost = event(MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), 130L,
            9 to MotionEvent.TOOL_TYPE_FINGER, 8 to MotionEvent.TOOL_TYPE_FINGER)
        try { contacts.landed(lost, 1, kind(lost, 1)) } finally { lost.recycle() }
        val old = event(MotionEvent.ACTION_MOVE, 140L, 7 to MotionEvent.TOOL_TYPE_FINGER)
        try {
            assertTrue(contacts.palm(old, 0, kind(old, 0), dpi))
            contacts.clear()
            assertTrue(contacts.palm(old, 0, kind(old, 0), dpi))
        } finally { old.recycle() }
    }

    @Test
    fun allThreeActualAndroidStrokeOwnersUseLandingIdentityAndStillHonourExplicitCancellation() {
        val root = "src/main/java/hex/vncvltvred/menrva/canvas/"
        val mini = "../../pocket/android/ui/src/main/java/hex/vncvltvred/menrva/mini/PocketCanvasView.kt"
        for (owner in listOf(root + "CanvasSurfaceView.kt", root + "PadSurfaceView.kt", mini)) {
            val text = File(owner).readText()
            assertTrue(owner, text.contains("penContacts.landed(e, i, kind)"))
            assertTrue(owner, text.contains("penContacts.palm(e, i,"))
            assertTrue(owner, text.contains("penContacts.ended("))
            assertTrue(owner, text.contains("penContacts.clear()"))
            assertTrue(owner, text.contains("MotionEvent.FLAG_CANCELED"))
            assertTrue(owner, text.contains("MotionEvent.ACTION_CANCEL"))
        }
    }
}
