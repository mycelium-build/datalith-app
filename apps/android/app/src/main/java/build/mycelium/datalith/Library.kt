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
import androidx.compose.ui.platform.LocalDensity
import build.mycelium.datalith.core.Entry
import kotlinx.coroutines.*

@Composable
fun Library(folder: Folder, picker: FolderPicker) {
    var panel by rememberSaveable { mutableStateOf(if (folder.documentation || folder.ui.tabs.current.page != null) Panel.Closed else Panel.Files) }
    val scope = rememberCoroutineScope()
    val files = remember { FileCommands(folder, scope) { panel = Panel.Closed } }
    CompositionLocalProvider(LocalFiles provides files) {
        Box(Modifier.fillMaxSize()) {
            val moving = files.dialog is FileCommand.Move
            LaunchedEffect(moving) { if (moving) panel = Panel.Files }
            LibraryBody(folder, { picker.switcher = true }, panel) {
                if (moving) files.dialog = null
                panel = it
            }
            FileDialog(files)
            Messages(files)
            IncomingLinkDialog(picker, files)
        }
    }
}

@Composable
private fun RestoreTab(folder: Folder, tabs: NoteTabs) {
    LaunchedEffect(tabs.current) {
        for (tab in tabs.all.sortedBy { it !== tabs.current }) {
            val restored = tab.page?.takeIf { it.pending } ?: continue
            try {
                val next = folder.read(restored.entry)
                if (tab.page === restored) tab.reload(next)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                if (tab.page === restored) tab.reload(null)
                folder.ui.notices.add(Notice("Couldn’t reopen " + restored.entry.title, true))
            }
        }
    }
}

@Composable
private fun LibraryBody(folder: Folder, choose: () -> Unit, panel: Panel, setPanel: (Panel) -> Unit) {
    var searching by rememberSaveable { mutableStateOf(false) }
    var cards by rememberSaveable { mutableStateOf(false) }
    var requested by remember { mutableStateOf<Pair<Entry, Visit>?>(null) }
    val tabs = folder.ui.tabs
    RestoreTab(folder, tabs)
    val draft = folder.ui.editing.draft
    if (draft != null) {
        Editor(folder, draft)
        return
    }
    val files = LocalFiles.current
    val writer = files.bases
    val navigate = { entry: Entry, action: Visit ->
        writer.finishCell {
            setPanel(Panel.Closed)
            if (action != Visit.Open || entry != tabs.current.page?.entry) requested = entry to action
        }
    }
    LaunchedEffect(folder.ui.incomingPath) {
        val path = folder.ui.incomingPath ?: return@LaunchedEffect
        folder.ui.incomingPath = null
        val entry = folder.files[path]
        if (entry == null) files.notifyUser("This file could not be found.")
        else navigate(entry, Visit.Open)
    }
    LoadPage(folder, requested) { requested = null }
    LibraryBack(panel, tabs.current, navigate, { setPanel(Panel.Closed) })
    val tab = tabs.current
    val page = tab.page
    var photo by remember(tab, page) { mutableStateOf<Photo?>(null) }
    val scope = rememberCoroutineScope()
    val toolbar = with(LocalDensity.current) { Tokens.barAndroid.roundToPx() }
    Panels(panel, page?.note != null, { side -> writer.finishCell { setPanel(side) } },
        files = { FileTree(folder, page?.entry?.path, choose, navigate) },
        outline = {
            if (page?.note != null) Outline(page, tab.scroll, toolbar) {
                photo = null
                scope.launch {
                    if (it > 0) folder.prepareAnchor(page, it)
                    tab.scroll.scrollToItem(it, if (it == 0) 0 else -toolbar)
                }
                setPanel(Panel.Closed)
            }
        },
    ) {
        CompositionLocalProvider(LocalOpenPhoto provides { photo = it }) {
            PageContent(folder, tab, requested != null, navigate, { writer.finishCell { searching = true } },
                { writer.finishCell { cards = true } })
        }
        photo?.let { PhotoViewer(it, panel == Panel.Closed) { photo = null } }
    }
    if (searching) Search(folder, { searching = false }) { entry, passage ->
        searching = false
        tab.passage = passage
        navigate(entry, Visit.Open)
    }
    if (cards) OpenNotes(tabs) { cards = false }
}

@Composable
private fun LoadPage(folder: Folder, request: Pair<Entry, Visit>?, clear: () -> Unit) {
    val preference = LocalPreferences.current.opening.mode
    val commands = LocalFiles.current
    LaunchedEffect(request) {
        val (entry, visit) = request ?: return@LaunchedEffect
        try {
            val next = folder.read(entry)
            val anchor = folder.ui.tabs.current.anchor
            if (anchor?.first == entry.path) {
                next.anchorIndex(anchor.second)?.let { folder.prepareAnchor(next, it) }
            }
            folder.ui.tabs.show(next, visit)
            if (visit == Visit.Open && anchor == null && folder.ui.tabs.current.passage == null) {
                folder.openPreferred(next, preference)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            commands.notifyUser("This file could not be opened.")
        }
        clear()
    }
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
private fun PageContent(folder: Folder, tab: Tab, loading: Boolean, navigate: (Entry, Visit) -> Unit,
    search: () -> Unit, openTabs: () -> Unit) {
    val page = tab.page
    val commands = LocalFiles.current
    var addingTask by remember(tab, page) { mutableStateOf(false) }
    val density = LocalDensity.current.density
    val bars = remember(tab.scroll, density) { Bars(tab.scroll, density) }
    val find = remember(tab, page) { ViewFind(page) }
    LaunchedEffect(page) {
        page?.entry?.let(folder.ui::record)
        if (page?.indexing == true) folder.finishLinks(page)
    }
    HighlightPassage(tab, find)
    CompositionLocalProvider(LocalFind provides find) {
        Box(Modifier.fillMaxSize().nestedScroll(bars).pullForFind(find, tab.scroll)) {
            if (page?.pending == true) CircularProgressIndicator(Modifier.align(Alignment.Center))
            else if (page != null) key(tab.scroll) {
                when (page.entry.icon) {
                    "base" -> BasePage(page, tab.scroll, bars::show) { path ->
                        folder.files[path]?.let { navigate(it, Visit.Open) }
                            ?: commands.notifyUser("The linked file is unavailable.")
                    }
                    "todo" -> TaskPage(page, tab.scroll, addingTask) { addingTask = it }
                    else -> NoteScreen(folder, page, tab.scroll, navigate)
                }
            }
            else EmptyTab()
            if (!find.visible && !addingTask) NavigationBars(folder, bars, navigate, search, openTabs) { addingTask = true }
            if (loading) CircularProgressIndicator(Modifier.align(Alignment.Center))
        }
    }
}
