package build.mycelium.datalith

import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.material3.DrawerDefaults
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.*
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlinx.coroutines.flow.collectLatest

enum class Panel(val position: Float) { Files(1f), Closed(0f), Outline(-1f) }

@Composable
fun Panels(
    panel: Panel, hasOutline: Boolean, change: (Panel) -> Unit,
    files: @Composable () -> Unit, outline: @Composable () -> Unit, content: @Composable () -> Unit,
) {
    var drag by remember { mutableStateOf<Float?>(null) }
    val motion = remember { Animatable(panel.position) }
    LaunchedEffect(panel) {
        snapshotFlow { drag }.collectLatest { fraction ->
            if (fraction == null) motion.animateTo(panel.position, spring(stiffness = Spring.StiffnessMedium))
            else motion.snapTo(fraction)
        }
    }
    val position = { drag ?: motion.value }
    val latest by rememberUpdatedState(change)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val display = LocalDensity.current
        val width = with(display) {
            minOf(constraints.maxWidth.toDp() - Tokens.barAndroid, DrawerDefaults.MaximumDrawerWidth)
        }
        val pixels = with(display) { width.toPx() }
        DisposableEffect(panel, pixels) { onDispose { drag = null } }
        val outlineAvailable by rememberUpdatedState(hasOutline)
        val gestures = Modifier.pointerInput(panel, pixels) {
            val speed = VelocityTracker()
            var owner = panel
            detectHorizontalDragGestures(
                onDragStart = { owner = panel; speed.resetTracking() },
                onDragCancel = { drag = null },
                onDragEnd = {
                    val velocity = speed.calculateVelocity().x
                    latest(destination(panel, position(), velocity / display.density, outlineAvailable, owner))
                    drag = null
                },
            ) { event, distance ->
                speed.addPosition(event.uptimeMillis, event.position)
                if (owner == Panel.Closed) owner = dragSide(distance)
                val min = if (outlineAvailable && owner != Panel.Files) -1f else 0f
                val max = if (owner == Panel.Outline) 0f else 1f
                drag = (position() + distance / pixels).coerceIn(min, max)
            }
        }
        val overflow = remember(panel, pixels) {
            object : NestedScrollConnection {
                private var handedOff = false
                override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                    if (panel != Panel.Closed || source != NestedScrollSource.UserInput || available.x == 0f)
                        return Offset.Zero
                    if (!handedOff && (available.x < 0 || consumed.x != 0f)) return Offset.Zero
                    handedOff = true
                    drag = (position() + available.x / pixels).coerceIn(0f, 1f)
                    return Offset(available.x, 0f)
                }
                override suspend fun onPreFling(available: Velocity): Velocity {
                    if (!handedOff) return Velocity.Zero
                    handedOff = false
                    latest(destination(panel, position(), available.x / display.density, false))
                    drag = null
                    return Velocity(available.x, 0f)
                }
            }
        }
        Box(Modifier.fillMaxSize().nestedScroll(overflow).then(gestures)) {
            val accessibility = if (panel == Panel.Closed) Modifier.semantics {
                customActions = buildList {
                    add(CustomAccessibilityAction("Files") { change(Panel.Files); true })
                    if (hasOutline) add(CustomAccessibilityAction("Outline") { change(Panel.Outline); true })
                }
            } else Modifier.clearAndSetSemantics {}
            Box(accessibility) { content() }
            val side by remember { derivedStateOf { position().compareTo(0f) } }
            if (side != 0) {
                Box(Modifier.fillMaxSize().graphicsLayer { alpha = abs(position()) }
                    .background(colors.scrim).clickable(onClickLabel = "Close panel") { change(Panel.Closed) })
                val left = side > 0
                val shape = if (left) RoundedCornerShape(topEnd = 16.dp, bottomEnd = 16.dp)
                    else RoundedCornerShape(topStart = 16.dp, bottomStart = 16.dp)
                Surface(
                    Modifier.align(if (left) Alignment.CenterStart else Alignment.CenterEnd)
                        .width(width).fillMaxHeight().graphicsLayer { translationX = (position() - side) * pixels },
                    shape = shape, color = colors.surfaceSidebar, contentColor = colors.text,
                ) { if (left) files() else outline() }
            }
        }
    }
}

private fun dragSide(distance: Float) = when {
    distance > 0 -> Panel.Files
    distance < 0 -> Panel.Outline
    else -> Panel.Closed
}

private fun destination(start: Panel, position: Float, speed: Float, outline: Boolean, owner: Panel = start): Panel {
    val projected = if (abs(speed) > 400f) position + speed / 1000 else position
    val threshold = if (start == Panel.Closed) .4f else .6f
    return when {
        projected > threshold && owner != Panel.Outline -> Panel.Files
        projected < -threshold && outline && owner != Panel.Files -> Panel.Outline
        else -> Panel.Closed
    }
}
