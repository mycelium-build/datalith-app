package build.mycelium.datalith.native.ui.base

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.ui.graph.*
import build.mycelium.datalith.native.ui.note.DocumentCaption
import build.mycelium.datalith.native.ui.note.Title
import build.mycelium.datalith.native.workspace.*
import uniffi.datalith_android_ffi.*

@Composable
internal fun Base(
    s: WorkspaceState,
    vm: Workspace,
    list: LazyListState,
    tableBounds: (Rect?) -> Unit,
    editing: (CellEditor?) -> Unit,
    board: KanbanInteraction,
    graph: GraphControls,
    wide: Boolean,
) {
    val doc = s.document ?: return
    val base = doc.base ?: return
    if (s.editor != null) {
        DefinitionEditor(doc.path, s.editor, vm)
        return
    }
    val page = base.page
    val layout = base.selected?.layout
    if (layout == BaseLayout.GRAPH) {
        Column(Modifier.fillMaxSize()) {
            BaseHeader(doc.path, s.readOnly, base.selected, vm)
            if (base.error != null) {
                val context = androidx.compose.ui.platform.LocalContext.current
                LaunchedEffect(base.error) {
                    android.widget.Toast.makeText(
                            context,
                            base.error,
                            android.widget.Toast.LENGTH_SHORT,
                        )
                        .show()
                }
            } else if (base.graph != null) {
                graph.savedViews.SaveableStateProvider(
                    arrayListOf(s.vault?.uri.orEmpty(), doc.path, base.selected.name)
                ) {
                    BaseGraph(base.graph, graph, vm::openBaseRow) {
                        vm.showError(it, "Couldn’t lay out this graph")
                    }
                }
            }
        }
        return
    }
    if (layout == BaseLayout.KANBAN && page != null) {
        Kanban(s, vm, board, page, wide) { BaseHeader(doc.path, s.readOnly, base.selected, vm) }
        return
    }
    val scroll = rememberScrollState()
    val editor = rememberCellEditor(doc.path, vm)
    val canEdit = !s.readOnly
    val scheme = colors
    val fontScale = LocalDensity.current.fontScale
    val density = LocalDensity.current
    val measure = rememberTextMeasurer()
    val readingFont = fonts.reading
    val widths =
        remember(base.widthSamples, measure, density, readingFont) {
            base.widthSamples.map { longest ->
                with(density) {
                    (measure
                            .measure(
                                longest,
                                TextStyle(fontSize = 15.sp, fontFamily = readingFont),
                                maxLines = 1,
                            )
                            .size
                            .width
                            .toDp() + 24.dp)
                        .coerceIn(96.dp, 280.dp)
                }
            }
        }
    DisposableEffect(layout) {
        onDispose {
            tableBounds(null)
            editing(null)
        }
    }
    SideEffect { editing(editor.takeIf { it.draft != null }) }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = maxWidth
        val sticky = minOf(width * .4f, 180.dp)
        val columns =
            if (fontScale >= 1.5f) 1
            else if (width < 600.dp) 2 else maxOf(2, ((width - 20.dp) / 240.dp).toInt())
        LazyColumn(
            state = list,
            modifier =
                Modifier.fillMaxSize()
                    .then(
                        if (layout == BaseLayout.TABLE && page != null)
                            Modifier.scrollable(
                                scroll,
                                Orientation.Horizontal,
                                reverseDirection = true,
                            )
                        else Modifier
                    ),
        ) {
            item("header") { BaseHeader(doc.path, s.readOnly, base.selected, vm) }
            if (base.error != null)
                item {
                    Column(
                        Modifier.fillMaxWidth().padding(16.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text("Can't read this Base", color = scheme.fg)
                        Text(
                            base.error,
                            fontFamily = fonts.code,
                            fontSize = 13.sp,
                            color = scheme.muted,
                        )
                        if (canEdit)
                            TextButton(onClick = { vm.startEdit(0) }) { Text("Edit definition") }
                    }
                }
            else if (page == null || page.groups.isEmpty()) item { Message("No matching files") }
            else {
                if (layout == BaseLayout.TABLE)
                    item("columns") {
                        TableLine(sticky, widths, scroll, 36.dp) { i ->
                            Text(
                                page.columns[i].label,
                                fontFamily = fonts.headings,
                                color = scheme.muted,
                                fontSize = 13.sp,
                            )
                        }
                    }
                if (layout != BaseLayout.TABLE && page.footer.isNotEmpty())
                    item { SummaryLine(page.footer) }
                page.groups.forEachIndexed { g, group ->
                    group.heading?.let { heading ->
                        item("group-$g") {
                            Text(
                                "$heading (${group.count})",
                                Modifier.fillMaxWidth()
                                    .background(scheme.fg.copy(alpha = .04f))
                                    .padding(horizontal = 12.dp, vertical = 7.dp),
                                color = scheme.muted,
                                fontFamily = fonts.headings,
                                fontSize = 14.sp,
                            )
                            if (layout == BaseLayout.TABLE)
                                AggregateBand(page, group.aggregates, sticky, widths)
                            else if (group.aggregates.isNotEmpty()) SummaryLine(group.aggregates)
                        }
                    }
                    when (layout) {
                        BaseLayout.CARDS -> {
                            val lines = group.rows.chunked(columns)
                            items(lines, key = { "cards-" + it.first().path }) { line ->
                                Row(
                                    Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    line.forEach { row ->
                                        Box(Modifier.weight(1f)) { BookCard(row, columns == 1, vm) }
                                    }
                                    repeat(columns - line.size) { Spacer(Modifier.weight(1f)) }
                                }
                            }
                        }
                        BaseLayout.LIST ->
                            itemsIndexed(group.rows, key = { _, row -> row.path }) { index, row ->
                                Column(
                                    Modifier.fillMaxWidth()
                                        .combinedClickable(
                                            onClick = {},
                                            onLongClick = { vm.baseRowActions(row.path) },
                                        )
                                        .padding(horizontal = 16.dp, vertical = 4.dp)
                                ) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Text(
                                            "${index + 1}. ",
                                            color = scheme.muted,
                                            fontSize = 16.sp,
                                        )
                                        Name(row, vm)
                                    }
                                    page.columns.drop(1).forEachIndexed { i, col ->
                                        Row(
                                            Modifier.fillMaxWidth().padding(start = 20.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Text(
                                                col.label,
                                                Modifier.widthIn(max = width * .35f)
                                                    .padding(end = 10.dp),
                                                color = scheme.muted,
                                                fontSize = 14.sp,
                                            )
                                            ValueCell(
                                                row,
                                                col,
                                                row.cells[i + 1],
                                                canEdit,
                                                editor,
                                                vm,
                                                14.sp,
                                            )
                                        }
                                    }
                                }
                            }
                        else ->
                            items(group.rows, key = { it.path }) { row ->
                                TableLine(
                                    sticky,
                                    widths,
                                    scroll,
                                    page.minimumRowDp.dp,
                                    onHold = { vm.baseRowActions(row.path) },
                                ) { i ->
                                    if (i == 0) Name(row, vm)
                                    else
                                        ValueCell(
                                            row,
                                            page.columns[i],
                                            row.cells[i],
                                            canEdit,
                                            editor,
                                            vm,
                                        )
                                }
                            }
                    }
                }
                if (layout == BaseLayout.TABLE)
                    item("footer") { AggregateBand(page, page.footer, sticky, widths) }
            }
        }
        // Sticky cells and group bands participate in the same pan as the table body.
        if (layout == BaseLayout.TABLE && page != null) {
            Spacer(Modifier.fillMaxSize().onGloballyPositioned { tableBounds(it.boundsInRoot()) })
        }
    }
    editor.Dialogs()
}

@Composable
private fun BaseHeader(path: String, readOnly: Boolean, selected: BaseViewInfo?, vm: Workspace) {
    DocumentCaption(path, readOnly)
    Title(path.substringAfterLast('/'))
    selected?.let { view ->
        Row(
            Modifier.clickable { vm.sheet(Sheet.BaseViews) }
                .heightIn(min = 48.dp)
                .padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                view.name,
                color = colors.accent,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
            )
            Glyph(R.drawable.chevron_down, "Choose view", colors.accent)
        }
    }
}

@Composable
private fun TableLine(
    sticky: Dp,
    widths: List<Dp>,
    scroll: ScrollState,
    minimum: Dp,
    onHold: (() -> Unit)? = null,
    cell: @Composable (Int) -> Unit,
) {
    val action =
        if (onHold == null) Modifier
        else Modifier.combinedClickable(onClick = {}, onLongClick = onHold)
    Row(
        Modifier.fillMaxWidth().then(action).heightIn(min = minimum),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (widths.isNotEmpty())
            Box(Modifier.width(sticky).padding(horizontal = 8.dp, vertical = 4.dp)) { cell(0) }
        Row(
            Modifier.weight(1f).horizontalScroll(scroll),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (i in 1 until widths.size) Box(
                Modifier.width(widths[i]).padding(horizontal = 8.dp, vertical = 4.dp)
            ) {
                cell(i)
            }
        }
    }
    HorizontalDivider(thickness = .5.dp, color = colors.hairline)
}

@Composable
private fun Name(row: ViewRow, vm: Workspace) {
    Text(
        row.name(),
        Modifier.combinedClickable(
                onClick = { vm.openBaseRow(row.path) },
                onLongClick = { vm.baseRowActions(row.path) },
            )
            .padding(vertical = 5.dp),
        color = colors.accent,
        fontFamily = fonts.reading,
        fontSize = 16.sp,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
}

internal fun ViewRow.name() =
    cells.firstOrNull()?.text?.takeIf(String::isNotBlank)
        ?: path.substringAfterLast('/').substringBeforeLast('.')

@Composable
internal fun Message(message: String) {
    Box(
        Modifier.fillMaxWidth().heightIn(min = 160.dp).padding(16.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(message, color = colors.muted)
    }
}

@Composable
private fun AggregateBand(
    page: BasePage,
    aggregates: List<BaseAggregate>,
    sticky: Dp,
    widths: List<Dp>,
) {
    val slots = page.columns.map { col -> aggregates.find { it.key == col.key } }
    val last = slots.indexOfLast { it != null }
    if (last < 0) return
    val bandWidths = listOf(sticky) + widths.drop(1)
    BoxWithConstraints(
        Modifier.fillMaxWidth().background(colors.fg.copy(alpha = .04f)).padding(vertical = 6.dp)
    ) {
        if (bandWidths.take(last + 1).fold(0.dp) { total, w -> total + w } <= maxWidth) {
            Row {
                for (i in 0..last) Box(Modifier.width(bandWidths[i]).padding(horizontal = 8.dp)) {
                    slots[i]?.let { AggregateValue(it) }
                }
            }
        } else {
            // Keep off-screen column summaries readable in a stationary band on phones.
            val shown = slots.filterNotNull()
            val perLine = minOf(shown.size, (maxWidth / 136.dp).toInt().coerceAtLeast(1))
            Column {
                for (line in shown.chunked(perLine)) Row {
                    for (value in line) Box(
                        Modifier.width(this@BoxWithConstraints.maxWidth / perLine)
                            .padding(horizontal = 12.dp)
                    ) {
                        AggregateValue(value)
                    }
                }
            }
        }
    }
}

@Composable
private fun AggregateValue(value: BaseAggregate) {
    Column {
        Text(value.operation, fontSize = 12.sp, color = colors.muted)
        Text(value.value, fontSize = 14.sp, color = colors.fg)
    }
}

@Composable
internal fun SummaryLine(values: List<BaseAggregate>) {
    Text(
        values.joinToString(" · ") { "${it.label} ${it.operation}: ${it.value}" },
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
        color = colors.muted,
        fontSize = 14.sp,
    )
}

@Composable
private fun BookCard(row: ViewRow, compact: Boolean, vm: Workspace) {
    val card =
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(6.dp))
            .combinedClickable(
                onClick = { vm.openBaseRow(row.path) },
                onLongClick = { vm.baseRowActions(row.path) },
            )
    val detail: @Composable () -> Unit = {
        Column(Modifier.padding(6.dp)) {
            Text(
                row.name(),
                fontFamily = fonts.headings,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                color = colors.fg,
                fontSize = 16.sp,
            )
            row.cells.getOrNull(1)?.let {
                Text(
                    it.text,
                    fontFamily = fonts.reading,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    color = colors.muted,
                    fontSize = 14.sp,
                )
            }
        }
    }
    if (compact)
        Row(card, verticalAlignment = Alignment.CenterVertically) {
            Cover(row.cover, Modifier.width(64.dp), vm)
            detail()
        }
    else
        Column(card) {
            Cover(row.cover, Modifier.fillMaxWidth(), vm)
            detail()
        }
}

@Composable
internal fun coverBitmap(path: String?, vm: Workspace): android.graphics.Bitmap? =
    key(path) {
        produceState<android.graphics.Bitmap?>(null) {
                value = path?.let { runCatching { vm.cover(it) }.getOrNull() }
            }
            .value
    }

@Composable
private fun Cover(path: String?, modifier: Modifier, vm: Workspace) =
    CoverImage(coverBitmap(path, vm), modifier)

@Composable
internal fun CoverImage(cover: android.graphics.Bitmap?, modifier: Modifier) {
    Box(
        modifier
            .aspectRatio(1.5f)
            .clip(RoundedCornerShape(6.dp))
            .background(colors.fg.copy(alpha = .06f)),
        contentAlignment = Alignment.Center,
    ) {
        if (cover == null)
            Icon(
                androidx.compose.ui.res.painterResource(R.drawable.note),
                null,
                Modifier.size(24.dp),
                colors.faint,
            )
        else
            Image(
                cover.asImageBitmap(),
                null,
                Modifier.fillMaxSize(),
                contentScale = ContentScale.Crop,
            )
    }
}
