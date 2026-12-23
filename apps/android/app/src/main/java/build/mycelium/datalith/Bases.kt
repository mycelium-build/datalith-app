package build.mycelium.datalith

import android.util.LruCache
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

private const val PAGE = 32

internal class BaseRows(val request: BaseRequest, val info: BaseInfo) {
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
    return positionText(line.toULong(), column.takeIf { it > 0u }?.toULong()) + " · " + message
}

@Composable
internal fun RenameBase(vault: Vault, file: Entry) {
    var open by remember { mutableStateOf(false) }
    Tool(TextKey.RENAME, "pen", !vault.busy) { open = true }
    if (open) InputDialog(TextKey.RENAME, TextKey.RENAME, { open = false }, file.title.substringBeforeLast('.')) { vault.relocate(file, it) }
}

@Composable
internal fun BasePage(vault: Vault, file: Entry) {
    val catalog = vault.catalog
    var name by remember { mutableStateOf<String?>(null) }
    var menu by remember { mutableStateOf(false) }
    val source = vault.source
    val request = remember(catalog, name, source, vault.generation) { catalog?.baseView(source, name) }
    DisposableEffect(request) { onDispose { request?.cancel() } }
    var views by remember(request) { mutableStateOf(emptyList<BaseViewName>()) }
    var rows by remember(request) { mutableStateOf<BaseRows?>(null) }
    var problem by remember(request) { mutableStateOf<String?>(null) }
    LaunchedEffect(request) {
        if (request == null) return@LaunchedEffect
        while (request.state() == BaseState.LOADING) delay(25)
        views = request.views()
        problem = request.issue()?.description()
        rows = withContext(Dispatchers.Default) {
            request.info()?.let { BaseRows(request, it).also { page -> page.row(0) } }
        }
    }
    val selected = views.getOrNull(rows?.info?.selected?.toInt() ?: 0)?.name
    val label = name ?: selected ?: text(TextKey.VIEWS)
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(start = Tokens.space4, top = Tokens.space4, end = Tokens.space2),
            verticalAlignment = Alignment.CenterVertically) {
            Title(file.title.substringBeforeLast('.'), Modifier.weight(1f).padding(vertical = Tokens.space2), serif = LocalFonts.current.serifTitle)
            Box(Modifier.fillMaxWidth(.45f), contentAlignment = Alignment.CenterEnd) {
                TextButton({ menu = true }, Modifier.named(TextKey.VIEWS), enabled = views.isNotEmpty(),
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
            page.info.count == 0u -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(text(TextKey.NO_MATCHING_FILES))
            }
            else -> key(name) {
                if (page.info.omitted > 0uL) Text(showingText(page.info.count.toULong(), page.info.total),
                    Modifier.padding(Tokens.space3))
                BaseRecords(vault, page, views[page.info.selected.toInt()].kind == BaseKind.TABLE)
            }
        }
    }
}

@Composable
private fun BaseRecords(vault: Vault, page: BaseRows, table: Boolean) {
    val horizontal = rememberScrollState()
    val list = rememberLazyListState()
    val info = page.info
    val columns = info.columns
    val needsLink = columns.none { it.source == "file.name" }
    val minHeight = when (info.rowHeight) {
        "medium" -> Tokens.rowAndroid + Tokens.space4
        "tall" -> Tokens.rowAndroid + Tokens.space8
        "extra tall" -> Tokens.rowAndroid * 2
        else -> Tokens.rowAndroid
    }
    val widths = remember(columns) { columns.map {
        if (it.source == "file.name" || it.source == "title") Tokens.measure / 4 else Tokens.rowAndroid * 2
    } }
    val fonts = LocalFonts.current
    val line = rgba(colors().hairline)
    val color = rgba(colors().surfaceSunken)
    val muted = rgba(colors().textMuted)
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val screen = maxWidth
        val content = if (table) Modifier.reserveDrag(vault, horizontal).horizontalScroll(horizontal)
            .width(maxOf(screen, widths.fold(if (needsLink) Tokens.rowAndroid else 0.dp) { a, b -> a + b })) else Modifier.fillMaxWidth()
        val pinned = if (table) Modifier.offset { androidx.compose.ui.unit.IntOffset(horizontal.value, 0) }.width(screen)
            else Modifier.fillMaxWidth()
        Box(content.fillMaxHeight()) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = Tokens.rowAndroid * 2)) {
                if (table) item {
                    Row(Modifier.fillMaxWidth().background(color)) {
                        if (needsLink) Spacer(Modifier.width(Tokens.rowAndroid))
                        columns.forEachIndexed { index, column ->
                            Text(column.label, Modifier.width(widths[index]).padding(Tokens.space2),
                                style = fonts.body(14, bold = true), color = muted)
                        }
                    }
                }
                fun section(start: Int, size: Int) {
                    items(size, key = { start + it }) { position ->
                        val index = start + position
                        val row = page.row(index) ?: return@items
                        if (index % PAGE == 0) LaunchedEffect(page, index) {
                            withContext(Dispatchers.Default) { page.prefetch(index) }
                        }
                        Row(Modifier.fillMaxWidth().heightIn(min = minHeight).height(IntrinsicSize.Min),
                            verticalAlignment = Alignment.CenterVertically) {
                            if (needsLink) {
                                IconButton({ vault.openRow(row) }, Modifier.semantics { contentDescription = row.path }) { Pixel("note") }
                            }
                            if (!table) {
                                val marker = when (info.markers) {
                                    "numbers" -> (position + 1).toString() + "."
                                    "none" -> ""
                                    else -> "•"
                                }
                                Text(marker, Modifier.padding(horizontal = Tokens.space3), color = muted)
                            }
                            if (table) {
                                row.cells.forEachIndexed { i, cell ->
                                    Box(Modifier.width(widths[i]).fillMaxHeight().border(Tokens.spaceHalf / 4, line),
                                        contentAlignment = Alignment.CenterStart) {
                                        BaseValue(vault, row, columns[i], cell)
                                    }
                                }
                            } else if (columns.size == 2 && !info.indentProperties) {
                                row.cells.forEachIndexed { i, cell ->
                                    Box(Modifier.weight(if (i == 0) 2f else 1f)) { BaseValue(vault, row, columns[i], cell) }
                                }
                            } else {
                                Column(Modifier.weight(1f)) {
                                    val first = columns.indexOfFirst { it.source == "file.name" }.coerceAtLeast(0)
                                    row.cells.getOrNull(first)?.let { BaseValue(vault, row, columns[first], it) }
                                    FlowRow(Modifier.fillMaxWidth().padding(start = if (info.indentProperties) Tokens.space4 else Tokens.space0),
                                        itemVerticalAlignment = Alignment.CenterVertically) {
                                        var separator = ""
                                        row.cells.forEachIndexed { i, cell ->
                                            if (i != first) {
                                                if (separator.isNotEmpty()) Text(separator, color = muted)
                                                BaseValue(vault, row, columns[i], cell)
                                                separator = info.separators.orEmpty()
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if (!table) HorizontalDivider(color = line)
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
private fun BaseValue(vault: Vault, row: BaseRecord, column: BaseColumn, cell: BaseCell) {
    val name = column.source == "file.name"
    val style = LocalFonts.current.body(16, bold = name)
    val modifier = Modifier.fillMaxWidth().clickable {
        if (name) vault.openRow(row)
        else vault.error = text(TextKey.READ_ONLY_CELL)
    }.padding(Tokens.space2)
    if (name || cell.links.isEmpty()) Text(cell.text.ifEmpty { "—" }, modifier, style = style)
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
