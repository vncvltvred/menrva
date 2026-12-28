package hex.vncvltvred.menrva.canvas

/**
 * Main-thread owner of the model's submesh-row reads. A refresh is one exact catalog/scene visit,
 * not a worker per mesh. The native read already in flight retains its slot until it returns;
 * later refreshes replace the pending request, not the worker.
 */
internal class SubmeshThumbnailOwner<S : Any, R> {
    class Request<S : Any, R> internal constructor(val session: S, val rows: List<R>, val recovery: ULong)

    private var latest: Request<S, R>? = null
    private var active: Request<S, R>? = null

    fun offer(session: S, rows: List<R>, recovery: ULong): Request<S, R> =
        Request(session, rows, recovery).also { latest = it }

    /** Retire publication and pending work without pretending an in-flight native read has stopped. */
    fun revoke() {
        latest = null
    }

    fun accepts(request: Request<S, R>, session: S?, rows: List<R>, recovery: ULong): Boolean =
        active === request && latest === request && request.session === session &&
            request.rows === rows && request.recovery == recovery

    private fun take(): Request<S, R>? {
        if (active != null) return null
        return latest?.also { active = it }
    }

    private fun finish(request: Request<S, R>) {
        if (active !== request) return
        active = null
        if (latest === request) latest = null
    }

    /** One native read at a time, with the same per-row publication as before. */
    suspend fun <T : Any> drain(
        current: (Request<S, R>) -> Boolean,
        read: suspend (Request<S, R>, Int) -> T?,
        publish: (Request<S, R>, Int, T) -> Unit,
    ) {
        while (true) {
            val request = take() ?: return
            try {
                for (index in request.rows.indices) {
                    if (latest !== request || !current(request)) break
                    val image = read(request, index)
                    if (latest !== request || !current(request)) break
                    if (image != null) publish(request, index, image)
                }
            } finally {
                finish(request)
            }
        }
    }
}
