package build.mycelium.datalith

import androidx.compose.animation.core.*
import androidx.compose.foundation.gestures.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.dp
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import kotlin.math.abs
import kotlin.math.sign
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalHapticFeedback

@Composable
fun selectionTick(): () -> Unit {
    val feedback = LocalHapticFeedback.current
    return { feedback.performHapticFeedback(HapticFeedbackType.SegmentTick) }
}

@Composable
fun Modifier.cardPress(): Modifier {
    var pressed by remember { mutableStateOf(false) }
    val scale by animateFloatAsState(if (pressed) .97f else 1f, MaterialTheme.motionScheme.fastSpatialSpec())
    return graphicsLayer { scaleX = scale; scaleY = scale }.pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(false, PointerEventPass.Initial)
            pressed = true
            try {
                waitForUpOrCancellation(PointerEventPass.Initial)
            } finally { pressed = false }
        }
    }
}

@Composable
fun RejectFeedback(error: Any?) {
    val feedback = LocalHapticFeedback.current
    LaunchedEffect(error) {
        if (error != null) feedback.performHapticFeedback(HapticFeedbackType.Reject)
    }
}

@Composable
fun toggleAction(done: Boolean, toggle: () -> Unit): () -> Unit {
    val feedback = LocalHapticFeedback.current
    return {
        feedback.performHapticFeedback(if (done) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn)
        toggle()
    }
}

@Composable
fun Modifier.strike(done: Boolean?, color: Color, layout: () -> TextLayoutResult?): Modifier {
    if (done == null) return this
    val progress by animateFloatAsState(if (done) 1f else 0f, MaterialTheme.motionScheme.fastEffectsSpec())
    return drawWithContent {
        drawContent()
        val result = layout() ?: return@drawWithContent
        val fraction = progress * result.lineCount
        repeat(result.lineCount) { line ->
            val start = result.getLineLeft(line)
            val width = result.getLineRight(line) - start
            val y = (result.getLineTop(line) + result.getLineBottom(line)) / 2
            val part = (fraction - line).coerceIn(0f, 1f)
            if (part > 0) drawLine(color, Offset(start, y), Offset(start + width * part, y), 1.dp.toPx())
        }
    }
}

@Composable
fun thresholdFeedback(): () -> Unit {
    val feedback = LocalHapticFeedback.current
    return { feedback.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate) }
}

@Composable
fun Modifier.swipeAway(notice: Boolean = false, close: () -> Unit): Modifier {
    val scope = rememberCoroutineScope()
    val threshold = thresholdFeedback()
    val dismiss by rememberUpdatedState(close)
    val motion = MaterialTheme.motionScheme.fastSpatialSpec<Float>()
    var movement by remember { mutableStateOf<Job?>(null) }
    var offset by remember { mutableFloatStateOf(0f) }
    var vertical by remember { mutableStateOf(false) }
    var bounds by remember { mutableStateOf(IntSize.Zero) }
    val limit = if (notice) with(LocalDensity.current) { 50.dp.toPx() } else bounds.width / 3f
    val speed = with(LocalDensity.current) { 800.dp.toPx() }
    fun settle(velocity: Float, released: Boolean) {
        val direction = when {
            !released -> 0f
            !notice && abs(velocity) >= speed -> velocity.sign
            abs(offset) >= limit -> offset.sign
            else -> 0f
        }
        val end = if (vertical) bounds.height * 2f else bounds.width.toFloat()
        movement = scope.launch {
            animate(offset, end * direction, velocity, motion) { value, _ -> offset = value }
            if (direction != 0f) dismiss()
        }
    }
    return onSizeChanged { bounds = it }.graphicsLayer {
        translationX = if (vertical) 0f else offset
        translationY = if (vertical) offset else 0f
        val extent = if (vertical) size.height * 2f else size.width
        alpha = (1f - abs(offset) / extent).coerceIn(0f, 1f)
    }.pointerInput(limit) {
        awaitEachGesture {
            val down = awaitFirstDown(false)
            movement?.cancel()
            val origin = offset
            val result = trackSwipe(down, notice, origin) { delta ->
                if (origin == 0f) vertical = delta.vertical
                val next = if (vertical) (origin + delta.y).coerceAtLeast(0f) else origin + delta.x
                if ((abs(offset) >= limit) != (abs(next) >= limit)) threshold()
                offset = next
            }
            if (result != null || offset != 0f) settle(result ?: 0f, result != null)
        }
    }
}

private val Offset.vertical get() = abs(y) > abs(x)

private suspend fun AwaitPointerEventScope.trackSwipe(
    down: PointerInputChange, notice: Boolean, origin: Float, update: (Offset) -> Unit,
): Float? {
    val tracker = VelocityTracker()
    tracker.addPosition(down.uptimeMillis, down.position)
    var vertical: Boolean? = null
    while (true) {
        val point = awaitPointerEvent().changes.first()
        if (point.isConsumed) return null
        tracker.addPosition(point.uptimeMillis, point.position)
        val delta = point.position - down.position
        if (!point.pressed) {
            if (vertical == null) return null
            point.consume()
            val speed = tracker.calculateVelocity()
            return if (vertical) speed.y else speed.x
        }
        if (vertical == null) {
            if (delta.getDistance() < viewConfiguration.touchSlop) continue
            vertical = delta.vertical
            if (vertical && (!notice || (origin == 0f && delta.y < 0f))) return null
        }
        point.consume()
        update(if (vertical) Offset(0f, delta.y) else Offset(delta.x, 0f))
    }
}
