package build.mycelium.datalith.native.ui.graph

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.data.GraphSession
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.pixel
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first
import uniffi.datalith_android_ffi.*

internal class GraphControls(val savedViews: SaveableStateHolder) {
    var holding = false
    var finding by mutableStateOf(false)
    var fit: () -> Unit = {}
}

internal class CameraState(camera: GraphCamera? = null) {
    var value by mutableStateOf(camera)

    companion object {
        val Saver =
            listSaver<CameraState, Float>(
                save = { it.value?.let { c -> listOf(c.center.x, c.center.y, c.zoom) }.orEmpty() },
                restore = {
                    CameraState(
                        if (it.isEmpty()) null else GraphCamera(Offset(it[0], it[1]), it[2])
                    )
                },
            )
    }
}

internal data class Pin(val index: Int, val target: Offset? = null, val release: Boolean = false)

internal class GraphScene(session: GraphSession, val camera: CameraState) {
    val model = session.model
    var positions by mutableStateOf(session.positions)
    var gesturePositions by mutableStateOf<List<GraphPoint>?>(null)
    val radii = FloatArray(model.nodes.size) { model.nodes[it].radius.coerceIn(5f, 14f) }
    var viewport by mutableStateOf(Offset.Zero)
    var focus by mutableStateOf<Int?>(null)
    var pin by mutableStateOf<Pin?>(null)
    var flight: Job? = null

    fun point(i: Int): Offset {
        val drag = pin
        return if (drag?.index == i && drag.target != null) drag.target
        else (gesturePositions ?: positions)[i].offset()
    }

    fun radius(i: Int) = radii[i] * (if (focus == i) model.nodes[i].pressedScale else 1f)

    var legend by mutableStateOf(Rect.Zero)

    fun fit(): GraphCamera {
        val below = Offset(viewport.x, (viewport.y - legend.bottom).coerceAtLeast(0f))
        val belowCamera = fitCamera(positions, radii, below)
        if (legend.isEmpty) return belowCamera
        val left = Offset(legend.left.coerceAtLeast(0f), viewport.y)
        val leftCamera = fitCamera(positions, radii, left)
        return if (leftCamera.zoom > belowCamera.zoom)
            leftCamera.copy(center = leftCamera.center + Offset((viewport.x-left.x)/2 / leftCamera.zoom, 0f))
        else belowCamera.copy(center = belowCamera.center - Offset(0f, legend.bottom / 2 / belowCamera.zoom))
    }

    fun fly(scope: CoroutineScope, destination: () -> GraphCamera) {
        flight?.cancel()
        val start = camera.value ?: return
        flight =
            scope.launch {
                animate(0f, 1f, animationSpec = tween(300)) { fraction, _ ->
                    val end = destination()
                    camera.value =
                        GraphCamera(
                            lerp(start.center, end.center, fraction),
                            start.zoom + (end.zoom - start.zoom) * fraction,
                        )
                }
            }
    }
}

@Composable
internal fun BaseGraph(
    page: GraphSession,
    controls: GraphControls,
    drawerVisible: Boolean,
    open: (String) -> Unit,
    error: (Exception) -> Unit,
) {
    if (page.model.nodes.isEmpty()) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text("No matching files", color = colors.muted, fontFamily = pixel)
        }
        return
    }
    val camera = rememberSaveable(saver = CameraState.Saver) { CameraState() }
    val scene = remember(page) { GraphScene(page, camera) }
    val scope = rememberCoroutineScope()
    val onError by rememberUpdatedState(error)
    LaunchedEffect(scene, drawerVisible) {
        if (drawerVisible) return@LaunchedEffect
        try {
            while (isActive) {
                if (scene.gesturePositions != null)
                    snapshotFlow { scene.gesturePositions == null }.first { it }
                withFrameNanos {}
                val pin = scene.pin
                val frame =
                    page.advance(pin?.index?.toUInt(), pin?.target?.let { GraphPoint(it.x, it.y) })
                scene.positions = frame.positions
                if (pin?.release == true && scene.pin === pin) scene.pin = null
                if (frame.settled) snapshotFlow { scene.pin }.first { it != pin }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            onError(e)
        }
    }
    DisposableEffect(scene, controls) {
        controls.fit = {
            scene.focus = null
            scene.pin = null
            scene.fly(scope, scene::fit)
        }
        onDispose {
            scene.flight?.cancel()
            controls.holding = false
            controls.finding = false
            controls.fit = {}
        }
    }
    LaunchedEffect(controls.finding) {
        if (controls.finding) {
            scene.flight?.cancel()
            scene.focus = null
            scene.pin = null
        }
    }
    val density = LocalDensity.current.density
    var neighborOf by rememberSaveable { mutableStateOf<Int?>(null) }
    BoxWithConstraints(Modifier.fillMaxSize().clipToBounds().semantics {
        isTraversalGroup = true
        contentDescription = "Graph, ${page.model.nodes.size} notes"
    }) {
        val compact = maxWidth < 600.dp || LocalDensity.current.fontScale >= 1.5f
        GraphCanvas(
            scene,
            Modifier.fillMaxSize()
                .onSizeChanged {
                    scene.viewport = Offset(it.width / density, it.height / density)
                    if (camera.value == null && it.width > 0 && it.height > 0)
                        camera.value = scene.fit()
                }
                
                .graphTouches(scene, controls, open),
        )
        GraphNodeTargets(scene, open) { neighborOf = it }
        if (page.model.legend.isNotEmpty())
            GraphLegend(page.model.legend, compact, Modifier.align(Alignment.TopEnd).onSizeChanged {
                val width = it.width / density
                val height = it.height / density
                scene.legend = Rect(scene.viewport.x - width, 0f, scene.viewport.x, height)
            }) {
                scene.focus = null
                scene.pin = null
            }
        if (page.model.summaries.isNotEmpty())
            Text(
                page.model.summaries.joinToString("\n"),
                Modifier.align(Alignment.BottomEnd)
                    .background(colors.bg.copy(alpha = .9f))
                    .padding(8.dp),
                color = colors.muted,
                fontSize = 12.sp,
            )
    }
    neighborOf?.let { index ->
        val neighbors = page.model.edges.mapNotNull {
            when (index) {
                it.source.toInt() -> it.target.toInt()
                it.target.toInt() -> it.source.toInt()
                else -> null
            }
        }.distinct()
        FindNode(neighbors.map { page.model.nodes[it] }, { neighborOf = null }) {
            neighborOf = null
            open(page.model.nodes[neighbors[it]].path)
        }
    }
    if (controls.finding)
        FindNode(page.model.nodes, { controls.finding = false }) { index ->
            controls.finding = false
            scene.focus = index
            scene.pin = Pin(index)
            scene.fly(scope) { GraphCamera(scene.point(index), 2.5f) }
        }
}

@Composable
private fun GraphNodeTargets(scene: GraphScene, open: (String) -> Unit, neighbors: (Int) -> Unit) {
    val camera = scene.camera.value ?: return
    // Keep virtual node identities stable as the force layout moves. Compose orders
    // the traversal group by the children's actual screen bounds.
    scene.model.nodes.forEachIndexed { index, node ->
        key(node.path) {
            val center = camera.screen(scene.point(index), scene.viewport)
            val radius = maxOf(8f, scene.radius(index) * camera.zoom)
            val bounds = Rect(center.x-radius, center.y-radius, center.x+radius, center.y+radius)
                .intersect(Rect(0f, 0f, scene.viewport.x, scene.viewport.y))
            if (!bounds.isEmpty) Box(
                Modifier.offset(bounds.left.dp, bounds.top.dp).size(bounds.width.dp, bounds.height.dp)
                    .semantics {
                        contentDescription = listOfNotNull(node.path.substringAfterLast('/'), node.className).joinToString(", ")
                        role = Role.Button
                        onClick("Open note") { open(node.path); true }
                        customActions = listOf(CustomAccessibilityAction("Find neighbors") { neighbors(index); true })
                    }
            )
        }
    }
}

private fun Modifier.graphTouches(
    scene: GraphScene,
    controls: GraphControls,
    open: (String) -> Unit,
) =
    pointerInput(scene, controls) {
        var lastTapTime = -1L
        var lastTap = Offset.Zero
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            scene.flight?.cancel()
            val camera = scene.camera.value ?: return@awaitEachGesture
            val start = down.position / density
            val world = camera.world(start, scene.viewport)
            val index = hitNode(scene.positions, world, scene::radius)
            scene.focus = index
            scene.pin = index?.let { Pin(it) }
            controls.holding = index != null
            var moved = false
            var transformed = false
            val grip = index?.let { scene.point(it) - world } ?: Offset.Zero
            try {
                do {
                    val event = awaitPointerEvent()
                    val first = event.changes.first()
                    if (event.changes.count { it.pressed } >= 2) {
                        if (!transformed) scene.gesturePositions = scene.positions
                        transformed = true
                        controls.holding = true
                        scene.focus = null
                        scene.pin = null
                        val previous = event.calculateCentroid(useCurrent = false)
                        val current = event.calculateCentroid(useCurrent = true)
                        if (previous.isSpecified && current.isSpecified) {
                            scene.camera.value =
                                scene.camera.value?.transform(
                                    previous / density,
                                    current / density,
                                    event.calculateZoom(),
                                    scene.viewport,
                                )
                        }
                        event.changes.forEach { it.consume() }
                    } else if (!transformed) {
                        val point = first.position / density
                        moved = moved || (point - start).getDistance() >= 10f || first.isConsumed
                        if (index != null && moved) {
                            scene.pin =
                                Pin(
                                    index,
                                    camera.world(point, scene.viewport) + grip,
                                    release = !first.pressed,
                                )
                            first.consume()
                        }
                        if (!first.pressed && !moved) {
                            if (index != null) {
                                lastTapTime = -1
                                open(scene.model.nodes[index].path)
                            } else if (
                                lastTapTime >= 0 &&
                                    down.uptimeMillis - lastTapTime in
                                        0..viewConfiguration.doubleTapTimeoutMillis &&
                                    (start - lastTap).getDistance() <= 20f
                            ) {
                                scene.camera.value =
                                    camera.transform(start, start, 2f, scene.viewport)
                                lastTapTime = -1
                            } else {
                                lastTapTime = first.uptimeMillis
                                lastTap = start
                            }
                        }
                    }
                } while (event.changes.any { it.pressed })
            } finally {
                scene.gesturePositions = null
                controls.holding = false
                scene.focus = null
                if (scene.pin?.release != true) scene.pin = null
                if (moved || transformed) lastTapTime = -1
            }
        }
    }
