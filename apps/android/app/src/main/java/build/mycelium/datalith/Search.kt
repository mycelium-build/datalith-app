@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.animation.core.*
import java.text.Normalizer
import kotlinx.coroutines.*

data class Passage(val path: String, val query: String, val snippet: String, val excerpt: String)

private class SearchRow(val entry: Entry, val hit: RankedHit? = null) {
    fun passage(query: String): Passage {
        val snippet = hit?.snippet.orEmpty()
        val match = hit?.highlights?.firstOrNull()
        val excerpt = match?.let { snippet.substring(it.start.toInt(), it.end.toInt()) } ?: query
        return Passage(entry.path, query, snippet.trim('…', ' ', '\n'), excerpt)
    }
}

private suspend fun Folder.searchRows(term: String, publish: (List<SearchRow>) -> Unit) {
    val index = files
    val names = withContext(Dispatchers.Default) { searchNames(index.values.toList(), term) }
    var seen: ULong? = null
    while (true) {
        val scanning = catalog.state() == IndexState.LOADING
        val revision = catalog.searchRevision()
        if (!scanning || revision != seen) {
            val rows = withContext(Dispatchers.IO) {
                val ranked = catalog.searchAvailable(term).associateBy { it.item.path }.toMutableMap()
                names.map { SearchRow(it, ranked.remove(it.path)) } +
                    ranked.values.mapNotNull { hit -> index[hit.item.path]?.let { SearchRow(it, hit) } }
            }
            if (!scanning || rows.isNotEmpty() || revision > 0uL) publish(rows)
            if (!scanning) return
            seen = revision
        }
        delay(120)
    }
}

@Composable
fun Search(folder: Folder, close: () -> Unit, show: (Entry, Passage?) -> Unit) {
    var query by remember {
        val previous = folder.ui.lastSearch
        mutableStateOf(TextFieldValue(previous, TextRange(0, previous.length)))
    }
    var raised by remember { mutableStateOf(query.text.isNotEmpty()) }
    val shortWindow = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() < 480.dp }
    val height by animateFloatAsState(if (raised || shortWindow) 1f else .5f, tween(300))
    val focus = remember { FocusRequester() }
    val term = query.text.trim()
    var results by remember(folder) { mutableStateOf("" to emptyList<SearchRow>()) }
    val (displayed, rows) = results
    var error by remember(term) { mutableStateOf<String?>(null) }
    var loading by remember(term) { mutableStateOf(term.isNotEmpty()) }
    fun open(row: SearchRow) = show(row.entry, row.passage(displayed))
    LaunchedEffect(term, folder.entries, folder.catalogRevision) {
        if (term.isEmpty()) {
            results = "" to emptyList()
            return@LaunchedEffect
        }
        try {
            error = null
            loading = true
            folder.searchRows(term) { results = term to it }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            results = term to emptyList()
            error = e.vaultMessage()
        }
        loading = false
    }
    ModalBottomSheet(close, sheetState = expandedSheet(), containerColor = colors.surfaceBar,
        dragHandle = { if (!shortWindow || !WindowInsets.isImeVisible) BottomSheetDefaults.DragHandle() }) {
        Column(Modifier.fillMaxWidth().imePadding().fillMaxHeight(height)) {
            val state = remember(displayed) { LazyListState() }
            ListWithControls(Modifier.weight(1f).fillMaxWidth(), controls = {
                TextField(query, {
                    query = it
                    folder.ui.lastSearch = it.text
                    if (it.text.isNotEmpty()) raised = true
                }, Modifier.background(colors.surfaceBar).padding(horizontal = Tokens.fib13, vertical = Tokens.fib8)
                    .centeredWidth().focusRequester(focus),
                    keyboardOptions = searchKeyboard,
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { if (term == displayed) rows.firstOrNull()?.let(::open) }),
                    singleLine = true, placeholder = { Text("Search the Vault") }, colors = findColors(),
                    shape = androidx.compose.foundation.shape.CircleShape, leadingIcon = { PixelIcon("search") },
                    trailingIcon = {
                        IconButton({
                            if (query.text.isEmpty()) close()
                            else {
                                query = TextFieldValue()
                                folder.ui.lastSearch = ""
                                focus.requestFocus()
                            }
                        }) { PixelIcon("close", if (query.text.isEmpty()) "Close search" else "Clear search") }
                    })
            }) { bottom ->
                LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = Tokens.fib13, bottom = bottom), state = state) {
                    if (term.isEmpty()) {
                        item { Text("Recents", Modifier.padding(horizontal = Tokens.marginAndroid).padding(bottom = Tokens.fib13), style = styles.uiSection) }
                        items(folder.ui.recent.mapNotNull(folder.files::get)) { entry ->
                            NameResult(entry, term) { show(entry, null) }
                        }
                    } else {
                        items(rows, key = { it.entry.path }) { row ->
                            if (row.hit != null) SearchResult(row.hit, displayed) { open(row) }
                            else NameResult(row.entry, displayed) { open(row) }
                        }
                        if (rows.isEmpty()) item {
                            Box(Modifier.padding(horizontal = Tokens.marginAndroid)) {
                                when {
                                    loading -> LinearProgressIndicator()
                                    error != null -> Text(error.orEmpty(), color = colors.danger.readableOn(colors.surfaceBar))
                                    else -> Text("No Results")
                                }
                            }
                        }
                    }
                }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        }
    }
}

@Composable
private fun NameResult(entry: Entry, term: String, open: () -> Unit) {
    ListItem(onClick = open, leadingContent = { PixelIcon(entry.icon) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        contentPadding = PaddingValues(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8),
        supportingContent = if (entry.parent.isEmpty()) null else ({ Text(entry.parent) })
    ) { Text(matchedName(entry.displayTitle, term)) }
    HorizontalDivider(color = colors.hairline)
}

@Composable
private fun SearchResult(hit: RankedHit, term: String, open: () -> Unit) {
    val tint = colors.highlight
    val ink = colors.text.readableOn(tint.compositeOver(colors.surfaceBar))
    val snippet = remember(hit, tint, ink) {
        val raw = buildAnnotatedString {
            append(hit.snippet)
            hit.highlights.forEach { addStyle(SpanStyle(background = tint, color = ink), it.start.toInt(), it.end.toInt()) }
        }
        readableExcerpt(raw, hit.item.icon)
    }
    ListItem(onClick = open, leadingContent = { PixelIcon(hit.item.icon) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        contentPadding = PaddingValues(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8),
        trailingContent = {
        val tint = when {
            hit.displayScore >= 66u -> colors.prioCInk
            hit.displayScore >= 33u -> colors.prioBInk
            else -> colors.prioDInk
        }
        Text(String.format(java.util.Locale.ROOT, "%.2f", hit.score),
            Modifier.background(tint.copy(alpha = .15f)).padding(horizontal = Tokens.fib8, vertical = Tokens.fib2),
            style = styles.caption, color = tint)
    }, supportingContent = {
        Column {
            if (hit.item.parent.isNotEmpty()) Text(hit.item.parent, color = colors.textMuted)
            if (snippet.isNotBlank()) Text(snippet)
        }
    }) { Text(matchedName(hit.item.displayTitle, term), style = styles.uiStrong) }
    HorizontalDivider(color = colors.hairline)
}

@Composable
private fun matchedName(name: String, term: String): AnnotatedString {
    val tint = colors.highlight
    val ink = colors.text.readableOn(tint.compositeOver(colors.surfaceBar))
    return remember(name, term, tint, ink) {
        fun fold(text: String) = Normalizer.normalize(text, Normalizer.Form.NFD)
            .filter { it.category != CharCategory.NON_SPACING_MARK }
        val offsets = mutableListOf<Int>()
        val plain = buildString {
            name.forEachIndexed { index, c ->
                fold(c.toString()).forEach { append(it); offsets.add(index) }
            }
        }
        buildAnnotatedString {
            append(name)
            fold(term).split(" ").filter { it.isNotBlank() }.forEach { word ->
                TextMatches(word).find(plain).forEach {
                    addStyle(SpanStyle(background = tint, color = ink), offsets[it.first], offsets[it.last] + 1)
                }
            }
        }
    }
}

private val viewName = Regex("""\bname:\s*["']?(.+?)["']?(?=\s+(?:- |[\w.]+:)|…?$)""")
private val metadata = Regex("""^\s*---\s+[\w.-]+:\s+.*?\s+---(?:\s+|$)""", RegexOption.DOT_MATCHES_ALL)
private val markup = Regex(
    """!\[\[[^\[\]|]+\|\d+(?:x\d+)?]]|(?:!?\[\[|^(?=…))([^\[\]|]+)(?:\|([^\[\]]+))?]]|(?:!?\[|^(?=…))([^\[\]]+)]\(([^)]*?)(?:\)|(?=…$))""" +
        """|(?<!\w)(\*\*|__|~~|\x60+)(\S(?:[^\n]*?\S)?)\5(?!\w)""" +
        """|(?:!?\[\[|!\[)(?=[^]]*…$)|(?<!\S)#{1,6}(?=\s)""" +
        """|(?i:(?<=\.(?:png|jpe?g|gif|webp|heic|avif)\))\s+>(?=\s))|(?m:^[ \t]*(?:>|[-*]\s+\[[ xX]]|[-*])(?=\s))|\s+"""
)

private val tableBreak = Regex("""\s*\|(?:\s*(?::?-{2,}:?)?\s*\|)*\s*""")
private val taskPrefix = Regex("""(?:^|\s+(?=x\s|\([A-Z]\)\s))(?:x\s+)?(?:\([A-Z]\)\s+)?\d{4}-\d\d-\d\d(?:\s+\d{4}-\d\d-\d\d)?\s+""")

private fun AnnotatedString.separateBy(pattern: Regex) = buildAnnotatedString {
    var start = 0
    fun copy(end: Int) {
        if (start >= end) return
        if (length > 0) append(" · ")
        append(this@separateBy.subSequence(start, end))
    }
    pattern.findAll(this@separateBy).forEach {
        copy(it.range.first)
        start = it.range.last + 1
    }
    copy(this@separateBy.length)
}

internal fun readableExcerpt(raw: AnnotatedString, icon: String): AnnotatedString {
    val labels = if (icon == "base") viewName.findAll(raw).map { it.groups[1]!!.range }.toList() else emptyList()
    val text = if (labels.isEmpty()) cleanMarkdown(raw) else buildAnnotatedString {
        for (name in labels) {
            if (length > 0) append(" · ")
            append(raw.subSequence(name.first, name.last + 1))
        }
    }
    val body = when {
        icon == "todo" -> text.separateBy(taskPrefix)
        text.count { it == '|' } >= 2 -> text.separateBy(tableBreak)
        else -> text
    }
    val missing = raw.spanStyles.map { raw.subSequence(it.start, it.end) }
        .distinctBy { it.text }.filterNot { term ->
            body.spanStyles.any { body.text.substring(it.start, it.end) == term.text }
        }
    if (missing.isEmpty()) return body
    return buildAnnotatedString {
        append(body)
        for (term in missing) {
            if (length > 0) append(" · ")
            append(term)
        }
    }
}

private fun cleanMarkdown(raw: AnnotatedString): AnnotatedString = buildAnnotatedString {
    var start = metadata.find(raw)?.value?.length ?: 0
    var space = false
    fun copy(from: Int, end: Int) {
        if (from >= end) return
        if (space && length > 0) append(" ")
        append(raw.subSequence(from, end))
        space = false
    }
    markup.findAll(raw, start).forEach { match ->
        copy(start, match.range.first)
        val label = match.groups[2] ?: match.groups[1] ?: match.groups[3] ?: match.groups[6]
        if (label != null) copy(label.range.first, label.range.last + 1)
        else if (match.value.first().isWhitespace()) space = true
        val target = match.groups[4] ?: match.groups[1]?.takeIf { match.groups[2] != null }
        if (target != null && raw.spanStyles.any { it.start <= target.range.last && it.end > target.range.first }) {
            space = true
            copy(target.range.first, target.range.last + 1)
        }
        start = match.range.last + 1
    }
    copy(start, raw.length)
}
