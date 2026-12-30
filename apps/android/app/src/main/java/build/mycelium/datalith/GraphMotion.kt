package build.mycelium.datalith

import androidx.compose.ui.geometry.Offset
import build.mycelium.datalith.core.*
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.*
import kotlinx.coroutines.*

private const val STEP_NS = 16_666_667L

internal class GraphMotion(private val graph: MobileGraph) {
    private val move = AtomicReference<Pair<Int, Offset>?>(null)
    private val latest = AtomicReference<Step?>(null)
    @Volatile var pinned: Int? = null
    private var job: Job? = null
    private var warmup = GraphStyle.openingSteps
    private var target: Step? = null
    private var start: FloatArray? = null
    private var since = 0L
    private var duration = STEP_NS
    private var finger: Pair<Int, Offset>? = null

    private class Step(val points: FloatArray, val time: Long, val settled: Boolean, val drag: Pair<Int, Offset>?)

    fun drag(index: Int, point: Offset) {
        finger = index to point
        move.set(finger)
    }

    fun start(scope: CoroutineScope, reduced: Boolean, wake: () -> Unit) {
        if (job?.isActive == true || (target?.settled == true && move.get() == null)) return
        val opening = target == null && latest.get() == null
        job = scope.launch(Dispatchers.Default) { simulate(opening, reduced, wake) }.also {
            it.invokeOnCompletion { if (move.get() != null) wake() }
        }
    }

    private suspend fun simulate(opening: Boolean, reduced: Boolean, wake: () -> Unit) {
        var previous = graph.advance(0u, null).positions
        var drag: Pair<Int, Offset>? = null
        // The seed is much smaller than the first layout. Fit only after the initial collisions.
        val deadline = System.nanoTime() + 88_000_000L
        var due = 0L
        while (currentCoroutineContext().isActive) {
            move.getAndSet(null)?.let {
                drag = it
                graph.moveNode(it.first.toUInt(), it.second.x, it.second.y)
                previous = graph.advance(0u, pinned?.toUInt()).positions
            }
            // One budget can end midway through the tree. Resume immediately, off the UI thread.
            val result = advance(previous, reduced && !opening)
            previous = result.positions
            if (warmup > 0) warmup--
            if (warmup > 0 && !result.settled && System.nanoTime() < deadline) continue
            warmup = 0
            val data = ByteBuffer.wrap(previous).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer()
            val points = FloatArray(data.remaining()).also { data.get(it) }
            val now = System.nanoTime()
            val done = reduced || result.settled
            latest.set(Step(points, now, done, drag))
            wake()
            if (done) return
            due = if (due == 0L) now + STEP_NS else max(now, due + STEP_NS)
            delay((due - now) / 1_000_000L)
        }
    }

    private suspend fun advance(previous: ByteArray, still: Boolean): GraphFrame {
        val deadline = System.nanoTime() + STEP_NS
        while (true) {
            currentCoroutineContext().ensureActive()
            val result = graph.advance(if (still) 0u else 1000u, pinned?.toUInt())
            if (result.settled || still || !result.positions.contentEquals(previous)) return result
            if (pinned != null && System.nanoTime() >= deadline) delay(1)
            if (move.get() != null && System.nanoTime() >= deadline) return result
        }
    }

    fun sample(now: Long): FloatArray? {
        latest.getAndSet(null)?.let { next ->
            val old = target
            target = next
            if (finger === next.drag && (pinned == null || next.settled)) finger = null
            start = if (old == null || old.settled) null else old.points
            since = min(now, next.time)
            duration = if (old == null || old.settled) STEP_NS else
                ((duration * 3 + next.time - old.time) / 4).coerceIn(STEP_NS, 100_000_000L)
        }
        val step = target ?: return null
        val from = start
        val t = ((now - since).toFloat() / duration).coerceIn(0f, 1f)
        val points = when {
            from == null || t >= 1f -> step.points.also { start = null }
            t == 0f -> from
            else -> FloatArray(from.size) { i -> from[i] + (step.points[i] - from[i]) * t }
        }
        val held = finger
        return if (held == null) points else points.copyOf().apply {
            this[held.first * 2] = held.second.x
            this[held.first * 2 + 1] = held.second.y
        }
    }

    val blending get() = start != null
    val moving get() = blending || target?.settled == false
}
