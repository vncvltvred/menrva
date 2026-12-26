package hex.vncvltvred.menrva.canvas

import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.security.MessageDigest

/** The actual SAF writer's narrow provider boundary; identity is the returned document URI. */
internal data class ReplacementItem<I : Any>(
    val id: I, val name: String, val size: Long, val modified: Long,
    val file: Boolean, val canRename: Boolean,
)
internal data class WholeFingerprint(val bytes: Long, val digest: List<Byte>)

/** Copy or measure a complete opened stream, in bounded memory. The caller owns close/flush. */
internal fun fingerprint(input: InputStream, output: OutputStream? = null, maximum: Long = Long.MAX_VALUE): WholeFingerprint {
    require(maximum >= 0)
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(1 shl 16)
    var size = 0L
    while (true) {
        val n = input.read(buffer)
        if (n < 0) break
        if (n == 0 || n.toLong() > maximum - size) throw IOException("The stream made no progress or exceeded its expected size.")
        output?.write(buffer, 0, n)
        digest.update(buffer, 0, n)
        size = Math.addExact(size, n.toLong())
    }
    return WholeFingerprint(size, digest.digest().toList())
}

internal interface ReplacementFolder<I : Any> {
    /** Includes directories and hidden names: they are collisions too. */
    fun entries(): List<ReplacementItem<I>>
    fun create(name: String): I?
    /** Open source, copy to the new document only, and successfully close before returning. */
    fun fill(id: I): WholeFingerprint
    fun measure(id: I): WholeFingerprint
    fun rename(id: I, name: String): I?
    fun delete(id: I): Boolean
}

internal class ReplacementRefused(message: String, val recoveryName: String? = null) : IOException(message)

/**
 * SAF has no generic atomic replace-if-version-matches operation. Keep the original whole under a
 * fresh recovery name until the new document is complete, placed and read back. Unknown leftovers
 * are NOT ours: refuse rather than guessing which .replaced holds the only copy. A provider that
 * cannot safely rename is refused; there is no fallback that truncates the existing destination.
 */
internal object SystemFolderReplacement {
    private fun <I : Any> pending(entries: List<ReplacementItem<I>>, name: String): ReplacementItem<I>? {
        val bases = listOf(name, ".$name")
        val matches = entries.filter { entry ->
            bases.any { base ->
                entry.name.equals("$base.partial", ignoreCase = true) ||
                    entry.name.equals("$base.replaced", ignoreCase = true) ||
                    entry.name.startsWith("$base.menrva-recovery-", ignoreCase = true)
            }
        }
        // When a crash left both old and new bodies, point first to the possible original,
        // not to the incompletely written new document. Still do not infer ownership.
        return matches.firstOrNull { it.name.endsWith(".replaced", ignoreCase = true) } ?: matches.firstOrNull()
    }

    private fun <I : Any> at(entries: List<ReplacementItem<I>>, name: String): ReplacementItem<I>? {
        val matches = entries.filter { it.name.equals(name, ignoreCase = true) }
        if (matches.isEmpty()) return null
        val item = matches.singleOrNull()
        if (item == null || item.name != name || !item.file || entries.count { it.id == item.id } != 1) {
            throw ReplacementRefused("An ambiguous, differently cased or non-file destination is already there.")
        }
        return item
    }

    fun <I : Any> put(folder: ReplacementFolder<I>, name: String, hidden: Boolean, token: String): ReplacementItem<I> {
        // The production caller supplies a newly generated UUID. This token is not a persistent
        // ownership proof: a later call seeing any old marker must not delete or adopt it.
        val base = (if (hidden) "." else "") + "$name.menrva-recovery-$token"
        val partialName = "$base.partial"
        val asideName = "$base.replaced"
        val before = folder.entries()
        pending(before, name)?.let {
            throw ReplacementRefused("An earlier replacement needs attention.", it.name)
        }
        val original = at(before, name)
        if (original != null && !original.canRename) {
            throw ReplacementRefused("The provider cannot rename the existing file safely.")
        }

        // Recheck both names before any rename. A provider may return a new document ID on rename;
        // accept only that returned ID at the exact expected name and no former unrelated ID.
        fun renameExact(item: ReplacementItem<I>, to: String): ReplacementItem<I> {
            val old = folder.entries()
            if (at(old, item.name) != item || at(old, to) != null || !item.canRename) {
                throw ReplacementRefused("The file or destination changed before rename.")
            }
            val renamed = folder.rename(item.id, to) ?: throw ReplacementRefused("The provider did not rename the file.")
            val after = folder.entries()
            val actual = at(after, to) ?: throw ReplacementRefused("The renamed file cannot be verified.")
            if (actual.id != renamed || old.any { it.id == renamed && it.id != item.id }) {
                throw ReplacementRefused("The provider returned a different document.")
            }
            return actual
        }

        val originalBytes = original?.let { folder.measure(it.id) }
        var stageId: I? = null
        var aside: ReplacementItem<I>? = null
        var movingOriginal = false
        try {
            val creating = folder.entries()
            pending(creating, name)?.let { throw ReplacementRefused("An earlier replacement needs attention.", it.name) }
            if (at(creating, name) != original) throw ReplacementRefused("The original changed before creation.")
            val created = folder.create(partialName) ?: throw ReplacementRefused("The new copy could not be created.")
            // Never write to an ID that was present before creation, even if the provider says it
            // has a new name. Unexpected provider normalization is refused without deleting it.
            val stage = at(folder.entries(), partialName)
            if (stage == null || stage.id != created || creating.any { it.id == created }) {
                throw ReplacementRefused("The provider did not create the exact new temporary file.")
            }
            stageId = created
            if (!stage.canRename) throw ReplacementRefused("The provider cannot publish a complete new file.")
            val copied = folder.fill(created)
            val filled = at(folder.entries(), partialName)
            if (filled == null || filled.id != created || !filled.canRename || folder.measure(created) != copied) {
                throw ReplacementRefused("The new file did not read back as the complete source.")
            }
            val live = at(folder.entries(), name)
            if (live != original || (original != null && folder.measure(original.id) != originalBytes)) {
                throw ReplacementRefused("The original changed during the copy; it was left in place.")
            }
            if (original != null) {
                movingOriginal = true
                val moved = renameExact(original, asideName)
                aside = moved
                if (folder.measure(moved.id) != originalBytes) {
                    throw ReplacementRefused("The original's recovery copy cannot be verified.", moved.name)
                }
            }
            val placed = renameExact(filled, name)
            if (folder.measure(placed.id) != copied) {
                // Do not delete an uncertain published destination. The old file is still recoverable.
                throw ReplacementRefused("The published file did not read back as the complete source.", aside?.name)
            }
            val now = folder.entries()
            if (at(now, name) != placed) throw ReplacementRefused("The published file changed.", aside?.name)
            aside?.let { old ->
                // Only THIS transaction's returned recovery ID is eligible for removal, only once
                // the complete new file is at the right name. A changed recovery copy is preserved.
                if (at(now, old.name) != old || folder.measure(old.id) != originalBytes) {
                    throw ReplacementRefused("The original recovery copy changed.", old.name)
                }
                val retire = folder.entries()
                if (at(retire, name) != placed || at(retire, old.name) != old || !folder.delete(old.id)) {
                    throw ReplacementRefused("The verified original recovery copy could not be retired.", old.name)
                }
            }
            return placed
        } catch (failure: Exception) {
            // Restore only the exact original recovery ID from THIS attempt and only while its
            // original name is empty. In particular, a provider may have renamed just before
            // throwing/revocation: never overwrite that unknown/new destination or remove its backup.
            val restored = aside?.let { old ->
                runCatching {
                    val now = folder.entries()
                    if (at(now, name) == null && at(now, old.name) == old && folder.measure(old.id) == originalBytes) {
                        renameExact(old, name)
                        true
                    } else false
                }.getOrDefault(false)
            } ?: false
            stageId?.let { id ->
                runCatching {
                    val pendingStage = at(folder.entries(), partialName)
                    if (pendingStage?.id == id) folder.delete(id)
                }
            }
            if (movingOriginal && !restored && failure is ReplacementRefused && failure.recoveryName == null) {
                // We may not know whether a failed provider rename actually took effect.
                // Report the potential recovery name; never claim the original vanished.
                throw ReplacementRefused(failure.message ?: "Replacement failed.", aside?.name ?: asideName).apply { initCause(failure) }
            }
            throw failure
        }
    }
}
