package build.mycelium.datalith.native.parity

import build.mycelium.datalith.core.ShortcutId
import android.graphics.Bitmap
import android.os.SystemClock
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
import androidx.compose.ui.text.rememberTextMeasurer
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
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.unit.IntOffset
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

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

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Summaries(entries: List<BaseSummaryView>, heading: String?) {
    if (entries.isEmpty()) return
    // At a large text size the entries share one line that scrolls sideways, so the rows under
    // them stay on the first screen.
    val compact = LocalDensity.current.fontScale >= 1.5f
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 4.dp)
            .background(colors.hairline, RoundedCornerShape(6.dp))
            .then(if (compact) Modifier.testTag("base.summary") else Modifier)
            .padding(8.dp)
    ) {
        if (compact) {
            Row(
                Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                heading?.let {
                    Text(it, color = colors.muted, fontWeight = FontWeight.SemiBold, fontSize = 13.sp, softWrap = false)
                }
                for (entry in entries) Row(Modifier.semantics(mergeDescendants = true) {}) { SummaryEntry(entry) }
            }
            return@Column
        }
        heading?.let { Text(it, color = colors.muted, fontWeight = FontWeight.SemiBold, fontSize = 13.sp) }
        for (entry in entries) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) { SummaryEntry(entry) }
    }
}

/** A summary entry: the label, the summary's name and its value. */
@Composable
private fun SummaryEntry(entry: BaseSummaryView) {
    Text(entry.label, color = colors.muted, fontSize = 13.sp, softWrap = false)
    Spacer(Modifier.width(6.dp))
    Text(entry.title, color = colors.muted, fontSize = 13.sp, softWrap = false)
    Spacer(Modifier.width(6.dp))
    Text(entry.text, color = colors.fg, fontSize = 13.sp, softWrap = false)
}

private val COLUMN = 148.dp

/**
 * A column's label: it wraps between words; a word wider than the screen allows ends it in an
 * ellipsis, and TalkBack reads the whole label.
 */
@Composable
private fun ColumnLabel(text: String, key: String, width: Dp, fits: Boolean, horizontal: Dp) {
    Text(
        text,
        Modifier.width(width)
            .testTag("base.column.$key")
            .semantics { contentDescription = text }
            .padding(horizontal = horizontal, vertical = 10.dp),
        color = colors.muted,
        fontFamily = fonts.headings,
        fontSize = 13.sp,
        maxLines = if (fits) Int.MAX_VALUE else 1,
        overflow = if (fits) TextOverflow.Clip else TextOverflow.Ellipsis,
    )
}

/**
 * A table: the title column pinned at the start, the others scrolling together sideways. A column
 * grows to its label's longest word, so a label breaks only between words.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Table(grid: BaseGrid, base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit) {
    val sideways = rememberScrollState()
    val title = grid.titleColumn?.toInt()
    val others = grid.columns.indices.filter { it != title }
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val headings = fonts.headings
    /** A label's widest word, in the label's font. */
    fun word(label: String): Dp =
        label.split(' ').filter { it.isNotEmpty() }.maxOfOrNull {
            with(density) {
                measurer.measure(it, TextStyle(fontFamily = headings, fontSize = 13.sp), softWrap = false)
                    .size.width.toDp()
            }
        } ?: 0.dp
    val titleLabel = title?.let { grid.columns[it].label } ?: base.labels.name
    BoxWithConstraints(Modifier.fillMaxSize()) {
        // Each label's padding, and a point for rounding.
        val titleWord = word(titleLabel) + 34.dp
        val pinned = minOf(maxOf(minOf(maxWidth * .4f, 180.dp), titleWord), maxWidth / 2)
        val cap = maxOf(COLUMN, maxWidth - pinned)
        val words = others.associateWith { word(grid.columns[it].label) + 18.dp }
        val widths = words.mapValues { (_, w) -> minOf(maxOf(COLUMN, w), cap) }
        LazyColumn(
            Modifier.fillMaxSize().onGloballyPositioned { frame.tableBounds(-1, it.boundsInRoot()) },
            state = frame.baseList,
        ) {
            item("columns") {
                TableLine {
                    ColumnLabel(titleLabel, "title", pinned, titleWord <= pinned, 16.dp)
                    Row(Modifier.horizontalScroll(sideways)) {
                        for (i in others)
                            ColumnLabel(
                                grid.columns[i].label,
                                grid.columns[i].key,
                                widths.getValue(i),
                                words.getValue(i) <= cap,
                                8.dp,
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
                                    Modifier.width(widths.getValue(i)).padding(horizontal = 8.dp),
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
private fun Card(
    row: BaseRowView,
    base: BaseView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
    tag: String,
    modifier: Modifier = Modifier,
    hold: Boolean = true,
    opens: () -> Boolean = { true },
    drag: Modifier = Modifier,
) {
    // At the largest text the cover is a thumbnail beside the title, so a screen still shows
    // several cards (as on iOS).
    val side = LocalDensity.current.fontScale >= 1.5f
    val body: @Composable () -> Unit = {
        row.cover?.let {
            if (side) Box(Modifier.padding(8.dp).width(64.dp)) { Cover(it, frame) } else Cover(it, frame)
        }
        Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(row.title, color = colors.fg, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            row.line?.let {
                Text(it, color = colors.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
    val card =
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(6.dp))
            .background(colors.hairline)
            .testTag("$tag.${row.path}")
            .then(
                // A board's long press comes from the board, which also drags: a long click here
                // would take the gesture from it.
                if (hold)
                    Modifier.combinedClickable(
                        onClick = { dispatch(Action.BaseRowOpened(row.path)) },
                        onLongClick = { dispatch(Action.BaseRowLongPressed(row.path)) },
                    )
                else Modifier.clickable { if (opens()) dispatch(Action.BaseRowOpened(row.path)) }
            )
            // The board's hold and drag, after the click: it sees the release first.
            .then(drag)
            .semantics(mergeDescendants = true, properties = rowActions(base, row.path, dispatch))
    if (side) Row(card) { body() } else Column(card) { body() }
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

/** A card held on a board: where it comes from and where the finger is, in the root. */
private class CardDrag(val row: BaseRowView, val origin: String, val start: Offset) {
    var point by mutableStateOf(start)
    val moved: Boolean
        get() = (point - start).getDistance() > 8f
}

/**
 * A board: its columns as pages with their tabs, cards as in Cards. A tap opens a card; a long
 * press gives its sheet (Move to…, its file's actions); a long press then a drag onto a tab or a
 * column moves the card there, as Move to… does (`KanbanCardMoved`). Held at the screen's edge, a
 * card pages the board. The page shown is the core's New card column, and is kept with the visit.
 */
@Composable
private fun Board(grid: BaseGrid, base: BaseView, frame: DocumentFrame, dispatch: (Action) -> Unit) {
    val groups = grid.groups
    val start =
        groups.indexOfFirst { it.key == grid.column }.takeIf { it >= 0 }
            ?: frame.viewport.page.coerceIn(0, maxOf(0, groups.size - 1))
    val pager = rememberPagerState(start) { groups.size }
    val scope = rememberCoroutineScope()
    var drag by remember { mutableStateOf<CardDrag?>(null) }
    var released by remember { mutableLongStateOf(0L) }
    val tabs = remember { mutableStateMapOf<String, Rect>() }
    var pages by remember { mutableStateOf(Rect.Zero) }
    val edge = with(LocalDensity.current) { 32.dp.toPx() }
    // The column under a point: a tab first, else the page shown.
    fun destination(point: Offset): String? =
        tabs.entries.firstOrNull { it.value.contains(point) }?.key
            ?: groups.getOrNull(pager.currentPage)?.key?.takeIf { pages.contains(point) }
    val target =
        drag?.takeIf { it.moved && it.row.movable }?.let { held ->
            destination(held.point)?.takeIf { it != held.origin }
        }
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
    // A card held at an edge of the pages turns them, one every half second.
    val direction =
        drag?.takeIf { it.moved && it.row.movable && pages != Rect.Zero }?.point?.let {
            if (it.x < pages.left + edge) -1 else if (it.x > pages.right - edge) 1 else 0
        } ?: 0
    LaunchedEffect(direction) {
        while (direction != 0) {
            delay(500)
            val next = pager.currentPage + direction
            if (next !in groups.indices) break
            pager.animateScrollToPage(next)
        }
    }
    var corner by remember { mutableStateOf(Offset.Zero) }
    Box(Modifier.fillMaxSize().onGloballyPositioned { corner = it.positionInRoot() }) {
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
                groups.forEachIndexed { index, group ->
                    val active = pager.currentPage == index
                    Box(
                        Modifier.heightIn(min = 48.dp)
                            .onGloballyPositioned { tabs[group.key] = it.boundsInRoot() }
                            .background(if (target == group.key) colors.accent.copy(alpha = .2f) else Color.Transparent)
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
            HorizontalPager(
                pager,
                Modifier.weight(1f).fillMaxWidth().onGloballyPositioned { pages = it.boundsInRoot() },
                // A held card keeps its own page composed while the board pages under it.
                beyondViewportPageCount = groups.size,
                userScrollEnabled = drag == null,
                key = { groups[it].key },
            ) { page ->
                val group = groups[page]
                LazyColumn(
                    Modifier.fillMaxSize()
                        .background(if (target == group.key) colors.accent.copy(alpha = .2f) else Color.Transparent)
                        .testTag("kanban.column.${group.heading.orEmpty()}"),
                    state = rememberLazyListState(),
                    contentPadding = PaddingValues(12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(group.rows, key = { it.path }) { row ->
                        var place by remember { mutableStateOf<LayoutCoordinates?>(null) }
                        val held = drag?.takeIf { it.row.path == row.path && it.moved }
                        Card(
                            row,
                            base,
                            frame,
                            dispatch,
                            "kanban.card",
                            Modifier.onGloballyPositioned { place = it }
                                .alpha(if (held != null) .4f else 1f),
                            hold = false,
                            // The release that ends a hold is no tap.
                            opens = { drag == null && SystemClock.uptimeMillis() - released > 500 },
                            drag =
                                Modifier.pointerInput(row, group.key) {
                                    detectDragGesturesAfterLongPress(
                                        onDragStart = { at ->
                                            val root = place?.localToRoot(at) ?: return@detectDragGesturesAfterLongPress
                                            drag = CardDrag(row, group.key, root)
                                            frame.cardHeld(true)
                                        },
                                        onDrag = { change, amount ->
                                            change.consume()
                                            drag?.let { it.point += amount }
                                        },
                                        onDragEnd = {
                                            val card = drag
                                            drag = null
                                            frame.cardHeld(false)
                                            released = SystemClock.uptimeMillis()
                                            if (card == null) return@detectDragGesturesAfterLongPress
                                            if (!card.moved) {
                                                dispatch(Action.BaseRowLongPressed(card.row.path))
                                            } else if (card.row.movable) {
                                                destination(card.point)
                                                    ?.takeIf { it != card.origin }
                                                    ?.let { dispatch(Action.KanbanCardMoved(card.row.path, it)) }
                                            }
                                        },
                                        onDragCancel = {
                                            drag = null
                                            frame.cardHeld(false)
                                            released = SystemClock.uptimeMillis()
                                        },
                                    )
                                },
                        )
                    }
                }
            }
        }
        drag?.takeIf { it.moved && it.row.movable }?.let { held ->
            val ghost = held.point - corner
            Text(
                held.row.title,
                Modifier.offset { IntOffset(ghost.x.roundToInt() - 40, ghost.y.roundToInt() - 80) }
                    .background(colors.bg, RoundedCornerShape(6.dp))
                    .padding(8.dp)
                    .clearAndSetSemantics {},
                color = colors.fg,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
            )
        }
    }
}

/** A cell field's keys, from the core's table. */
private val cellKeys =
    Keys.scope(build.mycelium.datalith.core.ShortcutScope.CELL)
