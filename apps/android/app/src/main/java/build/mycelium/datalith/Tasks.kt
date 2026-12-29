@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.animation.core.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.compositeOver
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
internal fun TaskPage(page: Page, scroll: LazyListState, editor: TaskEditor) {
    val source = page.text.orEmpty()
    val options = LocalFiles.current.folder.ui.tabs.current.taskOptions(page.entry.path)
    LaunchedEffect(source.lineSequence().count()) { options.collapsed.clear() }
    val commands = LocalFiles.current
    val writable = commands.folder.writable
    val find = LocalFind.current
    val doneLast = LocalPreferences.current.doneLast
    val parsed by remember(source, doneLast, options, find) { derivedStateOf { options.rows(source, find.query, doneLast) } }
    var target by remember { mutableStateOf<ULong?>(null) }
    LaunchedEffect(find.flash) {
        target = null
        val passage = find.flash ?: return@LaunchedEffect
        options.reset()
        options.collapsed.clear()
        val index = passage.taskIndex(source, parsed.rows)
        target = parsed.rows.getOrNull(index)?.line
        scroll.requestScrollToItem(index + 1, if (index < 0) 0 else -(scroll.layoutInfo.viewportSize.height * .35f).toInt())
    }
    val form = editor.form
    val added = editor.added
    val flash = remember { Animatable(0f) }
    LaunchedEffect(added, form?.child) {
        if (added != null || form?.child == true) {
            options.clearFilters()
            options.collapsed.clear()
            find.close()
        }
        if (added != null) {
            flash.snapTo(.18f)
            flash.animateTo(0f, tween(1600))
            editor.added = null
        }
    }
    val rows = parsed.rows
    val keyedRows = remember(rows) {
        val counts = mutableMapOf<String, Int>()
        rows.map {
            val label = it.description + "\u0000" + it.tags
            val number = counts.getOrDefault(label, 0)
            counts[label] = number + 1
            "$number:$label" to it
        }
    }
    val ghostAfter = remember(form, source, rows) {
        if (form?.child == true) {
            val parent = checkNotNull(form.line)
            val end = childPosition(source, parent) ?: parent + 1uL
            rows.lastOrNull { it.line in parent..<end }?.line
        } else null
    }
    var height by remember { mutableIntStateOf(0) }
    val selected = ghostAfter ?: form?.line ?: added
    val index = rows.indexOfFirst { it.line == selected }
    RevealTask(scroll, height, index, form, added)
    val motion = MaterialTheme.motionScheme
    val space = with(androidx.compose.ui.platform.LocalDensity.current) { (height / 2).toDp() }
    val bottom = if (form == null) pageBottom() else Tokens.fib8
    val insets = when {
        form == null || form.option == Option.Date -> Modifier
        else -> Modifier.navigationBarsPadding().windowInsetsPadding(WindowInsets.ime.union(WindowInsets.imeAnimationTarget))
    }
    BoxWithConstraints(Modifier.fillMaxSize().listInsets().then(insets)) {
        val compact = maxHeight < 210.dp && maxWidth > 540.dp
        val maxBar = if (compact) (maxHeight - 48.dp).coerceAtLeast(58.dp) else maxHeight * .8f
        Column {
            LazyColumn(Modifier.fillMaxWidth().weight(1f).onSizeChanged { height = it.height }
                .taskBackground(editor), state = scroll,
                contentPadding = PaddingValues(vertical = Tokens.fib8)
            ) {
                item {
                    FindField(find)
                    ViewTitle(page) { TaskTools(page) { editor.select() } }
                    Column(Modifier.padding(horizontal = Tokens.marginAndroid)) { TaskStatus(parsed, options) }
                }
                items(keyedRows, key = { it.first }) { (_, row) ->
                    Column(Modifier.animateItem(motion.fastEffectsSpec(), motion.fastSpatialSpec(), motion.fastEffectsSpec())
                        .padding(start = Tokens.marginAndroid - (Tokens.rowAndroid - Tokens.checkbox) / 2, end = Tokens.fib8)) {
                        TaskLine(row, editor, options, writable, target, flash)
                        if (row.line == ghostAfter && form != null && !form.busy) ChildPreview(form)
                    }
                }
                item { Spacer(Modifier.height(if (form != null || target != null || added != null) maxOf(bottom, space) else bottom)) }
            }
            if (form != null) TaskComposer(editor, form, allTasks(source), Modifier.heightIn(max = maxBar), compact)
        }
    }
    if (options.filterOpen) TaskFilters(options, allTasks(source)) { options.filterOpen = false }
}

@Composable
private fun TaskLine(row: TaskRow, editor: TaskEditor, options: TaskOptions, writable: Boolean,
    target: ULong?, flash: Animatable<Float, AnimationVector1D>) {
    val accent = colors.accent
    val editing = editor.form?.takeIf { it.editing && it.line == row.line }
    val tint = when {
        editing != null -> Modifier.taskSelection()
        row.line == target -> Modifier.passageTint(LocalFind.current)
        row.line == editor.added -> Modifier.drawBehind { drawRect(accent.copy(alpha = flash.value)) }
        else -> Modifier
    }
    Box(tint) {
        TaskItem(editing?.preview(row) ?: row, writable, options, row.line == editor.added || editing != null, { editor.select(row) }) {
            editor.toggle(row)
        }
    }
}

@Composable
private fun RevealTask(scroll: LazyListState, height: Int, index: Int, form: TaskForm?, added: ULong?) {
    LaunchedEffect(index, height, form, added) {
        if (index < 0 || height == 0) return@LaunchedEffect
        withFrameNanos { }
        val visible = scroll.layoutInfo.visibleItemsInfo.find { it.index == index + 1 }
        if (visible == null || visible.offset < 0 || visible.offset + visible.size > scroll.layoutInfo.viewportEndOffset) {
            val offset = when {
                visible == null -> -height / 4
                visible.size > height -> if (form?.child == true) visible.size - height else 0
                else -> (visible.size - height) / 2
            }
            scroll.scrollToItem(index + 1, offset)
        }
    }
}

private fun Modifier.taskBackground(editor: TaskEditor): Modifier {
    if (editor.form == null) return this
    return pointerInput(editor) {
        awaitEachGesture {
            awaitFirstDown()
            if (waitForUpOrCancellation() != null) editor.keep()
        }
    }
}

@Composable
private fun Modifier.taskSelection(): Modifier {
    val accent = colors.accent
    return drawBehind {
        drawRect(accent.copy(alpha = .10f))
        drawRect(accent, size = androidx.compose.ui.geometry.Size(3.dp.toPx(), size.height))
    }.semantics { selected = true }
}

private fun TaskForm.preview(row: TaskRow): TaskRow {
    val tags = fields.copy(title = "", due = "").body()
    return row.copy(description = fields.title, tags = tags, priority = fields.priority, due = fields.due)
}

@Composable
private fun ChildPreview(form: TaskForm) {
    val parent = form.row ?: return
    val indent = Tokens.fib21 * (parent.depth.toInt() + 1)
    Row(Modifier.fillMaxWidth().padding(start = indent).taskSelection(), verticalAlignment = Alignment.CenterVertically) {
        TaskMark(false, Modifier.size(Tokens.rowAndroid))
        val title = form.fields.title
        Text(title.ifEmpty { "Subtask" }, style = styles.ui, color = if (title.isEmpty()) colors.textMuted else colors.text)
    }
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
    Row(Modifier.fillMaxWidth().padding(start = Tokens.marginAndroid, end = Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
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
    FlowRow(Modifier.fillMaxWidth().animateContentSize(MaterialTheme.motionScheme.fastSpatialSpec()), horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        filters.forEach { (name, clear) ->
            InputChip(true, clear, { Text(name) }, trailingIcon = { PixelIcon("close", "Remove", small = true) })
        }
    }
}

@Composable
internal fun taskChipColors(priority: String? = null): SelectableChipColors {
    val tint = colors.accent.copy(alpha = colors.tintSoft.alpha).compositeOver(colors.surface)
    val letter = priority?.let { priorityColor(it).readableOn(colors.surfaceControl) }
    val ink = letter?.takeIf { contrast(it, tint) >= 4.5f } ?: colors.textSelected.readableOn(tint)
    return FilterChipDefaults.filterChipColors(
        labelColor = letter ?: colors.text, selectedContainerColor = tint, selectedLabelColor = ink,
    )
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
private fun TaskItem(row: TaskRow, writable: Boolean, options: TaskOptions, tinted: Boolean, edit: () -> Unit, toggle: () -> Unit) {
    val stacked = largeInterfaceText
    HorizontalDivider(color = colors.hairline)
    Row(Modifier.fillMaxWidth().clickable(enabled = writable, onClick = edit)
        .padding(start = Tokens.fib21 * row.depth.toInt(), top = Tokens.fib3, bottom = Tokens.fib3)) {
        val firstLine = with(androidx.compose.ui.platform.LocalDensity.current) { styles.ui.lineHeight.toDp() }
        val mark = Modifier.width(Tokens.rowAndroid).height(maxOf(Tokens.rowAndroid, firstLine + 24.dp))
        TaskMark(row.done, mark, enabled = writable, toggle = toggle)
        if (row.priority.isNotEmpty()) Text(row.priority, Modifier.alignByBaseline().padding(top = 12.dp, end = Tokens.fib8),
            color = priorityColor(row.priority), style = styles.uiStrong)
        Column(Modifier.weight(1f).alignByBaseline().padding(vertical = 12.dp)) {
            var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
            val ink = if (row.done) colors.textMuted else colors.text
            Text(highlighted(androidx.compose.ui.text.AnnotatedString(row.description)), Modifier.strike(row.done, ink) { layout },
                color = ink, onTextLayout = { layout = it })
            if (row.tags.isNotEmpty()) Text(row.tags, color = colors.textMuted, style = styles.uiSecondary)
            if (stacked) TaskDates(row, tinted)
        }
        if (!stacked) TaskDates(row, tinted, Modifier.alignByBaseline()
            .padding(top = 12.dp, start = Tokens.fib8, end = Tokens.fib8))
        if (row.hasChildren) {
            val folded = row.line in options.collapsed
            IconButton(
                onClick = { if (folded) options.collapsed.remove(row.line) else options.collapsed.add(row.line) },
                modifier = Modifier.size(Tokens.rowAndroid),
            ) {
                PixelIcon(if (folded) "chevron-right" else "chevron-down",
                    if (folded) "Show Subtasks" else "Hide Subtasks", small = true)
            }
        }
    }
}


@Composable
private fun TaskDates(row: TaskRow, tinted: Boolean, modifier: Modifier = Modifier) {
    Column(modifier, horizontalAlignment = if (largeInterfaceText) Alignment.Start else Alignment.End) {
        if (row.due.isNotEmpty()) {
            val overdue = !row.done && row.due < LocalDate.now().toString()
            val background = if (tinted) colors.accent.copy(alpha = .18f).compositeOver(colors.surface) else colors.surface
            val danger = colors.danger.readableOn(background)
            Text(shortDate(row.due), style = styles.uiSecondary, color = if (overdue) danger else colors.text)
        }
        if (row.date.isNotEmpty()) Text("created " + shortDate(row.date), color = colors.textMuted, style = styles.caption)
    }
}

@Composable
private fun TaskStatus(parsed: TaskList, options: TaskOptions) {
    Text(parsed.progress.replace("complete", "done"), Modifier.padding(top = Tokens.fib2, bottom = Tokens.fib8 + Tokens.fib2),
        colors.textMuted, style = styles.caption)
    FilterChips(options.filters)
    if (parsed.rows.isEmpty()) Text("No tasks found.", Modifier.padding(vertical = Tokens.fib13), color = colors.textMuted)
    if (parsed.parseErrors.isNotEmpty()) Text("Unreadable lines: " +
        parsed.parseErrors.joinToString { (it + 1u).toString() }, color = colors.danger.readableOn(colors.surface))
}
