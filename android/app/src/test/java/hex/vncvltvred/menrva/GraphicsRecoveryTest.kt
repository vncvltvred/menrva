package hex.vncvltvred.menrva

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class GraphicsRecoveryTest {
    @Test fun defaultAndMalformedPreferencesKeepAutomaticWarmStart() {
        for (bad in listOf(null, "", "vulkan/gl", "../gpu-start.txt", 1, true)) {
            assertEquals(RecoveryConfig(), RecoveryConfig.decode(bad, "true"))
        }
    }

    @Test fun explicitBackendAndWarmupAreIndependentAndUseDistinctRecords() {
        for (defer in listOf(false, true)) {
            assertEquals(RecoveryConfig(RecoveryBackend.OPEN_GL, defer), RecoveryConfig.decode("gl", defer))
            assertEquals(RecoveryConfig(RecoveryBackend.VULKAN, defer), RecoveryConfig.decode("vulkan", defer))
            assertEquals(RecoveryConfig(RecoveryBackend.AUTOMATIC, defer), RecoveryConfig.decode("auto", defer))
        }
        assertEquals(null, RecoveryBackend.AUTOMATIC.recordDirectory)
        assertNotEquals(RecoveryBackend.OPEN_GL.recordDirectory, RecoveryBackend.VULKAN.recordDirectory)
        assertEquals(0u.toUByte(), RecoveryBackend.AUTOMATIC.nativeMode)
        assertEquals(1u.toUByte(), RecoveryBackend.OPEN_GL.nativeMode)
        assertEquals(2u.toUByte(), RecoveryBackend.VULKAN.nativeMode)
    }
}
