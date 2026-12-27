package build.mycelium.datalith

import android.text.Spanned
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
    val matches = remember(source, query) {
        if (query.isEmpty()) emptyList() else Regex(Regex.escape(query), RegexOption.IGNORE_CASE)
            .findAll(source).map { it.range }.toList()
    }
    var index by remember(query) { mutableIntStateOf(0) }
    val current = matches.getOrNull(index.coerceAtMost(matches.lastIndex))
    val palette = colors
    LaunchedEffect(Unit) { focus.requestFocus() }
    DisposableEffect(matches, current) {
        matches.forEach { range ->
            val ink = if (range == current) palette.highlight else palette.textSelection
            field.text.setSpan(Hit(ink.toArgb()), range.first, range.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        current?.let { field.post { field.bringPointIntoView(it.first.coerceAtMost(field.length())) } }
        onDispose {
            field.text.getSpans(0, field.length(), Hit::class.java).forEach(field.text::removeSpan)
        }
    }
    fun step(delta: Int) {
        if (matches.isNotEmpty()) index = (index.coerceAtMost(matches.lastIndex) + delta).mod(matches.size)
    }
    fun replace(all: Boolean) {
        current ?: return
        val updated = if (all) source.replace(query, replacement, ignoreCase = true)
            else source.replaceRange(current, replacement)
        val cursor = if (all) 0u else (current.first + replacement.length).toUInt()
        field.applyChange(EditorChange(updated, cursor, cursor))
    }
    Column(Modifier.padding(Tokens.fib8), verticalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextField(query, { query = it }, Modifier.weight(1f).focusRequester(focus),
                singleLine = true, placeholder = { Text("Find") }, shape = CircleShape)
            Text(if (current == null) "0/0" else "${matches.indexOf(current) + 1}/${matches.size}", style = Styles.caption)
            IconButton({ step(-1) }, enabled = current != null) { PixelIcon("chevron-up", "Previous") }
            IconButton({ step(1) }, enabled = current != null) { PixelIcon("chevron-down", "Next") }
            IconButton(close) { PixelIcon("close", "Close find") }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextField(replacement, { replacement = it }, Modifier.weight(1f), singleLine = true,
                placeholder = { Text("Replace with") }, shape = CircleShape)
            IconButton({ replace(false) }, enabled = current != null) { PixelIcon("replace", "Replace") }
            IconButton({ replace(true) }, enabled = current != null) { PixelIcon("replace-all", "Replace all") }
        }
    }
}
