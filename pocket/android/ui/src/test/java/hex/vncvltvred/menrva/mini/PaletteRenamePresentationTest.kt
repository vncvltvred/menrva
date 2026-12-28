package hex.vncvltvred.menrva.mini

import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import hex.vncvltvred.menrva.gallery.PALETTE_SLOTS
import hex.vncvltvred.menrva.gallery.Palette
import hex.vncvltvred.menrva.gallery.PaletteInsertion
import hex.vncvltvred.menrva.gallery.PalettePublication
import hex.vncvltvred.menrva.gallery.PaletteSnapshot
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The actual retained Mini field and native publication owner, with controlled host lifetimes. */
class PaletteRenamePresentationTest {
    private fun palette(name: String) = Palette(name, List(PALETTE_SLOTS) { null })

    @Test
    fun activityAndSameHostResumeRetainExactUnicodeDraftSelectionButRetireOldIme() = runBlocking<Unit> {
        val native = mutableListOf(palette("Same"), palette("Same"))
        var epoch = 1UL
        val publication = PalettePublication(this, { PaletteSnapshot(native.map { it.copy() }, 0, epoch) }, { false })
        val writes = mutableListOf<Pair<Palette, String>>()
        val owner = PaletteRenameOwner({ publication.snapshot.rows }) { i, name ->
            writes += publication.snapshot.rows[i] to name
            publication.change {
                native[i] = native[i].copy(name = name)
                epoch++
            }
        }
        val target = publication.snapshot.rows[1]
        owner.begin(1, target)
        val visit = checkNotNull(owner.visit)
        val originalHost = Any()
        owner.resume(originalHost)
        val first = PaletteRenameField(visit, checkNotNull(owner.presentation))
        owner.attach(first)
        val name = "A🚀é 👩‍🎨"
        val drafted = TextFieldValue(name, TextRange(3, 1), TextRange(3, 5))
        owner.edit(first, drafted)
        assertEquals(drafted, visit.value)

        // Activity pause retires the actual input connection, not the retained gallery draft.
        owner.pause(originalHost)
        assertNull(owner.field)
        assertNull(owner.presentation)
        assertEquals(name, visit.value.text)
        assertEquals(TextRange(3, 1), visit.value.selection)
        assertNull(visit.value.composition)
        owner.edit(first, TextFieldValue("stale native input"))
        owner.finish(first)
        assertTrue(writes.isEmpty())
        assertSame(visit, owner.visit)

        // A process-owned accepted Front import may land while no host is resumed.
        publication.change(PaletteInsertion.Front) {
            native.add(0, palette("Same"))
            epoch++
        }
        assertEquals(2, owner.index)
        assertSame(target, publication.snapshot.rows[2])
        val newHost = Any()
        owner.resume(newHost)
        val next = PaletteRenameField(visit, checkNotNull(owner.presentation))
        owner.attach(next)
        assertTrue(owner.owns(next))
        owner.pause(originalHost) // late disposal from the old Activity is unrelated.
        owner.detach(first)
        owner.finish(first)
        assertTrue(owner.owns(next))
        assertEquals(name, visit.value.text)
        assertEquals(TextRange(3, 1), visit.value.selection)

        // Even the same root object gets a different presentation across pause/resume.
        owner.pause(newHost)
        owner.resume(newHost)
        val resumed = PaletteRenameField(visit, checkNotNull(owner.presentation))
        assertNotSame(next.presentation, resumed.presentation)
        owner.attach(resumed)
        owner.edit(next, TextFieldValue("late from the former keyboard"))
        owner.finish(next)
        assertTrue(owner.owns(resumed))
        assertSame(visit, owner.visit)
        assertEquals(name, visit.value.text)
        assertEquals(TextRange(3, 1), visit.value.selection)
        assertTrue(writes.isEmpty())
        owner.finish(resumed)
        owner.finish(resumed)
        assertSame(target, writes.single().first)
        assertEquals(name, writes.single().second)
        assertNull(owner.visit)
    }

    @Test
    fun nameLimitAndSelectionNeverSplitASurrogateAndRetiredEqualRowCannotCommit() {
        val a = palette("Same")
        var rows = listOf(a, palette("Same"))
        var writes = 0
        val owner = PaletteRenameOwner({ rows }) { _, _ -> writes++ }
        owner.begin(0, a)
        val visit = checkNotNull(owner.visit)
        val host = Any()
        owner.resume(host)
        val field = PaletteRenameField(visit, checkNotNull(owner.presentation))
        owner.attach(field)
        val tooLong = "x".repeat(63) + "🚀"
        owner.edit(field, TextFieldValue(tooLong, TextRange(65), TextRange(63, 65)))
        assertEquals("x".repeat(63), visit.value.text)
        assertEquals(TextRange(63), visit.value.selection)
        assertNull(visit.value.composition)
        owner.edit(field, TextFieldValue("A🚀Z", TextRange(4, 2)))
        assertEquals("A🚀Z", visit.value.text)
        assertEquals(TextRange(4, 1), visit.value.selection)
        owner.edit(field, TextFieldValue("bad\uD800"))
        assertEquals("A🚀Z", visit.value.text)

        owner.pause(host)
        rows = listOf(a.copy(), rows[1])
        owner.resume(host)
        val orphan = PaletteRenameField(visit, checkNotNull(owner.presentation))
        owner.attach(orphan)
        assertFalse(owner.owns(orphan))
        assertNull(owner.visit)
        owner.finishActive()
        owner.finish(orphan)
        assertEquals(0, writes)
    }

    @Test
    fun actualLifecycleAndExplicitDeparturePathsAreDistinct() {
        val root = "src/main/java/hex/vncvltvred/menrva/mini"
        val hosts = File("$root/PocketRoot.kt").readText()
        val colours = File("$root/PocketColours.kt").readText()
        val model = File("$root/PocketViewModel.kt").readText()
        val field = File("$root/PocketPalettes.kt").readText()
        assertTrue(hosts.contains("vm.palettes.resumeRenameHost(renameHost)"))
        assertEquals(2, Regex("vm.palettes.pauseRenameHost\\(renameHost\\)").findAll(hosts).count())
        assertTrue(hosts.contains("LocalPaletteRenameHost provides renameHost"))
        assertTrue(colours.contains("if (vm.palettes.renameVisit != null) ColourTab.Palettes else ColourTab.Disc"))
        assertTrue(colours.contains("if (tab == ColourTab.Palettes && it != tab) vm.palettes.finishActiveRename()"))
        assertTrue(model.contains("val closesPaletteRename = shownPanel == Panel.Colours && value != Panel.Colours"))
        assertTrue(model.contains("if (closesPaletteRename) palettes.finishActiveRename()"))
        assertTrue(field.contains("key(field)"))
        assertTrue(field.contains("view.isAttachedToWindow && view.hasWindowFocus()"))
        assertTrue(field.contains("owner.detach(field)"))
        assertFalse(field.contains("rememberSaveable"))
    }
}
