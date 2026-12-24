package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import build.mycelium.datalith.core.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.ui.platform.LocalFocusManager

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SearchSheet(vault: Vault) {
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden,
        enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
    ModalBottomSheet(onDismissRequest = vault::closeSearch, sheetState = sheet, containerColor = rgba(colors().surface)) {
        Search(vault, false)
    }
}

@Composable
internal fun Search(vault: Vault, wide: Boolean) {
    val term = vault.query.trim()
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val manager = LocalFocusManager.current
    val entries = vault.entries
    val state = vault.indexState
    var names by remember(term, entries) { mutableStateOf<List<Entry>?>(null) }
    var failure by remember(term, state) { mutableStateOf<TextKey?>(null) }
    val content = term.codePointCount(0, term.length) >= 3
    fun open(item: Entry, hit: RankedHit? = null) {
        vault.pendingReturn = null
        manager.clearFocus()
        keyboard?.hide()
        vault.openResult(item, hit, wide)
    }
    fun submit() {
        if (term.isEmpty() || !vault.searching || term != vault.query.trim()) return
        val first = names?.firstOrNull()
        val hit = vault.results?.firstOrNull()
        if (first != null) open(first)
        else if (names != null && hit != null) open(hit.item, hit)
        else vault.pendingReturn = term
    }
    BackHandler(onBack = vault::closeSearch)
    LaunchedEffect(Unit) { focus.requestFocus(); keyboard?.show() }
    LaunchedEffect(term, entries, state, vault.generation, vault.catalog) {
        if (term.isEmpty()) return@LaunchedEffect
        val found = withContext(Dispatchers.Default) { searchNames(entries, term) }
        if (vault.query.trim() != term) return@LaunchedEffect
        names = found
        if (vault.pendingReturn == term && found.isNotEmpty()) return@LaunchedEffect submit()
        if (content && state == IndexState.READY && vault.results == null) {
            try {
                val hits = vault.search(term).filter { it.highlights.isNotEmpty() }.take(25)
                if (term != vault.query.trim() || vault.indexState != state) return@LaunchedEffect
                vault.results = hits
            } catch (e: CancellationException) {
                throw e
            } catch (_: VaultException.Indexing) {
                failure = TextKey.INDEXING
            } catch (_: Exception) {
                failure = TextKey.UNAVAILABLE
            }
        }
        if (vault.pendingReturn == term && !vault.results.isNullOrEmpty()) submit()
        else if (!content || state != IndexState.LOADING) vault.pendingReturn = null
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        val hits = if (content) vault.results else emptyList()
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = vault.searchPosition, reverseLayout = true) {
            if (term.isNotEmpty()) {
                items(names.orEmpty(), key = { "name:" + it.path }) { item ->
                    SearchResult(item, null) { open(item) }
                }
                items(hits.orEmpty(), key = { "text:" + it.item.path }) { hit ->
                    SearchResult(hit.item, hit) { open(hit.item, hit) }
                }
                if (names?.isEmpty() == true && hits.isNullOrEmpty()) item {
                    val status = when {
                        failure != null -> failure
                        content && state == IndexState.LOADING -> TextKey.INDEXING
                        content && state == IndexState.ERROR -> TextKey.UNAVAILABLE
                        hits != null || state == IndexState.EMPTY -> TextKey.NO_RESULTS
                        else -> null
                    }
                    if (status != null) Text(text(status), Modifier.padding(Tokens.space4))
                    else LinearProgressIndicator(Modifier.fillMaxWidth())
                }
            }
        }
        if (term.isNotEmpty() && vault.verifying) LinearProgressIndicator(Modifier.fillMaxWidth().named(TextKey.INDEXING))
        if (term.isNotEmpty() && vault.skipped.isNotEmpty()) Text(text(TextKey.UNAVAILABLE) + " " + vault.skipped.size,
            Modifier.padding(horizontal = Tokens.space4), style = LocalFonts.current.body(14))
        Row(Modifier.padding(Tokens.space3), verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(vault.query, {
                vault.interaction()
                vault.searchPosition = LazyListState()
                vault.pendingReturn = null
                vault.results = null
                vault.query = it
            }, Modifier.weight(1f).focusRequester(focus), singleLine = true, shape = RectangleShape,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { submit() }),
                placeholder = { Text(text(TextKey.SEARCH)) })
            TextButton(vault::closeSearch) { Text(text(TextKey.CANCEL)) }
        }
    }
}

@Composable
private fun SearchResult(item: Entry, hit: RankedHit?, open: () -> Unit) {
    val muted = rgba(colors().textMuted)
    val selection = rgba(colors().warning).copy(alpha = .3f)
    val snippet = remember(hit, selection) {
        if (hit == null) return@remember null
        val highlight = SpanStyle(background = selection, fontWeight = FontWeight.SemiBold)
        buildAnnotatedString {
            append(hit.snippet)
            hit.highlights.forEach {
                addStyle(highlight, it.start.toInt(), it.end.toInt())
            }
        }
    }
    ListItem(onClick = open, leadingContent = { Pixel(item.icon) },
        trailingContent = {
            if (hit != null) Surface(shape = if (LocalSquare.current) RectangleShape else CircleShape, color = rgba(colors().surfaceSunken)) {
                val score = hit.displayScore.toString()
                Text(score, Modifier.padding(horizontal = Tokens.space2, vertical = Tokens.spaceHalf),
                    color = muted, style = MaterialTheme.typography.labelSmall)
            }
        },
        supportingContent = {
            Column {
                if (item.parent.isNotEmpty()) Text(item.parent, color = muted)
                if (snippet != null) Text(snippet)
            }
        }
    ) {
        Text(item.title, style = LocalFonts.current.body(bold = true))
    }
}

// Snippet offsets are UTF-16 offsets into the excerpt, not into rendered Markdown.
fun passageIndex(hit: RankedHit, query: String, reading: Reading?, list: TaskList?): Int {
    if (hit.highlights.isEmpty()) return 0
    val lines = buildList {
        if (reading != null) {
            val headers = if (reading.properties.isEmpty()) 1 else 2
            for (p in reading.properties) add(1 to p.name + " " + p.value)
            reading.paragraphs.forEachIndexed { index, p -> add(index + headers to p.runs.joinToString("") { it.value }) }
        }
        list?.rows?.forEachIndexed { index, row -> add(index + 2 to row.description + " " + row.tags + " " + row.date) }
    }
    val context = hit.snippet.trim('…', ' ')
    val terms = listOf(context, query.trim()) + hit.highlights.map { hit.snippet.substring(it.start.toInt(), it.end.toInt()) }
    for (term in terms.distinct().filter(String::isNotBlank)) {
        lines.firstOrNull { it.second.occurrences(term).isNotEmpty() }?.let { return it.first }
    }
    fun words(value: String) = value.lowercase().split(Regex("[^\\p{L}\\p{N}]+")).filter(String::isNotEmpty).toSet()
    val nearby = words(context)
    return lines.map { (row, value) -> row to words(value).intersect(nearby).size }
        .maxByOrNull { it.second }?.takeIf { it.second > 0 }?.first ?: 0
}
