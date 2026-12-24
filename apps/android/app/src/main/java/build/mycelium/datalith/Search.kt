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

@Composable
fun Search(vault: Vault, close: () -> Unit) {
    val term = vault.query.trim()
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    fun open(hit: RankedHit) {
        keyboard?.hide()
        vault.openHit(hit)
    }
    BackHandler(onBack = close)
    LaunchedEffect(Unit) {
        focus.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(term, vault.indexState, vault.generation) {
        if (term.length < 3 || vault.indexState != IndexState.READY || vault.results != null) return@LaunchedEffect
        try {
            val hits = vault.search(term)
            if (vault.query.trim() == term && vault.indexState == IndexState.READY) vault.results = hits
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            vault.error = text(TextKey.UNAVAILABLE)
            close()
        }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding()) {
        val hits = vault.results
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = key(term) { rememberLazyListState() }) {
            when {
                term.isEmpty() -> Unit
                term.length < 3 -> item { Text(text(TextKey.KEEP_TYPING), Modifier.padding(Tokens.space4)) }
                vault.indexState == IndexState.LOADING -> item { Text(text(TextKey.INDEXING), Modifier.padding(Tokens.space4)) }
                vault.indexState == IndexState.ERROR -> item { Text(text(TextKey.UNAVAILABLE), Modifier.padding(Tokens.space4)) }
                vault.indexState == IndexState.EMPTY || hits?.isEmpty() == true ->
                    item { Text(text(TextKey.NO_RESULTS), Modifier.padding(Tokens.space4)) }
                hits == null -> item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
                else -> items(hits, key = { it.item.path }) { result ->
                    SearchResult(result) { open(result) }
                }
            }
        }
        if (vault.verifying) LinearProgressIndicator(Modifier.fillMaxWidth().named(TextKey.INDEXING))
        if (vault.skipped.isNotEmpty()) Text(text(TextKey.UNAVAILABLE) + " " + vault.skipped.size,
            Modifier.padding(horizontal = Tokens.space4), style = LocalFonts.current.body(14))
        Row(Modifier.padding(Tokens.space3), verticalAlignment = Alignment.CenterVertically) {
            Tool(TextKey.BACK, "arrow-left", action = close)
            OutlinedTextField(vault.query, { vault.interaction(); vault.query = it; vault.results = null },
                Modifier.weight(1f).focusRequester(focus), singleLine = true, shape = RectangleShape,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { hits?.firstOrNull()?.let(::open) }),
                placeholder = { Text(text(TextKey.SEARCH)) })
        }
    }
}

@Composable
private fun SearchResult(hit: RankedHit, open: () -> Unit) {
    val muted = rgba(colors().textMuted)
    val selection = rgba(colors().selection)
    val snippet = remember(hit, selection) {
        val highlight = SpanStyle(background = selection, fontWeight = FontWeight.SemiBold)
        buildAnnotatedString {
            append(hit.snippet)
            hit.highlights.forEach {
                addStyle(highlight, it.start.toInt(), it.end.toInt())
            }
        }
    }
    ListItem(onClick = open, leadingContent = { Pixel(hit.item.icon) },
        trailingContent = {
            Surface(shape = if (LocalSquare.current) RectangleShape else CircleShape, color = rgba(colors().surfaceSunken)) {
                val score = hit.displayScore.toString()
                Text(score, Modifier.padding(horizontal = Tokens.space2, vertical = Tokens.spaceHalf),
                    color = muted, style = MaterialTheme.typography.labelSmall)
            }
        },
        supportingContent = {
            Column {
                if (hit.item.parent.isNotEmpty()) Text(hit.item.parent, color = muted)
                Text(snippet)
            }
        }
    ) {
        Text(hit.item.title, style = LocalFonts.current.body(bold = true))
    }
}

// Snippet offsets are UTF-16 offsets into the excerpt, not into rendered Markdown.
fun passageIndex(hit: RankedHit, query: String, reading: Reading?, list: TaskList?): Int {
    val terms = hit.highlights.map { hit.snippet.substring(it.start.toInt(), it.end.toInt()) } +
        query.trim().split(' ').filter(String::isNotBlank)
    fun matches(value: String) = terms.any { value.contains(it, ignoreCase = true) }
    if (reading != null) {
        if (reading.properties.any { matches(it.name) || matches(it.value) }) return 1
        val index = reading.paragraphs.indexOfFirst { p -> matches(p.runs.joinToString("") { it.value }) }
        if (index >= 0) return index + if (reading.properties.isEmpty()) 1 else 2
    }
    val row = list?.rows?.indexOfFirst { matches(it.description + " " + it.tags + " " + it.date) } ?: -1
    return if (row >= 0) row + 2 else 0
}
