package hex.vncvltvred.menrva.canvas

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ActiveModelThumbnailOwnerTest {
    @Test
    fun partAndChannelVisitsDoNotReviveAnOldLayerRead() {
        val owner = ActiveModelThumbnailOwner()
        val session = Any()
        val id = 1uL
        var part = 0
        var channel = 0
        val shown = mutableMapOf<ULong, String>()
        fun publish(request: ActiveModelThumbnailOwner.Request, pixels: String): Boolean {
            if (!owner.accepts(request, session, part, channel)) return false
            shown[request.layer] = pixels
            return true
        }

        val a = owner.read(session, part, channel, id)
        assertTrue(publish(a, "A color"))
        owner.revoke()
        shown.clear()
        part = 1
        val b = owner.read(session, part, channel, id)
        assertFalse(publish(a, "A retired"))
        assertTrue(publish(b, "B color"))
        owner.revoke()
        shown.clear()
        channel = 1
        val rough = owner.read(session, part, channel, id)
        assertFalse(publish(b, "B retired"))
        assertTrue(publish(rough, "B roughness"))
        owner.revoke()
        shown.clear()
        part = 0
        channel = 0
        val returned = owner.read(session, part, channel, id)
        assertFalse(publish(a, "A old"))
        assertFalse(publish(b, "B old"))
        assertFalse(publish(rough, "B rough old"))
        assertTrue(publish(returned, "A current"))
        assertEquals(mapOf(id to "A current"), shown)
    }

    @Test
    fun delayedBatchCannotDisplaceNewerLayerReadAndRemovedRowCannotPublish() {
        val owner = ActiveModelThumbnailOwner()
        val session = Any()
        val a = 1uL
        val b = 2uL
        val first = owner.batch(session, 0, 0)
        val oldB = checkNotNull(owner.read(first, b))
        val direct = owner.read(session, 0, 0, a)
        assertNull(owner.read(first, a))
        val next = owner.batch(session, 0, 0)
        assertFalse(owner.accepts(first, session, 0, 0))
        assertTrue(owner.accepts(oldB, session, 0, 0)) // no newer B admitted yet
        val newB = checkNotNull(owner.read(next, b))
        assertFalse(owner.accepts(oldB, session, 0, 0))
        assertTrue(owner.accepts(direct, session, 0, 0)) // unrelated B doesn't revoke A
        val newA = checkNotNull(owner.read(next, a))
        assertFalse(owner.accepts(direct, session, 0, 0))
        owner.retain(setOf(b))
        assertFalse(owner.accepts(newA, session, 0, 0))
        assertTrue(owner.accepts(newB, session, 0, 0))
        owner.revoke()
        assertFalse(owner.accepts(newB, session, 0, 0))
        assertNull(owner.read(next, b))
        val recovered = owner.read(session, 0, 0, b)
        assertTrue(owner.accepts(recovered, session, 0, 0))
        assertFalse(owner.accepts(recovered, Any(), 0, 0))
    }
}
