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
    @Volatile private var frames = emptyList<Step>()
    @Volatile var pinned: Int? = null
    private var job: Job? = null
    private var warmup = GraphStyle.openingSteps
    private val openingFrames = ArrayDeque<ByteArray>(2)
    private var played = 0L
    var blending = false
        private set
    var moving = false
        private set
    private var finger: Pair<Int, Offset>? = null

    private class Step(val points: FloatArray, val time: Long, val settled: Boolean, val drag: Pair<Int, Offset>?)

    fun drag(index: Int, point: Offset) {
        finger = index to point
        move.set(finger)
    }

    fun start(scope: CoroutineScope, reduced: Boolean, wake: () -> Unit) {
        if (job?.isActive == true || (frames.lastOrNull()?.settled == true && move.get() == null)) return
        val previous = job
        job = scope.launch(Dispatchers.Default) {
            previous?.join()
            simulate(frames.isEmpty(), reduced, wake)
        }.also {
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
            if (preparing(result, deadline)) continue
            val now = System.nanoTime()
            val done = reduced || result.settled
            val step = Step(previous.points(), if (due == 0L) now else due, done, drag)
            publish(step, reduced)
            wake()
            if (done) return
            due = if (due == 0L) now + STEP_NS else max(now, due + STEP_NS)
            delay((due - now) / 1_000_000L)
        }
    }

    private fun preparing(result: GraphFrame, deadline: Long): Boolean {
        if (warmup == 0) return false
        warmup--
        if (warmup == 0 || result.settled || System.nanoTime() >= deadline) {
            warmup = 0
            return false
        }
        if (openingFrames.size == 2) openingFrames.removeFirst()
        openingFrames.addLast(result.positions)
        return true
    }

    private fun publish(step: Step, reduced: Boolean) {
        val prior = frames.lastOrNull()
        frames = when {
            reduced -> listOf(step)
            step.settled && prior != null && prior.points.contentEquals(step.points) ->
                frames.dropLast(1) + Step(prior.points, prior.time, true, step.drag)
            openingFrames.isNotEmpty() -> openingFrames.mapIndexed { i, data ->
                Step(data.points(), step.time - (openingFrames.size - i) * STEP_NS, false, null)
            } + step
            else -> frames.takeLast(3) + step
        }
        openingFrames.clear()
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

    private fun ByteArray.points(): FloatArray {
        val data = ByteBuffer.wrap(this).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer()
        return FloatArray(data.remaining()).also { data.get(it) }
    }

    fun sample(now: Long): FloatArray? {
        val steps = frames
        val last = steps.lastOrNull() ?: return null
        if (steps.size == 1 && !last.settled && finger == null) return null
        // Leave part of the last segment to draw if the worker misses its next deadline.
        val requested = now - 2 * STEP_NS
        val time = if (last.settled || played == 0L) requested else min(requested, last.time - (last.time - played) / 3)
        played = time.coerceIn(steps.first().time, last.time)
        val index = steps.indexOfLast { it.time <= played }
        val step = steps[index]
        if (finger === step.drag && (pinned == null || step.settled)) finger = null
        blending = step !== last
        moving = blending || !last.settled
        val points = if (blending) interpolate(step, steps[index + 1], played) else step.points
        val held = finger
        return if (held == null) points else points.copyOf().apply {
            this[held.first * 2] = held.second.x
            this[held.first * 2 + 1] = held.second.y
        }
    }

    private fun interpolate(a: Step, b: Step, time: Long): FloatArray {
        if (time <= a.time) return a.points
        val t = (time - a.time).toFloat() / (b.time - a.time)
        return FloatArray(a.points.size) { i -> a.points[i] + (b.points[i] - a.points[i]) * t }
    }
}
