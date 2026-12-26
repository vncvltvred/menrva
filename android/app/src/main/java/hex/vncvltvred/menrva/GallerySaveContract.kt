package hex.vncvltvred.menrva

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.LabeledIntent
import java.io.File

/** Shared app-host contract for the Full and Mini share sheets. The Mini UI may
 * also be hosted in a library consumer without this private Activity: in that
 * case it leaves the ordinary system chooser entirely alone.
 */
internal object GallerySaveContract {
    const val ACTIVITY = "hex.vncvltvred.menrva.SaveToGalleryActivity"
    const val PATHS = "paths"
    const val MIME = "mime"

    private val pictures = setOf("image/png", "image/jpeg", "image/gif", "image/webp")

    fun supports(mime: String): Boolean = mime in pictures || mime.startsWith("video/")

    /**
     * Offer our own, private MediaStore destination for Mini's actual media,
     * not the OEM album application's optional share target. Keep the original
     * exported file/URI and ordinary chooser as another explicit choice.
     */
    @Suppress("DEPRECATION")
    fun miniChoice(context: Context, send: Intent, files: List<File>, mime: String): Intent? {
        if (!supports(mime) || files.isEmpty()) return null
        val component = ComponentName(context.packageName, ACTIVITY)
        val info = runCatching { context.packageManager.getActivityInfo(component, 0) }.getOrNull() ?: return null
        if (!info.enabled || info.exported || info.packageName != context.packageName) return null
        val paths = runCatching {
            val shared = File(context.cacheDir, "shared")
            if (java.nio.file.Files.isSymbolicLink(shared.toPath())) return null
            val root = shared.canonicalFile.toPath()
            files.map { file ->
                val actual = file.canonicalFile
                if (!actual.isFile || !actual.toPath().startsWith(root) || actual.toPath() == root) return null
                actual.absolutePath
            }.toTypedArray()
        }.getOrNull() ?: return null
        // Keep the URI grants and ClipData as well as explicit app-owned paths.
        // A system chooser which drops extras can still return the original
        // Mini share intent; SaveToGalleryActivity resolves only our providers.
        val target = Intent(send).setComponent(component)
            .putExtra(PATHS, paths)
            .putExtra(MIME, mime)
        val icon = info.icon.takeIf { it != 0 } ?: context.applicationInfo.icon
        return LabeledIntent(target, context.packageName, tr("Save to Gallery"), icon)
    }
}
