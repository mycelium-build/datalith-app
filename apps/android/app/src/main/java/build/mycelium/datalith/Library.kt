package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import build.mycelium.datalith.core.Entry
import kotlinx.coroutines.*

@Composable
fun Library(folder: Folder, choose: () -> Unit) {
    var panel by remember { mutableStateOf(Panel.Files) }
    var page by remember { mutableStateOf<Page?>(null) }
    var requested by remember { mutableStateOf<Entry?>(null) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(requested) {
        val entry = requested ?: return@LaunchedEffect
        try {
            page = folder.read(entry)
            panel = Panel.Closed
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
        requested = null
    }
    val current = page
    val scroll = remember(current) { LazyListState() }
    BackHandler(panel != Panel.Closed) { panel = Panel.Closed }
    Panels(panel, current?.note != null, { panel = it },
        files = { FileTree(folder, current?.entry?.path, choose) { requested = it } },
        outline = {
            if (current?.note != null) Outline(current, scroll) {
                scroll.requestScrollToItem(it)
                panel = Panel.Closed
            }
        },
    ) {
        if (current != null) NoteScreen(current, scroll)
        else Box(Modifier.fillMaxSize(), Alignment.Center) { PixelIcon("folder", "No file open") }
    }
    if (failed) AlertDialog(
        onDismissRequest = { failed = false },
        text = { Text("This file could not be opened.") },
        confirmButton = { TextButton({ failed = false }) { Text("Close") } },
    )
}

@Composable
private fun NoteScreen(page: Page, scroll: LazyListState) {
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
    LazyColumn(Modifier.fillMaxSize(), state = scroll,
        contentPadding = PaddingValues(start = Tokens.marginAndroid, end = Tokens.marginAndroid, top = Tokens.fib13, bottom = maxHeight - Tokens.barAndroid), verticalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
        item { Text(page.entry.title, style = Styles.noteTitle) }
        page.image?.let { item { Image(it, page.entry.title, Modifier.fillMaxWidth()) } }
        page.text?.let { item { Text(it, style = Styles.body) } }
        items(page.note?.paragraphs.orEmpty()) { p ->
            Text(p.prefix + p.runs.joinToString("") { it.value }, style = if (p.heading > 0u) Styles.h1 else Styles.body)
        }
    }
}
}
