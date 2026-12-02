package build.mycelium.datalith.native.shell

import android.os.SystemClock
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.widget.FrameLayout
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.delay

@Composable
fun ToastHost(queue: ToastQueue, modifier: Modifier = Modifier) {
    val items by queue.notices.collectAsState()
    Column(
        modifier.padding(horizontal = 16.dp).widthIn(max = 480.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        items.forEachIndexed { index, notice ->
            key(notice) {
                var focused by remember { mutableStateOf(false) }
                LaunchedEffect(focused) {
                    if (!focused) {
                        val start = SystemClock.elapsedRealtime()
                        try {
                            delay(notice.remaining)
                            queue.dismiss(notice)
                        } finally {
                            notice.remaining =
                                (notice.remaining - (SystemClock.elapsedRealtime() - start))
                                    .coerceAtLeast(0)
                        }
                    }
                }
                // TalkBack moves accessibility focus independently of Compose input focus.
                val parent = rememberCompositionContext()
                AndroidView(
                    modifier =
                        Modifier.fillMaxWidth().scale(1f - .025f * (items.lastIndex - index)),
                    factory = { context ->
                        object : FrameLayout(context) {
                                override fun requestSendAccessibilityEvent(
                                    child: View,
                                    event: AccessibilityEvent,
                                ): Boolean {
                                    when (event.eventType) {
                                        AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED ->
                                            focused = true
                                        AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED ->
                                            focused = false
                                    }
                                    return super.requestSendAccessibilityEvent(child, event)
                                }
                            }
                            .apply {
                                addView(
                                    ComposeView(context).apply {
                                        setParentCompositionContext(parent)
                                        setContent { ToastCard(notice, queue) }
                                    }
                                )
                            }
                    },
                )
            }
        }
    }
}

@Composable
private fun ToastCard(notice: Notice, queue: ToastQueue) {
    val shape = RoundedCornerShape(10.dp)
    Row(
        Modifier.fillMaxWidth()
            .background(lerp(colors.bg, colors.fg, .03f), shape)
            .border(1.dp, colors.hairline, shape)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .pointerInput(notice) {
                var distance = 0f
                detectVerticalDragGestures(
                    onDragStart = { distance = 0f },
                    onDragEnd = { if (distance > 24.dp.toPx()) queue.dismiss(notice) },
                ) { change, delta ->
                    change.consume()
                    distance += delta
                }
            }
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val tint =
            when (notice.kind) {
                ToastKind.Info -> colors.info
                ToastKind.Success -> colors.success
                ToastKind.Warning -> colors.warning
                ToastKind.Error -> colors.danger
            }
        Glyph(
            when (notice.kind) {
                ToastKind.Success -> R.drawable.check
                ToastKind.Error,
                ToastKind.Warning -> R.drawable.triangle_alert
                ToastKind.Info -> R.drawable.note
            },
            tint = tint,
        )
        Text(notice.message, Modifier.weight(1f), fontSize = 15.sp, color = colors.fg)
        notice.label?.let {
            TextButton(
                onClick = { queue.dismiss(notice, true) },
                modifier = Modifier.widthIn(max = 132.dp),
            ) {
                Text(it)
            }
        }
    }
}
