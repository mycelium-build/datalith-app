package build.mycelium.datalith

import android.view.KeyEvent
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import build.mycelium.datalith.core.NoteAction.*

@Composable
fun Gamepad(field: SourceField, draft: Draft, height: androidx.compose.ui.unit.Dp) {
    var selecting by remember { mutableStateOf(false) }
    val start = minOf(draft.start, draft.end).toUInt()
    val end = maxOf(draft.start, draft.end).toUInt()
    val heading = activeNoteActions(draft.source, start, end).firstOrNull { it in H1..H5 }
    fun shift(out: Boolean) = field.applyChange(indentList(draft.source, start, end, out))
    Column(
        Modifier.fillMaxWidth().background(colors.surfaceSidebar, RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp))
            .then(if (height > 0.dp) Modifier.height(height) else Modifier.heightIn(max = 350.dp)).verticalScroll(rememberScrollState()).padding(Tokens.fib13),
        verticalArrangement = Arrangement.spacedBy(Tokens.fib8),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            Box(Modifier.weight(3f)) { HeadingMenu(field, heading) }
            PadGroup(Modifier.weight(2f)) {
                Key("outdent", "Outdent") { shift(true) }
                Key("indent", "Indent") { shift(false) }
            }
            PadGroup(Modifier.weight(2f)) {
                Key("arrow-up-from-line", "Move line up") { field.action(MOVE_UP) }
                Key("arrow-down-from-line", "Move line down") { field.action(MOVE_DOWN) }
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Formatting(field, Modifier.weight(3f))
            Spacer(Modifier.weight(.8f))
            CursorPad(field, selecting, Modifier.weight(3f))
        }
        Row(horizontalArrangement = Arrangement.SpaceBetween) {
            PadGroup(Modifier.weight(3f)) {
                Key("trash", "Delete line") { field.deleteLine() }
                CompositionLocalProvider(LocalContentColor provides if (selecting) colors.textSelected else colors.text) {
                    Key("select", "Select while moving") { selecting = !selecting }
                }
            }
            Spacer(Modifier.weight(.8f))
            PadGroup(Modifier.weight(3f)) {
                Key("backspace", "Backspace") { field.sendKey(KeyEvent.KEYCODE_DEL) }
                Key("enter", "New line") { field.sendKey(KeyEvent.KEYCODE_ENTER) }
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
    DropdownMenu(open, { open = false }) {
        listOf(PLAIN, H1, H2, H3, H4, H5).forEach { level ->
            DropdownMenuItem(text = { Text(if (level == PLAIN) "Body" else level.name) },
                trailingIcon = { if (level == (current ?: PLAIN)) PixelIcon("check", "Selected", colors.textLink) },
                onClick = { field.action(level); open = false })
        }
    }
}

@Composable
private fun Formatting(field: SourceField, modifier: Modifier) {
    var more by remember { mutableStateOf(false) }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        PadGroup {
            Key("list", "Bullet list") { field.action(BULLET) }
            Key("list-ordered", "Numbered list") { field.action(NUMBER) }
            Key("todo", "Checklist") { field.action(TASK) }
        }
        PadGroup {
            Key("strikethrough", "Strikethrough") { field.action(STRIKE) }
            Key("code", "Inline code") { field.action(INLINE_CODE) }
            Key("quote", "Quote") { field.action(QUOTE) }
        }
        PadGroup {
            Key("braces", "Code block") { field.action(CODE_BLOCK) }
            Key("table", "Table") { field.insert("\n|   |   |\n|---|---|\n|   |   |\n") }
            Key("plus", "Insert") { more = true }
            DropdownMenu(more, { more = false }) {
                DropdownMenuItem(text = { Text("Horizontal rule") }, onClick = { field.insert("\n---\n"); more = false })
                DropdownMenuItem(text = { Text("Web link") }, onClick = {
                    field.insert("[]()")
                    field.setSelection(field.selectionStart - 3)
                    more = false
                })
            }
        }
    }
}

@Composable
private fun CursorPad(field: SourceField, selecting: Boolean, modifier: Modifier) {
    fun move(key: Int) = field.sendKey(key, selecting)
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        PadGroup(Modifier.width(Tokens.rowAndroid)) {
            Key("chevron-up", "Up") { move(KeyEvent.KEYCODE_DPAD_UP) }
        }
        PadGroup {
            Key("chevron-left", "Left") { move(KeyEvent.KEYCODE_DPAD_LEFT) }
            Spacer(Modifier.weight(1f))
            Key("chevron-right", "Right") { move(KeyEvent.KEYCODE_DPAD_RIGHT) }
        }
        PadGroup(Modifier.width(Tokens.rowAndroid)) {
            Key("chevron-down", "Down") { move(KeyEvent.KEYCODE_DPAD_DOWN) }
        }
    }
}

@Composable
private fun PadGroup(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    val keyColor = if (colors.dark) colors.text.copy(alpha = .14f) else colors.surfaceBar
    Surface(modifier, color = keyColor, contentColor = colors.text, shape = RoundedCornerShape(12.dp)) {
        Row(Modifier.heightIn(min = Tokens.barAndroid), horizontalArrangement = Arrangement.spacedBy(Tokens.fib5,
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
