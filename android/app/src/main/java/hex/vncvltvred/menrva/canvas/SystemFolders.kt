package hex.vncvltvred.menrva.canvas

import hex.vncvltvred.menrva.tr
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import hex.vncvltvred.menrva.core.FolderAccess
import hex.vncvltvred.menrva.core.FolderEntry
import hex.vncvltvred.menrva.core.FolderException
import java.io.File
import java.io.IOException
import java.util.UUID

/**
 * The folders picked with the system's folder picker (a document tree, its permission kept), as the
 * core reaches them for plugins' folders: their files listed, a file written in whole, renamed or read
 * out whole. Nothing here takes a file of the person's away; what goes where is the core's
 * (crates/core folders.rs). A folder whose permission was taken back, or that is gone, is
 * [FolderException.Unreachable].
 */
class SystemFolders(context: Context) : FolderAccess {
    private val resolver: ContentResolver = context.applicationContext.contentResolver

    /** A file of the folder: its document, name, size and when it last changed. */
    private class Child(val uri: Uri, val name: String, val size: Long, val modified: Long, val flags: Int, val mime: String?)

    @Synchronized
    override fun list(location: String): List<FolderEntry> =
        reaching(location) { tree -> children(tree).filter { listed(it.name) }.map { FolderEntry(it.name, it.size.coerceAtLeast(0).toULong(), it.modified) } }

    @Synchronized
    override fun writeWhole(location: String, name: String, from: String): FolderEntry = reaching(location) { tree ->
        if (!plainName(name) || !listed(name)) throw FolderException.Failed(tr("{0} isn't a file's name", name))
        val parent = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        // A provider may return a document URI without its tree segment or a new document ID.
        // Canonicalize only the same provider's exact document ID; the fresh child listing
        // must still prove this ID at the requested name.
        fun childUri(uri: Uri?): Uri? {
            if (uri == null || uri.authority != tree.authority) return null
            return DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getDocumentId(uri))
        }
        val port = object : ReplacementFolder<Uri> {
            override fun entries() = children(tree, includeDirectories = true).map {
                ReplacementItem(it.uri, it.name, it.size, it.modified,
                    it.mime != null && it.mime != Document.MIME_TYPE_DIR,
                    it.flags and Document.FLAG_SUPPORTS_RENAME != 0)
            }
            override fun create(name: String): Uri? =
                childUri(DocumentsContract.createDocument(resolver, parent, "application/octet-stream", name))
            override fun fill(id: Uri): WholeFingerprint {
                val source = File(from)
                if (!source.isFile) throw IOException(tr("{0} couldn't be read", name))
                val expected = source.length()
                // The source is opened before even the NEW temporary document's descriptor.
                // Null source/output, short copy or close failure is never a successful write.
                val copied = source.inputStream().use { input ->
                    val fd = resolver.openFileDescriptor(id, "w") ?: throw IOException(tr("{0} couldn't be written", name))
                    ParcelFileDescriptor.AutoCloseOutputStream(fd).use { out ->
                        fingerprint(input, out, expected).also {
                            out.flush()
                            // Some providers use pipes; a real durable sync isn't always available.
                            runCatching { out.fd.sync() }
                        }
                    }
                }
                if (copied.bytes != expected || source.length() != expected) throw IOException(tr("{0} couldn't be written", name))
                return copied
            }
            override fun measure(id: Uri): WholeFingerprint =
                (resolver.openInputStream(id) ?: throw IOException(tr("{0} couldn't be read", name))).use { fingerprint(it) }
            override fun rename(id: Uri, name: String): Uri? = childUri(DocumentsContract.renameDocument(resolver, id, name))
            override fun delete(id: Uri): Boolean = DocumentsContract.deleteDocument(resolver, id)
        }
        try {
            val placed = SystemFolderReplacement.put(port, name, keepsHidden(tree.authority), UUID.randomUUID().toString())
            FolderEntry(placed.name, placed.size.coerceAtLeast(0).toULong(), placed.modified)
        } catch (e: ReplacementRefused) {
            val recovery = e.recoveryName
            throw FolderException.Failed(if (recovery != null)
                tr("A replacement may have left {0}. Preserve recovery files and inspect the destination before trying again.", recovery)
            else tr("{0} couldn't be kept", name) + ": " + (e.message ?: ""))
        }
    }

    @Synchronized
    override fun readWhole(location: String, name: String, to: String): Unit = reaching(location) { tree ->
        val child = children(tree).firstOrNull { it.name == name } ?: throw FolderException.Failed(tr("{0} isn't there", name))
        val target = File(to)
        val beside = File(target.parentFile, ".${target.name}.partial")
        try {
            (resolver.openInputStream(child.uri) ?: throw FolderException.Failed(tr("{0} couldn't be read", name))).use { input ->
                beside.outputStream().use { input.copyTo(it, 1 shl 16) }
            }
            if (!beside.renameTo(target)) {
                target.delete()
                if (!beside.renameTo(target)) throw FolderException.Failed(tr("{0} couldn't be kept", name))
            }
        } catch (e: Exception) {
            beside.delete()
            throw failed(e)
        }
    }

    @Synchronized
    override fun rename(location: String, from: String, to: String): FolderEntry = reaching(location) { tree ->
        if (!plainName(from) || !plainName(to)) throw FolderException.Failed(tr("{0} isn't a file's name", to))
        val before = children(tree)
        val child = before.firstOrNull { it.name == from } ?: throw FolderException.Failed(tr("{0} isn't there", from))
        // never over a file there (names alike but for case are one, as most folders take them)
        if (renameTaken(before.map { it.name }, from, to)) throw FolderException.Failed(tr("{0} is there already", to))
        if (child.flags and Document.FLAG_SUPPORTS_RENAME == 0) throw FolderException.Failed(tr("the folder can't rename {0}", from))
        val renamed = DocumentsContract.renameDocument(resolver, child.uri, to) ?: throw FolderException.Failed(tr("{0} couldn't be renamed", from))
        // (the provider names it, perhaps not quite as asked: the file as it is now)
        children(tree).firstOrNull { it.uri == renamed }?.let { FolderEntry(it.name, it.size.coerceAtLeast(0).toULong(), it.modified) }
            ?: children(tree).firstOrNull { it.name == to }?.let { FolderEntry(it.name, it.size.coerceAtLeast(0).toULong(), it.modified) }
            ?: throw FolderException.Failed(tr("{0} wasn't found once renamed", to))
    }

    /** The files directly in the folder; the writer also sees directory-name collisions. */
    private fun children(tree: Uri, includeDirectories: Boolean = false): List<Child> {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS)
        val found = mutableListOf<Child>()
        (resolver.query(children, columns, null, null, null) ?: throw FolderException.Unreachable(tr("the folder can't be read"))).use { c ->
            // A cloud provider can return a partial listing while loading. Such a listing cannot
            // prove a destination is unoccupied or an existing recovery identity is still unique.
            if (includeDirectories && c.extras.getBoolean(DocumentsContract.EXTRA_LOADING, false)) {
                throw FolderException.Failed(tr("the folder can't be read"))
            }
            while (c.moveToNext()) {
                val id = c.getString(0)
                val name = c.getString(1)
                if (id == null || name == null) {
                    if (includeDirectories) throw FolderException.Failed(tr("the folder can't be read"))
                    continue
                }
                val mime = c.getString(4)
                if (!includeDirectories && mime == Document.MIME_TYPE_DIR) continue
                found += Child(DocumentsContract.buildDocumentUriUsingTree(tree, id), name, if (c.isNull(2)) 0 else c.getLong(2), if (c.isNull(3)) 0 else c.getLong(3), if (c.isNull(5)) 0 else c.getInt(5), mime)
            }
        }
        return found
    }

    /** [work] on the folder at [location] while the app may still reach it; a folder it can't is unreachable, anything else failed. */
    private fun <T> reaching(location: String, work: (Uri) -> T): T {
        val tree = runCatching { Uri.parse(location) }.getOrNull() ?: throw FolderException.Unreachable(tr("{0} isn't a folder", location))
        val kept = resolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission && it.isWritePermission }
        if (!kept) throw FolderException.Unreachable(tr("the app's permission to the folder was taken back"))
        return try {
            work(tree)
        } catch (e: FolderException) {
            throw e
        } catch (e: SecurityException) {
            throw FolderException.Unreachable(e.message ?: tr("the folder's permission"))
        } catch (e: IllegalArgumentException) {
            throw FolderException.Unreachable(e.message ?: tr("the folder is gone"))
        } catch (e: java.io.FileNotFoundException) {
            throw FolderException.Unreachable(e.message ?: tr("the folder is gone"))
        } catch (e: Exception) {
            throw failed(e)
        }
    }

    private fun failed(e: Exception): FolderException = e as? FolderException ?: FolderException.Failed(e.message ?: e.javaClass.simpleName)

    companion object {
        /** The permission the app keeps to a folder picked with the system's picker. */
        const val KEPT = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION

        /** Legacy marker names, retained for recognition and recovery of interrupted old versions. */
        fun partialName(name: String, hidden: Boolean = true) = if (hidden) ".$name$PARTIAL" else "$name$PARTIAL"

        /** Legacy original-recovery marker. New writes reserve a unique name, never adopt this. */
        fun asideName(name: String, hidden: Boolean = true) = if (hidden) ".$name$ASIDE" else "$name$ASIDE"

        /** What the names of a file being written or replaced end with (see [partialName], [asideName]). */
        private const val PARTIAL = ".partial"
        private const val ASIDE = ".replaced"

        /**
         * The providers whose folders' files are the media store's items: the system's Downloads,
         * where a folder picked there and its files are the media store's (`msf:` documents). The
         * media store keeps no hidden file (a name starting with a dot): a document made there under
         * such a name went from under the write as it was closed or put in place ("No item at
         * content://media/..."), so a storage folder in Downloads kept some saves and refused others.
         */
        private val MEDIA_STORE = setOf("com.android.providers.downloads.documents", "com.android.providers.media.documents")

        /** Whether the folders of the provider [authority] keep hidden files: all but the media store's (see [MEDIA_STORE]). */
        fun keepsHidden(authority: String?) = authority == null || authority !in MEDIA_STORE

        /** Whether a file named [name] is listed: hidden files aren't, nor the app's own being written or replaced. */
        fun listed(name: String) = name.isNotEmpty() && !name.startsWith(".") && !name.endsWith(PARTIAL) && !name.endsWith(ASIDE)

        /** Whether [name] is one file's name in a folder: nothing that reaches out of it. */
        fun plainName(name: String) = name.isNotEmpty() && name != "." && name != ".." && name.none { it == '/' || it == '\\' || it == '\u0000' }

        /** Whether renaming [from] to [to] in a folder holding [names] would go over another file (names alike but for case being one). */
        fun renameTaken(names: List<String>, from: String, to: String) = names.any { it != from && it.equals(to, ignoreCase = true) }

        /** The name a picked folder shows by: its own, as the system gives it. */
        fun shownName(context: Context, tree: Uri): String? = runCatching {
            val doc = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
            context.contentResolver.query(doc, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        }.getOrNull()
    }
}
