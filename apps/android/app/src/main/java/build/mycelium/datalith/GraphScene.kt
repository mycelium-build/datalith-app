package build.mycelium.datalith

import android.animation.ValueAnimator
import androidx.compose.runtime.*
import androidx.compose.ui.geometry.Offset
import build.mycelium.datalith.core.*
import kotlin.math.*
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel

internal object GraphStyle {
    const val dense = 1000
    const val thin = .4f
    const val halo = 2.4f
    const val fadeMillis = 150
    const val openingMillis = 400
    const val labelSize = 12
    const val openingSteps = 30
    const val followNanos = 90_000_000f
    const val clearance = 16f

    fun radius(node: GraphNode, zoom: Float) = max(.75f, node.displayRadius * sqrt(zoom))

    fun links(colors: Colors, model: GraphModel, zoom: Float): androidx.compose.ui.graphics.Color {
        model.stroke.color?.let { return rgba(it) }
        val ink = if (colors.dark) androidx.compose.ui.graphics.Color.White else androidx.compose.ui.graphics.Color.Black
        val opacity = if (colors.dark) 41f / 236 else 36f / 249
        val density = if (model.edges.size < dense) 1f else
            (zoom * sqrt(10000f / model.edges.size) / .16f).coerceIn(.24f, 1f)
        return ink.copy(alpha = opacity * density)
    }
}

internal val GraphCamera.pan get() = Offset(panX, panY)

internal data class Picture(
    val points: FloatArray, val camera: GraphCamera, val focus: Int?, val held: Boolean,
    val neighbours: Set<Int>, val labels: List<Int>, val moving: Boolean = false,
    val opacity: Float = 1f, val elapsedMs: Int = 0, val time: Long = 0L,
    val settling: Boolean = false,
) {
    fun point(i: Int) = Offset(points[i * 2], points[i * 2 + 1]) * camera.zoom + camera.pan
}

internal class Scene(graph: MobileGraph, val model: GraphModel) {
    private var current: Int? = null
    private val ranked = run {
        val degree = IntArray(model.nodes.size)
        model.edges.forEach { degree[it.source.toInt()]++; degree[it.target.toInt()]++ }
        // Interleave equal-degree rows so consecutive files do not take every label.
        val priority = compareByDescending<Int> { degree[it] }
        val order = if (degree.size < GraphStyle.dense) priority else priority.thenBy { Integer.reverse(it) }
        model.nodes.indices.sortedWith(order)
    }
    private val updates = Channel<Unit>(Channel.CONFLATED)
    private var camera = GraphCamera(1f, 0f, 0f)
    private var fitting = true
    private val simulation = GraphMotion(graph)
    var pinned: Int?
        get() = simulation.pinned
        set(value) { simulation.pinned = value }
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

    fun easeZoom(scope: CoroutineScope, anchor: Offset, logScale: Float) {
        if (!ValueAnimator.areAnimatorsEnabled()) return
        motion = scope.launch {
            var last = 0f
            androidx.compose.animation.core.animate(0f, logScale, animationSpec = androidx.compose.animation.core.tween(
                240, easing = androidx.compose.animation.core.Easing { 1f - (1f - it).pow(3) }
            )) { t, _ ->
                transform(anchor, anchor, exp(t - last))
                last = t
            }
        }
    }

    fun transform(from: Offset, to: Offset, scale: Float) {
        fitting = false
        val world = (from - camera.pan) / camera.zoom
        val zoom = (camera.zoom * scale).coerceIn(min(.005f, camera.zoom), 8f)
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
            if (d < distance && d <= max(Tokens.rowAndroid.value / 2, GraphStyle.radius(node, frame.camera.zoom))) {
                best = i
                distance = d
            }
        }
        return best
    }

    fun drag(i: Int, point: Offset) {
        held = i
        fitting = false
        simulation.drag(i, (point - camera.pan) / camera.zoom)
        refresh()
    }

    private var selected: Int? = null
    private var neighbours = emptySet<Int>()

    private fun labels(focus: Int?): List<Int> {
        if (focus != selected) {
            selected = focus
            neighbours = if (focus == null) emptySet() else buildSet {
                for (edge in model.edges) {
                    if (edge.source.toInt() == focus) add(edge.target.toInt())
                    if (edge.target.toInt() == focus) add(edge.source.toInt())
                }
            }
        }
        return ranked
    }

    private var opened = 0L

    suspend fun run(bounds: GraphBounds, reduced: Boolean, motionChanged: (Boolean) -> Unit) = coroutineScope {
        simulation.start(this, reduced, ::refresh)
        refresh()
        while (isActive) {
            if (!simulation.blending) updates.receive()
            val now = withFrameNanos { it }
            val points = simulation.sample(now)
            simulation.start(this, reduced, ::refresh)
            if (points == null) continue
            if (opened == 0L) opened = now
            val last = picture
            if (last == null || last.points !== points || bounds.initial) {
                frameFit = bounds.fit(points, false)
                if (fitting) {
                    camera = bounds.follow(points, now, simulation.moving, frameFit)
                }
            }
            val panning = last != null && last.camera != camera
            val next = composeFrame(points, now, reduced, panning)
            motionChanged(next.moving)
            picture = next
            if (panning && !simulation.moving) refresh()
        }
    }

    private fun composeFrame(points: FloatArray, now: Long, reduced: Boolean, panning: Boolean): Picture {
        val focus = held ?: current
        val names = labels(focus)
        val elapsed = if (reduced) GraphStyle.fadeMillis else
            ((now - (picture?.time ?: now)) / 1_000_000L).coerceIn(1, 50).toInt()
        val alpha = if (reduced) 1f else ((now - opened + 16_666_667L) / (1_000_000f * GraphStyle.openingMillis)).coerceIn(0f, 1f)
        return Picture(points, camera, focus, held != null, neighbours, names,
            simulation.moving || panning, alpha, elapsed, now, simulation.moving && fitting)
    }
}

internal class GraphBounds(
    val model: GraphModel, val width: Float, val height: Float, val legend: Offset, paint: android.graphics.Paint,
) {
    private val halfWidths = if (model.nodes.size >= GraphStyle.dense) null else
        FloatArray(model.nodes.size) { paint.measureText(model.nodes[it].label) / 2 }
    private val lineHeight = paint.descent() - paint.ascent()

    var initial = true
    private val hasOrphans = model.nodes.any { it.orphan }
    private val linked = model.nodes.count { !it.orphan } >= 2

    private var previous: GraphCamera? = null
    private var time = 0L

    fun follow(points: FloatArray, now: Long, moving: Boolean, all: GraphCamera): GraphCamera {
        val connected = if (linked && hasOrphans) fit(points, true) else all
        val goal = if (all.zoom >= connected.zoom * .85f) all else connected
        val old = previous
        val t = 1f - exp((time - now) / GraphStyle.followNanos)
        time = now
        val next = when {
            !moving -> goal
            old == null -> goal
            else -> GraphCamera(old.zoom + (goal.zoom - old.zoom) * t,
                old.panX + (goal.panX - old.panX) * t, old.panY + (goal.panY - old.panY) * t)
        }
        previous = next
        return next
    }

    fun fit(points: FloatArray, connected: Boolean): GraphCamera {
        initial = false
        var left = Float.POSITIVE_INFINITY
        var right = Float.NEGATIVE_INFINITY
        var top = left
        var bottom = right
        model.nodes.forEachIndexed { index, node ->
            if (connected && linked && node.orphan) return@forEachIndexed
            val x = points[index * 2]
            val y = points[index * 2 + 1]
            left = min(left, x)
            right = max(right, x)
            top = min(top, y)
            bottom = max(bottom, y)
        }
        if (!left.isFinite()) return GraphCamera(1f, 0f, 0f)
        val inset = if (legend.x > 0) legend.y else 0f
        val centerX = (left + right) * .5f
        val centerY = (top + bottom) * .5f
        val room = GraphStyle.clearance + 2f
        val label = if (halfWidths == null) 0f else lineHeight + Tokens.fib5.value
        val horizontal = (width - 2 * room) / max(1f, right - left)
        val vertical = (height - inset - 2 * room - label) / max(1f, bottom - top)
        val scale = fitNames(points, centerX, min(horizontal, vertical), connected).coerceIn(.001f, 1.5f)
        return GraphCamera(scale, -centerX * scale, (inset - label) * .5f - centerY * scale)
    }

    private fun fitNames(points: FloatArray, center: Float, scale: Float, connected: Boolean): Float {
        // Full fit frames the dots. Labels that cannot clear the inset are omitted.
        if (!connected) return scale
        val sizes = halfWidths ?: return scale
        var zoom = scale
        for (i in sizes.indices) {
            if (connected && linked && model.nodes[i].orphan) continue
            val available = width / 2 - GraphStyle.clearance - sizes[i] - GraphStyle.halo
            val distance = abs(points[i * 2] - center)
            if (available > width * .25f && distance > 0) zoom = min(zoom, available / distance)
        }
        return zoom
    }
}
