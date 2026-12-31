package build.mycelium.datalith

import android.text.Spanned
import androidx.core.view.doOnPreDraw
import androidx.compose.ui.layout.onSizeChanged
import android.text.style.BackgroundColorSpan
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.EditorChange
import build.mycelium.datalith.core.replaceAllLiterals

private class Hit(color: Int) : BackgroundColorSpan(color)

@Composable
fun FindReplace(field: SourceField, source: String, close: () -> Unit) {
    var query by remember { mutableStateOf("") }
    var replacement by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val results = remember(query) { TextMatches(query) }
    val matches = remember(source, results) { results.find(source) }
    val current = results.current(matches)
    var keepPlace by remember(results) { mutableStateOf(false) }
    val palette = colors
    val files = LocalFiles.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    DisposableEffect(files) { onDispose { files.findHeight = androidx.compose.ui.unit.Dp(0f) } }
    LaunchedEffect(Unit) { focus.requestFocus() }
    DisposableEffect(matches, current, keepPlace) {
        matches.forEach { range ->
            val ink = if (range == current) palette.highlight else palette.textSelection
            field.text.setSpan(Hit(ink.toArgb()), range.first, range.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        if (!keepPlace) current?.let { field.reveal(it) }
        onDispose {
            field.text.getSpans(0, field.length(), Hit::class.java).forEach(field.text::removeSpan)
        }
    }
    fun step(delta: Int) {
        keepPlace = false
        results.step(matches, delta)
    }
    fun replace(all: Boolean) {
        current ?: return
        keepPlace = all
        val updated = if (all) replaceAllLiterals(source, query, replacement)
            else source.replaceRange(current, replacement)
        val cursor = if (all) field.replaceKeepingPlace(updated, matches, replacement.length)
        else (current.first + replacement.length).also {
            field.applyChange(EditorChange(updated, it.toUInt(), it.toUInt()))
        }
        results.selectAfter(updated, cursor)
        if (all) {
            val label = if (matches.size == 1) "replacement" else "replacements"
            files.notifyUser("${matches.size} $label", false)
        }
    }
    Column(Modifier.onSizeChanged { files.findHeight = with(density) { it.height.toDp() } }.padding(horizontal = 16.dp, vertical = Tokens.fib8).centeredWidth(),
        verticalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextField(query, { query = it }, Modifier.weight(1f).focusRequester(focus),
                keyboardOptions = searchKeyboard,
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { step(1) }),
                singleLine = true, placeholder = { Text("Find") }, shape = CircleShape, colors = findColors())
            Spacer(Modifier.width(Tokens.fib8))
            Text(if (current == null) "0/0" else "${results.position(matches) + 1}/${matches.size}", style = styles.caption)
            IconButton({ step(-1) }, enabled = current != null) { PixelIcon("chevron-up", "Previous") }
            IconButton({ step(1) }, enabled = current != null) { PixelIcon("chevron-down", "Next") }
            IconButton(close) { PixelIcon("close", "Close find") }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextField(replacement, { replacement = it }, Modifier.weight(1f), singleLine = true,
                placeholder = { Text("Replace with") }, shape = CircleShape, colors = findColors())
            IconButton({ replace(false) }, enabled = current != null) { PixelIcon("replace", "Replace") }
            IconButton({ replace(true) }, enabled = current != null) { PixelIcon("replace-all", "Replace all") }
        }
    }
}

private fun SourceField.replaceKeepingPlace(updated: String, matches: List<IntRange>, size: Int): Int {
    val lines = layout
    val first = lines.getLineForVertical(scrollY)
    val offset = scrollY - lines.getLineTop(first)
    fun mapped(position: Int): Int {
        var result = position
        for (match in matches) {
            if (match.first >= position) break
            result += size - (minOf(position, match.last + 1) - match.first)
        }
        return result
    }
    val start = mapped(lines.getLineStart(first))
    val cursor = mapped(lines.getLineStart(lines.getLineForVertical(scrollY + height / 2)))
    applyChange(EditorChange(updated, cursor.toUInt(), cursor.toUInt()))
    doOnPreDraw {
        val top = layout.getLineTop(layout.getLineForOffset(start)) + offset
        scrollTo(0, top.coerceAtMost((layout.height - height).coerceAtLeast(0)))
    }
    return cursor
}

private fun SourceField.reveal(range: IntRange) {
    post {
        val lines = layout ?: return@post
        if (range.last >= length()) return@post
        setSelection(range.first, range.last + 1)
        val line = lines.getLineForOffset(range.first)
        val available = height - totalPaddingTop - totalPaddingBottom
        val top = lines.getLineTop(line) - available / 3
        scrollTo(0, top.coerceIn(0, (lines.height - available).coerceAtLeast(0)))
    }
}

@Composable
fun findColors(surface: Color = colors.surfaceControl) = TextFieldDefaults.colors(
    focusedContainerColor = surface, unfocusedContainerColor = surface,
    focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
    unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
)
