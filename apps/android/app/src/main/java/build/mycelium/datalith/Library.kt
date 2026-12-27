package build.mycelium.datalith

import android.os.SystemClock
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import build.mycelium.datalith.core.Entry
import kotlinx.coroutines.*

@Composable
fun Library(folder: Folder, choose: () -> Unit) {
    val tabs = folder.tabs
    var panel by rememberSaveable { mutableStateOf(Panel.Files) }
    var cards by rememberSaveable { mutableStateOf(false) }
    var requested by remember { mutableStateOf<Pair<Entry, Visit>?>(null) }
    val navigate = { entry: Entry, action: Visit ->
        panel = Panel.Closed
        if (action != Visit.Open || entry != tabs.current.page?.entry) requested = entry to action
    }
    LoadPage(folder, requested) { requested = null }
    LibraryBack(panel, tabs.current, navigate, { panel = Panel.Closed })
    val tab = tabs.current
    val page = tab.page
    Panels(panel, page?.note != null, { panel = it },
        files = { FileTree(folder, page?.entry?.path, choose, navigate) },
        outline = {
            if (page?.note != null) Outline(page, tab.scroll) {
                tab.scroll.requestScrollToItem(it)
                panel = Panel.Closed
            }
        },
    ) {
        val bars = remember(tab, page) { Bars() }
        Box(Modifier.fillMaxSize().nestedScroll(bars)) {
            if (page != null) key(page) { NoteScreen(page, tab.scroll, navigate) }
            else EmptyTab()
            NavigationBars(tabs, bars, navigate) { cards = true }
            if (requested != null) CircularProgressIndicator(Modifier.align(Alignment.Center))
        }
    }
    if (cards) OpenNotes(tabs) { cards = false }
}

@Composable
private fun LoadPage(folder: Folder, request: Pair<Entry, Visit>?, clear: () -> Unit) {
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(request) {
        val (entry, visit) = request ?: return@LaunchedEffect
        try {
            folder.tabs.show(folder.read(entry), visit)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
        clear()
    }
    if (failed) AlertDialog(
        onDismissRequest = { failed = false },
        text = { Text("This file could not be opened.") },
        confirmButton = { TextButton({ failed = false }) { Text("Close") } },
    )
}

@Composable
private fun LibraryBack(panel: Panel, tab: Tab, navigate: (Entry, Visit) -> Unit, close: () -> Unit) {
    val activity = LocalActivity.current ?: return
    var last by remember(tab, tab.page, panel) { mutableLongStateOf(-3000L) }
    BackHandler {
        val back = tab.back
        when {
            panel != Panel.Closed -> close()
            back != null -> navigate(back, Visit.Back)
            SystemClock.elapsedRealtime() - last < 2000L -> activity.moveTaskToBack(true)
            else -> {
                last = SystemClock.elapsedRealtime()
                Toast.makeText(activity, "Press Back again to exit.", Toast.LENGTH_SHORT).show()
            }
        }
    }
}

@Composable
private fun NoteScreen(page: Page, scroll: LazyListState, navigate: (Entry, Visit) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val bottom = if (page.note != null) maxHeight - Tokens.barAndroid else Tokens.barAndroid + Tokens.fib34
        LazyColumn(Modifier.fillMaxSize(), state = scroll,
            contentPadding = PaddingValues(start = Tokens.marginAndroid, end = Tokens.marginAndroid,
                top = Tokens.fib13, bottom = bottom),
            verticalArrangement = Arrangement.spacedBy(Tokens.fib13),
        ) {
            item { FileTitle(page.entry, navigate) }
            page.image?.let { item { Image(it, page.entry.title, Modifier.fillMaxWidth()) } }
            page.text?.let { item { Text(it, style = Styles.body) } }
            items(page.note?.paragraphs.orEmpty()) { p ->
                Text(p.prefix + p.runs.joinToString("") { it.value }, style = if (p.heading > 0u) Styles.h1 else Styles.body)
            }
        }
    }
}
