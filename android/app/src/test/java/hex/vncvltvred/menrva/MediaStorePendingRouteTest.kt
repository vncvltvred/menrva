package hex.vncvltvred.menrva

import android.app.Application
import android.content.ContentProvider
import android.content.ContentUris
import android.content.ContentValues
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import java.io.File
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** Actual resolver/descriptor adapter on a private test provider, never the person's MediaStore. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class MediaStorePendingRouteTest {
    @get:Rule val folder = TemporaryFolder()

    class TestMediaProvider : ContentProvider() {
        lateinit var file: File
        lateinit var item: Uri
        var pending = false
        var noDescriptor = false
        var losePublishResponse = false
        val events = mutableListOf<String>()
        var inserted = ContentValues()

        override fun onCreate() = true
        override fun getType(uri: Uri) = "image/png"
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
            selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null

        override fun insert(uri: Uri, values: ContentValues?): Uri {
            assertEquals(MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), uri)
            inserted = ContentValues(checkNotNull(values))
            assertEquals(1, inserted.getAsInteger(MediaStore.MediaColumns.IS_PENDING))
            pending = true
            item = ContentUris.withAppendedId(uri, 81)
            events += "insert"
            return item
        }

        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor? {
            assertEquals(item, uri)
            assertTrue(pending)
            events += "open:$mode"
            if (noDescriptor) return null
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.parseMode(mode))
        }

        override fun update(uri: Uri, values: ContentValues?, selection: String?,
            selectionArgs: Array<out String>?): Int {
            assertEquals(item, uri)
            assertEquals("${MediaStore.MediaColumns.IS_PENDING} = ?", selection)
            assertEquals(listOf("1"), selectionArgs?.toList())
            assertEquals(0, values?.getAsInteger(MediaStore.MediaColumns.IS_PENDING))
            assertTrue(pending)
            events += "publish"
            pending = false
            if (losePublishResponse) throw IllegalStateException("publish response lost")
            return 1
        }

        override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int {
            assertEquals(item, uri)
            assertEquals("${MediaStore.MediaColumns.IS_PENDING} = ?", selection)
            assertEquals(listOf("1"), selectionArgs?.toList())
            events += "delete-pending"
            if (!pending) return 0
            pending = false
            return if (file.delete()) 1 else 0
        }
    }

    @Test
    fun actualPendingUriAndDescriptorsAreUsedBeforePublishing() {
        val info = ProviderInfo().apply { authority = MediaStore.AUTHORITY }
        val provider = Robolectric.buildContentProvider(TestMediaProvider::class.java).create(info).get()
        provider.file = folder.newFile("pending.png")
        val source = folder.newFile("drawing.png").apply { writeBytes(ByteArray(67_921) { it.toByte() }) }
        val old = folder.newFile("unrelated.png").apply { writeBytes(byteArrayOf(9, 8, 7)) }
        val resolver = RuntimeEnvironment.getApplication().contentResolver
        assertTrue(insertGalleryFile(resolver, source, "image/png", "Pictures", "Menrva"))
        assertEquals(listOf("insert", "open:wt", "open:r", "publish"), provider.events)
        assertFalse(provider.pending)
        assertEquals("drawing.png", provider.inserted.getAsString(MediaStore.MediaColumns.DISPLAY_NAME))
        assertEquals("Pictures/Menrva", provider.inserted.getAsString(MediaStore.MediaColumns.RELATIVE_PATH))
        assertArrayEquals(source.readBytes(), provider.file.readBytes())
        provider.events.clear()
        provider.file = folder.newFile("failed.png")
        provider.noDescriptor = true
        assertFalse(insertGalleryFile(resolver, source, "image/png", "Pictures", "Menrva"))
        assertEquals(listOf("insert", "open:wt", "delete-pending"), provider.events)
        assertFalse(provider.file.exists())
        provider.events.clear()
        provider.file = folder.newFile("uncertain.png")
        provider.noDescriptor = false
        provider.losePublishResponse = true
        assertFalse(insertGalleryFile(resolver, source, "image/png", "Pictures", "Menrva"))
        assertEquals(listOf("insert", "open:wt", "open:r", "publish", "delete-pending"), provider.events)
        assertArrayEquals(source.readBytes(), provider.file.readBytes())
        assertArrayEquals(byteArrayOf(9, 8, 7), old.readBytes())
    }
}
