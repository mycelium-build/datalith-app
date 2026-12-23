package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*

@Composable
internal fun CardGrid(vault: Vault, page: BaseRows) {
    val layout = remember(page) { page.request.cardLayout() } ?: return
    val images = remember(page) { Images() }
    LazyVerticalGrid(GridCells.Adaptive(layout.width.dp), Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = Tokens.space3, end = Tokens.space3, top = Tokens.space3,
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

@Composable
internal fun Board(vault: Vault, page: BaseRows, start: Int, moved: (Int) -> Unit) {
    val layout = remember(page) { page.request.cardLayout() } ?: return
    val images = remember(page) { Images() }
    val count = page.groups.size
    if (count == 0) return
    BoxWithConstraints(Modifier.fillMaxSize().padding(bottom = Tokens.rowAndroid * 2)) {
        val width = layout.width.dp
        if (maxWidth >= Tokens.measure * .8f) {
            val scroll = rememberLazyListState(start.coerceAtMost(count - 1))
            LaunchedEffect(scroll) { snapshotFlow { scroll.firstVisibleItemIndex }.collect(moved) }
            LazyRow(Modifier.fillMaxSize().reserveDrag(vault, scroll)) {
                items(count) { index ->
                    BoardColumnView(vault, page, index, layout, images, Modifier.width(width))
                }
            }
        } else {
            val pager = rememberPagerState(initialPage = start.coerceAtMost(count - 1)) { count }
            LaunchedEffect(pager) { snapshotFlow { pager.settledPage }.collect(moved) }
            Column(Modifier.fillMaxSize()) {
                HorizontalPager(pager, Modifier.fillMaxWidth().weight(1f).reserveDrag(vault, pager)) { index ->
                    BoardColumnView(vault, page, index, layout, images, Modifier.fillMaxWidth())
                }
                Row(Modifier.fillMaxWidth().padding(vertical = Tokens.space2),
                    horizontalArrangement = Arrangement.Center) {
                    if (count <= 12) repeat(count) { index ->
                        val active = pager.currentPage == index
                        Spacer(Modifier.padding(horizontal = Tokens.spaceHalf).height(Tokens.space1)
                            .width(if (active) Tokens.space4 else Tokens.space2)
                            .background(rgba(if (active) colors().accent else colors().hairline)))
                    } else {
                        val number = (pager.currentPage + 1).toString() + " / " + count
                        Text(number)
                    }
                }
            }
        }
    }
}

@Composable
private fun BoardColumnView(
    vault: Vault, page: BaseRows, column: Int, layout: BaseCardLayout, images: Images, modifier: Modifier,
) {
    val group = page.groups[column]
    val target = remember(page, column) { page.request.boardColumn(column.toUInt()) } ?: return
    LazyColumn(modifier.fillMaxHeight().padding(horizontal = Tokens.space3),
        verticalArrangement = Arrangement.spacedBy(Tokens.space2)) {
        item { GroupHeading(group) }
        if (!vault.readOnly && !vault.editing) item {
            val reason = target.createReason
            TextButton({ vault.createCard(page, column) }, Modifier.fillMaxWidth().named(TextKey.NEW_CARD),
                colors = neutralButtonColors(), enabled = !vault.busy && reason == null) {
                Pixel("plus", Tokens.iconSm)
                Text(text(TextKey.NEW_CARD), Modifier.padding(start = Tokens.space2))
            }
            if (reason != null) Text(reason, style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
        }
        items(group.count.toInt()) { position ->
            page.row(group.offset.toInt() + position)?.let { RecordCard(vault, page, it, layout, images, column) }
        }
        if (group.summaries.isNotEmpty()) item { Summaries(group.summaries) }
    }
}

@Composable
internal fun AddCard(vault: Vault, page: BaseRows) {
    var open by remember(page) { mutableStateOf(false) }
    Box {
        Tool(TextKey.NEW_CARD, "plus", !vault.busy) { open = true }
        DropdownMenu(open, { open = false }) {
            page.groups.forEachIndexed { index, group ->
                val reason = page.request.boardColumn(index.toUInt())?.createReason
                DropdownMenuItem({ Text(group.label) }, { open = false; vault.createCard(page, index) },
                    enabled = reason == null)
                if (reason != null) Text(reason, Modifier.padding(Tokens.space2))
            }
        }
    }
}

@Composable
private fun RecordCard(
    vault: Vault, page: BaseRows, row: BaseRecord, layout: BaseCardLayout, images: Images, column: Int?,
) {
    val columns = page.info.columns
    val first = columns.indexOfFirst { it.source == "file.name" }.takeIf { it >= 0 }
        ?: columns.indexOfFirst { it.source == "title" }
    val name = row.cells.getOrNull(first)?.text?.takeIf { it.isNotBlank() }
        ?: row.path.substringAfterLast('/').substringBeforeLast('.')
    var menu by remember(page, row.index) { mutableStateOf(false) }
    val longPress: (() -> Unit)? = if (column == null || vault.composing) null else ({ menu = true })
    val body = layout.bodyHeight?.let { Modifier.height(it.dp).verticalScroll(rememberScrollState()) } ?: Modifier
    Box {
        val background = if (column == null) colors().surface else colors().surfaceSunken
        Column(Modifier.fillMaxWidth().background(rgba(background)).combinedClickable(
            enabled = !vault.busy && !vault.composing, role = Role.Button, onLongClick = longPress,
            onLongClickLabel = text(TextKey.MOVE_TO), onClick = { vault.openRow(row) })) {
            row.image?.let { Media(vault, images, it, name, layout, longPress) }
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
