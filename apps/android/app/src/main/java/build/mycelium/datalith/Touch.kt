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
