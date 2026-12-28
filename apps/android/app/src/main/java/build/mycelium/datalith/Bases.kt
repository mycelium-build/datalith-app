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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.*

data class Section(val name: String, val rows: List<BaseRecord>, val summaries: List<BaseSummary>, val board: Int? = null)
data class SelectedCell(val row: BaseRecord, val column: Int)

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
        val group = options.group
        fun visible(items: List<BaseRecord>) = options.apply(items, query)
        if (group >= 0) return visible(rows).groupBy { it.cells[group].text }.toSortedMap().map {
            Section(it.key.ifBlank { "None" }, it.value, emptyList())
        }
        if (groups.isEmpty() || group == -2) return listOf(Section("", visible(rows), emptyList()))
        return groups.mapIndexed { index, g ->
            val start = g.offset.toInt()
            val found = visible(rows.subList(start, start + g.count.toInt()))
            Section(g.label.ifBlank { "None" }, found, g.summaries.takeIf { found.size == g.count.toInt() }.orEmpty(), index)
        }
    }
}

private fun BaseCell.filterValues(): List<String> {
    if (valueType != BaseValueType.LIST) return listOf(text)
    val array = org.json.JSONArray(raw)
    return List(array.length()) { array.optString(it) }.ifEmpty { listOf("") }
}

class BaseOptions {
    val filters = mutableStateMapOf<Int, String>()
    var group by mutableIntStateOf(-1)
    var sort by mutableIntStateOf(-1)
    var descending by mutableStateOf(false)
    val hidden = mutableStateSetOf<Int>()
    val collapsed = mutableStateSetOf<String>()
    val active get() = filters.isNotEmpty() || sort >= 0 || group != -1 || hidden.isNotEmpty()

    fun apply(rows: List<BaseRecord>, query: String): List<BaseRecord> {
        val selected = if (filters.isEmpty()) rows else rows.filter { row ->
            filters.all { (index, value) -> value in row.cells[index].filterValues() }
        }
        if (query.isEmpty() && sort < 0) return selected
        return visibleBaseRows(selected, query, null, "",
            sort.takeIf { it >= 0 }?.toUInt(), descending)
    }

    fun reset() {
        filters.clear()
        group = -1
        sort = -1
        descending = false
        hidden.clear()
        collapsed.clear()
    }
}

class BaseActions(val data: BaseData, val commands: FileCommands, val open: (String) -> Unit) {
    val writer get() = commands.bases
    val selected get() = writer.cell?.input
    val writable get() = commands.folder.writable
    private var moving by mutableStateOf<Pair<BaseRecord, Int>?>(null)

    fun move(row: BaseRecord, column: Int, failed: () -> Unit = {}) {
        if (writer.busy || moving != null) return
        moving = row to column
        writer.moveCard(data, row, column) {
            moving = null
            failed()
        }
    }

    fun boardRows(section: Section): List<BaseRecord> {
        val (row, column) = moving ?: return section.rows
        if (section.board == column) return listOf(row) + section.rows
        return section.rows.filterNot { it.path == row.path }
    }

    fun cell(row: BaseRecord, column: Int) {
        if (selected?.row?.path == row.path && selected?.column == column) return
        if (column == data.first || !writable || !row.cells[column].editable) open(row.path)
        else writer.finishCell { writer.cell = CellDraft(SelectedCell(row, column), data) }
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
    val options = remember(name, source) { BaseOptions() }
    var issue by remember(request) { mutableStateOf<String?>(null) }
    LaunchedEffect(request) {
        try {
            while (request.state() == BaseState.LOADING) delay(40)
            data = withContext(Dispatchers.Default) { request.info()?.let { BaseData(request, it) } }
            if (data == null) issue = request.issue()?.let { "Line ${it.line}: ${it.message}" } ?: "View unavailable."
        } finally {
            if (data?.request !== request) request.cancel()
        }
    }
    val visible = data?.request
    DisposableEffect(visible) { onDispose { if (writer.cell?.data?.request !== visible) visible?.cancel() } }
    val autosave = remember(writer) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (source == NestedScrollSource.UserInput && writer.cell != null) writer.finishCell()
                return Offset.Zero
            }
        }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding().padding(top = Tokens.fib8)) {
        val loaded = data
        if (loaded == null) {
            Box(Modifier.padding(horizontal = Tokens.marginAndroid)) { FileTitle(page.entry) }
            if (issue == null) LinearProgressIndicator(Modifier.fillMaxWidth())
            else {
                Text(issue.orEmpty(), Modifier.padding(Tokens.marginAndroid), color = colors.danger)
                if (commands.folder.writable) TextButton({ yaml = true }) { Text("Edit the YAML File") }
                if (name != null) TextButton({ name = null }) { Text("First view") }
            }
        } else {
            val actions = remember(loaded) { BaseActions(loaded, commands, open) }
            Column(Modifier.weight(1f).nestedScroll(autosave)) {
                BaseContent(page, scroll, actions, options, { name = it; showBars(); scroll.requestScrollToItem(0) }, { yaml = true })
            }
            writer.cell?.let { edit ->
                key(edit) { CellEditor(writer, edit) }
                if (!WindowInsets.isImeVisible) Spacer(Modifier.height(Tokens.barAndroid + 32.dp))
            }
        }
    }
    if (yaml) YamlEditor(page, close = { yaml = false }, saved = { yaml = false; name = null })
}

@Composable
private fun BaseContent(page: Page, scroll: LazyListState, actions: BaseActions, options: BaseOptions, choose: (String) -> Unit, yaml: () -> Unit) {
    val data = actions.data
    var menu by remember { mutableStateOf(false) }
    val graph = remember(data) { GraphControls() }
    val find = LocalFind.current
    SideEffect { find.supportsPull = data.view.kind != BaseKind.GRAPH }
    val sections by remember(data, options) { derivedStateOf { data.sections(options, find.query) } }
    Column(Modifier.padding(horizontal = Tokens.fib13)) {
        if (data.view.kind != BaseKind.GRAPH) FindField(find)
        ViewTitle(page) {
            if (data.view.kind == BaseKind.GRAPH) IconButton({ graph.fitting++ }) { PixelIcon("fit", "Fit") }
            FilterButton(options.active) { actions.writer.finishCell { menu = true } }
        }
        ViewPicker(data) { name -> actions.writer.finishCell { find.close(); choose(name) } }
        FilterChips(options.filters.entries.associate { (index, value) ->
            (data.names[index] + " · " + value.ifBlank { "–" }) to { options.filters.remove(index); Unit }
        })
        if (data.info.omitted > 0u) Text("${data.info.omitted} rows omitted", style = styles.caption)
    }
    when (data.view.kind) {
        BaseKind.KANBAN -> Board(actions, sections, options, scroll)
        BaseKind.CARDS -> CardGrid(actions, sections, options, scroll)
        BaseKind.GRAPH -> Graph(actions, graph)
        else -> Records(actions, sections, options, scroll)
    }
    if (menu && data.view.kind == BaseKind.GRAPH) ModalBottomSheet({ menu = false }) {
        TextButton({ menu = false; find.visible = true }) { Text("Find a Note") }
        if (actions.writable) TextButton({ menu = false; yaml() }) { Text("Edit the YAML File") }
    } else if (menu) ViewOptions(data, options, actions.writable, { menu = false }, yaml)
}

@Composable
private fun ViewPicker(data: BaseData, choose: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.clickable { menu = true }.heightIn(min = Tokens.rowAndroid).padding(horizontal = Tokens.fib8),
            horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            PixelIcon(data.view.icon, small = true)
            Text(data.view.name, style = styles.uiStrong)
            PixelIcon("chevron-down", "Choose view", small = true)
        }
        DropdownMenu(menu, { menu = false }) {
            data.views.forEach { view ->
                DropdownMenuItem({ Text(view.name) }, { menu = false; if (view.name != data.view.name) choose(view.name) },
                    leadingIcon = { PixelIcon(if (view.name == data.view.name) "check" else view.icon) })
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

@Composable
private fun ViewOptions(data: BaseData, options: BaseOptions, writable: Boolean, close: () -> Unit, yaml: () -> Unit) {
    val fields = mapOf(-1 to "From File") + data.names.indices.associateWith { data.names[it] }
    ModalBottomSheet(close, sheetState = expandedSheet()) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.marginAndroid)) {
            BaseFilters(data, options)
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChoiceMenu("Sort By · " + fields[options.sort], fields) { options.sort = it }
                if (options.sort >= 0) IconButton({ options.descending = !options.descending }) {
                    PixelIcon(if (options.descending) "arrow-down" else "arrow-up", "Reverse")
                }
            }
            if (data.view.kind != BaseKind.KANBAN) {
                val groups = mapOf(-1 to "From File", -2 to "None") + fields
                ChoiceMenu("Group By · " + groups[options.group], groups) {
                    if (options.group != it) options.collapsed.clear()
                    options.group = it
                }
            }
            Text("Columns", style = styles.uiStrong)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                data.names.forEachIndexed { index, label ->
                    FilterChip(index !in options.hidden, {
                        if (!options.hidden.remove(index)) options.hidden.add(index)
                    }, { Text(label) }, enabled = index != data.first)
                }
            }
            val find = LocalFind.current
            if (options.active) TextButton({ options.reset(); find.close() }) { Text("Reset") }
            if (writable) TextButton({ close(); yaml() }) { Text("Edit the YAML File") }
            Button(close, Modifier.align(Alignment.End)) { Text("Done") }
        }
    }
}

@Composable
private fun BaseFilters(data: BaseData, options: BaseOptions) {
    var column by remember { mutableStateOf(options.filters.keys.firstOrNull()) }
    val fields = data.names.indices.associateWith { data.names[it] }
    val index = column
    MenuChoice("Filter", fields[index] ?: "All", fields) { column = it }
    if (index == null) return
    val values = remember(data, index) {
        data.rows.flatMap { it.cells[index].filterValues() }.distinct().sortedWith(String.CASE_INSENSITIVE_ORDER)
    }
    val selected = options.filters[index]?.ifBlank { "–" } ?: "All"
    val choices = mapOf<String?, String>(null to "All") + values.associateWith { it.ifBlank { "–" } }
    MenuChoice("Value", selected, choices) {
        if (it == null) options.filters.remove(index) else options.filters[index] = it
    }
}
