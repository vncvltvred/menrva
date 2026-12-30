package hex.vncvltvred.menrva.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import hex.vncvltvred.menrva.ui.history.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Check the Android packet and both Compose passes independently of the gesture recognizers. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w420dp-h800dp")
class StationaryBatchDeliveryTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun injectedBatchesKeepTimesAndLocalCoordinatesOnBothPasses() {
        val events = mutableListOf<Seen>()
        val packets = mutableListOf<Packet>()
        val targets = listOf("origin", "offset")
        compose.setContent {
            Column {
                for (tag in targets) {
                    Row {
                        if (tag == "offset") Spacer(Modifier.width(17.dp))
                        Box(Modifier.size(240.dp).testTag(tag).pointerInput(tag) {
                            awaitPointerEventScope {
                                while (true) for (pass in passes) {
                                    val event = awaitPointerEvent(pass)
                                    val c = event.changes.single()
                                    events += Seen(tag, pass, c.id.value, event.type, c.pressed, c.uptimeMillis,
                                        c.position, c.historical.map { (it.uptimeMillis - c.uptimeMillis) to it.position })
                                    if (event.type == PointerEventType.Move) packets += event.packet(pass)
                                }
                            }
                        })
                    }
                }
            }
        }
        val trace = mutableListOf<String>()
        var matched = 0
        for (tag in targets) {
            val node = compose.onNodeWithTag(tag)
            val bounds = node.fetchSemanticsNode().boundsInRoot
            check(bounds.width > 40f && bounds.height > 40f)
            check(if (tag == "origin") bounds.topLeft == Offset.Zero else bounds.left > 0f && bounds.top > 0f)
            for (kind in listOf("moving", "returned", "lighting", "near")) {
                lateinit var sent: Batch
                node.performTouchInput {
                    advanceEventTime(500L)
                    val far = center + Offset(width * 0.25f, 0f)
                    sent = when (kind) {
                        "moving" -> Batch(center, center + Offset(width * 0.125f, 0f), 30L, listOf(-10L to far, -5L to center))
                        "returned" -> Batch(center, center, 30L, listOf(-10L to far, -5L to center))
                        "lighting" -> Batch(center, center, 16L, listOf(-8L to (center + Offset(5f, 0f))))
                        "near" -> Batch(center, center, 20L, listOf(-5L to (center + Offset(1f, 0f))))
                        else -> error(kind)
                    }
                    down(sent.start)
                    if (kind == "moving" || kind == "lighting") updatePointerTo(0, sent.end)
                    moveWithHistory(sent.history.map { it.first }, sent.history.map { it.second }, sent.delay)
                    up()
                }
                val actual = compose.runOnIdle { events.toList().also { events.clear() } }
                val raw = compose.runOnIdle { packets.toList().also { packets.clear() } }
                val ok = sent.matches(tag, actual) && raw == passes.map { pass ->
                    Packet(pass, actual.first().ms, actual.first().ms + sent.delay,
                        listOf(Contact(0, sent.end + bounds.topLeft,
                            sent.history.map { it.first to it.second + bounds.topLeft })))
                }
                if (ok) matched++
                trace += "$tag origin=" + bounds.topLeft + " $kind matched=$ok sent=$sent seen=$actual packets=$raw"
            }
        }
        assertTrue(trace.joinToString("\n"), matched == 8)
    }

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun offsetBatchKeepsPointerIdsAndHistoriesInAscendingIdOrder() {
        val packets = mutableListOf<Packet>()
        val local = mutableListOf<List<Pair<Offset, List<Pair<Long, Offset>>>>>()
        compose.setContent {
            Row {
                Spacer(Modifier.width(17.dp))
                Box(Modifier.size(240.dp).testTag("pair").pointerInput(Unit) {
                    awaitPointerEventScope {
                        while (true) for (pass in passes) {
                            val event = awaitPointerEvent(pass)
                            if (event.type == PointerEventType.Move) {
                                packets += event.packet(pass)
                                local += event.changes.sortedBy { it.position.x }.map { c ->
                                    c.position to c.historical.map { (it.uptimeMillis - c.uptimeMillis) to it.position }
                                }
                            }
                        }
                    }
                })
            }
        }
        val node = compose.onNodeWithTag("pair")
        val origin = node.fetchSemanticsNode().boundsInRoot.topLeft
        check(origin.x > 0f)
        val left = Offset(40f, 40f)
        val right = Offset(100f, 55f)
        val leftHistory = listOf(Offset(35f, 44f), Offset(39f, 42f))
        val rightHistory = listOf(Offset(105f, 61f), Offset(103f, 53f))
        val times = listOf(-10L, -5L)
        node.performTouchInput {
            down(9, right)
            down(3, left)
            moveWithHistoryMultiPointer(times, listOf(leftHistory, rightHistory), 30L)
            up(3)
            up(9)
        }
        compose.runOnIdle {
            assertEquals(2, packets.size)
            val start = packets.first().downMs
            assertEquals(passes.map { pass ->
                Packet(pass, start, start + 30L, listOf(
                    Contact(3, left + origin, times.zip(leftHistory.map { it + origin })),
                    Contact(9, right + origin, times.zip(rightHistory.map { it + origin })),
                ))
            }, packets)
            assertEquals(passes.map { listOf(left to times.zip(leftHistory), right to times.zip(rightHistory)) }, local)
        }
    }
}

private val passes = listOf(PointerEventPass.Initial, PointerEventPass.Main)
private data class Seen(
    val tag: String, val pass: PointerEventPass, val id: Long, val type: PointerEventType,
    val pressed: Boolean, val ms: Long, val at: Offset, val history: List<Pair<Long, Offset>>,
)
private data class Batch(val start: Offset, val end: Offset, val delay: Long, val history: List<Pair<Long, Offset>>) {
    fun matches(tag: String, actual: List<Seen>): Boolean {
        val down = actual.firstOrNull() ?: return false
        val expected = buildList {
            for (pass in passes) add(Seen(tag, pass, down.id, PointerEventType.Press, true, down.ms, start, emptyList()))
            for (pass in passes) add(Seen(tag, pass, down.id, PointerEventType.Move, true, down.ms + delay, end, history))
            for (pass in passes) add(Seen(tag, pass, down.id, PointerEventType.Release, false, down.ms + delay, end, emptyList()))
        }
        return actual == expected
    }
}

private data class Contact(val id: Int, val at: Offset, val history: List<Pair<Long, Offset>>)
private data class Packet(val pass: PointerEventPass, val downMs: Long, val ms: Long, val contacts: List<Contact>)

// Copy only observations while the original Android event is live. No input is consumed.
private fun PointerEvent.packet(pass: PointerEventPass): Packet {
    val raw = checkNotNull(motionEvent)
    check(raw.actionMasked == android.view.MotionEvent.ACTION_MOVE)
    check(raw.pointerCount == changes.size)
    return Packet(pass, raw.downTime, raw.eventTime, List(raw.pointerCount) { index ->
        val pressure = raw.getPressure(index)
        check(pressure.isFinite() && pressure == changes[index].pressure)
        Contact(raw.getPointerId(index), Offset(raw.getX(index), raw.getY(index)), List(raw.historySize) { h ->
            // The injector uses a constant pressure for these samples.
            check(raw.getHistoricalPressure(index, h) == pressure)
            (raw.getHistoricalEventTime(h) - raw.eventTime) to
                Offset(raw.getHistoricalX(index, h), raw.getHistoricalY(index, h))
        })
    })
}
