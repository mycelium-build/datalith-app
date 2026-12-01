package build.mycelium.datalith.native.ui.base

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.*
import androidx.compose.ui.input.nestedscroll.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.workspace.*
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.datalith_android_ffi.*

internal class KanbanInteraction {
    var currentKey by mutableStateOf<String?>(null)
    var editingKey by mutableStateOf<String?>(null)
    var holding by mutableStateOf(false)
    var canPanBack: (Offset) -> Boolean = { false }
    var atTop: (Offset) -> Boolean = { true }
}

private data class CardPlacement(
    val row: ViewRow,
    val group: String,
    val coords: LayoutCoordinates,
    val bitmap: android.graphics.Bitmap?,
)

private data class ColumnPlacement(val list: LazyListState, val coords: LayoutCoordinates)

private data class Lift(
    val card: CardPlacement,
    val start: Offset,
    val grip: Offset,
    val width: Int,
    val point: Offset = start,
)

private class BoardGeometry {
    var lift by mutableStateOf<Lift?>(null)
    var touched by mutableStateOf<String?>(null)
    var pages: LayoutCoordinates? = null
    var pagerGroup: (() -> String?)? = null
    val cards = mutableMapOf<Pair<String, String>, CardPlacement>()
    val columns = mutableMapOf<String, ColumnPlacement>()
    val tabs = mutableStateMapOf<String, Rect>()
    var strip: LayoutCoordinates? = null
    var field: LayoutCoordinates? = null
    var origin = Offset.Zero

    fun tab(point: Offset) = tabs.entries.firstOrNull { it.value.contains(point) }?.key

    fun column(point: Offset): String? {
        val page = pagerGroup
        return if (page == null)
            columns.entries.firstOrNull { it.value.coords.contains(point) }?.key
        else page()?.takeIf { columns[it]?.coords.contains(point) }
    }

    fun card(point: Offset): CardPlacement? {
        val group = column(point) ?: return null
        val column = columns[group] ?: return null
        val y =
            point.y - column.coords.localToRoot(Offset.Zero).y +
                column.list.layoutInfo.viewportStartOffset
        val item =
            column.list.layoutInfo.visibleItemsInfo.firstOrNull {
                y >= it.offset && y < it.offset + it.size
            } ?: return null
        val path =
            (item.key as? String)?.takeIf { it.startsWith("card/") }?.removePrefix("card/")
                ?: return null
        return cards[group to path]?.takeIf { it.coords.contains(point) }
    }
}

private fun LayoutCoordinates?.contains(point: Offset) =
    this != null && isAttached && boundsInRoot().contains(point)

@Composable
internal fun Kanban(
    s: WorkspaceState,
    vm: Workspace,
    board: KanbanInteraction,
    page: BasePage,
    wide: Boolean,
    moveCard: (String, BaseGroup) -> Unit = { path, group -> vm.moveCard(path, group) },
    header: @Composable () -> Unit,
) {
    val groups = page.groups
    val geometry = remember { BoardGeometry() }
    val count by rememberUpdatedState(groups.size)
    val pager =
        remember(s.viewport) {
            PagerState(s.viewport.page.coerceIn(0, (groups.size - 1).coerceAtLeast(0))) { count }
        }
    val pageIndex = pager.currentPage
    SideEffect { s.viewport.page = pageIndex }
    val strip = s.viewport.list("tabs")
    val desktop = s.viewport.list("columns")
    val scope = rememberCoroutineScope()
    val lift = geometry.lift
    val current =
        if (wide) {
            geometry.touched?.takeIf { id ->
                desktop.layoutInfo.visibleItemsInfo.any { it.key == id }
            } ?: groups.getOrNull(desktop.firstVisibleItemIndex)?.valueJson
        } else groups.getOrNull(pager.currentPage)?.valueJson
    var headerHeight by remember { mutableIntStateOf(0) }
    var collapsed by remember { mutableFloatStateOf(0f) }
    val headerScroll = remember {
        object : NestedScrollConnection {
            fun shift(dy: Float): Offset {
                val before = collapsed
                collapsed = (before - dy).coerceIn(0f, headerHeight.toFloat())
                return Offset(0f, before - collapsed)
            }

            override fun onPreScroll(available: Offset, source: NestedScrollSource) =
                if (available.y < 0 && !board.holding && board.editingKey == null)
                    shift(available.y)
                else Offset.Zero

            override fun onPostScroll(
                consumed: Offset,
                available: Offset,
                source: NestedScrollSource,
            ) =
                if (available.y > 0 && !board.holding && board.editingKey == null)
                    shift(available.y)
                else Offset.Zero
        }
    }
    val latestGroups by rememberUpdatedState(groups)
    SideEffect {
        geometry.pagerGroup =
            if (wide) null else ({ latestGroups.getOrNull(pager.currentPage)?.valueJson })
        board.currentKey = current
        board.canPanBack = { point ->
            when {
                geometry.strip.contains(point) -> strip.canScrollBackward
                geometry.pages.contains(point) || geometry.column(point) != null ->
                    if (wide) desktop.canScrollBackward else pager.canScrollBackward
                else -> false
            }
        }
        board.atTop = { point ->
            collapsed == 0f &&
                geometry.columns[geometry.column(point) ?: current]?.list?.canScrollBackward != true
        }
    }
    DisposableEffect(board) {
        onDispose {
            board.holding = false
            board.currentKey = null
            board.editingKey = null
            board.canPanBack = { false }
            board.atTop = { true }
        }
    }
    val hoveredTab = lift?.point?.let(geometry::tab)
    val target = hoveredTab ?: lift?.point?.let(geometry::column)
    LaunchedEffect(hoveredTab, wide) {
        if (!wide && hoveredTab != null) {
            delay(400)
            val index = latestGroups.indexOfFirst { it.valueJson == hoveredTab }
            if (index >= 0) pager.scrollToPage(index)
        }
    }
    LaunchedEffect(current, wide) {
        if (!wide && current != null && lift == null) {
            val index = pager.currentPage
            val item = strip.layoutInfo.visibleItemsInfo.find { it.index == index }
            if (
                item == null ||
                    item.offset < 0 ||
                    item.offset + item.size > strip.layoutInfo.viewportEndOffset
            )
                strip.animateScrollToItem(index)
        }
    }

    val density = LocalDensity.current
    val ime = WindowInsets.ime.getBottom(density) > 0
    var sawIme by remember(board.editingKey) { mutableStateOf(false) }
    LaunchedEffect(ime, board.editingKey) {
        if (board.editingKey != null && ime) sawIme = true
        if (!ime && sawIme) board.editingKey = null
    }
    LaunchedEffect(board.editingKey, wide) {
        if (wide && board.editingKey != null) {
            val index = latestGroups.indexOfFirst { it.valueJson == board.editingKey }
            val item = desktop.layoutInfo.visibleItemsInfo.find { it.index == index }
            if (
                index >= 0 &&
                    (item == null ||
                        item.offset < 0 ||
                        item.offset + item.size > desktop.layoutInfo.viewportEndOffset)
            )
                desktop.scrollToItem(index)
        }
    }
    BackHandler(board.editingKey != null) { board.editingKey = null }

    var viewport by remember { mutableStateOf(Rect.Zero) }
    val edge = with(density) { 24.dp.toPx() }
    val dragAt = lift?.point
    val edgeDirection =
        when {
            dragAt == null || (!wide && !geometry.strip.contains(dragAt)) -> 0
            dragAt.x < viewport.left + edge -> -1
            dragAt.x > viewport.right - edge -> 1
            else -> 0
        }
    LaunchedEffect(edgeDirection, wide) {
        if (edgeDirection != 0) {
            val scroller = if (wide) desktop else strip
            while (scroller.scrollBy(edgeDirection * edge / 3) != 0f) delay(32)
        }
    }

    Box(
        Modifier.fillMaxSize()
            .clipToBounds()
            .onGloballyPositioned {
                geometry.origin = it.localToRoot(Offset.Zero)
                viewport = it.boundsInRoot()
            }
            .cardGestures(board, geometry, s.readOnly, vm::baseRowActions) { row, id ->
                latestGroups.firstOrNull { it.valueJson == id }?.let { moveCard(row, it) }
            }
    ) {
        Column(Modifier.fillMaxSize().nestedScroll(headerScroll)) {
            if (!(board.editingKey != null && ime)) {
                Column(
                    Modifier.clipToBounds()
                        .layout { measurable, constraints ->
                            val child = measurable.measure(constraints)
                            val hidden = collapsed.roundToInt().coerceIn(0, child.height)
                            layout(child.width, child.height - hidden) { child.place(0, -hidden) }
                        }
                        .onSizeChanged { headerHeight = it.height }
                ) {
                    header()
                }
            }
            if (groups.isEmpty()) {
                if (page.footer.isNotEmpty()) SummaryLine(page.footer)
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Message("No matching files")
                }
            } else {
                if (!wide) {
                    LazyRow(
                        state = strip,
                        modifier =
                            Modifier.fillMaxWidth().onGloballyPositioned { geometry.strip = it },
                        contentPadding = PaddingValues(horizontal = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        items(groups, key = { it.valueJson }) { group ->
                            val id = group.valueJson
                            DisposableEffect(id) { onDispose { geometry.tabs.remove(id) } }
                            val selected = id == current || id == hoveredTab
                            Box(
                                Modifier.onGloballyPositioned {
                                        geometry.tabs[id] = it.boundsInRoot()
                                    }
                                    .widthIn(
                                        max =
                                            with(density) {
                                                (viewport.width.toDp() - 24.dp).coerceAtLeast(96.dp)
                                            }
                                    )
                                    .selectTab(id == current, selected) {
                                        scope.launch {
                                            pager.animateScrollToPage(
                                                latestGroups
                                                    .indexOfFirst { it.valueJson == id }
                                                    .coerceAtLeast(0)
                                            )
                                        }
                                    }
                                    .padding(horizontal = 10.dp, vertical = 4.dp),
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(
                                    "${group.heading} · ${group.count}",
                                    color = if (selected) colors.accent else colors.muted,
                                    fontSize = 15.sp,
                                )
                            }
                        }
                    }
                }
                if (page.footer.isNotEmpty()) SummaryLine(page.footer)
                val column: @Composable (BaseGroup) -> Unit = { group ->
                    BoardColumn(
                        group,
                        s.viewport.list("column/${group.valueJson}"),
                        wide,
                        target == group.valueJson,
                        lift?.card?.row?.path,
                        board,
                        vm,
                        geometry,
                    )
                }
                if (wide) {
                    BoxWithConstraints(Modifier.fillMaxSize()) {
                        val minColumn = if (density.fontScale >= 1.5f) 224.dp else 128.dp
                        val columnWidth = ((maxWidth - 36.dp) / 2).coerceIn(minColumn, 300.dp)
                        LazyRow(
                            state = desktop,
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(12.dp),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            items(groups, key = { it.valueJson }) { group ->
                                Box(Modifier.width(columnWidth).fillMaxHeight()) { column(group) }
                            }
                        }
                    }
                } else {
                    HorizontalPager(
                        state = pager,
                        key = { groups[it].valueJson },
                        modifier =
                            Modifier.fillMaxSize().onGloballyPositioned { geometry.pages = it },
                        userScrollEnabled = !board.holding,
                    ) { index ->
                        Box(Modifier.fillMaxSize().padding(horizontal = 12.dp, vertical = 8.dp)) {
                            column(groups[index])
                        }
                    }
                }
            }
        }
        lift?.let { held ->
            val corner = held.point - geometry.origin - held.grip
            Box(
                Modifier.offset { IntOffset(corner.x.roundToInt(), corner.y.roundToInt()) }
                    .width(with(density) { held.width.toDp() })
                    .graphicsLayer {
                        scaleX = 1.03f
                        scaleY = 1.03f
                    }
                    .shadow(8.dp, RoundedCornerShape(6.dp))
                    .clearAndSetSemantics {}
            ) {
                BoardCard(held.card.row, held.card.bitmap, Modifier)
            }
        }
    }
}

// The board owns the pointer through release, even if hover paging disposes the source card.
private fun Modifier.cardGestures(
    board: KanbanInteraction,
    geometry: BoardGeometry,
    readOnly: Boolean,
    actions: (String, String?) -> Unit,
    move: (String, String) -> Unit,
): Modifier =
    pointerInput(board, geometry, readOnly) {
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            val start = geometry.origin + down.position
            if (geometry.field != null && !geometry.field.contains(start)) board.editingKey = null
            geometry.column(start)?.let { geometry.touched = it }
            val card = geometry.card(start) ?: return@awaitEachGesture
            // Observe the hold before the clickable card and pager handle the same event.
            // A short tap or movement before the timeout remains theirs.
            val releasedOrScrolled =
                withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                    do {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val change = event.changes.first()
                    } while (
                        event.changes.size == 1 &&
                            change.pressed &&
                            (change.position - down.position).getDistance() <=
                                viewConfiguration.touchSlop
                    )
                    true
                }
            if (releasedOrScrolled == true || !card.coords.isAttached) return@awaitEachGesture
            val canDrag = !readOnly && card.row.movable
            val point = start
            val initial =
                Lift(
                    card,
                    point,
                    point - card.coords.localToRoot(Offset.Zero),
                    card.coords.size.width,
                )
            var moved = false
            board.holding = true
            if (canDrag) geometry.lift = initial
            try {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val p = event.changes.first()
                    if (event.changes.size != 1 || p.isConsumed) break
                    val position = geometry.origin + p.position
                    moved =
                        moved ||
                            (position - initial.start).getDistance() > viewConfiguration.touchSlop
                    p.consume()
                    if (!p.pressed) {
                        if (!moved) actions(card.row.path, card.group.takeIf { canDrag })
                        else if (canDrag) {
                            val id = geometry.tab(position) ?: geometry.column(position)
                            if (id != null && id != card.group) move(card.row.path, id)
                        }
                        break
                    }
                    if (canDrag) geometry.lift = initial.copy(point = position)
                }
            } finally {
                board.holding = false
                geometry.lift = null
            }
        }
    }

@Composable
private fun Modifier.selectTab(current: Boolean, selected: Boolean, click: () -> Unit): Modifier =
    this.clip(RoundedCornerShape(8.dp))
        .then(if (selected) Modifier.background(colors.accent.copy(alpha = .12f)) else Modifier)
        .selectable(selected = current, role = Role.Tab, onClick = click)
        .heightIn(min = 48.dp)

@Composable
private fun BoardColumn(
    group: BaseGroup,
    list: LazyListState,
    wide: Boolean,
    tinted: Boolean,
    lifted: String?,
    board: KanbanInteraction,
    vm: Workspace,
    geometry: BoardGeometry,
) {
    val id = group.valueJson
    var width by remember { mutableIntStateOf(0) }
    val padding = with(LocalDensity.current) { 32.dp.roundToPx() }
    val editing = board.editingKey == id
    LaunchedEffect(editing) { if (editing) list.scrollToItem(0) }
    DisposableEffect(id) { onDispose { geometry.columns.remove(id) } }
    LazyColumn(
        state = list,
        modifier =
            Modifier.fillMaxSize()
                .onSizeChanged { width = (it.width - padding).coerceAtLeast(1) }
                .onGloballyPositioned { geometry.columns[id] = ColumnPlacement(list, it) }
                .background(
                    if (tinted) colors.accent.copy(alpha = .12f) else colors.fg.copy(alpha = .08f),
                    RoundedCornerShape(6.dp),
                ),
        contentPadding = PaddingValues(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (wide)
            item("header") {
                Text("${group.heading} (${group.count})", color = colors.muted, fontSize = 15.sp)
            }
        if (editing) item("new") { CardTitleField(group, vm, geometry) }
        if (group.rows.isEmpty() && !editing) item("empty") { Message("No matching files") }
        itemsIndexed(group.rows, key = { _, row -> "card/" + row.path }) { index, row ->
            DisposableEffect(row.path) { onDispose { geometry.cards.remove(id to row.path) } }
            val bitmap = if (width > 0) coverBitmap(row.cover, width, vm) else null
            if (width > 0) coverBitmap(group.rows.getOrNull(index + 1)?.cover, width, vm)
            BoardCard(
                row,
                bitmap,
                Modifier.onGloballyPositioned {
                        geometry.cards[id to row.path] = CardPlacement(row, id, it, bitmap)
                    }
                    .alpha(if (row.path == lifted) .25f else 1f)
                    .semantics {
                        onLongClick("Card actions") {
                            vm.baseRowActions(row.path, id.takeIf { row.movable })
                            true
                        }
                    }
                    .clickable { vm.openBaseRow(row.path) },
            )
        }
    }
}

@Composable
private fun BoardCard(row: ViewRow, bitmap: android.graphics.Bitmap?, modifier: Modifier) {
    val shape = RoundedCornerShape(6.dp)
    Column(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.bg)
            .border(1.dp, colors.hairline, shape)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (row.cover != null) CoverImage(bitmap, Modifier.fillMaxWidth())
        Text(
            row.name(),
            fontFamily = fonts.headings,
            color = colors.fg,
            fontSize = 16.sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        row.cells
            .getOrNull(1)
            ?.text
            ?.takeIf { it.isNotBlank() }
            ?.let {
                Text(
                    it,
                    fontFamily = fonts.reading,
                    color = colors.muted,
                    fontSize = 14.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
    }
}

@Composable
private fun CardTitleField(group: BaseGroup, vm: Workspace, geometry: BoardGeometry) {
    val focus = remember { FocusRequester() }
    val ime = LocalSoftwareKeyboardController.current
    var value by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    fun submit() {
        val title = value
        if (title.isBlank() || busy) return
        busy = true
        vm.createCard(group, title, { if (value == title) value = "" }, { busy = false })
    }
    OutlinedTextField(
        value,
        { value = it },
        Modifier.fillMaxWidth()
            .focusRequester(focus)
            .onGloballyPositioned { geometry.field = it }
            .onPreviewKeyEvent {
                if (it.key != Key.Enter && it.key != Key.NumPadEnter) false
                else {
                    if (it.type == KeyEventType.KeyUp) submit()
                    true
                }
            },
        placeholder = { Text("Card title") },
        singleLine = true,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { submit() }),
    )
    LaunchedEffect(Unit) {
        focus.requestFocus()
        ime?.show()
    }
    DisposableEffect(Unit) { onDispose { geometry.field = null } }
}
