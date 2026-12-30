package hex.vncvltvred.menrva.ui

import android.app.Application
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.core.GalleryAction
import java.io.File
import java.time.Duration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock

/** Controls the actual Full Gallery scrim, popover, and row dispatch across layout/route changes. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w520dp-h800dp")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GalleryMoreMenuOwnerTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private fun route(navigation: Any = Any()) = GalleryMoreRoute(
        navigation, null, false, listOf(GalleryAction.IMPORT, GalleryAction.PHOTO),
        500.dp, 800.dp, 393.5.dp, 0.dp, IntSize(500, 800),
    )

    private val route = mutableStateOf(route())
    private val foreground = mutableStateOf(true)
    private lateinit var owner: GalleryMoreMenuOwner
    private var backgroundTaps = 0
    private var imports = 0
    private var photos = 0
    private var closingVisualAlpha: Float? = null

    private fun show() = compose.setContent {
        val at = route.value
        fun current() = at == route.value && foreground.value && at.actions.isNotEmpty()
        val menu = rememberGalleryMoreMenuOwner(at, current())
        SideEffect { owner = menu }
        Box(Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxSize().testTag("gallery").clickable { backgroundTaps++ })
            if (at.actions.isNotEmpty()) {
                Box(Modifier.size(60.dp, 44.dp).offset(x = 300.dp).testTag("more").clickable { menu.toggle(current()) }) {
                    Text("More")
                }
            }
            GalleryMoreMenu(menu, current(), ::current, Modifier.offset(x = 40.dp, y = 60.dp), 190.dp) {
                // This block is inside MenuPresence's actual visual tree. Record a committed,
                // visible closing frame rather than assuming that advancing a clock starts one.
                val closing = menu.request == null
                val alpha = LocalPanelLook.current.alpha
                DisposableEffect(Unit) { onDispose { closingVisualAlpha = null } }
                SideEffect { closingVisualAlpha = if (closing) alpha else null }
                at.actions.map {
                    when (it) {
                        GalleryAction.IMPORT -> MoreRow("Import", true) { imports++ }
                        else -> MoreRow("Photo", true) { photos++ }
                    }
                }
            }
        }
    }

    private fun open() {
        compose.onNodeWithTag("more").performTouchInput { click() }
        compose.onNodeWithText("Import").assertIsDisplayed()
    }

    private fun tapGallery() {
        compose.onNodeWithTag("gallery").performTouchInput { click(Offset(20f, 450f)) }
    }

    @Test
    fun resizedHeaderWithoutMoreCannotLeaveAnInvisibleInterceptorOrReopenOnReturn() {
        show()
        val narrow = route.value
        open()
        val old = owner
        val oldRequest = old.request
        // These are actual overflow and no-overflow shapes of the native header. The
        // test controls the resulting layout rather than depending on a device orientation.
        compose.runOnIdle {
            route.value = narrow.copy(actions = emptyList(), width = 800.dp, height = 420.dp, windowSize = IntSize(800, 420))
        }
        compose.waitForIdle()
        compose.onNodeWithText("Import").assertDoesNotExist()
        tapGallery()
        compose.runOnIdle {
            assertEquals(1, backgroundTaps)
            assertNull(old.request)
            assertFalse(old.take(oldRequest, true))
            route.value = narrow
        }
        compose.waitForIdle()
        compose.onNodeWithText("Import").assertDoesNotExist()
        tapGallery()
        compose.runOnIdle {
            assertEquals(2, backgroundTaps)
            assertNotSame(old, owner)
            assertNull(owner.request)
        }
        open()
        compose.onNodeWithText("Import").performTouchInput { click() }
        compose.runOnIdle {
            assertEquals(1, imports)
            assertEquals(0, photos)
            assertNull(owner.request)
        }
    }

    @Test
    fun anotherStackOrForegroundVisitRetiresOldMenuAndCurrentDismissDoesNotPassItsTapThrough() {
        show()
        val home = route.value
        open()
        val retired = owner
        val wanted = retired.request
        compose.runOnIdle { route.value = home.copy(navigation = Any(), stackName = "Another stack") }
        compose.waitForIdle()
        compose.onNodeWithText("Import").assertDoesNotExist()
        tapGallery()
        compose.runOnIdle {
            assertEquals(1, backgroundTaps)
            assertFalse(retired.take(wanted, true))
            // The same textual root, but a new actual navigation visit.
            route.value = home.copy(navigation = Any())
        }
        compose.waitForIdle()
        open()
        compose.runOnIdle { foreground.value = false }
        compose.waitForIdle()
        compose.onNodeWithText("Import").assertDoesNotExist()
        compose.runOnIdle { foreground.value = true }
        compose.waitForIdle()
        compose.onNodeWithText("Import").assertDoesNotExist()

        // Ordinary outside tap closes the active menu, not the artwork under it.
        open()
        tapGallery()
        compose.runOnIdle {
            assertEquals(1, backgroundTaps)
            assertNull(owner.request)
        }
        tapGallery()
        compose.runOnIdle { assertEquals(2, backgroundTaps) }

        open()
        compose.runOnIdle { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        compose.runOnIdle { assertNull(owner.request) }
        compose.onNodeWithText("Import").assertDoesNotExist()
    }

    @Test
    fun aHeldRowRetiredByNavigationCannotDispatchUponItsLateUp() {
        show()
        val home = route.value
        open()
        compose.onNodeWithText("Import").performTouchInput { down(center) }
        compose.runOnIdle { route.value = home.copy(navigation = Any(), stackName = "Stack") }
        compose.waitForIdle()
        compose.onRoot().performTouchInput { up() }
        compose.runOnIdle {
            assertEquals(0, imports)
            assertEquals(0, backgroundTaps)
        }
        open()
        compose.onNodeWithText("Import").performTouchInput { click() }
        compose.runOnIdle { assertEquals(1, imports) }
    }

    @Test
    fun ordinaryCloseFadeHasNoTouchableRowsOrBodyAndOldCallbacksCannotConsumeNewRequest() {
        show()
        open()
        val at = compose.onNodeWithText("Import").fetchSemanticsNode().boundsInRoot.center
        val old = owner.request
        compose.mainClock.autoAdvance = false
        try {
            // MenuGrowth starts at uptime and samples the Compose frame clock. Let
            // Robolectric catch up with the opening animation before starting the close.
            val lead = compose.mainClock.currentTime - SystemClock.uptimeMillis()
            if (lead > 0L) ShadowSystemClock.advanceBy(Duration.ofMillis(lead))
            compose.onNodeWithText("Import").performTouchInput { click() }
            // The row clears its request in the up callback. Publish the write before
            // the paused clock's first frame, while the card is still visible.
            compose.runOnUiThread { Snapshot.sendApplyNotifications() }
            compose.mainClock.advanceTimeByFrame()
            compose.runOnIdle {
                assertEquals(1, imports)
                assertEquals(0, backgroundTaps)
                assertNull(owner.request)
                assertTrue("the first committed closing frame still draws the card", closingVisualAlpha?.let { it > 0f } == true)
            }
            compose.onNodeWithText("Import").assertDoesNotExist()
            // Click at the same physical position via the Gallery node's local coordinates.
            // performTouchInput adds the selected node's boundsInRoot origin, so a raw
            // root coordinate is only a local coordinate when that origin happens to be zero.
            val gallery = compose.onNodeWithTag("gallery")
            val galleryBounds = gallery.fetchSemanticsNode().boundsInRoot
            assertTrue("the former row is over the Gallery", galleryBounds.contains(at))
            gallery.performTouchInput { click(at - galleryBounds.topLeft) }
            compose.mainClock.advanceTimeByFrame()
            compose.runOnIdle {
                assertTrue("the card is still drawing its close fade after the tap", closingVisualAlpha?.let { it > 0f } == true)
                assertEquals(1, backgroundTaps)
                assertEquals(1, imports)
                owner.toggle(true)
                val next = owner.request
                assertNotSame(old, next)
                assertFalse(owner.take(old, true))
                owner.dismiss(old)
                assertTrue(next === owner.request)
                assertFalse(owner.take(next, false))
                assertNull(owner.request)
            }
        } finally {
            compose.mainClock.autoAdvance = true
        }
    }

    @Test
    fun nativeHeaderAndGalleryRoutesUseOneExactOverflowOwner() {
        val gallery = File("src/main/java/hex/vncvltvred/menrva/ui/GalleryScreen.kt").readText()
        val vm = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val card = File("src/main/java/hex/vncvltvred/menrva/ui/GalleryMoreMenu.kt").readText()
        assertEquals(2, Regex("onMore = \\{ moreOwner.toggle").findAll(gallery).count())
        assertTrue(gallery.contains("fit.more.isNotEmpty() && fit.buttons.any { it.action == GalleryAction.MORE }"))
        assertTrue(gallery.contains("vm.galleryNavigationVisit === navigation"))
        assertTrue(gallery.contains("windowInfo.containerSize == windowSize && moreAvailable()"))
        assertFalse(gallery.contains("if (moreOpen)"))
        assertTrue(vm.substringAfter("private fun navigateGallery(").substringBefore("fun showStack(").contains("galleryNavigationVisit = Any()"))
        assertTrue(card.contains("owner.take(request, current())"))
        assertTrue(card.contains("takingPresses = interactive"))
    }
}
