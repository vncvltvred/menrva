package hex.vncvltvred.menrva.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.io.IOException
import java.nio.file.FileVisitOption
import java.nio.file.FileVisitResult
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.SimpleFileVisitor
import java.nio.file.attribute.BasicFileAttributes
import java.util.EnumSet
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext

/** A read-only, bounded walk of the admitted artwork, counting regular file lengths as before. */
internal class CanvasInfoDiskRequest(private val folder: String?) {
    private val cancelled = AtomicBoolean(false)

    fun cancel() {
        cancelled.set(true)
    }

    fun accepts(owns: Boolean): Boolean = owns && !cancelled.get()

    /** No partial total on failure, cancellation or an exhausted walk budget. No link traversal. */
    fun measure(entryLimit: Int = 1_000_000, depthLimit: Int = 64, active: () -> Boolean = { true }): Long? {
        if (!accepts(active()) || entryLimit < 1 || depthLimit < 1) return null
        if (folder == null) return 0L
        return try {
            val root = File(folder).toPath()
            val before = Files.readAttributes(root, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            if (!before.isDirectory || before.isSymbolicLink) return null
            var entries = 0
            var total = 0L
            var complete = true
            val visitor = object : SimpleFileVisitor<Path>() {
                private fun enter(): FileVisitResult {
                    if (!accepts(active()) || entries >= entryLimit) {
                        complete = false
                        return FileVisitResult.TERMINATE
                    }
                    entries++
                    return FileVisitResult.CONTINUE
                }

                override fun preVisitDirectory(dir: Path, attrs: BasicFileAttributes): FileVisitResult = enter()

                override fun visitFile(file: Path, attrs: BasicFileAttributes): FileVisitResult {
                    if (enter() == FileVisitResult.TERMINATE) return FileVisitResult.TERMINATE
                    // At maxDepth NIO reports a directory here instead of traversing it.
                    if (attrs.isDirectory) {
                        complete = false
                        return FileVisitResult.TERMINATE
                    }
                    if (attrs.isRegularFile && !attrs.isSymbolicLink) {
                        if (attrs.size() < 0L) {
                            complete = false
                            return FileVisitResult.TERMINATE
                        }
                        total = Math.addExact(total, attrs.size())
                    }
                    return FileVisitResult.CONTINUE
                }

                override fun visitFileFailed(file: Path, exc: IOException): FileVisitResult {
                    complete = false
                    return FileVisitResult.TERMINATE
                }

                override fun postVisitDirectory(dir: Path, exc: IOException?): FileVisitResult {
                    if (exc != null || !accepts(active())) {
                        complete = false
                        return FileVisitResult.TERMINATE
                    }
                    return FileVisitResult.CONTINUE
                }
            }
            Files.walkFileTree(root, EnumSet.noneOf(FileVisitOption::class.java), depthLimit, visitor)
            if (!complete || !accepts(active())) return null
            val after = Files.readAttributes(root, BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)
            if (!after.isDirectory || after.isSymbolicLink || (before.fileKey() != null && before.fileKey() != after.fileKey())) {
                return null
            }
            total
        } catch (_: IOException) {
            null
        } catch (_: SecurityException) {
            null
        } catch (_: ArithmeticException) {
            null
        } catch (_: java.nio.file.InvalidPathException) {
            null
        }
    }
}

/** One statistics appearance; returning to the page does not revive its earlier worker. */
internal class CanvasInfoDiskState(private val folder: String?) {
    var request by mutableStateOf<CanvasInfoDiskRequest?>(null)
        private set
    var bytes by mutableStateOf<Long?>(null)
        private set

    fun select(showing: Boolean) {
        if (showing == (request != null)) return
        request?.cancel()
        request = if (showing) CanvasInfoDiskRequest(folder) else null
        bytes = null
    }

    fun publish(read: CanvasInfoDiskRequest, measured: Long?, owns: Boolean): Boolean {
        if (request !== read || !read.accepts(owns)) return false
        bytes = measured
        return true
    }
}

/** Only a selected Statistics visit starts IO; a recomposition of the page isn't another scan. */
@Composable
internal fun CanvasInfoDiskRead(state: CanvasInfoDiskState, owns: () -> Boolean) {
    val read = state.request
    DisposableEffect(state) {
        onDispose { state.select(false) }
    }
    LaunchedEffect(read) {
        if (read == null || !read.accepts(owns())) return@LaunchedEffect
        val context = currentCoroutineContext()
        val bytes = withContext(Dispatchers.IO) { read.measure { context.isActive } }
        state.publish(read, bytes, owns())
    }
}
