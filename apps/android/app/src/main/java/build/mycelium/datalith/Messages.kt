@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import kotlin.math.abs
import kotlinx.coroutines.launch
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.semantics.*
import kotlinx.coroutines.delay

class Notice(val text: String, val error: Boolean, val undo: ((() -> Unit) -> Unit)? = null)

@Composable
fun BoxScope.Messages(commands: FileCommands, items: MutableList<Notice> = commands.messages) {
    val accessibility = LocalAccessibilityManager.current
    LaunchedEffect(items.size) {
        while (items.size > 3) items.removeAt(0)
    }
    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().safeDrawingPadding()
        .padding(start = 12.dp, end = 12.dp, bottom = maxOf(commands.findHeight, Tokens.barAndroid + Tokens.fib34)).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        items.takeLast(3).forEach { notice ->
            key(notice) {
                if (notice.error) RejectFeedback(notice)
                if (!notice.error) LaunchedEffect(notice) {
                    val duration = if (notice.undo == null) 5000L else 8000L
                    delay(accessibility?.calculateRecommendedTimeoutMillis(duration,
                        containsIcons = true, containsText = true, containsControls = true) ?: duration)
                    items.remove(notice)
                }
                Surface(Modifier.fillMaxWidth().swipeNotice { items.remove(notice) }.semantics { liveRegion = LiveRegionMode.Polite },
                    color = if (colors.dark) colors.surfaceControl else colors.surfaceBar, contentColor = colors.text, shadowElevation = 4.dp,
                    shape = RoundedCornerShape(4.dp)) {
                    Row(Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (notice.error) PixelIcon("triangle-alert", "Error", colors.danger)
                        Text(notice.text, Modifier.weight(1f).padding(8.dp), style = styles.uiSecondary)
                        if (notice.undo != null) TextButton({
                            commands.bases.finishCell { notice.undo { items.remove(notice) } }
                        }, enabled = !commands.busy) { Text("Undo", color = colors.textLink) }
                        IconButton({ items.remove(notice) }) { PixelIcon("close", "Dismiss", small = true) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Modifier.swipeNotice(dismiss: () -> Unit): Modifier {
    var drag by remember { mutableStateOf(Offset.Zero) }
    val arrival = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { arrival.animateTo(1f, tween(200, easing = LinearOutSlowInEasing)) }
    fun reset() {
        val start = drag
        scope.launch { animate(1f, 0f, animationSpec = tween(200)) { progress, _ -> drag = start * progress } }
    }
    return graphicsLayer {
        val horizontal = abs(drag.x) > drag.y
        translationX = if (horizontal) drag.x else 0f
        translationY = 14.dp.toPx() * (1f - arrival.value) + if (horizontal) 0f else drag.y
        val distance = maxOf(abs(drag.x), drag.y)
        alpha = arrival.value * (1f - (distance / 160.dp.toPx()).coerceAtMost(.8f))
    }.pointerInput(Unit) {
        detectDragGestures(
            onDragEnd = { if (maxOf(abs(drag.x), drag.y) > 50.dp.toPx()) dismiss() else reset() },
            onDragCancel = ::reset,
        ) { change, delta ->
            change.consume()
            drag += delta
        }
    }
}
