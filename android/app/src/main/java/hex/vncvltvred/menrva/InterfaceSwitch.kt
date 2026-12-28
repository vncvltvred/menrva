package hex.vncvltvred.menrva

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import androidx.core.content.IntentCompat
import hex.vncvltvred.menrva.core.InterfaceChoice
import java.util.UUID

/** One actual in-process switch grants one short-lived, edition-bound
 * path handoff. A launcher Intent is not itself authority to open a path.
 * Process death deliberately leaves the saved artwork in the Gallery. */
internal class InterfaceArtworkHandoff(
    private val now: () -> Long = SystemClock::elapsedRealtime,
    private val token: () -> String = { UUID.randomUUID().toString() },
) {
    private data class Pending(val ticket: String, val target: InterfaceChoice, val path: String, val issued: Long)
    private var pending: Pending? = null

    @Synchronized
    fun issue(target: InterfaceChoice, path: String?): String? {
        pending = path?.takeIf { it.isNotBlank() }?.let { Pending(token(), target, it, now()) }
        return pending?.ticket
    }

    @Synchronized
    fun take(ticket: String?, target: InterfaceChoice): String? {
        val offered = pending ?: return null
        val age = now() - offered.issued
        if (age !in 0L..HANDOFF_MS) {
            pending = null
            return null
        }
        if (ticket != offered.ticket || target != offered.target) return null
        pending = null
        return offered.path
    }

    @Synchronized
    fun revoke(ticket: String?) {
        if (ticket != null && pending?.ticket == ticket) pending = null
    }

    companion object {
        private const val HANDOFF_MS = 120_000L
    }
}

/**
 * Which of the app's two interfaces shows, the full one ([MainActivity]) or the phone's, Pocket
 * ([PocketActivity]), and the switch between them (Prefs' Pocket / Full). The choice is the core's,
 * kept in the app's folder, so both interfaces read and write the same one; each download starts
 * on its own until one is picked (R.bool.phone_interface_first).
 */
object InterfaceSwitch {
    /** Historical externally forgeable path extra: remove it, never open it. */
    const val OPEN_ARTWORK = "hex.vncvltvred.menrva.OPEN_ARTWORK"
    internal const val ARTWORK_TICKET = "hex.vncvltvred.menrva.SWITCH_ARTWORK_TICKET"
    private val artworkHandoff = InterfaceArtworkHandoff()

    /** Take only the actual process-owned grant intended for this edition.
     * Retire both intent extras even on refusal; an invalid extra does not
     * suppress the separate ordinary external file/import action. */
    fun takeArtwork(intent: Intent?, target: InterfaceChoice): String? {
        intent ?: return null
        val isSwitch = intent.action == null && intent.data == null
        val ticket = runCatching {
            val candidate = intent.getStringExtra(ARTWORK_TICKET)
            intent.removeExtra(OPEN_ARTWORK)
            intent.removeExtra(ARTWORK_TICKET)
            candidate
        }.getOrNull()
        return if (isSwitch) artworkHandoff.take(ticket, target) else null
    }

    /** Prefs' row: the interfaces it names, as the switch is called. */
    val CHOICES by localized { listOf(tr("Mini"), tr("Full")) }

    /** The row's choice in the full interface: Full. */
    const val FULL_ROW = 1

    /** Whether picking [index] on the full interface's row leaves for the phone's (picking Full does nothing). */
    fun switchPicked(index: Int): Boolean = index in CHOICES.indices && index != FULL_ROW

    /** The interface this download starts on until one is picked. */
    fun buildDefault(context: Context): InterfaceChoice =
        if (context.resources.getBoolean(R.bool.phone_interface_first)) InterfaceChoice.PHONE else InterfaceChoice.FULL

    /** The interface chosen (the download's own if none was picked, or the choice can't be read). */
    fun chosen(context: Context): InterfaceChoice {
        val default = buildDefault(context)
        return runCatching { hex.vncvltvred.menrva.core.interfaceChoice(context.filesDir.path, default) }
            .onFailure { AppLog.e("ProCraft", "reading the interface chosen", it) }
            .getOrDefault(default)
    }

    /** The activity showing [choice]. */
    fun activityFor(choice: InterfaceChoice): Class<out Activity> = when (choice) {
        InterfaceChoice.FULL -> MainActivity::class.java
        InterfaceChoice.PHONE -> PocketActivity::class.java
    }

    /**
     * Whether an activity made with [intent] is to do what it asks (bring in the file it was opened with): not one made
     * again after the system ended the app ([restored]), nor one started from Recents. Both are given the intent of long
     * ago once more, and its file would come in again, the fresh copy open in place of the work done since.
     */
    fun askedNow(intent: Intent?, restored: Boolean): Boolean =
        !restored && ((intent?.flags ?: 0) and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0

    /**
     * What starts the interface [to]: the one already running brought forward rather than another
     * made; the file [from] was opened with (or shared) handed on, and the artwork in [artworkDir]
     * to open.
     */
    fun intentFor(context: Context, to: InterfaceChoice, from: Intent?, artworkDir: String?): Intent =
        Intent(context, activityFor(to)).apply {
            addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            if (from != null) {
                action = from.action
                setDataAndType(from.data, from.type)
                // Forward only the actual supported file-share extra. A
                // launcher-supplied path or alleged handoff never rides along.
                if (from.action == Intent.ACTION_SEND) {
                    runCatching { IntentCompat.getParcelableExtra(from, Intent.EXTRA_STREAM, Uri::class.java) }
                        .getOrNull()?.let { putExtra(Intent.EXTRA_STREAM, it) }
                }
                // what a file shared to the app may be read with
                addFlags(from.flags and (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION))
                clipData = from.clipData
            }
            if (from == null && artworkDir != null) {
                artworkHandoff.issue(to, artworkDir)?.let { putExtra(ARTWORK_TICKET, it) }
            }
        }

    /**
     * Switches [activity] to the interface [to], its artwork in [artworkDir] (saved and closed
     * already) opened there: the choice kept for the next start, the other interface started and
     * this one finished.
     */
    fun switch(activity: Activity, to: InterfaceChoice, artworkDir: String?) {
        runCatching { hex.vncvltvred.menrva.core.setInterfaceChoice(activity.filesDir.path, to) }
            .onFailure { AppLog.e("ProCraft", "keeping the interface chosen", it) }
            .getOrNull()
            ?.let { AppLog.w("ProCraft", "keeping the interface chosen: $it") }
        if (artworkDir == null) artworkHandoff.issue(to, null)
        val intent = intentFor(activity, to, null, artworkDir)
        try {
            activity.startActivity(intent)
        } catch (failure: Exception) {
            artworkHandoff.revoke(intent.getStringExtra(ARTWORK_TICKET))
            throw failure
        }
        activity.finish()
    }
}
