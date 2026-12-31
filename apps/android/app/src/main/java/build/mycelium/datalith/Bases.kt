@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException
import java.util.Locale

data class Section(val name: String, val rows: List<BaseRecord>, val summaries: List<BaseSummary>, val board: Int? = null)
data class SelectedCell(val row: BaseRecord, val column: Int)

private fun summaryMath(title: String): String? = when (title.lowercase()) {
    "average", "mean", "roundedaverage" -> "x̄"
    "sum" -> "Σ"
    "median" -> "x̃"
    "stddev" -> "σ"
    "range", "daterange" -> "Δ"
    "unique", "distinct" -> "≠"
    else -> null
}

internal fun summaryOperation(title: String): String = summaryMath(title) ?: when (title.lowercase()) {
    "max", "min" -> title.lowercase()
    else -> title
}

internal fun summaryIcon(title: String): String = summaryMath(title) ?: when (title.lowercase()) {
    "max" -> "↑"
    "min" -> "↓"
    "filled" -> "●"
    "empty" -> "○"
    "checked" -> "✓"
    "unchecked" -> "□"
    "earliest" -> "←"
    "latest" -> "→"
    else -> "ƒ"
}

internal fun summaryLabel(title: String): String = when (title.lowercase()) {
    "roundedaverage" -> "Rounded average"
    "stddev" -> "Standard deviation"
    "daterange" -> "Date range"
    else -> title
}

private val summaryTimestamp = DateTimeFormatter.ofPattern("d MMM · HH:mm", Locale.ENGLISH)
private val summaryDate = DateTimeFormatter.ofPattern("d MMM yyyy", Locale.ENGLISH)

internal fun summaryValue(text: String): String {
    if (text.isEmpty()) return "–"
    if (text.getOrNull(4) != '-' || text.getOrNull(7) != '-') return text
    return try {
        if (text.length == 10) summaryDate.format(DateTimeFormatter.ISO_LOCAL_DATE.parse(text))
        else summaryTimestamp.format(DateTimeFormatter.ISO_DATE_TIME.parse(text))
    } catch (_: DateTimeParseException) {
        text
    }
}

class BaseData(val request: BaseRequest, val info: BaseInfo) {
    val views = request.views()
    val view = views[info.selected.toInt()]
    val layout = request.cardLayout()
    val rows = if (view.kind == BaseKind.GRAPH) emptyList() else batches(info.count, request::rows)
    val groups = batches(info.groupCount, request::groups)
    val first = info.columns.indexOfFirst { it.source == "file.name" }.coerceAtLeast(0)
    val names = info.columns.map { it.label }

    private fun <T> batches(count: UInt, read: (UInt, UInt) -> List<T>) = buildList {
        for (start in 0 until count.toInt() step 128) addAll(read(start.toUInt(), 128u))
    }

    fun sections(options: BaseOptions, query: String): List<Section> {
        val grouping = when (val group = options.group) {
            -1 -> BaseGrouping.File
            -2 -> BaseGrouping.Ungrouped
            else -> BaseGrouping.Column(group.toUInt())
        }
        val selection = BaseRowOptions(query, options.filters.mapKeys { it.key.toUInt() },
            options.sort.takeIf { it >= 0 }?.toUInt(), options.descending, grouping)
        return request.sections(selection).map { part ->
            val board = part.group?.toInt()
            val summaries = if (part.summaries && board != null) groups[board].summaries else emptyList()
            Section(part.label.orEmpty(), part.indices.map { rows[it.toInt()] }, summaries, board)
        }
    }
}

class BaseOptions(val name: String?, val source: String) {
    var horizontal = 0
    var movedPath: String? = null
    val columnPositions = mutableMapOf<String, Pair<Int, Int>>()
    val filters = mutableStateMapOf<Int, String>()
    var group by mutableIntStateOf(-1)
    var sort by mutableIntStateOf(-1)
    var descending by mutableStateOf(false)
    val hidden = mutableStateSetOf<Int>()
    val collapsed = mutableStateSetOf<String>()
    val active get() = filters.isNotEmpty() || descending || sort >= 0 || group != -1 || hidden.isNotEmpty()

    fun reset() {
        filters.clear()
        group = -1
        sort = -1
        descending = false
        hidden.clear()
        collapsed.clear()
    }
}

class BaseActions(val data: BaseData, val commands: FileCommands, val open: (String) -> Unit, val options: BaseOptions) {
    val writer get() = commands.bases
    val selected get() = writer.cell?.input
    val writable get() = commands.folder.writable
    fun move(row: BaseRecord, column: Int, failed: () -> Unit = {}) {
        if (writer.busy) return
        writer.moveCard(data, row, column, { options.movedPath = row.path }, failed)
    }

    fun cell(row: BaseRecord, column: Int) {
        if (selected?.row?.path == row.path && selected?.column == column) return
        writer.finishCell {
            if (column == data.first || !writable || !row.cells[column].editable) open(row.path)
            else writer.cell = CellDraft(SelectedCell(row, column), data)
        }
    }
}

@Composable
fun BasePage(page: Page, scroll: LazyListState, showBars: () -> Unit, open: (String) -> Unit) {
    val commands = LocalFiles.current
    val tab = commands.folder.ui.tabs.current
    var name by tab.baseView
    val writer = commands.bases
    var yaml by remember { mutableStateOf(false) }
    val source = page.text.orEmpty()
    val request = remember(name, source, writer.generation, commands.folder.catalogRevision) { commands.folder.catalog.graphView(source, name) }
    var data by remember(name, source) { mutableStateOf<BaseData?>(null) }
    val options = remember(tab, name, source) { tab.baseOptions(name, source) }
    var issue by remember(request) { mutableStateOf<String?>(null) }
    LaunchedEffect(request) {
        try {
            while (request.state() == BaseState.LOADING) delay(40)
            data = withContext(Dispatchers.Default) { request.info()?.let { BaseData(request, it) } }
            if (data == null) issue = request.issue()?.let { "Line ${it.line} · ${it.message}" } ?: "View unavailable."
        } finally {
            if (data?.request !== request) request.cancel()
        }
    }
    val visible = data?.request
    DisposableEffect(visible) { onDispose { if (writer.cell?.data?.request !== visible) visible?.cancel() } }
    Column(Modifier.fillMaxSize().listInsets().padding(top = Tokens.fib8)) {
        val loaded = data
        if (loaded == null) {
            Box(Modifier.padding(horizontal = Tokens.marginAndroid)) { FileTitle(page.entry) }
            if (issue == null) LinearProgressIndicator(Modifier.fillMaxWidth())
            else {
                Text(issue.orEmpty(), Modifier.padding(Tokens.marginAndroid), color = colors.danger.readableOn(colors.surface))
                Column(Modifier.padding(horizontal = Tokens.marginAndroid)) {
                    if (commands.folder.writable) TextButton({ yaml = true }, contentPadding = PaddingValues(0.dp)) {
                        Text("Edit the YAML File", color = colors.textSelected)
                    }
                    if (name != null && validateBase(source) == null) TextButton({ name = null }, contentPadding = PaddingValues(0.dp)) {
                        Text("First view", color = colors.textSelected)
                    }
                }
            }
        } else {
            val actions = remember(loaded) { BaseActions(loaded, commands, open, options) }
            Column(Modifier.weight(1f)) {
                BaseContent(page, scroll, actions, options, { name = it; showBars(); scroll.requestScrollToItem(0) }, { yaml = true })
            }
            writer.cell?.let { edit -> key(edit) { CellSession(writer, edit) } }
        }
    }
    if (yaml) YamlEditor(page, data?.info, close = { yaml = false }, saved = { yaml = false })
}

@Composable
private fun BaseContent(page: Page, scroll: LazyListState, actions: BaseActions, options: BaseOptions, choose: (String) -> Unit, yaml: () -> Unit) {
    val data = actions.data
    var menu by remember { mutableStateOf(false) }
    val graph = remember(data) { GraphControls() }
    val find = LocalFind.current
    SideEffect { find.supportsPull = data.view.kind != BaseKind.GRAPH }
    val sections by remember(data, options) { derivedStateOf { data.sections(options, find.query) } }
    Column {
        if (data.view.kind != BaseKind.GRAPH) FindField(find)
        ViewTitle(page) {
            if (data.view.kind == BaseKind.GRAPH) IconButton({ graph.fitting++ }) { PixelIcon("fit", "Fit") }
            Box {
                FilterButton(options.active) { actions.writer.finishCell { menu = true } }
                if (menu && data.view.kind != BaseKind.GRAPH) {
                    BaseMenu(data, options, actions.writable, { menu = false }, yaml)
                }
            }
        }
        ViewPicker(data) { name -> actions.writer.finishCell { find.close(); choose(name) } }
        Column(Modifier.padding(horizontal = Tokens.marginAndroid)) {
            FilterChips(options.filters.entries.associate { (index, value) ->
                (data.names[index] + " · " + value.ifBlank { "Empty" }) to { options.filters.remove(index); Unit }
            })
            if (data.info.omitted > 0u) Text("${data.info.omitted} rows omitted", style = styles.caption)
        }
    }
    if (data.view.kind == BaseKind.KANBAN || data.view.kind == BaseKind.CARDS) {
        Spacer(Modifier.height(Tokens.fib8))
        if (sections.none { it.rows.isNotEmpty() }) NoRecords()
    }
    when (data.view.kind) {
        BaseKind.KANBAN -> Board(actions, sections, options, scroll)
        BaseKind.CARDS -> CardGrid(actions, sections, options, scroll)
        BaseKind.GRAPH -> Box(Modifier.safeDrawingPadding()) { Graph(actions, graph) }
        else -> Records(actions, sections, options, scroll)
    }
    if (menu && data.view.kind == BaseKind.GRAPH) ModalBottomSheet({ menu = false }, containerColor = colors.surface) {
        GraphAction("Find a Note") { menu = false; find.visible = true }
        if (actions.writable) GraphAction("Edit the YAML File") { menu = false; yaml() }
    }
}

@Composable
internal fun NoRecords() {
    Text("No Notes Found", Modifier.padding(Tokens.fib13), color = colors.textMuted)
}

@Composable
private fun GraphAction(title: String, click: () -> Unit) {
    Box(Modifier.fillMaxWidth().clickable(onClick = click).heightIn(min = Tokens.rowAndroid)
        .padding(horizontal = Tokens.marginAndroid), contentAlignment = Alignment.CenterStart) {
        Text(title, style = styles.ui)
    }
}

@Composable
private fun ViewPicker(data: BaseData, choose: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.clickable { menu = true }.heightIn(min = Tokens.rowAndroid).padding(horizontal = Tokens.marginAndroid),
            horizontalArrangement = Arrangement.spacedBy(Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
            PixelIcon(data.view.icon, small = true)
            Text(data.view.name, style = styles.uiStrong)
            PixelIcon("chevron-down", "Choose view", small = true)
        }
        AppMenu(menu, { menu = false }) {
            data.views.forEach { view ->
                DropdownMenuItem({ Text(view.name) }, { menu = false; if (view.name != data.view.name) choose(view.name) },
                    leadingIcon = { PixelIcon(view.icon) },
                    trailingIcon = { if (view.name == data.view.name) SelectionMark() })
            }
        }
    }
}

private val BaseViewName.icon get() = when (kind) {
    BaseKind.TABLE -> "table"
    BaseKind.LIST -> "list"
    BaseKind.CARDS -> "layout-grid"
    BaseKind.KANBAN -> "kanban"
    BaseKind.GRAPH -> "graph"
}
