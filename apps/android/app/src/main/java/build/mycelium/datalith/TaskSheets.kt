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
import androidx.compose.ui.focus.*
import java.time.LocalDate
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.KeyboardOptions

internal val priorities = listOf("", "A", "B", "C", "D", "E")
internal fun List<TaskRow>.tags(prefix: String) = flatMap { it.tags.split(" ") }.filter { it.startsWith(prefix) }.distinct().sorted()

@Composable
fun <T> ChoiceMenu(label: String, choices: Map<T, String>, pick: (T) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        AssistChip({ open = true }, { Text(label) }, trailingIcon = { PixelIcon("chevron-down", small = true) })
        DropdownMenu(open, { open = false }) {
            choices.forEach { (key, name) ->
                DropdownMenuItem({ Text(name) }, { open = false; pick(key) })
            }
        }
    }
}

@Composable
fun TaskFilters(options: TaskOptions, rows: List<TaskRow>, close: () -> Unit) {
    val sort = mapOf(TextKey.FILE_ORDER to "File order", TextKey.PRIORITY to "Priority", TextKey.DATE to "Created",
        TextKey.DUE_DATE to "Due Date", TextKey.DESCRIPTION to "Description", TextKey.PROJECT to "Project",
        TextKey.CONTEXT to "Context")
    DropdownMenu(true, close, Modifier.width(296.dp), shape = MaterialTheme.shapes.large,
        containerColor = colors.surfaceControl) {
        Column(Modifier.padding(horizontal = Tokens.fib13)) {
            Text("Show", style = styles.uiSecondary, color = colors.textMuted)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                mapOf(TextKey.ALL to "All", TextKey.INCOMPLETE to "To Do", TextKey.COMPLETED to "Done").forEach { (key, title) ->
                    FilterChip(options.status == key, { options.status = key }, { Text(title) })
                }
            }
            Text("Priority", style = styles.uiSecondary, color = colors.textMuted)
            Row {
                priorities.forEach { p ->
                    val active = p == options.priority
                    TextButton({ options.priority = p }, Modifier.weight(1f), contentPadding = PaddingValues(0.dp),
                        colors = ButtonDefaults.textButtonColors(
                            containerColor = if (active) colors.accent else colors.surfaceSunken,
                            contentColor = if (active) colors.textOnAccent else priorityColor(p))) {
                        Text(p.ifEmpty { "All" })
                    }
                }
            }
            TaskFilter("Project", options.project, rows.tags("+")) { options.project = it }
            TaskFilter("Context", options.context, rows.tags("@")) { options.context = it }
            MenuChoice("Due Date", options.due.label, Deadline.entries.associateWith { it.label }) { options.due = it }
            HorizontalDivider()
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) {
                    MenuChoice("Sort By", sort.getValue(options.sort), sort) { options.sort = it }
                }
                IconButton({ options.reverse = !options.reverse }) {
                    PixelIcon(if (options.reverse) "arrow-down" else "arrow-up", "Reverse Order")
                }
            }
            if (options.active) TextButton(options::reset) { Text("Reset") }
        }
    }
}

@Composable
private fun TaskFilter(title: String, selected: String, values: List<String>, pick: (String) -> Unit) {
    if (values.isNotEmpty()) MenuChoice(title, selected.ifEmpty { "All" }, mapOf("" to "All") + values.associateWith { it }, pick)
}

@Composable
fun <T> MenuChoice(title: String, value: String, choices: Map<T, String>, pick: (T) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.fillMaxWidth().clickable { open = true }.heightIn(min = Tokens.rowAndroid),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            Text(title, Modifier.weight(1f))
            Text(value, Modifier.widthIn(max = 125.dp), color = colors.textMuted, maxLines = 1, style = styles.uiSecondary)
            PixelIcon("chevron-right", small = true)
        }
        DropdownMenu(open, { open = false }, shape = MaterialTheme.shapes.large) {
            choices.forEach { (key, name) ->
                DropdownMenuItem({ Text(name) }, { open = false; pick(key) })
            }
        }
    }
}

@Composable
fun TaskCalendar(date: String, select: (String) -> Unit) {
    val initial = remember { runCatching { LocalDate.parse(date).toEpochDay() * 86400000L }.getOrNull() }
    val state = rememberDatePickerState(initial)
    val choose by rememberUpdatedState(select)
    LaunchedEffect(state) {
        var last = initial
        snapshotFlow { state.selectedDateMillis }.collect { day ->
            if (day != null && day != last) choose(LocalDate.ofEpochDay(day / 86400000L).toString())
            last = day
        }
    }
    DatePicker(state, title = null, headline = null, showModeToggle = false)
}

private data class TaskFields(val title: String, val priority: String, val due: String, val child: String = "")

private class TaskForm(val page: Page, val row: TaskRow, val writes: TaskWrites, val close: () -> Unit) {
    private var source = page.text.orEmpty()
    private var saved = TaskFields(taskDescription(source, row.line) ?: row.description, row.priority, row.due)
    var fields by mutableStateOf(saved)
    var error by mutableStateOf<String?>(null)
    var busy by mutableStateOf(false)
    private var closing = false
    private var pending = false
    private var closed = false

    private fun revised(next: TaskFields): String? {
        val line = row.line
        var result = source
        if (next.title != saved.title) result = setTaskDescription(result, line, next.title) ?: return null
        if (next.priority != saved.priority) result = setTaskPriority(result, line, next.priority) ?: return null
        if (next.due != saved.due) result = setTaskDue(result, line, next.due) ?: return null
        return when {
            next.child == saved.child -> result
            saved.child.isEmpty() -> addSubtask(result, line, LocalDate.now().toString(), next.child)
            else -> setTaskDescription(result, line + 1u, next.child)
        }
    }

    fun save(finish: Boolean = false) {
        if (closed) return
        closing = closing || finish
        if (busy) {
            pending = true
            return
        }
        val input = fields
        val next = input.copy(title = input.title.trim(), child = input.child.trim())
        if (next.title.isEmpty() || (saved.child.isNotEmpty() && next.child.isEmpty())) {
            fail("Enter a task description.")
            return
        }
        val result = revised(next) ?: return fail()
        busy = true
        error = null
        writes.submit(page, source, result) { success ->
            busy = false
            if (success) {
                saved = next
                source = result
                if (pending || closing && fields != input) {
                    pending = false
                    save()
                } else if (closing) {
                    closed = true
                    close()
                }
            } else fail()
        }
    }

    private fun fail(reason: String = "Couldn’t save. Your changes are still here.") {
        closing = false
        pending = false
        error = reason
    }

    fun delete() {
        closed = true
        writes.delete(page, source, row)
        close()
    }
}

@Composable
private fun TaskInput(value: String, label: String, form: TaskForm, autofocus: Boolean = false, update: (String) -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    val manager = androidx.compose.ui.platform.LocalFocusManager.current
    TextField(value, { update(it.lines().joinToString(" ")) }, Modifier.fillMaxWidth().focusRequester(focus)
        .onFocusChanged {
            if (focused && !it.isFocused) form.save()
            focused = it.isFocused
        }, label = { Text(label) }, singleLine = true,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { manager.clearFocus() }),
        shape = MaterialTheme.shapes.medium, colors = findColors())
    if (autofocus) LaunchedEffect(Unit) { focus.requestFocus() }
}

@Composable
fun EditTask(page: Page, row: TaskRow, close: () -> Unit) {
    val writes = LocalFiles.current.folder.ui.tasks
    val form = remember(page, row) { TaskForm(page, row, writes, close) }
    var child by remember { mutableStateOf(false) }
    val sheet = expandedSheet()
    val fields = form.fields
    LaunchedEffect(form.error, sheet.currentValue) {
        if (form.error != null && !sheet.isVisible) sheet.show()
    }
    ModalBottomSheet({ form.save(true) }, sheetState = sheet, containerColor = colors.surface) {
        SaveOnLeave { form.save() }
        Column(Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.fib13),
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton({ form.save(true) }) { PixelIcon("close", "Close task") }
                Text("Task", Modifier.weight(1f), style = styles.uiSection)
            }
            form.error?.let { Text(it, color = colors.danger) }
            TaskInput(fields.title, "Description", form) { form.fields = form.fields.copy(title = it) }
            TaskDetails(fields.priority, {
                form.fields = form.fields.copy(priority = it)
                form.save()
            }, fields.due) {
                form.fields = form.fields.copy(due = it)
                form.save()
            }
            if (!child) TextButton({ child = true }) { Text("+  Add a Subtask") }
            else TaskInput(fields.child, "Subtask", form, autofocus = true) { form.fields = form.fields.copy(child = it) }
            TextButton(form::delete, enabled = !form.busy) {
                Text(if (row.hasChildren || fields.child.isNotEmpty()) "Delete with subtasks" else "Delete", color = colors.danger)
            }
            if (row.date.isNotEmpty()) Text("Created " + shortDate(row.date), color = colors.textMuted, style = styles.caption)
        }
    }
}

@Composable
private fun TaskDetails(priority: String, change: (String) -> Unit, due: String, update: (String) -> Unit) {
    var calendar by remember { mutableStateOf(false) }
    val manager = androidx.compose.ui.platform.LocalFocusManager.current
    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        priorities.forEach { p ->
            FilterChip(priority == p, { change(p) }, { Text(p.ifEmpty { "–" }, color = priorityColor(p)) })
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Due Date", Modifier.weight(1f))
        if (due.isNotEmpty()) TextButton({ manager.clearFocus(); calendar = !calendar }) { Text(due) }
        Switch(due.isNotEmpty(), { calendar = false; update(if (it) LocalDate.now().toString() else "") })
    }
    if (calendar) TaskCalendar(due, update)
}

@Composable
fun expandedSheet() = rememberBottomSheetState(initialValue = SheetValue.Hidden,
    enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded))
