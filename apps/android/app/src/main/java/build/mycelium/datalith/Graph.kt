package build.mycelium.datalith

import androidx.core.graphics.withScale
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import android.animation.ValueAnimator
import android.graphics.Paint
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.focus.*
import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.*
import androidx.compose.animation.core.*
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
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
    Column(Modifier.align(Alignment.BottomCenter).padding(Tokens.fib13).centeredWidth().imePadding()) {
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

    var focus: Int? = null
        private set

    suspend fun show(next: Set<Int>?, node: Int?) {
        if (next != null) focus = node
        if (active == next) return
        before = active
        active = next
        progress.snapTo(0f)
        progress.animateTo(1f, tween(if (next == null) 400 else 250))
        if (next == null) focus = null
    }

    val amount get() = if (active == null) 1f - progress.value else progress.value
    val highlighted get() = active ?: before.takeIf { progress.value < 1f }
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
    val names = remember(scene, LocalDensity.current, LocalConfiguration.current) { GraphNames() }
    val visibility = remember(scene) { IntArray(model.nodes.size) }
    LaunchedEffect(scene.lit) { light.show(scene.lit, scene.picture?.focus) }
    val resources = LocalResources.current
    val scale = LocalDensity.current.density
    val configuration = LocalConfiguration.current
    val adjustment = if (android.os.Build.VERSION.SDK_INT >= 31)
        configuration.fontWeightAdjustment.takeUnless { it == android.content.res.Configuration.FONT_WEIGHT_ADJUSTMENT_UNDEFINED } ?: 0
    else 0
    val paint = remember(resources, adjustment) {
        val face = resources.getFont(R.font.ibmplexsans_regular)
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = android.graphics.Typeface.create(face, (face.weight + adjustment).coerceIn(1, 1000), false)
        }
    }
    paint.textSize = with(LocalDensity.current) { GraphStyle.labelSize.sp.toPx() / scale }
    val scope = rememberCoroutineScope()
    val feedback = LocalHapticFeedback.current
    BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = barClearance)) {
        var legend by remember(scene) { mutableStateOf(IntSize.Zero) }
        val width = maxWidth.value
        val height = maxHeight.value
        val area = Offset(legend.width / scale, legend.height / scale)
        val lifecycle = LocalLifecycleOwner.current.lifecycle
        val density = LocalDensity.current
        val edge = WindowInsets.systemGestures.getLeft(density, LocalLayoutDirection.current) + with(density) { Tokens.rowAndroid.toPx() }
        val context = LocalContext.current
        val layer = remember(scene, palette, scale) {
            val graphics = context.getSystemService(android.app.ActivityManager::class.java).deviceConfigurationInfo
            if (model.nodes.size >= GraphStyle.dense && !model.arrow && graphics.reqGlEsVersion >= 0x30000 &&
                model.nodes.none { it.border.width > 0 }) GraphLayer(context, model, palette, scale) else null
        }
        val window = LocalActivity.current?.window
        if (width > 0 && height > 0) LaunchedEffect(scene, layer, window, width, height, area, lifecycle, paint, paint.textSize) {
            lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                val rate = GraphRate(window, layer)
                try {
                    val bounds = GraphBounds(model, width, height, area, paint)
                    scene.run(bounds, !ValueAnimator.areAnimatorsEnabled(), rate::update)
                } finally {
                    rate.release()
                }
            }
        }
        if (layer != null) key(layer) { AndroidView({ layer.view }, Modifier.fillMaxSize()) }
        Canvas(Modifier.fillMaxSize().pointerInput(scene, scale, edge) {
            awaitEachGesture {
                val down = awaitFirstDown(false)
                val fromEdge = down.position.x < edge
                if (scene.picture == null) {
                    if (!fromEdge) consumeRelease()
                    return@awaitEachGesture
                }
                gesture(scene, down, scale, fromEdge, scope, open) {
                    feedback.performHapticFeedback(HapticFeedbackType.LongPress)
                }
            }
        }) {
            val frame = scene.picture ?: return@Canvas
            drawIntoCanvas { target ->
                target.nativeCanvas.withScale(scale, scale) {
                    clipRect(0f, 0f, width, height)
                    clipOutRect(0f, 0f, area.x, area.y)
                    val drawing = GraphDrawing(frame, model, palette, this, paint, width, height, light, visibility, batch, names)
                    if (layer == null) drawing.draw(area) else {
                        layer.show(frame)
                        drawing.overlay(area)
                    }
                    if (frame.opacity < 1f) drawColor(palette.surface.copy(alpha = 1f - frame.opacity).toArgb())
                    if (frame.opacity < 1f || drawing.fading) scene.refresh()
                }
            }
        }
        Column(Modifier.heightIn(max = maxHeight / 3).onSizeChanged { legend = it }.background(palette.surface)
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
        scene.clearFocus()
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
            glide.track(scene, event, scale, center)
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

private class Glide {
    private var last = 0L
    private var velocity = Offset.Zero
    private var pinched = false
    private var anchor = Offset.Zero
    private var rate = 0f

    fun track(scene: Scene, event: PointerEvent, scale: Float, center: Offset) {
        if (event.changes.size > 1) {
            pinched = true
            val point = event.calculateCentroid(true)
            if (point.isSpecified && event.calculateZoom() != 1f) {
                anchor = (point - center) / scale
                val finger = event.changes.first()
                val dt = (finger.uptimeMillis - finger.previousUptimeMillis).coerceAtLeast(4)
                rate = .6f * rate + .4f * ln(event.calculateZoom()) / dt
                last = finger.uptimeMillis
            }
        }
        if (pinched || scene.pinned != null) return
        val finger = event.changes.first()
        val dt = (finger.uptimeMillis - finger.previousUptimeMillis).coerceAtLeast(4)
        velocity = (finger.position - finger.previousPosition) * (16f / dt / scale)
        last = finger.uptimeMillis
    }

    fun release(scene: Scene, scope: CoroutineScope, now: Long) {
        if (pinched && now - last < 80 && rate != 0f) scene.easeZoom(scope, anchor, (rate * 80).coerceIn(-.25f, .25f))
        if (!pinched && now - last < 60 && velocity != Offset.Zero) scene.coast(scope, velocity)
    }
}
