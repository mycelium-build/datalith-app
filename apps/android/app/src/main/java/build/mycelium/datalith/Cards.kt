package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.gestures.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.unit.IntOffset
import kotlin.math.roundToInt
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*

@Composable
internal fun CardGrid(vault: Vault, page: BaseRows, place: BasePosition) {
    val layout = remember(page) { page.request.cardLayout() } ?: return
    val images = remember(page) { Images() }
    LazyVerticalGrid(GridCells.Adaptive(layout.width.dp), Modifier.fillMaxSize(),
        state = place.cards, contentPadding = PaddingValues(start = Tokens.space3, end = Tokens.space3, top = Tokens.space3,
            bottom = Tokens.rowAndroid * 2), horizontalArrangement = Arrangement.spacedBy(Tokens.space3),
        verticalArrangement = Arrangement.spacedBy(Tokens.space3)) {
        fun cards(start: Int, count: Int) {
            items(count, key = { start + it }) { index ->
                page.row(start + index)?.let { RecordCard(vault, page, it, layout, images, null) }
            }
        }
        if (page.groups.isEmpty()) cards(0, page.info.count.toInt())
        for (group in page.groups) {
            item(span = { GridItemSpan(maxLineSpan) }) { GroupHeading(group) }
            cards(group.offset.toInt(), group.count.toInt())
            if (group.summaries.isNotEmpty()) item(span = { GridItemSpan(maxLineSpan) }) { Summaries(group.summaries) }
        }
        if (page.info.summaries.isNotEmpty()) item(span = { GridItemSpan(maxLineSpan) }) { Summaries(page.info.summaries) }
    }
}

private class Card(val row: BaseRecord, val column: Int, val name: String, val menu: () -> Unit) {
    var bounds: LayoutCoordinates? = null
}

private class Drag {
    var board: LayoutCoordinates? = null
    val cards = mutableSetOf<Card>()
    var lifted by mutableStateOf<Card?>(null)
    var finger by mutableStateOf(Offset.Zero)
    var target by mutableIntStateOf(-1)

    fun hit(point: Offset): Card? {
        val parent = board?.takeIf { it.isAttached } ?: return null
        return cards.firstOrNull { card ->
            card.bounds?.takeIf { it.isAttached }?.let { parent.localBoundingBoxOf(it).contains(point) } == true
        }
    }

    fun aim(scroll: LazyListState, page: BaseRows) {
        val card = lifted ?: return
        val column = scroll.layoutInfo.visibleItemsInfo.firstOrNull {
            finger.x >= it.offset && finger.x < it.offset + it.size
        }?.index ?: -1
        if (column == target) return
        target = if (column >= 0 && column != card.column &&
            page.request.moveCardError(card.row.index, column.toUInt()) == null) column else -1
    }
}

@Composable
internal fun Board(vault: Vault, page: BaseRows, place: BasePosition, clearance: Dp) {
    val layout = remember(page) { page.request.cardLayout() } ?: return
    val images = remember(page) { Images() }
    val count = page.groups.size
    if (count == 0) return
    val scroll = place.board
    val drag = remember(page) { Drag() }
    val feedback = LocalHapticFeedback.current
    LaunchedEffect(page) {
        val destination = place.landing ?: return@LaunchedEffect
        val landing = page.groups.indexOfFirst { it.label == destination }
        if (landing >= 0) scroll.scrollToItem(landing)
        place.landing = null
    }
    BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = clearance)
        .onGloballyPositioned { drag.board = it }.pointerInput(page) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                if (vault.busy || vault.composing) return@awaitEachGesture
                val card = drag.hit(down.position) ?: return@awaitEachGesture
                val held = awaitLongPressOrCancellation(down.id) ?: return@awaitEachGesture
                vault.childDrag = true
                val allowed = vault.canEdit && page.groups.indices.any {
                    it != card.column && page.request.moveCardError(card.row.index, it.toUInt()) == null
                }
                feedback.performHapticFeedback(HapticFeedbackType.LongPress)
                drag.finger = held.position
                if (allowed) drag.lifted = card
                var moved = false
                try {
                    while (true) {
                        val change = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: break
                        if (change.id != down.id || change.isConsumed) break
                        change.consume()
                        drag.finger = change.position
                        if ((change.position - down.position).getDistance() > viewConfiguration.touchSlop) moved = true
                        drag.aim(scroll, page)
                        if (!change.pressed) {
                            if (!moved || !allowed) card.menu()
                            else if (drag.target >= 0 && change.position.x in 0f..size.width.toFloat() &&
                                change.position.y in 0f..size.height.toFloat() && !vault.busy) {
                                place.landing = page.groups[drag.target].label
                                vault.moveCard(page, card.row, drag.target)
                                feedback.performHapticFeedback(HapticFeedbackType.GestureEnd)
                            }
                            break
                        }
                    }
                } finally {
                    drag.lifted = null
                    drag.target = -1
                }
            }
        }) {
        val preferred = maxOf(Tokens.rowAndroid * 4, layout.width.dp)
        val fitting = (maxWidth / preferred).roundToInt().coerceIn(1, count)
        val width = if (maxWidth < Tokens.measure * .8f && count > 1) maxWidth * .8f else maxWidth / fitting
        val edge = with(androidx.compose.ui.platform.LocalDensity.current) { Tokens.rowAndroid.toPx() }
        val viewport = constraints.maxWidth
        LazyRow(Modifier.fillMaxSize().reserveDrag(vault, scroll), state = scroll) {
            items(count) { index ->
                val group = page.groups[index]
                val target = remember(page, index) { page.request.boardColumn(index.toUInt()) } ?: return@items
                val active = drag.target == index
                val border = if (active) Modifier.border(Tokens.focusWidth, rgba(colors().accent)) else Modifier
                Column(Modifier.width(width).fillMaxHeight().then(border).padding(horizontal = Tokens.space2),
                    verticalArrangement = Arrangement.spacedBy(Tokens.space2)) {
                    GroupHeading(group)
                    val vertical = place.columns.getOrPut(group.label) { LazyListState() }
                    LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = vertical,
                        verticalArrangement = Arrangement.spacedBy(Tokens.space3)) {
                        items(group.count.toInt()) { position ->
                            page.row(group.offset.toInt() + position)?.let {
                                RecordCard(vault, page, it, layout, images, index, drag)
                            }
                        }
                        if (group.summaries.isNotEmpty()) item { Summaries(group.summaries) }
                    }
                    if (!vault.readOnly && !vault.editing) {
                        val reason = target.createReason
                        val label = text(TextKey.NEW_CARD) + ", " + group.label
                        TextButton({ vault.createCard(page, index) }, Modifier.fillMaxWidth().semantics { contentDescription = label },
                            colors = neutralButtonColors(), enabled = !vault.busy && reason == null) {
                            Pixel("plus", Tokens.iconSm)
                            Text(text(TextKey.NEW), Modifier.padding(start = Tokens.space2))
                        }
                        if (reason != null) Text(reason, style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
                    }
                }
            }
        }
        drag.lifted?.let { card ->
            LaunchedEffect(card, viewport) {
                snapshotFlow {
                    val x = drag.finger.x
                    when {
                        x < edge -> x / edge - 1
                        x > viewport - edge -> 1 - (viewport - x) / edge
                        else -> 0f
                    }.coerceIn(-1f, 1f)
                }.collectLatest { speed ->
                    var last = withFrameNanos { it }
                    while (isActive && speed != 0f) {
                        val now = withFrameNanos { it }
                        val moved = scroll.scrollBy(speed * viewport * (now - last) / 600_000_000f)
                        drag.aim(scroll, page)
                        if (moved == 0f) break
                        last = now
                    }
                }
            }
            val preview = minOf(Tokens.rowAndroid * 5, maxWidth)
            Surface(Modifier.width(preview).offset {
                IntOffset((drag.finger.x - preview.toPx() / 2).roundToInt(), (drag.finger.y - edge).roundToInt())
            }, shadowElevation = Tokens.space2, color = rgba(colors().surface)) {
                Text(card.name, Modifier.padding(Tokens.space3), maxLines = 2, style = LocalFonts.current.body(20, bold = true))
            }
        }
    }
}

@Composable
private fun RecordCard(
    vault: Vault, page: BaseRows, row: BaseRecord, layout: BaseCardLayout, images: Images, column: Int?, drag: Drag? = null,
) {
    val columns = page.info.columns
    val first = columns.indexOfFirst { it.source == "file.name" }.takeIf { it >= 0 }
        ?: columns.indexOfFirst { it.source == "title" }
    val name = row.cells.getOrNull(first)?.text?.takeIf { it.isNotBlank() }
        ?: row.path.substringAfterLast('/').substringBeforeLast('.')
    var menu by remember(page, row.index) { mutableStateOf(false) }
    val longPress: (() -> Unit)? = if (column == null || vault.composing) null else ({ menu = true })
    val card = if (drag != null && column != null) remember(page, row.index, column) {
        Card(row, column, name) { menu = true }
    } else null
    val handle = if (drag != null && card != null && longPress != null) {
        DisposableEffect(card) { drag.cards.add(card); onDispose { drag.cards.remove(card) } }
        Modifier.onGloballyPositioned { card.bounds = it }.graphicsLayer {
            alpha = if (drag.lifted === card) Tokens.opacityDisabled else 1f
        }.semantics { onLongClick(text(TextKey.MOVE_TO)) { longPress(); true } }
    } else Modifier
    val body = layout.bodyHeight?.let { Modifier.height(it.dp).verticalScroll(rememberScrollState()) } ?: Modifier
    Box {
        val background = if (column == null) colors().surface else colors().surfaceSunken
        Column(Modifier.fillMaxWidth().then(handle).background(rgba(background)).clickable(
            enabled = !vault.busy && !vault.composing, role = Role.Button, onClick = { vault.openRow(row) })) {
            row.image?.let { Media(vault, images, it, name, layout) }
            Column(body.fillMaxWidth().padding(Tokens.space2)) {
                Text(name, style = LocalFonts.current.body(18, bold = true))
                row.cells.forEachIndexed { index, cell ->
                    if (index != first && columns[index].source != layout.imageProperty && cell.text.isNotBlank()) {
                        val value = if (cell.valueType == BaseValueType.NUMBER) columns[index].label + " " + cell.text else cell.text
                        Text(value, style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
                    }
                }
            }
        }
        if (menu && column != null) DropdownMenu(true, { menu = false }) {
            val obstacle = page.request.boardColumn(column.toUInt())?.moveReason
            val reasons = page.groups.indices.map { page.request.moveCardError(row.index, it.toUInt()) }
            val blocked = reasons.none { it == null }
            Text(text(TextKey.MOVE_TO), Modifier.padding(Tokens.space3),
                color = rgba(if (blocked) colors().textMuted else colors().text))
            if (blocked) {
                val reason = obstacle ?: reasons.filterIndexed { i, _ -> i != column }.firstOrNull()
                    ?: text(TextKey.CANNOT_MOVE_CARD)
                Text(reason, Modifier.padding(Tokens.space3), style = LocalFonts.current.body(14))
            } else page.groups.forEachIndexed { index, group ->
                val reason = reasons[index]
                DropdownMenuItem({ Text(group.label) }, { menu = false; vault.moveCard(page, row, index) },
                    enabled = !vault.busy && reason == null,
                    trailingIcon = { if (index == column) Pixel("check", tint = rgba(colors().accent)) })
                if (reason != null && index != column) Text(reason, Modifier.padding(Tokens.space2))
            }
        }
    }
}
