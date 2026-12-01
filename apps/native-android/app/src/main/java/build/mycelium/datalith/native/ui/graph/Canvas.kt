package build.mycelium.datalith.native.ui.graph

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.theme.Palette
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import kotlin.math.ceil
import uniffi.datalith_android_ffi.*

internal fun GraphTint?.color(fallback: Color): Color =
    this?.let { Color(it.red, it.green, it.blue, it.alpha) } ?: fallback

private fun Color.dim(factor: Float) = copy(alpha = alpha * factor)

@Composable
internal fun GraphCanvas(scene: GraphScene, modifier: Modifier) {
    val model = scene.model
    val scheme = colors
    val measurer = rememberTextMeasurer()
    val reading = fonts.reading
    val labels =
        remember(model, measurer, reading) {
            val style = TextStyle(fontFamily = reading, fontSize = 11.sp)
            model.nodes.map { measurer.measure(it.label, style, maxLines = 1, softWrap = false) }
        }
    val priority = remember(model) { model.nodes.indices.sortedByDescending { scene.radii[it] } }
    val centers = remember(scene) { Array(model.nodes.size) { Offset.Zero } }
    val radii = remember(scene) { FloatArray(model.nodes.size) }
    val focus = scene.focus
    val neighbors =
        remember(model, focus) {
            BooleanArray(model.nodes.size).apply {
                if (focus != null) {
                    this[focus] = true
                    model.edges.forEach {
                        if (it.source.toInt() == focus) this[it.target.toInt()] = true
                        if (it.target.toInt() == focus) this[it.source.toInt()] = true
                    }
                }
            }
        }
    val labelOrder =
        remember(priority, neighbors, focus) {
            if (focus == null) priority
            else
                buildList {
                    add(focus)
                    addAll(priority.filter { it != focus && neighbors[it] })
                    addAll(priority.filter { !neighbors[it] })
                }
        }
    val frozen = scene.gesturePositions
    val showLabels by
        remember(scene) {
            derivedStateOf { scene.focus != null || (scene.camera.value?.zoom ?: 0f) >= 2.5f }
        }
    Box(modifier.background(scheme.bg)) {
        if (frozen != null) GestureMarks(scene, frozen, neighbors, scheme)
        Canvas(Modifier.fillMaxSize()) {
            if (frozen != null && !showLabels) return@Canvas
            val camera = scene.camera.value ?: return@Canvas
            for (i in centers.indices) {
                centers[i] = camera.screen(scene.point(i), scene.viewport) * density
                radii[i] = scene.radius(i) * camera.zoom * density
            }
            if (frozen == null)
                drawMarks(scene, centers, radii, neighbors, focus, camera.zoom, scheme)
            if (!showLabels) return@Canvas
            val viewport = Rect(Offset.Zero, size)
            val gap = 6.dp.toPx()
            val padding = 1.dp.toPx()
            thinLabels(
                labelOrder,
                viewport,
                { i ->
                    val c = centers[i]
                    val r = radii[i]
                    if (
                        (camera.zoom < 2.5f && !neighbors[i]) ||
                            c.x + r < 0 ||
                            c.x - r > size.width ||
                            c.y + r < 0 ||
                            c.y - r > size.height
                    )
                        null
                    else {
                        val label = labels[i].size
                        val left = c.x - label.width / 2f
                        val top = c.y + r + gap
                        Rect(
                                left - padding,
                                top - padding,
                                left + label.width + padding,
                                top + label.height + padding,
                            )
                            .takeUnless {
                                it.overlaps(
                                    Rect(
                                        scene.legend.left * density,
                                        0f,
                                        scene.legend.right * density,
                                        scene.legend.bottom * density,
                                    )
                                )
                            }
                    }
                },
            ) { i, rect ->
                drawText(
                    labels[i],
                    color = scheme.fg.dim(if (focus != null && !neighbors[i]) .3f else 1f),
                    topLeft = rect.topLeft + Offset(padding, padding),
                )
            }
        }
    }
}

/**
 * Freeze the layout for a two-finger gesture. Camera updates transform a single cached layer
 * including off-screen marks. The independent label canvas keeps text at native resolution.
 */
@Composable
private fun GestureMarks(
    scene: GraphScene,
    points: List<GraphPoint>,
    neighbors: BooleanArray,
    scheme: Palette,
) {
    val density = LocalDensity.current.density
    val bounds =
        remember(points) {
            Rect(
                points.indices.minOf { points[it].x - scene.radii[it] } - 4f,
                points.indices.minOf { points[it].y - scene.radii[it] } - 4f,
                points.indices.maxOf { points[it].x + scene.radii[it] } + 4f,
                points.indices.maxOf { points[it].y + scene.radii[it] } + 4f,
            )
        }
    val pixelsPerUnit =
        remember(points, density) {
            minOf(
                (scene.camera.value?.zoom ?: 1f) * density,
                2048f / maxOf(bounds.width, bounds.height),
            )
        }
    val centers =
        remember(points, pixelsPerUnit) {
            Array(points.size) { (points[it].offset() - bounds.topLeft) * pixelsPerUnit }
        }
    val radii =
        remember(scene, pixelsPerUnit) {
            FloatArray(points.size) { scene.radii[it] * pixelsPerUnit }
        }
    // Keep a cached stroke at least one screen dp throughout this zoom interval.
    val minimumZoom by
        remember(scene) {
            derivedStateOf {
                val zoom = scene.camera.value?.zoom ?: 1f
                Math.scalb(1f, Math.getExponent(zoom))
            }
        }
    Canvas(
        Modifier.layout { measurable, constraints ->
            val w = ceil(bounds.width * pixelsPerUnit).toInt().coerceAtLeast(1)
            val h = ceil(bounds.height * pixelsPerUnit).toInt().coerceAtLeast(1)
            val marks = measurable.measure(Constraints.fixed(w, h))
            layout(constraints.maxWidth, constraints.maxHeight) {
                marks.placeWithLayer(0, 0) {
                    val camera = scene.camera.value ?: return@placeWithLayer
                    val origin = camera.screen(bounds.topLeft, scene.viewport) * density
                    transformOrigin = TransformOrigin(0f, 0f)
                    translationX = origin.x
                    translationY = origin.y
                    scaleX = camera.zoom * density / pixelsPerUnit
                    scaleY = scaleX
                    compositingStrategy = CompositingStrategy.Offscreen
                }
            }
        }
    ) {
        drawMarks(
            scene,
            centers,
            radii,
            neighbors,
            null,
            pixelsPerUnit / density,
            scheme,
            pixelsPerUnit / minimumZoom,
        )
    }
}

private fun DrawScope.drawMarks(
    scene: GraphScene,
    centers: Array<Offset>,
    radii: FloatArray,
    neighbors: BooleanArray,
    focus: Int?,
    zoom: Float,
    scheme: Palette,
    minimumStroke: Float = density,
) {
    val model = scene.model
    val ordinary = edgeColor(model.edge.color.color(scheme.muted), scheme.bg)
    for (edge in model.edges) {
        val a = edge.source.toInt()
        val b = edge.target.toInt()
        val incident = focus == a || focus == b
        val style =
            when {
                !incident -> model.edge
                edge.reciprocal -> model.both
                focus == a -> model.outgoing
                else -> model.incoming
            }
        val color =
            if (incident) style.color.color(scheme.info)
            else ordinary.dim(if (focus == null) 1f else .25f)
        if (style.width <= 0f) continue
        val start = centers[a]
        val end = centers[b]
        val stroke = maxOf(style.width * density, minimumStroke)
        drawLine(color, start, end, stroke)
        if (model.arrows) {
            val direction = (end - start) / (end - start).getDistance().coerceAtLeast(.001f)
            val tip = end - direction * radii[b]
            val length = (6f * zoom).coerceIn(3f, 10f) * density
            val base = tip - direction * length
            val wing = Offset(-direction.y, direction.x) * (.55f * length)
            drawLine(color, base + wing, tip, stroke)
            drawLine(color, base - wing, tip, stroke)
        }
    }
    model.nodes.forEachIndexed { i, node ->
        val base = node.color.color(if (node.orphan) scheme.muted else scheme.accent)
        val dim = if (focus != null && !neighbors[i]) .16f else 1f
        val fill =
            if (focus == i) node.pressedColor.color(lerp(base, scheme.warning, .4f)) else base
        drawCircle(fill.dim(dim), radii[i], centers[i])
        val border = if (focus == i) node.pressedBorder else node.border
        val width = if (focus == i) node.pressedBorderWidth else node.borderWidth
        if (width > 0)
            drawCircle(
                border.color(scheme.faint).dim(dim),
                radii[i],
                centers[i],
                style = Stroke(width * density),
            )
    }
}

private fun edgeColor(tint: Color, canvas: Color): Color {
    val background = canvas.luminance()
    fun contrast(color: Color): Float {
        val value = color.luminance()
        return (maxOf(value, background) + .05f) / (minOf(value, background) + .05f)
    }
    val foreground =
        if (contrast(tint.copy(alpha = 1f)) >= 3f) tint.copy(alpha = 1f)
        else if (background > .179f) Color.Black else Color.White
    var low = 0f
    var high = 1f
    repeat(8) {
        val middle = (low + high) / 2
        if (contrast(lerp(canvas, foreground, middle)) < 3f) low = middle else high = middle
    }
    return lerp(canvas, foreground, high)
}
