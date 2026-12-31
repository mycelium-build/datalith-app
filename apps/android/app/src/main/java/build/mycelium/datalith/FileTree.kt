package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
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
        DestinationTree(files, moving)
        return
    }
    val expanded = folder.ui.expanded.toSet()
    val rows = remember(expanded, folder.entries) { folder.rows(expanded) }
    LaunchedEffect(files.reveal, rows) {
        val path = files.reveal ?: return@LaunchedEffect
        val index = rows.indexOfFirst { it.path == path }
        if (index >= 0) {
            val state = folder.ui.treeScroll
            val height = state.layoutInfo.viewportSize.height - state.layoutInfo.afterContentPadding
            val visible = state.layoutInfo.visibleItemsInfo.any { it.index == index && it.offset >= 0 && it.offset + it.size < height }
            if (!visible) state.scrollToItem(index, -height / 2)
            files.reveal = null
        }
    }
    Column(Modifier.fillMaxSize().listInsets().padding(horizontal = Tokens.fib8)) {
        var settings by remember { mutableStateOf(false) }
        PanelTitle("Files")
        if (settings) Settings { settings = false }
        val motion = MaterialTheme.motionScheme
        val keyed = remember(rows) { rows.map { files.rowId(it.path) to it } }
        ListWithControls(Modifier.weight(1f).fillMaxWidth(), controls = {
            CreateButton(true, Modifier.align(Alignment.End).padding(end = 4.dp, bottom = 16.dp))
            VaultControls(folder, choose) { settings = true }
        }) { bottom ->
            if (rows.isEmpty()) {
                if (folder.listingPending) LinearProgressIndicator()
                else Text("No files yet", color = colors.textMuted)
            }
            LazyColumn(Modifier.fillMaxSize(), state = folder.ui.treeScroll, contentPadding = PaddingValues(bottom = bottom)) {
                items(keyed, key = { it.first }) { (_, entry) ->
                    val isOpen = entry.path in expanded
                    var menu by remember { mutableStateOf(false) }
                    Box(Modifier.animateItem(motion.fastEffectsSpec(), motion.fastSpatialSpec(), motion.fastEffectsSpec())) {
                        FileRow(entry, isOpen, active == entry.path, { if (folder.confirmed(entry)) menu = true }) {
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
        }
    }
}

@Composable
private fun VaultControls(folder: Folder, choose: () -> Unit, settings: () -> Unit) {
    val location = remember(folder) { folder.provider?.let { Recent(it.tree, folder.name).location } }
    val shape = RoundedCornerShape(16.dp, 4.dp, 4.dp, 16.dp)
    val container = if (colors.dark) colors.surfaceControl else colors.surface
    val ink = colors.text
    val muted = colors.textMuted
    val secondary = if (contrast(muted, container) >= 4.5f) muted else ink
    val height = with(LocalDensity.current) { maxOf(68.dp, styles.ui.lineHeight.toDp() + styles.caption.lineHeight.toDp() + 24.dp) }
    Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, bottom = 12.dp).height(height)
        .background(colors.surfaceSidebar, RoundedCornerShape(16.dp)),
        horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
        SegmentedListItem(onClick = choose, modifier = Modifier.weight(1f).fillMaxHeight(),
            verticalAlignment = Alignment.CenterVertically,
            shapes = ListItemDefaults.shapes(shape = shape),
            colors = ListItemDefaults.segmentedColors(containerColor = container, contentColor = ink,
                leadingContentColor = ink, trailingContentColor = ink, supportingContentColor = secondary),
            contentPadding = PaddingValues(horizontal = 16.dp),
            leadingContent = { PixelIcon("folder") },
            trailingContent = { PixelIcon("chevron-down", small = true) },
            supportingContent = location?.let { { Text(it, style = styles.caption, maxLines = 1, overflow = TextOverflow.Ellipsis) } }
        ) {
            Text(folder.name, style = styles.ui, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        FilledIconButton(onClick = settings, modifier = Modifier.size(height),
            shapes = IconButtonDefaults.shapes(shape = RoundedCornerShape(4.dp, 16.dp, 16.dp, 4.dp)),
            colors = IconButtonDefaults.filledIconButtonColors(containerColor = container, contentColor = ink)) {
            PixelIcon("gear", "Settings")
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
private fun DestinationTree(files: FileCommands, move: FileCommand.Move) {
    val entry = move.entry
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
    fun select(path: String) {
        move.error = null
        selected = path
    }
    val visible = remember(query, expanded.toSet(), folder.entries) {
        val rows = if (query.isBlank()) folder.rows(expanded) else folder.entries
        rows.filter { it.folder && it.title.contains(query.trim(), true) }
    }
    Column(Modifier.fillMaxSize().listInsets().imePadding().padding(start = Tokens.fib8, end = Tokens.fib8, top = Tokens.fib8)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton({ files.dialog = null }) { PixelIcon("close", "Cancel") }
            Column(Modifier.weight(1f)) {
                Text("Move " + entry.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = styles.uiSection)
                Text(selected?.ifEmpty { folder.name } ?: "Choose a folder", style = styles.caption, maxLines = 1)
            }
            ConfirmButton("Confirm move", enabled = selected != null && !files.busy) {
                selected?.let { files.relocate(entry, parent = it) }
            }
        }
        move.error?.let { FileError(it) }
        ListWithControls(Modifier.weight(1f).fillMaxWidth().padding(top = Tokens.fib8), controls = {
            val surface = if (colors.dark) colors.surfaceControl else colors.surface
            TextField(query, { query = it }, Modifier.fillMaxWidth().padding(bottom = Tokens.fib8), placeholder = { Text("Find a folder") },
                leadingIcon = { PixelIcon("search") }, singleLine = true,
                keyboardOptions = searchKeyboard, colors = findColors(surface), shape = androidx.compose.foundation.shape.CircleShape)
        }) { bottom ->
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = bottom)) {
                if (folder.name.contains(query.trim(), true)) item {
                    DestinationRow("", folder.name, entry.parent.isNotEmpty(), selected == "", false, false,
                        query.isNotBlank(), { select("") }, {})
                }
                items(visible, key = { it.path }) { row ->
                    val path = row.path
                    val enabled = path != entry.parent && path != entry.path && !path.startsWith(entry.path + "/")
                    DestinationRow(path, row.title, enabled, selected == path, path in expanded,
                        folder.children[path].orEmpty().any { it.folder }, query.isNotBlank(),
                        { select(path); expanded.add(path) },
                        { if (!expanded.remove(path)) expanded.add(path) })
                }
            }
        }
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
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib13), verticalAlignment = Alignment.CenterVertically) {
        PixelIcon(if (expanded && children) "folder-open" else "folder", tint = color)
        Column(Modifier.weight(1f)) {
            Text(name, color = color, style = styles.ui)
            if (searching && '/' in path) Text(path.substringBeforeLast('/'), style = styles.caption, color = colors.textMuted)
        }
        if (chosen) SelectionMark("Selected", colors.surface)
        if (!searching && children) IconButton(toggle) {
            PixelIcon(if (expanded) "chevron-down" else "chevron-right", "Toggle " + name, small = true)
        }
    }
}
