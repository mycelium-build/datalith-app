package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.ImeAction
import build.mycelium.datalith.core.*
import java.text.Normalizer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

internal data class Occurrence(val row: Int, val part: Int, val start: Int)
internal data class Mark(val words: List<String>, val finding: Boolean, val current: Occurrence?)
internal val LocalMark = compositionLocalOf<Mark?> { null }
internal val LocalPart = compositionLocalOf { 0 }

private fun String.folded() = Normalizer.normalize(this, Normalizer.Form.NFD).filterNot {
    it.category == CharCategory.NON_SPACING_MARK
}

internal fun String.occurrences(term: String): List<TextRange> {
    val word = term.folded()
    if (word.isEmpty()) return emptyList()
    val plain = folded()
    if (!plain.contains(word, true)) return emptyList()
    val offsets = if (plain.length == length && none { it.isHighSurrogate() }) null else buildList<Int> {
        var index = 0
        while (index < this@occurrences.length) {
            val next = index + Character.charCount(this@occurrences.codePointAt(index))
            repeat(this@occurrences.substring(index, next).folded().length) { add(index) }
            index = next
        }
        add(index)
    }
    return buildList {
        var i = plain.indexOf(word, ignoreCase = true)
        while (i >= 0) {
            val end = i + word.length
            add(TextRange(offsets?.get(i) ?: i, offsets?.get(end) ?: end))
            i = plain.indexOf(word, end, true)
        }
    }
}

@Composable
internal fun marked(value: String, part: Int = 0) = marked(AnnotatedString(value), part)

@Composable
internal fun marked(value: AnnotatedString, part: Int = LocalPart.current): AnnotatedString {
    val mark = LocalMark.current ?: return value
    val palette = colors()
    val row = LocalRow.current
    return remember(value, row, part, mark, palette) {
        buildAnnotatedString {
            append(value)
            for (word in mark.words) for (range in value.text.occurrences(word)) {
                val style = when {
                    !mark.finding -> SpanStyle(background = rgba(palette.highlight), color = rgba(palette.text))
                    mark.current == Occurrence(row, part, range.start) ->
                        SpanStyle(background = rgba(palette.accent), color = rgba(palette.textOnAccent))
                    else -> SpanStyle(background = rgba(palette.selection), color = rgba(palette.text))
                }
                addStyle(style, range.start, range.end)
            }
        }
    }
}

internal fun NoteValue.labelText() = when (this) {
    is NoteValue.Text -> value
    is NoteValue.Numeric -> value
    is NoteValue.Flag -> value.toString()
    is NoteValue.Link -> label
}

private fun List<NoteSpan>.parts() = buildList {
    val run = StringBuilder()
    for (span in this@parts) {
        if (span.media == null) run.append(span.value)
        else { add(run.toString()); run.clear() }
    }
    add(run.toString())
}

private fun ReaderModel.matches(query: String): List<Occurrence> = buildList {
    fun scan(row: Int, parts: List<String>) {
        parts.forEachIndexed { part, value ->
            for (range in value.occurrences(query)) add(Occurrence(row, part, range.start))
        }
    }
    if (hasProperties) scan(1, properties.flatMap { p ->
        listOf(p.name) + p.values.map { (if (p.list) "• " else "") + it.labelText() }
    })
    bodyBlocks().forEachIndexed { index, block ->
        val parts = when (val c = block.content) {
            is BlockContent.Paragraph -> c.spans.parts()
            is BlockContent.Heading -> c.spans.parts()
            is BlockContent.Code -> listOf(c.value)
            is BlockContent.Table -> (listOf(c.headers) + c.rows).flatten().flatMap { it.parts() }
            else -> emptyList()
        }
        scan(index + if (hasProperties) 2 else 1, parts)
    }
}

internal class ReadingFind {
    var open by mutableStateOf(false)
    var query by mutableStateOf("")
    var index by mutableIntStateOf(0)
    var matches by mutableStateOf(emptyList<Occurrence>())
    fun close() { open = false; query = ""; matches = emptyList(); index = 0 }

    @Composable
    fun mark(model: ReaderModel?, hit: RankedHit?, page: Page, padding: Int): Mark? {
        if (!open) return remember(hit) { hit?.let {
            Mark(it.highlights.map { span -> it.snippet.substring(span.start.toInt(), span.end.toInt()) }.distinct(), false, null)
        } }
        val term = query
        LaunchedEffect(model, term) {
            matches = if (term.isEmpty()) emptyList() else withContext(Dispatchers.Default) { model?.matches(term).orEmpty() }
        }
        val selected = matches.getOrNull(index)
        LaunchedEffect(selected, term) {
            if (selected == null) return@LaunchedEffect
            page.list.scrollToItem(selected.row)
            withFrameNanos {}
            val layout = page.lines[selected.row] ?: return@LaunchedEffect
            val line = layout.getLineForOffset(selected.start.coerceAtMost(layout.layoutInput.text.length))
            page.list.scrollToItem(selected.row, layout.getLineTop(line).roundToInt() - padding)
        }
        return Mark(listOf(term), true, selected)
    }

    @Composable
    fun Bar(modifier: Modifier) {
        val focus = remember { FocusRequester() }
        LaunchedEffect(Unit) { focus.requestFocus() }
        BackHandler(onBack = ::close)
        fun move(step: Int) { if (matches.isNotEmpty()) index = (index + step).mod(matches.size) }
        Surface(modifier.fillMaxWidth(), color = rgba(colors().surfaceBar)) {
            Row(Modifier.padding(Tokens.space2), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(query, { query = it; index = 0; matches = emptyList() },
                    Modifier.weight(1f).named(TextKey.FIND_IN_NOTE).focusRequester(focus),
                    singleLine = true, shape = RectangleShape, keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { move(1) }))
                val count = if (matches.isEmpty()) "0" else "${index + 1}/${matches.size}"
                if (query.isNotEmpty()) Text(count, Modifier.padding(horizontal = Tokens.space1))
                Tool(TextKey.BACK, "chevron-up", matches.isNotEmpty()) { move(-1) }
                Tool(TextKey.FORWARD, "chevron-down", matches.isNotEmpty()) { move(1) }
                Tool(TextKey.CLOSE, "close", action = ::close)
            }
        }
    }
}
