@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.snapping.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.font.FontWeight

@Composable
fun Records(actions: BaseActions, sections: List<Section>, options: BaseOptions, scroll: LazyListState) {
    val data = actions.data
    val table = data.view.kind == BaseKind.TABLE
    val horizontal = rememberScrollState(options.horizontal)
    DisposableEffect(horizontal) { onDispose { options.horizontal = horizontal.value } }
    val edit = actions.writer.cell
    if (edit != null) {
        val verticalDrag by scroll.interactionSource.collectIsDraggedAsState()
        val horizontalDrag by horizontal.interactionSource.collectIsDraggedAsState()
        LaunchedEffect(verticalDrag, horizontalDrag) {
            if ((verticalDrag || horizontalDrag) && edit.issue == null) actions.writer.finishCell()
        }
        RestoreCellOnError(edit, scroll, horizontal)
    }
    val cols = data.names.indices.filter { it !in options.hidden && it != data.first }
    if (table) TableLine(actions, null, cols, horizontal)
    if (sections.none { it.rows.isNotEmpty() }) NoRecords()
    val summaries = summaryColumns(actions.data)
    LazyColumn(Modifier.fillMaxSize(), state = scroll, contentPadding = PaddingValues(bottom = pageBottom())) {
        sections.forEach { section ->
            if (section.name.isNotEmpty()) item { GroupRow(section, options, summaries) }
            if (section.name !in options.collapsed) itemsIndexed(section.rows) { index, row ->
                if (table) TableLine(actions, row, cols, horizontal)
                else NumberedRow(actions, row, cols, index)
                HorizontalDivider(color = colors.hairline)
            }
        }
        if (options.group == -1 && data.groups.isEmpty() && data.info.summaries.isNotEmpty() && sections.sumOf { it.rows.size } == data.rows.size)
            item { SummaryRow(data.info.summaries, summaries) }
    }
}

@Composable
private fun GroupRow(section: Section, options: BaseOptions, summaries: List<SummaryColumn>) {
    val folded = section.name in options.collapsed
    Column(Modifier.fillMaxWidth().background(colors.surfaceControl).clickable {
        if (folded) options.collapsed.remove(section.name) else options.collapsed.add(section.name)
    }.padding(horizontal = Tokens.marginAndroid, vertical = Tokens.fib8)) {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
            PixelIcon(if (folded) "chevron-right" else "chevron-down", small = true)
            Text(section.name, style = styles.uiStrong)
            Text(section.rows.size.toString(), color = colors.textMuted, style = styles.caption)
        }
        if (!folded && section.summaries.isNotEmpty()) SummaryRow(section.summaries, summaries)
    }
}

private data class SummaryColumn(val source: String, val title: String, val label: String, val width: Dp)

internal fun summaryOperation(title: String): String = when (title.lowercase()) {
    "average", "mean", "roundedaverage" -> "x̄"
    "sum" -> "Σ"
    "median" -> "x̃"
    "stddev" -> "σ"
    "range", "daterange" -> "Δ"
    "unique", "distinct" -> "≠"
    "max", "min" -> title.lowercase()
    else -> title
}

@Composable
private fun summaryColumns(data: BaseData): List<SummaryColumn> {
    val measure = rememberTextMeasurer()
    val density = LocalDensity.current
    val style = styles.uiSecondary
    val valueStyle = styles.uiStrong.copy(fontFeatureSettings = "tnum")
    return remember(data, measure, density, style, valueStyle) {
        val values = data.info.summaries + data.groups.flatMap { it.summaries }
        val operationStyle = style.copy(fontWeight = FontWeight.SemiBold)
        values.groupBy { it.source }.map { (source, items) ->
            val first = items.first()
            val operation = measure.measure(summaryOperation(first.title), operationStyle).size.width
            val property = measure.measure(first.label, style).size.width
            val widest = (items.map { it.text } + "–").distinct().maxOf { measure.measure(it, valueStyle).size.width }
            val width = with(density) { maxOf((operation + property).toDp() + Tokens.fib5, widest.toDp()) }
            SummaryColumn(source, first.title, first.label, width)
        }
    }
}

@Composable
private fun SummaryRow(summary: List<BaseSummary>, columns: List<SummaryColumn>) {
    val values = remember(summary) { summary.associate { it.source to it.text } }
    FlowRow(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib13, vertical = Tokens.fib8),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib21), verticalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        columns.forEach { column ->
            Column(Modifier.widthIn(min = column.width)) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(Tokens.fib5)) {
                    Text(summaryOperation(column.title), Modifier.clearAndSetSemantics { contentDescription = column.title },
                        style = styles.uiSecondary, fontWeight = FontWeight.SemiBold, color = colors.textSelected)
                    Text(column.label, style = styles.uiSecondary, color = colors.textMuted)
                }
                Text(values[column.source].orEmpty().ifEmpty { "–" }, Modifier.horizontalScroll(rememberScrollState()),
                    style = styles.uiStrong.copy(fontFeatureSettings = "tnum"), color = colors.text)
            }
        }
    }
}

@Composable
private fun TableLine(actions: BaseActions, row: BaseRecord?, columns: List<Int>, horizontal: ScrollState) {
    val first = actions.data.first
    if (actions.data.names.isEmpty()) return
    val available = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() }
    val width = if (columns.size == 2) ((available - 1.dp) / 3).coerceIn(120.dp, 144.dp) else 144.dp
    @Composable fun field(i: Int) {
        Box(Modifier.width(width).heightIn(min = Tokens.rowAndroid), contentAlignment = Alignment.CenterStart) {
            if (row == null) Text(actions.data.names[i], Modifier.padding(horizontal = Tokens.fib13),
                color = colors.textMuted, style = styles.uiSecondary)
            else Cell(actions, row, i)
        }
    }
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), verticalAlignment = Alignment.CenterVertically) {
        field(first)
        VerticalDivider(color = colors.hairline)
        Row(Modifier.weight(1f).horizontalScroll(horizontal), verticalAlignment = Alignment.CenterVertically) {
            columns.forEach { field(it) }
        }
    }
    if (row == null) HorizontalDivider(color = colors.hairline)
}

@Composable
private fun NumberedRow(actions: BaseActions, row: BaseRecord, columns: List<Int>, index: Int) {
    Row(Modifier.fillMaxWidth().clickable { actions.open(row.path) }.padding(Tokens.fib13)) {
        Text(if (actions.data.info.markers == "bullets") "•" else "${index + 1}.",
            Modifier.alignByBaseline(), color = colors.textMuted)
        Column(Modifier.alignByBaseline()) {
            Text(row.cells[actions.data.first].text, Modifier.padding(horizontal = Tokens.fib13, vertical = Tokens.fib8),
                style = styles.uiStrong)
            columns.forEach { index ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(actions.data.names[index], Modifier.width(110.dp).padding(start = Tokens.fib13),
                        style = styles.uiSecondary, color = colors.textMuted)
                    Text(row.cells[index].text.ifEmpty { "–" }, Modifier.padding(horizontal = Tokens.fib13),
                        style = styles.uiSecondary, color = colors.textMuted)
                }
            }
        }
    }
}

@Composable
private fun Cell(actions: BaseActions, row: BaseRecord, index: Int) {
    val cell = row.cells[index]
    val uri = LocalUriHandler.current
    val selected = actions.selected
    if (selected?.row?.path == row.path && selected.column == index) {
        actions.writer.cell?.let { CellEditor(actions.writer, it) }
        return
    }
    val modifier = Modifier.fillMaxWidth().combinedClickable(
        onClick = {
            actions.cell(row, index)
        },
        onLongClick = { if (cell.editable) actions.cell(row, index) else actions.open(row.path) },
    ).padding(horizontal = Tokens.fib13, vertical = Tokens.fib8)
    if (cell.links.isEmpty() || index == actions.data.first || (actions.writable && cell.editable)) {
        Text(cell.text.ifEmpty { "–" }, modifier, style = styles.uiSecondary,
            color = if (index == actions.data.first) colors.text else colors.textMuted)
    }
    else FlowRow(modifier) {
        cell.links.forEach { link ->
            Text(link.label, Modifier.clickable {
                when (val target = link.destination) {
                    is Destination.Local -> actions.open(target.path)
                    is Destination.External -> runCatching { uri.openUri(target.url) }
                        .onFailure { actions.commands.notifyUser("Link unavailable.") }
                    else -> actions.commands.notifyUser("Link unavailable.")
                }
            }.padding(end = Tokens.fib5), style = styles.uiSecondary, color = colors.textLink)
        }
    }
}

@Composable
fun CardGrid(actions: BaseActions, sections: List<Section>, options: BaseOptions, scroll: LazyListState) {
    val summaries = summaryColumns(actions.data)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val columns = gridColumns(maxWidth - Tokens.fib13 * 2)
        LazyColumn(Modifier.fillMaxSize(), state = scroll,
            contentPadding = PaddingValues(start = Tokens.fib13, end = Tokens.fib13, bottom = pageBottom()),
            verticalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
            sections.forEach { section ->
                if (section.name.isNotEmpty()) item { GroupRow(section, options, summaries) }
                if (section.name !in options.collapsed) items(section.rows.chunked(columns)) { group ->
                    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
                        group.forEach { row ->
                            Box(Modifier.weight(1f)) { RecordCard(actions, row, options) }
                        }
                        repeat(columns - group.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
    }
}

internal fun boardColumnWidth(width: Dp) = if (width >= 600.dp) 281.dp else width * .78f

@Composable
fun Board(actions: BaseActions, sections: List<Section>, options: BaseOptions, scroll: LazyListState) {
    val drag = remember(scroll) { BoardDrag(scroll) }
    val moved = remember(actions) { options.movedPath }
    LaunchedEffect(actions) {
        if (moved == null) return@LaunchedEffect
        val index = sections.indexOfFirst { section -> section.rows.any { it.path == moved } }
        if (index >= 0) {
            drag.retarget(index)
            scroll.scrollToItem(index)
        }
    }
    BoxWithConstraints(with(drag) { Modifier.fillMaxSize().draggableBoard(actions) }) {
        val width = boardColumnWidth(maxWidth)
        LazyRow(Modifier.fillMaxSize(), state = scroll,
            flingBehavior = rememberSnapFlingBehavior(scroll, SnapPosition.Start),
            contentPadding = PaddingValues(horizontal = Tokens.fib13),
            horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
            itemsIndexed(sections) { index, section ->
                BoardColumn(actions, section, options, drag, index == drag.target, width)
            }
        }
        drag.FloatingCard(actions, options)
    }
}

@Composable
private fun BoardColumn(actions: BaseActions, section: Section, options: BaseOptions, drag: BoardDrag, target: Boolean, width: Dp) {
    val rows = section.rows
    val column = section.board?.toUInt()
    val board = remember(actions, column) { column?.let { actions.data.request.boardColumn(it) } }
    val tint = if (target) Modifier.background(colors.tintSoft).border(Tokens.focusWidth, colors.accent)
        else Modifier.background(colors.surfaceSidebar)
    val scroll = remember(options, section.name) {
        val saved = options.columnPositions[section.name]
        LazyListState(saved?.first ?: 0, saved?.second ?: 0)
    }
    DisposableEffect(scroll) {
        onDispose { options.columnPositions[section.name] = scroll.firstVisibleItemIndex to scroll.firstVisibleItemScrollOffset }
    }
    LaunchedEffect(actions, section.name) {
        val path = options.movedPath ?: return@LaunchedEffect
        val index = rows.indexOfFirst { it.path == path }
        if (index >= 0) {
            val info = scroll.layoutInfo
            val visible = info.visibleItemsInfo.any { it.index == index && it.offset >= 0 && it.offset + it.size <= info.viewportEndOffset - info.afterContentPadding }
            if (!visible) scroll.scrollToItem(index, -info.viewportSize.height / 3)
            options.movedPath = null
        }
    }
    val find = LocalFind.current
    Column(Modifier.width(width).fillMaxHeight().then(tint).pointerInput(scroll, find) {
        awaitEachGesture {
            awaitFirstDown(false, PointerEventPass.Initial)
            find.insideColumn()
        }
    }) {
        Row(Modifier.padding(Tokens.fib13), horizontalArrangement = Arrangement.spacedBy(Tokens.fib8),
            verticalAlignment = Alignment.CenterVertically) {
            Text(section.name, Modifier.weight(1f, fill = false), style = styles.uiStrong)
            Text(rows.size.toString(), style = styles.caption, color = colors.textMuted)
        }
        ListWithControls(Modifier.weight(1f).fillMaxWidth(), controlsColor = colors.surfaceSidebar, controls = {
            if (column != null && board != null && board.createReason == null && actions.writable) {
                NewCardButton(!actions.writer.busy) { actions.writer.newCard(actions, column) }
            }
            Spacer(Modifier.height(barClearance))
        }) { bottom -> BoardRows(actions, section, options, drag, target, scroll, bottom) }
    }
}

@Composable
private fun NewCardButton(enabled: Boolean, create: () -> Unit) {
    Row(Modifier.fillMaxWidth()
        .clickable(enabled = enabled, role = androidx.compose.ui.semantics.Role.Button, onClick = create)
        .heightIn(min = Tokens.rowAndroid).padding(horizontal = Tokens.fib13),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        PixelIcon("plus", small = true)
        Text("New", style = MaterialTheme.typography.labelLarge)
    }
}

@Composable
private fun RecordCard(actions: BaseActions, row: BaseRecord, options: BaseOptions, drag: BoardDrag? = null, current: Int? = null) {
    val data = actions.data
    var menu by remember(row.path) { mutableStateOf(false) }
    val destinations = remember(data, row, drag) {
        if (drag == null || !actions.writable || current == null) emptySet()
        else data.groups.indices.filter { data.request.moveCardError(row.index, it.toUInt()) == null }
            .toSet()
    }
    val modifier = drag?.run { Modifier.draggableCard(row, destinations) { menu = true } } ?: Modifier
    Box {
        CardBody(actions, row, options, modifier.cardPress().clickable { actions.open(row.path) })
        if (menu) MoveCard(actions, row, current, destinations) { menu = false }
    }
}

@Composable
fun CardBody(actions: BaseActions, row: BaseRecord, options: BaseOptions, modifier: Modifier) {
    val data = actions.data
    Card(modifier = modifier, shape = RectangleShape,
        border = BorderStroke(Tokens.borderWidth, colors.hairline),
        colors = CardDefaults.cardColors(containerColor = colors.surface, contentColor = colors.text)) {
        row.image?.let { source ->
            VisibleImage(actions.commands.folder, source, cover = true) { bitmap, path ->
                Cover(actions, bitmap, path, row.path)
            }
        }
        Column(Modifier.fillMaxWidth().padding(Tokens.fib13)) {
            Text(row.cells.getOrNull(data.first)?.text.orEmpty().ifEmpty { row.path.substringAfterLast('/') },
                style = styles.uiStrong, maxLines = 3, overflow = TextOverflow.Ellipsis)
            row.cells.forEachIndexed { index, cell ->
                if (index != data.first && index !in options.hidden && cell.text.isNotBlank())
                    Text(cell.text, Modifier.padding(vertical = Tokens.fib3),
                        color = colors.textMuted, style = styles.uiSecondary)
            }
        }
    }
}

@Composable
private fun MoveCard(actions: BaseActions, row: BaseRecord, current: Int?, destinations: Set<Int>, close: () -> Unit) {
    AppMenu(true, close) {
        MenuRow("Open", "note") { close(); actions.open(row.path) }
        HorizontalDivider()
        actions.data.groups.forEachIndexed { index, group ->
            DropdownMenuItem({ Text(group.label.ifBlank { "None" }) }, {
                close()
                if (index != current) actions.move(row, index)
            }, enabled = !actions.writer.busy && (index == current || index in destinations),
                trailingIcon = { if (index == current) SelectionMark("Current column") })
        }
    }
}

@Composable
private fun Cover(actions: BaseActions, bitmap: ImageBitmap, path: String, note: String) {
    val layout = actions.data.layout
    val modifier = Modifier.fillMaxWidth().aspectRatio(layout?.aspectRatio?.takeIf { it > 0 } ?: 1.4f)
    val scale = if (layout?.contain == true) ContentScale.Fit else ContentScale.Crop
    if (actions.data.view.kind == BaseKind.CARDS) {
        PhotoThumbnail(bitmap, path, modifier, scale) { actions.open(note) }
    } else {
        Image(bitmap, path, modifier, contentScale = scale)
    }
}

@Composable
private fun RestoreCellOnError(edit: CellDraft, scroll: LazyListState, horizontal: ScrollState) {
    val position = remember(edit) { Triple(scroll.firstVisibleItemIndex, scroll.firstVisibleItemScrollOffset, horizontal.value) }
    if (edit.issue != null) {
        LaunchedEffect(edit.issue, scroll.isScrollInProgress, horizontal.isScrollInProgress) {
            if (!scroll.isScrollInProgress && !horizontal.isScrollInProgress) {
                scroll.scrollToItem(position.first, position.second)
                horizontal.scrollTo(position.third)
            }
        }
    }
}

@Composable
private fun BoardRows(actions: BaseActions, section: Section, options: BaseOptions,
    drag: BoardDrag, target: Boolean, scroll: LazyListState, bottom: Dp) {
    val rows = section.rows
    val index = if (target) drag.slotIndex(rows, actions.data, options) else -1
    val path = drag.movingPath
    val display = remember(rows, index, path) {
        if (index < 0 || rows.getOrNull(index)?.path == path) rows
        else rows.toMutableList<BaseRecord?>().apply { add(index, null) }
    }
    val motion = MaterialTheme.motionScheme
    LazyColumn(Modifier.fillMaxSize(), state = scroll, contentPadding = PaddingValues(start = Tokens.fib13, end = Tokens.fib13, bottom = bottom),
        verticalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
        items(display, key = { it?.path ?: path.orEmpty() }) { row ->
            val modifier = Modifier.animateItem(placementSpec = motion.fastSpatialSpec())
            if (row == null) drag.Slot(modifier)
            else {
                val position = if (target && row.path == path) with(drag) { modifier.landingSlot() } else modifier
                Box(position) { RecordCard(actions, row, options, drag, section.board) }
            }
        }
    }
}
