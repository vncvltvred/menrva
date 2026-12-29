package hex.vncvltvred.menrva

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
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

    @Test fun compatibilityIsOptInAndIndependentOfBackendAndWarmup() {
        val dirs = mutableSetOf<String?>()
        for (backend in RecoveryBackend.entries) {
            for (safe in listOf(false, true)) {
                val normal = RecoveryConfig(backend, false, safe)
                val deferred = RecoveryConfig(backend, true, safe)
                assertEquals(normal.historyKey, deferred.historyKey)
                assertEquals(normal.recordDirectory, deferred.recordDirectory)
                assertEquals(normal, RecoveryConfig.decode(backend.key, false, safe))
                assertEquals(deferred, RecoveryConfig.decode(backend.key, true, safe))
                assertTrue(dirs.add(normal.recordDirectory))
                assertEquals(
                    if (safe) "gpu-recovery-compat-${backend.key}" else backend.recordDirectory,
                    normal.recordDirectory,
                )
            }
        }
        assertEquals(6, dirs.size)
        for (bad in listOf(null, "", "true", 1, "compat-gl")) {
            assertFalse(RecoveryConfig.decode("vulkan", true, bad).conservativeCompute)
        }
    }

    @Test fun anExistingStandardProfileKeepsLegacyRunsUntilAProfileSwitch() {
        for (backend in RecoveryBackend.entries) {
            val standard = RecoveryConfig(backend, true)
            val first = RecoveryActivation.choose(standard, null, null, false, false, 100)
            assertTrue(first.needsWrite)
            assertEquals(RecoveryHistory.ALL, first.persistHistory(100) { key, after ->
                key == standard.historyKey && after == first.after
            })
            val same = RecoveryActivation.choose(standard.copy(deferWarmup = false), first.profile, first.after, true, true, 200)
            assertFalse(same.needsWrite)
            assertEquals(RecoveryHistory.ALL, same.persistHistory(200) { _, _ -> error("no write needed") })
            val compatible = standard.copy(conservativeCompute = true)
            val changed = RecoveryActivation.choose(compatible, first.profile, first.after, true, true, 300)
            assertTrue(changed.needsWrite)
            assertEquals(300L, changed.after)
            assertEquals(RecoveryHistory.NONE, changed.persistHistory(300) { _, _ -> true })
            val later = RecoveryActivation.choose(compatible, changed.profile, changed.after, true, true, 400)
            assertFalse(later.needsWrite)
            assertEquals(RecoveryHistory(300, 400), later.persistHistory(400) { _, _ -> false })
            val back = RecoveryActivation.choose(standard, changed.profile, changed.after, true, true, 500)
            assertTrue(back.needsWrite)
            assertEquals(500L, back.after)
            assertNotEquals(first.after, back.after)
            assertEquals(RecoveryHistory.NONE, back.persistHistory(500) { _, _ -> true })
        }
    }

    @Test fun backendChangesPartitionHistoryEvenWhileCompatibilityRemainsSelected() {
        val previous = RecoveryConfig(RecoveryBackend.VULKAN, conservativeCompute = true)
        val current = previous.copy(backend = RecoveryBackend.OPEN_GL)
        val changed = RecoveryActivation.choose(current, previous.historyKey, 50L, true, true, 100)
        assertTrue(changed.needsWrite)
        assertEquals(100L, changed.after)
        assertEquals(current.historyKey, changed.profile)
        val later = RecoveryActivation.choose(current, changed.profile, changed.after, true, true, 200)
        assertEquals(RecoveryHistory(100, 200), later.history(200, persisted = true))
        assertFalse(later.needsWrite)
    }

    @Test fun ambiguousMetadataBadClockAndFailedWritesNeverAttributeOtherProfiles() {
        val selected = RecoveryConfig(RecoveryBackend.VULKAN, conservativeCompute = true)
        for (bad in listOf(null, 1, "50", -1L, -99L, 0L)) {
            val fresh = RecoveryActivation.choose(selected, selected.historyKey, bad, true, true, 100)
            assertTrue(fresh.needsWrite)
            assertEquals(100L, fresh.after)
            assertEquals(RecoveryHistory.NONE, fresh.persistHistory(100) { _, _ -> true })
        }
        val missing = RecoveryActivation.choose(RecoveryConfig(), null, null, false, true, 100)
        assertEquals(100L, missing.after) // a new settings write, not a pre-profile installation
        val future = RecoveryActivation.choose(selected, selected.historyKey, 200L, true, true, 100)
        assertFalse(future.needsWrite)
        assertEquals(RecoveryHistory.NONE, future.persistHistory(100) { _, _ -> false })
        val backwards = RecoveryActivation.choose(selected, selected.historyKey, 1L, true, true, 0)
        assertEquals(RecoveryHistory.NONE, backwards.persistHistory(0) { _, _ -> true })
        val activation = RecoveryActivation.choose(selected, "gl", 50L, true, true, 100)
        var writes = 0
        assertEquals(RecoveryHistory.NONE, activation.persistHistory(200) { _, _ -> writes++; false })
        assertEquals(RecoveryHistory.NONE, activation.persistHistory(200) { _, _ -> writes++; error("disk unavailable") })
        assertEquals(2, writes)
        assertEquals(RecoveryHistory(100, 200), activation.persistHistory(200) { _, _ -> true })
    }
}
