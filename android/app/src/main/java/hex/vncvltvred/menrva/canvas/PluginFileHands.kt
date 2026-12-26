package hex.vncvltvred.menrva.canvas

import android.content.Context
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.system.Os
import android.system.OsConstants
import android.system.StructStat
import hex.vncvltvred.menrva.AppLog
import hex.vncvltvred.menrva.core.PickedFile
import hex.vncvltvred.menrva.core.Plugins
import java.io.File
import java.io.InputStream
import java.io.OutputStream

/**
 * Hands plugins the files picked for them and saves theirs where the person chose, for both interfaces:
 * each streamed through a file of the app's cache, never held whole, a big photo made smaller as it is
 * read where the plugin asked for that. Not from the main thread.
 */
class PluginFileHands(private val app: Context, private val plugins: Plugins) {
    /** [ask] answered with what was picked at [uris] (none: cancelled). */
    fun answer(ask: PluginFileAsk, uris: List<Uri>) {
        when (ask) {
            is PluginFileAsk.Save -> {
                val saved = uris.firstOrNull()?.let { save(ask.plugin, File(ask.path), it) } == true
                runCatching { plugins.fileSaved(ask.plugin, ask.request, saved) }.onFailure { AppLog.e(TAG, "telling a plugin its file was saved", it) }
            }
            is PluginFileAsk.Pick -> {
                val dir = File(app.cacheDir, "plugin-picks/${ask.request}-${System.nanoTime()}").apply { mkdirs() }
                try {
                    val most = ask.pick.mostSide?.toInt()
                    val files = uris.mapIndexedNotNull { i, uri -> handed(uri, File(dir, "$i"), most) }
                    plugins.filesPicked(ask.plugin, ask.request, files)
                } catch (e: Exception) {
                    AppLog.e(TAG, "handing picked files to a plugin", e)
                } finally {
                    dir.deleteRecursively()
                }
            }
        }
    }

    /** The pictures on the clipboard (files.pick from the clipboard); none if it holds none. */
    fun clipboardPictures(): List<Uri> {
        val clip = runCatching { app.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip }.getOrNull() ?: return emptyList()
        val uris = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
        return uris.filter { uri -> runCatching { app.contentResolver.getType(uri) }.getOrNull()?.startsWith("image/") != false }
    }

    /** What is at [uri] in the cache file [to], a picture at most [most] pixels on its longer side; null if it can't be read. */
    private fun handed(uri: Uri, to: File, most: Int?): PickedFile? {
        val open = { app.contentResolver.openInputStream(uri) }
        val size = most?.let { side -> runCatching { madeSmaller(side, open, to) }.onFailure { AppLog.e(TAG, "making a picked picture smaller", it) }.getOrNull() }
        val there = size != null || runCatching { open()?.use { input -> to.outputStream().use { copyUpTo(input, it) } } }
            .onFailure { AppLog.e(TAG, "reading a file picked for a plugin", it) }.getOrNull() == true
        if (!there) {
            AppLog.w(TAG, "a file picked for a plugin wasn't handed to it: unreadable or over ${MOST_BYTES shr 20} MB")
            return null
        }
        return PickedFile(PluginFilePicks.shownName(shownName(uri)), to.path, (size?.first ?: 0).toUInt(), (size?.second ?: 0).toUInt())
    }

    private fun shownName(uri: Uri): String? = runCatching {
        app.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
    }.getOrNull()

    /** Save only to a freshly created, identifiable document. There is no safe generic
     * transactional overwrite of an arbitrary provider URI; never use "w", "wt" or "rwt". */
    private fun save(plugin: String, from: File, to: Uri): Boolean = runCatching {
        val root = File(app.filesDir, "plugins").canonicalFile
        val owner = File(root, plugin).canonicalFile
        val data = File(owner, "data").canonicalFile
        val source = from.canonicalFile
        require(owner.parentFile == root && data.parentFile == owner &&
            source != data && source.toPath().startsWith(data.toPath())) { "source is not the plugin's own file" }

        val cache = File(app.cacheDir, "plugin-saves")
        require(cache.isDirectory || cache.mkdirs()) { "private staging folder is unavailable" }
        val staged = File.createTempFile("save-", ".tmp", cache)
        try {
            PluginFileSave.transfer(
                stage = staged,
                openSource = { localRead(source) },
                sourceNow = { fileStamp(Os.stat(source.path)) },
                stageNow = { fileStamp(Os.stat(staged.path)) },
                openStage = { localRead(staged) },
                describe = { describeSave(to) },
                openRead = {
                    saveProvider(to)?.let { p ->
                        app.contentResolver.openFileDescriptor(to, "r")?.let { DocumentRead(it, !p.system) }
                    }
                },
                openWrite = {
                    saveProvider(to)?.let { p ->
                        app.contentResolver.openFileDescriptor(to, "rw")?.let { DocumentWrite(it, !p.system) }
                    }
                },
            )
            true
        } finally {
            if (!staged.delete()) AppLog.w(TAG, "a private plugin save stage could not be cleared")
        }
    }.onFailure { AppLog.e(TAG, "saving a plugin's file (verification failed; a new destination may be incomplete)", it) }.getOrDefault(false)

    private data class SaveProvider(val identity: String, val system: Boolean)

    private fun saveProvider(uri: Uri): SaveProvider? {
        if (uri.scheme != android.content.ContentResolver.SCHEME_CONTENT || !DocumentsContract.isDocumentUri(app, uri)) return null
        val authority = uri.authority?.takeIf { it.isNotBlank() } ?: return null
        val provider = app.packageManager.resolveContentProvider(authority, 0) ?: return null
        val application = provider.applicationInfo ?: return null
        if (application.uid == app.applicationInfo.uid) return null
        val system = application.flags and (ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) != 0
        return SaveProvider("${provider.packageName}/${application.uid}/$system", system)
    }

    /** Compare the provider's exact opaque document ID, not a display name or URI spelling. A
     * nullable size, non-document URI, ambiguous response or own-UID source is not admissible. */
    private fun describeSave(uri: Uri): PluginFileSave.Document? {
        val provider = saveProvider(uri) ?: return null
        val authority = uri.authority ?: return null
        val id = DocumentsContract.getDocumentId(uri).takeIf { it.isNotBlank() } ?: return null
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_SIZE, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS)
        return app.contentResolver.query(uri, columns, null, null, null)?.use { c ->
            if (c.extras.getBoolean(DocumentsContract.EXTRA_LOADING, false) || !c.moveToFirst() || c.count != 1) return@use null
            val idColumn = c.getColumnIndex(Document.COLUMN_DOCUMENT_ID)
            val sizeColumn = c.getColumnIndex(Document.COLUMN_SIZE)
            val mimeColumn = c.getColumnIndex(Document.COLUMN_MIME_TYPE)
            val flagsColumn = c.getColumnIndex(Document.COLUMN_FLAGS)
            if (listOf(idColumn, sizeColumn, mimeColumn, flagsColumn).any { it < 0 || c.isNull(it) } ||
                c.getString(idColumn) != id || c.getString(mimeColumn).isNullOrBlank() ||
                c.getString(mimeColumn) == Document.MIME_TYPE_DIR) return@use null
            val flags = c.getInt(flagsColumn)
            if (flags and (Document.FLAG_VIRTUAL_DOCUMENT or Document.FLAG_PARTIAL) != 0) return@use null
            PluginFileSave.Document(authority, id, provider.identity, c.getLong(sizeColumn), flags and Document.FLAG_SUPPORTS_WRITE != 0)
        }
    }

    private fun localRead(file: File): PluginFileSave.Reader {
        val input = file.inputStream()
        return object : PluginFileSave.Reader {
            override fun stamp() = fileStamp(Os.fstat(input.fd))
            override fun rewind() { input.channel.position(0) }
            override fun read(bytes: ByteArray) = input.read(bytes)
            override fun close() = input.close()
        }
    }

    private open class DocumentRead(
        private val descriptor: ParcelFileDescriptor,
        private val requirePathWitness: Boolean,
    ) : PluginFileSave.Reader {
        protected val fd get() = descriptor.fileDescriptor
        override fun stamp(): PluginFileSave.Stamp {
            val current = fileStamp(Os.fstat(fd))
            // A third-party provider can supply a seekable proxy whose kernel descriptor does
            // not identify the backing document. Require an independently stat-able pathname
            // instead of treating its advertised document ID or a synthetic fd as proof.
            if (requirePathWitness) {
                val path = Os.readlink("/proc/self/fd/${descriptor.fd}")
                if (!path.startsWith("/") || fileStamp(Os.stat(path)) != current || !current.known) {
                    throw java.io.IOException("third-party document has no independently verifiable backing file")
                }
            }
            return current
        }
        override fun rewind() {
            if (Os.lseek(fd, 0L, OsConstants.SEEK_SET) != 0L) throw java.io.IOException("document cannot seek to start")
        }
        override fun read(bytes: ByteArray) = Os.read(fd, bytes, 0, bytes.size).let { if (it == 0) -1 else it }
        override fun close() {
            try { descriptor.checkError() } finally { descriptor.close() }
        }
    }

    private class DocumentWrite(descriptor: ParcelFileDescriptor, requirePathWitness: Boolean) :
        DocumentRead(descriptor, requirePathWitness), PluginFileSave.Writer {
        override fun write(bytes: ByteArray, offset: Int, count: Int) = Os.write(fd, bytes, offset, count)
        override fun sync() { Os.fsync(fd) }
    }

    companion object {
        private const val TAG = "ProCraft"

        private fun fileStamp(stat: StructStat) = PluginFileSave.Stamp(
            stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime, stat.st_ctime, OsConstants.S_ISREG(stat.st_mode),
        )

        /** The most bytes of a picked file handed to a plugin (the core's MOST_PICKED_BYTES, plugins/v2.rs). */
        const val MOST_BYTES = 1L shl 30

        /** [input] copied to [out], false if it holds more than [most] bytes. */
        fun copyUpTo(input: InputStream, out: OutputStream, most: Long = MOST_BYTES): Boolean {
            val buffer = ByteArray(64 * 1024)
            var copied = 0L
            while (true) {
                val n = input.read(buffer)
                if (n < 0) return true
                copied += n
                if (copied > most) return false
                out.write(buffer, 0, n)
            }
        }

        /** The kinds of picture the core reads itself; any other is handed over as one of them. */
        private val READ = setOf("image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp", "image/x-ms-bmp")

        /**
         * The picture [open] gives written to [to] with its longer side [most] pixels at most, upright and in
         * sRGB (a JPEG, or a PNG where it is see-through): its size as it was. Null for one no bigger that the
         * core reads as it is, or that isn't a picture.
         */
        internal fun madeSmaller(most: Int, open: () -> InputStream?, to: File): Pair<Int, Int>? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            open()?.use { BitmapFactory.decodeStream(it, null, bounds) }
            val (w, h) = bounds.outWidth to bounds.outHeight
            if (w <= 0 || h <= 0) return null
            if (maxOf(w, h) <= most && bounds.outMimeType in READ) return null
            val turn = pictureTurn(open)
            val options = BitmapFactory.Options().apply {
                inSampleSize = pictureSample(w, h, most)
                inPreferredConfig = Bitmap.Config.ARGB_8888
                inPreferredColorSpace = android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB)
            }
            val read = open()?.use { BitmapFactory.decodeStream(it, null, options) } ?: return null
            val shrink = minOf(1f, most.toFloat() / maxOf(read.width, read.height))
            val upright = android.graphics.Matrix().apply {
                postScale(shrink, shrink)
                postConcat(turned(turn))
            }
            val made = if (upright.isIdentity) read else Bitmap.createBitmap(read, 0, 0, read.width, read.height, upright, true)
            to.outputStream().use { out ->
                if (made.hasAlpha()) made.compress(Bitmap.CompressFormat.PNG, 100, out) else made.compress(Bitmap.CompressFormat.JPEG, 92, out)
            }
            if (made !== read) read.recycle()
            made.recycle()
            return uprightSize(w, h, turn)
        }
    }
}
