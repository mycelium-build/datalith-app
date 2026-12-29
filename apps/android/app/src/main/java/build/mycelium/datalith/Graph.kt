package build.mycelium.datalith

import androidx.core.graphics.withScale
import android.animation.ValueAnimator
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.focus.*
import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.*
import androidx.compose.animation.core.*
import androidx.activity.compose.BackHandler
import androidx.compose.ui.draw.alpha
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
import kotlin.math.*
import kotlinx.coroutines.*

class GraphControls {
    var fitting by mutableIntStateOf(0)
}

@Composable
fun Graph(actions: BaseActions, controls: GraphControls) {
    val context = LocalContext.current
    val scene by produceState<Scene?>(null, actions) {
        value = withContext(Dispatchers.Default) { actions.data.request.graph()?.let { Scene(it, it.model()) } }
    }
    val ready = scene ?: return
    val scope = rememberCoroutineScope()
    LaunchedEffect(ready, controls.fitting) { if (controls.fitting > 0) ready.fit(scope) }
    val access = context.getSystemService(AccessibilityManager::class.java)
    val find = LocalFind.current
    Box(Modifier.fillMaxSize()) {
        if (access.isTouchExplorationEnabled) {
            LazyColumn {
                items(ready.model.nodes) { node ->
                    ListItem(onClick = { actions.open(node.path) }, supportingContent = { Text(node.path) }) { Text(node.label) }
                }
            }
        } else GraphCanvas(ready, actions.open)
        if (find.visible) FindNode(ready, scope) { find.close() }
    }
}

@Composable
private fun BoxScope.FindNode(scene: Scene, motion: CoroutineScope, close: () -> Unit) {
    val focus = remember { FocusRequester() }
    fun choose(index: Int) {
        scene.focus(index, motion)
        close()
    }
    BackHandler(onBack = close)
    DisposableEffect(scene) { onDispose { scene.query = "" } }
    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(12.dp).imePadding()) {
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (scene.query.isNotBlank() && scene.matches.isEmpty()) Text("No Notes Found")
            scene.matches.take(6).forEach { index ->
                val node = scene.model.nodes[index]
                val tint = node.color?.let(::rgba) ?: colors.accent
                AssistChip({ choose(index) }, { Text(node.label) },
                    leadingIcon = { Canvas(Modifier.size(9.dp)) { drawCircle(tint) } })
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextField(scene.query, { scene.query = it }, Modifier.weight(1f).focusRequester(focus),
                keyboardOptions = searchKeyboard,
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { scene.matches.firstOrNull()?.let(::choose) }),
                placeholder = { Text("Find a Note") }, singleLine = true,
                shape = androidx.compose.foundation.shape.CircleShape, colors = findColors())
            IconButton(close) { PixelIcon("close", "Close find") }
        }
        LaunchedEffect(scene) { scene.clearFocus(); focus.requestFocus() }
    }
}

internal class Lighting {
    private var before: Set<Int>? = null
    var active: Set<Int>? = null
        private set
    private val progress = Animatable(1f)

    suspend fun show(next: Set<Int>?) {
        if (active == next) return
        before = active
        active = next
        progress.snapTo(0f)
        progress.animateTo(1f, tween(220))
    }

    val neutral get() = progress.value == 1f && active == null

    fun opacity(i: Int): Float {
        val from = if (before?.contains(i) == false) .22f else 1f
        val to = if (active?.contains(i) == false) .22f else 1f
        return from + (to - from) * progress.value
    }
}

@Composable
private fun GraphCanvas(scene: Scene, open: (String) -> Unit) {
    val model = scene.model
    val palette = colors
    val light = remember(scene) { Lighting() }
    val batch = remember(scene) { FloatArray(max(model.edges.size * 4, model.nodes.size * 2)) }
    val sides = remember(scene) { IntArray(model.nodes.size) { -1 } }
    LaunchedEffect(scene.lit) { light.show(scene.lit) }
    val resources = LocalResources.current
    val scale = LocalDensity.current.density
    val paint = remember(resources) {
        Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = resources.getFont(R.font.ibmplexsans_regular) }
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
                    GraphDrawing(frame, model, palette, this, paint, width, height, light, sides, batch).draw(area)
                }
            }
        }
        Column(Modifier.heightIn(max = maxHeight / 3).onSizeChanged { legend = it }
            .verticalScroll(rememberScrollState()).padding(horizontal = Tokens.marginAndroid)) {
            model.legend.forEachIndexed { index, item ->
                val active = scene.category == index.toUInt()
                Row(Modifier.alpha(if (scene.category == null || active) 1f else .45f)
                    .semantics { selected = active }.clickable { scene.filter(index.toUInt()) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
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
    scene.stop()
    val glide = Glide()
    scene.pinned = scene.hit((down.position - center) / scale)
    scene.refresh()
    var moved = false
    val press = scene.pinned?.let { node -> scope.launch {
        delay(420L)
        scene.select(node)
        scene.held = node
        feedback()
        scene.refresh()
    } }
    try {
        while (true) {
            val event = awaitPointerEvent()
            if (event.changes.any { it.isConsumed }) break
            if (event.changes.none { it.pressed }) {
                glide.release(scene, scope, event.changes.first().uptimeMillis)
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
            glide.track(scene, event, scale)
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

internal class GraphDrawing(
    picture: Picture, val model: GraphModel, val colors: Colors, val canvas: android.graphics.Canvas,
    val paint: Paint, val width: Float, val height: Float, val light: Lighting, val sides: IntArray,
    private val batch: FloatArray,
) {
    private val moving = picture.moving && picture.focus == null && light.neutral && model.nodes.size >= 1000
    private val camera = picture.camera
    private val held = picture.held
    private val focus = picture.focus
    private val neighbours = picture.neighbours
    private val labels = light.active?.let { (listOfNotNull(focus) + it + picture.labels).distinct() } ?: picture.labels
    val center = Offset(width / 2, height / 2)
    val points = Array(model.nodes.size) { center + picture.point(it) }
    val radius = FloatArray(points.size) {
        val node = model.nodes[it]
        max(1f, node.radius * camera.zoom * if (it == focus) max(1.25f, node.hoverSize) else 1f)
    }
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
            nodes()
            captions()
        }
    }

    private fun outside(a: Offset, b: Offset) =
        max(a.x, b.x) < -margin || min(a.x, b.x) > width + margin ||
            max(a.y, b.y) < -margin || min(a.y, b.y) > height + margin

    private fun movingEdges() {
        var count = 0
        for (edge in model.edges) {
            val a = points[edge.source.toInt()]
            val b = points[edge.target.toInt()]
            if (outside(a, b)) continue
            batch[count++] = a.x
            batch[count++] = a.y
            batch[count++] = b.x
            batch[count++] = b.y
        }
        paint.color = (model.stroke.color?.let(::rgba) ?: colors.border.copy(alpha = .65f)).toArgb()
        paint.strokeWidth = max(.35f, model.stroke.width * camera.zoom)
        paint.style = Paint.Style.STROKE
        canvas.drawLines(batch, 0, count, paint)
    }

    private fun movingNodes() {
        paint.strokeCap = Paint.Cap.ROUND
        var count = 0
        model.nodes.forEachIndexed { i, node ->
            val p = points[i]
            val r = radius[i]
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

    private fun edges() {
        for (edge in model.edges) {
            val a = edge.source.toInt()
            val b = edge.target.toInt()
            if (outside(points[a], points[b])) continue
            val alpha = min(opacity(a), opacity(b))
            dim = min(dim, alpha)
            val slot = when {
                alpha < 1f -> 4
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
            val color = if (index in 1..3) colors.text else stroke.color?.let(::rgba) ?: colors.border
            paint.color = color.copy(alpha = when {
                index == 4 -> dim * (if (stroke.color == null) .65f else color.alpha)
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

    private fun opacity(i: Int) = light.opacity(i)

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

    private fun chooseSide(options: List<RectF>, previous: Int, focused: Boolean): Int {
        fun fits(box: RectF) = viewport.contains(box) && obstacles.none { RectF.intersects(box, it) }
        if (previous in options.indices && fits(options[previous])) return previous
        val available = options.indexOfFirst(::fits)
        return if (available < 0 && focused) options.indexOfFirst { viewport.contains(it) } else available
    }

    private fun captions() {
        paint.style = Paint.Style.FILL
        val h = paint.descent() - paint.ascent()
        for (i in labels.sortedBy { it != focus && sides[it] < 0 }) {
            val p = points[i]
            if (!viewport.contains(p.x, p.y)) continue
            val label = model.nodes[i].label
            val w = paint.measureText(label)
            val x = (p.x - w / 2).coerceIn(0f, max(0f, width - w))
            val gap = radius[i] + if (i == focus) Tokens.fib8.value else Tokens.fib5.value
            val options = mutableListOf(RectF(x, p.y + gap, x + w, p.y + gap + h),
                RectF(x, p.y - gap - h, x + w, p.y - gap))
            if (i == focus || i in neighbours || sides[i] >= 2) {
                options.add(RectF(p.x + gap, p.y - h / 2, p.x + gap + w, p.y + h / 2))
                options.add(RectF(p.x - gap - w, p.y - h / 2, p.x - gap, p.y + h / 2))
            }
            val side = chooseSide(options, sides[i], i == focus)
            if (side < 0) continue
            sides[i] = side
            val box = options[side]
            val ink = if (i == focus) colors.text else colors.textMuted
            paint.color = ink.copy(alpha = opacity(i)).toArgb()
            canvas.drawText(label, box.left, box.top - paint.ascent(), paint)
            box.inset(-Tokens.fib2.value, -Tokens.fib2.value)
            obstacles.add(box)
        }
    }
}

private class Glide {
    private var last = 0L
    private var velocity = Offset.Zero
    private var pinched = false

    fun track(scene: Scene, event: PointerEvent, scale: Float) {
        if (event.changes.size > 1) pinched = true
        if (pinched || scene.pinned != null) return
        val finger = event.changes.first()
        val dt = (finger.uptimeMillis - finger.previousUptimeMillis).coerceAtLeast(4)
        velocity = (finger.position - finger.previousPosition) * (16f / dt / scale)
        last = finger.uptimeMillis
    }

    fun release(scene: Scene, scope: CoroutineScope, now: Long) {
        if (!pinched && now - last < 60 && velocity != Offset.Zero) scene.coast(scope, velocity)
    }
}
