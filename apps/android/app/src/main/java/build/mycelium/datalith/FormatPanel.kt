package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextDecoration
import build.mycelium.datalith.core.*
import java.text.BreakIterator

internal fun TextFieldState.moveCaret(key: TextKey) {
    val source = text.toString()
    val forward = key == TextKey.NEXT_WORD || key == TextKey.LINE_END
    val at = if (forward) selection.max else selection.min
    val target = when (key) {
        TextKey.LINE_START -> source.lastIndexOf('\n', at - 1) + 1
        TextKey.LINE_END -> source.indexOf('\n', at).let { if (it < 0) source.length else it }
            .let { if (source.getOrNull(it - 1) == '\r') it - 1 else it }
        else -> {
            val words = BreakIterator.getWordInstance().apply { setText(source) }
            var i = at
            while (true) {
                val next = if (forward) words.following(i) else words.preceding(i)
                if (next == BreakIterator.DONE) break
                val part = source.substring(minOf(i, next), maxOf(i, next))
                i = next
                if (part.any(Char::isLetterOrDigit)) break
            }
            i
        }
    }
    edit { selection = TextRange(target) }
}

private data class Key(val label: TextKey, val glyph: String, val action: NoteAction? = null)
private val groups = listOf(
    listOf(Key(TextKey.PLAIN_TEXT, "T", NoteAction.PLAIN)) +
        listOf(NoteAction.H1, NoteAction.H2, NoteAction.H3, NoteAction.H4, NoteAction.H5).map { Key(TextKey.HEADING, it.name, it) },
    listOf(Key(TextKey.BOLD, "B", NoteAction.BOLD), Key(TextKey.ITALIC, "I", NoteAction.ITALIC),
        Key(TextKey.STRIKETHROUGH, "S", NoteAction.STRIKE), Key(TextKey.INLINE_CODE, "", NoteAction.INLINE_CODE),
        Key(TextKey.QUOTE, "", NoteAction.QUOTE), Key(TextKey.CODE_BLOCK, "", NoteAction.CODE_BLOCK)),
    listOf(Key(TextKey.BULLET_LIST, "", NoteAction.BULLET), Key(TextKey.NUMBER_LIST, "1.", NoteAction.NUMBER),
        Key(TextKey.TASK_LIST, "todo", NoteAction.TASK), Key(TextKey.INDENT, ""), Key(TextKey.OUTDENT, "")),
    listOf(Key(TextKey.MOVE_LINE_UP, "arrow-up", NoteAction.MOVE_UP), Key(TextKey.MOVE_LINE_DOWN, "arrow-down", NoteAction.MOVE_DOWN),
        Key(TextKey.LINE_START, ""), Key(TextKey.PREVIOUS_WORD, "arrow-left"), Key(TextKey.NEXT_WORD, "arrow-right"), Key(TextKey.LINE_END, "")),
)

@Composable
internal fun FormatIcon(key: TextKey, tint: Color) {
    val rows = when (key) {
        TextKey.INDENT -> listOf(127, 71, 96, 119, 96, 71, 127)
        TextKey.OUTDENT -> listOf(127, 23, 48, 119, 48, 23, 127)
        TextKey.LINE_START -> listOf(64, 72, 80, 127, 80, 72, 64)
        TextKey.LINE_END -> listOf(1, 9, 5, 127, 5, 9, 1)
        TextKey.BULLET_LIST -> listOf(0, 95, 0, 95, 0, 95, 0)
        TextKey.QUOTE -> listOf(0, 119, 119, 17, 34, 68, 0)
        TextKey.INLINE_CODE -> listOf(0, 20, 34, 65, 34, 20, 0)
        TextKey.CODE_BLOCK -> listOf(127, 0, 34, 65, 34, 0, 127)
        else -> error("Unknown format icon $key")
    }
    Canvas(Modifier.size(Tokens.iconMd)) {
        val unit = size.width / 7
        rows.forEachIndexed { y, bits ->
            for (x in 0..6) if (bits and (64 shr x) != 0) drawRect(tint, Offset(x * unit, y * unit), Size(unit, unit))
        }
    }
}

@Composable
internal fun FormatPanel(
    active: List<NoteAction>, indentation: ListIndentation?, enabled: Boolean, perform: (TextKey, NoteAction?) -> Unit,
) {
    val fonts = LocalFonts.current
    val style = fonts.body(bold = true)
    val unit = with(LocalDensity.current) { style.fontSize.toDp() }
    BoxWithConstraints(Modifier.fillMaxSize().background(rgba(colors().surfaceBar))) {
        val height = maxOf(Tokens.rowAndroid, unit * 1.6f + Tokens.space2, maxHeight / groups.size)
        val count = (maxWidth / maxOf(Tokens.rowAndroid, unit * 1.8f)).toInt().coerceAtLeast(1)
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            groups.forEachIndexed { index, group ->
                if (index > 0) HorizontalDivider(color = rgba(colors().hairline))
                group.chunked(count).forEach { row ->
                    Row(Modifier.fillMaxWidth().height(height)) {
                        for (key in row) {
                            val label = key.label
                            val possible = enabled && when (label) {
                                TextKey.INDENT -> indentation?.canIndent == true
                                TextKey.OUTDENT -> indentation?.canOutdent == true
                                else -> true
                            }
                            val on = key.action in active
                            val name = text(label) + if (label == TextKey.HEADING) " " + key.glyph.drop(1) else ""
                            val tint = rgba(if (on) colors().accent else colors().text).copy(alpha = if (possible) 1f else Tokens.opacityDisabled)
                            Box(Modifier.weight(1f).fillMaxHeight().focusProperties { canFocus = false }
                                .semantics { contentDescription = name; selected = on }
                                .clickable(enabled = possible, role = Role.Button) { perform(label, key.action) },
                                contentAlignment = Alignment.Center) {
                                when (label) {
                                    TextKey.INDENT, TextKey.OUTDENT, TextKey.LINE_START, TextKey.LINE_END,
                                    TextKey.BULLET_LIST, TextKey.QUOTE, TextKey.INLINE_CODE, TextKey.CODE_BLOCK -> FormatIcon(label, tint)
                                    TextKey.TASK_LIST, TextKey.MOVE_LINE_UP, TextKey.MOVE_LINE_DOWN,
                                    TextKey.PREVIOUS_WORD, TextKey.NEXT_WORD -> Pixel(key.glyph, tint = tint)
                                    else -> Text(key.glyph, color = tint, style = style,
                                        fontStyle = if (label == TextKey.ITALIC) FontStyle.Italic else FontStyle.Normal,
                                        textDecoration = if (label == TextKey.STRIKETHROUGH) TextDecoration.LineThrough else null)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// The document already consumes the IME. Reserve just the part it has vacated
// during the animation in either direction, without detaching the editor.
@Composable
internal fun KeyboardReplacement(open: Boolean, close: () -> Unit, content: @Composable () -> Unit) {
    val density = LocalDensity.current
    val keyboard = LocalSoftwareKeyboardController.current
    val ime = WindowInsets.ime
    val navigation = WindowInsets.navigationBars
    val bottom = ime.getBottom(density)
    val bar = navigation.getBottom(density)
    var height by remember { mutableIntStateOf(0) }
    var returning by remember { mutableStateOf(false) }
    var hidden by remember { mutableStateOf(false) }
    val fallback = with(density) { (Tokens.rowAndroid * 4).roundToPx() }
    LaunchedEffect(open, bottom, bar) {
        if (open) {
            if (bottom <= bar) hidden = true
            else if (hidden) close()
        } else if (returning) {
            if (bottom >= height) returning = false
            else { kotlinx.coroutines.delay(350); returning = false }
        } else if (bottom > bar) height = bottom
    }
    LaunchedEffect(open) {
        if (open) {
            height = if (bottom > bar) bottom else maxOf(height, bar + fallback)
            hidden = bottom <= bar
            returning = true
            keyboard?.hide()
        } else if (returning) keyboard?.show()
    }
    BackHandler(open, onBack = close)
    if (open || returning) {
        Box(Modifier.fillMaxWidth().height(with(density) { (height - maxOf(bottom, bar)).coerceAtLeast(0).toDp() })) {
            if (open) content()
        }
    }
}
