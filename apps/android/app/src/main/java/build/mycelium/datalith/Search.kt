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
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.animation.core.*
import java.text.Normalizer
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first

data class Passage(val path: String, val query: String, val snippet: String, val excerpt: String)

internal class SearchRow(val entry: Entry, val hit: RankedHit? = null) {
    fun passage(query: String): Passage? {
        if (entry.icon == "image") return null
        val snippet = hit?.snippet.orEmpty()
        val match = hit?.highlights?.firstOrNull()
        val excerpt = match?.let { snippet.substring(it.start.toInt(), it.end.toInt()) } ?: query
        return Passage(entry.path, query, snippet.trim('…', ' ', '\n'), excerpt)
    }
}

internal fun searchResults(
    files: Map<String, Entry>,
    hits: List<RankedHit>,
    partial: List<SearchRow>? = null,
): List<SearchRow> {
    val ranked = hits.mapNotNull { hit -> files[hit.item.path]?.let { SearchRow(it, hit) } }
    return mergeRows(files, partial.orEmpty(), ranked, ranked = true)
}

private fun mergeRows(
    files: Map<String, Entry>,
    previous: List<SearchRow>,
    incoming: List<SearchRow>,
    ranked: Boolean,
): List<SearchRow> {
    val old = previous.filter { it.entry.path in files }
    val keys = old.map { SearchCandidate(it.entry.path, it.hit != null) }
    return mergeSearchResults(keys, incoming.map { it.entry.path }, ranked).mapNotNull { position ->
        position.incoming?.let { incoming[it.toInt()] } ?: position.previous?.let { old[it.toInt()] }
    }
}

private suspend fun Folder.searchRows(term: String, limit: Int, previous: List<SearchRow>, publish: suspend (List<SearchRow>) -> Unit) {
    val index = files
    var rows = previous
    if (catalog.state() == IndexState.LOADING) {
        rows = withContext(Dispatchers.Default) {
            val names = searchNames(index.values.toList(), term).map { SearchRow(it) }
            mergeRows(index, previous, names, ranked = false)
        }
        if (catalog.state() == IndexState.LOADING && rows.isNotEmpty()) publish(rows)
    }
    var seen = 0uL
    while (catalog.state() == IndexState.LOADING) {
        val revision = catalog.searchRevision()
        if (revision != seen) {
            rows = withContext(Dispatchers.IO) { searchResults(index, catalog.searchAvailable(term, limit), rows) }
            if (catalog.state() == IndexState.LOADING) publish(rows)
            seen = revision
        }
        delay(120)
    }
    publish(withContext(Dispatchers.IO) { searchResults(index, catalog.search(term, limit)) })
}

internal fun compactSearch(available: Dp, keyboardVisible: Boolean) =
    keyboardVisible && available < TextFieldDefaults.MinHeight + Tokens.fib8 * 2 + Tokens.rowAndroid * 2

@Composable
fun Search(folder: Folder, close: () -> Unit, show: (Entry, Passage?) -> Unit) {
    val shortWindow = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() < 480.dp }
    val sheet = expandedSheet()
    ModalBottomSheet(close, sheetState = sheet, containerColor = colors.surfaceBar,
        dragHandle = { if (!shortWindow || !WindowInsets.isImeVisible) BottomSheetDefaults.DragHandle() }) {
        SearchContent(folder, sheet, shortWindow, close, show)
    }
}

@Composable
private fun SearchContent(
    folder: Folder,
    sheet: SheetState,
    shortWindow: Boolean,
    close: () -> Unit,
    show: (Entry, Passage?) -> Unit,
) {
    var query by remember {
        val previous = folder.ui.lastSearch
        mutableStateOf(TextFieldValue(previous, TextRange(0, previous.length)))
    }
    var raised by remember { mutableStateOf(query.text.isNotEmpty()) }
    val height by animateFloatAsState(if (raised || shortWindow) 1f else .5f, tween(300))
    val focus = remember { FocusRequester() }
    val term = query.text.trim()
    val limit = LocalPreferences.current.searchLimit
    val state = remember(folder, term) { LazyListState() }
    var rows by remember(folder, term) { mutableStateOf(emptyList<SearchRow>()) }
    var submitted by remember(term) { mutableStateOf(false) }
    var error by remember(term) { mutableStateOf<String?>(null) }
    var loading by remember(term) { mutableStateOf(term.isNotEmpty()) }
    val keyboard = LocalSoftwareKeyboardController.current
    val manager = LocalFocusManager.current
    fun releaseInput() {
        keyboard?.hide()
        manager.clearFocus()
    }
    val scope = rememberCoroutineScope()
    var finishing by remember { mutableStateOf(false) }
    fun finish(action: () -> Unit = {}) {
        if (finishing || sheet.targetValue == SheetValue.Hidden) return
        finishing = true
        releaseInput()
        action()
        scope.launch {
            sheet.hide()
            close()
        }
    }
    fun open(row: SearchRow) = finish { show(row.entry, row.passage(term)) }
    fun submit() {
        val first = rows.firstOrNull()
        if (first != null) open(first) else submitted = loading
    }
    LaunchedEffect(term, limit, folder.entries, folder.catalogRevision) {
        if (term.isEmpty()) return@LaunchedEffect
        try {
            error = null
            loading = true
            folder.searchRows(term, limit, rows) { next ->
                snapshotFlow { state.isScrollInProgress }.first { !it }
                rows = next
                if (submitted && next.isNotEmpty()) {
                    submitted = false
                    open(next.first())
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            rows = emptyList()
            error = e.vaultMessage()
        }
        submitted = false
        loading = false
    }
    val window = LocalWindowInfo.current
    LaunchedEffect(window) {
        snapshotFlow { window.isWindowFocused }.first { it }
        focus.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(sheet) {
        snapshotFlow { sheet.currentValue == SheetValue.Expanded && sheet.targetValue == SheetValue.Hidden }
            .collect { hiding -> if (hiding) releaseInput() }
    }
    BoxWithConstraints(Modifier.fillMaxWidth().imePadding()) {
        val compact = compactSearch(maxHeight, WindowInsets.isImeVisible)
        val fieldPadding = ((maxHeight - Tokens.rowAndroid - TextFieldDefaults.MinHeight) / 2).coerceIn(0.dp, Tokens.fib8)
        ListWithControls(Modifier.fillMaxWidth().fillMaxHeight(if (compact) 1f else height), controls = {
            TextField(query, {
                query = it
                folder.ui.lastSearch = it.text
                if (it.text.isNotEmpty()) raised = true
            }, Modifier.background(colors.surfaceBar).padding(horizontal = Tokens.fib13, vertical = fieldPadding)
                .centeredWidth().focusRequester(focus),
                keyboardOptions = searchKeyboard,
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onSearch = { submit() }),
                singleLine = true, placeholder = { Text("Search the Vault") }, colors = findColors(),
                shape = androidx.compose.foundation.shape.CircleShape, leadingIcon = { PixelIcon("search") },
                trailingIcon = {
                    IconButton({
                        if (query.text.isEmpty()) {
                            finish()
                        } else {
                            query = TextFieldValue()
                            folder.ui.lastSearch = ""
                            focus.requestFocus()
                        }
                    }) { PixelIcon("close", if (query.text.isEmpty()) "Close search" else "Clear search") }
                })
        }) { bottom ->
            val top = if (compact) 0.dp else Tokens.fib13
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = top, bottom = bottom), state = state) {
                if (term.isEmpty()) {
                    if (!compact) item {
                        Text("Recents", Modifier.padding(horizontal = Tokens.marginAndroid).padding(bottom = Tokens.fib13), style = styles.uiSection)
                    }
                    items(folder.ui.recent.mapNotNull(folder.files::get)) { entry ->
                        ResultRow(SearchRow(entry), term, compact) {
                            finish { show(entry, null) }
                        }
                    }
                } else {
                    items(rows, key = { it.entry.path }) { row ->
                        ResultRow(row, term, compact) { open(row) }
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
    }
}

@Composable
private fun ResultRow(row: SearchRow, term: String, compact: Boolean, open: () -> Unit) {
    when {
        compact -> {
            Row(Modifier.fillMaxWidth().height(Tokens.rowAndroid).clickable(onClick = open)
                .padding(horizontal = Tokens.marginAndroid),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
                PixelIcon(row.entry.icon)
                Text(matchedName(row.entry.displayTitle, term), Modifier.weight(1f), style = styles.uiStrong,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                row.hit?.let { Score(it) }
            }
            HorizontalDivider(color = colors.hairline)
        }
        row.hit != null -> SearchResult(row.hit, term, open)
        else -> NameResult(row.entry, term, open)
    }
}

@Composable
private fun Score(hit: RankedHit) {
    val tint = when {
        hit.displayScore >= 66u -> colors.prioCInk
        hit.displayScore >= 33u -> colors.prioBInk
        else -> colors.prioDInk
    }
    Text(String.format(java.util.Locale.ROOT, "%.2f", hit.score),
        Modifier.background(tint.copy(alpha = .15f)).padding(horizontal = Tokens.fib8, vertical = Tokens.fib2),
        style = styles.caption, color = tint)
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
        trailingContent = { Score(hit) },
        supportingContent = if (hit.item.parent.isEmpty() && snippet.isBlank()) null else ({
            Column {
                if (hit.item.parent.isNotEmpty()) Text(hit.item.parent, color = colors.textMuted)
                if (snippet.isNotBlank()) Text(snippet)
            }
        })
    ) { Text(matchedName(hit.item.displayTitle, term), style = styles.uiStrong) }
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

internal fun readableExcerpt(raw: AnnotatedString, icon: String): AnnotatedString {
    val terms = raw.spanStyles.map { raw.text.substring(it.start, it.end) }
    val excerpt = readableSearchExcerpt(raw.text, icon, terms)
    return buildAnnotatedString {
        append(excerpt.text)
        raw.spanStyles.firstOrNull()?.item?.let { style ->
            excerpt.highlights.forEach { addStyle(style, it.start.toInt(), it.end.toInt()) }
        }
    }
}
