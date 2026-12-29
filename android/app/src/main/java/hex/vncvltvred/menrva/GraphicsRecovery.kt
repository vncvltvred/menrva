package hex.vncvltvred.menrva

import android.content.Context
import hex.vncvltvred.menrva.core.configureAndroidGpuRecovery

/** Stable values shared with the core, never inferred from a backend index. */
internal enum class RecoveryBackend(val key: String, val nativeMode: UByte, val recordDirectory: String?) {
    AUTOMATIC("auto", 0u, null),
    OPEN_GL("gl", 1u, "gpu-recovery-gl"),
    VULKAN("vulkan", 2u, "gpu-recovery-vulkan");

    companion object {
        fun decode(value: Any?): RecoveryBackend = entries.firstOrNull { it.key == value } ?: AUTOMATIC
    }
}

internal data class RecoveryConfig(
    val backend: RecoveryBackend = RecoveryBackend.AUTOMATIC,
    val deferWarmup: Boolean = false,
) {
    companion object {
        fun decode(backend: Any?, deferWarmup: Any?) =
            RecoveryConfig(RecoveryBackend.decode(backend), deferWarmup == true)
    }
}

/** Recovery changes apply only on a fresh process; never replace a live renderer. */
internal object GraphicsRecovery {
    private const val PREFS = "graphics-recovery"
    private const val BACKEND = "backend"
    private const val DEFER_WARMUP = "defer-warmup"

    @Volatile
    var active = RecoveryConfig()
        private set

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun read(context: Context): RecoveryConfig {
        val stored = prefs(context).all
        return RecoveryConfig.decode(stored[BACKEND], stored[DEFER_WARMUP])
    }

    fun startProcess(context: Context) {
        val selected = read(context)
        check(configureAndroidGpuRecovery(selected.backend.nativeMode)) {
            "Graphics recovery backend was configured after GPU selection"
        }
        active = selected
    }

    /** Write the two choices together; this never deletes or moves artwork or GPU records. */
    fun save(context: Context, config: RecoveryConfig): Boolean =
        prefs(context).edit().putString(BACKEND, config.backend.key)
            .putBoolean(DEFER_WARMUP, config.deferWarmup).commit()
}
