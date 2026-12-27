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
import androidx.compose.ui.text.style.TextDecoration
import java.time.LocalDate
import java.time.format.DateTimeFormatter

fun shortDate(value: String): String = runCatching {
    val date = LocalDate.parse(value)
    when (date) {
        LocalDate.now() -> "Today"
        LocalDate.now().plusDays(1) -> "Tomorrow"
        else -> date.format(DateTimeFormatter.ofPattern("d MMM"))
    }
}.getOrDefault(value)

enum class Deadline(val label: String) {
    All("All"), Overdue("Overdue"), Today("Today"), Week("Next 7 days"), Month("This month"), None("No due date");

    fun accepts(value: String, today: LocalDate): Boolean = when (this) {
        All -> true
        None -> value.isEmpty()
        Overdue -> value.isNotEmpty() && value < today.toString()
        Today -> value == today.toString()
        Week -> value >= today.toString() && value < today.plusDays(7).toString()
        Month -> value.startsWith(today.toString().take(7))
    }
}

class TaskOptions {
    var status by mutableStateOf(TextKey.ALL)
    var priority by mutableStateOf("")
    var project by mutableStateOf("")
    var context by mutableStateOf("")
    var due by mutableStateOf(Deadline.All)
    var sort by mutableStateOf(TextKey.FILE_ORDER)
    var reverse by mutableStateOf(false)
    val collapsed = mutableStateSetOf<ULong>()
    val filters get() = buildMap<String, () -> Unit> {
        if (status != TextKey.ALL) put(if (status == TextKey.COMPLETED) "Done" else "To do") { status = TextKey.ALL }
        if (priority.isNotEmpty()) put(priority) { priority = "" }
        if (project.isNotEmpty()) put(project) { project = "" }
        if (context.isNotEmpty()) put(context) { context = "" }
        if (due != Deadline.All) put(due.label) { due = Deadline.All }
    }

    private fun matches(row: TaskRow, today: LocalDate): Boolean {
        val tags = row.tags.split(' ')
        return (priority.isEmpty() || row.priority == priority) &&
            (project.isEmpty() || project in tags) && (context.isEmpty() || context in tags) &&
            due.accepts(row.due, today)
    }

    fun rows(source: String, query: String, doneLast: Boolean): TaskList {
        val parsed = tasksCollapsed(source, status, "", sort, reverse, query, collapsed.toList())
        val today = LocalDate.now()
        val visible = parsed.rows.filter { matches(it, today) }
        if (!doneLast) return parsed.copy(rows = visible)
        val groups = mutableListOf<MutableList<TaskRow>>()
        visible.forEach {
            if (it.depth == 0uL || groups.isEmpty()) groups.add(mutableListOf())
            groups.last().add(it)
        }
        return parsed.copy(rows = groups.sortedBy { it.first().done }.flatten())
    }
}

@Composable
fun TaskPage(page: Page, scroll: LazyListState, adding: Boolean, setAdding: (Boolean) -> Unit) {
    val source = page.text.orEmpty()
    val options = remember { TaskOptions() }
    val commands = LocalFiles.current
    val writable = commands.folder.writable
    val find = LocalFind.current
    val doneLast = LocalPreferences.current.doneLast
    val parsed by remember(source, doneLast) { derivedStateOf { options.rows(source, find.query, doneLast) } }
    val toolbar = with(androidx.compose.ui.platform.LocalDensity.current) { Tokens.barAndroid.roundToPx() }
    LaunchedEffect(find.flash) {
        val term = find.flash?.query ?: return@LaunchedEffect
        val index = parsed.rows.indexOfFirst { it.description.contains(term, true) || it.tags.contains(term, true) }
        if (index >= 0) scroll.scrollToItem(index + 1, -toolbar)
    }
    var selected by remember { mutableStateOf<TaskRow?>(null) }
    var filter by remember { mutableStateOf(false) }
    val rows = remember(source, filter, adding) {
        if (filter || adding) tasks(source, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows else emptyList()
    }
    LazyColumn(Modifier.fillMaxSize().safeDrawingPadding(), state = scroll,
        contentPadding = PaddingValues(horizontal = Tokens.fib13, vertical = Tokens.fib8)
    ) {
        item {
            FindField(find)
            ViewTitle(page) {
                Box {
                    FilterButton(options.filters.isNotEmpty()) { filter = true }
                    if (filter) TaskFilters(options, rows) { filter = false }
                }
                if (commands.folder.writable) IconButton({ setAdding(true) }, enabled = writable) {
                    PixelIcon("todo-plus", "Add a task")
                }
            }
            Text(parsed.progress.replace("complete", "done"), Modifier.padding(Tokens.fib8), colors.textMuted, style = styles.caption)
            FilterChips(options.filters)
            if (parsed.parseErrors.isNotEmpty()) Text("Unreadable lines: " +
                parsed.parseErrors.joinToString { (it + 1u).toString() }, color = colors.danger)
        }
        items(parsed.rows, key = { it.line.toLong() }) { row ->
            TaskItem(row, writable, options, { selected = row }) {
                commands.folder.ui.tasks.change(page) { toggleTask(it, row.line, LocalDate.now().toString()) }
            }
        }
        item { Spacer(Modifier.height(Tokens.barAndroid * 2)) }
    }
    if (adding) NewTask(page, rows) { setAdding(false) }
    selected?.let { EditTask(page, it) { selected = null } }
}

@Composable
fun ViewTitle(page: Page, tools: @Composable RowScope.() -> Unit) {
    Row(Modifier.fillMaxWidth().padding(start = Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { FileTitle(page.entry) }
        tools()
    }
}

@Composable
fun FilterButton(active: Boolean, click: () -> Unit) {
    IconButton(click) {
        BadgedBox(badge = { if (active) Badge(containerColor = colors.accent) }) {
            PixelIcon("funnel", "Filter")
        }
    }
}

@Composable
fun FilterChips(filters: Map<String, () -> Unit>) {
    if (filters.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(Tokens.fib5)) {
        filters.forEach { (name, clear) ->
            InputChip(true, clear, { Text(name) }, trailingIcon = { PixelIcon("close", "Remove", small = true) })
        }
    }
}

@Composable
fun priorityColor(priority: String) = when (priority) {
    "A" -> colors.prioAInk
    "B" -> colors.prioBInk
    "C" -> colors.prioCInk
    "D" -> colors.prioDInk
    "E" -> colors.prioEInk
    else -> colors.textMuted
}

@Composable
private fun TaskItem(row: TaskRow, writable: Boolean, options: TaskOptions, edit: () -> Unit, toggle: () -> Unit) {
    HorizontalDivider(color = colors.hairline)
    Row(Modifier.fillMaxWidth().clickable(enabled = writable, onClick = edit)
        .padding(start = Tokens.fib21 * row.depth.toInt(), top = Tokens.fib3, bottom = Tokens.fib3)) {
        Checkbox(row.done, { toggle() }, enabled = writable)
        if (row.priority.isNotEmpty()) Text(row.priority, Modifier.padding(top = 12.dp, end = 7.dp),
            color = priorityColor(row.priority), style = styles.uiStrong)
        Column(Modifier.weight(1f).padding(vertical = 12.dp)) {
            Text(highlighted(androidx.compose.ui.text.AnnotatedString(row.description)), color = if (row.done) colors.textMuted else colors.text,
                textDecoration = if (row.done) TextDecoration.LineThrough else null)
            if (row.tags.isNotEmpty()) Text(row.tags, color = colors.textMuted, style = styles.uiSecondary)
        }
        Column(Modifier.padding(top = 12.dp, start = 6.dp, end = 6.dp), horizontalAlignment = Alignment.End) {
            if (row.due.isNotEmpty()) Text(shortDate(row.due), style = styles.uiSecondary,
                color = if (!row.done && row.due < LocalDate.now().toString()) colors.danger else colors.text)
            if (row.date.isNotEmpty()) Text("created " + shortDate(row.date), color = colors.textMuted, style = styles.caption)
            if (row.hasChildren) {
                val folded = row.line in options.collapsed
                IconButton({ if (folded) options.collapsed.remove(row.line) else options.collapsed.add(row.line) }) {
                    PixelIcon(if (folded) "chevron-right" else "chevron-down", "Subtasks", small = true)
                }
            }
        }
    }
}
