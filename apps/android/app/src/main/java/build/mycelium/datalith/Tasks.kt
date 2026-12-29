@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.animation.core.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.compose.animation.animateContentSize
import androidx.compose.ui.text.TextLayoutResult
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
    All("All"), Overdue("Overdue"), Today("Today"), Week("Next 7 Days"), Month("This Month"),
    Later("After This Month"), None("No Due Date");

    fun bounds(today: LocalDate): Pair<String, String> {
        val month = today.withDayOfMonth(1)
        return when (this) {
            All, None -> "" to ""
            Overdue -> "" to today.toString()
            Today -> today.toString() to today.plusDays(1).toString()
            Week -> today.toString() to today.plusWeeks(1).toString()
            Month -> month.toString() to month.plusMonths(1).toString()
            Later -> month.plusMonths(1).toString() to ""
        }
    }
}

class TaskOptions {
    var filterOpen by mutableStateOf(false)
    var status by mutableStateOf(TextKey.ALL)
    var priority by mutableStateOf("")
    var project by mutableStateOf("")
    var context by mutableStateOf("")
    var due by mutableStateOf(Deadline.All)
    var sort by mutableStateOf(TextKey.FILE_ORDER)
    var reverse by mutableStateOf(false)
    val collapsed = mutableStateSetOf<ULong>()
    val filters get() = buildMap<String, () -> Unit> {
        if (status != TextKey.ALL) put(if (status == TextKey.COMPLETED) "Done" else "To Do") { status = TextKey.ALL }
        if (priority.isNotEmpty()) put("Priority $priority") { priority = "" }
        if (project.isNotEmpty()) put(project) { project = "" }
        if (context.isNotEmpty()) put(context) { context = "" }
        if (due != Deadline.All) put(due.label) { due = Deadline.All }
    }

    val active get() = filters.isNotEmpty() || sort != TextKey.FILE_ORDER || reverse

    fun clearFilters() {
        status = TextKey.ALL
        priority = ""
        project = ""
        context = ""
        due = Deadline.All
    }

    fun reset() {
        clearFilters()
        sort = TextKey.FILE_ORDER
        reverse = false
    }

    fun rows(source: String, query: String, doneLast: Boolean): TaskList {
        val (from, before) = due.bounds(LocalDate.now())
        val options = TaskViewOptions(project, context, from, before, due == Deadline.None, doneLast)
        return tasksCollapsed(source, status, priority, sort, reverse, query,
            if (query.isEmpty()) collapsed.toList() else emptyList(), options)
    }
}

private fun Passage.taskIndex(source: String, rows: List<TaskRow>): Int {
    val lines = source.lines()
    val terms = query.split(Regex("\\s+"))
    val items = rows.map { lines.getOrNull(it.line.toInt()).orEmpty() }
    val exact = items.indexOfFirst { it.contains(query, true) }
    if (exact >= 0) return exact
    val every = items.indexOfFirst { line -> terms.all { line.contains(it, true) } }
    if (every >= 0) return every
    return items.indexOfFirst { it.contains(excerpt, true) && snippet.contains(it, true) }
}

@Composable
fun TaskPage(page: Page, scroll: LazyListState, adding: Boolean, setAdding: (Boolean) -> Unit) {
    val source = page.text.orEmpty()
    val options = LocalFiles.current.folder.ui.tabs.current.taskOptions(page.entry.path)
    LaunchedEffect(source.lineSequence().count()) { options.collapsed.clear() }
    val commands = LocalFiles.current
    val writable = commands.folder.writable
    val find = LocalFind.current
    val doneLast = LocalPreferences.current.doneLast
    val parsed = remember(source, doneLast, options, find) { derivedStateOf { options.rows(source, find.query, doneLast) } }.value
    var target by remember { mutableStateOf<ULong?>(null) }
    LaunchedEffect(find.flash) {
        target = null
        val passage = find.flash ?: return@LaunchedEffect
        options.reset()
        options.collapsed.clear()
        val index = passage.taskIndex(source, parsed.rows)
        target = parsed.rows.getOrNull(index)?.line
        scroll.scrollToItem(index + 1, if (index < 0) 0 else -(scroll.layoutInfo.viewportSize.height * .35f).toInt())
    }
    var selected by remember { mutableStateOf<TaskRow?>(null) }
    var added by remember { mutableStateOf<ULong?>(null) }
    var height by remember { mutableIntStateOf(0) }
    val flash = remember { Animatable(0f) }
    LaunchedEffect(added) {
        val line = added ?: return@LaunchedEffect
        withFrameNanos { }
        val index = parsed.rows.indexOfFirst { it.line == line }
        if (index >= 0) {
            scroll.scrollToItem(index + 1, -height / 2)
            flash.snapTo(.33f)
            flash.animateTo(0f, tween(1600))
        }
        added = null
    }
    val keyedRows = remember(parsed.rows) {
        val counts = mutableMapOf<String, Int>()
        parsed.rows.map {
            val label = it.description + "\u0000" + it.tags
            val number = counts.getOrDefault(label, 0)
            counts[label] = number + 1
            "$number:$label" to it
        }
    }
    val motion = MaterialTheme.motionScheme
    val space = with(androidx.compose.ui.platform.LocalDensity.current) { (height / 2).toDp() }
    val bottom = listBottom() + Tokens.barAndroid * 2
    val insets = if (adding) Modifier.safeDrawingPadding().padding(bottom = 128.dp) else Modifier.listInsets()
    LazyColumn(Modifier.fillMaxSize().then(insets).onSizeChanged { height = it.height }, state = scroll,
        contentPadding = PaddingValues(horizontal = Tokens.fib13, vertical = Tokens.fib8)
    ) {
        item {
            FindField(find)
            ViewTitle(page) { TaskTools(page) { setAdding(!adding) } }
            TaskStatus(parsed, options)
        }
        items(keyedRows, key = { it.first }) { (_, row) ->
            val accent = colors.accent
            val tint = when (row.line) {
                target -> Modifier.passageTint(find)
                added -> Modifier.drawBehind { drawRect(accent.copy(alpha = flash.value)) }
                else -> Modifier
            }
            Column(tint.animateItem(motion.fastEffectsSpec(), motion.fastSpatialSpec(), motion.fastEffectsSpec())) {
                TaskItem(row, writable, options, { selected = row }) {
                    commands.folder.ui.tasks.change(page) { toggleTask(it, row.line, LocalDate.now().toString()) }
                }
            }
        }
        item { Spacer(Modifier.height(maxOf(bottom, space))) }
    }
    if (options.filterOpen) TaskFilters(options, allTasks(source)) { options.filterOpen = false }
    if (adding) NewTask(page, allTasks(source), {
        options.clearFilters()
        find.close()
        added = it
    }) { setAdding(false) }
    selected?.let { EditTask(page, it) { selected = null } }
}

@Composable
private fun allTasks(source: String) = remember(source) {
    tasks(source, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows
}

@Composable
fun TaskTools(page: Page, add: () -> Unit) {
    val folder = LocalFiles.current.folder
    val options = folder.ui.tabs.current.taskOptions(page.entry.path)
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    FilterButton(options.active) {
        focus.clearFocus()
        options.filterOpen = true
    }
    if (folder.writable) IconButton(add) { PixelIcon("todo-plus", "Add a Task") }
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
    FlowRow(Modifier.fillMaxWidth().animateContentSize(MaterialTheme.motionScheme.fastSpatialSpec()), horizontalArrangement = Arrangement.spacedBy(Tokens.fib5)) {
        filters.forEach { (name, clear) ->
            InputChip(true, clear, { Text(name) }, trailingIcon = { PixelIcon("close", "Remove", small = true) })
        }
    }
}

@Composable
internal fun taskChipColors(priority: String? = null): SelectableChipColors {
    val tint = colors.accent.copy(alpha = colors.tintSoft.alpha).compositeOver(colors.surface)
    val letter = priority?.let { priorityColor(it) }
    val ink = letter?.takeIf { contrast(it, tint) >= 4.5f } ?: readableLink(colors.textLink, tint)
    return FilterChipDefaults.filterChipColors(
        labelColor = letter ?: colors.text, selectedContainerColor = tint, selectedLabelColor = ink,
    )
}

private fun readableLink(link: Color, tint: Color): Color {
    if (contrast(link, tint) >= 4.5f) return link
    val target = if (contrast(Color.Black, tint) > contrast(Color.White, tint)) Color.Black else Color.White
    for (step in 1..9) {
        val candidate = lerp(link, target, step / 10f)
        if (contrast(candidate, tint) >= 4.5f) return candidate
    }
    return target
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
        val change = toggleAction(row.done, toggle)
        Checkbox(row.done, { change() }, enabled = writable)
        if (row.priority.isNotEmpty()) Text(row.priority, Modifier.padding(top = 12.dp, end = 7.dp),
            color = priorityColor(row.priority), style = styles.uiStrong)
        Column(Modifier.weight(1f).padding(vertical = 12.dp)) {
            var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
            val ink = if (row.done) colors.textMuted else colors.text
            Text(highlighted(androidx.compose.ui.text.AnnotatedString(row.description)), Modifier.strike(row.done, ink) { layout },
                color = ink, onTextLayout = { layout = it })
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


@Composable
private fun TaskStatus(parsed: TaskList, options: TaskOptions) {
    Text(parsed.progress.replace("complete", "done"), Modifier.padding(horizontal = Tokens.fib8, vertical = Tokens.fib2), colors.textMuted, style = styles.caption)
    FilterChips(options.filters)
    if (parsed.rows.isEmpty()) Text("No tasks found.", Modifier.padding(Tokens.fib13), color = colors.textMuted)
    if (parsed.parseErrors.isNotEmpty()) Text("Unreadable lines: " +
        parsed.parseErrors.joinToString { (it + 1u).toString() }, color = colors.danger)
}
