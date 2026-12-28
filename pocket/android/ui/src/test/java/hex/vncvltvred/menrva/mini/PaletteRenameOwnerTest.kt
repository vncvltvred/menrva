package hex.vncvltvred.menrva.mini

import androidx.compose.ui.text.input.TextFieldValue
import hex.vncvltvred.menrva.gallery.PALETTE_SLOTS
import hex.vncvltvred.menrva.gallery.Palette
import hex.vncvltvred.menrva.gallery.PaletteInsertion
import hex.vncvltvred.menrva.gallery.PalettePublication
import hex.vncvltvred.menrva.gallery.PaletteSnapshot
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** Exercise the actual shared row publication and Mini's real name-field owner. */
class PaletteRenameOwnerTest {
    private fun palette(name: String) = Palette(name, List(PALETTE_SLOTS) { null })

    @Test
    fun delayedEqualImportMovesTheExactKeyAndPreservesTheUnfinishedDraft() = runBlocking<Unit> {
        val native = mutableListOf(palette("Same"), palette("Same"), palette("Other"))
        var active = 0
        var epoch = 10UL
        val publication = PalettePublication(this, { PaletteSnapshot(native.map { it.copy() }, active, epoch) }, { false })
        val writes = mutableListOf<Pair<Palette, String>>()
        val names = PaletteRenameOwner({ publication.snapshot.rows }) { index, name ->
            writes += publication.snapshot.rows[index] to name
            publication.change {
                native[index] = native[index].copy(name = name)
                epoch++
            }
        }
        val first = publication.snapshot.rows[0]
        val editing = publication.snapshot.rows[1]
        assertEquals(first, editing)
        assertNotSame(first, editing)
        val key = PaletteRowKey(editing)
        assertNotEquals(PaletteRowKey(first), key)
        assertEquals(key, PaletteRowKey(editing))
        assertEquals(key.hashCode(), PaletteRowKey(editing).hashCode())
        names.begin(1, editing)
        val visit = checkNotNull(names.visit)
        visit.update(TextFieldValue("My unfinished name"))

        // The exact asynchronous Front publication may finish while the keyboard is still up.
        val held = CompletableDeferred<Unit>()
        val accepted = async {
            held.await()
            publication.change(PaletteInsertion.Front) {
                native.add(0, palette("Same"))
                active = 0
                epoch++
            }
        }
        assertSame(visit, names.visit)
        held.complete(Unit)
        accepted.await()
        assertEquals(2, names.index)
        assertSame(visit, names.visit)
        assertEquals("My unfinished name", names.visit?.draft)
        assertSame(editing, publication.snapshot.rows[2])
        assertEquals(key, PaletteRowKey(publication.snapshot.rows[2]))
        assertEquals(editing, publication.snapshot.rows[0])
        assertNotEquals(key, PaletteRowKey(publication.snapshot.rows[0]))
        assertTrue(writes.isEmpty())

        // A default-only publication preserves exactly the same field as well.
        publication.change { active = 3 }
        assertSame(visit, names.visit)
        names.finish(visit)
        names.finish(visit) // another focus or IME completion has no effect.
        assertSame(editing, writes.single().first)
        assertEquals("My unfinished name", writes.single().second)
        assertEquals(listOf("Same", "Same", "My unfinished name", "Other"), native.map { it.name })
        assertNull(names.visit)
    }

    @Test
    fun oldFocusOrImeCompletionCannotFinishAnotherVisitOrAReplacementRow() = runBlocking<Unit> {
        val native = mutableListOf(palette("Same"), palette("Same"))
        var epoch = 0UL
        val publication = PalettePublication(this, { PaletteSnapshot(native.map { it.copy() }, 0, epoch) }, { false })
        val writes = mutableListOf<Pair<Palette, String>>()
        val names = PaletteRenameOwner({ publication.snapshot.rows }) { index, name ->
            writes += publication.snapshot.rows[index] to name
            publication.change {
                native[index] = native[index].copy(name = name)
                epoch++
            }
        }
        val a = publication.snapshot.rows[0]
        val b = publication.snapshot.rows[1]
        names.begin(0, a)
        val oldA = checkNotNull(names.visit)
        names.begin(1, b)
        val oldB = checkNotNull(names.visit)
        names.begin(0, a)
        val currentA = checkNotNull(names.visit)
        assertNotSame(oldA, currentA)
        currentA.update(TextFieldValue("Current draft"))
        oldA.update(TextFieldValue("Late text"))
        oldB.update(TextFieldValue("Another stale edit"))
        names.finish(oldA)
        names.finish(oldB)
        assertSame(currentA, names.visit)
        assertEquals("Current draft", names.visit?.draft)
        assertTrue(writes.isEmpty())

        // The same displayed data with a new native row epoch is not a surviving target.
        epoch++
        publication.refresh()
        val replacement = publication.snapshot.rows[0]
        assertEquals(a, replacement)
        assertNotSame(a, replacement)
        assertNotEquals(PaletteRowKey(a), PaletteRowKey(replacement))
        assertNull(names.visit)
        names.finish(currentA)
        assertTrue(writes.isEmpty())

        // A new exact visit can commit, including intentional departure to another field.
        names.begin(0, replacement)
        val live = checkNotNull(names.visit)
        live.update(TextFieldValue("Accepted"))
        val beforeRenameB = publication.snapshot.rows[1]
        names.begin(1, beforeRenameB)
        assertSame(replacement, writes.single().first)
        assertEquals("Accepted", native[0].name)
        // The actual repository invalidates old row references on this row edit. A new field
        // must not be opened on a guessed value-equal replacement.
        assertNull(names.visit)
        val freshB = publication.snapshot.rows[1]
        names.begin(1, freshB)
        val fresh = checkNotNull(names.visit)
        fresh.update(TextFieldValue("Second"))
        names.finish(live)
        assertSame(fresh, names.visit)
        names.finish(fresh)
        assertSame(freshB, writes.last().first)
        assertEquals(listOf("Accepted", "Second"), native.map { it.name })
    }

    @Test
    fun actualComposeRowsAndFocusCompletionsUseTheRetainedKeysAndVisit() {
        val source = File("src/main/java/hex/vncvltvred/menrva/mini/PocketPalettes.kt").readText()
        assertTrue(source.contains("snapshot.rows.forEachIndexed { i, p ->"))
        assertTrue(source.contains("key(PaletteRowKey(p))"))
        assertTrue(source.contains("rename.row === p"))
        assertTrue(source.contains("key(rename) { PaletteNameField(rename,"))
        assertTrue(source.contains("PaletteNameField(rename, store.renameOwner, k, nameAt)"))
        assertTrue(source.contains("visit.value,"))
        assertTrue(source.contains("owner.edit(field, next)"))
        assertTrue(source.contains("if (field != null && owner.owns(field)) focus.requestFocus()"))
        assertTrue(source.contains("if (wasFocused && !focused) blur++"))
        assertTrue(source.contains("withFrameNanos { }"))
        assertTrue(source.contains("KeyboardActions(onDone = {"))
        assertTrue(source.contains("owner.finish(field)"))
        assertTrue(source.contains("LaunchedEffect(added?.let(::PaletteRowKey), rename)"))
        assertTrue(source.contains("if (addedRow === was && renaming == null)"))
        assertTrue(source.contains("store.consumeAdded(added)"))
    }
}
