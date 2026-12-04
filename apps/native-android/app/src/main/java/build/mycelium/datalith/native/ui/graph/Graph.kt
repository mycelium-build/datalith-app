package build.mycelium.datalith.native.ui.graph

import android.util.Log
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.android.BuildConfig
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.GraphFrame
import build.mycelium.datalith.core.GraphSession
import build.mycelium.datalith.core.ViewPosition
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.workspace.DocumentViewport
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** A finger holds a node or pinches the graph: the drawer and search swipes leave it alone. */
class GraphHold {
    var holding = false
}

/**
 * A Base's graph view, drawn from the core's [GraphSession] (architecture §2.1): each frame pulls
 * the positions, the focus and the culled labels; touches go back to the session. The session
 * keeps the camera, which this visit's place carries for ← → and relaunch (decision 3).
 */
@Composable
internal fun BaseGraph(
    session: GraphSession,
    viewport: DocumentViewport,
    hold: GraphHold,
    paused: Boolean,
    dispatch: (Action) -> Unit,
) {
    val model =
        remember(session) {
            viewport.graph?.let { session.restore(ViewPosition(it)) }
            session.model()
        }
    var frame by remember(session) { mutableStateOf(session.frame(0f)) }
    val wake = remember(session) { Channel<Unit>(Channel.CONFLATED) }
    var touching by remember(session) { mutableStateOf(false) }
    LaunchedEffect(session, paused) {
        if (paused) return@LaunchedEffect
        var last = -1L
        var reported = true
        val pacing = FramePacing()
        while (isActive) {
            val next =
                withFrameNanos { now ->
                    val dt = if (last < 0) 0f else (now - last) / 1e9f
                    last = now
                    val begin = System.nanoTime()
                    val pulled = session.frame(dt.coerceAtMost(.25f))
                    if (dt > 0f) pacing.add(dt, (System.nanoTime() - begin) / 1e9f)
                    pulled
                }
            frame = next
            if (next.active || touching) {
                reported = false
                continue
            }
            pacing.flush(model.nodes.size)
            if (!reported) {
                viewport.graph = session.position().encoded
                reported = true
            }
            // Settled: Fit and Find reach the session through the core thread, so look again soon.
            withTimeoutOrNull(100) { wake.receive() }
            last = -1L
        }
    }
    val density = LocalDensity.current.density
    val measurer = rememberTextMeasurer()
    val reading = fonts.reading
    val labels =
        remember(model, measurer, reading, density) {
            val style = TextStyle(fontFamily = reading, fontSize = 11.sp)
            model.nodes.map { measurer.measure(it.label, style, maxLines = 1, softWrap = false) }
        }
    LaunchedEffect(session, labels) {
        session.setLabelSizes(
            labels.map { it.size.width / density },
            (labels.maxOfOrNull { it.size.height } ?: 0) / density,
        )
        wake.trySend(Unit)
    }
    val haptic = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    BoxWithConstraints(Modifier.fillMaxSize().clipToBounds()) {
        LaunchedEffect(session, maxWidth, maxHeight) {
            session.setViewport(maxWidth.value, maxHeight.value)
            wake.trySend(Unit)
        }
        Box(
            Modifier.fillMaxSize().pointerInput(session) {
                var lastTap = -1L
                var lastTapAt = androidx.compose.ui.geometry.Offset.Zero
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val start = down.position / density
                    touching = true
                    wake.trySend(Unit)
                    val node = session.press(start.x, start.y)
                    hold.holding = node != null
                    var moved = false
                    var pinched = false
                    var held = false
                    val longPress = scope.launch {
                        delay(viewConfiguration.longPressTimeoutMillis)
                        if (!moved && !pinched && node != null) {
                            held = session.longPress(start.x, start.y) != null
                            if (held) haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                        }
                    }
                    try {
                        do {
                            val event = awaitPointerEvent()
                            if (event.changes.count { it.pressed } >= 2) {
                                pinched = true
                                hold.holding = true
                                longPress.cancel()
                                val from = event.calculateCentroid(useCurrent = false)
                                val to = event.calculateCentroid(useCurrent = true)
                                if (from.isSpecified && to.isSpecified)
                                    session.pinch(
                                        from.x / density,
                                        from.y / density,
                                        to.x / density,
                                        to.y / density,
                                        event.calculateZoom(),
                                    )
                                event.changes.forEach { it.consume() }
                            } else if (!pinched) {
                                val change = event.changes.first()
                                val point = change.position / density
                                if (!moved && (point - start).getDistance() >= 10f) {
                                    moved = true
                                    longPress.cancel()
                                }
                                if (moved && node != null && change.pressed) {
                                    session.drag(point.x, point.y)
                                    change.consume()
                                }
                                if (!change.pressed && !moved && !held) {
                                    val path = session.tap(start.x, start.y)
                                    if (path != null) {
                                        lastTap = -1L
                                        dispatch(Action.BaseRowOpened(path))
                                    } else if (
                                        lastTap >= 0 &&
                                            down.uptimeMillis - lastTap <=
                                                viewConfiguration.doubleTapTimeoutMillis &&
                                            (start - lastTapAt).getDistance() <= 20f
                                    ) {
                                        session.zoomAt(start.x, start.y, 2f)
                                        lastTap = -1L
                                    } else {
                                        lastTap = change.uptimeMillis
                                        lastTapAt = start
                                    }
                                }
                            }
                        } while (event.changes.any { it.pressed })
                    } finally {
                        longPress.cancel()
                        session.release()
                        hold.holding = false
                        touching = false
                        if (moved || pinched) lastTap = -1L
                        wake.trySend(Unit)
                    }
                }
            }
        ) {
            GraphCanvas(model, { frame }, labels, Modifier.fillMaxSize())
            GraphNodeTargets(model, { frame }, dispatch)
        }
        if (model.legend.isNotEmpty())
            Column(
                Modifier.align(Alignment.TopEnd)
                    .padding(8.dp)
                    .onGloballyPositioned {
                        val at = it.positionInParent()
                        session.setLegend(
                            at.x / density,
                            at.y / density,
                            it.size.width / density,
                            it.size.height / density,
                        )
                    }
                    .widthIn(max = 200.dp)
                    .heightIn(max = 200.dp)
                    .background(colors.bg.copy(alpha = .9f), RoundedCornerShape(6.dp))
                    .border(.5.dp, colors.hairline, RoundedCornerShape(6.dp))
                    .verticalScroll(rememberScrollState())
                    .padding(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                for (entry in model.legend)
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Spacer(
                            Modifier.size(7.dp)
                                .background(entry.color.color(colors.accent), CircleShape)
                        )
                        Text(entry.name, color = colors.fg, fontSize = 12.sp)
                    }
            }
        if (model.summaries.isNotEmpty())
            Text(
                model.summaries.joinToString("\n"),
                Modifier.align(Alignment.BottomEnd)
                    .background(colors.bg.copy(alpha = .9f))
                    .padding(8.dp),
                color = colors.muted,
                fontSize = 12.sp,
            )
    }
}

/** Debug builds log the frame pacing of each burst of motion (S7A: measured on 120 nodes). */
private class FramePacing {
    private val times = ArrayList<Float>()
    private val pulls = ArrayList<Float>()

    fun add(dt: Float, pull: Float) {
        if (!BuildConfig.DEBUG) return
        times += dt
        pulls += pull
    }

    fun flush(nodes: Int) {
        if (times.size < 30) {
            times.clear()
            pulls.clear()
            return
        }
        val sorted = times.sorted()
        val mean = times.average()
        val p95 = sorted[(sorted.size * 95 / 100).coerceAtMost(sorted.size - 1)]
        Log.i(
            "DatalithGraph",
            "pacing nodes=$nodes frames=${times.size} fps=${"%.1f".format(1 / mean)} " +
                "mean=${"%.2f".format(mean * 1000)}ms p95=${"%.2f".format(p95 * 1000)}ms " +
                "max=${"%.2f".format(sorted.last() * 1000)}ms " +
                "frame()=${"%.3f".format(pulls.average() * 1000)}ms",
        )
        times.clear()
        pulls.clear()
    }
}

internal fun GraphFrame.center(i: Int) =
    androidx.compose.ui.geometry.Offset(centers[2 * i], centers[2 * i + 1])
