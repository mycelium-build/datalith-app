package build.mycelium.datalith

import androidx.core.graphics.withScale
import android.animation.ValueAnimator
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.IntSize
import build.mycelium.datalith.core.*
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.*
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel

private val GraphCamera.pan get() = Offset(panX, panY)

private class Picture(
    val points: FloatArray, val camera: GraphCamera, val focus: Int?, val held: Boolean,
    val neighbours: Set<Int>, val labels: List<Int>,
) {
    fun point(i: Int) = Offset(points[i * 2], points[i * 2 + 1]) * camera.zoom + camera.pan
}

private class Scene(val graph: MobileGraph, val model: GraphModel, path: String?) {
    private val current = model.nodes.indexOfFirst { it.path == path }.takeIf { it >= 0 }
    private val ranked = model.nodes.indices.sortedByDescending { model.nodes[it].radius }
    private val updates = Channel<Unit>(Channel.CONFLATED)
    private var camera = GraphCamera(1f, 0f, 0f)
    private var fitting = true
    private var move: Pair<Int, Offset>? = null
    var pinned: Int? = null
    var held: Int? = null
    var picture by mutableStateOf<Picture?>(null)
    var velocity = Offset.Zero
    var zoomSpeed = 0f
    var pivot = Offset.Zero

    fun refresh() { updates.trySend(Unit) }
    fun stop() { velocity = Offset.Zero; zoomSpeed = 0f }
    fun fit() { stop(); fitting = true; refresh() }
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
        fitting = false
        move = i to (point - camera.pan) / camera.zoom
        refresh()
    }

    suspend fun run(width: Float, height: Float, legend: Offset, reduced: Boolean) {
        var sleeping = false
        var previous = 0L
        fit()
        while (currentCoroutineContext().isActive) {
            if (sleeping && velocity == Offset.Zero && zoomSpeed == 0f) updates.receive()
            val now = withFrameNanos { it }
            val dt = ((now - previous) / 1e9f).coerceAtMost(.04f)
            previous = now
            if (!reduced && (velocity.getDistance() > 4f || abs(zoomSpeed) > .02f)) {
                val next = pivot + velocity * dt
                transform(pivot, next, exp(zoomSpeed * dt))
                velocity *= exp(-6 * dt)
                zoomSpeed *= exp(-9 * dt)
                pivot = next
            } else stop()
            val movement = move
            move = null
            val focus = held ?: current
            val pressed = held != null
            val pin = pinned?.toUInt()
            val auto = fitting
            val view = camera
            val (frame, settled) = withContext(Dispatchers.Default) {
                if (movement != null) graph.moveNode(movement.first.toUInt(), movement.second.x, movement.second.y)
                val result = graph.advance(if (sleeping && movement == null) 0u else 4000u, pin)
                val data = ByteBuffer.wrap(result.positions).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer()
                val points = FloatArray(data.remaining()).also { data.get(it) }
                var lens = if (auto) graph.fit(width, height) else view
                if (auto && legend.x > 0 && model.nodes.indices.any {
                    points[2 * it] * lens.zoom + lens.panX > width / 2 - legend.x - Tokens.space4.value &&
                        points[2 * it + 1] * lens.zoom + lens.panY < legend.y + Tokens.space4.value - height / 2
                }) {
                    val left = graph.fit(width - legend.x, height)
                    val below = graph.fit(width, height - legend.y)
                    lens = if (left.zoom > below.zoom) left.copy(panX = left.panX - legend.x / 2)
                        else below.copy(panY = below.panY + legend.y / 2)
                }
                val neighbours = if (focus == null) emptySet() else graph.neighbours(focus.toUInt()).map { it.toInt() }.toSet()
                val visible = graph.labels(lens, width, height, null).map { it.toInt() }
                val candidates = visible.ifEmpty { ranked.take((width * height * min(lens.zoom, 2f) / 14000).toInt()) }
                val labels = (listOfNotNull(focus) + neighbours + candidates).distinct()
                Picture(points, lens, focus, pressed, neighbours, labels) to result.settled
            }
            if (fitting) camera = frame.camera
            picture = frame
            sleeping = settled || reduced
        }
    }
}

@Composable
internal fun BaseGraph(vault: Vault, page: BaseRows) {
    val context = LocalContext.current
    val accessibility = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    var spoken by remember { mutableStateOf(accessibility.isTouchExplorationEnabled) }
    DisposableEffect(accessibility) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { spoken = it }
        accessibility.addTouchExplorationStateChangeListener(listener)
        onDispose { accessibility.removeTouchExplorationStateChangeListener(listener) }
    }
    val path = (vault.forward.lastOrNull() ?: vault.back.lastOrNull())?.entry?.path
    val scene = key(page) { produceState<Scene?>(null) {
        value = withContext(Dispatchers.Default) { page.request.graph()?.let { Scene(it, it.model(), path) } }
    }.value }
    if (scene == null) { LinearProgressIndicator(); return }
    fun open(node: GraphNode) {
        val file = vault.entries.firstOrNull { it.path == node.path && it.openable }
        if (file != null) vault.select(file) else vault.error = text(TextKey.GRAPH_OPEN_FAILED)
    }
    if (!vault.editing) Commands(vault) {
        bind(android.view.KeyEvent.KEYCODE_EQUALS, TextKey.ZOOM_IN) { scene.transform(Offset.Zero, Offset.Zero, 1.25f) }
        bind(android.view.KeyEvent.KEYCODE_MINUS, TextKey.ZOOM_OUT) { scene.transform(Offset.Zero, Offset.Zero, .8f) }
        bind(android.view.KeyEvent.KEYCODE_0, TextKey.FIT_GRAPH, ALT) { scene.fit() }
    }
    val model = scene.model
    val fonts = LocalFonts.current
    val plex = fonts.families.getValue(Face.PLEX)
    val caption = fonts.body(14).copy(fontFamily = plex)
    val style = fonts.body(12).copy(fontFamily = plex)
    val palette = colors()
    val scale = LocalDensity.current.density
    val paint = remember(context, style, LocalDensity.current) {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = Typeface.createFromAsset(context.assets, "fonts/IBMPlexSans/IBMPlexSans-Regular.ttf")
        }
    }
    paint.textSize = with(LocalDensity.current) { style.fontSize.toPx() / scale }
    val feedback = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = Tokens.rowAndroid * 2)) {
        if (spoken) {
            LazyColumn(Modifier.fillMaxSize()) {
                items(model.nodes, key = { it.path }) { node ->
                    ListItem(onClick = { open(node) }, supportingContent = { Text(node.path, style = caption) }) {
                        Text(node.label, style = caption)
                    }
                }
            }
            return@BoxWithConstraints
        }
        val wide = maxWidth >= Tokens.measure * .8f
        var expanded by remember(wide) { mutableStateOf(wide) }
        var legend by remember(scene) { mutableStateOf(IntSize.Zero) }
        val width = maxWidth.value
        val height = maxHeight.value
        val area = Offset(legend.width / scale, legend.height / scale)
        if (!vault.showFiles && vault.foreground && width > 0 && height > 0) {
            LaunchedEffect(scene, width, height, area) {
                scene.run(width, height, area, !ValueAnimator.areAnimatorsEnabled())
            }
        }
        Canvas(Modifier.fillMaxSize().testTag("base-graph").pointerInput(scene, scale) {
            awaitEachGesture {
                val down = awaitFirstDown(false, PointerEventPass.Initial)
                // Leave a strip inside Android's system edge for the file drawer.
                if (down.position.x < Tokens.rowAndroid.toPx()) return@awaitEachGesture
                vault.childDrag = true
                scene.stop()
                val center = Offset(size.width / 2f, size.height / 2f)
                val start = (down.position - center) / scale
                scene.pinned = scene.hit(start)
                scene.refresh()
                var moved = false
                var last = down.uptimeMillis
                var speed = Offset.Zero
                var magnification = 0f
                val press = scene.pinned?.let { node -> scope.launch {
                    delay(viewConfiguration.longPressTimeoutMillis)
                    scene.held = node
                    feedback.performHapticFeedback(HapticFeedbackType.LongPress)
                    scene.refresh()
                } }
                try {
                    while (true) {
                        val event = awaitPointerEvent()
                        if (event.changes.any { it.isConsumed }) break
                        val finger = event.changes.first()
                        if (event.changes.none { it.pressed }) {
                            val node = scene.pinned
                            if (!moved && scene.held == null && node != null) open(model.nodes[node])
                            if (node == null && moved && finger.uptimeMillis - last < 90) {
                                scene.velocity = speed
                                scene.zoomSpeed = magnification.coerceIn(-4f, 4f)
                            }
                            break
                        }
                        if (event.changes.size > 1) {
                            scene.pinned = null
                            scene.held = null
                            moved = true
                        }
                        if (!moved && (finger.position - down.position).getDistance() <= viewConfiguration.touchSlop) continue
                        moved = true
                        press?.cancel()
                        val node = scene.pinned
                        if (node != null) scene.drag(node, (finger.position - center) / scale)
                        else {
                            val from = (event.calculateCentroid(false) - center) / scale
                            val to = (event.calculateCentroid(true) - center) / scale
                            val zoom = event.calculateZoom()
                            if (from.isSpecified && to.isSpecified && zoom > 0) {
                                scene.transform(from, to, zoom)
                                val dt = max(.004f, (finger.uptimeMillis - last) / 1000f)
                                speed = speed * .6f + (to - from) * (.4f / dt)
                                magnification = magnification * .6f + ln(zoom) * (.4f / dt)
                                scene.pivot = to
                            }
                        }
                        last = finger.uptimeMillis
                        event.changes.forEach { it.consume() }
                    }
                } finally {
                    press?.cancel()
                    scene.pinned = null
                    scene.held = null
                    scene.refresh()
                }
            }
        }) {
            val frame = scene.picture ?: return@Canvas
            drawIntoCanvas { target ->
                val canvas = target.nativeCanvas
                canvas.withScale(scale, scale) {
                    clipRect(0f, 0f, width, height)
                    clipOutRect(width - area.x, 0f, width, area.y)
                    frame.draw(this, model, palette, paint, width, height, area)
                }
            }
        }
        Tool(TextKey.FIT_GRAPH, "maximize") { scene.fit() }
        if (model.legend.isNotEmpty() || model.summaries.isNotEmpty()) {
            val limit = minOf(Tokens.rowAndroid * 6, maxHeight / 2)
            Column(Modifier.align(Alignment.TopEnd).widthIn(max = minOf(Tokens.measure / 3, maxWidth / 2))
                .onSizeChanged { legend = it }.padding(horizontal = Tokens.space3)) {
                TextButton({ expanded = !expanded }, colors = neutralButtonColors()) {
                    Text(text(TextKey.LEGEND), style = caption)
                    Pixel(if (expanded) "chevron-up" else "chevron-down", Tokens.iconSm)
                }
                if (expanded) Column(Modifier.heightIn(max = limit).verticalScroll(rememberScrollState())) {
                    model.legend.forEach { item ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Canvas(Modifier.size(Tokens.space2)) { drawCircle(rgba(item.color ?: palette.accent)) }
                            Text(item.name, Modifier.padding(start = Tokens.space2), style = caption)
                        }
                    }
                    model.summaries.forEach { Text(it, color = rgba(palette.textMuted), style = caption) }
                }
            }
        }
    }
}

private fun Picture.draw(canvas: android.graphics.Canvas, model: GraphModel, colors: Palette,
    paint: Paint, width: Float, height: Float, legend: Offset) {
    val center = Offset(width / 2, height / 2)
    val points = Array(model.nodes.size) { center + point(it) }
    val radius = FloatArray(points.size) {
        val node = model.nodes[it]
        max(1f, node.radius * camera.zoom * if (held && it == focus) node.hoverSize else 1f)
    }
    val styles = listOf(model.stroke, model.outgoing, model.incoming, model.both)
    val lines = Array(4) { Path() }
    val arrows = Array(4) { Path() }
    for (edge in model.edges) {
        val a = edge.source.toInt()
        val b = edge.target.toInt()
        val slot = when {
            a != focus && b != focus -> 0
            edge.reciprocal -> 3
            a == focus -> 1
            else -> 2
        }
        val start = points[a]
        val end = points[b]
        lines[slot].moveTo(start.x, start.y)
        lines[slot].lineTo(end.x, end.y)
        if (model.arrow) {
            val delta = end - start
            val distance = delta.getDistance()
            if (distance <= radius[a] + radius[b]) continue
            val unit = delta / distance
            val tip = end - unit * radius[b]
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
    styles.forEachIndexed { index, stroke ->
        val color = rgba(stroke.color ?: if (index == 0) colors.border else colors.accent)
        paint.color = color.copy(alpha = when {
            index == 0 && focus != null -> .16f
            index == 0 && stroke.color == null -> .65f
            else -> color.alpha
        }).toArgb()
        paint.strokeWidth = max(.35f, stroke.width * camera.zoom)
        paint.style = Paint.Style.STROKE
        canvas.drawPath(lines[index], paint)
        paint.style = Paint.Style.FILL
        if (model.arrow) canvas.drawPath(arrows[index], paint)
    }
    val viewport = RectF(0f, 0f, width, height)
    val obstacles = ArrayList<RectF>()
    obstacles.add(RectF(width - legend.x, 0f, width, legend.y))
    model.nodes.forEachIndexed { i, node ->
        val p = points[i]
        val r = radius[i]
        if (!viewport.intersects(p.x - r, p.y - r, p.x + r, p.y + r)) return@forEachIndexed
        obstacles.add(RectF(p.x - r, p.y - r, p.x + r, p.y + r))
        val alpha = if (focus != null && focus != i && i !in neighbours) .2f else 1f
        val base = node.color ?: if (node.orphan) colors.textMuted else colors.accent
        val pressed = held && i == focus
        val border = if (pressed) node.hoverBorder else node.border
        paint.style = Paint.Style.FILL
        paint.color = rgba(if (pressed) node.hoverColor ?: base else base).copy(alpha = alpha).toArgb()
        canvas.drawCircle(p.x, p.y, r, paint)
        paint.style = Paint.Style.STROKE
        if (border.width > 0) {
            paint.strokeWidth = border.width * camera.zoom
            paint.color = rgba(border.color ?: colors.border).copy(alpha = alpha).toArgb()
            canvas.drawCircle(p.x, p.y, r, paint)
        }
        if (i == focus) {
            paint.strokeWidth = Tokens.borderWidth.value
            paint.color = rgba(colors.accent).toArgb()
            canvas.drawCircle(p.x, p.y, r + Tokens.space1.value, paint)
        }
    }
    paint.style = Paint.Style.FILL
    val h = paint.descent() - paint.ascent()
    for (i in labels) {
        val p = points[i]
        if (!viewport.contains(p.x, p.y)) continue
        val label = model.nodes[i].label
        val w = paint.measureText(label)
        val x = (p.x - w / 2).coerceIn(0f, max(0f, width - w))
        val gap = radius[i] + if (i == focus) Tokens.space2.value else Tokens.space1.value
        val options = mutableListOf(RectF(x, p.y + gap, x + w, p.y + gap + h),
            RectF(x, p.y - gap - h, x + w, p.y - gap))
        if (i == focus || i in neighbours) {
            options.add(RectF(p.x + gap, p.y - h / 2, p.x + gap + w, p.y + h / 2))
            options.add(RectF(p.x - gap - w, p.y - h / 2, p.x - gap, p.y + h / 2))
        }
        val box = options.firstOrNull { b -> viewport.contains(b) && obstacles.none { RectF.intersects(b, it) } }
            ?: (if (i == focus) options.firstOrNull { viewport.contains(it) } else null) ?: continue
        val ink = rgba(if (i == focus) colors.text else colors.textMuted)
        paint.color = if (focus == null || i == focus || i in neighbours) ink.toArgb() else ink.copy(alpha = .2f).toArgb()
        canvas.drawText(label, box.left, box.top - paint.ascent(), paint)
        box.inset(-Tokens.spaceHalf.value, -Tokens.spaceHalf.value)
        obstacles.add(box)
    }
}
