package hex.vncvltvred.menrva.canvas

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SharedLayerDeleteOwnerTest {
    @Test
    fun retiredQuestionCannotConfirmOrCancelANewerDocumentWithTheSameRowLabel() {
        val dropped = mutableListOf<Any>()
        val owner = SharedLayerDeleteOwner<Any, Any> { dropped += it }
        val a = Any()
        val b = Any()
        val reviewA = Any()
        val reviewB = Any()
        val targetA = owner.target(a, 0, 0)
        val old = owner.ask(targetA, "Layer 2", reviewA)
        owner.retire()
        val targetB = owner.target(b, 0, 0)
        val fresh = owner.ask(targetB, "Layer 2", reviewB)
        assertEquals(listOf(reviewA), dropped)
        assertNull(owner.consume(old, b, 0, 0))
        assertSame(fresh, owner.question)
        assertFalse(owner.accepts(targetA, b, 0, 0))
        val accepted = owner.consume(fresh, b, 0, 0)!!
        assertSame(reviewB, accepted.review)
        assertSame(b, accepted.target.canvas)
        assertNull(owner.consume(fresh, b, 0, 0))
        assertEquals(listOf(reviewA), dropped) // accepted worker, not the retired UI, owns reviewB
    }

    @Test
    fun partAndChannelVisitsCannotReviveAnOldQuestionOrTransferItsNativeHandle() {
        val dropped = mutableListOf<Any>()
        val owner = SharedLayerDeleteOwner<Any, Any> { dropped += it }
        val canvas = Any()
        val firstTarget = owner.target(canvas, 0, 0)
        val first = Any()
        val old = owner.ask(firstTarget, "Paint", first)
        assertFalse(owner.accepts(firstTarget, canvas, 1, 0))
        owner.retire() // switching part
        owner.retire() // switching back
        val currentTarget = owner.target(canvas, 0, 0)
        assertFalse(owner.accepts(firstTarget, canvas, 0, 0))
        assertTrue(owner.accepts(currentTarget, canvas, 0, 0))
        val second = Any()
        val current = owner.ask(currentTarget, "Paint", second)
        assertNull(owner.consume(old, canvas, 0, 0))
        assertSame(current, owner.question)
        assertNull(owner.consume(current, canvas, 0, 1)) // actual channel changed, even if no UI retire
        assertNull(owner.question)
        assertEquals(listOf(first, second), dropped)
    }

    @Test
    fun fullLayerSwipeAlertAndSessionTransitionsUseExactNativeReview() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = File("$base/canvas/CanvasViewModel.kt").readText()
        val root = File("$base/ui/AppRoot.kt").readText()
        val panel = File("$base/ui/LayersPanel.kt").readText()
        for (transition in listOf("private fun leave(", "private fun start(", "override fun onCleared(",
            "private fun followTextureSet(", "private fun followModelChannel(")) {
            assertTrue(transition, vm.substringAfter(transition).substringBefore("\n    }").contains("sharedLayerDelete.retire()"))
        }
        assertTrue(vm.contains("layers.none { it === l }"))
        assertTrue(vm.contains("s.captureSharedModelLayerDelete(target.part.toUInt(), target.channel.toUInt(), l.id, l.name)"))
        assertTrue(vm.contains("sharedLayerDelete.consume(question, session, textureSet, modelChannel)"))
        assertTrue(vm.contains("s.deleteSharedModelLayerReviewed(accepted.review)"))
        assertTrue(vm.contains("accepted.review.destroy()"))
        assertTrue(panel.contains("deleteTarget?.let { vm.deleteAsking(it, l) }"))
        val alert = root.substringAfter("internal fun SharedLayerAlert(").substringBefore("\n}\n")
        assertTrue(alert.contains("key(shownKey[0])"))
        assertTrue(alert.contains("vm.answerSharedLayer(it, true)"))
        assertTrue(alert.contains("vm.answerSharedLayer(it, false)"))
        assertFalse(alert.contains("vm.delete(it)"))
    }
}
