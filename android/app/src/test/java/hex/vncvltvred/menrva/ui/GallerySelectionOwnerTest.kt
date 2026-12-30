package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import hex.vncvltvred.menrva.gallery.Artwork
import hex.vncvltvred.menrva.gallery.GallerySelectionListing
import hex.vncvltvred.menrva.gallery.GallerySelectionOwner
import hex.vncvltvred.menrva.gallery.GallerySelectionRequest
import hex.vncvltvred.menrva.gallery.Stack
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class GallerySelectionOwnerTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private fun art(path: String, title: String = "Same") = Artwork(File(path), title, 64, 48, 1000L)

    @Test
    fun equalLookingReplacementCannotInheritTheOriginalPickOrLateRowTap() {
        val old = art("/gallery/A")
        val replacement = old.copy()
        assertEquals(old, replacement)
        assertNotSame(old, replacement)
        val first = GallerySelectionListing(listOf(old))
        val second = GallerySelectionListing(listOf(replacement))
        val owner = GallerySelectionOwner()
        owner.begin(first)
        val oldVisit = owner.visit
        assertTrue(owner.toggle(first, old, oldVisit, first))
        val reviewed = requireNotNull(owner.capture(first))
        assertTrue(owner.accepts(reviewed, first))
        assertFalse(reviewed.matches(second))
        assertNull(owner.capture(second))
        assertFalse(owner.toggle(first, old, oldVisit, second))
        assertTrue(owner.reconcile(second))
        assertFalse(owner.chosen(second, replacement))
        assertFalse(owner.toggle(second, old, owner.visit, second))
        assertTrue(owner.toggle(second, replacement, owner.visit, second))
        val fresh = requireNotNull(owner.capture(second))
        assertSame(replacement, fresh.entries.single())
        assertTrue(owner.accepts(fresh, second))
        assertFalse(owner.accepts(reviewed, second))
    }

    @Test
    fun aNewStackMemberCannotBeAddedToAnOldMultiselectionOrConfirmation() {
        val b = art("/gallery/stack/B", "B")
        val c = art("/gallery/stack/C", "C")
        val earlier = art("/gallery/stack/earlier", "Earlier copy")
        val stack = Stack(File("/gallery/stack"), "Stack", listOf(b, c))
        val outside = art("/gallery/A", "A")
        val first = GallerySelectionListing(listOf(outside, stack))
        val newStack = stack.copy(artworks = listOf(b, earlier, c))
        val second = GallerySelectionListing(listOf(outside.copy(), newStack))
        val owner = GallerySelectionOwner()
        owner.begin(first)
        assertTrue(owner.toggle(first, stack, owner.visit, first))
        assertTrue(owner.toggle(first, outside, owner.visit, first))
        val old = requireNotNull(owner.capture(first))
        assertEquals(listOf(outside, stack), old.entries)
        assertEquals(listOf(outside, b, c), old.artworks)
        assertFalse(old.matches(second))
        assertFalse(owner.accepts(old, second))
        assertNull("never silently keep only the unaffected picked row", owner.capture(second))
        assertTrue(owner.reconcile(second))
        assertTrue(owner.toggle(second, newStack, owner.visit, second))
        val fresh = requireNotNull(owner.capture(second))
        assertTrue(owner.accepts(fresh, second))
        assertEquals(listOf(b, earlier, c), fresh.artworks)
    }

    @Test
    fun sameListingRetainsOrderButOldSelectionAndVisitCannotExecuteAfterExplicitChanges() {
        val a = art("/gallery/A", "A")
        val b = art("/gallery/B", "B")
        val listing = GallerySelectionListing(listOf(a, b))
        val owner = GallerySelectionOwner()
        owner.begin(listing)
        val visit = owner.visit
        assertTrue(owner.toggle(listing, b, visit, listing))
        assertTrue(owner.toggle(listing, a, visit, listing))
        val reviewed = requireNotNull(owner.capture(listing))
        assertEquals(listOf(a, b), reviewed.entries)
        assertFalse(owner.reconcile(listing))
        assertTrue(owner.accepts(reviewed, listing))
        assertTrue(owner.toggle(listing, b, visit, listing))
        assertFalse(owner.accepts(reviewed, listing))
        assertTrue(owner.toggle(listing, b, visit, listing))
        assertFalse("even the same picked values after a new tap need the new receipt", owner.accepts(reviewed, listing))
        owner.end()
        owner.begin(listing)
        assertFalse(owner.toggle(listing, a, visit, listing))
        assertTrue(owner.toggle(listing, a, owner.visit, listing))
    }

    @Test
    fun controlledComposeListingReplacementRequiresFreshVisiblePickBeforeAction() {
        val old = art("/gallery/A")
        val replacement = old.copy()
        val oldListing = GallerySelectionListing(listOf(old))
        val freshListing = GallerySelectionListing(listOf(replacement))
        val current = mutableStateOf(oldListing)
        val owner = GallerySelectionOwner().apply { begin(oldListing) }
        val calls = mutableListOf<GallerySelectionRequest>()
        compose.setContent {
            val shown = current.value
            val visit = owner.visit
            val review = remember(shown, owner.revision) { owner.capture(shown) }
            LaunchedEffect(shown) { owner.reconcile(shown) }
            Column {
                val row = shown.entries.single()
                Text(if (shown === current.value && owner.chosen(shown, row)) "Picked" else "Unpicked",
                    Modifier.clickable { owner.toggle(shown, row, visit, current.value) })
                Text("Duplicate", Modifier.clickable(enabled = review != null) {
                    review?.takeIf { owner.accepts(it, current.value) }?.let(calls::add)
                })
            }
        }
        compose.onNodeWithText("Unpicked").performTouchInput { click() }
        compose.onNodeWithText("Picked").assertExists()
        val original = requireNotNull(owner.capture(oldListing))
        compose.runOnIdle { current.value = freshListing }
        compose.onNodeWithText("Unpicked").assertExists()
        compose.onNodeWithText("Duplicate").performTouchInput { click() }
        compose.runOnIdle {
            assertTrue(calls.isEmpty())
            assertFalse(owner.accepts(original, current.value))
        }
        compose.onNodeWithText("Unpicked").performTouchInput { click() }
        compose.onNodeWithText("Picked").assertExists()
        compose.onNodeWithText("Duplicate").performTouchInput { click() }
        compose.runOnIdle {
            assertEquals(1, calls.size)
            assertSame(replacement, calls.single().entries.single())
        }
    }

    @Test
    fun actualFullGalleryPublicationAndAllSelectedActionRoutesUseTheSameExactOwner() {
        val model = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val gallery = File("src/main/java/hex/vncvltvred/menrva/ui/GalleryScreen.kt").readText()
        val store = File("src/main/java/hex/vncvltvred/menrva/gallery/ArtworkStore.kt").readText()
        assertTrue(model.contains("gallerySelectionListing = GallerySelectionListing(entries)"))
        assertTrue(model.contains("request.matches(gallerySelectionListing)"))
        assertTrue(gallery.contains("targetState = vm.openStack to listing"))
        assertTrue(gallery.contains("selection.toggle(shown, entry, visit, vm.gallerySelectionListing)"))
        assertTrue(gallery.contains("pointerInput(a, selecting, chosen, selectionKey)"))
        assertTrue(gallery.contains("pointerInput(s, chosen, selectionKey)"))
        assertTrue(gallery.contains("vm.stackPicked(it.request)"))
        assertTrue(gallery.contains("vm.duplicateEntries(it.request)"))
        assertTrue(gallery.contains("vm.deleteSelected(it.request)"))
        assertTrue(gallery.contains("if (request != null) vm.openSelectedForAnimatedExport(request, animated)"))
        assertTrue(gallery.contains("vm.shareSelectedFromGallery(request, format)"))
        assertTrue(gallery.contains("selectionValid = o.selectionValid"))
        assertTrue(model.contains("OpeningEndedApp(a, then, end, valid, review)"))
        assertTrue(gallery.contains("reviewed = o.review"))
        assertTrue(gallery.contains("vm.shareSelectedFromGallery(request, \"PDF\", quality.jpeg, share.group)"))
        assertFalse(gallery.contains("selected.add("))
        assertFalse(store.contains("it.dir.name in picked"))
        assertTrue(store.contains("if (p.dirs != dirs) return null"))
    }
}
