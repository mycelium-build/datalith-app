package build.mycelium.datalith

import android.util.LruCache
import androidx.activity.compose.BackHandler
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.layout.layout
import androidx.compose.foundation.text.BasicText
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.rememberTextMeasurer
import android.graphics.Typeface
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFontFamilyResolver
import androidx.compose.ui.text.font.FontWeight
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

private const val PAGE = 32

internal class BaseRows(val request: BaseRequest, val info: BaseInfo) {
    val widths = FloatArray(info.columns.size)
    suspend fun measure(regular: Typeface, bold: Typeface) {
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        fun width(value: String) = value.lineSequence().maxOf { paint.measureText(it) }
        paint.textSize = 16f
        for (index in 0 until info.count.toInt()) {
            currentCoroutineContext().ensureActive()
            row(index)?.cells?.forEachIndexed { i, cell ->
                if (widths[i] < Tokens.measure.value * 2 / 3) {
                    paint.typeface = if (info.columns[i].source == "file.name") bold else regular
                    widths[i] = maxOf(widths[i], width(if (cell.links.isEmpty()) cell.text else cell.links.joinToString(", ") { it.label }))
                }
            }
        }
    }

    val groups = buildList {
        for (start in 0 until info.groupCount.toInt() step 128) addAll(request.groups(start.toUInt(), 128u))
    }
    private val pages = object : LruCache<Int, List<BaseRecord>>(8) {
        override fun create(key: Int) = request.rows((key * PAGE).toUInt(), PAGE.toUInt())
    }
    fun row(index: Int) = pages.get(index / PAGE)?.getOrNull(index % PAGE)
    fun prefetch(index: Int) {
        if (index + PAGE < info.count.toInt()) row(index + PAGE)
    }
}

internal fun BaseIssue.description(): String {
    if (line == 0u) return message
    val position = positionText(line.toULong(), column.takeIf { it > 0u }?.toULong())
    return if (message.startsWith("$position:", ignoreCase = true)) position + message.drop(position.length)
        else "$position · $message"
}

@Composable
internal fun BasePage(vault: Vault, file: Entry, source: String = vault.source, clearance: Dp = Tokens.rowAndroid * 2) {
    val catalog = vault.catalog
    var name by vault.page::baseView
    var menu by remember { mutableStateOf(false) }
    val generation = if (vault.editing) 0 else vault.generation
    val current = vault.cell
    val request = remember(catalog, name, source, generation) {
        current?.page?.request ?: catalog?.graphView(source, name)
    }
    DisposableEffect(request) { onDispose { request?.cancel() } }
    var views by remember(request) { mutableStateOf(emptyList<BaseViewName>()) }
    var rows by remember(request) { mutableStateOf<BaseRows?>(null) }
    var problem by remember(request) { mutableStateOf<String?>(null) }
    val family = LocalFonts.current.family(TextKey.INTERFACE)
    val resolver = LocalFontFamilyResolver.current
    val regular = resolver.resolve(family).value as Typeface
    val bold = resolver.resolve(family, FontWeight.Bold).value as Typeface
    LaunchedEffect(request, regular, bold) {
        if (request == null) return@LaunchedEffect
        while (request.state() == BaseState.LOADING) delay(25)
        views = request.views()
        problem = request.issue()?.description()
        rows = withContext(Dispatchers.Default) {
            request.info()?.let { info ->
                BaseRows(request, info).also { page ->
                    when (views.getOrNull(info.selected.toInt())?.kind) {
                        BaseKind.TABLE -> page.measure(regular, bold)
                        BaseKind.GRAPH -> Unit
                        else -> page.row(0)
                    }
                }
            }
        }
    }
    val selected = views.getOrNull(rows?.info?.selected?.toInt() ?: 0)?.name
    if (!vault.editing && views.size > 1) Commands(vault) {
        val index = views.indexOfFirst { it.name == (name ?: selected) }.coerceAtLeast(0)
        bind(android.view.KeyEvent.KEYCODE_DPAD_RIGHT, TextKey.NEXT_VIEW, ALT) {
            name = views[(index + 1) % views.size].name
        }
        bind(android.view.KeyEvent.KEYCODE_DPAD_LEFT, TextKey.PREVIOUS_VIEW, ALT) {
            name = views[(index + views.lastIndex) % views.size].name
        }
    }
    val label = name?.takeIf { views.isNotEmpty() } ?: selected ?: text(TextKey.VIEWS)
    Column(Modifier.fillMaxSize()) {
        FlowRow(Modifier.fillMaxWidth().padding(start = Tokens.space4, top = Tokens.space4, end = Tokens.space2),
            itemVerticalAlignment = Alignment.CenterVertically) {
            FileTitle(vault, file, Modifier.padding(vertical = Tokens.space1))
            Box(Modifier.weight(1f), contentAlignment = Alignment.CenterEnd) {
                TextButton({ menu = true }, Modifier.named(TextKey.VIEWS), enabled = views.isNotEmpty() && current == null && !vault.busy,
                    colors = neutralButtonColors()) {
                    Text(label, Modifier.weight(1f, fill = false))
                    Pixel("chevron-down", Tokens.iconSm)
                }
                DropdownMenu(menu, { menu = false }) {
                    views.forEach { view ->
                        DropdownMenuItem({ Text(view.name) }, { name = view.name; menu = false },
                            leadingIcon = { Pixel(when (view.kind) {
                                BaseKind.TABLE -> "base"
                                BaseKind.LIST -> "todo"
                                BaseKind.CARDS -> "layout-dashboard"
                                BaseKind.KANBAN -> "inbox"
                                BaseKind.GRAPH -> "graph"
                            }) }, trailingIcon = { if (label == view.name) Pixel("check", tint = rgba(colors().accent)) })
                    }
                }
            }
        }
        HorizontalDivider(color = rgba(colors().hairline))
        val page = rows
        when {
            vault.cacheWaiting || catalog?.cacheBusy() == true -> LinearProgressIndicator(Modifier.fillMaxWidth())
            problem != null || vault.indexState == IndexState.ERROR -> Column(Modifier.verticalScroll(rememberScrollState())
                .padding(Tokens.space4).padding(bottom = Tokens.rowAndroid * 2)) {
                Text(problem ?: text(TextKey.NO_CATALOG), Modifier.fillMaxWidth()
                    .background(MaterialTheme.colorScheme.errorContainer).padding(Tokens.space3),
                    color = MaterialTheme.colorScheme.onErrorContainer)
            }
            page == null -> {
                Text(text(TextKey.LOADING_BASE), Modifier.padding(Tokens.space4))
                val skeleton by produceState(false, request) { delay(300); value = true }
                if (skeleton) repeat(6) { i ->
                    Spacer(Modifier.padding(Tokens.space4).fillMaxWidth(if (i % 2 == 0) .5f else .7f)
                        .height(Tokens.space3).background(rgba(colors().hairline)))
                }
            }
            page.info.count == 0u && page.groups.isEmpty() -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(text(TextKey.NO_MATCHING_FILES))
            }
            else -> key(name) {
                if (page.info.omitted > 0uL) Text(showingText(page.info.count.toULong(), page.info.total),
                    Modifier.padding(Tokens.space3))
                val view = views[page.info.selected.toInt()]
                val place = vault.page.base(view.name)
                when (val kind = view.kind) {
                    BaseKind.CARDS -> CardGrid(vault, page, place)
                    BaseKind.KANBAN -> Board(vault, page, place, clearance)
                    BaseKind.GRAPH -> BaseGraph(vault, page)
                    else -> BaseRecords(vault, page, kind == BaseKind.TABLE, place.list, place.horizontal, clearance)
                }
            }
        }
    }
}

@Composable
private fun BaseRecords(vault: Vault, page: BaseRows, table: Boolean, list: LazyListState, horizontal: ScrollState, clearance: Dp) {
    val info = page.info
    val columns = info.columns
    val nameIndex = columns.indexOfFirst { it.source == "file.name" }
    val needsLink = nameIndex < 0
    val minHeight = when (info.rowHeight) {
        "medium" -> Tokens.rowAndroid + Tokens.space4
        "tall" -> Tokens.rowAndroid + Tokens.space8
        "extra tall" -> Tokens.rowAndroid * 2
        else -> Tokens.rowAndroid
    }
    val fonts = LocalFonts.current
    val heading = LocalTextStyle.current.merge(fonts.body(14, bold = true))
    val measurer = rememberTextMeasurer()
    val scale = LocalDensity.current
    val em = with(scale) { fonts.body(16).fontSize.toDp() }
    val natural = remember(page, measurer, scale, heading) {
        if (!table) return@remember emptyList()
        with(scale) {
            page.widths.mapIndexed { i, units ->
                val label = measurer.measure(columns[i].label, heading, softWrap = false).size.width.toDp()
                val width = maxOf(label, em * (units / 16f)) + Tokens.space4 + Tokens.space1
                width.coerceIn(Tokens.rowAndroid * 2, Tokens.measure * 2 / 3)
            }
        }
    }
    val line = rgba(colors().hairline)
    val color = rgba(colors().surfaceSunken)
    val muted = rgba(colors().textMuted)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val screen = maxWidth
        val widths = remember(natural, screen, nameIndex) {
            val left = natural.getOrNull(nameIndex)?.let { minOf(screen * .4f, it, Tokens.rowAndroid * 4) } ?: Tokens.rowAndroid
            natural.mapIndexed { i, width -> if (i == nameIndex) left else minOf(width, maxOf(Tokens.space0, screen - left)) }
        }
        val density = LocalDensity.current
        LaunchedEffect(vault.cell, widths) {
            val input = vault.cell ?: return@LaunchedEffect
            if (input.page == page && table) {
                val x = widths.indices.filter { it < input.column && it != nameIndex }.fold(Tokens.space0) { a, i -> a + widths[i] }
                horizontal.scrollTo(with(density) { x.roundToPx() })
            }
        }
        val content = if (table) Modifier.reserveDrag(vault, horizontal).horizontalScroll(horizontal)
            .width(maxOf(screen, widths.fold(if (needsLink) Tokens.rowAndroid else Tokens.space0) { a, b -> a + b })) else Modifier.fillMaxWidth()
        val pinned = if (table) Modifier.offset { IntOffset(horizontal.value, 0) }.width(screen)
            else Modifier.fillMaxWidth()
        Box(content.fillMaxHeight()) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = clearance)) {
                if (table) stickyHeader {
                    TableLine(vault, horizontal, nameIndex, widths, line, Modifier.background(color)) { i ->
                        if (i >= 0) Text(columns[i].label, Modifier.padding(Tokens.space2),
                            style = heading, color = muted)
                    }
                }
                fun section(start: Int, size: Int) {
                    items(size, key = { start + it }) { position ->
                        val index = start + position
                        val row = page.row(index) ?: return@items
                        if (index % PAGE == 0) LaunchedEffect(page, index) {
                            withContext(Dispatchers.Default) { page.prefetch(index) }
                        }
                        if (table) {
                            TableLine(vault, horizontal, nameIndex, widths, line, Modifier.heightIn(min = minHeight)) { i ->
                                if (i < 0) NoteLink(vault, row)
                                else BaseValue(vault, page, row, i, row.cells[i], pinned = i == nameIndex)
                            }
                        } else Row(Modifier.fillMaxWidth().heightIn(min = minHeight),
                            verticalAlignment = Alignment.CenterVertically) {
                            if (needsLink) NoteLink(vault, row)
                            val marker = when (info.markers) {
                                "numbers" -> (position + 1).toString() + "."
                                "none" -> ""
                                else -> "•"
                            }
                            Text(marker, Modifier.padding(horizontal = Tokens.space3), color = muted)
                            if (columns.size == 2 && !info.indentProperties && screen >= em * 18) {
                                row.cells.forEachIndexed { i, cell ->
                                    Box(Modifier.weight(if (i == 0) 2f else 1f)) { BaseValue(vault, page, row, i, cell) }
                                }
                            } else {
                                Column(Modifier.weight(1f)) {
                                    val first = columns.indexOfFirst { it.source == "file.name" }.coerceAtLeast(0)
                                    row.cells.getOrNull(first)?.let { BaseValue(vault, page, row, first, it) }
                                    FlowRow(Modifier.fillMaxWidth().padding(start = if (info.indentProperties) Tokens.space4 else Tokens.space0),
                                        itemVerticalAlignment = Alignment.CenterVertically) {
                                        var separator = ""
                                        row.cells.forEachIndexed { i, cell ->
                                            if (i != first) {
                                                if (separator.isNotEmpty()) Text(separator, color = muted)
                                                BaseValue(vault, page, row, i, cell)
                                                separator = info.separators.orEmpty()
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        HorizontalDivider(color = line)
                    }
                }
                if (page.groups.isEmpty()) section(0, info.count.toInt())
                page.groups.forEach { group ->
                    item { GroupHeading(group, pinned) }
                    section(group.offset.toInt(), group.count.toInt())
                    if (group.summaries.isNotEmpty()) item { Summaries(group.summaries, pinned) }
                }
                if (info.summaries.isNotEmpty()) item { Summaries(info.summaries, pinned) }
            }
        }
    }
}

@Composable
private fun NoteLink(vault: Vault, row: BaseRecord) {
    IconButton({ vault.openRow(row) }, Modifier.semantics { contentDescription = row.path },
        enabled = !vault.composing) { Pixel("note") }
}

private fun Modifier.shift(scroll: ScrollState, direction: Int) = layout { measurable, constraints ->
    val content = measurable.measure(constraints)
    layout(content.width, content.height) { content.placeRelative(direction * scroll.value, 0) }
}

@Composable
private fun TableLine(
    vault: Vault, scroll: ScrollState, name: Int, widths: List<androidx.compose.ui.unit.Dp>,
    line: androidx.compose.ui.graphics.Color, modifier: Modifier, cell: @Composable (Int) -> Unit,
) {
    val left = widths.getOrNull(name) ?: Tokens.rowAndroid
    // Keep the first cell over the viewport and clip the moving cells at its trailing edge.
    Row(modifier.fillMaxWidth().shift(scroll, 1).drawBehind {
        val x = left.roundToPx().toFloat()
        drawLine(line, Offset(x, 0f), Offset(x, size.height), Tokens.borderWidth.toPx())
    }, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(left).reserveDrag(vault, scroll)) { cell(name) }
        Box(Modifier.weight(1f).clipToBounds()) {
            Row(Modifier.fillMaxWidth().shift(scroll, -1).drawBehind {
                var x = 0f
                for (i in widths.indices) if (i != name) {
                    x += widths[i].roundToPx()
                    drawLine(line, Offset(x, 0f), Offset(x, size.height), Tokens.borderWidth.toPx())
                }
            }, verticalAlignment = Alignment.CenterVertically) {
                for (i in widths.indices) if (i != name) Box(Modifier.width(widths[i])) { cell(i) }
            }
        }
    }
}

@Composable
internal fun GroupHeading(group: BaseGroup, modifier: Modifier = Modifier) {
    Row(modifier.fillMaxWidth().background(rgba(colors().surfaceSunken)).padding(Tokens.space3),
        verticalAlignment = Alignment.CenterVertically) {
        Text(group.label, Modifier.weight(1f, false), style = LocalFonts.current.body(19, bold = true))
        Text(group.count.toString(), Modifier.padding(start = Tokens.space2), color = rgba(colors().textMuted))
    }
}

@Composable
internal fun Summaries(values: List<BaseSummary>, modifier: Modifier = Modifier) {
    val summary = values.joinToString(" · ") { it.label + " " + it.title + " " + it.text }
    Text(text(TextKey.SUMMARY) + " · " + summary, modifier.padding(Tokens.space3),
        style = LocalFonts.current.body(14), color = rgba(colors().textMuted))
}

internal fun Vault.openRow(row: BaseRecord) {
    entries.find { it.path == row.path }?.let { select(it) } ?: run { error = text(TextKey.LINK_MISSING) + row.path }
}

@Composable
private fun BaseValue(vault: Vault, page: BaseRows, row: BaseRecord, index: Int, cell: BaseCell, pinned: Boolean = false) {
    val column = page.info.columns[index]
    val input = vault.cell
    if (input != null && input.page == page && input.row == row.index && input.column == index) {
        val focus = remember { FocusRequester() }
        val active = vault.draft ?: return
        OutlinedTextField(if (active.input == Input.CELL) active.value else input.initial,
            { if (!vault.busy && !vault.conflict) vault.changeInput(it) },
            Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = input.label },
            shape = RectangleShape, singleLine = true, readOnly = vault.busy || vault.conflict,
            isError = input.issue(active.value) != null,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { vault.submitCell() }))
        LaunchedEffect(input) { focus.requestFocus() }
        return
    }
    val name = column.source == "file.name"
    val style = LocalFonts.current.body(16, bold = name)
    val modifier = Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).clickable(enabled = (name || cell.editable && vault.canEdit) && input == null && !vault.composing && !vault.busy) {
        if (name) vault.openRow(row)
        else vault.beginCell(page, row, index)
    }.padding(Tokens.space2).wrapContentHeight()
    if (name || cell.links.isEmpty()) BasicText(cell.text.ifEmpty { "—" }, modifier,
        style = style.copy(color = LocalContentColor.current),
        maxLines = if (pinned) 2 else Int.MAX_VALUE, overflow = TextOverflow.Ellipsis)
    else {
        val links = cell.links.map { annotation(vault, it.destination) }
        Text(buildAnnotatedString {
            cell.links.forEachIndexed { i, link ->
                if (i > 0) append(", ")
                withLink(links[i]) { append(link.label) }
            }
        }, modifier, style = style)
    }
}

internal class CellInput(val page: BaseRows, val row: UInt, val column: Int, val initial: String, val label: String) {
    fun issue(value: String) = page.request.cellError(row, column.toUInt(), value)
}

@Composable
internal fun CellBar(vault: Vault, input: CellInput, modifier: Modifier) {
    val active = vault.draft ?: return
    if (active.input != Input.CELL) return
    val error = input.issue(active.value)
    val cancel = confirmDiscard({ active.value != input.initial }) { vault.endInput() }
    BackHandler(enabled = !vault.busy && !vault.conflict, onBack = cancel)
    Column(modifier.fillMaxWidth().background(rgba(colors().surface))) {
        if (error != null) Text(error, Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.errorContainer)
            .padding(Tokens.space3), color = MaterialTheme.colorScheme.onErrorContainer)
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Tool(TextKey.CANCEL, "close", !vault.busy, cancel)
            Text(input.label, Modifier.weight(1f), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            val enabled = error == null && !vault.busy && !vault.conflict && vault.canEdit
            IconButton(vault::submitCell, Modifier.named(TextKey.SAVE), enabled = enabled) {
                Pixel("check", tint = rgba(if (enabled) colors().accent else colors().textMuted))
            }
        }
    }
}
