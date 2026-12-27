@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.text.*
import kotlinx.coroutines.*

data class Passage(val path: String, val query: String, val snippet: String)

@Composable
fun Search(folder: Folder, close: () -> Unit, show: (Entry, Passage?) -> Unit) {
    var query by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    var hits by remember { mutableStateOf<List<RankedHit>?>(null) }
    var error by remember { mutableStateOf(false) }
    LaunchedEffect(query) {
        hits = null
        error = false
        if (query.isBlank()) return@LaunchedEffect
        delay(120)
        try {
            while (folder.catalog.state() == IndexState.LOADING) delay(100)
            val term = query.trim()
            hits = withContext(Dispatchers.IO) { folder.catalog.search(term) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = true
        }
    }
    ModalBottomSheet(close, sheetState = expandedSheet(), containerColor = colors.surfaceBar) {
        Column(Modifier.fillMaxSize().imePadding().padding(horizontal = Tokens.fib13)) {
            LazyColumn(Modifier.weight(1f)) {
                when {
                    query.isBlank() -> {
                        item { Text("Recent notes", Modifier.padding(Tokens.fib13), style = styles.uiSection) }
                        items(folder.ui.recent.mapNotNull(folder.files::get)) { entry ->
                            ListItem(onClick = { show(entry, null) }, leadingContent = { PixelIcon(entry.icon) },
                                supportingContent = { Text(entry.parent) }) { Text(entry.displayTitle) }
                        }
                    }
                    error -> item { Text("Search is unavailable.", color = colors.danger) }
                    hits == null -> item { LinearProgressIndicator() }
                    hits.isNullOrEmpty() -> item { Text("No results") }
                    else -> items(hits.orEmpty()) { hit ->
                        SearchResult(hit) {
                            val term = hit.highlights.firstOrNull()?.let { hit.snippet.substring(it.start.toInt(), it.end.toInt()) }
                            show(hit.item, Passage(hit.item.path, term ?: query.trim(), hit.snippet.trim('…', ' ')))
                        }
                    }
                }
            }
            Row(Modifier.fillMaxWidth().padding(vertical = Tokens.fib8), horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
                TextField(query, { query = it }, Modifier.weight(1f).focusRequester(focus),
                    singleLine = true, placeholder = { Text("Search vault") }, colors = findColors(),
                    shape = androidx.compose.foundation.shape.CircleShape, leadingIcon = { PixelIcon("search") },
                    trailingIcon = if (query.isBlank()) null else {
                        { IconButton({ query = "" }) { PixelIcon("close", "Clear search", small = true) } }
                    })
                FilledIconButton(close, Modifier.size(Tokens.barAndroid), colors = IconButtonDefaults.filledIconButtonColors(
                    containerColor = colors.surfaceControl, contentColor = colors.text)) { PixelIcon("close", "Close search") }
            }
            LaunchedEffect(Unit) { focus.requestFocus() }
        }
    }
}

@Composable
private fun SearchResult(hit: RankedHit, open: () -> Unit) {
    val snippet = buildAnnotatedString {
        append(hit.snippet)
        hit.highlights.forEach { addStyle(SpanStyle(background = colors.highlight), it.start.toInt(), it.end.toInt()) }
    }
    ListItem(onClick = open, leadingContent = { PixelIcon(hit.item.icon) }, trailingContent = {
        Text(hit.displayScore.toString(), Modifier.background(colors.tintSoft).padding(5.dp), style = styles.caption)
    }, supportingContent = {
        Column {
            if (hit.item.parent.isNotEmpty()) Text(hit.item.parent, color = colors.textMuted)
            Text(snippet)
        }
    }) { Text(hit.item.displayTitle, style = styles.uiStrong) }
    HorizontalDivider(color = colors.hairline)
}
