@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.animation.core.*
import androidx.compose.ui.graphics.graphicsLayer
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
        .padding(start = 16.dp, end = 16.dp, bottom = maxOf(commands.findHeight, barClearance))
        .centeredWidth(560.dp).verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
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
                    color = if (colors.dark) colors.surfaceControl else colors.surfaceBar, contentColor = colors.text, shadowElevation = Tokens.fib3,
                    shape = RoundedCornerShape(4.dp)) {
                    Row(Modifier.padding(start = Tokens.fib13), verticalAlignment = Alignment.CenterVertically) {
                        if (notice.error) PixelIcon("triangle-alert", "Error", colors.danger)
                        Text(notice.text, Modifier.weight(1f).padding(Tokens.fib8), style = styles.uiSecondary)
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
    val arrival = remember { Animatable(0f) }
    val motion = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    LaunchedEffect(Unit) { arrival.animateTo(1f, motion) }
    return graphicsLayer {
        translationY = 14.dp.toPx() * (1f - arrival.value)
        alpha = arrival.value
    }.swipeAway(notice = true, close = dismiss)
}
