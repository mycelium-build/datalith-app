package build.mycelium.datalith

import android.text.Spanned
import androidx.compose.ui.layout.onSizeChanged
import android.text.style.BackgroundColorSpan
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.toArgb
import build.mycelium.datalith.core.EditorChange

private class Hit(color: Int) : BackgroundColorSpan(color)

@Composable
fun FindReplace(field: SourceField, source: String, close: () -> Unit) {
    var query by remember { mutableStateOf("") }
    var replacement by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val results = remember(query) { TextMatches(query) }
    val matches = remember(source, results) { results.find(source) }
    val current = results.current(matches)
    val palette = colors
    val files = LocalFiles.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    DisposableEffect(files) { onDispose { files.findHeight = androidx.compose.ui.unit.Dp(0f) } }
    LaunchedEffect(Unit) { focus.requestFocus() }
    DisposableEffect(matches, current) {
        matches.forEach { range ->
            val ink = if (range == current) palette.highlight else palette.textSelection
            field.text.setSpan(Hit(ink.toArgb()), range.first, range.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        current?.let { field.reveal(it) }
        onDispose {
            field.text.getSpans(0, field.length(), Hit::class.java).forEach(field.text::removeSpan)
        }
    }
    fun replace(all: Boolean) {
        current ?: return
        val updated = if (all) source.replace(query, replacement, ignoreCase = true)
            else source.replaceRange(current, replacement)
        val cursor = if (all) 0u else (current.first + replacement.length).toUInt()
        field.applyChange(EditorChange(updated, cursor, cursor))
        results.selectAfter(updated, cursor.toInt())
        if (all) {
            val label = if (matches.size == 1) "match" else "matches"
            files.notifyUser("Replaced " + matches.size + " " + label, false)
        }
    }
    Column(Modifier.onSizeChanged { files.findHeight = with(density) { it.height.toDp() } }.padding(Tokens.fib8), verticalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextField(query, { query = it }, Modifier.weight(1f).focusRequester(focus),
                keyboardOptions = searchKeyboard,
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { results.step(matches, 1) }),
                singleLine = true, placeholder = { Text("Find") }, shape = CircleShape, colors = findColors())
            Text(if (current == null) "0/0" else "${results.position(matches) + 1}/${matches.size}", style = styles.caption)
            IconButton({ results.step(matches, -1) }, enabled = current != null) { PixelIcon("chevron-up", "Previous") }
            IconButton({ results.step(matches, 1) }, enabled = current != null) { PixelIcon("chevron-down", "Next") }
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
fun findColors() = TextFieldDefaults.colors(
    focusedContainerColor = colors.surfaceControl, unfocusedContainerColor = colors.surfaceControl,
    focusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
    unfocusedIndicatorColor = androidx.compose.ui.graphics.Color.Transparent,
)
