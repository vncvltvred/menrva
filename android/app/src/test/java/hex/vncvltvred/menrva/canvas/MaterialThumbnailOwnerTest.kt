package hex.vncvltvred.menrva.canvas

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MaterialThumbnailOwnerTest {
    @Test
    fun oldMaterialTileCannotPublishOnAnotherPartOrReturnToTheSamePart() {
        val owner = MaterialThumbnailOwner()
        val session = Any()
        var part = 0
        val layer = 1uL
        val shown = mutableMapOf<Int, String>()
        fun publish(request: MaterialThumbnailOwner.Request, channel: Int, pixels: String): Boolean {
            if (!owner.accepts(request, session, part, layer)) return false
            shown[channel] = pixels
            return true
        }

        val first = owner.begin(session, part, layer)
        assertTrue(publish(first, 0, "A color"))
        owner.revoke()
        shown.clear()
        part = 1
        val second = owner.begin(session, part, layer)
        assertFalse(publish(first, 1, "A roughness"))
        assertTrue(publish(second, 1, "B roughness"))
        owner.revoke()
        shown.clear()
        part = 0
        val returned = owner.begin(session, part, layer)
        assertFalse(publish(first, 1, "A retired"))
        assertFalse(publish(second, 1, "B retired"))
        assertTrue(publish(returned, 1, "A current"))
        assertEquals(mapOf(1 to "A current"), shown)
    }

    @Test
    fun newestReadWinsAndClosedOrRecoveredTrayCannotAcceptTheOldRead() {
        val owner = MaterialThumbnailOwner()
        val session = Any()
        val first = owner.begin(session, 0, 1uL)
        val latest = owner.begin(session, 0, 1uL)
        assertFalse(owner.accepts(first, session, 0, 1uL))
        assertTrue(owner.accepts(latest, session, 0, 1uL))
        assertFalse(owner.accepts(latest, session, 0, 2uL))
        assertFalse(owner.accepts(latest, session, 0, null))
        assertFalse(owner.accepts(latest, Any(), 0, 1uL))
        owner.revoke()
        assertFalse(owner.accepts(latest, session, 0, 1uL))
        val recovered = owner.begin(session, 0, 1uL)
        assertTrue(owner.accepts(recovered, session, 0, 1uL))
        assertFalse(owner.accepts(latest, session, 0, 1uL))
    }
}
