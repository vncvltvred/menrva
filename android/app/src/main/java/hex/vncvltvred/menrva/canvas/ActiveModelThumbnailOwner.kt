package hex.vncvltvred.menrva.canvas

/** Main-thread owner for ordinary model layer rows, with one captured part/channel visit. */
internal class ActiveModelThumbnailOwner {
    class Visit internal constructor(val session: Any, val part: Int, val channel: Int)
    class Batch internal constructor(val visit: Visit, internal val order: Long)
    class Request internal constructor(val visit: Visit, val layer: ULong, internal val order: Long)

    private var currentVisit: Visit? = null
    private var currentBatch: Batch? = null
    private var order = 0L
    private val latest = HashMap<ULong, Request>()

    private fun visit(session: Any, part: Int, channel: Int): Visit {
        currentVisit?.takeIf { it.session === session && it.part == part && it.channel == channel }?.let { return it }
        revoke()
        return Visit(session, part, channel).also { currentVisit = it }
    }

    fun revoke() {
        currentVisit = null
        currentBatch = null
        latest.clear()
    }

    fun retain(live: Set<ULong>) {
        latest.keys.retainAll(live)
    }

    fun batch(session: Any, part: Int, channel: Int): Batch =
        Batch(visit(session, part, channel), ++order).also { currentBatch = it }

    fun read(batch: Batch, layer: ULong): Request? {
        if (batch !== currentBatch || batch.visit !== currentVisit) return null
        // A version snapshot delayed behind a direct layer read cannot supersede that read.
        if (latest[layer]?.let { it.order >= batch.order } == true) return null
        return Request(batch.visit, layer, batch.order).also { latest[layer] = it }
    }

    fun read(session: Any, part: Int, channel: Int, layer: ULong): Request =
        Request(visit(session, part, channel), layer, ++order).also { latest[layer] = it }

    private fun matches(visit: Visit, session: Any?, part: Int, channel: Int): Boolean =
        currentVisit === visit && visit.session === session && visit.part == part && visit.channel == channel

    fun accepts(batch: Batch, session: Any?, part: Int, channel: Int): Boolean =
        currentBatch === batch && matches(batch.visit, session, part, channel)

    fun accepts(request: Request, session: Any?, part: Int, channel: Int): Boolean =
        latest[request.layer] === request && matches(request.visit, session, part, channel)
}
