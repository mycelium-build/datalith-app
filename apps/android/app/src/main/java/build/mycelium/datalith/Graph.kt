package build.mycelium.datalith

import androidx.core.graphics.withScale
import android.animation.ValueAnimator
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.focus.*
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
    private var current = model.nodes.indexOfFirst { it.path == path }.takeIf { it >= 0 }
    private val ranked = model.nodes.indices.sortedByDescending { model.nodes[it].radius }
    private val updates = Channel<Unit>(Channel.CONFLATED)
    private var camera = GraphCamera(1f, 0f, 0f)
    private var fitting = true
    private var move: Pair<Int, Offset>? = null
    var pinned: Int? = null
    var held: Int? = null
    var picture by mutableStateOf<Picture?>(null)
    fun refresh() { updates.trySend(Unit) }
    fun fit() { current = null; fitting = true; refresh() }
    fun clearFocus() { current = null; refresh() }
    fun focus(index: Int) {
        current = index
        transform(picture?.point(index) ?: Offset.Zero, Offset.Zero, 1f)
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
        fitting = false
        move = i to (point - camera.pan) / camera.zoom
        refresh()
    }

    suspend fun run(width: Float, height: Float, legend: Offset, reduced: Boolean) {
        var sleeping = false
        fit()
        while (currentCoroutineContext().isActive) {
            if (sleeping) updates.receive()
            withFrameNanos { }
            val (frame, settled) = advance(width, height, legend, sleeping)
            if (fitting) camera = frame.camera
            picture = frame
            sleeping = settled || reduced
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
                var lens = if (auto) graph.fit(width, height) else view
                if (auto && legend.x > 0 && model.nodes.indices.any {
                    points[2 * it] * lens.zoom + lens.panX < legend.x + Tokens.fib21.value - width / 2 &&
                        points[2 * it + 1] * lens.zoom + lens.panY < legend.y + Tokens.fib21.value - height / 2
                }) {
                    val left = graph.fit(width - legend.x, height)
                    val below = graph.fit(width, height - legend.y)
                    lens = if (left.zoom > below.zoom) left.copy(panX = left.panX + legend.x / 2)
                        else below.copy(panY = below.panY + legend.y / 2)
                }
                val neighbours = if (focus == null) emptySet() else graph.neighbours(focus.toUInt()).map { it.toInt() }.toSet()
                val visible = graph.labels(lens, width, height, null).map { it.toInt() }
                val candidates = visible.ifEmpty { ranked.take((width * height * min(lens.zoom, 2f) / 14000).toInt()) }
                val labels = (listOfNotNull(focus) + neighbours + candidates).distinct()
                Picture(points, lens, focus, pressed, neighbours, labels) to result.settled
            }
    }
}

class GraphControls {
    var fitting by mutableIntStateOf(0)
    var finding by mutableStateOf(false)
}

@Composable
fun Graph(actions: BaseActions, controls: GraphControls) {
    val context = LocalContext.current
    val current = actions.commands.folder.ui.tabs.current.back?.path
    val scene by produceState<Scene?>(null, actions) {
        value = withContext(Dispatchers.Default) { actions.data.request.graph()?.let { Scene(it, it.model(), current) } }
    }
    val ready = scene ?: return
    LaunchedEffect(controls.fitting) { ready.fit() }
    val access = context.getSystemService(AccessibilityManager::class.java)
    if (access.isTouchExplorationEnabled) {
        LazyColumn {
            items(ready.model.nodes) { node ->
                ListItem(onClick = { actions.open(node.path) }, supportingContent = { Text(node.path) }) { Text(node.label) }
            }
        }
    } else GraphCanvas(ready, actions.open)
    if (controls.finding) FindNode(ready) { controls.finding = false }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FindNode(scene: Scene, close: () -> Unit) {
    var query by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    ModalBottomSheet(close, sheetState = expandedSheet()) {
        Column(Modifier.fillMaxWidth().padding(12.dp).imePadding()) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                scene.model.nodes.forEachIndexed { index, node ->
                    if (node.label.contains(query, true)) AssistChip({
                        scene.focus(index)
                        close()
                    }, { Text(node.label) })
                }
            }
            TextField(query, { query = it }, Modifier.fillMaxWidth().focusRequester(focus),
                label = { Text("Find a note") }, singleLine = true, shape = MaterialTheme.shapes.medium, colors = findColors())
            LaunchedEffect(Unit) { focus.requestFocus() }
        }
    }
}

@Composable
private fun GraphCanvas(scene: Scene, open: (String) -> Unit) {
    val model = scene.model
    val palette = colors
    val context = LocalContext.current
    val scale = LocalDensity.current.density
    val paint = remember(context) {
        Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = context.resources.getFont(R.font.ibmplexsans_regular) }
    }
    paint.textSize = with(LocalDensity.current) { 12.sp.toPx() / scale }
    val scope = rememberCoroutineScope()
    val feedback = LocalHapticFeedback.current
    BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = Tokens.barAndroid * 2)) {
        var legend by remember(scene) { mutableStateOf(IntSize.Zero) }
        val width = maxWidth.value
        val height = maxHeight.value
        val area = Offset(legend.width / scale, legend.height / scale)
        if (width > 0 && height > 0) LaunchedEffect(scene, width, height, area) {
            scene.run(width, height, area, !ValueAnimator.areAnimatorsEnabled())
        }
        val density = LocalDensity.current
        val edge = WindowInsets.systemGestures.getLeft(density, LocalLayoutDirection.current) + with(density) { Tokens.rowAndroid.toPx() }
        Canvas(Modifier.fillMaxSize().pointerInput(scene, scale, edge) {
            awaitEachGesture {
                val down = awaitFirstDown(false)
                gesture(scene, down, scale, down.position.x < edge, scope, open) {
                    feedback.performHapticFeedback(HapticFeedbackType.LongPress)
                }
            }
        }) {
            val frame = scene.picture ?: return@Canvas
            drawIntoCanvas { target ->
                target.nativeCanvas.withScale(scale, scale) {
                    clipRect(0f, 0f, width, height)
                    clipOutRect(0f, 0f, area.x, area.y)
                    frame.draw(this, model, palette, paint, width, height, area)
                }
            }
        }
        Column(Modifier.heightIn(max = maxHeight / 3).onSizeChanged { legend = it }
            .verticalScroll(rememberScrollState()).padding(horizontal = Tokens.marginAndroid)) {
            model.legend.forEach { item ->
                Row(Modifier.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Canvas(Modifier.size(10.dp)) { drawCircle(item.color?.let(::rgba) ?: palette.accent) }
                    Text(item.name, Modifier.padding(start = 8.dp), style = styles.uiSecondary)
                }
            }
            model.summaries.forEach { Text(it, color = colors.textMuted, style = styles.caption) }
        }
    }
}

private fun Scene.moveGesture(event: PointerEvent, center: Offset, scale: Float) {
    val node = pinned
    if (node != null) drag(node, (event.changes.first().position - center) / scale)
    else {
        val from = (event.calculateCentroid(false) - center) / scale
        val to = (event.calculateCentroid(true) - center) / scale
        if (from.isSpecified && to.isSpecified) transform(from, to, event.calculateZoom())
    }
}

private suspend fun AwaitPointerEventScope.gesture(scene: Scene, down: PointerInputChange, scale: Float, fromEdge: Boolean,
    scope: CoroutineScope, open: (String) -> Unit, feedback: () -> Unit) {
    val center = Offset(size.width / 2f, size.height / 2f)
    scene.pinned = scene.hit((down.position - center) / scale)
    scene.refresh()
    var moved = false
    val press = scene.pinned?.let { node -> scope.launch {
        delay(viewConfiguration.longPressTimeoutMillis)
        scene.held = node
        feedback()
        scene.refresh()
    } }
    try {
        while (true) {
            val event = awaitPointerEvent()
            if (event.changes.any { it.isConsumed }) break
            if (event.changes.none { it.pressed }) {
                if (!moved && scene.held == null) {
                    val node = scene.pinned
                    if (node == null) scene.clearFocus() else open(scene.model.nodes[node].path)
                }
                break
            }
            val finger = event.changes.first()
            if (event.changes.size > 1) {
                scene.pinned = null
                scene.held = null
                moved = true
            }
            val delta = finger.position - down.position
            if (!moved && delta.getDistance() <= viewConfiguration.touchSlop) continue
            if (!moved && fromEdge && delta.x > abs(delta.y)) break
            moved = true
            press?.cancel()
            scene.moveGesture(event, center, scale)
            event.changes.forEach { it.consume() }
        }
    } finally {
        press?.cancel()
        scene.pinned = null
        scene.held = null
        scene.refresh()
    }
}

private fun Picture.draw(canvas: android.graphics.Canvas, model: GraphModel, colors: Colors,
    paint: Paint, width: Float, height: Float, legend: Offset) {
    GraphDrawing(this, model, colors, canvas, paint, width, height).draw(legend)
}

private class GraphDrawing(
    picture: Picture, val model: GraphModel, val colors: Colors, val canvas: android.graphics.Canvas,
    val paint: Paint, val width: Float, val height: Float,
) {
    private val camera = picture.camera
    private val held = picture.held
    private val focus = picture.focus
    private val neighbours = picture.neighbours
    private val labels = picture.labels
    val center = Offset(width / 2, height / 2)
    val points = Array(model.nodes.size) { center + picture.point(it) }
    val radius = FloatArray(points.size) {
        val node = model.nodes[it]
        max(1f, node.radius * camera.zoom * if (held && it == focus) node.hoverSize else 1f)
    }
    val styles = listOf(model.stroke, model.outgoing, model.incoming, model.both)
    val lines = Array(4) { Path() }
    val arrows = Array(4) { Path() }
    val viewport = RectF(0f, 0f, width, height)
    val obstacles = ArrayList<RectF>()

    fun draw(legend: Offset) {
        edges()
        strokes()
        obstacles.add(RectF(0f, 0f, legend.x, legend.y))
        nodes()
        captions()
    }

    private fun edges() {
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
    }

    private fun strokes() {
        styles.forEachIndexed { index, stroke ->
            val color = if (index > 0) colors.text else stroke.color?.let(::rgba) ?: colors.border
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
    }

    private fun opacity(i: Int) = if (focus != null && focus != i && i !in neighbours) .2f else 1f

    private fun nodes() {
        model.nodes.forEachIndexed { i, node ->
            val p = points[i]
            val r = radius[i]
            if (!viewport.intersects(p.x - r, p.y - r, p.x + r, p.y + r)) return@forEachIndexed
            obstacles.add(RectF(p.x - r, p.y - r, p.x + r, p.y + r))
            val alpha = opacity(i)
            val base = node.color?.let(::rgba) ?: if (node.orphan) colors.textMuted else colors.accent
            val pressed = held && i == focus
            val border = if (pressed) node.hoverBorder else node.border
            paint.style = Paint.Style.FILL
            paint.color = (if (pressed) node.hoverColor?.let(::rgba) ?: base else base).copy(alpha = alpha).toArgb()
            canvas.drawCircle(p.x, p.y, r, paint)
            paint.style = Paint.Style.STROKE
            if (border.width > 0) {
                paint.strokeWidth = border.width * camera.zoom
                paint.color = (border.color?.let(::rgba) ?: colors.border).copy(alpha = alpha).toArgb()
                canvas.drawCircle(p.x, p.y, r, paint)
            }
            if (i == focus) {
                paint.strokeWidth = Tokens.borderWidth.value
                paint.color = colors.text.toArgb()
                canvas.drawCircle(p.x, p.y, r + Tokens.fib5.value, paint)
            }
        }
    }

    private fun captions() {
        paint.style = Paint.Style.FILL
        val h = paint.descent() - paint.ascent()
        for (i in labels) {
            val p = points[i]
            if (!viewport.contains(p.x, p.y)) continue
            val label = model.nodes[i].label
            val w = paint.measureText(label)
            val x = (p.x - w / 2).coerceIn(0f, max(0f, width - w))
            val gap = radius[i] + if (i == focus) Tokens.fib8.value else Tokens.fib5.value
            val options = mutableListOf(RectF(x, p.y + gap, x + w, p.y + gap + h),
                RectF(x, p.y - gap - h, x + w, p.y - gap))
            if (i == focus || i in neighbours) {
                options.add(RectF(p.x + gap, p.y - h / 2, p.x + gap + w, p.y + h / 2))
                options.add(RectF(p.x - gap - w, p.y - h / 2, p.x - gap, p.y + h / 2))
            }
            val box = options.firstOrNull { b -> viewport.contains(b) && obstacles.none { RectF.intersects(b, it) } }
                ?: (if (i == focus) options.firstOrNull { viewport.contains(it) } else null) ?: continue
            val ink = if (i == focus) colors.text else colors.textMuted
            paint.color = ink.copy(alpha = opacity(i)).toArgb()
            canvas.drawText(label, box.left, box.top - paint.ascent(), paint)
            box.inset(-Tokens.fib2.value, -Tokens.fib2.value)
            obstacles.add(box)
        }
    }
}
