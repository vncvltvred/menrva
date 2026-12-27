package hex.vncvltvred.menrva

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.core.content.FileProvider
import java.io.File
import java.nio.file.Files

/**
 * Debug-only native custody check, using entirely app-private, uniquely owned scratch files.
 * adb shell am broadcast -n hex.vncvltvred.menrva.debug/hex.vncvltvred.menrva.DeviceSaveOwnershipSelfTest
 * The same receiver can be invoked in a Mini debug installation with its application ID.
 */
class DeviceSaveOwnershipSelfTest : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext
        val pending = goAsync()
        Thread({
            try {
                run(app)
                Log.i(TAG, "passed exact source and destination custody checks")
            } catch (error: Throwable) {
                Log.e(TAG, "FAILED device save custody", error)
            } finally {
                pending.finish()
            }
        }, "device-save-check").start()
    }

    private fun run(context: Context) {
        val exports = File(context.cacheDir, "exports")
        check(exports.isDirectory || exports.mkdirs())
        val dir = Files.createTempDirectory(exports.toPath(), "device-save-check-").toFile()
        try {
            val resolver = context.contentResolver
            val authority = context.packageName + ".files"
            fun uri(file: File) = FileProvider.getUriForFile(context, authority, file)
            val bytes = ByteArray(131_077) { (it * 31).toByte() }
            val source = File(dir, "source.png").apply { writeBytes(bytes) }
            val empty = File(dir, "empty.png").apply { check(createNewFile()) }
            val old = File(dir, "existing.png").apply { writeText("existing user contents") }
            val bad = mutableListOf<Throwable>()
            val receipt = checkNotNull(DeviceSaveSource.capture(source))
            check(saveDeviceSource(resolver, receipt, { uri(empty) }, createdHere = false, failed = { bad += it }))
            check(empty.readBytes().contentEquals(bytes) && source.readBytes().contentEquals(bytes) && bad.isEmpty())
            check(!saveDeviceSource(resolver, receipt, { uri(old) }, false, { bad += it }))
            check(old.readText() == "existing user contents")
            check(!saveDeviceSource(resolver, receipt, { uri(source) }, false, { bad += it }))
            check(source.readBytes().contentEquals(bytes))

            val zero = File(dir, "zero.png").apply { check(createNewFile()) }
            val zeroReceipt = checkNotNull(DeviceSaveSource.capture(zero))
            check(!saveDeviceSource(resolver, zeroReceipt, { uri(zero) }, false, { bad += it }))
            check(zero.exists() && zero.length() == 0L)
            val zeroDestination = File(dir, "zero-copy").apply { check(createNewFile()) }
            check(saveDeviceSource(resolver, zeroReceipt, { uri(zeroDestination) }, false, { bad += it }))

            // The original picker membership survives a rotation; an identically sized export
            // now at its old path is not the source of the old result.
            val oldPlan = DeviceSavePlan.capture(listOf(source, old), "image/png")
            val serialized = oldPlan.toBundle()
            val retained = File(dir, "retained.png")
            check(source.renameTo(retained))
            val replacement = ByteArray(bytes.size) { 97 }
            source.writeBytes(replacement)
            val restored = checkNotNull(DeviceSavePlan.restore(serialized))
            check(!restored.single && restored.sources.map { it.name } == listOf("source.png", "existing.png"))
            val available = restored.stillAvailable()
            check(available.sources.map { it.name } == listOf("existing.png") && available.requested == 2)
            var chosen = 0
            check(!saveDeviceSource(resolver, restored.sources.first(), { chosen++; uri(zeroDestination) }, false, { bad += it }))
            check(chosen == 0 && zeroDestination.length() == 0L)
            check(source.readBytes().contentEquals(replacement) && retained.readBytes().contentEquals(bytes))

            val current = checkNotNull(DeviceSaveSource.capture(source))
            val rollback = File(dir, "rollback.png").apply { check(createNewFile()) }
            val time = source.lastModified()
            check(!saveDeviceSource(resolver, current, {
                source.writeBytes(bytes)
                check(source.setLastModified(time - 10_000))
                uri(rollback)
            }, false, { bad += it }))
            check(rollback.exists() && rollback.length() == 0L)
            check(source.readBytes().contentEquals(bytes))

            val removedReceipt = checkNotNull(DeviceSaveSource.capture(source))
            check(source.delete())
            check(!saveDeviceSource(resolver, removedReceipt, { chosen++; uri(zeroDestination) }, false, { bad += it }))
            check(chosen == 0 && zeroDestination.exists())
            check(bad.size == 6)
        } finally {
            dir.deleteRecursively() // only this CREATE_NEW private test directory
        }
    }

    companion object { const val TAG = "DeviceSaveOwnershipCheck" }
}
