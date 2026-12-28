package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import build.mycelium.datalith.core.Entry

fun Folder.rows(expanded: Set<String>): List<Entry> = buildList {
    fun append(parent: String) {
        for (entry in children[parent].orEmpty()) {
            add(entry)
            if (entry.path in expanded) append(entry.path)
        }
    }
    append("")
}

@Composable
fun FileTree(folder: Folder, active: String?, choose: () -> Unit, navigate: (Entry, Visit) -> Unit) {
    val files = LocalFiles.current
    val moving = files.dialog as? FileCommand.Move
    if (moving != null) {
        DestinationTree(files, moving.entry)
        return
    }
    val expanded = folder.ui.expanded.toSet()
    val rows = remember(expanded, folder.entries) { folder.rows(expanded) }
    LaunchedEffect(files.reveal, rows) {
        val path = files.reveal ?: return@LaunchedEffect
        val index = rows.indexOfFirst { it.path == path }
        if (index >= 0) {
            val state = folder.ui.treeScroll
            val height = state.layoutInfo.viewportSize.height
            val visible = state.layoutInfo.visibleItemsInfo.any { it.index == index && it.offset >= 0 && it.offset + it.size < height }
            if (!visible) state.scrollToItem(index, -height / 2)
            files.reveal = null
        }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding().padding(horizontal = Tokens.fib8)) {
        var settings by remember { mutableStateOf(false) }
        PanelTitle("Files")
        if (settings) Settings { settings = false }
        val motion = MaterialTheme.motionScheme
        val keyed = remember(rows) { rows.map { files.rowId(it.path) to it } }
        LazyColumn(Modifier.weight(1f), state = folder.ui.treeScroll) {
            items(keyed, key = { it.first }) { (_, entry) ->
                val isOpen = entry.path in expanded
                var menu by remember { mutableStateOf(false) }
                Box(Modifier.animateItem(motion.fastEffectsSpec(), motion.fastSpatialSpec(), motion.fastEffectsSpec())) {
                    FileRow(entry, isOpen, active == entry.path, { menu = true }) {
                        when {
                            !entry.folder -> navigate(entry, Visit.Open)
                            isOpen -> folder.ui.expanded -= entry.path
                            else -> folder.ui.expanded += entry.path
                        }
                    }
                    FileMenu(entry, menu) { menu = false }
                }
            }
        }
        if (rows.isEmpty()) Text("No files yet", color = colors.textMuted)
        CreateButton(true, Modifier.align(Alignment.End).padding(end = Tokens.fib8))
        Row(Modifier.fillMaxWidth().padding(Tokens.fib8), horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            val background = if (colors.dark) colors.surfaceControl else colors.surfaceBar
            Button(onClick = choose, Modifier.weight(1f).heightIn(min = Tokens.barAndroid),
                contentPadding = PaddingValues(horizontal = Tokens.fib13),
                colors = ButtonDefaults.buttonColors(background, colors.text)) {
                PixelIcon("folder")
                Spacer(Modifier.width(Tokens.fib13))
                Text(folder.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, style = styles.ui)
                Spacer(Modifier.width(Tokens.fib8))
                PixelIcon("chevron-down", small = true)
            }
            FilledIconButton({ settings = true }, Modifier.size(Tokens.barAndroid),
                colors = IconButtonDefaults.filledIconButtonColors(containerColor = background, contentColor = colors.text)) {
                PixelIcon("gear", "Settings")
            }
        }
    }
}

@Composable
fun PanelTitle(title: String) {
    Text(title, Modifier.padding(horizontal = Tokens.fib8, vertical = Tokens.fib13).semantics { heading() },
        style = styles.noteTitle)
}

@Composable
private fun FileRow(entry: Entry, expanded: Boolean, active: Boolean, hold: () -> Unit, click: () -> Unit) {
    val indent = entry.path.count { it == '/' }.coerceAtMost(6)
    Row(
        Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
            .background(if (active) colors.selection else Color.Transparent)
            .semantics { selected = active }.combinedClickable(onClick = click,
                onLongClick = hold, onLongClickLabel = "File menu")
            .padding(start = Tokens.fib8 + Tokens.fib21 * indent, end = Tokens.fib8),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib13),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val tint = if (active) colors.textSelected else colors.text
        PixelIcon(if (expanded) "folder-open" else entry.icon, tint = tint)
        Text(entry.displayTitle, style = styles.ui, color = tint, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
    }
}

@Composable
private fun DestinationTree(files: FileCommands, entry: Entry) {
    val folder = files.folder
    val expanded = remember(entry) {
        mutableStateSetOf<String>().apply {
            var parent = entry.parent
            while (parent.isNotEmpty()) {
                add(parent)
                parent = parent.substringBeforeLast('/', "")
            }
        }
    }
    var query by remember { mutableStateOf("") }
    var selected by remember { mutableStateOf<String?>(null) }
    val visible = remember(query, expanded.toSet(), folder.entries) {
        val rows = if (query.isBlank()) folder.rows(expanded) else folder.entries
        rows.filter { it.folder && it.title.contains(query.trim(), true) }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding().imePadding().padding(Tokens.fib8)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton({ files.dialog = null }) { PixelIcon("close", "Cancel") }
            Column(Modifier.weight(1f)) {
                Text("Move " + entry.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = styles.uiSection)
                Text(selected?.ifEmpty { folder.name } ?: "Choose a folder", style = styles.caption, maxLines = 1)
            }
            FilledIconButton({ selected?.let { files.relocate(entry, parent = it) } },
                enabled = selected != null && !files.busy) { PixelIcon("check", "Confirm move") }
        }
        LazyColumn(Modifier.weight(1f)) {
            if (folder.name.contains(query.trim(), true)) item {
                DestinationRow("", folder.name, entry.parent.isNotEmpty(), selected == "", false, false,
                    query.isNotBlank(), { selected = "" }, {})
            }
            items(visible, key = { it.path }) { row ->
                val path = row.path
                val enabled = path != entry.parent && path != entry.path && !path.startsWith(entry.path + "/")
                DestinationRow(path, row.title, enabled, selected == path, path in expanded,
                    folder.children[path].orEmpty().any { it.folder }, query.isNotBlank(),
                    { selected = path; expanded.add(path) },
                    { if (!expanded.remove(path)) expanded.add(path) })
            }
        }
        TextField(query, { query = it }, Modifier.fillMaxWidth(), placeholder = { Text("Find a folder") },
            leadingIcon = { PixelIcon("search", small = true) }, singleLine = true,
            keyboardOptions = searchKeyboard, colors = findColors(), shape = MaterialTheme.shapes.extraLarge)
    }
}

@Composable
private fun DestinationRow(
    path: String, name: String, enabled: Boolean, chosen: Boolean, expanded: Boolean, children: Boolean,
    searching: Boolean, choose: () -> Unit, toggle: () -> Unit,
) {
    val depth = if (searching || path.isEmpty()) 0 else (1 + path.count { it == '/' }).coerceAtMost(6)
    val color = if (enabled) colors.text else colors.textFaint
    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
        .background(if (chosen) colors.selection else Color.Transparent)
        .clickable(enabled = enabled, onClick = choose).padding(start = Tokens.fib8 + Tokens.fib21 * depth),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
        PixelIcon(if (expanded && children) "folder-open" else "folder", tint = color)
        Column(Modifier.weight(1f)) {
            Text(name, color = color, style = styles.ui)
            if (searching && '/' in path) Text(path.substringBeforeLast('/'), style = styles.caption, color = colors.textMuted)
        }
        if (chosen) PixelIcon("check", "Selected", colors.textLink)
        if (!searching && children) IconButton(toggle) {
            PixelIcon(if (expanded) "chevron-down" else "chevron-right", "Toggle " + name, small = true)
        }
    }
}
