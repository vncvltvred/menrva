package hex.vncvltvred.menrva.gallery

/** A saved import's first manifest is borrowed for optional package work,
 * then confirmed and transferred at most once; failed auxiliary work never
 * makes a borrowed receipt eligible for auto-open. */
internal class RetainedImportPublication<R : Any>(
    private val capture: () -> R?,
    private val current: (R) -> Boolean,
    private val release: (R) -> Unit,
) : AutoCloseable {
    private var attempted = false
    private var receipt: R? = null
    private var confirmed = false

    fun review(): R? {
        if (!attempted) {
            attempted = true
            receipt = capture()
        }
        return receipt?.takeIf(current)
    }

    fun confirm(): Boolean {
        confirmed = review() != null
        return confirmed
    }

    fun take(): R? {
        if (!confirmed) return null
        confirmed = false
        return receipt.also { receipt = null }
    }

    override fun close() {
        attempted = true
        confirmed = false
        val owned = receipt
        receipt = null
        owned?.let(release)
    }
}
