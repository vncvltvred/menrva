package hex.vncvltvred.menrva

import android.app.Application
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.CheckBox
import android.widget.RadioButton
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** Run in each app flavor, without constructing the native renderer or a painting model. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class GraphicsRecoveryActivityTest {
    private fun views(root: View): Sequence<View> = sequence {
        yield(root)
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) yieldAll(views(root.getChildAt(i)))
        }
    }

    @Test fun aRotatedDraftRetainsIndependentChoicesAndSavesOnlyOnExplicitAction() {
        val context = RuntimeEnvironment.getApplication()
        val original = RecoveryConfig(RecoveryBackend.VULKAN, deferWarmup = false)
        assertTrue(GraphicsRecovery.save(context, original))
        val active = GraphicsRecovery.active
        // A synthetic existing GPU record and artwork must not be cleaned or rewritten.
        val record = File(original.recordFolder(context.filesDir), "gpu-start.txt")
        assertTrue(record.parentFile?.let { it.isDirectory || it.mkdirs() } == true)
        record.writeText("fixture only")
        val art = File(context.filesDir, "recovery-fixture-artwork")
        art.writeText("artwork fixture")
        val controller = Robolectric.buildActivity(GraphicsRecoveryActivity::class.java).setup()
        var activity = controller.get()
        fun <T : View> widget(type: Class<T>, label: String): T =
            views(activity.findViewById(android.R.id.content)).filterIsInstance(type).single {
                (it as android.widget.TextView).text.toString() == tr(label)
            }
        val gl = "OpenGL ES only"
        val warmup = "Defer GPU warm-up until a graphics operation needs it"
        val compatible = "GPU compatibility profile (conservative rendering)"
        assertFalse(widget(CheckBox::class.java, compatible).isChecked)
        assertFalse(widget(CheckBox::class.java, warmup).isChecked)
        widget(RadioButton::class.java, gl).performClick()
        widget(CheckBox::class.java, warmup).isChecked = true
        widget(CheckBox::class.java, compatible).isChecked = true
        assertEquals(original, GraphicsRecovery.read(context))
        controller.recreate()
        activity = controller.get()
        assertTrue(widget(RadioButton::class.java, gl).isChecked)
        assertTrue(widget(CheckBox::class.java, warmup).isChecked)
        assertTrue(widget(CheckBox::class.java, compatible).isChecked)
        assertEquals(original, GraphicsRecovery.read(context))
        widget(Button::class.java, "Save recovery settings").performClick()
        assertEquals(RecoveryConfig(RecoveryBackend.OPEN_GL, true, true), GraphicsRecovery.read(context))
        assertEquals(active, GraphicsRecovery.active)
        assertEquals("fixture only", record.readText())
        assertEquals("artwork fixture", art.readText())
        controller.pause().stop().destroy()
    }
}
