package build.mycelium.datalith

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.*
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.OutputTransformation
import build.mycelium.datalith.core.TextKey
import build.mycelium.datalith.core.text
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

internal class ReadingTap(
    val vault: Vault, val list: LazyListState, private val passage: Passage, private val source: String,
) {
    var top = 0f
    var pending: Job? = null
    var selecting = false
    var clearing = false

    fun edit(offset: Int, line: Float, baseline: Boolean = false) {
        if (list.isScrollInProgress || vault.busy && !vault.previewing || !vault.canEdit || vault.composing || vault.showFiles ||
            vault.source != source || offset !in 0..source.length) return
        val safe = if (offset in 1 until source.length && source[offset].isLowSurrogate()) offset - 1 else offset
        passage.entry = Anchor(safe, (line - top).roundToInt(), baseline)
        passage.exit = null
        vault.beginEditing(safe)
    }

    val belowText = Modifier.onGloballyPositioned { top = it.positionInRoot().y }.pointerInput(this) {
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            pending?.cancel()
            val moving = list.isScrollInProgress
            clearing = selecting
            selecting = false
            val info = list.layoutInfo
            val last = info.visibleItemsInfo.lastOrNull() ?: return@awaitEachGesture
            val end = last.offset + last.size - info.viewportStartOffset
            if (moving || clearing || last.index != info.totalItemsCount - 1 || down.position.y < end) return@awaitEachGesture
            val up = waitForUpOrCancellation() ?: return@awaitEachGesture
            if (up.uptimeMillis - down.uptimeMillis < viewConfiguration.longPressTimeoutMillis &&
                (up.position - down.position).getDistance() <= viewConfiguration.touchSlop) edit(source.length, top + end)
        }
    }
}

@Composable
internal fun ReadingText(original: AnnotatedString, style: TextStyle, tap: ReadingTap?, part: Int = 0) {
    val value = marked(original, part)
    val page = LocalPage.current
    val row = LocalRow.current
    val track = part == 0 && row >= 0
    DisposableEffect(page, row, track) { onDispose { if (track) page?.lines?.remove(row) } }
    if (tap == null) {
        SelectionContainer { Text(value, style = style, onTextLayout = { if (track) page?.lines?.set(row, it) }) }
        return
    }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var coordinates by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var selected by remember(value) { mutableStateOf<TextFieldState?>(null) }
    val selection = selected
    if (selection != null) {
        val focus = remember { FocusRequester() }
        var active by remember { mutableStateOf(false) }
        BasicTextField(selection,
            Modifier.focusRequester(focus).onFocusChanged {
                if (active && !it.isFocused) { selected = null; tap.selecting = false }
                active = it.isFocused
            }, readOnly = true, textStyle = style.copy(color = rgba(colors().text)), outputTransformation = OutputTransformation {
                for (span in value.spanStyles) addStyle(span.item, span.start, span.end)
            })
        LaunchedEffect(selection.selection) {
            if (selection.selection.collapsed) selected = null
        }
        LaunchedEffect(focus) { focus.requestFocus() }
        return
    }
    val scope = rememberCoroutineScope()
    fun edit(index: Int) {
        val result = layout ?: return
        val bounds = coordinates?.takeIf { it.isAttached } ?: return
        val range = value.getStringAnnotations("source", index, index + 1).firstOrNull() ?: return
        val offset = range.item.toInt() + index - range.start
        tap.edit(offset, bounds.positionInRoot().y + result.getLineBaseline(result.getLineForOffset(index)), baseline = true)
    }
    val interaction = Modifier.onGloballyPositioned { coordinates = it }.semantics {
        val first = value.getStringAnnotations("source", 0, value.length).firstOrNull()
        if (first != null) customActions = listOf(CustomAccessibilityAction(text(TextKey.EDIT)) { edit(first.start); true })
    }.pointerInput(value, tap) {
        var last: Offset? = null
        var time = 0L
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            val double = last?.let { (it - down.position).getDistance() < viewConfiguration.touchSlop * 3 &&
                down.uptimeMillis - time <= viewConfiguration.doubleTapTimeoutMillis } == true
            last = null
            if (tap.list.isScrollInProgress || tap.clearing) return@awaitEachGesture
            val result = layout ?: return@awaitEachGesture
            val index = result.getOffsetForPosition(down.position).coerceAtMost(value.lastIndex)
            if (index < 0 || value.getLinkAnnotations(index, index + 1).isNotEmpty()) return@awaitEachGesture
            val up = waitForUpOrCancellation(PointerEventPass.Initial) ?: return@awaitEachGesture
            if ((up.position - down.position).getDistance() > viewConfiguration.touchSlop) return@awaitEachGesture
            if (up.uptimeMillis - down.uptimeMillis >= viewConfiguration.longPressTimeoutMillis) {
                tap.selecting = true
            } else if (double) {
                val word = result.getWordBoundary(index)
                if (!word.collapsed) {
                    selected = TextFieldState(value.text, word)
                    tap.selecting = true
                }
            } else {
                last = down.position
                time = up.uptimeMillis
                val timeout = viewConfiguration.doubleTapTimeoutMillis
                tap.pending = scope.launch { delay(timeout); edit(index) }
            }
        }
    }
    SelectionContainer { Text(value, interaction, style = style, onTextLayout = { layout = it; if (track) page?.lines?.set(row, it) }) }
}
