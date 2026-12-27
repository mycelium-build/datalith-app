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
    val expanded = folder.ui.expanded.toSet()
    val rows = remember(expanded, folder.entries) { folder.rows(expanded) }
    Column(Modifier.fillMaxSize().safeDrawingPadding().padding(horizontal = Tokens.fib8)) {
        var settings by remember { mutableStateOf(false) }
        PanelTitle("Files")
        if (settings) Settings { settings = false }
        LazyColumn(Modifier.weight(1f), state = folder.ui.treeScroll) {
            items(rows, key = { it.path }) { entry ->
                val isOpen = entry.path in expanded
                var menu by remember { mutableStateOf(false) }
                Box {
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
