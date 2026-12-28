package hex.vncvltvred.menrva.ui

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class LightingStudioLightMenuTest {
    private data class Grab(val row: Int)

    @Test
    fun equalLookingNewSelectionCannotReceiveOldSettingsOrDismissal() {
        val menu = LightingStudioLightMenu<Grab>()
        val old = Grab(1)
        val fresh = Grab(1)
        var live = old
        var edits = 0
        fun edit(grab: Grab) {
            if (menu.owns(grab) && live === grab) edits++
        }

        menu.show(old) { live === it }
        assertSame(old, menu.current)
        edit(old)
        assertEquals(1, edits)

        live = fresh
        menu.show(fresh) { live === it }
        assertEquals(old, fresh)
        assertFalse(menu.owns(old))
        edit(old)
        menu.dismiss(old)
        assertSame(fresh, menu.current)
        edit(fresh)
        assertEquals(2, edits)
        menu.dismiss(fresh)
        assertNull(menu.current)
    }

    @Test
    fun retiredReleaseCannotOpenOrReplaceAnotherExactMenu() {
        val menu = LightingStudioLightMenu<Grab>()
        val old = Grab(1)
        val fresh = Grab(1)
        menu.show(old) { false }
        assertNull(menu.current)
        menu.show(fresh) { true }
        assertTrue(menu.owns(fresh))
        menu.show(old) { false }
        assertSame(fresh, menu.current)
        menu.dismiss(old)
        assertSame(fresh, menu.current)
    }
}
