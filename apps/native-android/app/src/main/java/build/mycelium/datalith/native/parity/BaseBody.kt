package build.mycelium.datalith.native.parity

import build.mycelium.datalith.core.ShortcutId
import build.mycelium.datalith.native.shell.matches
import android.graphics.Bitmap
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.BaseBody
import build.mycelium.datalith.core.BaseCellEditor
import build.mycelium.datalith.core.BaseGrid
import build.mycelium.datalith.core.BaseRowView
import build.mycelium.datalith.core.BaseSummaryView
import build.mycelium.datalith.core.BaseView
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.pixel
import kotlinx.coroutines.launch

// The registry of BaseBody (architecture §12.7): how each body of a Base view is drawn. The core
// holds the rows, cells, groups and summaries; a tap, a long press and a typed cell go back to it.
// A new body fails this build until it is drawn here.

/** A Base: its caption and title, the view shown with Views beside it, then the view. */
@Composable
internal fun BaseScreen(
    view: DocumentView,
    base: BaseView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
    modifier: Modifier,
) {
    Column(modifier.fillMaxSize().padding(bottom = frame.bottom)) {
        DocumentCaption(view)
        Text(
            view.title,
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp).semantics { heading() },
            fontFamily = pixel,
            fontSize = 20.sp,
            color = colors.fg,
        )
        val views = base.header.items.firstOrNull()
        Row(
            Modifier.fillMaxWidth()
                .heightIn(min = 48.dp)
                .then(
                    if (views == null) Modifier
                    else
                        Modifier.clickable(enabled = views.enabled, onClickLabel = views.label) {
                            dispatch(Action.Command(views.command))
                        }
                )
                .padding(start = 16.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                base.view.orEmpty(),
                Modifier.testTag("base.view"),
                color = colors.accent,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
            )
            SurfaceHost(base.header, dispatch, hold = null)
        }
        HorizontalDivider(thickness = .5.dp, color = colors.hairline)
        Box(Modifier.weight(1f).fillMaxWidth()) { BaseBodyHost(base, frame, dispatch) }
    }
}

@Composable
private fun BaseBodyHost(base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit) {
    when (val body = base.body) {
        is BaseBody.Loading -> Message(body.text)
        is BaseBody.Error ->
            Column(
                Modifier.fillMaxWidth().padding(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(body.title, color = colors.fg)
                Text(body.message, fontFamily = fonts.code, fontSize = 13.sp, color = colors.muted)
            }
        is BaseBody.Empty -> Message(body.text)
        is BaseBody.Table -> Table(body.grid, base, frame, dispatch)
        is BaseBody.List -> Lines(body.grid, body.separator, body.indent, base, frame, dispatch)
        is BaseBody.Cards -> Cards(body.grid, base, frame, dispatch)
        is BaseBody.Kanban -> Board(body.grid, base, frame, dispatch)
        is BaseBody.Graph -> frame.graph(body.session)
    }
}

@Composable
private fun Message(text: String) {
    Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.TopCenter) {
        Text(text, color = colors.muted, fontFamily = pixel, fontSize = 15.sp)
    }
}

/** A row's long press: the file's sheet, or a card's (the core's). */
private fun rowActions(base: BaseView, path: String, dispatch: (Action) -> Unit): SemanticsPropertyReceiver.() -> Unit = {
    customActions =
        listOf(
            CustomAccessibilityAction(base.labels.rowActions) {
                dispatch(Action.BaseRowLongPressed(path))
                true
            }
        )
}

/** A row's title: a tap opens its file as a followed link. */
@Composable
private fun Title(row: BaseRowView, dispatch: (Action) -> Unit, modifier: Modifier = Modifier) {
    Text(
        row.title,
        modifier
            .testTag("base.title.${row.path}")
            .clickable(role = Role.Button) { dispatch(Action.BaseRowOpened(row.path)) }
            .padding(vertical = 10.dp),
        color = colors.accent,
        fontFamily = fonts.reading,
        fontSize = 16.sp,
    )
}

/** A cell: its text, a tap edits it in place when it is editable; the field when it is edited. */
@Composable
private fun Cell(
    row: BaseRowView,
    column: String,
    index: Int,
    editor: BaseCellEditor?,
    dispatch: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    val cell = row.cells.getOrNull(index) ?: return
    if (editor != null && editor.row == row.path && editor.column == column) {
        CellField(editor, dispatch, modifier)
        return
    }
    Text(
        cell.text,
        modifier
            .testTag("base.cell.$column.${row.path}")
            .heightIn(min = 44.dp)
            .then(
                if (cell.editable)
                    Modifier.clickable(role = Role.Button) {
                        dispatch(Action.BaseCellTapped(row.path, column))
                    }
                else Modifier
            )
            .semantics { contentDescription = cell.label }
            .padding(vertical = 10.dp),
        color = colors.fg,
        fontFamily = fonts.reading,
        fontSize = 15.sp,
    )
}

/**
 * The cell in editing: its field takes the keyboard; Return or leaving the field commits the text,
 * Escape cancels; a refused value says why under it.
 */
@Composable
private fun CellField(editor: BaseCellEditor, dispatch: (Action) -> Unit, modifier: Modifier) {
    var value by
        remember(editor.row, editor.column) {
            mutableStateOf(TextFieldValue(editor.text, TextRange(editor.text.length)))
        }
    val focus = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    Column(modifier) {
        BasicTextField(
            value,
            { value = it },
            Modifier.testTag("base.cell_editor")
                .heightIn(min = 44.dp)
                .focusRequester(focus)
                .onFocusChanged {
                    if (focused && !it.isFocused) dispatch(Action.BaseCellCommitted(value.text))
                    focused = it.isFocused
                }
                .onPreviewKeyEvent { event ->
                    // Return and Escape: the core's cell keys (`Cell` scope).
                    val key = cellKeys.firstOrNull { it.matches(event.nativeKeyEvent) }
                    if (key != null && event.type == KeyEventType.KeyUp) {
                        if (key.id == ShortcutId.CELL_CANCEL) dispatch(Action.BaseCellCancelled)
                        else dispatch(Action.BaseCellCommitted(value.text))
                    }
                    key != null
                }
                .semantics { contentDescription = editor.label }
                .padding(vertical = 10.dp),
            singleLine = true,
            cursorBrush = SolidColor(colors.accent),
            textStyle = TextStyle(color = colors.fg, fontSize = 15.sp, fontFamily = fonts.reading),
            keyboardOptions =
                KeyboardOptions(
                    keyboardType = if (editor.numeric) KeyboardType.Decimal else KeyboardType.Text,
                    imeAction = ImeAction.Done,
                ),
            keyboardActions =
                KeyboardActions(onDone = { dispatch(Action.BaseCellCommitted(value.text)) }),
        )
        HorizontalDivider(thickness = 1.dp, color = if (editor.error != null) colors.danger else colors.accent)
        editor.error?.let { Text(it, color = colors.danger, fontSize = 12.sp) }
    }
    LaunchedEffect(editor.row, editor.column) { focus.requestFocus() }
}

/** Group headings and summaries, as a table, list and cards show them. */
@Composable
private fun GroupTitle(title: String) {
    Text(
        title,
        Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp)
            .semantics { heading() },
        fontFamily = fonts.headings,
        fontWeight = FontWeight.SemiBold,
        color = colors.muted,
        fontSize = 14.sp,
    )
}

@Composable
private fun Summaries(entries: List<BaseSummaryView>, heading: String?) {
    if (entries.isEmpty()) return
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 4.dp)
            .background(colors.hairline, RoundedCornerShape(6.dp))
            .padding(8.dp)
    ) {
        heading?.let { Text(it, color = colors.muted, fontWeight = FontWeight.SemiBold, fontSize = 13.sp) }
        for (entry in entries)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(entry.label, color = colors.muted, fontSize = 13.sp)
                Text(entry.title, color = colors.muted, fontSize = 13.sp)
                Text(entry.text, color = colors.fg, fontSize = 13.sp)
            }
    }
}

private val COLUMN = 148.dp

/** A table: the title column pinned at the start, the others scrolling together sideways. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Table(grid: BaseGrid, base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit) {
    val sideways = rememberScrollState()
    val title = grid.titleColumn?.toInt()
    val others = grid.columns.indices.filter { it != title }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val pinned = minOf(maxWidth * .4f, 180.dp)
        LazyColumn(
            Modifier.fillMaxSize().onGloballyPositioned { frame.tableBounds(-1, it.boundsInRoot()) },
            state = frame.baseList,
        ) {
            item("columns") {
                TableLine {
                    Text(
                        title?.let { grid.columns[it].label } ?: base.labels.name,
                        Modifier.width(pinned).padding(horizontal = 16.dp, vertical = 10.dp),
                        color = colors.muted,
                        fontFamily = fonts.headings,
                        fontSize = 13.sp,
                    )
                    Row(Modifier.horizontalScroll(sideways)) {
                        for (i in others)
                            Text(
                                grid.columns[i].label,
                                Modifier.width(COLUMN).padding(horizontal = 8.dp, vertical = 10.dp),
                                color = colors.muted,
                                fontFamily = fonts.headings,
                                fontSize = 13.sp,
                            )
                    }
                }
            }
            grid.groups.forEachIndexed { g, group ->
                group.title?.let { item("group-$g") { GroupTitle(it) } }
                if (group.summaries.isNotEmpty())
                    item("summary-$g") { Summaries(group.summaries, null) }
                items(group.rows, key = { "$g/${it.path}" }) { row ->
                    TableLine(
                        Modifier.testTag("base.row.${row.path}")
                            .combinedClickable(
                                onClick = {},
                                onLongClick = { dispatch(Action.BaseRowLongPressed(row.path)) },
                            )
                            .semantics(properties = rowActions(base, row.path, dispatch)),
                    ) {
                        Box(Modifier.width(pinned).padding(horizontal = 16.dp)) { Title(row, dispatch) }
                        Row(Modifier.horizontalScroll(sideways)) {
                            for (i in others)
                                Cell(
                                    row,
                                    grid.columns[i].key,
                                    i,
                                    base.cell,
                                    dispatch,
                                    Modifier.width(COLUMN).padding(horizontal = 8.dp),
                                )
                        }
                    }
                }
            }
            if (grid.footer.isNotEmpty()) item("footer") { Summaries(grid.footer, base.labels.summary) }
        }
    }
}

@Composable
private fun TableLine(
    modifier: Modifier = Modifier,
    content: @Composable RowScope.() -> Unit,
) {
    Column(modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically, content = content)
        HorizontalDivider(thickness = .5.dp, color = colors.hairline)
    }
}

/** A list: each row's marker and title, then its other columns, labelled. */
@OptIn(ExperimentalFoundationApi::class, ExperimentalLayoutApi::class)
@Composable
private fun Lines(
    grid: BaseGrid,
    separator: String,
    indent: Boolean,
    base: BaseView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
) {
    val title = grid.titleColumn?.toInt()
    val others = grid.columns.indices.filter { it != title }
    LazyColumn(Modifier.fillMaxSize(), state = frame.baseList) {
        if (grid.footer.isNotEmpty()) item("footer") { Summaries(grid.footer, base.labels.summary) }
        grid.groups.forEachIndexed { g, group ->
            group.title?.let { item("group-$g") { GroupTitle(it) } }
            if (group.summaries.isNotEmpty())
                item("summary-$g") { Summaries(group.summaries, base.labels.summary) }
            items(group.rows, key = { "$g/${it.path}" }) { row ->
                Column(
                    Modifier.fillMaxWidth()
                        .testTag("base.row.${row.path}")
                        .combinedClickable(
                            onClick = {},
                            onLongClick = { dispatch(Action.BaseRowLongPressed(row.path)) },
                        )
                        .semantics(properties = rowActions(base, row.path, dispatch))
                        .padding(horizontal = 16.dp, vertical = 4.dp)
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        row.marker?.let { Text(it, color = colors.muted, fontSize = 16.sp) }
                        Title(row, dispatch)
                    }
                    FlowRow(
                        Modifier.padding(start = if (indent) 20.dp else 0.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        itemVerticalAlignment = Alignment.CenterVertically,
                    ) {
                        others.forEachIndexed { n, i ->
                            if (n > 0) Text(separator, color = colors.muted, fontSize = 14.sp)
                            Text(grid.columns[i].label, color = colors.muted, fontSize = 14.sp)
                            Cell(row, grid.columns[i].key, i, base.cell, dispatch)
                        }
                    }
                }
                HorizontalDivider(thickness = .5.dp, color = colors.hairline)
            }
        }
    }
}

/** A card, of Cards and of a board alike (decision 11): its cover, its title and one muted line. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Card(row: BaseRowView, base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit, tag: String) {
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(6.dp))
            .background(colors.hairline)
            .testTag("$tag.${row.path}")
            .combinedClickable(
                onClick = { dispatch(Action.BaseRowOpened(row.path)) },
                onLongClick = { dispatch(Action.BaseRowLongPressed(row.path)) },
            )
            .semantics(mergeDescendants = true, properties = rowActions(base, row.path, dispatch))
    ) {
        row.cover?.let { Cover(it, frame) }
        Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(row.title, color = colors.fg, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            row.line?.let {
                Text(it, color = colors.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** A card's cover: a vault image or a web address, through the shell's loader. */
@Composable
private fun Cover(path: String, frame: DocumentFrame) {
    val pixels = with(LocalDensity.current) { 240.dp.roundToPx() }
    val bitmap by produceState<Bitmap?>(null, path) { value = frame.cover(path, pixels) }
    Box(Modifier.fillMaxWidth().aspectRatio(1.5f).background(colors.hairline)) {
        bitmap?.let {
            Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
    }
}

/** Cards, two to a line (one at the largest text). */
@Composable
private fun Cards(grid: BaseGrid, base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit) {
    val columns = if (LocalDensity.current.fontScale >= 1.5f) 1 else 2
    LazyColumn(Modifier.fillMaxSize(), state = frame.baseList) {
        if (grid.footer.isNotEmpty()) item("footer") { Summaries(grid.footer, base.labels.summary) }
        grid.groups.forEachIndexed { g, group ->
            group.title?.let { item("group-$g") { GroupTitle(it) } }
            val lines = group.rows.chunked(columns)
            items(lines, key = { "$g/${it.first().path}" }) { line ->
                Row(
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    for (row in line) Box(Modifier.weight(1f)) { Card(row, base, frame, dispatch, "base.card") }
                    repeat(columns - line.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

/**
 * A board: its columns as pages with their tabs, cards as in Cards. A tap opens a card; a long
 * press gives its sheet (Move to…, its file's actions). The page shown is the core's New card
 * column, and is kept with the visit.
 */
@Composable
private fun Board(grid: BaseGrid, base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit) {
    val groups = grid.groups
    val start =
        groups.indexOfFirst { it.key == grid.column }.takeIf { it >= 0 }
            ?: frame.viewport.page.coerceIn(0, maxOf(0, groups.size - 1))
    val pager = rememberPagerState(start) { groups.size }
    val scope = rememberCoroutineScope()
    // The column the core shows: a card moved there.
    LaunchedEffect(grid.column) {
        val index = groups.indexOfFirst { it.key == grid.column }
        if (index >= 0 && index != pager.currentPage) pager.animateScrollToPage(index)
    }
    LaunchedEffect(pager, groups.size) {
        snapshotFlow { pager.settledPage }
            .collect { page ->
                frame.viewport.page = page
                groups.getOrNull(page)?.let { dispatch(Action.KanbanColumnShown(it.key)) }
            }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
            groups.forEachIndexed { index, group ->
                val active = pager.currentPage == index
                Box(
                    Modifier.heightIn(min = 48.dp)
                        .testTag("kanban.tab.${group.heading.orEmpty()}")
                        .semantics { if (active) selected = true }
                        .clickable(role = Role.Tab) {
                            scope.launch { pager.animateScrollToPage(index) }
                        }
                        .padding(horizontal = 8.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        group.title ?: group.heading.orEmpty(),
                        color = if (active) colors.fg else colors.muted,
                        fontFamily = fonts.headings,
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 14.sp,
                    )
                }
            }
        }
        HorizontalDivider(thickness = .5.dp, color = colors.hairline)
        HorizontalPager(pager, Modifier.weight(1f).fillMaxWidth(), key = { groups[it].key }) { page ->
            val group = groups[page]
            LazyColumn(
                Modifier.fillMaxSize().testTag("kanban.column.${group.heading.orEmpty()}"),
                state = rememberLazyListState(),
                contentPadding = PaddingValues(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(group.rows, key = { it.path }) { row -> Card(row, base, frame, dispatch, "kanban.card") }
            }
        }
    }
}

/** A cell field's keys, from the core's table. */
private val cellKeys =
    build.mycelium.datalith.native.shell.Keys.scope(build.mycelium.datalith.core.ShortcutScope.CELL)
