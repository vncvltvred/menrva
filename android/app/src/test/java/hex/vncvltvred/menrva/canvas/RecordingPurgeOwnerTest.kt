package hex.vncvltvred.menrva.canvas

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class RecordingPurgeOwnerTest {
    /** Real sentinel files, with a lightweight recording stand-in. Tests the
     * question owner independently of device MediaCodec and JNI loading. */
    private class Recording(root: File, name: String) {
        private val folder = File(root, name).also { check(it.mkdir()) }
        val frame = File(folder, "00000001.jpg").also { it.writeBytes(byteArrayOf(1, 2, 3)) }
        val segment = File(folder, "segment-1.mp4").also { it.writeBytes(byteArrayOf(7, 8, 9)) }
        var recording = false

        fun purge() {
            check(frame.delete())
            check(segment.delete())
        }
    }

    @Test
    fun oldArtworkQuestionCannotPurgeOrCancelANewRecordingAndFreshAnswerActsOnce() {
        val root = Files.createTempDirectory("menrva-purge-owner").toFile()
        try {
            val owner = RecordingPurgeOwner<Any, Recording>()
            val a = Any()
            val b = Any()
            val recordingA = Recording(root, "A")
            val recordingB = Recording(root, "B")
            val targetA = RecordingPurgeOwner.Target(a, recordingA)
            val targetB = RecordingPurgeOwner.Target(b, recordingB)
            val old = owner.ask(targetA)
            owner.retire() // actual leave through another-app handoff
            val frameB = recordingB.frame.readBytes()
            val segmentB = recordingB.segment.readBytes()
            val fresh = owner.ask(targetB)
            assertFalse(targetA.matches(b, recordingB))
            fun answer(question: RecordingPurgeOwner.Question<Any, Recording>, purge: Boolean) {
                val admitted = owner.consume(question, b, recordingB) { !it.recording } ?: return
                if (purge) admitted.purge()
            }
            answer(old, false)
            answer(old, true)
            assertSame(fresh, owner.question)
            assertArrayEquals(frameB, recordingB.frame.readBytes())
            assertArrayEquals(segmentB, recordingB.segment.readBytes())
            assertTrue(recordingA.frame.exists() && recordingA.segment.exists())
            answer(fresh, true)
            assertFalse(recordingB.frame.exists())
            assertFalse(recordingB.segment.exists())
            assertTrue(recordingA.frame.exists() && recordingA.segment.exists())
            answer(fresh, true)
            assertNull(owner.question)
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun changedRecordingOnSameCanvasAndReenabledOrRetiredQuestionCannotPurge() {
        val owner = RecordingPurgeOwner<Any, Any>()
        val canvas = Any()
        val firstRecording = Any()
        val nextRecording = Any()
        val firstTarget = RecordingPurgeOwner.Target(canvas, firstRecording)
        val first = owner.ask(firstTarget)
        assertNull(owner.consume(first, canvas, nextRecording) { true })
        assertNull(owner.question)
        val second = owner.ask(firstTarget)
        assertNull(owner.consume(second, canvas, firstRecording) { false }) // recording now on
        assertNull(owner.question)
        val third = owner.ask(firstTarget)
        owner.retire() // the switch is enabled again
        val fourth = owner.ask(firstTarget)
        assertNotSame(third.identity, fourth.identity)
        assertNull(owner.consume(third, canvas, firstRecording) { true })
        assertSame(fourth, owner.question)
        assertSame(firstRecording, owner.consume(fourth, canvas, firstRecording) { true })
        assertNull(owner.consume(fourth, canvas, firstRecording) { true })
    }

    @Test
    fun actualFullSwitchModalAndSessionTransitionsUseTheExactOwner() {
        val base = "src/main/java/hex/vncvltvred/menrva"
        val vm = File("$base/canvas/CanvasViewModel.kt").readText()
        val ui = File("$base/ui/ActionsPanel.kt").readText()
        for (transition in listOf("private fun leave(", "private fun start(", "override fun onCleared(")) {
            assertTrue(transition, vm.substringAfter(transition).substringBefore("\n    }").contains("recordingPurge.retire()"))
        }
        assertTrue(vm.contains("!target.matches(session, timeLapse)"))
        assertTrue(vm.contains("recordingPurge.consume(question, session, timeLapse) { !it.recording }"))
        assertTrue(vm.contains("if (purge) recording.purge()"))
        assertFalse(vm.contains("if (purge) timeLapse?.purge()"))
        assertTrue(ui.contains("recordingTarget?.let { vm.changeTimeLapseRecording(it, on) }"))
        assertTrue(ui.contains("key(purgeKey[0])"))
        assertTrue(ui.contains("onAction = { vm.answerPurge(it, true) }"))
        assertTrue(ui.contains("onCancel = { purgeQuestion?.let { vm.answerPurge(it, false) } }"))
        assertFalse(ui.contains("if (vm.purgeAsking) Unit else null"))
    }
}
