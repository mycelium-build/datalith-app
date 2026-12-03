package build.mycelium.datalith.native.parity

import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.widget.FrameLayout
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.Toast
import build.mycelium.datalith.core.ToastKind
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors

// The registry of ToastKind (architecture §12.7): the tint of each tone, and the toast stack. The
// core times, stacks and announces every toast; this file draws them and reports a swipe, the
// action, and a finger or the screen reader's focus on it (which holds a toast's clock).

/** The tint of a toast's tone. */
val ToastKind.tint: Color
    @Composable
    get() =
        when (this) {
            ToastKind.INFO -> colors.info
            ToastKind.SUCCESS -> colors.success
            ToastKind.WARNING -> colors.warning
            ToastKind.ERROR -> colors.danger
        }

/** The core's toasts, oldest first. */
@Composable
fun ToastHost(toasts: List<Toast>, dispatch: (Action) -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier.padding(horizontal = 16.dp).widthIn(max = 480.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        toasts.forEachIndexed { index, toast ->
            key(toast.id) {
                var focused by remember { mutableStateOf(false) }
                var touched by remember { mutableStateOf(false) }
                // The core holds the clock while a finger or the screen reader is on the toast.
                val held = focused || touched
                LaunchedEffect(held) { dispatch(Action.ToastHeld(toast.id, held)) }
                // TalkBack moves accessibility focus independently of Compose input focus.
                val parent = rememberCompositionContext()
                val latest by rememberUpdatedState(toast)
                AndroidView(
                    modifier = Modifier.fillMaxWidth().scale(1f - .025f * (toasts.lastIndex - index)),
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
                                        setContent { ToastCard(latest, dispatch) { touched = it } }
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
private fun ToastCard(toast: Toast, dispatch: (Action) -> Unit, touched: (Boolean) -> Unit) {
    val shape = RoundedCornerShape(10.dp)
    Row(
        Modifier.fillMaxWidth()
            .testTag("toast")
            // From touch down to the last finger up, seen before the swipe and the action button
            // and consuming nothing.
            .pointerInput(toast.id) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    touched(true)
                    try {
                        do {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                        } while (event.changes.any { it.pressed })
                    } finally {
                        touched(false)
                    }
                }
            }
            .background(lerp(colors.bg, colors.fg, .03f), shape)
            .border(1.dp, colors.hairline, shape)
            .pointerInput(toast.id) {
                var distance = 0f
                detectVerticalDragGestures(
                    onDragStart = { distance = 0f },
                    onDragEnd = {
                        if (distance > 24.dp.toPx()) dispatch(Action.ToastDismissed(toast.id))
                    },
                ) { change, delta ->
                    change.consume()
                    distance += delta
                }
            }
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Glyph(toast.icon.drawable, tint = toast.kind.tint)
        Text(toast.text, Modifier.weight(1f), fontSize = 15.sp, color = colors.fg)
        toast.action?.let {
            TextButton(
                onClick = { dispatch(Action.ToastAction(toast.id)) },
                modifier = Modifier.widthIn(max = 132.dp),
            ) {
                Text(it)
            }
        }
    }
}
