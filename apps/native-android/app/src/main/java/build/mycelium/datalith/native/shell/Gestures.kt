package build.mycelium.datalith.native.shell

import androidx.compose.animation.core.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.*
import kotlin.math.*
import kotlinx.coroutines.flow.collectLatest

@Composable
fun motion(open: Boolean, drag: State<Float?>): State<Float> {
    val spring = remember { Animatable(if (open) 1f else 0f) }
    LaunchedEffect(open, drag) {
        snapshotFlow { drag.value }
            .collectLatest { fraction ->
                if (fraction == null)
                    spring.animateTo(
                        if (open) 1f else 0f,
                        spring(stiffness = Spring.StiffnessMedium),
                    )
                else spring.snapTo(fraction)
            }
    }
    return remember(drag, spring) { derivedStateOf { drag.value ?: spring.value } }
}

/** The initial down fixes eligibility, including whether the reading surface was at its top. */
fun Modifier.workspaceGestures(
    drawer: Boolean,
    searching: Boolean,
    enabled: Boolean,
    width: Float,
    docked: Boolean,
    blocked: () -> Boolean,
    onTable: (Offset) -> Boolean,
    onDock: (Offset) -> Boolean,
    atTop: (Offset) -> Boolean,
    slide: (Float?) -> Unit,
    pull: (Float?) -> Unit,
    commitDrawer: (Boolean) -> Unit,
    commitSearch: (Boolean) -> Unit,
): Modifier = composed {
    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    val gestures = WindowInsets.systemGestures
    val left = gestures.getLeft(density, direction)
    val right = gestures.getRight(density, direction)
    val blockedNow by rememberUpdatedState(blocked)
    val topNow by rememberUpdatedState(atTop)
    val tableNow by rememberUpdatedState(onTable)
    val dockNow by rememberUpdatedState(onDock)
    val handoff = remember { floatArrayOf(0f) }
    var tablePan by remember { mutableStateOf(false) }
    val scroll =
        remember(drawer, searching, enabled, docked, width) {
            object : NestedScrollConnection {
                // A horizontal child owns its pan until it reports unused rightward movement.
                override fun onPostScroll(
                    consumed: Offset,
                    available: Offset,
                    source: NestedScrollSource,
                ): Offset {
                    if (
                        enabled &&
                            !blockedNow() &&
                            !drawer &&
                            !searching &&
                            !docked &&
                            tablePan &&
                            available.x > 0 &&
                            available.y == 0f
                    ) {
                        handoff[0] = (handoff[0] + available.x).coerceAtMost(width)
                        slide(handoff[0] / width)
                        return Offset(available.x, 0f)
                    }
                    return Offset.Zero
                }
            }
        }
    nestedScroll(scroll).pointerInput(drawer, searching, enabled, width, left, right, docked) {
        if (!enabled) return@pointerInput
        val slop = 10.dp.toPx()
        val reveal = 80.dp.toPx()
        val fling = 800.dp.toPx()
        try {
            awaitEachGesture {
                val down =
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                if (down.position.x < left || down.position.x > size.width - right)
                    return@awaitEachGesture
                if (blockedNow()) return@awaitEachGesture
                if (dockNow(down.position)) return@awaitEachGesture
                val table = !drawer && tableNow(down.position)
                tablePan = false
                handoff[0] = 0f
                val top = topNow(down.position)
                val velocity = VelocityTracker()
                velocity.addPosition(down.uptimeMillis, down.position)
                var axis: Orientation? = null
                var progress = 0f
                do {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val p = event.changes.first()
                    if (
                        blockedNow() ||
                            event.changes.size > 1 ||
                            (axis == null &&
                                p.uptimeMillis - down.uptimeMillis >
                                    viewConfiguration.longPressTimeoutMillis)
                    ) {
                        slide(null)
                        pull(null)
                        break
                    }
                    val delta = p.position - down.position
                    velocity.addPosition(p.uptimeMillis, p.position)
                    if (axis == null && max(abs(delta.x), abs(delta.y)) >= slop) {
                        axis =
                            if (abs(delta.x) > abs(delta.y)) Orientation.Horizontal
                            else Orientation.Vertical
                        if (
                            axis == Orientation.Horizontal &&
                                (docked || searching || (!drawer && !table && delta.x < 0))
                        )
                            break
                        if (
                            axis == Orientation.Vertical &&
                                (drawer ||
                                    (!searching && (!top || delta.y < 0)) ||
                                    (searching && (!top || delta.y > 0)))
                        )
                            break
                    }
                    if (axis == null) continue
                    if (table && !docked && axis == Orientation.Horizontal) {
                        tablePan = p.pressed
                        if (!p.pressed && handoff[0] > 0f) {
                            commitDrawer(
                                handoff[0] / width > .4f || velocity.calculateVelocity().x > fling
                            )
                            slide(null)
                        }
                        continue
                    }
                    p.consume()
                    progress =
                        if (axis == Orientation.Horizontal) {
                            ((if (drawer) 1f else 0f) + delta.x / width)
                                .coerceIn(0f, 1f)
                                .also(slide)
                        } else {
                            ((if (searching) 1f else 0f) + delta.y / reveal)
                                .coerceIn(0f, 1f)
                                .also(pull)
                        }
                    if (!p.pressed) {
                        val v = velocity.calculateVelocity()
                        if (axis == Orientation.Horizontal) {
                            commitDrawer(
                                if (abs(v.x) > fling) v.x > 0
                                else progress > if (drawer) .6f else .4f
                            )
                            slide(null)
                        } else {
                            commitSearch(if (abs(v.y) > fling) v.y > 0 else progress > .5f)
                            pull(null)
                        }
                    }
                } while (p.pressed)
            }
        } finally {
            tablePan = false
            slide(null)
            pull(null)
        }
    }
}
