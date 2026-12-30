package build.mycelium.datalith

import android.view.KeyEvent
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.*
import kotlinx.coroutines.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import build.mycelium.datalith.core.NoteAction.*

private val groupRadius = 12.dp
private val LocalPadHeight = compositionLocalOf { Tokens.barAndroid }

internal class PadMetrics(height: Dp) {
    private val small = height > 0.dp && height < 338.dp
    val padding = if (small) Tokens.fib8 else Tokens.fib13
    val gap = if (small) Tokens.fib5 else Tokens.fib8
    val row = if (small) ((height - padding * 2 - gap * 4) / 5).coerceIn(Tokens.rowAndroid, Tokens.barAndroid)
        else Tokens.barAndroid
}

@Composable
fun Gamepad(field: SourceField, draft: Draft, height: Dp) {
    val metrics = PadMetrics(height)
    CompositionLocalProvider(LocalPadHeight provides metrics.row) {
        PadLayout(field, draft, height, metrics.padding, metrics.gap)
    }
}

@Composable
private fun PadLayout(field: SourceField, draft: Draft, height: Dp, padding: Dp, gap: Dp) {
    var selecting by remember { mutableStateOf(false) }
    val start = minOf(draft.start, draft.end).toUInt()
    val end = maxOf(draft.start, draft.end).toUInt()
    val heading = activeNoteActions(draft.source, start, end).firstOrNull { it in H1..H5 }
    fun shift(out: Boolean) = field.applyChange(indentList(draft.source, start, end, out))
    val radius = groupRadius + padding
    Column(
        Modifier.fillMaxWidth().background(colors.surfaceSidebar, RoundedCornerShape(topStart = radius, topEnd = radius))
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.displayCutout).only(WindowInsetsSides.Bottom))
            .then(if (height > 0.dp) Modifier.height(height) else Modifier.heightIn(max = 350.dp)).verticalScroll(rememberScrollState()).padding(padding),
        verticalArrangement = Arrangement.spacedBy(gap),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            Box(Modifier.weight(3f)) { HeadingMenu(field, heading) }
            PadGroup(Modifier.weight(2f)) {
                PadKey("outdent", "Outdent") { shift(true) }
                PadKey("indent", "Indent") { shift(false) }
            }
            PadGroup(Modifier.weight(2f)) {
                PadKey("arrow-up-from-line", "Move line up") { field.action(MOVE_UP) }
                PadKey("arrow-down-from-line", "Move line down") { field.action(MOVE_DOWN) }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Formatting(field, Modifier.weight(3f), gap)
            Spacer(Modifier.weight(.8f))
            CursorPad(field, selecting, Modifier.weight(3f))
        }
        Row(horizontalArrangement = Arrangement.SpaceBetween) {
            PadGroup(Modifier.weight(3f)) {
                PadKey("trash", "Delete line") { field.deleteLine() }
                CompositionLocalProvider(LocalContentColor provides if (selecting) colors.textSelected else colors.text) {
                    PadKey("select", "Select while moving") { selecting = !selecting }
                }
            }
            Spacer(Modifier.weight(.8f))
            PadGroup(Modifier.weight(3f)) {
                PadKey("backspace", "Backspace", repeat = true) { field.sendKey(KeyEvent.KEYCODE_DEL) }
                PadKey("enter", "New line") { field.sendKey(KeyEvent.KEYCODE_ENTER) }
            }
        }
    }
}

@Composable
private fun HeadingMenu(field: SourceField, current: NoteAction?) {
    var open by remember { mutableStateOf(false) }
    PadGroup(Modifier.fillMaxWidth().clickable { open = true }) {
        Text(current?.name ?: "Body")
        PixelIcon("chevron-down", small = true)
    }
    AppMenu(open, { open = false }) {
        listOf(PLAIN, H1, H2, H3, H4, H5).forEach { level ->
            DropdownMenuItem(text = { Text(if (level == PLAIN) "Body" else level.name) },
                trailingIcon = { if (level == (current ?: PLAIN)) SelectionMark("Selected") },
                onClick = { field.action(level); open = false })
        }
    }
}

@Composable
private fun Formatting(field: SourceField, modifier: Modifier, gap: Dp) {
    var more by remember { mutableStateOf(false) }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(gap)) {
        PadGroup {
            PadKey("list", "Bullets") { field.action(BULLET) }
            PadKey("list-ordered", "Numbered list") { field.action(NUMBER) }
            PadKey("todo", "Checklist") { field.action(TASK) }
        }
        PadGroup {
            PadKey("strikethrough", "Strikethrough") { field.action(STRIKE) }
            PadKey("code", "Inline code") { field.action(INLINE_CODE) }
            PadKey("quote", "Quote") { field.action(QUOTE) }
        }
        PadGroup {
            PadKey("braces", "Code block") { field.action(CODE_BLOCK) }
            PadKey("table", "Table") { field.insert("\n|   |   |\n|---|---|\n|   |   |\n") }
            Row(Modifier.weight(1f)) {
                PadKey("plus", "Insert") { more = true }
                AppMenu(more, { more = false }) {
                    DropdownMenuItem(text = { Text("Divider") }, onClick = { field.insert("\n---\n"); more = false })
                    DropdownMenuItem(text = { Text("Web link") }, onClick = {
                        field.insert("[]()")
                        field.setSelection(field.selectionStart - 3)
                        more = false
                    })
                }
            }
        }
    }
}

@Composable
private fun CursorPad(field: SourceField, selecting: Boolean, modifier: Modifier) {
    fun move(key: Int) = field.sendKey(key, selecting)
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        PadGroup(Modifier.width(Tokens.rowAndroid)) {
            PadKey("chevron-up", "Up", repeat = true) { move(KeyEvent.KEYCODE_DPAD_UP) }
        }
        PadGroup {
            PadKey("chevron-left", "Left", repeat = true) { move(KeyEvent.KEYCODE_DPAD_LEFT) }
            Spacer(Modifier.weight(1f))
            PadKey("chevron-right", "Right", repeat = true) { move(KeyEvent.KEYCODE_DPAD_RIGHT) }
        }
        PadGroup(Modifier.width(Tokens.rowAndroid)) {
            PadKey("chevron-down", "Down", repeat = true) { move(KeyEvent.KEYCODE_DPAD_DOWN) }
        }
    }
}

@Composable
private fun PadGroup(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    val keyColor = if (colors.dark) colors.text.copy(alpha = .14f) else colors.surfaceBar
    Surface(modifier, color = keyColor, contentColor = colors.text, shape = RoundedCornerShape(groupRadius)) {
        Row(Modifier.heightIn(min = LocalPadHeight.current), horizontalArrangement = Arrangement.spacedBy(Tokens.fib5,
            Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically, content = content)
    }
}

private fun SourceField.sendKey(code: Int, select: Boolean = false) {
    if (select) {
        val lines = layout ?: return
        when (code) {
            KeyEvent.KEYCODE_DPAD_LEFT -> android.text.Selection.extendLeft(text, lines)
            KeyEvent.KEYCODE_DPAD_RIGHT -> android.text.Selection.extendRight(text, lines)
            KeyEvent.KEYCODE_DPAD_UP -> android.text.Selection.extendUp(text, lines)
            KeyEvent.KEYCODE_DPAD_DOWN -> android.text.Selection.extendDown(text, lines)
        }
        bringPointIntoView(selectionEnd)
    } else {
        dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code))
        dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, code))
    }
}

private fun SourceField.deleteLine() {
    val raw = text.toString()
    val left = raw.lastIndexOf('\n', minOf(selectionStart, selectionEnd) - 1) + 1
    val right = raw.indexOf('\n', maxOf(selectionStart, selectionEnd))
    setSelection(left, if (right < 0) raw.length else right + 1)
    insert("")
}

@Composable
private fun RowScope.PadKey(icon: String, label: String, repeat: Boolean = false, action: () -> Unit) {
    val tick = selectionTick()
    val perform by rememberUpdatedState(action)
    var down by remember { mutableStateOf(false) }
    val fill = if (down) colors.selection else androidx.compose.ui.graphics.Color.Transparent
    Box(Modifier.weight(1f).heightIn(min = LocalPadHeight.current).background(fill)
        .semantics { role = Role.Button; onClick { tick(); perform(); true } }
        .pointerInput(icon) {
            detectTapGestures(onPress = {
                down = true
                try {
                    tick()
                    if (repeat) perform()
                    coroutineScope {
                        val held = if (repeat) launch {
                            delay(android.view.ViewConfiguration.getKeyRepeatTimeout().toLong())
                            while (isActive) {
                                perform()
                                delay(android.view.ViewConfiguration.getKeyRepeatDelay().toLong())
                            }
                        } else null
                        val released = tryAwaitRelease()
                        held?.cancel()
                        if (released && !repeat) perform()
                    }
                } finally {
                    down = false
                }
            })
        }, contentAlignment = Alignment.Center) {
        PixelIcon(icon, label, LocalContentColor.current)
    }
}
