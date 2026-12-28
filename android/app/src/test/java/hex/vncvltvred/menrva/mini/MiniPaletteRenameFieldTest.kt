package hex.vncvltvred.menrva.mini

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.gallery.PALETTE_SLOTS
import hex.vncvltvred.menrva.gallery.Palette
import hex.vncvltvred.menrva.ui.ActivityKnown
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The real Mini BasicTextField remounted against the same retained rename owner. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w390dp-h844dp")
class MiniPaletteRenameFieldTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Test
    fun oldInputConnectionCannotCommitOrReplaceDraftAcrossControlledHostRemount() {
        val row = Palette("Same", List(PALETTE_SLOTS) { null })
        val rows = listOf(row, row.copy())
        val writes = mutableListOf<Pair<Palette, String>>()
        val owner = PaletteRenameOwner({ rows }) { i, name -> writes += rows[i] to name }
        val host = mutableStateOf(Any())
        val shown = mutableStateOf(true)
        owner.begin(0, row)
        owner.resume(host.value)
        val visit = checkNotNull(owner.visit)
        val colors = PaletteColors(
            Color.Gray, Color.Gray, Color.Gray, Color.Gray, Color.White, Color.White, Color.Gray, Color.Blue,
        )
        compose.setContent {
            CompositionLocalProvider(LocalPaletteRenameHost provides host.value) {
                if (shown.value) {
                    Box(Modifier.size(300.dp, 60.dp)) {
                        owner.visit?.let { current ->
                            PaletteNameField(current, owner, colors, Modifier.size(260.dp, 40.dp).testTag("name"))
                        }
                    }
                }
            }
        }
        val node = compose.onNodeWithTag("name")
        val draft = "A🚀é"
        node.performTextReplacement(draft)
        node.performTextInputSelection(TextRange(1, 3))
        lateinit var oldField: PaletteRenameField
        compose.runOnIdle {
            assertEquals(draft, visit.value.text)
            assertEquals(TextRange(1, 3), visit.value.selection)
            oldField = checkNotNull(owner.field)
            owner.pause(host.value)
            shown.value = false
        }
        compose.waitForIdle()
        compose.runOnIdle {
            assertSame(visit, owner.visit)
            assertNull(owner.field)
            assertTrue(writes.isEmpty())
            host.value = Any()
            owner.resume(host.value)
            shown.value = true
        }
        compose.waitForIdle()
        compose.runOnIdle {
            val fresh = checkNotNull(owner.field)
            assertNotSame(oldField, fresh)
            assertSame(visit, owner.visit)
            assertEquals(draft, visit.value.text)
            assertEquals(TextRange(1, 3), visit.value.selection)
            owner.edit(oldField, TextFieldValue("old IME"))
            owner.finish(oldField)
            assertTrue(owner.owns(fresh))
            assertEquals(draft, visit.value.text)
            assertTrue(writes.isEmpty())
        }
        node.performImeAction()
        compose.runOnIdle {
            assertSame(row, writes.single().first)
            assertEquals(draft, writes.single().second)
            assertNull(owner.visit)
        }
    }
}
