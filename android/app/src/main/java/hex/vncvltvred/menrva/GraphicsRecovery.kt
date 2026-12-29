package hex.vncvltvred.menrva

import android.content.Context
import android.os.Build
import hex.vncvltvred.menrva.core.androidGpuCompatibilityRecommended
import hex.vncvltvred.menrva.core.configureAndroidGpuCompatibility
import hex.vncvltvred.menrva.core.configureAndroidGpuRecovery
import java.io.File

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
    val conservativeCompute: Boolean = false,
) {
    /** Backend index history, learned memory limits and compiled pipelines belong to one profile. */
    val recordDirectory: String?
        get() = if (conservativeCompute) "gpu-recovery-compat-${backend.key}" else backend.recordDirectory

    /** Warm-up affects when, not which renderer or pipeline cache is used. */
    val historyKey: String
        get() = if (conservativeCompute) "compat-${backend.key}" else backend.key

    fun recordFolder(filesDir: File): File = recordDirectory?.let { File(filesDir, it) } ?: filesDir

    companion object {
        fun decode(backend: Any?, deferWarmup: Any?, conservativeCompute: Any? = null) =
            RecoveryConfig(RecoveryBackend.decode(backend), deferWarmup == true, conservativeCompute == true)
    }
}

/** An installation's legacy record keeps its old all-history behavior until a profile changes. */
internal data class RecoveryHistory(val after: Long, val before: Long) {
    val allHistory: Boolean get() = this == ALL

    companion object {
        val ALL = RecoveryHistory(Long.MIN_VALUE, Long.MAX_VALUE)
        val NONE = RecoveryHistory(Long.MAX_VALUE, Long.MIN_VALUE)
    }
}

/** Persist only the activation boundary, not exit records or user data. */
internal data class RecoveryActivation(val profile: String, val after: Long, val needsWrite: Boolean) {
    fun history(now: Long, persisted: Boolean): RecoveryHistory = when {
        !persisted || now <= 0 -> RecoveryHistory.NONE
        after == LEGACY_ALL -> RecoveryHistory.ALL
        after > 0 && now > after -> RecoveryHistory(after, now)
        else -> RecoveryHistory.NONE
    }

    fun persistHistory(now: Long, commit: (String, Long) -> Boolean): RecoveryHistory =
        history(now, !needsWrite || runCatching { commit(profile, after) }.getOrDefault(false))

    companion object {
        private const val LEGACY_ALL = -1L

        fun choose(
            selected: RecoveryConfig,
            previousProfile: Any?,
            previousAfter: Any?,
            metadataPresent: Boolean,
            compatibilitySettingPresent: Boolean,
            now: Long,
        ): RecoveryActivation {
            val key = selected.historyKey
            val prior = previousAfter as? Long
            if (previousProfile == key && prior != null &&
                (prior > 0 || (prior == LEGACY_ALL && !selected.conservativeCompute)) && now > 0
            ) {
                // If the wall clock moved backwards, history() returns no attributable runs.
                return RecoveryActivation(key, prior, needsWrite = false)
            }
            // An existing standard installation can keep the pre-profile rule. Once this build
            // has saved any recovery choice or tracked a profile, missing/corrupt metadata is
            // ambiguous: admit only runs from the next clean activation boundary.
            val legacy = !metadataPresent && !compatibilitySettingPresent && !selected.conservativeCompute
            return RecoveryActivation(
                key,
                if (legacy && now > 0) LEGACY_ALL else now.coerceAtLeast(0),
                needsWrite = true,
            )
        }
    }
}

/** Recovery changes apply only on a fresh process; never replace a live renderer. */
internal object GraphicsRecovery {
    private const val PREFS = "graphics-recovery"
    private const val BACKEND = "backend"
    private const val DEFER_WARMUP = "defer-warmup"
    private const val CONSERVATIVE_COMPUTE = "conservative-compute"
    private const val HISTORY_PROFILE = "history-profile"
    private const val HISTORY_AFTER = "history-after"

    @Volatile
    var active = RecoveryConfig()
        private set

    @Volatile
    var activeHistory = RecoveryHistory.NONE
        private set

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun config(stored: Map<String, *>) =
        RecoveryConfig.decode(stored[BACKEND], stored[DEFER_WARMUP], stored[CONSERVATIVE_COMPUTE])

    fun read(context: Context): RecoveryConfig = config(prefs(context).all)

    fun startProcess(context: Context) {
        val preferences = prefs(context)
        val stored = preferences.all
        val selected = config(stored)
        val now = System.currentTimeMillis()
        val activation = RecoveryActivation.choose(
            selected, stored[HISTORY_PROFILE], stored[HISTORY_AFTER],
            stored.containsKey(HISTORY_PROFILE) || stored.containsKey(HISTORY_AFTER),
            stored.containsKey(CONSERVATIVE_COMPUTE), now,
        )
        // Persist the profile boundary before any device attempt. On a write failure do not
        // assign historical crashes to this profile; neither the selected backend nor its cache
        // directory changes, and the old records are left alone.
        val history = activation.persistHistory(now) { profile, after ->
            preferences.edit().putString(HISTORY_PROFILE, profile).putLong(HISTORY_AFTER, after).commit()
        }
        check(configureAndroidGpuRecovery(selected.backend.nativeMode)) {
            "Graphics recovery backend was configured after GPU selection"
        }
        check(configureAndroidGpuCompatibility(selected.conservativeCompute)) {
            "Graphics compatibility was configured after GPU selection" // i18n: literal — startup invariant.
        }
        activeHistory = history
        active = selected
    }

    /** The software-only screen can inspect its ordinary profile's record without a GPU query. */
    fun recommendCompatibility(context: Context, backend: RecoveryBackend): Boolean = runCatching {
        val folder = RecoveryConfig(backend = backend).recordFolder(context.filesDir)
        androidGpuCompatibilityRecommended(folder.path, Build.FINGERPRINT, System.currentTimeMillis())
    }.getOrDefault(false)

    /** Write the three choices together; this never deletes or moves artwork or GPU records. */
    fun save(context: Context, config: RecoveryConfig): Boolean = runCatching {
        prefs(context).edit().putString(BACKEND, config.backend.key)
            .putBoolean(DEFER_WARMUP, config.deferWarmup)
            .putBoolean(CONSERVATIVE_COMPUTE, config.conservativeCompute).commit()
    }.getOrDefault(false)
}
