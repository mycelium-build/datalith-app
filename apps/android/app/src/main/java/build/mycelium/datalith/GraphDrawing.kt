package build.mycelium.datalith

import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.toArgb
import build.mycelium.datalith.core.*
import kotlin.math.*

internal class GraphNames {
    var chosen = emptySet<Int>()
    private var held: Int? = null
    private var settling = false
    private var camera: GraphCamera? = null
    private var focus: Int? = null

    fun needsLayout(frame: Picture): Boolean {
        val pin = frame.focus.takeIf { frame.held }
        val update = when {
            camera == null || pin != held || focus != frame.focus -> true
            pin != null -> false
            frame.settling -> frame.opacity < 1f
            else -> settling || camera != frame.camera
        }
        held = pin
        focus = frame.focus
        settling = frame.settling
        camera = frame.camera
        return update
    }
}

internal class GraphDrawing(
    private val picture: Picture, val model: GraphModel, val colors: Colors, val canvas: android.graphics.Canvas,
    val paint: Paint, val width: Float, val height: Float, val light: Lighting, val visibility: IntArray,
    private val batch: FloatArray, private val names: GraphNames = GraphNames(),
) {
    private val moving = picture.moving && picture.focus == null && light.neutral && model.nodes.size >= GraphStyle.dense
    private val camera = picture.camera
    private val held = picture.held
    private val focus = picture.focus
    private val center = Offset(width / 2, height / 2)
    private fun point(i: Int) = center + picture.point(i)
    private fun size(i: Int): Float {
        val node = model.nodes[i]
        val radius = GraphStyle.radius(node, camera.zoom)
        return if (held && i == focus) radius * node.hoverSize else radius
    }
    private val strokeColor = GraphStyle.links(colors, model, camera.zoom)
    private val strokeWidth = model.edgeWidth ?: GraphStyle.thin
    private val overview = model.nodes.size >= GraphStyle.dense && camera.zoom < .30f
    var fading = false
        private set
    val styles = listOf(model.stroke, model.outgoing, model.incoming, model.both, model.stroke)
    val lines = Array(if (moving) 0 else styles.size) { Path() }
    val arrows = Array(if (model.arrow) lines.size else 0) { Path() }
    private val margin = max(if (model.arrow) 12f else 1f, styles.maxOf { it.width } * camera.zoom)
    val viewport = RectF(0f, 0f, width, height)
    val obstacles = ArrayList<RectF>()

    private var dim = 1f

    fun draw(legend: Offset) {
        if (moving) {
            movingEdges()
            movingNodes()
        } else {
            edges()
            strokes()
            obstacles.add(RectF(0f, 0f, legend.x, legend.y))
            if (picture.labels.isEmpty() || model.nodes.size >= GraphStyle.dense) nodes()
            captions()
        }
    }

    fun overlay(legend: Offset) {
        val active = light.highlighted
        if (active != null) {
            canvas.drawColor(colors.surface.copy(alpha = .78f * light.amount).toArgb())
            edges(active)
            strokes()
            for (i in active) node(i)
        }
        obstacles.add(RectF(0f, 0f, legend.x, legend.y))
        captions()
    }

    private fun outside(a: Offset, b: Offset) =
        max(a.x, b.x) < -margin || min(a.x, b.x) > width + margin ||
            max(a.y, b.y) < -margin || min(a.y, b.y) > height + margin

    private fun movingEdges() {
        var count = 0
        for (edge in model.edges) {
            val a = point(edge.source.toInt())
            val b = point(edge.target.toInt())
            if (outside(a, b)) continue
            batch[count++] = a.x
            batch[count++] = a.y
            batch[count++] = b.x
            batch[count++] = b.y
        }
        paint.color = strokeColor.toArgb()
        paint.strokeWidth = strokeWidth
        paint.style = Paint.Style.STROKE
        canvas.drawLines(batch, 0, count, paint)
    }

    private fun movingNodes() {
        paint.strokeCap = Paint.Cap.ROUND
        var count = 0
        model.nodes.forEachIndexed { i, node ->
            val p = point(i)
            val r = size(i)
            if (!viewport.intersects(p.x - r, p.y - r, p.x + r, p.y + r)) return@forEachIndexed
            val color = (node.color?.let(::rgba) ?: if (node.orphan) colors.textMuted else colors.accent)
                .copy(alpha = 1f).toArgb()
            if (count > 0 && (paint.color != color || paint.strokeWidth != r * 2)) {
                canvas.drawPoints(batch, 0, count, paint)
                count = 0
            }
            paint.color = color
            paint.strokeWidth = r * 2
            batch[count++] = p.x
            batch[count++] = p.y
        }
        if (count > 0) canvas.drawPoints(batch, 0, count, paint)
        paint.strokeCap = Paint.Cap.BUTT
    }

    private fun edges(active: Set<Int>? = null) {
        for (edge in model.edges) {
            val a = edge.source.toInt()
            val b = edge.target.toInt()
            if (active != null && (a !in active || b !in active)) continue
            if (outside(point(a), point(b))) continue
            val alpha = min(opacity(a), opacity(b))
            dim = min(dim, alpha)
            val slot = when {
                alpha < 1f -> 4
                a != light.focus && b != light.focus -> 0
                edge.reciprocal -> 3
                a == light.focus -> 1
                else -> 2
            }
            val start = point(a)
            val end = point(b)
            lines[slot].moveTo(start.x, start.y)
            lines[slot].lineTo(end.x, end.y)
            if (model.arrow) {
                val delta = end - start
                val distance = delta.getDistance()
                if (distance <= size(a) + size(b)) continue
                val unit = delta / distance
                val tip = end - unit * size(b)
                val length = (6 * camera.zoom).coerceIn(3f, 10f)
                val base = tip - unit * length
                val wing = Offset(-unit.y, unit.x) * (length * .55f)
                arrows[slot].apply {
                    moveTo(tip.x, tip.y)
                    lineTo(base.x + wing.x, base.y + wing.y)
                    lineTo(base.x - wing.x, base.y - wing.y)
                    close()
                }
            }
        }
    }

    private fun strokes() {
        styles.forEachIndexed { index, stroke ->
            val color = when (index) {
                1, 2, 3 -> lerp(strokeColor, stroke.color?.let(::rgba) ?: colors.accent, light.amount)
                4 -> strokeColor.copy(alpha = dim * strokeColor.alpha)
                else -> strokeColor
            }
            paint.color = color.toArgb()
            paint.strokeWidth = if (index in 1..3 && stroke.width != model.stroke.width) stroke.width else strokeWidth
            paint.style = Paint.Style.STROKE
            canvas.drawPath(lines[index], paint)
            paint.style = Paint.Style.FILL
            if (model.arrow) canvas.drawPath(arrows[index], paint)
        }
    }

    private fun opacity(i: Int) = light.opacity(i)

    private fun nodes() {
        for (i in model.nodes.indices) node(i)
    }

    private fun node(i: Int) {
        val node = model.nodes[i]
        val p = point(i)
        val r = size(i)
        if (!viewport.intersects(p.x - r, p.y - r, p.x + r, p.y + r)) return
        val base = node.color?.let(::rgba) ?: if (node.orphan) colors.textMuted else colors.accent
        val ink = if (i == light.focus) lerp(base, node.hoverColor?.let(::rgba) ?: colors.accent, light.amount) else base
        val border = if (held && i == focus) node.hoverBorder else node.border
        paint.style = Paint.Style.FILL
        paint.color = ink.copy(alpha = opacity(i) * ink.alpha).toArgb()
        canvas.drawCircle(p.x, p.y, r, paint)
        if (border.width > 0) {
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = border.width * camera.zoom
            paint.color = (border.color?.let(::rgba) ?: colors.border).copy(alpha = opacity(i)).toArgb()
            canvas.drawCircle(p.x, p.y, r, paint)
        }
    }

    private fun captions() {
        if (picture.labels.isEmpty()) return
        val inset = GraphStyle.clearance + GraphStyle.halo / 2
        viewport.inset(inset, inset)
        if (names.needsLayout(picture)) names.chosen = chooseNames()
        for (i in picture.labels) {
            val show = i in names.chosen
            if (!show && visibility[i] == 0) continue
            val alpha = fade(i, show) * opacity(i)
            if (alpha <= 0f) continue
            val box = labelBox(i)
            if (viewport.contains(box)) text(model.nodes[i], box.left, box.top - paint.ascent(), alpha)
        }
        viewport.set(0f, 0f, width, height)
        // A hub label can cross a lesser dot. Keep that dot visible through the halo.
        if (model.nodes.size < GraphStyle.dense) nodes()
    }

    private fun chooseNames(): Set<Int> {
        val chosen = linkedSetOf<Int>()
        val hubs = picture.labels.take(10).filterNot { model.nodes[it].orphan }
        val dots = if (overview) emptyList() else visibleDots()
        fun place(i: Int) {
            if (!viewport.contains(point(i).x, point(i).y)) return
            val box = labelBox(i)
            if (!viewport.contains(box)) return
            val gap = if (i in names.chosen) .25f else 1.5f
            box.inset(-gap, -gap)
            if (obstacles.any { RectF.intersects(box, it) }) return
            val neighbour = held && (i == focus || i in picture.neighbours)
            if (dots.any { (dot, index) ->
                    val obstacle = if (neighbour) index == focus || index in picture.neighbours
                        else index in hubs || i !in hubs
                    obstacle && RectF.intersects(box, dot)
                }) return
            chosen.add(i)
            obstacles.add(box)
        }
        focus?.let(::place)
        if (focus != null) {
            for (i in picture.labels) {
                if (chosen.size >= 13) break
                if (i in picture.neighbours) place(i)
            }
        }
        val limit = if (overview) max(6, chosen.size) else Int.MAX_VALUE
        for (i in picture.labels) {
            if (chosen.size >= limit) break
            if (i != focus && i !in picture.neighbours) place(i)
        }
        return chosen
    }

    private fun visibleDots() = buildList {
        for (i in model.nodes.indices) {
            val p = point(i)
            val r = size(i)
            if (viewport.intersects(p.x-r, p.y-r, p.x+r, p.y+r))
                add(RectF(p.x-r, p.y-r, p.x+r, p.y+r) to i)
        }
    }

    private fun labelBox(i: Int): RectF {
        val p = point(i)
        val w = paint.measureText(model.nodes[i].label) / 2
        val y = p.y + size(i) + 3f
        return RectF(p.x - w, y, p.x + w, y + paint.descent() - paint.ascent())
    }

    private fun fade(i: Int, visible: Boolean): Float {
        val duration = GraphStyle.fadeMillis
        val step = if (visible) picture.elapsedMs else -picture.elapsedMs
        visibility[i] = (visibility[i] + step).coerceIn(0, duration)
        if (visibility[i] in 1 until duration) fading = true
        return visibility[i].toFloat() / duration
    }

    private fun text(node: GraphNode, x: Float, y: Float, alpha: Float) {
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = GraphStyle.halo
        paint.strokeJoin = Paint.Join.ROUND
        paint.color = colors.surface.copy(alpha = alpha).toArgb()
        canvas.drawText(node.label, x, y, paint)
        paint.style = Paint.Style.FILL
        paint.color = (if (node.orphan) colors.textMuted else colors.text).copy(alpha = alpha).toArgb()
        canvas.drawText(node.label, x, y, paint)
    }
}
