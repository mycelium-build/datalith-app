package build.mycelium.datalith.native.ui.graph

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import kotlin.math.min
import uniffi.datalith_android_ffi.GraphPoint

/** Camera center in layout coordinates. The viewport and touch coordinates use dp. */
internal data class GraphCamera(val center: Offset = Offset.Zero, val zoom: Float = 1f) {
    fun world(screen: Offset, viewport: Offset) = center + (screen - viewport / 2f) / zoom

    fun screen(world: Offset, viewport: Offset) = viewport / 2f + (world - center) * zoom

    fun transform(previous: Offset, current: Offset, scale: Float, viewport: Offset): GraphCamera {
        val next = (zoom * scale).coerceIn(.1f, 8f)
        return GraphCamera(world(previous, viewport) - (current - viewport / 2f) / next, next)
    }
}

internal fun GraphPoint.offset() = Offset(x, y)

internal fun fitCamera(points: List<GraphPoint>, radii: FloatArray, viewport: Offset): GraphCamera {
    var left = Float.POSITIVE_INFINITY
    var top = left
    var right = Float.NEGATIVE_INFINITY
    var bottom = right
    for (i in points.indices) {
        val p = points[i]
        val r = radii[i]
        left = minOf(left, p.x - r)
        right = maxOf(right, p.x + r)
        top = minOf(top, p.y - r)
        bottom = maxOf(bottom, p.y + r)
    }
    val zoom = min((viewport.x - 64f) / (right - left), (viewport.y - 64f) / (bottom - top))
    return GraphCamera(Offset((left + right) / 2, (top + bottom) / 2), zoom.coerceIn(.1f, 1.5f))
}

/** Match the painted circles in reverse draw order. Blank pixels belong to shell gestures. */
internal fun hitNode(points: List<GraphPoint>, world: Offset, radius: (Int) -> Float): Int? =
    points.indices.reversed().firstOrNull { i ->
        val r = radius(i)
        (points[i].offset() - world).getDistanceSquared() <= r * r
    }

/** Candidates arrive in display priority order. Occupied rectangles include the label padding. */
internal fun thinLabels(
    order: Iterable<Int>,
    viewport: Rect,
    bounds: (Int) -> Rect?,
    draw: (Int, Rect) -> Unit,
) {
    val occupied = mutableListOf<Rect>()
    for (i in order) {
        val rect = bounds(i) ?: continue
        if (!viewport.overlaps(rect) || occupied.any { it.overlaps(rect) }) continue
        occupied += rect
        draw(i, rect)
    }
}
