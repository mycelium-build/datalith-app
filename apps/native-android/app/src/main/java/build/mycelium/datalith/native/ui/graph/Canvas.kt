package build.mycelium.datalith.native.ui.graph

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import build.mycelium.datalith.core.GraphFrame
import build.mycelium.datalith.core.GraphModel
import build.mycelium.datalith.core.GraphTint
import build.mycelium.datalith.native.theme.colors

internal fun GraphTint?.color(fallback: Color): Color =
    this?.let { Color(it.red, it.green, it.blue, it.alpha) } ?: fallback

private fun Color.dim(factor: Float) = copy(alpha = alpha * factor)

/** Edge roles in a frame: 0 an ordinary edge, 1 outgoing, 2 incoming, 3 both ways. */
private fun GraphFrame.roles(edges: Int): ByteArray =
    ByteArray(edges).also { roles ->
        for (i in outgoing) roles[i.toInt()] = 1
        for (i in incoming) roles[i.toInt()] = 2
        for (i in both) roles[i.toInt()] = 3
    }

/** One frame of the core's graph: edges, then nodes, then the labels the core placed. */
@Composable
internal fun GraphCanvas(
    model: GraphModel,
    frame: () -> GraphFrame,
    labels: List<TextLayoutResult>,
    modifier: Modifier,
) {
    val scheme = colors
    val ordinary = remember(model, scheme) { model.edge.color.color(scheme.token("border").dim(.65f)) }
    Canvas(modifier.background(scheme.bg)) {
        // Read here, the frame redraws the canvas only: nothing recomposes per frame.
        val frame = frame()
        val d = density
        val selected = frame.selected?.toInt()
        val dimmed = frame.dimmed
        val roles = frame.roles(model.edges.size)
        for ((e, edge) in model.edges.withIndex()) {
            val a = edge.source.toInt()
            val b = edge.target.toInt()
            val role = roles[e].toInt()
            val style =
                when (role) {
                    1 -> model.outgoing
                    2 -> model.incoming
                    3 -> model.both
                    else -> model.edge
                }
            if (style.width <= 0f) continue
            val color =
                if (role != 0) style.color.color(scheme.info)
                else ordinary.dim(if (selected == null) 1f else .25f)
            val start = frame.center(a) * d
            val end = frame.center(b) * d
            val stroke = maxOf(style.width * d, 1.25f * d)
            drawLine(color, start, end, stroke)
            if (model.arrows) {
                val direction = (end - start) / (end - start).getDistance().coerceAtLeast(.001f)
                val tip = end - direction * (frame.radii[b] * d)
                val length = (6f * frame.zoom).coerceIn(3f, 10f) * d
                val base = tip - direction * length
                val wing = Offset(-direction.y, direction.x) * (.55f * length)
                drawLine(color, base + wing, tip, stroke)
                drawLine(color, base - wing, tip, stroke)
            }
        }
        for ((i, node) in model.nodes.withIndex()) {
            val centre = frame.center(i) * d
            val radius = frame.radii[i] * d
            val base = node.color.color(if (node.orphan) scheme.muted else scheme.accent)
            val dim = if (dimmed.isNotEmpty() && dimmed[i]) .16f else 1f
            val fill =
                if (selected == i) node.pressedColor.color(lerp(base, scheme.warning, .4f)) else base
            drawCircle(fill.dim(dim), radius, centre)
            val border = if (selected == i) node.pressedBorder else node.border
            val width = if (selected == i) node.pressedBorderWidth else node.borderWidth
            if (width > 0)
                drawCircle(
                    border.color(scheme.faint).dim(dim),
                    radius,
                    centre,
                    style = Stroke(width * d),
                )
        }
        for (label in frame.labels) {
            val i = label.node.toInt()
            val layout = labels.getOrNull(i) ?: continue
            drawText(
                layout,
                color = scheme.fg.dim(if (dimmed.isNotEmpty() && dimmed[i]) .3f else 1f),
                topLeft = Offset(label.x * d, label.y * d),
            )
        }
    }
}
