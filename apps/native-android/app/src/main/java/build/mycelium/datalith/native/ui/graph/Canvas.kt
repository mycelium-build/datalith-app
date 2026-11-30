package build.mycelium.datalith.native.ui.graph

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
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
    Canvas(modifier.background(scheme.bg)) {
        val camera = scene.camera.value ?: return@Canvas
        for (i in centers.indices) {
            centers[i] = camera.screen(scene.point(i), scene.viewport) * density
            radii[i] = scene.radius(i) * camera.zoom * density
        }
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
                else style.color.color(scheme.muted).dim(if (focus == null) .35f else .35f * .16f)
            if (style.width <= 0f) continue
            val start = centers[a]
            val end = centers[b]
            val stroke = style.width * density
            drawLine(color, start, end, stroke)
            if (model.arrows) {
                val direction = (end - start) / (end - start).getDistance().coerceAtLeast(.001f)
                val tip = end - direction * radii[b]
                val length = (6f * camera.zoom).coerceIn(3f, 10f) * density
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
        if (focus == null && camera.zoom < 2.5f) return@Canvas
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
