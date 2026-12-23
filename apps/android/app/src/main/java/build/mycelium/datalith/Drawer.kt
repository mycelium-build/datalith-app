package build.mycelium.datalith

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.material3.DrawerDefaults
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.Alignment
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.IntOffset
import build.mycelium.datalith.core.*
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private class Panel(private val scope: CoroutineScope, open: Boolean) {
    var position by mutableFloatStateOf(if (open) 1f else 0f)
    private var motion: Job? = null

    fun drag(fraction: Float) {
        motion?.cancel()
        position = fraction.coerceIn(0f, 1f)
    }

    fun settle(open: Boolean) {
        motion?.cancel()
        val target = if (open) 1f else 0f
        if (target == position) return
        motion = scope.launch {
            animate(position, target, animationSpec = spring(1f, 500f, .001f)) { value, _ ->
                position = value.coerceIn(0f, 1f)
            }
        }
    }
}

private fun Vault.canDrag(): Boolean {
    if (busy || searching || conflict || (composing && !editing)) return false
    val field = editor?.field ?: return true
    return field.selection.collapsed && field.composition == null
}

@Composable
internal fun FileDrawer(
    vault: Vault, files: @Composable () -> Unit, page: @Composable () -> Unit,
    right: Boolean = false, enabled: Boolean = true,
) {
    val scope = rememberCoroutineScope()
    val open = if (right) vault.showOutline else vault.showFiles
    val direction = if (right) -1 else 1
    val title = if (right) TextKey.OUTLINE else TextKey.FILES
    val panel = remember { Panel(scope, open) }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val pageFocus = remember { FocusRequester() }
    val fileFocus = remember { FocusRequester() }
    fun close() {
        if (right) vault.showOutline = false else vault.showFiles = false
        panel.settle(false)
    }
    fun requestOpen() {
        if (if (right) vault.showOutline else vault.showFiles) panel.settle(true)
        else if (!vault.canDrag()) panel.settle(false)
        else if (right) {
            keyboard?.hide()
            vault.showOutline = true
        } else vault.flushDrawer {
            focus.clearFocus()
            keyboard?.hide()
            vault.showFiles = true
        }
    }
    LaunchedEffect(open, vault.busy) {
        if (!vault.busy) panel.settle(open)
    }
    var visited by remember { mutableStateOf(false) }
    LaunchedEffect(open) {
        if (open) {
            visited = true
            fileFocus.requestFocus()
        } else if (visited && (!right || !vault.editing)) pageFocus.requestFocus()
    }
    val density = LocalDensity.current
    val keyboardHeight = WindowInsets.ime.getBottom(density)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = minOf(maxWidth * .84f, DrawerDefaults.MaximumDrawerWidth)
        val pixels = with(density) { width.toPx() }
        val gestures = Modifier.pointerInput(pixels, keyboardHeight) {
            val edge = Tokens.space6.toPx()
            // The default 125 dp/s misses a 40 dp reversal in half a second.
            val threshold = 70 * density.density
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                if (down.position.x !in edge..(size.width - edge) || !vault.canDrag()) return@awaitEachGesture
                if (if (right) vault.showFiles else vault.showOutline) return@awaitEachGesture
                if (right) vault.childForward = false else vault.childDrag = false
                val startedOpen = if (right) vault.showOutline else vault.showFiles
                val tracker = VelocityTracker()
                tracker.addPosition(down.uptimeMillis, down.position)
                var lastMove = down.uptimeMillis
                var origin: Float? = null
                try {
                    while (true) {
                        val change = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: break
                        if (change.id != down.id || change.isConsumed) break
                        val delta = change.position - down.position
                        if (change.position != change.previousPosition) {
                            lastMove = change.uptimeMillis
                            tracker.addPosition(change.uptimeMillis, change.position)
                        }
                        if (origin == null) {
                            if ((if (right) vault.childForward else vault.childDrag) || !change.pressed || change.uptimeMillis - down.uptimeMillis >= 400 || !vault.canDrag()) break
                            if (abs(delta.x) < viewConfiguration.touchSlop && abs(delta.y) < viewConfiguration.touchSlop) continue
                            if (abs(delta.x) <= 1.2f * abs(delta.y)) break
                            if ((panel.position == 0f && direction * delta.x < 0) || (panel.position == 1f && direction * delta.x > 0)) break
                            // A second down on selectable text can start word selection
                            // before the drag crosses slop. Drop its handles only once
                            // the drawer owns the gesture, even if it later snaps shut.
                            if (!startedOpen && !vault.editing) focus.clearFocus()
                            origin = panel.position
                        }
                        change.consume()
                        panel.drag(origin + direction * delta.x / pixels)
                        if (!change.pressed) {
                            val velocity = if (change.uptimeMillis - lastMove > 50) 0f else direction * tracker.calculateVelocity().x
                            val expand = if (abs(velocity) >= threshold) velocity > 0 else panel.position > .5f
                            origin = null
                            if (expand) requestOpen() else close()
                            break
                        }
                    }
                } finally {
                    if (origin != null) panel.settle(startedOpen)
                }
            }
        }
        Box(Modifier.fillMaxSize().then(if (enabled) gestures else Modifier)) {
            Box(Modifier.fillMaxSize().focusRequester(pageFocus).focusable().then(
                if (open) Modifier.clearAndSetSemantics {} else Modifier.semantics {
                    if (enabled) customActions = listOf(CustomAccessibilityAction(text(if (right) title else TextKey.OPEN_DRAWER)) { requestOpen(); true })
                }
            )) { page() }
            val visible by remember { derivedStateOf { panel.position > 0f } }
            if (visible || open) {
                val scrim = DrawerDefaults.scrimColor
                Canvas(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { close() } }.semantics {
                    contentDescription = text(TextKey.CLOSE)
                    onClick { close(); true }
                }) { drawRect(scrim, alpha = panel.position * scrim.alpha) }
                ModalDrawerSheet(Modifier.align(if (right) Alignment.CenterEnd else Alignment.CenterStart)
                    .offset { IntOffset(((panel.position - 1f) * direction * pixels).roundToInt(), 0) }
                    .width(width).focusRequester(fileFocus).focusable().semantics {
                        paneTitle = text(title)
                        dismiss { close(); true }
                    }, drawerContainerColor = rgba(colors().surface)) {
                    files()
                }
            }
        }
        PredictiveBackHandler(open) { events ->
            var first: Float? = null
            val start = panel.position
            try {
                events.collect { event ->
                    val x = event.touchX
                    if (first == null) first = x
                    panel.drag(start - .22f * abs(x - requireNotNull(first)) / pixels)
                }
                close()
            } catch (e: CancellationException) {
                panel.settle(true)
                throw e
            }
        }
    }
}

// The initial pass visits the drawer before this child. Decide ownership once per touch.
internal fun Modifier.reserveDrag(vault: Vault, scroll: androidx.compose.foundation.gestures.ScrollableState? = null) =
    pointerInput(vault, scroll) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            if (scroll == null || scroll.canScrollBackward) vault.childDrag = true
            if (scroll == null || scroll.canScrollForward) vault.childForward = true
        }
    }
