package hex.vncvltvred.menrva

import android.app.Application
import android.os.Bundle
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Actual Bundle transport and frozen membership; Robolectric 4.16.1's Os.stat shadow returns
 * inode zero and cannot qualify descriptor identity. DeviceSaveOwnershipSelfTest checks real
 * descriptors on Android instead.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class SaveToDeviceTest {
    private val fields = longArrayOf(8, 116, 5, 10, 23, 11, 24)

    @Test
    fun thePickerPlanRoundTripsExactMembershipMimeAndReceipt() {
        val first = checkNotNull(DeviceSaveSource.restore("/cache/export/A.png", fields))
        val second = checkNotNull(DeviceSaveSource.restore("/cache/export/B.png", fields.copyOf().apply { this[1]++ }))
        val plan = DeviceSavePlan(listOf(first, second), 3, "image/png")
        val restored = checkNotNull(DeviceSavePlan.restore(plan.toBundle()))
        assertFalse(restored.single)
        assertEquals(3, restored.requested)
        assertEquals("image/png", restored.mime)
        assertEquals(listOf("A.png", "B.png"), restored.sources.map { it.name })
        assertArrayEquals(fields, restored.sources[0].fields())
        assertEquals(117L, restored.sources[1].fields()[1])
        assertEquals(5L, restored.sources[0].bytes)
    }

    @Test
    fun restoredSingleCannotRebindToOtherSourcesOrAnUnknownReceipt() {
        val first = checkNotNull(DeviceSaveSource.restore("/cache/A.png", fields))
        val single = DeviceSavePlan(listOf(first), 1, "image/png")
        assertTrue(checkNotNull(DeviceSavePlan.restore(single.toBundle())).single)
        assertNull(DeviceSavePlan.restore(null))
        assertNull(DeviceSavePlan.restore(Bundle()))
        assertNull(DeviceSavePlan.restore(single.toBundle().apply { putStringArray("paths", arrayOf("/cache/A.png", "/cache/B.png")) }))
        assertNull(DeviceSavePlan.restore(single.toBundle().apply { putLongArray("receipts", longArrayOf(1, 0, 5, 1, 1, 1, 1)) }))
        assertNull(DeviceSavePlan.restore(single.toBundle().apply { putInt("requested", 0) }))
        assertNull(DeviceSavePlan.restore(single.toBundle().apply { putStringArray("paths", arrayOf("relative.png")) }))
    }

    @Test
    fun callersCannotMutateTheAdmittedReceiptThroughArrays() {
        val writable = fields.copyOf()
        val source = checkNotNull(DeviceSaveSource.restore("/cache/A.png", writable))
        writable[1] = 0
        source.fields()[1] = 0
        assertEquals(116L, source.fields()[1])
    }
}
