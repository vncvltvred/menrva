package hex.vncvltvred.menrva

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.util.Log
import hex.vncvltvred.menrva.canvas.VideoFrames
import hex.vncvltvred.menrva.canvas.VideoWriter
import hex.vncvltvred.menrva.canvas.Yuv
import java.io.File
import kotlin.concurrent.thread

/**
 * Debug builds only: time-lapse videos made and read back on the device, every encoder for H.264
 * and HEVC at portrait and landscape sizes that aren't whole 16-pixel blocks, and every frame of
 * each read back with the app's decoder and with the system's reader. Each line in the log (tag
 * `TimeLapseCheck`): what was made, frames left unfilled, frames apart from what they were made of,
 * the largest jump between neighbours that aren't neighbours in what was drawn, and the times.
 *
 * `adb shell am broadcast -n hex.vncvltvred.menrva.debug/hex.vncvltvred.menrva.TimeLapseSelfTest`
 * (the app open, so its process stays while it runs; `--ei frames N` for another length).
 */
class TimeLapseSelfTest : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val frames = intent.getIntExtra("frames", 75)
        val dir = File(context.cacheDir, "lapse-check")
        thread(name = "time-lapse check") {
            try {
                run(dir, frames)
            } catch (e: Throwable) {
                Log.e(TAG, "the check stopped", e)
            } finally {
                dir.deleteRecursively()
            }
        }
    }

    private fun run(dir: File, frames: Int) {
        dir.deleteRecursively()
        dir.mkdirs()
        cleanupProof(File(dir, "cleanup-artwork"))
        var wrong = 0
        val sizes = listOf(904 to 1280, 1280 to 904, 958 to 1280, 1280 to 852, 806 to 1076, 896 to 1280, 1280 to 1280)
        for (mime in listOf(MediaFormat.MIMETYPE_VIDEO_AVC, MediaFormat.MIMETYPE_VIDEO_HEVC)) for ((w, h) in sizes) {
            for (name in VideoWriter.encoderNames(mime, w, h)) {
                val out = File(dir, "$name-${w}x$h.mp4")
                val pixels = IntArray(w * h)
                val t0 = System.nanoTime()
                val made = VideoWriter.make(out, w, h, 30f, frames, mime, check = true, only = name) { i, px -> drawn(w, h, i, px); true }
                val t1 = System.nanoTime()
                if (made == VideoWriter.Made.NONE) {
                    Log.i(TAG, "$mime $name ${w}x$h: not made")
                    continue
                }
                // the app's decoder
                var unfilled = 0
                var apart = 0
                var read = 0
                var worstUnfilled = 0f
                VideoFrames.open(out.path)?.use { f ->
                    for (i in 0 until f.count) {
                        drawn(w, h, i, pixels)
                        val look = Yuv.cells(pixels, w, h)
                        f.read(i) { p, m ->
                            read++
                            val share = Yuv.unfilledShare(p)
                            worstUnfilled = maxOf(worstUnfilled, share)
                            if (share > Yuv.UNFILLED_MOST) unfilled++
                            if (Yuv.apart(Yuv.cells(p, m), look)) apart++
                        }
                    }
                }
                val t2 = System.nanoTime()
                // the system's reader, as replays read before
                val system = systemReader(out, w, h, frames, pixels)
                val t3 = System.nanoTime()
                val bad = made != VideoWriter.Made.CHECKED || read != frames || unfilled > 0 || apart > 0
                if (bad) wrong++
                Log.i(
                    TAG,
                    "$mime $name ${w}x$h: $made, decoder read $read of $frames, unfilled $unfilled (most ${"%.3f".format(worstUnfilled)}), " +
                        "apart $apart; system reader $system; make ${(t1 - t0) / 1_000_000} ms, decode ${(t2 - t1) / 1_000_000} ms, " +
                        "system ${(t3 - t2) / 1_000_000} ms" + if (bad) "  WRONG" else "",
                )
                out.delete()
            }
        }
        Log.i(TAG, "done: $wrong wrong")
    }

    /** Actual device decoder proof gate, independent synthetic H.264 fixture from ffmpeg 7.1.6. */
    private fun cleanupProof(artwork: File) {
        artwork.mkdirs()
        val core = hex.vncvltvred.menrva.core.TimeLapse(artwork.path)
        val red = byteArrayOf(240.toByte(),20,20,255.toByte())
        val green = byteArrayOf(20,240.toByte(),20,255.toByte())
        val blue = byteArrayOf(20,20,240.toByte(),255.toByte())
        for (c in listOf(red,green,blue)) check(core.keepFrame(ByteArray(64*64*4) { c[it % 4] },64u,64u))
        val originals = (0..2).map { File(checkNotNull(core.frameFile(it.toUInt()))) }
        val bytes = originals.map { it.readBytes() }
        val plan = checkNotNull(core.segmentPlan())
        val movie = android.util.Base64.decode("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",android.util.Base64.DEFAULT)
        File(plan.path).writeBytes(movie)
        check(core.segmentMade(plan,64u,64u,true)==null)
        val clip = core.clips().single()
        val partial = checkNotNull(core.clipCleanup())
        var visited = 0
        checkNotNull(VideoFrames.open(clip.path)).use { f ->
            check(f.count==3)
            check(!f.verifyComplete { p,m ->
                visited++ == 0 && partial.verifyFrame(0u,p.width.toUInt(),p.height.toUInt(),Yuv.cells(p,m))
            })
        }
        check(partial.commit()==0u)
        originals.zip(bytes).forEach { (p,b) -> check(p.readBytes().contentEquals(b)) }
        val complete = checkNotNull(core.clipCleanup())
        checkNotNull(VideoFrames.open(clip.path)).use { f ->
            check(f.count==3)
            check(f.verifyComplete { p,m ->
                Yuv.unfilledShare(p)<=Yuv.UNFILLED_MOST &&
                    complete.verifyFrame(0u,p.width.toUInt(),p.height.toUInt(),Yuv.cells(p,m))
            })
        }
        check(complete.finishClip(0u))
        check(complete.commit()==3u)
        check(originals.none { it.exists() } && File(clip.path).readBytes().contentEquals(movie))
        Log.i(TAG, "NATIVE CLEANUP PROOF: actual H264 codec EOS; early stop retained all originals; fresh proof removed exactly three")
    }

    /** Every frame read by the system's reader in runs, as the replay read them: frames read, green ones, ones apart. */
    private fun systemReader(out: File, w: Int, h: Int, frames: Int, pixels: IntArray): String {
        // (before Android 9 it reads no frames by number)
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.P) return "not before Android 9"
        val r = MediaMetadataRetriever()
        return try {
            r.setDataSource(out.path)
            var read = 0
            var green = 0
            var apart = 0
            var i = 0
            while (i < frames) {
                val run = runCatching { r.getFramesAtIndex(i, minOf(13, frames - i)) }.getOrNull().orEmpty()
                if (run.isEmpty()) break
                for ((k, b) in run.withIndex()) {
                    read++
                    val argb = IntArray(b.width * b.height)
                    b.copy(Bitmap.Config.ARGB_8888, false).also { it.getPixels(argb, 0, b.width, 0, 0, b.width, b.height) }.recycle()
                    if (argb.count { c -> (c shr 16 and 255) < 24 && (c and 255) < 24 && (c shr 8 and 255) in 105..165 } > argb.size / 200) green++
                    drawn(w, h, i + k, pixels)
                    if (b.width == w && b.height == h && Yuv.apart(Yuv.cells(argb, w, h), Yuv.cells(pixels, w, h))) apart++
                    b.recycle()
                }
                i += run.size
            }
            "read $read, green $green, apart $apart"
        } catch (e: Exception) {
            "failed: $e"
        } finally {
            r.release()
        }
    }

    /** Frame [i] of a drawing: white, a band of colour, and a stroke more each frame. */
    private fun drawn(w: Int, h: Int, i: Int, into: IntArray) {
        java.util.Arrays.fill(into, -1)
        for (y in h / 3 until h / 3 + h / 10) for (x in 0 until w) into[y * w + x] = (0xFF shl 24) or ((x * 255 / w) shl 16) or (90 shl 8) or 200
        for (k in 0..i) {
            val x0 = (k * 37) % (w - 40)
            val y0 = (k * 53) % (h - 120)
            val c = (0xFF shl 24) or (((k * 71) % 200) shl 16) or (((k * 29) % 120) shl 8) or ((k * 13) % 256)
            for (y in y0 until y0 + 120) for (x in x0 until x0 + 12) into[y * w + x] = c
        }
    }

    companion object {
        private const val TAG = "TimeLapseCheck"
    }
}
