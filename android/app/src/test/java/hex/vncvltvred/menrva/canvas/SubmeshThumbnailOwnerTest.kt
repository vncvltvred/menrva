package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.core.SubmeshInfo
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SubmeshThumbnailOwnerTest {
    @Test
    fun blockedReadCoalescesRepeatedRefreshAndNeverPublishesRetiredPixels() = runBlocking<Unit> {
        val owner = SubmeshThumbnailOwner<Any, SubmeshInfo>()
        val session = Any()
        val rows = listOf(SubmeshInfo("Robe", 0u), SubmeshInfo("Boot", 1u), SubmeshInfo("Belt", 1u))
        val first = owner.offer(session, rows, 0UL)
        val entered = CompletableDeferred<Unit>()
        val gate = CompletableDeferred<Unit>()
        val calls = mutableListOf<Pair<SubmeshThumbnailOwner.Request<Any, SubmeshInfo>, Int>>()
        val shown = mutableMapOf<Int, String>()
        var inFlight = 0
        var peak = 0

        suspend fun drain() = owner.drain(
            current = { owner.accepts(it, session, rows, 0UL) },
            read = { request, index ->
                calls += request to index
                inFlight++
                peak = maxOf(peak, inFlight)
                try {
                    if (request === first) {
                        entered.complete(Unit)
                        gate.await()
                    }
                    if (request === first) "old" else "current-$index"
                } finally {
                    inFlight--
                }
            },
            publish = { _, index, image -> shown[index] = image },
        )

        val running = launch { drain() }
        entered.await()
        assertTrue(owner.accepts(first, session, rows, 0UL))
        val skipped = owner.offer(session, rows, 0UL)
        val latest = owner.offer(session, rows, 0UL)
        assertFalse(owner.accepts(first, session, rows, 0UL))
        // Even a second drain cannot acquire the native slot while its read is blocked.
        launch { drain() }.join()
        assertEquals(1, peak)
        assertEquals(listOf(first to 0), calls)
        gate.complete(Unit)
        running.join()

        assertEquals(1, peak)
        assertEquals(0, inFlight)
        assertEquals(listOf(first to 0, latest to 0, latest to 1, latest to 2), calls)
        assertFalse(calls.any { it.first === skipped })
        assertEquals(mapOf(0 to "current-0", 1 to "current-1", 2 to "current-2"), shown)
        assertFalse(owner.accepts(latest, session, rows, 0UL))
    }

    @Test
    fun sameNamesNewCatalogRecoveryOrSessionCannotAdmitAnOldRead() = runBlocking<Unit> {
        val owner = SubmeshThumbnailOwner<Any, SubmeshInfo>()
        var session = Any()
        var rows = listOf(SubmeshInfo("Same", 0u), SubmeshInfo("Same", 1u))
        var recovery = 0UL
        val first = owner.offer(session, rows, recovery)
        val oldRows = rows
        val entered = CompletableDeferred<Unit>()
        val gate = CompletableDeferred<Unit>()
        val shown = mutableListOf<SubmeshThumbnailOwner.Request<Any, SubmeshInfo>>()

        val running = launch {
            owner.drain(
                current = { owner.accepts(it, session, rows, recovery) },
                read = { request, _ ->
                    if (request === first) {
                        entered.complete(Unit)
                        gate.await()
                    }
                    request
                },
                publish = { _, _, result -> shown += result },
            )
        }
        entered.await()
        assertTrue(owner.accepts(first, session, rows, recovery))
        assertFalse(owner.accepts(first, session, rows, recovery + 1UL))
        rows = oldRows.map { it.copy() }
        assertEquals(oldRows, rows)
        assertFalse(owner.accepts(first, session, rows, recovery))

        // Same native session after a recovery, followed by a different artwork, while the old
        // native read has not returned. Only the final requested scene may acquire the slot.
        recovery++
        owner.revoke()
        val skipped = owner.offer(session, rows, recovery)
        session = Any()
        owner.revoke()
        val latest = owner.offer(session, rows, recovery)
        assertFalse(owner.accepts(first, session, oldRows, 0UL))
        gate.complete(Unit)
        running.join()
        assertEquals(2, shown.size)
        shown.forEach { assertSame(latest, it) }
        assertFalse(shown.any { it === skipped || it === first })
    }

    @Test
    fun actualViewModelUsesOneDrainAndNativeRecoveryInsteadOfPerRowLaunch() {
        val source = File("src/main/java/hex/vncvltvred/menrva/canvas/CanvasViewModel.kt").readText()
        val read = source.substringAfter("fun refreshSubmeshThumbnails()").substringBefore("var modelChannel")
        assertTrue(read.contains("submeshThumbnailOwner.drain("))
        assertTrue(read.contains("submeshThumbnailJob?.isActive == true"))
        assertTrue(read.contains("request.session.reopenedAfterLoss() == request.recovery"))
        assertTrue(read.contains("request.session.submeshThumbnail(i.toUInt(), THUMB_SIDE.toUInt())"))
        assertTrue(read.contains("bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(t.rgba))"))
        assertFalse(read.contains("for (i in submeshes.indices)"))
        assertTrue(source.contains("const val THUMB_SIDE = 192"))
    }
}
