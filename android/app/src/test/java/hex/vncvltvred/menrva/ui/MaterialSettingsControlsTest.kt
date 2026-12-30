package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertRangeInfoEquals
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import hex.vncvltvred.menrva.LocalSettingsAppearance
import hex.vncvltvred.menrva.MaterialSettingsSlider
import hex.vncvltvred.menrva.PickRow
import hex.vncvltvred.menrva.SettingsAppearance
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], application = Application::class, qualifiers = "w400dp-h700dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class MaterialSettingsControlsTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()
    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Test
    fun lightThemeNativeControlsOwnProgressAndSelection() {
        checkControls(lightColorScheme())
    }

    @Test
    fun darkThemeNativeControlsOwnProgressAndSelection() {
        checkControls(darkColorScheme())
    }

    private fun checkControls(scheme: ColorScheme) {
        val value = mutableFloatStateOf(1f)
        val chosen = mutableIntStateOf(1)
        val completed = mutableListOf<Float>()
        val picks = mutableListOf<Int>()
        val range = 0.25f..1f
        val appearance = SettingsAppearance.select(scheme, null)
        compose.setContent {
            MaterialTheme(colorScheme = scheme) {
                CompositionLocalProvider(LocalSettingsAppearance provides appearance) {
                    Column {
                        MaterialSettingsSlider(
                            value = value.floatValue,
                            range = range,
                            description = "Speed distance",
                            onValueChange = { value.floatValue = it },
                            onValueChangeFinished = { completed += value.floatValue },
                        )
                        PickRow("Format", listOf("Alpha", "Beta", "Gamma"), chosen.intValue) {
                            picks += it
                            chosen.intValue = it
                        }
                    }
                }
            }
        }

        // The actual native Slider's accessibility action must both update
        // the controlled value and signal completion, like the preference row needs.
        val slider = compose.onNodeWithContentDescription("Speed distance")
        slider.assertRangeInfoEquals(ProgressBarRangeInfo(1f, range))
        slider.performSemanticsAction(SemanticsActions.SetProgress) { assertTrue(it(0.75f)) }
        slider.assertRangeInfoEquals(ProgressBarRangeInfo(0.75f, range))
        slider.performSemanticsAction(SemanticsActions.SetProgress) { assertTrue(it(0.5f)) }
        slider.assertRangeInfoEquals(ProgressBarRangeInfo(0.5f, range))
        compose.runOnIdle { assertEquals(listOf(0.75f, 0.5f), completed) }

        // Only the menu rows select: the passive indicator is not a second target.
        compose.onNodeWithText("Format").performClick()
        compose.onNode(hasText("Beta") and isSelected()).assertIsSelected().assertIsDisplayed()
        compose.onNodeWithText("Alpha").performClick()
        compose.runOnIdle {
            assertEquals(listOf(0), picks)
            assertEquals(0, chosen.intValue)
        }
        compose.onNodeWithText("Alpha").assertIsDisplayed()
        compose.onNodeWithText("Format").performClick()
        compose.onNode(hasText("Alpha") and isSelected()).assertIsDisplayed()
        compose.onNodeWithText("Gamma").performClick()
        compose.runOnIdle {
            assertEquals(listOf(0, 2), picks)
            assertEquals(2, chosen.intValue)
        }
    }
}
