package build.mycelium.datalith

import android.animation.ValueAnimator
import androidx.compose.runtime.*
import androidx.compose.ui.geometry.Offset
import build.mycelium.datalith.core.*
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.*
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel

internal val GraphCamera.pan get() = Offset(panX, panY)

internal data class Picture(
    val points: FloatArray, val camera: GraphCamera, val focus: Int?, val held: Boolean,
    val neighbours: Set<Int>, val labels: List<Int>, val moving: Boolean = false,
) {
    fun point(i: Int) = Offset(points[i * 2], points[i * 2 + 1]) * camera.zoom + camera.pan
}

internal class Scene(val graph: MobileGraph, val model: GraphModel) {
    private var current: Int? = null
    private val ranked = model.nodes.indices.sortedByDescending { model.nodes[it].radius }
    private val updates = Channel<Unit>(Channel.CONFLATED)
    private var camera = GraphCamera(1f, 0f, 0f)
    private var fitting = true
    private var move: Pair<Int, Offset>? = null
    var pinned: Int? = null
    var held: Int? = null
    var picture by mutableStateOf<Picture?>(null)
    fun refresh() { updates.trySend(Unit) }
    private var frameFit = camera
    private var motion: Job? = null
    var category by mutableStateOf<UInt?>(null)
        private set
    var query by mutableStateOf("")
    val matches by derivedStateOf {
        val term = query.trim()
        if (term.isEmpty()) emptySet()
        else model.nodes.indices.filterTo(linkedSetOf()) { model.nodes[it].label.contains(term, true) }
    }

    val lit by derivedStateOf {
        val frame = picture
        val index = category
        when {
            frame?.focus != null -> frame.neighbours + frame.focus
            index != null -> model.nodes.indices.filterTo(mutableSetOf()) { model.nodes[it].classIndex == index }
            query.isNotBlank() -> matches
            else -> null
        }
    }

    fun stop() { motion?.cancel() }

    fun fit(scope: CoroutineScope) {
        clearFocus()
        fly(scope, frameFit)
    }

    fun clearFocus() {
        category = null
        current = null
        refresh()
    }

    fun filter(index: UInt) {
        current = null
        category = if (category == index) null else index
        refresh()
    }

    fun select(index: Int) {
        category = null
        current = index
        refresh()
    }

    fun focus(index: Int, scope: CoroutineScope) {
        select(index)
        val frame = picture ?: return
        val zoom = frameFit.zoom * 2f
        fly(scope, GraphCamera(zoom, -frame.points[index * 2] * zoom, -frame.points[index * 2 + 1] * zoom - 16f))
    }

    private fun fly(scope: CoroutineScope, to: GraphCamera) {
        stop()
        fitting = false
        val start = camera
        motion = scope.launch {
            androidx.compose.animation.core.animate(0f, 1f, animationSpec = androidx.compose.animation.core.tween(
                480, easing = androidx.compose.animation.core.Easing { 1f - (1f - it).pow(3) }
            )) { t, _ ->
                val pan = start.pan + (to.pan - start.pan) * t
                camera = GraphCamera(start.zoom + (to.zoom - start.zoom) * t, pan.x, pan.y)
                refresh()
            }
        }
    }

    fun coast(scope: CoroutineScope, velocity: Offset) {
        if (!ValueAnimator.areAnimatorsEnabled()) return
        motion = scope.launch {
            var step = velocity
            var previous = withFrameNanos { it }
            while (step.getDistance() > .15f) {
                val now = withFrameNanos { it }
                val frames = ((now - previous) / 16_666_667f).coerceAtMost(4f)
                previous = now
                val decay = .93f.pow(frames)
                transform(Offset.Zero, step * ((1f - decay) / .07f), 1f)
                step *= decay
            }
        }
    }

    fun transform(from: Offset, to: Offset, scale: Float) {
        fitting = false
        val world = (from - camera.pan) / camera.zoom
        val zoom = (camera.zoom * scale).coerceIn(min(.02f, camera.zoom), 8f)
        val pan = to - world * zoom
        camera = GraphCamera(zoom, pan.x, pan.y)
        refresh()
    }

    fun hit(p: Offset): Int? {
        val frame = picture ?: return null
        var distance = Float.POSITIVE_INFINITY
        var best: Int? = null
        model.nodes.forEachIndexed { i, node ->
            val d = (frame.point(i) - p).getDistance()
            if (d < distance && d <= max(Tokens.rowAndroid.value / 2, node.radius * frame.camera.zoom)) {
                best = i
                distance = d
            }
        }
        return best
    }

    fun drag(i: Int, point: Offset) {
        held = i
        fitting = false
        move = i to (point - camera.pan) / camera.zoom
        refresh()
    }

    suspend fun run(width: Float, height: Float, legend: Offset, reduced: Boolean) {
        var sleeping = false
        refresh()
        while (currentCoroutineContext().isActive) {
            if (sleeping) updates.receive()
            withFrameNanos { }
            val (frame, settled) = advance(width, height, legend, sleeping)
            frameFit = frame.camera
            if (fitting) camera = frameFit
            sleeping = settled || reduced
            val last = picture
            val panning = last != null && last.camera != camera
            // A simulation step can span several budgets without moving any point.
            val points = last?.points?.takeIf { it.contentEquals(frame.points) } ?: frame.points
            picture = frame.copy(points = points, camera = camera, moving = !sleeping || panning)
            if (sleeping && panning) refresh()
        }
    }

    private suspend fun advance(width: Float, height: Float, legend: Offset, sleeping: Boolean): Pair<Picture, Boolean> {
        val movement = move
        move = null
        val focus = held ?: current
        val pressed = held != null
        val pin = pinned?.toUInt()
        val auto = fitting
        val view = camera
        return withContext(Dispatchers.Default) {
            if (movement != null) graph.moveNode(movement.first.toUInt(), movement.second.x, movement.second.y)
            val result = graph.advance(if (sleeping && movement == null) 0u else 1000u, pin)
            val data = ByteBuffer.wrap(result.positions).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer()
            val points = FloatArray(data.remaining()).also { data.get(it) }
            var lens = graph.fit(width, height)
            if (legend.x > 0 && model.nodes.indices.any {
                points[2 * it] * lens.zoom + lens.panX < legend.x + Tokens.fib21.value - width / 2 &&
                    points[2 * it + 1] * lens.zoom + lens.panY < legend.y + Tokens.fib21.value - height / 2
            }) {
                val left = graph.fit(width - legend.x, height)
                val below = graph.fit(width, height - legend.y)
                lens = if (left.zoom > below.zoom) left.copy(panX = left.panX + legend.x / 2)
                    else below.copy(panY = below.panY + legend.y / 2)
            }
            val neighbours = if (focus == null) emptySet() else graph.neighbours(focus.toUInt()).map { it.toInt() }.toSet()
            val visible = graph.labels(if (auto) lens else view, width, height, null).map { it.toInt() }
            val candidates = visible.ifEmpty { ranked.take((width * height * min(view.zoom, 2f) / 14000).toInt()) }
            val labels = (listOfNotNull(focus) + neighbours + candidates).distinct()
            Picture(points, lens, focus, pressed, neighbours, labels) to result.settled
        }
    }
}
