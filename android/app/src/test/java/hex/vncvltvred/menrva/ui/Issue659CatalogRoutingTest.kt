package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import hex.vncvltvred.menrva.core.ChromaticKind
import hex.vncvltvred.menrva.core.LayoutPiece
import hex.vncvltvred.menrva.core.QuickShapeKind
import hex.vncvltvred.menrva.forgetLanguage
import hex.vncvltvred.menrva.languageCatalog
import hex.vncvltvred.menrva.tr
import hex.vncvltvred.menrva.updateLanguage
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** JVM display-routing discriminators. The real 27-language source coverage is independently
 * checked in core's native_issue659_fixed_android_ui_labels_exist_in_every_real_catalog. These
 * conspicuously synthetic labels prove the actual Android display routes consult the current
 * catalog, never a translated storage name or a hardcoded English action comparison.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h1000dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class Issue659CatalogRoutingTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()
    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)
    private lateinit var original: (List<String>) -> Map<String, String>
    private val keys = listOf(
        "Full Color",
        "Screen Print",
        "Newspaper",
        "Positional",
        "Directional",
        "Perspective",
        "Displace",
        "Transition",
        "Fall off",
        "Blur",
        "Transparency",
        "Line",
        "Polyline",
        "Arc",
        "Curve",
        "Ellipse",
        "Circle",
        "Triangle",
        "Equilateral",
        "Quadrilateral",
        "Rectangle",
        "Square",
        "Fold",
        "Hide",
        "Unpin",
        "Pin to Top",
        "Reset Position",
        "Open All",
        "Collapse All",
        "Layers",
        "Brush library",
        "Colors",
        "Actions",
        "Adjustments",
        "Adjustment",
        "Selection",
        "Transform",
        "Liquify",
        "Reference",
        "2D Grid",
        "Isometric",
        "Symmetry",
        "Backspace",
        "Done",
        "Vertical",
        "Horizontal",
        "Quadrant",
        "Radial",
        "Rotational Symmetry",
        "Assisted Drawing",
        "Disc",
        "Classic",
        "Harmony",
        "Value",
        "Palettes",
        "Color history",
        "Active palette",
        "Set Action",
        "Brush Set",
        "Brushes",
        "Share",
        "Duplicate",
        "Delete",
        "Screen Size",
        "Reset",
        "Selection {0}",
        "Version {0} Build {1}",
        "Hue, Saturation, Brightness",
        "Save & Load",
        "Brush",
        "Pen",
        "Pin",
        "Textures",
    )

    private fun words(prefix: String) {
        // No guessed translations: an intentional local stand-in only for this JVM test.
        languageCatalog = {
            keys.associateWith { "$prefix/$it" }.toMutableMap().apply {
                this["Selection {0}"] = "$prefix selection {0}"
                this["Version {0} Build {1}"] = "$prefix build {1} version {0}"
                this["Textures"] = "$prefix texture icon"
            }
        }
        forgetLanguage()
        val app: Application = RuntimeEnvironment.getApplication()
        updateLanguage(app, app.resources.configuration)
    }

    @Before
    fun start() {
        original = languageCatalog
        words("A")
    }

    @After
    fun restore() {
        languageCatalog = original
        forgetLanguage()
    }

    private fun shown(prefix: String) {
        fun labels(vararg source: String) = source.map { "$prefix/$it" }
        // These are the very lists consumed by the real native toolbar composables, not
        // reconstructed label arrays. Language-dependent lists must not freeze at first use.
        assertEquals(labels("Full Color", "Screen Print", "Newspaper"), HALFTONE_CHOICES.map { it.label })
        assertEquals(labels("Positional", "Directional"), PERSPECTIVE_CHOICES.map { it.label })
        assertEquals(labels("Perspective", "Displace"), CHROMATIC_CHOICES.map { it.label })
        assertEquals(labels("Transition", "Fall off"), chromaticSliderNames(ChromaticKind.PERSPECTIVE))
        assertEquals(labels("Blur", "Transparency"), chromaticSliderNames(ChromaticKind.DISPLACE))
        assertEquals(labels("Line", "Polyline", "Arc", "Curve", "Ellipse", "Circle", "Triangle", "Equilateral", "Quadrilateral", "Rectangle", "Square"),
            listOf(QuickShapeKind.LINE, QuickShapeKind.POLYLINE, QuickShapeKind.ARC, QuickShapeKind.CURVE, QuickShapeKind.ELLIPSE,
                QuickShapeKind.CIRCLE, QuickShapeKind.TRIANGLE, QuickShapeKind.EQUILATERAL_TRIANGLE, QuickShapeKind.QUADRILATERAL,
                QuickShapeKind.RECTANGLE, QuickShapeKind.SQUARE).map { it.label() })
        assertEquals(labels("Layers", "Brush library", "Colors", "Actions", "Adjustments", "Adjustment", "Selection", "Transform", "Liquify", "Reference"),
            listOf(LayoutPiece.LAYERS, LayoutPiece.BRUSHES, LayoutPiece.COLOURS, LayoutPiece.ACTIONS, LayoutPiece.ADJUSTMENTS,
                LayoutPiece.ADJUSTING, LayoutPiece.SELECTION, LayoutPiece.TRANSFORM, LayoutPiece.LIQUIFY, LayoutPiece.REFERENCE).map(::pieceTitle))
        assertEquals(labels("2D Grid", "Isometric", "Perspective", "Symmetry"), GUIDE_KINDS.map { it.second })
        assertEquals(labels("Vertical", "Horizontal", "Quadrant", "Radial"), GUIDE_SYMMETRIES.map { it.second })
        assertEquals(labels("Disc", "Classic", "Harmony", "Value", "Palettes"), COLOR_MODES.map { it.third })
        val pages = PickerPage.entries.map(::pickerPageTitle)
        assertEquals(labels("Set Action", "Adjustments", "Brush Set", "Brushes"), pages.map { it.first })
        assertEquals(listOf(null, PickerPage.ACTIONS, PickerPage.ACTIONS, PickerPage.BRUSH_SETS), pages.map { it.second })

        // Intrinsic a11y names use a display lookup; icon index and raw source names remain stable.
        assertEquals("$prefix/Brush", PcIcons.setIconDescription(5))
        assertEquals("$prefix/Pen", PcIcons.setIconDescription(27))
        assertEquals("$prefix/Pin", PcIcons.setIconDescription(28))
        assertEquals("$prefix texture icon", PcIcons.setIconDescription(47))
        assertEquals("Angled Brush", PcIcons.setIconDescription(0)) // genuinely absent, honest fallback
        assertEquals("Textures", PcIcons.SetIconNames[47])
        assertEquals("$prefix selection 12", tr("Selection {0}", 12))
        assertEquals("$prefix build 942 version 1.2.3", tr("Version {0} Build {1}", "1.2.3", 942L))
    }

    @Test
    fun actualLabelsFollowCatalogOnSecondLanguageWithoutChangingEnumsOrSources() {
        shown("A")
        val guideIds = GUIDE_KINDS.map { it.first }
        val symmetryIds = GUIDE_SYMMETRIES.map { it.first }
        val modeIds = COLOR_MODES.map { it.first }
        val rawIcons = PcIcons.SetIconNames.toList()
        words("B")
        shown("B")
        assertEquals(guideIds, GUIDE_KINDS.map { it.first })
        assertEquals(symmetryIds, GUIDE_SYMMETRIES.map { it.first })
        assertEquals(modeIds, COLOR_MODES.map { it.first })
        assertEquals(rawIcons, PcIcons.SetIconNames)
        println("NATIVE JVM ISSUE 659 CURRENT CATALOG DISPLAY ROUTES EXECUTED")
    }

    @Test
    fun translatedSwipeShareStillCapturesItsActualWindowAnchorAndEachDistinctAction() {
        var anchor = Rect.Zero
        var duplicates = 0
        var deletes = 0
        compose.setContent {
            SwipeActions(1f, Modifier, onShare = { anchor = it }, onDuplicate = { duplicates++ }, onDelete = { deletes++ })
        }
        compose.onNodeWithText("A/Share").assertIsDisplayed().performClick()
        compose.runOnIdle {
            assertTrue("the actual translated Share pill still supplies window geometry", anchor.width > 0f && anchor.height > 0f)
            assertEquals(0, duplicates)
            assertEquals(0, deletes)
        }
        val originalAnchor = anchor
        compose.onNodeWithText("A/Duplicate").assertIsDisplayed().performClick()
        compose.onNodeWithText("A/Delete").assertIsDisplayed().performClick()
        compose.runOnIdle {
            assertEquals(1, duplicates)
            assertEquals(1, deletes)
            assertEquals(originalAnchor, anchor)
        }
        println("NATIVE COMPOSE ISSUE 659 TRANSLATED SHARE ANCHOR EXECUTED")
    }

    @Test
    fun dynamicDisplayTemplatesAndActionCustodyStaySeparateInRealSources() {
        fun source(name: String) = File("src/main/java/hex/vncvltvred/menrva/ui/$name.kt").readText()
        val gallery = source("GalleryScreen")
        val studio = source("BrushStudio")
        val quick = source("QuickMenuUi")
        assertTrue(gallery.contains("if (key == \"Share\")"))
        assertTrue(gallery.contains("tr(\"Version {0} Build {1}\", name, build)"))
        assertTrue(studio.contains("row == \"Reset\"") && studio.contains("Text(tr(row)"))
        assertTrue(source("SelectionUi").contains("tr(\"Selection {0}\", i + 1)"))
        // User-authored brush/set/palette names remain direct display data, never lookup keys.
        assertTrue(quick.contains("PickerRow(info.name, true)") && quick.contains("PickerRow(b.name, false)"))
        assertTrue(source("ColorPanel").contains("palette?.name.orEmpty()"))
        println("NATIVE JVM ISSUE 659 TEMPLATE AND ACTION CUSTODY SOURCE EXECUTED")
    }
}
