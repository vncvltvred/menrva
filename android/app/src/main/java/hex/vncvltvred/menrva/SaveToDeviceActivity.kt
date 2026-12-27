package hex.vncvltvred.menrva

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.DocumentsContract
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import java.io.File
import java.util.concurrent.Executors

/**
 * The share sheet's "Save to device": one export under a name the system picker suggests, or
 * several into a folder. The picker and restored Activity retain the exact originally admitted
 * source receipts rather than remapping a result to new files at old cache paths.
 */
class SaveToDeviceActivity : ComponentActivity() {
    private var pending: DeviceSavePlan? = null

    private val saveOne = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val uri = result.data?.data
        if (result.resultCode != RESULT_OK || uri == null) {
            pending = null
            finish()
        } else takePlan(single = true)?.let { plan ->
            write(plan) { resolver ->
                saveDeviceSource(resolver, plan.sources.single(), { uri }, createdHere = false)
            }
        }
    }

    private val saveInto = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree == null) {
            pending = null
            finish()
        } else takePlan(single = false)?.let { plan ->
            write(plan) { resolver ->
                val folder = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
                // Each original, still-admitted source is tried independently. The new document
                // is requested only after that source's exact descriptor has been opened.
                val seen = mutableSetOf<String>()
                plan.sources.count { source ->
                    saveDeviceSource(resolver, source, {
                        DocumentsContract.createDocument(resolver, folder, plan.mime, source.name)?.takeIf { made ->
                            made.authority == folder.authority &&
                                DocumentsContract.getDocumentId(made).let { id ->
                                    id != DocumentsContract.getDocumentId(folder) && seen.add(id)
                                }
                        }
                    }, createdHere = true)
                } == plan.sources.size
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState != null) {
            pending = DeviceSavePlan.restore(savedInstanceState.getBundle(STATE_PLAN))
            if (pending == null) {
                if (savedInstanceState.getBoolean(STATE_CONSUMED)) finish() else failed()
            }
            return
        }
        val asked = askedPaths(this, intent, EXTRA_PATHS)
        val mime = intent.getStringExtra(EXTRA_MIME) ?: intent.type ?: "application/octet-stream"
        // Explicit app choice carries the witness captured when the chooser was built. On OEM
        // shares that drop our extras, the own-FileProvider route can first witness on admission.
        val admitted = if (intent.hasExtra(EXTRA_PLAN))
            DeviceSavePlan.restore(runCatching { intent.getBundleExtra(EXTRA_PLAN) }.getOrNull())
        else DeviceSavePlan.capture(asked.map(::File), mime)
        val plan = admitted?.stillAvailable()
        if (plan == null || plan.sources.isEmpty()) {
            AppLog.w("ProCraft", "no admitted files to save to the device (${describeAsk(intent)})")
            failed()
            return
        }
        pending = plan
        if (plan.single) saveOne.launch(
            Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(plan.mime)
                .putExtra(Intent.EXTRA_TITLE, plan.sources.single().name),
        ) else saveInto.launch(null)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        pending?.let { outState.putBundle(STATE_PLAN, it.toBundle()) }
        outState.putBoolean(STATE_CONSUMED, pending == null)
        super.onSaveInstanceState(outState)
    }

    private fun takePlan(single: Boolean): DeviceSavePlan? {
        val owned = pending
        pending = null // A result is a one-shot claim, including across Activity recreation.
        if (owned == null || owned.single != single) {
            failed()
            return null
        }
        return owned
    }

    private fun failed() {
        Toast.makeText(applicationContext, tr("Couldn't save the file"), Toast.LENGTH_LONG).show()
        finish()
    }

    /** The claimed plan and result, not Activity state, now own this detached transfer. */
    private fun write(plan: DeviceSavePlan, work: (ContentResolver) -> Boolean) {
        val app = applicationContext
        val missing = plan.requested - plan.sources.size
        val executor = Executors.newSingleThreadExecutor()
        executor.execute {
            val saved = runCatching { work(app.contentResolver) }
                .onFailure { AppLog.e("ProCraft", "saving ${plan.sources.joinToString { it.name }} to the device", it) }
                .getOrDefault(false) && missing == 0
            if (missing > 0) AppLog.w("ProCraft", "$missing of the ${plan.requested} exports were unavailable before opening the picker")
            if (!saved) {
                AppLog.w("ProCraft", "some of ${plan.sources.joinToString { it.name }} (${plan.mime}) were not saved to the device")
                android.os.Handler(android.os.Looper.getMainLooper()).post {
                    Toast.makeText(app, tr("Couldn't save the file") + "\n" +
                        tr("Re-export or choose a new local file."), Toast.LENGTH_LONG).show()
                }
            }
        }
        executor.shutdown()
        finish()
    }

    companion object {
        private const val EXTRA_PATHS = "paths"
        private const val EXTRA_MIME = "mime"
        private const val EXTRA_PLAN = "deviceSavePlan"
        private const val STATE_PLAN = "deviceSavePlan"
        private const val STATE_CONSUMED = "deviceSaveConsumed"

        /** What the share sheet starts to save [files] (of type [mime]) to the device. */
        fun intent(context: Context, files: List<File>, mime: String): Intent =
            Intent(context, SaveToDeviceActivity::class.java)
                .putExtra(EXTRA_PATHS, files.map { it.absolutePath }.toTypedArray())
                .putExtra(EXTRA_MIME, mime)
                .putExtra(EXTRA_PLAN, DeviceSavePlan.capture(files, mime).toBundle())
    }
}
